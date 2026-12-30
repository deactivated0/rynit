# Unsafe Rust audit checkpoint (2026-12-29)

## Scope

This checkpoint reviewed explicit unsafe sites in the Rust workspace under
`crates/`, including production binaries, compatibility helpers, tests, and
examples. A source inventory found 180 `unsafe {}` blocks and 9 unsafe
function or extern declarations across 32 of 66 Rust files. This count is a
navigation aid; it does not measure risk or prove soundness.

The review concentrated on descriptor ownership and raw syscall calls in the
manager re-exec path, rollback manifest parsing, and adjacent test helpers.
Other unsafe call chains remain subject to ongoing review.

## Changes in this checkpoint

- Replaced the rollback parser's `libc::fstat` calls and manually initialized
  `libc::stat` output with safe `rustix::fs::fstat` calls.
- In manager re-exec, transferred each validated manifest descriptor directly
  into one `OwnedFd`. The manifest rejects duplicate raw descriptor numbers;
  the nearby safety comment records that ownership invariant.
- Replaced test-only `libc::pipe2`, `OwnedFd::from_raw_fd`, `read`, and `write`
  calls with Rustix's safe pipe and I/O APIs.
- Added local safety explanations where Clippy found that a comment was not
  close enough to the unsafe operation for the lint to recognize it.

These changes reduced the inventory from 193 to 180 unsafe blocks. No runtime
speed or boot-time improvement is claimed.

## CPU-affinity follow-up (2026-12-29)

- Replaced the service-launch and topology code's raw `libc` CPU-set
  initialization, mutation, affinity syscalls, and membership checks with
  Rustix's safe `CpuSet` and scheduler-affinity APIs.
- Kept the existing 1,024-bit unit-file mask format. Parsing is bounded by
  both that format and the platform CPU-set capacity; a stale cached mask with
  unsupported bits now returns `InvalidInput` before the child launch closure.
- Added an integration test that starts a service pinned to one CPU and checks
  its effective `Cpus_allowed_list` in `/proc`.

This follow-up reduced the source inventory from 180 to 174 `unsafe {}`
blocks. This is a source-count reduction, not proof of soundness or a
performance improvement.

## Re-exec syscall follow-up (2026-12-29)

- Replaced raw `open`, `memfd_create`, seal operations, and `pread` in the
  sealed handoff path with Rustix APIs. The byte bounds, seal set, explicit
  offsets, short-read rejection, and error behavior remain covered by the
  existing handoff tests.
- Replaced raw `fstat` and zero-initialized `libc::stat` in cgroup descriptor
  identity validation with Rustix `fstat`.
- Removed 13 additional unsafe blocks from the workspace source inventory;
  it now contains 161 `unsafe {}` blocks and 9 unsafe function or extern
  declarations. This remains a partial semantic audit, not a soundness proof.

The exact package test command passed 375 tests with the package's single
test thread. Five further complete 60-test manager runs at 32 threads passed.
Both release profiles, shell completions, command-profile output and exit-code
smoke checks passed. Workspace Clippy passed for all targets with warnings
denied. No performance improvement is claimed.

The full workspace suite passed 427 tests, all-target workspace Clippy passed
with warnings denied, and formatting passed. One earlier 32-thread manager
suite run returned `rynctl: invalid IPC response` after the timed `ExecReload`
case. The isolated test, 16- and 32-copy concurrent runs, the five repeated
manager suites, and the package-mode suite all passed afterward. The original
IPC disconnect still has no recovered packet or confirmed root cause and
remains an open reliability issue.

## Validation

- `cargo fmt --all -- --check` passed.
- Workspace Clippy passed for all targets and all features with both
  `clippy::undocumented_unsafe_blocks` and `unsafe_op_in_unsafe_fn` denied.
  These are now inherited as workspace lint settings by all four Rust crates.
- The serial workspace test suite passed 429 tests with default features.
- The serial all-feature workspace test suite passed 430 tests. It was run
  with `-C profile-generate` because the `pgo-dump` feature needs LLVM's
  profile runtime. A temporary Games2-local linker shim adapted Rust's
  undefined-symbol argument for the bundled Zig driver; the shim and profile
  output are outside the repository.
- The portable optimized workspace release build passed. Zig/lld printed its
  existing warning that linker optimization setting `1` is deprecated and
  ignored.
- The manager fd-exhaustion integration test passed on its own, and the full
  suites include the `ExecReload` failure/deadline regression, which passed.

An initial all-feature test link without profile instrumentation failed before
running tests because `pgo-dump` referenced `__llvm_profile_write_file`. A
profile-instrumented rerun with the linker shim completed successfully. This
was a test-command configuration issue, not a failing Rynit test.

## Limits

These checks verify that unsafe blocks have local safety comments and that
unsafe operations are not implicitly allowed inside unsafe functions. They do
not prove pointer validity, aliasing, lifetime, syscall semantics, or every
cross-function descriptor invariant. The complete semantic unsafe call-chain
review remains open. No VM boot, KVM timing run, GPU test, or game test was
performed for this checkpoint.

## Child reaper `waitid` boundary (2026-12-29)

The reaper uses one raw libc `waitid(P_ALL, ..., WEXITED | WNOHANG | WNOWAIT)`
call to obtain an exited child's PID without consuming its wait status. The
Rustix `WaitIdStatus` wrapper exposes exit and signal status but not `si_pid`,
so it cannot provide the peek operation Rynit needs. `WNOWAIT` keeps the leader
PID pinned while Rynit terminates any remaining process-group or cgroup
descendants; a targeted Rustix wait then consumes the leader's status. Reaping
first would remove that PID-reuse protection. The safety comment at the call
records the buffer, no-event, and single-threaded ordering invariants.

The existing manager regression `reaper_drains_multiple_batches_and_kills_orphaned_descendants`
starts 80 background descendants and checks that all disappear after their
oneshot leader exits. This audit retained the syscall and did not alter runtime
behavior. The test was part of the 431-test workspace run recorded above; no
new test run or performance claim is associated with this documentation pass.

## Artix TCG manager regression follow-up (2026-12-29)

Two earlier Artix package-check attempts under QEMU TCG exposed slow-emulation
fragility: the dependency-list command exceeded its former 10-second client
deadline, and the stable-restart test checked a fixed delay before the service
had recovered. The dependency-list timeout is now 60 seconds, and the restart
test waits for active state plus two restarts with an eight-second upper bound.
The VM harness suite passed 145 tests. A subsequent Artix `makepkg check()`
passed all 375 package tests, including all 60 manager tests, shell-completion
checks, and CLI profile checks. Package creation and installation passed too.
The first enclosing deployment reached its 1,800-second TCG limit while
compiling auxiliary guest fixtures, before emitting `RYNIT_DEPLOY_COMPLETE`.
A rerun with a 3,600-second allowance completed package creation, installation,
and fixture compilation, emitted `RYNIT_DEPLOY_COMPLETE`, shut down QEMU with
status 0, and passed `qemu-img check`. A subsequent smoke boot of the saved
current-source Artix image reached `smoke.target` and the serial login prompt,
then powered off cleanly without a forced shutdown. The full workspace
all-target/all-feature suite passed 430 tests, and strict all-target,
all-feature Clippy passed with warnings denied. TCG is used for functional
validation, not performance evidence. No GPU or game test was run.

## Safe filesystem and process-group queries (2026-12-29)

The VM re-exec test binary now queries `/run` through Rustix
`rustix::fs::statvfs`, replacing the raw libc output pointer and
`MaybeUninit::assume_init` sequence. PID 1's mount-launch path now gets its
process group through Rustix `process::getpgrp`. These replacements remove
three unsafe blocks without adding syscalls or allocations. The source
inventory is now 158 `unsafe {}` blocks, down from 161. The full workspace
all-target suite passed 430 tests; the feature-enabled `rynit` binary suite
passed 5/5. Strict workspace Clippy also passed with all targets and features
enabled and warnings denied. Formatting passed. These checks cover the
changed behavior but do not close the broader semantic unsafe call-chain
audit.

## Safe mount-namespace working-directory change (2026-12-29)

The mount-namespace child now changes its working directory through Rustix
`process::chdir` using the `CStr` prepared before fork. This replaces one raw
`libc::chdir` call and reduces the source inventory from 158 to 157 unsafe
blocks. The call remains in the service child after namespace setup; this does
not change which process receives the working-directory change or claim a
performance improvement.

Formatting, the serial all-target workspace suite (430 tests), and strict
all-target/all-feature Clippy passed. A fresh Artix TCG package build passed
all 375 package tests, shell completion checks, and CLI profile checks. The
installed package passed the Artix namespace scenario for private mounts,
`PrivateTmp=`, `ReadOnlyPaths=`, `WorkingDirectory=`, invalid launch paths, and
mount propagation in both directions. The guest shut down without forcing,
with the root read-only and no managed mounts; QEMU exited 0 and the linked
image passed `qemu-img check`. The report contains the raw artifact locations
and SHA-256 values. TCG timing and the scenario's 30 latency pairs are
functional diagnostics only. No GPU or game test was run.

## VM re-exec test signal handling (2026-12-29)

The VM-only re-exec client now validates service PIDs with Rustix `Pid`, opens
a pidfd and uses `pidfd_send_signal`, and falls back to `kill_process` when
`pidfd_open` fails. This replaces three raw `libc::kill` calls,
removes three unsafe blocks, prevents a `u32` service PID from being silently
truncated to `i32`, and avoids PID reuse after pidfd acquisition. The source
inventory is now 154 unsafe blocks, down from 157. The production PID 1 path
is unchanged.

Tests reject zero and out-of-range PIDs and verify signal delivery to a live
child. All seven `rynit` binary tests with `vm-reexec-test` enabled passed;
strict Clippy for that feature-enabled binary and formatting passed. This is a
test-client safety change, not a PID 1 performance change. No VM was run for
this follow-up.

## Safe child launch policy syscalls (2026-12-29)

The service child setup path now uses Rustix for `setrlimit`, `setsid`, and
`PR_SET_NO_NEW_PRIVS`, replacing the corresponding raw libc calls. The
configured limit order and values are unchanged. A manager integration test
starts a oneshot service with `LimitNOFILE=64:128` and
`NoNewPrivileges=yes`, then checks both values from inside the service.

The serial workspace all-target suite passed 431 tests. Strict Clippy passed
for all workspace targets and features with warnings denied, and formatting
passed. One unrelated `collapsible_if` warning in the `compare-boot` example
was fixed so that the strict all-target check could complete. A fresh current-
source Artix KVM package check passed 376 tests, including 61 manager tests;
the deployed graph verified 126 units and 94 ordering edges. The packaged
system then passed the Rynit PID 1 launch harness in both sync and async
modes, with clean shutdown. [Configuration and results](child-launch-policy-validation-20261229.md)

These are correctness results only. The launch-mode timestamps are functional
diagnostics, and no boot-time improvement is claimed. Raw credential changes,
descriptor flag updates, signal-mask setup, and the post-fork closure's full
semantic audit remain open. No GPU, passthrough, or game test ran.

## Child credential syscall follow-up (2026-12-30)

Child UID and primary GID changes now use Rustix's thread credential calls.
They run in the single-threaded post-fork child. The supplementary-group list
is validated before launch, including cached graph data. One raw `setgroups`
call remains in a documented unsafe helper because the safe Rustix API requires
converting the shared `u32` slice to `Gid` values, which would allocate and copy
on each configured service launch. The shared immutable group storage remains
captured by the child closure.

The host library and manager suites passed (288 and 61 tests). Strict
all-target/all-feature Clippy and formatting passed. The final Artix KVM
package check passed 377 tests, and both sync and async PID 1 launch runs
verified effective credentials and shut down cleanly. This is functional
validation, not a performance result. The semantic audit of the complete
post-fork closure remains open.

## Gaming CPU affinity query (2026-12-30)

The optional gaming helper now reads the current process affinity through
Rustix `sched_getaffinity` and `CpuSet::is_set`, instead of initializing a raw
`libc::cpu_set_t`, calling `sched_getaffinity` through FFI, and querying bits
with `CPU_ISSET`. The helper also reads the system page size through
`rustix::param::page_size` instead of `libc::sysconf(_SC_PAGESIZE)`. The
existing 1,024-bit `CpuMask` representation and validation behavior remain
unchanged; iteration is bounded by both that
representation and Rustix's `CpuSet::MAX_CPU`.

An inventory of tracked Rust files counted 155 unsafe blocks at the source
base and 151 after these changes. The 25 gaming-helper unit tests passed,
including the page-size regression and live-host affinity and topology checks.
Strict gaming-crate Clippy and workspace formatting passed. These checks
validate the queries and build hygiene; they do not measure gaming overhead or
FPS. No VM, GPU, passthrough, or game test was run.

## Peer pidfd output validation (2026-12-30)

The gaming broker now gives `getsockopt(SO_PEERPIDFD)` an initialized `-1`
integer output slot, removing an `assume_init` unsafe block. On success it
first takes ownership of the returned nonnegative descriptor, then checks the
option length; a malformed successful response returns an error and closes the
descriptor instead of leaking it. No uninitialized value is read.

The tracked Rust source inventory fell from 151 to 150 unsafe blocks. All 25
gaming-helper tests passed, including the live kernel peer-pidfd check; strict
crate Clippy, workspace formatting, and `git diff --check` passed. No VM,
GPU, passthrough, game, or performance test ran.

## Analyzer clock-tick query (2026-12-30)

`rynalyze overhead` now obtains `CLK_TCK` through Rustix
`param::clock_ticks_per_second` instead of a raw `libc::sysconf` call. The
existing zero-value error and `u128` conversion guard remain in place. This
removes one unsafe block without changing the reported counter units.

The tracked-source inventory fell from 150 to 149 unsafe blocks. All eight
`rynalyze` binary tests passed; strict workspace all-target/all-feature
Clippy, formatting, and `git diff --check` passed. No VM or performance
measurement was run for this change.
