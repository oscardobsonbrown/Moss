use super::{
    ChartRenderStyle, format_category_label, format_compact, format_value, metric_style,
    palette_color_for, point_hit, point_label, semantic_bar_color,
};
use crate::ui::theme::Theme;
use moss_core::{
    chart::{ChartPoint, ChartProjection},
    graph::GraphPalette,
};
use rune::*;

const Y_AXIS_W: f32 = 52.;
const Y_AXIS_GAP: f32 = 4.;

struct YScale {
    min: f64,
    max: f64,
    ticks: Vec<f64>,
}

fn nice_step(rough: f64) -> f64 {
    if !rough.is_finite() || rough <= 0.0 {
        return 1.0;
    }
    let exp = rough.log10().floor();
    let mag = 10f64.powf(exp);
    let frac = rough / mag;
    let nice = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 2.5 {
        2.5
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

fn compute_y_scale(data_min: f64, data_max: f64, has_finite: bool, plot_h: f32) -> YScale {
    let (raw_min, raw_max) = if !has_finite {
        (0.0, 1.0)
    } else if data_min >= 0.0 {
        (0.0, (data_max * 1.15).max(1.0))
    } else if data_max <= 0.0 {
        ((data_min * 1.15).min(-1.0), 0.0)
    } else {
        (data_min * 1.15, data_max * 1.15)
    };

    let max_intervals: i64 = if plot_h < 95. {
        2
    } else if plot_h < 150. {
        3
    } else if plot_h < 250. {
        4
    } else {
        5
    };
    let raw_span = (raw_max - raw_min).max(1e-9);
    let mut step = nice_step(raw_span / max_intervals as f64);

    let mut min_idx = if raw_min < 0.0 {
        (raw_min / step).floor() as i64
    } else {
        0
    };
    let mut max_idx = if raw_max > 0.0 {
        (raw_max / step).ceil() as i64
    } else {
        0
    };

    for _ in 0..8 {
        if max_idx - min_idx <= max_intervals {
            break;
        }
        step = nice_step(step * 1.05);
        min_idx = if raw_min < 0.0 {
            (raw_min / step).floor() as i64
        } else {
            0
        };
        max_idx = if raw_max > 0.0 {
            (raw_max / step).ceil() as i64
        } else {
            0
        };
    }

    if max_idx == min_idx {
        max_idx = 1;
    }

    let min = if min_idx == 0 {
        0.0
    } else {
        min_idx as f64 * step
    };
    let max = if max_idx == 0 {
        0.0
    } else {
        max_idx as f64 * step
    };
    let ticks = (min_idx..=max_idx)
        .rev()
        .map(|k| if k == 0 { 0.0 } else { k as f64 * step })
        .collect();

    YScale { min, max, ticks }
}

fn is_negative_series_name(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "expense",
        "expenses",
        "debt",
        "debts",
        "liability",
        "liabilities",
        "outflow",
        "outflows",
        "spending",
        "spend",
        "cost",
        "costs",
        "loss",
        "losses",
    ];
    let trimmed = name.trim();
    NAMES.iter().any(|n| trimmed.eq_ignore_ascii_case(n))
}

fn is_positive_series_name(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "income", "incomes", "asset", "assets", "inflow", "inflows", "revenue", "revenues",
        "profit", "profits", "savings", "gain", "gains",
    ];
    let trimmed = name.trim();
    NAMES.iter().any(|n| trimmed.eq_ignore_ascii_case(n))
}

fn resolve_series_colors(
    series: &[Option<&str>],
    has_neg: &[bool],
    has_pos: &[bool],
    palette: GraphPalette,
    t: Theme,
) -> Vec<Color> {
    let any_neg_series = series
        .iter()
        .enumerate()
        .any(|(i, s)| s.is_some_and(is_negative_series_name) || (has_neg[i] && !has_pos[i]));

    series
        .iter()
        .enumerate()
        .map(|(s_idx, s_name)| {
            if palette != GraphPalette::Default {
                return palette_color_for(s_idx, palette, t);
            }
            if let Some(name) = s_name {
                if is_negative_series_name(name) {
                    return semantic_bar_color(-1.0, t);
                }
                if is_positive_series_name(name) {
                    return semantic_bar_color(1.0, t);
                }
            }
            if has_neg[s_idx] && !has_pos[s_idx] {
                semantic_bar_color(-1.0, t)
            } else if any_neg_series && has_pos[s_idx] && !has_neg[s_idx] {
                semantic_bar_color(1.0, t)
            } else {
                palette_color_for(s_idx, palette, t)
            }
        })
        .collect()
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
    let root_key = format!("{prefix}-bars-vertical");
    if data.points.is_empty() {
        return col().key(root_key).w_full();
    }

    let fmt = data.value_format.as_ref();

    // Collect distinct categories and series in stable first-appearance order, recording indices.
    let mut categories: Vec<&str> = Vec::new();
    let mut cat_index_map: Option<std::collections::HashMap<&str, usize>> = (data.points.len()
        > 16)
        .then(|| std::collections::HashMap::with_capacity(data.points.len()));
    let mut series: Vec<Option<&str>> = Vec::new();
    let mut series_has_neg: Vec<bool> = Vec::new();
    let mut series_has_pos: Vec<bool> = Vec::new();
    let mut point_slots: Vec<(usize, usize)> = Vec::with_capacity(data.points.len());
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    let mut has_finite = false;

    for p in &data.points {
        let cat = p.category.as_str();
        let c_idx = if let Some(map) = &mut cat_index_map {
            *map.entry(cat).or_insert_with(|| {
                let idx = categories.len();
                categories.push(cat);
                idx
            })
        } else if let Some(idx) = categories.iter().position(|c| *c == cat) {
            idx
        } else {
            let idx = categories.len();
            categories.push(cat);
            idx
        };
        let ser = p.series.as_deref();
        let s_idx = if let Some(idx) = series.iter().position(|s| *s == ser) {
            idx
        } else {
            let idx = series.len();
            series.push(ser);
            series_has_neg.push(false);
            series_has_pos.push(false);
            idx
        };
        point_slots.push((c_idx, s_idx));
        if let Some(v) = p.value.filter(|v| v.is_finite()) {
            data_min = data_min.min(v);
            data_max = data_max.max(v);
            has_finite = true;
            if v < 0.0 {
                series_has_neg[s_idx] = true;
            } else if v > 0.0 {
                series_has_pos[s_idx] = true;
            }
        }
    }

    let has_named_series = series.iter().any(Option::is_some);
    let series_colors =
        resolve_series_colors(&series, &series_has_neg, &series_has_pos, style.palette, t);
    let show_legend = style.show_legend && has_named_series && height >= 115.;
    let legend_h = if show_legend { 24. } else { 0. };
    let x_lh = (11.5 * 1.25_f32).round() * t.text_scale;
    let x_axis_h = x_lh + 2.;
    let plot_w = (width - (Y_AXIS_W + Y_AXIS_GAP)).max(120.);
    let plot_h = (height - legend_h - x_axis_h - 10.).max(44.);

    let y_scale = compute_y_scale(data_min, data_max, has_finite, plot_h);
    let y_span = (y_scale.max - y_scale.min).max(1e-9);
    let val_to_y =
        |v: f64| -> f32 { (((y_scale.max - v) / y_span) as f32 * plot_h).clamp(0., plot_h) };
    let zero_y = val_to_y(0.0);

    let n_cats = categories.len().max(1);
    let n_series = series.len().max(1);

    let min_bar_gap = if n_series > 1 { 3. } else { 0. };
    let min_cat_w = n_series as f32 * 10. + (n_series.saturating_sub(1) as f32) * min_bar_gap + 10.;
    let content_w = plot_w.max(n_cats as f32 * min_cat_w);
    let cat_w = content_w / n_cats as f32;
    let slot_w = content_w / (n_cats * n_series) as f32;
    let max_bar_w = (plot_w * 0.14).clamp(32., 68.);
    let bar_w = (slot_w * 0.58).clamp(10., max_bar_w);
    let bar_gap = if n_series > 1 {
        let max_cluster_w = (cat_w - 8.).max(n_series as f32 * bar_w);
        let max_gap = ((max_cluster_w - n_series as f32 * bar_w) / (n_series - 1) as f32).max(2.);
        (cat_w * 0.08).clamp(3., 12.).min(max_gap)
    } else {
        0.
    };
    let cluster_w = n_series as f32 * bar_w + (n_series.saturating_sub(1) as f32) * bar_gap;
    let bar_pitch = if n_series > 1 { bar_w + bar_gap } else { cat_w };
    let show_inline_labels = style.show_values && slot_w >= 54. && bar_pitch >= 44.;
    let hit_w = if n_series > 1 {
        (bar_w + 4.).min((bar_pitch - 1.).max(bar_w))
    } else {
        (bar_w + 10.).min((cat_w - 4.).max(bar_w))
    };
    let inline_label_w = if n_series > 1 {
        (bar_pitch - 2.).max(bar_w)
    } else {
        (cat_w - 6.).clamp(bar_w, 72.)
    };

    // Group points by (category_index, series_index), preserving original point index.
    let mut cells: Vec<Vec<(usize, &ChartPoint)>> = vec![Vec::new(); n_cats * n_series];
    for (point_index, (p, &(c_idx, s_idx))) in data.points.iter().zip(&point_slots).enumerate() {
        cells[c_idx * n_series + s_idx].push((point_index, p));
    }

    // Build gridlines + stronger zero baseline behind bars.
    let mut grid = Shape::new().view_box(content_w, plot_h);
    let grid_line_color = t.line.alpha(0.35);
    for &tick in &y_scale.ticks {
        if tick == 0.0 {
            continue;
        }
        let gy = val_to_y(tick).clamp(0.5, (plot_h - 0.5).max(0.5));
        grid = grid.line(
            [0., gy],
            [content_w, gy],
            1.,
            LineCap::Butt,
            grid_line_color,
        );
    }
    let zy = zero_y.clamp(0.5, (plot_h - 0.5).max(0.5));
    grid = grid.line(
        [0., zy],
        [content_w, zy],
        1.25,
        LineCap::Butt,
        t.line.alpha(0.85),
    );

    let mut plot = el()
        .w(content_w)
        .h(plot_h)
        .child(canvas(grid).w(content_w).h(plot_h).absolute(0., 0.));

    let val_lh = (10.5 * 1.25_f32).round() * t.text_scale;
    let inline_val_style = metric_style(10.5, 400., t);
    let has_negative_data = has_finite && data_min < 0.0;

    for c_idx in 0..n_cats {
        let cluster_left = c_idx as f32 * cat_w + (cat_w - cluster_w) * 0.5;
        let row_base = c_idx * n_series;
        for s_idx in 0..n_series {
            let cell_points = &cells[row_base + s_idx];
            if cell_points.is_empty() {
                continue;
            }
            let sub_count = cell_points.len();
            let sub_bar_w = if sub_count == 1 {
                bar_w
            } else {
                ((bar_w - (sub_count - 1) as f32 * 2.) / sub_count as f32).max(4.)
            };
            let sub_hit_w = if sub_count == 1 { hit_w } else { sub_bar_w };
            let slot_x = cluster_left + s_idx as f32 * (bar_w + bar_gap);

            for (sub_i, &(point_index, p)) in cell_points.iter().enumerate() {
                let bx = slot_x + sub_i as f32 * (sub_bar_w + 2.);
                let hx =
                    (bx - (sub_hit_w - sub_bar_w) * 0.5).clamp(0., (content_w - sub_hit_w).max(0.));
                let bar_offset_x = bx - hx;

                let mut slot_el = el()
                    .key(format!("{prefix}-point-{point_index}"))
                    .w(sub_hit_w)
                    .h(plot_h)
                    .radius(4.);

                if let Some(v) = p.value.filter(|v| v.is_finite()) {
                    let bar_color = if has_named_series {
                        series_colors[s_idx]
                    } else if style.palette == GraphPalette::Default && has_negative_data {
                        semantic_bar_color(v, t)
                    } else {
                        palette_color_for(0, style.palette, t)
                    };

                    let y_val = val_to_y(v);
                    let (bar_top, bar_h, radii, label_top) = if v >= 0.0 {
                        let h = (zero_y - y_val).max(if v == 0.0 { 2. } else { 3. });
                        let top = (zero_y - h).max(0.);
                        let r = (h * 0.5).min(4.);
                        let l_top = (top - val_lh - 2.).max(0.);
                        (top, h, [r, r, 0., 0.], l_top)
                    } else {
                        let h = (y_val - zero_y).max(3.);
                        let top = zero_y.min((plot_h - h).max(0.));
                        let r = (h * 0.5).min(4.);
                        let l_top = (top + h + 2.).min((plot_h - val_lh).max(0.));
                        (top, h, [0., 0., r, r], l_top)
                    };

                    slot_el = slot_el.child(
                        el().w(sub_bar_w)
                            .h(bar_h)
                            .fill(bar_color)
                            .corners(radii)
                            .absolute(bar_offset_x, bar_top),
                    );

                    if show_inline_labels && sub_count == 1 {
                        let has_label_room = if v >= 0.0 {
                            bar_top >= val_lh + 1.
                        } else {
                            plot_h - (bar_top + bar_h) >= val_lh + 1.
                        };
                        if has_label_room {
                            let bar_center = bar_offset_x + sub_bar_w * 0.5;
                            let min_x = -hx;
                            let max_x = (content_w - hx - inline_label_w).max(min_x);
                            let label_x = (bar_center - inline_label_w * 0.5).clamp(min_x, max_x);
                            slot_el = slot_el.child(
                                text(format_compact(v, fmt))
                                    .font(inline_val_style)
                                    .color(t.muted)
                                    .align(Align::Center)
                                    .w(inline_label_w)
                                    .truncate()
                                    .absolute(label_x, label_top),
                            );
                        }
                    }
                }

                let label = point_label(p);
                let tip = format!("{label}: {}", format_value(p.value, fmt));
                let hit = point_hit(slot_el, point_index, label, interactive, t)
                    .help(tip)
                    .absolute(hx, 0.);
                plot = plot.child(hit);
            }
        }
    }

    // Left Y-axis tick gutter aligned with the plot area.
    let y_lh = (11.0 * 1.25_f32).round() * t.text_scale;
    let y_axis_style = metric_style(11., 400., t);
    let mut y_axis = el().w(Y_AXIS_W).h(plot_h);
    for &tick in &y_scale.ticks {
        let ty = (val_to_y(tick) - y_lh * 0.5).clamp(0., (plot_h - y_lh).max(0.));
        y_axis = y_axis.child(
            text(format_compact(tick, fmt))
                .font(y_axis_style)
                .color(t.muted)
                .align(Align::End)
                .w(Y_AXIS_W)
                .truncate()
                .absolute(0., ty),
        );
    }

    // Clean X-axis labels row underneath, strided when dense so labels never overlap.
    let min_label_pitch = 54. * t.text_scale;
    let stride = if cat_w >= min_label_pitch {
        1
    } else {
        (min_label_pitch / cat_w).ceil().max(1.) as usize
    };
    let x_axis_style = metric_style(11.5, 400., t);
    let mut x_axis = el().w(content_w).h(x_axis_h);
    for (c_idx, cat) in categories.iter().enumerate() {
        if c_idx % stride != 0 {
            continue;
        }
        let label = format_category_label(cat);
        let (band_l, band_r, align) = if stride == 1 {
            (
                c_idx as f32 * cat_w + 2.,
                (c_idx + 1) as f32 * cat_w - 2.,
                Align::Center,
            )
        } else {
            let half = 0.5 * stride as f32 * cat_w;
            let center = (c_idx as f32 + 0.5) * cat_w;
            let l = if c_idx == 0 {
                0.
            } else {
                (center - half + 2.).max(0.)
            };
            let r = (center + half - 2.).min(content_w);
            let align = if c_idx == 0 {
                Align::Start
            } else if center + half >= content_w - 1. {
                Align::End
            } else {
                Align::Center
            };
            (l, r, align)
        };
        let band_w = (band_r - band_l).max(0.);
        if band_w >= 8. {
            x_axis = x_axis.child(
                text(label.as_ref())
                    .font(x_axis_style)
                    .color(t.muted)
                    .align(align)
                    .w(band_w)
                    .truncate()
                    .help_when_truncated(label.into_owned())
                    .absolute(band_l, 0.),
            );
        }
    }

    let plot_col = col().w(content_w).gap(6.).child(plot).child(x_axis);
    let plot_region = if content_w > plot_w + 0.5 {
        row().w(plot_w).scroll_x().child(plot_col)
    } else {
        plot_col
    };

    let mut root = col().key(root_key).w_full().grow(1.);
    if show_legend {
        let mut legend = row().w_full().flex_wrap().gaps(4., 14.).center_y().mb(8.);
        for (s_idx, s_name) in series.iter().enumerate() {
            let label = s_name.unwrap_or("Other");
            legend = legend.child(
                row()
                    .gap(6.)
                    .center_y()
                    .child(el().size(8., 8.).fill(series_colors[s_idx]).radius(2.5))
                    .child(text(label).font(metric_style(11.5, 500., t)).color(t.muted)),
            );
        }
        root = root.child(legend);
    }

    root.child(
        row()
            .w_full()
            .gap(Y_AXIS_GAP)
            .items_start()
            .child(y_axis)
            .child(plot_region),
    )
}
