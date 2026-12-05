use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
const PREFIX: &str = "\u{1e}relay-image-v1:";
const CHUNK: usize = 4096;
#[derive(Clone, Serialize, Deserialize)]
pub struct ImageContent {
    pub id: String,
    pub name: String,
    pub data_url: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ImageUpload {
    id: String,
    name: String,
    data: String,
    caption: String,
    next: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Assembly {
    id: String,
    name: String,
    total: usize,
    digest: String,
    data: String,
    next: usize,
    #[serde(default)]
    inserted_at: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Content {
    Original {
        reference: attachments::AttachmentRef,
        caption: String,
    },
    Text {
        body: String,
    },
    Image {
        id: String,
        name: String,
        index: usize,
        total: usize,
        digest: String,
        data: String,
        caption: String,
    },
}
pub(super) fn valid_avatar(value: &str) -> bool {
    value.is_empty()
        || value
            .strip_prefix("data:image/png;base64,")
            .and_then(|data| STANDARD.decode(data).ok())
            .is_some_and(|bytes| {
                relay_protocol::images::valid_png(
                    &bytes,
                    relay_protocol::images::MAX_AVATAR_BYTES,
                    256,
                )
            })
}
pub(super) fn encode_text(text: &str) -> Result<String> {
    if text.starts_with(PREFIX) {
        Ok(format!(
            "{PREFIX}{}",
            serde_json::to_string(&Content::Text {
                body: text.to_owned()
            })?
        ))
    } else {
        Ok(text.to_owned())
    }
}
pub(super) fn apply(state: &mut ClientState, group: &str, mut message: ChatMessage) -> Result<()> {
    if let Some(json) = message.text.strip_prefix(PREFIX) {
        match serde_json::from_str::<Content>(json)? {
            Content::Text { body } => message.text = body,
            Content::Original { reference, caption } => {
                if !attachments::receive(state, group, &mut message, reference, caption)? {
                    return Ok(());
                }
            }
            Content::Image {
                id,
                name,
                index,
                total,
                digest,
                data,
                caption,
            } => {
                ensure!(
                    id.len() == 32
                        && id.bytes().all(|b| b.is_ascii_hexdigit())
                        && name.len() <= 128
                        && total > 0
                        && total <= 43
                        && index < total
                        && data.len() <= CHUNK
                        && data.is_ascii()
                        && digest.len() == 64
                        && caption.len() <= 512,
                    "invalid image part"
                );
                let key = format!("{group}:{}:{id}", message.sender);
                let chat = state.chats.get(group).context("unknown conversation")?;
                if chat
                    .messages
                    .iter()
                    .any(|m| m.image.as_ref().is_some_and(|image| image.id == id))
                {
                    return Ok(());
                }
                if !state.image_parts.contains_key(&key) {
                    ensure!(index == 0, "missing first image part");
                    if state.image_parts.len() >= 4 {
                        if let Some(oldest) = state
                            .image_parts
                            .iter()
                            .min_by_key(|(_, part)| part.inserted_at)
                            .map(|(key, _)| key.clone())
                        {
                            state.image_parts.remove(&oldest);
                            MessagingClient::error(
                                state,
                                "An incomplete image was discarded to keep memory bounded.",
                            );
                        }
                    }
                    state.image_parts.insert(
                        key.clone(),
                        Assembly {
                            id: id.clone(),
                            name: name.clone(),
                            total,
                            digest: digest.clone(),
                            data: String::new(),
                            next: 0,
                            inserted_at: std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs(),
                        },
                    );
                }
                let a = state
                    .image_parts
                    .get_mut(&key)
                    .context("missing image part")?;
                ensure!(
                    a.total == total && a.digest == digest && a.name == name,
                    "image parts disagree"
                );
                if index < a.next {
                    return Ok(());
                }
                ensure!(index == a.next, "missing image part");
                a.data.push_str(&data);
                a.next += 1;
                ensure!(a.data.len() <= 175_000, "image exceeds limit");
                if a.next < total {
                    return Ok(());
                }
                let a = state
                    .image_parts
                    .remove(&key)
                    .context("missing completed image")?;
                let bytes = STANDARD.decode(&a.data)?;
                ensure!(
                    relay_protocol::images::valid_png(
                        &bytes,
                        relay_protocol::images::MAX_IMAGE_BYTES,
                        1024
                    ) && hex::encode(Sha256::digest(&bytes)) == digest,
                    "invalid image"
                );
                message.text = caption;
                message.id = id.clone();
                message.image = Some(ImageContent {
                    id,
                    name,
                    data_url: format!("data:image/png;base64,{}", a.data),
                });
            }
        }
    }
    let c = state.chats.get_mut(group).context("unknown conversation")?;
    c.messages.push(message);
    trim(c);
    trim_cache(state);
    Ok(())
}
pub(super) fn trim_cache(state: &mut ClientState) {
    let live: std::collections::HashSet<_> = state
        .chats
        .iter()
        .flat_map(|(group, c)| {
            c.messages
                .iter()
                .filter_map(move |m| m.attachment.as_ref().map(|a| format!("{group}:{}", a.id)))
        })
        .collect();
    state.attachments.retain(|key, _| live.contains(key));
    let mut images: Vec<_> = state
        .chats
        .iter()
        .flat_map(|(group, c)| {
            c.messages.iter().enumerate().filter_map(move |(index, m)| {
                m.image
                    .as_ref()
                    .map(|i| (group.clone(), index, m.timestamp, i.data_url.len()))
            })
        })
        .collect();
    images.sort_by_key(|(_, _, time, _)| std::cmp::Reverse(*time));
    let mut retained = 0usize;
    for (group, index, _, size) in images {
        retained += size;
        if retained > 16 * 1024 * 1024 {
            if let Some(m) = state
                .chats
                .get_mut(&group)
                .and_then(|c| c.messages.get_mut(index))
            {
                m.image = None;
                if m.attachment.is_none() {
                    m.text.push_str(" [Image removed from local cache]");
                }
            }
        }
    }
}
pub(super) fn original_wire(
    reference: attachments::AttachmentRef,
    caption: String,
) -> Result<String> {
    Ok(format!(
        "{PREFIX}{}",
        serde_json::to_string(&Content::Original { reference, caption })?
    ))
}
impl MessagingClient {
    pub async fn retry_image(&self, group: &str) -> Result<Snapshot> {
        if self.state.lock().await.original_uploads.contains_key(group) {
            return self.retry_original(group).await;
        }
        let p = self
            .state
            .lock()
            .await
            .image_uploads
            .get(group)
            .context("no pending image")?
            .clone();
        self.send_legacy_image(
            group,
            &p.name,
            &format!("data:image/png;base64,{}", p.data),
            &p.caption,
        )
        .await
    }

    async fn send_legacy_image(
        &self,
        group: &str,
        name: &str,
        data_url: &str,
        caption: &str,
    ) -> Result<Snapshot> {
        let _permit = self
            .image_slot
            .try_acquire()
            .context("an image upload is already in progress")?;
        ensure!(
            name.len() <= 128 && !name.chars().any(char::is_control) && caption.len() <= 512,
            "image name or caption too long"
        );
        let data = data_url
            .strip_prefix("data:image/png;base64,")
            .context("image must be a normalized PNG")?;
        ensure!(data.len() <= 175_000, "image must be at most 128 KiB");
        let bytes = STANDARD.decode(data)?;
        ensure!(
            relay_protocol::images::valid_png(
                &bytes,
                relay_protocol::images::MAX_IMAGE_BYTES,
                1024
            ),
            "image must be a PNG of at most 128 KiB and 1024 pixels"
        );
        {
            let mut state = self.state.lock().await;
            ensure!(
                state
                    .chats
                    .get(group)
                    .is_some_and(|c| c.ready && c.verified),
                "active encrypted conversation required"
            );
            if let Some(p) = state.image_uploads.get(group) {
                ensure!(
                    p.data == data && p.caption == caption,
                    "retry the pending image before choosing another"
                );
            } else {
                ensure!(
                    state.image_uploads.is_empty(),
                    "finish the pending image first"
                );
                state.image_uploads.insert(
                    group.to_owned(),
                    ImageUpload {
                        id: random_id(),
                        name: name.to_owned(),
                        data: data.to_owned(),
                        caption: caption.to_owned(),
                        next: 0,
                    },
                );
            }
            self.persist(&state)?;
        }
        loop {
            let p = self
                .state
                .lock()
                .await
                .image_uploads
                .get(group)
                .context("missing image upload")?
                .clone();
            let total = p.data.len().div_ceil(CHUNK);
            if p.next >= total {
                break;
            }
            let start = p.next * CHUNK;
            let end = (start + CHUNK).min(p.data.len());
            let wire = format!(
                "{PREFIX}{}",
                serde_json::to_string(&Content::Image {
                    id: p.id.clone(),
                    name: p.name,
                    index: p.next,
                    total,
                    digest: hex::encode(Sha256::digest(&bytes)),
                    data: p.data[start..end].to_owned(),
                    caption: if p.next + 1 == total {
                        p.caption
                    } else {
                        String::new()
                    }
                })?
            );
            self.send_record(group, &wire).await?;
            let mut state = self.state.lock().await;
            if let Some(upload) = state.image_uploads.get_mut(group) {
                upload.next += 1;
            }
            self.persist(&state)?;
        }
        let mut state = self.state.lock().await;
        state.image_uploads.remove(group);
        self.persist(&state)?;
        Ok(Self::snapshot_state(&state))
    }
}
