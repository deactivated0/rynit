# Dinit migration pkgrel 7 Artix validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The Rynit `0.1.0-68` core/tool/service packages and `rynit-migrate 0.1.0-7` built and installed in the disposable Artix guest. The migration package check passed all 21 tests. The migrated environment service then ran under Rynit with the expected variable and canonical working directory. Rynit shut down cleanly, and the same candidate reached the Dinit recovery login.

This run used QEMU TCG (`thread=multi`, 4 vCPUs, 4096 MiB RAM, VirtIO root disk/network) because the current process cannot access `/dev/kvm`. It establishes build and functional behavior only. Its timings are not benchmark results. No GPU test or passthrough was used.

## Checks

- Host `rynit-migrate` tests: 21 passed; strict package Clippy and workspace formatting passed.
- In-guest `rynit-migrate` package check: 21 passed.
- VM harness: 140 tests passed, including the package archive selection and migration fixture regressions.
- Migration fixture: Dinit relative `env-file=` and `working-dir=` paths resolve to persistent `/etc/rynit-dinit-env`; the service observed `preserved:/etc/rynit-dinit-env` after the Rynit reboot.
- Restart policy fixture: configured 200 ms and 375 ms delays produced 437 ms and 431 ms observed intervals, within the scenario’s broad scheduling tolerance.
- Rynit migration boot: QEMU status 0, root read-only at shutdown, zero managed mounts remaining, and no forced cleanup.
- Dinit recovery: readiness marker and console login prompt reached; QEMU status 0.
- `qemu-img check`: no errors found on the candidate.

The first guest scenario attempt placed the environment file and working directory under `/run`; both correctly disappeared across the setup-to-test reboot. The fixture now keeps them under `/etc` while retaining relative Dinit paths. The first package export also tried to copy older optional Rynit packages inherited from the base image, for which that image had no cached archives. The lab now exports the exact package names built in that deployment.

## Artifacts

- Artix QCOW2 candidate
- Exported package archives
- Guest deployment trace
- Successful package export trace
- Rynit migration scenario trace
- Dinit recovery trace
- VM harness test log

### SHA-256

| Artifact | SHA-256 |
| --- | --- |
| Artix QCOW2 candidate | `75ce980fe4f17e0f1e520032d5298019c78ef04faa28d29eb9564841b3e576ab` |
| `rynit-0.1.0-68-x86_64.pkg.tar.zst` | `6e929799943a525ac9fc4cfb999635c12fd14b8541aaaa10f4b80aecc5ca2a41` |
| `rynit-migrate-0.1.0-7-x86_64.pkg.tar.zst` | `4ec02b3ed6dceb7f2100ae557170a58a117985b75ac7967baf288b1106af1d61` |
| `rynit-services-0.1.0-68-x86_64.pkg.tar.zst` | `d5f1d1408cb9d55f050823b4332b1891787e89221c737cb4af1ec58ef65f4f5c` |
| `rynit-tools-0.1.0-68-x86_64.pkg.tar.zst` | `7532e087130211abe524fb708a627f3b53b93187c3ceec5e625b02fb19e0c6b7` |

The candidate retains optional packages inherited from its base image; their old package archives were not part of this build and are not included in the exported package set.
