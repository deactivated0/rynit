# Real GameMode D-Bus integration in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed as a functional integration check. This is not a game or performance benchmark.**

On 2026-12-17, an isolated Artix guest installed the real `gamemode` package and used its session D-Bus daemon with the Rynit gaming launcher. The daemon reported a Rynit-launched probe as registered while it was alive, then returned to inactive after the probe exited. Rynit applied the expected per-launch CPU weight and removed its broker and launch cgroup during cleanup. Rynit then shut down cleanly, and the same disposable disk overlay booted Dinit through its recovery login.

The probe was a held Bash process, not a game. The guest set `apply_gpu_optimisations=0`; the upstream daemon feature self-test was not run because it exercises GPU-related checks. No GPU test, passthrough, frame-time measurement, or physical gaming test was performed.

## Configuration

- Host CPU: AMD Ryzen 5 3600; host kernel: CachyOS `7.3.4-1-cachyos`.
- QEMU `11.1.3`, `q35,accel=kvm`, `-cpu host`, four vCPUs and 4 GiB RAM.
- VirtIO QCOW2 storage with `cache=none`; VirtIO networking with QEMU user networking used only by the guest to install packages.
- Guest: Artix Linux `7.3.8-artix1-1`; Rynit core `0.1.0-61`; `rynit-gaming 0.1.0-23`; Feral GameMode `1.8.2-3`; `libinih 62-2`.
- Guest GameMode settings disabled GPU optimization, iGPU power changes, core pinning/parking and soft real-time priority. `renice=0` and `ioprio=7` were used.
- The tested QCOW2 image and gaming package SHA-256 values, runner settings, and exact VM cache paths are in `config.json`. All VM state, temporary files, Cargo caches and build outputs for this run were on the Games2 filesystem.

## Observed results

| Check | Result |
| --- | --- |
| Guest setup, signed package installation and unit verification | Passed; 150 units and 122 ordering edges verified |
| Real session D-Bus daemon activation | Passed; GameMode `1.8.2-3` initially reported inactive |
| Rynit launch cgroup | Passed; probe observed with `cpu.weight=300` |
| Real GameMode client registration | Passed; daemon reported the probe PID as registered |
| Post-exit cleanup | Passed; GameMode returned to inactive, gaming broker and launch cgroup were absent |
| Rynit shutdown | QEMU exit 0; not forced; root read-only; zero managed mounts |
| Dinit recovery | QEMU exit 0; recovery marker and serial login reached on the same disposable overlay |

Rynit manager initialization was 759 ms and `gamemode-lab.target` readiness was 1,993 ms in this one functional boot. Dinit reached the recovery login in 21,880 ms from its QEMU launch. These are separate functional readiness observations, not a matched boot comparison and not evidence that either init system is faster.

## Reproduction

From the repository root, with QEMU/KVM available:

```sh
CARGO_HOME=$RYNIT_WORKSPACE/vm/state/cargo-home \
CARGO_TARGET_DIR=$RYNIT_WORKSPACE/target \
PYTHONPATH=vm python3 vm/lab.py --timeout 300 test gamemode \
  --image vm/state/artix.gamemode-integration-r1.qcow2
```

The test creates a disposable overlay under `vm/state`, installs GameMode inside the guest, runs the D-Bus and lifecycle assertions, boots Dinit recovery from the same overlay, and removes the overlay after both boots pass. Failed test artifacts are retained for diagnosis. The harness test suite also passed: 69 tests, including readiness markers printed on an unterminated login-prompt line.

## Evidence and limits

- Rynit guest serial trace and runner JSON
- Package setup trace and runner JSON
- Dinit recovery trace and runner JSON
- Run configuration and image/package hashes
- SHA-256 manifest

This validates real GameMode D-Bus activation and client registration together with Rynit's cgroup lifecycle. It does not validate GameMode CPU/GPU policy effects, the Radeon RX 590, real game compatibility, FPS, frame pacing, input latency, or any gaming performance claim.
