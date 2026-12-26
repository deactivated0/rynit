# Packaged Artix VM verification

The packaged image passed the Rynit GRUB boot, Dinit GRUB recovery boot and Rynit smoke test with four vCPUs, 4 GiB of RAM and the Artix `7.3.6-artix1-1` kernel. The smoke trace records authenticated IPC, startup readiness and failure paths, restart limiting, transactional reload, enable/disable and masking, Dinit conversion, compatibility commands, delegated gaming launch and poweroff with a read-only root remount.

The gaming check verifies the configured CPU weight and waits for a detached descendant after the primary program exits. It measures no frame times or input latency. The parser mutation smoke log records 20,000 libFuzzer iterations on a stable build without sanitizer or coverage instrumentation. The nightly target is available in `fuzz/` for coverage-guided runs.

[Service timing graph](boot.svg) · Timing JSON · Full guest trace · Dinit recovery trace
