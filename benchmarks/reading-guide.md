# How to read Rynit benchmark tables

This guide explains the terms used in the [benchmark overview](README.md), the project [README](../README.md), and the detailed reports under `benchmarks/results/`.

## First, check whether a number is a speed result

- **Basic boot check** means the virtual machine reached the test's required screen or service. It confirms the setup worked; it does not measure speed.
- **TCG** is QEMU's software-emulation mode. It is useful for checking that a system works, but its slower virtual timings are not counted as speed results.
- **KVM** is QEMU's hardware-accelerated mode. It is used for comparable speed runs.
- **No data / not measured** means no valid timing samples were collected. It does not mean zero milliseconds.
- **`n`** is the number of valid samples. A row with `n=0` has no average, median, or percentile to report.
- **ms** means milliseconds. 1,000 ms equals one second. In time and RAM tables, a smaller number means less time or memory; check the column title to see exactly what is being compared.

## What the timing checkpoints mean

| What the table measures | Plain-language meaning |
|---|---|
| Kernel start to init manager start | Time from kernel startup until the startup manager begins. The manager is the first main user-space program. |
| Init manager start to login prompt | Time from startup manager launch until the console shows `login:`. |
| VM start to login prompt | Time from starting the virtual machine until the console shows `login:`. |
| Login prompt to shell ready | Time from `login:` appearing until a user's command shell is ready. |
| Service command finish | How long a command that starts, stops, or checks a service takes to return. |
| Poweroff finish | Time from a shutdown request until the guest has powered off. |
| Required services ready | Time until the test's named services report that they are ready. This does not necessarily mean the desktop is ready. |

## How to read summaries

- **Median** is the middle result after sorting the runs. Half the runs were faster and half were slower. It is often easier to compare than an average when a few runs are unusually slow.
- **Mean** is the arithmetic average. A few unusually slow runs can move it more than they move the median.
- **Minimum–maximum** gives the fastest and slowest recorded runs.
- **P95** is the time at or below which 95% of the measured runs finished. **P99** uses 99% and needs more samples to be useful.
- **SD** means standard deviation. It describes how spread out the runs were around their average.
- **Paired runs** compare two systems using the same test setup in repeated rounds. A **paired difference** subtracts the second system's time from the first system's time; follow the column title for the exact order.
- A **95% interval** is an uncertainty range calculated from the paired runs. If the range includes zero (no difference), the test does not clearly show which system was faster for that measurement.
- When a cell shows two times separated by `/`, the column heading states which system is first. Do not assume the order is the same in every detailed report.

## Memory and file-size terms

- **RSS** is the process's resident RAM footprint, including shared pages.
- **PSS** divides shared pages among the processes that use them. It is a better estimate of each process's share, but it is still a memory snapshot rather than total system memory.
- **KiB** is 1,024 bytes. **MiB** is 1,024 KiB.
- **Stripped executable size** is the file size after debug-only information has been removed. It is not the amount of RAM the running service uses.

## Keep comparisons in context

Check the init-system version, guest distribution, kernel, workload, and test endpoint before comparing numbers. Historical runs use older Rynit releases and are not measurements of current Rynit. A row from one workload is not a universal ranking, and a smaller time or memory number does not by itself measure reliability, compatibility, or desktop readiness.
