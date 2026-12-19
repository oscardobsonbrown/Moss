use crate::{
    FilterExpr, FilterOp, FilterRule, PropertyKind, RecordQuery, Store,
    chart::{Aggregate, ChartConfig, ChartType, DateBucket},
    dashboard::{DashboardConfig, DashboardFilter, DashboardFilterExpr},
    number_format::{NumberFormat, format_number_value},
};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn bench_median(iters: usize, mut f: impl FnMut()) -> Duration {
    for _ in 0..3 {
        f();
    }
    let mut times = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        f();
        times.push(start.elapsed());
    }
    times.sort();
    times[times.len() / 2]
}

fn seed_large_finance_db(
    rows: usize,
) -> (
    Store,
    crate::Database,
    String,
    String,
    String,
    String,
    String,
) {
    let mut store = Store::in_memory().unwrap();
    let ws = store.create_workspace("Bench", "").unwrap();
    let def = crate::Database {
        id: crate::new_id(),
        page_id: String::new(),
        name: "Accounts".into(),
        properties: vec![crate::Property {
            id: crate::new_id(),
            name: "Name".into(),
            kind: PropertyKind::Title,
            config: json!({}),
        }],
        views: vec![crate::DatabaseView {
            id: crate::new_id(),
            name: "Table".into(),
            kind: crate::ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({}),
        }],
    };
    let page = store
        .create_database_page(&ws.id, None, "Accounts", "", def)
        .unwrap();
    let db = store.get_database_by_page(&page.id).unwrap().unwrap();
    let db = store
        .add_property(&db.id, "Class", PropertyKind::Select)
        .unwrap();
    let db = store
        .add_property(&db.id, "Tags", PropertyKind::MultiSelect)
        .unwrap();
    let db = store
        .add_property(&db.id, "Balance", PropertyKind::Number)
        .unwrap();
    let db = store
        .add_property(&db.id, "Date", PropertyKind::Date)
        .unwrap();
    let db = store
        .add_property(&db.id, "Active", PropertyKind::Checkbox)
        .unwrap();

    let class_id = db
        .properties
        .iter()
        .find(|p| p.name == "Class")
        .unwrap()
        .id
        .clone();
    let tags_id = db
        .properties
        .iter()
        .find(|p| p.name == "Tags")
        .unwrap()
        .id
        .clone();
    let bal_id = db
        .properties
        .iter()
        .find(|p| p.name == "Balance")
        .unwrap()
        .id
        .clone();
    let date_id = db
        .properties
        .iter()
        .find(|p| p.name == "Date")
        .unwrap()
        .id
        .clone();
    let active_id = db
        .properties
        .iter()
        .find(|p| p.name == "Active")
        .unwrap()
        .id
        .clone();

    let classes = ["Asset", "Liability", "Cash", "Property", "Investment"];
    let tag_sets: [&[&str]; 6] = [
        &["Core", "Liquid"],
        &["Taxable", "Investment"],
        &["Retirement", "Core"],
        &["Debt", "Real Estate"],
        &["Emergency", "Liquid"],
        &["Taxable", "Core", "Liquid"],
    ];

    for i in 0..rows {
        let mut vals = BTreeMap::new();
        vals.insert(class_id.clone(), json!(classes[i % classes.len()]));
        vals.insert(tags_id.clone(), json!(tag_sets[i % tag_sets.len()]));
        vals.insert(bal_id.clone(), json!(((i as f64) * 137.45) - 2500.0));
        let month = (i % 12) + 1;
        let day = (i % 28) + 1;
        vals.insert(date_id.clone(), json!(format!("2026-{month:02}-{day:02}")));
        vals.insert(active_id.clone(), json!(i % 3 != 0));
        store
            .create_record(&db.id, &format!("Account {i}"), &vals)
            .unwrap();
    }
    let db = store.get_database(&db.id).unwrap().unwrap();
    (store, db, class_id, tags_id, bal_id, date_id, active_id)
}

#[test]
#[ignore]
fn bench_moss_core_features() {
    let (store, db, class_id, tags_id, bal_id, date_id, _active_id) = seed_large_finance_db(1500);
    let view_id = db.views[0].id.clone();

    // 1. MultiSelect has-any-of + nested OR/AND Airtable FilterExpr
    let nested_filter = FilterExpr::Any(vec![
        FilterExpr::Rule(FilterRule {
            property_id: tags_id.clone(),
            op: FilterOp::Contains,
            value: json!(["Taxable", "Liquid"]),
        }),
        FilterExpr::All(vec![
            FilterExpr::Rule(FilterRule {
                property_id: class_id.clone(),
                op: FilterOp::Eq,
                value: json!(["Asset", "Property"]),
            }),
            FilterExpr::Rule(FilterRule {
                property_id: bal_id.clone(),
                op: FilterOp::Ge,
                value: json!(50000.0),
            }),
        ]),
    ]);
    let q_nested = RecordQuery {
        filter: Some(nested_filter),
        sorts: Vec::new(),
        group_by: None,
        limit: 100,
        offset: 0,
    };
    let d_nested = bench_median(25, || {
        let rows = store.query_records(&db.id, &q_nested).unwrap();
        std::hint::black_box(rows);
    });

    // 2. Select array filter + Date range + Number
    let select_filter = FilterExpr::All(vec![
        FilterExpr::Rule(FilterRule {
            property_id: class_id.clone(),
            op: FilterOp::Eq,
            value: json!(["Asset", "Cash", "Investment"]),
        }),
        FilterExpr::Rule(FilterRule {
            property_id: date_id.clone(),
            op: FilterOp::Ge,
            value: json!("2026-04-01"),
        }),
        FilterExpr::Rule(FilterRule {
            property_id: bal_id.clone(),
            op: FilterOp::Gt,
            value: json!(1000.0),
        }),
    ]);
    let q_select = RecordQuery {
        filter: Some(select_filter),
        sorts: Vec::new(),
        group_by: None,
        limit: 100,
        offset: 0,
    };
    let d_select = bench_median(25, || {
        let rows = store.query_records(&db.id, &q_select).unwrap();
        std::hint::black_box(rows);
    });

    // 3. Chart projection grouped by MultiSelect tags (Sum)
    let tag_chart_cfg = ChartConfig {
        kind: ChartType::HorizontalBar,
        category_property_id: Some(tags_id.clone()),
        value_property_id: Some(bal_id.clone()),
        aggregation: Aggregate::Sum,
        date_bucket: DateBucket::Month,
        series_property_id: None,
        cumulative: false,
    };
    let d_chart_tags = bench_median(15, || {
        let data = store
            .chart_projection(&db.id, &view_id, &tag_chart_cfg, None, "")
            .unwrap();
        std::hint::black_box(data);
    });

    // 4. Chart projection grouped by Date (Month) with Sum
    let line_chart_cfg = ChartConfig {
        kind: ChartType::Line,
        category_property_id: Some(date_id.clone()),
        value_property_id: Some(bal_id.clone()),
        aggregation: Aggregate::Sum,
        date_bucket: DateBucket::Month,
        series_property_id: None,
        cumulative: false,
    };
    let d_chart_date = bench_median(15, || {
        let data = store
            .chart_projection(&db.id, &view_id, &line_chart_cfg, None, "")
            .unwrap();
        std::hint::black_box(data);
    });

    // 5. DashboardConfig::filter_for resolution (nested DashboardFilterExpr)
    let dash_cfg = DashboardConfig {
        widgets: Vec::new(),
        global_filters: Vec::new(),
        global_filter_expr: Some(DashboardFilterExpr::Any(vec![
            DashboardFilterExpr::Rule(DashboardFilter {
                property_name: "Tags".into(),
                property_kind: PropertyKind::MultiSelect,
                op: FilterOp::Contains,
                value: json!(["Taxable", "Liquid"]),
            }),
            DashboardFilterExpr::All(vec![
                DashboardFilterExpr::Rule(DashboardFilter {
                    property_name: "Class".into(),
                    property_kind: PropertyKind::Select,
                    op: FilterOp::Eq,
                    value: json!("Asset"),
                }),
                DashboardFilterExpr::Rule(DashboardFilter {
                    property_name: "Balance".into(),
                    property_kind: PropertyKind::Number,
                    op: FilterOp::Gt,
                    value: json!(1000.0),
                }),
            ]),
        ])),
        extra: Default::default(),
    };
    let d_dash_resolve = bench_median(50, || {
        for _ in 0..1000 {
            std::hint::black_box(dash_cfg.filter_for(&db));
        }
    });

    // 6. Number formatting batch (10,000 values across Currency/Percent/Plain)
    let mut prop_cur = db
        .properties
        .iter()
        .find(|p| p.id == bal_id)
        .unwrap()
        .clone();
    prop_cur.config = json!({ "number_format": NumberFormat::Currency, "currency_symbol": "$" });
    let mut prop_pct = prop_cur.clone();
    prop_pct.config = json!({ "number_format": NumberFormat::Percent });
    let mut prop_plain = prop_cur.clone();
    prop_plain.config = json!({ "number_format": NumberFormat::Plain });
    let sample_vals: Vec<serde_json::Value> = (0..2500)
        .map(|i| json!(((i as f64) * 1234.56) - 500000.0))
        .collect();
    let fixed = json!(429374.25);
    let d_num_fmt = bench_median(25, || {
        for v in &sample_vals {
            std::hint::black_box(format_number_value(&prop_cur, v));
            std::hint::black_box(format_number_value(&prop_pct, v));
            std::hint::black_box(format_number_value(&prop_plain, v));
            std::hint::black_box(format_number_value(&prop_cur, &fixed));
        }
    });

    // 7. Finance template end-to-end creation
    let d_finance_seed = bench_median(5, || {
        let mut s = Store::in_memory().unwrap();
        let ws = s.create_workspace("FinBench", "").unwrap();
        let p = s.create_finance_suite(&ws.id, None, "Finance").unwrap();
        std::hint::black_box(p);
    });

    println!("=== MOSS-CORE BENCHMARKS (median) ===");
    println!(
        "core_multiselect_nested_filter : {:>8.2} us",
        d_nested.as_secs_f64() * 1e6
    );
    println!(
        "core_select_date_num_filter    : {:>8.2} us",
        d_select.as_secs_f64() * 1e6
    );
    println!(
        "core_chart_multiselect_sum     : {:>8.2} us",
        d_chart_tags.as_secs_f64() * 1e6
    );
    println!(
        "core_chart_date_line_sum       : {:>8.2} us",
        d_chart_date.as_secs_f64() * 1e6
    );
    println!(
        "core_dashboard_filter_resolve  : {:>8.2} us (1000x)",
        d_dash_resolve.as_secs_f64() * 1e6
    );
    println!(
        "core_number_format_10k         : {:>8.2} us (10000x)",
        d_num_fmt.as_secs_f64() * 1e6
    );
    println!(
        "core_finance_suite_creation    : {:>8.2} ms",
        d_finance_seed.as_secs_f64() * 1e3
    );
}
