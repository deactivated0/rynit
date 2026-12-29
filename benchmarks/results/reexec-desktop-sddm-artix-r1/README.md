# SDDM desktop PID 1 re-execution

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed in three independent Artix KVM snapshot boots.** Each boot re-executed system PID 1 while SDDM, Xorg, an authenticated Wayland session, and its user services were active. This is functional reliability evidence; it is not a boot-speed comparison.

## Configuration

- Artix Linux x86_64, release/kernel `7.3.8-artix1-1`.
- Packages: `rynit`, `rynit-tools`, and `rynit-services` `0.1.0-66`; `rynit-artix` `0.1.0-21`. See package-sha256.txt.
- QEMU/KVM Q35, host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO disk/network, and an emulated Bochs display. QEMU's display backend remained headless; the Wayland compositor used its headless/Pixman backend.
- Linked image: `vm/state/artix-sddm-reexec-r2.qcow2`. Its hash is recorded in image-sha256.txt. The image and every VM artifact are on `$RYNIT_STORAGE`.
- No GPU gaming benchmark, physical GPU test, or GPU passthrough ran. No game was launched.

## Results

| Snapshot | PID 1 init (ms) | Target ready (ms) | Re-exec marker (ms) | Active system-service processes | Trigger log entries | Shutdown |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 275 | 6,908 | 21,785 | 8 | 1 | clean, root read-only |
| 2 | 175 | 6,894 | 21,767 | 8 | 1 | clean, root read-only |
| 3 | 241 | 7,239 | 20,848 | 8 | 1 | clean, root read-only |

All three QEMU runs exited with status 0, reported no forced shutdown, and left zero managed mounts. `rynalyze verify` accepted 196 units and 185 ordering edges. The three timing samples characterize this fixture only and support no comparative performance claim.

The test checked that PID 1 kept its process start identity; SDDM kept its main PID, start time, and restart count; and Xorg kept its PID and start time. It also checked the user manager, session D-Bus owner, Labwc, PipeWire, and WirePlumber identities. After re-exec, the user session remained active and `wayland-info` could still query the compositor. The system service census retained all eight active service-process identities, including SDDM and the test service. The socket-activated trigger's `RYNIT_DESKTOP_SYSTEM_REEXEC` service log record was readable exactly once after handoff.

A separate boot selected the retained Dinit recovery entry. It emitted `DINIT_RECOVERY_READY`, reached the serial login prompt, and QEMU exited with status 0 after the harness stopped there. This verifies the recovery route; it does not measure Dinit shutdown.

The host VM harness passed 98 tests. The test code includes a bounded failure marker for display-manager errors, readiness parsing for markers sharing the getty prompt line, and a process identity census. The source snapshots and full serial/JSON records are in this directory; SHA256SUMS covers the report files.

## Reproduce

From the repository root:

```bash
python3 vm/lab.py --timeout 300 deploy \
  --refresh-fixtures --vm-reexec-test --linked \
  --base vm/state/artix-sddm-reexec-r1.qcow2 \
  --output vm/state/artix-sddm-reexec-r2.qcow2

python3 vm/lab.py --timeout 180 test display-manager-reexec \
  --image vm/state/artix-sddm-reexec-r2.qcow2

python3 benchmarks/results/reexec-desktop-sddm-artix-r1/repeat-runs.py

python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-sddm-reexec-r2.qcow2
```

The repeat script refuses to overwrite existing traces. Confirm the image and evidence hashes with:

```bash
cd benchmarks/results/reexec-desktop-sddm-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c package-sha256.txt
sha256sum -c image-sha256.txt
```

## Scope

This closes the SDDM-backed re-execution case for the tested Artix package set. It does not validate rendered greeter pixels, real GPU output, physical display input, every desktop manager, or native deployment. Other display stacks and failure states outside the documented re-execution contract remain unverified.
