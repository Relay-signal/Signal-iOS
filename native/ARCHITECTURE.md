# Relay architecture

Status: experimental verified, encrypted native direct messaging; not production-ready.

## Repository ownership

The user's latest instruction splits ownership across three existing forks:

| Repository | Responsibility | New implementation |
| --- | --- | --- |
| Relay-signal/Relay-Server | Instance hosting, account authentication, routing, storage, configuration | `native/` Rust workspace |
| Relay-signal/Relay-Desktop | Native client, UI, local client state | `native/` Tauri/Svelte application |
| Relay-signal/librelay | Shared messaging cryptography and client core | Additive `relay-integration/` Rust workspace; inherited Signal code retained |
| Relay-signal/Signal-iOS | Native iPhone/iPad client | Additive `native/` SwiftUI app and macOS build workflow |

`D:\Relay` is a local integration workspace. `repositories/` holds sparse checkouts of the actual forks, each on `development`. Inherited source and history are preserved. No push may target `main`. No remote changes are implied by local builds.

## Fork inspection and tradeoffs

The forked [Desktop package](https://github.com/Relay-signal/Relay-Desktop/blob/main/package.json) starts Electron and retains Signal-specific scripts. The forked [Server README](https://github.com/Relay-signal/Relay-Server/blob/main/README.md) requires FoundationDB; its [service POM](https://github.com/Relay-signal/Relay-Server/blob/main/service/pom.xml) is Java/Dropwizard and includes external service integrations. These are useful reference code, but directly shipping them conflicts with the user's no-Electron, Rust-server, no-mandatory-external-services requirements. New native source is therefore additive under `native/`, with no claim that the inherited Signal apps have been converted.

The [librelay README](https://github.com/Relay-signal/librelay/blob/main/README.md) describes Rust implementations exposed through Java, Swift and TypeScript bridges, and says use outside Signal is unsupported. Forking does not automatically remove service assumptions, establish an independent identity system, or verify a new integration. Existing cryptography is not modified.

## Implemented server

Single Rust binary with Tokio/Axum. SQLite runs with WAL, foreign keys, a 2 MiB page cache, busy timeout and transactional schema migration. Prepared statements serve credential and session reads. A persistent random instance identifier distinguishes databases; it is not an authenticated server signing key.

Passwords use Argon2id through the established `argon2` crate. Session tokens contain 256 random bits from the OS CSPRNG; only SHA-256 token digests are stored. Sessions expire in 24 hours, can be revoked and are capped at eight per account. No email or phone registration fields exist.

Blocking work runs outside async network tasks. At most two password operations and sixteen database operations are admitted; excess work returns 503. A fixed global 20/minute authentication budget avoids retaining an IP-address map. Protobuf v1 WebSocket handshakes announce availability and close. Message delivery currently uses event-driven HTTP long polling, sharing the configured connection budget, rather than a second implementation of WebSocket reconnection and replay.

Schema v2 stores session-bound public device bundles, one-time key packages, two-device conversation membership and bounded opaque encrypted envelopes. Creation consumes the recipient package atomically. Send/receive operations check device/session ownership, expiry and membership. Indexed cursors provide incremental batches of at most 32 events under 64 KiB. One event notification wakes waiters; no constant polling task is used. Quotas and message-ID uniqueness bound storage and make retries idempotent. Server production dependencies contain no MLS client or private conversation keys; shared client copies are integration-test support only.

Without TLS, the TCP listener is loopback-only. Optional `[server.tls]` loads an administrator-supplied certificate chain/private key into Rustls and permits network binds. The HTTPS listener admits at most the configured socket count, times out TLS handshakes and HTTP headers, and drains on shutdown. Native HTTPS validates public certificate roots and refuses redirects. This enables experimental desktop/mobile testing on independently hosted HTTPS instances; invite registration, administration, comprehensive quotas and public-deployment hardening remain incomplete. Do not forward the loopback plaintext listener to untrusted networks.

## Implemented desktop

Tauri 2 with a Rust HTTP transport and Svelte 5/TypeScript/Vite UI. Tokens remain in Rust memory, never renderer persistence; browser development fallback keeps tokens only in a JavaScript Map. Sessions are per origin, with at most 32 native instance sessions. Rust networking restricts renderer requests to a small endpoint/method allowlist, bounds concurrent requests and caps received responses at 64 KiB. CSP disallows remote renderer content. No updater, telemetry, CDN, font download or media integration is installed.

Multiple instances can be probed, selected and signed into independently. Instance identifiers are compared during same-session reconnects. Connections and the last viewed account are remembered in an encrypted local catalog; bearer sessions remain memory-only. Appearance persists locally. An offline startup restores cached history without a server. HTTPS server transport is now available; the database identifier itself is still not a server signing key.

The desktop uses the supplied classic Discord layout: 72 px instance rail, 240 px channel and member sidebars, 48 px conversation header, charcoal surfaces, compact messages and a bottom composer. Relay keeps its branding and displays real contacts/messages. Ctrl+K opens username-based DMs; the member panel and channel list open remembered conversations. The first contact key is pinned automatically; a replacement blocks sending. Optional fingerprint comparison is separate from the default flow, and assurance labels distinguish remembered keys from independently verified identities.

The native LocalStore encrypts complete bounded client snapshots with AES-256-GCM and account/instance-bound associated data. A 256-bit OS-random master key lives in the platform credential vault, not in the database. SQLite WAL transactions durably store ciphertext before an outgoing frame is transmitted. An exclusive per-account file lock prevents two native processes from advancing the same saved ratchet concurrently. Closing/signing out cancels outstanding sync; saved device identity, trust, group state and recent history can be read offline; sign-in restores authenticated messaging. The browser preview has no crypto fallback. Normal native builds embed frontend assets using the default `custom-protocol` feature; `devUrl` is only relevant to an explicit development feature configuration.

## Encryption boundary

The shared librelay integration uses pinned OpenMLS 0.9.2 with RustCrypto and BasicCredential providers 0.6.0, following the original MLS requirement. The inherited Signal protocol implementation is untouched. Relay does not claim Signal interoperability or invent a hybrid protocol.

Implemented flow: persistent signing identity → first-use key pinning (or optional fingerprint verification) → validated key-package binding → authenticated two-member Welcome → ratcheted encrypted application message. Failed receives restore prior memory state; durable encrypted snapshots protect restart recovery, and uncertain sends retain their exact ciphertext for retry. The default native client checks the registered contact key before sending. See `docs/CRYPTOGRAPHY.md`, `docs/MESSAGING.md` and `SECURITY.md`.

## Intentionally deferred

Larger groups, PostgreSQL/S3, arbitrary document attachments, voice/SFU, bots, federation, metrics, supported backup/recovery and service installers remain deferred. The text core has no media dependencies or tasks. Desktop/mobile `shared/` and server `test-support/` copies are synchronized snapshots of librelay integration crates until reviewed library commits can be published.

## Editable profiles and bounded image records

Migration 3 adds an editable `handle`, display name, avatar and reserved-handle registry. The legacy `users.username` remains the immutable MLS/routing identity, including existing credentials and local-vault scope. `/v1/me` and `/v1/profiles/{identity}` return `username` (identity), `handle` (editable username), `display_name` and `avatar`. Login uses the current handle; directory lookup accepts reserved handles. This avoids changing a credential embedded in existing MLS groups, rotating keys or relabeling encrypted snapshots on rename. The client persists first-use handle-to-identity mappings and rejects a later reassignment. Profile metadata is server-provided and separate from key trust.

Legacy v1 images use a versioned application record within MLS, not a new cryptographic construction. Base64 fragments are at most 4096 characters; one normalized PNG is at most 128 KiB/43 records. Multipart assembly, outgoing progress and ciphertext retries persist with the rest of the encrypted client state. Headers and digest are validated before creating the bounded local data URL; only complete images render. The server continues to handle individual bounded ciphertext frames, never a whole image buffer. Original-image ciphertext filesystem storage/streaming is now implemented as described below; arbitrary document attachments remain deferred. Public profile avatars are bounded inline PNGs in the instance SQLite database, visible to administrators, with no remote image URL support.

## Offline desktop lifecycle

The encrypted desktop catalog stores up to 32 validated origins, instance names/identities, optional immutable account identities and the selected instance. It reuses the AES-GCM LocalStore with a separate catalog scope and vault key. It contains no session tokens/passwords, and it is not a renderer localStorage registry. Account/profile/message snapshots retain their separate encryption keys and account/instance/path associated data.

The read-only SDK `cached_snapshot` restores saved state without constructing a network client or mutating/publishing a device. Native `cached` access checks the account/instance scope even for already-open clients. A missing cache returns no history without creating keys or files; damaged/unlockable data fails closed. A migration path can find old pinned instance identities from the user's previous origin/username without an online probe. Only explicit authenticated `connect`/`resume` checks the server identity, republishes the saved device and starts bounded synchronization. Offline UI state is distinct from active encryption status, and connection failure does not clear the visible local snapshot.

## Original-quality images

Schema v4 indexes bounded opaque attachment files by random ID, conversation, sender device, ciphertext size/hash, creation time and completion state. The native client preserves original PNG/JPEG/WebP bytes, including metadata, and probes headers using the pinned [imagesize implementation](https://docs.rs/imagesize/0.15.0/imagesize/). Limits are 8 MiB, 64 megapixels and 16384 pixels per dimension; nothing is silently resized to fit. Profile avatars keep the separate bounded PNG crop.

A fresh OS-random AES-256-GCM key/nonce encrypts each whole bounded client file. Associated data binds its ID, conversation, type, dimensions, length and plaintext digest. Only the ciphertext is uploaded; key, nonce and original metadata travel in an authenticated MLS application reference. Attachment secrets remain in the Rust core/encrypted local snapshot and are omitted from renderer snapshots. Receivers check ciphertext size/hash, AES-GCM authentication, plaintext size/hash and header dimensions before exposing a local preview. The original file bytes are cached inside encrypted local history; renderer thumbnails use CSS sizing only.

The server streams uploads/downloads with backpressure and a separate bounded transfer semaphore (default two), validates membership and session authorization, limits total storage (default 512 MiB), object count (1024), upload size (8 MiB) and new uploads per device (10/minute). Reservations count toward quota before disk writes; full files are renamed atomically before completion is marked. Idempotent retries retain original ciphertext/keys. A completed logical image is not sent again after a completion-state write failure. Foreground cleanup removes bounded batches of abandoned (>1 hour) and old (>7 days) files; there is no idle cleanup worker. Local encoded image history is bounded at 16 MiB, and keys for trimmed messages are pruned. Missing/evicted originals can be fetched explicitly while online.


## Native iOS/iPadOS adapter

`apps/ios` is SwiftUI, iOS/iPadOS 17+, with no web runtime. A versioned C ABI
in `relay-mobile` dispatches bounded JSON commands on background Swift tasks
into a two-worker Tokio runtime. It reuses relay-sdk/relay-crypto, including
MLS, TOFU, original-byte attachment encryption and incremental sync. Unsafe
Rust is confined to the documented C input/output buffer ownership boundary.
The bridge never returns bearer tokens or attachment keys. Up to four instance
sessions and sixteen saved accounts are supported, with one active account per
origin. Account switches/background pause close clients and drain in-flight
operations before reopening the same persisted MLS ratchet.

The mobile vault is SQLite WAL with synchronous FULL and scoped AES-256-GCM
records. The application supplies a 256-bit random Keychain key; Rust never
creates a plaintext key file. iOS complete file protection, device-only
WhenUnlocked Keychain accessibility and backup exclusion protect local state.
The encrypted catalog pins origins/instance identities/immutable account names.
Offline cache reads create no replacement device and never contact the server.
Session tokens remain in memory; foreground sync starts only after sign-in and
stops on backgrounding/failure. UI profile/appearance settings and original image
import/export use native APIs. Rendering downscales previews without changing
the sent/exported original. iPad wide windows keep the rail/DM list beside chat;
narrow windows and iPhone use stack navigation.

This app is additive in the Signal-iOS fork's `native/`; the inherited Signal
app is preserved. The macOS workflow builds device/simulator XCFrameworks and
an unsigned IPA, then runs iPhone/iPad tests before uploading the IPA. Apple
signing/provisioning is performed locally by Xcode or a sideloading tool. No
Apple credential/signing secret, APNs entitlement or app group is required in
CI. Apple SDK compilation and device installation have not run on this Windows
host. See apps/ios/README.md for the exact verified/unverified checklist.
