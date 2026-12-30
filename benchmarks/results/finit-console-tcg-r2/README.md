# Finit console fixture functional check (TCG)

This is a functional boot check only. QEMU used TCG software emulation, so
these results do not measure or compare boot speed.

## Result

Finit 4.17 reached the PID 1 dispatch marker, required service readiness
markers, and serial login prompt. The validator also rejects startup output
containing a `tmpfiles:` failure. The guest root filesystem was ext4, and the
fresh QCOW2 overlay passed `qemu-img check`.

The fixture now uses one shared tmpfiles adaptation script for both fresh
Finit preparation and refreshes. It disables seven unused Arch rules that
Finit's parser cannot handle, preserving each original as
`.rynlab-disabled`. It changes ext4 `/tmp` and `/var/tmp` fallback rules from
`q` to `d`, preserving the original file as `tmp.conf.rynlab-original`. This
applies only to the empty console fixture and does not establish general
compatibility with Arch tmpfiles configuration.

## Reproduction and artifacts

The overlay was refreshed from `arch.compare-finit-r7.qcow2` with
`refresh-finit-bootstrap`, then checked by the official `finit` functional
validator. QEMU 11.1.3 ran with 4 vCPUs and 4096 MiB under TCG. No competitive
timings were retained. No GPU or game test ran.

| Artifact | SHA-256 |
| --- | --- |
| `arch.compare-finit-r10.qcow2` | `4a26ec5b1eb97424f5cc2269f3d10b622d182d5b257419c951fa789566bf931a` |
| `finit-r10-functional/finit.serial` | `f5f9bb016053e2c0bc8894eb9b0b1cddd3b23de923e90a08db4a24c2de3913e1` |
| `finit-r10-functional/finit.diagnostics` | `2a87540ddd800b58aed490922bcc4f666b5cd293a76c550444639fec4427cc05` |

QCOW2 and raw traces remain under `/mnt/Games2/rynit/vm/state/` and are not
committed.
