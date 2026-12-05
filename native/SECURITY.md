# Relay security and threat model

**Experimental software. Relay's cryptographic integration has not been independently audited.**

## Encryption and verification

Native direct messages use OpenMLS with remembered contact keys. The server stores MLS ciphertext and Welcome frames, never conversation keys or message plaintext. Clients validate signed key packages, canonical account/instance credentials, exactly two trusted members and encrypted application frames. Plaintext, unexpected senders, tampering and replayed MLS generations are rejected. Invalid receives restore the prior ratchet state. There is no plaintext fallback.

The default is trust-on-first-use: the first contact key is pinned locally and reused automatically. The native client checks the directory before sending; a different key blocks sending and untrusted incoming messages remain hidden. This does not independently authenticate a new person's identity: a malicious instance able to substitute keys on the very first contact can impersonate that contact. For stronger assurance, compare the full 64-hex-digit fingerprint once through a trusted independent channel in Security details. The UI distinguishes “key remembered” from “identity verified”; it never treats first-use trust as manual verification. Each user's decision is local. E2EE does not provide anonymity.

## Encrypted local persistence

Device identity, contact trust, MLS state, pending sends, cursor and up to 100 recent messages per conversation are encrypted in SQLite. AES-256-GCM uses a fresh OS-random 96-bit nonce for each snapshot and account/instance/path-bound associated data. The 256-bit master key is stored in Windows Credential Manager, macOS Keychain or Linux Secret Service. No master key, private identity or plaintext message is placed in an ordinary file. Local state is committed before outgoing ciphertext is sent. Empty long-poll responses do not rewrite the database.

An exclusive account file lock prevents two native processes from using the same saved ratchet concurrently. Logout cancels active requests and revokes server authorization; the encrypted local record remains for the next sign-in. Instance-identity changes, missing/inaccessible vault keys and failed ciphertext authentication lock the saved state instead of replacing it. There is no plaintext or ephemeral fallback when the native vault cannot be opened. OS swap, memory inspection, crash dumps, endpoint compromise and disk rollback remain outside this protection. Supported backups, importing older snapshots, secure deletion and lost-key recovery are not implemented; restoring an old database snapshot manually is unsafe.

Each messaging device is bound to one bearer session. A saved identity reattaches to a fresh authenticated session for the same account; logout revokes authorization, and expired devices are excluded from directory/delivery. Cross-device revocation UX and recovery remain pending. Unexpired disconnected devices can remain listed; directory records are not presence. Multi-device synchronization, larger groups and a post-compromise key-update lifecycle are not implemented.

## Transport and authentication

Plaintext transport refuses non-loopback binds. Network listeners require an administrator-supplied certificate chain/private key and Rustls. Admission includes idle sockets and handshakes; TLS handshakes have a five-second deadline, HTTP headers ten seconds, and graceful shutdown drains with a deadline. HTTPS clients validate bundled public certificate roots and reject redirects; iOS user-installed private CAs are not automatically trusted. Loopback HTTP remains a development exception. Do not expose that plaintext listener through a proxy/tunnel/port forward. HTTPS hosting is experimental: invite registration, administration, public-deployment quotas and independent security review remain incomplete.

Passwords use Argon2id v19 (19 MiB, two iterations, one lane), require 12–256 bytes and are hashed with bounded blocking work. Nonexistent accounts verify a dummy hash. Registration reveals whether a username exists. Sessions contain 256 OS-random bits; the database stores SHA-256 token digests with 24-hour expiry, revocation and an eight-session account cap. Native tokens remain in Rust memory. Bearer tokens remain replayable until expiry/revocation. No phone or email is required.

## Administrator visibility

Administrators can read usernames/account IDs, password hashes, session digests/expiry, instance identity, public device keys/fingerprints and key packages, device/session associations, conversation membership/routing IDs, random message IDs, timestamps, ciphertext sizes and encrypted payloads. The process sees passwords and bearer tokens during authentication. Live connections expose IP addresses, timing and traffic volume. No access logger exists; OS/proxy/firewall tooling is outside Relay's control.

Administrators can deny service, delay/drop/reorder messages, substitute first-use directory entries, delete ciphertext and replace binaries or databases. Remembered keys detect subsequent substitutions; independent fingerprint comparison is needed to authenticate the initial key. A malicious administrator can also hide directory changes or continue routing to a compromised previously trusted device. E2EE cannot protect compromised endpoints, hide all metadata, guarantee availability or make users anonymous.

## Resource and failure boundaries

Parameterized SQL, transactional migration, foreign keys, indexed mailbox cursors, bounded blocking work, auth throttling and payload limits are implemented. Messaging limits: eight devices per account, 32 conversations per device, 1024 instance conversations, 10,000 stored envelopes and 60 sends/invitations per device per minute. Successful writes opportunistically prune envelopes older than seven days; this is not a scheduled retention guarantee. Long-poll waiters use a configurable connection semaphore and event notifications, with bounded replies below 64 KiB.

Clients are bounded, server routing checks membership, consumed key packages cannot be reused, and delivery retries are idempotent. Opaque server payloads are not cryptographic proof; recipients validate them. Application controls do not enforce OS process RAM or disk budgets. The fixed global 20/minute authentication budget avoids an IP metadata map but permits denial of service. Comprehensive HTTP slow-client defenses, account/disk quotas and admin controls remain pending.

No telemetry, analytics, ads, crash uploader, automatic updater/discovery or mandatory notification service exists. Clipboard reads and message searches are not transmitted. The inherited Signal applications are separate code and not covered by these native-client network claims.

## Release and reporting

No Relay private vulnerability-reporting channel is configured. Do not send Relay integration reports to Signal's inherited security address. Production requires a disclosure channel, independent review of crypto/persistence, supported recovery, TLS hosting, fuzz/load tests, dependency review and cross-platform validation. Windows vault behavior is tested locally; macOS/Linux vault integration is implemented but not runtime-verified here. See [cryptography](docs/CRYPTOGRAPHY.md) and [messaging instructions](docs/MESSAGING.md).

## Profiles and image content

Editable usernames (`handle`) are aliases of an immutable account identity; renames do not modify MLS credentials or saved-vault scope. Old aliases remain reserved, and clients pin handle-to-identity resolution to prevent silent reassignment on later lookups. Current handles are used for login. A maximum of 32 reserved handles limits per-account registry growth. Authentication is required for both editing and reading profiles. Display names and avatars do not prove a person's identity, and administrators can read/alter that public profile metadata. Comparison of device fingerprints remains separate.

Profile avatars are normalized into bounded PNGs and intentionally public inside the instance. New chat image transfers preserve the original file and its metadata; the composer discloses this. Chat files use AES-256-GCM with random per-file keys/nonces and context-bound associated data; decryption material and captions travel only inside MLS. URLs and SVG are rejected for avatars and chat image inputs. Receivers bound header dimensions/bytes and authenticate the complete file before preview; legacy fragments retain their existing assembly checks. Rendering uses local `img` data URLs, never injected HTML or remote resources. An incomplete image is not displayed. Pending image records and cached originals are inside encrypted snapshots. Four legacy partial assemblies and a 16 MiB completed-image budget bound retained image data; the legacy send rate limit applies per fragment; original uploads have a separate quota/rate budget. Memory during local image decoding is above idle usage and has not been benchmarked. Image-format validation, cache eviction, retry and profile metadata handling remain part of the experimental, unaudited integration.

## Offline local access

The standalone UI is embedded in the executable, with no Vite/CDN/server requirement at runtime. Startup reads an encrypted connection catalog and local message snapshots, without instance discovery requests or message synchronization. The catalog stores origins, instance identities/names and last account identities under a separate OS-vault-protected key. It does not persist passwords, bearer tokens or renderer private keys. Offline history access trusts the unlocked OS user/vault rather than a fresh server password; a server password change/revocation does not erase a device's local history. This does not authorize any server operation.

Read-only cache access neither generates replacement messaging keys nor advances/saves MLS ratchets. Missing keys, tampered records and mismatched account/instance scopes are rejected. A connection failure preserves the cached view and disables remote mutations. Explicit reconnection rechecks the pinned server identity. A local close drops memory tokens and hides the automatic offline account view; it cannot revoke a server session while unreachable. The existing sign-out endpoint remains the server revocation mechanism when connected.

Original image downloads require an active authenticated conversation member. Objects use validated random hex IDs, not user filenames or paths. The server never sees original names, image types, plaintext hashes, EXIF or decryption keys; it does see routing membership, ciphertext sizes/hashes and transfer times. Native recipients authenticate/decrypt and validate file metadata before rendering local PNG/JPEG/WebP data. SVG and remote URLs are rejected. Header probing bounds dimensions without decoding the whole raster; it is not a full image-format audit. Browser image codecs process the decrypted image. Original-file exports are explicit plaintext downloads; suggested names are sanitized and receive a matching image extension.

Original pending uploads persist ciphertext and protected metadata before transmission. A quota/size failure never triggers lossy conversion or plaintext fallback. Unsent uploads can be discarded; uncertain message delivery must be retried to preserve idempotency. Existing server/account keys and offline history remain unchanged. File storage is quota bounded and text delivery uses separate admission controls; comprehensive malicious slow-client HTTP defenses and independent attachment-protocol review remain pending.


## iPhone/iPad security boundary

The SwiftUI target links the existing experimental Rust MLS core through a C
ABI. It is not Signal-interoperable. Native calls are dispatched off the UI
thread, allowlisted, size/admission bounded and panic-contained at the C boundary.
C pointers still rely on the trusted caller's ownership/buffer contract; malformed
foreign pointers cannot be made safe by a length check. No web content may invoke
this bridge. Trust labels use `trust`, not the older boolean that also includes
first-use pins. A changed contact key blocks sending; manual fingerprint comparison
is optional and must occur through a trusted independent channel.

The vault's random master key uses the app's own Keychain namespace and
WhenUnlockedThisDeviceOnly protection. Missing keys never trigger replacement
when a vault already exists. Scope-bound AEAD records hold messages, private
ratchets, contact pins and the instance catalog; passwords/tokens are excluded.
An exclusive vault file lock prevents concurrent writers. Backgrounding stops
polls, drains pending operations and drops local bearer sessions; foregrounding
requires explicit sign-in. This does not revoke the server session before expiry.
No APNs/central notification infrastructure or background sync exists.

The vault directory has complete file protection and is excluded from OS backups
because restoring an old MLS snapshot is unsafe. OS backup is not Relay encrypted
backup. Reinstalling, changing signing identity/bundle ID or losing Keychain access
may permanently lose history. Safe backups, secure deletion, rollback-resistant
storage, device recovery and shared multi-device history remain unimplemented.
Message image imports preserve EXIF and other metadata, reject unsupported types
rather than convert them, and export plaintext only at the user's request.

Mobile Apple API integration and signing have not been runtime-verified here.
The Swift privacy manifest is a build declaration, not an independent network
isolation or App Store compliance audit. This is an experimental sideloading
build path, not a production/security-reviewed release.

## Explicit insecure HTTP option

iOS 0.1.1 permits HTTP only after a warning identifying the exact origin and explicit user confirmation. The bridge keeps a bounded, memory-only origin approval set, cleared on background/manual offline and restart. Credentials and routing metadata are exposed; TLS authentication and first-use key assurance are absent. MLS encryption remains active and is never replaced by plaintext messages. Existing default desktop/SDK APIs remain HTTPS/loopback-only. The server allows non-loopback HTTP only with explicit allow_insecure_http=true; use a trusted LAN and never internet port forwarding. HTTPS remains recommended.
