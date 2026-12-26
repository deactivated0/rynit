# Artix Dinit and systemd migration integration — 2026-12-14

## Scope

Built and installed the current `rynit-migrate` package inside an isolated Artix guest, ran its package tests, exercised both `rynctl migrate dinit` and `rynctl migrate systemd`, loaded the generated units under Rynit PID 1, measured Dinit restart delays, ran an `Accept=yes` Unix stream echo through a migrated systemd socket, and booted the preserved Dinit recovery entry. The QEMU guest used KVM, four host-passthrough vCPUs, 4 GiB RAM, VirtIO storage, and the default `cache=none` disk mode. The package and integration tests ran on the Artix `7.3.8-artix1-1` guest kernel.

The Artix base image remains on Games2. An initial output-to-Games2 attempt reached a clean guest deployment but failed while copying the linked image with `Errno 28` (no space left). Its guest serial log and JSON remain in `vm/state` and deployment JSON. The successful rerun kept the test image in `/tmp` because Games2 had under 1 GiB free and the linked guest layer needed about 808 MiB. The full image chain was checked with `qemu-img check` and booted successfully; it is scratch-only and may need rebuilding after a host restart. Package archives, raw JSON, serial logs, and checksum manifests are saved on Games2.

## Results

- `rynit-migrate 0.1.0-4` built in the Artix guest. Its new PKGBUILD `check()` passed all 15 `rynit-migrate` tests. The core package check also passed: 124 core tests, 36 manager tests, and the listed auxiliary test groups in the deployment log.
- In the guest, `rynctl migrate dinit --dry-run` validated three Dinit service definitions. `--output` staged translated units; the test verified atomic output content for `process` and `bgprocess`, default automatic restart policy, PID-file preservation, default 200 ms delay, and explicit `restart-delay=0.3750` conversion to 375 ms.
- Rynit PID 1 loaded the generated units, and the integration driver exercised both restart delays. Measured first intervals were 238.084 ms for the configured 200 ms default and 380.745 ms for the configured 375 ms value. These include process start and timestamping overhead; this is a functional check, not a benchmark.
- The migration target reached readiness with a 14 ms manager initialization and 42 ms target readiness. Shutdown was orderly, root was read-only, and zero managed mounts remained; QEMU exited 0.
- `rynctl migrate systemd` dry-run and staging preserved a supported `.socket` definition with `Accept=yes`, explicit service target, socket mode, and backlog. Rynit loaded the translated socket and `Type=exec` service, accepted a local client connection, and echoed all 35 bytes. The test target initialized in 9 ms and became ready in 60 ms; shutdown was orderly with root read-only and zero managed mounts, and QEMU exited 0.
- The same guest image booted the Dinit recovery entry: recovery marker at 4,428.957 ms, console login at 5,461.222 ms, QEMU exit 0.
- `PYTHONPATH=vm python3 -m unittest vm.test_lab` passed all 39 harness tests. The Dinit integration is repeatable with `vm/lab.py test dinit-migrate --image IMAGE`; the systemd socket integration is `vm/lab.py test systemd-migrate --image IMAGE`; Dinit recovery is `vm/lab.py test dinit --image IMAGE`.

Two Dinit test-fixture issues were corrected before the passing run: Artix uses `local-fs.service` in this profile, and `/run` is cleared between setup and test boots. The final test uses the proper service dependency and a persistent `/usr/bin/date` executable. These were harness setup errors; the final package and PID 1 runs completed successfully. No systemd daemon or compatibility executable was involved in the systemd conversion test; it validated translated native units.

## Evidence

All deployment, package export, setup, migration-test, and Dinit-test JSON and serial logs are in `raw/`. Verify them with:

```sh
(cd benchmarks/results/dinit-migration-artix-r4/raw && sha256sum -c SHA256SUMS)
```

The exact built package archives are in `packaging/artifacts/2026-12-14-dinit-migration-r4/`. No host init, bootloader, or essential configuration was changed. No GPU test or passthrough was run.
