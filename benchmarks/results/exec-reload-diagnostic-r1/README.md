# ExecReload failure diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This disposable Artix TCG run checks whether CPU contention reproduces the
missing `ExecReload exited with status 1` message from the first package check.
It exercises prebuilt Rynit release binaries through the user manager. It does
not run the original Cargo package-check binary and is not a boot or performance
benchmark.

## Result

| Scenario | Expected exit-status message | Timed out | Samples |
| --- | ---: | ---: | ---: |
| Original 500 ms deadline, no added load | 10 | 0 | 10 |
| Original 500 ms deadline, eight CPU burners | 30 | 0 | 30 |
| 5 s deadline, eight CPU burners | 10 | 0 | 10 |

Every reload error left its service active. A separate `ExecReload=/usr/bin/sleep
5` service with `TimeoutStartSec=100ms` returned the expected timeout message.
The user manager exited cleanly and QEMU returned status 0. The old failure did
not reproduce in these 50 `false` reload attempts. This lowers support for
ordinary guest CPU contention as the cause in this fixture, but it cannot
identify the original cause or exclude a rare condition in the original package
check. The original serial output did not preserve `rynctl` stderr.

At the time of this probe, the focused host Cargo test could not link its
build scripts because the host lacked a C toolchain. A later host run used the
Games2 Zig `cc` wrapper as the build-script compiler and Rust linker. That
enabled direct Cargo tests, but these host checks are not Artix package checks
or boot benchmarks.

## Later host-run follow-up

The current-source manager integration suite passed all 54 tests with the
ordinary 5 s non-timeout reload case, both with normal CPU affinity (7.36 s)
and pinned to one CPU (18.35 s). A temporary worktree based on commit
`246024d` restored the historical 500 ms limit only in that reload test; all
54 manager tests passed with normal affinity (7.37 s). In a one-CPU run of
that temporary source, 53 tests passed and the `ExecReload` test passed, while
`waiting_jobs_keep_dependency_counts_across_reload_and_release_soft_failures`
timed out.

The latter test had started a blocking FIFO gate while relying on the default
scheduler to run an independent soft dependency concurrently. Under one-CPU
affinity, the default job limit was one, so the gate occupied the only launch
slot and the soft dependency correctly remained queued. The test now requests
`--jobs 2` explicitly. Its focused one-CPU run and the full 54-test manager
suite then passed under both normal and one-CPU affinity. The assertion was
not removed or relaxed.

These host results confirm a separate test-fixture assumption and further
fail to reproduce the `ExecReload` error. The original Artix trace has since
been located: the command returned status 1, then the assertion that its
stderr contained `ExecReload exited with status 1` failed. The trace did not
include the captured stderr, so it does not establish whether the text was
`ExecReload timed out` or something else. Deadline expiry remains plausible,
not confirmed. A later current-source host run passed all 59 manager tests
with 32 test threads; this is additional non-reproduction evidence, not the
original guest condition. The original root cause remains unconfirmed.

The guest ran under QEMU 11.1.3 TCG with 4 vCPUs and 4096 MiB RAM. The test
created eight `/usr/bin/yes` CPU burners during the loaded cases. Networking,
graphics, and GPU devices were absent. No GPU or game benchmark was run.

The machine-readable outcome is in [result.json](result.json); exact image,
binary and trace hashes are in [configuration.json](configuration.json). The
raw serial logs and disposable QCOW2 overlay remain on Games2 at
`vm/state/reload-failure-probe-20261228T155434Z/` in this worktree; they are
not included in Git.

Reproduce from the repository root with:

```sh
# Point this at a Games2-backed VM state directory.
RYNIT_LAB_STATE=/path/on/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 benchmarks/reload_failure_probe.py \
  --base vm/state/artix.release.qcow2 \
  --bin-dir target/release \
  --no-load 10 --loaded 30 --roomy 10
```
