# Source hardening and optimization pass — 2026-12-29

This pass reviewed startup-path reads and removed whole-file buffering from
early API mount discovery. It does not claim a boot-time improvement because
current KVM timing is unavailable.

## Change

`linux::early_mounts` used to load all of `/proc/self/mountinfo` into one
`String`, then search for seven early API mount entries. It now scans through
a buffered reader one line at a time and stops when it finds `/dev`, `/proc`,
`/sys`, `/run`, `/dev/pts`, `/dev/shm`, and `/sys/fs/cgroup` with their expected
filesystem types. The path no longer retains the entire mountinfo file.

The scanner still handles refreshed mount state after early mounts can hide
later targets. If reading mountinfo fails before all entries appear, the
existing caller fallback remains unchanged.

## Evidence and limits

- Three parser tests cover matching, early termination, and incomplete-read
  errors.
- The full workspace `--all-targets` suite passed 398 tests.
- `cargo fmt --all -- --check` passed.
- Strict workspace Clippy passed with `-D warnings`.
- Storage and Cargo output remained on Games2.
- No VM boot timing, allocation count, or RSS comparison was measured.
- `/dev/kvm` is inaccessible to this account, so TCG was not used as a
  performance substitute.
- No GPU, passthrough, or gaming test was run.

The implementation retains the buffered reader and the largest line scanned.
That avoids memory growth with the full mountinfo file, but the timing and
aggregate memory effect still need measurement in the normal benchmark
environment. Keep performance claims tied to later measurements.
