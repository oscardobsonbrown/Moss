pub(crate) mod donut;
pub(crate) mod horizontal_bar;
pub(crate) mod line;
pub(crate) mod number;
pub(crate) mod vertical_bar;

use super::theme::Theme;
use crate::state::State;
use moss_core::{NumberFormat, NumberFormatSpec, chart::ChartPoint};
use rune::*;

fn srgb(rgb: u32) -> Color {
    Color {
        r: rune::color::srgb_decode(((rgb >> 16) & 255) as f32 / 255.),
        g: rune::color::srgb_decode(((rgb >> 8) & 255) as f32 / 255.),
        b: rune::color::srgb_decode((rgb & 255) as f32 / 255.),
        a: 1.,
    }
}

/// Refined, high-contrast chart palette tuned for both dark and light surfaces.
pub(crate) fn palette_color(index: usize, t: Theme) -> Color {
    let dark = [
        0x3b82f6, // crisp blue
        0x34d399, // emerald
        0xf59e0b, // warm amber
        0xa78bfa, // soft violet
        0xf87171, // coral red
        0x22d3ee, // cyan
        0xf472b6, // rose
        0x94a3b8, // slate
    ];
    let light = [
        0x2563eb, // crisp blue
        0x059669, // emerald
        0xd97706, // warm amber
        0x7c3aed, // violet
        0xdc2626, // coral red
        0x0891b2, // cyan
        0xdb2777, // rose
        0x475569, // slate
    ];
    let table = if t.dark { &dark } else { &light };
    srgb(table[index % table.len()])
}

/// Semantic color for positive vs negative diverging values.
pub(crate) fn semantic_bar_color(value: f64, t: Theme) -> Color {
    if value < 0. {
        srgb(if t.dark { 0xf87171 } else { 0xdc2626 })
    } else {
        srgb(if t.dark { 0x34d399 } else { 0x059669 })
    }
}

/// Full formatted number honoring `NumberFormatSpec`.
pub(crate) fn format_value(value: Option<f64>, fmt: Option<&NumberFormatSpec>) -> String {
    value.map_or_else(
        || "—".into(),
        |v| {
            if let Some(fmt) = fmt {
                return fmt.format_f64(v);
            }
            if v.fract().abs() < 1e-9 {
                format_grouped_int(v.round() as i64)
            } else {
                format!("{v:.2}")
            }
        },
    )
}

/// Compact human-friendly number for tight axes, tooltips, and bar readouts (e.g., `$749.5k`, `$1.2M`, `46.7%`).
pub(crate) fn format_compact(value: f64, fmt: Option<&NumberFormatSpec>) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    if let Some(fmt) = fmt {
        match fmt.format {
            NumberFormat::Percent => return fmt.format_f64(value),
            NumberFormat::Currency => {
                let sign = if value < 0.0 { "-" } else { "" };
                let abs = value.abs();
                let sym = &fmt.currency_symbol;
                return if abs >= 1_000_000_000.0 {
                    format!("{sign}{sym}{:.1}B", abs / 1_000_000_000.0)
                } else if abs >= 1_000_000.0 {
                    format!("{sign}{sym}{:.1}M", abs / 1_000_000.0)
                } else if abs >= 10_000.0 {
                    format!("{sign}{sym}{:.0}k", abs / 1_000.0)
                } else if abs >= 1_000.0 {
                    format!("{sign}{sym}{:.1}k", abs / 1_000.0)
                } else if abs.fract().abs() < 0.005 {
                    format!("{sign}{sym}{:.0}", abs)
                } else {
                    format!("{sign}{sym}{:.2}", abs)
                };
            }
            NumberFormat::Plain => {}
        }
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let abs = value.abs();
    if abs >= 1_000_000_000.0 {
        format!("{sign}{:.1}B", abs / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{sign}{:.1}M", abs / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{sign}{:.0}k", abs / 1_000.0)
    } else if abs >= 1_000.0 {
        format!("{sign}{:.1}k", abs / 1_000.0)
    } else if abs.fract().abs() < 0.005 {
        format!("{sign}{:.0}", abs)
    } else {
        format!("{sign}{:.1}", abs)
    }
}

fn format_grouped_int(v: i64) -> String {
    let neg = v < 0;
    let digits = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        let rem = digits.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Prettify ISO date/month bucket labels (`"2026-10"` -> `"Oct 26"`, `"2026-11-15"` -> `"Nov 15"`),
/// leaving arbitrary category strings untouched.
pub(crate) fn format_category_label(raw: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let bytes = raw.as_bytes();
    if bytes.len() == 7 && bytes[4] == b'-' {
        if let (Ok(year), Ok(month)) = (raw[0..4].parse::<u32>(), raw[5..7].parse::<usize>()) {
            if (1..=12).contains(&month) {
                return format!("{} '{:02}", MONTHS[month - 1], year % 100);
            }
        }
    }
    if bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        if let (Ok(month), Ok(day)) = (raw[5..7].parse::<usize>(), raw[8..10].parse::<u32>()) {
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                return format!("{} {}", MONTHS[month - 1], day);
            }
        }
    }
    raw.to_owned()
}

pub(crate) fn point_label(p: &ChartPoint) -> String {
    let cat = format_category_label(&p.category);
    match &p.series {
        Some(series) => format!("{cat} · {series}"),
        None => cat,
    }
}

pub(crate) fn point_hit(
    element: El,
    index: usize,
    label: String,
    interactive: bool,
    t: Theme,
) -> El {
    if !interactive {
        return element;
    }
    element
        .role("button")
        .label(label)
        .focusable(true)
        .hover(t.hover)
        .on_hover_change(move |s: &mut State, inside, _| {
            s.database_views.chart.hovered = inside.then_some(index);
        })
        .on_press(move |s: &mut State| s.open_chart_category(index))
}

/// Crisp numeric label style using Geist Sans (or workspace font) with tight legible line height.
pub(crate) fn metric_style(size: f32, weight: f32, t: Theme) -> TextStyle {
    TextStyle::new(size * t.text_scale, weight)
        .family(t.family)
        .lh((size * 1.25).round() * t.text_scale)
}
