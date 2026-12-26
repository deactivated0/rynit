# Artix gaming hard memory limits

The Artix KVM test built and installed the current `rynit-gaming` package from this workspace, then exercised profile limits in an isolated guest. The hard limit was read back from each launched process's own cgroup. The final guest reached `gaming-lab.target`, shut its root filesystem down read-only, and powered off normally.

## Configuration

- Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, 12 logical CPUs.
- VM: QEMU 11.1.3 with KVM, host CPU passthrough, 4 vCPUs, 4096 MiB RAM, VirtIO disk.
- Guest: existing Artix packaged image with the current sources rebuilt in the guest; package `rynit-gaming 0.1.0-14`.
- Base image SHA-256: `f0b62017db504f34aea087a410d4c2af0367ae700c010eefb51257d9cd398ab6`.
- Gaming package SHA-256: `63dda69f1b8ee63b21e22696ac077b630e94662600f82577b58d2297d3506927`.
- The base image stayed on Games2 and was used as a read-only backing image. The linked guest image, disposable test overlay, serial logs, and package exports were stored on `/home` with `RYNIT_LAB_STATE=$HOME/.cache/rynit-vm`.

## Verified behavior

- Balanced profile had no hard cap (`memory.max=max`).
- Global performance profile set `1G`; the cgroup reported `1073741824` bytes.
- A per-game latency profile set `640M`; the game cgroup reported `671088640` bytes and used the latency CPU/I/O weights.
- An unknown game ID inherited the global `1G` cap.
- Clearing the global cap with `--memory-max=none` restored `memory.max=max` on the next launch.
- Existing lifecycle checks also passed: launch failure, crash cleanup, detached descendants, sibling isolation, SIGTERM/SIGQUIT cancellation, and SIGKILL guardian recovery.
- A 64 MiB cap contained an intentional allocation failure: the guest kernel logged the Python process's memory-cgroup OOM kill, `memory.events` reported `oom_kill=1`, and the launch returned 137. Rynit and the gaming test continued through cleanup and orderly shutdown.
- The 120-pair disabled-launch microbenchmark in the OOM-instrumented run measured 633,378 ns median added launcher time, 641,666 ns mean, and 738,966 ns P95. This is a `/usr/bin/true` launch measurement, not game startup or frame-time evidence.
- The guest manager reported 13 ms initialization and 199 ms to `gaming-lab.target`; these are test-guest timings, not a competitive boot comparison.
- The same deployed image booted its Dinit recovery entry to serial login successfully (`dinit.json` and `dinit.serial`).

The OOM case validates containment and supervisor recovery for a test process. It does not establish safe limits for a real game's workload. The test does not coordinate with another resource manager, measure FPS or input latency, or validate the Radeon RX 590. Physical GPU benchmarking still requires native hardware access.

## Reproduction

With the same source base image available, set `CARGO_TARGET_DIR` to a writable host directory and run:

```sh
RYNIT_LAB_STATE=/path/to/writable/rynit-vm \
CARGO_TARGET_DIR=/path/to/writable/rynit-target \
python3 vm/lab.py deploy --build-in-guest --with-extras gaming --linked \
  --base vm/state/artix.packaged.qcow2 \
  --output /path/to/writable/rynit-vm/artix.gaming-memorymax.qcow2

RYNIT_LAB_STATE=/path/to/writable/rynit-vm \
python3 vm/lab.py test gaming \
  --image /path/to/writable/rynit-vm/artix.gaming-memorymax.qcow2
```

`test.json`, `deploy.json`, and the complete serial logs are retained beside this report.
