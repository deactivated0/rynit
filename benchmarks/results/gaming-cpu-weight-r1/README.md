# Gaming CPU-weight contention study, Artix KVM

This 30-pair alternating study compares Rynit's balanced and performance
per-game CPU weights while a CPU-bound sibling cgroup competes. A game-cgroup
process runs three worker processes and measures 120 PBKDF2-HMAC-SHA256 work
frames. One continuous `yes` process runs in a sibling cgroup with weight 100.
The balanced game weight is 100; performance is 600. This is a synthetic CPU
scheduling proxy. It has no game engine, renderer, display, input, audio, or GPU
and cannot establish FPS or physical gaming gains.

## Results

The paired performance-minus-balanced median was **−0.628 ms** for per-run
P99 frame-work latency (95% median-rank interval **−1.531 to −0.225 ms**).
Performance had lower P99 in 21 pairs, higher in 9, and equal in none. The
median per-run P99 was 8.059 ms balanced and 7.698 ms performance. The P95
paired interval crossed zero; the result does not establish a P95 improvement.
See `summary.json` for P50/P95/P99 paired distributions and `samples.json` for
all 60 individual samples. The VM result indicates that the weight policy
changed CPU scheduling under this test's contention; it does not show that a
real game or desktop benefits.

The full Rynit gaming lifecycle suite passed in the same run, including broker
and cgroup cleanup, idle PID 1 samples, OOM containment, and orderly shutdown
(root read-only, zero managed mounts, QEMU status 0). A separate Dinit recovery
boot from the unchanged Artix base image also reached its ready marker and serial
login (QEMU status 0); its machine-readable report and serial log are retained. The benchmark reached the
ready marker after 117.2 seconds. The Artix VM had 4 vCPUs and 4096 MiB, ran
under KVM with host CPU passthrough on an AMD Ryzen 5 3600 host and CachyOS
kernel 7.3.4-1. QEMU was 11.1.3. Host cache and background load were not
controlled. The base image's path and SHA-256, package hash, and script hashes
are in `configuration.json`; the image itself remains in `/tmp` and is not
copied into this evidence bundle.

Two preliminary harness attempts produced no complete paired result: the
first found no guest linker, and the next exposed a race with broker-owned
empty-cgroup cleanup. The successful run uses the Python standard library and
accepts cgroup disappearance only after the benchmark has exited and the
background process has been reaped.

Reproduce with:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-r142 \
  CARGO_TARGET_DIR=/tmp/rynit-gaming-cpu-target \
  python3 vm/lab.py --timeout 300 test gaming \
    --image /tmp/rynit-lab-r142/artix.all-packages-r1.qcow2
```

The raw guest serial transcript contains the complete sample rows and lifecycle
markers. This evidence is an in-VM scheduling study only; physical GPU and game
benchmarks still require native execution or suitable GPU passthrough.
