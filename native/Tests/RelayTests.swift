import XCTest
@testable import Relay

final class RelayTests: XCTestCase {
    func testOriginalImagesAreNotTranscoded() throws {
        let original=Data([255,216,255,224,0,16,1,2,3,4])
        XCTAssertEqual(try OriginalImage.mime(original),"image/jpeg")
        XCTAssertEqual(OriginalImage.bytes("data:image/jpeg;base64,"+original.base64EncodedString()),original)
        XCTAssertThrowsError(try OriginalImage.mime(Data("unsupported HEIC".utf8)))
        XCTAssertThrowsError(try OriginalImage.mime(Data(repeating:1,count:8*1024*1024+1)))
    }
    func testSecurityLabelsDoNotCallRememberedKeysVerified() throws {
        let data=Data(#"{"id":"a","peer":"bob","peer_device":"b","verified":true,"trust":"remembered","ready":true,"messages":[]}"#.utf8)
        let chat=try JSONDecoder().decode(Conversation.self,from:data)
        XCTAssertTrue(chat.canSend)
        XCTAssertEqual(chat.securityLabel,"Encrypted · remembered contact key")
    }
    @MainActor func testCanonicalAccountScope() throws {
        XCTAssertEqual(try RelayStore.canonicalOrigin("https://EXAMPLE.com:443/"),"https://example.com")
        XCTAssertEqual(try RelayStore.canonicalOrigin("http://127.0.0.1:8080"),"http://127.0.0.1:8080")
        XCTAssertThrowsError(try RelayStore.canonicalOrigin("https://example.com/path"))
        XCTAssertThrowsError(try RelayStore.canonicalOrigin("https://user:secret@example.com"))
    }
}
