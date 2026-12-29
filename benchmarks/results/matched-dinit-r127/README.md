# Current-source Rynit and Dinit comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed on the same Artix validation image, kernel and QEMU configuration. Rynit was `0.1.0-53`; Dinit was `0.23.0-1`. Both variants completed all pairs. Raw serial logs, attempt records, deployment output, plot and checksums are retained in this directory.

| Metric | Rynit median | Dinit median | Paired Rynit minus Dinit |
|---|---:|---:|---:|
| Manager-to-ready | 13.490 ms | 35.130 ms | -21.855 ms; 95% interval [-63.122, -7.793] |
| Serial login-ready | 2,330.447 ms | 2,440.938 ms | -48.748 ms; 95% interval [-132.288, -12.548] |
| PID 1 PSS | 1,560 KiB | 2,894 KiB | -1,316 KiB; 95% interval [-1,338, -1,298] |

Rynit reached the fixture's manager-ready marker sooner in 26 of 30 pairs. Dinit had several very long readiness outliers (maximum 419.927 ms versus Rynit's 31.723 ms), so the mean gap is especially sensitive to host noise. This is one matched Artix VM workload, not a general claim across distributions or desktop boots. The serial login measurement includes QEMU console transport. No physical GPU or game performance was measured.
