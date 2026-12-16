//! Semantic field- and entity-level sync operations for Moss.

use crate::hlc::Hlc;
use moss_core::{BlockKind, DatabaseView, PageKind, Property, custom_icon_asset};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SyncEnvelope {
    pub op_id: String,
    pub hlc: Hlc,
    pub device_id: String,
    /// Previous winning HLC of this field observed on the authoring device before this edit.
    /// Used to distinguish causal fast-forwards from true concurrent offline conflicts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_hlc: Option<String>,
    pub op: SyncOp,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PageField {
    Title,
    Icon,
    Cover,
    ParentId,
    SidebarOrder,
    Settings,
    Kind,
    DeletedAt,
    TrashRoot,
    UpdatedAt,
}

impl PageField {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Icon => "icon",
            Self::Cover => "cover",
            Self::ParentId => "parent_id",
            Self::SidebarOrder => "sidebar_order",
            Self::Settings => "settings",
            Self::Kind => "kind",
            Self::DeletedAt => "deleted_at",
            Self::TrashRoot => "trash_root",
            Self::UpdatedAt => "updated_at",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RecordField {
    Title,
    PageId,
    DeletedAt,
    TrashRoot,
    UpdatedAt,
}

impl RecordField {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::PageId => "page_id",
            Self::DeletedAt => "deleted_at",
            Self::TrashRoot => "trash_root",
            Self::UpdatedAt => "updated_at",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SyncOp {
    // Workspaces
    UpsertWorkspace {
        id: String,
        name: String,
        icon: String,
        created_at: String,
    },
    DeleteWorkspace {
        id: String,
    },

    // Pages (entity create/purge + per-field LWW)
    CreatePage {
        id: String,
        workspace_id: String,
        parent_id: Option<String>,
        title: String,
        icon: String,
        cover: Option<Value>,
        kind: PageKind,
        created_at: String,
        sidebar_order: Option<String>,
        updated_at: String,
        deleted_at: Option<String>,
        trash_root: Option<String>,
        settings: Value,
    },
    SetPageField {
        workspace_id: String,
        page_id: String,
        field: PageField,
        value: Value,
    },
    PurgePage {
        workspace_id: String,
        page_id: String,
    },

    // Blocks (per-block content + fractional rank ordering)
    UpsertBlock {
        workspace_id: String,
        id: String,
        page_id: String,
        kind: BlockKind,
        text: String,
        checked: bool,
        depth: u32,
        sort_order: i64,
        rank: String,
        config: Value,
    },
    MoveBlock {
        workspace_id: String,
        id: String,
        page_id: String,
        sort_order: i64,
        rank: String,
    },
    DeleteBlock {
        workspace_id: String,
        id: String,
        page_id: String,
    },

    // Databases (per-property and per-view LWW)
    CreateDatabase {
        workspace_id: String,
        id: String,
        page_id: String,
        name: String,
    },
    SetDatabaseName {
        workspace_id: String,
        database_id: String,
        name: String,
    },
    UpsertProperty {
        workspace_id: String,
        database_id: String,
        property: Property,
        order_index: usize,
    },
    DeleteProperty {
        workspace_id: String,
        database_id: String,
        property_id: String,
    },
    UpsertView {
        workspace_id: String,
        database_id: String,
        view: DatabaseView,
        order_index: usize,
    },
    DeleteView {
        workspace_id: String,
        database_id: String,
        view_id: String,
    },
    DeleteDatabase {
        workspace_id: String,
        database_id: String,
    },

    // Records (entity create/purge + per-field + per-property LWW)
    CreateRecord {
        workspace_id: String,
        id: String,
        database_id: String,
        page_id: Option<String>,
        title: String,
        values: Value,
        created_at: String,
        updated_at: String,
        deleted_at: Option<String>,
        trash_root: Option<String>,
    },
    SetRecordField {
        workspace_id: String,
        database_id: String,
        record_id: String,
        field: RecordField,
        value: Value,
    },
    SetRecordValue {
        workspace_id: String,
        database_id: String,
        record_id: String,
        property_id: String,
        value: Value,
    },
    PurgeRecord {
        workspace_id: String,
        database_id: String,
        record_id: String,
    },

    // Board custom card ordering
    SetBoardOrder {
        workspace_id: String,
        view_id: String,
        record_id: String,
        rank: Vec<u8>,
    },
    ClearBoardOrder {
        workspace_id: String,
        view_id: String,
        record_id: String,
    },

    // Comments
    UpsertCommentThread {
        workspace_id: String,
        id: String,
        page_id: String,
        anchor: Value,
        resolved: bool,
        orphaned: bool,
        created_at: String,
    },
    DeleteCommentThread {
        workspace_id: String,
        id: String,
    },
    UpsertCommentMessage {
        workspace_id: String,
        id: String,
        thread_id: String,
        author: String,
        body: String,
        kind: Option<String>,
        created_at: String,
    },
    DeleteCommentMessage {
        workspace_id: String,
        id: String,
        thread_id: String,
    },

    // Recordings (metadata & transcripts only — raw WAV files stay local)
    UpsertRecording {
        workspace_id: String,
        id: String,
        page_id: String,
        created_at: String,
        duration_ms: i64,
        source: String,
        status: String,
        summary_applied: bool,
    },
    DeleteRecording {
        workspace_id: String,
        id: String,
    },
    UpsertTranscriptSegment {
        workspace_id: String,
        id: String,
        recording_id: String,
        sort_order: i64,
        start_ms: i64,
        end_ms: i64,
        channel: i64,
        text: String,
    },
    DeleteTranscriptSegment {
        workspace_id: String,
        id: String,
        recording_id: String,
    },

    // Workspace-scoped preferences (Favorites, custom sidebar sections, People, Templates)
    SetWorkspacePref {
        workspace_id: String,
        key: String,
        value: Value,
        updated_at: String,
    },
    DeleteWorkspacePref {
        workspace_id: String,
        key: String,
    },
}

impl SyncOp {
    pub fn workspace_id(&self) -> &str {
        match self {
            Self::UpsertWorkspace { id, .. } | Self::DeleteWorkspace { id } => id,
            Self::CreatePage { workspace_id, .. }
            | Self::SetPageField { workspace_id, .. }
            | Self::PurgePage { workspace_id, .. }
            | Self::UpsertBlock { workspace_id, .. }
            | Self::MoveBlock { workspace_id, .. }
            | Self::DeleteBlock { workspace_id, .. }
            | Self::CreateDatabase { workspace_id, .. }
            | Self::SetDatabaseName { workspace_id, .. }
            | Self::UpsertProperty { workspace_id, .. }
            | Self::DeleteProperty { workspace_id, .. }
            | Self::UpsertView { workspace_id, .. }
            | Self::DeleteView { workspace_id, .. }
            | Self::DeleteDatabase { workspace_id, .. }
            | Self::CreateRecord { workspace_id, .. }
            | Self::SetRecordField { workspace_id, .. }
            | Self::SetRecordValue { workspace_id, .. }
            | Self::PurgeRecord { workspace_id, .. }
            | Self::SetBoardOrder { workspace_id, .. }
            | Self::ClearBoardOrder { workspace_id, .. }
            | Self::UpsertCommentThread { workspace_id, .. }
            | Self::DeleteCommentThread { workspace_id, .. }
            | Self::UpsertCommentMessage { workspace_id, .. }
            | Self::DeleteCommentMessage { workspace_id, .. }
            | Self::UpsertRecording { workspace_id, .. }
            | Self::DeleteRecording { workspace_id, .. }
            | Self::UpsertTranscriptSegment { workspace_id, .. }
            | Self::DeleteTranscriptSegment { workspace_id, .. }
            | Self::SetWorkspacePref { workspace_id, .. }
            | Self::DeleteWorkspacePref { workspace_id, .. } => workspace_id,
        }
    }

    /// Deterministic `(entity_kind, entity_id, field_key)` tuple for LWW conflict resolution
    /// and outbox coalescing.
    pub fn field_clock_key(&self) -> (&'static str, String, String) {
        match self {
            Self::UpsertWorkspace { id, .. } | Self::DeleteWorkspace { id } => {
                ("workspace", id.clone(), "*".into())
            }
            Self::CreatePage { id, .. } | Self::PurgePage { page_id: id, .. } => {
                ("page", id.clone(), "*".into())
            }
            Self::SetPageField { page_id, field, .. } => {
                ("page", page_id.clone(), field.as_str().into())
            }
            Self::UpsertBlock { id, .. } | Self::DeleteBlock { id, .. } => {
                ("block", id.clone(), "content".into())
            }
            Self::MoveBlock { id, .. } => ("block", id.clone(), "rank".into()),
            Self::CreateDatabase { id, .. }
            | Self::DeleteDatabase {
                database_id: id, ..
            } => ("database", id.clone(), "*".into()),
            Self::SetDatabaseName { database_id, .. } => {
                ("database", database_id.clone(), "name".into())
            }
            Self::UpsertProperty {
                database_id,
                property,
                ..
            } => (
                "database",
                database_id.clone(),
                format!("prop:{}", property.id),
            ),
            Self::DeleteProperty {
                database_id,
                property_id,
                ..
            } => (
                "database",
                database_id.clone(),
                format!("prop:{property_id}"),
            ),
            Self::UpsertView {
                database_id, view, ..
            } => ("database", database_id.clone(), format!("view:{}", view.id)),
            Self::DeleteView {
                database_id,
                view_id,
                ..
            } => ("database", database_id.clone(), format!("view:{view_id}")),
            Self::CreateRecord { id, .. } | Self::PurgeRecord { record_id: id, .. } => {
                ("record", id.clone(), "*".into())
            }
            Self::SetRecordField {
                record_id, field, ..
            } => ("record", record_id.clone(), field.as_str().into()),
            Self::SetRecordValue {
                record_id,
                property_id,
                ..
            } => ("record", record_id.clone(), format!("val:{property_id}")),
            Self::SetBoardOrder {
                view_id, record_id, ..
            }
            | Self::ClearBoardOrder {
                view_id, record_id, ..
            } => ("board_order", format!("{view_id}:{record_id}"), "*".into()),
            Self::UpsertCommentThread { id, .. } | Self::DeleteCommentThread { id, .. } => {
                ("comment_thread", id.clone(), "*".into())
            }
            Self::UpsertCommentMessage { id, .. } | Self::DeleteCommentMessage { id, .. } => {
                ("comment_message", id.clone(), "*".into())
            }
            Self::UpsertRecording { id, .. } | Self::DeleteRecording { id, .. } => {
                ("recording", id.clone(), "*".into())
            }
            Self::UpsertTranscriptSegment { id, .. } | Self::DeleteTranscriptSegment { id, .. } => {
                ("transcript_segment", id.clone(), "*".into())
            }
            Self::SetWorkspacePref {
                workspace_id, key, ..
            }
            | Self::DeleteWorkspacePref { workspace_id, key } => {
                ("workspace_pref", workspace_id.clone(), key.clone())
            }
        }
    }

    /// Outbox coalescing key: consecutive unsent local writes with the same key
    /// collapse into the latest op before upload.
    pub fn outbox_entity_key(&self) -> String {
        let (kind, id, field) = self.field_clock_key();
        format!("{kind}:{id}:{field}")
    }

    /// Return any SHA-256 `cover-assets` digests referenced by this op.
    pub fn referenced_assets(&self) -> Vec<String> {
        let mut out = Vec::new();
        match self {
            Self::UpsertWorkspace { icon, .. } => {
                if let Some(d) = custom_icon_asset(icon) {
                    out.push(d.to_owned());
                }
            }
            Self::CreatePage { icon, cover, .. } => {
                if let Some(d) = custom_icon_asset(icon) {
                    out.push(d.to_owned());
                }
                if let Some(d) = cover.as_ref().and_then(extract_cover_asset) {
                    out.push(d);
                }
            }
            Self::SetPageField {
                field: PageField::Icon,
                value,
                ..
            } => {
                if let Some(d) = value.as_str().and_then(custom_icon_asset) {
                    out.push(d.to_owned());
                }
            }
            Self::SetPageField {
                field: PageField::Cover,
                value,
                ..
            } => {
                if let Some(d) = extract_cover_asset(value) {
                    out.push(d);
                }
            }
            Self::UpsertBlock { config, .. } => {
                if let Some(d) = config
                    .get("asset")
                    .and_then(Value::as_str)
                    .filter(|s| moss_core::page_covers::valid_digest(s))
                {
                    out.push(d.to_owned());
                }
            }
            _ => {}
        }
        out
    }
}

fn extract_cover_asset(value: &Value) -> Option<String> {
    if value.get("kind").and_then(Value::as_str) == Some("image") {
        value
            .get("asset")
            .and_then(Value::as_str)
            .filter(|s| moss_core::page_covers::valid_digest(s))
            .map(ToOwned::to_owned)
    } else {
        None
    }
}
