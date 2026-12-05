use super::*;
/// Native implementations encrypt state; keys never belong in plaintext files.
pub trait StateStore: Send + Sync {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn save(&self, bytes: &[u8]) -> Result<()>;
}
#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    device: Vec<u8>,
    cursor: u64,
    inbox: Vec<Vec<u8>>,
    chats: BTreeMap<String, Chat>,
    outbox: HashMap<String, Pending>,
    starts: HashMap<String, Vec<u8>>,
    errors: Vec<String>,
    package_dirty: bool,
    #[serde(default)]
    profiles: BTreeMap<String, Profile>,
    #[serde(default)]
    aliases: HashMap<String, String>,
    #[serde(default)]
    image_parts: HashMap<String, images::Assembly>,
    #[serde(default)]
    image_uploads: HashMap<String, images::ImageUpload>,
    #[serde(default)]
    attachments: HashMap<String, attachments::AttachmentRef>,
    #[serde(default)]
    original_uploads: HashMap<String, attachments::PendingOriginal>,
}
pub(super) fn serialize(state: &ClientState) -> Result<Zeroizing<Vec<u8>>> {
    let record = Record {
        version: 1,
        device: state.device.export_state()?.to_vec(),
        cursor: state.cursor,
        inbox: state
            .pending_inbox
            .values()
            .map(|e| e.encode_to_vec())
            .collect(),
        chats: state.chats.clone(),
        outbox: state.outbox.clone(),
        starts: state
            .pending_starts
            .iter()
            .map(|(id, c)| (id.clone(), c.encode_to_vec()))
            .collect(),
        errors: state.errors.clone(),
        package_dirty: state.package_dirty,
        profiles: state.profiles.clone(),
        aliases: state.aliases.clone(),
        image_parts: state.image_parts.clone(),
        image_uploads: state.image_uploads.clone(),
        attachments: state.attachments.clone(),
        original_uploads: state.original_uploads.clone(),
    };
    Ok(Zeroizing::new(serde_json::to_vec(&record)?))
}
pub(super) fn restore(bytes: &[u8], instance: &str, username: &str) -> Result<ClientState> {
    ensure!(bytes.len() <= 64 * 1024 * 1024, "saved state too large");
    let record: Record = serde_json::from_slice(bytes)?;
    ensure!(
        record.version == 1
            && record.inbox.len() <= 256
            && record.chats.len() <= 32
            && record.outbox.len() <= 32
            && record.starts.len() <= 32
            && record.profiles.len() <= 33
            && record.aliases.len() <= 256
            && record.image_parts.len() <= 4
            && record.image_uploads.len() <= 1
            && record.attachments.len() <= 4096
            && record.original_uploads.len() <= 1,
        "invalid saved state"
    );
    let inbox = record
        .inbox
        .into_iter()
        .map(|bytes| Delivery::decode(bytes.as_slice()).map(|e| (e.sequence, e)))
        .collect::<std::result::Result<BTreeMap<_, _>, _>>()?;
    let starts = record
        .starts
        .into_iter()
        .map(|(id, bytes)| CreateConversation::decode(bytes.as_slice()).map(|e| (id, e)))
        .collect::<std::result::Result<HashMap<_, _>, _>>()?;
    Ok(ClientState {
        device: Device::restore(&record.device, instance, username)?,
        cursor: record.cursor,
        pending_inbox: inbox,
        chats: record.chats,
        outbox: record.outbox,
        pending_starts: starts,
        errors: record.errors,
        package_dirty: record.package_dirty,
        profiles: record.profiles,
        aliases: record.aliases,
        image_parts: record.image_parts,
        image_uploads: record.image_uploads,
        attachments: record.attachments,
        original_uploads: record.original_uploads,
    })
}
