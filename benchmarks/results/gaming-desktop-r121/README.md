# Current-source Artix gaming session and recovery check (r121)

These functional KVM runs rebuild the Rynit packages in an Artix guest and verify the gaming lifecycle suite plus the optional broker from an authenticated, headless Labwc session. They are not game benchmarks and do not measure FPS, input latency, physical graphics, or boot-time differences with gaming enabled versus disabled.

## Build and test

The source image is the retained Artix desktop image `vm/state/artix.gaming-desktop-r71.qcow2`. Put the lab state on a filesystem with enough free space; kernel extraction needs scratch space for both a raw guest disk and its root partition.

```sh
export RYNIT_LAB_STATE=/path/with/free-space/rynit-vm
python3 vm/lab.py --timeout 1800 deploy \
  --base vm/state/artix.gaming-desktop-r71.qcow2 \
  --output "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2" \
  --build-in-guest --with-extras all
python3 vm/lab.py --timeout 240 test gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2"
python3 vm/lab.py --timeout 240 test desktop-gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2"
python3 vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2"
python3 vm/lab.py --timeout 180 test smoke \
  --image "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2"
```

The VM used KVM, four vCPUs, 4096 MiB RAM, and QEMU 11.1.3 with host CPU passthrough. The exact image, kernel, initramfs, and package hashes/version identifiers are in `configuration.json`.

## Results

- The full `gaming-lab.target` suite passed CPU/I/O/memory policy, requested and denied affinity, physical-core selection, OOM containment, launcher crash, detached descendant, signal cancellation, SIGKILL guardian cleanup, and clean shutdown checks. It reached its target in 59 ms in this single run.
- The desktop test launched a short unprivileged probe through `rynctl gaming run` in a Wayland session. It observed `cpu.weight=300`, `io.weight=default 200`, and `wayland-0` inside the per-game cgroup.
- The broker and `gaming-*` cgroups disappeared before the test's five-second cleanup deadline. The guest fixture now waits for both conditions together; it still fails if either persists past that deadline.
- Desktop target readiness was 401 ms in this one functional boot. This is not a matched performance comparison.
- Dinit recovery reached its console at 3851 ms and exited QEMU cleanly.
- The Rynit smoke boot reached its target in 48 ms, then powered off orderly: root read-only, zero managed mounts remaining, and QEMU exit status 0. These are single-run validation values, not competitive benchmark results.

An earlier test against an older package set was excluded: its `rynit-artix` package was revision 14 while the current source fixture required revision 17. The passing image rebuilt all optional packages and contains `rynit-artix 0.1.0-17` and `rynit-gaming 0.1.0-19`.

No physical GPU was passed through. The run establishes cgroup, desktop-session, cleanup, shutdown, and Dinit-recovery behavior only; it makes no Radeon RX 590 or game-performance claim.

## Raw evidence

- `gaming-lifecycle.serial` and `gaming-lifecycle.json`
- `desktop-gaming.serial` and `desktop-gaming.json`
- `dinit-recovery.serial` and `dinit-recovery.json`
- `rynit-smoke-shutdown.serial` and `rynit-smoke-shutdown.json`
- `configuration.json`
- `SHA256SUMS`
