use super::{
    ChartRenderStyle, format_compact, format_value, metric_style, palette_color_for, point_hit,
    point_label, semantic_bar_color,
};
use crate::ui::theme::Theme;
use moss_core::{chart::ChartProjection, graph::GraphPalette};
use rune::*;

const ROW_PX: f32 = 4.;
const TRACK_RADIUS: f32 = 4.;
const MIN_NONZERO_BAR_W: f32 = 4.;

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
    let mut has_neg = false;
    let mut has_pos = false;
    let mut max_abs = 0f64;
    for p in &data.points {
        if let Some(v) = p.value.filter(|v| v.is_finite()) {
            if v < 0. {
                has_neg = true;
            } else if v > 0. {
                has_pos = true;
            }
            max_abs = max_abs.max(v.abs());
        }
    }
    let max_abs = max_abs.max(1e-9);

    let w = width.max(180.);
    let n = data.points.len().max(1) as f32;
    let per_row = height / n;
    let row_gap = (per_row * 0.20).clamp(3., 12.);
    let row_h = (per_row - row_gap).clamp(18., 34.);
    let bar_h = (row_h * 0.50).clamp(8., 16.);
    let font_size = if row_h >= 30. && w >= 420. {
        13.5
    } else if row_h <= 20. {
        11.5
    } else {
        12.5
    };
    let col_gap = if w < 260. { 6. } else { 10. };
    let label_w = (w * 0.24).clamp(76., 200.);
    let val_w = if style.show_values {
        (w * 0.20).clamp(68., 124.)
    } else {
        0.
    };
    let overhead = ROW_PX * 2. + col_gap * if style.show_values { 2. } else { 1. };
    let min_track_w = (w - label_w - val_w - overhead).clamp(36., 60.);

    let track_bg = t.line.alpha(if t.dark { 0.35 } else { 0.45 });
    let label_style = metric_style(font_size, 450., t);
    let val_style = metric_style(font_size, 500., t).features("'tnum' 1");

    let content_h = n * row_h + (n - 1.).max(0.) * row_gap;
    let mut items = col()
        .key(format!("{prefix}-bars-horizontal"))
        .w_full()
        .grow(1.)
        .min_w(0.)
        .gap(row_gap);
    if content_h < height {
        items = items.min_h(height).justify_center();
    }

    for (i, p) in data.points.iter().enumerate() {
        let label = point_label(p);
        let raw_val = p.value.filter(|v| v.is_finite());
        let v = raw_val.unwrap_or(0.);
        let full_val = format_value(p.value, fmt);
        let display_val = if w < 460. {
            raw_val.map_or_else(|| "—".into(), |val| format_compact(val, fmt))
        } else {
            full_val.clone()
        };

        let (help_label, hit_label) = if interactive {
            (label.clone(), label)
        } else {
            (label, String::new())
        };
        let label_el = text(&help_label)
            .font(label_style)
            .color(t.text)
            .w(label_w)
            .truncate()
            .help(help_label);

        let track_el = if has_neg && has_pos {
            // Diverging mode: balanced split track around a crisp 1px center zero line.
            let mut left_half = row()
                .grow(1.)
                .min_w(0.)
                .h(bar_h)
                .justify_end()
                .fill(track_bg)
                .corners([TRACK_RADIUS, 0., 0., TRACK_RADIUS])
                .clip_corners([TRACK_RADIUS, 0., 0., TRACK_RADIUS]);
            if v < 0. {
                let ratio = (v.abs() / max_abs).clamp(0., 1.) as f32;
                left_half = left_half.child(
                    el().w_frac(ratio)
                        .min_w(MIN_NONZERO_BAR_W)
                        .h_full()
                        .fill(if style.palette == GraphPalette::Default {
                            semantic_bar_color(v, t)
                        } else {
                            palette_color_for(i, style.palette, t)
                        })
                        .corners([TRACK_RADIUS, 0., 0., TRACK_RADIUS]),
                );
            }

            let zero_line = el().w(1.).h(bar_h + 6.).fill(t.line);

            let mut right_half = row()
                .grow(1.)
                .min_w(0.)
                .h(bar_h)
                .justify_start()
                .fill(track_bg)
                .corners([0., TRACK_RADIUS, TRACK_RADIUS, 0.])
                .clip_corners([0., TRACK_RADIUS, TRACK_RADIUS, 0.]);
            if v > 0. {
                let ratio = (v / max_abs).clamp(0., 1.) as f32;
                right_half = right_half.child(
                    el().w_frac(ratio)
                        .min_w(MIN_NONZERO_BAR_W)
                        .h_full()
                        .fill(if style.palette == GraphPalette::Default {
                            semantic_bar_color(v, t)
                        } else {
                            palette_color_for(i, style.palette, t)
                        })
                        .corners([0., TRACK_RADIUS, TRACK_RADIUS, 0.]),
                );
            }

            row()
                .grow(1.)
                .min_w(min_track_w)
                .h(bar_h + 6.)
                .center_y()
                .child(left_half)
                .child(zero_line)
                .child(right_half)
        } else if has_neg {
            // All-negative mode: full-width right-aligned bars growing leftward in coral.
            let mut track = row()
                .grow(1.)
                .min_w(min_track_w)
                .h(bar_h)
                .justify_end()
                .fill(track_bg)
                .radius(TRACK_RADIUS)
                .clip_rounded(TRACK_RADIUS);
            if v < 0. {
                let ratio = (v.abs() / max_abs).clamp(0., 1.) as f32;
                track = track.child(
                    el().w_frac(ratio)
                        .min_w(MIN_NONZERO_BAR_W)
                        .h_full()
                        .fill(if style.palette == GraphPalette::Default {
                            semantic_bar_color(v, t)
                        } else {
                            palette_color_for(i, style.palette, t)
                        })
                        .radius(TRACK_RADIUS),
                );
            }
            track
        } else {
            // Standard all-positive mode: full-width left-aligned pill bars with zero center gap.
            let mut track = row()
                .grow(1.)
                .min_w(min_track_w)
                .h(bar_h)
                .justify_start()
                .fill(track_bg)
                .radius(TRACK_RADIUS)
                .clip_rounded(TRACK_RADIUS);
            if v > 0. {
                let ratio = (v / max_abs).clamp(0., 1.) as f32;
                track = track.child(
                    el().w_frac(ratio)
                        .min_w(MIN_NONZERO_BAR_W)
                        .h_full()
                        .fill(palette_color_for(i, style.palette, t))
                        .radius(TRACK_RADIUS),
                );
            }
            track
        };

        let val_el = row()
            .w(val_w)
            .justify_end()
            .center_y()
            .help(full_val)
            .child(
                text(display_val)
                    .font(val_style)
                    .color(t.muted)
                    .max_w(val_w)
                    .truncate(),
            );

        let mut bar_row = row()
            .key(format!("{prefix}-point-{i}"))
            .w_full()
            .min_w(0.)
            .h(row_h)
            .px(ROW_PX)
            .radius(5.)
            .gap(col_gap)
            .center_y()
            .hover(t.hover)
            .child(label_el)
            .child(track_el);
        if style.show_values {
            bar_row = bar_row.child(val_el);
        }

        items = items.child(point_hit(bar_row, i, hit_label, interactive, t));
    }

    items
}
