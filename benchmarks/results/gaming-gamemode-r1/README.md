# Rynit gaming launch with GameMode composition

`rynctl gaming run --gamemode` now explicitly runs the selected command through
`gamemoderun`. When Rynit gaming is enabled, the wrapper and game remain inside
the selected per-launch Rynit cgroup. When Rynit gaming is disabled, the
wrapper still runs while the game stays in its original cgroup. Rynit writes
only its own cgroup controls; it does not change CPU governor or GPU settings.

## Artix KVM results

The guest package build and install completed, and `rynit-gaming 0.1.0-15`
passed the full existing gaming lifecycle suite plus new explicit GameMode
composition checks. The suite used a fake `gamemoderun` in a disposable test
overlay. It verified argv forwarding, the performance profile's CPU/I/O and
memory cgroup values while wrapped, normal cgroup cleanup, and wrapper
invocation after Rynit gaming was disabled. The serial log contains
`RYNIT_GAMEMODE_CGROUP_COMPOSITION_COMPLETE`,
`RYNIT_GAMEMODE_MISSING_FAIL_CLOSED`,
`RYNIT_GAMEMODE_DISABLED_FORWARD_COMPLETE`, and
`RYNIT_GAMING_TEST_COMPLETE`.

The gaming test shut down with the root filesystem read-only, no managed
mounts, and no forced cleanup. The same deployed image booted its Dinit
recovery entry and reached the serial login (`qemu_status=0`). Deployment,
test, and Dinit JSON plus their complete serial logs are preserved here.

The suite's 120 paired `/usr/bin/true` launches with Rynit gaming disabled
measured 636,409 ns median, 647,922 ns mean, and 768,401 ns P95 added latency
for `rynctl gaming run` versus direct execution. This includes the new argument
parser and does not enable the optional `--gamemode` wrapper. It is a
launch-overhead measurement, not a game performance result.

This validates Rynit's explicit wrapper integration and cgroup lifecycle. It
does not validate a real Feral GameMode installation, its D-Bus policy, GPU
settings, or performance gains. Actual Radeon RX 590 FPS and input-latency
benchmarks require native GPU access; QEMU results are not representative.

## Configuration

The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1-cachyos`; QEMU
11.1.3 ran with KVM, host CPU passthrough, four vCPUs, 4096 MiB RAM, and VirtIO
storage/networking. The Artix guest used kernel `7.3.8-artix1-1`. Exact image
and package hashes are in `configuration.json`. The existing base image was
opened read-only and the linked deployment and disposable overlays were
written to `$HOME/.cache/rynit-vm`. Games2 remained a read-only backing
source and was not modified.

## Reproduction

From the repository root, using an Artix Rynit image with the gaming
dependencies installed:

```sh
export RYNIT_LAB_STATE=/path/to/writable/rynit-vm
python3 vm/lab.py deploy --build-in-guest --with-extras gaming --linked \
  --base /path/to/artix-gaming-base.qcow2 \
  --output "$RYNIT_LAB_STATE/artix.gaming-gamemode.qcow2"
python3 vm/lab.py --timeout 180 test gaming \
  --image "$RYNIT_LAB_STATE/artix.gaming-gamemode.qcow2"
python3 vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.gaming-gamemode.qcow2"
```

The artifact `rynit-gaming-0.1.0-15-x86_64.pkg.tar.zst` is the package built
inside Artix for this run.
