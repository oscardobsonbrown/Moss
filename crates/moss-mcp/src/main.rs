use moss_mcp::{MAX_MESSAGE, Request, Response};
use rmcp::{
    ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    schemars, tool, tool_router,
    transport::stdio,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::Mutex,
};

const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct Scope {
    workspace_id: String,
    page_id: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ReadPage {
    workspace_id: String,
    page_id: String,
    /// Optional max number of records to return when reading a database page (default 200, max 500).
    limit: Option<u32>,
    /// Optional record offset when reading a database page (default 0).
    offset: Option<u64>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct WorkspaceScope {
    workspace_id: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct CreatePage {
    workspace_id: String,
    parent_id: Option<String>,
    title: String,
}
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
struct PropertySpec {
    /// Display name for the database property/column.
    name: String,
    /// Property type: "text", "number", "date", "select", "multi_select", "status", "checkbox", "url", "email", "phone", or "place".
    kind: String,
    /// Optional initial option/tag names for "select" or "multi_select" properties.
    options: Option<Vec<String>>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct CreateDatabase {
    workspace_id: String,
    /// Optional parent page ID. Omit or pass null to create at the workspace root.
    parent_id: Option<String>,
    /// Title of the new table database page.
    title: String,
    /// Optional display name for the required title column (defaults to "Name").
    title_property_name: Option<String>,
    /// Optional initial columns/properties to create alongside the title column.
    properties: Option<Vec<PropertySpec>>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AddProperty {
    workspace_id: String,
    /// The database page ID (page with kind="database").
    page_id: String,
    /// Display name for the new property/column.
    name: String,
    /// Property type: "text", "number", "date", "select", "multi_select", "status", "checkbox", "url", "email", "phone", or "place".
    kind: String,
    /// Optional initial option/tag names for "select" or "multi_select" properties.
    options: Option<Vec<String>>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AddPropertyOption {
    workspace_id: String,
    /// The database page ID (page with kind="database").
    page_id: String,
    /// Target property ID (must be a select, multi_select, or status property).
    property_id: String,
    /// Option or tag label to add.
    name: String,
    /// Optional tag color: "default", "gray", "brown", "orange", "yellow", "green", "blue", "purple", "pink", or "red".
    color: Option<String>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct CreateRecord {
    workspace_id: String,
    /// The database page ID (page with kind="database").
    page_id: String,
    /// Record title (stored in the database's title column).
    title: String,
    /// Optional initial cell values keyed by property_id (e.g. ISO date string "YYYY-MM-DD", array of strings for multi_select, string for select/text, number, or bool).
    values: Option<BTreeMap<String, Value>>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct MovePage {
    workspace_id: String,
    /// Page ID of the document or database to move. Record pages cannot be moved out of their database.
    page_id: String,
    /// Expected current parent_id (null if currently at workspace root) for optimistic concurrency.
    expected_parent_id: Option<String>,
    /// New parent page ID (must be a live document or record page, or null for workspace root).
    parent_id: Option<String>,
}
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
struct BlockInput {
    /// Block type: "paragraph", "heading1", "heading2", "heading3", "bulleted_list", "numbered_list", "todo", "toggle", "quote", "callout", "code", "divider", "child_page", or "bookmark".
    kind: String,
    /// Plain text content for text/heading/list/todo/toggle/quote/callout/code blocks.
    text: Option<String>,
    /// Checked state for "todo" blocks (defaults to false).
    checked: Option<bool>,
    /// Indentation level for indentable text and list blocks (0-6, defaults to 0).
    depth: Option<u32>,
    /// Target page_id for "child_page" blocks (links to a live document, database, or record page in the same workspace).
    page_id: Option<String>,
    /// Target http:// or https:// URL for "bookmark" blocks.
    url: Option<String>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct AppendBlocks {
    workspace_id: String,
    /// Target document or record page ID.
    page_id: String,
    /// Ordered list of blocks to append or insert (1 to 200 blocks).
    blocks: Vec<BlockInput>,
    /// Optional block_id to insert immediately after. Omit or pass null to append at the end.
    after_block_id: Option<String>,
    /// Optional stored_blocks array from read_page for optimistic concurrency checks.
    expected_blocks: Option<Value>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct RenamePage {
    workspace_id: String,
    page_id: String,
    expected_title: String,
    title: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct SetPageCover {
    workspace_id: String,
    /// Target document, database, or record page ID.
    page_id: String,
    /// Cover type: "image", "color", "gradient", or "none" (removes the cover).
    kind: String,
    /// Absolute local filesystem path to a PNG, JPEG, or WebP image file (up to 12 MiB) when kind="image". May be omitted to update fit or focal position on an existing image cover.
    file_path: Option<String>,
    /// Vertical focal position between 0.0 (top) and 1.0 (bottom) when kind="image" (defaults to 0.5, or current value when updating an existing image cover in place).
    position: Option<f32>,
    /// Horizontal focal position between 0.0 (left) and 1.0 (right) when kind="image" (defaults to 0.5, or current value when updating an existing image cover in place).
    position_x: Option<f32>,
    /// How the image fits its banner/card frame when kind="image": "cover" (crop-fill, default), "contain" (fit whole image, letterboxed), or "fill" (stretch).
    fit: Option<String>,
    /// Hex color "#rrggbb" when kind="color".
    color: Option<String>,
    /// Start hex color "#rrggbb" when kind="gradient".
    start: Option<String>,
    /// End hex color "#rrggbb" when kind="gradient".
    end: Option<String>,
    /// Optional expected current cover object from read_page (page.cover), or {"kind":"none"} to assert no cover is set. Omit or pass null to skip optimistic concurrency checks.
    expected_cover: Option<Value>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct SetPageIcon {
    workspace_id: String,
    /// Target document, database, or record page ID.
    page_id: String,
    /// Single emoji string (for example "🎁"), an existing "asset:<sha256>" icon, or "" to clear the icon. Mutually exclusive with file_path.
    icon: Option<String>,
    /// Absolute local filesystem path to a PNG, JPEG, or WebP image file (up to 12 MiB) to upload as a custom page icon. Mutually exclusive with icon.
    file_path: Option<String>,
    /// Optional expected current page.icon string from read_page for optimistic concurrency checks. Omit or pass null to skip optimistic checks.
    expected_icon: Option<String>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ChangeTrash {
    workspace_id: String,
    page_id: String,
    expected: Value,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct FindPages {
    workspace_id: String,
    query: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct EditBlock {
    workspace_id: String,
    page_id: String,
    block_id: String,
    expected: Value,
    text: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct EditCell {
    workspace_id: String,
    page_id: String,
    record_id: String,
    property_id: String,
    expected: Value,
    value: Value,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct CreateComment {
    workspace_id: String,
    page_id: String,
    anchor: Value,
    text: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ReplyComment {
    workspace_id: String,
    page_id: String,
    thread_id: String,
    text: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct ResolveComment {
    workspace_id: String,
    page_id: String,
    thread_id: String,
    resolved: bool,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
struct History {
    workspace_id: String,
    page_id: String,
    before: Option<i64>,
    limit: Option<u32>,
}

struct Connection {
    stream: BufReader<UnixStream>,
    token: String,
}

enum ExchangeError {
    BeforeSend(String),
    WriteDisconnect(String),
    ReadDisconnect(String),
    Other(String),
}
impl ExchangeError {
    fn into_message(self) -> String {
        match self {
            Self::BeforeSend(msg)
            | Self::WriteDisconnect(msg)
            | Self::ReadDisconnect(msg)
            | Self::Other(msg) => msg,
        }
    }
}

fn is_read_only_method(method: &str) -> bool {
    matches!(
        method,
        "list_workspaces"
            | "find_pages"
            | "read_page"
            | "list_trash"
            | "list_comments"
            | "page_history"
            | "status"
    )
}

fn is_disconnect_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::NotConnected
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::WriteZero
    )
}

fn connection_is_usable(conn: &Connection) -> bool {
    if !conn.stream.buffer().is_empty() {
        return false;
    }
    let mut probe = [0u8; 1];
    matches!(
        conn.stream.get_ref().try_read(&mut probe),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock
    )
}

async fn connect(data_dir: &Path) -> Result<Connection, String> {
    let token = std::fs::read_to_string(data_dir.join("mcp/token"))
        .map_err(|e| format!("Could not read Moss local service token: {e}"))?;
    let stream = UnixStream::connect(data_dir.join("mcp/service.sock"))
        .await
        .map_err(|e| format!("Could not connect to Moss local service: {e}"))?;
    Ok(Connection {
        stream: BufReader::new(stream),
        token: token.trim().to_string(),
    })
}

async fn exchange_on(conn: &mut Connection, request: &Request) -> Result<Response, ExchangeError> {
    let mut bytes =
        serde_json::to_vec(request).map_err(|e| ExchangeError::BeforeSend(e.to_string()))?;
    bytes.push(b'\n');
    if bytes.len() > MAX_MESSAGE {
        return Err(ExchangeError::BeforeSend(
            "Request exceeds the local service limit".to_string(),
        ));
    }
    match tokio::time::timeout(WRITE_TIMEOUT, conn.stream.get_mut().write_all(&bytes)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) if is_disconnect_error(&e) => {
            return Err(ExchangeError::WriteDisconnect(e.to_string()));
        }
        Ok(Err(e)) => return Err(ExchangeError::Other(e.to_string())),
        Err(_) => {
            return Err(ExchangeError::Other(
                "Timed out writing to Moss local service".to_string(),
            ));
        }
    }
    let mut response = Vec::new();
    let read_result = tokio::time::timeout(
        READ_TIMEOUT,
        (&mut conn.stream)
            .take((MAX_MESSAGE + 1) as u64)
            .read_until(b'\n', &mut response),
    )
    .await;
    let n = match read_result {
        Ok(Ok(n)) => n,
        Ok(Err(e)) if is_disconnect_error(&e) => {
            return Err(ExchangeError::ReadDisconnect(e.to_string()));
        }
        Ok(Err(e)) => return Err(ExchangeError::Other(e.to_string())),
        Err(_) => {
            return Err(ExchangeError::Other(
                "Timed out waiting for Moss local service".to_string(),
            ));
        }
    };
    if n == 0 {
        return Err(ExchangeError::ReadDisconnect(
            "Moss local service closed the connection".to_string(),
        ));
    }
    if n > MAX_MESSAGE || !response.ends_with(b"\n") {
        return Err(ExchangeError::Other(
            "Moss local service returned an invalid response".to_string(),
        ));
    }
    serde_json::from_slice(&response).map_err(|e| ExchangeError::Other(e.to_string()))
}

#[derive(Clone)]
struct Bridge {
    data_dir: PathBuf,
    conn: Arc<Mutex<Option<Connection>>>,
    session_id: String,
    actor_name: String,
}
impl Bridge {
    fn new(data_dir: PathBuf, initial: Option<Connection>, actor_name: String) -> Self {
        Self {
            data_dir,
            conn: Arc::new(Mutex::new(initial)),
            session_id: uuid::Uuid::new_v4().to_string(),
            actor_name,
        }
    }

    fn build_request(
        &self,
        token: &str,
        workspace_id: &str,
        method: &str,
        args: &Value,
    ) -> Request {
        Request {
            token: token.to_string(),
            session_id: self.session_id.clone(),
            actor_name: self.actor_name.clone(),
            workspace_id: workspace_id.to_string(),
            method: method.into(),
            args: args.clone(),
        }
    }

    async fn send(
        &self,
        workspace_id: String,
        method: &str,
        args: Value,
    ) -> Result<Response, String> {
        let mut guard = self.conn.lock().await;
        // Take the cached connection out before awaiting I/O so dropping a cancelled future
        // closes any half-written or unread socket instead of leaving it desynchronized.
        let mut cached = guard.take();
        if cached.as_ref().is_some_and(|c| !connection_is_usable(c)) {
            cached = None;
        }
        let (mut conn, reused) = match cached {
            Some(conn) => (conn, true),
            None => (connect(&self.data_dir).await?, false),
        };
        let request = self.build_request(&conn.token, &workspace_id, method, &args);
        match exchange_on(&mut conn, &request).await {
            Ok(response) => {
                *guard = Some(conn);
                Ok(response)
            }
            Err(ExchangeError::BeforeSend(error)) => {
                *guard = Some(conn);
                Err(error)
            }
            Err(ExchangeError::WriteDisconnect(_)) => {
                drop(conn);
                let mut fresh = connect(&self.data_dir).await?;
                let retry_request = self.build_request(&fresh.token, &workspace_id, method, &args);
                match exchange_on(&mut fresh, &retry_request).await {
                    Ok(response) => {
                        *guard = Some(fresh);
                        Ok(response)
                    }
                    Err(ExchangeError::BeforeSend(error)) => {
                        *guard = Some(fresh);
                        Err(error)
                    }
                    Err(err) => Err(err.into_message()),
                }
            }
            Err(ExchangeError::ReadDisconnect(_)) if reused && is_read_only_method(method) => {
                drop(conn);
                let mut fresh = connect(&self.data_dir).await?;
                let retry_request = self.build_request(&fresh.token, &workspace_id, method, &args);
                match exchange_on(&mut fresh, &retry_request).await {
                    Ok(response) => {
                        *guard = Some(fresh);
                        Ok(response)
                    }
                    Err(ExchangeError::BeforeSend(error)) => {
                        *guard = Some(fresh);
                        Err(error)
                    }
                    Err(err) => Err(err.into_message()),
                }
            }
            Err(ExchangeError::ReadDisconnect(_)) if !is_read_only_method(method) => Err(
                "Moss local service closed the connection; the operation outcome is unknown"
                    .to_string(),
            ),
            Err(err) => Err(err.into_message()),
        }
    }

    async fn call(&self, workspace_id: String, method: &str, args: Value) -> CallToolResult {
        match self.send(workspace_id, method, args).await {
            Ok(response) if response.ok => {
                CallToolResult::success(vec![ContentBlock::text(response.result.to_string())])
            }
            Ok(response) => {
                CallToolResult::error(vec![ContentBlock::text(response.result.to_string())])
            }
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
        }
    }
}

#[tool_router(server_handler)]
impl Bridge {
    #[tool(description = "List local workspaces and their stable IDs.")]
    async fn list_workspaces(&self) -> CallToolResult {
        self.call(String::new(), "list_workspaces", json!({})).await
    }
    #[tool(description = "Create a document in a workspace, optionally under a live parent page.")]
    async fn create_page(&self, Parameters(p): Parameters<CreatePage>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "create_page",
            json!({"parent_id":p.parent_id,"title":p.title}),
        )
        .await
    }
    #[tool(
        description = "Create a Moss table database under a live parent page or workspace root, optionally with initial properties/columns (e.g. date, select, multi_select tags, text, number)."
    )]
    async fn create_database(&self, Parameters(p): Parameters<CreateDatabase>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "create_database",
            json!({
                "parent_id": p.parent_id,
                "title": p.title,
                "title_property_name": p.title_property_name,
                "properties": p.properties,
            }),
        )
        .await
    }
    #[tool(
        description = "Add a property/column to a Moss database (text, number, date, select, multi_select, status, checkbox, url, email, phone, or place). Active property editors are guarded."
    )]
    async fn add_property(&self, Parameters(p): Parameters<AddProperty>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "add_property",
            json!({
                "page_id": p.page_id,
                "name": p.name,
                "kind": p.kind,
                "options": p.options,
            }),
        )
        .await
    }
    #[tool(
        description = "Add a selectable option/tag to a select, multi_select, or status property on a database. Idempotent if the option already exists."
    )]
    async fn add_property_option(
        &self,
        Parameters(p): Parameters<AddPropertyOption>,
    ) -> CallToolResult {
        self.call(
            p.workspace_id,
            "add_property_option",
            json!({
                "page_id": p.page_id,
                "property_id": p.property_id,
                "name": p.name,
                "color": p.color,
            }),
        )
        .await
    }
    #[tool(
        description = "Create a record/row in a Moss database with a title and optional initial property values keyed by property_id. Ensures a linked record page so blocks can be appended to record.page_id."
    )]
    async fn create_record(&self, Parameters(p): Parameters<CreateRecord>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "create_record",
            json!({
                "page_id": p.page_id,
                "title": p.title,
                "values": p.values,
            }),
        )
        .await
    }
    #[tool(
        description = "Move a document or database to a new parent page (or workspace root if parent_id is null) when its current parent_id equals expected_parent_id. Record pages cannot be moved, and pages cannot be moved under a database; use create_record for database rows."
    )]
    async fn move_page(&self, Parameters(p): Parameters<MovePage>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "move_page",
            json!({
                "page_id": p.page_id,
                "expected_parent_id": p.expected_parent_id,
                "parent_id": p.parent_id,
            }),
        )
        .await
    }
    #[tool(
        description = "Rename a document or database if its saved title equals expected_title. Active title edits are guarded."
    )]
    async fn rename_page(&self, Parameters(p): Parameters<RenamePage>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "rename_page",
            json!({"page_id":p.page_id,"expected_title":p.expected_title,"title":p.title}),
        )
        .await
    }
    #[tool(
        description = "Set or remove the cover banner on a document, database, or record page (image from local file_path, solid color, gradient, or none). Supports image fit ('cover', 'contain', 'fill') and 2D focal position (position_x, position). Omit file_path when kind='image' to update fit/focal on an existing image cover. Ingests PNG/JPEG/WebP files (up to 12 MiB) into Moss native cover-assets storage. Active cover editors are guarded."
    )]
    async fn set_page_cover(&self, Parameters(p): Parameters<SetPageCover>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "set_page_cover",
            json!({
                "page_id": p.page_id,
                "kind": p.kind,
                "file_path": p.file_path,
                "position": p.position,
                "position_x": p.position_x,
                "fit": p.fit,
                "color": p.color,
                "start": p.start,
                "end": p.end,
                "expected_cover": p.expected_cover,
            }),
        )
        .await
    }
    #[tool(
        description = "Set or clear the icon on a document, database, or record page using a single emoji, empty string, or an uploaded local PNG/JPEG/WebP image file_path (up to 12 MiB). Active icon pickers are guarded."
    )]
    async fn set_page_icon(&self, Parameters(p): Parameters<SetPageIcon>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "set_page_icon",
            json!({
                "page_id": p.page_id,
                "icon": p.icon,
                "file_path": p.file_path,
                "expected_icon": p.expected_icon,
            }),
        )
        .await
    }
    #[tool(
        description = "List pages in a workspace's Trash. Restore each trash root before its descendants."
    )]
    async fn list_trash(&self, Parameters(p): Parameters<WorkspaceScope>) -> CallToolResult {
        self.call(p.workspace_id, "list_trash", json!({})).await
    }
    #[tool(
        description = "Move a closed page subtree to Trash. Pass the full page object as expected."
    )]
    async fn trash_page(&self, Parameters(p): Parameters<ChangeTrash>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "trash_page",
            json!({"page_id":p.page_id,"expected":p.expected}),
        )
        .await
    }
    #[tool(
        description = "Restore a page subtree from Trash. Pass its full page object from list_trash as expected."
    )]
    async fn restore_page(&self, Parameters(p): Parameters<ChangeTrash>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "restore_page",
            json!({"page_id":p.page_id,"expected":p.expected}),
        )
        .await
    }
    #[tool(
        description = "Find pages in a workspace by text, or pass an empty query for page suggestions."
    )]
    async fn find_pages(&self, Parameters(p): Parameters<FindPages>) -> CallToolResult {
        self.call(p.workspace_id, "find_pages", json!({"query":p.query}))
            .await
    }
    #[tool(
        description = "Read a Moss page, visible content, stored blocks and editing status. For database pages, also returns database schema (properties and options) and bounded records with cell values. For record pages, also returns the linked record and parent database schema. Use stored_blocks as the expected value when editing."
    )]
    async fn read_page(&self, Parameters(p): Parameters<ReadPage>) -> CallToolResult {
        let mut args = json!({"page_id": p.page_id});
        if let Some(limit) = p.limit {
            args["limit"] = json!(limit);
        }
        if let Some(offset) = p.offset {
            args["offset"] = json!(offset);
        }
        self.call(p.workspace_id, "read_page", args).await
    }
    #[tool(
        description = "Append or insert blocks (paragraph, headings, lists, todo, toggle, quote, callout, code, divider, child_page, bookmark) on a document or record page. Active edits on the page are guarded."
    )]
    async fn append_blocks(&self, Parameters(p): Parameters<AppendBlocks>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "append_blocks",
            json!({
                "page_id": p.page_id,
                "blocks": p.blocks,
                "after_block_id": p.after_block_id,
                "expected_blocks": p.expected_blocks,
            }),
        )
        .await
    }
    #[tool(
        description = "Change a plain text block if its full stored block equals expected. A block being edited or a page with unsaved edits is guarded."
    )]
    async fn edit_block(&self, Parameters(p): Parameters<EditBlock>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "edit_block",
            json!({"page_id":p.page_id,"block_id":p.block_id,"expected":p.expected,"text":p.text}),
        )
        .await
    }
    #[tool(description = "Change a database record property if its current value equals expected.")]
    async fn edit_cell(&self, Parameters(p): Parameters<EditCell>) -> CallToolResult {
        self.call(p.workspace_id,"edit_cell",json!({"page_id":p.page_id,"record_id":p.record_id,"property_id":p.property_id,"expected":p.expected,"value":p.value})).await
    }
    #[tool(
        description = "List page comments including replies, resolved state and anchor availability."
    )]
    async fn list_comments(&self, Parameters(p): Parameters<Scope>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "list_comments",
            json!({"page_id":p.page_id}),
        )
        .await
    }
    #[tool(description = "Create a comment. anchor is a typed page, block, text, or cell anchor.")]
    async fn create_comment(&self, Parameters(p): Parameters<CreateComment>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "create_comment",
            json!({"page_id":p.page_id,"anchor":p.anchor,"text":p.text}),
        )
        .await
    }
    #[tool(description = "Reply to a comment thread on the selected page.")]
    async fn reply_comment(&self, Parameters(p): Parameters<ReplyComment>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "reply_comment",
            json!({"page_id":p.page_id,"thread_id":p.thread_id,"text":p.text}),
        )
        .await
    }
    #[tool(description = "Resolve or reopen a comment thread on the selected page.")]
    async fn resolve_comment(&self, Parameters(p): Parameters<ResolveComment>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "resolve_comment",
            json!({"page_id":p.page_id,"thread_id":p.thread_id,"resolved":p.resolved}),
        )
        .await
    }
    #[tool(description = "Read paged page change history, most recent first.")]
    async fn page_history(&self, Parameters(p): Parameters<History>) -> CallToolResult {
        self.call(
            p.workspace_id,
            "page_history",
            json!({"page_id":p.page_id,"before":p.before,"limit":p.limit}),
        )
        .await
    }
    #[tool(description = "Get connection status and participants for a page.")]
    async fn status(&self, Parameters(p): Parameters<Scope>) -> CallToolResult {
        self.call(p.workspace_id, "status", json!({"page_id":p.page_id}))
            .await
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::env::var_os("MOSS_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join("Library/Application Support/Moss")
        });
    let initial = connect(&data).await.ok();
    let bridge = Bridge::new(
        data,
        initial,
        std::env::var("MOSS_AGENT_NAME").unwrap_or_else(|_| "Agent".into()),
    );
    let service = bridge.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixListener;

    #[tokio::test]
    async fn cancelled_call_evicts_socket_so_next_call_gets_its_own_response() {
        let root =
            PathBuf::from("/tmp").join(format!("mcp-cancel-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("mcp")).unwrap();
        std::fs::write(root.join("mcp/token"), "secret").unwrap();
        let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let mut line = String::new();
            std::io::BufReader::new(first.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let req1: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req1.args["query"], "slow");
            std::thread::sleep(Duration::from_millis(80));
            let _ = writeln!(
                first,
                "{}",
                serde_json::to_string(&Response::ok(json!({"query":"slow"}))).unwrap()
            );

            let (mut second, _) = listener.accept().unwrap();
            line.clear();
            std::io::BufReader::new(second.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let req2: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req2.args["query"], "fast");
            writeln!(
                second,
                "{}",
                serde_json::to_string(&Response::ok(json!({"query":"fast"}))).unwrap()
            )
            .unwrap();
        });

        let initial = connect(&root).await.ok();
        let bridge = Bridge::new(root.clone(), initial, "Agent".into());
        let cancelled = tokio::time::timeout(
            Duration::from_millis(20),
            bridge.send("w".into(), "find_pages", json!({"query": "slow"})),
        )
        .await;
        assert!(cancelled.is_err());

        let next = bridge
            .send("w".into(), "find_pages", json!({"query": "fast"}))
            .await
            .unwrap();
        assert!(next.ok);
        assert_eq!(next.result["query"], "fast");

        server.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn oversized_request_does_not_drop_healthy_connection() {
        let root =
            PathBuf::from("/tmp").join(format!("mcp-limit-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join("mcp")).unwrap();
        std::fs::write(root.join("mcp/token"), "secret").unwrap();
        let listener = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req.method, "list_workspaces");
            writeln!(
                stream,
                "{}",
                serde_json::to_string(&Response::ok(json!({"workspaces":[]}))).unwrap()
            )
            .unwrap();
        });

        let initial = connect(&root).await.ok();
        let bridge = Bridge::new(root.clone(), initial, "Agent".into());
        let oversized = "x".repeat(MAX_MESSAGE);
        let err = bridge
            .send("w".into(), "find_pages", json!({"query": oversized}))
            .await
            .unwrap_err();
        assert!(err.contains("exceeds"));

        // Connection is still cached and healthy for the next call on the same accepted stream.
        let ok = bridge
            .send(String::new(), "list_workspaces", json!({}))
            .await
            .unwrap();
        assert!(ok.ok);

        server.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
