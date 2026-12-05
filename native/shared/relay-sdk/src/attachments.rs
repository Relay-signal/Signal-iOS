//! Original-byte images. AES-GCM keys/nonces are carried only inside MLS and
//! encrypted local state. The server stores opaque, bounded ciphertext files.
use super::*;
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use relay_protocol::images::{MAX_CIPHER_IMAGE_BYTES, MAX_ORIGINAL_IMAGE_BYTES};
#[derive(Clone, Serialize, Deserialize)]
pub struct ImageAttachment {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub bytes: usize,
    pub width: usize,
    pub height: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct AttachmentRef {
    pub info: ImageAttachment,
    key: String,
    nonce: String,
    sha256: String,
    cipher_sha256: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct PendingOriginal {
    reference: AttachmentRef,
    ciphertext: String,
    caption: String,
}
#[derive(Serialize)]
pub struct ImageProbe {
    pub mime: String,
    pub bytes: usize,
    pub width: usize,
    pub height: usize,
    pub sha256: String,
}
fn probe(bytes: &[u8]) -> Result<ImageProbe> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_ORIGINAL_IMAGE_BYTES,
        "Original images must be 8 MiB or smaller; files are never resized"
    );
    let mime = match imagesize::image_type(bytes)? {
        imagesize::ImageType::Png => "image/png",
        imagesize::ImageType::Jpeg => "image/jpeg",
        imagesize::ImageType::Webp => "image/webp",
        _ => bail!("Choose a PNG, JPEG or WebP image"),
    };
    let size = imagesize::blob_size(bytes)?;
    ensure!(
        size.width > 0
            && size.height > 0
            && size.width <= 16384
            && size.height <= 16384
            && size.width.saturating_mul(size.height) <= 64_000_000,
        "Image exceeds the 64-megapixel or 16384-pixel dimension limit; no resizing was applied"
    );
    Ok(ImageProbe {
        mime: mime.to_owned(),
        bytes: bytes.len(),
        width: size.width,
        height: size.height,
        sha256: hex::encode(Sha256::digest(bytes)),
    })
}
fn data_bytes(data_url: &str) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(
        data_url.len() <= MAX_ORIGINAL_IMAGE_BYTES.div_ceil(3) * 4 + 32,
        "image exceeds 8 MiB"
    );
    let (header, data) = data_url.split_once(',').context("invalid image data")?;
    ensure!(
        matches!(
            header,
            "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
        ),
        "unsupported image type"
    );
    let bytes = Zeroizing::new(STANDARD.decode(data)?);
    let info = probe(&bytes)?;
    ensure!(
        header == format!("data:{};base64", info.mime),
        "image type does not match its bytes"
    );
    Ok(bytes)
}
fn hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_hexdigit())
}
impl AttachmentRef {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            hex(&self.info.id, 32)
                && hex(&self.key, 64)
                && hex(&self.nonce, 24)
                && hex(&self.sha256, 64)
                && hex(&self.cipher_sha256, 64)
                && self.info.name.len() <= 128
                && !self.info.name.chars().any(char::is_control)
                && matches!(
                    self.info.mime.as_str(),
                    "image/png" | "image/jpeg" | "image/webp"
                )
                && self.info.bytes > 0
                && self.info.bytes <= MAX_ORIGINAL_IMAGE_BYTES
                && self.info.width > 0
                && self.info.height > 0
                && self.info.width <= 16384
                && self.info.height <= 16384
                && self.info.width.saturating_mul(self.info.height) <= 64_000_000,
            "invalid original-image reference"
        );
        Ok(())
    }
    fn aad(&self, group: &str) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(
            "relay-original-image-v1",
            group,
            &self.info.id,
            &self.info.mime,
            self.info.bytes,
            self.info.width,
            self.info.height,
            &self.sha256,
        ))?)
    }
}
pub(super) fn receive(
    state: &mut ClientState,
    group: &str,
    message: &mut ChatMessage,
    reference: AttachmentRef,
    caption: String,
) -> Result<bool> {
    reference.validate()?;
    ensure!(caption.len() <= 512, "image caption too long");
    let key = format!("{group}:{}", reference.info.id);
    ensure!(
        state.attachments.contains_key(&key) || state.attachments.len() < 4096,
        "image reference limit reached"
    );
    if let Some(old) = state.attachments.get(&key) {
        ensure!(
            old.key == reference.key
                && old.nonce == reference.nonce
                && old.cipher_sha256 == reference.cipher_sha256,
            "image reference changed"
        );
    }
    if state
        .chats
        .get(group)
        .is_some_and(|c| c.messages.iter().any(|m| m.id == reference.info.id))
    {
        return Ok(false);
    }
    message.id = reference.info.id.clone();
    message.text = caption;
    message.attachment = Some(reference.info.clone());
    state.attachments.insert(key, reference);
    Ok(true)
}
fn cache(state: &mut ClientState, group: &str, id: &str, data_url: String) -> Result<()> {
    let chat = state.chats.get_mut(group).context("unknown conversation")?;
    let message = chat
        .messages
        .iter_mut()
        .find(|m| m.id == id)
        .context("image message no longer in recent history")?;
    let name = message
        .attachment
        .as_ref()
        .context("missing image descriptor")?
        .name
        .clone();
    message.image = Some(images::ImageContent {
        id: id.to_owned(),
        name,
        data_url,
    });
    images::trim_cache(state);
    Ok(())
}
impl MessagingClient {
    pub fn inspect_image(data_url: &str) -> Result<ImageProbe> {
        let bytes = data_bytes(data_url)?;
        probe(&bytes)
    }
    pub async fn send_image(
        &self,
        group: &str,
        name: &str,
        data_url: &str,
        caption: &str,
    ) -> Result<Snapshot> {
        let _slot = self
            .image_slot
            .try_acquire()
            .context("another image transfer is in progress")?;
        ensure!(
            name.len() <= 128 && !name.chars().any(char::is_control) && caption.len() <= 512,
            "image name or caption too long"
        );
        let bytes = data_bytes(data_url)?;
        let info = probe(&bytes)?;
        {
            let mut state = self.state.lock().await;
            ensure!(
                state
                    .chats
                    .get(group)
                    .is_some_and(|c| c.ready && c.verified),
                "active encrypted conversation required"
            );
            ensure!(
                state.image_uploads.is_empty(),
                "finish the pending legacy image first"
            );
            if let Some(p) = state.original_uploads.get(group) {
                ensure!(
                    p.reference.sha256 == info.sha256
                        && p.caption == caption
                        && p.reference.info.name == name,
                    "retry the pending original image before choosing another"
                );
            } else {
                ensure!(
                    state.original_uploads.is_empty() && !state.outbox.contains_key(group),
                    "retry the pending message or image first"
                );
                let mut key = Zeroizing::new([0u8; 32]);
                let mut nonce = [0u8; 12];
                OsRng.fill_bytes(key.as_mut());
                OsRng.fill_bytes(&mut nonce);
                let mut reference = AttachmentRef {
                    info: ImageAttachment {
                        id: random_id(),
                        name: name.to_owned(),
                        mime: info.mime,
                        bytes: info.bytes,
                        width: info.width,
                        height: info.height,
                    },
                    key: hex::encode(key.as_ref()),
                    nonce: hex::encode(nonce),
                    sha256: info.sha256,
                    cipher_sha256: String::new(),
                };
                let cipher = Aes256Gcm::new_from_slice(key.as_ref())
                    .map_err(|_| anyhow::anyhow!("invalid image key"))?
                    .encrypt(
                        Nonce::from_slice(&nonce),
                        Payload {
                            msg: &bytes,
                            aad: &reference.aad(group)?,
                        },
                    )
                    .map_err(|_| anyhow::anyhow!("image encryption failed"))?;
                reference.cipher_sha256 = hex::encode(Sha256::digest(&cipher));
                reference.validate()?;
                state.original_uploads.insert(
                    group.to_owned(),
                    PendingOriginal {
                        reference,
                        ciphertext: STANDARD.encode(cipher),
                        caption: caption.to_owned(),
                    },
                );
                self.persist(&state)?;
            }
        }
        let id = self
            .state
            .lock()
            .await
            .original_uploads
            .get(group)
            .context("missing original upload")?
            .reference
            .info
            .id
            .clone();
        self.finish_original(group).await?;
        let mut state = self.state.lock().await;
        cache(&mut state, group, &id, data_url.to_owned())?;
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub async fn cancel_original(&self, group: &str) -> Result<Snapshot> {
        let _slot = self
            .image_slot
            .try_acquire()
            .context("another image transfer is in progress")?;
        let mut state = self.state.lock().await;
        ensure!(
            !state.outbox.contains_key(group),
            "This image message may have been delivered; retry it before continuing"
        );
        state
            .original_uploads
            .remove(group)
            .context("no unsent original image")?;
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub(super) async fn retry_original(&self, group: &str) -> Result<Snapshot> {
        let _slot = self
            .image_slot
            .try_acquire()
            .context("another image transfer is in progress")?;
        self.finish_original(group).await
    }
    async fn finish_original(&self, group: &str) -> Result<Snapshot> {
        let pending = self
            .state
            .lock()
            .await
            .original_uploads
            .get(group)
            .context("no pending original image")?
            .clone();
        {
            let mut state = self.state.lock().await;
            if state.chats.get(group).is_some_and(|c| {
                c.messages
                    .iter()
                    .any(|m| m.own && m.id == pending.reference.info.id && m.attachment.is_some())
            }) {
                state.original_uploads.remove(group);
                self.persist(&state)?;
                return Ok(Self::snapshot_state(&state));
            }
        }
        let cipher = STANDARD.decode(&pending.ciphertext)?;
        ensure!(
            cipher.len() <= MAX_CIPHER_IMAGE_BYTES,
            "saved image exceeds limit"
        );
        let response = self
            .client
            .post(format!(
                "{}/v1/attachments/{group}/{}",
                self.origin, pending.reference.info.id
            ))
            .bearer_auth(&self.token)
            .header("content-type", "application/octet-stream")
            .header("x-cipher-sha256", &pending.reference.cipher_sha256)
            .timeout(Duration::from_secs(120))
            .body(cipher)
            .send()
            .await
            .context("encrypted image upload failed; retry to resume")?;
        ensure!(
            response.status().is_success(),
            "Encrypted image upload rejected (HTTP {}); check server storage/quota and retry",
            response.status()
        );
        let wire = images::original_wire(pending.reference, pending.caption)?;
        self.send_record(group, &wire).await?;
        let mut state = self.state.lock().await;
        state.original_uploads.remove(group);
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
    pub async fn fetch_image(&self, group: &str, id: &str) -> Result<Snapshot> {
        let _slot = self
            .image_slot
            .try_acquire()
            .context("another image transfer is in progress")?;
        let reference = {
            let state = self.state.lock().await;
            ensure!(
                state.chats.get(group).is_some_and(|c| c
                    .messages
                    .iter()
                    .any(|m| m.id == id && m.attachment.is_some())),
                "unknown image message"
            );
            state
                .attachments
                .get(&format!("{group}:{id}"))
                .context("original image keys are unavailable")?
                .clone()
        };
        reference.validate()?;
        let mut response = self
            .client
            .get(format!("{}/v1/attachments/{id}", self.origin))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .context("original image download failed")?;
        ensure!(
            response.status().is_success(),
            "Original image unavailable (HTTP {}); reconnect/sign in or ask the sender to resend",
            response.status()
        );
        let expected = reference.info.bytes + 16;
        if let Some(size) = response.content_length() {
            ensure!(size == expected as u64, "encrypted image length mismatch");
        }
        let mut cipher = Vec::with_capacity(expected);
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                cipher.len() + chunk.len() <= expected,
                "encrypted image exceeds declared size"
            );
            cipher.extend_from_slice(&chunk);
        }
        ensure!(
            cipher.len() == expected
                && hex::encode(Sha256::digest(&cipher)) == reference.cipher_sha256,
            "encrypted image checksum mismatch"
        );
        let key = Zeroizing::new(hex::decode(&reference.key)?);
        let nonce = hex::decode(&reference.nonce)?;
        let clear = Zeroizing::new(
            Aes256Gcm::new_from_slice(&key)
                .map_err(|_| anyhow::anyhow!("invalid image key"))?
                .decrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: &cipher,
                        aad: &reference.aad(group)?,
                    },
                )
                .map_err(|_| {
                    anyhow::anyhow!("Image authentication failed; nothing was displayed")
                })?,
        );
        let actual = probe(&clear)?;
        ensure!(
            actual.mime == reference.info.mime
                && actual.bytes == reference.info.bytes
                && actual.width == reference.info.width
                && actual.height == reference.info.height
                && actual.sha256 == reference.sha256,
            "original image metadata/hash mismatch"
        );
        let data_url = format!(
            "data:{};base64,{}",
            reference.info.mime,
            STANDARD.encode(&clear)
        );
        let mut state = self.state.lock().await;
        cache(&mut state, group, id, data_url)?;
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
}
