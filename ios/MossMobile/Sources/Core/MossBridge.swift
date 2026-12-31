import Foundation
import MossMobileFFI

public enum MossBridgeError: Error, LocalizedError {
    case openFailed(String)
    case encodingFailed(String)
    case remoteError(String)
    case decodingFailed(String)

    public var errorDescription: String? {
        switch self {
        case .openFailed(let m): "Could not open Moss database: \(m)"
        case .encodingFailed(let m): "Request encoding failed: \(m)"
        case .remoteError(let m): m
        case .decodingFailed(let m): "Response decoding failed: \(m)"
        }
    }
}

nonisolated private struct FFIEnvelope<T: Decodable>: Decodable {
    let ok: Bool
    let data: T?
    let error: String?
}

public final class MossBridge {
    private nonisolated(unsafe) let handle: OpaquePointer
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()
    public let dataDirectory: URL

    public static let shared: MossBridge = {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let dir = base.appendingPathComponent("MossMobile", isDirectory: true)
        do {
            return try MossBridge(dataDirectory: dir)
        } catch {
            fatalError("Failed to initialize MossBridge: \(error)")
        }
    }()

    public init(dataDirectory: URL) throws {
        self.dataDirectory = dataDirectory
        var errPtr: UnsafeMutablePointer<CChar>?
        let ptr = dataDirectory.path.withCString { cPath in
            moss_open(cPath, &errPtr)
        }
        if let errPtr {
            let msg = String(cString: errPtr)
            moss_string_free(errPtr)
            throw MossBridgeError.openFailed(msg)
        }
        guard let ptr else {
            throw MossBridgeError.openFailed("unknown error")
        }
        self.handle = ptr
    }

    deinit {
        moss_close(handle)
    }

    public func invoke<T: Decodable>(_ op: String, payload: [String: Any] = [:]) throws -> T {
        let body: [String: Any] = ["op": op, "payload": payload]
        let reqData: Data
        do {
            reqData = try JSONSerialization.data(withJSONObject: body, options: [])
        } catch {
            throw MossBridgeError.encodingFailed(error.localizedDescription)
        }
        guard let reqString = String(data: reqData, encoding: .utf8) else {
            throw MossBridgeError.encodingFailed("UTF-8 encoding error")
        }
        guard let rawResp = reqString.withCString({ cReq in
            moss_invoke(handle, cReq)
        }) else {
            throw MossBridgeError.remoteError("null response from moss_invoke")
        }
        defer { moss_string_free(rawResp) }
        let respData = Data(String(cString: rawResp).utf8)
        let envelope: FFIEnvelope<T>
        do {
            envelope = try decoder.decode(FFIEnvelope<T>.self, from: respData)
        } catch {
            throw MossBridgeError.decodingFailed("\(op): \(error)")
        }
        if !envelope.ok {
            throw MossBridgeError.remoteError(envelope.error ?? "unknown error")
        }
        guard let data = envelope.data else {
            throw MossBridgeError.decodingFailed("\(op): missing data payload")
        }
        return data
    }

    // MARK: - Typed Convenience API

    public func homeSnapshot(workspaceId: String? = nil) throws -> HomeSnapshot {
        var payload: [String: Any] = [:]
        if let workspaceId { payload["workspace_id"] = workspaceId }
        return try invoke("get_home_snapshot", payload: payload)
    }

    public func pageChildren(workspaceId: String, parentId: String) throws -> [SidebarNode] {
        try invoke("get_page_children", payload: [
            "workspace_id": workspaceId,
            "parent_id": parentId
        ])
    }

    public func openPage(pageId: String, viewId: String? = nil, recordVisit: Bool = true) throws -> OpenPagePayload {
        var payload: [String: Any] = [
            "page_id": pageId,
            "record_visit": recordVisit
        ]
        if let viewId { payload["view_id"] = viewId }
        return try invoke("open_page", payload: payload)
    }

    public func createPage(
        workspaceId: String,
        parentId: String? = nil,
        title: String = "",
        icon: String = "",
        kind: PageKind = .document
    ) throws -> Page {
        var payload: [String: Any] = [
            "workspace_id": workspaceId,
            "title": title,
            "icon": icon,
            "kind": kind.rawValue
        ]
        if let parentId { payload["parent_id"] = parentId }
        return try invoke("create_page", payload: payload)
    }

    public func updatePage(
        pageId: String,
        title: String? = nil,
        icon: String? = nil,
        font: PageFont? = nil,
        smallText: Bool? = nil,
        fullWidth: Bool? = nil,
        cover: [String: Any]? = nil,
        clearCover: Bool = false
    ) throws -> Page {
        var payload: [String: Any] = ["page_id": pageId]
        if let title { payload["title"] = title }
        if let icon { payload["icon"] = icon }
        if let font { payload["font"] = font.rawValue }
        if let smallText { payload["small_text"] = smallText }
        if let fullWidth { payload["full_width"] = fullWidth }
        if clearCover {
            payload["cover"] = NSNull()
        } else if let cover {
            payload["cover"] = cover
        }
        return try invoke("update_page", payload: payload)
    }

    public func duplicatePage(pageId: String) throws -> Page {
        try invoke("duplicate_page", payload: ["page_id": pageId])
    }

    public func deletePage(pageId: String) throws {
        let _: JSONValue = try invoke("delete_page", payload: ["page_id": pageId])
    }

    public func restorePage(pageId: String) throws {
        let _: JSONValue = try invoke("restore_page", payload: ["page_id": pageId])
    }

    public func listTrash(workspaceId: String, query: String = "") throws -> [Page] {
        try invoke("list_trash", payload: ["workspace_id": workspaceId, "query": query])
    }

    public func saveBlocks(pageId: String, blocks: [Block]) throws -> [Block] {
        let encoded = try encoder.encode(blocks)
        let rawArray = try JSONSerialization.jsonObject(with: encoded)
        return try invoke("save_blocks", payload: ["page_id": pageId, "blocks": rawArray])
    }

    public func setTodoChecked(pageId: String, blockId: String, checked: Bool) throws {
        let _: JSONValue = try invoke("set_todo_checked", payload: [
            "page_id": pageId,
            "block_id": blockId,
            "checked": checked
        ])
    }

    public func toggleFavorite(workspaceId: String, pageId: String) throws -> Bool {
        let res: JSONValue = try invoke("toggle_favorite", payload: [
            "workspace_id": workspaceId,
            "page_id": pageId
        ])
        return res["is_favorite"]?.boolValue ?? false
    }

    public func toggleLockPage(pageId: String) throws -> Bool {
        let res: JSONValue = try invoke("toggle_lock_page", payload: ["page_id": pageId])
        return res["is_locked"]?.boolValue ?? false
    }

    public func setSectionLimit(workspaceId: String, section: String, limit: Int?) throws {
        var payload: [String: Any] = ["workspace_id": workspaceId, "section": section]
        if let limit {
            payload["limit"] = limit
        } else {
            payload["limit"] = NSNull()
        }
        let _: JSONValue = try invoke("set_section_limit", payload: payload)
    }

    public func toggleSectionCollapsed(key: String) throws -> Bool {
        let res: JSONValue = try invoke("toggle_section_collapsed", payload: ["key": key])
        return res["collapsed"]?.boolValue ?? false
    }

    public func setSectionHidden(workspaceId: String, section: String, hidden: Bool) throws {
        let _: JSONValue = try invoke("set_section_hidden", payload: [
            "workspace_id": workspaceId,
            "section": section,
            "hidden": hidden
        ])
    }

    public func search(query: String, workspaceId: String?) throws -> [SearchHit] {
        var payload: [String: Any] = ["query": query, "limit": 50]
        if let workspaceId { payload["workspace_id"] = workspaceId }
        return try invoke("search", payload: payload)
    }

    // MARK: - Comments

    public func listComments(workspaceId: String, pageId: String) throws -> [CommentThread] {
        try invoke("list_comments", payload: ["workspace_id": workspaceId, "page_id": pageId])
    }

    public func createComment(workspaceId: String, pageId: String, text: String, blockId: String? = nil) throws -> CommentThread {
        var payload: [String: Any] = [
            "workspace_id": workspaceId,
            "page_id": pageId,
            "text": text,
            "author": "Oscar"
        ]
        if let blockId { payload["block_id"] = blockId }
        return try invoke("create_comment", payload: payload)
    }

    public func replyComment(workspaceId: String, threadId: String, text: String) throws {
        let _: JSONValue = try invoke("reply_comment", payload: [
            "workspace_id": workspaceId,
            "thread_id": threadId,
            "text": text,
            "author": "Oscar"
        ])
    }

    public func resolveComment(workspaceId: String, threadId: String, resolved: Bool) throws {
        let _: JSONValue = try invoke("resolve_comment", payload: [
            "workspace_id": workspaceId,
            "thread_id": threadId,
            "resolved": resolved
        ])
    }

    // MARK: - Databases

    public func databaseViewData(
        databaseId: String,
        viewId: String? = nil,
        search: String = "",
        offset: Int = 0,
        limit: Int = 200
    ) throws -> DatabaseViewData {
        var payload: [String: Any] = [
            "database_id": databaseId,
            "search": search,
            "offset": offset,
            "limit": limit
        ]
        if let viewId { payload["view_id"] = viewId }
        return try invoke("get_database_view_data", payload: payload)
    }

    public func createRecord(
        databaseId: String,
        title: String = "",
        values: [String: Any] = [:],
        templateId: String? = nil
    ) throws -> Page {
        var payload: [String: Any] = [
            "database_id": databaseId,
            "title": title,
            "values": values
        ]
        if let templateId { payload["template_id"] = templateId }
        let res: CreateRecordResponse = try invoke("create_record", payload: payload)
        return res.page
    }

    public func ensureRecordPage(recordId: String) throws -> Page {
        try invoke("ensure_record_page", payload: ["record_id": recordId])
    }

    public func updateRecord(recordId: String, title: String? = nil, values: [String: Any]? = nil) throws {
        var payload: [String: Any] = ["record_id": recordId]
        if let title { payload["title"] = title }
        if let values { payload["values"] = values }
        let _: JSONValue = try invoke("update_record", payload: payload)
    }

    public func executeRecordButton(databaseId: String, recordId: String, propertyId: String) throws {
        let _: JSONValue = try invoke("execute_record_button", payload: [
            "database_id": databaseId,
            "record_id": recordId,
            "property_id": propertyId
        ])
    }

    public func deleteRecord(recordId: String) throws {
        let _: JSONValue = try invoke("delete_record", payload: [
            "record_id": recordId
        ])
    }

    public func createView(databaseId: String, name: String, kind: ViewKind) throws -> Database {
        try invoke("create_view", payload: [
            "database_id": databaseId,
            "name": name,
            "kind": kind.rawValue
        ])
    }

    public func deleteView(databaseId: String, viewId: String) throws -> Database {
        try invoke("delete_view", payload: ["database_id": databaseId, "view_id": viewId])
    }

    public func updateView(
        databaseId: String,
        viewId: String,
        name: String? = nil,
        kind: ViewKind? = nil,
        groupBy: String? = nil,
        clearGroupBy: Bool = false,
        configPatch: [String: Any]? = nil,
        query: RecordQuery? = nil
    ) throws -> Database {
        var payload: [String: Any] = [
            "database_id": databaseId,
            "view_id": viewId
        ]
        if let name { payload["name"] = name }
        if let kind { payload["kind"] = kind.rawValue }
        if clearGroupBy {
            payload["group_by"] = ""
        } else if let groupBy {
            payload["group_by"] = groupBy
        }
        if let configPatch { payload["config_patch"] = configPatch }
        if let query {
            let data = try encoder.encode(query)
            payload["query"] = try JSONSerialization.jsonObject(with: data)
        }
        return try invoke("update_view", payload: payload)
    }

    public func addProperty(databaseId: String, name: String, kind: PropertyKind) throws -> Database {
        try invoke("add_property", payload: [
            "database_id": databaseId,
            "name": name,
            "kind": kind.rawValue
        ])
    }

    public func renameProperty(databaseId: String, propertyId: String, name: String) throws -> Database {
        try invoke("rename_property", payload: [
            "database_id": databaseId,
            "property_id": propertyId,
            "name": name
        ])
    }

    public func deleteProperty(databaseId: String, propertyId: String) throws -> Database {
        try invoke("delete_property", payload: [
            "database_id": databaseId,
            "property_id": propertyId
        ])
    }

    public func listDatabases(workspaceId: String) throws -> [DatabaseSummary] {
        try invoke("list_databases", payload: ["workspace_id": workspaceId])
    }

    public func listTemplates(databaseId: String) throws -> [DatabaseTemplate] {
        try invoke("list_templates", payload: ["database_id": databaseId])
    }

    public func createTemplate(databaseId: String, name: String, icon: String = "📄") throws -> DatabaseTemplate {
        try invoke("create_template", payload: [
            "database_id": databaseId,
            "name": name,
            "icon": icon
        ])
    }

    public func listAutomations(databaseId: String) throws -> [LocalAutomation] {
        try invoke("list_automations", payload: ["database_id": databaseId])
    }

    public func toggleAutomation(id: String) throws {
        let _: JSONValue = try invoke("toggle_automation", payload: ["id": id])
    }

    public func createAutomation(databaseId: String, name: String, trigger: String, action: String) throws -> LocalAutomation {
        try invoke("create_automation", payload: [
            "database_id": databaseId,
            "name": name,
            "trigger": trigger,
            "action": action
        ])
    }

    // MARK: - Workspaces, Archive & Prefs

    public func updateWorkspace(workspaceId: String, name: String? = nil, icon: String? = nil) throws -> Workspace {
        var payload: [String: Any] = ["workspace_id": workspaceId]
        if let name { payload["name"] = name }
        if let icon { payload["icon"] = icon }
        return try invoke("update_workspace", payload: payload)
    }

    public func createWorkspace(name: String, icon: String = "🌿") throws -> Workspace {
        try invoke("create_workspace", payload: ["name": name, "icon": icon])
    }

    public func exportWorkspaceArchive(workspaceId: String) throws -> String {
        let res: JSONValue = try invoke("export_workspace_archive", payload: ["workspace_id": workspaceId])
        guard let s = res["archive"]?.stringValue else {
            throw MossBridgeError.decodingFailed("archive string missing")
        }
        return s
    }

    public func importWorkspaceArchive(_ archive: String) throws -> Workspace {
        try invoke("import_workspace_archive", payload: ["archive": archive])
    }

    public func mobilePrefs() throws -> MobilePrefs {
        try invoke("get_mobile_prefs")
    }

    public func updateMobilePrefs(
        theme: String? = nil,
        startWeekOnMonday: Bool? = nil,
        reminderNotifications: Bool? = nil,
        commentNotifications: Bool? = nil,
        activeWorkspaceId: String? = nil
    ) throws -> MobilePrefs {
        var payload: [String: Any] = [:]
        if let theme { payload["theme"] = theme }
        if let startWeekOnMonday { payload["start_week_on_monday"] = startWeekOnMonday }
        if let reminderNotifications { payload["reminder_notifications"] = reminderNotifications }
        if let commentNotifications { payload["comment_notifications"] = commentNotifications }
        if let activeWorkspaceId { payload["active_workspace_id"] = activeWorkspaceId }
        return try invoke("update_mobile_prefs", payload: payload)
    }

    public func addPerson(name: String, email: String, role: String) throws -> LocalPerson {
        try invoke("add_person", payload: ["name": name, "email": email, "role": role])
    }

    public func removePerson(id: String) throws {
        let _: JSONValue = try invoke("remove_person", payload: ["id": id])
    }

    // MARK: - Local-First Cloud Sync

    public static let defaultSyncRelayURL = "https://moss-sync-relay.oscardobsonbrown.workers.dev"

    public func syncStatus() throws -> SyncStatusPayload {
        try invoke("sync_status")
    }

    public func syncCreateVault(relayUrl: String = defaultSyncRelayURL) throws -> SyncStatusPayload {
        try invoke("sync_create_vault", payload: ["relay_url": relayUrl])
    }

    public func syncPairVault(pairingUri: String) throws -> SyncStatusPayload {
        try invoke("sync_pair_vault", payload: ["pairing_uri": pairingUri])
    }

    public func syncNow() throws -> SyncStatusPayload {
        try invoke("sync_now")
    }

    public func syncDisconnect() throws -> SyncStatusPayload {
        try invoke("sync_disconnect")
    }
}
