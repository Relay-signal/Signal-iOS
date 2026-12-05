# Relay implementation checklist

This file distinguishes source implemented/tested from future work. See `docs/VERIFICATION.md` for the actual verification record.

## Phase 1 — foundation

- [x] Local Rust workspace with substantive core, protocol, database and server crates.
- [x] TOML validation and explicit privacy declarations; no tracking subsystem.
- [x] SQLite WAL, transactional migration, stable database instance identifier.
- [x] HTTP instance discovery, registration, login, session lookup and revocation.
- [x] Argon2id hashing and OS-random session tokens stored as digests.
- [x] Versioned Protobuf hello and wire fixture tests.
- [x] Authenticated, bounded handshake-only WebSocket route.
- [x] Foreground startup and shutdown signal handling in source.
- [x] Tauri/Svelte/TypeScript source with independent instance/account state.
- [x] Screenshot-inspired Relay UI; dark/light/AMOLED and accent selection.
- [ ] Full graceful draining tests for long-lived tasks.
- [x] Rustls HTTPS listener with certificate loading, bounded connections/handshakes, header deadline and shutdown test.
- [ ] Authenticated server signing identity, private-CA/LAN setup, hardened public deployment.
- [x] Session device identities, full fingerprint verification and logout/expiry revocation.
- [x] Experimental librelay MLS direct-message integration and credential/instance binding.
- [x] Persistent device identities, encrypted local snapshots and OS credential-vault master keys.
- [x] Remembered contacts, username DMs and fail-closed contact-key change handling.
- [ ] Independent audit and cross-platform vault/recovery validation.

## First usable milestone — NOT COMPLETE

- [x] Start independently hosted loopback instance without official service dependencies.
- [x] Two actual Tauri processes register independent accounts, verify devices and exchange encrypted messages through native IPC.
- [x] Verify device identities by full fingerprints in native client-core tests.
- [x] Establish MLS sessions with two independently owned device states.
- [x] Exchange ciphertext through the server, store it and incrementally catch up within a live session.
- [x] Inspect server message payloads for absence of the known test plaintext marker.
- [x] Reject tampered, replayed, wrong-group and unexpected-device messages.
- [x] Persist/reload encrypted client identity, ratchets and recent history; native sign-out/sign-in tested.
- [ ] Verify network isolation from all official Relay/Signal infrastructure.

The experimental native composer uses trust-on-first-use by default, with optional fingerprint verification. Contact keys and recent history are remembered. Full production readiness still requires independent review, supported backups/recovery, network-isolated release validation and hardened deployment.

## Phase 2 — messaging

- [x] Two-device direct messages with explicitly verified client-owned keys.
- [x] Editable usernames/display names/profile pictures with preserved MLS identities and reserved old usernames.
- [x] Bounded encrypted PNG sharing, local normalization, inline previews and larger viewer; native two-client flow verified.
- [x] Local persistence for theme/accent preferences.
- [x] Embedded native frontend, encrypted instance catalog and offline saved-history view with explicit reconnect.
- [x] Original-byte PNG/JPEG/WebP image transfer with client encryption, bounded server file streaming and quota enforcement.
- [ ] Arbitrary document attachments, bulk transfer and independent media/security review.
- [ ] Larger groups and multi-device account synchronization.
- [ ] Communities, channels, roles, invitations and permissions on every operation.
- [x] Durable bounded server ciphertext mailbox and incremental cursor batches.
- [x] Encrypted local recent history, persisted pending sends and client ratchet restoration.
- [ ] Supported backup/restore, older-history browsing and recovery after losing the OS vault key.
- [ ] Client encrypted history, local search, replies/edit/delete, reactions.
- [x] Logout/expiry rejects further delivery for a session device.
- [ ] Cross-device revocation UI, key rotation and group membership removal.

## Phase 3 — performance

- [ ] Apply real Eco/Gaming/Balanced/Performance presets.
- [ ] Adaptive pressure controls, OS priority and documented budget enforcement.
- [ ] Bounded local caches, UI virtualization, attachment encryption/streaming.
- [ ] Local admin metrics and meaningful CPU/RAM/startup/load benchmarks.

## Phase 4 — optional media

- [ ] Opus/WebRTC with established E2EE, on-demand SFU and relay-only mode.
- [ ] PTT/VAD, video and screen sharing with bandwidth/hardware controls.

## Phase 5 — production

- [ ] Independent security review, abuse/reporting controls and retention policies.
- [ ] Authenticated backups, restore, doctor diagnostics and safe recovery.
- [ ] Services, Docker, reverse-proxy/LAN docs and manual signed updates.
- [ ] Native release installers on all OS/architecture combinations.
- [ ] Dependency vulnerability review, protocol fuzzing and load tests.
- [ ] CI results verified on Windows/macOS/Linux; ARM64 runners/targets.

## Phase 6 — expansion

- [x] Shared Rust mobile bridge: compiled, storage/security tests and real-server encrypted messaging/image/offline integration test.
- [ ] Native iPhone/iPad SwiftUI app: source, adaptive layouts, Keychain adapter, profile settings and IPA workflow implemented; Xcode/simulator/device verification pending.
- [ ] Mobile push/media, safe backup/recovery and multi-device history synchronization.
- [ ] Scoped bots/plugins, migration tools.
- [ ] Optional federation, disabled by default.
