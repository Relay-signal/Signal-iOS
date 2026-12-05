import SwiftUI
import PhotosUI
import ImageIO

struct SignInView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.dismiss) private var dismiss
    @State private var origin = ""
    @State private var username = ""
    @State private var password = ""
    @State private var register = false
    @State private var httpWarning = false
    @State private var finalHTTPWarning = false
    @State private var pending: ConnectionAttempt?
    private struct ConnectionAttempt {
        let origin: String; let username: String; let password: String; let register: Bool
    }
    private func connect(_ attempt: ConnectionAttempt, httpConfirmed: Bool) {
        Task {
            let success=await store.authenticate(origin:attempt.origin,username:attempt.username,password:attempt.password,register:attempt.register,httpConfirmed:httpConfirmed)
            password=""; pending=nil
            if success {dismiss()}
        }
    }
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("https://relay.example.com",text:$origin).keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled().accessibilityIdentifier("instanceAddress")
                    TextField("Username",text:$username).textContentType(.username).textInputAutocapitalization(.never).autocorrectionDisabled().accessibilityIdentifier("accountUsername")
                    SecureField("Password",text:$password).textContentType(register ? .newPassword : .password).accessibilityIdentifier("accountPassword")
                    Toggle("Create a new account",isOn:$register)
                } header: {Text("Your independent instance")} footer: {
                    Text("No phone number or email. HTTPS is recommended. HTTP requires explicit confirmation and exposes your password and session token to network observers.")
                }
                Button {
                    do {
                        let address=try RelayStore.canonicalOrigin(origin.trimmingCharacters(in:.whitespacesAndNewlines))
                        let attempt=ConnectionAttempt(origin:address,username:username,password:password,register:register)
                        if address.hasPrefix("http://") {pending=attempt;httpWarning=true}
                        else {connect(attempt,httpConfirmed:false)}
                    } catch {store.error=error.localizedDescription}
                } label:{ HStack { Text(register ? "Create account & connect" : "Sign in & sync"); Spacer(); if store.busy {ProgressView()} } }
                    .disabled(store.busy || origin.isEmpty || username.isEmpty || password.isEmpty)
                if let error=store.error {Section {Text(error).font(.caption).foregroundStyle(.red)}}
                Section {Text("Relay opens saved messages offline. Signing in starts foreground sync; leaving the app stops it. Passwords and session tokens are not saved.").font(.caption)}
            }.scrollDismissesKeyboard(.interactively).navigationTitle("Connect to Relay")
             .alert("Unprotected HTTP connection",isPresented:$httpWarning,presenting:pending) { attempt in
                 Button("Cancel",role:.cancel) {pending=nil}
                 Button("Continue to final warning",role:.destructive) {finalHTTPWarning=true}
             } message: { attempt in
                 Text("Connect to \(attempt.origin)?\n\nHTTP exposes your username, password, session token and routing metadata. People on the network can steal your account or alter server responses, including first-use contact keys. Message content still uses experimental end-to-end encryption, but HTTP is not a secure connection.\n\nUse only a network you trust. This permission expires when you choose Go offline or Relay leaves the foreground.")
             }
             .sheet(isPresented:$finalHTTPWarning,onDismiss:{pending=nil}) {
                 NavigationStack {
                     ScrollView { VStack(alignment:.leading,spacing:22) {
                         Label("Final HTTP confirmation",systemImage:"exclamationmark.triangle.fill").font(.title2.bold()).foregroundStyle(.red)
                         Text(pending?.origin ?? "").font(.headline).textSelection(.enabled)
                         Text("Your password and session token will be sent without transport encryption. Someone on the network can steal your account or change server responses, including first-use encryption keys.").foregroundStyle(.red).font(.body.weight(.semibold))
                         Text("Message content still uses experimental end-to-end encryption. That does not protect your login credentials over HTTP. Only continue on a network you trust.").foregroundStyle(.red)
                         Button("I understand — connect using HTTP",role:.destructive) {
                             guard let attempt=pending else {return}
                             finalHTTPWarning=false
                             connect(attempt,httpConfirmed:true)
                         }.buttonStyle(.borderedProminent).tint(.red).accessibilityIdentifier("confirmHTTPFinally")
                         Button("Cancel",role:.cancel) {finalHTTPWarning=false;pending=nil}.accessibilityIdentifier("cancelHTTPFinally")
                         Spacer()
                     }.padding(24) }.navigationTitle("Unprotected connection")
                 }.interactiveDismissDisabled(store.busy)
             }
             .toolbar {ToolbarItem(placement:.cancellationAction) {Button("Cancel") {dismiss()}.disabled(store.busy)}}
             .onAppear {
                 origin=store.account?.origin ?? ""
                 let identity=store.account?.username ?? ""
                 username=store.snapshot?.profiles[identity]?.handle ?? identity
             }
        }
    }
}
struct NewDMView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.dismiss) private var dismiss
    @State private var username = ""
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Their username",text:$username).textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.go).accessibilityIdentifier("dmUsername")
                } footer: {
                    Text("Contact keys are remembered on first use. You can compare fingerprints later for stronger identity assurance. A changed key blocks sending.")
                }
                Button("Start direct message") {Task {if await store.dm(username.trimmingCharacters(in:.whitespacesAndNewlines)) {dismiss()}}}
                    .disabled(!store.connected || store.busy || username.isEmpty)
                if let error=store.error {Text(error).font(.caption).foregroundStyle(.red)}
            }.navigationTitle("New message").toolbar {ToolbarItem(placement:.cancellationAction) {Button("Cancel") {dismiss()}}}
        }
    }
}
struct SettingsView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.dismiss) private var dismiss
    @AppStorage("relay.theme") private var theme = "dark"
    @AppStorage("relay.accent") private var accent = "blue"
    @State private var handle = ""
    @State private var displayName = ""
    @State private var avatar = ""
    @State private var photo: PhotosPickerItem?
    var body: some View {
        NavigationStack {
            Form {
                Section("Profile") {
                    HStack(spacing:16) {
                        Avatar(name:displayName.isEmpty ? handle : displayName,dataURL:avatar,size:64)
                        PhotosPicker("Choose profile picture",selection:$photo,matching:.images,photoLibrary:.shared()).disabled(!store.connected)
                    }
                    TextField("Username",text:$handle).textInputAutocapitalization(.never).autocorrectionDisabled()
                    TextField("Display name",text:$displayName)
                    if !avatar.isEmpty {Button("Remove profile picture",role:.destructive) {avatar=""}.disabled(!store.connected)}
                    Button("Save profile") {Task {await store.updateProfile(handle:handle,name:displayName,avatar:avatar)}}.disabled(!store.connected || store.busy)
                    Text("Profiles are visible to authenticated people on this instance and its administrator. Profile pictures are resized; message images keep their original bytes.").font(.caption).foregroundStyle(.secondary)
                }.disabled(store.account == nil)
                Section("Appearance") {
                    Picker("Theme",selection:$theme) {Text("Dark").tag("dark");Text("Light").tag("light");Text("AMOLED").tag("amoled")}
                        .pickerStyle(.menu).accessibilityIdentifier("appearanceTheme")
                        .accessibilityValue(theme == "amoled" ? "AMOLED" : theme == "light" ? "Light" : "Dark")
                    Picker("Accent",selection:$accent) {Text("Blue").tag("blue");Text("Mint").tag("mint");Text("Purple").tag("purple");Text("Rose").tag("rose");Text("Orange").tag("orange")}
                }
                Section("Connection") {
                    Text(store.account?.origin ?? "No instance selected").font(.caption).textSelection(.enabled)
                    Label(store.connected ? "Foreground sync active" : "Offline · local history",systemImage:store.connected ? "network" : "wifi.slash")
                    if store.connected {Button("Go offline") {store.pause()}}
                    Text("Session tokens are kept in memory. Reopening Relay loads saved history without contacting a server. Sign in to resume sync.").font(.caption).foregroundStyle(.secondary)
                }
                Section("Security") {
                    Text("Experimental OpenMLS encryption · not independently audited").font(.caption)
                    if let fingerprint=store.snapshot?.fingerprint {Text("Your device fingerprint").font(.caption.weight(.semibold));Text(fingerprint).font(.system(.caption2,design:.monospaced)).textSelection(.enabled)}
                    Text("Local keys are protected by iOS Keychain and encrypted messages by AES-GCM. System backups exclude message state to avoid restoring an old MLS ratchet. This version has no backup, push notification, voice or community support.").font(.caption).foregroundStyle(.secondary)
                }
                if let error=store.error {Section {Text(error).font(.caption).foregroundStyle(.red)}}
                Section {Text("Relay — Built to connect, not collect.\nAGPL-3.0-only · No telemetry or analytics.").font(.caption).foregroundStyle(.secondary)}
            }.navigationTitle("Settings").toolbar {ToolbarItem(placement:.confirmationAction) {Button("Done") {dismiss()}}}
             .onAppear {
                 let profile=store.snapshot?.profiles[store.account?.username ?? ""]
                 handle=profile?.handle ?? store.account?.username ?? ""; displayName=profile?.display_name ?? ""; avatar=profile?.avatar ?? ""
             }
             .onChange(of:photo) { _, item in
                 Task {
                     do {
                         guard let item, let data=try await item.loadTransferable(type:Data.self), data.count <= 32 * 1024 * 1024 else {throw RelayError(message:"Profile picture must be smaller than 32 MiB")}
                         avatar=try await Task.detached(priority:.utility) {try AvatarEncoder.encode(data)}.value
                     } catch {store.error=error.localizedDescription}
                 }
             }
        }
    }
}
private enum AvatarEncoder {
    static func encode(_ data: Data) throws -> String {
        guard let source=CGImageSourceCreateWithData(data as CFData,nil),
              let image=CGImageSourceCreateThumbnailAtIndex(source,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,
                  kCGImageSourceThumbnailMaxPixelSize:128,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else {throw RelayError(message:"Could not read profile picture")}
        // PNG avatars only; never used by the original-image messaging path.
        for dimension in [128,96,64,48,32] {
            let format=UIGraphicsImageRendererFormat(); format.scale=1
            let result=UIGraphicsImageRenderer(size:CGSize(width:CGFloat(dimension),height:CGFloat(dimension)),format:format).pngData { _ in
                let side=CGFloat(dimension)
                let scale=side/CGFloat(min(image.width,image.height))
                let width=CGFloat(image.width)*scale; let height=CGFloat(image.height)*scale
                UIImage(cgImage:image).draw(in:CGRect(x:(side-width)/2,y:(side-height)/2,width:width,height:height))
            }
            if result.count <= 16 * 1024 {return "data:image/png;base64,\(result.base64EncodedString())"}
        }
        throw RelayError(message:"Profile picture could not fit the 16 KiB limit")
    }
}
struct VerificationView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.dismiss) private var dismiss
    @State private var devices: [DeviceBundle] = []
    @State private var compared = ""
    @State private var selectedDevice = ""
    @State private var loadError: String?
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(store.conversation?.securityLabel ?? "No conversation")
                    Text("Remembered keys protect against later substitution. They do not prove who answered the first time. Compare fingerprints through a separate trusted channel if you want to verify the person.").font(.caption)
                }
                Section("Your device") {Text(store.snapshot?.fingerprint ?? "Unavailable").font(.system(.caption,design:.monospaced)).textSelection(.enabled)}
                Section("Contact devices") {
                    ForEach(devices) {device in
                        Button {selectedDevice=device.id} label:{
                            VStack(alignment:.leading,spacing:6) {
                                Label(device.id == selectedDevice ? "Selected device" : "Select device",systemImage:device.id == selectedDevice ? "checkmark.circle.fill" : "circle")
                                Text(device.fingerprint).font(.system(.caption2,design:.monospaced)).textSelection(.enabled)
                            }
                        }
                    }
                    TextField("Fingerprint they shared with you",text:$compared,axis:.vertical).font(.system(.caption,design:.monospaced)).textInputAutocapitalization(.never).autocorrectionDisabled()
                    Button("Verify compared fingerprint") {
                        guard let device=devices.first(where:{$0.id == selectedDevice}) else {return}
                        Task {await store.verify(device,fingerprint:compared)}
                    }.disabled(compared.isEmpty || selectedDevice.isEmpty || !store.connected || store.busy)
                }
                if let error=loadError ?? store.error {Text(error).font(.caption).foregroundStyle(.red)}
            }.navigationTitle("Encryption").toolbar {ToolbarItem(placement:.confirmationAction) {Button("Done") {dismiss()}}}
             .task {do {devices=try await store.directory();selectedDevice=devices.first?.id ?? ""} catch {loadError=error.localizedDescription}}
        }
    }
}
struct ParticipantsView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                ForEach([store.account?.username,store.conversation?.peer].compactMap{$0},id:\.self) { identity in
                    HStack {Avatar(name:store.snapshot?.name(identity) ?? identity,dataURL:store.snapshot?.profiles[identity]?.avatar ?? "");VStack(alignment:.leading){Text(store.snapshot?.name(identity) ?? identity);Text("@\(store.snapshot?.profiles[identity]?.handle ?? identity)").font(.caption).foregroundStyle(.secondary)}}
                }
                Text("Presence is not shared in this version.").font(.caption).foregroundStyle(.secondary)
            }.navigationTitle("Participants").toolbar {ToolbarItem(placement:.confirmationAction){Button("Done"){dismiss()}}}
        }
    }
}
