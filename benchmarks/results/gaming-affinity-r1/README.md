# Explicit gaming CPU affinity

`rynctl gaming profile PROFILE [--game ID] --cpus LIST` now stores an explicit CPU mask in the existing per-user profile. `LIST` accepts comma-separated CPU IDs and ranges (for example `2-5,7`). When Rynit gaming is enabled, the launcher validates that every requested CPU is in the calling session's current allowed affinity before creating its per-game cgroup. It sets the launch process affinity before `exec`; child processes inherit the mask unless they change it themselves. No automatic core selection or global affinity changes are made.

## Results

The Artix KVM guest built and installed `rynit-gaming 0.1.0-16`. Its full gaming test stored CPU 0 for one game ID and launched a probe inside that profile. `/proc/self/status` reported `Cpus_allowed_list: 0`, matching the requested CPU. A request for unavailable CPU 1023 failed before launching `/usr/bin/true`; the test confirmed the temporary cgroup was removed. The serial log contains `RYNIT_GAMING_CPU_AFFINITY_COMPLETE`, `RYNIT_GAMING_UNAVAILABLE_CPU_FAIL_CLOSED`, and `RYNIT_GAMING_TEST_COMPLETE`. The complete existing broker, cgroup, memory/OOM, GameMode-wrapper, cancellation, and cleanup checks also passed. The guest shut down with root read-only, zero managed mounts, no forced cleanup, and QEMU exit 0. The same packaged image booted its Dinit recovery entry and reached its console login (`qemu_status=0`).

Unit tests cover canonical range formatting, duplicate/reversed/out-of-range input rejection, profile parsing and persistence round-trip. `cargo test -p rynit-gaming --locked` passed all 13 tests. `bash -n vm/guest-gaming-test.sh` passed.

This is an application/lifecycle check, not a performance result. Pinning may hurt performance if the selected CPUs are unsuitable. The test does not validate automatic topology selection, a real GameMode daemon, physical games, frame times, input latency, or GPU policies. Radeon RX 590 performance requires native GPU access; QEMU graphics results are not representative.

## Configuration

The host was an AMD Ryzen 5 3600 with CachyOS kernel `7.3.4-1-cachyos`. QEMU 11.1.3 used KVM, host CPU passthrough, four vCPUs, 4096 MiB RAM, and VirtIO storage/networking. The guest was Artix Linux x86_64 with kernel `7.3.8-artix1-1`. The read-only base was the prior gaming/GameMode image. Linked output and disposable test overlays were stored under `$HOME/.cache/rynit-vm`; the Games2 backing source was not written. Image and package SHA-256 values are recorded in `configuration.json`.

## Reproduction

```sh
export RYNIT_LAB_STATE=/path/to/writable/rynit-vm
python3 vm/lab.py deploy --build-in-guest --with-extras gaming --linked \
  --base /path/to/artix-gaming-base.qcow2 \
  --output "$RYNIT_LAB_STATE/artix.gaming-affinity.qcow2"
python3 vm/lab.py --timeout 180 test gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-affinity.qcow2"
python3 vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.gaming-affinity.qcow2"
```

The `rynit-gaming-0.1.0-16-x86_64.pkg.tar.zst` package was built inside Artix for this run. Full deployment, test, and Dinit JSON reports and serial logs are included.
