import XCTest

final class MossMobileUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = true
    }

    @MainActor
    func testSmoothWalkthrough() throws {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
        pause(1.0)

        // 1. Horizontal swipe Home <-> Meetings (morphing Liquid Glass top pill)
        app.swipeLeft(velocity: .slow)
        pause(0.9)
        app.swipeRight(velocity: .slow)
        pause(0.8)

        // 2. Expand Command Centre in Private tree & collapse
        let privateExpand = app.cells.containing(.staticText, identifier: "Command Centre").allElementsBoundByIndex.last
        if let row = privateExpand, row.exists {
            let caret = row.buttons.firstMatch
            if caret.exists {
                caret.tap()
                pause(0.9)
                caret.tap()
                pause(0.6)
            }
        }

        // 3. Open Fieldform document page -> scroll to reveal sticky header -> Actions sheet -> Serif font -> Back
        let fieldform = app.staticTexts["Fieldform"].firstMatch
        if fieldform.waitForExistence(timeout: 3) {
            fieldform.tap()
            pause(0.9)
            app.swipeUp(velocity: .slow)
            pause(0.7)
            app.swipeDown(velocity: .slow)
            pause(0.6)

            // Open Page Actions sheet
            let moreBtn = app.buttons["moss.page.more"]
            if moreBtn.exists {
                moreBtn.tap()
                pause(0.9)
                let serif = app.staticTexts["Serif"]
                if serif.exists {
                    serif.tap()
                    pause(0.7)
                }
                let def = app.staticTexts["Default"]
                if def.exists {
                    def.tap()
                    pause(0.5)
                }
                // Pull down sheet to dismiss
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.48))
                    .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.92)))
                pause(0.7)
            }

            // Pop back to Home via Back button
            let back = app.buttons["Back"]
            if back.exists {
                back.tap()
                pause(0.8)
            }
        }

        // 4. Open Wishlist Database (Gallery view) -> scroll cards
        let wishlist = app.staticTexts["Wishlist"].firstMatch
        if wishlist.waitForExistence(timeout: 3) {
            wishlist.tap()
            pause(0.9)
            app.swipeUp(velocity: .slow)
            pause(0.7)
            app.swipeDown(velocity: .slow)
            pause(0.6)

            // 5. Open View Settings -> Property visibility -> Layout -> back -> dismiss
            let settingsBtn = app.buttons["moss.db.settings"]
            if settingsBtn.exists {
                settingsBtn.tap()
                pause(0.9)
                let propVis = app.staticTexts["Property visibility"]
                if propVis.waitForExistence(timeout: 2) {
                    propVis.tap()
                    pause(0.9)
                    app.buttons.firstMatch.tap()
                    pause(0.6)
                }
                let layoutRow = app.staticTexts["Layout"]
                if layoutRow.waitForExistence(timeout: 2) {
                    layoutRow.tap()
                    pause(1.0)
                    app.buttons.firstMatch.tap()
                    pause(0.5)
                }
                // Dismiss Settings sheet
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.14))
                    .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.92)))
                pause(0.7)
            }

            // 6. Switch views via View Switcher: Details (Table) -> Board -> Timeline -> Spend Chart -> Overview (Dashboard)
            for viewName in ["Details", "Board", "Timeline", "Spend Chart", "Overview"] {
                let switcher = app.buttons["moss.db.viewSwitcher"]
                if switcher.waitForExistence(timeout: 2) {
                    switcher.tap()
                    pause(0.6)
                    let target = app.staticTexts[viewName].firstMatch
                    if target.waitForExistence(timeout: 2) {
                        target.tap()
                        pause(1.0)
                    }
                }
            }

            // Switch back to Details (Table) and open Running Shoes record
            let switcher = app.buttons["moss.db.viewSwitcher"]
            if switcher.exists {
                switcher.tap()
                pause(0.5)
                let details = app.staticTexts["Details"].firstMatch
                if details.waitForExistence(timeout: 2) {
                    details.tap()
                    pause(0.8)
                }
            }

            let runningShoes = app.staticTexts["Running Shoes"].firstMatch
            if runningShoes.exists {
                runningShoes.tap()
                pause(1.0)
                let moreProps = app.buttons.matching(NSPredicate(format: "label CONTAINS 'more properties'")).firstMatch
                if moreProps.exists {
                    moreProps.tap()
                    pause(0.8)
                }
                // Tap bottom-left Home icon to jump straight back to Home!
                let homeBtn = app.buttons["moss.bottom.home"]
                if homeBtn.exists {
                    homeBtn.tap()
                    pause(0.9)
                }
            }
        }

        // 7. Tap bottom Search pill -> type "HYPRA" -> dismiss
        let searchBtn = app.buttons["moss.bottom.search"]
        if searchBtn.waitForExistence(timeout: 2) {
            searchBtn.tap()
            pause(0.7)
            let field = app.textFields.firstMatch
            if field.waitForExistence(timeout: 2) {
                field.typeText("HYPRA")
                pause(0.9)
            }
            let done = app.buttons["Done"]
            if done.exists {
                done.tap()
                pause(0.7)
            }
        }

        // 8. Tap top-left Workspace Liquid Glass popover menu
        let wsBtn = app.buttons["moss.top.workspace"]
        if wsBtn.exists {
            wsBtn.tap()
            pause(1.1)
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.5)).tap()
            pause(0.6)
        }
    }

    private func pause(_ seconds: TimeInterval) {
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
    }
}
