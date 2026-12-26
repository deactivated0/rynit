# Current-source Artix binary smoke validation

This is a one-pass integration check of current-source Rynit binaries copied into an existing Artix guest, not a pacman package build, re-execution test, or performance comparison. The new sealed-memfd helpers are not invoked by PID 1; safe lifecycle re-execution remains unimplemented.

## Environment

- Disposable Artix QCOW2 guest, 4 vCPUs, 4096 MiB RAM.
- QEMU uses KVM, `-cpu host`, q35, VirtIO disk and networking, serial console.
- The deployment image is a linked QCOW2 derived from `artix.gaming-broker-nonblocking-r145.qcow2` under `/tmp/rynit-lab-r142`; the base image was not changed.
- Each boot test uses QEMU snapshot mode. No host bootloader, init, package database, or essential configuration was changed.
- Hashes for source, binary, base image, and derived image are in `input-hashes.txt`; the QCOW2 backing metadata is in `image-info.json`.

## Results

- Current-source release binaries were built on the host and deployed into the disposable guest; the deployment step completed with QEMU status 0.
- Rynit smoke test reached `smoke.target` at 1769 ms in this single run. Shutdown was not forced; root was read-only and managed mount count was zero.
- Dinit recovery test reached the recovery console login with QEMU status 0.
- Raw deployment, Rynit boot, and Dinit serial logs and machine-readable reports are included.

These timings are a smoke observation from one VM run and must not be compared as a benchmark. The test validates package boot and preservation of the Dinit recovery image, but does not exercise the memfd API at runtime, service-state serialization, descriptor transfer, or `daemon-reexec`.
