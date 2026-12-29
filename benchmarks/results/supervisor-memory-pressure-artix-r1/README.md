# Artix restart-storm test under memory pressure

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed in three independent Artix KVM snapshot boots.** Each run started the bounded memory-pressure service and eight failing services together. All eight services exhausted their six-restart budgets while PID 1 answered queries; a positive global memory-PSI stall delta was recorded in every run. PID 1 kept its start identity and descriptor count, and shutdown completed cleanly.

## Configuration

- Artix Linux x86_64, kernel `7.3.8-artix1-1`; `rynit`, `rynit-tools`, and `rynit-services` `0.1.0-66`; `rynit-artix` `0.1.0-21`.
- QEMU/KVM Q35, host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, serial console, and disposable snapshot writes.
- The pressure worker reserves and touches 512 MiB; its unit uses cgroup v2 `MemoryHigh=256M`, `MemoryMax=768M`, and `TasksMax=16`. The guest records `/proc/pressure/memory` `some total` before activation and after the restart storm.
- Image: `vm/state/artix-supervision-pressure-r1.qcow2`. Its digest is in image-sha256.txt; image and VM cache remain on `$RYNIT_STORAGE`.
- No GPU, passthrough, or game test ran.

## Results

| Snapshot evidence | PID 1 init (ms) | Target ready (ms) | Memory PSI delta (µs) | Restart budget exhausted | Shutdown |
| --- | ---: | ---: | ---: | --- | --- |
| run 1 | 317 | 735 | 520,102 | 8 of 8 units | clean, root read-only |
| run 2 | 275 | 703 | 156,749 | 8 of 8 units | clean, root read-only |
| run 3 | 253 | 680 | 151,933 | 8 of 8 units | clean, root read-only |

Run 1’s JSON stress fields were reconstructed by applying the same strict parser to its retained serial trace, because that run was captured before the harness began embedding those fields in JSON; its original timing and QEMU status are unchanged. Each failed unit completed seven child launches: one initial attempt and six restarts. The manager returned `list-units --json` queries during and after the failures. All eight ended as `failed` with `NRestarts=6` and the exhausted-budget result. Every test boot reported unchanged PID 1 start identity and file-descriptor count, QEMU status 0, no forced shutdown, a read-only root, and zero managed mounts.

The host VM harness passed 100 tests, including strict marker validation for service count, retry budget, memory-pressure flag, positive PSI delta, and malformed or duplicate records. The separate Dinit recovery boot reached serial login and QEMU exited 0 when the harness stopped there; this is recovery evidence, not a Dinit shutdown measurement. The deployment graph verification accepted 196 units and 185 ordering edges. Timing values above characterize this fixture only and are not performance comparisons.

## Reproduce

From the repository root:

```bash
python3 vm/lab.py --timeout 300 deploy --refresh-fixtures --linked \
  --base vm/state/artix-supervision-stress-r1.qcow2 \
  --output vm/state/artix-supervision-pressure-r1.qcow2

python3 vm/lab.py --timeout 120 test restart-policies \
  --image vm/state/artix-supervision-pressure-r1.qcow2

python3 benchmarks/results/supervisor-memory-pressure-artix-r1/repeat-runs.py

python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-supervision-pressure-r1.qcow2
```

The repeat script stores two additional runs under unused report names. Validate the evidence with:

```bash
cd benchmarks/results/supervisor-memory-pressure-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c image-sha256.txt
```

This closes the bounded memory-pressure repetition subcase for the tested profile. The broader reliability gate still awaits the current longer fuzz campaigns. Malformed reload recovery and forced shutdown cleanup now have separate Artix reports ([reload](../malformed-config-recovery-artix-r1/README.md), [shutdown](../shutdown-timeout-artix-r1/README.md)); persistent logging failure scenarios are covered by the current-source [logging report](../artix-desktop-current-source-r1/README.md#persistent-logging).
