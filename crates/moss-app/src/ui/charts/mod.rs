pub(crate) mod donut;
pub(crate) mod horizontal_bar;
pub(crate) mod line;
pub(crate) mod number;
pub(crate) mod vertical_bar;

use super::theme::Theme;
use crate::state::State;
use moss_core::{NumberFormat, NumberFormatSpec, chart::ChartPoint, graph::GraphPalette};
use rune::*;
use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartRenderStyle {
    pub palette: GraphPalette,
    pub show_legend: bool,
    pub show_values: bool,
}

impl Default for ChartRenderStyle {
    fn default() -> Self {
        Self {
            palette: GraphPalette::Default,
            show_legend: true,
            show_values: true,
        }
    }
}

fn srgb(rgb: u32) -> Color {
    Color {
        r: rune::color::srgb_decode(((rgb >> 16) & 255) as f32 / 255.),
        g: rune::color::srgb_decode(((rgb >> 8) & 255) as f32 / 255.),
        b: rune::color::srgb_decode((rgb & 255) as f32 / 255.),
        a: 1.,
    }
}

struct ChartPalette {
    dark: [Color; 8],
    light: [Color; 8],
    blue_dark: [Color; 5],
    blue_light: [Color; 5],
    emerald_dark: [Color; 5],
    emerald_light: [Color; 5],
    amber_dark: [Color; 5],
    amber_light: [Color; 5],
    violet_dark: [Color; 5],
    violet_light: [Color; 5],
    coral_dark: [Color; 5],
    coral_light: [Color; 5],
    mono_dark: [Color; 5],
    mono_light: [Color; 5],
}

static PALETTE: OnceLock<ChartPalette> = OnceLock::new();

#[inline]
fn palette() -> &'static ChartPalette {
    PALETTE.get_or_init(|| ChartPalette {
        dark: [
            srgb(0x3b82f6), // crisp blue
            srgb(0x34d399), // emerald
            srgb(0xf59e0b), // warm amber
            srgb(0xa78bfa), // soft violet
            srgb(0xf87171), // coral red
            srgb(0x22d3ee), // cyan
            srgb(0xf472b6), // rose
            srgb(0x94a3b8), // slate
        ],
        light: [
            srgb(0x2563eb), // crisp blue
            srgb(0x059669), // emerald
            srgb(0xd97706), // warm amber
            srgb(0x7c3aed), // violet
            srgb(0xdc2626), // coral red
            srgb(0x0891b2), // cyan
            srgb(0xdb2777), // rose
            srgb(0x475569), // slate
        ],
        blue_dark: [
            srgb(0x60a5fa),
            srgb(0x3b82f6),
            srgb(0x38bdf8),
            srgb(0x818cf8),
            srgb(0x22d3ee),
        ],
        blue_light: [
            srgb(0x2563eb),
            srgb(0x1d4ed8),
            srgb(0x0284c7),
            srgb(0x4f46e5),
            srgb(0x0891b2),
        ],
        emerald_dark: [
            srgb(0x34d399),
            srgb(0x10b981),
            srgb(0x2dd4bf),
            srgb(0x4ade80),
            srgb(0x6ee7b7),
        ],
        emerald_light: [
            srgb(0x059669),
            srgb(0x047857),
            srgb(0x0d9488),
            srgb(0x16a34a),
            srgb(0x10b981),
        ],
        amber_dark: [
            srgb(0xfbbf24),
            srgb(0xf59e0b),
            srgb(0xfb923c),
            srgb(0xfacc15),
            srgb(0xfcd34d),
        ],
        amber_light: [
            srgb(0xd97706),
            srgb(0xb45309),
            srgb(0xea580c),
            srgb(0xca8a04),
            srgb(0xf59e0b),
        ],
        violet_dark: [
            srgb(0xa78bfa),
            srgb(0x8b5cf6),
            srgb(0xc084fc),
            srgb(0xf472b6),
            srgb(0x818cf8),
        ],
        violet_light: [
            srgb(0x7c3aed),
            srgb(0x6d28d9),
            srgb(0x9333ea),
            srgb(0xdb2777),
            srgb(0x4f46e5),
        ],
        coral_dark: [
            srgb(0xf87171),
            srgb(0xfb7185),
            srgb(0xfb923c),
            srgb(0xf472b6),
            srgb(0xfca5a5),
        ],
        coral_light: [
            srgb(0xdc2626),
            srgb(0xe11d48),
            srgb(0xea580c),
            srgb(0xdb2777),
            srgb(0xef4444),
        ],
        mono_dark: [
            srgb(0xe2e8f0),
            srgb(0x94a3b8),
            srgb(0x64748b),
            srgb(0xcbd5e1),
            srgb(0x475569),
        ],
        mono_light: [
            srgb(0x1e293b),
            srgb(0x475569),
            srgb(0x64748b),
            srgb(0x334155),
            srgb(0x94a3b8),
        ],
    })
}

/// Refined, high-contrast chart palette tuned for both dark and light surfaces.
#[inline]
pub(crate) fn palette_color_for(index: usize, choice: GraphPalette, t: Theme) -> Color {
    let p = palette();
    let table: &[Color] = match (choice, t.dark) {
        (GraphPalette::Default, true) => &p.dark,
        (GraphPalette::Default, false) => &p.light,
        (GraphPalette::Blue, true) => &p.blue_dark,
        (GraphPalette::Blue, false) => &p.blue_light,
        (GraphPalette::Emerald, true) => &p.emerald_dark,
        (GraphPalette::Emerald, false) => &p.emerald_light,
        (GraphPalette::Amber, true) => &p.amber_dark,
        (GraphPalette::Amber, false) => &p.amber_light,
        (GraphPalette::Violet, true) => &p.violet_dark,
        (GraphPalette::Violet, false) => &p.violet_light,
        (GraphPalette::Coral, true) => &p.coral_dark,
        (GraphPalette::Coral, false) => &p.coral_light,
        (GraphPalette::Monochrome, true) => &p.mono_dark,
        (GraphPalette::Monochrome, false) => &p.mono_light,
    };
    table[index % table.len()]
}

#[inline]
pub(crate) fn palette_swatch(choice: GraphPalette, t: Theme) -> Color {
    palette_color_for(0, choice, t)
}

/// Semantic color for positive vs negative diverging values.
#[inline]
pub(crate) fn semantic_bar_color(value: f64, t: Theme) -> Color {
    let p = palette();
    let table = if t.dark { &p.dark } else { &p.light };
    if value < 0. { table[4] } else { table[1] }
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
                let mut out = String::with_capacity(sym.len() + 12);
                if abs >= 1_000_000_000.0 {
                    let _ = write!(out, "{sign}{sym}{:.1}B", abs / 1_000_000_000.0);
                } else if abs >= 1_000_000.0 {
                    let _ = write!(out, "{sign}{sym}{:.1}M", abs / 1_000_000.0);
                } else if abs >= 10_000.0 {
                    let _ = write!(out, "{sign}{sym}{:.0}k", abs / 1_000.0);
                } else if abs >= 1_000.0 {
                    let _ = write!(out, "{sign}{sym}{:.1}k", abs / 1_000.0);
                } else if abs.fract().abs() < 0.005 {
                    let _ = write!(out, "{sign}{sym}{:.0}", abs);
                } else {
                    let _ = write!(out, "{sign}{sym}{:.2}", abs);
                }
                return out;
            }
            NumberFormat::Plain => {}
        }
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let abs = value.abs();
    let mut out = String::with_capacity(12);
    if abs >= 1_000_000_000.0 {
        let _ = write!(out, "{sign}{:.1}B", abs / 1_000_000_000.0);
    } else if abs >= 1_000_000.0 {
        let _ = write!(out, "{sign}{:.1}M", abs / 1_000_000.0);
    } else if abs >= 10_000.0 {
        let _ = write!(out, "{sign}{:.0}k", abs / 1_000.0);
    } else if abs >= 1_000.0 {
        let _ = write!(out, "{sign}{:.1}k", abs / 1_000.0);
    } else if abs.fract().abs() < 0.005 {
        let _ = write!(out, "{sign}{:.0}", abs);
    } else {
        let _ = write!(out, "{sign}{:.1}", abs);
    }
    out
}

fn format_grouped_int(v: i64) -> String {
    let neg = v < 0;
    let mut n = v.unsigned_abs();
    let mut buf = [0u8; 27];
    let mut pos = buf.len();
    let mut group = 0usize;
    loop {
        if group == 3 {
            pos -= 1;
            buf[pos] = b',';
            group = 0;
        }
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
        group += 1;
        if n == 0 {
            break;
        }
    }
    if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    std::str::from_utf8(&buf[pos..])
        .unwrap_or_default()
        .to_owned()
}

#[inline]
fn parse_2_ascii(a: u8, b: u8) -> Option<usize> {
    if a.is_ascii_digit() && b.is_ascii_digit() {
        Some(((a - b'0') as usize) * 10 + (b - b'0') as usize)
    } else {
        None
    }
}

/// Prettify ISO date/month bucket labels (`"2026-10"` -> `"Oct 26"`, `"2026-11-15"` -> `"Nov 15"`),
/// leaving arbitrary category strings untouched.
pub(crate) fn format_category_label(raw: &str) -> Cow<'_, str> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let bytes = raw.as_bytes();
    if bytes.len() == 7 && bytes[4] == b'-' {
        if let (Some(_), Some(yy), Some(month)) = (
            parse_2_ascii(bytes[0], bytes[1]),
            parse_2_ascii(bytes[2], bytes[3]),
            parse_2_ascii(bytes[5], bytes[6]),
        ) {
            if (1..=12).contains(&month) {
                return Cow::Owned(format!("{} '{:02}", MONTHS[month - 1], yy));
            }
        }
    }
    if bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        if let (Some(month), Some(day)) = (
            parse_2_ascii(bytes[5], bytes[6]),
            parse_2_ascii(bytes[8], bytes[9]),
        ) {
            if (1..=12).contains(&month) && (1..=31).contains(&day) {
                return Cow::Owned(format!("{} {}", MONTHS[month - 1], day));
            }
        }
    }
    Cow::Borrowed(raw)
}

pub(crate) fn point_label(p: &ChartPoint) -> String {
    let cat = format_category_label(&p.category);
    match &p.series {
        Some(series) => format!("{cat} · {series}"),
        None => cat.into_owned(),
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
