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

## Current-source deployment and boot check

The 2026-12-30 checkout (`6b74e03`) was built with the Games2-local Zig
wrapper and deployed to a new linked Artix guest overlay. The guest validated
157 units and 133 ordering edges; `qemu-img check` found no errors. Under
QEMU 11.1.3 TCG, Rynit initialized in 610 ms, reached `smoke.target` in
1,931 ms, reached the console login prompt in 12,374 ms, and reached the
kernel poweroff marker in 35,074 ms. Shutdown was not forced, root was
read-only, no managed mounts remained, and QEMU exited 0.

These are one-run functional diagnostics, not performance results. No GPU
test was run. KVM performance work remains blocked by this account's lack of
access to `/dev/kvm`. [Deployment and smoke report](../benchmarks/results/artix-current-source-deploy-tcg-r1/README.md).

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

## Preallocated mount identity index

The manager's active mount identity table is now a sorted vector keyed by
unit index. Its maximum size is known from the service graph, so startup,
transactional reload, and re-exec restore reserve capacity fallibly before
publishing state. Lookups use binary search; insertion preserves order and
does not allocate while the graph bound holds. Snapshot records are already
ordered, so snapshot construction no longer sorts them again. The previous
`BTreeMap` provided the same ordered iteration but allocated tree nodes as
mounts became active.

The standalone [microbenchmark](../benchmarks/mount-index-microbench.rs) ran
31 interleaved trials on the Ryzen 5 3600 host with Rust 1.101.0, `opt-level=3`,
and `target-cpu=native`. Each trial inserted keys in reverse order and then
performed about 100,000 successful lookups. Median results were:

| Entries | Index | Insert all (ns) | 100k lookups (ns) | Allocations |
|---:|---|---:|---:|---:|
| 8 | BTreeMap | 221 | 442,252 | 1 |
| 8 | Reserved sorted Vec | 200 | 305,721 | 1 |
| 8 | Reserved HashMap | 220 | 835,750 | 1 |
| 32 | BTreeMap | 962 | 670,115 | 5 |
| 32 | Reserved sorted Vec | 872 | 583,761 | 1 |
| 32 | Reserved HashMap | 732 | 894,722 | 1 |
| 128 | BTreeMap | 3,707 | 1,171,609 | 21 |
| 128 | Reserved sorted Vec | 5,050 | 919,780 | 1 |
| 128 | Reserved HashMap | 2,064 | 964,936 | 1 |
| 4,096 | BTreeMap | 99,399 | 3,362,678 | 681 |
| 4,096 | Reserved sorted Vec | 2,751,164 | 1,515,954 | 1 |
| 4,096 | Reserved HashMap | 57,629 | 902,416 | 1 |

The sorted vector improved both operations at 8 and 32 entries in this run.
At 128 entries its bulk insertion was slower than either tree or hash, though
the full insertion pass took about 5 microseconds. At 4,096 entries it took
2.75 ms versus 99 microseconds for the tree and 58 microseconds for the hash,
so the sorted vector has a clear large-graph insertion tradeoff. The hash also
had the fastest large-table lookup. This synthetic benchmark does not model a
VM boot or prove an end-to-end speedup. At the time this 2026-12-29 note was
written, current KVM boot samples were zero; no TCG or GPU performance
measurement was used.

The full locked serial workspace suite passed 412 tests (Rynit 361,
compatibility 5, gaming policy 24, migration 22), including all 57 manager
integration tests. Strict workspace Clippy and formatting passed. These checks
cover correctness and the reserved-capacity invariant; they did not replace an
Artix VM validation at the time this section was written.

**Follow-up, 2026-12-30:** A current-source Artix KVM package check passed 385
tests, including 61 manager integration tests. The test-enabled `reexec-mount`
scenario passed with PID 1 identity, mount identity, and tmpfs data preserved,
then stopped the mount and shut down with a read-only root and no managed mounts.
Its one-run timestamps are functional diagnostics, not boot-performance
measurements. Details are in the [current-source validation report](current-source-artix-validation-20261230.md).

## Bounded shutdown mount cleanup

Shutdown mount processing retains the 4 MiB input limit and root/API-mount
exclusions. It now counts only eligible mount paths, reserves their exact
reference-and-depth table fallibly, and computes each path depth once before
sorting. The previous sort recalculated slash counts inside its comparisons.
One fallibly reserved byte buffer now decodes each escaped path and is reused
for every unmount, removing one infallible allocation and deallocation per
mount. Both the complete path table and the maximum decoded-path capacity are
prepared before the first unmount begins, so reservation errors return before
partial cleanup.

Regressions cover root and API-path filtering, path-prefix boundaries, deepest
first ordering, escaped bytes, decoder-buffer reuse, malformed escapes, and
exact reservation for newline-only input. The serial workspace all-target
suite passed 415 tests (Rynit 364, compatibility 5, gaming policy 24,
migration 22), including all 57 manager integration tests. Strict workspace
Clippy, formatting, and the optimized PID 1 build passed. This is a bounded
allocation and syscall-adjacent CPU cleanup change; no shutdown-latency gain
has been measured. At this note's 2026-12-29 checkpoint, the exact change had
not been validated in an Artix VM because Games2 had 1.8 GiB free against the
deploy runner's 4.5 GiB reserve. The 2026-12-30 current-source Artix package
and Mount re-execution checks passed; see the [validation report](current-source-artix-validation-20261230.md).
Those functional checks make no shutdown-latency claim. No GPU or gaming
benchmark was run.

## Persistent archive accounting and allocation handling

Persistent archive size accounting now uses checked addition. `disk_usage`,
retention vacuum, and size pruning return `InvalidData` if segment lengths
cannot be represented as a `u64`; they do not wrap or panic while computing
the total. Segment discovery uses fallible vector growth under its existing
512-entry directory cap, and log snapshots reserve their reader index from
the validated segment count before opening any readers.

A regression checks ordinary totals and the `u64::MAX + 1` overflow case.
The full locked serial workspace suite passed 416 tests (Rynit 365,
compatibility 5, gaming policy 24, migration 22), including all 57 manager
integration tests. Strict Clippy, formatting, and the optimized PID 1 build
passed. This is accounting and allocation-failure hardening; no log-throughput
or memory improvement has been measured. No Artix VM or GPU test ran.

## Fallible manager command and boot-name snapshots

The no-argument `reset-failed` command now counts failed units, reserves that
exact ID list with the manager's fallible vector helper, and only then starts
mutating service state. If reservation fails, it returns an error before
changing any failed unit. Boot startup and `enable`/`set-default` now copy the
bounded enabled-unit set through an exact fallible vector reservation and
fallible per-name string reservations instead of infallible `collect()` and
`String::clone()` allocations.

The existing restart-storm integration test passed with both targeted and
all-manager runs. The full locked serial workspace all-target suite passed
419 tests, including all 57 manager integration tests. Strict all-target
Clippy, formatting, and `git diff --check` passed. No VM/KVM benchmark was
run, and no boot-time improvement is claimed.

## Shared timer calendar definitions

Timer runtime state no longer clones `TimerSpec.calendar` into a private
`Vec<Calendar>` at construction or restore. It keeps only whether it is
calendar-based; timer events read the rule slice from the manager's immutable
graph. Reload rejects changes to active unit definitions, and a new manager
integration test verifies that changing an active timer's calendar fails
reload until the timer is stopped. This removes one heap allocation and a
calendar-rule copy each time a nonempty calendar timer starts or is restored.

All 13 activation unit tests and the full locked serial workspace all-target
suite passed (420 tests, including 58 manager integration tests). Strict
all-target Clippy and formatting passed, and the optimized `rynit` workspace
build completed. Zig/lld still emits its existing warning that linker
optimization setting `1` is deprecated and ignored. No VM or KVM boot timing
was measured, so no end-to-end speedup is claimed.

## Allocation-free canonical re-exec sorting

The re-exec snapshot builder now uses Rust's in-place unstable slice sorts for
activation watches, request clients and waiters, log readers, scheduler queues,
and scheduler deadlines. Source tokens and request tokens are unique. Scheduler
records use the same canonical keys enforced by snapshot validation, with
unique queue units and unique `(reload, unit)` deadlines. The serialized order
is unchanged, while sort scratch buffers are no longer allocated in PID 1's
handoff preparation path.

The focused re-exec suite passed all 76 tests. The full locked serial workspace
all-target suite passed 419 tests, including all 57 manager integration tests;
strict all-target Clippy and formatting passed. An initial test invocation
placed `TMPDIR` under a symlinked workspace path and failed two path-watch
fixtures that intentionally reject symlink components. Re-running with the
direct Games2 temporary path passed those fixtures and the full suite. No VM,
KVM benchmark, or GPU test was run, and no boot or shutdown timing improvement
is claimed.

## Boot dependency-closure queue width trial

The compiled graph caps at 4,096 units and stores dependency IDs as `u16`. A
candidate changed the boot-closure work queue from `Vec<usize>` to `Vec<u16>`.
That reduces the queue's requested capacity from 32 KiB to 8 KiB at the graph
limit, but it adds ID widening when dequeued.

The paired host microbenchmark compares the original traversal with the
candidate on a two-unit closure in a 64-unit graph, a 4,096-unit chain, and a
4,096-unit wide graph. Each of three independent process runs contains 31
alternating pairs, with 512 traversal calls in each measured sample. In all
three runs the compact queue was slower on the 4,096-unit chain and wide
graphs; all six 95% bootstrap intervals for the paired difference were above
zero. The small-graph differences were only 0–2 ns per call and did not show a
repeatable benefit. The production queue remains `Vec<usize>` because the
measured large-graph latency cost outweighs the bounded memory reduction.

This is a function-level host microbenchmark, not full boot evidence. It does
not establish a system-wide regression or a competing-init comparison. No VM,
KVM, GPU, or gaming test was run.

Method and per-run values: [queue-width microbenchmark report](../benchmarks/results/boot-closure-queue-width-r1/README.md). Reusable benchmark:
[`boot_closure_microbench.rs`](../crates/rynit/examples/boot_closure_microbench.rs).

## Fallible mount-namespace path preparation

`mount_namespace::Setup::new` runs before service launch and prepares the
read-only path components and working directory used by the child. Its outer
path vector and component vectors previously used infallible capacity growth,
and `CString::new` could allocate infallibly. Under allocator failure this
could panic before the service-start error path handled the failure.

The constructor now reserves the bounded outer path vector and each component
vector with `try_reserve_exact`. Its local C-string conversion reserves the
terminator-inclusive byte buffer fallibly, then validates it with
`CString::from_vec_with_nul`; the prepared path bytes and path checks are
unchanged. Two focused tests cover normal byte preservation and rejection of
relative paths and embedded NULs.

Both focused tests passed. The locked serial workspace all-target test run
passed, including all 62 manager integration tests. Strict all-target,
all-feature Clippy, workspace formatting, and `git diff --check` passed with
Games2 build and temporary paths. A subsequent Artix TCG deployment accepted
157 units and 133 ordering edges, then the namespace scenario passed its
read-only, mount isolation, rejection, propagation, and 30-pair functional
checks and shut down cleanly. TCG provides no performance result. No
allocation-failure injection was run, so this hardens a failure path without
claiming verified OOM recovery or a runtime performance gain. [Guest report and
artifact hashes](../benchmarks/results/mount-path-fallible-artix-tcg-r1/README.md)

## Bounded supplementary-group resolution

Named service users inherit their supplementary groups from the trusted
local group database. `AccountResolver::default_groups` previously cloned the
user's full `BTreeSet` and inserted the primary group before enforcing the
32-group limit. A large local membership set therefore caused an avoidable
allocation before rejection.

The resolver now computes the final count first, rejects counts above the
existing limit, and then fallibly reserves one `Vec<u32>`. It copies the
already sorted group IDs and inserts the primary group at its sorted position
when absent. The launched supplementary-group list and its ordering are
unchanged.

The boundary regression passed for an absent primary group at exactly 32
total IDs, a present primary group with 32 database IDs, and a 33-ID result.
The full locked serial workspace all-target suite passed, including 293 Rynit
library tests and 62 manager integration tests. Strict all-target,
all-feature Clippy, workspace formatting, and `git diff --check` passed. No
allocation-failure injection or Artix VM run was performed for this change;
no performance improvement is claimed.

## Fallible environment-file value decoding

Environment files are size-bounded and read through a fallible path, but the
value decoder allocated its output with `String::with_capacity`. A service
start under memory pressure could therefore panic while decoding a value
instead of returning the error already supported by the loader.

The decoder now uses `String::try_reserve_exact` and propagates capacity
failure as `io::Error`. Escaping, quoting, whitespace, and environment-value
semantics are unchanged. The full locked serial workspace all-target suite
passed, including 293 Rynit library tests and 62 manager integration tests.
Strict all-target/all-feature Clippy, formatting, and `git diff --check`
passed. No allocation-failure injection or VM run was performed; no runtime
performance gain is claimed.

## Fallible `/proc/swaps` path decoding

During PID 1 re-execution, swap handoff validation reads the bounded
`/proc/swaps` file and decodes kernel octal escapes in each candidate path.
The decoder used `Vec::with_capacity`, so an allocation failure could panic
instead of returning an error through the validator's existing `io::Result`
path.

The decoded byte buffer now uses `try_reserve_exact` and maps reservation
failure to `io::Error`. Octal parsing, NUL rejection, path construction, and
swap identity checks are unchanged. The full locked serial workspace
all-target suite passed, including 293 Rynit library tests and 62 manager
integration tests. Strict all-target/all-feature Clippy, formatting, and
`git diff --check` passed. Allocation-failure injection and VM testing were
not performed; no runtime performance gain is claimed.

## Fallible redacted unit output

`rynctl cat` can redact inline `Environment=` values before printing unit
text. The argument parser and redaction formatter previously used infallible
collection growth. A memory-pressure failure could therefore abort the
command instead of returning an error through the CLI path.

Argument parsing now reserves each appended character and argument fallibly.
The new `try_redact_inline_environment` API also builds the output and
replacement assignments with fallible reservations. It reserves the input
text length once for the output and only requests more capacity when needed.
`rynctl cat` reports a redaction error and emits no unit text if this process
fails. The existing
public `redact_inline_environment` signature remains available and returns an
empty string if allocation fails. Normal quoting, whitespace, line endings,
and malformed directive redaction remain covered by the existing test. The
full locked serial workspace all-target suite passed, including 293 Rynit
library tests and 62 manager integration tests; strict all-target/all-feature
Clippy, formatting, and `git diff --check` passed. No allocation-failure
injection or CLI fault-injection test was run; no performance gain is claimed.

## Fallible dependency-list traversal

The authenticated `dependencies` control request traverses a graph with a
4,096-unit ceiling and caps its response at 55 KiB. Its visited bitmap,
traversal stack, and output string previously grew through infallible
allocations inside PID 1.

The manager now reserves the two unit-bounded traversal vectors with its
fallible helper and reserves enough string capacity for each row before
formatting it. Reservation failures return an error reply. The same
dependency order, depth cap, and output truncation marker are retained. The
1,025-unit integration regression passed and verified the marker remains
inside the 55 KiB response limit. Strict all-target/all-feature Clippy,
formatting, and `git diff --check` passed. No allocation-failure injection or
runtime performance measurement was performed; no performance gain is
claimed.

## Allocation-free fstab record tokenization

Native fstab conversion previously collected up to seven whitespace-delimited
fields into a temporary `Vec` for every nonempty record. `/etc/fstab` is
parsed during configuration loading, so the repeated temporary allocation
was unnecessary startup work.

The converter now reads the required fields and two optional numeric metadata
fields directly from the iterator, then rejects a third metadata field. This
preserves the previous accepted field count and validation while removing
one allocation per record. All nine fstab unit tests passed, including a new
case that rejects a seventh field. The full locked serial workspace
all-target suite passed, including 293 Rynit library tests and 62 manager
integration tests. Strict all-target/all-feature Clippy, formatting, and
`git diff --check` passed with the final change. No boot-time or parser
latency improvement has been measured.

## Allocation-free crypttab record tokenization

Native crypttab conversion previously collected up to five whitespace fields
into a temporary `Vec` for each record. The record grammar needs three
required fields and permits at most one option field.

The parser now reads those fields directly from the iterator and rejects an
additional token, preserving the prior maximum field count and option
semantics. The invalid-record regression now includes an extra-field case.
All three crypttab tests and strict all-target/all-feature Clippy passed;
formatting and `git diff --check` passed. The full workspace suite is still
pending for the combined fstab and crypttab changes. No runtime performance
gain has been measured.

## Allocation-free CIFS source validation

Mount-unit parsing previously collected each component of a CIFS `//server/share`
source into a temporary vector to validate it. Component validation only
needs a count and a streaming pass.

The parser now checks each component directly from the split iterator, with
the same minimum of two components and rejection of empty, dot, dot-dot, and
control-character components. The existing mount-parser regression passed;
strict all-target/all-feature Clippy, formatting, and `git diff --check`
passed. No performance measurement was performed and no speedup is claimed.

## Allocation-free calendar field tokenization

`Calendar::parse` previously collected date and time split fields into
temporary vectors, and also collected whitespace-separated expression tokens
before enforcing its three-field schedule limit. Timer unit definitions are
parsed during graph loading, so those allocations were unnecessary for a
fixed-shape grammar.

Date and time fields are now read directly from iterators. The expression
parser keeps up to four token references in a stack array (three schedule
fields plus a possible trailing `UTC`) and tracks excess tokens and timezone
errors without allocating a token vector. Existing parsing semantics are
covered by nine calendar tests, with explicit assertions for a valid trailing
UTC marker and an invalid misplaced marker. Strict all-target/all-feature
Clippy, formatting, and `git diff --check` passed. No parser or boot timing
measurement was performed; no speedup is claimed.
