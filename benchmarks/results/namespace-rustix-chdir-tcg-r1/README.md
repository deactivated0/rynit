# Artix namespace validation for Rustix `chdir`

This run verifies the private service mount path after replacing its raw
`libc::chdir` call with Rustix `process::chdir`. The call receives a `CStr`
that was validated before fork. It still changes the working directory only
inside the service child. No performance improvement is claimed.

## Results

- Host formatting passed.
- The serial workspace all-target suite passed 430 tests.
- Strict workspace Clippy passed for all targets and features with warnings
  denied.
- Artix `makepkg check()` passed 375 Rust tests, including all 60 manager
  integration tests. Shell completion and CLI profile checks passed.
- The installed Artix package passed the namespace test for private mounts,
  `PrivateTmp=`, `ReadOnlyPaths=`, working-directory behavior, invalid launch
  paths, and mount propagation in both directions.
- QEMU exited 0. Shutdown was not forced, root was read-only, and no managed
  mounts remained. The linked QCOW2 passed `qemu-img check`.

The guest used four emulated vCPUs, 4 GiB RAM, and QEMU TCG. The namespace
scenario reported 753 ms manager initialization, 2,928 ms target readiness,
and 19,200 ms to the serial login prompt. These TCG values and the scenario's
30 paired launch-latency readings are functional diagnostics only. They are
not performance samples and are not comparable to KVM results. No GPU or game
test ran.

## Reproduction

All VM artifacts and build caches are under `/mnt/Games2/rynit/vm/state`.
The package build started from the current-source Artix image from 2026-12-29
and produced a linked image. The namespace test used that result:

- Image: `/mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229.qcow2`
- Deployment log: `/mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229-deploy.serial`
- Namespace log: `/mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229-namespace-test.serial`
- JSON result: `/mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229-namespace-test.json`
- Packages: `/mnt/Games2/rynit/vm/state/packages/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229/`

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py --cpus 4 --memory 4096 --timeout 3600 deploy \
  --build-in-guest --linked \
  --base /mnt/Games2/rynit/vm/state/artix-ryniti-current-source-tcg-r1-20261229.qcow2 \
  --output /mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229.qcow2

RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py --cpus 4 --memory 4096 --timeout 300 test namespace \
  --image /mnt/Games2/rynit/vm/state/artix-ryniti-rustix-chdir-namespace-tcg-r1-20261229.qcow2
```

The guest package check also ran
`exec_reload_reports_failure_and_enforces_the_service_deadline`; it passed.
That remains a non-reproduction of the earlier failure whose original stderr
was not retained, so its historical root cause is still unknown.

## Artifact hashes

These artifacts remain on Games2 and are not included in Git.

| Artifact | SHA-256 |
| --- | --- |
| Linked Artix image | `64db4543101f9500e6e1f39410440238e916eb89b9fb7643e2f510a6d15d3402` |
| Deployment serial log | `06b85169b226e7633148e47e0cda75e90667212c202a7f80671f3d9ac33984f5` |
| Namespace serial log | `ad74f12ba19be73d85f8453b38896952d7c144314e488f556d90b330b7d23da1` |
| Namespace JSON result | `95ae53007e54ae440abfa1ef42a407a119d4bea5f83b7f06d1cb71f754a1d54d` |
| `rynit-1.0.0-3` package | `32dcd7690640e6420ac2eed33d957654c32fe317595c8d7e9cb454f0083f2198` |
| `rynit-services-1.0.0-3` package | `5c876027794a9b2833ae2b4669f7657e4c9b49673c0e955b980ca8406ba650ab` |
| `rynit-tools-1.0.0-3` package | `53e889372ed6c259be496a4333f48b8dc8f8030dde5cdde4b083ac8dc94924c1` |
