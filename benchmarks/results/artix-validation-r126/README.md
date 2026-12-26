# Artix KVM validation, r126

This is a functional validation record, not a competitive boot benchmark. It used the local QEMU 11.1.3 build with KVM, four host CPU threads passed through, 4 GiB guest RAM, VirtIO storage/network, and an Artix guest on kernel `7.3.8-artix1-1`. The tested package set was built and installed inside a disposable guest image. Host init, bootloader, and services were not changed.

## Results

- The complete packaged Rynit smoke workflow passed. PID 1 reported 12 ms initialization and the smoke target became ready at 218 ms. The system handled service failure and shutdown checks, synchronized the root filesystem, and powered off without forced shutdown; the report recorded zero managed mounts remaining.
- Dinit recovery booted from the same packaged image and emitted `DINIT_RECOVERY_READY` (4.20 s to recovery marker; serial login at 5.25 s).
- The gaming integration test passed its cgroup weight, affinity, physical-core selection, memory-limit, cleanup, and detached-process checks. It also ran 120 alternating process-launch pairs: `rynctl gaming run -- /usr/bin/true` had 616,451 ns median, 623,543 ns mean, and 697,279 ns P95 extra wall time versus direct `/usr/bin/true`.

The launch comparison measures the cost of explicitly invoking the gaming launcher. It does not measure idle gaming-subsystem overhead, boot impact, frame times, or physical GPU performance. The VM used no Radeon GPU passthrough; RX 590 gaming benchmarks still require native access or suitable passthrough.

The earlier smoke run exposed that this Artix kernel omits the `Groups:` row from `/proc/<pid>/status`. The test now asks the service fixture to verify its exact effective group list with `getgroups(2)`, including the account's primary/default GID 65534. The passing smoke run confirms `[12345, 23456, 65534]` and verifies access to files owned by the allowed and denied groups.

Raw JSON and serial transcripts are retained here. `SHA256SUMS` covers the evidence files. The disposable QCOW2 image remains under the current `/tmp/rynit-lab-r126` session state and is not included in the repository.
