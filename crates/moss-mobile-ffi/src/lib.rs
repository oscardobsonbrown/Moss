mod prefs;
mod seed;
mod sync;
mod views;

use crate::prefs::{
    CustomSection, DatabaseTemplate, LocalAutomation, LocalPerson, MobilePrefs, TemplateBlock,
};
use crate::views::{build_database_view_data, format_record_row};
use moss_core::comments::CommentAnchor;
use moss_core::{
    Block, BlockKind, Database, DatabaseView, Page, PageCover, PageFont, PageKind, PageSettings,
    Property, PropertyKind, RecordQuery, SearchHit, Store, ViewKind, new_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString};
use std::fs;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct MossHandle {
    data_dir: PathBuf,
    inner: Mutex<MossRuntime>,
}

struct MossRuntime {
    store: Store,
    prefs: MobilePrefs,
    sync: sync::MobileSync,
}

#[derive(Deserialize)]
struct Envelope {
    op: String,
    #[serde(default)]
    payload: Value,
}

#[derive(Serialize)]
struct SidebarNode {
    page: Page,
    has_children: bool,
    is_favorite: bool,
}

#[derive(Serialize)]
struct HomeSnapshot {
    workspaces: Vec<moss_core::Workspace>,
    active_workspace: moss_core::Workspace,
    recents: Vec<SidebarNode>,
    favorites: Vec<SidebarNode>,
    custom_sections: Vec<CustomSectionResolved>,
    private_pages: Vec<SidebarNode>,
    private_total_count: usize,
    private_limit: Option<usize>,
    recents_limit: Option<usize>,
    collapsed_sections: Vec<String>,
    hidden_sections: Vec<String>,
    prefs: MobilePrefs,
    elapsed_ms: f64,
}

#[derive(Serialize)]
struct CustomSectionResolved {
    id: String,
    name: String,
    pages: Vec<SidebarNode>,
}

#[derive(Serialize)]
struct OpenPagePayload {
    page: Page,
    breadcrumb: Vec<BreadcrumbItem>,
    blocks: Vec<Block>,
    child_pages: Vec<Page>,
    is_favorite: bool,
    is_locked: bool,
    word_count: usize,
    comment_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    database_view: Option<views::DatabaseViewData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record_context: Option<RecordContextPayload>,
    elapsed_ms: f64,
}

#[derive(Serialize)]
struct BreadcrumbItem {
    id: String,
    title: String,
    icon: String,
    kind: PageKind,
}

#[derive(Serialize)]
struct RecordContextPayload {
    database: Database,
    record: views::MobileRecordRow,
}

fn to_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":"nul byte in response"}"#).unwrap())
        .into_raw()
}

fn ok_json<T: Serialize>(data: T) -> String {
    serde_json::to_string(&json!({ "ok": true, "data": data }))
        .unwrap_or_else(|e| err_json(&e.to_string()))
}

fn err_json(msg: &str) -> String {
    serde_json::to_string(&json!({ "ok": false, "error": msg }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"serialization error"}"#.to_owned())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn moss_open(
    data_dir: *const c_char,
    out_error: *mut *mut c_char,
) -> *mut MossHandle {
    if data_dir.is_null() {
        if !out_error.is_null() {
            unsafe { *out_error = to_c_string("data_dir pointer is null".into()) };
        }
        return std::ptr::null_mut();
    }
    let dir_str = match unsafe { CStr::from_ptr(data_dir) }.to_str() {
        Ok(s) => s,
        Err(e) => {
            if !out_error.is_null() {
                unsafe { *out_error = to_c_string(format!("invalid utf-8 path: {e}")) };
            }
            return std::ptr::null_mut();
        }
    };
    let dir = PathBuf::from(dir_str);
    if let Err(e) = fs::create_dir_all(&dir) {
        if !out_error.is_null() {
            unsafe { *out_error = to_c_string(format!("create_dir_all failed: {e}")) };
        }
        return std::ptr::null_mut();
    }
    let db_path = dir.join("moss.sqlite");
    let mut store = match Store::open(&db_path) {
        Ok(s) => s,
        Err(e) => {
            if !out_error.is_null() {
                unsafe { *out_error = to_c_string(format!("Store::open failed: {e}")) };
            }
            return std::ptr::null_mut();
        }
    };
    let mut prefs = MobilePrefs::load(&dir);
    if let Err(e) = seed::seed_mobile_showcase(&mut store, &mut prefs) {
        if !out_error.is_null() {
            unsafe { *out_error = to_c_string(format!("seed failed: {e}")) };
        }
        return std::ptr::null_mut();
    }
    let _ = prefs.save(&dir);
    let mut mobile_sync = sync::MobileSync::default();
    mobile_sync.start_if_configured(&dir, &store);

    let handle = Box::new(MossHandle {
        data_dir: dir,
        inner: Mutex::new(MossRuntime {
            store,
            prefs,
            sync: mobile_sync,
        }),
    });
    Box::into_raw(handle)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn moss_close(handle: *mut MossHandle) {
    if !handle.is_null() {
        unsafe { drop(Box::from_raw(handle)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn moss_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe { drop(CString::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn moss_invoke(
    handle: *mut MossHandle,
    request_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() || request_json.is_null() {
        return to_c_string(err_json("null handle or request"));
    }
    let handle_ref = unsafe { &*handle };
    let req_str = match unsafe { CStr::from_ptr(request_json) }.to_str() {
        Ok(s) => s,
        Err(e) => return to_c_string(err_json(&format!("invalid utf-8 request: {e}"))),
    };
    let env: Envelope = match serde_json::from_str(req_str) {
        Ok(v) => v,
        Err(e) => return to_c_string(err_json(&format!("invalid json request: {e}"))),
    };
    let mut rt = match handle_ref.inner.lock() {
        Ok(guard) => guard,
        Err(_) => return to_c_string(err_json("store lock poisoned")),
    };
    let before_changes = rt.store.local_change_count();
    let result = dispatch(&mut rt, &handle_ref.data_dir, &env.op, &env.payload);
    if result.is_ok() && rt.sync.is_enabled() && rt.store.local_change_count() != before_changes {
        rt.sync.wake_worker();
    }
    match result {
        Ok(val) => to_c_string(ok_json(val)),
        Err(msg) => to_c_string(err_json(&msg)),
    }
}

fn req_str<'a>(p: &'a Value, key: &str) -> Result<&'a str, String> {
    p.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string field `{key}`"))
}

fn opt_str<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn dispatch(
    rt: &mut MossRuntime,
    data_dir: &PathBuf,
    op: &str,
    p: &Value,
) -> Result<Value, String> {
    match op {
        "get_home_snapshot" => {
            let started = std::time::Instant::now();
            let workspaces = rt.store.list_workspaces().map_err(|e| e.to_string())?;
            let ws_id = opt_str(p, "workspace_id")
                .map(ToOwned::to_owned)
                .or_else(|| rt.prefs.active_workspace_id.clone())
                .or_else(|| workspaces.first().map(|w| w.id.clone()))
                .ok_or_else(|| "No workspaces available.".to_string())?;
            let active_workspace = workspaces
                .iter()
                .find(|w| w.id == ws_id)
                .or_else(|| workspaces.first())
                .cloned()
                .ok_or_else(|| "Active workspace missing.".to_string())?;
            if rt.prefs.active_workspace_id.as_deref() != Some(active_workspace.id.as_str()) {
                rt.prefs.active_workspace_id = Some(active_workspace.id.clone());
                let _ = rt.prefs.save(data_dir);
            }

            let all_pages = rt
                .store
                .list_pages(&active_workspace.id)
                .map_err(|e| e.to_string())?;
            let non_record: Vec<&Page> = all_pages
                .iter()
                .filter(|pg| pg.deleted_at.is_none() && pg.kind != PageKind::Record)
                .collect();
            let by_id: BTreeMap<&str, &Page> =
                all_pages.iter().map(|pg| (pg.id.as_str(), pg)).collect();

            let mut parents_with_kids: BTreeSet<&str> = BTreeSet::new();
            for pg in &non_record {
                if let Some(pid) = pg.parent_id.as_deref() {
                    parents_with_kids.insert(pid);
                }
            }

            let make_node = |pg: &Page| SidebarNode {
                page: pg.clone(),
                has_children: parents_with_kids.contains(pg.id.as_str()),
                is_favorite: rt.prefs.is_favorite(&active_workspace.id, &pg.id),
            };

            let recents_limit = rt.prefs.section_limit(&active_workspace.id, "recents");
            let mut recents: Vec<SidebarNode> = rt
                .prefs
                .recents
                .get(&active_workspace.id)
                .into_iter()
                .flatten()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .filter(|pg| pg.deleted_at.is_none())
                .map(&make_node)
                .collect();
            if let Some(lim) = recents_limit {
                recents.truncate(lim);
            }

            let favorites: Vec<SidebarNode> = rt
                .prefs
                .favorites
                .get(&active_workspace.id)
                .into_iter()
                .flatten()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .filter(|pg| pg.deleted_at.is_none())
                .map(&make_node)
                .collect();

            let custom_sections: Vec<CustomSectionResolved> = rt
                .prefs
                .custom_sections
                .iter()
                .filter(|s| s.workspace_id == active_workspace.id)
                .map(|s| CustomSectionResolved {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    pages: s
                        .page_ids
                        .iter()
                        .filter_map(|id| by_id.get(id.as_str()).copied())
                        .filter(|pg| pg.deleted_at.is_none())
                        .map(&make_node)
                        .collect(),
                })
                .collect();

            let mut root_pages: Vec<SidebarNode> = non_record
                .iter()
                .copied()
                .filter(|pg| pg.parent_id.is_none())
                .map(&make_node)
                .collect();
            let private_total_count = root_pages.len();
            let private_limit = rt.prefs.section_limit(&active_workspace.id, "private");
            if let Some(lim) = private_limit {
                root_pages.truncate(lim);
            }

            let hidden_sections = rt.prefs.hidden_sections_for(&active_workspace.id);
            let snap = HomeSnapshot {
                workspaces,
                active_workspace,
                recents,
                favorites,
                custom_sections,
                private_pages: root_pages,
                private_total_count,
                private_limit,
                recents_limit,
                collapsed_sections: rt.prefs.collapsed_sections.iter().cloned().collect(),
                hidden_sections,
                prefs: rt.prefs.clone(),
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            };
            serde_json::to_value(snap).map_err(|e| e.to_string())
        }

        "get_page_children" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let parent_id = req_str(p, "parent_id")?;
            let all_pages = rt
                .store
                .list_pages(workspace_id)
                .map_err(|e| e.to_string())?;
            let non_record: Vec<&Page> = all_pages
                .iter()
                .filter(|pg| pg.deleted_at.is_none() && pg.kind != PageKind::Record)
                .collect();
            let mut parents_with_kids: BTreeSet<&str> = BTreeSet::new();
            for pg in &non_record {
                if let Some(pid) = pg.parent_id.as_deref() {
                    parents_with_kids.insert(pid);
                }
            }
            let children: Vec<SidebarNode> = non_record
                .iter()
                .copied()
                .filter(|pg| pg.parent_id.as_deref() == Some(parent_id))
                .map(|pg| SidebarNode {
                    page: pg.clone(),
                    has_children: parents_with_kids.contains(pg.id.as_str()),
                    is_favorite: rt.prefs.is_favorite(workspace_id, &pg.id),
                })
                .collect();
            serde_json::to_value(children).map_err(|e| e.to_string())
        }

        "open_page" => {
            let started = std::time::Instant::now();
            let page_id = req_str(p, "page_id")?;
            let view_id = opt_str(p, "view_id");
            let page = rt
                .store
                .get_page(page_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Page not found.".to_string())?;

            let record_visit = p
                .get("record_visit")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if record_visit {
                rt.prefs.record_visit(&page.workspace_id, &page.id);
                let _ = rt.prefs.save(data_dir);
            }

            // Build breadcrumb chain
            let mut breadcrumb = Vec::new();
            let mut cursor = page.parent_id.clone();
            let mut guard = 0;
            while let Some(pid) = cursor {
                guard += 1;
                if guard > 24 {
                    break;
                }
                if let Ok(Some(parent)) = rt.store.get_page(&pid) {
                    breadcrumb.push(BreadcrumbItem {
                        id: parent.id.clone(),
                        title: parent.title.clone(),
                        icon: parent.icon.clone(),
                        kind: parent.kind,
                    });
                    cursor = parent.parent_id;
                } else {
                    break;
                }
            }
            breadcrumb.reverse();

            let blocks = rt.store.get_blocks(&page.id).map_err(|e| e.to_string())?;
            let word_count: usize = blocks
                .iter()
                .map(|b| b.text.split_whitespace().count())
                .sum();
            let comments = rt
                .store
                .list_comments(&page.workspace_id, &page.id)
                .unwrap_or_default();
            let comment_count = comments.iter().filter(|c| !c.resolved).count();

            let child_pages: Vec<Page> = rt
                .store
                .list_pages(&page.workspace_id)
                .unwrap_or_default()
                .into_iter()
                .filter(|pg| {
                    pg.deleted_at.is_none()
                        && pg.kind != PageKind::Record
                        && pg.parent_id.as_deref() == Some(page.id.as_str())
                })
                .collect();

            let database_view = if page.kind == PageKind::Database {
                if let Ok(Some(db)) = rt.store.get_database_by_page(&page.id) {
                    Some(build_database_view_data(
                        &rt.store, &db.id, view_id, "", 0, 200,
                    )?)
                } else {
                    None
                }
            } else {
                None
            };

            let record_context = if page.kind == PageKind::Record {
                if let Ok(Some(rec)) = rt.store.get_record_by_page(&page.id) {
                    if let Ok(Some(db)) = rt.store.get_database(&rec.database_id) {
                        let rels = BTreeMap::new();
                        let row = format_record_row(&rt.store, &db, &rec, &rels);
                        Some(RecordContextPayload {
                            database: db,
                            record: row,
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            let payload = OpenPagePayload {
                is_favorite: rt.prefs.is_favorite(&page.workspace_id, &page.id),
                is_locked: rt.prefs.locked_pages.contains(&page.id),
                page,
                breadcrumb,
                blocks,
                child_pages,
                word_count,
                comment_count,
                database_view,
                record_context,
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            };
            serde_json::to_value(payload).map_err(|e| e.to_string())
        }

        "create_page" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let parent_id = opt_str(p, "parent_id");
            let title = p.get("title").and_then(Value::as_str).unwrap_or("");
            let icon = p.get("icon").and_then(Value::as_str).unwrap_or("");
            let kind_str = p.get("kind").and_then(Value::as_str).unwrap_or("document");
            let kind = match kind_str {
                "database" => PageKind::Database,
                _ => PageKind::Document,
            };

            let page = if kind == PageKind::Database {
                let db_title = if title.is_empty() {
                    "Untitled Database"
                } else {
                    title
                };
                let db_icon = if icon.is_empty() { "📊" } else { icon };
                let title_prop = Property {
                    id: new_id(),
                    name: "Name".into(),
                    kind: PropertyKind::Title,
                    config: json!({}),
                };
                let status_prop = Property {
                    id: new_id(),
                    name: "Status".into(),
                    kind: PropertyKind::Status,
                    config: json!({"options": [
                        {"name": "Not started", "color": "gray"},
                        {"name": "In progress", "color": "blue"},
                        {"name": "Done", "color": "green"}
                    ]}),
                };
                let date_prop = Property {
                    id: new_id(),
                    name: "Date".into(),
                    kind: PropertyKind::Date,
                    config: json!({}),
                };
                let def = Database {
                    id: new_id(),
                    page_id: String::new(),
                    name: db_title.to_owned(),
                    properties: vec![title_prop, status_prop, date_prop],
                    views: vec![DatabaseView {
                        id: new_id(),
                        name: "Table".into(),
                        kind: ViewKind::Table,
                        query: RecordQuery::default(),
                        config: json!({}),
                    }],
                };
                rt.store
                    .create_database_page(workspace_id, parent_id, db_title, db_icon, def)
                    .map_err(|e| e.to_string())?
            } else {
                let pg = rt
                    .store
                    .create_page(workspace_id, parent_id, title, icon, PageKind::Document)
                    .map_err(|e| e.to_string())?;
                let _ = rt
                    .store
                    .save_blocks(&pg.id, &[Block::paragraph(&pg.id, "", 0)]);
                pg
            };
            rt.prefs.record_visit(workspace_id, &page.id);
            let _ = rt.prefs.save(data_dir);
            serde_json::to_value(page).map_err(|e| e.to_string())
        }

        "update_page" => {
            let page_id = req_str(p, "page_id")?;
            let mut page = rt
                .store
                .get_page(page_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Page not found.".to_string())?;

            if let Some(title) = p.get("title").and_then(Value::as_str) {
                page.title = title.to_owned();
            }
            if let Some(icon) = p.get("icon").and_then(Value::as_str) {
                page.icon = icon.to_owned();
            }
            if let Some(cover_val) = p.get("cover") {
                if cover_val.is_null() {
                    page.cover = None;
                } else {
                    page.cover = Some(
                        serde_json::from_value::<PageCover>(cover_val.clone())
                            .map_err(|e| format!("invalid cover: {e}"))?,
                    );
                }
            }
            if let Some(font) = p.get("font").and_then(Value::as_str) {
                page.settings.font = match font {
                    "serif" => PageFont::Serif,
                    "mono" => PageFont::Mono,
                    _ => PageFont::Default,
                };
            }
            if let Some(small) = p.get("small_text").and_then(Value::as_bool) {
                page.settings.small_text = small;
            }
            if let Some(full) = p.get("full_width").and_then(Value::as_bool) {
                page.settings.full_width = full;
            }
            if let Some(settings_val) = p.get("settings") {
                if let Ok(settings) = serde_json::from_value::<PageSettings>(settings_val.clone()) {
                    page.settings = settings;
                }
            }
            if let Some(parent_val) = p.get("parent_id") {
                page.parent_id = parent_val.as_str().map(ToOwned::to_owned);
            }
            rt.store.update_page(&page).map_err(|e| e.to_string())?;
            if page.kind == PageKind::Record {
                if let Ok(Some(rec)) = rt.store.get_record_by_page(&page.id) {
                    if rec.title != page.title {
                        let _ = rt.store.rename_record(&rec.id, &page.title);
                    }
                }
            }
            serde_json::to_value(page).map_err(|e| e.to_string())
        }

        "duplicate_page" => {
            let page_id = req_str(p, "page_id")?;
            let orig = rt
                .store
                .get_page(page_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Page not found.".to_string())?;
            let title = if orig.title.is_empty() {
                "Untitled copy".into()
            } else {
                format!("{} (Copy)", orig.title)
            };
            let mut copy = rt
                .store
                .create_page(
                    &orig.workspace_id,
                    orig.parent_id.as_deref(),
                    &title,
                    &orig.icon,
                    PageKind::Document,
                )
                .map_err(|e| e.to_string())?;
            copy.cover = orig.cover.clone();
            copy.settings = orig.settings;
            rt.store.update_page(&copy).map_err(|e| e.to_string())?;
            let orig_blocks = rt.store.get_blocks(&orig.id).unwrap_or_default();
            let cloned: Vec<Block> = orig_blocks
                .into_iter()
                .enumerate()
                .map(|(i, mut b)| {
                    b.id = new_id();
                    b.page_id = copy.id.clone();
                    b.sort_order = i as i64;
                    b
                })
                .collect();
            rt.store
                .save_blocks(&copy.id, &cloned)
                .map_err(|e| e.to_string())?;
            rt.prefs.record_visit(&copy.workspace_id, &copy.id);
            let _ = rt.prefs.save(data_dir);
            serde_json::to_value(copy).map_err(|e| e.to_string())
        }

        "delete_page" => {
            let page_id = req_str(p, "page_id")?;
            rt.store.delete_page(page_id).map_err(|e| e.to_string())?;
            rt.prefs.remove_page_refs(page_id);
            let _ = rt.prefs.save(data_dir);
            Ok(json!({ "deleted": page_id }))
        }

        "restore_page" => {
            let page_id = req_str(p, "page_id")?;
            rt.store.restore_page(page_id).map_err(|e| e.to_string())?;
            Ok(json!({ "restored": page_id }))
        }

        "list_trash" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let needle = opt_str(p, "query").unwrap_or("").to_lowercase();
            let mut pages = rt
                .store
                .list_trash(workspace_id)
                .map_err(|e| e.to_string())?;
            if !needle.is_empty() {
                pages.retain(|pg| pg.title.to_lowercase().contains(&needle));
            }
            serde_json::to_value(pages).map_err(|e| e.to_string())
        }

        "save_blocks" => {
            let page_id = req_str(p, "page_id")?;
            let blocks_val = p
                .get("blocks")
                .ok_or_else(|| "missing `blocks` array".to_string())?;
            let mut blocks: Vec<Block> = serde_json::from_value(blocks_val.clone())
                .map_err(|e| format!("invalid blocks payload: {e}"))?;
            for (idx, b) in blocks.iter_mut().enumerate() {
                b.page_id = page_id.to_owned();
                b.sort_order = idx as i64;
            }
            let saved = rt
                .store
                .save_editor_blocks(page_id, &blocks)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(saved).map_err(|e| e.to_string())
        }

        "set_todo_checked" => {
            let page_id = req_str(p, "page_id")?;
            let block_id = req_str(p, "block_id")?;
            let checked = p.get("checked").and_then(Value::as_bool).unwrap_or(false);
            rt.store
                .set_todo_checked(page_id, block_id, checked)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "block_id": block_id, "checked": checked }))
        }

        "toggle_favorite" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let page_id = req_str(p, "page_id")?;
            let is_favorite = rt.prefs.toggle_favorite(workspace_id, page_id);
            rt.prefs.save(data_dir)?;
            Ok(json!({ "is_favorite": is_favorite }))
        }

        "toggle_lock_page" => {
            let page_id = req_str(p, "page_id")?;
            let locked = if rt.prefs.locked_pages.contains(page_id) {
                rt.prefs.locked_pages.remove(page_id);
                false
            } else {
                rt.prefs.locked_pages.insert(page_id.to_owned());
                true
            };
            rt.prefs.save(data_dir)?;
            Ok(json!({ "is_locked": locked }))
        }

        "set_section_limit" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let section = req_str(p, "section")?;
            let limit = p.get("limit").and_then(Value::as_u64).map(|n| n as usize);
            rt.prefs.set_section_limit(workspace_id, section, limit);
            rt.prefs.save(data_dir)?;
            Ok(json!({ "section": section, "limit": limit }))
        }

        "toggle_section_collapsed" => {
            let key = req_str(p, "key")?;
            let collapsed = if rt.prefs.collapsed_sections.contains(key) {
                rt.prefs.collapsed_sections.remove(key);
                false
            } else {
                rt.prefs.collapsed_sections.insert(key.to_owned());
                true
            };
            rt.prefs.save(data_dir)?;
            Ok(json!({ "collapsed": collapsed }))
        }

        "set_section_hidden" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let section = req_str(p, "section")?;
            let hidden = p.get("hidden").and_then(Value::as_bool).unwrap_or(true);
            rt.prefs.set_section_hidden(workspace_id, section, hidden);
            rt.prefs.save(data_dir)?;
            Ok(json!({ "section": section, "hidden": hidden }))
        }

        "create_custom_section" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let name = req_str(p, "name")?.trim();
            if name.is_empty() {
                return Err("Section name cannot be empty.".into());
            }
            let section = CustomSection {
                id: new_id(),
                workspace_id: workspace_id.to_owned(),
                name: name.to_owned(),
                page_ids: Vec::new(),
            };
            rt.prefs.custom_sections.push(section.clone());
            rt.prefs.save(data_dir)?;
            serde_json::to_value(section).map_err(|e| e.to_string())
        }

        "delete_custom_section" => {
            let section_id = req_str(p, "section_id")?;
            rt.prefs.custom_sections.retain(|s| s.id != section_id);
            rt.prefs.save(data_dir)?;
            Ok(json!({ "deleted": section_id }))
        }

        "search" => {
            let query = p.get("query").and_then(Value::as_str).unwrap_or("").trim();
            let workspace_id = opt_str(p, "workspace_id");
            let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(40) as u32;
            let mut hits: Vec<SearchHit> = if query.is_empty() {
                Vec::new()
            } else {
                rt.store
                    .search(query, workspace_id, limit)
                    .unwrap_or_default()
            };
            // Prefix/substring title fallback so typing partial words like "wish" matches instantly
            if !query.is_empty() && hits.len() < limit as usize {
                let needle = query.to_lowercase();
                let mut seen: BTreeSet<String> = hits.iter().map(|h| h.page_id.clone()).collect();
                let workspaces = if let Some(wid) = workspace_id {
                    vec![wid.to_owned()]
                } else {
                    rt.store
                        .list_workspaces()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|w| w.id)
                        .collect()
                };
                for wid in workspaces {
                    if let Ok(pages) = rt.store.list_pages(&wid) {
                        for pg in pages {
                            if pg.deleted_at.is_none()
                                && !seen.contains(&pg.id)
                                && pg.title.to_lowercase().contains(&needle)
                            {
                                seen.insert(pg.id.clone());
                                hits.push(SearchHit {
                                    page_id: pg.id,
                                    workspace_id: pg.workspace_id,
                                    title: pg.title,
                                    snippet: String::new(),
                                    kind: pg.kind,
                                    icon: pg.icon,
                                    parent_id: pg.parent_id,
                                    updated_at: pg.updated_at,
                                });
                                if hits.len() >= limit as usize {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            serde_json::to_value(hits).map_err(|e| e.to_string())
        }

        // --- Comments ---
        "list_comments" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let page_id = req_str(p, "page_id")?;
            let threads = rt
                .store
                .list_comments(workspace_id, page_id)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(threads).map_err(|e| e.to_string())
        }

        "create_comment" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let page_id = req_str(p, "page_id")?;
            let author = p.get("author").and_then(Value::as_str).unwrap_or("Oscar");
            let text = req_str(p, "text")?;
            let anchor = if let Some(bid) = opt_str(p, "block_id") {
                CommentAnchor::Block {
                    block_id: bid.to_owned(),
                }
            } else {
                CommentAnchor::Page
            };
            let thread = rt
                .store
                .create_comment(workspace_id, page_id, anchor, author, text)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(thread).map_err(|e| e.to_string())
        }

        "reply_comment" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let thread_id = req_str(p, "thread_id")?;
            let author = p.get("author").and_then(Value::as_str).unwrap_or("Oscar");
            let text = req_str(p, "text")?;
            rt.store
                .reply_comment(workspace_id, thread_id, author, text)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "replied": thread_id }))
        }

        "resolve_comment" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let thread_id = req_str(p, "thread_id")?;
            let resolved = p.get("resolved").and_then(Value::as_bool).unwrap_or(true);
            rt.store
                .resolve_comment(workspace_id, thread_id, resolved)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "thread_id": thread_id, "resolved": resolved }))
        }

        "get_page_history" => {
            let page_id = req_str(p, "page_id")?;
            let page = rt
                .store
                .get_page(page_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Page not found.".to_string())?;
            let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(40) as u32;
            let entries = rt
                .store
                .page_history(&page.workspace_id, page_id, None, None, limit)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(entries).map_err(|e| e.to_string())
        }

        // --- Databases & Views ---
        "get_database_view_data" => {
            let database_id = req_str(p, "database_id")?;
            let view_id = opt_str(p, "view_id");
            let search = p.get("search").and_then(Value::as_str).unwrap_or("");
            let offset = p.get("offset").and_then(Value::as_u64).unwrap_or(0);
            let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(200) as u32;
            let data =
                build_database_view_data(&rt.store, database_id, view_id, search, offset, limit)?;
            serde_json::to_value(data).map_err(|e| e.to_string())
        }

        "create_record" => {
            let database_id = req_str(p, "database_id")?;
            let title = p.get("title").and_then(Value::as_str).unwrap_or("");
            let mut values: BTreeMap<String, Value> = p
                .get("values")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();

            // Apply optional template defaults
            let template_id = opt_str(p, "template_id");
            let template = template_id
                .and_then(|tid| rt.prefs.templates.iter().find(|t| t.id == tid))
                .cloned();
            if let Some(tpl) = &template {
                for (k, v) in &tpl.values {
                    values.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }

            // Stamp today's date on first Date property if absent (matches video "Date Added: November 30, 2025")
            if let Ok(Some(db)) = rt.store.get_database(database_id) {
                if let Some(date_prop) = db
                    .properties
                    .iter()
                    .find(|pr| pr.kind == PropertyKind::Date)
                {
                    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                    values
                        .entry(date_prop.id.clone())
                        .or_insert_with(|| json!(today));
                }
            }

            let record = rt
                .store
                .create_record(database_id, title, &values)
                .map_err(|e| e.to_string())?;
            let rec_page = rt
                .store
                .ensure_record_page(&record.id)
                .map_err(|e| e.to_string())?;

            if let Some(tpl) = template {
                let blocks: Vec<Block> = tpl
                    .body_blocks
                    .iter()
                    .enumerate()
                    .map(|(idx, tb)| Block {
                        id: new_id(),
                        page_id: rec_page.id.clone(),
                        kind: parse_block_kind(&tb.kind),
                        text: tb.text.clone(),
                        checked: false,
                        depth: 0,
                        sort_order: idx as i64,
                        config: json!({}),
                    })
                    .collect();
                if !blocks.is_empty() {
                    let _ = rt.store.save_blocks(&rec_page.id, &blocks);
                }
            }

            Ok(json!({
                "record": record,
                "page": rec_page
            }))
        }

        "ensure_record_page" => {
            let record_id = req_str(p, "record_id")?;
            let page = rt
                .store
                .ensure_record_page(record_id)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(page).map_err(|e| e.to_string())
        }

        "update_record" => {
            let record_id = req_str(p, "record_id")?;
            let mut rec = rt
                .store
                .get_record(record_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Record not found.".to_string())?;

            if let Some(title) = p.get("title").and_then(Value::as_str) {
                rec = rt
                    .store
                    .rename_record(&rec.id, title)
                    .map_err(|e| e.to_string())?;
            }
            if let Some(patch) = p.get("values").and_then(Value::as_object) {
                for (k, v) in patch {
                    if v.is_null() {
                        rec.values.remove(k);
                    } else {
                        rec.values.insert(k.clone(), v.clone());
                    }
                }
                rec.updated_at = moss_core::now();
                rt.store.save_record(&rec).map_err(|e| e.to_string())?;
            }
            serde_json::to_value(rec).map_err(|e| e.to_string())
        }

        "execute_record_button" => {
            let database_id = req_str(p, "database_id")?;
            let record_id = req_str(p, "record_id")?;
            let property_id = req_str(p, "property_id")?;
            let outcome = rt
                .store
                .execute_button(database_id, record_id, property_id)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "executed": true, "message": format!("{outcome:?}") }))
        }

        "delete_record" => {
            let record_id = req_str(p, "record_id")?;
            rt.store
                .delete_record(record_id)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "deleted": record_id }))
        }

        "create_view" => {
            let database_id = req_str(p, "database_id")?;
            let name = req_str(p, "name")?;
            let kind_str = req_str(p, "kind")?;
            let kind: ViewKind = serde_json::from_value(json!(kind_str))
                .map_err(|e| format!("invalid view kind: {e}"))?;
            let db = rt
                .store
                .create_view(database_id, name, kind)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(db).map_err(|e| e.to_string())
        }

        "rename_view" => {
            let database_id = req_str(p, "database_id")?;
            let view_id = req_str(p, "view_id")?;
            let name = req_str(p, "name")?;
            let db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let view = db
                .views
                .iter()
                .find(|v| v.id == view_id)
                .cloned()
                .ok_or_else(|| "View missing.".to_string())?;
            let updated = rt
                .store
                .rename_view(database_id, &view, name)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(updated).map_err(|e| e.to_string())
        }

        "delete_view" => {
            let database_id = req_str(p, "database_id")?;
            let view_id = req_str(p, "view_id")?;
            let db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let view = db
                .views
                .iter()
                .find(|v| v.id == view_id)
                .cloned()
                .ok_or_else(|| "View missing.".to_string())?;
            let updated = rt
                .store
                .delete_view(database_id, &view)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(updated).map_err(|e| e.to_string())
        }

        "change_view_kind" => {
            let database_id = req_str(p, "database_id")?;
            let view_id = req_str(p, "view_id")?;
            let kind_str = req_str(p, "kind")?;
            let kind: ViewKind = serde_json::from_value(json!(kind_str))
                .map_err(|e| format!("invalid view kind: {e}"))?;
            let db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let view = db
                .views
                .iter()
                .find(|v| v.id == view_id)
                .cloned()
                .ok_or_else(|| "View missing.".to_string())?;
            let updated = rt
                .store
                .change_view_kind(database_id, &view, kind)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(updated).map_err(|e| e.to_string())
        }

        "update_view" => {
            let database_id = req_str(p, "database_id")?;
            let view_id = req_str(p, "view_id")?;
            let mut db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let view = db
                .views
                .iter_mut()
                .find(|v| v.id == view_id)
                .ok_or_else(|| "View missing.".to_string())?;

            if let Some(name) = opt_str(p, "name") {
                view.name = name.to_owned();
            }
            if let Some(kind_str) = opt_str(p, "kind") {
                if let Ok(kind) = serde_json::from_value::<ViewKind>(json!(kind_str)) {
                    view.kind = kind;
                }
            }
            if let Some(query_val) = p.get("query") {
                let query: RecordQuery = serde_json::from_value(query_val.clone())
                    .map_err(|e| format!("invalid query: {e}"))?;
                view.query = query;
            }
            if let Some(group_val) = p.get("group_by") {
                view.query.group_by = group_val
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
            }
            if let Some(patch) = p.get("config_patch").and_then(Value::as_object) {
                if !view.config.is_object() {
                    view.config = json!({});
                }
                if let Some(obj) = view.config.as_object_mut() {
                    for (k, v) in patch {
                        obj.insert(k.clone(), v.clone());
                    }
                }
            }
            rt.store.save_database(&db).map_err(|e| e.to_string())?;
            serde_json::to_value(db).map_err(|e| e.to_string())
        }

        "add_property" => {
            let database_id = req_str(p, "database_id")?;
            let name = req_str(p, "name")?;
            let kind_str = req_str(p, "kind")?;
            let kind: PropertyKind = serde_json::from_value(json!(kind_str))
                .map_err(|e| format!("invalid property kind: {e}"))?;
            let mut db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let config = match kind {
                PropertyKind::Status => {
                    json!({"options": [{"name":"Not started","color":"gray"},{"name":"In progress","color":"blue"},{"name":"Done","color":"green"}]})
                }
                PropertyKind::Select | PropertyKind::MultiSelect => json!({"options": []}),
                PropertyKind::Button => json!({"label": name}),
                _ => json!({}),
            };
            db.properties.push(Property {
                id: new_id(),
                name: name.trim().to_owned(),
                kind,
                config,
            });
            rt.store.save_database(&db).map_err(|e| e.to_string())?;
            serde_json::to_value(db).map_err(|e| e.to_string())
        }

        "rename_property" => {
            let database_id = req_str(p, "database_id")?;
            let property_id = req_str(p, "property_id")?;
            let name = req_str(p, "name")?.trim();
            if name.is_empty() {
                return Err("Property name cannot be empty.".into());
            }
            let mut db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let prop = db
                .properties
                .iter_mut()
                .find(|pr| pr.id == property_id)
                .ok_or_else(|| "Property missing.".to_string())?;
            prop.name = name.to_owned();
            rt.store.save_database(&db).map_err(|e| e.to_string())?;
            serde_json::to_value(db).map_err(|e| e.to_string())
        }

        "delete_property" => {
            let database_id = req_str(p, "database_id")?;
            let property_id = req_str(p, "property_id")?;
            let db = rt
                .store
                .get_database(database_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Database missing.".to_string())?;
            let prop = db
                .properties
                .iter()
                .find(|pr| pr.id == property_id)
                .cloned()
                .ok_or_else(|| "Property missing.".to_string())?;
            let updated = rt
                .store
                .delete_property(database_id, &prop)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(updated).map_err(|e| e.to_string())
        }

        "list_databases" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let pages = rt
                .store
                .list_pages(workspace_id)
                .map_err(|e| e.to_string())?;
            let mut result = Vec::new();
            for pg in pages {
                if pg.deleted_at.is_none() && pg.kind == PageKind::Database {
                    if let Ok(Some(db)) = rt.store.get_database_by_page(&pg.id) {
                        result.push(json!({
                            "database_id": db.id,
                            "page_id": pg.id,
                            "name": pg.title,
                            "icon": pg.icon,
                            "view_count": db.views.len(),
                            "property_count": db.properties.len()
                        }));
                    }
                }
            }
            Ok(Value::Array(result))
        }

        // --- Templates & Local Automations ---
        "list_templates" => {
            let database_id = req_str(p, "database_id")?;
            let list: Vec<DatabaseTemplate> = rt
                .prefs
                .templates
                .iter()
                .filter(|t| t.database_id == database_id)
                .cloned()
                .collect();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }

        "create_template" => {
            let database_id = req_str(p, "database_id")?;
            let name = req_str(p, "name")?.trim();
            if name.is_empty() {
                return Err("Template name cannot be empty.".into());
            }
            let icon = p.get("icon").and_then(Value::as_str).unwrap_or("📄");
            let tpl = DatabaseTemplate {
                id: new_id(),
                database_id: database_id.to_owned(),
                name: name.to_owned(),
                icon: icon.to_owned(),
                values: BTreeMap::new(),
                body_blocks: vec![TemplateBlock {
                    kind: "paragraph".into(),
                    text: String::new(),
                }],
            };
            rt.prefs.templates.push(tpl.clone());
            rt.prefs.save(data_dir)?;
            serde_json::to_value(tpl).map_err(|e| e.to_string())
        }

        "list_automations" => {
            let database_id = req_str(p, "database_id")?;
            let list: Vec<LocalAutomation> = rt
                .prefs
                .automations
                .iter()
                .filter(|a| a.database_id == database_id)
                .cloned()
                .collect();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }

        "toggle_automation" => {
            let id = req_str(p, "id")?;
            if let Some(a) = rt.prefs.automations.iter_mut().find(|a| a.id == id) {
                a.enabled = !a.enabled;
                let enabled = a.enabled;
                rt.prefs.save(data_dir)?;
                Ok(json!({ "id": id, "enabled": enabled }))
            } else {
                Err("Automation not found.".into())
            }
        }

        "create_automation" => {
            let database_id = req_str(p, "database_id")?;
            let name = req_str(p, "name")?;
            let trigger = p
                .get("trigger")
                .and_then(Value::as_str)
                .unwrap_or("When page is added");
            let action = p
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("Update property");
            let item = LocalAutomation {
                id: new_id(),
                database_id: database_id.to_owned(),
                name: name.to_owned(),
                trigger: trigger.to_owned(),
                action: action.to_owned(),
                enabled: true,
            };
            rt.prefs.automations.push(item.clone());
            rt.prefs.save(data_dir)?;
            serde_json::to_value(item).map_err(|e| e.to_string())
        }

        // --- Workspaces & Archives ---
        "update_workspace" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let existing = rt
                .store
                .list_workspaces()
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|w| w.id == workspace_id)
                .ok_or_else(|| "Workspace not found.".to_string())?;
            let name = p
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&existing.name)
                .to_owned();
            let icon = p
                .get("icon")
                .and_then(Value::as_str)
                .unwrap_or(&existing.icon)
                .to_owned();
            let ws = rt
                .store
                .update_workspace(workspace_id, &name, &icon)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(ws).map_err(|e| e.to_string())
        }

        "create_workspace" => {
            let name = req_str(p, "name")?.trim();
            if name.is_empty() {
                return Err("Workspace name cannot be empty.".into());
            }
            let icon = p.get("icon").and_then(Value::as_str).unwrap_or("🌿");
            let ws = rt
                .store
                .create_workspace(name, icon)
                .map_err(|e| e.to_string())?;
            let welcome = rt
                .store
                .create_page(&ws.id, None, "Getting Started", "📄", PageKind::Document)
                .map_err(|e| e.to_string())?;
            let _ = rt.store.save_blocks(
                &welcome.id,
                &[Block::paragraph(
                    &welcome.id,
                    "Start typing or tap + to add blocks.",
                    0,
                )],
            );
            rt.prefs.active_workspace_id = Some(ws.id.clone());
            rt.prefs.record_visit(&ws.id, &welcome.id);
            rt.prefs.save(data_dir)?;
            serde_json::to_value(ws).map_err(|e| e.to_string())
        }

        "export_workspace_archive" => {
            let workspace_id = req_str(p, "workspace_id")?;
            let archive = rt
                .store
                .export_workspace(workspace_id)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "archive": archive }))
        }

        "import_workspace_archive" => {
            let archive = req_str(p, "archive")?;
            let ws = rt
                .store
                .import_workspace(archive)
                .map_err(|e| e.to_string())?;
            rt.prefs.active_workspace_id = Some(ws.id.clone());
            rt.prefs.save(data_dir)?;
            serde_json::to_value(ws).map_err(|e| e.to_string())
        }

        // --- Local Preferences & People ---
        "get_mobile_prefs" => serde_json::to_value(&rt.prefs).map_err(|e| e.to_string()),

        "update_mobile_prefs" => {
            if let Some(theme) = opt_str(p, "theme") {
                rt.prefs.theme = theme.to_owned();
            }
            if let Some(monday) = p.get("start_week_on_monday").and_then(Value::as_bool) {
                rt.prefs.start_week_on_monday = monday;
            }
            if let Some(v) = p.get("reminder_notifications").and_then(Value::as_bool) {
                rt.prefs.reminder_notifications = v;
            }
            if let Some(v) = p.get("comment_notifications").and_then(Value::as_bool) {
                rt.prefs.comment_notifications = v;
            }
            if let Some(wid) = opt_str(p, "active_workspace_id") {
                rt.prefs.active_workspace_id = Some(wid.to_owned());
            }
            rt.prefs.save(data_dir)?;
            serde_json::to_value(&rt.prefs).map_err(|e| e.to_string())
        }

        "add_person" => {
            let name = req_str(p, "name")?.trim();
            if name.is_empty() {
                return Err("Name cannot be empty.".into());
            }
            let email = p.get("email").and_then(Value::as_str).unwrap_or("");
            let role = p.get("role").and_then(Value::as_str).unwrap_or("Member");
            let colors = ["blue", "purple", "green", "orange", "pink"];
            let color = colors[rt.prefs.people.len() % colors.len()].to_owned();
            let person = LocalPerson {
                id: new_id(),
                name: name.to_owned(),
                email: email.to_owned(),
                role: role.to_owned(),
                color,
            };
            rt.prefs.people.push(person.clone());
            rt.prefs.save(data_dir)?;
            serde_json::to_value(person).map_err(|e| e.to_string())
        }

        "remove_person" => {
            let id = req_str(p, "id")?;
            rt.prefs.people.retain(|person| person.id != id);
            rt.prefs.save(data_dir)?;
            Ok(json!({ "removed": id }))
        }

        "sync_status" => serde_json::to_value(rt.sync.status()).map_err(|e| e.to_string()),

        "sync_create_vault" => {
            let relay_url = req_str(p, "relay_url")?;
            let status = rt
                .sync
                .create_vault(&mut rt.store, data_dir, relay_url, None)?;
            serde_json::to_value(status).map_err(|e| e.to_string())
        }

        "sync_pair_vault" => {
            let pairing_uri = req_str(p, "pairing_uri")?;
            let status = rt
                .sync
                .pair_vault(&mut rt.store, data_dir, pairing_uri, None)?;
            serde_json::to_value(status).map_err(|e| e.to_string())
        }

        "sync_now" => {
            rt.sync.wake_worker();
            serde_json::to_value(rt.sync.status()).map_err(|e| e.to_string())
        }

        "sync_disconnect" => {
            let status = rt.sync.disconnect(&mut rt.store, data_dir)?;
            serde_json::to_value(status).map_err(|e| e.to_string())
        }

        other => Err(format!("unknown operation `{other}`")),
    }
}

fn parse_block_kind(s: &str) -> BlockKind {
    serde_json::from_value(json!(s)).unwrap_or(BlockKind::Paragraph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoke(handle: *mut MossHandle, op: &str, payload: Value) -> Value {
        let req = CString::new(json!({ "op": op, "payload": payload }).to_string()).unwrap();
        let raw = unsafe { moss_invoke(handle, req.as_ptr()) };
        let text = unsafe { CStr::from_ptr(raw) }.to_str().unwrap().to_owned();
        unsafe { moss_string_free(raw) };
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn showcase_seed_all_10_views_search_and_archive_work() {
        let dir = std::env::temp_dir().join(format!("moss-mobile-ffi-test-{}", new_id()));
        let c_dir = CString::new(dir.to_str().unwrap()).unwrap();
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let handle = unsafe { moss_open(c_dir.as_ptr(), &mut err_ptr) };
        assert!(!handle.is_null(), "moss_open failed");

        // 1. Home snapshot
        let home = invoke(handle, "get_home_snapshot", json!({}));
        assert_eq!(home["ok"], true);
        let ws_id = home["data"]["active_workspace"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(home["data"]["workspaces"].as_array().unwrap().len() >= 2);
        assert!(!home["data"]["recents"].as_array().unwrap().is_empty());
        assert!(!home["data"]["favorites"].as_array().unwrap().is_empty());

        // 2. Open Wishlist database & verify all 10 views project cleanly
        let wishlist_id = home["data"]["recents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["page"]["title"] == "Wishlist")
            .unwrap()["page"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let opened = invoke(handle, "open_page", json!({ "page_id": wishlist_id }));
        assert_eq!(opened["ok"], true);
        let db = &opened["data"]["database_view"]["database"];
        let db_id = db["id"].as_str().unwrap().to_owned();
        let views = db["views"].as_array().unwrap();
        assert_eq!(views.len(), 10, "Wishlist should expose all 10 ViewKinds");

        for view in views {
            let vid = view["id"].as_str().unwrap();
            let kind = view["kind"].as_str().unwrap();
            let res = invoke(
                handle,
                "get_database_view_data",
                json!({ "database_id": db_id, "view_id": vid }),
            );
            assert_eq!(res["ok"], true, "view {kind} failed: {res}");
            assert!(
                res["data"]["total_count"].as_u64().unwrap() >= 10,
                "expected seeded items in {kind}"
            );
            if kind == "board" {
                assert!(!res["data"]["board_columns"].as_array().unwrap().is_empty());
            } else if kind == "map" {
                assert!(!res["data"]["map_pins"].as_array().unwrap().is_empty());
            } else if kind == "chart" {
                assert!(!res["data"]["chart_points"].as_array().unwrap().is_empty());
            } else if kind == "dashboard" {
                assert!(
                    !res["data"]["dashboard_metrics"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                );
            } else if kind == "calendar" {
                assert!(
                    !res["data"]["calendar_events"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                );
            } else if kind == "timeline" {
                assert!(!res["data"]["timeline_items"].as_array().unwrap().is_empty());
            }
        }

        // 3. Create record + open its page + update title
        let created = invoke(
            handle,
            "create_record",
            json!({ "database_id": db_id, "title": "Leica Q3" }),
        );
        assert_eq!(created["ok"], true);
        let rec_page_id = created["data"]["page"]["id"].as_str().unwrap().to_owned();
        let rec_open = invoke(handle, "open_page", json!({ "page_id": rec_page_id }));
        assert_eq!(rec_open["ok"], true);
        assert_eq!(
            rec_open["data"]["record_context"]["record"]["title"],
            "Leica Q3"
        );

        // 4. FTS5 search
        let search = invoke(
            handle,
            "search",
            json!({ "query": "Fieldform", "workspace_id": ws_id }),
        );
        assert_eq!(search["ok"], true);
        assert!(!search["data"].as_array().unwrap().is_empty());

        // 5. Export & import lossless .moss archive
        let exported = invoke(
            handle,
            "export_workspace_archive",
            json!({ "workspace_id": ws_id }),
        );
        assert_eq!(exported["ok"], true);
        let archive_str = exported["data"]["archive"].as_str().unwrap().to_owned();
        let imported = invoke(
            handle,
            "import_workspace_archive",
            json!({ "archive": archive_str }),
        );
        assert_eq!(imported["ok"], true);

        unsafe { moss_close(handle) };
        let _ = fs::remove_dir_all(&dir);
    }
}
