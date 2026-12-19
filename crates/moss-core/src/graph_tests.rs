use super::*;
use crate::{
    Block, BlockKind, Database, DatabaseView, FilterExpr, FilterOp, FilterRule, PageKind, Property,
    PropertyKind, RecordQuery, Store, ViewKind, new_id,
};
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn graph_block_round_trips_and_preserves_unrelated_config() {
    let mut block = Block::paragraph("page-1", "", 0);
    block.kind = BlockKind::Graph;
    block.config = json!({
        "moss_columns": {"group": "col-a", "column": 1, "weight": 1.5}
    });
    let mut graph = GraphBlock::default();
    graph.title = Some("Monthly Revenue".into());
    graph.source = Some(GraphSource::Database {
        database_id: "db-1".into(),
        view_id: Some("view-1".into()),
    });
    graph.chart.kind = ChartType::Line;
    graph.style.card = GraphCardStyle::Outline;
    graph.style.palette = GraphPalette::Emerald;
    graph.height = 360;
    graph.write(&mut block).unwrap();

    assert_eq!(block.config["moss_columns"]["group"], "col-a");
    let loaded = GraphBlock::read(&block).unwrap();
    assert_eq!(loaded, graph);
}

#[test]
fn graph_block_rejects_invalid_height_and_empty_source() {
    let mut graph = GraphBlock::default();
    graph.height = 50;
    assert!(graph.validate().is_err());

    graph.height = DEFAULT_HEIGHT;
    graph.source = Some(GraphSource::Database {
        database_id: String::new(),
        view_id: None,
    });
    assert!(graph.validate().is_err());

    graph.source = Some(GraphSource::SimpleTable {
        block_id: String::new(),
    });
    assert!(graph.validate().is_err());
}

#[test]
fn simple_table_projection_handles_currency_percent_and_aggregations() {
    let table = SimpleTable {
        version: 1,
        header_row: true,
        header_column: false,
        rows: vec![
            vec![
                "Month".into(),
                "Region".into(),
                "Revenue".into(),
                "Margin".into(),
            ],
            vec!["Jan".into(), "US".into(), "$1,200".into(), "25%".into()],
            vec!["Jan".into(), "EU".into(), "$800".into(), "35%".into()],
            vec!["Feb".into(), "US".into(), "$1,500".into(), "40%".into()],
        ],
    };

    let cols = simple_table_columns(&table);
    assert_eq!(cols.len(), 4);
    assert_eq!(cols[0].name, "Month");
    assert!(!cols[0].numeric);
    assert!(cols[2].numeric);
    assert!(cols[3].numeric);

    let default_cfg = default_chart_for_simple_table(&table);
    assert_eq!(default_cfg.category_property_id.as_deref(), Some("col:0"));
    assert_eq!(default_cfg.value_property_id.as_deref(), Some("col:2"));
    assert_eq!(default_cfg.aggregation, Aggregate::Sum);

    let proj = simple_table_projection(&table, &default_cfg).unwrap();
    assert_eq!(proj.total, 3);
    assert_eq!(proj.points.len(), 2);
    assert_eq!(proj.points[0].category, "Jan");
    assert_eq!(proj.points[0].value, Some(2000.0));
    assert_eq!(proj.points[1].category, "Feb");
    assert_eq!(proj.points[1].value, Some(1500.0));
    assert_eq!(
        proj.value_format.as_ref().map(|f| f.format),
        Some(NumberFormat::Currency)
    );

    let pct_cfg = ChartConfig {
        kind: ChartType::Number,
        value_property_id: Some("col:3".into()),
        aggregation: Aggregate::Average,
        ..Default::default()
    };
    let pct_proj = simple_table_projection(&table, &pct_cfg).unwrap();
    assert_eq!(pct_proj.points.len(), 1);
    assert!((pct_proj.points[0].value.unwrap() - (1.0 / 3.0)).abs() < 1e-6);
    assert_eq!(
        pct_proj.value_format.as_ref().map(|f| f.format),
        Some(NumberFormat::Percent)
    );
}

#[test]
fn graph_database_projection_supports_all_records_and_filtered_view() {
    let mut store = Store::in_memory().unwrap();
    let ws = store.create_workspace("Main", "").unwrap();
    let other_ws = store.create_workspace("Other", "").unwrap();
    let status_id = new_id();
    let amount_id = new_id();
    let all_view_id = new_id();
    let filtered_view_id = new_id();

    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Sales".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: status_id.clone(),
                name: "Status".into(),
                kind: PropertyKind::Select,
                config: json!({"options": [{"name": "Won"}, {"name": "Open"}]}),
            },
            Property {
                id: amount_id.clone(),
                name: "Amount".into(),
                kind: PropertyKind::Number,
                config: json!({"number_format": "currency"}),
            },
        ],
        views: vec![
            DatabaseView {
                id: all_view_id.clone(),
                name: "All".into(),
                kind: ViewKind::Table,
                query: RecordQuery::default(),
                config: json!({}),
            },
            DatabaseView {
                id: filtered_view_id.clone(),
                name: "Won only".into(),
                kind: ViewKind::Table,
                query: RecordQuery {
                    filter: Some(FilterExpr::Rule(FilterRule {
                        property_id: status_id.clone(),
                        op: FilterOp::Eq,
                        value: json!("Won"),
                    })),
                    ..Default::default()
                },
                config: json!({}),
            },
        ],
    };
    let page = store
        .create_database_page(&ws.id, None, "Sales", "", db_def)
        .unwrap();
    let db = store.get_database_by_page(&page.id).unwrap().unwrap();
    store
        .create_record(
            &db.id,
            "Deal A",
            &BTreeMap::from([
                (status_id.clone(), json!("Won")),
                (amount_id.clone(), json!(500)),
            ]),
        )
        .unwrap();
    store
        .create_record(
            &db.id,
            "Deal B",
            &BTreeMap::from([
                (status_id.clone(), json!("Open")),
                (amount_id.clone(), json!(300)),
            ]),
        )
        .unwrap();

    let cfg = ChartConfig {
        kind: ChartType::VerticalBar,
        category_property_id: Some(status_id.clone()),
        value_property_id: Some(amount_id.clone()),
        aggregation: Aggregate::Sum,
        ..Default::default()
    };

    let all = store
        .graph_database_projection(&ws.id, &db.id, None, &cfg)
        .unwrap();
    assert_eq!(all.projection.total, 2);
    assert_eq!(all.projection.points.len(), 2);
    assert!(all.view_name.is_none());

    let filtered = store
        .graph_database_projection(&ws.id, &db.id, Some(&filtered_view_id), &cfg)
        .unwrap();
    assert_eq!(filtered.projection.total, 1);
    assert_eq!(filtered.projection.points.len(), 1);
    assert_eq!(filtered.projection.points[0].value, Some(500.0));
    assert_eq!(filtered.view_name.as_deref(), Some("Won only"));

    assert!(
        store
            .graph_database_projection(&other_ws.id, &db.id, None, &cfg)
            .is_err()
    );
}

#[test]
fn graph_block_remaps_ids_in_archive_and_counts_as_record_content() {
    let mut store = Store::in_memory().unwrap();
    let ws = store.create_workspace("Export", "").unwrap();
    let status_id = new_id();
    let view_id = new_id();
    let db_def = Database {
        id: new_id(),
        page_id: String::new(),
        name: "Tasks".into(),
        properties: vec![
            Property {
                id: new_id(),
                name: "Name".into(),
                kind: PropertyKind::Title,
                config: json!({}),
            },
            Property {
                id: status_id.clone(),
                name: "Status".into(),
                kind: PropertyKind::Select,
                config: json!({}),
            },
        ],
        views: vec![DatabaseView {
            id: view_id.clone(),
            name: "Table".into(),
            kind: ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({}),
        }],
    };
    let db_page = store
        .create_database_page(&ws.id, None, "Tasks", "", db_def)
        .unwrap();
    let db = store.get_database_by_page(&db_page.id).unwrap().unwrap();
    let doc = store
        .create_page(&ws.id, None, "Report", "", PageKind::Document)
        .unwrap();
    let mut block = Block::paragraph(&doc.id, "", 0);
    block.kind = BlockKind::Graph;
    GraphBlock {
        source: Some(GraphSource::Database {
            database_id: db.id.clone(),
            view_id: Some(view_id.clone()),
        }),
        chart: ChartConfig {
            kind: ChartType::Donut,
            category_property_id: Some(status_id.clone()),
            ..Default::default()
        },
        ..Default::default()
    }
    .write(&mut block)
    .unwrap();
    assert!(crate::blocks_have_content(std::slice::from_ref(&block)));
    store.save_blocks(&doc.id, &[block]).unwrap();

    let archive = store.export_workspace(&ws.id).unwrap();
    let imported_ws = store.import_workspace(&archive).unwrap();
    let pages = store.list_pages(&imported_ws.id).unwrap();
    let imported_doc = pages.iter().find(|p| p.title == "Report").unwrap();
    let imported_db_page = pages.iter().find(|p| p.title == "Tasks").unwrap();
    let imported_db = store
        .get_database_by_page(&imported_db_page.id)
        .unwrap()
        .unwrap();
    let imported_blocks = store.get_blocks(&imported_doc.id).unwrap();
    let imported_graph = GraphBlock::read(&imported_blocks[0]).unwrap();
    assert_eq!(
        imported_graph.source,
        Some(GraphSource::Database {
            database_id: imported_db.id.clone(),
            view_id: Some(imported_db.views[0].id.clone()),
        })
    );
    assert_eq!(
        imported_graph.chart.category_property_id.as_deref(),
        Some(imported_db.properties[1].id.as_str())
    );
}

#[test]
fn simple_table_cumulative_line_accumulates_running_sum() {
    let table = SimpleTable {
        version: 1,
        header_row: true,
        header_column: false,
        rows: vec![
            vec!["Month".into(), "Delta".into()],
            vec!["2026-01".into(), "$1,000".into()],
            vec!["2026-02".into(), "-$250".into()],
            vec!["2026-03".into(), "$400".into()],
        ],
    };
    let cfg = ChartConfig {
        kind: ChartType::Line,
        category_property_id: Some("col:0".into()),
        value_property_id: Some("col:1".into()),
        aggregation: Aggregate::Sum,
        cumulative: true,
        ..Default::default()
    };
    let proj = simple_table_projection(&table, &cfg).unwrap();
    let values: Vec<Option<f64>> = proj.points.iter().map(|p| p.value).collect();
    assert_eq!(values, vec![Some(1000.), Some(750.), Some(1150.)]);
}
