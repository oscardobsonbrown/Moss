use super::{
    charts::{self, ChartRenderStyle},
    editor, phosphor,
    theme::{Theme, button},
    view_icons,
};
use crate::{
    block_commands::BlockCommandMode,
    graph_block::{
        GraphBlockTarget, GraphPopoverPage, GraphSettingsTab, HEIGHT_PRESETS, height_preset_label,
    },
    state::State,
};
use moss_core::{
    Block, BlockKind, Database, PropertyKind, ViewKind,
    chart::{Aggregate, ChartConfig, ChartProjection, ChartType, DateBucket},
    graph::{
        GraphBlock, GraphCardStyle, GraphPalette, GraphSource, SimpleTableColumn,
        simple_table_columns, simple_table_projection,
    },
    simple_table::SimpleTable,
};
use rune::*;

pub(super) fn view(
    s: &State,
    block: &Block,
    index: usize,
    compact_column: bool,
    t: Theme,
    available_width: f32,
    rect: &rune::Live<[f32; 4]>,
) -> El {
    row()
        .key(format!("block-{}", block.id))
        .drawn_rect_into(rect)
        .w_full()
        .min_w(0.)
        .hover_group_shared(format!("block-hover-{}", block.id))
        .children((!compact_column).then(|| editor::gutter(s, &block.id, index, false, 26., t)))
        .child(content(
            s,
            block,
            index,
            false,
            compact_column,
            t,
            available_width,
        ))
}

fn compact_block_actions_button(
    s: &State,
    block_id: &str,
    index: usize,
    peek: bool,
    radius: f32,
    action_opacity: f32,
    t: Theme,
) -> El {
    let menu_open = s
        .block_commands
        .as_ref()
        .is_some_and(|menu| menu.peek == peek && menu.block_id == block_id);
    let menu_key = if peek {
        format!("peek-block-menu-{index}")
    } else {
        format!("block-menu-{index}")
    };
    let menu_anchor = menu_key.clone();
    let menu_id = block_id.to_owned();
    let drag_id = block_id.to_owned();
    let opacity = if menu_open { 1. } else { action_opacity };
    row()
        .key(menu_key)
        .size(24., 24.)
        .center()
        .radius(radius)
        .fill(if menu_open {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .press(t.selected)
        .group_opacity(opacity, 1.)
        .preserve_focus_on_press(true)
        .role("button")
        .label("Block actions")
        .help("Drag to move or click for actions")
        .focusable(true)
        .child(
            rune::icon(&phosphor::DOTS_SIX_VERTICAL, 14.).color(if menu_open {
                t.text
            } else {
                t.muted
            }),
        )
        .on_drag(move |s: &mut State, drag, tx| {
            s.drag_editor_block(&drag_id, drag, peek);
            tx.instant();
        })
        .on_press(move |s: &mut State| {
            if s.editor_drag_suppress_press {
                s.editor_drag_suppress_press = false;
                return;
            }
            s.open_block_commands_in(&menu_id, &menu_anchor, BlockCommandMode::Change, peek);
        })
}

enum ResolvedSource<'a> {
    Unlinked,
    Loading,
    Error(String),
    Database {
        database: &'a Database,
        view_name: Option<&'a str>,
        projection: &'a ChartProjection,
    },
    SimpleTable {
        table_label: String,
        columns: Vec<SimpleTableColumn>,
        projection: Result<ChartProjection, String>,
    },
}

fn page_tables(s: &State, page_id: &str, peek: bool) -> Vec<(String, String, SimpleTable)> {
    let Some((active_page, _, blocks, _)) = s.editor_surface(peek) else {
        return Vec::new();
    };
    if active_page != page_id {
        return Vec::new();
    }
    blocks
        .iter()
        .filter(|b| b.block.kind == BlockKind::SimpleTable)
        .enumerate()
        .filter_map(|(idx, b)| {
            let table = SimpleTable::read(&b.block).ok()?;
            let cols = simple_table_columns(&table);
            let preview: Vec<&str> = cols.iter().take(3).map(|c| c.name.as_str()).collect();
            let label = if preview.is_empty() {
                format!("Table {}", idx + 1)
            } else {
                format!("Table {} · {}", idx + 1, preview.join(", "))
            };
            Some((b.block.id.clone(), label, table))
        })
        .collect()
}

fn resolve_source<'a>(
    s: &'a State,
    block: &Block,
    graph: &GraphBlock,
    peek: bool,
) -> ResolvedSource<'a> {
    match &graph.source {
        None => ResolvedSource::Unlinked,
        Some(GraphSource::Database { .. }) => match s.graph_block.entries.get(&block.id) {
            None => ResolvedSource::Loading,
            Some(Err(err)) => ResolvedSource::Error(err.clone()),
            Some(Ok(data)) => ResolvedSource::Database {
                database: &data.database,
                view_name: data.view_name.as_deref(),
                projection: &data.projection,
            },
        },
        Some(GraphSource::SimpleTable { block_id }) => {
            let Some((active_page, _, blocks, _)) = s.editor_surface(peek) else {
                return ResolvedSource::Error(
                    "Linked table is missing from this page. Choose another source.".into(),
                );
            };
            if active_page != block.page_id {
                return ResolvedSource::Error(
                    "Linked table is missing from this page. Choose another source.".into(),
                );
            }
            let found = blocks
                .iter()
                .filter(|b| b.block.kind == BlockKind::SimpleTable)
                .enumerate()
                .find(|(_, b)| b.block.id == *block_id);
            let Some((idx, table_block)) = found else {
                return ResolvedSource::Error(
                    "Linked table is missing from this page. Choose another source.".into(),
                );
            };
            let Ok(table) = SimpleTable::read(&table_block.block) else {
                return ResolvedSource::Error(
                    "Linked table could not be read. Choose another source.".into(),
                );
            };
            let columns = simple_table_columns(&table);
            let preview: Vec<&str> = columns.iter().take(3).map(|c| c.name.as_str()).collect();
            let table_label = if preview.is_empty() {
                format!("Table {}", idx + 1)
            } else {
                format!("Table {} · {}", idx + 1, preview.join(", "))
            };
            let projection = simple_table_projection(&table, &graph.chart);
            ResolvedSource::SimpleTable {
                table_label,
                columns,
                projection,
            }
        }
    }
}

fn agg_short(agg: Aggregate) -> &'static str {
    match agg {
        Aggregate::Count => "Count",
        Aggregate::Sum => "Sum",
        Aggregate::Average => "Avg",
        Aggregate::Min => "Min",
        Aggregate::Max => "Max",
    }
}

fn agg_long(agg: Aggregate) -> &'static str {
    match agg {
        Aggregate::Count => "Count",
        Aggregate::Sum => "Sum",
        Aggregate::Average => "Average",
        Aggregate::Min => "Minimum",
        Aggregate::Max => "Maximum",
    }
}

fn bucket_label(bucket: DateBucket) -> &'static str {
    match bucket {
        DateBucket::Day => "Day",
        DateBucket::Week => "Week",
        DateBucket::Month => "Month",
        DateBucket::Quarter => "Quarter",
        DateBucket::Year => "Year",
    }
}

fn auto_title(graph: &GraphBlock, resolved: &ResolvedSource) -> String {
    if let Some(custom) = graph
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return custom.to_owned();
    }
    match resolved {
        ResolvedSource::Database {
            database,
            projection,
            ..
        } => {
            let measure = match projection.config.aggregation {
                Aggregate::Count => "Count".to_owned(),
                agg => {
                    let prop = database
                        .properties
                        .iter()
                        .find(|p| Some(&p.id) == projection.config.value_property_id.as_ref())
                        .map(|p| p.name.as_str())
                        .unwrap_or("value");
                    format!("{} {prop}", agg_short(agg))
                }
            };
            let category = database
                .properties
                .iter()
                .find(|p| Some(&p.id) == projection.config.category_property_id.as_ref());
            if projection.config.kind != ChartType::Number
                && let Some(cat) = category
            {
                return format!("{} · {} by {}", database.name, measure, cat.name);
            }
            format!("{} · {}", database.name, measure)
        }
        ResolvedSource::SimpleTable {
            table_label,
            columns,
            ..
        } => {
            let base = table_label
                .split(" · ")
                .next()
                .unwrap_or(table_label.as_str());
            let measure = match graph.chart.aggregation {
                Aggregate::Count => "Count".to_owned(),
                agg => {
                    let col = columns
                        .iter()
                        .find(|c| Some(&c.id) == graph.chart.value_property_id.as_ref())
                        .map(|c| c.name.as_str())
                        .unwrap_or("value");
                    format!("{} {col}", agg_short(agg))
                }
            };
            let category = columns
                .iter()
                .find(|c| Some(&c.id) == graph.chart.category_property_id.as_ref());
            if graph.chart.kind != ChartType::Number
                && let Some(cat) = category
            {
                return format!("{base} · {measure} by {}", cat.name);
            }
            format!("{base} · {measure}")
        }
        _ => "Graph".into(),
    }
}

fn source_summary(resolved: &ResolvedSource) -> String {
    match resolved {
        ResolvedSource::Database {
            database,
            view_name: Some(view),
            ..
        } => format!("{} · {view}", database.name),
        ResolvedSource::Database { database, .. } => database.name.clone(),
        ResolvedSource::SimpleTable { table_label, .. } => table_label
            .split(" · ")
            .next()
            .unwrap_or(table_label.as_str())
            .to_owned(),
        ResolvedSource::Loading => "Loading…".into(),
        ResolvedSource::Error(_) => "Unavailable".into(),
        ResolvedSource::Unlinked => "Select source".into(),
    }
}

fn supported_db_property(kind: PropertyKind) -> bool {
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

fn chart_type_icon(kind: ChartType) -> &'static Icon {
    match kind {
        ChartType::VerticalBar => {
            view_icons::catalog_icon("chart-bar").unwrap_or(&phosphor::CHART_BAR)
        }
        ChartType::HorizontalBar => {
            view_icons::catalog_icon("chart-bar-horizontal").unwrap_or(&phosphor::CHART_BAR)
        }
        ChartType::Line => {
            view_icons::catalog_icon("chart-line-up").unwrap_or(&phosphor::CHART_BAR)
        }
        ChartType::Donut => view_icons::catalog_icon("chart-donut").unwrap_or(&phosphor::CHART_BAR),
        ChartType::Number => &phosphor::HASH,
    }
}

/// Compact 1-step source picker shown immediately when a fresh `/graph` block is inserted.
fn onboarding_source_card(
    s: &State,
    target: &GraphBlockTarget,
    index: usize,
    compact_column: bool,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let action_opacity = if s.sidebar_keyboard_controls { 1. } else { 0. };
    let mut header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(rune::icon(&phosphor::CHART_BAR, 16.).color(t.blue))
        .child(
            rune::text("Link a data source")
                .font(TextStyle::new(13.5 * t.text_scale, 600.).family(t.family))
                .color(t.text),
        )
        .child(
            t.sized_label("Choose a table or database to plot", 12., t.muted)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    if compact_column {
        header = header.child(compact_block_actions_button(
            s,
            id,
            index,
            target.peek,
            5.,
            action_opacity,
            t,
        ));
    }
    let mut card = col()
        .key(format!("graph-card-{id}"))
        .hover_group()
        .grow(1.)
        .min_w(0.)
        .padding(14.)
        .gap(10.)
        .fill(t.menu)
        .border(1., t.line)
        .radius(10.)
        .shadow(
            2.,
            12.,
            Color::BLACK.alpha(if t.dark { 0.22 } else { 0.06 }),
        )
        .child(header)
        .child(
            super::inputs::field(
                &s.graph_block.source_input,
                &format!("graph-source-search-{id}"),
                "Search workspace databases…",
                t,
            )
            .label("Search databases")
            .on_edit(|s: &mut State| &mut s.graph_block.source_input)
            .on_input_change(|s: &mut State, tx| {
                s.graph_block.source_search = s.graph_block.source_input.text.clone();
                tx.instant();
            })
            .on_submit(|s: &mut State, tx| {
                s.graph_block.source_search = s.graph_block.source_input.text.clone();
                tx.instant();
            }),
        );

    if let Some(error) = &s.graph_block.error {
        card = card.child(t.label(error, t.error).wrap());
    }

    card = card.child(source_choices_list(s, target, None, 8, t));
    col().grow(1.).min_w(0.).py(4.).child(card)
}

fn source_choices_list(
    s: &State,
    target: &GraphBlockTarget,
    active_source: Option<&GraphSource>,
    max_dbs: usize,
    t: Theme,
) -> El {
    let mut list = col().w_full().gap(8.);

    let tables = page_tables(s, &target.page_id, target.peek);
    if !tables.is_empty() {
        let mut group = col()
            .w_full()
            .gap(2.)
            .child(t.sized_label("Tables on this page", 11.5, t.muted).px(4.));
        for (table_id, label, _) in tables {
            let selected = matches!(
                active_source,
                Some(GraphSource::SimpleTable { block_id }) if block_id == &table_id
            );
            let t_clone = target.clone();
            let tid = table_id.clone();
            group = group.child(
                row()
                    .key(format!("graph-source-table-{table_id}"))
                    .w_full()
                    .h(30.)
                    .px(8.)
                    .gap(8.)
                    .center_y()
                    .radius(6.)
                    .fill(if selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .role("button")
                    .label(&label)
                    .focusable(true)
                    .child(rune::icon(&phosphor::TABLE, 14.).color(t.muted))
                    .child(
                        t.sized_label(&label, 12.5, t.text)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(if selected {
                        rune::icon(&phosphor::CHECK, 13.).color(t.blue)
                    } else {
                        t.sized_label("Live table", 11., t.faint)
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_select_simple_table(t_clone.clone(), tid.clone());
                        tx.instant();
                    }),
            );
        }
        list = list.child(group);
    }

    let mut dbs = col()
        .w_full()
        .gap(4.)
        .child(t.sized_label("Workspace databases", 11.5, t.muted).px(4.));

    if s.graph_block.candidates.is_empty() {
        dbs = dbs.child(
            t.sized_label(
                if s.graph_block.source_search.trim().is_empty() {
                    "No databases found in this workspace."
                } else {
                    "No matching databases."
                },
                12.,
                t.muted,
            )
            .px(8.)
            .py(4.),
        );
    } else {
        for db in s.graph_block.candidates.iter().take(max_dbs) {
            let all_selected = matches!(
                active_source,
                Some(GraphSource::Database { database_id, view_id })
                    if database_id == &db.id && view_id.is_none()
            );
            let t_all = target.clone();
            let db_all = db.id.clone();

            let mut item = col().w_full().gap(2.).child(
                row()
                    .key(format!("graph-source-db-{}", db.id))
                    .w_full()
                    .h(30.)
                    .px(8.)
                    .gap(8.)
                    .center_y()
                    .radius(6.)
                    .fill(if all_selected {
                        t.selected
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .role("button")
                    .label(format!("{} · All records", db.name))
                    .focusable(true)
                    .child(rune::icon(&phosphor::TABLE, 14.).color(t.muted))
                    .child(
                        rune::text(&db.name)
                            .font(TextStyle::new(12.5 * t.text_scale, 500.).family(t.family))
                            .color(t.text)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(if all_selected {
                        rune::icon(&phosphor::CHECK, 13.).color(t.blue)
                    } else {
                        t.sized_label("All records", 11., t.faint)
                    })
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_select_database(t_all.clone(), db_all.clone(), None);
                        tx.instant();
                    }),
            );

            let views: Vec<_> = db
                .views
                .iter()
                .filter(|v| v.kind != ViewKind::Dashboard)
                .collect();
            if !views.is_empty() {
                let mut pills = row().w_full().flex_wrap().pl(28.).pr(6.).pb(2.).gap(4.);
                for view in views {
                    let selected = matches!(
                        active_source,
                        Some(GraphSource::Database { database_id, view_id })
                            if database_id == &db.id && view_id.as_deref() == Some(view.id.as_str())
                    );
                    let t_view = target.clone();
                    let db_id = db.id.clone();
                    let view_id = view.id.clone();
                    pills = pills.child(
                        row()
                            .key(format!("graph-source-view-{}", view.id))
                            .h(22.)
                            .px(7.)
                            .gap(4.)
                            .center_y()
                            .radius(5.)
                            .border(1., if selected { t.blue } else { t.line })
                            .fill(if selected {
                                t.blue.alpha(if t.dark { 0.18 } else { 0.10 })
                            } else {
                                Color::TRANSPARENT
                            })
                            .hover(t.hover)
                            .role("button")
                            .label(format!("{} · {}", db.name, view.name))
                            .focusable(true)
                            .child(view_icons::for_view(view, t.muted, t.dark))
                            .child(t.sized_label(&view.name, 11.5, t.text))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.graph_select_database(
                                    t_view.clone(),
                                    db_id.clone(),
                                    Some(view_id.clone()),
                                );
                                tx.instant();
                            }),
                    );
                }
                item = item.child(pills);
            }
            dbs = dbs.child(item);
        }
        if s.graph_block.candidates.len() > max_dbs {
            dbs = dbs.child(
                t.sized_label(
                    format!(
                        "Showing {max_dbs} of {} databases. Search to filter.",
                        s.graph_block.candidates.len()
                    ),
                    11.,
                    t.muted,
                )
                .px(8.),
            );
        }
    }

    list.child(dbs)
}

pub(super) fn content(
    s: &State,
    block: &Block,
    index: usize,
    peek: bool,
    compact_column: bool,
    t: Theme,
    available_width: f32,
) -> El {
    let target = GraphBlockTarget {
        page_id: block.page_id.clone(),
        block_id: block.id.clone(),
        peek,
    };
    let graph = match GraphBlock::read(block) {
        Ok(graph) => graph,
        Err(error) => {
            return col()
                .key(format!("graph-invalid-{}", block.id))
                .grow(1.)
                .min_w(0.)
                .padding(14.)
                .gap(6.)
                .radius(8.)
                .border(1., t.line)
                .fill(t.sidebar.alpha(0.35))
                .child(t.label(error, t.error).wrap());
        }
    };

    // Fresh /graph block: compact 1-step source picker (no empty 300px box + drawer).
    if graph.source.is_none() {
        return onboarding_source_card(s, &target, index, compact_column, t);
    }

    let settings_open = s.graph_block.settings.as_ref() == Some(&target);
    let editing_title = s.graph_block.editing_title.as_ref() == Some(&target);
    let display_height = s
        .graph_block
        .height_drag
        .as_ref()
        .filter(|h| h.target == target)
        .map(|h| h.preview)
        .unwrap_or(graph.height);
    let resizing = s
        .graph_block
        .height_drag
        .as_ref()
        .is_some_and(|h| h.target == target);

    let card_key = format!("graph-card-{}", block.id);
    let settings_key = format!("graph-settings-{}", block.id);
    let card_w = rune::memo::layout_with(&card_key, |r| r[2])
        .filter(|&w| w > 80.)
        .unwrap_or_else(|| (available_width.min(860.) - if peek { 72. } else { 140. }).max(240.));

    let resolved = resolve_source(s, block, &graph, peek);
    let title = auto_title(&graph, &resolved);
    let is_kpi = graph.chart.kind == ChartType::Number;

    let (pad_x, pad_y, card_fill, card_border) = match graph.style.card {
        GraphCardStyle::Card => (
            14.,
            14.,
            t.sidebar.alpha(0.35),
            if settings_open || resizing {
                t.blue
            } else {
                t.line
            },
        ),
        GraphCardStyle::Outline => (
            14.,
            14.,
            Color::TRANSPARENT,
            if settings_open || resizing {
                t.blue
            } else {
                t.line
            },
        ),
        GraphCardStyle::Minimal => (
            4.,
            8.,
            Color::TRANSPARENT,
            if settings_open || resizing {
                t.blue
            } else {
                Color::TRANSPARENT
            },
        ),
    };

    let show_header = graph.style.show_title || settings_open || editing_title;
    let header_h = if show_header { 28. } else { 0. };

    let mut card = col()
        .key(&card_key)
        .hover_group()
        .instant_changes()
        .w_full()
        .min_w(0.)
        .h(display_height as f32)
        .px(pad_x)
        .py(pad_y)
        .gap(6.)
        .fill(card_fill)
        .border(1., card_border)
        .radius(9.)
        .clip_rounded(9.);

    let open_source_page = match &resolved {
        ResolvedSource::Database { database, .. } => Some(database.page_id.clone()),
        _ => None,
    };

    if show_header {
        let title_el = if editing_title {
            let style = TextStyle::new(13.5 * t.text_scale, 500.)
                .family(t.family)
                .lh(20. * t.text_scale);
            super::inputs::line(&s.graph_block.inline_title_input, style, t)
                .key(format!("graph-inline-title-{}", block.id))
                .grow(1.)
                .min_w(0.)
                .placeholder("Automatic title", t.input_hint)
                .label("Graph title")
                .on_edit(|s: &mut State| &mut s.graph_block.inline_title_input)
                .on_input_key(|s: &mut State, event, tx| {
                    if event.key == Key::Escape {
                        s.cancel_graph_title_edit();
                        tx.instant();
                        return true;
                    }
                    false
                })
                .on_submit(|s: &mut State, tx| {
                    s.finish_graph_title_edit();
                    tx.instant();
                })
        } else {
            let edit_target = target.clone();
            let current_title = title.clone();
            row()
                .key(format!("graph-title-{}", block.id))
                .grow(1.)
                .min_w(0.)
                .h(24.)
                .px(4.)
                .ml(-4.)
                .center_y()
                .radius(4.)
                .hover(t.hover)
                .role("button")
                .label(format!("Rename graph {title}"))
                .help("Click to rename")
                .focusable(true)
                .child(
                    rune::text(&title)
                        .font(TextStyle::new(13.5 * t.text_scale, 500.).family(t.family))
                        .color(if is_kpi { t.muted } else { t.text })
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.start_graph_title_edit(edit_target.clone(), current_title.clone());
                    tx.instant();
                })
        };

        let settings_target = target.clone();
        let settings_anchor = settings_key.clone();
        let mut header = row().w_full().h(24.).center_y().gap(6.).child(title_el);

        if !editing_title {
            let action_opacity = if settings_open || s.sidebar_keyboard_controls {
                1.
            } else {
                0.
            };
            if let Some(page_id) = open_source_page {
                header = header.child(
                    row()
                        .key(format!("graph-open-source-{}", block.id))
                        .size(24., 24.)
                        .center()
                        .radius(5.)
                        .hover(t.hover)
                        .press(t.selected)
                        .group_opacity(action_opacity, 1.)
                        .role("button")
                        .label("Open source database")
                        .help("Open source database")
                        .focusable(true)
                        .child(rune::icon(&phosphor::ARROW_UP_RIGHT, 14.).color(t.muted))
                        .on_press(move |s: &mut State| {
                            if peek {
                                let _ = s.close_peek();
                            }
                            s.open_page(&page_id, true);
                        }),
                );
            }
            header =
                header.child(
                    row()
                        .key(&settings_key)
                        .size(24., 24.)
                        .center()
                        .radius(5.)
                        .fill(if settings_open {
                            t.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(t.hover)
                        .press(t.selected)
                        .group_opacity(action_opacity, 1.)
                        .role("button")
                        .label("Edit graph")
                        .help("Edit graph")
                        .focusable(true)
                        .child(
                            rune::icon(&phosphor::SLIDERS_HORIZONTAL, 14.)
                                .color(if settings_open { t.text } else { t.muted }),
                        )
                        .on_press_tx(move |s: &mut State, tx| {
                            s.open_graph_popover(
                                settings_target.clone(),
                                settings_anchor.clone(),
                                GraphPopoverPage::Main,
                            );
                            tx.instant();
                        }),
                );
            if compact_column {
                header = header.child(compact_block_actions_button(
                    s,
                    &block.id,
                    index,
                    peek,
                    5.,
                    action_opacity,
                    t,
                ));
            }
        }
        card = card.child(header);
    } else {
        let settings_target = target.clone();
        let settings_anchor = settings_key.clone();
        let action_opacity = if s.sidebar_keyboard_controls { 1. } else { 0. };
        let mut floating_actions = row()
            .pin(None, Some(8.), Some(8.), None)
            .gap(2.)
            .padding(2.)
            .center_y()
            .radius(6.)
            .fill(t.menu.alpha(0.94))
            .border(1., t.line)
            .group_opacity(action_opacity, 1.)
            .raise();
        if let Some(page_id) = open_source_page {
            floating_actions = floating_actions.child(
                row()
                    .key(format!("graph-open-source-{}", block.id))
                    .size(24., 24.)
                    .center()
                    .radius(4.)
                    .hover(t.hover)
                    .role("button")
                    .label("Open source database")
                    .help("Open source database")
                    .focusable(true)
                    .child(rune::icon(&phosphor::ARROW_UP_RIGHT, 14.).color(t.muted))
                    .on_press(move |s: &mut State| {
                        if peek {
                            let _ = s.close_peek();
                        }
                        s.open_page(&page_id, true);
                    }),
            );
        }
        floating_actions = floating_actions.child(
            row()
                .key(&settings_key)
                .size(24., 24.)
                .center()
                .radius(4.)
                .hover(t.hover)
                .role("button")
                .label("Edit graph")
                .help("Edit graph")
                .focusable(true)
                .child(rune::icon(&phosphor::SLIDERS_HORIZONTAL, 14.).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    s.open_graph_popover(
                        settings_target.clone(),
                        settings_anchor.clone(),
                        GraphPopoverPage::Main,
                    );
                    tx.instant();
                }),
        );
        if compact_column {
            floating_actions = floating_actions.child(compact_block_actions_button(
                s, &block.id, index, peek, 4., 1., t,
            ));
        }
        card = card.child(floating_actions);
    }

    let chart_w = (card_w - pad_x * 2.).max(120.);
    let chart_h = (display_height as f32 - pad_y * 2. - header_h - 14.).max(72.);
    let render_style = ChartRenderStyle {
        palette: graph.style.palette,
        show_legend: graph.style.show_legend,
        show_values: graph.style.show_values,
    };

    card =
        match &resolved {
            ResolvedSource::Unlinked => card,
            ResolvedSource::Loading => card.child(
                col()
                    .w_full()
                    .grow(1.)
                    .center()
                    .child(t.label("Loading graph…", t.muted)),
            ),
            ResolvedSource::Error(error) => {
                let change_target = target.clone();
                let change_anchor = settings_key.clone();
                card.child(
                    col()
                        .w_full()
                        .grow(1.)
                        .center()
                        .gap(8.)
                        .child(t.label(error, t.error).wrap())
                        .child(
                            row()
                                .gap(6.)
                                .child(
                                    button(
                                        format!("graph-change-source-{}", block.id),
                                        "Change source",
                                        t,
                                    )
                                    .on_press_tx(
                                        move |s: &mut State, tx| {
                                            s.open_graph_popover(
                                                change_target.clone(),
                                                change_anchor.clone(),
                                                GraphPopoverPage::Source,
                                            );
                                            tx.instant();
                                        },
                                    ),
                                )
                                .child(
                                    button(format!("graph-retry-{}", block.id), "Retry", t)
                                        .on_press_tx(|s: &mut State, tx| {
                                            s.graph_retry();
                                            tx.instant();
                                        }),
                                ),
                        ),
                )
            }
            ResolvedSource::Database { projection, .. } => {
                card.child(col().w_full().grow(1.).min_h(0.).child(
                    super::chart::projection_styled(
                        projection,
                        t,
                        chart_w,
                        chart_h,
                        &format!("graph-chart-{}", block.id),
                        render_style,
                    ),
                ))
            }
            ResolvedSource::SimpleTable {
                projection: Ok(projection),
                ..
            } => card.child(col().w_full().grow(1.).min_h(0.).child(
                super::chart::projection_styled(
                    projection,
                    t,
                    chart_w,
                    chart_h,
                    &format!("graph-chart-{}", block.id),
                    render_style,
                ),
            )),
            ResolvedSource::SimpleTable {
                projection: Err(error),
                ..
            } => {
                let data_target = target.clone();
                let data_anchor = settings_key.clone();
                card.child(
                    col()
                        .w_full()
                        .grow(1.)
                        .center()
                        .gap(8.)
                        .child(t.label(error, t.error).wrap())
                        .child(
                            button(format!("graph-fix-data-{}", block.id), "Edit graph", t)
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.open_graph_popover(
                                        data_target.clone(),
                                        data_anchor.clone(),
                                        GraphPopoverPage::Main,
                                    );
                                    tx.instant();
                                }),
                        ),
                )
            }
        };

    // Bottom resize handle matching dashboard widget cards.
    let resize_target = target.clone();
    let base_height = graph.height;
    card = card.child(
        row()
            .key(format!("graph-height-{}", block.id))
            .pin(Some(14.), None, Some(14.), Some(2.))
            .h(8.)
            .center()
            .cursor(Cursor::ResizeRow)
            .role("button")
            .label("Resize graph height")
            .help("Drag to resize height")
            .child(
                el().w(40.)
                    .h(3.)
                    .radius(2.)
                    .fill(if resizing { t.blue } else { t.line })
                    .group_opacity(if resizing { 1. } else { 0. }, 1.),
            )
            .on_drag(move |s: &mut State, drag, tx| {
                s.graph_height_drag(resize_target.clone(), base_height, drag, tx);
            }),
    );

    if resizing {
        card = card.child(
            row()
                .key(format!("graph-height-badge-{}", block.id))
                .pin(None, None, Some(14.), Some(12.))
                .px(7.)
                .h(20.)
                .center()
                .radius(999.)
                .fill(t.blue)
                .child(
                    rune::text(height_preset_label(display_height))
                        .font(TextStyle::new(11. * t.text_scale, 600.).family(t.family))
                        .color(Color::WHITE),
                ),
        );
    }

    col().grow(1.).min_w(0.).py(4.).child(card)
}

/// Notion-style floating anchored inspector popover rendered in the root overlay layer.
pub fn popup(s: &State, t: Theme) -> Option<El> {
    let target = s.graph_block.settings.as_ref()?.clone();
    let block = s.graph_block_ref(&target)?;
    let graph = GraphBlock::read(block).ok()?;
    let resolved = resolve_source(s, block, &graph, target.peek);
    let anchor = s.graph_block.settings_anchor.clone();
    let id = &target.block_id;
    let page = s.graph_block.settings_page;

    let mut body = col()
        .key(format!("graph-settings-panel-{id}"))
        .w(292.)
        .max_h(440.)
        .padding(10.)
        .gap(8.)
        .fill(t.menu)
        .border(1., t.line)
        .radius(10.)
        .shadow(
            6.,
            24.,
            Color::BLACK.alpha(if t.dark { 0.36 } else { 0.16 }),
        )
        .role("dialog")
        .label("Edit graph")
        .focus_group()
        .modal(true, |s: &mut State| {
            s.escape_graph_settings();
        })
        .transition(super::motion::popover(Side::Bottom, Align::End));

    if page == GraphPopoverPage::Main {
        let mut tabs = row()
            .padding(2.)
            .gap(2.)
            .radius(6.)
            .fill(t.sidebar)
            .center_y();
        for (tab_kind, label, key) in [
            (GraphSettingsTab::Data, "Data", "data"),
            (GraphSettingsTab::Style, "Style", "style"),
        ] {
            let active = s.graph_block.settings_tab == tab_kind;
            let t_clone = target.clone();
            tabs = tabs.child(
                row()
                    .key(format!("graph-tab-{key}-{id}"))
                    .h(22.)
                    .px(9.)
                    .center_y()
                    .radius(4.)
                    .fill(if active { t.bg } else { Color::TRANSPARENT })
                    .border(1., if active { t.line } else { Color::TRANSPARENT })
                    .role("tab")
                    .checked(active)
                    .label(label)
                    .focusable(true)
                    .child(
                        rune::text(label)
                            .font(
                                TextStyle::new(
                                    11.5 * t.text_scale,
                                    if active { 600. } else { 450. },
                                )
                                .family(t.family),
                            )
                            .color(if active { t.text } else { t.muted }),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_block.settings_tab = tab_kind;
                        if tab_kind == GraphSettingsTab::Style {
                            let current = s
                                .graph_block_ref(&t_clone)
                                .and_then(|b| GraphBlock::read(b).ok())
                                .and_then(|g| g.title)
                                .unwrap_or_default();
                            s.graph_block.title_input.replace_text(&current);
                        }
                        tx.instant();
                    }),
            );
        }
        body = body
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        rune::text("Edit graph")
                            .font(TextStyle::new(13. * t.text_scale, 600.).family(t.family))
                            .color(t.text)
                            .grow(1.),
                    )
                    .child(tabs),
            )
            .child(el().w_full().h(1.).fill(t.line));
    } else {
        let sub_title = match page {
            GraphPopoverPage::Source => "Data source",
            GraphPopoverPage::Category => {
                if graph.chart.kind == ChartType::Donut {
                    "Slices"
                } else {
                    "X-axis"
                }
            }
            GraphPopoverPage::DateBucket => "Date interval",
            GraphPopoverPage::Measure => match graph.chart.kind {
                ChartType::Donut => "Values",
                ChartType::Number => "Metric",
                _ => "Y-axis",
            },
            GraphPopoverPage::Series => "Split by",
            GraphPopoverPage::Main => unreachable!(),
        };
        body = body
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(4.)
                    .child(
                        row()
                            .key(format!("graph-popover-back-{id}"))
                            .h(24.)
                            .px(5.)
                            .gap(4.)
                            .center_y()
                            .radius(5.)
                            .hover(t.hover)
                            .role("button")
                            .label("Back")
                            .focusable(true)
                            .child(rune::icon(&phosphor::CARET_LEFT, 13.).color(t.muted))
                            .child(t.sized_label("Back", 12., t.muted))
                            .on_press_tx(|s: &mut State, tx| {
                                s.graph_popover_navigate(GraphPopoverPage::Main);
                                tx.instant();
                            }),
                    )
                    .child(
                        rune::text(sub_title)
                            .font(TextStyle::new(12.5 * t.text_scale, 600.).family(t.family))
                            .color(t.text)
                            .grow(1.)
                            .align(Align::End),
                    ),
            )
            .child(el().w_full().h(1.).fill(t.line));
    }

    if let Some(error) = &s.graph_block.error {
        body = body.child(t.sized_label(error, 11.5, t.error).wrap());
    }

    body = match page {
        GraphPopoverPage::Main => match s.graph_block.settings_tab {
            GraphSettingsTab::Data => body.child(popover_data_main(&target, &graph, &resolved, t)),
            GraphSettingsTab::Style => body.child(popover_style_main(s, &target, &graph, t)),
        },
        GraphPopoverPage::Source => body.child(popover_source_subpage(s, &target, &graph, t)),
        GraphPopoverPage::Category => {
            body.child(popover_category_subpage(&target, &graph, &resolved, t))
        }
        GraphPopoverPage::DateBucket => body.child(popover_bucket_subpage(&target, &graph, t)),
        GraphPopoverPage::Measure => {
            body.child(popover_measure_subpage(&target, &graph, &resolved, t))
        }
        GraphPopoverPage::Series => {
            body.child(popover_series_subpage(&target, &graph, &resolved, t))
        }
    };

    Some(body.anchored_fit(anchor, Side::Bottom, Align::End, 6.))
}

fn kv_drill_row(key: String, label: &str, value: &str, t: Theme) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.)
        .px(6.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(t.hover)
        .role("button")
        .label(format!("{label}: {value}"))
        .focusable(true)
        .child(t.sized_label(label, 12.5, t.muted))
        .child(el().grow(1.))
        .child(t.sized_label(value, 12.5, t.text).max_w(148.).truncate())
        .child(rune::icon(&phosphor::CARET_RIGHT, 12.).color(t.faint))
}

fn check_row(key: String, label: &str, selected: bool, t: Theme) -> El {
    row()
        .key(key)
        .w_full()
        .h(28.)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(5.)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(t.hover)
        .role("menuitemradio")
        .checked(selected)
        .label(label)
        .focusable(true)
        .child(
            t.sized_label(label, 12.5, t.text)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .children(selected.then(|| rune::icon(&phosphor::CHECK, 13.).color(t.blue)))
}

fn toggle_switch_row(key: String, label: &str, on: bool, t: Theme) -> El {
    row()
        .key(key)
        .w_full()
        .h(28.)
        .px(6.)
        .center_y()
        .radius(5.)
        .hover(t.hover)
        .role("switch")
        .checked(on)
        .label(label)
        .focusable(true)
        .child(t.sized_label(label, 12.5, t.text).grow(1.))
        .child({
            let track = row()
                .size(28., 16.)
                .px(2.)
                .center_y()
                .radius(999.)
                .fill(if on { t.blue } else { t.line })
                .child(el().size(12., 12.).radius(6.).fill(Color::WHITE));
            if on {
                track.justify_end()
            } else {
                track.justify_start()
            }
        })
}

fn category_display_name(chart: &ChartConfig, resolved: &ResolvedSource) -> String {
    match resolved {
        ResolvedSource::Database { database, .. } => database
            .properties
            .iter()
            .find(|p| Some(&p.id) == chart.category_property_id.as_ref())
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Select…".into()),
        ResolvedSource::SimpleTable { columns, .. } => columns
            .iter()
            .find(|c| Some(&c.id) == chart.category_property_id.as_ref())
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Select…".into()),
        _ => "Select…".into(),
    }
}

fn series_display_name(chart: &ChartConfig, resolved: &ResolvedSource) -> String {
    if chart.series_property_id.is_none() {
        return "None".into();
    }
    match resolved {
        ResolvedSource::Database { database, .. } => database
            .properties
            .iter()
            .find(|p| Some(&p.id) == chart.series_property_id.as_ref())
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "None".into()),
        ResolvedSource::SimpleTable { columns, .. } => columns
            .iter()
            .find(|c| Some(&c.id) == chart.series_property_id.as_ref())
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "None".into()),
        _ => "None".into(),
    }
}

fn measure_display_name(chart: &ChartConfig, resolved: &ResolvedSource) -> String {
    if chart.aggregation == Aggregate::Count {
        return "Count".into();
    }
    let field = match resolved {
        ResolvedSource::Database { database, .. } => database
            .properties
            .iter()
            .find(|p| Some(&p.id) == chart.value_property_id.as_ref())
            .map(|p| p.name.as_str())
            .unwrap_or("Select…"),
        ResolvedSource::SimpleTable { columns, .. } => columns
            .iter()
            .find(|c| Some(&c.id) == chart.value_property_id.as_ref())
            .map(|c| c.name.as_str())
            .unwrap_or("Select…"),
        _ => "Select…",
    };
    format!("{} · {field}", agg_short(chart.aggregation))
}

fn is_date_category(chart: &ChartConfig, resolved: &ResolvedSource) -> bool {
    matches!(
        resolved,
        ResolvedSource::Database { database, .. }
            if database.properties.iter().any(|p| {
                p.kind == PropertyKind::Date
                    && chart.category_property_id.as_deref() == Some(p.id.as_str())
            })
    )
}

fn popover_data_main(
    target: &GraphBlockTarget,
    graph: &GraphBlock,
    resolved: &ResolvedSource,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let chart = &graph.chart;

    // 5-icon Phosphor segmented chart type bar
    let mut type_bar = row()
        .w_full()
        .padding(3.)
        .gap(3.)
        .radius(7.)
        .fill(t.sidebar);
    for (kind, label, key) in [
        (ChartType::VerticalBar, "Vertical bar", "bar"),
        (ChartType::HorizontalBar, "Horizontal bar", "horizontal"),
        (ChartType::Line, "Line", "line"),
        (ChartType::Donut, "Donut", "donut"),
        (ChartType::Number, "Number", "number"),
    ] {
        let active = chart.kind == kind;
        let t_clone = target.clone();
        type_bar = type_bar.child(
            row()
                .key(format!("graph-type-{key}-{id}"))
                .grow(1.)
                .h(28.)
                .center()
                .radius(5.)
                .fill(if active { t.bg } else { Color::TRANSPARENT })
                .border(1., if active { t.line } else { Color::TRANSPARENT })
                .hover(if active { t.bg } else { t.hover })
                .role("radio")
                .checked(active)
                .label(label)
                .help(label)
                .focusable(true)
                .child(rune::icon(chart_type_icon(kind), 15.).color(if active {
                    t.text
                } else {
                    t.muted
                }))
                .on_press_tx(move |s: &mut State, tx| {
                    s.graph_set_kind(t_clone.clone(), kind);
                    tx.instant();
                }),
        );
    }

    let mut rows = col().w_full().gap(2.);

    rows = rows.child(
        kv_drill_row(
            format!("graph-row-source-{id}"),
            "Source",
            &source_summary(resolved),
            t,
        )
        .on_press_tx(|s: &mut State, tx| {
            s.graph_popover_navigate(GraphPopoverPage::Source);
            tx.instant();
        }),
    );

    if chart.kind != ChartType::Number {
        let cat_label = if chart.kind == ChartType::Donut {
            "Slices"
        } else {
            "X-axis"
        };
        rows = rows.child(
            kv_drill_row(
                format!("graph-row-category-{id}"),
                cat_label,
                &category_display_name(chart, resolved),
                t,
            )
            .on_press_tx(|s: &mut State, tx| {
                s.graph_popover_navigate(GraphPopoverPage::Category);
                tx.instant();
            }),
        );

        if is_date_category(chart, resolved) {
            rows = rows.child(
                kv_drill_row(
                    format!("graph-row-bucket-{id}"),
                    "Interval",
                    bucket_label(chart.date_bucket),
                    t,
                )
                .on_press_tx(|s: &mut State, tx| {
                    s.graph_popover_navigate(GraphPopoverPage::DateBucket);
                    tx.instant();
                }),
            );
        }
    }

    let val_label = match chart.kind {
        ChartType::Donut => "Values",
        ChartType::Number => "Metric",
        _ => "Y-axis",
    };
    rows = rows.child(
        kv_drill_row(
            format!("graph-row-measure-{id}"),
            val_label,
            &measure_display_name(chart, resolved),
            t,
        )
        .on_press_tx(|s: &mut State, tx| {
            s.graph_popover_navigate(GraphPopoverPage::Measure);
            tx.instant();
        }),
    );

    if chart.kind != ChartType::Number {
        rows = rows.child(
            kv_drill_row(
                format!("graph-row-series-{id}"),
                "Split by",
                &series_display_name(chart, resolved),
                t,
            )
            .on_press_tx(|s: &mut State, tx| {
                s.graph_popover_navigate(GraphPopoverPage::Series);
                tx.instant();
            }),
        );
    }

    if chart.supports_cumulative() {
        let t_cum = target.clone();
        rows = rows.child(
            toggle_switch_row(
                format!("graph-toggle-cumulative-{id}"),
                "Cumulative",
                chart.cumulative,
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.graph_toggle_cumulative(t_cum.clone());
                tx.instant();
            }),
        );
    }

    col()
        .w_full()
        .gap(8.)
        .child(type_bar)
        .child(el().w_full().h(1.).fill(t.line))
        .child(rows)
}

fn popover_style_main(s: &State, target: &GraphBlockTarget, graph: &GraphBlock, t: Theme) -> El {
    let id = &target.block_id;

    // Color palette swatch strip
    let mut swatches = row().gap(5.).center_y();
    for (palette, label, key) in [
        (GraphPalette::Default, "Default", "default"),
        (GraphPalette::Blue, "Blue", "blue"),
        (GraphPalette::Emerald, "Emerald", "emerald"),
        (GraphPalette::Amber, "Amber", "amber"),
        (GraphPalette::Violet, "Violet", "violet"),
        (GraphPalette::Coral, "Coral", "coral"),
        (GraphPalette::Monochrome, "Mono", "mono"),
    ] {
        let active = graph.style.palette == palette;
        let t_clone = target.clone();
        let swatch = charts::palette_swatch(palette, t);
        swatches = swatches.child(
            row()
                .key(format!("graph-palette-{key}-{id}"))
                .size(20., 20.)
                .center()
                .radius(999.)
                .border(1.5, if active { t.text } else { Color::TRANSPARENT })
                .role("radio")
                .checked(active)
                .label(format!("Color palette {label}"))
                .help(label)
                .focusable(true)
                .child(el().size(13., 13.).radius(6.5).fill(swatch))
                .on_press_tx(move |s: &mut State, tx| {
                    s.graph_set_palette(t_clone.clone(), palette);
                    tx.instant();
                }),
        );
    }

    // Card style 3-way segmented control
    let mut card_seg = row().padding(2.).gap(2.).radius(6.).fill(t.sidebar);
    for (card_style, label, key) in [
        (GraphCardStyle::Card, "Card", "card"),
        (GraphCardStyle::Outline, "Outline", "outline"),
        (GraphCardStyle::Minimal, "Minimal", "minimal"),
    ] {
        let active = graph.style.card == card_style;
        let t_clone = target.clone();
        card_seg = card_seg.child(
            row()
                .key(format!("graph-card-style-{key}-{id}"))
                .h(22.)
                .px(8.)
                .center_y()
                .radius(4.)
                .fill(if active { t.bg } else { Color::TRANSPARENT })
                .border(1., if active { t.line } else { Color::TRANSPARENT })
                .role("radio")
                .checked(active)
                .label(label)
                .focusable(true)
                .child(t.sized_label(label, 11.5, if active { t.text } else { t.muted }))
                .on_press_tx(move |s: &mut State, tx| {
                    s.graph_set_card_style(t_clone.clone(), card_style);
                    tx.instant();
                }),
        );
    }

    // Height 4-way segmented control
    let active_height = height_preset_label(graph.height);
    let mut height_seg = row().padding(2.).gap(2.).radius(6.).fill(t.sidebar);
    for (label, px) in HEIGHT_PRESETS {
        let active = active_height == label;
        let t_clone = target.clone();
        height_seg = height_seg.child(
            row()
                .key(format!("graph-height-preset-{label}-{id}"))
                .h(22.)
                .px(8.)
                .center_y()
                .radius(4.)
                .fill(if active { t.bg } else { Color::TRANSPARENT })
                .border(1., if active { t.line } else { Color::TRANSPARENT })
                .role("radio")
                .checked(active)
                .label(format!("Height {label}"))
                .focusable(true)
                .child(t.sized_label(label, 11.5, if active { t.text } else { t.muted }))
                .on_press_tx(move |s: &mut State, tx| {
                    s.graph_set_height(t_clone.clone(), px);
                    tx.instant();
                }),
        );
    }

    let t_title_change = target.clone();
    let t_title_submit = target.clone();
    let title_field = super::inputs::field(
        &s.graph_block.title_input,
        &format!("graph-title-input-{id}"),
        "Automatic title",
        t,
    )
    .label("Graph title")
    .on_edit(|s: &mut State| &mut s.graph_block.title_input)
    .on_input_change(move |s: &mut State, tx| {
        s.graph_apply_title(t_title_change.clone());
        tx.instant();
    })
    .on_submit(move |s: &mut State, tx| {
        s.graph_apply_title(t_title_submit.clone());
        tx.instant();
    });

    let t_hdr = target.clone();
    let t_leg = target.clone();
    let t_val = target.clone();

    col()
        .w_full()
        .gap(8.)
        .child(
            row()
                .w_full()
                .px(4.)
                .center_y()
                .justify_between()
                .child(t.sized_label("Color", 12., t.muted))
                .child(swatches),
        )
        .child(
            row()
                .w_full()
                .px(4.)
                .center_y()
                .justify_between()
                .child(t.sized_label("Card", 12., t.muted))
                .child(card_seg),
        )
        .child(
            row()
                .w_full()
                .px(4.)
                .center_y()
                .justify_between()
                .child(t.sized_label("Height", 12., t.muted))
                .child(height_seg),
        )
        .child(el().w_full().h(1.).fill(t.line))
        .child(
            col()
                .w_full()
                .gap(2.)
                .child(
                    toggle_switch_row(
                        format!("graph-toggle-header-{id}"),
                        "Show header",
                        graph.style.show_title,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_toggle_show_title(t_hdr.clone());
                        tx.instant();
                    }),
                )
                .child(
                    toggle_switch_row(
                        format!("graph-toggle-legend-{id}"),
                        "Show legend",
                        graph.style.show_legend,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_toggle_show_legend(t_leg.clone());
                        tx.instant();
                    }),
                )
                .child(
                    toggle_switch_row(
                        format!("graph-toggle-values-{id}"),
                        "Show values",
                        graph.style.show_values,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_toggle_show_values(t_val.clone());
                        tx.instant();
                    }),
                ),
        )
        .child(el().w_full().h(1.).fill(t.line))
        .child(
            col()
                .w_full()
                .gap(4.)
                .child(t.sized_label("Title", 11.5, t.muted).px(4.))
                .child(title_field),
        )
}

fn popover_source_subpage(
    s: &State,
    target: &GraphBlockTarget,
    graph: &GraphBlock,
    t: Theme,
) -> El {
    let id = &target.block_id;
    col()
        .w_full()
        .gap(8.)
        .child(
            super::inputs::field(
                &s.graph_block.source_input,
                &format!("graph-source-search-{id}"),
                "Search databases…",
                t,
            )
            .label("Search databases")
            .on_edit(|s: &mut State| &mut s.graph_block.source_input)
            .on_input_change(|s: &mut State, tx| {
                s.graph_block.source_search = s.graph_block.source_input.text.clone();
                tx.instant();
            })
            .on_submit(|s: &mut State, tx| {
                s.graph_block.source_search = s.graph_block.source_input.text.clone();
                tx.instant();
            }),
        )
        .child(
            col()
                .w_full()
                .min_h(0.)
                .max_h(310.)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(source_choices_list(s, target, graph.source.as_ref(), 12, t)),
        )
}

fn popover_category_subpage(
    target: &GraphBlockTarget,
    graph: &GraphBlock,
    resolved: &ResolvedSource,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let mut list = col()
        .w_full()
        .min_h(0.)
        .max_h(300.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .gap(2.);

    match resolved {
        ResolvedSource::Database { database, .. } => {
            for prop in database
                .properties
                .iter()
                .filter(|p| supported_db_property(p.kind))
            {
                let selected =
                    graph.chart.category_property_id.as_deref() == Some(prop.id.as_str());
                let t_clone = target.clone();
                let pid = prop.id.clone();
                list = list.child(
                    check_row(
                        format!("graph-category-{}-{id}", prop.id),
                        &prop.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_category(t_clone.clone(), pid.clone());
                        tx.instant();
                    }),
                );
            }
        }
        ResolvedSource::SimpleTable { columns, .. } => {
            for col_meta in columns {
                let selected =
                    graph.chart.category_property_id.as_deref() == Some(col_meta.id.as_str());
                let t_clone = target.clone();
                let cid = col_meta.id.clone();
                list = list.child(
                    check_row(
                        format!("graph-category-{}-{id}", col_meta.index),
                        &col_meta.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_category(t_clone.clone(), cid.clone());
                        tx.instant();
                    }),
                );
            }
        }
        _ => {
            list = list.child(t.sized_label("Loading fields…", 12., t.muted).px(8.));
        }
    }
    list
}

fn popover_series_subpage(
    target: &GraphBlockTarget,
    graph: &GraphBlock,
    resolved: &ResolvedSource,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let t_none = target.clone();
    let mut list = col()
        .w_full()
        .min_h(0.)
        .max_h(300.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .gap(2.)
        .child(
            check_row(
                format!("graph-series-none-{id}"),
                "None",
                graph.chart.series_property_id.is_none(),
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.graph_set_series(t_none.clone(), None);
                tx.instant();
            }),
        );

    match resolved {
        ResolvedSource::Database { database, .. } => {
            for prop in database
                .properties
                .iter()
                .filter(|p| supported_db_property(p.kind))
            {
                let selected = graph.chart.series_property_id.as_deref() == Some(prop.id.as_str());
                let t_clone = target.clone();
                let pid = prop.id.clone();
                list = list.child(
                    check_row(
                        format!("graph-series-{}-{id}", prop.id),
                        &prop.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_series(t_clone.clone(), Some(pid.clone()));
                        tx.instant();
                    }),
                );
            }
        }
        ResolvedSource::SimpleTable { columns, .. } => {
            for col_meta in columns {
                let selected =
                    graph.chart.series_property_id.as_deref() == Some(col_meta.id.as_str());
                let t_clone = target.clone();
                let cid = col_meta.id.clone();
                list = list.child(
                    check_row(
                        format!("graph-series-{}-{id}", col_meta.index),
                        &col_meta.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_series(t_clone.clone(), Some(cid.clone()));
                        tx.instant();
                    }),
                );
            }
        }
        _ => {}
    }
    list
}

fn popover_bucket_subpage(target: &GraphBlockTarget, graph: &GraphBlock, t: Theme) -> El {
    let id = &target.block_id;
    let mut list = col().w_full().gap(2.);
    for (bucket, key) in [
        (DateBucket::Day, "day"),
        (DateBucket::Week, "week"),
        (DateBucket::Month, "month"),
        (DateBucket::Quarter, "quarter"),
        (DateBucket::Year, "year"),
    ] {
        let t_clone = target.clone();
        list = list.child(
            check_row(
                format!("graph-bucket-{key}-{id}"),
                bucket_label(bucket),
                graph.chart.date_bucket == bucket,
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.graph_set_bucket(t_clone.clone(), bucket);
                tx.instant();
            }),
        );
    }
    list
}

fn popover_measure_subpage(
    target: &GraphBlockTarget,
    graph: &GraphBlock,
    resolved: &ResolvedSource,
    t: Theme,
) -> El {
    let id = &target.block_id;
    let mut calcs = col()
        .w_full()
        .gap(2.)
        .child(t.sized_label("Calculation", 11.5, t.muted).px(6.));
    for (agg, key) in [
        (Aggregate::Count, "count"),
        (Aggregate::Sum, "sum"),
        (Aggregate::Average, "average"),
        (Aggregate::Min, "min"),
        (Aggregate::Max, "max"),
    ] {
        let t_clone = target.clone();
        calcs = calcs.child(
            check_row(
                format!("graph-calc-{key}-{id}"),
                agg_long(agg),
                graph.chart.aggregation == agg,
                t,
            )
            .on_press_tx(move |s: &mut State, tx| {
                s.graph_set_calculation(t_clone.clone(), agg);
                tx.instant();
            }),
        );
    }

    let mut fields = col()
        .w_full()
        .gap(2.)
        .child(t.sized_label("Numeric property", 11.5, t.muted).px(6.));
    let mut has_fields = false;
    match resolved {
        ResolvedSource::Database { database, .. } => {
            for prop in database.properties.iter().filter(|p| {
                matches!(
                    p.kind,
                    PropertyKind::Number | PropertyKind::Formula | PropertyKind::Rollup
                )
            }) {
                has_fields = true;
                let selected = graph.chart.aggregation != Aggregate::Count
                    && graph.chart.value_property_id.as_deref() == Some(prop.id.as_str());
                let t_clone = target.clone();
                let pid = prop.id.clone();
                fields = fields.child(
                    check_row(
                        format!("graph-value-{}-{id}", prop.id),
                        &prop.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_value_property(t_clone.clone(), pid.clone());
                        tx.instant();
                    }),
                );
            }
        }
        ResolvedSource::SimpleTable { columns, .. } => {
            let any_numeric = columns.iter().any(|c| c.numeric);
            for col_meta in columns.iter().filter(|c| !any_numeric || c.numeric) {
                has_fields = true;
                let selected = graph.chart.aggregation != Aggregate::Count
                    && graph.chart.value_property_id.as_deref() == Some(col_meta.id.as_str());
                let t_clone = target.clone();
                let cid = col_meta.id.clone();
                fields = fields.child(
                    check_row(
                        format!("graph-value-{}-{id}", col_meta.index),
                        &col_meta.name,
                        selected,
                        t,
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.graph_set_value_property(t_clone.clone(), cid.clone());
                        tx.instant();
                    }),
                );
            }
        }
        _ => {}
    }

    let mut body = col().w_full().gap(8.).child(calcs);
    if has_fields {
        body = body.child(el().w_full().h(1.).fill(t.line)).child(fields);
    }
    body
}
