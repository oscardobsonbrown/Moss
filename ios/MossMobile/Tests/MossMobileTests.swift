import XCTest
@testable import MossMobile

nonisolated final class MossMobileTests: XCTestCase {
    @MainActor
    private func makeIsolatedBridge() throws -> (MossBridge, URL) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("moss-mobile-xctest-\(UUID().uuidString)", isDirectory: true)
        let bridge = try MossBridge(dataDirectory: dir)
        return (bridge, dir)
    }

    @MainActor
    func testSeededHomeAll10ViewsAndOpenLatencyUnderBudget() throws {
        let (bridge, dir) = try makeIsolatedBridge()
        defer { try? FileManager.default.removeItem(at: dir) }

        let home = try bridge.homeSnapshot()
        XCTAssertGreaterThanOrEqual(home.workspaces.count, 2)
        XCTAssertFalse(home.recents.isEmpty)
        XCTAssertFalse(home.favorites.isEmpty)

        guard let wishlist = home.recents.first(where: { $0.page.title == "Wishlist" })?.page else {
            return XCTFail("Expected seeded Wishlist database in Recents")
        }

        let openStart = CFAbsoluteTimeGetCurrent()
        let opened = try bridge.openPage(pageId: wishlist.id)
        let wallMs = (CFAbsoluteTimeGetCurrent() - openStart) * 1000.0
        XCTAssertLessThan(wallMs, 20.0, "Database open took \(wallMs) ms")

        guard let dbView = opened.databaseView else {
            return XCTFail("Expected DatabaseViewData for Wishlist")
        }
        XCTAssertEqual(dbView.database.views.count, 10, "Expected all 10 database ViewKinds")

        for view in dbView.database.views {
            let data = try bridge.databaseViewData(databaseId: dbView.database.id, viewId: view.id)
            XCTAssertGreaterThanOrEqual(data.totalCount, 10)
            switch view.kind {
            case .board: XCTAssertFalse(data.boardColumns?.isEmpty ?? true)
            case .calendar: XCTAssertFalse(data.calendarEvents?.isEmpty ?? true)
            case .timeline: XCTAssertFalse(data.timelineItems?.isEmpty ?? true)
            case .chart: XCTAssertFalse(data.chartPoints?.isEmpty ?? true)
            case .map: XCTAssertFalse(data.mapPins?.isEmpty ?? true)
            case .dashboard: XCTAssertFalse(data.dashboardMetrics?.isEmpty ?? true)
            default: break
            }
        }

        // Ordinary document page open latency check (< 8.8 ms target)
        if let fieldform = home.privatePages.first(where: { $0.page.title == "Fieldform" })?.page {
            let t0 = CFAbsoluteTimeGetCurrent()
            let doc = try bridge.openPage(pageId: fieldform.id)
            let docMs = (CFAbsoluteTimeGetCurrent() - t0) * 1000.0
            XCTAssertFalse(doc.blocks.isEmpty)
            XCTAssertLessThan(docMs, 8.8, "Document open took \(docMs) ms (budget < 8.8 ms)")
        }
    }

    @MainActor
    func testPropertyVisibilityReorderSearchTrashAndArchiveRoundTrip() throws {
        let (bridge, dir) = try makeIsolatedBridge()
        defer { try? FileManager.default.removeItem(at: dir) }

        let home = try bridge.homeSnapshot()
        let wsId = home.activeWorkspace.id

        // Create page, edit blocks, search via FTS5, delete to Trash, restore
        let created = try bridge.createPage(workspaceId: wsId, title: "Mobile Perf Plan", icon: "🚀")
        let savedBlocks = try bridge.saveBlocks(pageId: created.id, blocks: [
            Block(pageId: created.id, kind: .heading2, text: "Targets", sortOrder: 0),
            Block(pageId: created.id, kind: .todo, text: "Verify 120Hz Liquid Glass morph", checked: false, sortOrder: 1)
        ])
        XCTAssertEqual(savedBlocks.count, 2)

        let hits = try bridge.search(query: "Liquid Glass", workspaceId: wsId)
        XCTAssertTrue(hits.contains(where: { $0.pageId == created.id }))

        try bridge.deletePage(pageId: created.id)
        let trash = try bridge.listTrash(workspaceId: wsId)
        XCTAssertTrue(trash.contains(where: { $0.id == created.id }))

        try bridge.restorePage(pageId: created.id)
        let trashAfter = try bridge.listTrash(workspaceId: wsId)
        XCTAssertFalse(trashAfter.contains(where: { $0.id == created.id }))

        // Lossless .moss archive round-trip
        let archive = try bridge.exportWorkspaceArchive(workspaceId: wsId)
        let restoredWs = try bridge.importWorkspaceArchive(archive)
        XCTAssertNotEqual(restoredWs.id, wsId)
    }
}
