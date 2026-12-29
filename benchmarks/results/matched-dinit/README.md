# Matched Rynit and Dinit measurements on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Rynit `0.1.0-9` and Dinit `0.23.0-1` booted the same Artix image with the same kernel, initramfs, four vCPUs, 4 GiB RAM and disposable VirtIO storage. Both started identical filesystem, hostname, loopback and serial-getty commands. Three shared Unix socket workers formed a dependency graph with two parallel roots and a dependent service. The common report required valid replies from all three workers and verified that PID 1 had adopted or launched them. Both managers handed off getty only after that readiness record drained from the serial device. [Workload generator](../../../vm/compare_fixture.py) · Guest package and graph verification · Configuration and image hashes

All **30 pairs** completed, with the first manager alternating each pair. The common guest clock starts immediately before executing either manager, following the same guest bootstrap, and stops after querying the last required worker. Login timing starts at QEMU launch. PID 1 memory is read after workload readiness. The host file cache and background activity were uncontrolled. All attempts · Complete metrics · [Paired plot](boot-and-poweroff/distribution.svg)

| Metric | Rynit median | Dinit median | Median paired difference (Rynit − Dinit) |
| --- | ---: | ---: | ---: |
| Manager entry to workload readiness | 29.76 ms | 24.92 ms | +4.21 ms |
| QEMU launch to serial login | 2,294 ms | 2,304 ms | −6 ms |
| PID 1 RSS | 2,924 KiB | 4,272 KiB | −1,340 KiB |
| PID 1 PSS | 1,497 KiB | 2,999 KiB | −1,492 KiB |
| Native poweroff request to kernel marker | 17.38 ms | 1,040.19 ms | −1,022.51 ms |

Dinit reached the service-readiness check first in all 30 pairs. The small login difference sat within much wider variation across pairs. Rynit used less PID 1 memory and powered off faster for this workload. The poweroff comparison includes each manager's ordinary shutdown path. On this Artix image, Dinit's installed shutdown helper uses a one-second process termination grace interval and invokes distribution shutdown hooks. Rynit verified a read-only root and an unforced shutdown in every attempt. Dinit shutdown trace · Rynit shutdown trace · [Dinit 0.23.0 shutdown helper](https://raw.githubusercontent.com/davmac314/dinit/v0.23.0/src/shutdown.cc)

The initial boot-only series completed 29 of 30 pairs. In pair 6, Dinit reached the console prompt after getty flushed part of the readiness record. The recorder timed out because it requires the entire record. That series and the raw failed observation are retained. The revised series uses the drained readiness record and exercises poweroff. Earlier series · Truncated serial record

```sh
vm/lab.py --timeout 65 deploy --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.desktop.standalone.qcow2 \
  --output vm/state/artix.compare.shutdown.qcow2
python benchmarks/compare.py --shutdown --pairs 30 --image vm/state/artix.compare.shutdown.qcow2
python benchmarks/compare_plot.py SAMPLES.json distribution.svg
```
