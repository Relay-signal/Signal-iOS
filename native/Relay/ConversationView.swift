import SwiftUI
import UniformTypeIdentifiers
import ImageIO

struct ConversationView: View {
    var showBack = false
    @EnvironmentObject private var store: RelayStore
    @Environment(\.relayPalette) private var p
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var pickingImage = false
    @State private var verifying = false
    @State private var members = false
    @State private var exported: OriginalDocument?
    @State private var exportName = "image"
    @State private var exporting = false
    var body: some View {
        VStack(spacing:0) {
            if let chat=store.conversation {
                HStack(spacing:10) {
                    if showBack {
                        Button {dismiss()} label:{Image(systemName:"chevron.left").font(.headline)}.accessibilityLabel("Back to conversations")
                    }
                    Text("@").font(.title2).foregroundStyle(p.muted)
                    Text(store.snapshot?.name(chat.peer) ?? chat.peer).font(.headline).lineLimit(1)
                    Spacer()
                    Button { verifying=true } label:{Image(systemName:chat.ready ? "lock.shield" : "exclamationmark.shield")}.accessibilityLabel(chat.securityLabel)
                    Button { members=true } label:{Image(systemName:"person.2.fill")}.accessibilityLabel("Conversation participants")
                }.padding(.horizontal,16).frame(height:50).background(p.canvas.shadow(.drop(color:.black.opacity(0.2),radius:1,y:1)))
                HStack(spacing:6) {
                    Image(systemName:store.connected ? "lock.fill" : "wifi.slash")
                    Text(store.connected ? chat.securityLabel : "Offline · Saved history · Sign in to sync")
                    Spacer(minLength:0)
                }.font(.caption2).foregroundStyle(p.muted).padding(.horizontal,16).padding(.vertical,8).background(p.sidebar)
                if store.connected && store.account?.origin.hasPrefix("http://") == true {
                    Label("HTTP transport · Password and session exposed",systemImage:"exclamationmark.triangle.fill")
                        .font(.caption).foregroundStyle(.orange).padding(8).frame(maxWidth:.infinity,alignment:.leading).background(p.sidebar)
                }
                if let warning=store.snapshot?.security_errors.last {
                    Text(warning).font(.caption).foregroundStyle(.orange).padding(12).frame(maxWidth:.infinity,alignment:.leading).background(p.rail)
                }
                ScrollViewReader { scroll in
                    ScrollView {
                        LazyVStack(alignment:.leading,spacing:18) {
                            VStack(alignment:.leading,spacing:8) {
                                Avatar(name:store.snapshot?.name(chat.peer) ?? chat.peer,dataURL:store.snapshot?.profiles[chat.peer]?.avatar ?? "",size:64)
                                Text(store.snapshot?.name(chat.peer) ?? chat.peer).font(.largeTitle.weight(.bold))
                                Text("This is your encrypted conversation with @\(store.snapshot?.profiles[chat.peer]?.handle ?? chat.peer).").font(.subheadline).foregroundStyle(p.muted)
                            }.padding(.top,28).padding(.bottom,12)
                            ForEach(chat.messages) { message in
                                MessageRow(message:message,export:{image in
                                    guard let bytes=OriginalImage.bytes(image.data_url) else { return }
                                    exported=OriginalDocument(data:bytes); exportName=Self.safeName(image.name); exporting=true
                                }).id(message.id)
                            }
                            Color.clear.frame(height:1).id("latest")
                        }.padding(.horizontal,16).padding(.bottom,12)
                    }.defaultScrollAnchor(.bottom)
                     .onChange(of:chat.messages.count) { _, _ in scroll.scrollTo("latest",anchor:.bottom) }
                }
                if store.snapshot?.pending_images.contains(chat.id) == true {
                    HStack { Text("Image delivery pending").font(.caption); Spacer(); Button("Retry") { Task { await store.retryImage() } }; Button("Cancel") { Task { await store.retryImage(cancel:true) } } }
                        .font(.caption).padding(12).disabled(!store.connected || store.busy)
                }
                HStack(alignment:.bottom,spacing:12) {
                    Button { pickingImage=true } label:{Image(systemName:"plus.circle.fill").font(.title2)}.accessibilityLabel("Send original image").disabled(!store.canSend)
                    TextField(store.connected ? "Message @\(store.snapshot?.profiles[chat.peer]?.handle ?? chat.peer)" : "Sign in to send messages",text:$text,axis:.vertical)
                        .lineLimit(1...6).disabled(!store.canSend).accessibilityIdentifier("messageComposer")
                    Button {
                        let value=text
                        Task { await store.send(value); if store.error == nil {text=""} }
                    } label:{Image(systemName:"paperplane.fill").font(.title3)}
                        .disabled(!store.canSend || text.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty)
                        .accessibilityLabel("Send message")
                }.foregroundStyle(p.muted).padding(13).background(p.raised,in:RoundedRectangle(cornerRadius:8)).padding(12)
            } else {
                Spacer()
                Image(systemName:"bolt.horizontal.circle.fill").font(.system(size:64)).foregroundStyle(p.highlight)
                Text("Built to connect, not collect.").font(.title3.weight(.bold)).padding(.top,12)
                Text("Choose a conversation to get started.").foregroundStyle(p.muted).font(.subheadline).padding(.top,4)
                Spacer()
            }
        }.background(p.canvas).foregroundStyle(p.text)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden,for:.navigationBar)
        .sheet(isPresented:$verifying) { VerificationView() }
        .sheet(isPresented:$members) { ParticipantsView() }
        .fileImporter(isPresented:$pickingImage,allowedContentTypes:[.png,.jpeg,UTType("org.webmproject.webp") ?? .image]) { result in
            guard case .success(let url)=result else { return }
            Task {
                do {
                    let data=try await Task.detached {
                        let access=url.startAccessingSecurityScopedResource(); defer {if access {url.stopAccessingSecurityScopedResource()}}
                        let size=try url.resourceValues(forKeys:[.fileSizeKey]).fileSize ?? 0
                        guard size > 0 && size <= 8 * 1024 * 1024 else {throw RelayError(message:"Images must be 8 MiB or smaller; no resizing is applied")}
                        let file=try FileHandle(forReadingFrom:url); defer {try? file.close()}
                        let data=try file.read(upToCount:8 * 1024 * 1024 + 1) ?? Data()
                        guard data.count <= 8 * 1024 * 1024 else {throw RelayError(message:"Image exceeds 8 MiB")}
                        return data
                    }.value
                    await store.sendImage(data,name:url.lastPathComponent)
                } catch { store.error=error.localizedDescription }
            }
        }
        .fileExporter(isPresented:$exporting,document:exported,contentType:.data,defaultFilename:exportName) { result in
            if case .failure(let error)=result {store.error=error.localizedDescription}
            exported=nil
        }
    }
    private static func safeName(_ value: String) -> String {
        let name=URL(fileURLWithPath:value).lastPathComponent.filter { !$0.isNewline && !$0.isASCIIControl }
        return name.isEmpty ? "original-image" : String(name.prefix(120))
    }
}
private extension Character { var isASCIIControl: Bool { unicodeScalars.contains { $0.value < 32 || $0.value == 127 } } }
struct OriginalDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    let data: Data
    init(data:Data) { self.data=data }
    init(configuration:ReadConfiguration) throws {data=configuration.file.regularFileContents ?? Data()}
    func fileWrapper(configuration:WriteConfiguration) throws -> FileWrapper {FileWrapper(regularFileWithContents:data)}
}

private struct MessageRow: View {
    let message: ChatMessage
    let export: (ImageContent)->Void
    @EnvironmentObject private var store: RelayStore
    @Environment(\.relayPalette) private var p
    var body: some View {
        HStack(alignment:.top,spacing:12) {
            Avatar(name:store.snapshot?.name(message.sender) ?? message.sender,dataURL:store.snapshot?.profiles[message.sender]?.avatar ?? "")
            VStack(alignment:.leading,spacing:5) {
                HStack(alignment:.firstTextBaseline,spacing:8) {
                    Text(store.snapshot?.name(message.sender) ?? message.sender).font(.subheadline.weight(.semibold))
                    Text(message.date,format:.dateTime.month(.abbreviated).day().hour().minute()).font(.caption2).foregroundStyle(p.muted)
                }
                if !message.text.isEmpty {Text(message.text).font(.system(size:15)).textSelection(.enabled).fixedSize(horizontal:false,vertical:true)}
                if let image=message.image {
                    ImagePreview(content:image)
                    Button {export(image)} label:{Label("Save original",systemImage:"square.and.arrow.down")}.font(.caption)
                } else if let file=message.attachment {
                    Button {Task {await store.fetch(file)}} label:{
                        VStack(alignment:.leading,spacing:6) {
                            Label(file.name,systemImage:"photo")
                            Text("\(file.width) × \(file.height) · \(ByteCountFormatter.string(fromByteCount:Int64(file.bytes),countStyle:.file)) · Load original").font(.caption)
                        }.padding(14).background(p.sidebar,in:RoundedRectangle(cornerRadius:7))
                    }.disabled(!store.connected || store.busy)
                }
            }
            Spacer(minLength:0)
        }
    }
}
private struct ImagePreview: View {
    let content: ImageContent
    @State private var image: UIImage?
    var body: some View {
        Group {
            if let image {Image(uiImage:image).resizable().scaledToFit()}
            else {Label("Loading preview",systemImage:"photo").font(.caption).padding(24)}
        }.frame(maxWidth:440,maxHeight:320,alignment:.leading).clipShape(RoundedRectangle(cornerRadius:7))
         .accessibilityLabel(content.name)
         .task(id:content.id) {
             let dataURL=content.data_url
             image=await Task.detached(priority:.utility) {
                 guard let data=OriginalImage.bytes(dataURL), let source=CGImageSourceCreateWithData(data as CFData,nil),
                       let thumbnail=CGImageSourceCreateThumbnailAtIndex(source,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,
                           kCGImageSourceThumbnailMaxPixelSize:1000,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else {return nil as UIImage?}
                 return UIImage(cgImage:thumbnail)
             }.value
         }
    }
}
