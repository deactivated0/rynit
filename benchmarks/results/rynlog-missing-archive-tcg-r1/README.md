# Missing persistent archive: Artix TCG regression check

## Result

The current-source `rynlog` passed the Artix smoke test after an earlier package
smoke boot failed at `rynlog -u lab-notify`. The failure occurred because the
reader checked permissions on `/var/lib/rynit` before noticing that the
persistent archive directory did not exist. Persistent logging was disabled,
so an absent archive should leave live IPC log queries available.

The reader now checks whether the archive itself exists first. A missing
archive produces an empty archived snapshot; an existing archive still
requires private parent and archive directories. The log-store tests cover
both paths, including rejection of an existing archive below a public parent.

## Validation

- `cargo test --locked -p rynit --lib log_store::tests`: 11 passed.
- `cargo fmt --all -- --check`: passed.
- `bash -n vm/guest-build.sh vm/guest-artix-package-rebuild.sh`: passed.
- `git diff --check`: passed.
- A temporary Games2 filesystem check using the exact `install -d -m700`
  staging command confirmed that both an existing `/var/lib/rynit` equivalent
  and its `packages` child end with mode `0700`.
- Built the current `rynlog` release binary and injected it into a disposable
  Artix QCOW2 overlay. The overlay and QEMU temporary files were stored on
  Games2; the base guest image was not modified.
- Booted Rynit in the guest and ran the full `smoke.target` test. The test
  completed `RYNIT_SMOKE_COMPLETE`, reported no forced shutdown, remounted the
  guest root read-only, left no managed mounts, and QEMU exited with status 0.
- The smoke script's `rynlog -u lab-notify` readiness-log query completed,
  which was the command that failed in the preceding run.

The smoke boot recorded 689 ms manager initialization, 2,283 ms target
readiness, 14,004 ms serial-login readiness, and 36,238 ms through kernel
poweroff in TCG. These are single-run functional diagnostics and are not
performance samples. They do not fill any cell in the init-system timing
table.

## Limits

The Artix package check for `1.0.0-3` passed before this source change. The
guest smoke test used a current-source `rynlog` binary injected into a
disposable overlay; a full package rebuild with the fix has not run. Games2
did not have the required free-space reserve for the package-rebuild workflow.
KVM remains unavailable to the benchmark account, so there are no valid boot
comparison samples. No GPU, passthrough, or gaming performance test ran.

Raw serial traces and temporary VM artifacts remain in ignored local VM state
on Games2 and are not included in this report or the source repository.
