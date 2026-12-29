# Source hardening and optimization pass — 2026-12-29

This pass reviewed early-boot and shutdown mount-table reads. It removed
whole-file buffering from early API mount discovery and bounded the shutdown
mount-list input. It does not claim a boot-time improvement because current
KVM timing is unavailable.

## Change

`linux::early_mounts` used to load all of `/proc/self/mountinfo` into one
`String`, then search for seven early API mount entries. It now scans through
a buffered reader one line at a time and stops when it finds `/dev`, `/proc`,
`/sys`, `/run`, `/dev/pts`, `/dev/shm`, and `/sys/fs/cgroup` with their expected
filesystem types. The path no longer retains the entire mountinfo file.

The scanner still handles refreshed mount state after early mounts can hide
later targets. If reading mountinfo fails before all entries appear, the
existing caller fallback remains unchanged.

Shutdown mount processing now reads at most 4 MiB of `/proc/self/mountinfo`
before sorting paths. If the input is larger, it returns an error before
unmounting anything. The manager logs that root was not remounted read-only
and continues its reboot path. This protects PID 1 from unbounded input
allocation, with a deliberate tradeoff: an extreme mount table can skip
Rynit's orderly unmount pass.

## Evidence and limits

- Four parser tests cover matching, early termination, incomplete-read errors,
  and the shutdown input limit.
- The full workspace `--all-targets` suite passed 399 tests.
- `cargo fmt --all -- --check` passed.
- Strict workspace Clippy passed with `-D warnings`.
- Storage and Cargo output remained on Games2.
- No VM boot timing, allocation count, or RSS comparison was measured.
- `/dev/kvm` is inaccessible to this account, so TCG was not used as a
  performance substitute.
- No GPU, passthrough, or gaming test was run.

The early scanner retains the buffered reader and the largest line scanned.
The shutdown scanner retains at most 4 MiB of mountinfo plus its path index.
The timing and aggregate memory effect still need measurement in the normal
benchmark environment. Keep performance claims tied to later measurements.

## Dependency listing response bound

The `list-dependencies` response limit is 55 KiB. The previous code checked
the accumulated text only after appending a row and then appended a truncation
marker, so a large graph could exceed the documented limit by one row plus
the marker. The manager now removes the row that would leave insufficient
space and includes the marker inside the 55 KiB bound.

A manager integration test reloads a 1,025-unit dependency chain and verifies
that the listing ends with the truncation marker and is no larger than
55 KiB. The focused regression passed; all workspace test targets passed
(including 56 manager integration tests), formatting passed, and strict
workspace Clippy passed. This is a correctness and bounded-output change; no
latency or allocation improvement is claimed. KVM boot timing remains
unavailable because this account cannot access `/dev/kvm`.

## Deadline queue preallocation and reload safety

Each manager now reserves the deadline heap and unit-to-heap index for every
unit before entering the event loop. A service deadline insertion therefore
does not grow either heap during runtime. On a 4,096-unit graph, both queues
request about 144 KiB total on x86-64 for these two arrays; the allocator may
reserve additional capacity. Smaller graphs reserve in proportion to their
unit count.

Graph reload first prepares capacity in both queues. Only after both reserves
succeed does it clear their old indexes and rebuild them against the new graph.
If either reservation fails, the existing deadline entries remain intact and
the reload returns an error. The first full-suite run of this change found a
stale-index bug in the reset path; reset now marks all old slots absent before
resizing, and the regression reinserts deadlines for the same unit IDs.

The queue tests verify stable heap capacity across one insertion per unit,
error handling for impossible capacities, and live-queue preservation when
the second preflight fails. The full workspace suite passes 407 tests,
including 57 manager integration tests; formatting and strict Clippy pass.
This proves the allocation property and reload behavior, not a timing gain.
KVM timing remains unavailable because this account cannot access `/dev/kvm`.

## Fallible manager startup reservations

Manager initialization now uses fallible reservation for its unit-indexed
state and dependency vectors, adaptive boot-duration storage, mask index,
ready heaps, PID and source maps, and the reusable epoll event buffer. The
mask index reserves enough capacity for every graph unit while keeping its
logical length trimmed to the highest masked unit. With the 4,096-unit graph
limit, it requests 512 bytes of mask capacity on x86-64; the allocator may
round that up. Reservation errors propagate through manager startup rather
than relying on infallible capacity constructors for these structures.

During reload, the new mask index is built against the candidate graph before
the current graph is replaced. Deadline queues separately preflight both
capacities before either queue is reset. This reduces avoidable allocation
panics and preserves the current graph and live deadline entries if those
preflight reservations fail. `scheduler::boot_units` and dynamically growing
standard-library maps/sets still have allocations outside this bounded
reservation path; this change is not a complete OOM-proofing claim.

The new impossible-capacity test passed, the mask-index test verifies the
reserved capacity, all 408 workspace tests passed (including 57 manager
integration tests), and strict Clippy and formatting passed. No RSS or
startup-latency comparison has been measured, and no performance improvement
is claimed. Current KVM timing is unavailable because the account cannot
access `/dev/kvm`.

## Fallible scheduler closure and critical-path buffers

The new `scheduler::try_boot_units` returns an error for a missing target,
mismatched dependency-row counts, or out-of-range dependency IDs. It reserves
the selected-unit bit vector and traversal queue with `try_reserve_exact`
before walking the graph. `rank` validates the selected, rank, topology, and
dependent-row dimensions and IDs, then reserves its rank array fallibly. The
existing public `boot_units` signature remains available as a compatibility
wrapper; PID 1 and internal priority paths use the fallible API.

Allocation failures propagate during manager startup, target isolation, and
the pre-commit validation in transactional graph reload. A failed allocation
therefore leaves the active graph unchanged and reports an error rather than
panicking in the selection path.

The regression test covers an out-of-range target, an invalid dependency ID,
and a graph whose unit count no longer matches its dependency rows. The
serial workspace all-target run passed 409 tests: Rynit 358, compatibility 5,
gaming policy 24, and migration 22. Strict all-target Clippy and formatting
passed. A first parallel workspace run failed two manager tests (`EAGAIN`
starting `rynctl` and a missed calendar catch-up marker); the serial manager
rerun and full serial workspace run passed without changing those assertions.
The constrained parallel run is recorded as a test-resource limitation, not
as a passing check. No boot timing or memory improvement has been measured;
KVM remains unavailable to this account.

## Fallible graph construction buffers

The graph loader now reserves the unit vector fallibly before parsing the
selected unit files. Compiled adjacency tables use fallible reservations for
their offset arrays, edge arrays, reverse-index scratch, and row updates.
Graph compilation also reserves its topological order, rank array, dependency
scratch rows, trigger lists, listener list, and ordering-pair buffer before
filling them. `with_enabled_units` and graph rebuilds use the same fallible
path. Reservation failures return through the existing `io::Result` path, so
the manager can reject a candidate graph before replacing the active graph.

The mount-point, crypt-mapping, PID-file, and swap-source indexes are compact
sorted vectors reserved before use. Their binary-search lookups replace the
per-node tree allocations previously used during graph compilation. Duplicate
diagnostics still choose the earliest affected unit in graph order, matching
the previous validation order.

This does not make graph compilation completely allocation-failure-proof.
Account databases still use `BTreeMap` and `BTreeSet`, and parsing unit fields
still creates strings with ordinary standard-library allocation. Those paths
remain candidates for a separate measured and reviewed change.

The full workspace all-target suite passed 410 tests serially, including all
57 manager integration tests and duplicate-index regressions. Strict Clippy
and formatting passed. No boot,
latency, allocation-count, or RSS improvement has been measured; KVM remains
unavailable to this account.

## Fallible re-exec snapshot construction

Manager re-exec now reserves known snapshot sizes through fallible allocation
APIs for lifecycle records, scheduler queues and samples, storage records,
activation watches, accepted-connection queues, request records, log readers,
and descriptor manifests. Descriptor inventory growth checks each additional
reservation. The support check pre-reserves its temporary PID, log, notify,
timer, path, socket, and automount indexes. Re-exec descriptor inheritance
lists also calculate and reserve their full known capacity before filling.

The bounded log-ring snapshot copies record text and removed-unit names through
fallible string reservations. Snapshot-to-ring reconstruction reserves the
known record count before inserting. Re-exec's temporary enabled-unit vector
was removed; it now compares the ordered iterators directly. These changes are
on the explicit re-exec and diagnostic snapshot paths, not the idle event loop.

The full serial workspace all-target suite passed 410 tests (Rynit 359,
compatibility 5, gaming policy 24, migration 22). Strict Rynit Clippy and
formatting passed. This reduces avoidable infallible allocations in the
covered snapshot paths; other standard-library allocations remain elsewhere
in encoding, restore, and manager operations. No boot timing, memory, or
allocation-count improvement has been measured, and the current KVM benchmark
table remains unmeasured. No GPU or gaming benchmark was run.
