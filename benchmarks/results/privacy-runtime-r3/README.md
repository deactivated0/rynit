# Current-source privacy and archive-permission validation

**Result: passed on 2026-12-29.** This is functional privacy evidence under
QEMU TCG. It is not a boot or performance benchmark.

## Scope and environment

Current-source portable Release binaries from commit
`3c8d49fcb121f24da5d30e772b9e1aeb891dab0c` were staged into an Artix Linux
x86_64 guest. QEMU 11.1.3 ran the guest with TCG, four vCPUs, and 4096 MiB of
memory. The test removed the QEMU network backend and network device. Its
12-GiB QCOW2 overlay and all build, Cargo, and temporary files stayed on
Games2. The base image is `artix-rynctl-redact-r2.qcow2`; its backing image is
`artix-execreload-fix-validation-20261228.qcow2`.

The guest enabled the `sys_enter_socket` tracepoint for IPv4 and IPv6. A
loopback connection attempt verified the tracepoint before the trace was
cleared and Rynit started as PID 1.

## Results

- The positive control was recorded. No IPv4 or IPv6 socket creation was
  recorded after the trace reset while Rynit and the selected helpers ran.
- `rynctl cat --redact` replaced the fixture token. `rynctl show` omitted the
  inline environment value, and the token did not appear in the serial trace.
- `CaptureOutput=no` created no PID 1 capture pipes and kept its service output
  out of the ring and archive. Default capture created two pipes and archived
  the captured service output.
- `rynalyze`, the systemctl translator, unprivileged gaming status, and
  migration help completed. PID 1 re-execution preserved the two test service
  PIDs and captured stream.
- `rynlogd` started and archived the captured service output. The test base
  has an existing root-owned, non-writable `/var/lib/rynit` parent with read
  and search bits; its archive remained owner-only. This covers the permission
  boundary fixed in this source revision.
- Rynit shut down with `forced=false`, the root filesystem read-only, zero
  managed mounts remaining, and QEMU status 0. `qemu-img check` found no image
  errors.

The measured TCG values (`manager_init_ms=1018`, `target_ready_ms=1023`) are
functional diagnostics only and must not be compared with KVM or physical boot
times. This run used virtual hardware and did not run a game, GPU test, or GPU
passthrough.

## Reproduction

The release binaries were built with Rust 1.101.0 and the Games2 Zig 0.17.1
wrapper. The runtime scenario was:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 benchmarks/privacy_output.py \
  --base /mnt/Games2/rynit/vm/state/artix-rynctl-redact-r2.qcow2 \
  --bin-dir /mnt/Games2/rynit-goal-work/target/portable/release
```

The source tree, build target, and VM state were all on the Games2 filesystem.
The linked QCOW2 chain, serial logs, and JSON result remain under
`vm/state/privacy-output-zpeu2hu6/` on Games2 and are not included in Git.
Their checksums and the public result summary are in
[`configuration.json`](configuration.json) and [`result.json`](result.json).

## Limits

This observes one offline guest scenario and selected bundled tools. It does
not prove that every service, third-party executable, configured syslog
receiver, or D-Bus client makes no network connections. TCG elapsed times are
not performance measurements.
