use crate::{Property, PropertyKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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

impl NumberFormatSpec {
    pub fn from_config(config: &Value) -> Option<Self> {
        let fmt = match config.get("number_format").and_then(Value::as_str)? {
            "currency" => NumberFormat::Currency,
            "percent" => NumberFormat::Percent,
            "number" | "plain" => NumberFormat::Plain,
            _ => return None,
        };
        let currency_symbol = config
            .get("currency_symbol")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("$")
            .to_owned();
        let decimals = config
            .get("decimals")
            .and_then(Value::as_u64)
            .map(|d| (d as usize).min(6));
        Some(Self {
            format: fmt,
            currency_symbol,
            decimals,
        })
    }

    pub fn format_f64(&self, raw: f64) -> String {
        if !raw.is_finite() {
            return "—".into();
        }
        match self.format {
            NumberFormat::Currency => {
                let decimals = self.decimals.unwrap_or(2);
                let neg = raw < 0.0;
                let abs = raw.abs();
                let formatted = format_with_commas(abs, decimals);
                if neg {
                    format!("-{}{}", self.currency_symbol, formatted)
                } else {
                    format!("{}{}", self.currency_symbol, formatted)
                }
            }
            NumberFormat::Percent => {
                let decimals = self.decimals.unwrap_or(1);
                format!("{:.*}%", decimals, raw * 100.0)
            }
            NumberFormat::Plain => {
                if let Some(decimals) = self.decimals {
                    format_with_commas(raw, decimals)
                } else if raw.fract().abs() < 1e-9 {
                    format_with_commas(raw, 0)
                } else {
                    let s = format!("{raw:.2}");
                    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                    let neg = trimmed.starts_with('-');
                    let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
                    let mut parts = body.split('.');
                    let int_part = parts.next().unwrap_or("0");
                    let frac_part = parts.next();
                    let with_commas = insert_commas(int_part);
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
}

pub fn format_number_value(prop: &Property, value: &Value) -> Option<String> {
    if !matches!(
        prop.kind,
        PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
    ) {
        return None;
    }
    let num = value.as_f64()?;
    let spec = NumberFormatSpec::from_config(&prop.config)?;
    Some(spec.format_f64(num))
}

fn format_with_commas(value: f64, decimals: usize) -> String {
    let neg = value < 0.0;
    let fixed = format!("{:.*}", decimals, value.abs());
    let mut parts = fixed.split('.');
    let int_part = parts.next().unwrap_or("0");
    let frac_part = parts.next();
    let grouped = insert_commas(int_part);
    match (neg, frac_part) {
        (true, Some(f)) => format!("-{grouped}.{f}"),
        (true, None) => format!("-{grouped}"),
        (false, Some(f)) => format!("{grouped}.{f}"),
        (false, None) => grouped,
    }
}

fn insert_commas(digits: &str) -> String {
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
}
