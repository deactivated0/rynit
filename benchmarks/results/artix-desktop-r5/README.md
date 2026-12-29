# Headless labwc and media session on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `rynit-artix 0.1.0-5` package started labwc, PipeWire and WirePlumber under a non-root Rynit user manager after a real Artix serial login. The suite verified the Wayland compositor, XDG shell and output registry, queried the PipeWire core, and observed WirePlumber registration. It recorded the readiness graph and process memory, stopped the user manager, confirmed the Wayland, PipeWire and control sockets were gone, and returned to the getty prompt. Desktop verification · Resource and timing data · Guest dependency versions

The first package used a socket-name option that is present in newer labwc documentation. Artix's packaged labwc 0.20.3 rejected it. The revised unit lets labwc allocate its socket and checks the compositor through its startup environment. The separate interactive login, PAM lifecycle and Dinit recovery suites passed on the verified image. Initial failure trace · Serial authentication · PAM and clean shutdown · Dinit recovery

Measurements used KVM with four vCPUs, 4 GiB RAM, a fixed VirtIO backing chain and disposable login accounts. Labwc used the wlroots headless backend with Pixman. The benchmark timed completion of the Wayland and media protocol checks after authentication. It read RSS and PSS from `/proc` for the user manager, session D-Bus, compositor, PipeWire and WirePlumber. Real audio playback and native GPU benchmarks require separate workloads.

All 30 boots completed. The delay for the intentional password rejection is outside the authenticated-login-to-desktop interval. Total QEMU-to-desktop time includes that delay. Host activity and file cache were uncontrolled. The 30-run series supports P95 reporting. Configuration and backing-chain hashes · Summary · All attempts · [Boot distribution](boots/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| System manager initialization | 21 ms | 24 ms |
| User manager entry to labwc and media target | 171.5 ms | 251 ms |
| Authenticated login to desktop verification | 226.2 ms | 310.7 ms |
| QEMU launch to desktop verification | 4,923 ms | 5,292 ms |
| User profile shutdown and socket removal | 7.3 ms | 10.7 ms |
| Aggregate user profile RSS | 55,832 KiB | 56,100 KiB |
| Aggregate user profile PSS | 36,864 KiB | 37,100 KiB |

The five measured processes used 17 threads in every run. The user manager itself used one thread, with median RSS of 2,914 KiB and median PSS of 703 KiB. The test records each process separately in every sample.

The standalone image `vm/state/artix.desktop.standalone.qcow2` is approximately 3 GiB and has no backing file. Its default GRUB entry reached the Rynit console. The desktop, Dinit recovery and clean system shutdown checks passed on that disk. The performance series used the separate linked image described in the benchmark configuration. Standalone checksum · GRUB boot · Desktop test · Dinit recovery · System shutdown

```sh
vm/lab.py --timeout 55 test desktop --image vm/state/artix.desktop.verified.qcow2
benchmarks/boot.py --desktop --runs 30 --image vm/state/artix.desktop.verified.qcow2
benchmarks/plot.py SAMPLES.json distribution.svg --desktop
```
