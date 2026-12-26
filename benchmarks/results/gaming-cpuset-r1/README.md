# Cgroup-enforced gaming CPU affinity

`rynctl gaming profile PROFILE [--game ID] --cpus LIST` stores an explicit per-game CPU set. The gaming broker enables cgroup v2's `cpuset` controller for the delegated launch subtree. Before starting the workload, Rynit copies the parent's effective memory-node set, applies the requested CPUs to the per-game cgroup, and verifies the kernel's effective CPU set matches. The restriction therefore covers descendants and remains in force even if a workload thread requests a broader scheduler affinity.

## Artix KVM results

Artix built and installed `rynit-gaming 0.1.0-17`. The gaming suite set game CPU affinity to CPU 0 and verified both `cpuset.cpus` and `cpuset.cpus.effective` were `0`; `/proc/self/status` also reported `Cpus_allowed_list: 0`. A Python child then requested CPUs 0 through 3 with `sched_setaffinity`; the kernel still reported only CPU 0 as allowed. An unavailable CPU 1023 was rejected and the temporary cgroup was cleaned up. The serial log contains `RYNIT_GAMING_CPUSET_CONFINED_AFTER_AFFINITY_CHANGE`, `RYNIT_GAMING_CPU_AFFINITY_COMPLETE`, `RYNIT_GAMING_UNAVAILABLE_CPU_FAIL_CLOSED`, and `RYNIT_GAMING_TEST_COMPLETE`.

All other gaming broker, CPU/I/O/memory, OOM, GameMode wrapper, cancellation, and cleanup checks passed. Shutdown completed with root read-only, no managed mounts, no forced cleanup, and QEMU exit 0. The same image booted Dinit recovery and reached the console login (`qemu_status=0`). Deployment, gaming test and Dinit JSON plus full serial logs are retained here.

Rust tests passed for CPU-list parsing, cpuset configuration, memory-node ordering, and kernel-mask mismatch fail-closed behavior. The `rynit-gaming` crate passed 15 tests; the `rynit` crate passed 64 unit tests and 29 manager integration tests.

This verifies enforcement and cleanup, not a performance benefit. Pinning can lower performance when selected CPUs are unsuitable. There is no automatic topology policy yet, and the VM test does not validate live Feral GameMode policy, a physical game, FPS, input latency, or GPU tuning. RX 590 measurements require native GPU access; QEMU graphics results are not representative.

## Configuration

The host was an AMD Ryzen 5 3600 with CachyOS kernel `7.3.4-1-cachyos`. QEMU 11.1.3 used KVM, host CPU passthrough, four vCPUs, 4096 MiB RAM, and VirtIO storage/networking. The guest ran Artix Linux x86_64 and kernel `7.3.8-artix1-1`. The prior affinity image was used as a read-only base. Linked output and disposable test overlays were stored in `$HOME/.cache/rynit-vm`; no Games2-backed source was written. Image and package SHA-256 values are in `configuration.json`.

## Reproduction

```sh
export RYNIT_LAB_STATE=/path/to/writable/rynit-vm
python3 vm/lab.py deploy --build-in-guest --with-extras gaming --linked \
  --base /path/to/artix-gaming-base.qcow2 \
  --output "$RYNIT_LAB_STATE/artix.gaming-cpuset.qcow2"
python3 vm/lab.py --timeout 180 test gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-cpuset.qcow2"
python3 vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.gaming-cpuset.qcow2"
```

The `rynit-gaming-0.1.0-17-x86_64.pkg.tar.zst` package was built inside Artix for this run.
