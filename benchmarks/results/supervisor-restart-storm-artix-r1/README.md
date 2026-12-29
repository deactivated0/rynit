# Artix service restart-storm stress

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed in five archived Artix KVM snapshot boots.** Each run loaded eight failing service units, let each exhaust the six-restart budget, and kept issuing manager queries until all units reached `failed`. PID 1 kept the same start identity and descriptor count, and each VM powered off cleanly.

## Configuration

- Artix Linux x86_64, kernel `7.3.8-artix1-1`; `rynit`, `rynit-tools`, and `rynit-services` `0.1.0-66`; `rynit-artix` `0.1.0-21`.
- QEMU/KVM Q35, host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, serial console, and disposable snapshot writes.
- Image: `vm/state/artix-supervision-stress-r1.qcow2`. Its digest is in image-sha256.txt; the image and VM cache are on `$RYNIT_STORAGE`.
- No GPU, passthrough, or game test ran.

## Results

| Snapshot evidence | PID 1 init (ms) | Target ready (ms) | Services reaching six retries | PID 1 identity / FD count | Shutdown |
| --- | ---: | ---: | ---: | --- | --- |
| run 1 | 325 | 977 | 8 of 8 | unchanged | clean, root read-only |
| run 2 | 291 | 713 | 8 of 8 | unchanged | clean, root read-only |
| run 3 | 380 | 1,021 | 8 of 8 | unchanged | clean, root read-only |
| run 5 | 414 | 879 | 8 of 8 | unchanged | clean, root read-only |
| run 6 | 293 | 747 | 8 of 8 | unchanged | clean, root read-only |

Every service exited unsuccessfully through seven launch attempts: one initial attempt and six restarts. Each final state was `failed`, `NRestarts=6`, and reported an exhausted retry budget. The manager answered `list-units --json` throughout the storm and after it settled. That is 48 retries and 56 child launches per run. Each QEMU process exited 0, shutdown was not forced, the root filesystem was read-only, and no managed mounts remained.

The first raw run was produced before the new host marker validator was wired into the restart-policy dispatcher; its guest assertions passed, and its retained serial record was subsequently revalidated with the same strict parser used by the later runs. Runs 2, 3, 5, and 6 completed through the updated host assertion. All five archived records were checked for exactly one complete marker and the expected eight-unit/six-retry values. The VM harness passed 100 tests, including positive and negative parser cases.

One additional guest boot passed the storm and shutdown checks, but the first revision of the repeat script then failed while trying to treat `test_activation()`'s `None` return as JSON. Its raw trace and the captured QEMU result are retained as an uncounted controller attempt; no result from that attempt is included in the table. The repeat script now parses the JSON it captures from stdout and has completed two further boots successfully.

The same image booted through the preserved Dinit recovery entry and reached serial login; the harness stopped QEMU there with status 0, so this is recovery evidence, not Dinit shutdown evidence. The deployment graph check accepted 196 units and 185 ordering edges. The readiness samples describe this test fixture only; they are not boot-performance comparisons.

## Reproduce

From the repository root:

```bash
python3 vm/lab.py --timeout 300 deploy --refresh-fixtures --linked \
  --base vm/state/artix-ipc-peer-auth-r1.qcow2 \
  --output vm/state/artix-supervision-stress-r1.qcow2

python3 vm/lab.py --timeout 120 test restart-policies \
  --image vm/state/artix-supervision-stress-r1.qcow2

python3 benchmarks/results/supervisor-restart-storm-artix-r1/repeat-runs.py

python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-supervision-stress-r1.qcow2
```

The repeat script allocates unused report filenames and preserves each raw serial/JSON result. Check the report with:

```bash
cd benchmarks/results/supervisor-restart-storm-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c image-sha256.txt
```

This closes the restart-storm stress subcase of the reliability/security review. Resource-pressure repetitions, longer fuzz campaigns, malformed-configuration recovery, logging-failure recovery, and shutdown review remain open.
