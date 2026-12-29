# Artix KVM child credential validation (2026-12-30)

## Change under test

The service launch path now validates supplementary group IDs and the shared
32-group bound before creating a child, including values read from a cached
graph. Child UID and primary GID changes use Rustix thread credential calls;
the post-fork child is single-threaded, so these calls retain process-level
credential behavior. The raw `setgroups` syscall stays in one small documented
unsafe helper: converting the existing shared group slice to Rustix `Gid`
values would copy it and allocate on every configured service launch. The
child closure keeps the shared immutable group storage and performs no such
conversion.

## Host checks

- Rynit library tests: 288 passed.
- Manager integration tests: 61 passed.
- Strict all-target, all-feature Clippy and formatting checks passed.
- Guest launch script syntax checks passed.

## Artix KVM checks

- Guest: Artix Linux x86_64, 4 vCPUs, 4096 MiB, host CPU passthrough.
- `makepkg check()` completed with 377 passed tests and no failures; shell
  completion and `rynctl` compiler-profile checks passed.
- The deployed service graph validated 126 units and 94 ordering edges.
- The exact package then booted Rynit as PID 1 in synchronous and asynchronous
  service launch modes. Both runs verified the child UID, primary GID, and
  exact supplementary group list. Both shut down without forcing, remounted
  root read-only, left zero managed mounts, and exited QEMU with status 0.
- The deployment image passed `qemu-img check`.

The two functional launch runs reported manager initialization/target-ready
times of 198/949 ms (sync) and 503/843 ms (async). These are single-run VM
diagnostics, not boot benchmarks or evidence that one mode is faster.

The first strengthened fixture exposed two fixture issues: UID 65534 received
account-derived default groups, and `/proc/self/status` included trailing
whitespace on the group line. The final fixture uses unused numeric IDs,
accepts kernel whitespace, and prints only the credential fields. The corrected
sync and async runs passed. This did not require a production behavior change.

The QCOW2 image, package archives, serial logs, and JSON reports remain under
`/mnt/Games2/rynit/vm/state/` and are not tracked in Git. The final QCOW2 SHA-256
is `f40b3dc5b384b1111652dbfe0247fb969d1d9991e18b4e0940d3fac733191192`. The
temporary KVM device ACL was removed after the runs. No GPU, passthrough, or
game test ran.

## Limits

This validates service credential application and the modified cached-value
guard. It does not close the full unsafe-call-chain audit, establish a boot or
service-start speedup, or recover the missing stderr from the historical
`ExecReload` package-check failure.
