# Ambient capability inheritance probe

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

On 2026-12-28, an Artix Linux x86_64 guest booted Rynit as PID 1 with
`CAP_CHOWN` in its ambient capability set. Two one-shot service checks ran with
`NoNewPrivileges=yes`:

| Service policy | Expected `CapAmb` | Observed `CapAmb` | Result |
| --- | ---: | ---: | --- |
| No capability directives | `0000000000000001` | `0000000000000001` | Passed |
| `AmbientCapabilities=` | `0000000000000000` | `0000000000000000` | Passed |

The checks read `/proc/self/status` inside each service. The first confirms
that an unconfigured service retains the manager's inherited ambient set. The
second confirms that an explicitly empty ambient policy clears it. The test
guest then shut down without forced cleanup; Rynit reported a read-only root
filesystem and zero managed mounts, and QEMU returned status 0. `qemu-img
check` reported no image errors.

This is a functional security check under QEMU TCG, not a boot-time or
performance result. The VM had 4 vCPUs and 4096 MiB of memory. It used Q35,
VirtIO QCOW2 storage, no network, no display, no audio, and no GPU or
passthrough device. TCG timing is intentionally omitted.

The machine-readable [configuration](configuration.json) pins the Artix base
image, kernel, initramfs, Rynit binaries, and probe source by SHA-256. The
[result](result.json) records the observed capability fields and shutdown
checks. The raw serial trace and disposable overlay remain on Games2 at
`vm/state/ambient-capability-probe-20261228T163531Z-17231/`; they are omitted
from Git under the project's VM artifact policy.

Reproduce from the repository root with the release binaries already built:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 benchmarks/ambient_capability_probe.py \
  --base /mnt/Games2/rynit/vm/state/artix.release.qcow2 \
  --bin-dir target/release
```

See the [capability policy](../../../docs/capabilities.md) for the intended
service behavior and execution order.
