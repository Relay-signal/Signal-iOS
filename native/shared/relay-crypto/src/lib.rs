//! Experimental Relay integration of RFC 9420 using OpenMLS. No custom ciphers,
//! key exchange, or plaintext fallback. State can be exported only to a secure
//! client-side persistence adapter.
use anyhow::{anyhow, bail, ensure, Result};
use openmls::prelude::{
    tls_codec::{Deserialize as _, Serialize as _},
    *,
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use openmls_traits::OpenMlsProvider;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

const SUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
const MAX_GROUPS: usize = 32;
pub const MAX_TEXT_BYTES: usize = 8192;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
struct Identity {
    instance: String,
    username: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct DeviceBundle {
    pub device_id: String,
    pub username: String,
    pub public_key: Vec<u8>,
    pub key_package: Vec<u8>,
}
struct Conversation {
    group: MlsGroup,
    peer: String,
    peer_id: String,
}
pub struct Device {
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    identity: Identity,
    credential: CredentialWithKey,
    bundle: DeviceBundle,
    verified: HashMap<String, String>,
    manually_verified: HashSet<String>,
    groups: HashMap<String, Conversation>,
}
pub fn fingerprint(public_key: &[u8]) -> String {
    hex::encode(Sha256::digest(public_key))
}
fn crypto_error(e: impl std::fmt::Debug) -> anyhow::Error {
    anyhow!("MLS rejected operation: {e:?}")
}
impl Device {
    pub fn new(instance: &str, username: &str) -> Result<Self> {
        ensure!(
            instance.len() <= 128 && !instance.is_empty(),
            "invalid instance identity"
        );
        let username = username.to_ascii_lowercase();
        ensure!(
            (3..=32).contains(&username.len())
                && username
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "invalid account name"
        );
        let provider = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(SUITE.signature_algorithm()).map_err(crypto_error)?;
        signer.store(provider.storage()).map_err(crypto_error)?;
        let identity = Identity {
            instance: instance.to_owned(),
            username: username.clone(),
        };
        let credential = CredentialWithKey {
            credential: BasicCredential::new(serde_json::to_vec(&identity)?).into(),
            signature_key: signer.public().into(),
        };
        let bundle = DeviceBundle {
            device_id: fingerprint(signer.public()),
            username,
            public_key: signer.public().to_vec(),
            key_package: Vec::new(),
        };
        let mut device = Self {
            provider,
            signer,
            identity,
            credential,
            bundle,
            verified: HashMap::new(),
            manually_verified: HashSet::new(),
            groups: HashMap::new(),
        };
        device.replenish()?;
        Ok(device)
    }
    pub fn bundle(&self) -> DeviceBundle {
        self.bundle.clone()
    }
    pub fn discard(&mut self, group_id: &str) -> Result<()> {
        if let Some(mut group) = self.groups.remove(group_id) {
            group
                .group
                .delete(self.provider.storage())
                .map_err(crypto_error)?;
        }
        Ok(())
    }
    pub fn replenish(&mut self) -> Result<DeviceBundle> {
        let package = KeyPackage::builder()
            .build(SUITE, &self.provider, &self.signer, self.credential.clone())
            .map_err(crypto_error)?;
        self.bundle.key_package = package
            .key_package()
            .tls_serialize_detached()
            .map_err(crypto_error)?;
        Ok(self.bundle())
    }
    pub fn is_verified(&self, device_id: &str) -> bool {
        self.verified.contains_key(device_id)
    }
    pub fn verified_username(&self, device_id: &str) -> Option<&str> {
        self.verified.get(device_id).map(String::as_str)
    }
    pub fn verify(&mut self, peer: &DeviceBundle, compared_fingerprint: &str) -> Result<()> {
        ensure!(
            self.verified.len() < 128 || self.verified.contains_key(&peer.device_id),
            "verified device limit reached"
        );
        let compared: String = compared_fingerprint
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        ensure!(
            peer.public_key.len() == 32 && peer.device_id == fingerprint(&peer.public_key),
            "invalid device identity"
        );
        ensure!(
            compared.len() == 64 && compared == peer.device_id,
            "fingerprint does not match: do not send messages"
        );
        ensure!(
            peer.username != self.identity.username,
            "self conversations are not supported"
        );
        self.verified
            .retain(|id, name| !name.eq_ignore_ascii_case(&peer.username) || id == &peer.device_id);
        self.manually_verified
            .retain(|id| self.verified.contains_key(id));
        self.verified
            .insert(peer.device_id.clone(), peer.username.to_ascii_lowercase());
        self.manually_verified.insert(peer.device_id.clone());
        Ok(())
    }
    pub fn trust_level(&self, id: &str) -> &'static str {
        if self.manually_verified.contains(id) {
            "verified"
        } else if self.verified.contains_key(id) {
            "remembered"
        } else {
            "unknown"
        }
    }
    pub fn known_device(&self, username: &str) -> Option<&str> {
        self.verified
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(username))
            .map(|(id, _)| id.as_str())
    }
    pub fn remember(&mut self, peer: &DeviceBundle) -> Result<()> {
        ensure!(
            peer.public_key.len() == 32 && fingerprint(&peer.public_key) == peer.device_id,
            "invalid device key"
        );
        ensure!(
            peer.username != self.identity.username,
            "self conversations are unsupported"
        );
        if let Some(existing) = self.known_device(&peer.username) {
            ensure!(existing==peer.device_id,"CONTACT KEY CHANGED: sending paused; compare the new fingerprint before continuing");
        }
        ensure!(
            self.verified.len() < 128 || self.verified.contains_key(&peer.device_id),
            "contact limit reached"
        );
        self.verified
            .insert(peer.device_id.clone(), peer.username.to_ascii_lowercase());
        Ok(())
    }
    pub fn export_state(&self) -> Result<Zeroizing<Vec<u8>>> {
        let values = self
            .provider
            .storage()
            .values
            .read()
            .map_err(|_| anyhow!("MLS storage unavailable"))?;
        let record = DeviceRecord {
            version: 1,
            identity: self.identity.clone(),
            signer: serde_json::to_vec(&self.signer)?,
            bundle: self.bundle.clone(),
            verified: self.verified.clone(),
            manually_verified: self.manually_verified.clone(),
            storage: values.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            groups: self
                .groups
                .iter()
                .map(|(id, c)| (id.clone(), c.peer.clone(), c.peer_id.clone()))
                .collect(),
        };
        Ok(Zeroizing::new(serde_json::to_vec(&record)?))
    }
    pub fn restore(bytes: &[u8], instance: &str, username: &str) -> Result<Self> {
        let record: DeviceRecord = serde_json::from_slice(bytes)?;
        ensure!(
            record.version == 1
                && record.identity.instance == instance
                && record.identity.username == username.to_ascii_lowercase(),
            "saved device belongs to another account or instance"
        );
        ensure!(
            record.groups.len() <= 32 && record.verified.len() <= 128,
            "saved state exceeds limits"
        );
        let signer: SignatureKeyPair = serde_json::from_slice(&record.signer)?;
        ensure!(
            record.bundle.device_id == fingerprint(signer.public()),
            "saved device key mismatch"
        );
        let provider = OpenMlsRustCrypto::default();
        *provider
            .storage()
            .values
            .write()
            .map_err(|_| anyhow!("MLS storage unavailable"))? =
            record.storage.into_iter().collect();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(serde_json::to_vec(&record.identity)?).into(),
            signature_key: signer.public().into(),
        };
        let mut groups = HashMap::new();
        for (id, peer, peer_id) in record.groups {
            let group =
                MlsGroup::load(provider.storage(), &GroupId::from_slice(&hex::decode(&id)?))
                    .map_err(crypto_error)?
                    .ok_or_else(|| anyhow!("saved MLS group missing"))?;
            groups.insert(
                id,
                Conversation {
                    group,
                    peer,
                    peer_id,
                },
            );
        }
        Ok(Self {
            provider,
            signer,
            identity: record.identity,
            credential,
            bundle: record.bundle,
            verified: record.verified,
            manually_verified: record.manually_verified,
            groups,
        })
    }
    fn validate_package(&self, peer: &DeviceBundle) -> Result<KeyPackage> {
        ensure!(
            self.verified.get(&peer.device_id) == Some(&peer.username.to_ascii_lowercase()),
            "peer device is not verified"
        );
        ensure!(peer.key_package.len() <= 16384, "key package too large");
        let package = KeyPackageIn::tls_deserialize_exact(&peer.key_package)
            .map_err(crypto_error)?
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .map_err(crypto_error)?;
        ensure!(package.ciphersuite() == SUITE, "unsupported MLS suite");
        let leaf = package.leaf_node();
        ensure!(
            fingerprint(leaf.signature_key().as_slice()) == peer.device_id,
            "key package signing key changed"
        );
        let identity: Identity = serde_json::from_slice(
            BasicCredential::try_from(leaf.credential().clone())
                .map_err(crypto_error)?
                .identity(),
        )?;
        ensure!(
            identity
                == Identity {
                    instance: self.identity.instance.clone(),
                    username: peer.username.to_ascii_lowercase()
                },
            "key package account or instance mismatch"
        );
        Ok(package)
    }
    pub fn start(&mut self, peer: &DeviceBundle) -> Result<(String, Vec<u8>)> {
        ensure!(self.groups.len() < MAX_GROUPS, "conversation limit reached");
        let package = self.validate_package(peer)?;
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .padding_size(64)
            .build();
        let mut group = MlsGroup::new(
            &self.provider,
            &self.signer,
            &config,
            self.credential.clone(),
        )
        .map_err(crypto_error)?;
        let (_, welcome, _) = group
            .add_members(&self.provider, &self.signer, &[package])
            .map_err(crypto_error)?;
        group
            .merge_pending_commit(&self.provider)
            .map_err(crypto_error)?;
        let id = hex::encode(group.group_id().as_slice());
        self.groups.insert(
            id.clone(),
            Conversation {
                group,
                peer: peer.username.to_ascii_lowercase(),
                peer_id: peer.device_id.clone(),
            },
        );
        Ok((id, welcome.tls_serialize_detached().map_err(crypto_error)?))
    }
    pub fn join(&mut self, group_id: &str, peer_id: &str, welcome: &[u8]) -> Result<()> {
        let snapshot = self
            .provider
            .storage()
            .values
            .read()
            .map_err(|_| anyhow!("MLS storage unavailable"))?
            .clone();
        let result = self.join_inner(group_id, peer_id, welcome);
        if result.is_err() {
            *self
                .provider
                .storage()
                .values
                .write()
                .map_err(|_| anyhow!("MLS storage unavailable"))? = snapshot;
        }
        result
    }
    fn join_inner(&mut self, group_id: &str, peer_id: &str, welcome: &[u8]) -> Result<()> {
        ensure!(
            self.groups.len() < MAX_GROUPS && !self.groups.contains_key(group_id),
            "duplicate conversation or limit reached"
        );
        let peer_name = self
            .verified
            .get(peer_id)
            .ok_or_else(|| anyhow!("peer device is not verified"))?
            .clone();
        ensure!(welcome.len() <= 32768, "welcome too large");
        let message = MlsMessageIn::tls_deserialize_exact(welcome).map_err(crypto_error)?;
        let welcome = match message.extract() {
            MlsMessageBodyIn::Welcome(w) => w,
            _ => bail!("expected MLS welcome"),
        };
        let staged = StagedWelcome::new_from_welcome(
            &self.provider,
            &MlsGroupJoinConfig::default(),
            welcome,
            None,
        )
        .map_err(crypto_error)?;
        let members: Vec<_> = staged.members().collect();
        ensure!(
            members.len() == 2,
            "direct conversation must have exactly two devices"
        );
        for member in &members {
            let fp = fingerprint(&member.signature_key);
            let name = if fp == self.bundle.device_id {
                &self.identity.username
            } else {
                ensure!(fp == peer_id, "unexpected member signing key");
                &peer_name
            };
            let identity: Identity = serde_json::from_slice(
                BasicCredential::try_from(member.credential.clone())
                    .map_err(crypto_error)?
                    .identity(),
            )?;
            ensure!(
                identity
                    == Identity {
                        instance: self.identity.instance.clone(),
                        username: name.clone()
                    },
                "welcome member identity mismatch"
            );
        }
        ensure!(
            members
                .iter()
                .any(|m| fingerprint(&m.signature_key) == self.bundle.device_id)
                && members
                    .iter()
                    .any(|m| fingerprint(&m.signature_key) == peer_id),
            "welcome must contain both verified devices"
        );
        let group = staged.into_group(&self.provider).map_err(crypto_error)?;
        ensure!(
            hex::encode(group.group_id().as_slice()) == group_id && group.ciphersuite() == SUITE,
            "welcome group mismatch"
        );
        self.groups.insert(
            group_id.to_owned(),
            Conversation {
                group,
                peer: peer_name,
                peer_id: peer_id.to_owned(),
            },
        );
        Ok(())
    }
    pub fn encrypt(&mut self, group_id: &str, text: &str) -> Result<Vec<u8>> {
        ensure!(
            !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES,
            "message must contain 1–8192 bytes"
        );
        let c = self
            .groups
            .get_mut(group_id)
            .ok_or_else(|| anyhow!("unknown conversation"))?;
        ensure!(
            self.verified.contains_key(&c.peer_id),
            "peer verification required"
        );
        c.group
            .create_message(&self.provider, &self.signer, text.as_bytes())
            .map_err(crypto_error)?
            .tls_serialize_detached()
            .map_err(crypto_error)
    }
    /// OpenMLS ratchets can advance before an invalid AEAD is reported. Treat
    /// incoming processing as a transaction so corruption cannot consume a
    /// valid generation. The bounded memory provider is restored on failure.
    pub fn decrypt(
        &mut self,
        group_id: &str,
        sender_device: &str,
        ciphertext: &[u8],
    ) -> Result<String> {
        let snapshot = self
            .provider
            .storage()
            .values
            .read()
            .map_err(|_| anyhow!("MLS storage unavailable"))?
            .clone();
        let result = self.decrypt_inner(group_id, sender_device, ciphertext);
        if result.is_err() {
            *self
                .provider
                .storage()
                .values
                .write()
                .map_err(|_| anyhow!("MLS storage unavailable"))? = snapshot;
            if let Some(conversation) = self.groups.get_mut(group_id) {
                conversation.group = MlsGroup::load(
                    self.provider.storage(),
                    &GroupId::from_slice(&hex::decode(group_id)?),
                )
                .map_err(crypto_error)?
                .ok_or_else(|| anyhow!("MLS state recovery failed"))?;
            }
        }
        result
    }
    fn decrypt_inner(
        &mut self,
        group_id: &str,
        sender_device: &str,
        ciphertext: &[u8],
    ) -> Result<String> {
        ensure!(ciphertext.len() <= 16384, "ciphertext too large");
        let c = self
            .groups
            .get_mut(group_id)
            .ok_or_else(|| anyhow!("unknown conversation"))?;
        ensure!(
            c.peer_id == sender_device && self.verified.contains_key(sender_device),
            "unexpected sender device"
        );
        let incoming = MlsMessageIn::tls_deserialize_exact(ciphertext).map_err(crypto_error)?;
        let protocol = match incoming.extract() {
            MlsMessageBodyIn::PrivateMessage(m) => ProtocolMessage::from(m),
            _ => bail!("only encrypted MLS application frames are accepted"),
        };
        let processed = c
            .group
            .process_message(&self.provider, protocol)
            .map_err(crypto_error)?;
        let identity: Identity = serde_json::from_slice(
            BasicCredential::try_from(processed.credential().clone())
                .map_err(crypto_error)?
                .identity(),
        )?;
        ensure!(
            identity
                == Identity {
                    instance: self.identity.instance.clone(),
                    username: c.peer.clone()
                },
            "sender credential mismatch"
        );
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(m) => {
                let bytes = m.into_bytes();
                ensure!(bytes.len() <= MAX_TEXT_BYTES, "plaintext too large");
                Ok(String::from_utf8(bytes)?)
            }
            _ => bail!("membership changes are not supported in direct conversations"),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct DeviceRecord {
    version: u32,
    identity: Identity,
    signer: Vec<u8>,
    bundle: DeviceBundle,
    verified: HashMap<String, String>,
    manually_verified: HashSet<String>,
    storage: Vec<(Vec<u8>, Vec<u8>)>,
    groups: Vec<(String, String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remembered_keys_and_ratchets_survive_restore_and_changes_are_blocked() {
        let mut alice = Device::new("instance", "alice").unwrap();
        let mut bob = Device::new("instance", "bob").unwrap();
        alice.remember(&bob.bundle()).unwrap();
        bob.remember(&alice.bundle()).unwrap();
        assert_eq!(alice.trust_level(&bob.bundle().device_id), "remembered");
        let (group, welcome) = alice.start(&bob.bundle()).unwrap();
        bob.join(&group, &alice.bundle().device_id, &welcome)
            .unwrap();
        let first = alice.encrypt(&group, "persist this ratchet").unwrap();
        assert_eq!(
            bob.decrypt(&group, &alice.bundle().device_id, &first)
                .unwrap(),
            "persist this ratchet"
        );
        let saved = alice.export_state().unwrap();
        let mut restored = Device::restore(&saved, "instance", "alice").unwrap();
        assert_eq!(restored.bundle().device_id, alice.bundle().device_id);
        let next = restored.encrypt(&group, "after restart").unwrap();
        assert_eq!(
            bob.decrypt(&group, &alice.bundle().device_id, &next)
                .unwrap(),
            "after restart"
        );
        assert!(restored
            .remember(&Device::new("instance", "bob").unwrap().bundle())
            .is_err());
        assert!(Device::restore(&saved, "other-instance", "alice").is_err());
        restored
            .verify(&bob.bundle(), &bob.bundle().device_id)
            .unwrap();
        assert_eq!(restored.trust_level(&bob.bundle().device_id), "verified");
    }
    #[test]
    fn verified_roundtrip_tampering_replay_and_isolation() {
        let mut alice = Device::new("instance", "alice").unwrap();
        let mut bob = Device::new("instance", "bob").unwrap();
        assert!(alice.start(&bob.bundle()).is_err());
        assert!(alice.verify(&bob.bundle(), "incorrect").is_err());
        alice
            .verify(&bob.bundle(), &bob.bundle().device_id)
            .unwrap();
        bob.verify(&alice.bundle(), &alice.bundle().device_id)
            .unwrap();
        let (id, welcome) = alice.start(&bob.bundle()).unwrap();
        assert!(bob.join("00", &alice.bundle().device_id, &welcome).is_err());
        bob.join(&id, &alice.bundle().device_id, &welcome).unwrap();
        let cipher = alice.encrypt(&id, "a private message").unwrap();
        assert!(!cipher.windows(17).any(|w| w == b"a private message"));
        let mut bad = cipher.clone();
        let n = bad.len();
        bad[n - 1] ^= 1;
        assert!(bob.decrypt(&id, &alice.bundle().device_id, &bad).is_err());
        assert_eq!(
            bob.decrypt(&id, &alice.bundle().device_id, &cipher)
                .unwrap(),
            "a private message"
        );
        assert!(bob
            .decrypt(&id, &alice.bundle().device_id, &cipher)
            .is_err());
        assert!(bob
            .decrypt("wrong-group", &alice.bundle().device_id, &cipher)
            .is_err());
        let reply = bob.encrypt(&id, "reply").unwrap();
        assert_eq!(
            alice.decrypt(&id, &bob.bundle().device_id, &reply).unwrap(),
            "reply"
        );
        assert!(bob.join(&id, &alice.bundle().device_id, &welcome).is_err());
    }
    #[test]
    fn rejects_cross_instance_identity_and_key_substitution() {
        let mut a = Device::new("one", "alice").unwrap();
        let b = Device::new("two", "bob").unwrap();
        a.verify(&b.bundle(), &b.bundle().device_id).unwrap();
        assert!(a.start(&b.bundle()).is_err());
        let mut substituted = b.bundle();
        substituted.public_key[0] ^= 1;
        assert!(a.verify(&substituted, &substituted.device_id).is_err());
    }
}
