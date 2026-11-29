use crate::{
    ButtonAction, ButtonConfig, Database, DatabaseView, FilterExpr, FilterOp, FilterRule, Page,
    PageKind, Property, PropertyKind, RecordQuery, SortRule, Store, ViewKind,
    chart::{Aggregate, ChartConfig, ChartType, DateBucket},
    dashboard::{DashboardConfig, DashboardWidget},
    new_id,
};
use rusqlite::Result;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A record-level live quote binding discovered from any database that configures
/// a `FetchQuote` button (or `live_quotes` view metadata).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveQuoteTarget {
    pub database_id: String,
    pub record_id: String,
    pub ticker: String,
    pub price_property_id: String,
    pub updated_property_id: Option<String>,
}

fn opt(name: &str, color: &str) -> Value {
    json!({"name": name, "color": color})
}

fn currency_cfg() -> Value {
    json!({"number_format": "currency", "currency_symbol": "$", "decimals": 2})
}

fn widget(db_id: &str, view_id: &str, width: u8, height: u16, title: &str) -> DashboardWidget {
    DashboardWidget {
        id: new_id(),
        database_id: db_id.into(),
        view_id: view_id.into(),
        width,
        height,
        query: None,
        layout: json!({"title": title}),
        extra: Default::default(),
    }
}

impl Store {
    /// Discover all records across a workspace that opt into live market quote sync
    /// via a declarative `PropertyKind::Button` (`FetchQuote`) property.
    pub fn live_quote_targets(&self, workspace_id: &str) -> Result<Vec<LiveQuoteTarget>> {
        let pages = self.list_pages(workspace_id)?;
        let mut out = Vec::new();
        for page in pages {
            if page.kind != PageKind::Database || page.deleted_at.is_some() {
                continue;
            }
            let Some(db) = self.get_database_by_page(&page.id)? else {
                continue;
            };
            let quote_cfg = db.properties.iter().find_map(|p| {
                let cfg = ButtonConfig::read(p)?;
                match cfg.action {
                    ButtonAction::FetchQuote {
                        ticker_property_id,
                        price_property_id,
                        updated_property_id,
                    } => Some((ticker_property_id, price_property_id, updated_property_id)),
                    _ => None,
                }
            });
            let Some((ticker_prop, price_prop, updated_prop)) = quote_cfg else {
                continue;
            };
            let ticker_is_title = db
                .properties
                .iter()
                .any(|p| p.id == ticker_prop && p.kind == PropertyKind::Title);
            let records = self.query_records(
                &db.id,
                &RecordQuery {
                    limit: 500,
                    ..RecordQuery::default()
                },
            )?;
            for rec in records {
                let raw = if ticker_is_title {
                    rec.title.as_str()
                } else {
                    rec.values
                        .get(&ticker_prop)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                };
                let ticker = raw.trim().to_uppercase();
                if !ticker.is_empty() {
                    out.push(LiveQuoteTarget {
                        database_id: db.id.clone(),
                        record_id: rec.id,
                        ticker,
                        price_property_id: price_prop.clone(),
                        updated_property_id: updated_prop.clone(),
                    });
                }
            }
        }
        Ok(out)
    }

    /// Create a composable, end-user-reconfigurable Finance hub built purely from Moss primitives:
    /// - `Finance` (Dashboard hub with live KPIs, charts, and global tag/group filters)
    ///   - `Accounts` (tagged unified accounts table + Board/Chart views + Snapshot button)
    ///     - `Holdings` (live Yahoo-synced securities table rolling up into Accounts)
    ///   - `Transactions` (tagged ledger linked to Accounts + Category/Cash Flow charts)
    ///   - `Budgets` (monthly budgets rolling up linked Transactions + Status board)
    ///   - `Reports` (cross-database Reports dashboard + Balance Snapshots history table)
    pub fn create_finance_suite(
        &mut self,
        workspace_id: &str,
        parent_id: Option<&str>,
        title: &str,
    ) -> Result<Page> {
        let title = if title.trim().is_empty() {
            "Finance"
        } else {
            title.trim()
        };

        // 1. Root Finance hub (Database page whose default view is a live Dashboard)
        let finance_db_id = new_id();
        let finance_dash_view_id = new_id();
        let finance_db = Self::finance_root_database(&finance_db_id, &finance_dash_view_id, title);
        let finance_page = self.create_database_page(
            workspace_id,
            parent_id,
            title,
            "💰",
            finance_db,
        )?;
        self.populate_finance_suite(workspace_id, finance_page, &finance_db_id, &finance_dash_view_id)
    }

    /// Convert an existing empty page (e.g., from Moss's New Page chooser) in-place into a
    /// full composable Finance suite without leaving any placeholder in Trash.
    pub fn create_finance_suite_on_page(&mut self, page_id: &str, title: &str) -> Result<Page> {
        let title = if title.trim().is_empty() {
            "Finance"
        } else {
            title.trim()
        };
        let finance_db_id = new_id();
        let finance_dash_view_id = new_id();
        let finance_db = Self::finance_root_database(&finance_db_id, &finance_dash_view_id, title);
        let mut finance_page = self.create_database_on_page(page_id, finance_db)?;
        finance_page.title = title.into();
        finance_page.icon = "💰".into();
        self.update_page(&finance_page)?;
        let workspace_id = finance_page.workspace_id.clone();
        self.populate_finance_suite(&workspace_id, finance_page, &finance_db_id, &finance_dash_view_id)
    }

    fn finance_root_database(db_id: &str, dash_view_id: &str, title: &str) -> Database {
        Database {
            id: db_id.into(),
            page_id: String::new(),
            name: title.into(),
            properties: vec![Property {
                id: new_id(),
                name: "Note".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            }],
            views: vec![DatabaseView {
                id: dash_view_id.into(),
                name: "Overview".into(),
                kind: ViewKind::Dashboard,
                query: RecordQuery::default(),
                config: json!({}),
            }],
        }
    }

    fn populate_finance_suite(
        &mut self,
        workspace_id: &str,
        mut finance_page: Page,
        finance_db_id: &str,
        finance_dash_view_id: &str,
    ) -> Result<Page> {
        if !finance_page.settings.full_width {
            finance_page.settings.full_width = true;
            self.update_page(&finance_page)?;
        }

        // Pre-allocate IDs so cross-database Relations, Rollups, Buttons, and Dashboard widgets wire cleanly
        let accounts_db_id = new_id();
        let holdings_db_id = new_id();
        let tx_db_id = new_id();
        let budgets_db_id = new_id();
        let reports_db_id = new_id();

        // ---- 2. Accounts database (created first with base properties; Relations/Rollups/Buttons added after targets exist) ----
        let acct_title_id = new_id();
        let acct_class_id = new_id();
        let acct_group_id = new_id();
        let acct_tags_id = new_id();
        let acct_inst_id = new_id();
        let acct_manual_bal_id = new_id();
        let acct_holdings_rel_id = new_id();
        let acct_holdings_val_id = new_id();
        let acct_bal_id = new_id();
        let acct_net_id = new_id();
        let acct_snap_btn_id = new_id();

        let acct_table_view_id = new_id();
        let acct_board_view_id = new_id();
        let acct_assets_view_id = new_id();
        let acct_debts_view_id = new_id();
        let acct_group_chart_id = new_id();
        let acct_tag_chart_id = new_id();
        let acct_nw_kpi_id = new_id();
        let acct_assets_kpi_id = new_id();
        let acct_debts_kpi_id = new_id();

        let accounts_db_initial = Database {
            id: accounts_db_id.clone(),
            page_id: String::new(),
            name: "Accounts".into(),
            properties: vec![
                Property {
                    id: acct_title_id.clone(),
                    name: "Account".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: acct_class_id.clone(),
                    name: "Class".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [opt("Asset", "green"), opt("Liability", "red")]}),
                },
                Property {
                    id: acct_group_id.clone(),
                    name: "Group".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [
                        opt("Cash", "purple"),
                        opt("Investments", "blue"),
                        opt("Property", "green"),
                        opt("Credit Cards", "red"),
                        opt("Loans", "orange")
                    ]}),
                },
                Property {
                    id: acct_tags_id.clone(),
                    name: "Tags".into(),
                    kind: PropertyKind::MultiSelect,
                    config: json!({"options": [
                        opt("Liquid", "blue"),
                        opt("Core", "purple"),
                        opt("Emergency", "green"),
                        opt("Taxable", "yellow"),
                        opt("Retirement", "brown"),
                        opt("Real Estate", "gray"),
                        opt("Debt", "red")
                    ]}),
                },
                Property {
                    id: acct_inst_id.clone(),
                    name: "Institution".into(),
                    kind: PropertyKind::Text,
                    config: json!({}),
                },
                Property {
                    id: acct_manual_bal_id.clone(),
                    name: "Manual Balance".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
            ],
            views: vec![DatabaseView {
                id: acct_table_view_id.clone(),
                name: "All Accounts".into(),
                kind: ViewKind::Table,
                query: RecordQuery::default(),
                config: json!({}),
            }],
        };
        let accounts_page = self.create_database_page(
            workspace_id,
            Some(&finance_page.id),
            "Accounts",
            "🏦",
            accounts_db_initial,
        )?;

        // ---- 3. Holdings database (nested under Accounts, live-synced via Yahoo Finance) ----
        let hold_ticker_id = new_id();
        let hold_name_id = new_id();
        let hold_acct_rel_id = new_id();
        let hold_tags_id = new_id();
        let hold_shares_id = new_id();
        let hold_cost_id = new_id();
        let hold_price_id = new_id();
        let hold_val_id = new_id();
        let hold_gain_id = new_id();
        let hold_ret_id = new_id();
        let hold_sync_btn_id = new_id();

        let hold_table_view_id = new_id();
        let hold_tag_chart_id = new_id();
        let hold_ret_chart_id = new_id();
        let hold_total_kpi_id = new_id();

        let holdings_db = Database {
            id: holdings_db_id.clone(),
            page_id: String::new(),
            name: "Holdings".into(),
            properties: vec![
                Property {
                    id: hold_ticker_id.clone(),
                    name: "Ticker".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: hold_name_id.clone(),
                    name: "Security".into(),
                    kind: PropertyKind::Text,
                    config: json!({}),
                },
                Property {
                    id: hold_acct_rel_id.clone(),
                    name: "Account".into(),
                    kind: PropertyKind::Relation,
                    config: json!({"target_database_id": accounts_db_id}),
                },
                Property {
                    id: hold_tags_id.clone(),
                    name: "Tags".into(),
                    kind: PropertyKind::MultiSelect,
                    config: json!({"options": [
                        opt("US Equity", "blue"),
                        opt("Intl Equity", "purple"),
                        opt("Tech", "green"),
                        opt("Bonds", "yellow"),
                        opt("ETF", "gray")
                    ]}),
                },
                Property {
                    id: hold_shares_id.clone(),
                    name: "Shares".into(),
                    kind: PropertyKind::Number,
                    config: json!({"number_format": "number"}),
                },
                Property {
                    id: hold_cost_id.clone(),
                    name: "Avg Cost".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
                Property {
                    id: hold_price_id.clone(),
                    name: "Price".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
                Property {
                    id: hold_val_id.clone(),
                    name: "Market Value".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "round(prop(\"Shares\") * prop(\"Price\"), 2)",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
                Property {
                    id: hold_gain_id.clone(),
                    name: "Gain".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "round(prop(\"Shares\") * (prop(\"Price\") - prop(\"Avg Cost\")), 2)",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
                Property {
                    id: hold_ret_id.clone(),
                    name: "Return".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "if(empty(prop(\"Avg Cost\")), 0, (prop(\"Price\") - prop(\"Avg Cost\")) / prop(\"Avg Cost\"))",
                        "number_format": "percent",
                        "decimals": 1
                    }),
                },
                Property {
                    id: hold_sync_btn_id.clone(),
                    name: "Quote".into(),
                    kind: PropertyKind::Button,
                    config: json!({
                        "label": "Sync quote",
                        "action": {
                            "kind": "fetch_quote",
                            "ticker_property_id": hold_ticker_id,
                            "price_property_id": hold_price_id
                        }
                    }),
                },
            ],
            views: vec![
                DatabaseView {
                    id: hold_table_view_id.clone(),
                    name: "Positions".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery {
                        sorts: vec![SortRule {
                            property_id: hold_val_id.clone(),
                            descending: true,
                        }],
                        ..RecordQuery::default()
                    },
                    config: json!({
                        "calculations": {
                            hold_val_id.clone(): "sum",
                            hold_gain_id.clone(): "sum"
                        }
                    }),
                },
                DatabaseView {
                    id: hold_tag_chart_id.clone(),
                    name: "By Tag".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::Donut,
                        category_property_id: Some(hold_tags_id.clone()),
                        value_property_id: Some(hold_val_id.clone()),
                        aggregation: Aggregate::Sum,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
                DatabaseView {
                    id: hold_ret_chart_id.clone(),
                    name: "Returns".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::HorizontalBar,
                        category_property_id: Some(hold_ticker_id.clone()),
                        value_property_id: Some(hold_ret_id.clone()),
                        aggregation: Aggregate::Average,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
                DatabaseView {
                    id: hold_total_kpi_id.clone(),
                    name: "Total Portfolio".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::Number,
                        category_property_id: None,
                        value_property_id: Some(hold_val_id.clone()),
                        aggregation: Aggregate::Sum,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
            ],
        };
        let _holdings_page = self.create_database_page(
            workspace_id,
            Some(&accounts_page.id),
            "Holdings",
            "📈",
            holdings_db,
        )?;

        // ---- 4. Transactions database ----
        let tx_title_id = new_id();
        let tx_date_id = new_id();
        let tx_acct_rel_id = new_id();
        let tx_type_id = new_id();
        let tx_cat_id = new_id();
        let tx_tags_id = new_id();
        let tx_amt_id = new_id();
        let tx_abs_amt_id = new_id();
        let tx_cleared_id = new_id();
        let tx_clear_btn_id = new_id();
        let tx_notes_id = new_id();

        let tx_ledger_view_id = new_id();
        let tx_expenses_view_id = new_id();
        let tx_income_view_id = new_id();
        let tx_cat_chart_id = new_id();
        let tx_flow_chart_id = new_id();

        let tx_db = Database {
            id: tx_db_id.clone(),
            page_id: String::new(),
            name: "Transactions".into(),
            properties: vec![
                Property {
                    id: tx_title_id.clone(),
                    name: "Merchant".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: tx_date_id.clone(),
                    name: "Date".into(),
                    kind: PropertyKind::Date,
                    config: json!({}),
                },
                Property {
                    id: tx_acct_rel_id.clone(),
                    name: "Account".into(),
                    kind: PropertyKind::Relation,
                    config: json!({"target_database_id": accounts_db_id}),
                },
                Property {
                    id: tx_type_id.clone(),
                    name: "Type".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [
                        opt("Expense", "red"),
                        opt("Income", "green"),
                        opt("Transfer", "gray")
                    ]}),
                },
                Property {
                    id: tx_cat_id.clone(),
                    name: "Category".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [
                        opt("Salary", "green"),
                        opt("Housing", "blue"),
                        opt("Groceries", "green"),
                        opt("Dining", "orange"),
                        opt("Transport", "purple"),
                        opt("Software", "pink"),
                        opt("Health", "red")
                    ]}),
                },
                Property {
                    id: tx_tags_id.clone(),
                    name: "Tags".into(),
                    kind: PropertyKind::MultiSelect,
                    config: json!({"options": [
                        opt("Recurring", "purple"),
                        opt("Essential", "blue"),
                        opt("Discretionary", "orange"),
                        opt("Work", "gray")
                    ]}),
                },
                Property {
                    id: tx_amt_id.clone(),
                    name: "Amount".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
                Property {
                    id: tx_abs_amt_id.clone(),
                    name: "Absolute Amount".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "round(abs(prop(\"Amount\")), 2)",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
                Property {
                    id: tx_cleared_id.clone(),
                    name: "Cleared".into(),
                    kind: PropertyKind::Checkbox,
                    config: json!({}),
                },
                Property {
                    id: tx_clear_btn_id.clone(),
                    name: "Action".into(),
                    kind: PropertyKind::Button,
                    config: json!({
                        "label": "Toggle cleared",
                        "action": {
                            "kind": "toggle_checkbox",
                            "property_id": tx_cleared_id
                        }
                    }),
                },
                Property {
                    id: tx_notes_id.clone(),
                    name: "Notes".into(),
                    kind: PropertyKind::Text,
                    config: json!({}),
                },
            ],
            views: vec![
                DatabaseView {
                    id: tx_ledger_view_id.clone(),
                    name: "Ledger".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery {
                        sorts: vec![SortRule {
                            property_id: tx_date_id.clone(),
                            descending: true,
                        }],
                        ..RecordQuery::default()
                    },
                    config: json!({
                        "hidden_property_ids": [tx_abs_amt_id.clone()],
                        "calculations": {
                            tx_amt_id.clone(): "sum"
                        }
                    }),
                },
                DatabaseView {
                    id: tx_expenses_view_id,
                    name: "Expenses".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery {
                        filter: Some(FilterExpr::Rule(FilterRule {
                            property_id: tx_type_id.clone(),
                            op: FilterOp::Eq,
                            value: json!("Expense"),
                        })),
                        sorts: vec![SortRule {
                            property_id: tx_date_id.clone(),
                            descending: true,
                        }],
                        ..RecordQuery::default()
                    },
                    config: json!({
                        "hidden_property_ids": [tx_abs_amt_id.clone()],
                        "calculations": {
                            tx_amt_id.clone(): "sum"
                        }
                    }),
                },
                DatabaseView {
                    id: tx_income_view_id,
                    name: "Income".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery {
                        filter: Some(FilterExpr::Rule(FilterRule {
                            property_id: tx_type_id.clone(),
                            op: FilterOp::Eq,
                            value: json!("Income"),
                        })),
                        sorts: vec![SortRule {
                            property_id: tx_date_id.clone(),
                            descending: true,
                        }],
                        ..RecordQuery::default()
                    },
                    config: json!({
                        "hidden_property_ids": [tx_abs_amt_id.clone()],
                        "calculations": {
                            tx_amt_id.clone(): "sum"
                        }
                    }),
                },
                DatabaseView {
                    id: tx_cat_chart_id.clone(),
                    name: "By Category".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery {
                        filter: Some(FilterExpr::Rule(FilterRule {
                            property_id: tx_type_id.clone(),
                            op: FilterOp::Eq,
                            value: json!("Expense"),
                        })),
                        ..RecordQuery::default()
                    },
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::Donut,
                        category_property_id: Some(tx_cat_id.clone()),
                        value_property_id: Some(tx_abs_amt_id.clone()),
                        aggregation: Aggregate::Sum,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
                DatabaseView {
                    id: tx_flow_chart_id.clone(),
                    name: "Cash Flow".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::VerticalBar,
                        category_property_id: Some(tx_date_id.clone()),
                        value_property_id: Some(tx_amt_id.clone()),
                        aggregation: Aggregate::Sum,
                        date_bucket: DateBucket::Month,
                        series_property_id: Some(tx_type_id.clone()),
                    }}),
                },
            ],
        };
        let _tx_page = self.create_database_page(
            workspace_id,
            Some(&finance_page.id),
            "Transactions",
            "💳",
            tx_db,
        )?;

        // ---- 5. Budgets database ----
        let bud_title_id = new_id();
        let bud_month_id = new_id();
        let bud_tags_id = new_id();
        let bud_alloc_id = new_id();
        let bud_tx_rel_id = new_id();
        let bud_spent_id = new_id();
        let bud_rem_id = new_id();
        let bud_util_id = new_id();
        let bud_status_id = new_id();

        let bud_table_view_id = new_id();
        let bud_chart_view_id = new_id();

        let budgets_db = Database {
            id: budgets_db_id.clone(),
            page_id: String::new(),
            name: "Budgets".into(),
            properties: vec![
                Property {
                    id: bud_title_id.clone(),
                    name: "Category".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: bud_month_id.clone(),
                    name: "Month".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [opt("2026-11", "blue"), opt("2026-10", "gray")]}),
                },
                Property {
                    id: bud_tags_id.clone(),
                    name: "Tags".into(),
                    kind: PropertyKind::MultiSelect,
                    config: json!({"options": [
                        opt("Fixed", "blue"),
                        opt("Variable", "orange"),
                        opt("Essential", "green")
                    ]}),
                },
                Property {
                    id: bud_alloc_id.clone(),
                    name: "Allocated".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
                Property {
                    id: bud_tx_rel_id.clone(),
                    name: "Transactions".into(),
                    kind: PropertyKind::Relation,
                    config: json!({"target_database_id": tx_db_id}),
                },
                Property {
                    id: bud_spent_id.clone(),
                    name: "Spent".into(),
                    kind: PropertyKind::Rollup,
                    config: json!({
                        "relation_property_id": bud_tx_rel_id,
                        "target_property_id": tx_amt_id,
                        "operation": "sum",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
                Property {
                    id: bud_rem_id.clone(),
                    name: "Remaining".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "round(prop(\"Allocated\") - abs(if(empty(prop(\"Spent\")), 0, prop(\"Spent\"))), 2)",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
                Property {
                    id: bud_util_id.clone(),
                    name: "Utilization".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "if(empty(prop(\"Allocated\")), 0, abs(if(empty(prop(\"Spent\")), 0, prop(\"Spent\"))) / prop(\"Allocated\"))",
                        "number_format": "percent",
                        "decimals": 0
                    }),
                },
                Property {
                    id: bud_status_id.clone(),
                    name: "Health".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "if(abs(if(empty(prop(\"Spent\")), 0, prop(\"Spent\"))) > prop(\"Allocated\"), \"Over budget\", \"On track\")"
                    }),
                },
            ],
            views: vec![
                DatabaseView {
                    id: bud_table_view_id.clone(),
                    name: "Monthly Budgets".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery::default(),
                    config: json!({
                        "calculations": {
                            bud_alloc_id.clone(): "sum",
                            bud_spent_id.clone(): "sum",
                            bud_rem_id.clone(): "sum"
                        }
                    }),
                },
                DatabaseView {
                    id: bud_chart_view_id.clone(),
                    name: "Utilization".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::HorizontalBar,
                        category_property_id: Some(bud_title_id.clone()),
                        value_property_id: Some(bud_util_id.clone()),
                        aggregation: Aggregate::Average,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
            ],
        };
        let _budgets_page = self.create_database_page(
            workspace_id,
            Some(&finance_page.id),
            "Budgets",
            "🎯",
            budgets_db,
        )?;

        // ---- 6. Reports database (Dashboard default view + Balance Snapshots history table) ----
        let rep_title_id = new_id();
        let rep_date_id = new_id();
        let rep_acct_rel_id = new_id();
        let rep_class_id = new_id();
        let rep_group_id = new_id();
        let rep_tags_id = new_id();
        let rep_bal_id = new_id();
        let rep_net_id = new_id();

        let rep_dash_view_id = new_id();
        let rep_snaps_view_id = new_id();
        let rep_nw_line_view_id = new_id();

        let reports_db = Database {
            id: reports_db_id.clone(),
            page_id: String::new(),
            name: "Reports".into(),
            properties: vec![
                Property {
                    id: rep_title_id.clone(),
                    name: "Snapshot".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                },
                Property {
                    id: rep_date_id.clone(),
                    name: "Date".into(),
                    kind: PropertyKind::Date,
                    config: json!({}),
                },
                Property {
                    id: rep_acct_rel_id.clone(),
                    name: "Account".into(),
                    kind: PropertyKind::Relation,
                    config: json!({"target_database_id": accounts_db_id}),
                },
                Property {
                    id: rep_class_id.clone(),
                    name: "Class".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [opt("Asset", "green"), opt("Liability", "red")]}),
                },
                Property {
                    id: rep_group_id.clone(),
                    name: "Group".into(),
                    kind: PropertyKind::Select,
                    config: json!({"options": [
                        opt("Cash", "purple"),
                        opt("Investments", "blue"),
                        opt("Property", "green"),
                        opt("Credit Cards", "red"),
                        opt("Loans", "orange")
                    ]}),
                },
                Property {
                    id: rep_tags_id.clone(),
                    name: "Tags".into(),
                    kind: PropertyKind::MultiSelect,
                    config: json!({"options": [
                        opt("Liquid", "blue"),
                        opt("Core", "purple"),
                        opt("Emergency", "green"),
                        opt("Taxable", "yellow"),
                        opt("Retirement", "brown"),
                        opt("Real Estate", "gray"),
                        opt("Debt", "red")
                    ]}),
                },
                Property {
                    id: rep_bal_id.clone(),
                    name: "Balance".into(),
                    kind: PropertyKind::Number,
                    config: currency_cfg(),
                },
                Property {
                    id: rep_net_id.clone(),
                    name: "Net Value".into(),
                    kind: PropertyKind::Formula,
                    config: json!({
                        "expression": "if(prop(\"Class\") == \"Liability\", -prop(\"Balance\"), prop(\"Balance\"))",
                        "number_format": "currency",
                        "currency_symbol": "$",
                        "decimals": 2
                    }),
                },
            ],
            views: vec![
                DatabaseView {
                    id: rep_dash_view_id.clone(),
                    name: "Reports".into(),
                    kind: ViewKind::Dashboard,
                    query: RecordQuery::default(),
                    config: json!({}),
                },
                DatabaseView {
                    id: rep_nw_line_view_id.clone(),
                    name: "Net Worth Trend".into(),
                    kind: ViewKind::Chart,
                    query: RecordQuery::default(),
                    config: json!({"chart": ChartConfig {
                        kind: ChartType::Line,
                        category_property_id: Some(rep_date_id.clone()),
                        value_property_id: Some(rep_net_id.clone()),
                        aggregation: Aggregate::Sum,
                        date_bucket: DateBucket::Month,
                        series_property_id: None,
                    }}),
                },
                DatabaseView {
                    id: rep_snaps_view_id.clone(),
                    name: "Balance Snapshots".into(),
                    kind: ViewKind::Table,
                    query: RecordQuery {
                        sorts: vec![SortRule {
                            property_id: rep_date_id.clone(),
                            descending: true,
                        }],
                        ..RecordQuery::default()
                    },
                    config: json!({
                        "calculations": {
                            rep_net_id.clone(): "sum"
                        }
                    }),
                },
            ],
        };
        let mut reports_page = self.create_database_page(
            workspace_id,
            Some(&finance_page.id),
            "Reports",
            "📊",
            reports_db,
        )?;
        reports_page.settings.full_width = true;
        self.update_page(&reports_page)?;

        // ---- 7. Upgrade Accounts schema now that Holdings & Reports exist (Relations, Rollup, Formulas, Snapshot Button, Views) ----
        let mut accounts_db = self
            .get_database(&accounts_db_id)?
            .expect("accounts db just created");
        accounts_db.properties.extend([
            Property {
                id: acct_holdings_rel_id.clone(),
                name: "Holdings".into(),
                kind: PropertyKind::Relation,
                config: json!({"target_database_id": holdings_db_id}),
            },
            Property {
                id: acct_holdings_val_id.clone(),
                name: "Holdings Value".into(),
                kind: PropertyKind::Rollup,
                config: json!({
                    "relation_property_id": acct_holdings_rel_id,
                    "target_property_id": hold_val_id,
                    "operation": "sum",
                    "number_format": "currency",
                    "currency_symbol": "$",
                    "decimals": 2
                }),
            },
            Property {
                id: acct_bal_id.clone(),
                name: "Balance".into(),
                kind: PropertyKind::Formula,
                config: json!({
                    "expression": "round(if(empty(prop(\"Holdings Value\")), prop(\"Manual Balance\"), prop(\"Holdings Value\")), 2)",
                    "number_format": "currency",
                    "currency_symbol": "$",
                    "decimals": 2
                }),
            },
            Property {
                id: acct_net_id.clone(),
                name: "Net Contribution".into(),
                kind: PropertyKind::Formula,
                config: json!({
                    "expression": "if(prop(\"Class\") == \"Liability\", -prop(\"Balance\"), prop(\"Balance\"))",
                    "number_format": "currency",
                    "currency_symbol": "$",
                    "decimals": 2
                }),
            },
            Property {
                id: acct_snap_btn_id.clone(),
                name: "Snapshot".into(),
                kind: PropertyKind::Button,
                config: json!({
                    "label": "Record snapshot",
                    "action": {
                        "kind": "create_record",
                        "target_database_id": reports_db_id,
                        "title_template": "{title} · {today}",
                        "values": {
                            rep_date_id.clone(): {"$ref": "today"},
                            rep_acct_rel_id.clone(): {"$ref": "record_id"},
                            rep_class_id.clone(): {"$prop": acct_class_id},
                            rep_group_id.clone(): {"$prop": acct_group_id},
                            rep_tags_id.clone(): {"$prop": acct_tags_id},
                            rep_bal_id.clone(): {"$prop": acct_bal_id}
                        }
                    }
                }),
            },
        ]);
        accounts_db.views = vec![
            DatabaseView {
                id: acct_table_view_id.clone(),
                name: "All Accounts".into(),
                kind: ViewKind::Table,
                query: RecordQuery {
                    sorts: vec![SortRule {
                        property_id: acct_bal_id.clone(),
                        descending: true,
                    }],
                    ..RecordQuery::default()
                },
                config: json!({
                    "calculations": {
                        acct_bal_id.clone(): "sum",
                        acct_net_id.clone(): "sum"
                    }
                }),
            },
            DatabaseView {
                id: acct_board_view_id,
                name: "By Group".into(),
                kind: ViewKind::Board,
                query: RecordQuery::default(),
                config: json!({"group_by": acct_group_id}),
            },
            DatabaseView {
                id: acct_assets_view_id,
                name: "Assets".into(),
                kind: ViewKind::Table,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: acct_class_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Asset"),
                    })),
                    ..RecordQuery::default()
                },
                config: json!({"calculations": {acct_bal_id.clone(): "sum"}}),
            },
            DatabaseView {
                id: acct_debts_view_id,
                name: "Debts".into(),
                kind: ViewKind::Table,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: acct_class_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Liability"),
                    })),
                    ..RecordQuery::default()
                },
                config: json!({"calculations": {acct_bal_id.clone(): "sum"}}),
            },
            DatabaseView {
                id: acct_group_chart_id.clone(),
                name: "Allocation".into(),
                kind: ViewKind::Chart,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: acct_class_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Asset"),
                    })),
                    ..RecordQuery::default()
                },
                config: json!({"chart": ChartConfig {
                    kind: ChartType::Donut,
                    category_property_id: Some(acct_group_id.clone()),
                    value_property_id: Some(acct_bal_id.clone()),
                    aggregation: Aggregate::Sum,
                    date_bucket: DateBucket::Month,
                    series_property_id: None,
                }}),
            },
            DatabaseView {
                id: acct_tag_chart_id.clone(),
                name: "By Tag".into(),
                kind: ViewKind::Chart,
                query: RecordQuery::default(),
                config: json!({"chart": ChartConfig {
                    kind: ChartType::HorizontalBar,
                    category_property_id: Some(acct_tags_id.clone()),
                    value_property_id: Some(acct_bal_id.clone()),
                    aggregation: Aggregate::Sum,
                    date_bucket: DateBucket::Month,
                    series_property_id: None,
                }}),
            },
            DatabaseView {
                id: acct_nw_kpi_id.clone(),
                name: "Net Worth".into(),
                kind: ViewKind::Chart,
                query: RecordQuery::default(),
                config: json!({"chart": ChartConfig {
                    kind: ChartType::Number,
                    category_property_id: None,
                    value_property_id: Some(acct_net_id.clone()),
                    aggregation: Aggregate::Sum,
                    date_bucket: DateBucket::Month,
                    series_property_id: None,
                }}),
            },
            DatabaseView {
                id: acct_assets_kpi_id.clone(),
                name: "Total Assets".into(),
                kind: ViewKind::Chart,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: acct_class_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Asset"),
                    })),
                    ..RecordQuery::default()
                },
                config: json!({"chart": ChartConfig {
                    kind: ChartType::Number,
                    category_property_id: None,
                    value_property_id: Some(acct_bal_id.clone()),
                    aggregation: Aggregate::Sum,
                    date_bucket: DateBucket::Month,
                    series_property_id: None,
                }}),
            },
            DatabaseView {
                id: acct_debts_kpi_id.clone(),
                name: "Total Debts".into(),
                kind: ViewKind::Chart,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: acct_class_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Liability"),
                    })),
                    ..RecordQuery::default()
                },
                config: json!({"chart": ChartConfig {
                    kind: ChartType::Number,
                    category_property_id: None,
                    value_property_id: Some(acct_bal_id.clone()),
                    aggregation: Aggregate::Sum,
                    date_bucket: DateBucket::Month,
                    series_property_id: None,
                }}),
            },
        ];
        self.save_database(&accounts_db)?;

        // ---- 8. Populate realistic starter records across Accounts, Holdings, Transactions, Budgets, Snapshots ----
        let seed_accounts = [
            ("Chase Checking", "Asset", "Cash", vec!["Liquid", "Core"], "Chase", 14_250.0),
            ("Marcus Savings", "Asset", "Cash", vec!["Liquid", "Emergency"], "Goldman Sachs", 28_600.0),
            ("Vanguard Brokerage", "Asset", "Investments", vec!["Taxable", "Core"], "Vanguard", 112_300.0),
            ("Fidelity 401(k)", "Asset", "Investments", vec!["Retirement", "Core"], "Fidelity", 74_120.0),
            ("Primary Residence", "Asset", "Property", vec!["Real Estate"], "Valuation", 465_000.0),
            ("Amex Gold", "Liability", "Credit Cards", vec!["Debt"], "American Express", 2_180.0),
            ("Chase Sapphire", "Liability", "Credit Cards", vec!["Debt"], "Chase", 1_240.0),
            ("Home Mortgage", "Liability", "Loans", vec!["Debt", "Real Estate"], "Wells Fargo", 284_500.0),
        ];
        let mut acct_ids: BTreeMap<&str, String> = BTreeMap::new();
        for (name, class, group, tags, inst, bal) in seed_accounts {
            let mut vals = BTreeMap::new();
            vals.insert(acct_class_id.clone(), json!(class));
            vals.insert(acct_group_id.clone(), json!(group));
            vals.insert(acct_tags_id.clone(), json!(tags));
            vals.insert(acct_inst_id.clone(), json!(inst));
            vals.insert(acct_manual_bal_id.clone(), json!(bal));
            let rec = self.create_record(&accounts_db_id, name, &vals)?;
            acct_ids.insert(name, rec.id);
        }

        // Holdings linked to Vanguard Brokerage (and rolled back up to Accounts.Holdings!)
        let vanguard_id = acct_ids["Vanguard Brokerage"].clone();
        let seed_holdings = [
            ("VTI", "Vanguard Total Stock Market ETF", vec!["US Equity", "ETF"], 195.0, 245.0, 298.40),
            ("VXUS", "Vanguard Total Intl Stock ETF", vec!["Intl Equity", "ETF"], 360.0, 57.70, 64.20),
            ("MSFT", "Microsoft Corporation", vec!["US Equity", "Tech"], 30.0, 348.13, 442.80),
            ("BND", "Vanguard Total Bond Market ETF", vec!["Bonds", "ETF"], 130.0, 70.17, 73.34),
            ("AAPL", "Apple Inc.", vec!["US Equity", "Tech"], 35.0, 195.48, 233.77),
        ];
        let mut vanguard_holding_ids = Vec::new();
        for (ticker, sec_name, tags, shares, cost, price) in seed_holdings {
            let mut vals = BTreeMap::new();
            vals.insert(hold_name_id.clone(), json!(sec_name));
            vals.insert(hold_acct_rel_id.clone(), json!([vanguard_id]));
            vals.insert(hold_tags_id.clone(), json!(tags));
            vals.insert(hold_shares_id.clone(), json!(shares));
            vals.insert(hold_cost_id.clone(), json!(cost));
            vals.insert(hold_price_id.clone(), json!(price));
            let rec = self.create_record(&holdings_db_id, ticker, &vals)?;
            vanguard_holding_ids.push(rec.id);
        }
        // Link Vanguard Brokerage -> Holdings so Rollup + Balance formula stay live!
        self.set_record_value_if_unchanged(
            &vanguard_id,
            &acct_holdings_rel_id,
            &Value::Null,
            json!(vanguard_holding_ids),
        )
        .ok();
        // Direct relation update via save_record since set_record_value_if_unchanged guards Relation
        if let Some(mut vrec) = self.get_record(&vanguard_id)? {
            vrec.values
                .insert(acct_holdings_rel_id.clone(), json!(vanguard_holding_ids));
            self.save_record(&vrec)?;
        }

        // Transactions linked to Accounts
        let chase_id = acct_ids["Chase Checking"].clone();
        let amex_id = acct_ids["Amex Gold"].clone();
        let sapph_id = acct_ids["Chase Sapphire"].clone();
        let seed_txs = [
            ("Direct Deposit · Payroll", "2026-11-15", &chase_id, "Income", "Salary", vec!["Recurring", "Essential"], 5_725.00),
            ("Direct Deposit · Payroll", "2026-11-01", &chase_id, "Income", "Salary", vec!["Recurring", "Essential"], 5_725.00),
            ("Wells Fargo Mortgage", "2026-11-02", &chase_id, "Expense", "Housing", vec!["Recurring", "Essential"], -2_450.00),
            ("Whole Foods Market", "2026-11-24", &amex_id, "Expense", "Groceries", vec!["Essential"], -184.60),
            ("Trader Joe's", "2026-11-18", &amex_id, "Expense", "Groceries", vec!["Essential"], -142.30),
            ("Blue Bottle Coffee", "2026-11-22", &amex_id, "Expense", "Dining", vec!["Discretionary"], -18.50),
            ("Sushi Nakazawa", "2026-11-14", &amex_id, "Expense", "Dining", vec!["Discretionary"], -215.00),
            ("Uber & Metro Transit", "2026-11-19", &sapph_id, "Expense", "Transport", vec!["Essential"], -96.40),
            ("Cloudflare & Linear", "2026-11-10", &sapph_id, "Expense", "Software", vec!["Recurring", "Work"], -124.00),
            ("Equinox Membership", "2026-11-05", &sapph_id, "Expense", "Health", vec!["Recurring"], -290.00),
            ("Direct Deposit · Payroll", "2026-10-15", &chase_id, "Income", "Salary", vec!["Recurring", "Essential"], 5_725.00),
            ("Direct Deposit · Payroll", "2026-10-01", &chase_id, "Income", "Salary", vec!["Recurring", "Essential"], 5_725.00),
            ("Wells Fargo Mortgage", "2026-10-02", &chase_id, "Expense", "Housing", vec!["Recurring", "Essential"], -2_450.00),
            ("Whole Foods Market", "2026-10-20", &amex_id, "Expense", "Groceries", vec!["Essential"], -410.00),
            ("Dining & Coffee", "2026-10-16", &amex_id, "Expense", "Dining", vec!["Discretionary"], -360.00),
        ];
        let mut nov_tx_by_cat: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (merch, date, aid, kind, cat, tags, amt) in seed_txs {
            let mut vals = BTreeMap::new();
            vals.insert(tx_date_id.clone(), json!(date));
            vals.insert(tx_acct_rel_id.clone(), json!([aid]));
            vals.insert(tx_type_id.clone(), json!(kind));
            vals.insert(tx_cat_id.clone(), json!(cat));
            vals.insert(tx_tags_id.clone(), json!(tags));
            vals.insert(tx_amt_id.clone(), json!(amt));
            vals.insert(tx_cleared_id.clone(), json!(true));
            let rec = self.create_record(&tx_db_id, merch, &vals)?;
            if date.starts_with("2026-11") && kind == "Expense" {
                nov_tx_by_cat.entry(cat).or_default().push(rec.id);
            }
        }

        // Budgets linked to November Transactions
        let seed_budgets = [
            ("Housing", vec!["Fixed", "Essential"], 2_500.0),
            ("Groceries", vec!["Variable", "Essential"], 650.0),
            ("Dining", vec!["Variable"], 200.0),
            ("Transport", vec!["Variable", "Essential"], 250.0),
            ("Software", vec!["Fixed"], 200.0),
            ("Health", vec!["Fixed", "Essential"], 350.0),
        ];
        for (cat, tags, alloc) in seed_budgets {
            let mut vals = BTreeMap::new();
            vals.insert(bud_month_id.clone(), json!("2026-11"));
            vals.insert(bud_tags_id.clone(), json!(tags));
            vals.insert(bud_alloc_id.clone(), json!(alloc));
            if let Some(ids) = nov_tx_by_cat.get(cat) {
                vals.insert(bud_tx_rel_id.clone(), json!(ids));
            }
            self.create_record(&budgets_db_id, cat, &vals)?;
        }

        // Historical monthly Net Worth Snapshots in Reports so Net Worth Trend Line renders immediately
        let history_months = [
            ("2026-06-30", 358_400.0),
            ("2026-07-31", 367_900.0),
            ("2026-08-31", 374_200.0),
            ("2026-09-30", 385_100.0),
            ("2026-10-31", 394_800.0),
            ("2026-11-28", 406_350.0),
        ];
        for (date, net_val) in history_months {
            let mut vals = BTreeMap::new();
            vals.insert(rep_date_id.clone(), json!(date));
            vals.insert(rep_acct_rel_id.clone(), json!([vanguard_id]));
            vals.insert(rep_class_id.clone(), json!("Asset"));
            vals.insert(rep_group_id.clone(), json!("Investments"));
            vals.insert(rep_tags_id.clone(), json!(["Core", "Taxable"]));
            vals.insert(rep_bal_id.clone(), json!(net_val));
            self.create_record(&reports_db_id, &format!("Portfolio · {date}"), &vals)?;
        }

        // ---- 9. Wire the Finance Overview Dashboard & Reports Dashboard widgets ----
        let finance_dashboard = DashboardConfig {
            widgets: vec![
                widget(&accounts_db_id, &acct_nw_kpi_id, 1, 128, "Net Worth"),
                widget(&accounts_db_id, &acct_assets_kpi_id, 1, 128, "Total Assets"),
                widget(&accounts_db_id, &acct_debts_kpi_id, 1, 128, "Total Debts"),
                widget(&holdings_db_id, &hold_total_kpi_id, 1, 128, "Tracked Holdings"),
                widget(&reports_db_id, &rep_nw_line_view_id, 2, 320, "Net Worth Trend"),
                widget(&accounts_db_id, &acct_group_chart_id, 2, 320, "Allocation by Group"),
                widget(&accounts_db_id, &acct_tag_chart_id, 2, 320, "Accounts by Tag"),
                widget(&tx_db_id, &tx_flow_chart_id, 2, 320, "Monthly Cash Flow"),
            ],
            global_filters: Vec::new(),
            global_filter_expr: None,
            extra: Default::default(),
        };
        self.save_dashboard(
            &finance_db_id,
            &finance_dash_view_id,
            &DashboardConfig::default(),
            &finance_dashboard,
        )?;

        let reports_dashboard = DashboardConfig {
            widgets: vec![
                widget(&reports_db_id, &rep_nw_line_view_id, 2, 320, "Net Worth Over Time"),
                widget(&tx_db_id, &tx_flow_chart_id, 2, 320, "Cash Flow by Month"),
                widget(&tx_db_id, &tx_cat_chart_id, 2, 320, "Spending by Category"),
                widget(&budgets_db_id, &bud_chart_view_id, 2, 320, "Budget Utilization"),
                widget(&accounts_db_id, &acct_tag_chart_id, 2, 320, "Balances by Tag"),
                widget(&holdings_db_id, &hold_tag_chart_id, 2, 320, "Holdings by Sector Tag"),
            ],
            global_filters: Vec::new(),
            global_filter_expr: None,
            extra: Default::default(),
        };
        self.save_dashboard(
            &reports_db_id,
            &rep_dash_view_id,
            &DashboardConfig::default(),
            &reports_dashboard,
        )?;

        Ok(finance_page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finance_suite_wires_relations_rollups_formulas_tag_charts_and_live_quote_targets() {
        let mut store = Store::in_memory().unwrap();
        let ws = store.create_workspace("Personal", "💰").unwrap();
        let finance = store.create_finance_suite(&ws.id, None, "Finance").unwrap();
        assert_eq!(finance.title, "Finance");
        assert!(finance.settings.full_width);

        let children = store.list_pages(&ws.id).unwrap();
        let sub_titles: Vec<&str> = children
            .iter()
            .filter(|p| p.parent_id.as_deref() == Some(finance.id.as_str()))
            .map(|p| p.title.as_str())
            .collect();
        assert!(sub_titles.contains(&"Accounts"));
        assert!(sub_titles.contains(&"Transactions"));
        assert!(sub_titles.contains(&"Budgets"));
        assert!(sub_titles.contains(&"Reports"));
        let reports_page = children.iter().find(|p| p.title == "Reports").unwrap();
        assert!(reports_page.settings.full_width);

        // Verify live quote targets discover the 5 seeded holdings
        let targets = store.live_quote_targets(&ws.id).unwrap();
        assert_eq!(targets.len(), 5);
        assert!(targets.iter().any(|t| t.ticker == "VTI"));

        // Verify Accounts By Tag chart groups by MultiSelect tags cleanly with currency formatting
        let acct_page = children.iter().find(|p| p.title == "Accounts").unwrap();
        let acct_db = store.get_database_by_page(&acct_page.id).unwrap().unwrap();
        let tag_view = acct_db.views.iter().find(|v| v.name == "By Tag").unwrap();
        let cfg: ChartConfig = serde_json::from_value(tag_view.config["chart"].clone()).unwrap();
        let proj = store
            .chart_projection(&acct_db.id, &tag_view.id, &cfg, None, "")
            .unwrap();
        assert!(proj.points.iter().any(|p| p.category == "Liquid"));
        assert!(proj.points.iter().any(|p| p.category == "Taxable"));
        assert_eq!(
            proj.value_format.as_ref().map(|f| f.format),
            Some(crate::NumberFormat::Currency)
        );

        // Verify exact MultiSelect tag filter works (filtering "Taxable" returns only Vanguard Brokerage)
        let tags_prop = acct_db.properties.iter().find(|p| p.name == "Tags").unwrap();
        let filter = FilterExpr::Rule(FilterRule {
            property_id: tags_prop.id.clone(),
            op: FilterOp::Contains,
            value: json!("Taxable"),
        });
        let filtered = store
            .query_records(
                &acct_db.id,
                &RecordQuery {
                    filter: Some(filter),
                    ..RecordQuery::default()
                },
            )
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title, "Vanguard Brokerage");

        // Verify updating a holding's live price cascades through Market Value -> Rollup -> Account Balance!
        let vti = targets.iter().find(|t| t.ticker == "VTI").unwrap();
        let old_rec = store.get_record(&vti.record_id).unwrap().unwrap();
        let old_price = old_rec
            .values
            .get(&vti.price_property_id)
            .cloned()
            .unwrap_or(Value::Null);
        store
            .set_record_value_if_unchanged(
                &vti.record_id,
                &vti.price_property_id,
                &old_price,
                json!(359.40),
            )
            .unwrap();
        let bal_prop = acct_db.properties.iter().find(|p| p.name == "Balance").unwrap();
        let updated_vanguard = store
            .query_records(&acct_db.id, &RecordQuery::default())
            .unwrap()
            .into_iter()
            .find(|r| r.title == "Vanguard Brokerage")
            .unwrap();
        let new_bal = updated_vanguard
            .values
            .get(&bal_prop.id)
            .and_then(Value::as_f64)
            .unwrap();
        // 195 * 359.40 + 360 * 64.20 + 30 * 442.80 + 130 * 73.34 + 35 * 233.77 = 124,195.15
        assert!((new_bal - 124_195.15).abs() < 0.05, "expected ~124195.15, got {new_bal}");
    }
}
