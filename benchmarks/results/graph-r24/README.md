# Precompiled unit graph in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The r24 Artix package implements `rynalyze compile` and the optional
`rynit.graph=compiled` boot path. The same installed manager loads both
graph representations. [Configuration guide](../../../docs/compiled-graph.md)

| Guest case | Verified result |
| --- | --- |
| Fresh graph compiled in native fstab mode | All 110 units decoded, the configured tmpfs mounted, and the selected service ran. Trace |
| Changed source while running | Reload fell back to text and started the updated unit. Introducing an invalid directive then caused both compilation and reload to fail. The cache file was unchanged and the previous in-memory definition could still start. Trace |
| Stale graph at boot | PID 1 logged the source mismatch, loaded text and activated the changed service. Trace |
| Corrupt graph at boot | PID 1 logged a checksum failure, loaded text and activated the expected service. Trace |

Each graph test boot powered off with root read-only and no managed mounts
remaining. The smoke suite and Dinit recovery also passed. The native fstab
test cache occupied 38,147 bytes. The stripped packaged manager was
1,057,768 bytes in r24, up 49,152 bytes from r23. Build log · Setup · Smoke · Dinit recovery

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.seccomp-r23.qcow2 --output vm/state/artix.graph-r24.qcow2
vm/lab.py test graph --image vm/state/artix.graph-r24.qcow2
vm/lab.py test smoke --image vm/state/artix.graph-r24.qcow2
vm/lab.py test dinit --image vm/state/artix.graph-r24.qcow2
```

## Paired boot methodology

Each pair boots the same package and disk twice with different kernel
arguments. Both variants use the same kernel, initramfs, four vCPUs, 4 GiB of
RAM, and the matched console workload with real socket readiness and a serial
login prompt. Execution order alternates by pair. Host file caches and
background activity were uncontrolled. The compiled path emits a serial
diagnostic confirming cache use. The timing includes that diagnostic and the
regular manager work through service readiness. The fixture runs exclude
physical desktop and cold-cache results.

## 11 loaded units

All 30 pairs completed. The 3,390-byte cache cut the PID 1 read-call count by
38 in every pair. The compiled path took 3.41 ms longer to reach workload
readiness in the median pair. All samples · Full statistics · [Distribution](boot-11/distribution.svg) · Configuration · Cache setup

| Metric | Text median | Compiled median | Median paired change | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 34.45 ms | 38.20 ms | +3.41 ms | +0.46 to +5.59 ms |
| QEMU launch to serial login | 2,411.37 ms | 2,428.38 ms | −1.77 ms | −39.59 to +11.07 ms |
| PID 1 PSS | 1,557 KiB | 1,549 KiB | −8 KiB | −17 to −3 KiB |
| PID 1 read calls at readiness | 2,266 | 2,228 | −38 | −38 to −38 |

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --compare-graph --linked \
  --base vm/state/artix.graph-r24.qcow2 --output vm/state/artix.compare-graph-r24.qcow2
python3 benchmarks/compare.py --graph-cache --pairs 30 --image vm/state/artix.compare-graph-r24.qcow2
```

## 523 loaded units

All 30 pairs completed. The graph adds 512 inactive synthetic services with
ordering edges between them. Both variants load the same definitions and
start the same console services as the 11-unit run. The 181,827-byte cache
reduced manager-to-workload time by 36.77 ms in the median pair and increased
PID 1 PSS by 63.5 KiB. All samples · Full statistics · [Distribution](boot-523/distribution.svg) · Configuration · Cache setup

| Metric | Text median | Compiled median | Median paired change | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 78.19 ms | 42.39 ms | −36.77 ms | −39.37 to −32.74 ms |
| QEMU launch to serial login | 2,450.88 ms | 2,404.60 ms | −45.88 ms | −51.89 to −38.37 ms |
| PID 1 PSS | 2,690 KiB | 2,741 KiB | +63.5 KiB | +46 to +66 KiB |
| PID 1 read calls at readiness | 4,826 | 2,235 | −2,591.5 | −2,592 to −2,591 |

Text remains the default. The larger synthetic graph loaded faster and made
fewer read calls, with a modest memory cost. The 11-unit workload reached service
readiness sooner with text loading. The two studies establish behavior for
these unit populations. A representative desktop result would require its
real unit set and interactive readiness checks.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --compare-graph \
  --compare-extra-units 512 --linked --base vm/state/artix.graph-r24.qcow2 \
  --output vm/state/artix.compare-graph-523-r24.qcow2
python3 benchmarks/compare.py --graph-cache --pairs 30 --image vm/state/artix.compare-graph-523-r24.qcow2
```
