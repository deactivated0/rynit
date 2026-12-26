# Gaming idle PID 1 activity r2

This Artix KVM run measures PID 1 scheduler-accounted runtime and context switches with the gaming control socket disabled and enabled, while requiring the socket-activated gaming broker and per-game cgroups to remain absent. It is a single-boot paired diagnostic, not a whole-kernel wakeup trace or game-performance benchmark.

## Method

- 30 pairs, each containing one 1.000-second sample with the socket off and one with it on. Pair order alternated (`off/on`, then `on/off`) to reduce simple time-order bias. The guest starts or stops the socket outside each measurement window, confirms the broker service is inactive, and waits for broker/game cgroup cleanup.
- Reproduction commands were `python3 vm/lab.py --timeout 300 test gaming --image /tmp/rynit-lab-r142/artix.gaming-idle-r2.qcow2` and `python3 vm/lab.py --timeout 90 test dinit --image /tmp/rynit-lab-r142/artix.gaming-idle-r2.qcow2`. The gaming test now has a 150-second minimum timeout even when invoked with the lab's 45-second default; its timeout-policy unit test passes.
- Each sample reads `/proc/1/schedstat` runtime, `/proc/1/status` voluntary and involuntary context-switch counters, and `/proc/1/wchan` before and after the interval. Raw JSONL samples are extracted from the serial trace; `measurement-summary.json` contains paired differences.
- All 60 samples reported zero PID 1 runtime delta, zero voluntary-switch delta, and zero involuntary-switch delta. All 30 paired on-minus-off differences were exactly zero for each counter. `wchan` was `do_epoll_wait` at every sample boundary.
- The full gaming lifecycle suite passed and shut down with root read-only and zero managed mounts. A separate Dinit recovery boot reached its console.

## Environment and limits

Artix x86_64, 4 vCPUs, 4096 MiB, q35/KVM with host CPU passthrough, VirtIO storage/network and serial console. The test image is derived from the all-seven-package image recorded in [the Artix package report](../artix-all-packages-r1/README.md). QEMU applies snapshot mode to tests. The hashes in `input-hashes.txt` identify the guest test, harness, package, and images.

Zero scheduler-accounted runtime/context-switches means PID 1 did not run during these sampled intervals. This does not count interrupt or kernel wakeup tracepoints for other tasks, establish whole-system idle power, or prove zero wakeups under every workload/kernel. Physical RX 590 performance, game frame times, and input latency remain unmeasured.
