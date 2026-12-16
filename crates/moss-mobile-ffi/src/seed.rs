use crate::prefs::{DatabaseTemplate, LocalAutomation, MobilePrefs, TemplateBlock};
use moss_core::comments::CommentAnchor;
use moss_core::{
    Block, BlockKind, Database, DatabaseView, PageCover, PageKind, Property, PropertyKind, Record,
    RecordQuery, Store, ViewKind, new_id, now,
};
use serde_json::json;
use std::collections::BTreeMap;

/// Seeds a rich, showcase-ready personal workspace on first launch if the store is empty.
pub fn seed_mobile_showcase(store: &mut Store, prefs: &mut MobilePrefs) -> Result<(), String> {
    let existing = store.list_workspaces().map_err(|e| e.to_string())?;
    if !existing.is_empty() {
        if prefs.active_workspace_id.is_none() {
            prefs.active_workspace_id = existing.first().map(|w| w.id.clone());
        }
        return Ok(());
    }

    // 1. Primary Personal workspace
    let personal = store
        .create_workspace("Personal", "M")
        .map_err(|e| e.to_string())?;
    prefs.active_workspace_id = Some(personal.id.clone());

    // Command Centre (root page, favorited, has nested children)
    let mut command_centre = store
        .create_page(
            &personal.id,
            None,
            "Command Centre",
            "🕹️",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;
    command_centre.cover = Some(PageCover::Gradient {
        start: "#1F2937".into(),
        end: "#0F172A".into(),
    });
    store
        .update_page(&command_centre)
        .map_err(|e| e.to_string())?;

    // Wishlist Database (child of Command Centre — matches video breadcrumb "Wishlist / Command Centre")
    let wishlist_page = store
        .create_page(
            &personal.id,
            Some(&command_centre.id),
            "Wishlist",
            "🎁",
            PageKind::Database,
        )
        .map_err(|e| e.to_string())?;

    let wishlist_db_id = seed_wishlist_database(store, prefs, &wishlist_page.id)?;

    // Travel Meals Database (child of Command Centre)
    let meals_page = store
        .create_page(
            &personal.id,
            Some(&command_centre.id),
            "Travel Meals",
            "🥗",
            PageKind::Database,
        )
        .map_err(|e| e.to_string())?;
    seed_meals_database(store, &meals_page.id)?;

    // Projects Database (child of Command Centre)
    let projects_page = store
        .create_page(
            &personal.id,
            Some(&command_centre.id),
            "Projects",
            "📁",
            PageKind::Database,
        )
        .map_err(|e| e.to_string())?;
    seed_projects_database(store, &projects_page.id)?;

    // Populate Command Centre blocks linking its children
    store
        .save_blocks(
            &command_centre.id,
            &[
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Callout,
                    text: "Everything in one local-first workspace — fast opens, zero cloud wait, full database views.".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 0,
                    config: json!({"icon": "⚡"}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Quick Links".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 1,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Wishlist".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 2,
                    config: json!({"child_page_id": wishlist_page.id}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Projects".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 3,
                    config: json!({"child_page_id": projects_page.id}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Travel Meals".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 4,
                    config: json!({"child_page_id": meals_page.id}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Today's Focus".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 5,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Todo,
                    text: "Review mobile UIKit Liquid Glass transitions at 120Hz".into(),
                    checked: true,
                    depth: 0,
                    sort_order: 6,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Todo,
                    text: "Verify all 10 database views against moss-core".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 7,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: command_centre.id.clone(),
                    kind: BlockKind::Todo,
                    text: "Export lossless .moss workspace snapshot".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 8,
                    config: json!({}),
                },
            ],
        )
        .map_err(|e| e.to_string())?;

    // Fieldform page (rich cover + callouts + goals + comment)
    let mut fieldform = store
        .create_page(&personal.id, None, "Fieldform", "✳️", PageKind::Document)
        .map_err(|e| e.to_string())?;
    fieldform.cover = Some(PageCover::Gradient {
        start: "#E5E7EB".into(),
        end: "#CBD5E1".into(),
    });
    store.update_page(&fieldform).map_err(|e| e.to_string())?;

    let ff_goal_block_id = new_id();
    store
        .save_blocks(
            &fieldform.id,
            &[
                Block {
                    id: new_id(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Callout,
                    text: "Vision: Become an industry leader in automotive storage products. Become a highly-desired and recognised brand in the outdoor adventure space.".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 0,
                    config: json!({"icon": "★"}),
                },
                Block {
                    id: new_id(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Callout,
                    text: "Mission: Empower adventurers with reliable and robust storage products that drive explorers to explore further.".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 1,
                    config: json!({"icon": "⚑"}),
                },
                Block {
                    id: new_id(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Current Goals".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 2,
                    config: json!({}),
                },
                Block {
                    id: ff_goal_block_id.clone(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Heading3,
                    text: "Define the Brand".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 3,
                    config: json!({}),
                },
                Block::paragraph(
                    &fieldform.id,
                    "Focus on defining the personality and persona of Fieldform across hardware, packaging, and digital touchpoints.",
                    4,
                ),
                Block {
                    id: new_id(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Heading3,
                    text: "Push Product to Market".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 5,
                    config: json!({}),
                },
                Block::paragraph(
                    &fieldform.id,
                    "Aim product development, marketing, and sales efforts to expand out client base across Australia and Japan.",
                    6,
                ),
                Block {
                    id: new_id(),
                    page_id: fieldform.id.clone(),
                    kind: BlockKind::Heading3,
                    text: "Boost number of supported models".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 7,
                    config: json!({}),
                },
                Block::paragraph(
                    &fieldform.id,
                    "Increase the overall number of supported vehicles 200% in the next quarter through vehicle surveys and targeted CAD templates.",
                    8,
                ),
            ],
        )
        .map_err(|e| e.to_string())?;

    let _ = store.create_comment(
        &personal.id,
        &fieldform.id,
        CommentAnchor::Block {
            block_id: ff_goal_block_id,
        },
        "Oscar",
        "Lock brand typography and hardware finish before Q2 prototype run.",
    );

    // HYPRA page with nested portfolio subpages
    let hypra = store
        .create_page(&personal.id, None, "HYPRA", "⚡", PageKind::Document)
        .map_err(|e| e.to_string())?;
    let personal_brand = store
        .create_page(
            &personal.id,
            Some(&hypra.id),
            "Personal Brand",
            "🧑",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;
    let assembly = store
        .create_page(
            &personal.id,
            Some(&hypra.id),
            "Assembly",
            "🌱",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;
    let concorde = store
        .create_page(
            &personal.id,
            Some(&hypra.id),
            "Concorde",
            "✈️",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;
    let supagym = store
        .create_page(
            &personal.id,
            Some(&hypra.id),
            "Supagym",
            "🏋️",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;

    store
        .save_blocks(
            &hypra.id,
            &[
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Company Overview".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 0,
                    config: json!({}),
                },
                Block::paragraph(
                    &hypra.id,
                    "Hypra is the holding company for independent software and hardware ventures.",
                    1,
                ),
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Operating System".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 2,
                    config: json!({}),
                },
                Block::paragraph(
                    &hypra.id,
                    "Cadences, decision rights, templates, and shared engineering standards.",
                    3,
                ),
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Shared Services".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 4,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::BulletedList,
                    text: "Engineering Standards".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 5,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::BulletedList,
                    text: "Design System".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 6,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::BulletedList,
                    text: "Growth Playbooks".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 7,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::BulletedList,
                    text: "Ops and Admin".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 8,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Portfolio".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 9,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Personal Brand".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 10,
                    config: json!({"child_page_id": personal_brand.id}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Assembly".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 11,
                    config: json!({"child_page_id": assembly.id}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Concorde".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 12,
                    config: json!({"child_page_id": concorde.id}),
                },
                Block {
                    id: new_id(),
                    page_id: hypra.id.clone(),
                    kind: BlockKind::ChildPage,
                    text: "Supagym".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 13,
                    config: json!({"child_page_id": supagym.id}),
                },
            ],
        )
        .map_err(|e| e.to_string())?;

    // Engineering Notes page showcasing rich block types (Code, Quote, Toggle, SimpleTable, Divider, Equation)
    let eng_notes = store
        .create_page(
            &personal.id,
            None,
            "Engineering Notes",
            "📐",
            PageKind::Document,
        )
        .map_err(|e| e.to_string())?;
    store
        .save_blocks(
            &eng_notes.id,
            &[
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Heading2,
                    text: "Performance Targets".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 0,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Quote,
                    text: "Ordinary page opens must stay below 8.8 ms including disk reads, and every scroll gesture stays locked at 120Hz.".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 1,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Code,
                    text: "let effect = UIGlassEffect(style: .regular)\neffect.isInteractive = true\nlet glassView = UIVisualEffectView(effect: effect)".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 2,
                    config: json!({"language": "swift"}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::SimpleTable,
                    text: "".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 3,
                    config: json!({
                        "header_row": true,
                        "rows": [
                            ["Metric", "Budget", "Status"],
                            ["Page open", "< 8.8 ms", "Tracked"],
                            ["1M DB first viewport", "< 20 ms", "Bounded"],
                            ["Frame cadence", "120 Hz", "UIKit"]
                        ]
                    }),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Toggle,
                    text: "Toggle: Architecture Notes (tap chevron to expand)".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 4,
                    config: json!({"expanded": true, "body": "moss-core handles SQLite WAL, FTS5 search, formulas, rollups, relations, and bounded windows natively via C-FFI."}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Divider,
                    text: "".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 5,
                    config: json!({}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Bookmark,
                    text: "Moss Local Workspace Architecture".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 6,
                    config: json!({"url": "https://moss.local/docs/architecture", "description": "Local-first SQLite engine + UIKit 120Hz client"}),
                },
                Block {
                    id: new_id(),
                    page_id: eng_notes.id.clone(),
                    kind: BlockKind::Equation,
                    text: "T_{open} = T_{sqlite} + T_{ffi} + T_{layout} < 8.8\\text{ ms}".into(),
                    checked: false,
                    depth: 0,
                    sort_order: 7,
                    config: json!({}),
                },
            ],
        )
        .map_err(|e| e.to_string())?;

    // Set Favorites & Recents to mirror the recording
    prefs.toggle_favorite(&personal.id, &command_centre.id);
    for pid in [
        &meals_page.id,
        &eng_notes.id,
        &fieldform.id,
        &hypra.id,
        &command_centre.id,
        &wishlist_page.id,
    ] {
        prefs.record_visit(&personal.id, pid);
    }

    // Add a starter Database Template and Local Automation for Wishlist
    prefs.templates.push(DatabaseTemplate {
        id: new_id(),
        database_id: wishlist_db_id.clone(),
        name: "Gear Research Item".into(),
        icon: "🧭".into(),
        values: BTreeMap::new(),
        body_blocks: vec![
            TemplateBlock {
                kind: "heading2".into(),
                text: "Why I Want It".into(),
            },
            TemplateBlock {
                kind: "paragraph".into(),
                text: "".into(),
            },
            TemplateBlock {
                kind: "heading2".into(),
                text: "Alternatives Considered".into(),
            },
            TemplateBlock {
                kind: "bulleted_list".into(),
                text: "".into(),
            },
        ],
    });
    prefs.automations.push(LocalAutomation {
        id: new_id(),
        database_id: wishlist_db_id,
        name: "Auto-stamp Date Added on new item".into(),
        trigger: "When page is added".into(),
        action: "Set Date Added to Today".into(),
        enabled: true,
    });

    // 2. Secondary Workspace so Switch Workspace works immediately
    let work = store
        .create_workspace("Projects & Tasks", "📋")
        .map_err(|e| e.to_string())?;
    let work_home = store
        .create_page(&work.id, None, "Sprint Overview", "🚀", PageKind::Document)
        .map_err(|e| e.to_string())?;
    store
        .save_blocks(
            &work_home.id,
            &[Block::paragraph(
                &work_home.id,
                "Second local workspace for testing multi-workspace switching and independent navigation.",
                0,
            )],
        )
        .map_err(|e| e.to_string())?;
    prefs.record_visit(&work.id, &work_home.id);

    Ok(())
}

fn seed_wishlist_database(
    store: &mut Store,
    _prefs: &mut MobilePrefs,
    page_id: &str,
) -> Result<String, String> {
    let db_id = new_id();
    let p_title = Property {
        id: new_id(),
        name: "Item Name".into(),
        kind: PropertyKind::Title,
        config: json!({}),
    };
    let p_photo = Property {
        id: new_id(),
        name: "Photo".into(),
        kind: PropertyKind::Files,
        config: json!({}),
    };
    let p_date = Property {
        id: new_id(),
        name: "Date Added".into(),
        kind: PropertyKind::Date,
        config: json!({}),
    };
    let p_price = Property {
        id: new_id(),
        name: "Price".into(),
        kind: PropertyKind::Number,
        config: json!({"number_format": "currency", "currency_symbol": "A$", "decimals": 2}),
    };
    let p_category = Property {
        id: new_id(),
        name: "Category".into(),
        kind: PropertyKind::Select,
        config: json!({
            "options": [
                {"name": "Watches", "color": "blue"},
                {"name": "Home", "color": "purple"},
                {"name": "Gear", "color": "green"},
                {"name": "Books", "color": "orange"},
                {"name": "Travel", "color": "pink"}
            ]
        }),
    };
    let p_status = Property {
        id: new_id(),
        name: "Status".into(),
        kind: PropertyKind::Status,
        config: json!({
            "options": [
                {"name": "Considering", "color": "gray"},
                {"name": "Shortlist", "color": "blue"},
                {"name": "Purchased", "color": "green"},
                {"name": "Archived", "color": "brown"}
            ]
        }),
    };
    let p_url = Property {
        id: new_id(),
        name: "URL".into(),
        kind: PropertyKind::Url,
        config: json!({}),
    };
    let p_notes = Property {
        id: new_id(),
        name: "Notes".into(),
        kind: PropertyKind::Text,
        config: json!({}),
    };
    let p_place = Property {
        id: new_id(),
        name: "Store Location".into(),
        kind: PropertyKind::Place,
        config: json!({}),
    };
    let p_owner = Property {
        id: new_id(),
        name: "Owner".into(),
        kind: PropertyKind::Person,
        config: json!({}),
    };
    let p_tags = Property {
        id: new_id(),
        name: "Multi-select".into(),
        kind: PropertyKind::MultiSelect,
        config: json!({
            "options": [
                {"name": "Essential", "color": "green"},
                {"name": "Gift", "color": "pink"},
                {"name": "Upgrade", "color": "blue"},
                {"name": "Outdoor", "color": "orange"}
            ]
        }),
    };
    let p_archive_btn = Property {
        id: new_id(),
        name: "Archive".into(),
        kind: PropertyKind::Button,
        config: json!({
            "label": "Archive",
            "action": {
                "kind": "set_property",
                "property_id": p_status.id,
                "value": "Archived"
            }
        }),
    };
    let p_check = Property {
        id: new_id(),
        name: "Researched".into(),
        kind: PropertyKind::Checkbox,
        config: json!({}),
    };
    let p_end_date = Property {
        id: new_id(),
        name: "Target Date".into(),
        kind: PropertyKind::Date,
        config: json!({}),
    };

    let shown_gallery = vec![
        p_date.id.clone(),
        p_price.id.clone(),
        p_category.id.clone(),
        p_archive_btn.id.clone(),
    ];

    let views = vec![
        DatabaseView {
            id: new_id(),
            name: "Wishlist".into(),
            kind: ViewKind::Gallery,
            query: RecordQuery::default(),
            config: json!({
                "visible_properties": shown_gallery,
                "card_preview": p_photo.id,
                "card_layout": "list",
                "fit_media": true,
                "show_page_icon": false,
                "wrap_all_content": false,
                "open_pages_in": "center_peek",
                "load_limit": 50
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Details".into(),
            kind: ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({
                "visible_properties": [p_category.id, p_price.id, p_status.id, p_date.id, p_notes.id]
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Board".into(),
            kind: ViewKind::Board,
            query: RecordQuery {
                group_by: Some(p_status.id.clone()),
                ..RecordQuery::default()
            },
            config: json!({
                "visible_properties": [p_price.id, p_category.id, p_date.id]
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Reading List".into(),
            kind: ViewKind::List,
            query: RecordQuery::default(),
            config: json!({
                "visible_properties": [p_category.id, p_price.id, p_date.id]
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Calendar".into(),
            kind: ViewKind::Calendar,
            query: RecordQuery::default(),
            config: json!({
                "date_property_id": p_date.id
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Timeline".into(),
            kind: ViewKind::Timeline,
            query: RecordQuery::default(),
            config: json!({
                "start_date_property_id": p_date.id,
                "end_date_property_id": p_end_date.id
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Spend Chart".into(),
            kind: ViewKind::Chart,
            query: RecordQuery::default(),
            config: json!({
                "chart_type": "vertical_bar",
                "x_property_id": p_category.id,
                "y_property_id": p_price.id,
                "aggregation": "sum"
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Feed".into(),
            kind: ViewKind::Feed,
            query: RecordQuery::default(),
            config: json!({
                "visible_properties": [p_category.id, p_price.id, p_notes.id]
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Locations".into(),
            kind: ViewKind::Map,
            query: RecordQuery::default(),
            config: json!({
                "place_property_id": p_place.id
            }),
        },
        DatabaseView {
            id: new_id(),
            name: "Overview".into(),
            kind: ViewKind::Dashboard,
            query: RecordQuery::default(),
            config: json!({
                "metric_property_id": p_price.id,
                "group_property_id": p_category.id
            }),
        },
    ];

    let db = Database {
        id: db_id.clone(),
        page_id: page_id.to_owned(),
        name: "Wishlist".into(),
        properties: vec![
            p_title,
            p_photo.clone(),
            p_date.clone(),
            p_price.clone(),
            p_category.clone(),
            p_status.clone(),
            p_url.clone(),
            p_notes.clone(),
            p_place.clone(),
            p_owner.clone(),
            p_tags.clone(),
            p_archive_btn.clone(),
            p_check.clone(),
            p_end_date.clone(),
        ],
        views,
    };
    store.save_database(&db).map_err(|e| e.to_string())?;

    struct SeedItem<'a> {
        title: &'a str,
        date: &'a str,
        target: &'a str,
        price: Option<f64>,
        category: &'a str,
        status: &'a str,
        notes: &'a str,
        url: &'a str,
        place: Option<(&'a str, f64, f64)>,
        tags: &'a [&'a str],
        researched: bool,
    }

    let items = [
        SeedItem {
            title: "Cartier SANTOS DE CARTIER WATCH (medium, mechanical)",
            date: "2026-12-02",
            target: "2026-12-22",
            price: Some(6800.0),
            category: "Watches",
            status: "Shortlist",
            notes: "Medium steel case with SmartLink bracelet and QuickSwitch strap system.",
            url: "https://www.cartier.com",
            place: Some(("Cartier Sydney Flagship", -33.8688, 151.2093)),
            tags: &["Upgrade"],
            researched: true,
        },
        SeedItem {
            title: "Transparent Speaker - Black",
            date: "2026-12-04",
            target: "2026-12-18",
            price: Some(800.0),
            category: "Home",
            status: "Shortlist",
            notes: "Modular tempered glass + matte aluminum acoustic enclosure.",
            url: "https://transpa.rent",
            place: Some(("Design Hub Melbourne", -37.8136, 144.9631)),
            tags: &["Essential"],
            researched: true,
        },
        SeedItem {
            title: "Dual Battery / House Battery system",
            date: "2026-12-01",
            target: "2026-12-15",
            price: Some(2450.0),
            category: "Gear",
            status: "Considering",
            notes: "120Ah slimline LiFePO4 behind rear seat with DC-DC MPPT charger.",
            url: "https://fieldform.local/power",
            place: Some(("Brisbane 4x4 Outfitters", -27.4698, 153.0251)),
            tags: &["Outdoor", "Essential"],
            researched: true,
        },
        SeedItem {
            title: "Isuzu Rear Drawer System",
            date: "2026-12-03",
            target: "2026-12-20",
            price: Some(1890.0),
            category: "Gear",
            status: "Shortlist",
            notes: "Twin aluminium drawers with integrated fridge slide and tie-down rails.",
            url: "https://fieldform.local/drawers",
            place: Some(("Fieldform Workshop, Sydney", -33.9045, 151.1950)),
            tags: &["Outdoor"],
            researched: true,
        },
        SeedItem {
            title: "Ski Boots",
            date: "2026-12-05",
            target: "2026-12-28",
            price: Some(740.0),
            category: "Gear",
            status: "Considering",
            notes: "120 flex touring-compatible shell; heat-mold liner in Niseko.",
            url: "https://snow.local/boots",
            place: Some(("Niseko Boot Lab, Hokkaido", 42.8635, 140.7014)),
            tags: &["Outdoor", "Upgrade"],
            researched: false,
        },
        SeedItem {
            title: "Running Shoes",
            date: "2026-12-05",
            target: "2026-12-12",
            price: Some(260.0),
            category: "Gear",
            status: "Shortlist",
            notes: "Daily tempo trainer — low drop, responsive foam.",
            url: "https://run.local/shoes",
            place: Some(("Tokyo Shibuya Run Store", 35.6595, 139.7004)),
            tags: &["Essential"],
            researched: true,
        },
        SeedItem {
            title: "Wabi-Sabi — Nobuo Suzuki",
            date: "2026-12-06",
            target: "2026-12-14",
            price: Some(34.0),
            category: "Books",
            status: "Purchased",
            notes: "Aesthetic philosophy of craft, imperfection, and quiet material honesty.",
            url: "https://books.local/wabi-sabi",
            place: Some(("Daikanyama T-Site, Tokyo", 35.6491, 139.6996)),
            tags: &["Gift"],
            researched: true,
        },
        SeedItem {
            title: "Antifragile — Nassim Nicholas Taleb",
            date: "2026-12-07",
            target: "2026-12-19",
            price: Some(38.0),
            category: "Books",
            status: "Purchased",
            notes: "Systems that gain from disorder and optionality.",
            url: "https://books.local/antifragile",
            place: Some(("Kinokuniya Sydney", -33.8726, 151.2071)),
            tags: &["Essential"],
            researched: true,
        },
        SeedItem {
            title: "The Courage to Be Disliked — Ichiro Kishimi",
            date: "2026-12-08",
            target: "2026-12-21",
            price: Some(29.0),
            category: "Books",
            status: "Considering",
            notes: "Adlerian dialogue on agency and clarity.",
            url: "https://books.local/courage",
            place: None,
            tags: &[],
            researched: false,
        },
        SeedItem {
            title: "Snow Peak Titanium Brew Set",
            date: "2026-12-10",
            target: "2026-12-26",
            price: Some(195.0),
            category: "Travel",
            status: "Shortlist",
            notes: "Ultralight camp pour-over kit for overland trips.",
            url: "https://www.snowpeak.com",
            place: Some(("Snow Peak Kyoto", 35.0085, 135.7595)),
            tags: &["Outdoor", "Gift"],
            researched: true,
        },
    ];

    for item in items {
        let mut values = BTreeMap::new();
        values.insert(p_date.id.clone(), json!(item.date));
        values.insert(p_end_date.id.clone(), json!(item.target));
        if let Some(price) = item.price {
            values.insert(p_price.id.clone(), json!(price));
        }
        values.insert(p_category.id.clone(), json!(item.category));
        values.insert(p_status.id.clone(), json!(item.status));
        values.insert(p_url.id.clone(), json!(item.url));
        values.insert(p_notes.id.clone(), json!(item.notes));
        values.insert(p_owner.id.clone(), json!(["Oscar"]));
        values.insert(p_tags.id.clone(), json!(item.tags));
        values.insert(p_check.id.clone(), json!(item.researched));
        if let Some((label, lat, lng)) = item.place {
            values.insert(
                p_place.id.clone(),
                json!({
                    "name": label,
                    "address": label,
                    "lat": lat,
                    "lng": lng
                }),
            );
        }
        let rec = store
            .create_record(&db_id, item.title, &values)
            .map_err(|e| e.to_string())?;
        // Ensure first two records have rich body blocks
        if item.title.contains("Cartier") || item.title.contains("Running Shoes") {
            let rec_page = store
                .ensure_record_page(&rec.id)
                .map_err(|e| e.to_string())?;
            store
                .save_blocks(
                    &rec_page.id,
                    &[
                        Block::paragraph(&rec_page.id, item.notes, 0),
                        Block {
                            id: new_id(),
                            page_id: rec_page.id.clone(),
                            kind: BlockKind::Todo,
                            text: "Compare in-store sizing and warranty terms".into(),
                            checked: false,
                            depth: 0,
                            sort_order: 1,
                            config: json!({}),
                        },
                    ],
                )
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(db_id)
}

fn seed_projects_database(store: &mut Store, page_id: &str) -> Result<(), String> {
    let db_id = new_id();
    let p_title = Property {
        id: new_id(),
        name: "Project".into(),
        kind: PropertyKind::Title,
        config: json!({}),
    };
    let p_status = Property {
        id: new_id(),
        name: "Status".into(),
        kind: PropertyKind::Status,
        config: json!({"options": [
            {"name": "Backlog", "color": "gray"},
            {"name": "In Progress", "color": "blue"},
            {"name": "Review", "color": "orange"},
            {"name": "Shipped", "color": "green"}
        ]}),
    };
    let p_start = Property {
        id: new_id(),
        name: "Start".into(),
        kind: PropertyKind::Date,
        config: json!({}),
    };
    let p_end = Property {
        id: new_id(),
        name: "Due".into(),
        kind: PropertyKind::Date,
        config: json!({}),
    };
    let p_owner = Property {
        id: new_id(),
        name: "Owner".into(),
        kind: PropertyKind::Person,
        config: json!({}),
    };
    let views = vec![
        DatabaseView {
            id: new_id(),
            name: "Board".into(),
            kind: ViewKind::Board,
            query: RecordQuery {
                group_by: Some(p_status.id.clone()),
                ..RecordQuery::default()
            },
            config: json!({"visible_properties": [p_end.id, p_owner.id]}),
        },
        DatabaseView {
            id: new_id(),
            name: "Timeline".into(),
            kind: ViewKind::Timeline,
            query: RecordQuery::default(),
            config: json!({"start_date_property_id": p_start.id, "end_date_property_id": p_end.id}),
        },
        DatabaseView {
            id: new_id(),
            name: "Table".into(),
            kind: ViewKind::Table,
            query: RecordQuery::default(),
            config: json!({}),
        },
    ];
    let db = Database {
        id: db_id.clone(),
        page_id: page_id.to_owned(),
        name: "Projects".into(),
        properties: vec![
            p_title,
            p_status.clone(),
            p_start.clone(),
            p_end.clone(),
            p_owner.clone(),
        ],
        views,
    };
    store.save_database(&db).map_err(|e| e.to_string())?;

    let rows = [
        (
            "Moss iOS Liquid Glass Shell",
            "In Progress",
            "2026-12-01",
            "2026-12-10",
            "Oscar",
        ),
        (
            "TextKit 2 Block Editor",
            "In Progress",
            "2026-12-04",
            "2026-12-16",
            "Maya Patel",
        ),
        (
            "All 10 Database Views",
            "Review",
            "2026-12-06",
            "2026-12-18",
            "Alex Chen",
        ),
        (
            "Offline .moss Archive Transfer",
            "Backlog",
            "2026-12-12",
            "2026-12-22",
            "Oscar",
        ),
        (
            "Phosphor Icon Pipeline",
            "Shipped",
            "2026-11-26",
            "2026-12-03",
            "Alex Chen",
        ),
    ];
    for (title, status, start, end, owner) in rows {
        let mut values = BTreeMap::new();
        values.insert(p_status.id.clone(), json!(status));
        values.insert(p_start.id.clone(), json!(start));
        values.insert(p_end.id.clone(), json!(end));
        values.insert(p_owner.id.clone(), json!([owner]));
        let t = now();
        store
            .save_record(&Record {
                id: new_id(),
                database_id: db_id.clone(),
                page_id: None,
                title: title.into(),
                values,
                created_at: t.clone(),
                updated_at: t,
                deleted_at: None,
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn seed_meals_database(store: &mut Store, page_id: &str) -> Result<(), String> {
    let db_id = new_id();
    let p_title = Property {
        id: new_id(),
        name: "Meal".into(),
        kind: PropertyKind::Title,
        config: json!({}),
    };
    let p_type = Property {
        id: new_id(),
        name: "Type".into(),
        kind: PropertyKind::Select,
        config: json!({"options": [
            {"name": "Breakfast", "color": "yellow"},
            {"name": "Lunch", "color": "green"},
            {"name": "Dinner", "color": "orange"}
        ]}),
    };
    let p_kcal = Property {
        id: new_id(),
        name: "Calories".into(),
        kind: PropertyKind::Number,
        config: json!({}),
    };
    let db = Database {
        id: db_id.clone(),
        page_id: page_id.to_owned(),
        name: "Travel Meals".into(),
        properties: vec![p_title, p_type.clone(), p_kcal.clone()],
        views: vec![
            DatabaseView {
                id: new_id(),
                name: "Meals".into(),
                kind: ViewKind::List,
                query: RecordQuery::default(),
                config: json!({"visible_properties": [p_type.id, p_kcal.id]}),
            },
            DatabaseView {
                id: new_id(),
                name: "Table".into(),
                kind: ViewKind::Table,
                query: RecordQuery::default(),
                config: json!({}),
            },
        ],
    };
    store.save_database(&db).map_err(|e| e.to_string())?;

    for (title, kind, kcal) in [
        ("Overnight Oats & Berries", "Breakfast", 460),
        ("Salmon Poke Bowl", "Lunch", 640),
        ("Miso Grilled Chicken & Rice", "Dinner", 720),
        ("Campfire Shakshuka", "Breakfast", 510),
    ] {
        let mut values = BTreeMap::new();
        values.insert(p_type.id.clone(), json!(kind));
        values.insert(p_kcal.id.clone(), json!(kcal));
        let _ = store.create_record(&db_id, title, &values);
    }
    Ok(())
}
