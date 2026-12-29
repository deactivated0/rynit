# Debug descriptor audit in Artix KVM (r123)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This run builds the Rynit core with Rust release debug assertions enabled and installs it into a disposable Artix QCOW2 overlay. It exercises the current descriptor inventory audit during live manager event-loop work. It is evidence that the traversed descriptors remained consistent on these paths; it does not implement or validate a PID 1 re-exec handoff.

## Results

| Test | Result | Relevant measurement |
| --- | --- | --- |
| Package/deployment boot | Passed | 153.952 s including guest package build and installation; orderly poweroff |
| Activation target | Passed | Manager init 23 ms; target ready 48 ms; orderly shutdown, root read-only, no managed mounts left |
| Headless desktop session | Passed | Manager init 20 ms; desktop ready 4,914 ms; teardown 4.85 ms; QEMU status 0 |
| Dinit recovery | Passed | Login prompt reached at 3,662 ms; QEMU status 0 |

The desktop fixture used labwc, D-Bus, PipeWire, WirePlumber, and a polkit agent in a headless VM. This is a service/session integration result, not an FPS, frame-time, or physical GPU benchmark. It does not establish native Radeon gaming performance.

## Limits

The audit checks the current in-memory descriptor inventory in debug builds. The image does not contain a lifecycle snapshot, sealed-memfd handoff, descriptor transfer, or `execve` re-execution path. Coverage here is not exhaustive for system-manager cgroups, mount workers, crypt, swap, or autofs. Dinit recovery was independently confirmed on the same image. No host init, bootloader, or essential host configuration was changed.

## Artifacts

The JSON result files and serial logs alongside this report are the direct QEMU harness outputs. Deployment used `artix.abort-release-r122.qcow2` as the base, and wrote the disposable image to `artix.debug-audit-r123.qcow2` under the VM cache. The package build occurred in the guest.
