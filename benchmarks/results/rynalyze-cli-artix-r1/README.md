# `rynalyze latency` and `optimize` Artix KVM validation (r1)

The current Rust release binary was installed in a disposable linked QCOW2 overlay derived from the retained Artix gaming r145 image. The guest used four KVM vCPUs, 4 GiB RAM, host CPU passthrough, VirtIO storage/network, and Artix kernel `7.3.8-artix1-1`. Privileged installation and test operations occurred only inside the VM; the host init and boot configuration were not touched.

The Rynit PID 1 `smoke.target` boot ran `rynalyze latency` and `rynalyze optimize` through the live manager IPC socket. Both emitted their completion markers. The latency output reported manager initialization, target readiness, and completed unit start-to-ready intervals. The optimize output walked the measured critical chain and identified `local-fs.service` as the largest interval in this guest run (1114 ms); it made no configuration changes. This is a VM diagnostic observation, not a performance comparison or recommended unit change. The smoke suite then shut down orderly: `shutdown_forced=false`, root read-only, zero managed mounts, and QEMU status 0.

The same image booted the preserved Dinit recovery environment and reached `DINIT_RECOVERY_READY` (QEMU status 0).

## Retained evidence

- `rynalyze-smoke.serial` and `rynalyze-smoke.json`: full Rynit PID 1 smoke trace and harness report.
- `dinit-recovery.serial` and `dinit-recovery.json`: recovery trace and harness report.
- `image-chain.json`: QCOW2 backing-chain metadata. The overlay is 13 MiB allocated; backing images remain in `/tmp/rynit-lab-r142` and `vm/state` and are not copied into this directory.
- `input-hashes.txt`: hashes of source files, the release analyzer binary, and the output overlay.

The serial evidence demonstrates command execution and lifecycle only. It does not measure analyzer overhead, physical desktop readiness, or game performance.
