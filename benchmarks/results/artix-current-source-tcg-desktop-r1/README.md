# Current-source Artix TCG headless desktop readiness

## Result

- Rynit source: checkout `4e30731`.
- Base: the existing Artix TCG desktop image with Labwc and PipeWire support;
  current release binaries and service definitions were staged in a linked
  overlay.
- QEMU 11.1.3 with multi-threaded TCG, 4 vCPUs, and 4096 MiB RAM.
- Rynit booted as PID 1, authenticated a disposable test account through
  PAM/elogind, launched a private D-Bus session and headless Labwc Wayland
  compositor, and reached `RYNIT_DESKTOP_READY`.
- The session exercised PipeWire, WirePlumber, and the polkit agent, logged
  out, and emitted `RYNIT_DESKTOP_TEST_COMPLETE`.
- QEMU exited 0 and `qemu-img check` found no image errors.

| Observation | TCG result |
|---|---:|
| PID 1 manager initialization | 765 ms |
| System target ready | 12,631 ms |
| Serial login prompt | 14,860 ms |
| Authenticated session | 29,476 ms |
| Headless desktop ready | 51,818 ms |
| Desktop manager startup within session | 639 ms |
| Desktop teardown | 76 ms |
| Total sampled desktop process RSS / PSS | 85,788 / 52,958 KiB |
| QEMU exit | 0 |

These are one-run functional diagnostics under TCG. They are not competitive
boot, desktop, or performance measurements. The test does not validate
Quickshell, the user's physical display configuration, GPU acceleration, or
game performance. No GPU, passthrough, or game test was run.

## Artifacts

The linked QCOW2 image, serial traces, and all temporary state are on Games2.
The image is
`/mnt/Games2/rynit/vm/state/rynit-current-source-tcg-desktop-20261230-r1.qcow2`.

| Artifact | SHA-256 |
|---|---|
| Linked QCOW2 image | `c2e0e9a6bec822378303528b8832bf328694ab5afe15d45985b66692e2f2076e` |
| Deployment serial trace | `6ee700a393516fb3f22ed7d8a98289791f226a341d11aecdf3b539a042d536ae` |
| Desktop serial trace | `52aa737f2aef92fac793b47bb1880ecba1d13e84ee8638b165c587ce8218d898` |

KVM remains inaccessible to this account. This test uses only a headless
software Wayland session under TCG and makes no claim about native desktop or
GPU behavior.

## Reproduction

```sh
RYNIT_LAB_ACCEL=tcg TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
RUSTUP_TOOLCHAIN=nightly \
CC=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc \
CXX=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cxx-host-glibc \
AR=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/ar \
RANLIB=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/ranlib \
CARGO_HOME=/mnt/Games2/rynit/vm/state/cargo-home \
CARGO_TARGET_DIR=/mnt/Games2/rynit/vm/state/cargo-target-check \
RUSTFLAGS='-C linker=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc' \
python3 vm/lab.py deploy --linked \
  --base /mnt/Games2/rynit/vm/state/artix-current-workspace-tests-20261229-tcg-desktop.qcow2 \
  --output /mnt/Games2/rynit/vm/state/rynit-current-source-tcg-desktop-20261230-r1.qcow2

RYNIT_LAB_ACCEL=tcg TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
python3 vm/lab.py --timeout 180 test desktop \
  --image /mnt/Games2/rynit/vm/state/rynit-current-source-tcg-desktop-20261230-r1.qcow2
```
