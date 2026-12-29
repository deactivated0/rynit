# How to read Rynit benchmark tables

This guide explains the terms used in the [benchmark overview](README.md), the project [README](../README.md), and the detailed reports under `benchmarks/results/`.

## First, check whether a number is a speed result

- **Functional check** means the test guest booted far enough to verify a feature or marker. It says that the setup worked; it does not say how fast it was.
- **TCG** is QEMU's software emulation mode. Rynit uses it for functional checks only. Its times are not used as speed results.
- **KVM** uses the host CPU's virtualization support. The current comparison needs KVM runs to report boot speed.
- **Not measured** means no valid timing samples were collected. It does not mean zero milliseconds.
- **`n`** is the number of valid samples. A row with `n=0` has no average, median, or percentile to report.

## What the timing checkpoints mean

| Table label | Plain-language meaning |
|---|---|
| Kernel → PID 1 | Time from kernel startup until the init manager, the first user-space process, starts |
| PID 1 → login prompt | Time from init-manager startup until the console displays `login:` |
| Boot → login prompt | Time from starting the guest until the console displays `login:` |
| Login prompt → shell prompt | Time from the visible login prompt until a user's command shell is ready |
| Command response | Time for the named management command to return a result |
| Shutdown complete | Time until the guest reports that poweroff has finished |
| Services ready / workload ready | Time until the test's required services report readiness; this is not necessarily full desktop readiness |

## How to read summaries

- **Median** is the middle result after sorting the runs. Half the runs were faster and half were slower.
- **Mean** is the arithmetic average. A few unusually slow runs can move it more than they move the median.
- **Minimum–maximum** gives the fastest and slowest recorded runs.
- **P95** is the time at or below which 95% of the measured runs finished. **P99** uses 99% and needs more samples to be useful.
- **SD** means standard deviation. It describes how spread out the runs were around their average.
- **Paired runs** compare two systems using the same test setup in repeated rounds. A **paired difference** subtracts the value named second in that column from the value named first; follow the column heading for the exact order.
- A **95% interval** gives a range for uncertainty in the reported paired difference. If the interval crosses zero, the runs do not establish which side was faster for that measurement.
- When a cell shows two times separated by `/`, the column heading states which system is first. Do not assume the order is the same in every detailed report.

## Memory and file-size terms

- **RSS** is the process's resident RAM footprint, including shared pages.
- **PSS** divides shared pages among the processes that use them. It is a better estimate of each process's share, but it is still a memory snapshot rather than total system memory.
- **KiB** is 1,024 bytes. **MiB** is 1,024 KiB.
- **Stripped executable size** is the file size after debug-only information has been removed. It is not the amount of RAM the running service uses.

## Keep comparisons in context

Check the init-system version, guest distribution, kernel, workload, and test endpoint before comparing numbers. Historical runs use older Rynit releases and are not measurements of current Rynit. A row from one workload is not a universal ranking, and a smaller time or memory number does not by itself measure reliability, compatibility, or desktop readiness.
