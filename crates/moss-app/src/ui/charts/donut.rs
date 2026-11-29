use super::{
    ChartRenderStyle, format_compact, format_value, metric_style, palette_color_for, point_hit,
    point_label,
};
use crate::ui::theme::Theme;
use moss_core::chart::ChartProjection;
use rune::*;
use std::f32::consts::{FRAC_PI_2, TAU};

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
    let mut sum = 0.0_f64;
    let mut positive_count = 0usize;
    for p in &data.points {
        if let Some(v) = p.value {
            if v < 0. {
                return t
                    .label("Donut charts require non-negative values.", t.error)
                    .wrap();
            }
            sum += v;
            if v > 0. {
                positive_count += 1;
            }
        }
    }
    if sum <= 0. {
        return t.label("No positive values to display.", t.muted);
    }

    let aspect = width / height.max(1.);
    let compact_h = height < 115.;
    let stacked = !compact_h && (width < 300. || (aspect < 0.95 && height >= 200.));
    let gap = if stacked {
        (height * 0.04).clamp(10., 20.)
    } else {
        (width * 0.045).clamp(16., 44.)
    };
    let ring_size = if !style.show_legend {
        (height - 12.).clamp(64., 296.).min((width - 24.).max(64.))
    } else if compact_h {
        (height - 8.).clamp(56., 104.).min((width * 0.36).max(56.))
    } else if stacked {
        let max_by_h = (height * 0.56).clamp(96., 230.);
        max_by_h.min((width - 24.).max(96.))
    } else {
        let max_by_h = (height - 16.).clamp(112., 296.);
        let max_by_w = (width * 0.44).max(112.);
        max_by_h.min(max_by_w)
    };
    let cx = ring_size * 0.5;
    let cy = ring_size * 0.5;
    let r_out = ring_size * 0.46;
    let r_in = ring_size * 0.30;

    let gap_rad = if positive_count >= 2 { 0.028_f32 } else { 0. };

    let mut shape = Shape::new().view_box(ring_size, ring_size);
    let mut cursor = -FRAC_PI_2;
    for (i, p) in data.points.iter().enumerate() {
        let v = p.value.unwrap_or(0.);
        if v <= 0. {
            continue;
        }
        let raw_sweep = ((v / sum) as f32 * TAU).clamp(0., TAU);
        let half_gap = (gap_rad * 0.5).min(raw_sweep * 0.25);
        let a0 = cursor + half_gap;
        let a1 = cursor + raw_sweep - half_gap;
        cursor += raw_sweep;

        let sweep = a1 - a0;
        if sweep <= 1e-4 {
            continue;
        }
        let color = palette_color_for(i, style.palette, t);
        if sweep >= TAU - 0.05 {
            // Split near-full rings into two simple ~180° annular polygons so the polygon never
            // self-touches; overlap the internal seam slightly to prevent an AA hairline.
            let seam_overlap = 0.008_f32;
            let mid = a0 + sweep * 0.5;
            if positive_count == 1 {
                shape = shape
                    .fill(
                        annular_sector_polygon(
                            cx,
                            cy,
                            r_out,
                            r_in,
                            a0 - seam_overlap,
                            mid + seam_overlap,
                        ),
                        color,
                    )
                    .fill(
                        annular_sector_polygon(
                            cx,
                            cy,
                            r_out,
                            r_in,
                            mid - seam_overlap,
                            a1 + seam_overlap,
                        ),
                        color,
                    );
            } else {
                shape = shape
                    .fill(
                        annular_sector_polygon(cx, cy, r_out, r_in, a0, mid + seam_overlap),
                        color,
                    )
                    .fill(
                        annular_sector_polygon(cx, cy, r_out, r_in, mid - seam_overlap, a1),
                        color,
                    );
            }
        } else {
            shape = shape.fill(annular_sector_polygon(cx, cy, r_out, r_in, a0, a1), color);
        }
    }

    let total_compact = format_compact(sum, fmt);
    let total_full = format_value(Some(sum), fmt);
    let total_font_size = if ring_size >= 240. && total_compact.len() <= 7 {
        22.
    } else if ring_size >= 190. && total_compact.len() <= 7 {
        19.
    } else if ring_size >= 150. && total_compact.len() <= 7 {
        16.
    } else if ring_size >= 120. && total_compact.len() <= 8 {
        14.
    } else {
        12.
    };
    let caption_size = if ring_size >= 210. {
        12.
    } else if ring_size >= 130. {
        10.5
    } else {
        9.5
    };
    let hole_max_w = (r_in * 1.75).max(36.);

    let mut center_col = col().items_center().gap(1.).max_w(hole_max_w).child(
        text(total_compact)
            .font(metric_style(total_font_size, 600., t).features("'tnum' 1"))
            .color(t.text)
            .max_w(hole_max_w)
            .truncate(),
    );
    if ring_size >= 84. {
        center_col = center_col.child(
            text("Total")
                .font(metric_style(caption_size, 400., t))
                .color(t.muted),
        );
    }

    let mut ring = el()
        .key(format!("{prefix}-donut-ring"))
        .size(ring_size, ring_size)
        .center()
        .shape(shape)
        .help(total_full);
    if style.show_values {
        ring = ring.child(center_col);
    }
    if !style.show_legend {
        return row()
            .key(format!("{prefix}-donut"))
            .w_full()
            .grow(1.)
            .min_w(0.)
            .min_h(height)
            .center()
            .child(ring);
    }

    let max_legend_w = if stacked {
        width.min(380.)
    } else {
        (width - ring_size - gap).max(0.).min(380.)
    };
    let use_compact = max_legend_w < 230.;
    let legend_font = if ring_size >= 220. {
        13.5
    } else if compact_h {
        11.5
    } else {
        12.5
    };
    let legend_gap = if compact_h || data.points.len() > 6 {
        2.
    } else if ring_size >= 220. {
        7.
    } else {
        5.
    };
    let pct_col_w = (34. * t.text_scale).ceil();

    let mut legend = col().gap(legend_gap).min_w(0.);
    legend = if stacked {
        legend.w_full().max_w(max_legend_w)
    } else {
        legend.grow(1.).max_w(max_legend_w)
    };

    let label_style = metric_style(legend_font, 400., t);
    let val_style = metric_style(legend_font, 500., t).features("'tnum' 1");
    let pct_style = metric_style((legend_font - 1.).max(10.5), 400., t).features("'tnum' 1");
    let row_py = if compact_h { 1. } else { 2. };

    for (i, p) in data.points.iter().enumerate() {
        let v = p.value.unwrap_or(0.);
        let label = point_label(p);
        let full_val = format_value(p.value, fmt);
        let share_text = format_share(v, sum);
        let tooltip = format!("{label}: {full_val} ({share_text})");
        let display_val = match p.value {
            Some(val) if use_compact => format_compact(val, fmt),
            _ => full_val,
        };
        let (text_label, hit_label) = if interactive {
            (label.clone(), label)
        } else {
            (label, String::new())
        };

        let mut item = row()
            .key(format!("{prefix}-point-{i}"))
            .w_full()
            .min_w(0.)
            .gap(8.)
            .px(4.)
            .py(row_py)
            .radius(4.)
            .center_y()
            .help(tooltip)
            .child(
                el().size(8., 8.)
                    .fill(palette_color_for(i, style.palette, t))
                    .radius(4.),
            )
            .child(
                text(text_label)
                    .font(label_style)
                    .color(t.text)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            );
        if style.show_values {
            item = item.child(
                row()
                    .gap(6.)
                    .center_y()
                    .child(text(display_val).font(val_style).color(t.text))
                    .child(
                        row()
                            .w(pct_col_w)
                            .justify_end()
                            .child(text(share_text).font(pct_style).color(t.muted)),
                    ),
            );
        }

        legend = legend.child(point_hit(item, i, hit_label, interactive, t));
    }

    if stacked {
        col()
            .key(format!("{prefix}-donut"))
            .w_full()
            .grow(1.)
            .min_w(0.)
            .min_h(height)
            .gap(gap)
            .center()
            .child(ring)
            .child(legend)
    } else {
        row()
            .key(format!("{prefix}-donut"))
            .w_full()
            .grow(1.)
            .min_w(0.)
            .min_h(height)
            .gap(gap)
            .center()
            .child(ring)
            .child(legend)
    }
}

fn annular_sector_polygon(
    cx: f32,
    cy: f32,
    r_out: f32,
    r_in: f32,
    a0: f32,
    a1: f32,
) -> Vec<[f32; 2]> {
    let sweep = (a1 - a0).max(0.);
    let steps = ((sweep / 0.05).ceil() as usize).max(6);
    let total = (steps + 1) * 2;
    let mut poly = vec![[0.0_f32; 2]; total];
    let inv_steps = 1.0 / steps as f32;
    for s in 0..=steps {
        let a = a0 + sweep * (s as f32 * inv_steps);
        let (sin, cos) = a.sin_cos();
        poly[s] = [cx + r_out * cos, cy + r_out * sin];
        poly[total - 1 - s] = [cx + r_in * cos, cy + r_in * sin];
    }
    poly
}

fn format_share(value: f64, sum: f64) -> String {
    if value <= 0. || sum <= 0. {
        return "0%".into();
    }
    let pct = (value / sum) * 100.;
    if pct < 0.5 {
        "<1%".into()
    } else {
        format!("{}%", pct.round().min(100.) as u32)
    }
}
