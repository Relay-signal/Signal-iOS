# Relay for iPhone and iPad

Native SwiftUI app, iOS/iPadOS 17+, AGPL-3.0-only. Discord-inspired charcoal
surfaces, instance rail, compact message rows, avatars and bottom composer.
At widths of 720 points and above the rail/DM list stays beside the conversation;
narrow windows use a navigation stack. Portrait, landscape and iPad multitasking
are enabled. No Discord or Signal branding/assets are shipped by this target.

This is an additive `native/` app in `Relay-signal/Signal-iOS`, on `development`.
The inherited Signal app is untouched and is not the Relay build target. Relay
uses its existing OpenMLS/RustCrypto implementation, not Signal's phone-number
registration or infrastructure. The bridge belongs to librelay; `shared/` contains
a source snapshot recorded in `SOURCE.json` until reviewed releases are published.

## Current verification

- [x] Rust bridge compiles on Windows; unit tests and Clippy pass.
- [x] Real-server integration: account registration/login, username DM, simultaneous
  polling/send, encrypted message delivery, exact original JPEG transfer, profile
  rename, persistent device identity, offline restart, changed instance rejection.
- [x] Encrypted local records reject tampering, missing/wrong keys and scope swaps.
- [x] Actual exported C ABI: initialization, concurrent calls, JSON errors, input
  limits, response ownership and encrypted offline catalog exercised via ctypes.
- [x] Swift syntax parsed locally; project/plist/workflow structure checked.
- [x] Xcode device archive and IPA packaging succeeded in GitHub Actions.
- [x] Downloadable IPA artifact and complete iPhone/iPad simulator unit/UI tests — verified in Actions run 47467398614.
- [x] iPhone/iPad simulator tests passed on the macOS Actions runner; physical-device testing remains pending.
- [ ] Physical iPhone/iPad installation, signing/refresh, accessibility and UI review.
- [ ] Measured mobile CPU/RAM/startup, security audit, backups/device recovery.

The first macOS run compiled and packaged the IPA, then failed a simulator UI
assertion. The updated workflow uploads **Relay-iOS-unsigned** immediately after
packaging, before simulator tests. Test failures still fail the run; their result
bundles are uploaded separately. The job summary links the unsigned IPA download.
No physical device installation is claimed.

## Build an IPA on a Mac

Install Xcode with its iOS platform/simulators, accept its license and select it
with `xcode-select`. Install Rust **1.99.1** with rustup. From this directory:

```sh
bash scripts/install-xcodegen.sh
export PATH="$PWD/.build/bin:$PATH"
bash scripts/build-ipa.sh
bash scripts/test-simulator.sh
```

The build script compiles the shared core for ARM64 iPhone/iPad and ARM64/x86-64
simulators, packages an XCFramework, generates `Relay.xcodeproj` with pinned
XcodeGen 2.44.1, then archives the actual SwiftUI app. Output:
`.build/Relay-unsigned.ipa`. Build scripts perform downloads only when invoked;
the installed app has no update/discovery/telemetry infrastructure.

Alternatively, push the additive source and `.github/workflows/relay-ios.yml` to
**development**, then open GitHub Actions → **Relay iOS unsigned IPA**. A successful
archive produces **Relay-iOS-unsigned** even if a later simulator test fails.
The workflow also uploads simulator test-result artifacts, including failures. If a
workflow exists only on a non-default branch, its push trigger still builds it;
GitHub may not expose Run workflow until the workflow is on the default branch.
Do not change `main` just to obtain the button.

## Install without jailbreaking

The artifact is **unsigned**, not an App Store or already-installable release.
Use a legitimate signing/sideloading tool such as [iloader](https://iloader.app/),
whose [official repository](https://github.com/nab138/iloader) supports importing
an IPA. Extract the downloaded Actions ZIP, connect/trust your iPhone or iPad,
import `Relay-unsigned.ipa`, and complete signing/provisioning in that tool.
Follow its current instructions for Developer Mode, device trust and renewals.
Signing expiry, device/app limits and refresh requirements depend on the Apple
account and tool; Relay cannot remove them. Do not share Apple credentials,
signing certificates or pairing files with this repository or a chat.

For Xcode installation instead: open `Relay.xcodeproj`, select a unique bundle
identifier and your Personal Team/developer team in Signing & Capabilities, select
your connected device, and Run. See [Apple's device distribution guide](https://developer.apple.com/documentation/xcode/distributing-apps-to-your-development-devices).
No push, app group, associated-domain, private entitlement or jailbreak is needed.
Keep the same bundle identifier/signing identity when updating to preserve the
app sandbox and Keychain access. Uninstalling may destroy local history; changing
signing identities can make saved keys inaccessible.

## Connect to your Relay instance

Use the new Relay native server, **not the inherited Signal server**. A physical
device cannot reach your PC through `127.0.0.1`: that address means the device
itself. Configure the native server with TLS and a hostname whose certificate
chains to the client's bundled public TLS roots:

```toml
[server]
name = "My Relay Instance"
bind = "0.0.0.0:8443"

[server.tls]
certificate = "./certs/fullchain.pem"
private_key = "./certs/privkey.pem"
```

Keep the remaining sections from the generated example config. Start it with
`relay-server doctor relay.toml`, then `relay-server start relay.toml`. Use
`https://chat.your-domain.example:8443` on both desktop and mobile, with working
DNS/routing and firewall rules. Maintain your own certificates; no Relay service
is involved. This is experimental HTTPS hosting, not a claim of public-deployment
hardening. Do not use the public test certificates. User-installed private CAs
are not automatically read from iOS Keychain by Rustls in this version; there is
no trust-all TLS mode. HTTP instead requires the explicit warning described below.

The simulator on the same Mac can use `http://127.0.0.1:8080` with a loopback
development server. This does not work for a server running on another computer.

Tap **+** in the rail to register/sign in. Tap **Find or start a conversation**,
enter the other person's username, then message them. First-use keys are pinned;
fingerprint comparison is optional and available through the conversation shield.
Changed keys block sending. Accounts/devices are independent: do not copy desktop
vaults onto a phone. Multi-device history fan-out is not implemented; this slice
is best tested using distinct accounts on desktop and mobile.

## Offline, images and profiles

Cold launch only unlocks encrypted local history and the saved instance catalog.
It does not contact any server. Sign in explicitly to sync. Backgrounding stops
long polling, drains in-flight operations and drops memory sessions. Foregrounding
does not silently reconnect. There are no background notifications in this build.

**+** in the composer selects an original PNG/JPEG/WebP from Files (8 MiB, 64 MP,
16384-pixel dimension limits). Use Files to retain the chosen source bytes;
unsupported HEIC files are rejected rather than silently converted. No resizing,
metadata stripping or quality reduction occurs. Original files may include EXIF
and location data. **Save original** exports a plaintext copy to your chosen
location. Previews decode at a bounded display resolution. Settings supports an
editable username, display name and profile picture; only profile pictures are
resized to bounded PNG avatars. Profiles are public to authenticated instance users.

## Security limits

The shared OpenMLS integration and new native bridge are experimental and
unaudited. The server sees routing/connection metadata; E2EE is not anonymity.
Keychain holds a device-only 256-bit vault key with WhenUnlocked accessibility.
SQLite stores only AES-GCM records, bound to origin/instance/account. The vault
directory uses iOS complete file protection and is excluded from OS backups to
avoid rolling back an MLS ratchet. Lost-key recovery and safe encrypted backups
are not implemented. No password/token is persisted. Going offline closes local
sessions, but does not revoke the server's issued session before its expiry.

Communities/channels, read receipts, voice/video, push, notifications, shared
multi-device history and administration are not implemented in this iOS target.
See the copied SECURITY.md and ROADMAP.md for shared-core limitations.

Simulator tests use ad-hoc signing and simulator-only app/Keychain entitlements.
These are not used for the unsigned device archive and need no Apple account.
UI tests fail explicitly on native vault startup errors; they never use a
plaintext or fake Keychain fallback.

Verified run: https://github.com/Relay-signal/Signal-iOS/actions/runs/47467398614
Unsigned IPA artifact: https://github.com/Relay-signal/Signal-iOS/actions/runs/47467398614/artifacts/15911040521

## Explicit HTTP transport (experimental)

HTTP is available after a warning and explicit confirmation naming the exact
origin. Cancel sends no network request. Approval is memory-only, scoped to the
origin and cleared by Go offline/backgrounding/restart. The Rust bridge rejects
unapproved HTTP requests, including discovery and login. There is no automatic
HTTPS downgrade. An HTTP banner remains visible while messaging.

HTTP exposes account passwords, bearer tokens, usernames and routing metadata;
network attackers can steal accounts and substitute first-use contact keys.
Message payloads still use experimental MLS encryption, but this does not make
HTTP a secure connection. Use HTTPS whenever possible.

For the Windows PC on the same Wi-Fi, enter `http://192.168.0.6:8080` and confirm
the warning. The server must explicitly enable `server.allow_insecure_http = true`
and bind its LAN interface. Firewall access may need to be enabled by the PC's
administrator. Do not forward this plaintext port to the internet.

HTTP confirmation/cancel UI tests and the 0.1.1 IPA await the new macOS Actions run.

Version 0.1.2 adds a second HTTP confirmation with red warning text, and HTTP-specific connection failure messages. A connection failure does not mean HTTP was rejected: check the exact URL, iOS Local Network permission and PC firewall. Test Safari access to `/v1/instance` from the same device first.
