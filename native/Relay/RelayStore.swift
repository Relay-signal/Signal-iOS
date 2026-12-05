import Foundation
import SwiftUI

@MainActor
final class RelayStore: ObservableObject {
    @Published var accounts: [SavedAccount] = []
    @Published var selectedID: String?
    @Published var snapshots: [String: Snapshot] = [:]
    @Published var online: Set<String> = []
    @Published var selectedChat: String?
    @Published var error: String?
    @Published var loading = true
    @Published var busy = false
    private var bridge: NativeBridge?
    private var pollers: [String: Task<Void, Never>] = [:]
    private var epoch = 0
    private var lifecycleTask: Task<Void, Never>?
    var account: SavedAccount? { accounts.first { $0.id == selectedID } }
    var snapshot: Snapshot? { selectedID.flatMap { snapshots[$0] } }
    var conversation: Conversation? { snapshot?.conversations.first { $0.id == selectedChat } }
    var connected: Bool { selectedID.map { online.contains($0) } ?? false }
    var canSend: Bool { connected && conversation?.canSend == true && !busy }

    func boot() async {
        guard bridge == nil else { return }
        do {
            let native = try await NativeBridge.open()
            bridge = native
            accounts = try await native.call("catalog_load")
            guard Set(accounts.map(\.id)).count == accounts.count else { throw RelayError(message: "Invalid saved account catalog") }
            for account in accounts {
                do { snapshots[account.id] = try await native.call("cached", scope(account)) }
                catch { self.error = error.localizedDescription }
            }
            selectedID = accounts.first?.id
        } catch { self.error = error.localizedDescription }
        loading = false
        // Deliberately no startup login, connectivity probe, or sync.
    }
    func select(_ account: SavedAccount) { selectedID = account.id; selectedChat = nil }
    private func scope(_ account: SavedAccount) -> [String: Any] {
        ["origin": account.origin, "instance_id": account.instanceID, "username": account.username]
    }
    func authenticate(origin: String, username: String, password: String, register: Bool, httpConfirmed: Bool = false) async -> Bool {
        guard let bridge, !busy else { return false }
        error = nil
        busy = true
        defer { busy = false }
        let generation = epoch
        do {
            // A background pause must finish before a new MLS client opens.
            await lifecycleTask?.value
            guard generation == epoch else { return false }
            let requested = try Self.canonicalOrigin(origin)
            if requested.hasPrefix("http://") {
                guard httpConfirmed else { throw RelayError(message:"Confirm the HTTP warning before connecting") }
                let _: EmptyReply = try await bridge.call("confirm_http", ["origin":requested,"confirmed":true])
            }
            let info: InstanceInfo = try await bridge.call("instance", ["origin": requested])
            guard info.protocol_version == 1 && info.messaging_available else { throw RelayError(message: "This instance does not support Relay messaging v1") }
            let canonical = info.origin
            if let previous = accounts.first(where: { $0.origin == canonical }), previous.instanceID != info.instance_id {
                throw RelayError(message: "INSTANCE IDENTITY CHANGED. Check with the instance administrator before continuing.")
            }
            let snapshot: Snapshot = try await bridge.call(register ? "register" : "login", ["origin":canonical,
                "instance_id":info.instance_id,"username":username,"password":password])
            guard generation == epoch else { return false }
            let saved = SavedAccount(origin:canonical,instanceID:info.instance_id,username:snapshot.username,instanceName:info.name)
            // One active identity per instance. A different account may have its
            // own saved history, but does not retain an active session here.
            for other in accounts where other.origin == canonical { stopPoll(other.id); online.remove(other.id) }
            if !accounts.contains(where: { $0.id == saved.id }) {
                guard accounts.count < 16 else { throw RelayError(message: "Maximum 16 saved accounts") }
                accounts.append(saved)
            }
            snapshots[saved.id] = snapshot
            selectedID = saved.id; selectedChat = snapshot.conversations.first?.id
            let catalog = try JSONSerialization.jsonObject(with: JSONEncoder().encode(accounts))
            let _: EmptyReply = try await bridge.call("catalog_save", ["accounts":catalog])
            online.insert(saved.id)
            startPoll(saved, generation: generation)
            return true
        } catch { self.error = error.localizedDescription; return false }
    }
    static func canonicalOrigin(_ text: String) throws -> String {
        guard let url = URLComponents(string: text), let scheme = url.scheme?.lowercased(), let host = url.host?.lowercased(),
              ["https","http"].contains(scheme), url.user == nil, url.password == nil,
              url.query == nil, url.fragment == nil, url.path.isEmpty || url.path == "/" else {
            throw RelayError(message: "Enter an HTTPS instance address")
        }
        let normalizedHost = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        let defaultPort = (scheme == "https" && url.port == 443) || (scheme == "http" && url.port == 80)
        return "\(scheme)://\(normalizedHost)" + (url.port == nil || defaultPort ? "" : ":\(url.port!)")
    }
    private func startPoll(_ account: SavedAccount, generation: Int) {
        stopPoll(account.id)
        pollers[account.id] = Task { [weak self] in
            while !Task.isCancelled {
                guard let self, let bridge = self.bridge else { return }
                do {
                    let snapshot: Snapshot = try await bridge.call("sync", ["origin":account.origin,"wait":true])
                    guard !Task.isCancelled && self.epoch == generation else { return }
                    self.snapshots[account.id] = snapshot
                } catch {
                    guard !Task.isCancelled && self.epoch == generation else { return }
                    self.online.remove(account.id)
                    self.error = "Offline — \(error.localizedDescription)"
                    // No retry timer. Sign in explicitly to reconnect.
                    return
                }
            }
        }
    }
    private func stopPoll(_ id: String) { pollers.removeValue(forKey:id)?.cancel() }
    func pause() {
        epoch += 1
        for task in pollers.values { task.cancel() }; pollers.removeAll(); online.removeAll()
        let previous = lifecycleTask
        let native = bridge
        lifecycleTask = Task {
            await previous?.value
            guard let native else { return }
            do { let _: EmptyReply = try await native.call("pause") }
            catch { self.error = error.localizedDescription }
        }
    }
    private func perform(_ action: String, _ values: [String: Any] = [:]) async {
        guard let bridge, let account, connected, !busy else { return }
        error = nil
        busy = true; defer { busy = false }
        let generation = epoch
        do {
            var request = values; request["origin"] = account.origin
            let snapshot: Snapshot = try await bridge.call(action, request)
            guard epoch == generation else { return }
            snapshots[account.id] = snapshot
        } catch { self.error = error.localizedDescription }
    }
    func dm(_ username: String) async -> Bool {
        guard let bridge, let account, connected, !busy else { return false }
        error = nil
        busy = true; defer { busy = false }
        let generation = epoch
        do {
            let reply: GroupReply = try await bridge.call("dm", ["origin":account.origin,"username":username])
            let snapshot: Snapshot = try await bridge.call("snapshot", ["origin":account.origin])
            guard epoch == generation else { return false }
            snapshots[account.id] = snapshot; selectedChat = reply.group_id
            return true
        } catch { self.error = error.localizedDescription; return false }
    }
    func send(_ text: String) async {
        guard canSend, let id = selectedChat else { return }
        await perform("send", ["group_id":id,"text":text])
    }
    func sendImage(_ data: Data, name: String) async {
        guard canSend, let id = selectedChat else { return }
        do {
            let mime = try OriginalImage.mime(data)
            await perform("image", ["group_id":id,"name":name,"data_url":"data:\(mime);base64,\(data.base64EncodedString())","caption":""])
        } catch { self.error = error.localizedDescription }
    }
    func fetch(_ attachment: Attachment) async {
        guard let id = selectedChat else { return }
        await perform("image_fetch", ["group_id":id,"image_id":attachment.id])
    }
    func retryImage(cancel: Bool = false) async {
        guard let id = selectedChat else { return }
        await perform(cancel ? "image_cancel" : "image_retry", ["group_id":id])
    }
    func updateProfile(handle: String, name: String, avatar: String) async {
        await perform("profile", ["profile":["handle":handle,"display_name":name,"avatar":avatar]])
    }
    func directory() async throws -> [DeviceBundle] {
        guard let bridge, let account, let conversation, connected else { throw RelayError(message:"Sign in to check the contact's devices") }
        return try await bridge.call("directory", ["origin":account.origin,"username":conversation.peer])
    }
    func verify(_ device: DeviceBundle, fingerprint: String) async {
        do {
            let peer = try JSONSerialization.jsonObject(with: JSONEncoder().encode(device))
            await perform("verify", ["peer":peer,"fingerprint":fingerprint])
        } catch { self.error = error.localizedDescription }
    }
}

enum OriginalImage {
    static func mime(_ data: Data) throws -> String {
        guard !data.isEmpty && data.count <= 8 * 1024 * 1024 else { throw RelayError(message:"Images must be 8 MiB or smaller. Relay never resizes them.") }
        if data.starts(with:[137,80,78,71,13,10,26,10]) { return "image/png" }
        if data.starts(with:[255,216,255]) { return "image/jpeg" }
        if data.count >= 12 && String(data:data.prefix(4),encoding:.ascii)=="RIFF" && String(data:data.dropFirst(8).prefix(4),encoding:.ascii)=="WEBP" { return "image/webp" }
        throw RelayError(message:"Choose an original PNG, JPEG or WebP file. HEIC is not converted; export it to a supported format first.")
    }
    static func bytes(_ dataURL: String) -> Data? {
        guard let comma = dataURL.firstIndex(of:",") else { return nil }
        return Data(base64Encoded:String(dataURL[dataURL.index(after:comma)...]))
    }
}
