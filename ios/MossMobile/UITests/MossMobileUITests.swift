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
        pause(0.4)

        // 1. Horizontal swipe Home <-> Meetings at natural thumb speed
        app.swipeLeft(velocity: .fast)
        pause(0.35)
        app.swipeRight(velocity: .fast)
        pause(0.35)

        // 2. Open Fieldform document -> natural scroll under progressive blur header -> Actions sheet -> Back
        let fieldform = app.staticTexts["Fieldform"].firstMatch
        if fieldform.waitForExistence(timeout: 3) {
            fieldform.tap()
            pause(0.4)
            app.swipeUp(velocity: .default)
            pause(0.35)
            app.swipeDown(velocity: .default)
            pause(0.3)

            let moreBtn = app.buttons["moss.page.more"]
            if moreBtn.exists {
                moreBtn.tap()
                pause(0.4)
                let serif = app.staticTexts["Serif"]
                if serif.exists {
                    serif.tap()
                    pause(0.3)
                }
                let def = app.staticTexts["Default"]
                if def.exists {
                    def.tap()
                    pause(0.25)
                }
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
                    .press(
                        forDuration: 0.02,
                        thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.92)),
                        withVelocity: .fast,
                        thenHoldForDuration: 0
                    )
                pause(0.3)
            }

            let back = app.buttons["Back"]
            if back.exists {
                back.tap()
                pause(0.35)
            }
        }

        // 3. Expand Command Centre in Private tree if Wishlist is not already visible
        if !app.staticTexts["Wishlist"].firstMatch.exists {
            let cmdRow = app.cells.containing(.staticText, identifier: "Command Centre").allElementsBoundByIndex.last
            if let row = cmdRow, row.exists {
                let caret = row.buttons.firstMatch
                if caret.exists {
                    caret.tap()
                    pause(0.4)
                }
            }
        }

        // 4. Open Wishlist Database -> scroll views -> View Settings -> Record Page -> Home jump
        let wishlist = app.staticTexts["Wishlist"].firstMatch
        if wishlist.waitForExistence(timeout: 3) {
            wishlist.tap()
            pause(0.4)

            for viewName in ["Details", "Gallery", "Board", "Timeline", "Spend Chart", "Overview"] {
                let switcher = app.buttons["moss.db.viewSwitcher"]
                if switcher.waitForExistence(timeout: 2) {
                    switcher.tap()
                    pause(0.25)
                    let target = app.staticTexts[viewName].firstMatch
                    if target.waitForExistence(timeout: 2) {
                        target.tap()
                        pause(0.4)
                        if viewName == "Details" || viewName == "Gallery" {
                            app.swipeUp(velocity: .default)
                            pause(0.3)
                            app.swipeDown(velocity: .default)
                            pause(0.25)
                        }
                    }
                }
            }

            let settingsBtn = app.buttons["moss.db.settings"]
            if settingsBtn.exists {
                settingsBtn.tap()
                pause(0.35)
                let propVis = app.staticTexts["Property visibility"]
                if propVis.waitForExistence(timeout: 2) {
                    propVis.tap()
                    pause(0.35)
                    app.buttons.firstMatch.tap()
                    pause(0.25)
                }
                let layoutRow = app.staticTexts["Layout"]
                if layoutRow.waitForExistence(timeout: 2) {
                    layoutRow.tap()
                    pause(0.35)
                    app.buttons.firstMatch.tap()
                    pause(0.25)
                }
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.14))
                    .press(
                        forDuration: 0.02,
                        thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.92)),
                        withVelocity: .fast,
                        thenHoldForDuration: 0
                    )
                pause(0.3)
            }

            let switcher = app.buttons["moss.db.viewSwitcher"]
            if switcher.exists {
                switcher.tap()
                pause(0.25)
                let details = app.staticTexts["Details"].firstMatch
                if details.waitForExistence(timeout: 2) {
                    details.tap()
                    pause(0.35)
                }
            }

            let runningShoes = app.staticTexts["Running Shoes"].firstMatch
            if runningShoes.waitForExistence(timeout: 2) {
                runningShoes.tap()
                pause(0.4)
                let moreProps = app.buttons.matching(NSPredicate(format: "label CONTAINS 'more properties'")).firstMatch
                if moreProps.exists {
                    moreProps.tap()
                    pause(0.35)
                }
                let homeBtn = app.buttons["moss.bottom.home"]
                if homeBtn.exists {
                    homeBtn.tap()
                    pause(0.35)
                }
            }
        }

        // 5. Tap bottom Search pill -> type "HYPRA" -> dismiss
        let searchBtn = app.buttons["moss.bottom.search"]
        if searchBtn.waitForExistence(timeout: 2) {
            searchBtn.tap()
            pause(0.35)
            let field = app.textFields.firstMatch
            if field.waitForExistence(timeout: 2) {
                field.typeText("HYPRA")
                pause(0.4)
            }
            let done = app.buttons["Done"]
            if done.exists {
                done.tap()
                pause(0.3)
            }
        }

        // 6. Top-left Workspace popover -> Settings -> Back
        let wsBtn = app.buttons["moss.top.workspace"]
        if wsBtn.exists {
            wsBtn.tap()
            pause(0.4)
            let settingsItem = app.buttons["Settings"].firstMatch
            if settingsItem.waitForExistence(timeout: 2) {
                settingsItem.tap()
                pause(0.45)
                let back = app.buttons["Back"]
                if back.exists {
                    back.tap()
                    pause(0.3)
                }
            } else {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.5)).tap()
                pause(0.25)
            }
        }
    }

    private func pause(_ seconds: TimeInterval) {
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
    }
}
