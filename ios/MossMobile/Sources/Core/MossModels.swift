import Foundation

// MARK: - Dynamic JSON Value

nonisolated public enum JSONValue: Codable, Hashable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let b = try? container.decode(Bool.self) {
            self = .bool(b)
        } else if let n = try? container.decode(Double.self) {
            self = .number(n)
        } else if let s = try? container.decode(String.self) {
            self = .string(s)
        } else if let a = try? container.decode([JSONValue].self) {
            self = .array(a)
        } else if let o = try? container.decode([String: JSONValue].self) {
            self = .object(o)
        } else {
            self = .null
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case .bool(let b): try container.encode(b)
        case .number(let n): try container.encode(n)
        case .string(let s): try container.encode(s)
        case .array(let a): try container.encode(a)
        case .object(let o): try container.encode(o)
        }
    }

    public var stringValue: String? {
        if case .string(let s) = self { return s }
        return nil
    }

    public var boolValue: Bool? {
        if case .bool(let b) = self { return b }
        return nil
    }

    public var numberValue: Double? {
        if case .number(let n) = self { return n }
        return nil
    }

    public var arrayValue: [JSONValue]? {
        if case .array(let a) = self { return a }
        return nil
    }

    public var objectValue: [String: JSONValue]? {
        if case .object(let o) = self { return o }
        return nil
    }

    public subscript(key: String) -> JSONValue? {
        objectValue?[key]
    }
}

// MARK: - Core Entities

nonisolated public struct Workspace: Codable, Hashable, Sendable {
    public let id: String
    public var name: String
    public var icon: String
    public let createdAt: String

    enum CodingKeys: String, CodingKey {
        case id, name, icon
        case createdAt = "created_at"
    }
}

nonisolated public enum PageKind: String, Codable, Hashable, Sendable {
    case document
    case database
    case record
}

nonisolated public enum PageFont: String, Codable, Hashable, Sendable, CaseIterable {
    case `default`
    case serif
    case mono

    public var label: String {
        switch self {
        case .default: "Default"
        case .serif: "Serif"
        case .mono: "Mono"
        }
    }
}

nonisolated public struct PageSettings: Codable, Hashable, Sendable {
    public var font: PageFont
    public var smallText: Bool
    public var fullWidth: Bool

    public init(font: PageFont = .default, smallText: Bool = false, fullWidth: Bool = false) {
        self.font = font
        self.smallText = smallText
        self.fullWidth = fullWidth
    }

    enum CodingKeys: String, CodingKey {
        case font
        case smallText = "small_text"
        case fullWidth = "full_width"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.font = try c.decodeIfPresent(PageFont.self, forKey: .font) ?? .default
        self.smallText = try c.decodeIfPresent(Bool.self, forKey: .smallText) ?? false
        self.fullWidth = try c.decodeIfPresent(Bool.self, forKey: .fullWidth) ?? false
    }
}

nonisolated public struct PageCover: Codable, Hashable, Sendable {
    public let kind: String
    public let color: String?
    public let start: String?
    public let end: String?
    public let asset: String?
    public let position: Double?
}

nonisolated public struct Page: Codable, Hashable, Sendable {
    public let id: String
    public let workspaceId: String
    public var parentId: String?
    public var title: String
    public var icon: String
    public var cover: PageCover?
    public let kind: PageKind
    public let createdAt: String
    public var updatedAt: String
    public var deletedAt: String?
    public var settings: PageSettings

    enum CodingKeys: String, CodingKey {
        case id, title, icon, cover, kind, settings
        case workspaceId = "workspace_id"
        case parentId = "parent_id"
        case createdAt = "created_at"
        case updatedAt = "updated_at"
        case deletedAt = "deleted_at"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        workspaceId = try c.decode(String.self, forKey: .workspaceId)
        parentId = try c.decodeIfPresent(String.self, forKey: .parentId)
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        icon = try c.decodeIfPresent(String.self, forKey: .icon) ?? ""
        cover = try c.decodeIfPresent(PageCover.self, forKey: .cover)
        kind = try c.decodeIfPresent(PageKind.self, forKey: .kind) ?? .document
        createdAt = try c.decodeIfPresent(String.self, forKey: .createdAt) ?? ""
        updatedAt = try c.decodeIfPresent(String.self, forKey: .updatedAt) ?? ""
        deletedAt = try c.decodeIfPresent(String.self, forKey: .deletedAt)
        settings = try c.decodeIfPresent(PageSettings.self, forKey: .settings) ?? PageSettings()
    }

    public var displayTitle: String {
        title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Untitled" : title
    }
}

nonisolated public enum BlockKind: String, Codable, Hashable, Sendable, CaseIterable {
    case paragraph
    case heading1 = "heading1"
    case heading2 = "heading2"
    case heading3 = "heading3"
    case bulletedList = "bulleted_list"
    case numberedList = "numbered_list"
    case todo
    case toggle
    case quote
    case callout
    case code
    case divider
    case image
    case video
    case audio
    case pdf
    case file
    case bookmark
    case embed
    case equation
    case tableOfContents = "table_of_contents"
    case syncedBlock = "synced_block"
    case childPage = "child_page"
    case simpleTable = "simple_table"
    case graph
    case map

    public var label: String {
        switch self {
        case .paragraph: "Text"
        case .heading1: "Heading 1"
        case .heading2: "Heading 2"
        case .heading3: "Heading 3"
        case .bulletedList: "Bulleted list"
        case .numberedList: "Numbered list"
        case .todo: "To-do list"
        case .toggle: "Toggle list"
        case .quote: "Quote"
        case .callout: "Callout"
        case .code: "Code"
        case .divider: "Divider"
        case .image: "Image"
        case .video: "Video"
        case .audio: "Audio"
        case .pdf: "PDF"
        case .file: "File"
        case .bookmark: "Web bookmark"
        case .embed: "Embed"
        case .equation: "Equation"
        case .tableOfContents: "Table of contents"
        case .syncedBlock: "Synced block"
        case .childPage: "Page"
        case .simpleTable: "Table"
        case .graph: "Graph"
        case .map: "Map"
        }
    }
}

nonisolated public struct Block: Codable, Hashable, Sendable {
    public var id: String
    public var pageId: String
    public var kind: BlockKind
    public var text: String
    public var checked: Bool
    public var depth: Int
    public var sortOrder: Int
    public var config: JSONValue

    public init(
        id: String = UUID().uuidString,
        pageId: String,
        kind: BlockKind = .paragraph,
        text: String = "",
        checked: Bool = false,
        depth: Int = 0,
        sortOrder: Int = 0,
        config: JSONValue = .object([:])
    ) {
        self.id = id
        self.pageId = pageId
        self.kind = kind
        self.text = text
        self.checked = checked
        self.depth = depth
        self.sortOrder = sortOrder
        self.config = config
    }

    enum CodingKeys: String, CodingKey {
        case id, kind, text, checked, depth, config
        case pageId = "page_id"
        case sortOrder = "sort_order"
    }
}

// MARK: - Database & Views

nonisolated public enum PropertyKind: String, Codable, Hashable, Sendable, CaseIterable {
    case title
    case text
    case number
    case select
    case multiSelect = "multi_select"
    case status
    case date
    case person
    case files
    case checkbox
    case url
    case email
    case phone
    case relation
    case rollup
    case formula
    case createdTime = "created_time"
    case editedTime = "edited_time"
    case uniqueId = "unique_id"
    case place
    case button

    public var label: String {
        switch self {
        case .title: "Title"
        case .text: "Text"
        case .number: "Number"
        case .select: "Select"
        case .multiSelect: "Multi-select"
        case .status: "Status"
        case .date: "Date"
        case .person: "Person"
        case .files: "Files & media"
        case .checkbox: "Checkbox"
        case .url: "URL"
        case .email: "Email"
        case .phone: "Phone"
        case .relation: "Relation"
        case .rollup: "Rollup"
        case .formula: "Formula"
        case .createdTime: "Created time"
        case .editedTime: "Last edited"
        case .uniqueId: "ID"
        case .place: "Place"
        case .button: "Button"
        }
    }
}

nonisolated public struct Property: Codable, Hashable, Sendable {
    public let id: String
    public var name: String
    public var kind: PropertyKind
    public var config: JSONValue

    public var options: [(name: String, color: String)] {
        guard let arr = config["options"]?.arrayValue else { return [] }
        return arr.compactMap { item in
            if let s = item.stringValue { return (s, "gray") }
            if let name = item["name"]?.stringValue {
                return (name, item["color"]?.stringValue ?? "gray")
            }
            return nil
        }
    }
}

nonisolated public enum ViewKind: String, Codable, Hashable, Sendable, CaseIterable {
    case table
    case board
    case timeline
    case calendar
    case list
    case gallery
    case chart
    case feed
    case map
    case dashboard

    public var label: String {
        switch self {
        case .table: "Table"
        case .board: "Board"
        case .timeline: "Timeline"
        case .calendar: "Calendar"
        case .list: "List"
        case .gallery: "Gallery"
        case .chart: "Chart"
        case .feed: "Feed"
        case .map: "Map"
        case .dashboard: "Dashboard"
        }
    }
}

nonisolated public struct SortRule: Codable, Hashable, Sendable {
    public var propertyId: String
    public var descending: Bool

    enum CodingKeys: String, CodingKey {
        case propertyId = "property_id"
        case descending
    }
}

nonisolated public struct RecordQuery: Codable, Hashable, Sendable {
    public var filter: JSONValue?
    public var sorts: [SortRule]
    public var groupBy: String?
    public var limit: Int
    public var offset: Int

    enum CodingKeys: String, CodingKey {
        case filter, sorts, limit, offset
        case groupBy = "group_by"
    }
}

nonisolated public struct DatabaseView: Codable, Hashable, Sendable {
    public let id: String
    public var name: String
    public var kind: ViewKind
    public var query: RecordQuery
    public var config: JSONValue
}

nonisolated public struct Database: Codable, Hashable, Sendable {
    public let id: String
    public let pageId: String
    public var name: String
    public var properties: [Property]
    public var views: [DatabaseView]

    enum CodingKeys: String, CodingKey {
        case id, name, properties, views
        case pageId = "page_id"
    }
}

nonisolated public struct FormattedChip: Codable, Hashable, Sendable {
    public let label: String
    public let color: String
}

nonisolated public struct FormattedCell: Codable, Hashable, Sendable {
    public let propertyId: String
    public let propertyName: String
    public let kind: PropertyKind
    public let display: String
    public let raw: JSONValue
    public let color: String?
    public let chips: [FormattedChip]?

    enum CodingKeys: String, CodingKey {
        case kind, display, raw, color, chips
        case propertyId = "property_id"
        case propertyName = "property_name"
    }
}

nonisolated public struct MobileRecordRow: Codable, Hashable, Sendable {
    public let id: String
    public let databaseId: String
    public let pageId: String?
    public let title: String
    public let hasBody: Bool
    public let createdAt: String
    public let updatedAt: String
    public let values: [String: JSONValue]
    public let cells: [String: FormattedCell]

    enum CodingKeys: String, CodingKey {
        case id, title, values, cells
        case databaseId = "database_id"
        case pageId = "page_id"
        case hasBody = "has_body"
        case createdAt = "created_at"
        case updatedAt = "updated_at"
    }

    public var displayTitle: String {
        title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "New page" : title
    }
}

nonisolated public struct BoardColumnPayload: Codable, Hashable, Sendable {
    public let key: String
    public let title: String
    public let color: String
    public let count: Int
    public let recordIds: [String]

    enum CodingKeys: String, CodingKey {
        case key, title, color, count
        case recordIds = "record_ids"
    }
}

nonisolated public struct CalendarEventPayload: Codable, Hashable, Sendable {
    public let recordId: String
    public let title: String
    public let date: String
    public let endDate: String?
    public let color: String

    enum CodingKeys: String, CodingKey {
        case title, date, color
        case recordId = "record_id"
        case endDate = "end_date"
    }
}

nonisolated public struct TimelineItemPayload: Codable, Hashable, Sendable {
    public let recordId: String
    public let title: String
    public let startDate: String?
    public let endDate: String?
    public let statusLabel: String?
    public let color: String

    enum CodingKeys: String, CodingKey {
        case title, color
        case recordId = "record_id"
        case startDate = "start_date"
        case endDate = "end_date"
        case statusLabel = "status_label"
    }
}

nonisolated public struct ChartPointPayload: Codable, Hashable, Sendable {
    public let label: String
    public let value: Double
    public let formattedValue: String
    public let color: String
    public let count: Int

    enum CodingKeys: String, CodingKey {
        case label, value, color, count
        case formattedValue = "formatted_value"
    }
}

nonisolated public struct MapPinPayload: Codable, Hashable, Sendable {
    public let recordId: String
    public let title: String
    public let address: String
    public let lat: Double
    public let lng: Double
    public let subtitle: String

    enum CodingKeys: String, CodingKey {
        case title, address, lat, lng, subtitle
        case recordId = "record_id"
    }
}

nonisolated public struct DashboardMetricPayload: Codable, Hashable, Sendable {
    public let label: String
    public let value: String
    public let subtitle: String
}

nonisolated public struct DatabaseViewData: Codable, Hashable, Sendable {
    public let database: Database
    public let activeView: DatabaseView
    public let visiblePropertyIds: [String]
    public let totalCount: Int
    public let records: [MobileRecordRow]
    public let boardColumns: [BoardColumnPayload]?
    public let boardGroupPropertyId: String?
    public let calendarEvents: [CalendarEventPayload]?
    public let timelineItems: [TimelineItemPayload]?
    public let chartPoints: [ChartPointPayload]?
    public let chartType: String?
    public let mapPins: [MapPinPayload]?
    public let dashboardMetrics: [DashboardMetricPayload]?
    public let elapsedMs: Double

    enum CodingKeys: String, CodingKey {
        case database, records
        case activeView = "active_view"
        case visiblePropertyIds = "visible_property_ids"
        case totalCount = "total_count"
        case boardColumns = "board_columns"
        case boardGroupPropertyId = "board_group_property_id"
        case calendarEvents = "calendar_events"
        case timelineItems = "timeline_items"
        case chartPoints = "chart_points"
        case chartType = "chart_type"
        case mapPins = "map_pins"
        case dashboardMetrics = "dashboard_metrics"
        case elapsedMs = "elapsed_ms"
    }
}

// MARK: - Home, Page Open, Comments, Search & Prefs

nonisolated public struct SidebarNode: Codable, Hashable, Sendable {
    public let page: Page
    public let hasChildren: Bool
    public let isFavorite: Bool

    enum CodingKeys: String, CodingKey {
        case page
        case hasChildren = "has_children"
        case isFavorite = "is_favorite"
    }
}

nonisolated public struct CustomSectionResolved: Codable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let pages: [SidebarNode]
}

nonisolated public struct LocalPerson: Codable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let email: String
    public let role: String
    public let color: String
}

nonisolated public struct DatabaseTemplate: Codable, Hashable, Sendable {
    public let id: String
    public let databaseId: String
    public let name: String
    public let icon: String

    enum CodingKeys: String, CodingKey {
        case id, name, icon
        case databaseId = "database_id"
    }
}

nonisolated public struct LocalAutomation: Codable, Hashable, Sendable {
    public let id: String
    public let databaseId: String
    public let name: String
    public let trigger: String
    public let action: String
    public let enabled: Bool

    enum CodingKeys: String, CodingKey {
        case id, name, trigger, action, enabled
        case databaseId = "database_id"
    }
}

nonisolated public struct MobilePrefs: Codable, Hashable, Sendable {
    public var activeWorkspaceId: String?
    public var theme: String
    public var startWeekOnMonday: Bool
    public var reminderNotifications: Bool
    public var commentNotifications: Bool
    public var people: [LocalPerson]

    enum CodingKeys: String, CodingKey {
        case theme, people
        case activeWorkspaceId = "active_workspace_id"
        case startWeekOnMonday = "start_week_on_monday"
        case reminderNotifications = "reminder_notifications"
        case commentNotifications = "comment_notifications"
    }
}

nonisolated public struct HomeSnapshot: Codable, Hashable, Sendable {
    public let workspaces: [Workspace]
    public let activeWorkspace: Workspace
    public let recents: [SidebarNode]
    public let favorites: [SidebarNode]
    public let customSections: [CustomSectionResolved]
    public let privatePages: [SidebarNode]
    public let privateTotalCount: Int
    public let privateLimit: Int?
    public let recentsLimit: Int?
    public let collapsedSections: [String]
    public let hiddenSections: [String]
    public let prefs: MobilePrefs
    public let elapsedMs: Double

    enum CodingKeys: String, CodingKey {
        case workspaces, recents, favorites, prefs
        case activeWorkspace = "active_workspace"
        case customSections = "custom_sections"
        case privatePages = "private_pages"
        case privateTotalCount = "private_total_count"
        case privateLimit = "private_limit"
        case recentsLimit = "recents_limit"
        case collapsedSections = "collapsed_sections"
        case hiddenSections = "hidden_sections"
        case elapsedMs = "elapsed_ms"
    }
}

nonisolated public struct BreadcrumbItem: Codable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let icon: String
    public let kind: PageKind
}

nonisolated public struct RecordContextPayload: Codable, Hashable, Sendable {
    public let database: Database
    public let record: MobileRecordRow
}

nonisolated public struct OpenPagePayload: Codable, Hashable, Sendable {
    public let page: Page
    public let breadcrumb: [BreadcrumbItem]
    public let blocks: [Block]
    public let childPages: [Page]
    public let isFavorite: Bool
    public let isLocked: Bool
    public let wordCount: Int
    public let commentCount: Int
    public let databaseView: DatabaseViewData?
    public let recordContext: RecordContextPayload?
    public let elapsedMs: Double

    enum CodingKeys: String, CodingKey {
        case page, breadcrumb, blocks
        case childPages = "child_pages"
        case isFavorite = "is_favorite"
        case isLocked = "is_locked"
        case wordCount = "word_count"
        case commentCount = "comment_count"
        case databaseView = "database_view"
        case recordContext = "record_context"
        case elapsedMs = "elapsed_ms"
    }
}

nonisolated public struct SearchHit: Codable, Hashable, Sendable {
    public let pageId: String
    public let workspaceId: String
    public let title: String
    public let snippet: String
    public let kind: PageKind

    enum CodingKeys: String, CodingKey {
        case title, snippet, kind
        case pageId = "page_id"
        case workspaceId = "workspace_id"
    }
}

nonisolated public struct CommentMessage: Codable, Hashable, Sendable {
    public let id: String
    public let author: String
    public let text: String
    public let createdAt: String

    enum CodingKeys: String, CodingKey {
        case id, author, text
        case createdAt = "created_at"
    }
}

nonisolated public struct CommentThread: Codable, Hashable, Sendable {
    public let id: String
    public let resolved: Bool
    public let createdAt: String
    public let messages: [CommentMessage]

    enum CodingKeys: String, CodingKey {
        case id, resolved, messages
        case createdAt = "created_at"
    }
}

nonisolated public struct DatabaseSummary: Codable, Hashable, Sendable {
    public let databaseId: String
    public let pageId: String
    public let name: String
    public let icon: String
    public let viewCount: Int
    public let propertyCount: Int

    enum CodingKeys: String, CodingKey {
        case name, icon
        case databaseId = "database_id"
        case pageId = "page_id"
        case viewCount = "view_count"
        case propertyCount = "property_count"
    }
}

nonisolated public struct CreateRecordResponse: Codable, Hashable, Sendable {
    public let page: Page
}

nonisolated public struct SyncStatusPayload: Codable, Hashable, Sendable {
    public let enabled: Bool
    public let syncing: Bool
    public let vaultId: String?
    public let relayUrl: String?
    public let pairingUri: String?
    public let lastServerSeq: Int64
    public let pendingOutbox: Int
    public let lastError: String?
    public let lastSyncAt: String?
    public let remoteCommitGen: UInt64

    enum CodingKeys: String, CodingKey {
        case enabled, syncing
        case vaultId = "vault_id"
        case relayUrl = "relay_url"
        case pairingUri = "pairing_uri"
        case lastServerSeq = "last_server_seq"
        case pendingOutbox = "pending_outbox"
        case lastError = "last_error"
        case lastSyncAt = "last_sync_at"
        case remoteCommitGen = "remote_commit_gen"
    }
}
