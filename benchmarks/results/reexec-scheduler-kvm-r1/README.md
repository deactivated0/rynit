# Scheduler snapshot Artix KVM check r1

A current-source Rynit binary was built with release debug assertions enabled and deployed into a disposable Artix QCOW2 overlay. This causes the manager to capture and round-trip the scheduler snapshot alongside the lifecycle and descriptor sections during PID 1 event-loop activity.

## Results

- Guest: Artix x86_64, KVM, host CPU passthrough, 4 vCPUs, 4096 MiB RAM.
- Rynit reached `smoke.target`; manager initialization was 11 ms and target readiness 23 ms in the retained run.
- Shutdown completed without forced termination, root remounted read-only, zero managed mounts remained, and QEMU powered off successfully.
- The same overlay booted the Dinit recovery entry and reached its recovery marker in 2,074 ms.
- The base image and host boot configuration were unchanged.

Raw deploy, smoke, and Dinit serial traces and JSON summaries are stored alongside this report. The disposable image stayed at `/tmp/rynit-lab-state/artix-reexec-scheduler-r1.qcow2`; its hash and the binary/source hashes are in `sha256.txt`.

Reproduce with the commands in the [previous KVM report](../reexec-lifecycle-kvm-r1/README.md), substituting `artix-reexec-lifecycle-r2.qcow2` as the base and `artix-reexec-scheduler-r1.qcow2` as the output.

## Limits

This verifies scheduler-state capture and codec round-tripping while PID 1 is running. It does not restore the scheduler or replace PID 1's image. Pending IPC transactions, activation internals, mount-worker state, process/log internals, and complete descriptor transfer remain unimplemented.
