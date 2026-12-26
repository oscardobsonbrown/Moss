//! App-owned MCP bridge. All workspace operations run on their owning Rune state.
use crate::state::State;
use moss_mcp::{MAX_MESSAGE, Request, Response};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const MAX_CONNECTIONS: usize = 64;
const IDLE_READ_TIMEOUT: Duration = Duration::from_secs(120);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

struct PresenceEntry {
    connection_id: usize,
    workspace: String,
    page: String,
    actor_name: String,
}

type Handles = Arc<Mutex<BTreeMap<String, rune::AppHandle<State>>>>;
type Presence = Arc<Mutex<HashMap<String, PresenceEntry>>>;
type Connections = Arc<Mutex<HashMap<usize, UnixStream>>>;
unsafe extern "C" {
    fn geteuid() -> u32;
    fn flock(fd: i32, operation: i32) -> i32;
}
fn uid() -> u32 {
    unsafe { geteuid() }
}

pub struct LocalService {
    stop: Arc<AtomicBool>,
    socket: PathBuf,
    inode: u64,
    connections: Connections,
    thread: Option<thread::JoinHandle<()>>,
    _lock: File,
}
impl Drop for LocalService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        for stream in self.connections.lock().unwrap().values() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if fs::symlink_metadata(&self.socket)
            .is_ok_and(|m| m.file_type().is_socket() && m.uid() == uid() && m.ino() == self.inode)
        {
            let _ = fs::remove_file(&self.socket);
        }
    }
}

fn prepare(path: &Path) -> io::Result<(PathBuf, String)> {
    let dir = path.join("mcp");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.file_type().is_dir() || meta.uid() != uid() || meta.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Moss MCP directory must be owned by you and private",
        ));
    }
    let token_path = dir.join("token");
    let token = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&token_path)
    {
        Ok(mut f) => {
            let token = format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            );
            f.write_all(token.as_bytes())?;
            f.sync_all()?;
            token
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(&token_path)?;
            if !meta.file_type().is_file()
                || meta.uid() != uid()
                || meta.permissions().mode() & 0o077 != 0
                || meta.len() != 64
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Moss MCP token must be an owner-only file",
                ));
            }
            fs::read_to_string(&token_path)?
        }
        Err(e) => return Err(e),
    };
    Ok((dir.join("service.sock"), token))
}

pub fn start(data_dir: &Path, handles: Handles) -> io::Result<LocalService> {
    let (socket, token) = prepare(data_dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .open(data_dir.join("mcp/service.lock"))?;
    let metadata = lock.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid() || metadata.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Moss MCP lock must be an owner-only file",
        ));
    }
    if unsafe { flock(lock.as_raw_fd(), 2 | 4) } != 0 {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "Moss local service is already running",
        ));
    }
    if let Ok(meta) = fs::symlink_metadata(&socket) {
        if !meta.file_type().is_socket() || meta.uid() != uid() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Unexpected Moss MCP socket path",
            ));
        }
        match UnixStream::connect(&socket) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "Moss local service is already running",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(&socket)?,
            Err(e) => return Err(e),
        }
    }
    let listener = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    let inode = fs::symlink_metadata(&socket)?.ino();
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let presence: Presence = Arc::new(Mutex::new(HashMap::new()));
    let connections = Arc::new(AtomicUsize::new(0));
    let open: Connections = Arc::new(Mutex::new(HashMap::new()));
    let open_thread = open.clone();
    let next_id = Arc::new(AtomicUsize::new(0));
    let thread = thread::spawn(move || {
        while !done.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    if connections.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                        connections.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    }
                    let id = next_id.fetch_add(1, Ordering::Relaxed);
                    let Ok(copy) = stream.try_clone() else {
                        connections.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    };
                    open_thread.lock().unwrap().insert(id, copy);
                    let (token, handles, presence, connections, open, stop) = (
                        token.clone(),
                        handles.clone(),
                        presence.clone(),
                        connections.clone(),
                        open_thread.clone(),
                        done.clone(),
                    );
                    thread::spawn(move || {
                        handle_client(id, stream, &token, &handles, &presence, &stop);
                        open.lock().unwrap().remove(&id);
                        connections.fetch_sub(1, Ordering::AcqRel);
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
    Ok(LocalService {
        stop,
        socket,
        inode,
        connections: open,
        thread: Some(thread),
        _lock: lock,
    })
}

fn encode_response(response: &Response) -> Option<Vec<u8>> {
    let mut data = match serde_json::to_vec(response) {
        Ok(data) if data.len() < MAX_MESSAGE => data,
        Ok(_) => {
            serde_json::to_vec(&Response::error("Response exceeds the local service limit")).ok()?
        }
        Err(_) => return None,
    };
    data.push(b'\n');
    Some(data)
}

fn clear_presence(handles: &Handles, presence: &Presence, connection_id: usize, session_id: &str) {
    let removed = {
        let mut map = presence.lock().unwrap();
        if map
            .get(session_id)
            .is_some_and(|entry| entry.connection_id == connection_id)
        {
            map.remove(session_id)
        } else {
            None
        }
    };
    if let Some(entry) = removed {
        set_presence(handles, presence, &entry.workspace, &entry.page);
    }
}

fn handle_client(
    connection_id: usize,
    stream: UnixStream,
    token: &str,
    handles: &Handles,
    presence: &Presence,
    stop: &Arc<AtomicBool>,
) {
    handle_client_with_timeout(
        connection_id,
        stream,
        token,
        handles,
        presence,
        stop,
        IDLE_READ_TIMEOUT,
    );
}

fn handle_client_with_timeout(
    connection_id: usize,
    mut stream: UnixStream,
    token: &str,
    handles: &Handles,
    presence: &Presence,
    stop: &Arc<AtomicBool>,
    idle_read_timeout: Duration,
) {
    let _ = stream.set_read_timeout(Some(idle_read_timeout));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader);
    let mut session: Option<String> = None;
    loop {
        let mut bytes = Vec::new();
        let result = reader
            .by_ref()
            .take((MAX_MESSAGE + 1) as u64)
            .read_until(b'\n', &mut bytes);
        match result {
            Ok(0) => break,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if stop.load(Ordering::Acquire) || !bytes.is_empty() {
                    break;
                }
                if let Some(session_id) = session.as_deref() {
                    clear_presence(handles, presence, connection_id, session_id);
                }
                continue;
            }
            Err(_) => break,
        }
        if bytes.len() > MAX_MESSAGE || !bytes.ends_with(b"\n") {
            break;
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        let request: Request = match serde_json::from_slice(&bytes) {
            Ok(r) => r,
            Err(_) => break,
        };
        if request.token != token
            || request.session_id.len() > 128
            || request.session_id.is_empty()
            || request.actor_name.trim().is_empty()
            || request.actor_name.len() > 256
            || session.as_ref().is_some_and(|id| id != &request.session_id)
        {
            break;
        }
        session = Some(request.session_id.clone());
        let workspace = request.workspace_id.clone();
        let page = request
            .args
            .get("page_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let name = request.actor_name.clone();
        let session_id = request.session_id.clone();
        let response = dispatch(request, handles, presence, stop);
        if response.ok && !page.is_empty() {
            let old = presence.lock().unwrap().insert(
                session_id,
                PresenceEntry {
                    connection_id,
                    workspace: workspace.clone(),
                    page: page.clone(),
                    actor_name: name,
                },
            );
            set_presence(handles, presence, &workspace, &page);
            if let Some(old_entry) =
                old.filter(|entry| entry.workspace != workspace || entry.page != page)
            {
                set_presence(handles, presence, &old_entry.workspace, &old_entry.page);
            }
        }
        let Some(data) = encode_response(&response) else {
            break;
        };
        if stream.write_all(&data).is_err() {
            break;
        }
    }
    if let Some(session_id) = session.as_deref() {
        clear_presence(handles, presence, connection_id, session_id);
    }
}

fn set_presence(handles: &Handles, presence: &Presence, workspace: &str, page: &str) {
    let handle = { handles.lock().unwrap().get(workspace).cloned() };
    if let Some(handle) = handle {
        let page = page.to_owned();
        let workspace = workspace.to_owned();
        let presence = presence.clone();
        handle.update(move |s, _| {
            let presence = presence.lock().unwrap();
            s.collaboration_live = presence.values().any(|entry| entry.workspace == workspace);
            let agents = presence
                .iter()
                .filter(|(_, entry)| entry.workspace == workspace && entry.page == page)
                .map(|(id, entry)| (id.clone(), entry.actor_name.clone()))
                .collect();
            s.set_agent_presence(&page, agents);
        });
    }
}

fn dispatch(
    request: Request,
    handles: &Handles,
    presence: &Presence,
    stop: &Arc<AtomicBool>,
) -> Response {
    if request.method == "list_workspaces" {
        let selected: Vec<_> = handles.lock().unwrap().values().cloned().collect();
        let count = selected.len();
        let (send, recv) = mpsc::channel();
        for handle in selected {
            let send = send.clone();
            handle.update(move |s, _| {
                let _ = send.send(s.workspace.clone());
            });
        }
        drop(send);
        let mut workspaces = Vec::with_capacity(count);
        for _ in 0..count {
            match recv.recv_timeout(Duration::from_secs(10)) {
                Ok(workspace) => workspaces.push(workspace),
                Err(_) => return Response::error("Moss did not return all workspaces"),
            }
        }
        return Response::ok(json!({"workspaces":workspaces}));
    }
    let handle = { handles.lock().unwrap().get(&request.workspace_id).cloned() };
    let Some(handle) = handle else {
        return Response::error("Workspace is unavailable in this Moss session");
    };
    let preloaded = preload_request_image(&request);
    let (send, recv) = mpsc::sync_channel(1);
    let presence = presence.clone();
    let stop = stop.clone();
    handle.update(move |state, _tx| {
        let result = if stop.load(Ordering::Acquire) {
            Response::error("Moss local service stopped")
        } else {
            process_with_preloaded(state, &request, &presence, &preloaded)
        };
        let _ = send.send(result);
    });
    recv.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| {
            Response::error("Moss did not respond; the operation outcome is unknown")
        })
}

enum PreloadedImage {
    None,
    Cover(String, Result<moss_core::ValidatedImage, String>),
    Icon(String, Result<moss_core::ValidatedImage, String>),
}

fn preload_request_image(request: &Request) -> PreloadedImage {
    match request.method.as_str() {
        "set_page_cover" => {
            if request.args.get("kind").and_then(Value::as_str) == Some("image")
                && let Some(path) = request.args.get("file_path").and_then(Value::as_str)
            {
                return PreloadedImage::Cover(
                    path.to_owned(),
                    moss_core::ValidatedImage::from_file(Path::new(path)),
                );
            }
            PreloadedImage::None
        }
        "set_page_icon" => {
            if let Some(path) = request.args.get("file_path").and_then(Value::as_str) {
                return PreloadedImage::Icon(
                    path.to_owned(),
                    moss_core::prepare_icon_image_from_file(Path::new(path)),
                );
            }
            PreloadedImage::None
        }
        _ => PreloadedImage::None,
    }
}

fn within_subtree(store: &moss_core::Store, page_id: &str, root: &str) -> Result<bool, String> {
    let mut current = Some(page_id.to_owned());
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = current {
        if id == root {
            return Ok(true);
        }
        if !seen.insert(id.clone()) {
            return Err("Page hierarchy has a cycle".into());
        }
        current = store
            .get_page(&id)
            .map_err(|e| e.to_string())?
            .ok_or("Page in hierarchy is missing")?
            .parent_id;
    }
    Ok(false)
}

const MAX_APPEND_BLOCKS: usize = 200;
const MAX_BLOCK_DEPTH: u32 = 6;
const DEFAULT_READ_RECORDS_LIMIT: u32 = 200;
const MAX_READ_RECORDS_LIMIT: u32 = 500;

fn parse_property_kind(raw: &str) -> Result<moss_core::PropertyKind, String> {
    match raw {
        "text" => Ok(moss_core::PropertyKind::Text),
        "number" => Ok(moss_core::PropertyKind::Number),
        "date" => Ok(moss_core::PropertyKind::Date),
        "select" => Ok(moss_core::PropertyKind::Select),
        "multi_select" => Ok(moss_core::PropertyKind::MultiSelect),
        "status" => Ok(moss_core::PropertyKind::Status),
        "checkbox" => Ok(moss_core::PropertyKind::Checkbox),
        "url" => Ok(moss_core::PropertyKind::Url),
        "email" => Ok(moss_core::PropertyKind::Email),
        "phone" => Ok(moss_core::PropertyKind::Phone),
        "place" => Ok(moss_core::PropertyKind::Place),
        "title" => Err(
            "Title property is created automatically; use title_property_name to customize it"
                .into(),
        ),
        other => Err(format!(
            "Unsupported property kind '{other}'; supported kinds are text, number, date, select, multi_select, status, checkbox, url, email, phone, place"
        )),
    }
}

fn parse_options_arg(value: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or("Options must be an array of strings")?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .as_str()
            .ok_or("Options must be an array of strings")?
            .trim();
        if name.is_empty() {
            return Err("Option name cannot be empty".into());
        }
        if !seen.insert(name.to_owned()) {
            return Err("Option names must be unique".into());
        }
        out.push(name.to_owned());
    }
    Ok(out)
}

fn build_property_spec(spec: &Value) -> Result<moss_core::Property, String> {
    let obj = spec
        .as_object()
        .ok_or("Each property definition must be an object")?;
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .ok_or("Missing property name")?
        .trim();
    if name.is_empty() {
        return Err("Property name cannot be empty".into());
    }
    let kind_raw = obj
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("Missing property kind")?;
    let kind = parse_property_kind(kind_raw)?;
    let options = parse_options_arg(obj.get("options"))?;
    if !options.is_empty()
        && !matches!(
            kind,
            moss_core::PropertyKind::Select | moss_core::PropertyKind::MultiSelect
        )
    {
        return Err("Only select and multi_select properties accept initial options".into());
    }
    let id = moss_core::new_id();
    let config = match kind {
        moss_core::PropertyKind::Select | moss_core::PropertyKind::MultiSelect => {
            let colored: Vec<Value> = options
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    json!({
                        "name": option,
                        "color": moss_core::auto_option_color(&id, index),
                    })
                })
                .collect();
            json!({"options": colored})
        }
        moss_core::PropertyKind::Status => {
            json!({"options": ["Not started", "In progress", "Done"]})
        }
        _ => json!({}),
    };
    Ok(moss_core::Property {
        id,
        name: name.to_owned(),
        kind,
        config,
    })
}

fn is_valid_date_str(raw: &str) -> bool {
    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").is_ok()
        || chrono::DateTime::parse_from_rfc3339(raw).is_ok()
        || chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f").is_ok()
        || chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M").is_ok()
}

fn validate_date_value(value: &Value) -> Result<(), String> {
    match value {
        Value::String(s) if is_valid_date_str(s) => Ok(()),
        Value::Object(map) => {
            let start = map
                .get("start")
                .and_then(Value::as_str)
                .ok_or("Date object must include a valid 'start' date string")?;
            if !is_valid_date_str(start) {
                return Err(format!("Invalid date start value '{start}'"));
            }
            if let Some(end_val) = map.get("end").filter(|v| !v.is_null()) {
                let end = end_val
                    .as_str()
                    .ok_or("Date 'end' must be a valid date string")?;
                if !is_valid_date_str(end) {
                    return Err(format!("Invalid date end value '{end}'"));
                }
            }
            Ok(())
        }
        _ => Err(
            "Date value must be an ISO date string (YYYY-MM-DD or RFC3339) or an object with 'start'"
                .into(),
        ),
    }
}

fn property_has_option(property: &moss_core::Property, target: &str) -> bool {
    property
        .config
        .get("options")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|entry| moss_core::option_name(entry) == Some(target))
        })
}

fn normalize_record_values(
    db: &moss_core::Database,
    raw: Option<&Value>,
) -> Result<(BTreeMap<String, Value>, Vec<(String, String)>), String> {
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok((BTreeMap::new(), Vec::new()));
    };
    let map = raw
        .as_object()
        .ok_or("Record values must be a JSON object mapping property_id to value")?;
    let mut normalized = BTreeMap::new();
    let mut missing_options: Vec<(String, String)> = Vec::new();
    for (property_id, value) in map {
        let property = db
            .properties
            .iter()
            .find(|p| p.id == *property_id)
            .ok_or_else(|| format!("Unknown property_id '{property_id}'"))?;
        if property.kind == moss_core::PropertyKind::Title {
            return Err("Set the record title using the 'title' parameter, not in 'values'".into());
        }
        if matches!(
            property.kind,
            moss_core::PropertyKind::Formula
                | moss_core::PropertyKind::Rollup
                | moss_core::PropertyKind::CreatedTime
                | moss_core::PropertyKind::EditedTime
                | moss_core::PropertyKind::UniqueId
                | moss_core::PropertyKind::Button
        ) {
            return Err(format!(
                "Property '{}' is computed or read-only and cannot be set directly",
                property.name
            ));
        }
        if value.is_null() {
            continue;
        }
        match property.kind {
            moss_core::PropertyKind::Text
            | moss_core::PropertyKind::Url
            | moss_core::PropertyKind::Email
            | moss_core::PropertyKind::Phone => {
                if !value.is_string() {
                    return Err(format!(
                        "Property '{}' expects a string value",
                        property.name
                    ));
                }
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Number => {
                if !value.is_number() {
                    return Err(format!(
                        "Property '{}' expects a number value",
                        property.name
                    ));
                }
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Checkbox => {
                if !value.is_boolean() {
                    return Err(format!(
                        "Property '{}' expects a boolean value",
                        property.name
                    ));
                }
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Date => {
                validate_date_value(value)?;
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Select | moss_core::PropertyKind::Status => {
                let option = value
                    .as_str()
                    .ok_or_else(|| format!("Property '{}' expects a string value", property.name))?
                    .trim();
                if option.is_empty() {
                    continue;
                }
                if !property_has_option(property, option) {
                    missing_options.push((property_id.clone(), option.to_owned()));
                }
                normalized.insert(property_id.clone(), Value::String(option.to_owned()));
            }
            moss_core::PropertyKind::MultiSelect => {
                let items = value.as_array().ok_or_else(|| {
                    format!(
                        "Property '{}' expects an array of tag strings",
                        property.name
                    )
                })?;
                let mut seen = std::collections::HashSet::new();
                let mut tags = Vec::with_capacity(items.len());
                for item in items {
                    let tag = item
                        .as_str()
                        .ok_or_else(|| {
                            format!(
                                "Property '{}' expects an array of tag strings",
                                property.name
                            )
                        })?
                        .trim();
                    if tag.is_empty() {
                        return Err(format!(
                            "Property '{}' cannot contain an empty tag",
                            property.name
                        ));
                    }
                    if seen.insert(tag.to_owned()) {
                        if !property_has_option(property, tag) {
                            missing_options.push((property_id.clone(), tag.to_owned()));
                        }
                        tags.push(Value::String(tag.to_owned()));
                    }
                }
                if !tags.is_empty() {
                    normalized.insert(property_id.clone(), Value::Array(tags));
                }
            }
            moss_core::PropertyKind::Relation => {
                let items = value.as_array().ok_or_else(|| {
                    format!(
                        "Property '{}' expects an array of record IDs",
                        property.name
                    )
                })?;
                if !items.iter().all(Value::is_string) {
                    return Err(format!(
                        "Property '{}' expects an array of record ID strings",
                        property.name
                    ));
                }
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Place => {
                if !value.is_object() {
                    return Err(format!(
                        "Property '{}' expects a place object",
                        property.name
                    ));
                }
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Person | moss_core::PropertyKind::Files => {
                normalized.insert(property_id.clone(), value.clone());
            }
            moss_core::PropertyKind::Title
            | moss_core::PropertyKind::Formula
            | moss_core::PropertyKind::Rollup
            | moss_core::PropertyKind::CreatedTime
            | moss_core::PropertyKind::EditedTime
            | moss_core::PropertyKind::UniqueId
            | moss_core::PropertyKind::Button => unreachable!(),
        }
    }
    Ok((normalized, missing_options))
}

fn parse_block_kind(raw: &str) -> Result<moss_core::BlockKind, String> {
    match raw {
        "paragraph" => Ok(moss_core::BlockKind::Paragraph),
        "heading1" => Ok(moss_core::BlockKind::Heading1),
        "heading2" => Ok(moss_core::BlockKind::Heading2),
        "heading3" => Ok(moss_core::BlockKind::Heading3),
        "bulleted_list" => Ok(moss_core::BlockKind::BulletedList),
        "numbered_list" => Ok(moss_core::BlockKind::NumberedList),
        "todo" => Ok(moss_core::BlockKind::Todo),
        "toggle" => Ok(moss_core::BlockKind::Toggle),
        "quote" => Ok(moss_core::BlockKind::Quote),
        "callout" => Ok(moss_core::BlockKind::Callout),
        "code" => Ok(moss_core::BlockKind::Code),
        "divider" => Ok(moss_core::BlockKind::Divider),
        "child_page" => Ok(moss_core::BlockKind::ChildPage),
        "bookmark" => Ok(moss_core::BlockKind::Bookmark),
        other => Err(format!(
            "Unsupported block kind '{other}'; supported kinds are paragraph, heading1, heading2, heading3, bulleted_list, numbered_list, todo, toggle, quote, callout, code, divider, child_page, bookmark"
        )),
    }
}

fn build_appended_block(
    store: &moss_core::Store,
    workspace: &str,
    page_id: &str,
    spec: &Value,
) -> Result<moss_core::Block, String> {
    let obj = spec.as_object().ok_or("Each block must be an object")?;
    let kind = parse_block_kind(
        obj.get("kind")
            .and_then(Value::as_str)
            .ok_or("Missing block kind")?,
    )?;
    let depth = match obj.get("depth").filter(|v| !v.is_null()) {
        Some(val) => {
            let d = val
                .as_u64()
                .ok_or("Block depth must be a non-negative integer")?;
            if d > u64::from(MAX_BLOCK_DEPTH) {
                return Err(format!("Block depth cannot exceed {MAX_BLOCK_DEPTH}"));
            }
            d as u32
        }
        None => 0,
    };
    if depth > 0 && !crate::ui::editor_layout::is_indentable_kind(kind) {
        return Err("Only indentable text and list blocks can have non-zero depth".into());
    }
    let checked = match obj.get("checked").filter(|v| !v.is_null()) {
        Some(val) => val.as_bool().ok_or("Block 'checked' must be a boolean")?,
        None => false,
    };
    if checked && kind != moss_core::BlockKind::Todo {
        return Err("Only 'todo' blocks can set checked=true".into());
    }
    let text = match obj.get("text").filter(|v| !v.is_null()) {
        Some(val) => val.as_str().ok_or("Block 'text' must be a string")?,
        None => "",
    };
    let mut block = moss_core::Block {
        id: moss_core::new_id(),
        page_id: page_id.to_owned(),
        kind,
        text: String::new(),
        checked,
        depth,
        sort_order: 0,
        config: Value::Null,
    };
    match kind {
        moss_core::BlockKind::Divider => {
            if !text.is_empty() {
                return Err("Divider blocks cannot contain text".into());
            }
        }
        moss_core::BlockKind::ChildPage => {
            let target_id = obj
                .get("page_id")
                .and_then(Value::as_str)
                .ok_or("child_page block requires a target 'page_id'")?;
            if target_id == page_id {
                return Err("A page cannot embed a child_page link to itself".into());
            }
            let target = store
                .get_page(target_id)
                .map_err(|e| e.to_string())?
                .ok_or("Linked target page not found")?;
            if target.workspace_id != workspace || target.deleted_at.is_some() {
                return Err("Linked target page is unavailable".into());
            }
            block.config = json!({"page_id": target.id});
        }
        moss_core::BlockKind::Bookmark => {
            let url = obj
                .get("url")
                .and_then(Value::as_str)
                .ok_or("bookmark block requires a 'url'")?
                .trim();
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err("bookmark 'url' must start with http:// or https://".into());
            }
            block.config = json!({"url": url});
        }
        _ => {
            block.config = json!({});
            let edit = rune::TextEdit::new(text).rich();
            crate::rich_text::save(&mut block, &edit);
        }
    }
    Ok(block)
}

#[cfg(test)]
fn process(s: &mut State, request: &Request, presence: &Presence) -> Response {
    process_with_preloaded(s, request, presence, &PreloadedImage::None)
}

fn process_with_preloaded(
    s: &mut State,
    request: &Request,
    presence: &Presence,
    preloaded: &PreloadedImage,
) -> Response {
    fn run(
        s: &mut State,
        request: &Request,
        presence: &Presence,
        preloaded: &PreloadedImage,
    ) -> Result<Value, String> {
        let workspace = &request.workspace_id;
        if s.workspace.id != *workspace {
            return Err("Workspace mismatch".into());
        }
        let args = &request.args;
        let field = |name: &str| {
            args.get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("Missing {name}"))
        };
        if request.method == "find_pages" {
            let query = field("query")?;
            if query.is_empty() {
                return Ok(
                    json!({"pages":s.store.page_suggestions(workspace,30).map_err(|e|e.to_string())?}),
                );
            }
            return Ok(
                json!({"hits":s.store.search(query,Some(workspace),50).map_err(|e|e.to_string())?}),
            );
        }
        if request.method == "list_trash" {
            return Ok(json!({"pages":s.store.list_trash(workspace).map_err(|e| e.to_string())?}));
        }
        if request.method == "create_page" {
            let title = field("title")?;
            let parent = args.get("parent_id").and_then(Value::as_str);
            if let Some(id) = parent {
                let page = s
                    .store
                    .get_page(id)
                    .map_err(|e| e.to_string())?
                    .ok_or("Parent page not found")?;
                if page.workspace_id != *workspace || page.deleted_at.is_some() {
                    return Err("Parent page is unavailable".into());
                }
            }
            let page = s
                .store
                .create_page(workspace, parent, title, "▤", moss_core::PageKind::Document)
                .map_err(|e| e.to_string())?;
            if let Some(parent) = parent {
                s.keep_draft_for_page(parent);
                s.refresh_child_pages(parent);
            }
            s.refresh_pages();
            return Ok(json!({"page":page}));
        }
        if request.method == "create_database" {
            let title = field("title")?;
            let parent = match args.get("parent_id") {
                None | Some(Value::Null) => None,
                Some(Value::String(id)) => Some(id.as_str()),
                Some(_) => return Err("parent_id must be a string or null".into()),
            };
            if let Some(id) = parent {
                let parent_page = s
                    .store
                    .get_page(id)
                    .map_err(|e| e.to_string())?
                    .ok_or("Parent page not found")?;
                if parent_page.workspace_id != *workspace || parent_page.deleted_at.is_some() {
                    return Err("Parent page is unavailable".into());
                }
            }
            let title_property_name = match args.get("title_property_name") {
                None | Some(Value::Null) => "Name".to_owned(),
                Some(Value::String(name)) => {
                    let trimmed = name.trim();
                    if trimmed.is_empty() {
                        return Err("title_property_name cannot be empty".into());
                    }
                    trimmed.to_owned()
                }
                Some(_) => return Err("title_property_name must be a string".into()),
            };
            let mut properties = vec![moss_core::Property {
                id: moss_core::new_id(),
                name: title_property_name,
                kind: moss_core::PropertyKind::Title,
                config: json!({}),
            }];
            if let Some(specs) = args.get("properties").filter(|v| !v.is_null()) {
                let items = specs
                    .as_array()
                    .ok_or("properties must be an array of property definitions")?;
                for spec in items {
                    properties.push(build_property_spec(spec)?);
                }
            }
            let db_name = if title.trim().is_empty() {
                "Untitled database".to_owned()
            } else {
                title.to_owned()
            };
            let definition = moss_core::Database {
                id: moss_core::new_id(),
                page_id: String::new(),
                name: db_name,
                properties,
                views: vec![moss_core::DatabaseView {
                    id: moss_core::new_id(),
                    name: "Table".into(),
                    kind: moss_core::ViewKind::Table,
                    query: moss_core::RecordQuery::default(),
                    config: json!({}),
                }],
            };
            let page = s
                .store
                .create_database_page(workspace, parent, title, "▦", definition)
                .map_err(|e| e.to_string())?;
            let database = s
                .store
                .get_database_by_page(&page.id)
                .map_err(|e| e.to_string())?
                .ok_or("Database missing after creation")?;
            if let Some(parent) = parent {
                s.keep_draft_for_page(parent);
                s.refresh_child_pages(parent);
            }
            s.refresh_pages();
            return Ok(json!({"page": page, "database": database}));
        }
        let page_id = field("page_id")?;
        let mut page = s
            .store
            .get_page(page_id)
            .map_err(|e| e.to_string())?
            .ok_or("Page not found")?;
        if page.workspace_id != *workspace
            || (page.deleted_at.is_some() && request.method != "restore_page")
        {
            return Err("Page is unavailable".into());
        }
        let actor = moss_core::history::HistoryActor {
            id: request.session_id.clone(),
            name: request.actor_name.clone(),
            kind: "agent".into(),
        };
        let needs_actor = matches!(
            request.method.as_str(),
            "edit_block"
                | "append_blocks"
                | "edit_cell"
                | "create_record"
                | "add_property"
                | "add_property_option"
                | "move_page"
                | "create_comment"
                | "reply_comment"
                | "resolve_comment"
                | "rename_page"
                | "set_page_cover"
                | "set_page_icon"
                | "trash_page"
                | "restore_page"
        );
        if needs_actor {
            s.store
                .set_history_actor(Some(actor))
                .map_err(|e| e.to_string())?;
        }
        let result = (|| -> Result<Value, String> {
            match request.method.as_str() {
                "rename_page" => {
                    if s.tabs
                        .iter()
                        .filter(|tab| tab.page.id == page_id)
                        .any(|tab| {
                            tab.dirty_title || tab.title.focused || tab.title.preedit.is_some()
                        })
                        || s.record_peek
                            .as_ref()
                            .filter(|peek| peek.page.id == page_id)
                            .is_some_and(|peek| {
                                peek.dirty_title
                                    || peek.title.focused
                                    || peek.title.preedit.is_some()
                            })
                        || s.sidebar_page_menu
                            .as_ref()
                            .is_some_and(|menu| menu.page.id == page_id && menu.renaming)
                    {
                        return Err("The page title is being edited in Moss".into());
                    }
                    let updated = s
                        .store
                        .rename_page_if_unchanged(
                            page_id,
                            field("expected_title")?,
                            field("title")?,
                        )
                        .map_err(|e| e.to_string())?;
                    for tab in s.tabs.iter_mut().filter(|tab| tab.page.id == page_id) {
                        tab.title.replace_text(&updated.title);
                        tab.page = updated.clone();
                    }
                    if let Some(peek) = s
                        .record_peek
                        .as_mut()
                        .filter(|peek| peek.page.id == page_id)
                    {
                        peek.title.replace_text(&updated.title);
                        peek.page = updated.clone();
                    }
                    s.keep_draft_for_page(page_id);
                    s.update_child_page(&updated);
                    s.refresh_pages();
                    Ok(json!({"page":updated}))
                }
                "set_page_cover" => {
                    if s.page_cover
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.page_id == page_id)
                    {
                        return Err(
                            "The page cover is being edited in Moss; retry after closing the cover editor"
                                .into(),
                        );
                    }
                    let expected = match args.get("expected_cover") {
                        None | Some(Value::Null) => page.cover.clone(),
                        Some(val) if val.get("kind").and_then(Value::as_str) == Some("none") => {
                            None
                        }
                        Some(val) => {
                            let parsed: moss_core::PageCover = serde_json::from_value(val.clone())
                                .map_err(|e| format!("Invalid expected_cover: {e}"))?;
                            Some(parsed)
                        }
                    };
                    if page.cover != expected {
                        return Err("Cover changed; read the page again".into());
                    }
                    let kind = field("kind")?;
                    let has_field = |name: &str| args.get(name).is_some_and(|v| !v.is_null());
                    if kind != "image"
                        && (has_field("file_path")
                            || has_field("position")
                            || has_field("position_x")
                            || has_field("fit"))
                    {
                        return Err(
                            "Only 'image' covers accept 'file_path', 'position', 'position_x', or 'fit'"
                                .into(),
                        );
                    }
                    if kind != "color" && has_field("color") {
                        return Err("Only 'color' covers accept 'color'".into());
                    }
                    if kind != "gradient" && (has_field("start") || has_field("end")) {
                        return Err("Only 'gradient' covers accept 'start' or 'end'".into());
                    }
                    let (next_cover, asset_digest) = match kind {
                        "none" => (None, None),
                        "color" => {
                            let color = field("color")?.trim().to_ascii_lowercase();
                            (Some(moss_core::PageCover::Color { color }), None)
                        }
                        "gradient" => {
                            let start = field("start")?.trim().to_ascii_lowercase();
                            let end = field("end")?.trim().to_ascii_lowercase();
                            (Some(moss_core::PageCover::Gradient { start, end }), None)
                        }
                        "image" => {
                            let parse_unit = |name: &str| -> Result<Option<f32>, String> {
                                match args.get(name) {
                                    None | Some(Value::Null) => Ok(None),
                                    Some(val) => {
                                        let pos = val.as_f64().ok_or_else(|| {
                                            format!(
                                                "Cover '{name}' must be a number between 0.0 and 1.0"
                                            )
                                        })?;
                                        if !pos.is_finite() || !(0.0..=1.0).contains(&pos) {
                                            return Err(format!(
                                                "Cover '{name}' must be between 0.0 and 1.0"
                                            ));
                                        }
                                        Ok(Some(pos as f32))
                                    }
                                }
                            };
                            let parsed_position = parse_unit("position")?;
                            let parsed_position_x = parse_unit("position_x")?;
                            let parsed_fit = match args.get("fit") {
                                None | Some(Value::Null) => None,
                                Some(val) => {
                                    let raw = val.as_str().ok_or(
                                        "Cover 'fit' must be 'cover', 'contain', or 'fill'",
                                    )?;
                                    Some(match raw {
                                        "cover" => moss_core::CoverFit::Cover,
                                        "contain" => moss_core::CoverFit::Contain,
                                        "fill" => moss_core::CoverFit::Fill,
                                        other => {
                                            return Err(format!(
                                                "Unsupported cover fit '{other}'; expected 'cover', 'contain', or 'fill'"
                                            ));
                                        }
                                    })
                                }
                            };
                            let file_path = match args.get("file_path") {
                                None | Some(Value::Null) => None,
                                Some(Value::String(s)) if !s.trim().is_empty() => Some(s.as_str()),
                                Some(_) => {
                                    return Err(
                                        "Cover 'file_path' must be a non-empty string".into()
                                    );
                                }
                            };
                            let (digest, default_pos, default_pos_x, default_fit) =
                                if let Some(path) = file_path {
                                    let validated = match preloaded {
                                        PreloadedImage::Cover(loaded_path, result)
                                            if loaded_path == path =>
                                        {
                                            result.clone()?
                                        }
                                        _ => moss_core::ValidatedImage::from_file(Path::new(path))?,
                                    };
                                    let digest = s
                                        .store
                                        .store_validated_image(&validated)
                                        .map_err(|e| e.to_string())?;
                                    s.page_cover.image_errors.remove(&digest);
                                    (digest, 0.5_f32, 0.5_f32, moss_core::CoverFit::Cover)
                                } else if let Some(moss_core::PageCover::Image {
                                    asset,
                                    position,
                                    position_x,
                                    fit,
                                }) = &page.cover
                                {
                                    (asset.clone(), *position, *position_x, *fit)
                                } else {
                                    return Err(
                                    "Cover 'file_path' is required when setting a new image cover"
                                        .into(),
                                );
                                };
                            (
                                Some(moss_core::PageCover::Image {
                                    asset: digest.clone(),
                                    position: parsed_position.unwrap_or(default_pos),
                                    position_x: parsed_position_x.unwrap_or(default_pos_x),
                                    fit: parsed_fit.unwrap_or(default_fit),
                                }),
                                Some(digest),
                            )
                        }
                        other => {
                            return Err(format!(
                                "Unsupported cover kind '{other}'; expected 'image', 'color', 'gradient', or 'none'"
                            ));
                        }
                    };
                    let updated = s
                        .store
                        .set_page_cover_if_unchanged(workspace, page_id, &expected, next_cover)
                        .map_err(|e| e.to_string())?;
                    for tab in &mut s.tabs {
                        if tab.page.id == updated.id {
                            tab.page.cover = updated.cover.clone();
                            tab.page.updated_at = updated.updated_at.clone();
                        }
                        for record in &tab.records {
                            if record.page_id.as_deref() == Some(updated.id.as_str()) {
                                if let Some(cover) = &updated.cover {
                                    tab.gallery_covers.insert(record.id.clone(), cover.clone());
                                } else {
                                    tab.gallery_covers.remove(&record.id);
                                }
                            }
                        }
                    }
                    if let Some(peek) = &mut s.record_peek
                        && peek.page.id == updated.id
                    {
                        peek.page.cover = updated.cover.clone();
                        peek.page.updated_at = updated.updated_at.clone();
                    }
                    s.keep_draft_for_page(page_id);
                    s.database_views.board.invalidate();
                    s.external_refresh_pending = true;
                    Ok(json!({"page": updated, "asset": asset_digest}))
                }
                "set_page_icon" => {
                    if s.page_icon_picker
                        .as_ref()
                        .is_some_and(|picker| picker.page_id == page_id)
                    {
                        return Err(
                            "The page icon is being edited in Moss; retry after closing the icon picker"
                                .into(),
                        );
                    }
                    let expected = match args.get("expected_icon") {
                        None | Some(Value::Null) => page.icon.as_str(),
                        Some(Value::String(expected)) => expected.as_str(),
                        Some(_) => return Err("expected_icon must be a string or null".into()),
                    };
                    if page.icon != expected {
                        return Err("Icon changed; read the page again".into());
                    }
                    let icon_arg = match args.get("icon") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(val)) => Some(val.as_str()),
                        Some(_) => return Err("icon must be a string or null".into()),
                    };
                    let file_path = match args.get("file_path") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(val)) => Some(val.as_str()),
                        Some(_) => return Err("file_path must be a string or null".into()),
                    };
                    let (new_icon, asset_digest) = match (icon_arg, file_path) {
                        (Some(_), Some(_)) => {
                            return Err("Provide either 'icon' or 'file_path', not both".into());
                        }
                        (None, None) => {
                            return Err(
                                "Provide 'icon' (emoji or empty string) or 'file_path'".into()
                            );
                        }
                        (Some(icon), None) => (
                            icon.to_owned(),
                            moss_core::custom_icon_asset(icon).map(str::to_owned),
                        ),
                        (None, Some(path)) => {
                            let prepared = match preloaded {
                                PreloadedImage::Icon(loaded_path, result)
                                    if loaded_path == path =>
                                {
                                    result.clone()?
                                }
                                _ => moss_core::prepare_icon_image_from_file(Path::new(path))?,
                            };
                            let digest = s
                                .store
                                .store_validated_image(&prepared)
                                .map_err(|e| e.to_string())?;
                            s.page_cover.image_errors.remove(&digest);
                            (moss_core::format_custom_icon(&digest), Some(digest))
                        }
                    };
                    let updated = s
                        .store
                        .set_page_icon_if_unchanged(workspace, page_id, expected, &new_icon)
                        .map_err(|e| e.to_string())?;
                    s.propagate_page_icon(updated.clone());
                    s.keep_draft_for_page(page_id);
                    s.database_views.board.invalidate();
                    s.database_views.calendar.invalidate();
                    s.refresh_pages();
                    s.external_refresh_pending = true;
                    Ok(json!({"page": updated, "asset": asset_digest}))
                }
                "trash_page" | "restore_page" => {
                    let expected: moss_core::Page = serde_json::from_value(
                        args.get("expected")
                            .cloned()
                            .ok_or("Missing expected page")?,
                    )
                    .map_err(|e| e.to_string())?;
                    if page != expected {
                        return Err("Page changed; read it again".into());
                    }
                    if page.kind == moss_core::PageKind::Record {
                        return Err("Manage record pages from their database".into());
                    }
                    if request.method == "trash_page" {
                        for tab in &s.tabs {
                            if within_subtree(&s.store, &tab.page.id, page_id)? {
                                return Err("Close the page and its open descendants before moving it to Trash".into());
                            }
                        }
                        if let Some(peek) = &s.record_peek {
                            if within_subtree(&s.store, &peek.page.id, page_id)? {
                                return Err(
                                    "Close the open record before moving its parent to Trash"
                                        .into(),
                                );
                            }
                        }
                        for draft in s.new_item_drafts.values() {
                            if let Some(draft_page) = &draft.page {
                                if within_subtree(&s.store, &draft_page.id, page_id)? {
                                    return Err(
                                        "Finish the page draft before moving it to Trash".into()
                                    );
                                }
                            }
                            if let Some(record) = &draft.record {
                                let database = s
                                    .store
                                    .get_database(&record.database_id)
                                    .map_err(|e| e.to_string())?
                                    .ok_or("Draft database is missing")?;
                                if within_subtree(&s.store, &database.page_id, page_id)? {
                                    return Err("Finish the record draft before moving its database to Trash".into());
                                }
                            }
                        }
                        let menu_in_subtree = match s.sidebar_page_menu.as_ref() {
                            Some(menu) => within_subtree(&s.store, &menu.page.id, page_id)?,
                            None => false,
                        };
                        if menu_in_subtree
                            && s.sidebar_page_menu
                                .as_ref()
                                .is_some_and(|menu| menu.renaming)
                        {
                            return Err(
                                "Finish editing the page name before moving it to Trash".into()
                            );
                        }
                        s.store.delete_page(page_id).map_err(|e| e.to_string())?;
                        if menu_in_subtree {
                            s.sidebar_page_menu = None;
                        }
                        if let Some(parent) = page.parent_id.as_deref() {
                            s.refresh_child_pages(parent);
                        }
                        s.refresh_pages();
                    } else {
                        if page.deleted_at.is_none() {
                            return Err("Page is not in Trash".into());
                        }
                        s.store.restore_page(page_id).map_err(|e| e.to_string())?;
                        if let Some(parent) = page.parent_id.as_deref() {
                            s.refresh_child_pages(parent);
                        }
                        s.refresh_pages();
                    }
                    if s.modal == Some(crate::state::Modal::Trash) {
                        s.trash = s.store.list_trash(workspace).map_err(|e| e.to_string())?;
                    }
                    let updated = s
                        .store
                        .get_page(page_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Page missing after operation")?;
                    Ok(json!({"page":updated}))
                }
                "read_page" => {
                    let stored_blocks = s.store.get_blocks(page_id).map_err(|e| e.to_string())?;
                    let mut blocks = stored_blocks.clone();
                    let mut has_draft = false;
                    let mut unsaved = false;
                    let mut editing = Vec::new();
                    let mut draft_title: Option<String> = None;
                    for tab in s.tabs.iter().filter(|t| t.page.id == page_id) {
                        unsaved |= tab.dirty_blocks
                            || tab.dirty_title
                            || tab.title.preedit.is_some()
                            || tab.blocks.iter().any(|b| b.edit.preedit.is_some());
                        if draft_title
                            .as_ref()
                            .is_some_and(|title| title != &tab.title.text)
                        {
                            return Err(
                                "Multiple open views have different titles; resolve their drafts"
                                    .into(),
                            );
                        }
                        draft_title = Some(tab.title.text.clone());
                        page.title = tab.title.text.clone();
                        if tab.title.focused || tab.title.preedit.is_some() {
                            editing.push(json!({"actor":"You","field":"title","selection":tab.title.range(),"composition":tab.title.preedit}));
                        }
                        let mut visible = Vec::new();
                        for item in &tab.blocks {
                            if item.edit.focused || item.edit.preedit.is_some() {
                                editing.push(json!({"actor":"You","block_id":item.block.id,"selection":item.edit.range(),"composition":item.edit.preedit}));
                            }
                            let mut block = item.block.clone();
                            let mut edit = item.edit.clone();
                            crate::rich_text::save(&mut block, &mut edit);
                            visible.push(block);
                        }
                        if has_draft && visible != blocks {
                            return Err("Multiple open views have different content; retry after resolving their drafts".into());
                        }
                        blocks = visible;
                        has_draft = true;
                    }
                    if let Some(peek) = s.record_peek.as_ref().filter(|p| p.page.id == page_id) {
                        unsaved |= peek.dirty_blocks
                            || peek.dirty_title
                            || peek.title.preedit.is_some()
                            || peek.blocks.iter().any(|b| b.edit.preedit.is_some());
                        if draft_title
                            .as_ref()
                            .is_some_and(|title| title != &peek.title.text)
                        {
                            return Err(
                                "Multiple open views have different titles; resolve their drafts"
                                    .into(),
                            );
                        }
                        page.title = peek.title.text.clone();
                        if peek.title.focused || peek.title.preedit.is_some() {
                            editing.push(json!({"actor":"You","field":"title","selection":peek.title.range(),"composition":peek.title.preedit}));
                        }
                        let mut visible = Vec::new();
                        for item in &peek.blocks {
                            if item.edit.focused || item.edit.preedit.is_some() {
                                editing.push(json!({"actor":"You","block_id":item.block.id,"selection":item.edit.range(),"composition":item.edit.preedit}));
                            }
                            let mut block = item.block.clone();
                            let mut edit = item.edit.clone();
                            crate::rich_text::save(&mut block, &mut edit);
                            visible.push(block);
                        }
                        if has_draft && visible != blocks {
                            return Err("Multiple open views have different content; retry after resolving their drafts".into());
                        }
                        blocks = visible;
                        has_draft = true;
                    }
                    let mut payload = json!({
                        "page": page,
                        "blocks": blocks,
                        "stored_blocks": stored_blocks,
                        "live_view": has_draft,
                        "unsaved": unsaved,
                        "editing": editing,
                    });
                    if page.kind == moss_core::PageKind::Database {
                        let database = s
                            .store
                            .get_database_by_page(page_id)
                            .map_err(|e| e.to_string())?
                            .ok_or("Database not found")?;
                        let limit = args
                            .get("limit")
                            .and_then(Value::as_u64)
                            .map(|n| (n as u32).clamp(1, MAX_READ_RECORDS_LIMIT))
                            .unwrap_or(DEFAULT_READ_RECORDS_LIMIT);
                        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
                        let query = moss_core::RecordQuery {
                            limit: limit + 1,
                            offset,
                            ..Default::default()
                        };
                        let mut records = s
                            .store
                            .query_records(&database.id, &query)
                            .map_err(|e| e.to_string())?;
                        let has_more_records = records.len() > limit as usize;
                        records.truncate(limit as usize);
                        if let Some(cell) = &s.editing_cell {
                            let belongs = s
                                .store
                                .get_record(&cell.record_id)
                                .ok()
                                .flatten()
                                .is_some_and(|r| r.database_id == database.id);
                            if belongs {
                                unsaved = true;
                                editing.push(json!({
                                    "actor": "You",
                                    "record_id": cell.record_id,
                                    "property_id": cell.property_id,
                                }));
                            }
                        }
                        let obj = payload.as_object_mut().unwrap();
                        obj.insert("unsaved".into(), json!(unsaved));
                        obj.insert("editing".into(), json!(editing));
                        obj.insert("database".into(), json!(database));
                        obj.insert("records".into(), json!(records));
                        obj.insert("has_more_records".into(), json!(has_more_records));
                        obj.insert("records_offset".into(), json!(offset));
                    } else if page.kind == moss_core::PageKind::Record {
                        if let Some(record) = s
                            .store
                            .get_record_by_page(page_id)
                            .map_err(|e| e.to_string())?
                        {
                            let database = s
                                .store
                                .get_database(&record.database_id)
                                .map_err(|e| e.to_string())?;
                            let obj = payload.as_object_mut().unwrap();
                            obj.insert("record".into(), json!(record));
                            if let Some(db) = database {
                                obj.insert("database".into(), json!(db));
                            }
                        }
                    }
                    Ok(payload)
                }
                "add_property" => {
                    if page.kind != moss_core::PageKind::Database {
                        return Err("Page is not a database".into());
                    }
                    let db = s
                        .store
                        .get_database_by_page(page_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Database not found")?;
                    if s.database_property_editor
                        .as_ref()
                        .is_some_and(|editor| editor.database_id == db.id)
                    {
                        return Err("A property editor is open for this database in Moss".into());
                    }
                    let name = field("name")?.trim();
                    if name.is_empty() {
                        return Err("Property name cannot be empty".into());
                    }
                    let kind = parse_property_kind(field("kind")?)?;
                    let options = parse_options_arg(args.get("options"))?;
                    if !options.is_empty()
                        && !matches!(
                            kind,
                            moss_core::PropertyKind::Select | moss_core::PropertyKind::MultiSelect
                        )
                    {
                        return Err(
                            "Only select and multi_select properties accept initial options".into(),
                        );
                    }
                    let updated = if matches!(
                        kind,
                        moss_core::PropertyKind::Select | moss_core::PropertyKind::MultiSelect
                    ) && !options.is_empty()
                    {
                        s.store
                            .add_options_property(&db.id, name, kind, &options)
                            .map_err(|e| e.to_string())?
                    } else {
                        s.store
                            .add_property(&db.id, name, kind)
                            .map_err(|e| e.to_string())?
                    };
                    let property = updated
                        .properties
                        .last()
                        .cloned()
                        .ok_or("Added property missing")?;
                    s.sync_database_schema(&updated);
                    Ok(json!({"property": property, "database": updated}))
                }
                "add_property_option" => {
                    if page.kind != moss_core::PageKind::Database {
                        return Err("Page is not a database".into());
                    }
                    let db = s
                        .store
                        .get_database_by_page(page_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Database not found")?;
                    if s.database_property_editor
                        .as_ref()
                        .is_some_and(|editor| editor.database_id == db.id)
                    {
                        return Err("A property editor is open for this database in Moss".into());
                    }
                    let property_id = field("property_id")?;
                    if s.property_picker().is_some_and(|picker| {
                        picker.property_id == property_id && picker.option_editor.is_some()
                    }) {
                        return Err("An option editor is open for this property in Moss".into());
                    }
                    let property = db
                        .properties
                        .iter()
                        .find(|p| p.id == property_id)
                        .cloned()
                        .ok_or("Property not found")?;
                    let option_name = field("name")?.trim();
                    if option_name.is_empty() {
                        return Err("Option name cannot be empty".into());
                    }
                    let color = match args.get("color") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(c)) => Some(c.as_str()),
                        Some(_) => return Err("color must be a string or null".into()),
                    };
                    let updated = s
                        .store
                        .add_property_option(&db.id, &property, option_name, color)
                        .map_err(|e| e.to_string())?;
                    let updated_property = updated
                        .properties
                        .iter()
                        .find(|p| p.id == property_id)
                        .cloned()
                        .ok_or("Property missing after update")?;
                    s.sync_database_schema(&updated);
                    Ok(json!({"property": updated_property, "database": updated}))
                }
                "create_record" => {
                    if page.kind != moss_core::PageKind::Database {
                        return Err("Page is not a database".into());
                    }
                    let mut db = s
                        .store
                        .get_database_by_page(page_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Database not found")?;
                    let title = field("title")?;
                    let (values, missing_options) =
                        normalize_record_values(&db, args.get("values"))?;
                    if !missing_options.is_empty()
                        && s.database_property_editor
                            .as_ref()
                            .is_some_and(|editor| editor.database_id == db.id)
                    {
                        return Err(
                            "A property editor is open for this database in Moss; retry after closing it"
                                .into(),
                        );
                    }
                    let created = s
                        .store
                        .create_record(&db.id, title, &values)
                        .map_err(|e| e.to_string())?;
                    let record_page = s
                        .store
                        .ensure_record_page(&created.id)
                        .map_err(|e| e.to_string())?;
                    let record = s
                        .store
                        .get_record(&created.id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Record missing after creation")?;
                    let mut schema_changed = false;
                    for (prop_id, opt_name) in missing_options {
                        if let Some(prop) = db.properties.iter().find(|p| p.id == prop_id).cloned()
                            && let Ok(updated) =
                                s.store.add_property_option(&db.id, &prop, &opt_name, None)
                        {
                            db = updated;
                            schema_changed = true;
                        }
                    }
                    if schema_changed {
                        s.sync_database_schema(&db);
                    }
                    for tab in &mut s.tabs {
                        if tab.database.as_ref().is_some_and(|d| d.id == db.id) {
                            if !tab.records.iter().any(|r| r.id == record.id) {
                                tab.records.push(record.clone());
                            }
                            if tab.created_record_ids.len() == 100 {
                                tab.created_record_ids.remove(0);
                            }
                            tab.created_record_ids.push(record.id.clone());
                            tab.record_has_content.insert(record.id.clone(), false);
                        }
                    }
                    crate::table_window::note_created(s, &db.id);
                    s.database_views.board.invalidate();
                    s.database_views.calendar.invalidate();
                    s.refresh_table_summaries();
                    Ok(json!({"record": record, "page": record_page}))
                }
                "move_page" => {
                    if page.kind == moss_core::PageKind::Record {
                        return Err(
                            "Record pages belong to their database and cannot be moved".into()
                        );
                    }
                    let expected_parent = match args.get("expected_parent_id") {
                        Some(Value::Null) => None,
                        Some(Value::String(id)) => Some(id.clone()),
                        None => return Err("Missing expected_parent_id".into()),
                        Some(_) => return Err("expected_parent_id must be a string or null".into()),
                    };
                    if page.parent_id != expected_parent {
                        return Err("Page parent changed; read it again".into());
                    }
                    if s.sidebar_page_menu
                        .as_ref()
                        .is_some_and(|menu| menu.page.id == page_id && menu.renaming)
                    {
                        return Err("Finish editing the page name in Moss before moving it".into());
                    }
                    let new_parent = match args.get("parent_id") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(id)) => Some(id.clone()),
                        Some(_) => return Err("parent_id must be a string or null".into()),
                    };
                    if let Some(target_id) = new_parent.as_deref() {
                        let target = s
                            .store
                            .get_page(target_id)
                            .map_err(|e| e.to_string())?
                            .ok_or("Target parent page not found")?;
                        if target.workspace_id != *workspace || target.deleted_at.is_some() {
                            return Err("Target parent page is unavailable".into());
                        }
                        if target.kind == moss_core::PageKind::Database {
                            return Err(
                                "Cannot move a page under a database; use create_record to add rows to a database"
                                    .into(),
                            );
                        }
                    }
                    let old_parent = page.parent_id.clone();
                    s.store
                        .move_sidebar_page(workspace, page_id, new_parent.as_deref(), None)
                        .map_err(|e| e.to_string())?;
                    let updated = s
                        .store
                        .get_page(page_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Page missing after move")?;
                    for tab in &mut s.tabs {
                        if tab.page.id == page_id {
                            tab.page.parent_id = updated.parent_id.clone();
                            tab.page.sidebar_order = updated.sidebar_order.clone();
                        }
                    }
                    s.update_child_page(&updated);
                    s.refresh_tab_ancestors();
                    if let Some(old) = old_parent.as_deref() {
                        s.refresh_child_pages(old);
                    }
                    if let Some(parent) = new_parent.as_deref() {
                        s.keep_draft_for_page(parent);
                        s.refresh_child_pages(parent);
                    }
                    s.refresh_pages();
                    Ok(json!({"page": updated}))
                }
                "append_blocks" => {
                    if page.kind == moss_core::PageKind::Database {
                        return Err(
                            "Database pages do not store body blocks; append blocks to a document or record page"
                                .into(),
                        );
                    }
                    for tab in s.tabs.iter().filter(|t| t.page.id == page_id) {
                        if tab.dirty_blocks
                            || tab
                                .blocks
                                .iter()
                                .any(|b| b.edit.focused || b.edit.preedit.is_some())
                        {
                            return Err(
                                "This page is being edited in Moss; retry after the edit is saved"
                                    .into(),
                            );
                        }
                    }
                    if let Some(peek) = s.record_peek.as_ref().filter(|p| p.page.id == page_id)
                        && (peek.dirty_blocks
                            || peek
                                .blocks
                                .iter()
                                .any(|b| b.edit.focused || b.edit.preedit.is_some()))
                    {
                        return Err(
                            "This page is being edited in Moss; retry after the edit is saved"
                                .into(),
                        );
                    }
                    if s.block_commands
                        .as_ref()
                        .is_some_and(|menu| menu.page_id == page_id)
                    {
                        return Err(
                            "This page has an open block menu in Moss; retry after closing it"
                                .into(),
                        );
                    }
                    let items = args
                        .get("blocks")
                        .and_then(Value::as_array)
                        .ok_or("Missing blocks array")?;
                    if items.is_empty() {
                        return Err("blocks must contain at least one block".into());
                    }
                    if items.len() > MAX_APPEND_BLOCKS {
                        return Err(format!(
                            "Cannot append more than {MAX_APPEND_BLOCKS} blocks in one call"
                        ));
                    }
                    let after_block_id = match args.get("after_block_id") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(id)) => Some(id.as_str()),
                        Some(_) => return Err("after_block_id must be a string or null".into()),
                    };
                    let before = s.store.get_blocks(page_id).map_err(|e| e.to_string())?;
                    if let Some(expected_val) = args.get("expected_blocks").filter(|v| !v.is_null())
                    {
                        let expected: Vec<moss_core::Block> =
                            serde_json::from_value(expected_val.clone())
                                .map_err(|e| format!("Invalid expected_blocks: {e}"))?;
                        if before != expected {
                            return Err("Blocks changed; read the page again".into());
                        }
                    }
                    let insert_at = match after_block_id {
                        Some(target_id) => {
                            let pos = before
                                .iter()
                                .position(|b| b.id == target_id)
                                .ok_or("after_block_id not found on this page")?;
                            pos + 1
                        }
                        None => before.len(),
                    };
                    let mut new_blocks = Vec::with_capacity(items.len());
                    for spec in items {
                        new_blocks.push(build_appended_block(&s.store, workspace, page_id, spec)?);
                    }
                    let created_ids: Vec<String> =
                        new_blocks.iter().map(|b| b.id.clone()).collect();
                    let mut next = Vec::with_capacity(before.len() + new_blocks.len());
                    next.extend_from_slice(&before[..insert_at]);
                    next.extend(new_blocks);
                    next.extend_from_slice(&before[insert_at..]);
                    for (index, block) in next.iter_mut().enumerate() {
                        block.sort_order = index as i64;
                    }
                    let saved = s
                        .store
                        .save_editor_blocks_if_unchanged(page_id, &before, &next)
                        .map_err(|e| e.to_string())?;
                    let created_blocks: Vec<moss_core::Block> = created_ids
                        .iter()
                        .filter_map(|id| saved.iter().find(|b| b.id == *id).cloned())
                        .collect();
                    for tab in &mut s.tabs {
                        if tab.page.id == page_id && !tab.dirty_blocks {
                            tab.choosing_type = false;
                            tab.saved_blocks = saved.clone();
                            tab.blocks = saved
                                .iter()
                                .cloned()
                                .map(|block| {
                                    let edit = crate::rich_text::load(&block);
                                    crate::state::EditableBlock { block, edit }
                                })
                                .collect();
                        }
                    }
                    if let Some(peek) = s
                        .record_peek
                        .as_mut()
                        .filter(|p| p.page.id == page_id && !p.dirty_blocks)
                    {
                        peek.saved_blocks = saved.clone();
                        peek.blocks = saved
                            .iter()
                            .cloned()
                            .map(|block| {
                                let edit = crate::rich_text::load(&block);
                                crate::state::EditableBlock { block, edit }
                            })
                            .collect();
                        if let Ok(links) =
                            crate::page_blocks::load_links(&s.store, workspace, &saved)
                        {
                            peek.page_links = links;
                        }
                    }
                    s.keep_draft_for_page(page_id);
                    s.sync_gallery_preview(page_id, &saved);
                    s.sync_record_content(page_id, &saved);
                    s.refresh_page_links();
                    s.external_refresh_pending = true;
                    s.refresh_pages();
                    Ok(json!({"created_blocks": created_blocks, "blocks": saved}))
                }
                "status" => {
                    let actors: Vec<_> = presence
                        .lock()
                        .unwrap()
                        .values()
                        .filter(|entry| entry.workspace == *workspace && entry.page == page_id)
                        .map(|entry| entry.actor_name.clone())
                        .collect();
                    Ok(json!({"connected":true,"participants":actors}))
                }
                "edit_block" => {
                    let block_id = field("block_id")?;
                    for tab in s.tabs.iter().filter(|t| t.page.id == page_id) {
                        if tab.dirty_blocks
                            || tab.blocks.iter().any(|b| {
                                b.block.id == block_id
                                    && (b.edit.focused || b.edit.preedit.is_some())
                            })
                        {
                            return Err(
                                "This block is being edited in Moss; retry after the edit is saved"
                                    .into(),
                            );
                        }
                    }
                    if let Some(peek) = s.record_peek.as_ref().filter(|p| p.page.id == page_id) {
                        if peek.dirty_blocks
                            || peek.blocks.iter().any(|b| {
                                b.block.id == block_id
                                    && (b.edit.focused || b.edit.preedit.is_some())
                            })
                        {
                            return Err(
                                "This block is being edited in Moss; retry after the edit is saved"
                                    .into(),
                            );
                        }
                    }
                    let expected: moss_core::Block = serde_json::from_value(
                        args.get("expected")
                            .cloned()
                            .ok_or("Missing expected block")?,
                    )
                    .map_err(|e| e.to_string())?;
                    if expected.id != block_id || expected.page_id != page_id {
                        return Err("Expected block does not match target".into());
                    }
                    if !matches!(
                        expected.kind,
                        moss_core::BlockKind::Paragraph
                            | moss_core::BlockKind::Heading1
                            | moss_core::BlockKind::Heading2
                            | moss_core::BlockKind::Heading3
                            | moss_core::BlockKind::BulletedList
                            | moss_core::BlockKind::NumberedList
                            | moss_core::BlockKind::Todo
                            | moss_core::BlockKind::Toggle
                            | moss_core::BlockKind::Quote
                            | moss_core::BlockKind::Callout
                            | moss_core::BlockKind::Code
                    ) || expected
                        .config
                        .get("marks")
                        .and_then(Value::as_array)
                        .is_some_and(|m| !m.is_empty())
                    {
                        return Err("Only plain text blocks can be edited by this service".into());
                    }
                    let mut blocks = s.store.get_blocks(page_id).map_err(|e| e.to_string())?;
                    let before = blocks.clone();
                    let block = blocks
                        .iter_mut()
                        .find(|b| b.id == block_id)
                        .ok_or("Block not found")?;
                    if *block != expected {
                        return Err("Block changed; read the page again".into());
                    }
                    let mut edit = crate::rich_text::load(block);
                    if !edit.marks().is_empty() || !edit.soft_breaks().is_empty() {
                        return Err("Only plain text blocks can be edited by this service".into());
                    }
                    edit.replace_text(field("text")?);
                    crate::rich_text::save(block, &edit);
                    let result = s
                        .store
                        .save_editor_blocks_if_unchanged(page_id, &before, &blocks);
                    let saved = result.map_err(|e| e.to_string())?;
                    s.external_refresh_pending = true;
                    s.refresh_pages();
                    Ok(json!({"blocks":saved,"revision":saved}))
                }
                "edit_cell" => {
                    let record_id = field("record_id")?;
                    let property_id = field("property_id")?;
                    let record = s
                        .store
                        .get_record(record_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Record not found")?;
                    let db = s
                        .store
                        .get_database(&record.database_id)
                        .map_err(|e| e.to_string())?
                        .ok_or("Database not found")?;
                    if db.page_id != page_id {
                        return Err("Record is not in this database".into());
                    }
                    if s.editing_cell.as_ref().is_some_and(|c| {
                        c.record_id == record_id && c.property_id.as_deref() == Some(property_id)
                    }) {
                        return Err("This cell is being edited in Moss".into());
                    }
                    let result = s.store.set_record_value_if_unchanged(
                        record_id,
                        property_id,
                        args.get("expected").ok_or("Missing expected value")?,
                        args.get("value").cloned().ok_or("Missing value")?,
                    );
                    let record = result.map_err(|e| e.to_string())?;
                    s.sync_record(&record);
                    s.database_views.board.invalidate();
                    s.database_views.calendar.invalidate();
                    s.refresh_table_summaries();
                    Ok(json!({"record":record}))
                }
                "list_comments" => Ok(json!(
                    s.store
                        .list_comments(workspace, page_id)
                        .map_err(|e| e.to_string())?
                )),
                "create_comment" => {
                    let anchor = serde_json::from_value(
                        args.get("anchor").cloned().ok_or("Missing anchor")?,
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(json!(
                        s.store
                            .create_comment(
                                workspace,
                                page_id,
                                anchor,
                                &request.actor_name,
                                field("text")?
                            )
                            .map_err(|e| e.to_string())?
                    ))
                }
                "reply_comment" | "resolve_comment" => {
                    let id = field("thread_id")?;
                    if !s
                        .store
                        .list_comments(workspace, page_id)
                        .map_err(|e| e.to_string())?
                        .iter()
                        .any(|t| t.id == id)
                    {
                        return Err("Comment is not on this page".into());
                    }
                    if request.method == "reply_comment" {
                        s.store
                            .reply_comment(workspace, id, &request.actor_name, field("text")?)
                            .map_err(|e| e.to_string())?;
                    } else {
                        s.store
                            .resolve_comment(
                                workspace,
                                id,
                                args.get("resolved")
                                    .and_then(Value::as_bool)
                                    .ok_or("Missing resolved")?,
                            )
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(json!({"ok":true}))
                }
                "page_history" => Ok(json!(
                    s.store
                        .page_history(
                            workspace,
                            page_id,
                            None,
                            args.get("before").and_then(Value::as_i64),
                            args.get("limit")
                                .and_then(Value::as_u64)
                                .unwrap_or(50)
                                .min(200) as u32
                        )
                        .map_err(|e| e.to_string())?
                )),
                _ => Err("Unknown operation".into()),
            }
        })();
        if needs_actor {
            s.store
                .set_history_actor(Some(moss_core::history::HistoryActor {
                    id: "local-user".into(),
                    name: "You".into(),
                    kind: "person".into(),
                }))
                .map_err(|e| e.to_string())?;
        }
        if result.is_ok()
            && matches!(
                request.method.as_str(),
                "create_comment" | "reply_comment" | "resolve_comment"
            )
        {
            s.load_comments(page_id);
        }
        result
    }
    match run(s, request, presence, preloaded) {
        Ok(value) => Response::ok(value),
        Err(error) => Response::error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_is_private_authenticates_and_shuts_down_connections() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&root).unwrap();
        let handles: Handles = Arc::new(Mutex::new(BTreeMap::new()));
        let service = start(&root, handles).unwrap();
        let dir = fs::symlink_metadata(root.join("mcp")).unwrap();
        let token_meta = fs::symlink_metadata(root.join("mcp/token")).unwrap();
        let socket_meta = fs::symlink_metadata(root.join("mcp/service.sock")).unwrap();
        assert_eq!(dir.permissions().mode() & 0o777, 0o700);
        assert_eq!(token_meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(socket_meta.permissions().mode() & 0o777, 0o600);
        let token = fs::read_to_string(root.join("mcp/token")).unwrap();
        let mut bad = UnixStream::connect(root.join("mcp/service.sock")).unwrap();
        bad.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let req = Request {
            token: "wrong".into(),
            session_id: "s".into(),
            actor_name: "Agent".into(),
            workspace_id: "w".into(),
            method: "status".into(),
            args: json!({"page_id":"p"}),
        };
        writeln!(bad, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        let mut read = String::new();
        assert_eq!(BufReader::new(bad).read_line(&mut read).unwrap(), 0);
        let mut good = UnixStream::connect(root.join("mcp/service.sock")).unwrap();
        good.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        thread::sleep(Duration::from_millis(150));
        let req = Request { token, ..req };
        writeln!(good, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        let mut reader = BufReader::new(good);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let response: Response = serde_json::from_str(&line).unwrap();
        assert!(!response.ok);
        drop(service);
        line.clear();
        assert_eq!(reader.read_line(&mut line).unwrap(), 0);
        assert!(!root.join("mcp/service.sock").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_socket_is_preserved_and_stale_socket_recovers() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&root).unwrap();
        let handles: Handles = Arc::new(Mutex::new(BTreeMap::new()));
        let service = start(&root, handles.clone()).unwrap();
        assert_eq!(
            start(&root, handles.clone()).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        assert!(UnixStream::connect(root.join("mcp/service.sock")).is_ok());
        drop(service);
        let stale = UnixListener::bind(root.join("mcp/service.sock")).unwrap();
        drop(stale);
        let recovered = start(&root, handles).unwrap();
        assert!(UnixStream::connect(root.join("mcp/service.sock")).is_ok());
        drop(recovered);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn page_operations_guard_open_work_and_scope() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let mut req = Request {
            token: String::new(),
            session_id: "session".into(),
            actor_name: "Agent".into(),
            workspace_id: s.workspace.id.clone(),
            method: "create_page".into(),
            args: json!({"parent_id":null,"title":"Agent page"}),
        };
        let result = process(&mut s, &req, &presence);
        assert!(result.ok, "{:?}", result.result);
        let page: moss_core::Page = serde_json::from_value(result.result["page"].clone()).unwrap();
        req.method = "rename_page".into();
        req.args = json!({"page_id":page.id,"expected_title":"wrong","title":"New title"});
        assert!(!process(&mut s, &req, &presence).ok);
        req.args["expected_title"] = json!("Agent page");
        let result = process(&mut s, &req, &presence);
        assert!(result.ok, "{:?}", result.result);
        let renamed: moss_core::Page =
            serde_json::from_value(result.result["page"].clone()).unwrap();
        assert_eq!(renamed.title, "New title");
        s.open_page(&renamed.id, true);
        s.tabs[s.active].title.focused = true;
        req.args =
            json!({"page_id":renamed.id,"expected_title":"New title","title":"Overwrites edit"});
        assert!(!process(&mut s, &req, &presence).ok);
        s.tabs[s.active].title.focused = false;
        s.tabs.retain(|tab| tab.page.id != renamed.id);
        let child = s
            .store
            .create_page(
                &s.workspace.id,
                Some(&renamed.id),
                "Child",
                "",
                moss_core::PageKind::Document,
            )
            .unwrap();
        s.open_page(&child.id, true);
        req.method = "trash_page".into();
        req.args = json!({"page_id":renamed.id,"expected":renamed});
        assert!(!process(&mut s, &req, &presence).ok);
        s.tabs.retain(|tab| tab.page.id != child.id);
        s.track_new_page(&child);
        assert!(!process(&mut s, &req, &presence).ok);
        s.new_item_drafts.remove(&child.id);
        req.args = json!({"page_id":page.id,"expected":page});
        assert!(!process(&mut s, &req, &presence).ok);
        s.open_page(&renamed.id, true);
        req.args["expected"] = json!(renamed);
        assert!(!process(&mut s, &req, &presence).ok);
        assert!(
            s.store
                .get_page(&renamed.id)
                .unwrap()
                .unwrap()
                .deleted_at
                .is_none()
        );
        s.tabs.retain(|tab| tab.page.id != renamed.id);
        let result = process(&mut s, &req, &presence);
        assert!(result.ok, "{:?}", result.result);
        let trashed: moss_core::Page =
            serde_json::from_value(result.result["page"].clone()).unwrap();
        assert!(trashed.deleted_at.is_some());
        req.method = "list_trash".into();
        let listed = process(&mut s, &req, &presence);
        assert!(
            listed.result["pages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["id"] == renamed.id)
        );
        req.method = "restore_page".into();
        req.args = json!({"page_id":renamed.id,"expected":trashed});
        let restored = process(&mut s, &req, &presence);
        assert!(restored.ok, "{:?}", restored.result);
        assert!(restored.result["page"]["deleted_at"].is_null());
        req.method = "create_page".into();
        let other = s.store.create_workspace("Other", "").unwrap();
        let foreign = s
            .store
            .create_page(
                &other.id,
                None,
                "Foreign",
                "",
                moss_core::PageKind::Document,
            )
            .unwrap();
        req.args = json!({"parent_id":foreign.id,"title":"Invalid"});
        assert!(!process(&mut s, &req, &presence).ok);
        drop(s);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn setting_starts_stops_and_persists_service() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        assert!(!s.prefs.mcp_enabled);
        s.set_mcp_enabled(true);
        assert!(s.prefs.mcp_enabled);
        assert!(UnixStream::connect(root.join("mcp/service.sock")).is_ok());
        let prefs: crate::state::Preferences =
            serde_json::from_slice(&fs::read(root.join("preferences.json")).unwrap()).unwrap();
        assert!(prefs.mcp_enabled);
        s.set_mcp_enabled(false);
        assert!(!s.prefs.mcp_enabled);
        assert!(!root.join("mcp/service.sock").exists());
        let prefs: crate::state::Preferences =
            serde_json::from_slice(&fs::read(root.join("preferences.json")).unwrap()).unwrap();
        assert!(!prefs.mcp_enabled);
        drop(s);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn page_read_reports_composition_and_checks_workspace() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        let page_id = s.tab().unwrap().page.id.clone();
        let block = &mut s.tabs[s.active].blocks[0].edit;
        block.replace_text("abc");
        block.set_selection(1, 2);
        block.focused = true;
        block.preedit = Some(("composing".into(), None));
        let mut req = Request {
            token: String::new(),
            session_id: "session".into(),
            actor_name: "Agent".into(),
            workspace_id: s.workspace.id.clone(),
            method: "read_page".into(),
            args: json!({"page_id":page_id}),
        };
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let response = process(&mut s, &req, &presence);
        assert!(response.ok);
        assert_eq!(response.result["unsaved"], true);
        assert_eq!(response.result["editing"][0]["composition"][0], "composing");
        assert_eq!(response.result["editing"][0]["selection"], json!([1, 2]));
        req.workspace_id = "other".into();
        assert!(!process(&mut s, &req, &presence).ok);
        drop(s);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_insecure_directory_or_symlinked_token() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("mcp")).unwrap();
        fs::set_permissions(root.join("mcp"), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            prepare(&root).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::set_permissions(root.join("mcp"), fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink("/dev/null", root.join("mcp/token")).unwrap();
        assert_eq!(
            prepare(&root).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_timeout_clears_presence_without_closing_connection() {
        let handles: Handles = Arc::new(Mutex::new(BTreeMap::new()));
        let presence: Presence = Arc::new(Mutex::new(HashMap::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (server_stream, mut client_stream) = UnixStream::pair().unwrap();
        client_stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        presence.lock().unwrap().insert(
            "session-1".into(),
            PresenceEntry {
                connection_id: 7,
                workspace: "w".into(),
                page: "p".into(),
                actor_name: "Agent".into(),
            },
        );
        let handles_thread = handles.clone();
        let presence_thread = presence.clone();
        let stop_thread = stop.clone();
        let server = thread::spawn(move || {
            handle_client_with_timeout(
                7,
                server_stream,
                "secret",
                &handles_thread,
                &presence_thread,
                &stop_thread,
                Duration::from_millis(40),
            );
        });

        let mut reader = BufReader::new(client_stream.try_clone().unwrap());
        let req = Request {
            token: "secret".into(),
            session_id: "session-1".into(),
            actor_name: "Agent".into(),
            workspace_id: String::new(),
            method: "list_workspaces".into(),
            args: json!({}),
        };
        writeln!(client_stream, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let first: Response = serde_json::from_str(&line).unwrap();
        assert!(first.ok);

        // Wait past the 40ms idle timeout: stale presence must clear, but the live socket stays open.
        thread::sleep(Duration::from_millis(100));
        assert!(!presence.lock().unwrap().contains_key("session-1"));

        writeln!(client_stream, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        let second: Response = serde_json::from_str(&line).unwrap();
        assert!(second.ok);

        // A stalled partial request without newline must still disconnect on timeout.
        client_stream.write_all(b"{\"partial\":").unwrap();
        thread::sleep(Duration::from_millis(100));
        line.clear();
        assert_eq!(reader.read_line(&mut line).unwrap(), 0);
        server.join().unwrap();
    }

    #[test]
    fn oversized_response_encodes_error_within_limit() {
        let huge = Response::ok(json!({"blob": "a".repeat(MAX_MESSAGE)}));
        let encoded = encode_response(&huge).unwrap();
        assert!(encoded.len() <= MAX_MESSAGE);
        assert!(encoded.ends_with(b"\n"));
        let decoded: Response = serde_json::from_slice(&encoded).unwrap();
        assert!(!decoded.ok);
        assert!(
            decoded.result["error"]
                .as_str()
                .unwrap()
                .contains("exceeds")
        );
    }

    #[test]
    fn multiple_concurrent_clients_and_reconnects_succeed() {
        let root = PathBuf::from("/tmp").join(format!("mcp-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&root).unwrap();
        let handles: Handles = Arc::new(Mutex::new(BTreeMap::new()));
        let service = start(&root, handles).unwrap();
        let token = fs::read_to_string(root.join("mcp/token")).unwrap();
        let socket_path = root.join("mcp/service.sock");

        let mut threads = Vec::new();
        for worker in 0..8 {
            let token = token.clone();
            let socket_path = socket_path.clone();
            threads.push(thread::spawn(move || {
                let mut stream = UnixStream::connect(&socket_path).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                for seq in 0..4 {
                    let req = Request {
                        token: token.clone(),
                        session_id: format!("session-{worker}"),
                        actor_name: format!("Agent {worker}"),
                        workspace_id: String::new(),
                        method: "list_workspaces".into(),
                        args: json!({"seq": seq}),
                    };
                    writeln!(stream, "{}", serde_json::to_string(&req).unwrap()).unwrap();
                    let mut line = String::new();
                    let n = reader.read_line(&mut line).unwrap();
                    assert!(n > 0);
                    let response: Response = serde_json::from_str(&line).unwrap();
                    assert!(response.ok, "{response:?}");
                }
            }));
        }
        for handle in threads {
            handle.join().unwrap();
        }

        drop(service);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn database_properties_records_cells_and_blocks_end_to_end() {
        let root = PathBuf::from("/tmp").join(format!("mcp-db-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let ws = s.workspace.id.clone();
        let call = |s: &mut State, method: &str, args: Value| {
            let req = Request {
                token: String::new(),
                session_id: "health-coach".into(),
                actor_name: "Health Coach".into(),
                workspace_id: ws.clone(),
                method: method.into(),
                args,
            };
            process(s, &req, &presence)
        };

        // 1. Create a parent document.
        let parent_resp = call(
            &mut s,
            "create_page",
            json!({"parent_id": null, "title": "Nutrition"}),
        );
        assert!(parent_resp.ok, "{:?}", parent_resp.result);
        let parent_id = parent_resp.result["page"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // 2. Create a table database under the parent document with initial text property.
        let db_resp = call(
            &mut s,
            "create_database",
            json!({
                "parent_id": parent_id,
                "title": "Weekly Meal Plans",
                "title_property_name": "Week",
                "properties": [
                    {"name": "Notes", "kind": "text"}
                ]
            }),
        );
        assert!(db_resp.ok, "{:?}", db_resp.result);
        let db_page_id = db_resp.result["page"]["id"].as_str().unwrap().to_owned();
        assert_eq!(db_resp.result["page"]["kind"], "database");
        assert_eq!(db_resp.result["page"]["parent_id"], parent_id);
        let initial_props = db_resp.result["database"]["properties"].as_array().unwrap();
        assert_eq!(initial_props.len(), 2);
        assert_eq!(initial_props[0]["kind"], "title");
        assert_eq!(initial_props[0]["name"], "Week");
        let notes_prop_id = initial_props[1]["id"].as_str().unwrap().to_owned();
        assert_eq!(initial_props[1]["kind"], "text");

        // Open the database in a tab so live UI synchronization is also exercised.
        s.open_page(&db_page_id, true);

        // 3. Add date, multi_select (Recipes tags), and number properties.
        let date_resp = call(
            &mut s,
            "add_property",
            json!({"page_id": db_page_id, "name": "Date", "kind": "date"}),
        );
        assert!(date_resp.ok, "{:?}", date_resp.result);
        let date_prop_id = date_resp.result["property"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        let recipes_resp = call(
            &mut s,
            "add_property",
            json!({
                "page_id": db_page_id,
                "name": "Recipes",
                "kind": "multi_select",
                "options": ["Overnight Oats", "Chicken Salad"]
            }),
        );
        assert!(recipes_resp.ok, "{:?}", recipes_resp.result);
        let recipes_prop_id = recipes_resp.result["property"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        let kcal_resp = call(
            &mut s,
            "add_property",
            json!({"page_id": db_page_id, "name": "Daily Calories", "kind": "number"}),
        );
        assert!(kcal_resp.ok, "{:?}", kcal_resp.result);
        let kcal_prop_id = kcal_resp.result["property"]["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Add an extra selectable option explicitly (and verify idempotency).
        let opt_resp = call(
            &mut s,
            "add_property_option",
            json!({
                "page_id": db_page_id,
                "property_id": recipes_prop_id,
                "name": "Salmon Bowl",
                "color": "blue"
            }),
        );
        assert!(opt_resp.ok, "{:?}", opt_resp.result);
        let opt_dup = call(
            &mut s,
            "add_property_option",
            json!({
                "page_id": db_page_id,
                "property_id": recipes_prop_id,
                "name": "Salmon Bowl"
            }),
        );
        assert!(opt_dup.ok, "{:?}", opt_dup.result);
        assert_eq!(
            opt_dup.result["property"]["config"]["options"]
                .as_array()
                .unwrap()
                .len(),
            3
        );

        // 4. Create records with initial date, multi_select tags (including an auto-registered new tag), text, and number.
        let rec1_resp = call(
            &mut s,
            "create_record",
            json!({
                "page_id": db_page_id,
                "title": "Week of Dec 14",
                "values": {
                    notes_prop_id.clone(): "High protein focus",
                    date_prop_id.clone(): "2026-12-14",
                    recipes_prop_id.clone(): ["Overnight Oats", "Salmon Bowl", "Turkey Chili"],
                    kcal_prop_id.clone(): 2200
                }
            }),
        );
        assert!(rec1_resp.ok, "{:?}", rec1_resp.result);
        let rec1_id = rec1_resp.result["record"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let rec1_page_id = rec1_resp.result["record"]["page_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(rec1_resp.result["page"]["id"], rec1_page_id);
        assert_eq!(rec1_resp.result["page"]["kind"], "record");

        let rec2_resp = call(
            &mut s,
            "create_record",
            json!({
                "page_id": db_page_id,
                "title": "Week of Dec 21",
                "values": {
                    date_prop_id.clone(): {"start": "2026-12-21", "end": "2026-12-27"},
                    recipes_prop_id.clone(): ["Chicken Salad"]
                }
            }),
        );
        assert!(rec2_resp.ok, "{:?}", rec2_resp.result);

        // Reject invalid date or wrong type on create_record.
        let bad_date = call(
            &mut s,
            "create_record",
            json!({
                "page_id": db_page_id,
                "title": "Bad",
                "values": { date_prop_id.clone(): "not-a-date" }
            }),
        );
        assert!(!bad_date.ok);

        // 5. Read database back and verify schema, auto-registered tag option, records, cell values, and pagination.
        let read_db = call(&mut s, "read_page", json!({"page_id": db_page_id}));
        assert!(read_db.ok, "{:?}", read_db.result);
        let props = read_db.result["database"]["properties"].as_array().unwrap();
        assert_eq!(props.len(), 5);
        let recipes_schema = props.iter().find(|p| p["id"] == recipes_prop_id).unwrap();
        let option_names: Vec<&str> = recipes_schema["config"]["options"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["name"].as_str())
            .collect();
        assert!(option_names.contains(&"Overnight Oats"));
        assert!(option_names.contains(&"Chicken Salad"));
        assert!(option_names.contains(&"Salmon Bowl"));
        assert!(option_names.contains(&"Turkey Chili"));

        let records = read_db.result["records"].as_array().unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(read_db.result["has_more_records"], false);
        let found_rec1 = records.iter().find(|r| r["id"] == rec1_id).unwrap();
        assert_eq!(found_rec1["title"], "Week of Dec 14");
        assert_eq!(found_rec1["values"][&date_prop_id], "2026-12-14");
        assert_eq!(
            found_rec1["values"][&recipes_prop_id],
            json!(["Overnight Oats", "Salmon Bowl", "Turkey Chili"])
        );
        assert_eq!(found_rec1["values"][&kcal_prop_id], 2200);
        assert_eq!(found_rec1["values"][&notes_prop_id], "High protein focus");

        // Pagination via limit + offset.
        let paged = call(
            &mut s,
            "read_page",
            json!({"page_id": db_page_id, "limit": 1, "offset": 0}),
        );
        assert!(paged.ok, "{:?}", paged.result);
        assert_eq!(paged.result["records"].as_array().unwrap().len(), 1);
        assert_eq!(paged.result["has_more_records"], true);

        // 6. Update cells via existing edit_cell (and verify optimistic concurrency).
        let stale_edit = call(
            &mut s,
            "edit_cell",
            json!({
                "page_id": db_page_id,
                "record_id": rec1_id,
                "property_id": date_prop_id,
                "expected": "2026-01-01",
                "value": "2026-12-15"
            }),
        );
        assert!(!stale_edit.ok);

        let edit_tags = call(
            &mut s,
            "edit_cell",
            json!({
                "page_id": db_page_id,
                "record_id": rec1_id,
                "property_id": recipes_prop_id,
                "expected": ["Overnight Oats", "Salmon Bowl", "Turkey Chili"],
                "value": ["Overnight Oats", "Salmon Bowl"]
            }),
        );
        assert!(edit_tags.ok, "{:?}", edit_tags.result);
        assert_eq!(
            edit_tags.result["record"]["values"][&recipes_prop_id],
            json!(["Overnight Oats", "Salmon Bowl"])
        );

        // 7. Append blocks to the record page and verify read_page + edit_block + insert-after.
        let append_rec = call(
            &mut s,
            "append_blocks",
            json!({
                "page_id": rec1_page_id,
                "expected_blocks": [],
                "blocks": [
                    {"kind": "heading2", "text": "Shopping List"},
                    {"kind": "todo", "text": "Buy salmon fillets", "checked": false},
                    {"kind": "bulleted_list", "text": "Rolled oats", "depth": 0},
                    {"kind": "divider"}
                ]
            }),
        );
        assert!(append_rec.ok, "{:?}", append_rec.result);
        let created_blocks = append_rec.result["created_blocks"].as_array().unwrap();
        assert_eq!(created_blocks.len(), 4);
        let heading_id = created_blocks[0]["id"].as_str().unwrap().to_owned();
        let bullet_block = created_blocks[2].clone();

        // Insert after the heading block.
        let insert_mid = call(
            &mut s,
            "append_blocks",
            json!({
                "page_id": rec1_page_id,
                "after_block_id": heading_id,
                "blocks": [{"kind": "paragraph", "text": "Prep on Sunday afternoon."}]
            }),
        );
        assert!(insert_mid.ok, "{:?}", insert_mid.result);
        let all_blocks = insert_mid.result["blocks"].as_array().unwrap();
        assert_eq!(all_blocks.len(), 5);
        assert_eq!(all_blocks[1]["text"], "Prep on Sunday afternoon.");
        assert_eq!(all_blocks[1]["sort_order"], 1);
        assert_eq!(all_blocks[2]["kind"], "todo");
        assert_eq!(all_blocks[2]["sort_order"], 2);

        // Edit the appended bulleted list block via edit_block (use stored block with updated sort_order).
        let read_rec = call(&mut s, "read_page", json!({"page_id": rec1_page_id}));
        assert!(read_rec.ok, "{:?}", read_rec.result);
        assert_eq!(read_rec.result["record"]["id"], rec1_id);
        assert_eq!(read_rec.result["database"]["page_id"], db_page_id);
        let stored_bullet = read_rec.result["stored_blocks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == bullet_block["id"])
            .unwrap()
            .clone();
        let edited_bullet = call(
            &mut s,
            "edit_block",
            json!({
                "page_id": rec1_page_id,
                "block_id": bullet_block["id"],
                "expected": stored_bullet,
                "text": "Organic rolled oats"
            }),
        );
        assert!(edited_bullet.ok, "{:?}", edited_bullet.result);

        // Append a child_page link block referencing the database onto the parent document.
        let append_parent = call(
            &mut s,
            "append_blocks",
            json!({
                "page_id": parent_id,
                "blocks": [
                    {"kind": "paragraph", "text": "Weekly meal plans live below:"},
                    {"kind": "child_page", "page_id": db_page_id}
                ]
            }),
        );
        assert!(append_parent.ok, "{:?}", append_parent.result);
        let parent_blocks = append_parent.result["blocks"].as_array().unwrap();
        assert_eq!(parent_blocks[1]["kind"], "child_page");
        assert_eq!(parent_blocks[1]["config"]["page_id"], db_page_id);

        // Verify history recorded the MCP agent actor.
        let history = call(&mut s, "page_history", json!({"page_id": db_page_id}));
        assert!(history.ok, "{:?}", history.result);
        assert!(
            history
                .result
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["actor"]["name"] == "Health Coach")
        );

        drop(s);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn guards_active_edits_and_move_page_invariants() {
        let root =
            PathBuf::from("/tmp").join(format!("mcp-guards-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let ws = s.workspace.id.clone();
        let call = |s: &mut State, method: &str, args: Value| {
            let req = Request {
                token: String::new(),
                session_id: "guard-test".into(),
                actor_name: "Agent".into(),
                workspace_id: ws.clone(),
                method: method.into(),
                args,
            };
            process(s, &req, &presence)
        };

        let doc_a = call(
            &mut s,
            "create_page",
            json!({"parent_id": null, "title": "Folder A"}),
        )
        .result["page"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let doc_b = call(
            &mut s,
            "create_page",
            json!({"parent_id": null, "title": "Folder B"}),
        )
        .result["page"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let db_resp = call(
            &mut s,
            "create_database",
            json!({"parent_id": doc_a, "title": "Meals"}),
        );
        assert!(db_resp.ok, "{:?}", db_resp.result);
        let db_page_id = db_resp.result["page"]["id"].as_str().unwrap().to_owned();
        let rec_resp = call(
            &mut s,
            "create_record",
            json!({"page_id": db_page_id, "title": "Monday"}),
        );
        assert!(rec_resp.ok, "{:?}", rec_resp.result);
        let rec_page_id = rec_resp.result["record"]["page_id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Guard: append_blocks rejects database pages.
        assert!(
            !call(
                &mut s,
                "append_blocks",
                json!({"page_id": db_page_id, "blocks": [{"kind": "paragraph", "text": "nope"}]})
            )
            .ok
        );

        // Guard: append_blocks rejects when a block on the page is focused in Moss.
        s.open_page(&doc_a, true);
        s.tabs[s.active].blocks[0].edit.focused = true;
        assert!(
            !call(
                &mut s,
                "append_blocks",
                json!({"page_id": doc_a, "blocks": [{"kind": "paragraph", "text": "blocked"}]})
            )
            .ok
        );
        s.tabs[s.active].blocks[0].edit.focused = false;
        let ok_append = call(
            &mut s,
            "append_blocks",
            json!({"page_id": doc_a, "blocks": [{"kind": "paragraph", "text": "allowed"}]}),
        );
        assert!(ok_append.ok, "{:?}", ok_append.result);
        // Stale expected_blocks is rejected.
        assert!(
            !call(
                &mut s,
                "append_blocks",
                json!({
                    "page_id": doc_a,
                    "expected_blocks": [],
                    "blocks": [{"kind": "paragraph", "text": "stale"}]
                })
            )
            .ok
        );

        // Guard: add_property is rejected when property editor is open for the database.
        s.open_page(&db_page_id, true);
        s.open_database_property(None);
        assert!(
            !call(
                &mut s,
                "add_property",
                json!({"page_id": db_page_id, "name": "Blocked", "kind": "text"})
            )
            .ok
        );
        s.close_database_property();
        assert!(
            call(
                &mut s,
                "add_property",
                json!({"page_id": db_page_id, "name": "Allowed", "kind": "text"})
            )
            .ok
        );

        // move_page: move database from doc_a to doc_b with optimistic concurrency.
        assert!(
            !call(
                &mut s,
                "move_page",
                json!({
                    "page_id": db_page_id,
                    "expected_parent_id": null,
                    "parent_id": doc_b
                })
            )
            .ok
        );
        let moved = call(
            &mut s,
            "move_page",
            json!({
                "page_id": db_page_id,
                "expected_parent_id": doc_a,
                "parent_id": doc_b
            }),
        );
        assert!(moved.ok, "{:?}", moved.result);
        assert_eq!(moved.result["page"]["parent_id"], doc_b);

        // move_page rejects moving a record page and moving a page under a database.
        assert!(
            !call(
                &mut s,
                "move_page",
                json!({
                    "page_id": rec_page_id,
                    "expected_parent_id": db_page_id,
                    "parent_id": doc_b
                })
            )
            .ok
        );
        assert!(
            !call(
                &mut s,
                "move_page",
                json!({
                    "page_id": doc_a,
                    "expected_parent_id": null,
                    "parent_id": db_page_id
                })
            )
            .ok
        );

        // move_page moves back to workspace root (parent_id: null).
        let to_root = call(
            &mut s,
            "move_page",
            json!({
                "page_id": db_page_id,
                "expected_parent_id": doc_b,
                "parent_id": null
            }),
        );
        assert!(to_root.ok, "{:?}", to_root.result);
        assert!(to_root.result["page"]["parent_id"].is_null());

        drop(s);
        fs::remove_dir_all(root).unwrap();
    }

    const TEST_PNG_1X1: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0,
        3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[test]
    fn set_page_cover_and_icon_sync_gallery_and_guard_active_editors() {
        let root =
            PathBuf::from("/tmp").join(format!("mcp-cover-icon-{}", uuid::Uuid::new_v4().simple()));
        let mut s = State::open(root.clone(), None).unwrap();
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let ws = s.workspace.id.clone();

        let call = |s: &mut State, method: &str, args: Value| {
            let req = Request {
                token: String::new(),
                session_id: "session".into(),
                actor_name: "Agent".into(),
                workspace_id: ws.clone(),
                method: method.into(),
                args,
            };
            let preloaded = preload_request_image(&req);
            process_with_preloaded(s, &req, &presence, &preloaded)
        };

        let img_path = root.join("cover.png");
        fs::write(&img_path, TEST_PNG_1X1).unwrap();

        let db_res = call(
            &mut s,
            "create_database",
            json!({"parent_id": null, "title": "Wishlist"}),
        );
        assert!(db_res.ok, "{:?}", db_res.result);
        let db_page_id = db_res.result["page"]["id"].as_str().unwrap().to_owned();

        let rec_res = call(
            &mut s,
            "create_record",
            json!({"page_id": db_page_id, "title": "Leather Jacket"}),
        );
        assert!(rec_res.ok, "{:?}", rec_res.result);
        let rec_id = rec_res.result["record"]["id"].as_str().unwrap().to_owned();
        let rec_page_id = rec_res.result["page"]["id"].as_str().unwrap().to_owned();

        // Open the database in a tab so live gallery_covers and record_icons sync can be verified.
        s.open_page(&db_page_id, true);
        assert!(!s.tab().unwrap().gallery_covers.contains_key(&rec_id));

        // Setting an image cover with expected_cover={"kind":"none"} succeeds and updates live gallery_covers.
        let cover_res = call(
            &mut s,
            "set_page_cover",
            json!({
                "page_id": rec_page_id,
                "kind": "image",
                "file_path": img_path.to_str().unwrap(),
                "position": 0.35,
                "expected_cover": {"kind": "none"}
            }),
        );
        assert!(cover_res.ok, "{:?}", cover_res.result);
        let digest = cover_res.result["asset"].as_str().unwrap().to_owned();
        assert_eq!(s.store.read_cover_image(&digest).unwrap(), TEST_PNG_1X1);
        assert_eq!(
            s.tab().unwrap().gallery_covers.get(&rec_id),
            Some(&moss_core::PageCover::image(digest.clone(), 0.35))
        );

        // Update fit and horizontal focal point in place without re-uploading file_path.
        let fit_res = call(
            &mut s,
            "set_page_cover",
            json!({
                "page_id": rec_page_id,
                "kind": "image",
                "fit": "contain",
                "position_x": 0.25,
                "expected_cover": {"kind": "image", "asset": digest, "position": 0.35}
            }),
        );
        assert!(fit_res.ok, "{:?}", fit_res.result);
        assert_eq!(
            s.tab().unwrap().gallery_covers.get(&rec_id),
            Some(&moss_core::PageCover::Image {
                asset: digest.clone(),
                position: 0.35,
                position_x: 0.25,
                fit: moss_core::CoverFit::Contain,
            })
        );
        assert_eq!(fit_res.result["page"]["cover"]["fit"], "contain");
        assert_eq!(fit_res.result["page"]["cover"]["position_x"], 0.25);

        // Invalid fit and position_x are rejected.
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "image",
                    "fit": "zoom"
                })
            )
            .ok
        );
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "image",
                    "position_x": -0.1
                })
            )
            .ok
        );
        // Reset back to default fit & position_x so downstream expected_cover check stays accurate.
        let reset_res = call(
            &mut s,
            "set_page_cover",
            json!({
                "page_id": rec_page_id,
                "kind": "image",
                "fit": "cover",
                "position_x": 0.5
            }),
        );
        assert!(reset_res.ok, "{:?}", reset_res.result);

        // Stale expected_cover is rejected cleanly.
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "color",
                    "color": "#112233",
                    "expected_cover": {"kind": "none"}
                })
            )
            .ok
        );

        // Invalid fields (bad position, relative path, extra field on wrong kind) are rejected.
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "image",
                    "file_path": img_path.to_str().unwrap(),
                    "position": 1.5
                })
            )
            .ok
        );
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "image",
                    "file_path": "relative.png"
                })
            )
            .ok
        );
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "color",
                    "color": "#112233",
                    "file_path": img_path.to_str().unwrap()
                })
            )
            .ok
        );

        // Active cover editor on the target page blocks MCP cover edits.
        let rec_page = s.store.get_page(&rec_page_id).unwrap().unwrap();
        s.open_page_cover(&rec_page, "anchor");
        assert!(
            !call(
                &mut s,
                "set_page_cover",
                json!({
                    "page_id": rec_page_id,
                    "kind": "none"
                })
            )
            .ok
        );
        assert!(s.finish_page_cover());

        // Switching to gradient and then removing cover updates gallery_covers.
        let grad_res = call(
            &mut s,
            "set_page_cover",
            json!({
                "page_id": rec_page_id,
                "kind": "gradient",
                "start": "#ACC7DF",
                "end": "#EFD3C2",
                "expected_cover": {"kind": "image", "asset": digest, "position": 0.35}
            }),
        );
        assert!(grad_res.ok, "{:?}", grad_res.result);
        assert_eq!(
            s.tab().unwrap().gallery_covers.get(&rec_id),
            Some(&moss_core::PageCover::Gradient {
                start: "#acc7df".into(),
                end: "#efd3c2".into(),
            })
        );
        let clear_res = call(
            &mut s,
            "set_page_cover",
            json!({
                "page_id": rec_page_id,
                "kind": "none"
            }),
        );
        assert!(clear_res.ok, "{:?}", clear_res.result);
        assert!(!s.tab().unwrap().gallery_covers.contains_key(&rec_id));

        // set_page_icon sets emoji on database and record pages, propagates live record_icons, and checks expected_icon.
        let db_icon = call(
            &mut s,
            "set_page_icon",
            json!({
                "page_id": db_page_id,
                "icon": "🎁"
            }),
        );
        assert!(db_icon.ok, "{:?}", db_icon.result);
        assert_eq!(db_icon.result["page"]["icon"], "🎁");

        let rec_icon = call(
            &mut s,
            "set_page_icon",
            json!({
                "page_id": rec_page_id,
                "icon": "🧥",
                "expected_icon": ""
            }),
        );
        assert!(rec_icon.ok, "{:?}", rec_icon.result);
        assert_eq!(
            s.tab()
                .unwrap()
                .record_icons
                .get(&rec_id)
                .map(String::as_str),
            Some("🧥")
        );

        // Stale expected_icon or conflicting icon + file_path is rejected.
        assert!(
            !call(
                &mut s,
                "set_page_icon",
                json!({
                    "page_id": rec_page_id,
                    "icon": "🎁",
                    "expected_icon": ""
                })
            )
            .ok
        );
        assert!(
            !call(
                &mut s,
                "set_page_icon",
                json!({
                    "page_id": rec_page_id,
                    "icon": "🎁",
                    "file_path": img_path.to_str().unwrap()
                })
            )
            .ok
        );

        // Custom image icon upload via file_path stores an asset:<sha256> icon.
        let custom_icon = call(
            &mut s,
            "set_page_icon",
            json!({
                "page_id": rec_page_id,
                "file_path": img_path.to_str().unwrap(),
                "expected_icon": "🧥"
            }),
        );
        assert!(custom_icon.ok, "{:?}", custom_icon.result);
        let icon_digest = custom_icon.result["asset"].as_str().unwrap();
        assert_eq!(
            custom_icon.result["page"]["icon"],
            format!("asset:{icon_digest}")
        );
        assert_eq!(
            s.tab()
                .unwrap()
                .record_icons
                .get(&rec_id)
                .map(String::as_str),
            Some(format!("asset:{icon_digest}").as_str())
        );

        // Active icon picker blocks MCP icon edits; closing it allows clearing the icon.
        s.open_page_icon_picker(&rec_page_id, "anchor");
        assert!(
            !call(
                &mut s,
                "set_page_icon",
                json!({
                    "page_id": rec_page_id,
                    "icon": ""
                })
            )
            .ok
        );
        s.page_icon_picker = None;
        let cleared_icon = call(
            &mut s,
            "set_page_icon",
            json!({
                "page_id": rec_page_id,
                "icon": ""
            }),
        );
        assert!(cleared_icon.ok, "{:?}", cleared_icon.result);
        assert_eq!(cleared_icon.result["page"]["icon"], "");

        drop(s);
        fs::remove_dir_all(root).unwrap();
    }
}
