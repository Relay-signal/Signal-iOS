import XCTest

final class RelayUITests: XCTestCase {
    private func waitForUnlockedApp(_ app: XCUIApplication) throws {
        let settings=app.buttons["Profile and settings"]
        XCTAssertTrue(settings.waitForExistence(timeout:20))
        let loaded=XCTNSPredicateExpectation(predicate:NSPredicate { _,_ in settings.isEnabled },object:nil)
        XCTAssertEqual(XCTWaiter.wait(for:[loaded],timeout:20),.completed)
        let alert=app.alerts["Relay"]
        if alert.exists {
            let message=alert.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator:" | ")
            XCTFail("Relay failed to unlock its real native vault: \(message)")
            throw NSError(domain:"RelayStartup",code:1,userInfo:[NSLocalizedDescriptionKey:message])
        }
    }
    private func themePicker(_ app: XCUIApplication) -> XCUIElement {
        let theme=app.buttons["appearanceTheme"]
        for _ in 0..<5 {
            if theme.exists && theme.isHittable {break}
            app.swipeUp()
        }
        XCTAssertTrue(theme.waitForExistence(timeout:5))
        return theme
    }
    func testOfflineLaunchAndLocalAppearanceSettings() throws {
        let app=XCUIApplication()
        app.launch()
        try waitForUnlockedApp(app)
        app.buttons["Profile and settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout:5))
        let theme=themePicker(app)
        theme.tap()
        app.buttons["AMOLED"].tap()
        XCTAssertEqual(theme.value as? String,"AMOLED")
        app.buttons["Done"].tap()
        app.terminate()
        app.launch()
        try waitForUnlockedApp(app)
        app.buttons["Profile and settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout:5))
        XCTAssertEqual(themePicker(app).value as? String,"AMOLED")
        app.buttons["Done"].tap()
        // Real encrypted vault and appearance persist without any server process.
    }
    func testHTTPRequiresConfirmationBeforeConnecting() throws {
        let app=XCUIApplication(); app.launch(); try waitForUnlockedApp(app)
        app.buttons["Add or sign into an instance"].tap()
        let address=app.textFields["instanceAddress"]; address.tap(); address.typeText("http://192.168.0.6:8080")
        let username=app.textFields["accountUsername"]; username.tap(); username.typeText("consent_test")
        let password=app.secureTextFields["accountPassword"]; password.tap(); password.typeText("test password only")
        app.swipeUp()
        app.buttons["Sign in & sync"].tap()
        let warning=app.alerts["Unprotected HTTP connection"]
        XCTAssertTrue(warning.waitForExistence(timeout:5))
        XCTAssertTrue(warning.staticTexts.allElementsBoundByIndex.map(\.label).joined().contains("http://192.168.0.6:8080"))
        warning.buttons["Cancel"].tap()
        XCTAssertFalse(warning.exists)
        XCTAssertTrue(app.navigationBars["Connect to Relay"].exists)
        app.buttons["Sign in & sync"].tap()
        XCTAssertTrue(warning.waitForExistence(timeout:5))
        warning.buttons["Continue to final warning"].tap()
        XCTAssertTrue(app.buttons["confirmHTTPFinally"].waitForExistence(timeout:5))
        app.buttons["cancelHTTPFinally"].tap()
        XCTAssertTrue(app.navigationBars["Connect to Relay"].waitForExistence(timeout:5))
    }
    func testTabletRotationKeepsNavigationAvailable() throws {
        let app=XCUIApplication()
        app.launch()
        try waitForUnlockedApp(app)
        XCUIDevice.shared.orientation = .landscapeLeft
        let landscape=XCTNSPredicateExpectation(predicate:NSPredicate { _,_ in app.frame.width > app.frame.height },object:nil)
        XCTAssertEqual(XCTWaiter.wait(for:[landscape],timeout:8),.completed)
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:5))
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:5))
    }
}
