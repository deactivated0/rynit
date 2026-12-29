# Path glob condition host profile

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `PathExistsGlob` condition path now uses borrowed path components and
reuses its directory traversal buffers across path components. Buffer growth
uses fallible reservations, and path-watch construction uses the manager's
fallible allocation helpers. The watcher still opens directories without
following symlinks and retains its existing directory, entry, and watch limits.

## Measurement

The release test harness called the condition checker directly on the same
existing path pattern, `jobs-*/nested/*.done`, using two separately built test
binaries. It performed 30 counterbalanced pairs. Each binary run measured 30
blocks of 200 condition checks after 100 warmups; pair order alternated with a
fixed seed. Reported paired intervals are bootstrap intervals over the 30
per-run medians. Binary hashes, source patch hash, and raw sample checksum are
in `result.json`.

| Measure | Baseline | Candidate |
| --- | ---: | ---: |
| Median of 30 paired run medians | 28.774 µs | 28.458 µs |
| Mean of run medians | 28.830 µs | 28.387 µs |
| P95 of run medians | 29.892 µs | 29.650 µs |

The paired median difference was **−0.338 µs** (candidate minus baseline),
with a 95% bootstrap interval of **−0.404 to −0.290 µs**; the candidate was
faster in 26 of 30 pairs. This supports retaining the smaller temporary
allocation path for the condition check. It does not establish a measurable
service-start, boot, shutdown, or gaming improvement.

The focused manager integration test for matching directories, matching files,
escaped patterns, and symlink rejection passed after adding a second matching
directory and verifying reactivation after the first match was removed. The
selected workspace test suite and lint checks are recorded in the current
roadmap checkpoint.

## Limits

The measurement ran on an AMD Ryzen 5 3600 host with kernel
`7.4.0-lfs-x86_64`. It exercises the condition checker without an inotify
descriptor; it does not measure watch creation or a complete service trigger.
Host filesystem cache and background load were uncontrolled. This is not a
VM boot measurement or a comparison with another init system.
