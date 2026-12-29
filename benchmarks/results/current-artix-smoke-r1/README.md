# Current Artix smoke and Dinit recovery

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The saved Rynit `0.1.0-61` test package set was replayed into a disposable linked Artix image on Games2. The current smoke script completed its PID 1 re-execution, CLI, analyzer, service lifecycle, cgroup and migration checks. Rynit shut down cleanly, remounted the root filesystem read-only, left no managed mounts, and QEMU exited with status 0. The same image then booted the preserved Dinit recovery entry through serial login, also with QEMU status 0.

| Check | Result |
| --- | ---: |
| PID 1 initialization | 965 ms |
| `smoke.target` ready | 2,076 ms |
| Serial login prompt | 9,345.8 ms |
| Smoke completion marker | 21,834.9 ms |
| Forced shutdown | No |
| Root read-only after shutdown | Yes |
| Managed mounts remaining | 0 |
| Rynit smoke QEMU exit | 0 |
| Dinit recovery login | 16,350.9 ms |
| Dinit recovery QEMU exit | 0 |

These are single functional runs from direct-kernel QEMU boots. Their timings are not competitive benchmark results and do not establish a speed advantage.

## Setup and observed test corrections

The first smoke attempt used an older image whose manager refused `daemon-reexec` with an active serial getty. The saved `reexec-desktop-r1` package set contains the later console-service handoff support, so it was installed into a new linked image and re-exec then passed.

The first run with that package set reached a stale optional-gaming check. The fixture inferred that gaming service units were installed from the presence of the `rynit-gaming` executable; the package set did not include the optional gaming package or its unit files. A diagnostic run confirmed `gaming-control.socket` was absent (CLI status 4). The fixture now checks for both installed unit files before running the optional lifecycle assertions and logs the observed states. The final smoke pass skipped that optional block because the package was absent. Gaming behavior remains covered by its separate Artix reports; this smoke run is not gaming performance evidence.

The failed attempts and diagnostic trace are retained with the passing serial logs. No failure was discarded from the record.

## Reproduction and storage

The final linked image is `vm/state/artix.production-r61-smoke-final.qcow2`. It has 36 QCOW2 layers; every layer resolves to the Games2 filesystem, including older backing paths written through the `$HOME/Projects/rynit` symlink. The package checksum manifest passed verification. QEMU 11.1.3 used KVM, host CPU passthrough, four vCPUs, 4096 MiB, VirtIO, and display `none`. No physical GPU passthrough, game launch, or GPU test was performed.

VM state, QEMU temporary files, Cargo home, Cargo target output, and the report all stayed on Games2. The exact image-chain metadata, host configuration, results and commands are in `configuration.json`; raw serial traces, JSON results, deployment logs and the package checksum manifest are in `raw/`. SHA-256 checksums cover all report files.
