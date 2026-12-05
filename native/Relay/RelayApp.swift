import SwiftUI

@main
struct RelayApp: App {
    @StateObject private var store = RelayStore()
    @Environment(\.scenePhase) private var phase
    @AppStorage("relay.theme") private var theme = "dark"
    @AppStorage("relay.accent") private var accent = "blue"
    var body: some Scene {
        WindowGroup {
            RootView().environmentObject(store)
                .environment(\.relayPalette, Palette(theme:theme, accent:accent))
                .tint(Palette.accent(accent))
                .preferredColorScheme(theme == "light" ? .light : .dark)
                .task { await store.boot() }
                .onChange(of: phase) { _, next in
                    // No background polling/APNs, and no automatic reconnect.
                    if next == .background { store.pause() }
                }
        }
    }
}

struct Palette {
    var theme = "dark"
    var accent = "blue"
    var rail: Color { theme == "light" ? Color(hex:0xe3e5e8) : Color(hex:theme == "amoled" ? 0 : 0x202225) }
    var sidebar: Color { theme == "light" ? Color(hex:0xf2f3f5) : Color(hex:theme == "amoled" ? 0x0b0b0d : 0x2f3136) }
    var canvas: Color { theme == "light" ? .white : Color(hex:theme == "amoled" ? 0 : 0x36393f) }
    var raised: Color { theme == "light" ? Color(hex:0xe3e5e8) : Color(hex:theme == "amoled" ? 0x18191c : 0x40444b) }
    var text: Color { theme == "light" ? Color(hex:0x2e3338) : Color(hex:0xdcddde) }
    var muted: Color { theme == "light" ? Color(hex:0x5e6269) : Color(hex:0xaeb1b7) }
    var highlight: Color { Self.accent(accent) }
    static func accent(_ name: String) -> Color {
        switch name { case "mint":return Color(hex:0x238b74);case "purple":return Color(hex:0x9165d5)
        case "rose":return Color(hex:0xc94f7c);case "orange":return Color(hex:0xbf691c);default:return Color(hex:0x5865f2) }
    }
}
private struct PaletteKey: EnvironmentKey { static let defaultValue = Palette() }
extension EnvironmentValues { var relayPalette: Palette { get { self[PaletteKey.self] } set { self[PaletteKey.self] = newValue } } }
extension Color {
    init(hex: UInt32) { self.init(red:Double((hex>>16)&255)/255,green:Double((hex>>8)&255)/255,blue:Double(hex&255)/255) }
}

struct Avatar: View {
    var name: String
    var dataURL = ""
    var size: CGFloat = 40
    @Environment(\.relayPalette) private var p
    var body: some View {
        Group {
            if let data = OriginalImage.bytes(dataURL), data.count <= 16 * 1024, let image = UIImage(data:data) {
                Image(uiImage:image).resizable().scaledToFill()
            } else {
                Text(String(name.prefix(2)).uppercased()).font(.system(size:size * 0.34,weight:.semibold)).foregroundStyle(.white)
                    .frame(maxWidth:.infinity,maxHeight:.infinity).background(p.highlight)
            }
        }.frame(width:size,height:size).clipShape(Circle()).accessibilityHidden(true)
    }
}

struct RootView: View {
    @EnvironmentObject private var store: RelayStore
    @Environment(\.relayPalette) private var p
    @State private var signIn = false
    @State private var newDM = false
    @State private var settings = false
    @State private var path: [String] = []
    var body: some View {
        GeometryReader { bounds in
            if bounds.size.width >= 720 {
                HStack(spacing:0) {
                    sidebar.frame(width:312)
                    Divider()
                    ConversationView().frame(maxWidth:.infinity,maxHeight:.infinity)
                }
            } else {
                NavigationStack(path:$path) {
                    sidebar.navigationBarHidden(true)
                        .navigationDestination(for:String.self) { _ in ConversationView(showBack:true) }
                }.onAppear { if let id=store.selectedChat {path=[id]} }
                 .onChange(of:store.selectedChat) { _, id in if let id { path = [id] } }
                 .onChange(of:path) { _, next in if next.isEmpty { store.selectedChat = nil } }
            }
        }
        .background(p.canvas).foregroundStyle(p.text)
        .sheet(isPresented:$signIn) { SignInView() }
        .sheet(isPresented:$newDM) { NewDMView() }
        .sheet(isPresented:$settings) { SettingsView() }
        .alert("Relay",isPresented:Binding(get:{store.error != nil},set:{if !$0 {store.error=nil}})) {
            Button("OK",role:.cancel) { store.error=nil }
        } message: { Text(store.error ?? "") }
    }
    private var sidebar: some View {
        HStack(spacing:0) {
            VStack(spacing:14) {
                Image(systemName:"bolt.horizontal.fill").font(.system(size:23,weight:.bold)).foregroundStyle(.white)
                    .frame(width:46,height:46).background(p.highlight,in:RoundedRectangle(cornerRadius:16)).padding(.top,12)
                Rectangle().fill(p.raised).frame(width:28,height:2)
                ScrollView {
                    VStack(spacing:12) {
                        ForEach(store.accounts) { account in
                            Button { store.select(account) } label: {
                                ZStack(alignment:.bottomTrailing) {
                                    Text(String(account.instanceName.prefix(2)).uppercased()).font(.system(size:14,weight:.bold))
                                        .frame(width:46,height:46).background(store.selectedID == account.id ? p.highlight : p.raised,
                                            in:RoundedRectangle(cornerRadius:store.selectedID == account.id ? 16 : 23))
                                    Circle().fill(store.online.contains(account.id) ? Color.green : p.muted)
                                        .frame(width:10,height:10).overlay(Circle().stroke(p.rail,lineWidth:2))
                                }
                            }.foregroundStyle(store.selectedID == account.id ? .white : p.text)
                             .accessibilityLabel("\(account.instanceName), \(account.username), \(store.online.contains(account.id) ? "connected" : "offline")")
                        }
                        Button { signIn=true } label: { Image(systemName:"plus").font(.title2).foregroundStyle(.green).frame(width:46,height:46).background(p.sidebar,in:Circle()) }
                            .accessibilityLabel("Add or sign into an instance")
                    }
                }
                Button { settings=true } label: { Image(systemName:"gearshape.fill").font(.title3).frame(width:46,height:44) }.accessibilityLabel("Settings")
            }.frame(width:64).background(p.rail)
            VStack(spacing:0) {
                HStack {
                    VStack(alignment:.leading,spacing:3) {
                        Text(store.account?.instanceName ?? "Relay").font(.headline).lineLimit(1)
                        Text(store.account == nil ? "Built to connect, not collect." : "Independent instance").font(.caption2).foregroundStyle(p.muted)
                    }
                    Spacer(minLength:0)
                    Button { signIn=true } label: { Image(systemName:"chevron.down").font(.caption.weight(.bold)) }.accessibilityLabel("Connect to instance")
                }.padding(.horizontal,16).frame(height:62).background(p.sidebar.shadow(.drop(color:.black.opacity(0.18),radius:1,y:2)))
                Button { newDM=true } label: {
                    HStack { Image(systemName:"magnifyingglass"); Text("Find or start a conversation").font(.caption); Spacer(minLength:0) }
                        .foregroundStyle(p.muted).padding(10).background(p.rail,in:RoundedRectangle(cornerRadius:5))
                }.padding(12).disabled(!store.connected)
                HStack { Text("DIRECT MESSAGES").font(.caption2.weight(.bold)); Spacer(); Button { newDM=true } label:{Image(systemName:"plus")}.disabled(!store.connected) }
                    .foregroundStyle(p.muted).padding(.horizontal,16).padding(.vertical,10)
                ScrollView {
                    LazyVStack(spacing:3) {
                        ForEach(store.snapshot?.conversations ?? []) { chat in
                            Button { store.selectedChat=chat.id } label: {
                                HStack(spacing:10) {
                                    Avatar(name:store.snapshot?.name(chat.peer) ?? chat.peer,dataURL:store.snapshot?.profiles[chat.peer]?.avatar ?? "",size:32)
                                    VStack(alignment:.leading,spacing:3) {
                                        Text(store.snapshot?.name(chat.peer) ?? chat.peer).font(.subheadline.weight(.medium)).lineLimit(1)
                                        Text(chat.messages.last?.text.isEmpty == false ? chat.messages.last!.text : "Encrypted conversation")
                                            .font(.caption2).foregroundStyle(p.muted).lineLimit(1)
                                    }
                                    Spacer(minLength:0)
                                }.padding(9).background(store.selectedChat == chat.id ? p.raised : .clear,in:RoundedRectangle(cornerRadius:5))
                            }.buttonStyle(.plain)
                        }
                    }.padding(.horizontal,8)
                    if store.snapshot?.conversations.isEmpty ?? true {
                        VStack(spacing:12) {
                            Image(systemName:"bubble.left.and.bubble.right").font(.system(size:30)).padding(.top,40)
                            Text(store.loading ? "Unlocking saved messages…" : "Your conversations live here.").font(.subheadline.weight(.semibold))
                            Text("Sign in to your instance, then start a DM with a username.").font(.caption).multilineTextAlignment(.center)
                        }.foregroundStyle(p.muted).padding(16)
                    }
                }
                if !store.connected {
                    Button { signIn=true } label: {
                        HStack { Image(systemName:"wifi.slash"); Text("Offline · Sign in to sync").font(.caption.weight(.medium)); Spacer(minLength:0) }
                    }.padding(12).foregroundStyle(p.muted).background(p.rail.opacity(0.5))
                }
                Button { settings=true } label: {
                    HStack(spacing:9) {
                        Avatar(name:store.snapshot?.name(store.account?.username ?? "") ?? "You",dataURL:store.snapshot?.profiles[store.account?.username ?? ""]?.avatar ?? "",size:32)
                        VStack(alignment:.leading,spacing:2) {
                            Text(store.snapshot?.name(store.account?.username ?? "") ?? "Your profile").font(.caption.weight(.semibold)).lineLimit(1)
                            Text(store.connected ? "Connected" : "Offline").font(.caption2).foregroundStyle(p.muted)
                        }
                        Spacer(minLength:0); Image(systemName:"gearshape.fill").foregroundStyle(p.muted)
                    }.padding(12).background(p.rail.opacity(0.6))
                }.buttonStyle(.plain).accessibilityLabel("Profile and settings").disabled(store.loading)
            }.background(p.sidebar)
        }.background(p.sidebar)
    }
}
