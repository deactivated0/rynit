# Rynit runtime and boot graph validation

## Changes

- Starting a unit with no hard or soft dependencies avoids allocating the three graph traversal buffers. Service readiness checks only the bounded control-client index for pending start replies. Service launch and log ingestion each reuse a monotonic clock reading.
- The log ring reuses an evicted message's allocation when it fits the next message. Its record count and message length limits still apply. A regression test checks allocation reuse, sanitization, and record ordering.
- Applying enabled units to the boot target preserves the generated device-mapper helper and skips sorting an already sorted unit list. The manager checks the updated graph for dependency cycles before use.
- The five optional service hook process slots now store pointers in the per-unit state. Only an active hook allocates a separate process record. The ordinary main process remains inline.
- The pkgrel 73 source borrows hook arguments from the graph, allocates space for the exact number of registered process events, and skips unused cgroup policy paths on new groups. Accounting and limits for existing groups still apply.
- PID 1 now looks up a child and its role in one index before reaping it. Reload remaps every tracked role, including a live start hook. Shutdown counts units as they finish and skips scheduling their dependents while preserving reverse dependency stop ordering.
- The log reader passes complete lines directly to the log ring and buffers fragments across reads. Process cleanup stops reading a stream once it reaches EOF or would block, with the existing four-read cap.
- Applying persisted enablement updates the boot target's soft dependencies in the validated graph. Only a new ordering edge triggers topological sorting and rank calculation. The regression compares every compiled field with a full compile, including implicit and explicit socket ordering. Adaptive ranking shares the selected unit set with boot sampling, and re-execution restores the saved scheduler state directly.
- Control requests and nonempty replies use vectored sends. PID 1 sends the body from its existing buffer, and the log writer reads into one reusable buffer. The version, packet limits, and peer authorization are unchanged. Target isolation moves its selected unit set into the running transaction, and failure propagation returns immediately for services with no hard dependents.
- Dependency readiness uses per-unit blocking and unavailable counters updated at lifecycle transitions, so candidate admission no longer rescans every hard and ordering prerequisite. Reload and PID 1 re-execution rebuild the counters from the committed graph and restored lifecycle state.
- Activation closure traversal reuses a manager-owned visited bitmap and selected-unit buffer. A reload resizes and clears that scratch state when the graph's unit count changes. The full manager suite caught and verified this reload boundary.
- PSI sampling reads each pressure file once and extracts all relevant cumulative totals from that read.
- Persisted enablement now reserves target-wants and edge scratch space from the known input size, collects new target dependencies, and merges the sorted adjacency lists once instead of inserting each enabled unit separately. Graph ordering capacity is bounded by remaining units so duplicate directives cannot inflate it. A 512-service regression compares unsorted and duplicate enablement input against a full graph compilation.
- The PID index and event-source map now reserve capacity from process-capable and activation units. The storage-ready heap reserves only when storage throttling is configured, using the graph's storage candidates as its capacity bound.
- Steady-state notification dispatch now gets the service ID and receives the packet through one event-source lookup. The pending exec-confirmation branch still rechecks the source after `finish_exec`, which can change service state.

## Validation

The all-feature Rust workspace passed 308 tests, including 41 manager integration tests. Strict Clippy, formatting, and 161 Python VM harness tests passed. The first deploy command failed to find the host `cc` for its test fixtures. The first Python test invocation could not import the VM harness. The deploy rerun used the Games2-local Zig driver, and the harness rerun included `vm/` on `PYTHONPATH`.

The combined source build was installed as a binary overlay of the pkgrel 69 Artix guest for functional checks. `rynalyze verify` accepted 157 units and 133 ordering edges. Smoke passed, including live PID 1 re-execution and clean shutdown. Dinit reached the recovery login, and an authenticated headless Labwc session reached readiness with PipeWire and WirePlumber and logged out cleanly. The native encrypted-storage test loaded the compiled graph, enabled and disabled a service with device-mapper dependencies, preserved mounted filesystems and swap across PID 1 re-execution, and shut down cleanly. Persistent logging passed across both boots, including archive recovery from a full filesystem. All functional guest checks used QEMU TCG.

The pkgrel 70 core, tools, and services packages contain the first runtime changes. Pkgrel 71 adds the boot graph fix. Their Artix package builds passed 254 and 255 Rust tests, respectively, plus shell completion checks. Both packaged images passed QCOW2 integrity, Rynit smoke and clean shutdown, and Dinit recovery. The compact service build also passed smoke and Dinit recovery from its binary overlay.

The same binary overlay passed the three-boot compiled-graph scenario. It loaded a fresh cache, rejected a reload with an invalid unit, and reached readiness with text loading when the cache was stale or corrupt. Socket activation and native service type checks also passed and shut down cleanly.

The pkgrel 73 source passed 310 Rust tests and strict Clippy. Artix binary overlays passed boot, live PID 1 re-execution, sync and async launch, forking supervision, the global shutdown timeout, two-boot persistent logging, and Dinit recovery. The reload cancellation test now keeps the main process alive long enough for the hook to record `SIGTERM`. An earlier run raced with the supervisor's intentional `SIGKILL` when the main process exited. The pkgrel 72 guest package build was interrupted during compilation. These results cover source builds and VM behavior. The last completed package build in this report is pkgrel 71.

The incremental graph and IPC source passed 312 Rust tests, strict Clippy and `cargo fmt --check`. A separate manager regression passed with a seeded adaptive profile and verified that sampling continued. The graph fixture now sets an enabled service through the guest's persistent boot configuration. On Artix it started that service and shut down cleanly using a fresh precompiled graph and both stale and corrupt cache fallbacks. The VM harness recognizes the PID 1 target failure marker even when it shares the login prompt. The isolation fixture specifies `RemainAfterExit=yes` for the one-shot service it expects to remain active.

The final Artix source overlay passed QCOW2 integrity, smoke with live PID 1 re-execution, target isolation and failure recovery, persistent logging across two boots, and Dinit recovery to serial login. The logging run recovered the archive after writer exit, a torn final record, a read-only mount, and full filesystems. An earlier concurrent smoke boot reported that a required unit missed readiness under host I/O pressure. The failure trace is retained. The final functional boots ran sequentially under QEMU TCG. The current source was installed as a binary overlay on the pkgrel 71 image.

An unstripped portable release build confirmed the changed activation branch in the generated x86-64 code. In `Manager::activate`, the two empty-list checks jump past the traversal buffers and transfer control to `request_start` and `schedule`. This inspection confirms the code path and supplies no timing estimate.

In the same build configuration, `Manager::request_start` indexes the service state vector with a stride of 1,312 bytes before moving the hook slots out of line and 752 bytes afterward. That is 560 bytes less per loaded unit, about 82 KiB for 150 units before accounting for active hooks. This is the size of the state vector's elements. Total PID 1 RSS and PSS have yet to be measured with this change.

## Latest optimization pass (2026-12-21)

The all-feature workspace passed 315 Rust tests, formatting passed, and strict all-target Clippy passed with `-D warnings` and incremental compilation disabled. The final source built into a linked Artix overlay on Games2; QCOW2 verification found no errors. The overlay passed the Rynit smoke test, persisted-graph checks with fresh, stale, and corrupt caches, and Dinit recovery. Each Rynit smoke and graph-cache run reported unforced shutdown, read-only root, zero managed mounts, and QEMU status 0. Dinit recovery reached the login marker and QEMU exited with status 0. These are functional TCG checks, not a performance comparison. No speed improvement is claimed from them.

## Latest pass evidence

- All-feature workspace tests, strict Clippy, and the bulk graph equivalence regression
- Artix overlay deploy and QCOW2 verification, image, SHA-256 `05ab289f6ae6b0086c03560b4c96c311143afe30178bc66bde62ddf76267a40a`
- Rynit smoke, graph caches fresh, stale, and corrupt, and Dinit recovery
- Combined VM test output: boot checks

## Follow-up allocation pass (2026-12-21)

The latest bounded-reservation source passed all 33 configuration tests, including the 512-service unsorted/duplicate graph equivalence regression. Formatting and strict workspace Clippy across all targets and features passed with warnings denied. A portable release build of PID 1 and `rynalyze` succeeded; the release analyzer validated the 22 system service definitions and 19 ordering edges. A fresh release overlay built with the Games2-local Zig toolchain passed QCOW2 verification, the Rynit smoke boot, fresh/stale/corrupt graph-cache checks, and Dinit recovery under QEMU TCG. Every Rynit boot shut down without forced cleanup, remounted root read-only, left zero managed mounts, and exited QEMU with status 0; Dinit reached its recovery login. TCG timings are diagnostic only. No boot-time improvement is claimed.

Evidence: configuration tests, strict Clippy, release build, overlay deployment, image, SHA-256 `bb52a0e3bf282eb3f1f352cca2434de580ecd5eac6e010c218cdf24dbb348999`, Rynit smoke, graph-cache checks fresh, stale, corrupt, and Dinit recovery.

## Runtime map preallocation pass (2026-12-21)

PID and event-source maps now reserve a baseline from units that can spawn or produce activation events. Storage-ready queue capacity is computed only when storage throttling is enabled, avoiding both queue growth during a storage-heavy start and an unused storage allocation otherwise. The default-feature workspace passed 314 tests, strict all-target/all-feature Clippy passed with warnings denied, and formatting passed. The exact source built and booted in an Artix TCG overlay; Rynit smoke shut down cleanly and the same image reached Dinit recovery login. These are functional checks, not a timing comparison.

Evidence: workspace tests, strict Clippy, deploy log, image, SHA-256 `096f8e8c7886c6129ba350337bced9e5d76c22693d0996cb315c2ec8f10b9a51`, Rynit smoke, and Dinit recovery.

## Notification dispatch follow-up (2026-12-21)

Normal READY and watchdog notifications now avoid the second hash lookup in the event-source map. When exec confirmation is still pending, dispatch still finishes that transition and revalidates the source before receiving, preserving the existing race handling. The workspace passed 314 tests, strict all-target/all-feature Clippy passed with warnings denied, and formatting passed. The exact source built and passed Artix TCG smoke shutdown, the dedicated `sdnotify` guest test, and Dinit recovery. These checks establish behavior; no latency improvement is claimed without timing evidence.

Evidence: workspace tests, strict Clippy, deployment, image, SHA-256 `995c34842b9c45411cb6ad72bfc9d4262f0770c99dfca8321a9342f39c81ba1d`, Rynit smoke, notification test, and Dinit recovery.

## Accepted-socket launch allocation follow-up (2026-12-21)

Rearming sockets for an `Accept=yes` service now walks the graph's existing socket ID slice by index instead of copying it to a temporary vector for every accepted connection. The complete 44-test manager integration suite passed, including the per-connection service and multi-listener activation cases. Formatting and strict all-target/all-feature Clippy passed. This removes the temporary allocation; no timing improvement is claimed.

## Event-driven shutdown scheduling follow-up (2026-12-21)

Shutdown now builds per-unit counts of nonterminal dependents once, queues eligible units in reverse dependency order, and decrements only the prerequisite counts when a unit becomes terminal. This removes repeated full-topology scans from each shutdown state transition. The former scan remains as a fallback if the bounded shutdown scheduler buffers cannot be reserved. Integration tests cover both a dependency chain and a shared prerequisite with two active dependents; both pass in default and all-feature builds. The default and all-feature workspace suites passed, strict all-target/all-feature Clippy passed with warnings denied, and formatting passed.

The exact release source was deployed to an Artix overlay on Games2. Under QEMU TCG, Rynit reached `smoke.target` and shut down without forced cleanup, remounted root read-only, and left zero managed mounts; the same image booted Dinit recovery to its serial login. These runs verify behavior only and make no speedup claim.

Evidence: deployment and QCOW2 check, overlay, SHA-256 `c92b7b414fec5452652b4ed4f09cb7d85b6eece51a06b1509b315b11b7eebe2e`, Rynit smoke and shutdown, and Dinit recovery.

## Target-isolation readiness counter follow-up (2026-12-21)

Target isolation now counts nonterminal units outside the selected closure and updates that count when those units reach terminal states. The event loop no longer walks every unit on every iteration while an out-of-target stop hook or service is still running. The full 46-test manager integration suite passed in the default build, and the same 46 tests passed with all Rynit features enabled. Strict workspace Clippy across all targets and features passed with warnings denied; formatting passed.

The current release source was deployed to a new Games2 overlay and passed the Artix TCG isolation scenario. The target reached readiness, the test marker completed, shutdown was unforced, root remounted read-only, managed mounts reached zero, and QEMU exited 0. The same image then booted the Dinit recovery console to login with QEMU status 0. This is functional evidence only.

Evidence: deployment and QCOW2 check, overlay, SHA-256 `c2fe7706378ce24c56c84946466502f11f55074f577d8484a9c8746a39f2ea34`, isolation test, and Dinit recovery.

## Combined runtime optimization validation (2026-12-21)

The current source combines the accepted-socket rearm allocation removal, event-driven reverse-dependency shutdown queue, target-isolation pending counter, indexed shutdown keep-state handling, and direct READY/watchdog notification dispatch. The latest all-feature workspace run passed 320 tests. `cargo fmt --all --check` and strict all-target/all-feature Clippy with warnings denied passed.

This exact source was deployed to a linked Artix overlay on Games2. Rynit reached `smoke.target`, shut down without forced cleanup, remounted root read-only, left zero managed mounts, and exited QEMU with status 0. The same image booted Dinit to the recovery login with QEMU status 0. These are correctness checks under TCG; no competitive timing or GPU testing was run. The deployment run also verified the QCOW2 image.

Evidence: workspace test log, deployment report, overlay, SHA-256 `7aef6311b7e4c72951c56b30de46b4d242c252aa3c56601e987d5ba3a977fe9d`, Rynit smoke, and Dinit recovery.

## Cgroup control reset follow-up (2026-12-21)

Reusing an empty service cgroup now opens each optional control file directly and resets it if present. This removes a metadata lookup for stale controls while leaving absent controller files absent. Non-`NotFound` open and write errors still fail service setup. Numeric `pids.max` and configured policy values are formatted into a fixed 20-byte stack buffer instead of allocating temporary decimal strings. Controller-state reads use a fixed 128-byte buffer, and `+controller` commands use a fixed 16-byte buffer rather than heap strings. Tests cover controller token matching, the full `u64` decimal range, existing and missing controls, and `Group::open` on a reused empty group.

The default-feature workspace passed 320 tests; strict all-target/all-feature Clippy and formatting passed. The exact source was deployed to a linked Artix overlay, passed Rynit smoke and clean shutdown, then booted Dinit recovery to login. QCOW2 verification passed. No performance timing or GPU test was run, so this change makes no speedup claim.

Evidence: workspace tests, overlay deploy report, overlay, SHA-256 `6a16cfc22a534931a07419f6c40979e0662f4c189a0001588faf0cab5bd1453c`, Rynit smoke, and Dinit recovery.

## Account database parser allocation follow-up (2026-12-21)

Local passwd and group parsing now consumes each colon-delimited record with a fixed number of iterator reads instead of allocating a temporary `Vec<&str>` per line. Exact field counts, comments, empty trailing fields, invalid IDs, and extra-field rejection are unchanged. All 33 configuration tests passed, including named credential resolution and malformed record cases.

The combined cgroup and account parser source passed all 320 default-feature workspace tests, strict all-target/all-feature Clippy, and formatting. The exact release build passed Artix TCG smoke with unforced clean shutdown and Dinit recovery to login; QCOW2 verification passed. No timing or GPU tests were run.

Evidence: workspace tests, overlay deployment, overlay, SHA-256 `df93e92a4a42ea11a80436dc5de2bbbc97ad643b2b06a8de6cd8c653874310c7`, Rynit smoke, and Dinit recovery.

## Shutdown setup scan follow-up (2026-12-21)

Shutdown setup now counts nonterminal services while it builds the reverse dependency queue, avoiding a separate full state-table scan on the normal path. If the queue buffers cannot be reserved, it still computes the count for the existing scan-based fallback. The full default-feature workspace test suite and formatting check passed.

The exact release source passed an Artix QEMU TCG smoke test: Rynit reached `smoke.target`, shutdown was not forced, root remounted read-only, no managed mounts remained, and QEMU exited with status 0. The same image reached the Dinit recovery console with QEMU status 0. TCG timing is diagnostic only; this change has no measured performance claim.

Evidence: workspace test log, overlay, SHA-256 `8f9b9b6b27b3a3b0f81abc484ea729cd557851a956ff7bf68dc8e545c740ae36`, Rynit smoke and shutdown, and Dinit recovery.

## Compiled graph read allocation follow-up (2026-12-21)

The compiled graph cache loader now reserves its bounded input buffer once from the validated file length, using fallible allocation. It retains the existing 32 MiB read cap and all source-stamp, checksum, ownership, and stale-cache validation.

All 10 graph-cache unit tests and the full default-feature workspace suite passed; formatting passed. The exact release overlay passed the dedicated Artix graph test, which exercised a compiled-cache hit plus stale and checksum-corrupt fallback cases, and passed Dinit recovery to login. Rynit’s graph test also shut down without forced cleanup, remounted root read-only, and left zero managed mounts. The guest ran under TCG, so no speedup claim is made.

Evidence: workspace test log, overlay, SHA-256 `19690f9c5bfadf303794d9c601d7440d4854fc4906a062e717c7c2d5a7d5758d`, Rynit smoke, graph-cache fresh, stale, and corrupt cases, and Dinit recovery.

## Streaming graph fingerprint follow-up (2026-12-21)

The graph fingerprint previously allocated and copied the full encoded graph into four temporary buffers, one for each checksum lane. It now processes each lane prefix directly with the existing encoded bytes, preserving the exact 32-byte fingerprint format while removing those temporary graph-sized allocations and copies.

The 11 graph-cache unit tests pass, including byte-for-byte equivalence for all 256 possible lane prefixes. The full default workspace suite, Rynit all-target tests with `vm-reexec-test`, formatting, and strict Rynit Clippy with warnings denied passed. The exact release image passed Artix TCG smoke with clean shutdown and Dinit recovery. The generic VM re-execution harness timed out because that release image did not contain the test-only feature/fixtures; it had reached `reexec-live.target`. No VM re-execution success is claimed for this source revision and no performance result is claimed.

Evidence: workspace tests, strict Clippy, overlay, SHA-256 `c928f0797cfd1b6759b0fd3b3f45a46e02f7c75f2e6d2c657a71afda6f1722cc`, Rynit smoke and shutdown, Dinit recovery, and the unconfigured VM re-exec attempt.

## Reusable IPC response buffer follow-up (2026-12-21)

`ipc::call_into` now composes the existing authenticated request path with the caller-owned `receive_into` buffer. `rynlog` reuses one response buffer throughout its fetch/follow loop, and `rynalyze` reuses one across report pages, avoiding repeated maximum-response buffer allocations after the first reply. The buffer remains bounded by `MAX_RESPONSE`; protocol validation and packet boundaries are unchanged.

The full default workspace suite, formatting, and strict all-target workspace Clippy with warnings denied passed. The IPC regression now asserts that the reusable buffer capacity remains constant across replies after its first reservation; the focused test passed. Existing tests cover response size limits and packet framing, while manager integration tests cover log follow and pagination behavior. This change is client-side and did not require a new VM boot. No latency or allocation-count benchmark was run.

Evidence: workspace tests, strict Clippy, and buffer-capacity regression.

## Cgroup membership stack-buffer follow-up (2026-12-21)

`Group::contains` now reads `/proc/<pid>/cgroup` into a fixed 4 KiB stack buffer and matches the exact Rynit service path as bytes. This removes the heap-allocated contents string and expected-path string from the membership check used to guard PIDFD signaling. Truncated final lines remain non-matches.

All five cgroup unit tests passed, including exact-path, child-path, prefix, and unterminated-line cases. The full default workspace suite, formatting, and strict all-target workspace Clippy passed. The exact release overlay passed Artix smoke with unforced clean shutdown, read-only root, zero managed mounts, and QEMU status 0; Dinit recovery reached login with status 0. No comparative benchmark or GPU test was run.

Evidence: workspace tests, strict Clippy, overlay, SHA-256 `6d321f14358af675a8ded700805bc8665135d892e63f44e9ea88652bcdf6d921`, Rynit smoke and shutdown, and Dinit recovery.

## Streaming cgroup process iteration follow-up (2026-12-21)

`Group::terminate` now reads `cgroup.procs` in 4 KiB stack-buffer chunks and parses newline-delimited PIDs incrementally. Shutdown no longer builds a process-list `String` or `Vec<Pid>`, and the parser has no fixed process-count limit. It rejects malformed, overflowing, zero, and unterminated records. The public `processes()` method still returns a `Vec<Pid>` because its callers request an owned snapshot.

The focused cgroup tests cover malformed and truncated records, a PID split across reads, and a 5,000-process input spanning multiple buffers. The default-feature workspace passed 324 tests, formatting passed, and strict all-target workspace Clippy passed. An all-feature test attempt failed at link time because the `pgo-dump` feature references `__llvm_profile_write_file` without linking an LLVM profiling runtime; this is a feature-build limitation and is not counted as a test pass.

The exact release source built into a linked Artix overlay on Games2. Under QEMU TCG, Rynit reached `smoke.target`, shut down without forced cleanup, remounted root read-only, left zero managed mounts, and exited QEMU with status 0. The same image reached the Dinit recovery login with QEMU status 0. These are correctness checks only; no performance timing or GPU test was run.

Evidence: default workspace tests, format check, strict Clippy, all-feature link failure, overlay deploy and QCOW2 verification, overlay, SHA-256 `73a033581e09dab7b5195b95926d0d66ef57a600615b8a11d46d42db63781ac9`, Rynit smoke and shutdown, and Dinit recovery.

## Dependency-closure queue reservation follow-up (2026-12-21)

The scheduler's `boot_units` walk now reserves one queue slot per validated graph unit. Each unit is enqueued at most once, so learned/adaptive startup selection and target-isolation closure walks no longer grow and recopy the queue as the closure expands. The reservation is limited by the existing 4,096-unit graph bound; default static boot does not invoke learned/adaptive selection.

The focused critical-path selection regression passed, followed by all 324 default-feature workspace tests, formatting, and strict all-target workspace Clippy. The exact release source passed Artix TCG smoke with unforced shutdown, read-only root, zero managed mounts, and QEMU status 0; the same overlay reached Dinit recovery login with status 0. No timing comparison was run.

Evidence: focused scheduler test, workspace tests, format check, strict Clippy, deployment and QCOW2 verification, overlay, SHA-256 `5bcad1621f463189c65882d63da1bbbb64d9d35e5a3e534c1c3be6b975ee2a91`, Rynit smoke and shutdown, and Dinit recovery.

## Inline process-token storage follow-up (2026-12-21)

Each launched process now stores its at-most-four epoll source tokens in a fixed inline array. This removes the per-process `Vec` allocation from service launch and keeps removal, re-exec validation, and source cleanup semantics. An overflow is reported as an error and cleans up sources instead of panicking or dropping a token.

The focused bounded-token test passed. The default-feature workspace passed 325 tests, and the PGO-instrumented all-feature workspace passed 329 tests. Formatting and strict all-target/all-feature Clippy also passed with profile generation enabled. The first all-feature attempt omitted the PGO flag and failed at link time as expected; the documented profile-generation build mode passed using a Games2-local linker wrapper. The exact release source built into a linked Artix overlay and passed Rynit smoke with unforced shutdown, read-only root, zero managed mounts, and QEMU status 0; Dinit recovery reached login with status 0. These are functional checks only, with no performance timing or GPU test.

Evidence: focused test, default workspace tests, all-feature PGO workspace tests, format check, strict all-feature Clippy, deployment and QCOW2 verification, overlay, SHA-256 `51960b5c86c54aeefadae8f9b19a183d572c8e39b68eb8118d450bacc7a72b2f`, Rynit smoke and shutdown, and Dinit recovery.

## Direct inherited-listener output follow-up (2026-12-21)

Socket-activated service launch now fills the fixed descriptor array already needed by the child setup and constructs the environment manifest as listeners are found. This removes the temporary listener-name/FD array, avoids initializing it for ordinary services, and preserves listener ordering and the configured maximum. Overflow is rejected before writing beyond the descriptor array; launch still passes exactly the FDs represented in the manifest.

The focused bounds/order regression passed. The default workspace passed 326 tests and the PGO-instrumented all-feature workspace passed 330 tests; strict all-feature Clippy and formatting passed. The exact release source passed Artix TCG smoke with unforced clean shutdown, the socket-activation VM suite, and Dinit recovery. The linked image passed `qemu-img check`. These are correctness checks, not speed measurements.

Evidence: default workspace tests, PGO-instrumented all-feature tests, strict Clippy, format check, deployment report, overlay, SHA-256 `32138e5cb6fb4c832e7663a3a79faf6b2882b8e99a813ff11dc43bfc2475c60e`, smoke, socket activation, and Dinit recovery.

## Adaptive profile decode allocation follow-up (2026-12-21)

The adaptive scheduler profile reader now reserves its input buffer once from the file size after the existing 1 MiB check. Header and estimate records are parsed directly from split iterators, avoiding one temporary heap `Vec` for the header and one per record. The parser still rejects truncated, extra-field, duplicate, context-mismatched, and malformed records; regression assertions cover extra header and row fields.

The focused profile corruption/context test and the full default workspace suite passed, as did the PGO-instrumented all-feature workspace, strict all-feature Clippy, and formatting. This path runs only when adaptive scheduling reads a stored profile, so no default-boot VM was needed for this parser-only change. No timing comparison was run.

Evidence: default workspace tests, PGO-instrumented all-feature tests, strict Clippy, and format check.

## Lazy `Before=` graph scratch follow-up (2026-12-21)

Graph compilation now creates the per-unit `Before=` predecessor table only after resolving the first existing target. Ordinary graphs with no effective `Before=` edge avoid allocating and initializing the table, and explicit edges are resolved directly into it without a temporary ID vector. The existing order sort/dedup continues to handle repeated `Before=` references.

The default workspace passed 326 tests, the PGO-instrumented all-feature workspace passed 330, strict all-feature Clippy and formatting passed, and the exact-source Artix overlay passed the fresh, stale, and corrupt compiled-graph VM scenarios plus Dinit recovery. The image passes `qemu-img check`. This removes temporary graph-compiler storage by construction; no boot-speed result is claimed.

Evidence: default workspace tests, PGO-instrumented all-feature tests, strict Clippy, format check, fresh graph, stale graph, corrupt graph, Dinit recovery, overlay, and SHA-256 `1b4524fd00c1d9bad52280e244b83e90c524fc9492d1576d8781bc0330c2e8ef`.

## Gaming cgroup cleanup follow-up (2026-12-21)

The orphaned-game cleanup guardian now checks for `cgroup.kill` once, reuses its PIDFD vector across cgroup event wakeups, and keeps fallback PIDFDs open while waiting for their exit events. Its recursive fallback reads `cgroup.procs` through the shared 4 KiB streaming parser instead of allocating a full process-list string on every pass.

The cgroup streaming and callback-error regression passed, along with all 23 gaming unit tests. The 327-test default workspace and 331-test PGO-instrumented all-feature workspace pass; strict all-feature Clippy and formatting pass. The exact-source Artix overlay passes ordinary Rynit smoke/shutdown and Dinit recovery. No gaming VM, GPU, or passthrough test was run; this cleanup path has no frame-rate claim.

Evidence: default workspace tests, PGO-instrumented all-feature tests, strict Clippy, format check, overlay, SHA-256 `413adac3b0a4afbb84d4c3acf32c0fe2b0148e501ed65ff0858fd5cceccb8d49`, Rynit smoke/shutdown, and Dinit recovery.

## Evidence

- Rust regression log and Clippy log
- Rust compact service regression log and Clippy log
- VM harness regression log
- Binary deployment log and QCOW2 check
- Rynit smoke and Dinit recovery
- Headless Labwc and PipeWire session
- Socket activation and native service types
- Encrypted storage trace
- Compiled graph traces for fresh, stale, and corrupt cache states
- Persistent logging first boot and second boot
- Binary overlay, SHA-256 `86b78c3ef5614a75242bc9a677bfd3d009c0200db7986265409102a434081843`
- Disassembly of changed paths and ELF symbol addresses
- Compact service build symbols and disassembly
- Launch checks in sync mode and async mode
- Pkgrel 70 package archives, package build, smoke, and Dinit recovery
- Pkgrel 71 package archives, package build, smoke, and Dinit recovery
- Compact service binary overlay, SHA-256 `30568bb821fa75b9894f0d69d1eef4672064da847d4491bbf3a170bfdd956de8`, Rynit smoke, and Dinit recovery
- Pkgrel 73 workspace regression log and strict Clippy log
- Child index VM smoke, forking, and shutdown timeout
- Pkgrel 73 source VM smoke, persistent logging first boot and second boot, and Dinit recovery
- Incremental graph and IPC Rust test log, strict Clippy, and VM harness tests
- Adaptive startup regression
- Persisted enablement with a fresh cache, stale cache, and corrupt cache
- Final source overlay, SHA-256, smoke and re-execution, target isolation, and Dinit recovery
- Final overlay persistent logging first boot and second boot, and earlier smoke failure

## Sparse CPU-affinity conversion follow-up (2026-12-21)

Child setup now builds `cpu_set_t` by visiting set bits in the already validated 1,024-bit affinity mask. Sparse masks no longer scan all 1,024 CPU positions; each configured CPU costs one bit iteration and `CPU_SET` call. Kernel affinity application and the follow-up readback check are unchanged.

The boundary regression checks every resulting bit across CPU IDs 0 through 1,023. The default workspace suite passed, the PGO-instrumented all-feature workspace passed (208 core library tests plus the remaining workspace test targets), strict all-feature Clippy passed, and formatting passed. This removes work structurally for sparse masks; no timing or allocation benchmark was run. No VM boot was needed for the pure mask conversion path.

Evidence: PGO all-feature workspace tests, strict all-feature Clippy, and format check.

## Rynalyze line parser follow-up (2026-12-21)

`rynalyze learn` and timing report parsing now consume tab-separated records through iterators instead of allocating a temporary `Vec<&str>` for every header, sample, and service row. The learning pagination path also keeps the first validated provenance context and avoids cloning its target string on later pages. Timing and graph output pages are visited directly from the reusable IPC buffer, so `rynalyze time` no longer concatenates a second full report string before building its owned report. Malformed `@` header rows and extra or missing fields are rejected explicitly.

The new valid-row and malformed-field regressions pass. The default and PGO-instrumented all-feature workspace suites pass, as do strict all-feature Clippy and formatting. This removes parser scratch allocations by construction; it does not affect PID 1 or boot-path timing.

Evidence: default workspace tests, PGO all-feature workspace tests, strict all-feature Clippy, and format check.

## Reaper dead-leader signal follow-up (2026-12-21)

After `waitid(WEXITED | WNOWAIT)` confirms a tracked leader has exited, the reaper no longer sends a redundant signal to that dead leader's pidfd. It still kills the isolated process group and service cgroup before the specific wait reaps the leader, preserving orphan cleanup and PID-reuse protection. A manager integration test starts a oneshot shell that leaves a sleeping child, then verifies the orphan disappears.

The default workspace passed 207 core library and 47 manager integration tests, the PGO-instrumented all-feature workspace passed 208 core library and 47 manager integration tests, strict all-feature Clippy and formatting passed, and the exact-source Artix TCG overlay passed Rynit smoke/clean shutdown and Dinit recovery. QEMU exited 0; smoke shutdown was unforced, root was read-only, and zero managed mounts remained. No timing comparison was run.

Evidence: default workspace tests, PGO all-feature workspace tests, strict all-feature Clippy, format check, overlay, SHA-256 `df233fb43cbfb63c4d332f9ede13b62063df9fe467386983f6e9a1ce52152332`, Rynit smoke and shutdown, and Dinit recovery.

## Fresh cgroup population probe follow-up (2026-12-22)

`Group::open` no longer reads `cgroup.events` immediately after creating a new service cgroup. The kernel creates it empty, so this avoids one `pread` on the normal first-start path. Existing/reused cgroups still get the populated check before reuse and retain stale resource-policy resets.

The default and PGO-instrumented all-feature workspace suites, strict all-feature Clippy, and formatting passed. An exact-source Artix TCG deployment passed smoke with cgroup v2 active, cgroup controls and reused-populated-cgroup checks verified, followed by unforced shutdown, read-only root, zero managed mounts, and QEMU status 0. Dinit recovery reached login with QEMU status 0. No timing comparison was run.

Evidence: default workspace tests, PGO all-feature workspace tests, strict all-feature Clippy, format check, overlay, SHA-256 `63dcc9fe91048b34e270c38a2c94f6367ea61964261333dc5db98f13a7de05dd`, Rynit smoke/shutdown, and Dinit recovery.

## Log sanitization copy follow-up (2026-12-22)

`Logs::push` now scans the bounded decoded prefix once and copies only contiguous printable ranges into the reused ring string. This avoids first copying control bytes and then compacting them with `retain`. Tabs remain preserved, invalid UTF-8 still uses lossy replacement, and the maximum record size is unchanged. Focused log tests cover control bytes, tabs, lossy UTF-8, truncation, and ring-buffer reuse.

The default and PGO-instrumented all-feature workspace suites passed, as did strict all-target/all-feature Clippy and formatting. The exact-source Artix TCG smoke reached `smoke.target`, shut down without forcing cleanup, verified a read-only root and zero remaining managed mounts, and exited QEMU with status 0. The TCG run is functional evidence only; it is not a comparative performance measurement. No competitive benchmark or GPU/game test was run.

Evidence: default workspace tests, PGO all-feature workspace tests, strict Clippy, format check, deployment log, smoke result, serial trace, and overlay, SHA-256 `c37326fdd13e1b221e8e8dea51e4b89c55f832c13d8107092ac4e7ddafbf9fac`.

## Lazy accepted-socket queue follow-up (2026-12-22)

Each service state previously embedded a `VecDeque<OwnedFd>` even though accepted-connection queues are used only by `Accept=yes` socket services. The slot is now `Option<Box<VecDeque<OwnedFd>>>`: ordinary units carry only a pointer-sized slot, and their service-state array is denser. The queue is allocated when its first accepted connection arrives. This trades an extra allocation on that rare path for lower per-unit memory and better state-array locality; no performance gain is claimed.

The focused regression checks the pointer-sized inactive slot, FIFO order, and queue clearing. Default and PGO-instrumented all-feature workspace tests, strict all-target/all-feature Clippy, and formatting pass. An exact-source Artix TCG run passed the `reexec-socket` target, preserved PID 1 identity and the listener, restored the queued accepted connection and datagram activation, and shut down without forced cleanup with root read-only and zero managed mounts. No competitive benchmark or GPU/game test was run.

Evidence: focused test, default workspace, PGO all-feature workspace, strict Clippy, format check, deployment, re-exec socket result, serial trace, and overlay, SHA-256 `11ced220c417d274e275938ed72b8d57813bd08629662763d0b7db3b0f266e8e`.

## Dependency-loss traversal follow-up (2026-12-22)

`propagate_loss` no longer allocates a graph-sized visited bitmap plus a new traversal vector for every hard-dependency loss. It uses a lazy manager-owned DFS stack whose capacity is retained after the first loss event. Nested propagation uses the stack length as a frame boundary, preserving pending siblings. A second visit through a diamond edge sees the unit already moved out of `Active`, `Starting`, or `Backoff` by `stop_single` and does not stop it again. This keeps normal boot allocation-free for this scratch path and reduces repeated failure-storm allocation; no timing gain is claimed.

New manager integration tests cover a diamond dependency cascade and nested propagation through an active socket service while an outer sibling remains pending. Both passed in the default and PGO-instrumented all-feature workspace runs. Strict all-target/all-feature Clippy and formatting passed. The exact-source Artix TCG smoke reached readiness and shut down unforced, with root read-only, no managed mounts, and QEMU status 0. No competitive benchmark or GPU/game test was run.

Evidence: focused diamond test, focused nested-socket test, default workspace, PGO all-feature workspace, strict Clippy, format check, deployment, smoke result, serial trace, and overlay, SHA-256 `d1f57ac2ce8c46125c84b904224a647433dcdc4742289596874124f8004de069`.

## Sparse cgroup state follow-up (2026-12-22)

The common service-state record no longer embeds four rarely used cgroup payloads: the retained `ExecStartPre` group, its drain cleanup state, `ExecStop` cgroup cleanup, and service cgroup cleanup. These fields now use optional boxes. The per-unit empty slots are pointer-sized, while allocations happen only when the corresponding state becomes live. No lifecycle or re-exec behavior changed. The memory reduction is structural; no byte-size or timing result is claimed.

All workspace tests passed, including the 49 manager integration tests. Strict all-target workspace Clippy and formatting passed. The release binary built from this source booted in an Artix TCG overlay, reached `smoke.target`, passed live re-exec and start/stop hook checks, and powered off cleanly. The smoke report records `shutdown_forced=false`, `shutdown_root_read_only=true`, `managed_mounts_remaining=0`, `qemu_status=0`; this is correctness evidence, not a benchmark. No competitive benchmark, GPU test, or gaming test was run.

Evidence: workspace tests, strict Clippy, format check, deployment serial, smoke serial, and overlay, SHA-256 `02605857274df56d2f25788feb6f54dbeda5b259f419380709c3e3f2522ab258`.

## Service-log read buffer follow-up (2026-12-22)

The service log event loop no longer zero-fills a 4 KiB read buffer before each `read`. A stack array of `MaybeUninit<u8>` is passed through Rustix's safe buffer API, which returns the initialized byte prefix. The parser and rate-limit behavior are unchanged, and this adds no unsafe code. This removes initialization work by construction; no timing result is claimed.

The full workspace tests passed, including service-log parser and manager integration coverage. Strict all-target workspace Clippy and formatting passed. An exact-source release binary passed Artix TCG smoke with log-producing hook cases, unforced shutdown, read-only root, zero managed mounts, and QEMU status 0. The run is correctness evidence only. No comparative benchmark or GPU/game test was run.


## Cgroup read buffer follow-up (2026-12-22)

The shutdown cgroup PID iterator now reads 4 KiB chunks into a Rustix initialized-prefix buffer instead of zeroing each chunk first. The `cgroup.events` population probe and `cgroup.subtree_control` reader use the same safe `MaybeUninit` buffer API for their bounded preads. Gaming broker population checks were updated as well. The PID parser still carries partial records across read boundaries, skips malformed records, and propagates callback and I/O errors. There is no new unsafe code and no timing claim.

The workspace test suite and strict all-target Clippy passed after the changes; `cargo fmt --all -- --check` passed. A release build was deployed to a new linked Artix QCOW2 overlay in `$RYNIT_WORKSPACE/vm/state`. The smoke test reached `smoke.target`, shut down without forcing cleanup, remounted root read-only, left no managed mounts, and exited QEMU with status 0. The account could not access `/dev/kvm`, so this was a TCG functional check; timing is not valid as a performance measurement. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke report, serial trace, and overlay, SHA-256 `f3670b8cc27d7cd4bb19c182bd742cf306fd70735638f0f6300813b6e48e5daf`.

## Sparse lifecycle-result text follow-up (2026-12-22)

`Service` now stores `start_post_main_result` as `Option<Box<str>>`, `reload_result` as `Option<(u8, Box<str>)>`, and `failure` as `Option<Box<str>>`. These messages are absent from ordinary units, so boxing makes the service-state array denser. The payload and exit-code behavior remain the same; re-exec validation is unchanged. The x86_64 layout regression verifies all three optional slots are smaller than their inline `String` forms. This is a structural memory reduction, not a measured runtime gain.

The focused slot-layout test and full workspace suite passed, along with strict all-target Clippy and `cargo fmt --all -- --check`. A release workspace build was deployed to a linked Artix overlay on Games2. The TCG smoke boot reached `smoke.target`, shut down without forced cleanup, remounted root read-only, left zero managed mounts, and exited QEMU with status 0. KVM was unavailable, so boot times are not performance results. No competitive benchmark or GPU/game test was run.

Evidence for the final three-field source: workspace tests, strict Clippy, format check, release build, deployment report, smoke report, serial trace, and overlay, SHA-256 `fb558549949436886701ede91d99920eb367fff887221d5b1064bd7f41d0e772`.

## Fixed-size re-exec hook snapshot follow-up (2026-12-22)

The daemon re-exec snapshot builder now writes its three hook indices directly into the fixed `[u32; 3]` record after checked conversion. It no longer allocates a temporary `Vec` and converts that vector back into an array. This removes one allocation and copy from the daemon re-exec snapshot path; it is not a boot-path timing claim.

The full workspace suite passed, including 49 manager integration tests. Strict all-target Clippy and formatting passed. The exact-source release binary passed Artix TCG smoke with `RYNIT_DAEMON_REEXEC_LIVE_STATE_PRESERVED`, reached `smoke.target`, shut down without forced cleanup, remounted root read-only, left zero managed mounts, and exited QEMU with status 0. This is correctness evidence only. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, deployment serial, smoke report, smoke serial, and overlay, SHA-256 `6efed4bfbe143a7802e28cd2e2e9c501189498a2294911016bbf55dab258dde4`.

## Lazy log-ring reserve and timerfd-driven deadline handling (2026-12-22)

The bounded log ring keeps its `VecDeque` unallocated until the first record, then reserves the full 96-record bound once. This avoids repeated backing-store growth while leaving managers that have not logged with no ring allocation. Service, reload, and client timeout expiry now runs after a timerfd event instead of reading the clock after unrelated epoll events; `expire()` also returns immediately if all timeout sets are empty. Shutdown's independent deadline remains handled by its existing scheduler.

The full 211-test workspace suite passed, including 49 manager integration tests; strict all-target Clippy and formatting passed. The exact-source release build passed Artix TCG smoke with live daemon re-exec, startup-timeout and watchdog cases, `smoke.target` readiness, unforced shutdown, a read-only root, zero managed mounts, and QEMU status 0. This was functional verification only; no timing gain is claimed. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, deployment serial, smoke report, smoke serial, and overlay, SHA-256 `999212405be99c8c060e650666c724b2cccad9e833e4fd7661f8bed95b6020df`.

## Signalfd reaper buffer follow-up (2026-12-22)

`linux::wait_signals` now reads up to eight signalfd records into Rustix's safe `MaybeUninit` buffer API, then decodes the returned prefix into a compact fixed array of signal numbers. This removes zero-initialization of the 512-byte record buffer on each signal batch and avoids returning an iterator that captures that full byte array. No unsafe code was added. A regression verifies multiple records and ignores an incomplete tail.

The full 212-test workspace suite passed, including 49 manager integration tests; strict all-target Clippy and formatting passed. The exact-source Artix TCG smoke run verified orphan adoption/reaping, live daemon re-exec, and clean unforced shutdown with the root read-only, zero managed mounts, and QEMU status 0. This was functional verification only; no timing gain is claimed. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, deployment serial, smoke report, smoke serial, and overlay, SHA-256 `c4bef26563e31692211a5bc5a10175cbd6660966acf7b9aff9f3e1964cf9c5e5`.

## One-shot IPC reply allocation follow-up (2026-12-22)

`ipc::receive` previously reserved the full 60 KiB response maximum for every request, including empty or short status replies. It now receives into bounded stack scratch storage via Rustix's safe uninitialized-buffer API, validates the actual datagram length, and owns only the parsed response body. No unsafe code was added. The reusable `receive_into` path remains sized for repeated maximum-length pages.

The response-boundary regression and full workspace suite passed (212 core library tests and 49 manager integration tests, plus the other workspace crates). Strict all-target workspace Clippy and formatting passed. The change affects client reply allocation and does not alter the PID 1 event loop, so no VM boot was needed. No timing gain is claimed.

Evidence: focused response test, workspace tests, strict Clippy, and format check.

## Adaptive PSI read buffer follow-up (2026-12-22)

Adaptive startup scheduling samples CPU and memory PSI at most every 100 ms while units are launching. `read_totals` now uses Rustix `pread` with a safe `MaybeUninit` buffer and passes only the returned initialized prefix to the parser, removing a 256-byte buffer clear for each available PSI file. Missing files and read errors still produce an unavailable sample and retain the existing configured-concurrency fallback. No unsafe code was added.

The focused temporary-file regression and full workspace test suite passed (213 core library tests and 49 manager integration tests, plus other workspace crates). Strict all-target workspace Clippy and formatting passed. This is an adaptive scheduling correctness and structural buffer change; no timing comparison or VM boot was run.

Evidence: focused PSI reader test, workspace tests, strict Clippy, and format check.

## Compact activation watch token follow-up (2026-12-22)

The common service-state `watch` field changed from `Option<u64>` to `Option<NonZeroU64>`. Rynit's source allocator reserves token zero for the signal, timer, and listener descriptors and starts dynamic source tokens at three. The option niche therefore stores the same valid token values in 8 bytes instead of 16 on x86_64. Kernel epoll data and the source map remain raw `u64`; tokens are unwrapped only at those boundaries, and re-exec restoration rejects zero before assigning the state field. This reduces service-state memory structurally without changing the serialized format or token behavior.

The default workspace passed with 216 library tests and 49 manager integration tests, plus all other workspace targets. Strict all-target Clippy and formatting passed. The exact-source release binary booted the Artix TCG overlay, reached `smoke.target`, preserved live daemon re-exec state, verified orphan adoption/reaping, and powered off without forcing cleanup, with root read-only, zero managed mounts, and QEMU status 0. The TCG durations are functional diagnostics only, not performance results. No competitive benchmark, GPU test, or game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, smoke report, serial trace, and overlay, SHA-256 `1744963208adb7eded15659800e6f1f5d7d79e81318cdbad69305e02140ba4a3`.

## Bounded service-hook index follow-up (2026-12-22)

The per-unit `ExecStartPre`, `ExecStartPost`, `ExecStop`, and `ExecStopPost` progress fields used to each occupy a machine-sized `usize`. The parser caps each list at 16 commands, so each index now uses `u8`, including the completed value 16. `MAX_HOOK_COMMANDS` is shared by all parser bounds and a compile-time assertion ensures it remains representable. Launch functions convert to `usize` at the graph indexing boundary. Handoff data continues to encode each index as `u32`, with checked conversion to `u8` during restore. The four field values now total 4 bytes instead of 32; padding may affect the whole struct's exact reduction.

The default workspace passed with 217 library tests and 49 manager integration tests, plus all other workspace targets. Strict all-target Clippy and formatting passed. The exact-source release binary booted in the Artix TCG overlay, reached `smoke.target`, preserved daemon re-exec state, verified orphan adoption and reaping, and shut down unforced with root read-only, zero managed mounts, and QEMU status 0. The TCG duration is functional diagnostics only. No competitive benchmark, GPU test, or game test was run.

Evidence: final workspace tests, final strict Clippy, final format check, deployment report, smoke report, serial trace, and overlay, SHA-256 `8ac2e02876b73d572fe1d4317db69fe6e75e2ff5b3edd32573ac7f31b972a5d4`.

## Streaming process cgroup membership follow-up (2026-12-22)

`Group::contains` used to format `/proc/<pid>/cgroup` into a heap `String`, clear a 4 KiB byte array, and read the membership data into initialized storage. It now builds the path in a fixed stack buffer and reads through Rustix's safe initialized-prefix API. A streaming matcher recognizes only a complete exact `0::/rynit/<unit>` line and works across read boundaries. Total input remains capped at 4 KiB. No unsafe code was added. The re-exec PIDFD test now holds the child open until the live identity assertion has completed, then closes its input and waits for the exit state; this removes the earlier race where `/bin/true` could exit before the assertion.

The default workspace passed with 215 library tests and 49 manager integration tests. Strict all-target workspace Clippy and formatting passed. The release binary from this source booted in the Artix TCG overlay, preserved daemon re-exec state, verified orphan adoption and reaping, reached `smoke.target`, and shut down unforced with the root read-only, zero managed mounts, and QEMU status 0. TCG is functional verification only; the report's boot durations are not performance measurements. No competitive benchmark, GPU test, or game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, smoke report, serial trace, and overlay, SHA-256 `92b11a9e10f17688f5c7409e59b2bc2d6702523da802627973a6f3e2233d7cf4`.

## Compact service timing storage follow-up (2026-12-22)

The `Service` record previously stored start milliseconds, ready milliseconds, and observed runtime microseconds as three `Option<u64>` values. It now keeps three raw values and one presence byte. On x86_64 this changes the timing group from 48 bytes to 32, saving 16 bytes per service without using a reserved timestamp sentinel in memory. The accessors preserve absent values and every `u64`, including zero and `u64::MAX`. Snapshot encoding remains the existing `u64::MAX` absence convention; this change does not alter that existing wire behavior.

The default workspace passed with 218 library tests and 49 manager integration tests, plus all other workspace targets. Strict all-target Clippy and formatting passed. The exact-source release image reached `smoke.target`, preserved daemon re-exec state, verified orphan adoption and reaping, and shut down unforced with the root read-only, zero managed mounts, and QEMU status 0. TCG durations are not performance evidence. No competitive benchmark, GPU test, or game test was run.

Evidence: final workspace tests, final strict Clippy, final format check, deployment report, smoke report, serial trace, and overlay, SHA-256 `ad10b4a84037327469a25021d0cda2555410cf92a6be11732f8909dba1885f2b`.

## Single storage-candidate lookup in launch scheduling (2026-12-22)

`launch_ready` previously called `storage_candidate()` once in its loop-exit condition and again to choose between the storage and general ready heaps. It now computes whether the eligible storage candidate outranks the general candidate once per loop and uses that result for both decisions. The candidate itself remains borrowed for the comparison; no heap entry is copied or moved until the selected pop. This preserves `None` ordering, storage concurrency limits, and the existing priority tie behavior.

The full default workspace passed (218 library tests and 49 manager integration tests, plus other workspace targets); strict all-target Clippy and formatting passed. The exact-source Artix TCG overlay reached `smoke.target`, retained live daemon re-exec, verified orphan adoption/reaping, and shut down unforced with root read-only, zero managed mounts, and QEMU status 0. TCG timing is not performance evidence. No competitive benchmark, GPU test, or game test was run.

Evidence: workspace tests, strict Clippy, format check, deployment report, smoke report, serial trace, and overlay, SHA-256 `cb085fba62d73ff0ceee85ef40921316c93cf57fe302f760f6d1a429936637ad`.

## Adaptive pressure sampled once per launch batch (2026-12-22)

The adaptive concurrency limit is now sampled once in each bounded synchronous `launch_ready` batch. This avoids repeating the monotonic-clock read and 100 ms PSI interval check for each candidate while keeping sampling eligibility and the next-pass refresh unchanged. Static concurrency still uses its fixed job limit without opening or reading PSI.

The complete workspace suite passed (218 library tests, 49 manager integration tests, and all other workspace targets; 341 tests total). Strict all-target Clippy and formatting passed. The exact-source release overlay passed smoke in both static and adaptive concurrency modes. The adaptive trace confirms `concurrency=adaptive` and reached `smoke.target` at the VM-reported 1,083 ms. Both runs verified live daemon re-exec, analyzer smoke commands, second-signal shutdown handling, and orphan adoption/reaping, then powered off without forced cleanup. Root was read-only, no managed mounts remained, and QEMU exited 0. These are TCG functional results; reported VM durations are not performance results. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, deploy report, static smoke report, adaptive smoke report, adaptive serial trace, and overlay, SHA-256 `3515d84b3b34c3e1a95201c8d17ff06e400a6f58c1b071587816a5ab893afa77`.

## Cache trigger-list length before lifecycle loops (2026-12-22)

The timer-launch notification and service socket-phase loops now cache the trigger-list length before iteration. This avoids one repeated BTree lookup per element in each loop while preserving indexed access during manager-state mutations.

The complete workspace suite passed (218 library tests, 49 manager integration tests, and all other workspace targets; 341 tests total). Strict all-target Clippy and formatting passed. The manager integration suite covers socket activation, timers, and restart lifecycle behavior. No VM boot was needed for these two loop-bound changes, and no benchmark or performance claim was made.

Evidence: workspace tests, strict Clippy, and format check.


## Compact compiled graph IDs (2026-12-22)

The compiled graph's `requires`, `wants`, `prerequisites`, `dependents`, and `required_by` entries, trigger targets, and topological IDs now use `u16`. Unit IDs are bounded by `MAX_UNITS = 4096`; graph size is checked before converting IDs, and a compile-time assertion keeps the maximum representable. On x86_64 this shrinks each stored index from 8 bytes to 2 bytes (75% less index payload). Graph-cache wire bytes and schema stay unchanged because IDs were already serialized as `u16`. Runtime indexes convert to `usize` at array access boundaries, while `triggered_by` retains its existing `usize` API for manager code.

The default workspace passed all 341 tests, strict all-target Clippy, and formatting. Exact-source Artix TCG smoke reached `smoke.target` and powered off cleanly. The dedicated graph test passed fresh, stale, and corrupted cache cases; traces confirm all three completed and the corrupt cache recovered. Reported TCG timing is not evidence of a speed improvement. No competitive benchmark, GPU test, or game test was run.

Evidence: workspace test output, strict Clippy output, format check output, smoke report, fresh graph trace, stale graph trace, corrupt graph trace, and VM image, SHA-256 `47e9ccf78a4ba04848fb55e33d359648793bab329df2bedf53c59e883f57b530`.


## Compact graph construction and cache-validation scratch (2026-12-22)

Topological construction now initializes the unresolved-count and ready-ID vectors in one pass. Unresolved counts use `u16` under a compile-time cardinality bound; ready IDs already fit the compact unit type. Cache validation stores topological positions and duplicate-edge stamps in `u16` arrays. On x86_64 each of these scratch arrays uses 2 bytes per slot instead of 8, reducing array payload by 75% (24 KiB for each full 4096-entry array). The graph-cache wire representation remains unchanged.

All 341 workspace tests passed. Strict all-target Clippy passed with incremental compilation disabled, and formatting passed. Exact-source Artix TCG VM checks passed for fresh, stale, and corrupt compiled graph caches, followed by `smoke.target` readiness and clean shutdown. These checks establish correctness only; no speedup is inferred from TCG. No competitive benchmark, GPU test, or game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke report, fresh-cache trace, stale-cache trace, corrupt-cache trace, and VM image, SHA-256 `75cd7871857892cd0213f4ddbcfa3458e1fb0a2e6e7274a53339d18ff6470830`.


## Contiguous compiled service adjacency tables (2026-12-22)

Compiled dependency relations now store row offsets and contiguous `u16` edge IDs rather than five nested `Vec<Vec<u16>>` tables. Indexing and iteration still expose borrowed adjacency slices. The graph cache retains its existing nested-vector bytes; decoding fills the flat arrays directly. `required_by` is derived directly into contiguous storage. At the 4096-unit maximum, row metadata is about 400 KiB smaller on x86_64, before per-row allocator overhead. Cold source compilation still uses temporary row vectors before packing.

All 342 workspace tests passed, strict all-target Clippy passed, and formatting passed. One initial smoke attempt stopped in the start-post cancellation check before its diagnostic could print; the fixture now captures the command status explicitly. Two subsequent smoke boots passed. On the same final image, the VM graph test passed fresh, stale, and corrupted cache cases with clean shutdown. No competitive performance benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke report, initial cancellation trace, fresh-cache trace, stale-cache trace, corrupt-cache trace, and VM image, SHA-256 `bf6787c920d73b43ef0a621cfa08a40f630af3611e35b88f859c9b088ac9cdae`.

## Direct graph compilation into contiguous adjacency tables (2026-12-22)

`Graph::compile` now writes resolved `requires`, `wants`, and prerequisite rows directly into flat adjacency buffers and reuses bounded row scratch vectors. It derives ordinary dependents from the compiled prerequisite rows, then merges deferred socket and automount edges in batches while preserving ordering. `Before=` predecessors are also collected as compact sorted pairs and stored in flat adjacency form, so graph compilation no longer builds nested per-unit adjacency scratch. The graph-cache encoding is unchanged.

A regression covers multiple updates in one row, preservation of a deferred final edge, and two socket units triggering one service. The workspace passed 343 tests, strict all-target Clippy, and formatting. The exact-source Artix TCG overlay passed the `smoke.target` boot with orderly shutdown, fresh/stale/corrupt graph-cache boots, and Dinit recovery to login. QCOW2 integrity passed. TCG timings are functional evidence only; no speedup is claimed. No competitive benchmark or GPU/game test was run, and the broader optimization audit remains open.

Evidence: workspace tests, strict Clippy, format check, smoke report, fresh-cache report, stale-cache report, corrupt-cache report, Dinit recovery report, and VM image, SHA-256 `2be5ae04324fd580e6f8e370d6edeb24ad5e340916a97e80cdcd7bf9cc892020`.

## Sparse trigger relation indexes (2026-12-22)

The watcher-to-target and target-to-watchers relations now use compact sorted `u16` pairs instead of `BTreeMap` nodes and separately allocated per-target `Vec`s. Trigger lookup uses binary search over contiguous pairs; mutation-capable manager loops compute each target's pair range once and then read watcher IDs by index. The graph cache still writes the same trigger count/source/target sequence, and the existing wire-checksum regression passes.

The workspace passed 343 tests, including cache-wire compatibility and socket/timer/path lifecycle coverage; strict all-target Clippy and formatting passed. The exact-source Artix TCG image passed clean Rynit smoke, fresh/stale/corrupt graph-cache boots, Dinit recovery to login, and QCOW2 integrity. TCG timing is functional evidence only. No competitive benchmark or GPU/game test was run; the broader optimization audit remains open.

Evidence: workspace tests, strict Clippy, format check, smoke report, fresh-cache report, stale-cache report, corrupt-cache report, Dinit recovery report, and VM image, SHA-256 `b9bd1846c4abef259d86b0910b1280cf5bf6eccf68dc766ceff58a611b060cd4`.

## Bitset lookup for masked units in the start queue (2026-12-22)

The ready-service path now checks a compact per-unit mask bit instead of looking up the unit name in the boot-state `BTreeSet<String>`. The bitset is built from the persisted mask list when the manager starts, rebuilt after graph reload, and updated after successful `mask` or `unmask` changes. It uses one bit per graph unit and is reconstructed during PID 1 re-execution rather than added to the handoff format.

A 130-unit boundary test covers indices 0, 63, 64, and 129 plus an unknown saved mask. The workspace passed 344 tests, strict all-target Clippy, and formatting. The exact-source Artix TCG smoke passed, including the scripted mask, rejected start, and unmask path; shutdown was orderly with a read-only root and zero managed mounts. Dinit recovery reached login, and QCOW2 integrity passed. TCG timing is functional evidence only; no speedup is claimed. No competitive benchmark or GPU/game test was run. The optimization audit remains open.

Evidence: workspace tests, strict Clippy, format check, smoke report, Dinit recovery report, and VM image, SHA-256 `25194661c97bffcfbe1903c0760187f816bab19fa7b22dcf8013327e178c4aac`.

## Indexed service deadline queues (2026-12-22)

Startup, watchdog, restart-backoff, and reload deadlines now use an indexed binary min-heap backed by contiguous storage. Each unit has at most one entry in each queue, so replacement and cancellation stay bounded at O(log n), expiry pops the root directly, and deadline changes no longer allocate or free one tree node each. Two-byte position entries are sufficient under the graph's 4,096-unit cap. Queue clear and resize paths cover graph reload and PID 1 re-execution; the handoff format is unchanged.

The workspace passed 351 tests, strict all-target Clippy, and formatting. Exact-source TCG smoke, restart-delay, reload, shutdown-timeout, and Dinit recovery boots passed. The forced shutdown in the timeout fixture was expected; it synced the root read-only and left no managed mounts. TCG timings are functional evidence only; no speedup is claimed. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke, restart delay, reload, shutdown timeout, Dinit recovery, and VM overlay, SHA-256 `d5be4ec96460909184ce9a25485c4a265dc131125c54d82eaf1e4aba1016f88b`.

## Compact socket-target validation table (2026-12-22)

Graph compilation now records socket counts and each service's `Accept=` mode in one two-byte-per-unit table instead of two `BTreeMap`s keyed by unit ID. The table is allocated only when the graph contains a socket. The existing 16-listener cap and consistent `Accept=` mode rule remain in force; boundary coverage accepts 16 listeners, rejects 17, and rejects mixed modes for one service.

The full workspace passed 351 tests, strict all-target Clippy, and formatting. The exact-source Artix TCG overlay passed normal smoke, fresh/stale/corrupt graph-cache boots, and Dinit recovery to login. QCOW2 integrity passed. These are correctness checks only; no speedup is claimed. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke, fresh graph cache, stale graph cache, corrupt graph cache, Dinit recovery, and VM overlay, SHA-256 `bbb94129efde7641e95e6949c08b31d0032ef28cc1e24529f42640a870623710`.

## Contiguous listener duplicate checks (2026-12-22)

Graph compilation now collects listener address/stream keys in a compact vector, sorts it once, and checks adjacent keys for duplicates. This removes one ordered-tree node allocation per listener while preserving the existing duplicate key, including the Unix socket stream/datagram behavior. Duplicate diagnostics still identify the later unit in sorted unit-name order.

The full workspace passed 351 tests, strict all-target Clippy, and formatting. Exact-source TCG smoke and fresh/stale/corrupt graph-cache boots passed; QCOW2 integrity passed. TCG values are functional diagnostics only. No competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, smoke, fresh graph cache, stale graph cache, corrupt graph cache, Dinit recovery, and VM overlay, SHA-256 `d033b509842ab25d8107fc5d8cdc08f50d4345ef627c029ba64532122afeaf59`.

## Compact inline unit resource policies (2026-12-22)

`CgroupLimits` now uses four inline `u64` memory values, two `u16` weights (zero means absent), and a four-bit presence mask. `ResourceLimits` stores eight inline `u64`s and a four-bit presence mask. Thus zero and `u64::MAX` remain valid configured values. Compile-time assertions fix their sizes at 40 and 72 bytes, respectively. Together these fields use 64 fewer bytes per compiled unit than the previous `Option`-heavy representation, with no new per-unit allocation. Graph-cache `Wire` implementations preserve the old encoded sequence, verified by a direct byte comparison regression test.

The full workspace passed all 352 tests; strict all-target Clippy and `cargo fmt --check` passed. Exact-source Artix TCG smoke verified process resource limits and cgroup controls, and shut down cleanly. Fresh, stale, and corrupted compiled-graph cache boots completed; the corrupted cache recovered without panic. Dinit recovery reached its serial login. QCOW2 integrity passed with SHA-256 `36c17685d1e7abe2ae30fcf18b312442770deb09de7c3465f351fd364acae5f0`. These are correctness checks only; no performance speedup is claimed. No competitive benchmark or GPU/game test was run.

Evidence: workspace test output, strict Clippy output, format output, smoke report, fresh cache report, stale cache report, corrupt cache report, Dinit recovery report, and QCOW2 overlay.

## Packed supervisor lifecycle flags (2026-12-22)

`Service` now stores its twelve boolean lifecycle fields as named `u16` bits. Setting and clearing flags preserves independent state; `take_flag` clears only the requested bit. Existing daemon-reexec lifecycle fields use the same bit positions as the prior wire encoding, which is now emitted by masking the packed field. The runtime-only stop-timeout flag is excluded from that wire mask. At the field level, the twelve one-byte booleans have been reduced to a two-byte bit field; aggregate `Service` size was not compared to a retained pre-change build.

All 353 workspace tests passed (227 library tests and the remaining binaries, integrations, and examples), as did strict all-target Clippy and `cargo fmt --all --check`. The exact-source TCG VM smoke passed and included the live daemon-reexec state-preservation marker. It reached `smoke.target`, shut down without forced cleanup, remounted the root read-only, and reported zero remaining managed mounts; QEMU exited 0. `qemu-img check` reported no errors. This is correctness evidence only, not a timing comparison. The packed-flag change is not assigned a full-object byte delta.

The first smoke attempt used the default `artix.rynit.qcow2` image, dated December 2, and the harness rejected its older shutdown-marker format. A newly deployed linked overlay was then used for the passing exact-source check below. Both runs used only state, build, and temporary paths on Games2.

Evidence: workspace test output, strict Clippy output, format output, deployment log, exact-source smoke report, serial trace, and QCOW2 overlay, SHA-256 `9cb22277ee29a05de6be8a62bbaaa49c3a6e483117b52e6444e896d87c65274c`.

## Shared inline stop-hook state (2026-12-22)

The former `Option<StopRun>` and `Option<StopPostRun>` slots are now one `StopState` enum because stop hooks are run in separate phases. On the current x86_64 layout, the old slots were 32 bytes apiece and the enum is 40 bytes, a 24-byte reduction per `Service`. The test asserts the current `Service` layout is 416 bytes and the enum is 40 bytes; at 4,096 services the union saves 96 KiB of inline state. It adds no allocation. `begin_exec_stop` and `begin_stop_post` assert the `Idle` transition in debug builds, the re-exec preflight rejects non-idle stop state, and a unit test covers transitioning to and out of the post-hook phase.

All 355 workspace tests passed, including 49 manager integration tests for stop hooks, timeout handling, restart, and shutdown. Strict all-target Clippy and `cargo fmt --all --check` passed. The exact-source TCG VM reached `smoke.target`; the serial log contains the daemon-reexec preservation marker and an unforced shutdown marker with root read-only and zero managed mounts. QEMU exited 0 and `qemu-img check` found no errors. TCG durations are functional diagnostics only.

Evidence: workspace test output, strict Clippy output, format output, deployment log, smoke report, serial trace, and QCOW2 overlay, SHA-256 `1e814837465d058aa72442c63271547798d0645a151a2d5ffb4f25a367dae767`.

## Shared hook-process slot and marked JSON extraction (2026-12-22)

The manager shares one `Option<Box<Process>>` among `ExecStartPre`, `ExecStop`, and `ExecStopPost`. These hooks are serialized by the service lifecycle, and the PID-role index preserves correct reaping and descendant cleanup. On x86_64, `Service` is now 400 bytes, 16 bytes smaller than before; at the 4,096-unit limit this is 64 KiB less per-unit state. No additional allocation is introduced.

The first exact-source smoke run booted through `smoke.target`, emitted `RYNIT_SMOKE_COMPLETE`, and shut down cleanly, but the host parser failed because `rynit-lab login:` appeared before the JSON report on the same line. `extract_json_document` now locates the first complete JSON object within the marked payload. The 21 VM-lab Python tests passed, including new same-line prompt and malformed-report cases. The same linked image was rerun successfully: target readiness recorded, non-forced shutdown, root read-only, no managed mounts, and QEMU exit 0. TCG measurements are not performance results.

All 355 workspace tests passed, as did strict all-target Clippy and `cargo fmt --all --check`. No competitive benchmark or GPU/game test was run.

Evidence: workspace test log, strict Clippy log, VM-lab test log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `ad700319bafd43c54566c926d5d4d107d8c86b049524329c0225b2481fb6cb64`.

## Nonzero exec-source token storage (2026-12-22)

Exec source tokens are allocated from 3 upward, checked for overflow, and handoff validation rejects a zero next token. `Process.exec_status` now encodes this invariant as `Option<NonZeroU64>`, using 8 bytes where `Option<u64>` used 16. On x86_64 this lowered `Service` from 400 to 392 bytes (32 KiB across the maximum 4,096 units), while also reducing each boxed process record by 8 bytes.

All 355 workspace tests, strict all-target Clippy, and `cargo fmt --all --check` passed. The exact-source TCG smoke passed with non-forced shutdown, root read-only, zero managed mounts, and QEMU exit 0; the linked QCOW2 integrity check passed. No performance comparison or GPU test was run.

Evidence: workspace test log, strict Clippy log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `9d75b5e83221dc4bea6ade0d373e822acec8c397d00853ecbfdb316b2bddff1b`.

## Compact per-unit monotonic start timestamps (2026-12-22)

`Service.start` now stores a monotonic nanosecond value in 8 bytes plus a presence bit, replacing the 16-byte `Option<Instant>`. The manager maintains one monotonic anchor and maps its existing `Instant` readings to that clock, so service starts require no extra clock call. Lifecycle handoff already stores monotonic timestamps; restore validates each start against the manager start and capture time, and reconstructs process spawn `Instant`s only where needed.

All 356 workspace tests passed; strict all-target Clippy and `cargo fmt --all --check` passed. The exact-source TCG smoke trace includes the live daemon-reexec preservation marker, reached `smoke.target`, and shut down without forced cleanup with root read-only and no remaining managed mounts. QEMU exited 0, and `qemu-img check` found no errors. This validates behavior and state preservation, not a speedup.

Evidence: workspace log, Clippy log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `267ba1b9d66c3d48c1a4b13976d252de5f7df5ec0b0f71e7c3843f641ca961ec`.

## Compact per-unit deadline timestamps (2026-12-22)

Startup/watchdog and reload deadline state now occupies two 8-byte monotonic timestamp fields plus presence bits instead of two 16-byte `Option<Instant>` fields. The indexed queues remain unchanged and retain their `Instant` keys; only graph-reload and re-exec restoration convert stored timestamps back to `Instant`. This preserves the existing handoff wire format and supports timestamp zero distinctly from absence. The x86_64 `Service` size is 368 bytes, 16 bytes smaller than before this change.

The full workspace test suite passed, strict all-target Clippy passed, and `cargo fmt --all --check` passed. Exact-source Artix TCG smoke reached `smoke.target`, confirmed live daemon re-exec state preservation, and completed an unforced shutdown with root read-only, zero managed mounts, and QEMU status 0. `qemu-img check` found no errors. TCG timing values are functional diagnostics only and do not establish a speedup. No competitive benchmark or GPU/game test was run.

Evidence: workspace test log, strict Clippy log, format log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `1917db7f7c40a68e106e82ea9f1990a724ae46699761142872dd496ed12591fb`.

## Raw monotonic deadline heap entries (2026-12-22)

Both indexed deadline heaps now store `u64` absolute monotonic timestamps with bounded unit IDs (stored as `usize`, capped at 4,096). They no longer duplicate per-unit raw timestamps as 16-byte `Instant` values; lifecycle queue snapshots also copy the queue timestamps directly. The event loop chooses the minimum timeout in the raw monotonic domain and converts it through the manager's existing anchor only when timerfd needs rearming. Timeout handling compares against a single monotonic sample. Heap entries shrink from 24 bytes to 16 bytes on x86_64, with a maximum 64 KiB reduction across two full 4,096-entry queues.

All workspace tests passed, along with strict all-target Clippy and formatting. The exact-source Artix TCG smoke reached `smoke.target`, confirmed live daemon re-exec state preservation, and shut down cleanly with root read-only, zero managed mounts, and QEMU status 0. QCOW2 integrity passed. No performance comparison or GPU/game test was run; TCG timings are not treated as performance evidence.

Evidence: workspace log, strict Clippy log, format log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `890395f46d459402c09416e73b5c295ed9fcccd5182dcf91cfc00cfe6a3e78b6`.

## Compact path-watch debounce timestamp (2026-12-22)

Path-watch debounce now stores an absolute `u64` monotonic timestamp with `u64::MAX` denoting no prior fire. This replaces the 16-byte `Option<Instant>` with an 8-byte slot. Snapshot and restore retain the existing raw monotonic wire value, and path debounce and graph reload use/copy that value without a per-watch `Instant` conversion.

The full workspace suite, strict all-target Clippy, and `cargo fmt --all --check` passed. The exact-source Artix TCG smoke reached `smoke.target`, confirmed live daemon re-exec preservation, and shut down unforced with root read-only, zero managed mounts, and QEMU status 0. `qemu-img check` found no errors. This change has not been assigned a timing gain; no competitive benchmark or GPU/game test was run.

Evidence: workspace test log, strict Clippy log, format log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `708d0628c709dabbaec4856f3533d6246e33e6ff721663ade8bc68e77e07981d`.

## Compact automount retry timestamp (2026-12-22)

Automount retry state now uses a raw monotonic `u64` with a `u64::MAX` absence sentinel rather than `Option<Instant>`. The event path samples the manager's monotonic clock once for the retry check and for recording a new attempt. Snapshot and re-exec keep the existing absolute timestamp field, and restore validates it before storing the raw value. This removes 8 bytes per active automount watcher and avoids a per-watch timestamp reconstruction.

All workspace tests passed, including zero/absent/max-minus-one sentinel cases, as did strict all-target Clippy and `cargo fmt --all --check`. The exact-source Artix TCG smoke reached `smoke.target`, preserved live daemon-reexec state, and powered off unforced with root read-only, zero managed mounts, and QEMU status 0. `qemu-img check` found no errors. This is a state-size change; no performance comparison or GPU/game test was run.

Evidence: workspace test log, strict Clippy log, format log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `5a001c6ff6cec1aeb93894f65ab9220ea2e0a64119f7161224da55d6a840f4d1`.

## Unified monotonic manager timeouts (2026-12-22)

Manager client deadlines and their B-tree index, shutdown timeout, and timerfd armed state now use absolute monotonic `u64` timestamps. Deadline selection compares raw values directly; the loop converts the selected minimum back to `Instant` only when rearming timerfd. The request handoff writes client deadlines and armed state directly without conversion. The x86_64 client deadline slot drops from 16 to 8 bytes, each client-index tuple from 24 to 16 bytes, and the manager armed/shutdown timestamp slots each by 8 bytes. At the 32-client cap, these fields and index entries save up to 528 bytes without new allocations.

The full workspace suite, strict all-target Clippy, and formatting passed. Exact-source Artix TCG smoke preserved live daemon re-exec state and completed unforced shutdown with root read-only, zero managed mounts, and QEMU status 0. `qemu-img check` found no errors. This validates behavior, not a speed improvement. No competitive benchmark or GPU/game test was run.

Evidence: workspace log, strict Clippy log, format log, smoke JSON, serial log, and QCOW2 overlay, SHA-256 `67037b9fdbd2a4890070d10b814a6da17d942db5ca719f2138daf0ec5004e29d`.

## Raw monotonic process and log-reader timestamps (2026-12-22)

`Process` spawn time and `LogReader` rate-limit refill time now use raw monotonic nanoseconds instead of `Instant`. Handoff records already encoded these timestamps as monotonic nanoseconds; restore validates them and stores the value without reconstructing an `Instant`. On x86_64, the `Service` record is 360 bytes rather than 368, a 32 KiB reduction at the 4,096-unit cap. Each live `Process` allocation and each `LogReader` also saves 8 bytes. The log event path still samples its clock only after a successful nonblocking read.

All 303 workspace tests passed; strict all-target Clippy and formatting passed. Exact-source Artix TCG smoke reached `smoke.target`, emitted `RYNIT_DAEMON_REEXEC_LIVE_STATE_PRESERVED`, and completed clean shutdown with the root read-only and zero managed mounts. QEMU exited 0 and the final linked overlay passed `qemu-img check`. These are correctness checks; no comparative performance claim is made.

Evidence: workspace test log, strict Clippy log, format log, deployment serial trace, smoke serial trace, QCOW2 check, checksum, and linked overlay.

## Raw adaptive-pressure sample timestamp (2026-12-22)

The `Pressure` runtime state replaces its retained `Instant` with the absolute monotonic timestamp already stored by its scheduler snapshot. The field drops from 16 to 8 bytes, and re-exec validates then restores the raw timestamp. `launch_ready` supplies its existing manager-clock mapping to pressure checks, preserving the 100 ms interval without introducing a second clock sample. A unit test checks just-before and exactly-at the interval boundary.

All 303 workspace tests passed, strict all-target Clippy passed, and `cargo fmt --all --check` passed. The exact-source Artix TCG LUKS test ran in adaptive mode, verified PSI reader presence, then preserved active crypt mappings, swap, mounts, service state, and logs through live daemon re-exec. It reached `luks-lab.target`, completed `RYNIT_LUKS_TEST_COMPLETE`, and shut down without forced cleanup, with root read-only, zero managed mounts, and QEMU status 0. The final overlay passed `qemu-img check`. TCG timing is not performance evidence; no comparison or GPU test was run.

Evidence: workspace test log, strict Clippy log, format log, deployment serial trace, adaptive LUKS test trace, QCOW2 check, checksum, and linked overlay.

## Compact process-token state and allocation-free re-exec reconstruction (2026-12-22)

`ProcessTokens` uses its four inline `u64` slots without a separate length byte. Source token zero is invalid (the manager starts at token 3), so zero marks the end of the occupied prefix. `retain` compacts entries and clears unused slots. The token record is 32 bytes rather than 40, and the x86_64 service record is 352 bytes rather than 360. At the maximum graph size of 4,096 units this saves 32 KiB. During re-exec, log and notify IDs are accumulated directly into one contiguous `Vec<ProcessTokens>` rather than per-unit token vectors plus a final copy. A single byte per unit counts log readers and records notify presence as descriptors are inserted, replacing per-token `HashMap` ownership lookups. Append, retain, and length operations scan at most four slots; no speedup is claimed.

The notifier fixture now sends `WATCHDOG=1` every 500 ms while healthy and stops after the deliberate SIGUSR1 test signal. The client measures the event-count increase from a pre-signal baseline, so periodic notifications do not look like duplicate events. The oneshot timer check confirms its marker and empty `Result=` field instead of expecting `is-active` without `RemainAfterExit=`. The workspace passed 356 tests, the `vm-reexec-test` feature suite, strict all-target/all-feature Clippy, formatting, and a release build of both VM test binaries. An exact-source Artix TCG snapshot boot installed those binaries, execed Rynit as PID 1, preserved PID 1 plus simple, notify, and forking service identities across re-exec, delivered notification events, expired the watchdog intentionally, restored the timer deadline, and shut down unforced with root read-only, zero managed mounts, and QEMU status 0. TCG results validate behavior only; no competitive benchmark or GPU/game test was run.

Evidence: workspace test log, VM re-exec feature tests, strict Clippy log, format log, release build, notifier re-exec JSON, notifier re-exec serial trace, QCOW2 integrity check, SHA-256, linked Artix test image, and backing image.

## Stack-formatted numeric child-launch arguments (2026-12-22)

Numeric values passed to storage workers and notification services are now formatted into small stack buffers and passed through borrowed Unix `OsStr` values. This removes the temporary numeric `String` previously created for each argument or environment variable; `std::process::Command` still owns the bytes it needs for process creation. Hexadecimal storage identities use the same fixed-width lowercase representation as before. This is an allocation reduction by construction, not a measured latency improvement.

The workspace passed 358 tests, strict all-target/all-feature Clippy, formatting, and a release build of Rynit plus the VM fixture. Focused tests cover decimal `u128` boundaries and fixed-width hexadecimal output. An exact-source Artix TCG snapshot boot passed the notification-service live re-exec test: PID 1 and service PID/start time stayed unchanged, the expected notification event arrived, shutdown was not forced, root became read-only, no managed mounts remained, and QEMU exited 0. TCG validates behavior only; no competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, release build, VM runner output, VM report, and serial trace.

## Path-watch event copy elision (2026-12-22)

Path activation events no longer clone the full per-watch observation vector before checking paths. The existing check now compares each prior observation with the value it just read and returns whether a `PathChanged` or `PathModified` identity changed, while retaining the existing presence-trigger result. This removes one heap allocation and a vector copy from relevant inotify events; path checks still perform the same metadata reads. No latency improvement is claimed.

The workspace passed 359 tests, strict all-target/all-feature Clippy, formatting, and a release build with the VM re-exec test feature. The focused test checks initial observation, unchanged identity, and disappearance. An exact-source Artix TCG snapshot boot passed the live re-exec path-watch scenario: PID 1 identity stayed stable, Exists, Modified, ExistsGlob, and DirectoryNotEmpty watches all fired after re-exec, shutdown was unforced, root became read-only, no managed mounts remained, and QEMU exited 0. TCG validates behavior only; no competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, release build, VM runner output, VM report, and serial trace.

## Batch wall-clock sampling for service logs (2026-12-22)

A service-log read now samples wall time once and attaches that timestamp to all records emitted from the read. Previously, each record called `SystemTime::now()` independently even though all lines already shared one monotonic read timestamp. Empty EOF events skip the wall-clock read when no partial line remains. This reduces repeated clock sampling on multi-line log reads without changing message ordering or the timestamp format.

The workspace passed 360 tests, strict all-target/all-feature Clippy, and formatting. A focused test verifies records from one read share the supplied wall timestamp. The exact-source Artix TCG persistent logging suite passed both boots, including log time filters, syslog forwarding, writer restart, torn-tail recovery, read-only archive refusal/recovery, ENOSPC recovery, root-filesystem recovery, and clean shutdown. The QCOW2 integrity check passed. TCG results validate behavior, not performance; no competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, release build, suite runner output, first-boot serial trace, second-boot serial trace, QCOW2 check, and test overlay.

## Single activation-token lookup per event (2026-12-22)

The event loop already looks up each activation source to classify the epoll event. It now passes the associated unit index directly to the activation handler instead of making a second source-map lookup to recover it. The handler still validates the token when it obtains mutable access to the source. This removes one redundant hash-table lookup per activation event without changing source-liveness checks.

The workspace passed 360 tests, strict all-target/all-feature Clippy, formatting, and a release build with the VM re-exec test feature. An exact-source Artix TCG path-watch re-exec boot preserved PID 1 identity, fired Exists, Modified, ExistsGlob, and DirectoryNotEmpty triggers, and shut down unforced with root read-only, zero managed mounts, and QEMU status 0. TCG is functional evidence only; no competitive benchmark or GPU/game test was run.

Evidence: workspace tests, strict Clippy, format check, release build, VM report, and serial trace.

## Borrowed CPU-topology overlap check (2026-12-22)

`--jobs=cores` topology validation now checks sibling overlap and marks the covered CPUs in the same pass. The previous implementation first scanned the full 1,024-entry mask for overlap and then scanned it again to add the group; it also copied that array when passed directly to `zip`. The current loop borrows and updates the existing mask once per group and returns immediately on overlap.

The latest full workspace suite passed 360 tests, strict all-target/all-feature Clippy passed, and formatting passed. Topology tests cover disjoint core groups and reject overlapping groups, invalid ranges, and missing topology. This pure validation-loop change needs no VM boot; no timing claim is made.

Evidence: full workspace tests, focused topology tests, strict Clippy, and format check.

## Notification exec-handshake lookup reduction (2026-12-22)

The notification event dispatcher already has the service index from its source-map match. During the child exec handshake, the handler now uses that index directly to inspect the process status instead of looking the same token up again. It still revalidates the notification source after finishing the exec handshake before receiving a packet, preserving the check that the source remains registered.

The workspace passed 360 tests, strict all-target/all-feature Clippy, formatting, and a release build with the VM re-exec test feature. The exact-source Artix TCG notify re-exec test preserved PID 1 and simple/notify/forking service identities, delivered the notification event, observed intentional watchdog expiry, and completed unforced shutdown with root read-only, zero managed mounts, and QEMU status 0. The QCOW2 integrity check passed. TCG is functional evidence only; no speedup or competitive result is claimed.

Evidence: workspace tests, strict Clippy, format check, release build, VM runner output, VM report, serial trace, QCOW2 check, and test overlay.

## Shared launch-time log refill sample (2026-12-22)

Service launch now takes one manager-clock sample for the log-reader refill baseline and passes it to both captured stdout and stderr readers. Ordinary services previously sampled `Instant::now()` twice during setup for these two readers. Sharing one timestamp removes one clock sample and mapping per such launch; each reader retains the same initial 32-token rate limit and one-second refill interval. This is a direct operation-count reduction, not a measured latency claim.

The Rynit library suite passed 237 tests and the manager integration suite passed 49 tests. Strict library-scoped Clippy, workspace formatting, and an optimized `rynit` PID 1 build passed. The full workspace test command did not complete: Cargo attempted the unrelated `pam-session` example, and the Games2-local Zig linker could not satisfy versioned symbols required by the host `libpam`. This is a host-link limitation, not a test failure in the modified launch path. The manager integration suite exercised service launch and logging. No separate VM boot was run for this single clock-sample reduction, and no benchmark or GPU/game test was run.

Evidence: library tests, manager integration tests, strict Clippy, format check, and release build.

## Single source lookup in epoll dispatch (2026-12-22)

The epoll dispatcher previously looked up a source to identify its variant, then performed another lookup for every log event when the log reader was accessed mutably. Dispatch now obtains a mutable source entry once and carries only copied data needed by the handler in a small stack enum. Log reads update the reader and ring during that single lookup. Exec-handshake events read the completion record from that same mutable entry and pass the result to the existing completion path, avoiding its previous second lookup. Notification packets are read while the source is borrowed, then processed after the borrow ends; the notify exec-handshake path still revalidates its notification source after finishing the exec handshake. Cgroup, activation, client, and log-waiter actions retain their existing lifecycle checks. These changes remove one hash-table lookup per log event and per completed exec-handshake event by construction; no measured latency claim is made.

The Rynit library suite passed 237 tests and the manager integration suite passed 49 tests, including log-follow and service lifecycle coverage. Strict Clippy passed for the library and manager integration target, formatting passed, and the optimized `rynit` PID 1 binary built successfully. No separate VM boot was run because the source change is confined to event dispatch already exercised by the manager integration suite. No benchmark or GPU/game test was run.

Evidence: library tests, manager integration tests, strict Clippy, format check, and release build.

## Reused CPU topology input buffer (2026-12-26)

Core-aware job-limit discovery reuses one input string while reading sibling lists and builds the common sysfs path in one string. This avoids repeated per-core-group input allocations and intermediate path buffers. The existing 4,096-byte limit, missing-file fallback, and invalid/overlapping topology checks remain in place. The two focused topology tests passed, as did library-scoped strict Clippy and workspace formatting. This optional configuration path was not benchmarked; no boot-speed improvement is claimed.

## Directional deadline heap repair (2026-12-26)

The indexed deadline heap now repairs only the direction that can have become unordered when a unit deadline is replaced or an entry is removed. Replacing a deadline with the same value needs no repair. This removes the previous unconditional second sift while retaining deadline and unit-ID tie ordering; no latency gain has been measured.

The existing randomized ordered-set comparison exercised 20,000 insertions, replacements, removals, and pops while checking heap positions and ordering at each step. All 237 Rynit library tests and 49 manager integration tests passed, as did strict library/manager Clippy, formatting, and the optimized PID 1 build. The Games2-local Zig linker reported its existing deprecated optimization-setting warning. No VM boot or benchmark was run for this isolated heap change.

## In-place service deadline refresh (2026-12-26)

A service deadline update now replaces an existing entry in the indexed heap directly instead of removing and reinserting it. Deadline cancellation still removes the entry. In particular, watchdog heartbeats avoid a remove/reinsert cycle; deadline ordering and the timer interface are unchanged.

The 237 library tests and 49 existing manager integration tests passed after the change. A new manager integration test sends repeated watchdog heartbeats for longer than the initial timeout, confirms the service remains active, and verifies failure after heartbeats stop. That test, strict library/manager Clippy, and formatting passed. Test temporary files for the new check were placed on Games2. No performance comparison was run.

## Lazy wall-clock sampling for service logs (2026-12-26)

The service log reader now obtains a wall-clock timestamp only when it emits the first record from a read. Fragment-only reads, empty EOF events and fully rate-limited reads no longer sample wall time. Records emitted from the same read still share a timestamp, which is now sampled when the first record is emitted. Log framing, rate limiting, monotonic timestamps and buffer limits are unchanged.

All 238 Rynit library tests, 50 manager integration tests, strict library/manager Clippy and formatting passed. The optimized PID 1 binary built with the existing Zig linker warning about a deprecated optimization setting. A new focused test verifies that partial and discarded reads leave the timestamp unsampled, and that an emitted line samples it. The exact-source Artix TCG overlay passed both persistent-logging boots: time filters, syslog forwarding, torn-tail, read-only archive, ENOSPC and full-root recovery checks, followed by unforced shutdown with root read-only, zero managed mounts and QEMU status 0. The candidate overlay passed `qemu-img check`. These checks establish behavior, not a measured speedup.

Evidence: VM runner, first-boot serial, second-boot serial, installation serial, and candidate overlay.

## Direct metadata comparison for compiled graph sources (2026-12-26)

A compiled graph load now compares decoded file stamps directly with freshly validated metadata instead of constructing a second `Sources` value with an allocated path for every unit file. The comparison retains path identity, ownership, permission, file type, size, inode, device, and timestamp checks. Optional account-file failures retain their previous absent-stamp behavior. Compilation and its transactional recheck still use owned stamps. This removes temporary allocations from cache validation; no boot-time improvement has been measured.

All 239 library tests, 50 manager integration tests, strict library/manager Clippy, formatting, and the optimized PID 1 build passed. Focused coverage checks path identity (including hard-link aliases), changed contents, size bounds, and unsafe permissions. An exact-source Artix TCG overlay passed fresh, stale, and corrupt compiled-graph boots with unforced shutdown, read-only root, zero managed mounts and QEMU status 0; the fresh boot explicitly loaded the compiled graph. The same candidate reached Dinit recovery login. The candidate overlay passed `qemu-img check`. The Zig linker emitted its existing deprecated optimization-setting warning.

Evidence: graph runner, fresh boot, stale boot, corrupt boot, Dinit recovery, and candidate overlay.

## Borrowed compiled-graph source stamps (2026-12-26)

Compiled-graph loading now decodes source stamps one at a time and borrows their path bytes from the bounded cache buffer. It no longer builds the decoded stamp vector or allocates a path for every cached source. The decoder retains the existing wire format, source-count bound, metadata and permission checks, account-file handling, and path comparison semantics; byte-equal paths use a fast check and other paths use the prior `Path` equality. Compilation still uses owned stamps and its transactional input recheck.

Before the final path-equivalence adjustment, all 239 library tests and 50 manager integration tests passed. The final source passed 13 focused cache tests, strict library/manager Clippy, formatting, and an optimized PID 1 build. Focused coverage compares the borrowed decoder with the existing writer, rejects every truncated stamp, checks each stored path and metadata byte, preserves equivalent path spelling, and checks unsafe permissions. The final-source Artix TCG image loaded the fresh cache, fell back from stale and corrupt caches, and completed unforced shutdown with root read-only, zero managed mounts and QEMU status 0 in each case. Its candidate QCOW2 integrity check passed. These checks do not measure a boot-time improvement.

Evidence: VM runner, fresh boot, stale boot, corrupt boot, installation and image check, and candidate overlay.

## Absolute manager timerfd deadlines (2026-12-26)

The manager already stores its next service, reload, IPC, or shutdown deadline in absolute CLOCK_MONOTONIC nanoseconds. It now passes that timestamp directly to timerfd with `TFD_TIMER_ABSTIME`, removing the conversion to `Instant` and the additional current-time sample used to construct a relative timeout on every rearm. No deadline disarms the timer, while a deadline at zero is armed at one nanosecond so it expires rather than disarming. The conversion to the kernel `timespec` stays within signed seconds for the entire `u64` nanosecond range. As with other anchored manager timestamps, calibration between `Instant` and CLOCK_MONOTONIC can introduce a small sampling offset; no timing improvement is claimed.

All 240 library tests, 50 manager integration tests, strict library/manager Clippy and formatting passed. A timerfd test checks future, past, zero and disarmed deadlines. Both the production optimized binary and a `vm-reexec-test` optimized binary built; the Zig linker emitted its existing deprecated optimization-setting warning. An Artix TCG boot of the test-feature binary preserved PID 1 and service identities across re-exec, observed the notification and expected watchdog expiry, and fired the preserved timer; it then shut down unforced with root read-only, zero managed mounts and QEMU status 0. The candidate overlay passed `qemu-img check`.

Evidence: VM runner, serial trace, installation and image check, and candidate overlay.

## Compact service-log severity in event sources (2026-12-26)

Service stdout and stderr readers now store their two possible severities in a one-byte enum instead of a string reference. The severity is converted to the existing `info` or `err` label when emitting a record. Handoff retains the existing 0/1 wire encoding and rejects other values during restoration. On x86_64, the layout check measures `LogReader` and its enclosing `Source` enum at 48 bytes each, down from 64 bytes. This saves 16 bytes per event-source slot in the map without adding per-reader allocation. Actual PID 1 RSS/PSS and speed changes were not measured.

All 241 library tests, 50 manager integration tests, strict library/manager Clippy, and formatting passed. Both production and `vm-reexec-test` optimized binaries built; the Zig linker emitted its existing deprecated optimization-setting warning. The test-feature Artix TCG image preserved live service log readers across PID 1 re-exec and passed both persistent-logging boots, including error filtering, syslog forwarding, torn-tail, read-only archive, ENOSPC and full-root recovery. All three boots shut down unforced with root read-only, zero managed mounts and QEMU status 0. The candidate overlay passed `qemu-img check`.

Evidence: re-exec runner, re-exec serial, logging runner, first logging boot, second logging boot, installation and image check, and candidate overlay.

## Sparse process resource limits (2026-12-26)

A compiled unit now stores process resource limits behind an optional pointer. The field is 8 bytes on x86_64 instead of 72 bytes when no limits are configured; configured units allocate the 72-byte limit data once when their definitions are loaded, and cloning such a unit clones that allocation. The launcher still copies the limits to its existing stack array and adds no allocation per process launch. Both the graph-cache wire encoding and the legacy resource-limit hash used by advisory scheduling fingerprints are preserved. Clearing the last limit releases the allocation. This is a representation change, not an RSS or boot-time measurement.

`ResourceLimits` remains `Clone` but is no longer `Copy`, which is a Rust source-compatibility change for external code using this library type; workspace crates compile with the new representation. All 242 library tests and 50 manager integration tests passed. An unused import was subsequently removed and the focused resource-limit tests, strict library/manager Clippy, formatting, and workspace all-target check passed. Both production and `vm-reexec-test` optimized binaries built with the existing Zig linker warning. The test-feature Artix TCG image passed smoke, including all four configured process-limit checks and live daemon re-execution. A new graph-fixture check verified all four limits on a service loaded from a fresh compiled cache; fresh, stale and corrupt cache boots all passed. All four VM boots shut down unforced with root read-only, zero managed mounts and QEMU status 0. The candidate image passed `qemu-img check`.

Evidence: smoke runner, smoke serial, graph runner, fresh cache serial, stale cache serial, corrupt cache serial, image check, and candidate overlay.

## One-pass early mount detection (2026-12-26)

Early filesystem setup now scans each `/proc/self/mountinfo` snapshot once to mark the seven expected mountpoint/filesystem pairs, rather than rescanning that snapshot separately for each mount. It still refreshes the snapshot after mounting `/dev`, `/proc`, or `/sys`, because an ancestor mount can hide child mounts. Failure to read mountinfo and cgroup fallback behavior are unchanged. This reduces repeated parsing; no boot-time gain has been measured.

The library suite passed 243 tests, including a new mountinfo parser test covering wrong filesystem types, malformed records, all seven pairs and independent refreshed snapshots. The first manager-suite run failed a watchdog fixture: it stopped heartbeats before checking the active state, leaving a timing window under load. The fixture now keeps sending heartbeats until explicitly released, checks the active state after more than one original timeout, then checks failure after heartbeats stop. All 50 manager tests passed after that correction, and the focused watchdog test passed after making its temporary path handling independent of spaces. Strict library/manager Clippy, formatting, and both production and `vm-reexec-test` optimized builds passed. The Zig linker reported its existing deprecated optimization-setting warning.

The exact-source Artix TCG smoke boot verified all seven mountpoint/filesystem pairs, preserved live PID 1 re-exec, and shut down unforced with root read-only, zero managed mounts and QEMU status 0. The VM fixture script passed shell syntax validation, and the candidate overlay passed `qemu-img check`. The boot test exercises the VM's observed mount setup; synthetic coverage verifies parsing across missing and refreshed snapshots.

Evidence: smoke runner, smoke serial, installation and image check, and candidate overlay.

## Single argument stream in rynctl (2026-12-26)

`rynctl` now reads the process arguments once. The first argument still selects the optional migration or gaming helper, and remaining helper arguments are forwarded as raw OS strings. Native commands convert their arguments to UTF-8 during the existing parse instead of starting a second argument iterator. Invalid UTF-8 for native commands now returns exit code 2 with a diagnostic rather than panicking. No IPC protocol, supported options, or helper execution path changed. No latency measurement was made.

All eight `rynctl` unit tests and 50 manager integration tests passed, as did strict CLI/manager Clippy, formatting, and the optimized CLI build. A direct CLI invocation with a non-UTF-8 argument returned code 2 and the expected diagnostic. The Zig linker emitted its existing deprecated optimization-setting warning. This client-only change was tested with the unprivileged user manager; no separate VM boot or performance comparison was run.

## Cgroup setup path and failure cleanup (2026-12-26)

Service cgroup setup now keeps the original `PathBuf` through the setup closure and moves it into the group on success, avoiding the former path clone. A freshly created cgroup is already empty, so setup skips the population read for that case; reused groups still reject a populated cgroup before changing policy. If any later setup step fails, a newly created directory is removed. A reused directory is left intact on failure. These changes reduce work on the fresh service path and avoid stale partial cgroups; no timing improvement is claimed.

All 244 library tests and 50 manager integration tests passed, as did formatting, strict library/manager Clippy, and the optimized production build. The exact-source Artix TCG smoke checked cgroup controls, empty-group reuse, rejection of a populated group, process limits, daemon re-exec, and orderly shutdown. It reached `smoke.target`, shut down unforced with root read-only and zero managed mounts, and QEMU exited 0. The overlay passed `qemu-img check`. These are correctness results, not boot-performance evidence. No competitive benchmark or GPU/game test was run.

Evidence: Rust verification log, smoke report, serial trace, QCOW2 integrity check, image SHA-256, and linked VM overlay.

## Shared supplementary-group policy (2026-12-26)

`Unit` now stores supplementary groups in an immutable shared slice. Empty policies use no allocation, and the field is 16 bytes on x86_64 instead of the 24-byte `Vec`. Cloning a unit or preparing a child launch now increments an `Arc` reference count rather than allocating and copying up to 32 group IDs for every service start or restart. The custom graph-cache encoder retains the legacy vector bytes; a byte-exact test covers populated and empty policies. `Unit.supplementary_groups` is now a public `SupplementaryGroups` wrapper, so Rust callers that assigned a `Vec<u32>` directly must convert with `.into()`.

The library's 246 tests, 50 manager integration tests, all `rynctl` binary tests, and workspace all-target check passed. A focused regression confirms that empty policies allocate nothing and clones share the same Arc slice. Strict library/manager Clippy, formatting, and production plus `vm-reexec-test` release builds passed. The exact-source Artix TCG smoke verified the configured supplementary groups inside a supervised service, the cgroup checks, PID 1 re-exec, and orderly shutdown. It left root read-only and no managed mounts; QEMU exited 0, and `qemu-img check` passed. No allocation or boot-time speedup is claimed from measurement; no competitive benchmark or GPU/game test was run.

Evidence: Rust verification log, smoke report, serial trace, QCOW2 integrity check, image SHA-256, and linked VM overlay.
