import Foundation
import Security
import RelayMobile
import Darwin

// Owns no MLS logic. All transport, trust, ratchets and message persistence live
// in librelay's Rust core. Callers may issue a send while long-poll sync is pending.
final class NativeBridge: @unchecked Sendable {
    private struct Envelope<T: Decodable>: Decodable {
        let ok: Bool
        let value: T?
        let error: String?
    }
    static func open() async throws -> NativeBridge {
        let root = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                               appropriateFor: nil, create: true).appendingPathComponent("Relay", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true,
                                                attributes: [.protectionKey: FileProtectionType.complete])
        var protectedRoot = root
        var resources = URLResourceValues()
        // Ratchet rollback via a restored OS backup is unsafe. Backups are a
        // separate, future feature; never silently sync this vault through iCloud.
        resources.isExcludedFromBackup = true
        try protectedRoot.setResourceValues(resources)
        let key = try Keychain.masterKey(existingVault: FileManager.default.fileExists(atPath: root.appendingPathComponent("vault.db").path))
        let bridge = NativeBridge()
        let _: [String: Int] = try await bridge.call("initialize", ["root": root.path,
            "key": key.map { String(format: "%02x", $0) }.joined()])
        // Apply protection to SQLite's files as well as the containing directory.
        for name in ["vault.db", "vault.db-wal", "vault.db-shm", "vault.lock"] {
            let file=root.appendingPathComponent(name)
            if FileManager.default.fileExists(atPath:file.path) {
                try FileManager.default.setAttributes([.protectionKey:FileProtectionType.complete],ofItemAtPath:file.path)
            }
        }
        return bridge
    }
    func call<T: Decodable & Sendable>(_ action: String, _ values: [String: Any] = [:]) async throws -> T {
        var request = values
        request["action"] = action
        let bytes = try JSONSerialization.data(withJSONObject: request)
        return try await Task.detached(priority: .userInitiated) {
            let data: Data = try bytes.withUnsafeBytes { input in
                guard let base = input.baseAddress?.assumingMemoryBound(to: UInt8.self),
                      let result = relay_mobile_call(base, input.count) else {
                    throw RelayError(message: "Native bridge did not return a response")
                }
                defer { relay_mobile_free(result) }
                return Data(bytes: result, count: strlen(result))
            }
            let reply = try JSONDecoder().decode(Envelope<T>.self, from: data)
            guard reply.ok else { throw RelayError(message: reply.error ?? "Native operation failed") }
            // Null is a valid response to pause/save/disconnect operations.
            if T.self == EmptyReply.self { return try JSONDecoder().decode(T.self, from: Data("null".utf8)) }
            guard let value = reply.value else { throw RelayError(message: "Missing native response") }
            return value
        }.value
    }
}

private enum Keychain {
    static func masterKey(existingVault: Bool) throws -> Data {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "org.relay.ios.vault.v1", kSecAttrAccount as String: "master-v1"]
        var lookup = query
        lookup[kSecReturnData as String] = true
        lookup[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(lookup as CFDictionary, &result)
        if status == errSecSuccess, let data = result as? Data, data.count == 32 { return data }
        guard status == errSecItemNotFound && !existingVault else {
            throw RelayError(message: "Cannot unlock Relay's Keychain key (OSStatus \(status)). Unlock your iPhone and reopen Relay. Saved keys will not be replaced.")
        }
        var key = Data(count: 32)
        let randomStatus = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, $0.count, $0.baseAddress!) }
        guard randomStatus == errSecSuccess else { throw RelayError(message: "Secure randomness unavailable") }
        var entry = query
        entry[kSecValueData as String] = key
        entry[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let writeStatus = SecItemAdd(entry as CFDictionary, nil)
        guard writeStatus == errSecSuccess else { throw RelayError(message: "Could not protect Relay's local encryption key (OSStatus \(writeStatus))") }
        return key
    }
}
