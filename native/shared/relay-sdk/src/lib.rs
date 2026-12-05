//! Shared native messaging client. Native persistence uses the encrypted
//! StateStore adapter; the server receives ciphertext and public routing data.
use anyhow::{bail, ensure, Context, Result};
use prost::Message as _;
use rand::{rngs::OsRng, RngCore};
use relay_crypto::{Device, DeviceBundle};
use relay_protocol::{CreateConversation, Delivery, DeliveryBatch, SendMessage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};
use tokio::sync::Mutex;
use zeroize::Zeroizing;
mod attachments;
mod images;
pub use attachments::{ImageAttachment, ImageProbe};
mod saved;
pub use images::ImageContent;
pub use saved::StateStore;

#[derive(Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub sender: String,
    pub text: String,
    pub timestamp: u64,
    pub own: bool,
    #[serde(default)]
    pub image: Option<ImageContent>,
    #[serde(default)]
    pub attachment: Option<ImageAttachment>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub peer: String,
    pub peer_device: String,
    pub verified: bool,
    #[serde(default)]
    pub trust: String,
    pub ready: bool,
    pub messages: Vec<ChatMessage>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub fingerprint: String,
    pub username: String,
    pub conversations: Vec<Chat>,
    pub security_errors: Vec<String>,
    pub profiles: BTreeMap<String, Profile>,
    pub pending_images: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub username: String,
    pub handle: String,
    pub display_name: String,
    pub avatar: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    id: String,
    text: String,
    ciphertext: Vec<u8>,
}
struct ClientState {
    device: Device,
    cursor: u64,
    pending_inbox: BTreeMap<u64, Delivery>,
    chats: BTreeMap<String, Chat>,
    outbox: HashMap<String, Pending>,
    pending_starts: HashMap<String, CreateConversation>,
    errors: Vec<String>,
    package_dirty: bool,
    profiles: BTreeMap<String, Profile>,
    aliases: HashMap<String, String>,
    image_parts: HashMap<String, images::Assembly>,
    image_uploads: HashMap<String, images::ImageUpload>,
    attachments: HashMap<String, attachments::AttachmentRef>,
    original_uploads: HashMap<String, attachments::PendingOriginal>,
}
pub struct MessagingClient {
    client: reqwest::Client,
    origin: String,
    instance_id: String,
    token: String,
    state: Mutex<ClientState>,
    sync_slot: tokio::sync::Semaphore,
    send_slot: tokio::sync::Semaphore,
    image_slot: tokio::sync::Semaphore,
    store: Option<Arc<dyn StateStore>>,
    automatic_trust: bool,
    closed: std::sync::atomic::AtomicBool,
    close_event: tokio::sync::Notify,
}
#[derive(Debug)]
struct Rejected {
    status: u16,
    detail: String,
}
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "instance rejected request ({}): {}",
            self.status, self.detail
        )
    }
}
impl std::error::Error for Rejected {}
fn random_id() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
impl MessagingClient {
    pub async fn connect(
        origin: &str,
        token: &str,
        username: &str,
        expected_instance: &str,
    ) -> Result<Self> {
        Self::connect_inner(
            origin,
            token,
            username,
            expected_instance,
            None,
            false,
            false,
        )
        .await
    }
    pub async fn connect_saved(
        origin: &str,
        token: &str,
        username: &str,
        instance: &str,
        store: Arc<dyn StateStore>,
    ) -> Result<Self> {
        Self::connect_inner(origin, token, username, instance, Some(store), true, false).await
    }
    /// Explicit native-client exception; never inferred from a failed TLS connection.
    pub async fn connect_saved_with_http_consent(
        origin: &str,
        token: &str,
        username: &str,
        instance: &str,
        store: Arc<dyn StateStore>,
        confirmed_origin: &str,
    ) -> Result<Self> {
        ensure!(
            origin == confirmed_origin && origin.starts_with("http://"),
            "HTTP consent must match this exact origin"
        );
        Self::connect_inner(origin, token, username, instance, Some(store), true, true).await
    }
    async fn connect_inner(
        origin: &str,
        token: &str,
        username: &str,
        expected_instance: &str,
        store: Option<Arc<dyn StateStore>>,
        automatic_trust: bool,
        http_consent: bool,
    ) -> Result<Self> {
        let url = reqwest::Url::parse(origin)?;
        ensure!(
            (url.scheme() == "https"
                || url.scheme() == "http"
                    && (http_consent
                        || matches!(
                            url.host_str(),
                            Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
                        )))
                && url.origin().ascii_serialization() == origin
                && url.username().is_empty()
                && url.password().is_none(),
            "invalid secure instance origin"
        );
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(25))
            .build()?;
        let mut restored = None;
        if let Some(store) = &store {
            if let Some(bytes) = store.load()? {
                restored = Some(saved::restore(&bytes, expected_instance, username)?);
            }
        }
        let device = Device::new(expected_instance, username)?;
        let result = Self {
            client,
            origin: origin.to_owned(),
            instance_id: expected_instance.to_owned(),
            token: token.to_owned(),
            state: Mutex::new(restored.unwrap_or(ClientState {
                device,
                cursor: 0,
                pending_inbox: BTreeMap::new(),
                chats: BTreeMap::new(),
                outbox: HashMap::new(),
                pending_starts: HashMap::new(),
                errors: Vec::new(),
                package_dirty: false,
                profiles: BTreeMap::new(),
                aliases: HashMap::new(),
                image_parts: HashMap::new(),
                image_uploads: HashMap::new(),
                attachments: HashMap::new(),
                original_uploads: HashMap::new(),
            })),
            sync_slot: tokio::sync::Semaphore::new(1),
            send_slot: tokio::sync::Semaphore::new(1),
            image_slot: tokio::sync::Semaphore::new(1),
            store,
            automatic_trust,
            closed: std::sync::atomic::AtomicBool::new(false),
            close_event: tokio::sync::Notify::new(),
        };
        result.resume().await?;
        Ok(result)
    }
    /// Restore an authenticated local snapshot without contacting any instance,
    /// publishing a device, generating an identity or advancing message state.
    pub fn cached_snapshot(bytes: &[u8], instance: &str, username: &str) -> Result<Snapshot> {
        Ok(Self::snapshot_state(&saved::restore(
            bytes, instance, username,
        )?))
    }
    pub async fn resume(&self) -> Result<Snapshot> {
        let info: serde_json::Value =
            serde_json::from_slice(&self.request("GET", "/v1/instance", None, false).await?)?;
        ensure!(
            info["instance_id"].as_str() == Some(self.instance_id.as_str())
                && info["messaging_available"] == true,
            "instance identity changed or messaging unavailable"
        );
        {
            let state = self.state.lock().await;
            self.persist(&state)?;
        }
        self.publish().await?;
        self.refresh_profiles().await
    }
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        protobuf: bool,
    ) -> Result<Vec<u8>> {
        let mut request = self
            .client
            .request(method.parse()?, format!("{}{path}", self.origin))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request
                .header(
                    "content-type",
                    if protobuf {
                        "application/x-protobuf"
                    } else {
                        "application/json"
                    },
                )
                .body(body);
        }
        let close = self.close_event.notified();
        tokio::pin!(close);
        close.as_mut().enable();
        ensure!(
            !self.closed.load(std::sync::atomic::Ordering::Acquire),
            "Session closed"
        );
        let mut response = tokio::select! {response=request.send()=>response.context("instance connection failed")?,_=close=>bail!("Session closed")};
        let status = response.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 65536,
                "instance response exceeds limit"
            );
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            return Err(Rejected {
                status: status.as_u16(),
                detail: value["error"]
                    .as_str()
                    .unwrap_or("request failed")
                    .chars()
                    .take(200)
                    .collect(),
            }
            .into());
        }
        Ok(bytes)
    }
    async fn publish(&self) -> Result<()> {
        let bundle = self.state.lock().await.device.bundle();
        self.request(
            "POST",
            "/v1/devices",
            Some(serde_json::to_vec(&bundle)?),
            false,
        )
        .await?;
        let mut state = self.state.lock().await;
        if state.device.bundle().key_package == bundle.key_package {
            state.package_dirty = false;
        }
        Ok(())
    }
    pub async fn directory(&self, username: &str) -> Result<Vec<DeviceBundle>> {
        ensure!(
            (3..=32).contains(&username.len())
                && username
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "invalid username"
        );
        let peers: Vec<DeviceBundle> = serde_json::from_slice(
            &self
                .request(
                    "GET",
                    &format!("/v1/devices/{}", username.to_ascii_lowercase()),
                    None,
                    false,
                )
                .await?,
        )?;
        ensure!(
            peers.len() <= 8
                && peers.iter().all(|p| {
                    (3..=32).contains(&p.username.len())
                        && p.username
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                        && peers
                            .first()
                            .is_some_and(|first| first.username == p.username)
                }),
            "invalid device directory response"
        );
        if let Some(peer) = peers.first() {
            let mut state = self.state.lock().await;
            let alias = username.to_ascii_lowercase();
            if let Some(identity) = state.aliases.get(&alias) {
                ensure!(
                    identity == &peer.username,
                    "CONTACT ACCOUNT CHANGED: username now points to another identity"
                );
            } else {
                ensure!(state.aliases.len() < 256, "contact alias limit reached");
                state.aliases.insert(alias, peer.username.clone());
                self.persist(&state)?;
            }
        }
        Ok(peers)
    }
    pub async fn verify(&self, peer: DeviceBundle, compared: &str) -> Result<Snapshot> {
        let mut state = self.state.lock().await;
        state.device.verify(&peer, compared)?;
        Self::process(&mut state);
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub async fn start(&self, peer: DeviceBundle) -> Result<String> {
        let _permit = self
            .send_slot
            .try_acquire()
            .context("another message operation is in progress")?;
        let request = {
            let mut state = self.state.lock().await;
            if self.automatic_trust {
                state.device.remember(&peer)?;
            }
            if let Some(pending) = state.pending_starts.get(&peer.device_id) {
                pending.clone()
            } else {
                ensure!(state.chats.len() < 32, "conversation limit reached");
                let (group_id, welcome) = state.device.start(&peer)?;
                let request = CreateConversation {
                    peer_device: peer.device_id.clone(),
                    key_package_hash: hex::encode(Sha256::digest(&peer.key_package)),
                    group_id,
                    welcome,
                    message_id: random_id(),
                };
                state
                    .pending_starts
                    .insert(peer.device_id.clone(), request.clone());
                request
            }
        };
        let group_id = request.group_id.clone();
        {
            let state = self.state.lock().await;
            self.persist(&state)?;
        }
        let delivery = self
            .request(
                "POST",
                "/v1/conversations",
                Some(request.encode_to_vec()),
                true,
            )
            .await;
        if let Err(error) = delivery {
            if error
                .downcast_ref::<Rejected>()
                .is_some_and(|e| (400..500).contains(&e.status) && e.status != 429)
            {
                let mut state = self.state.lock().await;
                state.pending_starts.remove(&peer.device_id);
                state.device.discard(&group_id)?;
            }
            return Err(error);
        }
        self.state
            .lock()
            .await
            .pending_starts
            .remove(&peer.device_id);
        let mut state = self.state.lock().await;
        state
            .chats
            .entry(group_id.clone())
            .and_modify(|chat| {
                chat.ready = true;
                chat.verified = true;
            })
            .or_insert(Chat {
                id: group_id.clone(),
                peer: peer.username,
                peer_device: peer.device_id,
                verified: true,
                trust: String::new(),
                ready: true,
                messages: Vec::new(),
            });
        self.persist(&state)?;
        drop(state);
        self.refresh_profiles().await?;
        Ok(group_id)
    }
    pub async fn send(&self, group_id: &str, text: &str) -> Result<Snapshot> {
        ensure!(
            {
                let state = self.state.lock().await;
                !state.image_uploads.contains_key(group_id)
                    && !state.original_uploads.contains_key(group_id)
            },
            "retry the pending image before sending text"
        );
        self.send_record(group_id, &images::encode_text(text)?)
            .await
    }
    async fn send_record(&self, group_id: &str, text: &str) -> Result<Snapshot> {
        let _permit = self
            .send_slot
            .try_acquire()
            .context("another message operation is in progress")?;
        if self.automatic_trust {
            let (name, id) = {
                let state = self.state.lock().await;
                let chat = state.chats.get(group_id).context("unknown conversation")?;
                (chat.peer.clone(), chat.peer_device.clone())
            };
            let peers = self.directory(&name).await?;
            ensure!(
                !peers.is_empty(),
                "Contact device is unavailable; sending paused until they reconnect"
            );
            ensure!(peers.iter().any(|peer|peer.device_id==id),"CONTACT KEY CHANGED: sending paused; compare the new fingerprint before continuing");
        }
        let frame = {
            let mut state = self.state.lock().await;
            ensure!(
                state
                    .chats
                    .get(group_id)
                    .is_some_and(|c| c.ready && c.verified),
                "verified active conversation required"
            );
            if let Some(p) = state.outbox.get(group_id) {
                ensure!(
                    p.text == text,
                    "retry the pending message before sending different text"
                );
            } else {
                let ciphertext = state.device.encrypt(group_id, text)?;
                state.outbox.insert(
                    group_id.to_owned(),
                    Pending {
                        id: random_id(),
                        text: text.to_owned(),
                        ciphertext,
                    },
                );
            }
            let p = &state.outbox[group_id];
            SendMessage {
                group_id: group_id.to_owned(),
                message_id: p.id.clone(),
                ciphertext: p.ciphertext.clone(),
            }
        };
        {
            let state = self.state.lock().await;
            self.persist(&state)?;
        }
        self.request("POST", "/v1/messages", Some(frame.encode_to_vec()), true)
            .await?;
        let mut state = self.state.lock().await;
        let username = state.device.bundle().username;
        if let Some(p) = state.outbox.remove(group_id) {
            images::apply(
                &mut state,
                group_id,
                ChatMessage {
                    id: p.id,
                    sender: username,
                    text: p.text,
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    own: true,
                    image: None,
                    attachment: None,
                },
            )?;
        }
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub async fn sync(&self, wait: bool) -> Result<Snapshot> {
        let _permit = self
            .sync_slot
            .acquire()
            .await
            .context("synchronization unavailable")?;
        let (cursor, dirty) = {
            let state = self.state.lock().await;
            (state.cursor, state.package_dirty)
        };
        if dirty {
            self.publish().await?;
        }
        let bytes = self
            .request(
                "GET",
                &format!(
                    "/v1/events?after={cursor}&wait={}",
                    if wait { 20 } else { 0 }
                ),
                None,
                true,
            )
            .await?;
        let batch = DeliveryBatch::decode(bytes.as_slice())?;
        let changed = !batch.events.is_empty();
        ensure!(batch.events.len() <= 32, "delivery batch too large");
        let mut incoming_peers = Vec::new();
        if self.automatic_trust {
            let mut seen = std::collections::HashSet::new();
            for event in &batch.events {
                if seen.insert(event.sender_device.clone()) {
                    if let Some(peer) = self
                        .directory(&event.sender_username)
                        .await?
                        .into_iter()
                        .find(|p| p.device_id == event.sender_device)
                    {
                        incoming_peers.push(peer);
                    }
                }
            }
        }
        let mut state = self.state.lock().await;
        for peer in incoming_peers {
            if let Err(error) = state.device.remember(&peer) {
                Self::error(&mut state, &error.to_string());
            }
        }
        for event in batch.events {
            ensure!(event.sequence > state.cursor, "non-monotonic delivery");
            ensure!(
                state.pending_inbox.len() < 256,
                "pending verification inbox is full"
            );
            state.cursor = event.sequence;
            state.pending_inbox.insert(event.sequence, event);
        }
        let previous: Vec<_> = state
            .chats
            .values()
            .filter_map(|c| c.messages.last().map(|m| m.id.clone()))
            .collect();
        Self::process(&mut state);
        let current: Vec<_> = state
            .chats
            .values()
            .filter_map(|c| c.messages.last().map(|m| m.id.clone()))
            .collect();
        let refresh = previous != current
            || state
                .chats
                .values()
                .any(|c| !state.profiles.contains_key(&c.peer));
        if changed {
            self.persist(&state)?;
        }
        drop(state);
        if changed && refresh {
            self.refresh_profiles().await?;
        }
        Ok(self.snapshot().await)
    }
    fn process(state: &mut ClientState) {
        let sequences: Vec<_> = state.pending_inbox.keys().copied().collect();
        for sequence in sequences {
            let event = state.pending_inbox[&sequence].clone();
            if !state.chats.contains_key(&event.group_id) {
                if state.chats.len() >= 32 {
                    Self::error(
                        state,
                        "Conversation limit reached; ciphertext not processed.",
                    );
                    break;
                }
                state.chats.insert(
                    event.group_id.clone(),
                    Chat {
                        id: event.group_id.clone(),
                        peer: event.sender_username.clone(),
                        peer_device: event.sender_device.clone(),
                        verified: false,
                        trust: String::new(),
                        ready: false,
                        messages: Vec::new(),
                    },
                );
            }
            if !state.device.is_verified(&event.sender_device) {
                continue;
            }
            if state.device.verified_username(&event.sender_device)
                != Some(event.sender_username.as_str())
            {
                Self::error(
                    state,
                    "A delivery contained a mismatched account identity and was rejected.",
                );
                state.pending_inbox.remove(&sequence);
                continue;
            }
            let result: Result<()> = (|| {
                if event.kind == 1 {
                    state
                        .device
                        .join(&event.group_id, &event.sender_device, &event.payload)?;
                    let c = state
                        .chats
                        .get_mut(&event.group_id)
                        .context("unknown chat")?;
                    ensure!(
                        c.peer_device == event.sender_device,
                        "conversation sender changed"
                    );
                    c.ready = true;
                    c.verified = true;
                    state.device.replenish()?;
                    state.package_dirty = true;
                } else if event.kind == 2 {
                    let text = state.device.decrypt(
                        &event.group_id,
                        &event.sender_device,
                        &event.payload,
                    )?;
                    let c = state
                        .chats
                        .get_mut(&event.group_id)
                        .context("unknown chat")?;
                    c.ready = true;
                    c.verified = true;
                    let sender = c.peer.clone();
                    images::apply(
                        state,
                        &event.group_id,
                        ChatMessage {
                            id: hex::encode(Sha256::digest(&event.payload)),
                            sender,
                            text,
                            timestamp: event.created_at,
                            own: false,
                            image: None,
                            attachment: None,
                        },
                    )?;
                } else {
                    bail!("unsupported delivery kind");
                }
                Ok(())
            })();
            if result.is_err() {
                Self::error(
                    state,
                    "A message failed encryption validation and was not displayed.",
                );
            }
            state.pending_inbox.remove(&sequence);
        }
    }
    fn error(state: &mut ClientState, message: &str) {
        state.errors.push(message.to_owned());
        if state.errors.len() > 8 {
            state.errors.remove(0);
        }
    }
    fn snapshot_state(state: &ClientState) -> Snapshot {
        let bundle = state.device.bundle();
        let mut conversations: Vec<_> = state.chats.values().cloned().collect();
        for chat in &mut conversations {
            chat.trust = state.device.trust_level(&chat.peer_device).to_owned();
            chat.verified = state.device.is_verified(&chat.peer_device);
            if chat.trust == "unknown" && state.device.known_device(&chat.peer).is_some() {
                chat.trust = "changed".into();
            }
        }
        Snapshot {
            fingerprint: bundle.device_id,
            username: bundle.username,
            conversations,
            security_errors: state.errors.clone(),
            profiles: state.profiles.clone(),
            pending_images: state
                .image_uploads
                .keys()
                .chain(state.original_uploads.keys())
                .cloned()
                .collect(),
        }
    }
    fn persist(&self, state: &ClientState) -> Result<()> {
        if let Some(store) = &self.store {
            let bytes = saved::serialize(state)?;
            store.save(&bytes)?;
        }
        Ok(())
    }
    pub async fn dm(&self, username: &str) -> Result<String> {
        let peers = self.directory(username).await?;
        ensure!(
            !peers.is_empty(),
            "No messaging device found for this username. Ask them to sign in to this instance."
        );
        let peer = {
            let state = self.state.lock().await;
            if let Some(known) = state.device.known_device(&peers[0].username) {
                peers.iter().find(|p|p.device_id==known).cloned().context("CONTACT KEY CHANGED: sending paused; compare the new fingerprint before continuing")?
            } else {
                ensure!(peers.len()==1,"Contact must have one available device; choose a device in security details if more than one is listed");
                peers[0].clone()
            }
        };
        {
            let state = self.state.lock().await;
            if let Some(chat) = state
                .chats
                .values()
                .find(|c| c.peer_device == peer.device_id && c.ready)
            {
                return Ok(chat.id.clone());
            }
        }
        self.start(peer).await
    }
    pub async fn refresh_profiles(&self) -> Result<Snapshot> {
        let names = {
            let state = self.state.lock().await;
            let mut names = std::collections::BTreeSet::from([state.device.bundle().username]);
            for c in state.chats.values() {
                names.insert(c.peer.clone());
            }
            names
        };
        for name in names {
            let result = self
                .request("GET", &format!("/v1/profiles/{name}"), None, false)
                .await;
            if let Ok(bytes) = result {
                if let Ok(profile) = serde_json::from_slice::<Profile>(&bytes) {
                    if profile.username == name
                        && profile.handle.len() <= 32
                        && profile.display_name.len() <= 256
                        && profile.avatar.len() <= 22_000
                        && images::valid_avatar(&profile.avatar)
                    {
                        let mut state = self.state.lock().await;
                        state.profiles.insert(name, profile);
                    }
                }
            }
        }
        let state = self.state.lock().await;
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub async fn snapshot(&self) -> Snapshot {
        Self::snapshot_state(&*self.state.lock().await)
    }
    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }
    pub fn close(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        self.close_event.notify_waiters();
    }
}
fn trim(chat: &mut Chat) {
    if chat.messages.len() > 100 {
        chat.messages.drain(..chat.messages.len() - 100);
    }
}
