use super::phosphor::{CARET_DOWN, CHECK, CHECK_SQUARE, FUNNEL_SIMPLE, PLUS, SQUARE, TRASH};
use super::theme::Theme;
use crate::filter_builder::{
    Conjunction, FilterConditionDraft, FilterField, FilterGroupDraft, FilterNodeDraft,
    FilterTarget, OpenPicker, operator_label, operators_for_kind, selected_option_values,
};
use crate::state::State;
use moss_core::{FilterOp, PropertyKind};
use rune::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

const MAX_GROUP_DEPTH: usize = 2;

thread_local! {
    static TOOLBAR_BTN_WIDTH_CACHE: RefCell<HashMap<usize, f32>> = RefCell::new(HashMap::new());
}

fn hash_json(v: &serde_json::Value, h: &mut impl Hasher) {
    match v {
        serde_json::Value::Null => 0u8.hash(h),
        serde_json::Value::Bool(b) => {
            1u8.hash(h);
            b.hash(h);
        }
        serde_json::Value::Number(n) => {
            2u8.hash(h);
            if let Some(i) = n.as_i64() {
                0u8.hash(h);
                i.hash(h);
            } else if let Some(u) = n.as_u64() {
                1u8.hash(h);
                u.hash(h);
            } else if let Some(f) = n.as_f64() {
                2u8.hash(h);
                f.to_bits().hash(h);
            }
        }
        serde_json::Value::String(s) => {
            3u8.hash(h);
            s.hash(h);
        }
        serde_json::Value::Array(arr) => {
            4u8.hash(h);
            arr.len().hash(h);
            for item in arr {
                hash_json(item, h);
            }
        }
        serde_json::Value::Object(map) => {
            5u8.hash(h);
            map.len().hash(h);
            for (k, val) in map {
                k.hash(h);
                hash_json(val, h);
            }
        }
    }
}

fn hash_condition(
    cond: &FilterConditionDraft,
    fields_fp: u64,
    t: Theme,
    h: &mut impl Hasher,
) {
    cond.id.hash(h);
    cond.field_key.hash(h);
    cond.field_name.hash(h);
    std::mem::discriminant(&cond.field_kind).hash(h);
    std::mem::discriminant(&cond.op).hash(h);
    hash_json(&cond.value, h);
    cond.text_input.hash(h);
    if cond.text_input.focused {
        t.caret_visible.hash(h);
    }
    if matches!(
        cond.field_kind,
        PropertyKind::Select | PropertyKind::MultiSelect | PropertyKind::Status
    ) {
        fields_fp.hash(h);
    }
    t.dark.hash(h);
    t.bg.r.to_bits().hash(h);
}

pub(crate) fn active_filter_count(s: &State) -> usize {
    s.active_view_filter_count()
}

pub(crate) fn toolbar_button_with_count(s: &State, count: usize, t: Theme) -> El {
    let is_open = s.filter_builder.is_some();
    rune::memo(
        "db-filter-builder",
        (count, is_open, t.dark, t.bg.r.to_bits()),
        || {
            let label_text = match count {
                0 => "Filter".to_owned(),
                1 => "1 filter".to_owned(),
                n => format!("{n} filters"),
            };
            let green_dot = super::property_value::option_tag_dot("green", t.dark);
            let green_fill = super::property_value::option_tag_fill("green", t.dark);
            let bg = if count > 0 {
                green_fill
            } else if is_open {
                t.selected
            } else {
                Color::TRANSPARENT
            };
            let fg = if count > 0 { green_dot } else { t.muted };
            let border_color = if count > 0 {
                green_dot.alpha(if t.dark { 0.45 } else { 0.38 })
            } else {
                Color::TRANSPARENT
            };
            row()
                .h(30.)
                .px(9.)
                .gap(5.)
                .center_y()
                .radius(6.)
                .fill(bg)
                .border(1., border_color)
                .hover(if count > 0 {
                    green_dot.alpha(if t.dark { 0.28 } else { 0.22 })
                } else {
                    t.hover
                })
                .press(t.selected)
                .role("button")
                .label(&label_text)
                .focusable(true)
                .child(rune::icon(&FUNNEL_SIMPLE, 15.).color(fg))
                .child(
                    rune::text(&label_text)
                        .font(TextStyle::new(13.5, 500.).family(Family::Sans))
                        .color(if count > 0 { t.text } else { t.text }),
                )
                .on_press_tx(|s: &mut State, tx| {
                    s.toggle_filter_builder(Some("db-filter-builder".into()));
                    tx.instant();
                })
        },
    )
}

pub(crate) fn toolbar_button_width_for_count(count: usize) -> f32 {
    TOOLBAR_BTN_WIDTH_CACHE.with(|cell| {
        if let Some(&w) = cell.borrow().get(&count) {
            return w;
        }
        let label = match count {
            0 => "Filter".to_owned(),
            1 => "1 filter".to_owned(),
            n => format!("{n} filters"),
        };
        let text_w = rune::text::measure(
            &label,
            &[],
            TextStyle::new(13.5, 500.).family(Family::Sans),
            None,
        )
        .0;
        let w = text_w + 42.;
        let mut map = cell.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert(count, w);
        w
    })
}

fn target_matches_active_tab(s: &State, target: &FilterTarget) -> bool {
    let Some(tab) = s.tab() else {
        return false;
    };
    let Some(db) = tab.database.as_ref() else {
        return false;
    };
    let Some(view) = db.views.get(tab.view) else {
        return false;
    };
    match target {
        FilterTarget::View {
            database_id,
            view_id,
        }
        | FilterTarget::DashboardGlobal {
            database_id,
            view_id,
        }
        | FilterTarget::DashboardWidget {
            database_id,
            view_id,
            ..
        } => db.id == *database_id && view.id == *view_id,
    }
}

pub fn popup(s: &State, t: Theme) -> Option<El> {
    let builder = s.filter_builder.as_ref()?;
    if !target_matches_active_tab(s, &builder.target) {
        return None;
    }
    let fields_fp = builder.draft_rev;

    let (heading_str, widget_scope): (std::borrow::Cow<'_, str>, bool) = match &builder.target {
        FilterTarget::View { .. } => (std::borrow::Cow::Borrowed("In this view, show records"), false),
        FilterTarget::DashboardGlobal { .. } => (
            std::borrow::Cow::Borrowed("In this dashboard, show records"),
            false,
        ),
        FilterTarget::DashboardWidget { widget_id, .. } => {
            let title = s
                .database_views
                .dashboard
                .widgets
                .get(widget_id)
                .and_then(|v| v.as_ref().ok())
                .map(|d| d.view.name.as_str())
                .unwrap_or("Widget");
            (std::borrow::Cow::Owned(format!("In \"{title}\", show records")), true)
        }
    };

    let mut content_hasher = std::collections::hash_map::DefaultHasher::new();
    builder.draft_rev.hash(&mut content_hasher);
    builder.root.id.hash(&mut content_hasher);
    builder.fields.len().hash(&mut content_hasher);
    heading_str.hash(&mut content_hasher);
    widget_scope.hash(&mut content_hasher);
    builder.error.hash(&mut content_hasher);
    t.dark.hash(&mut content_hasher);
    t.bg.r.to_bits().hash(&mut content_hasher);
    if let Some((fid, edit)) = builder.focused_text_input() {
        fid.hash(&mut content_hasher);
        edit.hash(&mut content_hasher);
        t.caret_visible.hash(&mut content_hasher);
    }
    let content_version = content_hasher.finish();

    let content = rune::memo("filter-builder-content", content_version, || {
        let fields = &builder.fields;
        let root_id = builder.root.id.clone();

        let mut content = col().w_full().gap(10.);

        // Subtle header row
        let mut header = row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(
                rune::text(heading_str.as_ref())
                    .font(TextStyle::new(13., 500.).family(Family::Sans))
                    .color(t.muted)
                    .grow(1.),
            );
        if widget_scope {
            header = header.child(
                row()
                    .key("filter-switch-all-widgets")
                    .h(24.)
                    .px(8.)
                    .center_y()
                    .radius(999.)
                    .border(1., t.line)
                    .hover(t.hover)
                    .role("button")
                    .label("Switch to all widgets")
                    .focusable(true)
                    .child(
                        rune::text("All widgets")
                            .font(TextStyle::new(11.5, 500.).family(Family::Sans))
                            .color(t.muted),
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        s.open_filter_builder(Some("db-filter-builder".into()));
                        tx.instant();
                    }),
            );
        }
        content = content.child(header);

        // Conditions list or calm empty state
        if builder.root.items.is_empty() {
            content = content.child(
                row()
                    .key("filter-empty-state")
                    .w_full()
                    .py(6.)
                    .child(
                        rune::text("No filter conditions are applied.")
                            .font(TextStyle::new(13., 400.).family(Family::Sans))
                            .color(t.muted),
                    ),
            );
        } else {
            content = content.child(
                col()
                    .key("filter-conditions-scroll")
                    .w_full()
                    .max_h(340.)
                    .min_h(0.)
                    .gap(8.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(render_group(&builder.root, 0, &fields, fields_fp, t)),
            );
        }

        if let Some(error) = &builder.error {
            content = content.child(
                rune::text(error)
                    .font(TextStyle::new(12., 400.).family(Family::Sans))
                    .color(t.error),
            );
        }

        // Footer: + Add condition | + Add condition group | Clear all
        let add_cond_gid = root_id.clone();
        let add_group_gid = root_id;
        let mut footer = row()
            .w_full()
            .pt(4.)
            .center_y()
            .gap(12.)
            .child(
                row()
                    .key("filter-add-condition")
                    .h(28.)
                    .px(8.)
                    .gap(5.)
                    .center_y()
                    .radius(6.)
                    .hover(t.hover)
                    .role("button")
                    .label("Add condition")
                    .focusable(true)
                    .child(rune::icon(&PLUS, 13.).color(t.text))
                    .child(
                        rune::text("Add condition")
                            .font(TextStyle::new(13., 500.).family(Family::Sans))
                            .color(t.text),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.filter_builder_add_condition(&add_cond_gid);
                        tx.instant();
                    }),
            )
            .child(
                row()
                    .key("filter-add-group")
                    .h(28.)
                    .px(8.)
                    .gap(5.)
                    .center_y()
                    .radius(6.)
                    .hover(t.hover)
                    .role("button")
                    .label("Add condition group")
                    .focusable(true)
                    .child(rune::icon(&PLUS, 13.).color(t.text))
                    .child(
                        rune::text("Add condition group")
                            .font(TextStyle::new(13., 500.).family(Family::Sans))
                            .color(t.text),
                    )
                    .on_press_tx(move |s: &mut State, tx| {
                        s.filter_builder_add_group(&add_group_gid);
                        tx.instant();
                    }),
            )
            .child(el().grow(1.));

        if !builder.root.items.is_empty() {
            footer = footer.child(
                row()
                    .key("filter-clear-all")
                    .h(28.)
                    .px(8.)
                    .center_y()
                    .radius(6.)
                    .hover(t.hover)
                    .role("button")
                    .label("Clear all filters")
                    .focusable(true)
                    .child(
                        rune::text("Clear all")
                            .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                            .color(t.muted),
                    )
                    .on_press_tx(|s: &mut State, tx| {
                        s.filter_builder_clear_all();
                        tx.instant();
                    }),
            );
        }

        content.child(footer)
    });

    let panel = col()
        .key("filter-builder-popup")
        .w(660.)
        .max_w(660.)
        .padding(16.)
        .fill(t.menu)
        .radius(10.)
        .border(1., t.line)
        .shadow(4., 18., Color::BLACK.alpha(if t.dark { 0.36 } else { 0.14 }))
        .role("dialog")
        .label("Filter conditions")
        .focus_group()
        .focus_return(&builder.anchor)
        .modal(true, |s: &mut State| {
            if let Some(b) = &mut s.filter_builder {
                if b.open_picker.is_some() {
                    b.open_picker = None;
                } else {
                    s.close_filter_builder();
                }
            }
        })
        .transition(Transition::opacity())
        .child(content);

    Some(panel.anchored_fit(builder.anchor.clone(), Side::Bottom, Align::End, 6.))
}

fn render_group(
    group: &FilterGroupDraft,
    depth: usize,
    fields: &[FilterField],
    fields_fp: u64,
    t: Theme,
) -> El {
    let mut list = col().w_full().gap(8.);
    for (index, item) in group.items.iter().enumerate() {
        let conj_slot = conjunction_cell(&group.id, group.conjunction, index, t);
        let body = match item {
            FilterNodeDraft::Condition(cond) => render_condition(cond, fields, fields_fp, t),
            FilterNodeDraft::Group(sub) => {
                render_nested_group(sub, depth + 1, fields, fields_fp, t)
            }
        };
        list = list.child(
            row()
                .w_full()
                .gap(8.)
                .child(conj_slot)
                .child(body),
        );
    }
    list
}

fn render_nested_group(
    group: &FilterGroupDraft,
    depth: usize,
    fields: &[FilterField],
    fields_fp: u64,
    t: Theme,
) -> El {
    let bg = if depth % 2 == 1 {
        if t.dark {
            Color::WHITE.alpha(0.03)
        } else {
            Color::BLACK.alpha(0.025)
        }
    } else {
        t.menu
    };
    let gid_add = group.id.clone();
    let gid_group = group.id.clone();
    let gid_del = group.id.clone();

    let mut header = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(
            rune::text(group.conjunction.group_heading())
                .font(TextStyle::new(12.5, 500.).family(Family::Sans))
                .color(t.muted)
                .grow(1.),
        )
        .child(
            row()
                .key(format!("filter-group-add-{}", group.id))
                .size(24., 24.)
                .center()
                .radius(5.)
                .hover(t.hover)
                .role("button")
                .label("Add condition to group")
                .help("Add condition")
                .focusable(true)
                .child(rune::icon(&PLUS, 13.).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    s.filter_builder_add_condition(&gid_add);
                    tx.instant();
                }),
        );

    if depth < MAX_GROUP_DEPTH {
        header = header.child(
            row()
                .key(format!("filter-group-add-sub-{}", group.id))
                .h(24.)
                .px(6.)
                .center_y()
                .radius(5.)
                .hover(t.hover)
                .role("button")
                .label("Add nested condition group")
                .help("Add nested group")
                .focusable(true)
                .child(
                    rune::text("+ Group")
                        .font(TextStyle::new(11.5, 500.).family(Family::Sans))
                        .color(t.muted),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.filter_builder_add_group(&gid_group);
                    tx.instant();
                }),
        );
    }

    header = header.child(
        row()
            .key(format!("filter-group-delete-{}", group.id))
            .size(24., 24.)
            .center()
            .radius(5.)
            .hover(t.hover)
            .role("button")
            .label("Remove condition group")
            .help("Remove group")
            .focusable(true)
            .child(rune::icon(&TRASH, 13.).color(t.muted))
            .on_press_tx(move |s: &mut State, tx| {
                s.filter_builder_remove_node(&gid_del);
                tx.instant();
            }),
    );

    col()
        .key(format!("filter-group-{}", group.id))
        .w_full()
        .grow(1.)
        .min_w(0.)
        .padding(10.)
        .gap(8.)
        .fill(bg)
        .radius(8.)
        .border(1., t.line)
        .child(header)
        .child(render_group(group, depth, fields, fields_fp, t))
}

fn conjunction_cell(group_id: &str, conjunction: Conjunction, index: usize, t: Theme) -> El {
    let surface = if t.dark { t.bg } else { Color::WHITE };
    match index {
        0 => row()
            .w(60.)
            .min_w(60.)
            .h(32.)
            .px(4.)
            .center_y()
            .child(
                rune::text("Where")
                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                    .color(t.text),
            ),
        1 => {
            let gid = group_id.to_owned();
            row()
                .key(format!("filter-conj-{group_id}"))
                .w(60.)
                .min_w(60.)
                .h(32.)
                .px(8.)
                .gap(4.)
                .center_y()
                .radius(6.)
                .fill(surface)
                .border(1., t.line)
                .hover(t.hover)
                .role("button")
                .label(format!("Conjunction {}", conjunction.title_case()))
                .focusable(true)
                .child(
                    rune::text(conjunction.title_case())
                        .font(TextStyle::new(13., 500.).family(Family::Sans))
                        .color(t.text)
                        .grow(1.),
                )
                .child(rune::icon(&CARET_DOWN, 11.).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    if let Some(b) = &mut s.filter_builder {
                        let target = OpenPicker::Conjunction(gid.clone());
                        b.open_picker = if b.open_picker.as_ref() == Some(&target) {
                            None
                        } else {
                            Some(target)
                        };
                    }
                    tx.instant();
                })
        }
        _ => row()
            .w(60.)
            .min_w(60.)
            .h(32.)
            .px(8.)
            .center_y()
            .child(
                rune::text(conjunction.label())
                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                    .color(t.muted),
            ),
    }
}

fn render_condition(
    cond: &FilterConditionDraft,
    fields: &[FilterField],
    fields_fp: u64,
    t: Theme,
) -> El {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    hash_condition(cond, fields_fp, t, &mut h);
    let version = h.finish();
    rune::memo(format!("filter-condition-{}", cond.id), version, || {
        let surface = if t.dark { t.bg } else { Color::WHITE };
        let cid_field = cond.id.clone();
        let cid_op = cond.id.clone();
        let cid_del = cond.id.clone();

        let field_seg = row()
            .key(format!("filter-field-{}", cond.id))
            .w(148.)
            .min_w(104.)
            .h(30.)
            .px(8.)
            .gap(6.)
            .center_y()
            .corners([5., 0., 0., 5.])
            .hover(t.hover)
            .role("button")
            .label(format!("Field {}", cond.field_name))
            .focusable(true)
            .child(super::property_icons::view(cond.field_kind, t.muted))
            .child(
                rune::text(&cond.field_name)
                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                    .color(t.text)
                    .truncate()
                    .min_w(0.)
                    .grow(1.),
            )
            .child(rune::icon(&CARET_DOWN, 11.).color(t.muted))
            .on_press_tx(move |s: &mut State, tx| {
                if let Some(b) = &mut s.filter_builder {
                    let target = OpenPicker::Field(cid_field.clone());
                    b.open_picker = if b.open_picker.as_ref() == Some(&target) {
                        None
                    } else {
                        Some(target)
                    };
                }
                tx.instant();
            });

        let op_text = operator_label(cond.field_kind, cond.op);
        let op_seg = row()
            .key(format!("filter-op-{}", cond.id))
            .w(126.)
            .min_w(90.)
            .h(30.)
            .px(8.)
            .gap(4.)
            .center_y()
            .hover(t.hover)
            .role("button")
            .label(format!("Operator {op_text}"))
            .focusable(true)
            .child(
                rune::text(op_text)
                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                    .color(t.text)
                    .truncate()
                    .min_w(0.)
                    .grow(1.),
            )
            .child(rune::icon(&CARET_DOWN, 11.).color(t.muted))
            .on_press_tx(move |s: &mut State, tx| {
                if let Some(b) = &mut s.filter_builder {
                    let target = OpenPicker::Operator(cid_op.clone());
                    b.open_picker = if b.open_picker.as_ref() == Some(&target) {
                        None
                    } else {
                        Some(target)
                    };
                }
                tx.instant();
            });

        let needs_value = !matches!(cond.op, FilterOp::IsEmpty | FilterOp::IsNotEmpty);
        let mut bar = row()
            .w_full()
            .grow(1.)
            .min_w(0.)
            .h(32.)
            .padding(1.)
            .center_y()
            .fill(surface)
            .radius(6.)
            .clip_rounded(6.)
            .border(1., t.line)
            .child(field_seg)
            .child(el().w(1.).h(30.).fill(t.line))
            .child(op_seg);

        if needs_value {
            bar = bar
                .child(el().w(1.).h(30.).fill(t.line))
                .child(render_value_segment(cond, fields, t));
        } else {
            bar = bar.child(el().grow(1.));
        }

        bar.child(el().w(1.).h(30.).fill(t.line)).child(
            row()
                .key(format!("filter-delete-{}", cond.id))
                .w(31.)
                .min_w(31.)
                .h(30.)
                .center()
                .corners([0., 5., 5., 0.])
                .hover(t.hover)
                .role("button")
                .label("Remove condition")
                .focusable(true)
                .child(rune::icon(&TRASH, 14.).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    s.filter_builder_remove_node(&cid_del);
                    tx.instant();
                }),
        )
    })
}

fn render_value_segment(cond: &FilterConditionDraft, fields: &[FilterField], t: Theme) -> El {
    let cid = cond.id.clone();
    match cond.field_kind {
        PropertyKind::Select | PropertyKind::MultiSelect | PropertyKind::Status => {
            let selected = selected_option_values(&cond.value);
            let field_opts = fields
                .iter()
                .find(|f| f.key == cond.field_key)
                .map(|f| f.options.as_slice())
                .unwrap_or(&[]);

            let mut pills = row().grow(1.).min_w(0.).center_y().gap(4.);
            if selected.is_empty() {
                pills = pills.child(
                    rune::text("Select an option")
                        .font(TextStyle::new(13., 400.).family(Family::Sans))
                        .color(t.input_hint)
                        .truncate(),
                );
            } else {
                for opt_name in selected.iter().take(2) {
                    let color_name = field_opts
                        .iter()
                        .find(|(n, _)| n == opt_name)
                        .map(|(_, c)| c.as_str())
                        .unwrap_or("gray");
                    let pill_fill = super::property_value::option_tag_fill(color_name, t.dark);
                    pills = pills.child(
                        row()
                            .h(22.)
                            .px(7.)
                            .center_y()
                            .radius(999.)
                            .fill(pill_fill)
                            .child(
                                rune::text(opt_name)
                                    .font(TextStyle::new(12., 500.).family(Family::Sans))
                                    .color(t.text)
                                    .truncate(),
                            ),
                    );
                }
                if selected.len() > 2 {
                    pills = pills.child(
                        rune::text(format!("+{}", selected.len() - 2))
                            .font(TextStyle::new(11.5, 500.).family(Family::Sans))
                            .color(t.muted),
                    );
                }
            }

            row()
                .key(format!("filter-val-{}", cond.id))
                .grow(1.)
                .min_w(100.)
                .h(30.)
                .px(8.)
                .gap(4.)
                .center_y()
                .hover(t.hover)
                .role("button")
                .label(if selected.is_empty() {
                    "Select an option".to_owned()
                } else {
                    selected.join(", ")
                })
                .focusable(true)
                .child(pills)
                .child(rune::icon(&CARET_DOWN, 11.).color(t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    if let Some(b) = &mut s.filter_builder {
                        let target = OpenPicker::Value(cid.clone());
                        b.open_picker = if b.open_picker.as_ref() == Some(&target) {
                            None
                        } else {
                            Some(target)
                        };
                    }
                    tx.instant();
                })
        }
        PropertyKind::Checkbox => {
            let checked = cond.value.as_bool().unwrap_or(true);
            row()
                .key(format!("filter-val-{}", cond.id))
                .grow(1.)
                .min_w(90.)
                .h(30.)
                .px(8.)
                .gap(6.)
                .center_y()
                .hover(t.hover)
                .role("checkbox")
                .checked(checked)
                .label(if checked { "Checked" } else { "Unchecked" })
                .focusable(true)
                .child(
                    rune::icon(if checked { &CHECK_SQUARE } else { &SQUARE }, 15.)
                        .color(if checked { t.blue } else { t.muted }),
                )
                .child(
                    rune::text(if checked { "Checked" } else { "Unchecked" })
                        .font(TextStyle::new(13., 400.).family(Family::Sans))
                        .color(t.text),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    s.filter_builder_toggle_checkbox(&cid);
                    tx.instant();
                })
        }
        _ => {
            let placeholder = match cond.field_kind {
                PropertyKind::Number => "Enter a number",
                PropertyKind::Date => "YYYY-MM-DD",
                _ => "Enter a value",
            };
            let cid_edit = cid.clone();
            let cid_change = cid.clone();
            let cid_submit = cid;
            row()
                .grow(1.)
                .min_w(100.)
                .h(30.)
                .px(8.)
                .center_y()
                .child(
                    super::inputs::text(
                        &cond.text_input,
                        TextStyle::new(13., 400.).family(Family::Sans),
                        t,
                    )
                    .key(format!("filter-val-{}", cond.id))
                    .w_full()
                    .placeholder(placeholder, t.input_hint)
                    .on_edit(move |s: &mut State| {
                        s.filter_builder
                            .as_mut()
                            .unwrap()
                            .find_condition_mut(&cid_edit)
                            .map(|c| &mut c.text_input)
                            .unwrap()
                    })
                    .on_input_change(move |s: &mut State, tx| {
                        s.filter_builder_commit_text(&cid_change, false);
                        tx.instant();
                    })
                    .on_submit(move |s: &mut State, tx| {
                        s.filter_builder_commit_text(&cid_submit, true);
                        tx.instant();
                    }),
                )
        }
    }
}

pub fn picker_popup(s: &State, t: Theme) -> Option<El> {
    let builder = s.filter_builder.as_ref()?;
    if !target_matches_active_tab(s, &builder.target) {
        return None;
    }
    let picker = builder.open_picker.as_ref()?;
    let fields_fp = builder.draft_rev;

    let (anchor, width, picker_ver) = match picker {
        OpenPicker::Conjunction(gid) => {
            let current = find_group_ref(&builder.root, gid)
                .map(|g| g.conjunction)
                .unwrap_or(Conjunction::All);
            let mut h = std::collections::hash_map::DefaultHasher::new();
            0u8.hash(&mut h);
            gid.hash(&mut h);
            std::mem::discriminant(&current).hash(&mut h);
            t.dark.hash(&mut h);
            t.bg.r.to_bits().hash(&mut h);
            (format!("filter-conj-{gid}"), 190., h.finish())
        }
        OpenPicker::Field(cid) => {
            let current_key = find_condition_ref(&builder.root, cid)
                .map(|c| c.field_key.as_str())
                .unwrap_or("");
            let mut h = std::collections::hash_map::DefaultHasher::new();
            1u8.hash(&mut h);
            cid.hash(&mut h);
            current_key.hash(&mut h);
            fields_fp.hash(&mut h);
            t.dark.hash(&mut h);
            t.bg.r.to_bits().hash(&mut h);
            (format!("filter-field-{cid}"), 220., h.finish())
        }
        OpenPicker::Operator(cid) => {
            let cond = find_condition_ref(&builder.root, cid)?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            2u8.hash(&mut h);
            cid.hash(&mut h);
            std::mem::discriminant(&cond.field_kind).hash(&mut h);
            std::mem::discriminant(&cond.op).hash(&mut h);
            t.dark.hash(&mut h);
            t.bg.r.to_bits().hash(&mut h);
            (format!("filter-op-{cid}"), 190., h.finish())
        }
        OpenPicker::Value(cid) => {
            let cond = find_condition_ref(&builder.root, cid)?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            3u8.hash(&mut h);
            cid.hash(&mut h);
            cond.field_key.hash(&mut h);
            hash_json(&cond.value, &mut h);
            fields_fp.hash(&mut h);
            t.dark.hash(&mut h);
            t.bg.r.to_bits().hash(&mut h);
            (format!("filter-val-{cid}"), 220., h.finish())
        }
    };

    let body = rune::memo("filter-builder-picker-body", picker_ver, || {
        match picker {
            OpenPicker::Conjunction(gid) => {
                let current = find_group_ref(&builder.root, gid)
                    .map(|g| g.conjunction)
                    .unwrap_or(Conjunction::All);
                let mut list = col().w_full().gap(2.);
                for (conj, title, desc) in [
                    (Conjunction::All, "And", "All conditions match"),
                    (Conjunction::Any, "Or", "Any condition matches"),
                ] {
                    let active = current == conj;
                    let g = gid.clone();
                    list = list.child(
                        row()
                            .key(format!("filter-pick-conj-{gid}-{}", conj.label()))
                            .w_full()
                            .px(8.)
                            .py(6.)
                            .gap(6.)
                            .center_y()
                            .radius(5.)
                            .fill(if active { t.selected } else { Color::TRANSPARENT })
                            .hover(t.hover)
                            .role("menuitemradio")
                            .checked(active)
                            .label(title)
                            .focusable(true)
                            .child(
                                col()
                                    .grow(1.)
                                    .gap(1.)
                                    .child(
                                        rune::text(title)
                                            .font(TextStyle::new(13., 500.).family(Family::Sans))
                                            .color(t.text),
                                    )
                                    .child(
                                        rune::text(desc)
                                            .font(TextStyle::new(11.5, 400.).family(Family::Sans))
                                            .color(t.muted),
                                    ),
                            )
                            .children(active.then(|| rune::icon(&CHECK, 13.).color(t.blue)))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.filter_builder_set_conjunction(&g, conj);
                                tx.instant();
                            }),
                    );
                }
                list
            }
            OpenPicker::Field(cid) => {
                let fields = &builder.fields;
                let current_key = find_condition_ref(&builder.root, cid)
                    .map(|c| c.field_key.as_str())
                    .unwrap_or("");
                let mut list = col().w_full().gap(2.);
                for field in fields.iter() {
                    let active = field.key == current_key;
                    let c_id = cid.clone();
                    let f_key = field.key.clone();
                    list = list.child(
                        row()
                            .key(format!("filter-pick-field-{cid}-{}", field.key))
                            .w_full()
                            .h(30.)
                            .px(8.)
                            .gap(7.)
                            .center_y()
                            .radius(5.)
                            .fill(if active { t.selected } else { Color::TRANSPARENT })
                            .hover(t.hover)
                            .role("menuitemradio")
                            .checked(active)
                            .label(&field.name)
                            .focusable(true)
                            .child(super::property_icons::view(field.kind, t.muted))
                            .child(
                                rune::text(&field.name)
                                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                                    .color(t.text)
                                    .truncate()
                                    .min_w(0.)
                                    .grow(1.),
                            )
                            .children(field.coverage.map(|n| {
                                rune::text(format!("{n}"))
                                    .font(TextStyle::new(11., 500.).family(Family::Sans))
                                    .color(t.muted)
                            }))
                            .children(active.then(|| rune::icon(&CHECK, 13.).color(t.blue)))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.filter_builder_set_field(&c_id, &f_key);
                                tx.instant();
                            }),
                    );
                }
                list
            }
            OpenPicker::Operator(cid) => {
                let cond = find_condition_ref(&builder.root, cid).expect("checked above");
                let mut list = col().w_full().gap(2.);
                for (op, label_str) in operators_for_kind(cond.field_kind) {
                    let active = cond.op == op;
                    let c_id = cid.clone();
                    list = list.child(
                        row()
                            .key(format!("filter-pick-op-{cid}-{op:?}"))
                            .w_full()
                            .h(28.)
                            .px(8.)
                            .gap(6.)
                            .center_y()
                            .radius(5.)
                            .fill(if active { t.selected } else { Color::TRANSPARENT })
                            .hover(t.hover)
                            .role("menuitemradio")
                            .checked(active)
                            .label(label_str)
                            .focusable(true)
                            .child(
                                rune::text(label_str)
                                    .font(TextStyle::new(13., 400.).family(Family::Sans))
                                    .color(t.text)
                                    .grow(1.),
                            )
                            .children(active.then(|| rune::icon(&CHECK, 13.).color(t.blue)))
                            .on_press_tx(move |s: &mut State, tx| {
                                s.filter_builder_set_op(&c_id, op);
                                tx.instant();
                            }),
                    );
                }
                list
            }
            OpenPicker::Value(cid) => {
                let fields = &builder.fields;
                let cond = find_condition_ref(&builder.root, cid).expect("checked above");
                let selected = selected_option_values(&cond.value);
                let options = fields
                    .iter()
                    .find(|f| f.key == cond.field_key)
                    .map(|f| f.options.as_slice())
                    .unwrap_or(&[]);
                let mut list = col().w_full().gap(2.);
                if options.is_empty() {
                    list = list.child(
                        row().px(8.).py(6.).child(
                            rune::text("No options defined")
                                .font(TextStyle::new(12.5, 400.).family(Family::Sans))
                                .color(t.muted),
                        ),
                    );
                } else {
                    for (idx, (opt_name, color_name)) in options.iter().enumerate() {
                        let active = selected.iter().any(|s| s == opt_name);
                        let pill_fill = super::property_value::option_tag_fill(color_name, t.dark);
                        let c_id = cid.clone();
                        let pick = opt_name.clone();
                        list = list.child(
                            row()
                                .key(format!("filter-pick-val-{cid}-{idx}"))
                                .w_full()
                                .h(30.)
                                .px(8.)
                                .gap(8.)
                                .center_y()
                                .radius(5.)
                                .fill(if active { t.selected } else { Color::TRANSPARENT })
                                .hover(t.hover)
                                .role("menuitemcheckbox")
                                .checked(active)
                                .label(opt_name)
                                .focusable(true)
                                .child(
                                    row()
                                        .h(22.)
                                        .px(8.)
                                        .center_y()
                                        .radius(999.)
                                        .fill(pill_fill)
                                        .child(
                                            rune::text(opt_name)
                                                .font(TextStyle::new(12., 500.).family(Family::Sans))
                                                .color(t.text),
                                        ),
                                )
                                .child(el().grow(1.))
                                .children(active.then(|| rune::icon(&CHECK, 13.).color(t.blue)))
                                .on_press_tx(move |s: &mut State, tx| {
                                    s.filter_builder_toggle_option(&c_id, &pick);
                                    tx.instant();
                                }),
                        );
                    }
                }
                list
            }
        }
    });

    let menu = col()
        .key("filter-builder-picker")
        .w(width)
        .max_h(260.)
        .padding(6.)
        .fill(t.menu)
        .radius(8.)
        .border(1., t.line)
        .shadow(4., 14., Color::BLACK.alpha(if t.dark { 0.42 } else { 0.16 }))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .modal(true, |s: &mut State| {
            if let Some(b) = &mut s.filter_builder {
                b.open_picker = None;
            }
        })
        .child(body);

    Some(menu.anchored_fit(anchor, Side::Bottom, Align::Start, 4.))
}

fn find_group_ref<'a>(group: &'a FilterGroupDraft, id: &str) -> Option<&'a FilterGroupDraft> {
    if group.id == id {
        return Some(group);
    }
    for item in &group.items {
        if let FilterNodeDraft::Group(g) = item {
            if let Some(found) = find_group_ref(g, id) {
                return Some(found);
            }
        }
    }
    None
}

fn find_condition_ref<'a>(
    group: &'a FilterGroupDraft,
    id: &str,
) -> Option<&'a FilterConditionDraft> {
    for item in &group.items {
        match item {
            FilterNodeDraft::Condition(c) if c.id == id => return Some(c),
            FilterNodeDraft::Condition(_) => {}
            FilterNodeDraft::Group(g) => {
                if let Some(found) = find_condition_ref(g, id) {
                    return Some(found);
                }
            }
        }
    }
    None
}
