# Archived historical matched samples

These files preserve per-boot JSON samples, configuration, summary, and manager-attempt JSON from five historical 30-pair KVM comparisons against Rynit `0.1.0-61`. They are separate from the current console-scope matrix, which has no valid KVM samples. Each `samples.json` contains 30 paired rows; `attempts/` contains the two original manager JSON records for every pair. The matching configuration and original summary are stored beside them.

The historical harness alternated which manager ran first by pair, as recorded in each `configuration.json`; it did not use randomized order. These older results therefore remain context and do not satisfy the current matrix's randomized-order requirement. The copied JSON files are listed in `SHA256SUMS`. Per-system mean, median, minimum, and maximum for manager-to-ready and serial-login values reproduce the original summary; all 30 pairs have QEMU status 0 and no recorded sample error. Each raw attempt JSON also matches its paired sample for QEMU status, readiness, login, and PID 1 PSS.

Raw attempt JSON retains the original ephemeral `/tmp` serial-log path strings, but serial traces and diagnostics are not included. These historical measurements do not represent Rynit 1.0.0 or the phase boundaries in the current matrix.
