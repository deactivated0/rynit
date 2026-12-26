# Gaming idle broker lifecycle r1

The Artix KVM guest test now checks that the socket-activated gaming broker exits after launch activity, while its control socket remains enabled and gaming mode is off. The existing suite also runs cgroup profile, affinity, memory-pressure/OOM, cancellation and cleanup checks.

## Setup

- 4 vCPUs, 4096 MiB, q35/KVM with host CPU passthrough, VirtIO storage/network, serial console.
- Disposable image `artix.gaming-idle-r1.qcow2` derives from the current-source binary smoke image `artix.reexec-transport-r1.qcow2`; `image-info.json` records the backing chain.
- Guest tests run in QEMU snapshot mode. Dinit recovery was checked separately on this image. The host init, host bootloader and essential host configuration were not changed.
- Source, lab harness, and image hashes are in `input-hashes.txt`; raw serial logs and JSON reports are included.

## Observed result

The gaming suite reached `RYNIT_GAMING_IDLE_BROKER_ABSENT` and `RYNIT_GAMING_TEST_COMPLETE`, then shut down without a forced kill, with root read-only and zero managed mounts remaining. The separate Dinit recovery test reached its console login and exited QEMU successfully.

The test asserts process and cgroup absence after idle cleanup while the socket remains active. It does **not** measure whole-system idle CPU time or kernel wakeups, validate physical game frame times, or validate RX 590 performance. Physical GPU testing remains open.
