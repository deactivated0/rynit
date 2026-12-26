# Headless desktop gaming launch integration: r71

## Configuration

- Artix Linux x86_64, KVM, VirtIO, labwc headless Wayland session, PipeWire/WirePlumber and elogind.
- Built and installed the `rynit-gaming` optional package in the disposable guest.
- The root interactive-account setup starts `gaming-control.socket` only for this test. The desktop user enables gaming, selects the performance profile, and starts a probe through `rynctl gaming run`.
- The probe verifies Wayland session variables and socket, its delegated cgroup membership, and live CPU/I/O cgroup weights.

## Results

`python vm/lab.py --timeout 240 test desktop-gaming --image vm/state/artix.gaming-desktop-r71.qcow2` passed. The guest reported `cpu.weight=300`, `io.weight=default 200`, and `wayland=wayland-0` from the unprivileged probe. It then observed that the socket-activated broker exited and that no per-launch cgroup remained. The desktop test completed clean shutdown with QEMU exit status 0.

The test's manager initialization was 790 ms, interactive target readiness 7,348 ms, and headless desktop readiness 24,720 ms. These values are a single functional run and are not a performance comparison. The same image passed its Dinit recovery boot and reached the recovery console with QEMU exit status 0.

## Limits

This is a headless Wayland session and a cgroup probe, not a Steam/Proton or game compatibility test. It does not test contention with real workloads, gaming performance, Radeon power settings, FPS, frame times, input latency, visual output or physical hardware. Native RX 590 testing remains required for GPU-related claims.

## Raw evidence

- Desktop gaming JSON
- Desktop gaming serial
- Dinit recovery JSON
- Dinit recovery serial
- Artix package set
