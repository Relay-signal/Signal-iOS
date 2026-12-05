import XCTest

final class RelayUITests: XCTestCase {
    func testOfflineLaunchAndLocalAppearanceSettings() throws {
        let app=XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:15))
        app.buttons["Profile and settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout:5))
        XCTAssertTrue(app.staticTexts["Appearance"].exists)
        app.buttons["Done"].tap()
        app.terminate()
        app.launch()
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:15))
        // No server process is required for either launch.
    }
    func testTabletRotationKeepsNavigationAvailable() throws {
        let app=XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:15))
        XCUIDevice.shared.orientation = .landscapeLeft
        let landscape=XCTNSPredicateExpectation(predicate:NSPredicate { _,_ in app.frame.width > app.frame.height },object:nil)
        XCTAssertEqual(XCTWaiter.wait(for:[landscape],timeout:8),.completed)
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:5))
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(app.buttons["Profile and settings"].waitForExistence(timeout:5))
    }
}
