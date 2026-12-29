# Matched Rynit and systemd measurements on Arch Linux KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Both variants boot the same standalone Arch Linux root disk, with the same
Linux `7.3.6-artix1-1` kernel, initramfs and kernel modules copied from the
Artix lab. They use four host-passthrough vCPUs, 4 GiB RAM and disposable
VirtIO writes. Rynit `0.1.0-19` comes from the packaged Artix build. systemd
`262.2-1` and the workload commands come from the signed Arch Linux
`2026.12.01` bootstrap. This keeps the userspace identical across the two
variants. Earlier Dinit, s6, OpenRC and runit series used Artix userspace and
are separate comparisons. The Artix provisioning guest boots from a
disposable snapshot. [Arch release verification](https://archlinux.org/download/)

The common bootstrap mounts the system filesystems before handing off PID 1.
Both variants then run the same mount, hostname, loopback, serial getty and
three Unix-socket workers. The systemd target uses a dedicated minimal unit
graph. Its units set `DefaultDependencies=no`, with the same workload
dependencies and explicit shutdown ordering. The profile omits the normal
distribution startup target. Both variants receive a headless console setting
(`TERM=dumb` and explicit dimensions) because the recorder does not emulate
terminal query responses. The systemd profile logs warnings to the console
and suppresses per-job status lines. Native `Type=notify` lets workers signal
readiness after binding their sockets. The common probe validates all three
worker replies and verifies their supervisor before getty starts.
[Workload generator](../../../vm/compare_fixture.py) · [systemd service semantics](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)

The guest clock measures PID 1 handoff to the final workload reply. Login
timing starts at QEMU launch. The memory snapshot includes PID 1 and visible
supervisor binaries at readiness, excluding workers, getty and generic shell
interpreters. It can include transient supervisor processes. Proportional set
size (PSS) apportions shared pages across processes.

The recorder requests poweroff over a second serial port after readiness and
login. systemd runs its native poweroff target and shutdown executable. A
late verification hook checks the root mount's flags and emits the read-only
marker. The hook checks the result of systemd’s own remount. The minimal target
leaves the system bus and logind out of the workload. The poweroff client
logs the unavailable bus and falls back to starting the poweroff target.
Rynit emits its own shutdown record. [systemd-poweroff and shutdown hooks](https://www.freedesktop.org/software/systemd/man/latest/systemd-poweroff.service.html) · [systemctl fallback](https://raw.githubusercontent.com/systemd/systemd/v262.2/src/systemctl/systemctl-start-special.c)

This is a minimal console workload. Host file caches and background activity
are uncontrolled. Desktop startup, physical GPU performance, and cold-cache
behavior need separate validation.

## Results

All 30 pairs completed with alternating boot order. All attempts · Full statistics · [Paired plot](boot-and-poweroff/distribution.svg) · Image and test configuration

| Metric | Rynit median | systemd median | Median paired difference (Rynit − systemd) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 24.52 ms | 251.25 ms | −228.67 ms |
| QEMU launch to serial login | 2,309.85 ms | 2,530.98 ms | −242.01 ms |
| PID 1 RSS | 2,968 KiB | 15,380 KiB | −12,430 KiB |
| PID 1 and aggregate supervisor PSS | 1,586 KiB | 13,999.5 KiB | −12,430 KiB |
| Native poweroff request to kernel marker | 15.67 ms | 76.54 ms | −59.56 ms |

Both variants had one measured supervisor process at readiness. Rynit
reached workload readiness first in all 30 pairs. One systemd run measured
1,828.37 ms to readiness and passed both readiness and shutdown checks.
It remains included in the statistics. Both variants reported a read-only root
before poweroff in every pair. In two Rynit attempts the shared serial stream
interrupted the mount-count field and the JSON leaves it unset. The separate
Artix image reached Dinit recovery login after provisioning the Arch guest.
Long systemd sample · Interleaved mount counts · Second interleaved trace · Dinit recovery

## Reproduce

Use a fresh standalone Arch disk path. The provisioner verifies the pinned
bootstrap digest and release signer before it mounts the separate disk in
the guest.

```sh
vm/lab.py --timeout 90 prepare-systemd \
  --base vm/state/artix.compare-runit-r2.qcow2 \
  --output vm/state/arch.compare-systemd-r3.qcow2
python3 benchmarks/compare.py --against systemd --pairs 30 --shutdown \
  --image vm/state/arch.compare-systemd-r3.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
vm/lab.py test dinit --image vm/state/artix.compare-runit-r2.qcow2
```

The first pilot completed systemd's workload and poweroff. Rynit rejected the
fixture directory because provisioning copied its seed filesystem ownership
into the Arch guest. The corrected provisioner copies those files as guest
root. Initial pilot traces

An intermediate pilot completed both variants. Its systemd run reached workload
readiness in 1,288.84 ms with unanswered ANSI terminal queries and an invalid
stderr directive in the fixture. The final configuration specifies the
terminal capabilities and uses systemd's valid TTY stderr destination.
Intermediate pilot · [systemd console arguments](https://www.freedesktop.org/software/systemd/man/latest/kernel-command-line.html)

The revised pilot measured 242.00 ms from systemd handoff to readiness. Pilot measurements are single observations. Revised pilot

The boot-only fixture reached readiness and serial login for both managers. Boot-only check
