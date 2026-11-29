use super::{
    ChartRenderStyle, format_compact, format_value, metric_style, palette_swatch, point_hit,
    semantic_bar_color,
};
use crate::ui::theme::Theme;
use moss_core::{chart::ChartProjection, graph::GraphPalette};
use rune::*;

const FONT_TIERS: [f32; 9] = [56., 48., 40., 34., 30., 26., 22., 19., 17.];
const MIN_FONT_SIZE: f32 = 17.;
const CHAR_WIDTH_FACTOR: f32 = 0.62;
const COMPACT_FALLBACK_WIDTH: f32 = 155.;

fn fit_font_size(label: &str, avail_w: f32, max_size: f32, text_scale: f32) -> Option<f32> {
    let len = if label.is_ascii() {
        label.len()
    } else {
        label.chars().count()
    };
    let chars = len.max(1) as f32;
    FONT_TIERS
        .into_iter()
        .filter(|&size| size <= max_size)
        .find(|&size| CHAR_WIDTH_FACTOR * size * text_scale * chars <= avail_w)
}

pub(crate) fn render(
    data: &ChartProjection,
    t: Theme,
    width: f32,
    height: f32,
    prefix: &str,
    interactive: bool,
    style: ChartRenderStyle,
) -> El {
    let fmt = data.value_format.as_ref();
    let raw_value = data.points.first().and_then(|p| p.value);
    let full_label = format_value(raw_value, fmt);

    let pad_x = if width < 180. { 6. } else { 12. };
    let avail_w = (width - pad_x * 2.).max(32.);
    let text_scale = if t.text_scale > 0. { t.text_scale } else { 1. };
    let max_size = (height * 0.42).clamp(22., 56.);

    let (display_label, font_size, compacted) =
        if let Some(size) = fit_font_size(&full_label, avail_w, max_size, text_scale) {
            (full_label.clone(), size, false)
        } else if let Some(v) = raw_value.filter(|_| width < COMPACT_FALLBACK_WIDTH) {
            let compact = format_compact(v, fmt);
            let compact_max = max_size.min(26.);
            let size =
                fit_font_size(&compact, avail_w, compact_max, text_scale).unwrap_or(MIN_FONT_SIZE);
            (compact, size, true)
        } else {
            (full_label.clone(), MIN_FONT_SIZE, false)
        };

    let value_color = match raw_value {
        Some(v) if v < 0.0 && style.palette == GraphPalette::Default => semantic_bar_color(v, t),
        Some(_)
            if !matches!(
                style.palette,
                GraphPalette::Default | GraphPalette::Monochrome
            ) =>
        {
            palette_swatch(style.palette, t)
        }
        Some(_) => t.text,
        None => t.muted,
    };

    let mut style = metric_style(font_size, 600., t).features("'tnum' 1");
    if font_size >= 22. {
        style = style.tracking(-0.015 * font_size);
    }

    let mut value_el = rune::text(display_label)
        .font(style)
        .color(value_color)
        .max_w(avail_w)
        .min_w(0.)
        .truncate();
    value_el = if compacted {
        value_el.help(full_label)
    } else {
        value_el.help_when_truncated(full_label)
    };

    let mut card = col()
        .key(format!("{prefix}-number"))
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(height.min(72.))
        .radius(6.)
        .px(pad_x)
        .center();

    if height >= 60. {
        card = card.pb(6.);
    } else {
        card = card.py(4.);
    }

    point_hit(card.child(value_el), 0, "Total".into(), interactive, t)
}
