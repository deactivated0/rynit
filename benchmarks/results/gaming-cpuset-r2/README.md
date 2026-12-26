# Conditional cgroup CPU affinity for gaming

`rynctl gaming profile PROFILE [--game ID] --cpus LIST` stores an explicit per-game CPU set. The authenticated broker request carries whether cpuset support is needed. Ordinary launches enable only the controllers used by existing profiles. For a CPU-set launch, Rynit enables cpuset along the required Rynit cgroup path, copies the parent's effective memory-node set, applies CPUs to that launch's per-game cgroup, and verifies the kernel's effective set before starting the workload. No CPU mask is written to a global or sibling cgroup.

## Artix KVM results

Artix built and installed `rynit-gaming 0.1.0-18`. The full gaming suite confirmed that a default balanced launch had no `cpuset.cpus` file in its workload cgroup (`RYNIT_GAMING_CPUSET_UNREQUESTED_DISABLED`). With a per-game CPU 0 profile, both `cpuset.cpus` and `cpuset.cpus.effective` were `0`; `/proc/self/status` reported `Cpus_allowed_list: 0`. A Python child then requested CPUs 0 through 3 using `sched_setaffinity`, but still observed only CPU 0 (`RYNIT_GAMING_CPUSET_CONFINED_AFTER_AFFINITY_CHANGE`). CPU 1023 was rejected and the temporary cgroup was cleaned up. The serial also contains `RYNIT_GAMING_TEST_COMPLETE`.

All other gaming broker, CPU/I/O/memory, OOM, GameMode wrapper, cancellation and cleanup checks passed. Shutdown completed with root read-only, no managed mounts, no forced cleanup, and QEMU exit 0. The same image booted Dinit recovery and reached the console login (`qemu_status=0`). The gaming crate's 16 tests passed, as did the core crate's 64 unit and 29 manager integration tests. Deployment, gaming test and Dinit JSON plus full serial logs are preserved here.

This verifies cgroup enforcement and avoids adding cpuset controller setup to the default gaming launch. It is not a performance result; pinning can lower performance if selected CPUs are unsuitable. Automatic topology selection, live GameMode daemon policy, physical game compatibility, FPS, input latency, and GPU tuning remain unverified. RX 590 measurements require native GPU access; QEMU graphics results are not representative.

## Configuration

The host was an AMD Ryzen 5 3600 with CachyOS kernel `7.3.4-1-cachyos`. QEMU 11.1.3 used KVM, host CPU passthrough, four vCPUs, 4096 MiB RAM, and VirtIO storage/networking. The guest ran Artix Linux x86_64 and kernel `7.3.8-artix1-1`. The previous cpuset image was used read-only as the base. Linked output and disposable overlays were stored in `$HOME/.cache/rynit-vm`; the Games2 backing source was not written. Image and package hashes are in `configuration.json`.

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

The `rynit-gaming-0.1.0-18-x86_64.pkg.tar.zst` package was built inside Artix for this run.
