use super::charts;
use super::theme::{Theme, button};
use crate::state::{State, Tab};
use moss_core::{
    Database, PropertyKind,
    chart::{Aggregate, ChartConfig, ChartProjection, ChartType, DateBucket},
};
use rune::*;

/// Pure read-only Chart drawing with explicit width and height budget (used by responsive Dashboard cards).
pub fn projection_scoped_sized(
    data: &ChartProjection,
    t: Theme,
    width: f32,
    height: f32,
    prefix: &str,
) -> El {
    render(
        data,
        t,
        width,
        height,
        prefix,
        false,
        charts::ChartRenderStyle::default(),
    )
}

/// Pure read-only Chart drawing with explicit style options (used by Graph blocks).
pub fn projection_styled(
    data: &ChartProjection,
    t: Theme,
    width: f32,
    height: f32,
    prefix: &str,
    style: charts::ChartRenderStyle,
) -> El {
    render(data, t, width, height, prefix, false, style)
}

fn render(
    data: &ChartProjection,
    t: Theme,
    width: f32,
    height: f32,
    prefix: &str,
    interactive: bool,
    style: charts::ChartRenderStyle,
) -> El {
    if data.points.is_empty() {
        return col()
            .key(format!("{prefix}-empty"))
            .padding(16.)
            .child(t.label("No matching records.", t.muted));
    }
    match data.config.kind {
        ChartType::Number => {
            charts::number::render(data, t, width, height, prefix, interactive, style)
        }
        ChartType::VerticalBar => {
            charts::vertical_bar::render(data, t, width, height, prefix, interactive, style)
        }
        ChartType::HorizontalBar => {
            charts::horizontal_bar::render(data, t, width, height, prefix, interactive, style)
        }
        ChartType::Line => charts::line::render(data, t, width, height, prefix, interactive, style),
        ChartType::Donut => {
            charts::donut::render(data, t, width, height, prefix, interactive, style)
        }
    }
}
fn supported(kind: PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number
            | PropertyKind::Select
            | PropertyKind::MultiSelect
            | PropertyKind::Status
            | PropertyKind::Date
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
    )
}
fn setup(db: &Database, config: &ChartConfig, t: Theme) -> El {
    let mut panel = col()
        .key("chart-settings-panel")
        .w_full()
        .gap(5.)
        .padding(12.)
        .fill(t.sidebar)
        .radius(8.);
    panel = panel.child(t.label("Chart type", t.muted));
    let mut kinds = row().w_full().flex_wrap().gap(4.);
    for (kind, name, key) in [
        (ChartType::VerticalBar, "Vertical bars", "vertical"),
        (ChartType::HorizontalBar, "Horizontal bars", "horizontal"),
        (ChartType::Line, "Line", "line"),
        (ChartType::Donut, "Donut", "donut"),
        (ChartType::Number, "Number", "number"),
    ] {
        kinds = kinds.child(
            button(format!("chart-kind-{key}"), name, t)
                .fill(if config.kind == kind {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.chart_kind(kind);
                    tx.instant();
                }),
        );
    }
    panel = panel.child(kinds);
    if config.kind != ChartType::Number {
        panel = panel.child(t.label("Category property", t.muted));
        let mut options = row().w_full().flex_wrap().gap(4.);
        for property in db.properties.iter().filter(|p| supported(p.kind)) {
            let id = property.id.clone();
            let selected = config.category_property_id.as_deref() == Some(id.as_str());
            options = options.child(
                button(format!("chart-axis-{id}"), &property.name, t)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.chart_axis(id.clone());
                        tx.instant();
                    }),
            );
        }
        panel = panel.child(options).child(t.label("Series", t.muted));
        let mut choices = row().w_full().flex_wrap().gap(4.).child(
            button("chart-series-none", "None", t)
                .fill(if config.series_property_id.is_none() {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(|s: &mut State, tx| {
                    s.chart_series(None);
                    tx.instant();
                }),
        );
        for property in db.properties.iter().filter(|p| supported(p.kind)) {
            let id = property.id.clone();
            let selected = config.series_property_id.as_deref() == Some(id.as_str());
            choices = choices.child(
                button(format!("chart-series-{id}"), &property.name, t)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.chart_series(Some(id.clone()));
                        tx.instant();
                    }),
            );
        }
        panel = panel.child(choices);
        if db.properties.iter().any(|p| {
            Some(p.id.as_str()) == config.category_property_id.as_deref()
                && p.kind == PropertyKind::Date
        }) {
            panel = panel.child(t.label("Date grouping", t.muted));
            let mut buckets = row().w_full().flex_wrap().gap(4.);
            for (bucket, name, key) in [
                (DateBucket::Day, "Day", "day"),
                (DateBucket::Week, "Week", "week"),
                (DateBucket::Month, "Month", "month"),
                (DateBucket::Quarter, "Quarter", "quarter"),
                (DateBucket::Year, "Year", "year"),
            ] {
                buckets = buckets.child(
                    button(format!("chart-date-{key}"), name, t)
                        .fill(if config.date_bucket == bucket {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            s.chart_bucket(bucket);
                            tx.instant();
                        }),
                );
            }
            panel = panel.child(buckets);
        }
    }
    panel = panel.child(t.label("Aggregation", t.muted));
    let mut ops = row().w_full().flex_wrap().gap(4.);
    for (op, name, key) in [
        (Aggregate::Count, "Count", "count"),
        (Aggregate::Sum, "Sum", "sum"),
        (Aggregate::Average, "Average", "average"),
        (Aggregate::Min, "Minimum", "min"),
        (Aggregate::Max, "Maximum", "max"),
    ] {
        ops = ops.child(
            button(format!("chart-aggregate-{key}"), name, t)
                .fill(if config.aggregation == op {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .on_press_tx(move |s: &mut State, tx| {
                    s.chart_aggregate(op);
                    tx.instant();
                }),
        );
    }
    panel = panel.child(ops);
    if config.aggregation != Aggregate::Count {
        panel = panel.child(t.label("Numeric property", t.muted));
        let mut values = row().w_full().flex_wrap().gap(4.);
        for p in db.properties.iter().filter(|p| {
            matches!(
                p.kind,
                PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
            )
        }) {
            let id = p.id.clone();
            let selected = config.value_property_id.as_deref() == Some(id.as_str());
            values = values.child(
                button(format!("chart-value-{id}"), &p.name, t)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.chart_value(id.clone());
                        tx.instant();
                    }),
            );
        }
        panel = panel.child(values);
    }
    if config.supports_cumulative() {
        let next = !config.cumulative;
        panel = panel.child(
            row().w_full().center_y().gap(6.).child(
                button("chart-cumulative", "Cumulative (running total)", t)
                    .role("switch")
                    .checked(config.cumulative)
                    .fill(if config.cumulative {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.chart_cumulative(next);
                        tx.instant();
                    }),
            ),
        );
    }
    panel
}
pub fn view_with_width(s: &State, tab: &Tab, db: &Database, t: Theme, width: f32) -> El {
    let state = &s.database_views.chart;
    let view = &db.views[tab.view];
    let config = super::super::chart_view::config(&view.config).unwrap_or_default();
    let mut body = col().key("chart-view").w_full().gap(10.).min_w(0.).child(
        row()
            .w_full()
            .center_y()
            .child(t.label("Chart", t.text).grow(1.))
            .child(
                button("chart-settings", "Chart settings", t).on_press(|s: &mut State| {
                    s.database_views.chart.settings_open = !s.database_views.chart.settings_open
                }),
            ),
    );
    if state.settings_open
        || (config.kind != ChartType::Number && config.category_property_id.is_none())
    {
        body = body.child(setup(db, &config, t));
    }
    if state.loading {
        body = body.child(t.label("Loading chart…", t.muted));
    }
    if let Some(error) = &state.save_error {
        body = body.child(t.label(error, t.error).wrap());
    }
    if let Some(error) = &state.error {
        body = body.child(t.label(error, t.error).wrap()).child(
            button("chart-reset", "Reset chart settings", t)
                .on_press(|s: &mut State| s.reset_chart_config()),
        );
    }
    if let Some(data) = &state.projection {
        let fmt = data.value_format.as_ref();
        body = body.child(render(
            data,
            t,
            width.max(360.),
            320.,
            "chart",
            true,
            charts::ChartRenderStyle::default(),
        ));
        if let Some(point) = state.hovered.and_then(|i| data.points.get(i)) {
            body = body.child(
                t.label(
                    format!(
                        "{}: {}",
                        charts::point_label(point),
                        charts::format_value(point.value, fmt)
                    ),
                    t.muted,
                )
                .key("chart-hover-label"),
            );
        }
        let mut categories = col().key("chart-categories").w_full().gap(2.);
        for (index, p) in data.points.iter().enumerate() {
            categories = categories.child(
                button(
                    format!("chart-category-{index}"),
                    format!(
                        "{}   {}  ·  {} records",
                        charts::point_label(p),
                        charts::format_value(p.value, fmt),
                        p.count
                    ),
                    t,
                )
                .w_full()
                .on_press(move |s: &mut State| s.open_chart_category(index)),
            );
        }
        body = body.child(categories);
        if let Some(point) = state.drilldown.and_then(|i| data.points.get(i)) {
            let mut rows = col()
                .key("chart-drilldown")
                .w_full()
                .gap(3.)
                .padding(10.)
                .fill(t.sidebar)
                .radius(6.)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            t.label(
                                format!("{} · {} records", charts::point_label(point), point.count),
                                t.text,
                            )
                            .grow(1.),
                        )
                        .child(
                            button("chart-drilldown-close", "Close", t)
                                .on_press(|s: &mut State| s.database_views.chart.drilldown = None),
                        ),
                );
            if state.drill_loading {
                rows = rows.child(t.label("Loading records…", t.muted));
            }
            if let Some(error) = &state.drill_error {
                rows = rows.child(t.label(error, t.error).wrap());
            }
            let mut paging = row().w_full().gap(6.).center_y();
            if state.has_first() {
                paging = paging.child(
                    button("chart-records-first", "First", t)
                        .on_press(|s: &mut State| s.chart_first_page()),
                );
            }
            if state.has_previous() {
                paging = paging.child(
                    button("chart-records-previous", "Previous", t)
                        .on_press(|s: &mut State| s.chart_previous_page()),
                );
            }
            if state.drill_next.is_some() {
                paging = paging.child(
                    button("chart-records-next", "Next", t)
                        .on_press(|s: &mut State| s.chart_next_page()),
                );
            }
            rows = rows.child(paging);
            for record in &state.drill_records {
                let id = record.id.clone();
                let database = db.id.clone();
                let mode = view
                    .config
                    .get("open_mode")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("side")
                    .to_owned();
                rows = rows.child(
                    button(
                        format!("chart-record-{id}"),
                        if record.title.is_empty() {
                            "Untitled"
                        } else {
                            &record.title
                        },
                        t,
                    )
                    .w_full()
                    .on_press(move |s: &mut State| {
                        s.open_database_record(&database, &id, &mode);
                    }),
                );
            }
            body = body.child(rows);
        }
    }
    body
}
