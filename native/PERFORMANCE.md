# Relay performance

Targets are not achieved claims. No release CPU/RAM/latency/startup benchmark has been measured yet. Debug build memory, dependency download duration and test runtime are not production benchmarks.

| Metric | Requested target | Verified result |
| --- | --- | --- |
| Text server idle RAM | 10–25 MB | Not measured |
| Idle CPU | <0.1% on a specified host | Not measured |
| Startup | <500 ms | Not measured |
| Server executable | <20 MB | Not measured |
| Minimum deployment RAM | 128 MB | Not validated |
| LAN message latency | <20 ms light load | Encrypted loopback DMs tested; latency not benchmarked; LAN hosting pending |
| Desktop idle RAM | <100 MB | Not measured |
| Desktop startup | <1 second | Not measured |

## Controls actually present

Explicit Tokio worker count (1–32); at most four blocking runtime threads; two concurrent password jobs; sixteen admitted DB jobs; 2 MiB SQLite page cache; eight sessions per account; fixed 20/minute global authentication budget; configurable handshake connection limit and message/body limits; timed WebSocket hello/close; no idle polling; no media workers. Native client requests have a ten-second timeout, eight-request semaphore, redirect rejection and 64 KiB response bound. SQL operations are parameterized and session lookup is indexed. The server is a modular monolith.

Eco, Gaming, Balanced and Performance names parse, but presets, adaptive throttling, OS priority and enforced process limits are not implemented. Only explicit worker configuration takes effect. `memory_budget_mb` is advisory and does not cap an allocator, SQLite file, process RSS or OS resources. Input limits apply to extracted payloads, not total HTTP sockets: comprehensive HTTP connection admission and slow-client defenses remain open.

Argon2id deliberately spends CPU and memory to slow offline guessing. Two concurrent default hashes use roughly 38 MiB plus runtime and application overhead, so idle RAM targets do not describe registration peaks. Do not lower password cost to meet an idle target.

## Reproducible measurement plan

Build `cargo build --release --locked -p relay-server`. Record commit, compiler, OS, CPU, architecture, physical RAM, power mode, config and binary bytes. Measure a clean database startup and restart separately; wait for HTTP readiness. Record idle working set/RSS and private bytes, then idle CPU deltas over at least 60 seconds. Repeat five times; report raw samples, median and spread. On Linux `/usr/bin/time -v`, `/proc` or `pidstat` can supply process-local results. Windows should collect private bytes/working set and CPU time with OS tools. No metric leaves the machine.

Measure localhost and, experimental HTTPS LAN separately at 1/10/100 concurrent connections, bounded history sizes and documented message distributions. Report p50/p95/p99 end-to-end latency and throughput, including encryption and durable commit. Include saturation behavior and recovery. Add a Pi ARM64 run and a 128 MiB memory-limited run. Voice must be disabled. Benchmark against the same workload before adding caches or batching complexity.

Messaging adds bounded 20-second event waiters, 32-event/48 KiB mailbox batches, 60 envelopes per device per minute, 10,000 instance envelopes and 1024 conversations. Client history is limited to 100 messages in each of 32 conversations, but snapshot serialization duplicates that data and receive transactions briefly copy the bounded MLS store. Worst-case memory remains unbenchmarked; these limits do not prove the desktop RAM target. The server has no production crypto-client dependency.

Native persistence now encrypts bounded snapshots into SQLite. A snapshot may be at most 64 MiB; serialization/encryption can temporarily duplicate that data, and commits after state changes add disk I/O. Empty event waits do not save again. Contact-key validation adds a directory request before an automatic-trust send. No CPU/RAM/latency target is asserted by these changes; profile large-history snapshots before optimizing storage granularity.

Desktop measurements must use a native release, not Vite or a browser. Record WebView version and child processes. Test multiple instances, 100k-message histories after virtualization exists, reduced motion and slow storage. No desktop resource target is asserted by current frontend asset size.

## Legacy small-image MVP (historical)

Legacy v1 source images were limited to 8 MB and normalized on the client to at most 128 KiB/1024 pixels. Each PNG uses at most 43 bounded MLS records; all count against the 60/minute send limit. This favors bounded server memory over bulk image throughput, and may throttle repeated images. The server processes one ciphertext frame at a time using the existing mailbox. Client image history is capped at 4 MiB of encoded data plus four incomplete assemblies; PNG decoding/canvas preparation and snapshot serialization create additional temporary allocations. No new CPU/RAM or image throughput benchmark is claimed. Original-image streaming is now implemented; arbitrary document streaming remains pending. Avatar payloads are capped at 16 KiB; profile fetches occur on connection, new conversations, explicit profile refresh or completed messages, not a new timer/presence loop.

## Offline startup

Native assets are embedded, so opening the desktop no longer waits on a frontend development server. The bounded connection catalog and encrypted recent snapshot are read locally. Offline mode has no sync/reconnect polling timer and does not allocate a new MLS device. Authenticated reconnect is explicit and rechecks the pinned instance. Reading a snapshot still restores bounded MLS storage and can allocate temporary buffers; startup/idle performance targets remain unmeasured.

## Original-file transfer bounds

New PNG/JPEG/WebP transfers preserve up to 8 MiB of source bytes with no canvas resize/recompression. Image headers are probed before preview; maximum dimensions are 16384 and maximum pixel count 64 million. The client encrypts/decrypts one bounded file at a time; base64 IPC, image decoding, encrypted snapshot serialization and temporary buffers increase active memory usage and are not benchmarked. Encoded image history is capped at 16 MiB and can be refetched online after eviction.

The server forwards ciphertext through bounded streaming I/O rather than loading whole files. Default storage quota is 512 MiB, concurrency two transfers, maximum 1024 objects and 10 new uploads per minute per device. Uploads have a 120-second deadline; download buffers and active streams are bounded, but general HTTP slow-client defenses remain incomplete. Each image uses one small MLS message rather than dozens of image fragments, preserving the existing text send rate limit. Cleanup runs in batches of at most 32 on upload activity; idle instances run no attachment worker. These are implementation bounds, not measured CPU/RAM/throughput claims.


## iPhone/iPad and HTTPS measurement status

No iPhone/iPad RAM, CPU, startup, energy or scrolling results have been measured.
SwiftUI uses LazyVStack and thumbnail decoding bounded to 1000 display pixels;
this is not proof of virtualization or a memory target. The native bridge uses
two Tokio workers, four blocking workers and eight admitted calls, with up to
four active instances. JSON/base64 bridge payloads and whole bounded encrypted
snapshots produce temporary copies; profile these before any claims of low RAM.
Original transfer limits remain 8 MiB and retained encoded images 16 MiB; the
full local record limit is 64 MiB. Wide iPad layouts do not change these budgets.

The HTTPS listener bounds admitted sockets by network.max_connections, including
idle handshakes. Handshakes time out after five seconds, HTTP headers after ten;
connections retire gracefully after three minutes with up to 125 seconds for
an active transfer. Shutdown allows ten seconds of draining, bounded globally
at eleven seconds. TLS certificate validation, socket admission and shutdown
have integration tests. TLS adds handshake/record overhead; neither HTTPS nor
mobile performance targets have been benchmarked. Public-instance denial of
service controls still need review and load tests.
