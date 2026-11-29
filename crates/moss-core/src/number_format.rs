use crate::{Property, PropertyKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;

const POW10_F64: [f64; 7] = [1.0, 10.0, 100.0, 1_000.0, 10_000.0, 100_000.0, 1_000_000.0];
const POW10_U64: [u64; 7] = [1, 10, 100, 1_000, 10_000, 100_000, 1_000_000];

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormat {
    #[default]
    Plain,
    Currency,
    Percent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberFormatSpec {
    pub format: NumberFormat,
    pub currency_symbol: String,
    pub decimals: Option<usize>,
}

impl Default for NumberFormatSpec {
    fn default() -> Self {
        Self {
            format: NumberFormat::Plain,
            currency_symbol: "$".into(),
            decimals: None,
        }
    }
}

#[inline]
fn parse_format_kind(config: &Value) -> Option<NumberFormat> {
    match config.get("number_format").and_then(Value::as_str)? {
        "currency" => Some(NumberFormat::Currency),
        "percent" => Some(NumberFormat::Percent),
        "number" | "plain" => Some(NumberFormat::Plain),
        _ => None,
    }
}

#[inline]
fn parse_currency_symbol(config: &Value) -> &str {
    config
        .get("currency_symbol")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("$")
}

#[inline]
fn parse_decimals(config: &Value) -> Option<usize> {
    config
        .get("decimals")
        .and_then(Value::as_u64)
        .map(|d| (d as usize).min(6))
}

impl NumberFormatSpec {
    pub fn from_config(config: &Value) -> Option<Self> {
        let fmt = parse_format_kind(config)?;
        let currency_symbol = parse_currency_symbol(config).to_owned();
        let decimals = parse_decimals(config);
        Some(Self {
            format: fmt,
            currency_symbol,
            decimals,
        })
    }

    pub fn format_f64(&self, raw: f64) -> String {
        format_f64_borrowed(self.format, &self.currency_symbol, self.decimals, raw)
    }
}

pub fn format_number_value(prop: &Property, value: &Value) -> Option<String> {
    if !matches!(
        prop.kind,
        PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
    ) {
        return None;
    }
    let num = value.as_f64()?;
    let map = prop.config.as_object()?;
    let mut fmt = None;
    let mut currency_symbol = "$";
    let mut decimals = None;
    for (k, v) in map {
        match k.as_str() {
            "number_format" => {
                fmt = match v.as_str()? {
                    "currency" => Some(NumberFormat::Currency),
                    "percent" => Some(NumberFormat::Percent),
                    "number" | "plain" => Some(NumberFormat::Plain),
                    _ => return None,
                };
            }
            "currency_symbol" => {
                if let Some(s) = v.as_str().filter(|s| !s.is_empty()) {
                    currency_symbol = s;
                }
            }
            "decimals" => {
                decimals = v.as_u64().map(|d| (d as usize).min(6));
            }
            _ => {}
        }
    }
    Some(format_f64_borrowed(fmt?, currency_symbol, decimals, num))
}

#[inline]
fn format_f64_borrowed(
    format: NumberFormat,
    currency_symbol: &str,
    decimals: Option<usize>,
    raw: f64,
) -> String {
    if !raw.is_finite() {
        return "—".into();
    }
    match format {
        NumberFormat::Currency => {
            let decimals = decimals.unwrap_or(2);
            let neg = raw < 0.0;
            format_fixed(raw.abs(), decimals, neg, currency_symbol, "", true, false)
        }
        NumberFormat::Percent => {
            let decimals = decimals.unwrap_or(1);
            let val = raw * 100.0;
            if !val.is_finite() {
                return format!("{:.*}%", decimals, val);
            }
            let neg = val.is_sign_negative();
            format_fixed(val.abs(), decimals, neg, "", "%", false, false)
        }
        NumberFormat::Plain => {
            if let Some(decimals) = decimals {
                format_fixed(raw.abs(), decimals, raw < 0.0, "", "", true, false)
            } else if raw.fract().abs() < 1e-9 {
                format_fixed(raw.abs(), 0, raw < 0.0, "", "", true, false)
            } else {
                format_fixed(raw.abs(), 2, raw < 0.0, "", "", true, true)
            }
        }
    }
}

#[inline]
fn write_u64_digits<'a>(mut n: u64, commas: bool, buf: &'a mut [u8; 32]) -> &'a str {
    let mut pos = buf.len();
    if n == 0 {
        pos -= 1;
        buf[pos] = b'0';
        return std::str::from_utf8(&buf[pos..]).unwrap();
    }
    if commas {
        let mut group = 0u8;
        while n > 0 {
            if group == 3 {
                pos -= 1;
                buf[pos] = b',';
                group = 0;
            }
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
            group += 1;
        }
    } else {
        while n > 0 {
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    std::str::from_utf8(&buf[pos..]).unwrap()
}

#[inline]
fn format_fixed(
    abs: f64,
    decimals: usize,
    neg: bool,
    prefix: &str,
    suffix: &str,
    commas: bool,
    trim_trailing_zeros: bool,
) -> String {
    if decimals <= 6 {
        let scale = POW10_F64[decimals];
        let scaled = abs * scale;
        if scaled < 1e12 {
            let rounded = scaled.round_ties_even();
            if (scaled - rounded).abs() < 0.499 {
                let total = rounded as u64;
                let div = POW10_U64[decimals];
                let int_part = total / div;
                let mut frac_part = total % div;

                let mut int_buf = [0u8; 32];
                let int_str = write_u64_digits(int_part, commas, &mut int_buf);

                let mut frac_buf = [0u8; 8];
                let mut frac_len = 0usize;
                if decimals > 0 {
                    frac_buf[0] = b'.';
                    for i in (1..=decimals).rev() {
                        frac_buf[i] = b'0' + (frac_part % 10) as u8;
                        frac_part /= 10;
                    }
                    frac_len = decimals + 1;
                    if trim_trailing_zeros {
                        while frac_len > 1 && frac_buf[frac_len - 1] == b'0' {
                            frac_len -= 1;
                        }
                        if frac_len == 1 {
                            frac_len = 0;
                        }
                    }
                }
                let frac_str = std::str::from_utf8(&frac_buf[..frac_len]).unwrap();
                let cap =
                    usize::from(neg) + prefix.len() + int_str.len() + frac_str.len() + suffix.len();
                let mut out = String::with_capacity(cap);
                if neg {
                    out.push('-');
                }
                out.push_str(prefix);
                out.push_str(int_str);
                out.push_str(frac_str);
                out.push_str(suffix);
                return out;
            }
        }
    }
    format_fixed_fallback(
        abs,
        decimals,
        neg,
        prefix,
        suffix,
        commas,
        trim_trailing_zeros,
    )
}

struct StackFmt {
    buf: [u8; 64],
    len: usize,
}

impl std::fmt::Write for StackFmt {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let bytes = s.as_bytes();
        if self.len + bytes.len() > self.buf.len() {
            return Err(std::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

#[cold]
fn format_fixed_fallback(
    abs: f64,
    decimals: usize,
    neg: bool,
    prefix: &str,
    suffix: &str,
    commas: bool,
    trim_trailing_zeros: bool,
) -> String {
    let mut stack = StackFmt {
        buf: [0u8; 64],
        len: 0,
    };
    let heap_fallback;
    let fixed: &str = if write!(&mut stack, "{:.*}", decimals, abs).is_ok() {
        std::str::from_utf8(&stack.buf[..stack.len]).unwrap()
    } else {
        heap_fallback = format!("{:.*}", decimals, abs);
        &heap_fallback
    };
    let body = if trim_trailing_zeros {
        fixed.trim_end_matches('0').trim_end_matches('.')
    } else {
        fixed
    };
    let mut parts = body.split('.');
    let int_part = parts.next().unwrap_or("0");
    let frac_part = parts.next();

    let comma_count = if commas && int_part.len() > 3 {
        (int_part.len() - 1) / 3
    } else {
        0
    };
    let cap = usize::from(neg)
        + prefix.len()
        + int_part.len()
        + comma_count
        + frac_part.map_or(0, |f| 1 + f.len())
        + suffix.len();
    let mut out = String::with_capacity(cap);
    if neg {
        out.push('-');
    }
    out.push_str(prefix);
    if comma_count == 0 {
        out.push_str(int_part);
    } else {
        let bytes = int_part.as_bytes();
        let len = bytes.len();
        for (i, &b) in bytes.iter().enumerate() {
            if i > 0 && (len - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(b as char);
        }
    }
    if let Some(f) = frac_part {
        out.push('.');
        out.push_str(f);
    }
    out.push_str(suffix);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_currency_percent_and_plain_numbers() {
        let cur = NumberFormatSpec::from_config(&json!({"number_format": "currency"})).unwrap();
        assert_eq!(cur.format_f64(112300.0), "$112,300.00");
        assert_eq!(cur.format_f64(-340.5), "-$340.50");

        let pct = NumberFormatSpec::from_config(&json!({"number_format": "percent"})).unwrap();
        assert_eq!(pct.format_f64(0.2184), "21.8%");

        let plain = NumberFormatSpec::from_config(&json!({"number_format": "number"})).unwrap();
        assert_eq!(plain.format_f64(12345.0), "12,345");
    }

    #[test]
    fn fast_formatter_matches_reference_on_edge_cases() {
        fn ref_insert_commas(digits: &str) -> String {
            let bytes = digits.as_bytes();
            let len = bytes.len();
            if len <= 3 {
                return digits.to_owned();
            }
            let mut out = String::with_capacity(len + len / 3);
            for (i, &b) in bytes.iter().enumerate() {
                if i > 0 && (len - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(b as char);
            }
            out
        }
        fn ref_with_commas(value: f64, decimals: usize) -> String {
            let neg = value < 0.0;
            let fixed = format!("{:.*}", decimals, value.abs());
            let mut parts = fixed.split('.');
            let int_part = parts.next().unwrap_or("0");
            let frac_part = parts.next();
            let grouped = ref_insert_commas(int_part);
            match (neg, frac_part) {
                (true, Some(f)) => format!("-{grouped}.{f}"),
                (true, None) => format!("-{grouped}"),
                (false, Some(f)) => format!("{grouped}.{f}"),
                (false, None) => grouped,
            }
        }
        fn ref_format(spec: &NumberFormatSpec, raw: f64) -> String {
            if !raw.is_finite() {
                return "—".into();
            }
            match spec.format {
                NumberFormat::Currency => {
                    let decimals = spec.decimals.unwrap_or(2);
                    let neg = raw < 0.0;
                    let formatted = ref_with_commas(raw.abs(), decimals);
                    if neg {
                        format!("-{}{}", spec.currency_symbol, formatted)
                    } else {
                        format!("{}{}", spec.currency_symbol, formatted)
                    }
                }
                NumberFormat::Percent => {
                    let decimals = spec.decimals.unwrap_or(1);
                    format!("{:.*}%", decimals, raw * 100.0)
                }
                NumberFormat::Plain => {
                    if let Some(decimals) = spec.decimals {
                        ref_with_commas(raw, decimals)
                    } else if raw.fract().abs() < 1e-9 {
                        ref_with_commas(raw, 0)
                    } else {
                        let s = format!("{raw:.2}");
                        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                        let neg = trimmed.starts_with('-');
                        let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
                        let mut parts = body.split('.');
                        let int_part = parts.next().unwrap_or("0");
                        let frac_part = parts.next();
                        let with_commas = ref_insert_commas(int_part);
                        match (neg, frac_part) {
                            (true, Some(f)) => format!("-{with_commas}.{f}"),
                            (true, None) => format!("-{with_commas}"),
                            (false, Some(f)) => format!("{with_commas}.{f}"),
                            (false, None) => with_commas,
                        }
                    }
                }
            }
        }

        let cases = [
            0.0,
            -0.0,
            -0.001,
            0.001,
            0.285,
            -0.285,
            1.005,
            1.25,
            1.35,
            999.999,
            -999.999,
            1000.0,
            -1000.0,
            1234567.89,
            -1234567.89,
            429374.25,
            1e13,
            -1e13,
            1e20,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for fmt in [
            NumberFormat::Currency,
            NumberFormat::Percent,
            NumberFormat::Plain,
        ] {
            for decimals in [None, Some(0), Some(1), Some(2), Some(3), Some(6)] {
                let spec = NumberFormatSpec {
                    format: fmt,
                    currency_symbol: "€".into(),
                    decimals,
                };
                for &v in &cases {
                    assert_eq!(
                        spec.format_f64(v),
                        ref_format(&spec, v),
                        "mismatch for fmt={fmt:?} decimals={decimals:?} v={v:?}"
                    );
                }
            }
        }
    }
}
