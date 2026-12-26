# Opt-in physical-core gaming placement

Gaming profiles can store `--cpus physical-cores`. At each enabled launch, Rynit reads `thread_siblings_list` for the caller's allowed online CPUs and chooses the lowest allowed logical CPU in each distinct sibling group. It validates the selected set against the caller's current affinity, then applies it to the per-game cgroup. Missing, malformed, overlapping, or unsupported topology fails the launch before creating the game cgroup. Explicit CPU lists remain supported, and no topology-based mask is chosen by default.

## Verification

The Rust tests validate paired-thread selection, partial allowed sibling pairs, overlapping/missing topology rejection, profile persistence, and the live host topology when sysfs is available. On this host the allowed mask was `0-11`; the Ryzen 5 3600 exposed sibling pairs `0,6`, `1,7`, `2,8`, `3,9`, `4,10`, and `5,11`. The resolver selected CPUs `0-5`. This was a read-only resolver test: it did not apply affinity to host processes or change host settings. Raw topology and test output are in `host-topology.txt`.

The Artix KVM package `rynit-gaming 0.1.0-19` passed the full gaming suite. The guest exposes four single-thread groups, so its physical-core selector correctly chose all four CPUs (`RYNIT_GAMING_PHYSICAL_CORE_MASK allowed=[0, 1, 2, 3] selected=[0, 1, 2, 3] expected=[0, 1, 2, 3]`). The run also reconfirmed cpuset stays unused by default, enforced affinity cannot be broadened by a child, invalid CPU rejection, other gaming lifecycle tests, and clean root-read-only shutdown. Dinit recovery passed on the same image.

This is topology selection and lifecycle evidence only. It does not show that one thread per core improves a game's frame times or latency. The VM has no SMT siblings; physical game testing and RX 590 measurements require native GPU access. No host boot entry or init was changed.

## Configuration and reproduction

The host was a Ryzen 5 3600 with CachyOS kernel `7.3.4-1-cachyos`. QEMU 11.1.3 used KVM, host CPU passthrough, four vCPUs, 4096 MiB RAM, and VirtIO storage/networking. The Artix guest ran kernel `7.3.8-artix1-1`. The read-only base, linked output, and disposable test overlays were stored under `$HOME/.cache/rynit-vm`. SHA-256 hashes for the image and package are in `configuration.json`.

```sh
export RYNIT_LAB_STATE=/path/to/writable/rynit-vm
python3 vm/lab.py deploy --build-in-guest --with-extras gaming --linked \
  --base /path/to/artix-gaming-base.qcow2 \
  --output "$RYNIT_LAB_STATE/artix.gaming-topology.qcow2"
python3 vm/lab.py --timeout 180 test gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-topology.qcow2"
python3 vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.gaming-topology.qcow2"
```

The `rynit-gaming-0.1.0-19-x86_64.pkg.tar.zst` package was built in Artix for this run.

## Current-source revalidation

On 2026-12-11 UTC, the current workspace passed `cargo test --workspace --locked` (64 core library tests, 29 manager integration tests, 19 gaming tests, 6 migration tests, 2 compatibility tests, plus all binary and doc-test targets). The Artix guest setup rebuilt and installed the current gaming package from this workspace; the full gaming lifecycle suite passed in a disposable QCOW2 overlay and reached `gaming-lab.target` in 495 ms. The guest shut down with no forced cleanup, root read-only and zero managed mounts. A separate boot of the same read-only base selected the preserved Dinit recovery entry and reached its login (`qemu_status=0`).

A 120-pair direct `/usr/bin/true` versus disabled Rynit launcher measurement in the guest reported 0.649 ms median, 0.816 ms P95, and 0.666 ms mean added launch time. This is process-launch overhead only, not game startup or frame-time evidence. The GameMode composition and missing-wrapper path use a synthetic wrapper; a live GameMode daemon and Radeon RX 590 are not available in this VM. The raw rerun JSON and serial logs are in `current-rerun-*`; source hashes and measured values are recorded in `configuration.json`.
