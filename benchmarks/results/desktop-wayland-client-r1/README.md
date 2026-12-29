# Artix headless desktop and Wayland client

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Verified

The Rynit test image reached the authenticated Labwc session, started `wayland-info` as a user-managed one-shot service, and read the `wl_compositor`, `xdg_wm_base`, and `wl_output` interfaces. The test also exercised `rynctl edit`, `daemon-reload`, user service status, PipeWire, WirePlumber, the polkit agent, and clean user-manager shutdown.

The exact saved image then booted Dinit to `DINIT_RECOVERY_READY`. Both QEMU runs exited with status 0. The image used the existing Rynit, Dinit, and Artix guest setup. It did not modify the physical host.

## One-run measurements

The guest ran with 4 vCPUs and 4096 MiB under QEMU/KVM. Labwc used its headless backend and the pixman renderer. This was a functional smoke test with one Rynit run and one Dinit recovery run.

| Rynit observation | Value |
| --- | ---: |
| PID 1 initialization reported by the guest | 2,085 ms |
| Interactive target readiness reported by the guest | 11,551 ms |
| Serial login prompt observed by the harness | 14,005 ms |
| Desktop readiness marker observed by the harness | 38,992 ms |
| Desktop processes, aggregate RSS | 68,556 KiB |
| Desktop processes, aggregate PSS | 46,337 KiB |
| Desktop process threads | 18 |

The desktop time includes interactive authentication and test probes. These observations are not competitive benchmark results and do not establish a speed advantage over Dinit or another init.

## Snapshot-chain diagnostic

The saved test image inherits a 35-layer qcow2 backing chain. A temporary one-layer copy in RAM booted the same guest contents with guest-reported PID 1 initialization of 24 ms, target readiness of 395 ms, and a desktop-ready marker at 4,877 ms. A temporary two-layer rebase reported 39 ms, 3,001 ms, and 11,038 ms respectively.

These were single runs. The experiments also changed image placement and cache state, so they point to snapshot and storage layout as a substantial source of delay without isolating its exact share. Repeat paired measurements on the same storage medium before using these values as a performance claim. The one-layer image occupied 3.96 GB in RAM and was not copied to the nearly full Games2 filesystem.

## Limits found

- The VM did not contain the Quickshell executable. Its packaged user unit was validated, but Quickshell itself did not run.
- PipeWire logged that the RealtimeKit D-Bus service was absent and selected its fallback scheduling values.
- The Wayland session used software rendering. No GPU gaming test, physical GPU benchmark, or GPU passthrough was performed.
- This is a feature-gated test image. Its qcow2 overlays depend on the other overlay files in this directory and the existing `vm/state/artix.sddm.r10.qcow2` chain. It is not a standalone installer image.

## Reproduction

Run from the repository root. The included lab state contains the matching kernel and initramfs used by `vm/lab.py`.

```bash
export RYNIT_LAB_STATE=benchmarks/results/desktop-wayland-client-r1/lab-state
vm/lab.py --timeout 180 test desktop \
  --image benchmarks/results/desktop-wayland-client-r1/artix-desktop-final.qcow2
vm/lab.py --timeout 120 test dinit \
  --image benchmarks/results/desktop-wayland-client-r1/artix-desktop-final.qcow2
```

The guest test writes raw serial logs and JSON reports to `lab-state/`. `artix-desktop-final.qcow2` and its parent overlays are stored in this result directory. The older `parser-interleaving-before-fix` trace records the harness failure that led to the marker-framing fix. The host parser now recovers the report from that trace, and the updated guest prints the graph marker and JSON together.

The same-line login readiness regression and desktop report parser tests passed with:

```bash
PYTHONPATH=vm python3 -m unittest \
  vm.test_lab.BootReadinessTests vm.test_lab.DesktopResourcesTests -v
```

The complete Python VM harness passed all 65 tests. `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, shell syntax validation, and Python bytecode compilation also passed for this revision.

## Package inputs

The guest used the test packages in `packaging/artifacts/2026-12-15-reexec-desktop-r1`.

| Package | SHA-256 |
| --- | --- |
| `rynit-0.1.0-61-x86_64.pkg.tar.zst` | `02194b679685a27974bbc21a0a86d6ed4448ee1c68ae87c2c72b6a86754f8cce` |
| `rynit-artix-0.1.0-20-x86_64.pkg.tar.zst` | `323c249f3f9478d5ab2f9fe6ce26f0866d4efdfc804c4a21d020a223ab058972` |
| `rynit-services-0.1.0-61-x86_64.pkg.tar.zst` | `8c42b92ed96e6388ff36f6a38a8c8a45b51a1035e9e9f40a83e4032ac43a0e7d` |
| `rynit-tools-0.1.0-61-x86_64.pkg.tar.zst` | `d36e51a9a6d8605cbac3a4d5278a33d4ebd978284d842e46b0567ecb637ec169` |
