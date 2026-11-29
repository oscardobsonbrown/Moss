use crate::state::State;
use moss_core::dashboard::{DashboardConfig, DashboardFilter, DashboardFilterExpr};
use moss_core::{Database, FilterExpr, FilterOp, FilterRule, Property, PropertyKind, ViewKind};
use rune::TextEdit;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterTarget {
    View {
        database_id: String,
        view_id: String,
    },
    DashboardGlobal {
        database_id: String,
        view_id: String,
    },
    DashboardWidget {
        database_id: String,
        view_id: String,
        widget_id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conjunction {
    All,
    Any,
}

impl Conjunction {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "and",
            Self::Any => "or",
        }
    }

    pub fn title_case(self) -> &'static str {
        match self {
            Self::All => "And",
            Self::Any => "Or",
        }
    }

    pub fn group_heading(self) -> &'static str {
        match self {
            Self::All => "All of the following are true...",
            Self::Any => "Any of the following are true...",
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::All => Self::Any,
            Self::Any => Self::All,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FilterField {
    pub key: String,
    pub name: String,
    pub kind: PropertyKind,
    pub options: Vec<(String, String)>,
    pub coverage: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct FilterConditionDraft {
    pub id: String,
    pub field_key: String,
    pub field_name: String,
    pub field_kind: PropertyKind,
    pub op: FilterOp,
    pub value: Value,
    pub text_input: TextEdit,
}

#[derive(Clone, Debug)]
pub struct FilterGroupDraft {
    pub id: String,
    pub conjunction: Conjunction,
    pub items: Vec<FilterNodeDraft>,
}

#[derive(Clone, Debug)]
pub enum FilterNodeDraft {
    Condition(FilterConditionDraft),
    Group(FilterGroupDraft),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenPicker {
    Conjunction(String),
    Field(String),
    Operator(String),
    Value(String),
}

pub struct FilterBuilderState {
    pub target: FilterTarget,
    pub anchor: String,
    pub root: FilterGroupDraft,
    pub open_picker: Option<OpenPicker>,
    pub error: Option<String>,
    next_id: u64,
}

impl FilterBuilderState {
    fn alloc_id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}-{}", self.next_id)
    }

    pub fn focused_text_input(&self) -> Option<(String, &TextEdit)> {
        fn walk<'a>(group: &'a FilterGroupDraft) -> Option<(String, &'a TextEdit)> {
            for item in &group.items {
                match item {
                    FilterNodeDraft::Condition(c) => {
                        if c.text_input.focused {
                            return Some((format!("filter-value-{}", c.id), &c.text_input));
                        }
                    }
                    FilterNodeDraft::Group(g) => {
                        if let Some(found) = walk(g) {
                            return Some(found);
                        }
                    }
                }
            }
            None
        }
        walk(&self.root)
    }

    pub fn find_condition_mut(&mut self, id: &str) -> Option<&mut FilterConditionDraft> {
        fn walk<'a>(group: &'a mut FilterGroupDraft, id: &str) -> Option<&'a mut FilterConditionDraft> {
            for item in &mut group.items {
                match item {
                    FilterNodeDraft::Condition(c) if c.id == id => return Some(c),
                    FilterNodeDraft::Condition(_) => {}
                    FilterNodeDraft::Group(g) => {
                        if let Some(found) = walk(g, id) {
                            return Some(found);
                        }
                    }
                }
            }
            None
        }
        walk(&mut self.root, id)
    }

    pub fn find_group_mut(&mut self, id: &str) -> Option<&mut FilterGroupDraft> {
        fn walk<'a>(group: &'a mut FilterGroupDraft, id: &str) -> Option<&'a mut FilterGroupDraft> {
            if group.id == id {
                return Some(group);
            }
            for item in &mut group.items {
                if let FilterNodeDraft::Group(g) = item {
                    if let Some(found) = walk(g, id) {
                        return Some(found);
                    }
                }
            }
            None
        }
        walk(&mut self.root, id)
    }

    pub fn remove_node(&mut self, node_id: &str) -> bool {
        fn walk(group: &mut FilterGroupDraft, node_id: &str) -> bool {
            if let Some(pos) = group.items.iter().position(|item| match item {
                FilterNodeDraft::Condition(c) => c.id == node_id,
                FilterNodeDraft::Group(g) => g.id == node_id,
            }) {
                group.items.remove(pos);
                return true;
            }
            let mut removed = false;
            let mut empty_idx = None;
            for (idx, item) in group.items.iter_mut().enumerate() {
                if let FilterNodeDraft::Group(g) = item {
                    if walk(g, node_id) {
                        removed = true;
                        if g.items.is_empty() {
                            empty_idx = Some(idx);
                        }
                        break;
                    }
                }
            }
            if let Some(idx) = empty_idx {
                group.items.remove(idx);
            }
            removed
        }
        walk(&mut self.root, node_id)
    }
}

pub fn operators_for_kind(kind: PropertyKind) -> Vec<(FilterOp, &'static str)> {
    match kind {
        PropertyKind::Select | PropertyKind::Status => vec![
            (FilterOp::Eq, "is"),
            (FilterOp::Ne, "is not"),
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
        PropertyKind::MultiSelect => vec![
            (FilterOp::Contains, "has any of"),
            (FilterOp::NotContains, "has none of"),
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
        PropertyKind::Title
        | PropertyKind::Text
        | PropertyKind::Url
        | PropertyKind::Email
        | PropertyKind::Phone => vec![
            (FilterOp::Contains, "contains"),
            (FilterOp::NotContains, "does not contain"),
            (FilterOp::Eq, "is"),
            (FilterOp::Ne, "is not"),
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
        PropertyKind::Number => vec![
            (FilterOp::Eq, "="),
            (FilterOp::Ne, "≠"),
            (FilterOp::Gt, ">"),
            (FilterOp::Ge, "≥"),
            (FilterOp::Lt, "<"),
            (FilterOp::Le, "≤"),
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
        PropertyKind::Date => vec![
            (FilterOp::Eq, "is"),
            (FilterOp::Ne, "is not"),
            (FilterOp::Gt, "is after"),
            (FilterOp::Ge, "is on or after"),
            (FilterOp::Lt, "is before"),
            (FilterOp::Le, "is on or before"),
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
        PropertyKind::Checkbox => vec![(FilterOp::Eq, "is")],
        _ => vec![
            (FilterOp::IsEmpty, "is empty"),
            (FilterOp::IsNotEmpty, "is not empty"),
        ],
    }
}

pub fn operator_label(kind: PropertyKind, op: FilterOp) -> &'static str {
    operators_for_kind(kind)
        .into_iter()
        .find(|(candidate, _)| *candidate == op)
        .map(|(_, label)| label)
        .unwrap_or(match op {
            FilterOp::Eq => "is",
            FilterOp::Ne => "is not",
            FilterOp::Contains => "contains",
            FilterOp::NotContains => "does not contain",
            FilterOp::Gt => ">",
            FilterOp::Ge => "≥",
            FilterOp::Lt => "<",
            FilterOp::Le => "≤",
            FilterOp::IsEmpty => "is empty",
            FilterOp::IsNotEmpty => "is not empty",
        })
}

pub fn default_op_for_kind(kind: PropertyKind) -> FilterOp {
    match kind {
        PropertyKind::MultiSelect
        | PropertyKind::Title
        | PropertyKind::Text
        | PropertyKind::Url
        | PropertyKind::Email
        | PropertyKind::Phone => FilterOp::Contains,
        PropertyKind::Select
        | PropertyKind::Status
        | PropertyKind::Number
        | PropertyKind::Date
        | PropertyKind::Checkbox => FilterOp::Eq,
        _ => FilterOp::IsEmpty,
    }
}

pub fn default_value_for_kind(kind: PropertyKind) -> (Value, String) {
    match kind {
        PropertyKind::Checkbox => (Value::Bool(true), "true".into()),
        PropertyKind::MultiSelect => (Value::Array(Vec::new()), String::new()),
        _ => (Value::Null, String::new()),
    }
}

pub fn selected_option_values(value: &Value) -> Vec<String> {
    match value {
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn dashboard_field_key(name: &str, kind: PropertyKind) -> String {
    format!("{name}\x1f{kind:?}")
}

fn property_options_with_colors(p: &Property) -> Vec<(String, String)> {
    moss_core::property_options(p)
        .into_iter()
        .map(|opt| {
            let color = moss_core::resolved_option_color(p, &opt.name).to_owned();
            (opt.name, color)
        })
        .collect()
}

fn field_priority(kind: PropertyKind) -> u8 {
    match kind {
        PropertyKind::MultiSelect => 0,
        PropertyKind::Select | PropertyKind::Status => 1,
        PropertyKind::Checkbox => 2,
        PropertyKind::Date => 3,
        PropertyKind::Number => 4,
        PropertyKind::Title | PropertyKind::Text => 5,
        _ => 6,
    }
}

fn pick_default_field(fields: &[FilterField]) -> Option<&FilterField> {
    fields
        .iter()
        .min_by(|a, b| {
            field_priority(a.kind)
                .cmp(&field_priority(b.kind))
                .then_with(|| b.coverage.unwrap_or(0).cmp(&a.coverage.unwrap_or(0)))
                .then_with(|| a.name.cmp(&b.name))
        })
}

fn value_to_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn condition_to_view_rule(c: &FilterConditionDraft) -> Option<FilterRule> {
    if matches!(c.op, FilterOp::IsEmpty | FilterOp::IsNotEmpty) {
        return Some(FilterRule {
            property_id: c.field_key.clone(),
            op: c.op,
            value: Value::Null,
        });
    }
    let value = parsed_condition_value(c)?;
    Some(FilterRule {
        property_id: c.field_key.clone(),
        op: c.op,
        value,
    })
}

fn condition_to_dashboard_filter(c: &FilterConditionDraft) -> Option<DashboardFilter> {
    if matches!(c.op, FilterOp::IsEmpty | FilterOp::IsNotEmpty) {
        return Some(DashboardFilter {
            property_name: c.field_name.clone(),
            property_kind: c.field_kind,
            op: c.op,
            value: Value::Null,
        });
    }
    let value = parsed_condition_value(c)?;
    Some(DashboardFilter {
        property_name: c.field_name.clone(),
        property_kind: c.field_kind,
        op: c.op,
        value,
    })
}

fn parsed_condition_value(c: &FilterConditionDraft) -> Option<Value> {
    match c.field_kind {
        PropertyKind::Select | PropertyKind::Status => {
            let vals = selected_option_values(&c.value);
            match vals.len() {
                0 => None,
                1 => Some(Value::String(vals[0].clone())),
                _ => Some(Value::Array(vals.into_iter().map(Value::String).collect())),
            }
        }
        PropertyKind::MultiSelect => {
            let vals = selected_option_values(&c.value);
            match vals.len() {
                0 => None,
                1 => Some(Value::String(vals[0].clone())),
                _ => Some(Value::Array(vals.into_iter().map(Value::String).collect())),
            }
        }
        PropertyKind::Checkbox => Some(Value::Bool(c.value.as_bool().unwrap_or(true))),
        PropertyKind::Number => {
            let raw = c.text_input.text.trim();
            if raw.is_empty() {
                return None;
            }
            let n = raw.parse::<f64>().ok()?;
            serde_json::Number::from_f64(n).map(Value::Number)
        }
        PropertyKind::Date => {
            let raw = c.text_input.text.trim();
            if chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").is_err() {
                return None;
            }
            Some(Value::String(raw.to_owned()))
        }
        _ => {
            let raw = c.text_input.text.trim();
            if raw.is_empty() {
                None
            } else {
                Some(Value::String(raw.to_owned()))
            }
        }
    }
}

fn draft_to_filter_expr(group: &FilterGroupDraft) -> Option<FilterExpr> {
    let mut parts = Vec::new();
    for item in &group.items {
        match item {
            FilterNodeDraft::Condition(c) => {
                if let Some(rule) = condition_to_view_rule(c) {
                    parts.push(FilterExpr::Rule(rule));
                }
            }
            FilterNodeDraft::Group(g) => {
                if let Some(expr) = draft_to_filter_expr(g) {
                    parts.push(expr);
                }
            }
        }
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(match group.conjunction {
            Conjunction::All => FilterExpr::All(parts),
            Conjunction::Any => FilterExpr::Any(parts),
        }),
    }
}

fn draft_to_dashboard_expr(group: &FilterGroupDraft) -> Option<DashboardFilterExpr> {
    let mut parts = Vec::new();
    for item in &group.items {
        match item {
            FilterNodeDraft::Condition(c) => {
                if let Some(rule) = condition_to_dashboard_filter(c) {
                    parts.push(DashboardFilterExpr::Rule(rule));
                }
            }
            FilterNodeDraft::Group(g) => {
                if let Some(expr) = draft_to_dashboard_expr(g) {
                    parts.push(expr);
                }
            }
        }
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(match group.conjunction {
            Conjunction::All => DashboardFilterExpr::All(parts),
            Conjunction::Any => DashboardFilterExpr::Any(parts),
        }),
    }
}

fn view_expr_to_draft(
    expr: Option<&FilterExpr>,
    fields: &[FilterField],
    next_id: &mut u64,
) -> FilterGroupDraft {
    fn alloc(next_id: &mut u64, prefix: &str) -> String {
        *next_id += 1;
        format!("{prefix}-{}", *next_id)
    }
    fn rule_to_cond(
        rule: &FilterRule,
        fields: &[FilterField],
        next_id: &mut u64,
    ) -> FilterConditionDraft {
        let field = fields.iter().find(|f| f.key == rule.property_id);
        let (field_name, field_kind) = field
            .map(|f| (f.name.clone(), f.kind))
            .unwrap_or_else(|| ("Property".into(), PropertyKind::Text));
        let text = value_to_text(&rule.value);
        FilterConditionDraft {
            id: alloc(next_id, "c"),
            field_key: rule.property_id.clone(),
            field_name,
            field_kind,
            op: rule.op,
            value: rule.value.clone(),
            text_input: TextEdit::new(text),
        }
    }
    fn expr_to_node(
        expr: &FilterExpr,
        fields: &[FilterField],
        next_id: &mut u64,
    ) -> FilterNodeDraft {
        match expr {
            FilterExpr::Rule(r) => FilterNodeDraft::Condition(rule_to_cond(r, fields, next_id)),
            FilterExpr::All(items) => FilterNodeDraft::Group(FilterGroupDraft {
                id: alloc(next_id, "g"),
                conjunction: Conjunction::All,
                items: items
                    .iter()
                    .map(|item| expr_to_node(item, fields, next_id))
                    .collect(),
            }),
            FilterExpr::Any(items) => FilterNodeDraft::Group(FilterGroupDraft {
                id: alloc(next_id, "g"),
                conjunction: Conjunction::Any,
                items: items
                    .iter()
                    .map(|item| expr_to_node(item, fields, next_id))
                    .collect(),
            }),
        }
    }
    let root_id = alloc(next_id, "g");
    match expr {
        None => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: Vec::new(),
        },
        Some(FilterExpr::Rule(r)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: vec![FilterNodeDraft::Condition(rule_to_cond(r, fields, next_id))],
        },
        Some(FilterExpr::All(items)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: items
                .iter()
                .map(|item| expr_to_node(item, fields, next_id))
                .collect(),
        },
        Some(FilterExpr::Any(items)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::Any,
            items: items
                .iter()
                .map(|item| expr_to_node(item, fields, next_id))
                .collect(),
        },
    }
}

fn dashboard_expr_to_draft(
    expr: Option<&DashboardFilterExpr>,
    next_id: &mut u64,
) -> FilterGroupDraft {
    fn alloc(next_id: &mut u64, prefix: &str) -> String {
        *next_id += 1;
        format!("{prefix}-{}", *next_id)
    }
    fn rule_to_cond(rule: &DashboardFilter, next_id: &mut u64) -> FilterConditionDraft {
        let text = value_to_text(&rule.value);
        FilterConditionDraft {
            id: alloc(next_id, "c"),
            field_key: dashboard_field_key(&rule.property_name, rule.property_kind),
            field_name: rule.property_name.clone(),
            field_kind: rule.property_kind,
            op: rule.op,
            value: rule.value.clone(),
            text_input: TextEdit::new(text),
        }
    }
    fn expr_to_node(expr: &DashboardFilterExpr, next_id: &mut u64) -> FilterNodeDraft {
        match expr {
            DashboardFilterExpr::Rule(r) => FilterNodeDraft::Condition(rule_to_cond(r, next_id)),
            DashboardFilterExpr::All(items) => FilterNodeDraft::Group(FilterGroupDraft {
                id: alloc(next_id, "g"),
                conjunction: Conjunction::All,
                items: items.iter().map(|i| expr_to_node(i, next_id)).collect(),
            }),
            DashboardFilterExpr::Any(items) => FilterNodeDraft::Group(FilterGroupDraft {
                id: alloc(next_id, "g"),
                conjunction: Conjunction::Any,
                items: items.iter().map(|i| expr_to_node(i, next_id)).collect(),
            }),
        }
    }
    let root_id = alloc(next_id, "g");
    match expr {
        None => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: Vec::new(),
        },
        Some(DashboardFilterExpr::Rule(r)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: vec![FilterNodeDraft::Condition(rule_to_cond(r, next_id))],
        },
        Some(DashboardFilterExpr::All(items)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::All,
            items: items.iter().map(|i| expr_to_node(i, next_id)).collect(),
        },
        Some(DashboardFilterExpr::Any(items)) => FilterGroupDraft {
            id: root_id,
            conjunction: Conjunction::Any,
            items: items.iter().map(|i| expr_to_node(i, next_id)).collect(),
        },
    }
}

pub fn database_filter_fields(db: &Database) -> Vec<FilterField> {
    db.properties
        .iter()
        .filter(|p| !matches!(p.kind, PropertyKind::Button))
        .map(|p| FilterField {
            key: p.id.clone(),
            name: p.name.clone(),
            kind: p.kind,
            options: property_options_with_colors(p),
            coverage: None,
        })
        .collect()
}

pub fn dashboard_global_filter_fields(s: &State) -> Vec<FilterField> {
    let mut map: BTreeMap<(String, String), (PropertyKind, Vec<(String, String)>, usize)> =
        BTreeMap::new();
    for data in s
        .database_views
        .dashboard
        .widgets
        .values()
        .filter_map(|v| v.as_ref().ok())
    {
        for p in &data.database.properties {
            if matches!(
                p.kind,
                PropertyKind::Button
                    | PropertyKind::Formula
                    | PropertyKind::Relation
                    | PropertyKind::Rollup
                    | PropertyKind::Place
            ) {
                continue;
            }
            let key = (p.name.clone(), format!("{:?}", p.kind));
            let entry = map.entry(key).or_insert_with(|| (p.kind, Vec::new(), 0));
            entry.2 += 1;
            for opt in property_options_with_colors(p) {
                if !entry.1.iter().any(|(existing, _)| existing == &opt.0) {
                    entry.1.push(opt);
                }
            }
        }
    }
    let mut fields: Vec<FilterField> = map
        .into_iter()
        .map(|((name, _), (kind, options, coverage))| FilterField {
            key: dashboard_field_key(&name, kind),
            name,
            kind,
            options,
            coverage: Some(coverage),
        })
        .collect();
    fields.sort_by(|a, b| {
        field_priority(a.kind)
            .cmp(&field_priority(b.kind))
            .then_with(|| b.coverage.unwrap_or(0).cmp(&a.coverage.unwrap_or(0)))
            .then_with(|| a.name.cmp(&b.name))
    });
    fields
}

impl State {
    pub fn active_view_filter_count(&self) -> usize {
        let Some(tab) = self.tab() else {
            return 0;
        };
        let Some(db) = tab.database.as_ref() else {
            return 0;
        };
        let Some(view) = db.views.get(tab.view) else {
            return 0;
        };
        if view.kind == ViewKind::Dashboard {
            DashboardConfig::read(&view.config)
                .map(|c| c.global_filter_count())
                .unwrap_or(0)
        } else {
            view.query.filter.as_ref().map_or(0, FilterExpr::rule_count)
        }
    }

    pub fn filter_builder_fields(&self, target: &FilterTarget) -> Vec<FilterField> {
        match target {
            FilterTarget::View { database_id, .. } => self
                .tab()
                .and_then(|t| t.database.as_ref())
                .filter(|db| db.id == *database_id)
                .map(database_filter_fields)
                .unwrap_or_default(),
            FilterTarget::DashboardGlobal { .. } => dashboard_global_filter_fields(self),
            FilterTarget::DashboardWidget { widget_id, .. } => self
                .database_views
                .dashboard
                .widgets
                .get(widget_id)
                .and_then(|v| v.as_ref().ok())
                .map(|data| database_filter_fields(&data.database))
                .unwrap_or_default(),
        }
    }

    pub fn toggle_filter_builder(&mut self, anchor: Option<String>) {
        if self.filter_builder.is_some() {
            self.filter_builder = None;
            return;
        }
        self.open_filter_builder(anchor);
    }

    pub fn open_filter_builder(&mut self, anchor: Option<String>) {
        let Some(tab) = self.tab() else {
            return;
        };
        let Some(db) = tab.database.as_ref() else {
            return;
        };
        let Some(view) = db.views.get(tab.view) else {
            return;
        };
        let anchor = anchor.unwrap_or_else(|| "db-filter-builder".into());
        let mut next_id = 0_u64;
        if view.kind == ViewKind::Dashboard {
            let target = FilterTarget::DashboardGlobal {
                database_id: db.id.clone(),
                view_id: view.id.clone(),
            };
            let expr = DashboardConfig::read(&view.config)
                .ok()
                .and_then(|c| c.effective_global_filter());
            let root = dashboard_expr_to_draft(expr.as_ref(), &mut next_id);
            self.database_views.dashboard.filtering = false;
            self.database_views.dashboard.widget_menu = None;
            self.view_management = None;
            self.database_property_editor = None;
            self.filter_builder = Some(FilterBuilderState {
                target,
                anchor,
                root,
                open_picker: None,
                error: None,
                next_id,
            });
        } else {
            let target = FilterTarget::View {
                database_id: db.id.clone(),
                view_id: view.id.clone(),
            };
            let fields = database_filter_fields(db);
            let root = view_expr_to_draft(view.query.filter.as_ref(), &fields, &mut next_id);
            self.view_management = None;
            self.database_property_editor = None;
            self.filter_builder = Some(FilterBuilderState {
                target,
                anchor,
                root,
                open_picker: None,
                error: None,
                next_id,
            });
        }
    }

    pub fn open_dashboard_widget_filter_builder(
        &mut self,
        widget_id: String,
        anchor: Option<String>,
    ) {
        let Some(tab) = self.tab() else {
            return;
        };
        let Some(db) = tab.database.as_ref() else {
            return;
        };
        let Some(view) = db.views.get(tab.view) else {
            return;
        };
        if view.kind != ViewKind::Dashboard {
            return;
        }
        let target = FilterTarget::DashboardWidget {
            database_id: db.id.clone(),
            view_id: view.id.clone(),
            widget_id: widget_id.clone(),
        };
        let fields = self.filter_builder_fields(&target);
        let expr = DashboardConfig::read(&view.config)
            .ok()
            .and_then(|c| {
                c.widgets
                    .into_iter()
                    .find(|w| w.id == widget_id)
                    .and_then(|w| w.query)
                    .and_then(|q| q.filter)
            });
        let mut next_id = 0_u64;
        let root = view_expr_to_draft(expr.as_ref(), &fields, &mut next_id);
        self.database_views.dashboard.filtering = false;
        self.database_views.dashboard.widget_menu = None;
        self.view_management = None;
        self.database_property_editor = None;
        self.filter_builder = Some(FilterBuilderState {
            target,
            anchor: anchor.unwrap_or_else(|| format!("dashboard-widget-{widget_id}")),
            root,
            open_picker: None,
            error: None,
            next_id,
        });
    }

    pub fn close_filter_builder(&mut self) {
        self.filter_builder = None;
    }

    pub fn filter_builder_add_condition(&mut self, group_id: &str) {
        let Some(target) = self.filter_builder.as_ref().map(|b| b.target.clone()) else {
            return;
        };
        let fields = self.filter_builder_fields(&target);
        let Some(field) = pick_default_field(&fields).cloned() else {
            if let Some(b) = &mut self.filter_builder {
                b.error = Some("No filterable properties available.".into());
            }
            return;
        };
        let op = default_op_for_kind(field.kind);
        let (value, text) = default_value_for_kind(field.kind);
        let should_persist = matches!(field.kind, PropertyKind::Checkbox)
            || matches!(op, FilterOp::IsEmpty | FilterOp::IsNotEmpty);
        let open_value_picker = matches!(
            field.kind,
            PropertyKind::Select | PropertyKind::MultiSelect | PropertyKind::Status
        ) && !field.options.is_empty();
        let mut new_cond_id = None;
        if let Some(builder) = &mut self.filter_builder {
            let cid = builder.alloc_id("c");
            if let Some(group) = builder.find_group_mut(group_id) {
                group.items.push(FilterNodeDraft::Condition(FilterConditionDraft {
                    id: cid.clone(),
                    field_key: field.key,
                    field_name: field.name,
                    field_kind: field.kind,
                    op,
                    value,
                    text_input: TextEdit::new(text),
                }));
                new_cond_id = Some(cid);
            }
            builder.error = None;
            builder.open_picker = if open_value_picker {
                new_cond_id.map(OpenPicker::Value)
            } else {
                None
            };
        }
        if should_persist {
            self.filter_builder_persist();
        }
    }

    pub fn filter_builder_add_group(&mut self, parent_group_id: &str) {
        let Some(target) = self.filter_builder.as_ref().map(|b| b.target.clone()) else {
            return;
        };
        let fields = self.filter_builder_fields(&target);
        let Some(field) = pick_default_field(&fields).cloned() else {
            if let Some(b) = &mut self.filter_builder {
                b.error = Some("No filterable properties available.".into());
            }
            return;
        };
        let op = default_op_for_kind(field.kind);
        let (value, text) = default_value_for_kind(field.kind);
        let should_persist = matches!(field.kind, PropertyKind::Checkbox)
            || matches!(op, FilterOp::IsEmpty | FilterOp::IsNotEmpty);
        if let Some(builder) = &mut self.filter_builder {
            let gid = builder.alloc_id("g");
            let cid = builder.alloc_id("c");
            if let Some(parent) = builder.find_group_mut(parent_group_id) {
                let child_conj = parent.conjunction.opposite();
                parent.items.push(FilterNodeDraft::Group(FilterGroupDraft {
                    id: gid,
                    conjunction: child_conj,
                    items: vec![FilterNodeDraft::Condition(FilterConditionDraft {
                        id: cid,
                        field_key: field.key,
                        field_name: field.name,
                        field_kind: field.kind,
                        op,
                        value,
                        text_input: TextEdit::new(text),
                    })],
                }));
            }
            builder.open_picker = None;
            builder.error = None;
        }
        if should_persist {
            self.filter_builder_persist();
        }
    }

    pub fn filter_builder_set_conjunction(&mut self, group_id: &str, conjunction: Conjunction) {
        if let Some(builder) = &mut self.filter_builder {
            if let Some(group) = builder.find_group_mut(group_id) {
                group.conjunction = conjunction;
            }
            builder.open_picker = None;
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_remove_node(&mut self, node_id: &str) {
        let removed = self
            .filter_builder
            .as_mut()
            .is_some_and(|b| b.remove_node(node_id));
        if let Some(b) = &mut self.filter_builder {
            b.open_picker = None;
            b.error = None;
        }
        if removed {
            self.filter_builder_persist();
        }
    }

    pub fn filter_builder_set_field(&mut self, condition_id: &str, field_key: &str) {
        let Some(target) = self.filter_builder.as_ref().map(|b| b.target.clone()) else {
            return;
        };
        let fields = self.filter_builder_fields(&target);
        let Some(field) = fields.into_iter().find(|f| f.key == field_key) else {
            return;
        };
        let op = default_op_for_kind(field.kind);
        let (value, text) = default_value_for_kind(field.kind);
        let open_value_picker = matches!(
            field.kind,
            PropertyKind::Select | PropertyKind::MultiSelect | PropertyKind::Status
        ) && !field.options.is_empty();
        if let Some(builder) = &mut self.filter_builder {
            if let Some(cond) = builder.find_condition_mut(condition_id) {
                cond.field_key = field.key;
                cond.field_name = field.name;
                cond.field_kind = field.kind;
                cond.op = op;
                cond.value = value;
                cond.text_input = TextEdit::new(text);
            }
            builder.open_picker = open_value_picker.then(|| OpenPicker::Value(condition_id.into()));
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_set_op(&mut self, condition_id: &str, op: FilterOp) {
        if let Some(builder) = &mut self.filter_builder {
            if let Some(cond) = builder.find_condition_mut(condition_id) {
                cond.op = op;
                if matches!(op, FilterOp::IsEmpty | FilterOp::IsNotEmpty) {
                    cond.value = Value::Null;
                    cond.text_input.replace_text("");
                }
            }
            builder.open_picker = None;
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_toggle_option(&mut self, condition_id: &str, option: &str) {
        let mut close_picker = false;
        if let Some(builder) = &mut self.filter_builder {
            if let Some(cond) = builder.find_condition_mut(condition_id) {
                let mut selected = selected_option_values(&cond.value);
                if let Some(pos) = selected.iter().position(|v| v == option) {
                    selected.remove(pos);
                } else if cond.field_kind == PropertyKind::MultiSelect {
                    selected.push(option.to_owned());
                } else {
                    selected.clear();
                    selected.push(option.to_owned());
                    close_picker = true;
                }
                cond.value = match selected.len() {
                    0 => Value::Null,
                    1 => Value::String(selected[0].clone()),
                    _ => Value::Array(selected.into_iter().map(Value::String).collect()),
                };
            }
            if close_picker {
                builder.open_picker = None;
            }
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_toggle_checkbox(&mut self, condition_id: &str) {
        if let Some(builder) = &mut self.filter_builder {
            if let Some(cond) = builder.find_condition_mut(condition_id) {
                let next = !cond.value.as_bool().unwrap_or(true);
                cond.value = Value::Bool(next);
                cond.text_input.replace_text(&next.to_string());
            }
            builder.open_picker = None;
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_commit_text(&mut self, condition_id: &str, validate_error: bool) {
        let mut err = None;
        if let Some(builder) = &mut self.filter_builder {
            if let Some(cond) = builder.find_condition_mut(condition_id) {
                let raw = cond.text_input.text.trim().to_owned();
                if raw.is_empty() {
                    cond.value = Value::Null;
                } else {
                    match cond.field_kind {
                        PropertyKind::Number => match raw
                            .parse::<f64>()
                            .ok()
                            .and_then(serde_json::Number::from_f64)
                        {
                            Some(n) => cond.value = Value::Number(n),
                            None if validate_error => err = Some("Enter a valid number.".into()),
                            None => {}
                        },
                        PropertyKind::Date => {
                            if chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d").is_ok() {
                                cond.value = Value::String(raw);
                            } else if validate_error {
                                err = Some("Enter a date as YYYY-MM-DD.".into());
                            }
                        }
                        _ => cond.value = Value::String(raw),
                    }
                }
            }
            builder.error = err;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_clear_all(&mut self) {
        if let Some(builder) = &mut self.filter_builder {
            builder.root.items.clear();
            builder.root.conjunction = Conjunction::All;
            builder.open_picker = None;
            builder.error = None;
        }
        self.filter_builder_persist();
    }

    pub fn filter_builder_persist(&mut self) {
        let Some(builder) = self.filter_builder.as_ref() else {
            return;
        };
        let target = builder.target.clone();
        match target {
            FilterTarget::View {
                database_id,
                view_id,
            } => {
                let next = draft_to_filter_expr(&builder.root);
                let expected = self
                    .tab()
                    .and_then(|t| t.database.as_ref())
                    .filter(|db| db.id == database_id)
                    .and_then(|db| db.views.iter().find(|v| v.id == view_id))
                    .and_then(|v| v.query.filter.clone());
                if expected == next {
                    return;
                }
                match self
                    .store
                    .set_view_filter(&database_id, &view_id, expected, next)
                {
                    Ok(database) => {
                        self.apply_database_property_change(database, None);
                    }
                    Err(e) => {
                        if let Some(b) = &mut self.filter_builder {
                            b.error = Some(e.to_string());
                        }
                    }
                }
            }
            FilterTarget::DashboardGlobal { .. } => {
                let next = draft_to_dashboard_expr(&builder.root);
                let Some((_, _, mut config)) = self.dashboard_target() else {
                    return;
                };
                if config.effective_global_filter() == next {
                    return;
                }
                config.global_filters.clear();
                config.global_filter_expr = next;
                self.dashboard_save(config);
            }
            FilterTarget::DashboardWidget { widget_id, .. } => {
                let next = draft_to_filter_expr(&builder.root);
                let Some((_, _, mut config)) = self.dashboard_target() else {
                    return;
                };
                let Some(widget) = config.widgets.iter_mut().find(|w| w.id == widget_id) else {
                    return;
                };
                let mut query = widget.query.clone().unwrap_or_default();
                if query.filter == next {
                    return;
                }
                query.filter = next;
                widget.query = if query.filter.is_none() && query.sorts.is_empty() {
                    None
                } else {
                    Some(query)
                };
                self.dashboard_save(config);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moss_core::new_id;
    use rune::{Env, Runtime};

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
    }

    #[test]
    fn airtable_filter_builder_supports_conditions_groups_or_and_multi_tags() {
        let path = std::env::temp_dir().join(format!("moss-airtable-filter-{}", new_id()));
        let mut s = State::open(path.clone(), None).unwrap();
        s.new_page(true, None);
        let db = s.tab().unwrap().database.clone().unwrap();
        let db = s
            .store
            .add_property(&db.id, "Tags", PropertyKind::MultiSelect)
            .unwrap();
        let tags_prop = db.properties.iter().find(|p| p.name == "Tags").unwrap().clone();
        let db = s
            .store
            .add_property_option(&db.id, &tags_prop, "Liquid", None)
            .unwrap();
        let tags_prop = db.properties.iter().find(|p| p.name == "Tags").unwrap().clone();
        let db = s
            .store
            .add_property_option(&db.id, &tags_prop, "Taxable", None)
            .unwrap();
        let db = s
            .store
            .add_property(&db.id, "Amount", PropertyKind::Number)
            .unwrap();
        let tags_id = db.properties.iter().find(|p| p.name == "Tags").unwrap().id.clone();
        let amount_id = db.properties.iter().find(|p| p.name == "Amount").unwrap().id.clone();

        // Create 3 records
        let mut v1 = BTreeMap::new();
        v1.insert(tags_id.clone(), serde_json::json!(["Liquid"]));
        v1.insert(amount_id.clone(), serde_json::json!(1000));
        s.store.create_record(&db.id, "Checking", &v1).unwrap();

        let mut v2 = BTreeMap::new();
        v2.insert(tags_id.clone(), serde_json::json!(["Taxable"]));
        v2.insert(amount_id.clone(), serde_json::json!(5000));
        s.store.create_record(&db.id, "Brokerage", &v2).unwrap();

        let mut v3 = BTreeMap::new();
        v3.insert(amount_id.clone(), serde_json::json!(9000));
        s.store.create_record(&db.id, "Mortgage", &v3).unwrap();

        let db = s.store.get_database(&db.id).unwrap().unwrap();
        s.apply_database_property_change(db, None);

        let mut rt = Runtime::with_text(
            s,
            crate::ui::view,
            (1280., 800.),
            Env {
                system_dark: false,
                scale: 1.,
            },
            rune::text::TextSystem::new(crate::fonts::all(), crate::fonts::FAMILIES),
        );
        rt.frame(0.);
        rt.frame(0.);

        // Open Airtable filter builder from toolbar button
        click(&mut rt, "db-filter-builder");
        assert!(rt.find("filter-builder-popup").is_some());
        assert!(rt.find("filter-empty-state").is_some());

        // Add first condition (defaults to Tags `has any of` and opens option picker)
        click(&mut rt, "filter-add-condition");
        let cond1_id = match &rt.state.filter_builder.as_ref().unwrap().root.items[0] {
            FilterNodeDraft::Condition(c) => c.id.clone(),
            _ => panic!("expected condition"),
        };
        // Pick "Liquid" and "Taxable" -> multi-tag `has any of` matches Checking & Brokerage
        rt.state.filter_builder_toggle_option(&cond1_id, "Liquid");
        assert_eq!(rt.state.tab().unwrap().records.len(), 1);
        rt.state.filter_builder_toggle_option(&cond1_id, "Taxable");
        assert_eq!(rt.state.tab().unwrap().records.len(), 2);
        assert_eq!(rt.state.active_view_filter_count(), 1);

        // Add a nested condition group with Amount > 8000, switch root to OR -> matches all 3!
        let root_id = rt.state.filter_builder.as_ref().unwrap().root.id.clone();
        rt.state.filter_builder_add_group(&root_id);
        let (group_id, nested_cond_id) = match &rt.state.filter_builder.as_ref().unwrap().root.items[1] {
            FilterNodeDraft::Group(g) => match &g.items[0] {
                FilterNodeDraft::Condition(c) => (g.id.clone(), c.id.clone()),
                _ => panic!("expected nested condition"),
            },
            _ => panic!("expected nested group"),
        };
        rt.state.filter_builder_set_conjunction(&root_id, Conjunction::Any);
        rt.state.filter_builder_set_field(&nested_cond_id, &amount_id);
        rt.state.filter_builder_set_op(&nested_cond_id, FilterOp::Gt);
        rt.state
            .filter_builder
            .as_mut()
            .unwrap()
            .find_condition_mut(&nested_cond_id)
            .unwrap()
            .text_input
            .replace_text("8000");
        rt.state.filter_builder_commit_text(&nested_cond_id, true);
        rt.frame(1. / 60.);
        assert_eq!(rt.state.tab().unwrap().records.len(), 3);
        assert_eq!(rt.state.active_view_filter_count(), 2);

        // Remove the nested group -> back to 2 records
        rt.state.filter_builder_remove_node(&group_id);
        assert_eq!(rt.state.tab().unwrap().records.len(), 2);
        assert_eq!(rt.state.active_view_filter_count(), 1);

        // Clear all -> back to all records, 0 filters
        rt.state.filter_builder_clear_all();
        assert_eq!(rt.state.active_view_filter_count(), 0);
        assert_eq!(rt.state.tab().unwrap().records.len(), 3);

        drop(rt);
        std::fs::remove_dir_all(path).unwrap();
    }
}
