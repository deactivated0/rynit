# Current-source Artix VM validation r1

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This is a boot and recovery check, not a competitive performance benchmark.
The lab's bundled QEMU 11.1.3 built the current workspace in release mode,
deployed the binaries to a linked QCOW2 derived from the existing
`artix.shutdown-interrupt-r116.qcow2` image, and verified the new image with
`qemu-img check`. The derived image is retained at
`vm/state/artix.current-source-r1.qcow2`;
its backing image is the unchanged r116 QCOW2 beside it.

The current-source image passed `vm/lab.py test smoke`: it reached
`smoke.target`, emitted `RYNIT_SMOKE_COMPLETE`, handled the second shutdown
signal, remounted the root read-only, reported zero remaining managed mounts,
and powered off with QEMU status 0. It also passed `vm/lab.py test dinit`,
which selected the Dinit recovery entry and reached the Dinit readiness marker
and serial login with QEMU status 0.

The smoke run reported 960 ms manager initialization, 2,798 ms target
readiness, 4,104 KiB PID 1 RSS, and 2,732 KiB PID 1 PSS. These single-boot
virtual-machine measurements are retained for diagnostics only; they are not
controlled comparisons and do not establish the performance targets.

Two additional `memprofile` boots measured PID 1 at 3,444 KiB RSS and
2,151 KiB PSS, with 35 mappings in each run. The mapping totals were:

| Mapping | RSS | PSS |
| --- | ---: | ---: |
| Rynit executable | 1,068 KiB | 1,068 KiB |
| glibc | 1,468 KiB | 391 KiB |
| `libgcc_s` | 104 KiB | 104 KiB |
| Heap | 184 KiB | 184 KiB |
| Remaining mappings | 620 KiB | 404 KiB |

The memprofile serial logs and harness JSON are retained here. An additional
release build with `-C force-unwind-tables=no` produced a byte-identical Rynit
ELF (SHA-256 `34bd36a59f0763bcf0f2672d288d08c161fd1c151f4acd32bbece16cf93a35b1`)
and the same dynamic dependencies, so that flag was not adopted.

The deployment compiled and installed workspace binaries, not all seven
Artix packages. The VM uses emulated hardware and does not validate physical
Radeon performance or rendered desktop readiness. Separately, the current
release `rynalyze` binary ran `security` and `verify` against
`services/system` on the host workspace; this checks configuration parsing
and output, not guest runtime behavior. Raw serial logs and harness JSON are
stored in this directory.
