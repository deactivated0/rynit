# ExecReload failure diagnostic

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

The equivalent focused host Cargo test could not link its build scripts: the
host lacks the C runtime and linker libraries (`libc`, `libgcc_s`, `libm`, and
related libraries). The guest probe above therefore used the available
prebuilt release binaries; it does not replace the Artix package-check test.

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
