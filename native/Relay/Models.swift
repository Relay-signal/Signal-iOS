import Foundation
import CryptoKit

struct SavedAccount: Codable, Identifiable, Sendable, Equatable {
    var origin: String
    var instanceID: String
    var username: String // Immutable Relay identity; the editable handle is in Profile.
    var instanceName: String
    var id: String { origin + "|" + username }
}
struct InstanceInfo: Codable, Sendable {
    let origin: String
    let name: String
    let instance_id: String
    let protocol_version: Int
    let messaging_available: Bool
}
struct Profile: Codable, Sendable {
    let username: String
    let handle: String
    let display_name: String
    let avatar: String
    var name: String { display_name.isEmpty ? handle : display_name }
}
struct Snapshot: Codable, Sendable {
    let fingerprint: String
    let username: String
    let conversations: [Conversation]
    let security_errors: [String]
    let profiles: [String: Profile]
    let pending_images: [String]
    func name(_ identity: String) -> String { profiles[identity]?.name ?? identity }
}
struct Conversation: Codable, Identifiable, Sendable {
    let id: String
    let peer: String
    let peer_device: String
    let verified: Bool
    let trust: String
    let ready: Bool
    let messages: [ChatMessage]
    var securityLabel: String {
        guard ready else { return "Encrypted session pending" }
        if trust == "changed" { return "Contact key changed — sending blocked" }
        if trust == "verified" { return "Encrypted · fingerprint verified" }
        if trust == "remembered" { return "Encrypted · remembered contact key" }
        return "Contact key is not trusted — sending blocked"
    }
    var canSend: Bool { ready && trust != "changed" && trust != "unknown" }
}
struct ChatMessage: Codable, Identifiable, Sendable {
    let id: String
    let sender: String
    let text: String
    let timestamp: UInt64
    let own: Bool
    let image: ImageContent?
    let attachment: Attachment?
    var date: Date { Date(timeIntervalSince1970: Double(timestamp)) }
}
struct ImageContent: Codable, Sendable { let id: String; let name: String; let data_url: String }
struct Attachment: Codable, Sendable {
    let id: String; let name: String; let mime: String
    let bytes: Int; let width: Int; let height: Int
}
struct DeviceBundle: Codable, Identifiable, Sendable {
    let username: String
    let device_id: String
    let public_key: [UInt8]
    let key_package: [UInt8]
    var fingerprint: String { SHA256.hash(data: Data(public_key)).map { String(format:"%02x",$0) }.joined() }
    var id: String { device_id }
}
struct GroupReply: Decodable, Sendable { let group_id: String }
struct EmptyReply: Decodable, Sendable { init(from decoder: Decoder) throws {} }
struct RelayError: LocalizedError, Sendable {
    let message: String
    var errorDescription: String? { message }
}
