# Artix KVM child launch policy validation

## Change under test

Source commit `e3e16ab` replaces the service launch path's raw libc calls for
resource limits, isolated sessions, and `NoNewPrivileges` with Rustix APIs.
The existing regression checks `LimitNOFILE=64:128` and
`NoNewPrivileges=yes` from inside a launched service.

## Package and manager tests

- Guest: Artix Linux x86_64, QEMU/KVM, 4 vCPUs, 4096 MiB, host CPU passthrough.
- Build: current source built and checked in the guest with `makepkg`.
- Package: `rynit 1.0.0-3` plus `rynit-services` and `rynit-tools`.
- Result: 376 Rust tests passed, including all 61 manager integration tests
  and the launch policy regression.
- Deployment verification: 126 units and 94 ordering edges.
- The guest powered off with QEMU status 0; `qemu-img check` reported no
  image errors.

## PID 1 launch test

The packaged system then booted Rynit as PID 1 and passed the launch harness
in both synchronous and asynchronous launch modes. Both reached
`launch-lab.target`, shut down without forcing, remounted the root filesystem
read-only, left zero managed mounts, and exited QEMU with status 0.

The harness reported manager initialization and target readiness of 42 ms and
508 ms in synchronous mode, and 373 ms and 1,100 ms in asynchronous mode.
These values are functional test diagnostics from one run. They are not
competitive boot measurements and do not show that either launch mode is
faster.

The QCOW2 image, package files, serial logs, and JSON run records remain under
the Games2 VM state directory and are not included in Git. The KVM device ACL
was restored to its original permissions after each run. No GPU, passthrough,
or game test ran.
