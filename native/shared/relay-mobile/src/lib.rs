//! Native mobile adapter over the exact desktop MLS implementation.
//! C ABI buffers are owned by Rust until relay_mobile_free; calls may run in
//! parallel on Swift background tasks. No network work runs on the UI thread.
use anyhow::{ensure, Context, Result};
use relay_sdk::MessagingClient;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    ffi::{c_char, CString},
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use zeroize::Zeroizing;
mod store;
use store::{AccountStore, Vault};

struct Session {
    client: Arc<MessagingClient>,
    token: Zeroizing<String>,
    operations: tokio::sync::RwLock<()>,
    closed: std::sync::atomic::AtomicBool,
}
pub struct Mobile {
    runtime: tokio::runtime::Runtime,
    http: reqwest::Client,
    vault: Arc<Vault>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    lifecycle: tokio::sync::Mutex<()>,
    slots: tokio::sync::Semaphore,
    http_consent: Mutex<std::collections::HashSet<String>>,
}
fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .with_context(|| format!("missing {key}"))
}
fn origin(value: &Value) -> Result<String> {
    let url = reqwest::Url::parse(field(value, "origin")?)?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "Use an HTTP or HTTPS instance origin without credentials, paths, or queries"
    );
    Ok(url.origin().ascii_serialization())
}
fn account_scope(origin: &str, instance: &str, username: &str) -> Result<String> {
    ensure!(
        (3..=32).contains(&username.len())
            && username
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "invalid account identity"
    );
    ensure!(
        instance.len() == 64 && instance.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid instance identity"
    );
    Ok(serde_json::to_string(&(
        origin,
        instance,
        username.to_ascii_lowercase(),
    ))?)
}
impl Mobile {
    pub fn new(root: &Path, key: &[u8]) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .enable_all()
            .build()?;
        let _guard = runtime.enter();
        let http = reqwest::Client::builder()
            .use_rustls_tls()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(25))
            .build()?;
        drop(_guard);
        Ok(Self {
            runtime,
            http,
            vault: Vault::open(root, key)?,
            sessions: Mutex::new(HashMap::new()),
            lifecycle: tokio::sync::Mutex::new(()),
            slots: tokio::sync::Semaphore::new(8),
            http_consent: Mutex::new(std::collections::HashSet::new()),
        })
    }
    pub fn call(&self, request: Value) -> Result<Value> {
        self.runtime.block_on(self.execute(request))
    }
    fn require_transport_consent(&self, origin: &str) -> Result<()> {
        ensure!(!origin.starts_with("http://") || self.http_consent.lock().map_err(|_|anyhow::anyhow!("consent unavailable"))?.contains(origin), "HTTP confirmation required: passwords, session tokens and routing metadata are exposed on this connection");
        Ok(())
    }
    async fn http(
        &self,
        origin: &str,
        path: &str,
        body: Option<&Value>,
        token: Option<&str>,
    ) -> Result<Value> {
        self.require_transport_consent(origin)?;
        let mut request = if body.is_some() {
            self.http.post(format!("{origin}{path}"))
        } else {
            self.http.get(format!("{origin}{path}"))
        };
        if let Some(body) = body {
            request = request.json(body);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let mut response = request
            .send()
            .await
            .map_err(|error| anyhow::anyhow!("{} {}. Check that the server is running, the address/port are correct, Local Network access is enabled for Relay, and the PC firewall permits the connection. Saved messages remain available offline.", if origin.starts_with("http://") {"Could not reach HTTP instance"} else {"Could not establish HTTPS connection to"}, if error.is_timeout() {format!("{origin} (timed out)")} else if error.is_connect() {format!("{origin} (connection failed)")} else {origin.to_owned()}))?;
        let status = response.status();
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 65536,
                "instance response exceeded 64 KiB"
            );
            bytes.extend_from_slice(&chunk);
        }
        let value: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        ensure!(
            status.is_success(),
            "{}",
            value["error"]
                .as_str()
                .unwrap_or("instance rejected request")
        );
        Ok(value)
    }
    async fn disconnect(&self, origin: &str) -> Result<()> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("session unavailable"))?
            .remove(origin);
        if let Some(session) = session {
            session
                .closed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            session.client.close();
            // Drain any old send/sync before re-opening its persisted MLS ratchet.
            let _drained = session.operations.write().await;
        }
        Ok(())
    }
    async fn execute(&self, request: Value) -> Result<Value> {
        let action = field(&request, "action")?;
        // Closing must be possible even when all normal network slots are busy.
        if action == "pause" {
            let _lifecycle = self.lifecycle.lock().await;
            let origins = self
                .sessions
                .lock()
                .map_err(|_| anyhow::anyhow!("session unavailable"))?
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            for origin in origins {
                self.disconnect(&origin).await?;
            }
            self.http_consent
                .lock()
                .map_err(|_| anyhow::anyhow!("consent unavailable"))?
                .clear();
            return Ok(Value::Null);
        }
        let _permit = self
            .slots
            .try_acquire()
            .context("Relay is busy; try again shortly")?;
        match action {
            "catalog_load" => {
                return Ok(self
                    .vault
                    .load("catalog-v1")?
                    .map(|b| serde_json::from_slice(&b))
                    .transpose()?
                    .unwrap_or(json!([])))
            }
            "catalog_save" => {
                ensure!(
                    request["accounts"]
                        .as_array()
                        .is_some_and(|a| a.len() <= 16),
                    "maximum 16 saved accounts"
                );
                let bytes = serde_json::to_vec(&request["accounts"])?;
                ensure!(bytes.len() <= 128 * 1024, "account catalog too large");
                self.vault.save("catalog-v1", &bytes)?;
                return Ok(Value::Null);
            }
            _ => {}
        }
        let origin = origin(&request)?;
        if action == "confirm_http" {
            ensure!(
                origin.starts_with("http://") && request["confirmed"] == true,
                "explicit HTTP confirmation required"
            );
            let mut approved = self
                .http_consent
                .lock()
                .map_err(|_| anyhow::anyhow!("consent unavailable"))?;
            ensure!(
                approved.len() < 16 || approved.contains(&origin),
                "HTTP consent limit reached"
            );
            approved.insert(origin);
            return Ok(Value::Null);
        }
        if action != "cached" {
            self.require_transport_consent(&origin)?;
        }

        if action == "instance" {
            let mut info = self.http(&origin, "/v1/instance", None, None).await?;
            ensure!(info.is_object(), "invalid instance response");
            // Return the transport's canonical origin, never a server-supplied
            // redirect/alias. Swift uses this exact value for saved account IDs.
            info["origin"] = json!(origin);
            return Ok(info);
        }
        let pin_scope = format!("pin:{origin}");
        if matches!(action, "login" | "register" | "cached") {
            let instance = field(&request, "instance_id")?;
            if let Some(pin) = self.vault.load(&pin_scope)? {
                ensure!(
                    *pin == instance.as_bytes(),
                    "INSTANCE IDENTITY CHANGED: saved history is locked"
                );
            }
            if action == "cached" {
                let username = field(&request, "username")?;
                let scope = account_scope(&origin, instance, username)?;
                let bytes = self
                    .vault
                    .load(&scope)?
                    .context("No saved messages for this account")?;
                return Ok(serde_json::to_value(MessagingClient::cached_snapshot(
                    &bytes, instance, username,
                )?)?);
            }
            let _lifecycle = self.lifecycle.lock().await;
            let info = self.http(&origin, "/v1/instance", None, None).await?;
            ensure!(
                info["instance_id"] == instance
                    && info["protocol_version"] == 1
                    && info["messaging_available"] == true,
                "Instance identity changed or incompatible protocol"
            );
            self.vault.save(&pin_scope, instance.as_bytes())?;
            let credentials = json!({"username":field(&request,"username")?,"password":field(&request,"password")?});
            if action == "register" {
                self.http(&origin, "/v1/auth/register", Some(&credentials), None)
                    .await?;
            }
            self.disconnect(&origin).await?;
            ensure!(
                self.sessions
                    .lock()
                    .map_err(|_| anyhow::anyhow!("session unavailable"))?
                    .len()
                    < 4,
                "maximum four connected instances"
            );
            let auth = self
                .http(&origin, "/v1/auth/login", Some(&credentials), None)
                .await?;
            let token = Zeroizing::new(field(&auth, "token")?.to_owned());
            let me = self.http(&origin, "/v1/me", None, Some(&token)).await?;
            let username = field(&me, "username")?;
            let scope = account_scope(&origin, instance, username)?;
            let store: Arc<dyn relay_sdk::StateStore> = Arc::new(AccountStore {
                vault: self.vault.clone(),
                scope,
            });
            let client = Arc::new(if origin.starts_with("http://") {
                MessagingClient::connect_saved_with_http_consent(
                    &origin, &token, username, instance, store, &origin,
                )
                .await?
            } else {
                MessagingClient::connect_saved(&origin, &token, username, instance, store).await?
            });
            let snapshot = client.snapshot().await;
            self.sessions
                .lock()
                .map_err(|_| anyhow::anyhow!("session unavailable"))?
                .insert(
                    origin,
                    Arc::new(Session {
                        client,
                        token,
                        operations: tokio::sync::RwLock::new(()),
                        closed: std::sync::atomic::AtomicBool::new(false),
                    }),
                );
            return Ok(serde_json::to_value(snapshot)?);
        }
        if action == "disconnect" {
            let _lifecycle = self.lifecycle.lock().await;
            self.disconnect(&origin).await?;
            return Ok(Value::Null);
        }
        let session = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("session unavailable"))?
            .get(&origin)
            .cloned()
            .context("Sign in to send or sync. Saved messages are available offline")?;
        let _operation = session.operations.read().await;
        ensure!(
            !session.closed.load(std::sync::atomic::Ordering::SeqCst),
            "session closed"
        );
        let client = &session.client;
        Ok(match action {
            "sync" => serde_json::to_value(
                client
                    .sync(request["wait"].as_bool().unwrap_or(true))
                    .await?,
            )?,
            "snapshot" => serde_json::to_value(client.snapshot().await)?,
            "dm" => json!({"group_id":client.dm(field(&request,"username")?).await?}),
            "send" => serde_json::to_value(
                client
                    .send(field(&request, "group_id")?, field(&request, "text")?)
                    .await?,
            )?,
            "image" => serde_json::to_value(
                client
                    .send_image(
                        field(&request, "group_id")?,
                        field(&request, "name")?,
                        field(&request, "data_url")?,
                        request["caption"].as_str().unwrap_or(""),
                    )
                    .await?,
            )?,
            "image_fetch" => serde_json::to_value(
                client
                    .fetch_image(field(&request, "group_id")?, field(&request, "image_id")?)
                    .await?,
            )?,
            "image_retry" => {
                serde_json::to_value(client.retry_image(field(&request, "group_id")?).await?)?
            }
            "image_cancel" => {
                serde_json::to_value(client.cancel_original(field(&request, "group_id")?).await?)?
            }
            "directory" => {
                serde_json::to_value(client.directory(field(&request, "username")?).await?)?
            }
            "verify" => serde_json::to_value(
                client
                    .verify(
                        serde_json::from_value(request["peer"].clone())?,
                        field(&request, "fingerprint")?,
                    )
                    .await?,
            )?,
            "profile" => {
                self.http(
                    &origin,
                    "/v1/profile",
                    Some(&request["profile"]),
                    Some(&session.token),
                )
                .await?;
                serde_json::to_value(client.refresh_profiles().await?)?
            }
            _ => anyhow::bail!("unsupported mobile operation"),
        })
    }
}

static MOBILE: OnceLock<Mobile> = OnceLock::new();
static INITIALIZE: Mutex<()> = Mutex::new(());
const MAX_REQUEST: usize = 12 * 1024 * 1024;
fn ffi_result(result: Result<Value>) -> *mut c_char {
    let value = match result {
        Ok(value) => json!({"ok":true,"value":value}),
        Err(error) => json!({"ok":false,"error":error.to_string()}),
    };
    // JSON escaping guarantees there are no interior NUL bytes.
    CString::new(value.to_string())
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// `bytes` must point to `length` readable bytes for the duration of this call.
/// Call only from a background thread; free the result exactly once using the
/// matching function. Bounds here cannot validate an arbitrary foreign pointer.
#[no_mangle]
pub unsafe extern "C" fn relay_mobile_call(bytes: *const u8, length: usize) -> *mut c_char {
    let result = std::panic::catch_unwind(|| -> Result<Value> {
        ensure!(
            !bytes.is_null() && length > 0 && length <= MAX_REQUEST,
            "invalid bridge request size"
        );
        // SAFETY: guaranteed by the C caller's documented buffer contract.
        let input = Zeroizing::new(unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec());
        let request: Value = serde_json::from_slice(&input)?;
        if request["action"] == "initialize" {
            let _guard = INITIALIZE
                .lock()
                .map_err(|_| anyhow::anyhow!("initialization unavailable"))?;
            ensure!(MOBILE.get().is_none(), "mobile bridge already initialized");
            let key = Zeroizing::new(hex::decode(field(&request, "key")?)?);
            let mobile = Mobile::new(Path::new(field(&request, "root")?), &key)?;
            MOBILE
                .set(mobile)
                .map_err(|_| anyhow::anyhow!("mobile bridge already initialized"))?;
            return Ok(json!({"abi":1}));
        }
        MOBILE
            .get()
            .context("mobile bridge not initialized")?
            .call(request)
    })
    .unwrap_or_else(|_| {
        Err(anyhow::anyhow!(
            "Native operation failed; restart Relay before continuing"
        ))
    });
    ffi_result(result)
}
/// # Safety
/// `value` must be a non-null, still-owned response returned by relay_mobile_call,
/// or null. It must never be read or freed again after this function returns.
#[no_mangle]
pub unsafe extern "C" fn relay_mobile_free(value: *mut c_char) {
    if !value.is_null() {
        // SAFETY: the caller transfers the original Rust CString allocation.
        let value = unsafe { CString::from_raw(value) };
        drop(Zeroizing::new(value.into_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_approval_is_exact_explicit_and_session_only() {
        let root = std::env::temp_dir().join(format!("relay-consent-{}", rand::random::<u64>()));
        let mobile = Mobile::new(&root, &[9; 32]).unwrap();
        let address = "http://192.168.0.6:8080";
        assert!(mobile.require_transport_consent(address).is_err());
        assert!(mobile
            .call(json!({"action":"confirm_http","origin":address,"confirmed":false}))
            .is_err());
        mobile
            .call(json!({"action":"confirm_http","origin":address,"confirmed":true}))
            .unwrap();
        mobile.require_transport_consent(address).unwrap();
        assert!(mobile
            .require_transport_consent("http://192.168.0.7:8080")
            .is_err());
        assert!(mobile
            .require_transport_consent("http://192.168.0.6:8081")
            .is_err());
        mobile.call(json!({"action":"pause"})).unwrap();
        assert!(mobile.require_transport_consent(address).is_err());
        drop(mobile);
        let reopened = Mobile::new(&root, &[9; 32]).unwrap();
        assert!(reopened.require_transport_consent(address).is_err());
        reopened
            .require_transport_consent("https://example.com")
            .unwrap();
        drop(reopened);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn origin_validation_and_ffi_bounds() {
        for value in [
            "https://user:pass@host",
            "https://host/path",
            "https://host?query=1",
        ] {
            assert!(origin(&json!({"origin":value})).is_err());
        }
        assert_eq!(
            origin(&json!({"origin":"https://relay.example.com/"})).unwrap(),
            "https://relay.example.com"
        );
        // SAFETY: null input is explicitly rejected without dereferencing it.
        unsafe {
            let result = relay_mobile_call(std::ptr::null(), usize::MAX);
            assert!(!result.is_null());
            relay_mobile_free(result);
        }
    }
}
