use super::{
    ChartRenderStyle, format_category_label, format_compact, format_value, metric_style,
    palette_color_for, point_hit, point_label, semantic_bar_color,
};
use crate::ui::theme::Theme;
use moss_core::chart::{ChartPoint, ChartProjection};
use rune::*;
use std::collections::BTreeMap;

struct PlottedPoint<'a> {
    point_idx: usize,
    cat_idx: usize,
    point: &'a ChartPoint,
    value: f64,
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

    let mut raw_min = f64::INFINITY;
    let mut raw_max = f64::NEG_INFINITY;
    let mut all_unseries = true;
    let mut strictly_sorted = true;
    let mut prev_cat: Option<&str> = None;
    for p in &data.points {
        if p.series.is_some() {
            all_unseries = false;
        }
        let cat = p.category.as_str();
        if let Some(prev) = prev_cat
            && cat <= prev
        {
            strictly_sorted = false;
        }
        prev_cat = Some(cat);
    }

    let (categories, series_entries): (Vec<&str>, Vec<(Option<&str>, Vec<PlottedPoint<'_>>)>) =
        if all_unseries && strictly_sorted {
            let mut categories = Vec::with_capacity(data.points.len());
            let mut pts = Vec::with_capacity(data.points.len());
            for (point_idx, p) in data.points.iter().enumerate() {
                categories.push(p.category.as_str());
                if let Some(value) = p.value.filter(|v| v.is_finite()) {
                    raw_min = raw_min.min(value);
                    raw_max = raw_max.max(value);
                    pts.push(PlottedPoint {
                        point_idx,
                        cat_idx: point_idx,
                        point: p,
                        value,
                    });
                }
            }
            let entries = if pts.is_empty() {
                Vec::new()
            } else {
                vec![(None, pts)]
            };
            (categories, entries)
        } else if all_unseries {
            let mut categories: Vec<&str> =
                data.points.iter().map(|p| p.category.as_str()).collect();
            categories.sort_unstable();
            categories.dedup();
            let mut pts = Vec::with_capacity(data.points.len());
            for (point_idx, p) in data.points.iter().enumerate() {
                let Some(value) = p.value.filter(|v| v.is_finite()) else {
                    continue;
                };
                raw_min = raw_min.min(value);
                raw_max = raw_max.max(value);
                let cat_idx = categories.binary_search(&p.category.as_str()).unwrap_or(0);
                pts.push(PlottedPoint {
                    point_idx,
                    cat_idx,
                    point: p,
                    value,
                });
            }
            pts.sort_by_key(|pt| pt.cat_idx);
            let entries = if pts.is_empty() {
                Vec::new()
            } else {
                vec![(None, pts)]
            };
            (categories, entries)
        } else {
            let mut categories: Vec<&str> =
                data.points.iter().map(|p| p.category.as_str()).collect();
            categories.sort_unstable();
            categories.dedup();
            let mut series_map: BTreeMap<Option<&str>, Vec<PlottedPoint<'_>>> = BTreeMap::new();
            for (point_idx, p) in data.points.iter().enumerate() {
                let Some(value) = p.value.filter(|v| v.is_finite()) else {
                    continue;
                };
                raw_min = raw_min.min(value);
                raw_max = raw_max.max(value);
                let cat_idx = categories.binary_search(&p.category.as_str()).unwrap_or(0);
                series_map
                    .entry(p.series.as_deref())
                    .or_default()
                    .push(PlottedPoint {
                        point_idx,
                        cat_idx,
                        point: p,
                        value,
                    });
            }
            let mut series_entries: Vec<(Option<&str>, Vec<PlottedPoint<'_>>)> =
                series_map.into_iter().collect();
            for (_, pts) in &mut series_entries {
                pts.sort_by_key(|pt| pt.cat_idx);
            }
            (categories, series_entries)
        };

    if series_entries.is_empty() || !raw_min.is_finite() || !raw_max.is_finite() {
        return col()
            .w_full()
            .child(t.label("No numeric values to plot.", t.muted));
    }

    let total_w = width.max(120.);
    let total_h = height.max(56.);
    let compact_w = total_w < 220.;
    let compact_h = total_h < 105.;
    let show_header = total_h >= 135.
        && if series_entries.len() > 1 {
            style.show_legend
        } else {
            style.show_values
        };

    let header_h = if show_header { 22. } else { 0. };
    let header_gap = if show_header { 6. } else { 0. };
    let x_axis_gap = if compact_h { 2. } else { 4. };
    let x_axis_h = if compact_h { 16. } else { 20. };

    let y_axis_w = if compact_w { 42. } else { 54. };
    let y_axis_gap = if compact_w { 6. } else { 8. };
    let plot_w = (total_w - y_axis_w - y_axis_gap).max(64.);
    let plot_h = (total_h - header_h - header_gap - x_axis_gap - x_axis_h).max(36.);

    let pad_top = if compact_h { 5. } else { 8. };
    let pad_bottom = if compact_h { 5. } else { 8. };
    let pad_left = 10.;
    let pad_right = 10.;
    let usable_w = (plot_w - pad_left - pad_right).max(1.);
    let usable_h = (plot_h - pad_top - pad_bottom).max(1.);

    let (y_min, y_max) = compute_domain(raw_min, raw_max);
    let y_span = (y_max - y_min).max(1e-12);
    let crosses_zero = y_min < 0.0 && y_max > 0.0;

    let cat_count = categories.len();
    let map_x = |cat_idx: usize| -> f32 {
        if cat_count <= 1 {
            plot_w * 0.5
        } else {
            pad_left + (cat_idx as f32 / (cat_count - 1) as f32) * usable_w
        }
    };
    let map_y = |value: f64| -> f32 {
        let norm = ((value - y_min) / y_span).clamp(0.0, 1.0) as f32;
        pad_top + (1.0 - norm) * usable_h
    };

    let target_ticks = if plot_h < 80. {
        2
    } else if plot_h < 135. {
        3
    } else if plot_h < 250. {
        4
    } else {
        5
    };
    let mut ticks = nice_ticks(y_min, y_max, target_ticks);
    if crosses_zero && !ticks.iter().any(|tick| tick.abs() <= y_span * 1e-6) {
        ticks.push(0.0);
    }
    ticks.sort_by(|a, b| b.total_cmp(a));

    let mut shape = Shape::new().view_box(plot_w, plot_h);
    let grid_color = t.line.alpha(0.45);
    let label_h = (11.0_f32 * 1.25).round() * t.text_scale;
    let mut y_axis = el().size(y_axis_w, plot_h);
    let mut last_label_bottom = f32::NEG_INFINITY;

    let axis_style = metric_style(11., 400., t);
    let zero_label_color = t.text.alpha(0.75);

    for &tick in &ticks {
        let y = map_y(tick);
        let is_zero = crosses_zero && tick.abs() <= y_span * 1e-6;
        if !is_zero {
            shape = shape.line([0., y], [plot_w, y], 1., LineCap::Butt, grid_color);
        }
        let top = (y - label_h * 0.5).clamp(0., (plot_h - label_h).max(0.));
        if top >= last_label_bottom + 2. {
            y_axis = y_axis.child(
                text(format_compact(tick, fmt))
                    .font(axis_style)
                    .color(if is_zero { zero_label_color } else { t.muted })
                    .align(Align::End)
                    .w(y_axis_w)
                    .truncate()
                    .absolute(0., top),
            );
            last_label_bottom = top + label_h;
        }
    }

    if crosses_zero {
        let zero_y = map_y(0.0);
        let zero_color = t.muted.alpha(if t.dark { 0.45 } else { 0.40 });
        shape = shape.line(
            [0., zero_y],
            [plot_w, zero_y],
            1.25,
            LineCap::Butt,
            zero_color,
        );
    }

    // Translucent area fill for a single-series line with >= 2 distinct points.
    if series_entries.len() == 1 {
        let color = palette_color_for(0, style.palette, t);
        let mut line_pts: Vec<[f32; 2]> = Vec::with_capacity(series_entries[0].1.len());
        for pt in &series_entries[0].1 {
            let coord = [map_x(pt.cat_idx), map_y(pt.value)];
            if line_pts
                .last()
                .is_none_or(|prev| (coord[0] - prev[0]).abs() > 0.5)
            {
                line_pts.push(coord);
            }
        }
        if line_pts.len() >= 2 {
            let baseline_y = if !crosses_zero && y_max <= 0.0 {
                pad_top
            } else {
                plot_h - pad_bottom
            };
            let has_area = line_pts.iter().any(|p| (p[1] - baseline_y).abs() > 0.5);
            if has_area {
                let mut area_pts = Vec::with_capacity(line_pts.len() + 2);
                area_pts.extend_from_slice(&line_pts);
                let last = *line_pts.last().unwrap();
                let first = line_pts[0];
                if (last[1] - baseline_y).abs() > 0.5 {
                    area_pts.push([last[0], baseline_y]);
                }
                if (first[1] - baseline_y).abs() > 0.5 {
                    area_pts.push([first[0], baseline_y]);
                }
                if area_pts.len() >= 3 {
                    let fill_alpha = if t.dark { 0.14 } else { 0.10 };
                    shape = shape.fill(area_pts, color.alpha(fill_alpha));
                }
            }
        }
    }

    // Stroke each series polyline smoothly.
    for (series_idx, (_, pts)) in series_entries.iter().enumerate() {
        let color = palette_color_for(series_idx, style.palette, t);
        let coords: Vec<[f32; 2]> = pts
            .iter()
            .map(|pt| [map_x(pt.cat_idx), map_y(pt.value)])
            .collect();
        if coords.len() >= 2 {
            shape = shape.stroke(coords, 2.2, color);
        }
    }

    // Plot canvas + accurately positioned interactive point markers.
    let dense = cat_count > 1 && (usable_w / (cat_count - 1) as f32) < 14.;
    let (hit_size, dot_size, border_w) = if dense {
        (10., 7., 1.)
    } else {
        (12., 10., 1.5)
    };
    let hit_half = hit_size * 0.5;

    let mut plot = el()
        .size(plot_w, plot_h)
        .child(canvas(shape).size(plot_w, plot_h));

    for (series_idx, (_, pts)) in series_entries.iter().enumerate() {
        let color = palette_color_for(series_idx, style.palette, t);
        for pt in pts {
            let x = map_x(pt.cat_idx);
            let y = map_y(pt.value);
            let label = point_label(pt.point);
            let tooltip = format!("{label}: {}", format_value(pt.point.value, fmt));
            let dot = el()
                .key(format!("{prefix}-line-marker-{}", pt.point_idx))
                .size(dot_size, dot_size)
                .radius(dot_size * 0.5)
                .fill(color)
                .border(border_w, t.bg);
            let marker = point_hit(
                el().key(format!("{prefix}-point-{}", pt.point_idx))
                    .size(hit_size, hit_size)
                    .center()
                    .radius(hit_half)
                    .help(tooltip)
                    .child(dot),
                pt.point_idx,
                label,
                interactive,
                t,
            )
            .absolute(x - hit_half, y - hit_half);
            plot = plot.child(marker);
        }
    }

    // X-axis tick labels aligned cleanly under the plot with collision-free stride.
    let x_indices = select_x_ticks(cat_count, plot_w, &map_x);
    let mut x_axis = el().size(plot_w, x_axis_h);
    for (pos, &cat_idx) in x_indices.iter().enumerate() {
        let x = map_x(cat_idx);
        let label = format_category_label(categories[cat_idx]);
        let (left, slot_w, align) = if x_indices.len() == 1 {
            let w = plot_w.min(96.);
            (
                (x - w * 0.5).clamp(0., (plot_w - w).max(0.)),
                w,
                Align::Center,
            )
        } else if pos == 0 && cat_idx == 0 {
            let next_x = map_x(x_indices[1]);
            let right_bound = if x_indices.len() == 2 {
                plot_w * 0.48
            } else {
                (x + (next_x - x) * 0.52 - 2.).min(plot_w * 0.48)
            };
            let w = right_bound.clamp(32., 84.).min(plot_w * 0.48);
            (0., w, Align::Start)
        } else if pos + 1 == x_indices.len() && cat_idx + 1 == cat_count {
            let prev_x = map_x(x_indices[pos - 1]);
            let avail = if x_indices.len() == 2 {
                plot_w * 0.48
            } else {
                (plot_w - (x - (x - prev_x) * 0.52 + 2.)).min(plot_w * 0.48)
            };
            let w = avail.clamp(32., 84.).min(plot_w * 0.48);
            ((plot_w - w).max(0.), w, Align::End)
        } else {
            let left_gap = if pos > 0 {
                x - map_x(x_indices[pos - 1])
            } else {
                x
            };
            let right_gap = if pos + 1 < x_indices.len() {
                map_x(x_indices[pos + 1]) - x
            } else {
                plot_w - x
            };
            let w = (left_gap.min(right_gap) * 0.9).clamp(32., 80.);
            (
                (x - w * 0.5).clamp(0., (plot_w - w).max(0.)),
                w,
                Align::Center,
            )
        };
        x_axis = x_axis.child(
            text(label.into_owned())
                .font(axis_style)
                .color(t.muted)
                .align(align)
                .w(slot_w)
                .truncate()
                .absolute(left, 2.),
        );
    }

    let mut root = col().w(total_w).min_w(0.);

    if show_header {
        let header = render_header(&series_entries, fmt, total_w, header_h, style, t);
        root = root.child(header.mb(header_gap));
    }

    root = root
        .child(
            row()
                .w(total_w)
                .h(plot_h)
                .gap(y_axis_gap)
                .child(y_axis)
                .child(plot),
        )
        .child(
            row()
                .w(total_w)
                .h(x_axis_h)
                .mt(x_axis_gap)
                .child(el().w(y_axis_w + y_axis_gap).h(x_axis_h))
                .child(x_axis),
        );

    root
}

fn render_header(
    series_entries: &[(Option<&str>, Vec<PlottedPoint<'_>>)],
    fmt: Option<&moss_core::NumberFormatSpec>,
    total_w: f32,
    header_h: f32,
    style: ChartRenderStyle,
    t: Theme,
) -> El {
    if series_entries.len() == 1 {
        let pts = &series_entries[0].1;
        let last = pts.last().unwrap();
        let value_text = if total_w < 240. {
            format_compact(last.value, fmt)
        } else {
            format_value(Some(last.value), fmt)
        };
        let mut left = row().gap(8.).center_y().shrink().child(
            text(value_text)
                .font(metric_style(14., 600., t))
                .color(t.text)
                .truncate(),
        );
        if pts.len() >= 2 {
            let first = &pts[0];
            let delta = last.value - first.value;
            let badge_text = if first.value.abs() > 1e-9 {
                let pct = (delta / first.value.abs()) * 100.0;
                let sign = if pct > 0.05 { "+" } else { "" };
                format!("{sign}{pct:.1}%")
            } else {
                let sign = if delta > 0.0 { "+" } else { "" };
                format!("{sign}{}", format_compact(delta, fmt))
            };
            let (badge_fg, badge_bg) = if delta.abs() < 1e-9 {
                (t.muted, t.line.alpha(0.35))
            } else {
                let fg = semantic_bar_color(delta, t);
                (fg, fg.alpha(if t.dark { 0.16 } else { 0.12 }))
            };
            left = left.child(
                row()
                    .px(6.)
                    .py(2.)
                    .radius(4.)
                    .fill(badge_bg)
                    .center_y()
                    .child(
                        text(badge_text)
                            .font(metric_style(11., 400., t))
                            .color(badge_fg),
                    ),
            );
        }

        let mut bar = row()
            .w(total_w)
            .h(header_h)
            .center_y()
            .justify_between()
            .gap(8.)
            .child(left);

        if pts.len() >= 2 && total_w >= 280. {
            let first_cat = &pts[0].point.category;
            let last_cat = &last.point.category;
            if first_cat != last_cat {
                bar = bar.child(
                    text(format!(
                        "{} – {}",
                        format_category_label(first_cat),
                        format_category_label(last_cat)
                    ))
                    .font(metric_style(11., 400., t))
                    .color(t.faint)
                    .truncate(),
                );
            }
        }
        return bar;
    }

    let max_items = if total_w < 260. { 3 } else { 5 };
    let mut legend = row().w(total_w).h(header_h).gap(10.).center_y().min_w(0.);
    for (idx, (name, _)) in series_entries.iter().take(max_items).enumerate() {
        let color = palette_color_for(idx, style.palette, t);
        let label = name.unwrap_or("Series");
        legend = legend.child(
            row()
                .gap(5.)
                .center_y()
                .min_w(0.)
                .shrink()
                .child(el().size(7., 7.).radius(3.5).fill(color))
                .child(
                    text(label)
                        .font(metric_style(11., 500., t))
                        .color(t.muted)
                        .truncate(),
                ),
        );
    }
    if series_entries.len() > max_items {
        legend = legend.child(
            text(format!("+{}", series_entries.len() - max_items))
                .font(metric_style(11., 500., t))
                .color(t.faint),
        );
    }
    legend
}

fn compute_domain(raw_min: f64, raw_max: f64) -> (f64, f64) {
    let span = raw_max - raw_min;
    if span.abs() <= 1e-12 {
        if raw_max > 0.0 {
            return (0.0, raw_max * 1.2);
        } else if raw_max < 0.0 {
            return (raw_max * 1.2, 0.0);
        } else {
            return (-1.0, 1.0);
        }
    }
    let pad = span * 0.18;
    if raw_min >= 0.0 {
        ((raw_min - pad).max(0.0), raw_max + pad)
    } else if raw_max <= 0.0 {
        (raw_min - pad, (raw_max + pad).min(0.0))
    } else {
        (raw_min - pad, raw_max + pad)
    }
}

fn nice_ticks(y_min: f64, y_max: f64, target_count: usize) -> Vec<f64> {
    let span = y_max - y_min;
    if !span.is_finite() || span <= 0.0 {
        return vec![y_min];
    }
    let target = target_count.max(2);
    let rough = span / (target.saturating_sub(1).max(1) as f64);
    let base_exp = rough.log10().floor() as i32;
    let mut best: Option<(usize, usize, f64, f64, usize)> = None;

    for exp in (base_exp - 1)..=(base_exp + 1) {
        let mag = 10f64.powi(exp);
        if !mag.is_finite() || mag <= 0.0 {
            continue;
        }
        for mult in [1.0, 2.0, 2.5, 5.0] {
            let step = mult * mag;
            if !step.is_finite() || step <= 0.0 {
                continue;
            }
            let approx = span / step;
            if !(0.5..=10.0).contains(&approx) {
                continue;
            }
            let eps = step * 1e-6;
            let first = ((y_min - eps) / step).ceil();
            let last = ((y_max + eps) / step).floor();
            let count = (last - first + 1.0).round() as isize;
            if !(2..=6).contains(&count) {
                continue;
            }
            let count_usize = count as usize;
            let dist = count_usize.abs_diff(target);
            let tie_break = usize::from(count_usize > target);
            let better = match best {
                None => true,
                Some((best_dist, best_tie, _, _, _)) => (dist, tie_break) < (best_dist, best_tie),
            };
            if better {
                best = Some((dist, tie_break, first, step, count_usize));
            }
        }
    }

    if let Some((_, _, first, step, count_usize)) = best {
        return (0..count_usize)
            .map(|i| {
                let v = (first + i as f64) * step;
                if v.abs() < step * 1e-9 { 0.0 } else { v }
            })
            .collect();
    }

    (0..target)
        .map(|i| y_min + span * (i as f64 / (target - 1) as f64))
        .collect()
}

fn select_x_ticks(cat_count: usize, plot_w: f32, map_x: &impl Fn(usize) -> f32) -> Vec<usize> {
    if cat_count == 0 {
        return Vec::new();
    }
    if cat_count == 1 {
        return vec![0];
    }
    let max_labels = ((plot_w / 56.).floor() as usize).max(2);
    if cat_count <= max_labels {
        return (0..cat_count).collect();
    }
    let step = (cat_count - 1).div_ceil(max_labels - 1).max(1);
    let mut indices = Vec::with_capacity(max_labels + 1);
    let mut i = 0;
    while i < cat_count {
        indices.push(i);
        i += step;
    }
    let last_idx = cat_count - 1;
    if let Some(&prev) = indices.last()
        && prev != last_idx
    {
        if map_x(last_idx) - map_x(prev) >= 48. || prev == 0 {
            indices.push(last_idx);
        } else {
            *indices.last_mut().unwrap() = last_idx;
        }
    }
    indices
}
