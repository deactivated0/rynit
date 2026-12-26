# Aborted systemd comparison attempt: console record interleaving

This was an incomplete 30-pair attempt with the readiness record written to the active getty console. It is retained to document why the measurement channel was changed. The readiness line was interleaved with console output in multiple Rynit boots; four Rynit attempts timed out, and the 18th pair was incomplete when the run was stopped. Of the 17 fully represented pairs, only 13 had both managers complete successfully. These data are excluded from comparative claims.

The fixed harness writes readiness and unit timing records to a dedicated QEMU serial file, and only stops once both that record and console login are observed. The corrected full 30-pair result is in [the systemd readiness report](../matched-systemd-r48-readiness/README.md).

`raw/` contains the exact incomplete run files, including the partial final attempt. The sample file's serial paths refer to the original temporary cache location `$HOME/.cache/rynit-vm/benchmark-runs/compare-20261212T014527Z-660920861/`.
