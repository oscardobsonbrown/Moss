use crate::state::State;
use moss_core::LiveQuoteTarget;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    process::Command,
    sync::mpsc,
};

const REFRESH_INTERVAL_SECS: f64 = 60.0;

#[derive(Clone, Debug)]
struct QuoteUpdate {
    record_id: String,
    price_property_id: String,
    updated_property_id: Option<String>,
    price: f64,
}

pub struct LiveQuotes {
    waker: Option<rune::Waker>,
    tx: Option<mpsc::Sender<Vec<LiveQuoteTarget>>>,
    rx: Option<mpsc::Receiver<QuoteUpdate>>,
    next_sync_at: f64,
    in_flight: bool,
    pub last_synced_count: usize,
}

impl Default for LiveQuotes {
    fn default() -> Self {
        Self {
            waker: None,
            tx: None,
            rx: None,
            next_sync_at: 0.0,
            in_flight: false,
            last_synced_count: 0,
        }
    }
}

impl LiveQuotes {
    pub fn set_waker(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
    }

    fn disabled() -> bool {
        cfg!(test)
            || std::env::var_os("MOSS_DISABLE_LIVE_QUOTES").is_some_and(|v| v != "0")
            || std::env::args().any(|arg| arg == "--snap")
    }

    fn ensure_worker(&mut self) {
        if self.tx.is_some() || Self::disabled() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<Vec<LiveQuoteTarget>>();
        let (res_tx, res_rx) = mpsc::channel::<QuoteUpdate>();
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("moss-live-quotes".into())
            .spawn(move || {
                while let Ok(targets) = req_rx.recv() {
                    let updates = fetch_batch(&targets);
                    let had_updates = !updates.is_empty();
                    for update in updates {
                        if res_tx.send(update).is_err() {
                            return;
                        }
                    }
                    if had_updates {
                        if let Some(waker) = &waker {
                            waker();
                        }
                    }
                }
            });
        self.tx = Some(req_tx);
        self.rx = Some(res_rx);
    }

    /// Queue an immediate non-blocking refresh for explicit targets (e.g., from a `FetchQuote` button).
    pub fn request_targets(&mut self, targets: Vec<LiveQuoteTarget>) {
        if targets.is_empty() || Self::disabled() {
            return;
        }
        self.ensure_worker();
        if let Some(tx) = &self.tx {
            if tx.send(targets).is_ok() {
                self.in_flight = true;
            }
        }
    }

    /// Trigger a workspace-wide live quote discovery & sync on the next poll tick.
    pub fn schedule_now(&mut self) {
        self.next_sync_at = 0.0;
    }
}

pub fn poll(s: &mut State, time: f64) -> bool {
    if LiveQuotes::disabled() {
        return false;
    }
    let mut changed = false;
    let mut pending = Vec::new();
    if let Some(rx) = &s.live_quotes.rx {
        while let Ok(update) = rx.try_recv() {
            pending.push(update);
        }
    }
    if !pending.is_empty() {
        s.live_quotes.in_flight = false;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let mut applied = 0usize;
        for update in pending {
            let Ok(Some(rec)) = s.store.get_record(&update.record_id) else {
                continue;
            };
            let current_val = rec
                .values
                .get(&update.price_property_id)
                .cloned()
                .unwrap_or(Value::Null);
            let rounded = (update.price * 100.0).round() / 100.0;
            let unchanged = current_val
                .as_f64()
                .is_some_and(|old| (old - rounded).abs() < 0.005);
            if !unchanged {
                if s.store
                    .set_record_value_if_unchanged(
                        &update.record_id,
                        &update.price_property_id,
                        &current_val,
                        json!(rounded),
                    )
                    .is_ok()
                {
                    applied += 1;
                    changed = true;
                }
            }
            if let Some(updated_prop) = &update.updated_property_id {
                let prev = rec.values.get(updated_prop).cloned().unwrap_or(Value::Null);
                if prev.as_str() != Some(today.as_str()) {
                    let _ = s.store.set_record_value_if_unchanged(
                        &update.record_id,
                        updated_prop,
                        &prev,
                        json!(today),
                    );
                }
            }
        }
        if applied > 0 {
            s.live_quotes.last_synced_count += applied;
        }
    }

    if !s.live_quotes.in_flight && time >= s.live_quotes.next_sync_at {
        s.live_quotes.next_sync_at = time + REFRESH_INTERVAL_SECS;
        if let Ok(targets) = s.store.live_quote_targets(&s.workspace.id) {
            if !targets.is_empty() {
                s.live_quotes.request_targets(targets);
            }
        }
    }
    changed
}

fn sanitize_ticker(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^' | '='))
        .take(16)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn fetch_batch(targets: &[LiveQuoteTarget]) -> Vec<QuoteUpdate> {
    let mut by_ticker: BTreeMap<String, Vec<&LiveQuoteTarget>> = BTreeMap::new();
    for target in targets {
        if let Some(sym) = sanitize_ticker(&target.ticker) {
            by_ticker.entry(sym).or_default().push(target);
        }
    }
    let symbols: Vec<String> = by_ticker.keys().cloned().collect();
    let mut prices: HashMap<String, f64> = HashMap::new();

    std::thread::scope(|scope| {
        let handles: Vec<_> = symbols
            .iter()
            .map(|sym| {
                let sym = sym.clone();
                scope.spawn(move || {
                    let price = fetch_yahoo_price(&sym);
                    (sym, price)
                })
            })
            .collect();
        for handle in handles {
            if let Ok((sym, Some(price))) = handle.join() {
                prices.insert(sym, price);
            }
        }
    });

    let mut updates = Vec::new();
    for (sym, group) in by_ticker {
        let Some(&price) = prices.get(&sym) else {
            continue;
        };
        for target in group {
            updates.push(QuoteUpdate {
                record_id: target.record_id.clone(),
                price_property_id: target.price_property_id.clone(),
                updated_property_id: target.updated_property_id.clone(),
                price,
            });
        }
    }
    updates
}

fn fetch_yahoo_price(symbol: &str) -> Option<f64> {
    let mut candidates = vec![symbol.to_string()];
    if symbol.contains('.') {
        candidates.push(symbol.replace('.', "-"));
    }
    for cand in candidates {
        for host in [
            "https://query1.finance.yahoo.com",
            "https://query2.finance.yahoo.com",
        ] {
            let url = format!("{host}/v8/finance/chart/{cand}?interval=1d&range=1d");
            let output = Command::new("/usr/bin/curl")
                .args([
                    "-fsSL",
                    "--max-time",
                    "6",
                    "-H",
                    "User-Agent: Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
                    &url,
                ])
                .output()
                .ok()?;
            if !output.status.success() {
                continue;
            }
            if let Some(price) = parse_yahoo_chart_price(&output.stdout) {
                return Some(price);
            }
        }
    }
    None
}

struct YahooJsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> YahooJsonScanner<'a> {
    #[inline(always)]
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    #[inline(always)]
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    #[inline(always)]
    fn expect_byte(&mut self, expected: u8) -> Option<()> {
        if self.peek() == Some(expected) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    #[inline]
    fn scan_string(&mut self) -> Option<(&'a [u8], bool)> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let start = self.pos;
        let mut escaped = false;
        let bytes = self.bytes;
        while self.pos < bytes.len() {
            let b = bytes[self.pos];
            if b == b'"' {
                let slice = &bytes[start..self.pos];
                self.pos += 1;
                return Some((slice, escaped));
            }
            if b == b'\\' {
                escaped = true;
                self.pos += 1;
                let esc = *bytes.get(self.pos)?;
                match esc {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                        self.pos += 1;
                    }
                    b'u' => {
                        self.pos += 1;
                        for _ in 0..4 {
                            let h = *bytes.get(self.pos)?;
                            if !h.is_ascii_hexdigit() {
                                return None;
                            }
                            self.pos += 1;
                        }
                    }
                    _ => return None,
                }
            } else if b < 0x20 {
                return None;
            } else {
                self.pos += 1;
            }
        }
        None
    }

    #[inline]
    fn skip_number(&mut self) -> Option<()> {
        let bytes = self.bytes;
        if self.pos < bytes.len() && bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        let first = *bytes.get(self.pos)?;
        if first == b'0' {
            self.pos += 1;
            if self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                return None;
            }
        } else if first.is_ascii_digit() {
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        } else {
            return None;
        }
        if self.pos < bytes.len() && bytes[self.pos] == b'.' {
            self.pos += 1;
            let frac_start = self.pos;
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return None;
            }
        }
        if self.pos < bytes.len() && matches!(bytes[self.pos], b'e' | b'E') {
            self.pos += 1;
            if self.pos < bytes.len() && matches!(bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return None;
            }
        }
        Some(())
    }

    #[inline]
    fn parse_number(&mut self) -> Option<f64> {
        const POW10: [f64; 16] = [
            1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
        ];
        let bytes = self.bytes;
        let start = self.pos;
        let mut neg = false;
        if self.pos < bytes.len() && bytes[self.pos] == b'-' {
            neg = true;
            self.pos += 1;
        }
        let first = *bytes.get(self.pos)?;
        let mut mantissa: u64 = 0;
        let mut digits: usize = 0;
        if first == b'0' {
            self.pos += 1;
            if self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                return None;
            }
        } else if first.is_ascii_digit() {
            while self.pos < bytes.len() {
                let b = bytes[self.pos];
                if !b.is_ascii_digit() {
                    break;
                }
                if digits < 15 {
                    mantissa = mantissa * 10 + u64::from(b - b'0');
                }
                digits += 1;
                self.pos += 1;
            }
        } else {
            return None;
        }
        let mut frac_digits: usize = 0;
        if self.pos < bytes.len() && bytes[self.pos] == b'.' {
            self.pos += 1;
            let frac_start = self.pos;
            while self.pos < bytes.len() {
                let b = bytes[self.pos];
                if !b.is_ascii_digit() {
                    break;
                }
                if digits < 15 {
                    mantissa = mantissa * 10 + u64::from(b - b'0');
                }
                digits += 1;
                frac_digits += 1;
                self.pos += 1;
            }
            if self.pos == frac_start {
                return None;
            }
        }
        let mut has_exp = false;
        if self.pos < bytes.len() && matches!(bytes[self.pos], b'e' | b'E') {
            has_exp = true;
            self.pos += 1;
            if self.pos < bytes.len() && matches!(bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return None;
            }
        }
        if !has_exp && digits <= 15 && frac_digits < POW10.len() {
            let val = (mantissa as f64) / POW10[frac_digits];
            Some(if neg { -val } else { val })
        } else {
            let s = std::str::from_utf8(&bytes[start..self.pos]).ok()?;
            s.parse::<f64>().ok()
        }
    }

    fn skip_literal(&mut self, lit: &[u8]) -> Option<()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn skip_value(&mut self, depth: u8) -> Option<()> {
        if depth > 128 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => {
                self.scan_string()?;
                Some(())
            }
            b'{' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    self.skip_ws();
                    self.scan_string()?;
                    self.skip_ws();
                    self.expect_byte(b':')?;
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Some(());
                }
                loop {
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b't' => self.skip_literal(b"true"),
            b'f' => self.skip_literal(b"false"),
            b'n' => self.skip_literal(b"null"),
            b'-' | b'0'..=b'9' => self.skip_number(),
            _ => None,
        }
    }

    fn parse_meta(&mut self) -> Option<Option<f64>> {
        self.skip_ws();
        if self.peek() != Some(b'{') {
            self.skip_value(0)?;
            return Some(None);
        }
        self.pos += 1;
        let mut regular: Option<f64> = None;
        let mut prev_close: Option<f64> = None;
        let mut chart_prev: Option<f64> = None;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(None);
        }
        loop {
            self.skip_ws();
            let (key, escaped) = self.scan_string()?;
            self.skip_ws();
            self.expect_byte(b':')?;
            self.skip_ws();
            if !escaped
                && matches!(
                    key,
                    b"regularMarketPrice" | b"previousClose" | b"chartPreviousClose"
                )
            {
                let val = match self.peek()? {
                    b'-' | b'0'..=b'9' => Some(self.parse_number()?),
                    _ => {
                        self.skip_value(0)?;
                        None
                    }
                };
                match key {
                    b"regularMarketPrice" => regular = val,
                    b"previousClose" => prev_close = val,
                    b"chartPreviousClose" => chart_prev = val,
                    _ => {}
                }
            } else {
                self.skip_value(0)?;
            }
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(
            regular
                .or(prev_close)
                .or(chart_prev)
                .filter(|p| p.is_finite() && *p > 0.0),
        )
    }

    fn parse_result_item(&mut self) -> Option<Option<f64>> {
        self.skip_ws();
        if self.peek() != Some(b'{') {
            self.skip_value(0)?;
            return Some(None);
        }
        self.pos += 1;
        let mut price = None;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(None);
        }
        loop {
            self.skip_ws();
            let (key, escaped) = self.scan_string()?;
            self.skip_ws();
            self.expect_byte(b':')?;
            if !escaped && key == b"meta" {
                price = self.parse_meta()?;
            } else {
                self.skip_value(0)?;
            }
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(price)
    }

    fn parse_result_array(&mut self) -> Option<Option<f64>> {
        self.skip_ws();
        if self.peek() != Some(b'[') {
            self.skip_value(0)?;
            return Some(None);
        }
        self.pos += 1;
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(None);
        }
        let price = self.parse_result_item()?;
        loop {
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                    self.skip_value(0)?;
                }
                b']' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(price)
    }

    fn parse_chart_obj(&mut self) -> Option<Option<f64>> {
        self.skip_ws();
        if self.peek() != Some(b'{') {
            self.skip_value(0)?;
            return Some(None);
        }
        self.pos += 1;
        let mut price = None;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(None);
        }
        loop {
            self.skip_ws();
            let (key, escaped) = self.scan_string()?;
            self.skip_ws();
            self.expect_byte(b':')?;
            if !escaped && key == b"result" {
                price = self.parse_result_array()?;
            } else {
                self.skip_value(0)?;
            }
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(price)
    }
}

pub(crate) fn parse_yahoo_chart_price(bytes: &[u8]) -> Option<f64> {
    let mut scanner = YahooJsonScanner { bytes, pos: 0 };
    scanner.skip_ws();
    if scanner.peek() != Some(b'{') {
        return None;
    }
    scanner.pos += 1;
    let mut price = None;
    scanner.skip_ws();
    if scanner.peek() == Some(b'}') {
        scanner.pos += 1;
    } else {
        loop {
            scanner.skip_ws();
            let (key, escaped) = scanner.scan_string()?;
            scanner.skip_ws();
            scanner.expect_byte(b':')?;
            if !escaped && key == b"chart" {
                price = scanner.parse_chart_obj()?;
            } else {
                scanner.skip_value(0)?;
            }
            scanner.skip_ws();
            match scanner.peek()? {
                b',' => scanner.pos += 1,
                b'}' => {
                    scanner.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
    }
    scanner.skip_ws();
    if scanner.pos != bytes.len() {
        return None;
    }
    price
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yahoo_regular_market_price() {
        let body = br#"{"chart":{"result":[{"meta":{"regularMarketPrice":359.42,"previousClose":355.10}}]}}"#;
        assert_eq!(parse_yahoo_chart_price(body), Some(359.42));
    }

    #[test]
    fn parses_yahoo_fallbacks_and_rejects_malformed_json() {
        let prev_close = br#"{"chart":{"result":[{"meta":{"previousClose":120.5,"chartPreviousClose":118.0}}],"error":null}}"#;
        assert_eq!(parse_yahoo_chart_price(prev_close), Some(120.5));

        let chart_prev = br#"{"chart":{"result":[{"meta":{"regularMarketPrice":null,"chartPreviousClose":99.25}}],"error":null}}"#;
        assert_eq!(parse_yahoo_chart_price(chart_prev), Some(99.25));

        let sci = br#"{"chart":{"result":[{"meta":{"regularMarketPrice":1.25e2}}]}}"#;
        assert_eq!(parse_yahoo_chart_price(sci), Some(125.0));

        assert_eq!(parse_yahoo_chart_price(b"{not json}"), None);
        assert_eq!(
            parse_yahoo_chart_price(
                br#"{"chart":{"result":[{"meta":{"regularMarketPrice":0.0}}]}}"#
            ),
            None
        );
        assert_eq!(
            parse_yahoo_chart_price(br#"{"chart":{"result":[{"meta":{"regularMarketPrice":-5.0,"previousClose":10.0}}]}}"#),
            None
        );
        assert_eq!(
            parse_yahoo_chart_price(br#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#),
            None
        );
        assert_eq!(
            parse_yahoo_chart_price(
                br#"{"chart":{"result":[{"meta":{"regularMarketPrice":10.0}}]}} trailing"#
            ),
            None
        );
    }

    #[test]
    fn sanitizes_tickers() {
        assert_eq!(sanitize_ticker("  vti "), Some("VTI".into()));
        assert_eq!(sanitize_ticker("brk.b"), Some("BRK.B".into()));
        assert_eq!(sanitize_ticker("   "), None);
    }

    #[test]
    fn finance_creation_button_snapshot_currency_and_tag_filter_end_to_end() {
        use rune::{Env, Runtime};

        let path = std::env::temp_dir().join(format!("moss-finance-e2e-{}", moss_core::new_id()));
        let mut s = State::open(path.clone(), None).unwrap();
        s.begin_page(None);
        s.choose_finance_page();

        assert_eq!(s.error, None);
        assert_eq!(s.tab().unwrap().page.title, "Finance");
        assert!(s.store.list_trash(&s.workspace.id).unwrap().is_empty());

        let pages = s.store.list_pages(&s.workspace.id).unwrap();
        let accounts_page = pages
            .iter()
            .find(|p| p.title == "Accounts")
            .unwrap()
            .clone();
        let reports_page = pages.iter().find(|p| p.title == "Reports").unwrap().clone();
        let tx_page = pages
            .iter()
            .find(|p| p.title == "Transactions")
            .unwrap()
            .clone();

        // 1. Poll Finance Overview Dashboard until all 8 widgets load, then verify formatted currency KPIs & MultiSelect tag filter
        for step in 0..80 {
            let mut tx = rune::Tx::default();
            crate::dashboard_view::poll(&mut s, step as f64 * 0.05, &mut tx);
            if s.database_views.dashboard.widgets.len() == 8
                && s.database_views
                    .dashboard
                    .widgets
                    .values()
                    .all(|r| r.is_ok())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(s.database_views.dashboard.widgets.len(), 8);
        assert!(
            s.database_views
                .dashboard
                .widgets
                .values()
                .all(|r| r.is_ok())
        );

        let mut rt = Runtime::new(
            s,
            crate::ui::view,
            (1440., 900.),
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        rt.frame(0.);
        let dash_texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            dash_texts.iter().any(|t| t == "Net Worth"),
            "expected Net Worth widget title in dashboard"
        );
        assert!(
            dash_texts
                .iter()
                .any(|t| t.starts_with('$') && t.contains(',')),
            "expected formatted currency value in dashboard KPIs, got: {dash_texts:?}"
        );

        // Apply a MultiSelect global tag filter ("Taxable")
        rt.state.database_views.dashboard.filter_property =
            Some(("Tags".into(), moss_core::PropertyKind::MultiSelect));
        rt.state.dashboard_apply_filter_value("Taxable");
        assert_eq!(rt.state.database_views.dashboard.error, None);

        // 2. Open Accounts table, verify currency cells and executable Snapshot button
        rt.state.open_page(&accounts_page.id, false);
        rt.frame(1.0);
        let acct_db = rt.state.tab().unwrap().database.clone().unwrap();
        let snap_btn_prop = acct_db
            .properties
            .iter()
            .find(|p| p.kind == moss_core::PropertyKind::Button)
            .unwrap()
            .id
            .clone();
        let reports_db = rt
            .state
            .store
            .get_database_by_page(&reports_page.id)
            .unwrap()
            .unwrap();
        let before_snaps = rt
            .state
            .store
            .query_records(&reports_db.id, &moss_core::RecordQuery::default())
            .unwrap()
            .len();
        let first_acct = rt.state.tab().unwrap().records[0].id.clone();
        rt.state
            .execute_record_button(&acct_db.id, &first_acct, &snap_btn_prop);
        assert_eq!(rt.state.error, None);
        let after_snaps = rt
            .state
            .store
            .query_records(&reports_db.id, &moss_core::RecordQuery::default())
            .unwrap()
            .len();
        assert_eq!(after_snaps, before_snaps + 1);

        // 3. Verify Transactions By Category Donut chart has zero negative-value error
        let tx_db = rt
            .state
            .store
            .get_database_by_page(&tx_page.id)
            .unwrap()
            .unwrap();
        let donut_view = tx_db
            .views
            .iter()
            .find(|v| v.name == "By Category")
            .unwrap();
        let cfg: moss_core::chart::ChartConfig =
            serde_json::from_value(donut_view.config["chart"].clone()).unwrap();
        let proj = rt
            .state
            .store
            .chart_projection(&tx_db.id, &donut_view.id, &cfg, None, "")
            .unwrap();
        assert!(!proj.points.is_empty());
        assert!(proj.points.iter().all(|p| p.value.unwrap_or(0.0) >= 0.0));

        drop(rt);
        std::fs::remove_dir_all(path).unwrap();
    }
}
