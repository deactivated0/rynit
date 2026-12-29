# Current-source offline privacy and logging validation

**Result: passed on 2026-12-29.** This is a functional privacy check in an
Artix guest using QEMU TCG. It is not a boot-speed, game, or GPU benchmark.

## Setup

The portable release workspace was built from source commit
`f2a4a6aaa4badf658499690a7a0fd9a5dc2776c5` with Rust 1.101.0 and the
Games2-local Zig 0.17.1 wrapper. QEMU 11.1.3 ran an Artix Linux x86_64 guest
with four virtual CPUs and 4 GiB of RAM. The test removed the network backend
and network device. The base and backing images, runner, guest script, and all
eight staged executable hashes are listed in [configuration.json](configuration.json).

The guest enabled the IPv4 and IPv6 `sys_enter_socket` tracepoint, verified it
with a positive-control socket attempt, cleared the trace, and then started
Rynit. The scenario exercised the manager and selected bundled helpers with
no network device attached.

The portable release build completed successfully. The local Zig/lld wrapper
printed its existing warning that linker optimization setting `1` is
deprecated and ignored.

## Result

- The positive control appeared in the trace. No IPv4 or IPv6 socket creation
  appeared after the trace was cleared and Rynit started.
- `rynctl cat --redact` hid the fixture secret, and `rynctl show` did not print
  the inline environment value.
- `CaptureOutput=no` created no capture pipes. The default capture policy
  created two pipes and preserved the service output in the log archive.
- PID 1 re-execution preserved the test services. `rynalyze`, the optional
  systemctl translator, gaming status, and migration help completed.
- `rynlogd` archived the captured service output.
- Shutdown was orderly: `forced=false`, root read-only, zero managed mounts
  remaining, QEMU exit status 0. `qemu-img check` found no image errors.

The test marker recorded manager initialization at 1,059 ms and target
readiness at 1,064 ms under TCG. These are functional diagnostics only and
must not be compared with KVM or physical boot times.

## Reproduction

Keep all VM state and temporary files on Games2. Build current portable
release binaries with the local Zig wrapper, then run:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state \
RYNIT_LAB_ACCEL=tcg \
TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
python3 benchmarks/privacy_output.py \
  --base /mnt/Games2/rynit/vm/state/artix-rynctl-redact-r2.qcow2 \
  --bin-dir target/portable/release
```

The serial traces and disposable overlay remain in
`/mnt/Games2/rynit/vm/state/privacy-output-76gxhl4m/`; their hashes are in
the [machine-readable result](result.json) and [configuration record](configuration.json).
Raw files and VM images are not committed.

## Limits

This observes one offline guest scenario and the bundled tools exercised by
that test. It does not prove that every configured service, third-party
executable, optional syslog receiver, or D-Bus client makes no network
connections. No GPU, passthrough, game, or FPS test ran.
