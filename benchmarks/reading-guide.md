# How to read Rynit benchmark tables

This guide explains the terms used in the [benchmark overview](README.md), the project [README](../README.md), and the detailed reports under `benchmarks/results/`.

## A quick way to read a table

1. Pick a row for the init system you care about.
2. Read the column title to see exactly what was timed or counted.
3. Compare numbers only when the unit, test, and checkpoint match.

For time or memory, smaller numbers mean less time or RAM. **No data** means a measurement was not collected; it never means zero. Current boot-speed rows have no valid timed runs, so they cannot tell us which init system is faster. Older results are labeled with the Rynit version they used.

## First, check whether a number is a speed result

- **Basic boot check** means the virtual machine reached the test's required screen or service. It confirms the setup worked; it does not measure speed.
- **TCG** is QEMU's software-emulation mode. It is useful for checking that a system works, but its slower virtual timings are not counted as speed results.
- **KVM** is QEMU's hardware-accelerated mode. It is used for comparable speed runs.
- **No data / not measured** means no valid timing samples were collected. It does not mean zero milliseconds.
- **`n`** is the number of valid samples. A row with `n=0` has no average, median, or percentile to report.
- **ms** means milliseconds. 1,000 ms equals one second. In time and RAM tables, a smaller number means less time or memory; check the column title to see exactly what is being compared.

## What the timing checkpoints mean

| Short timing label | What was timed |
|---|---|
| Kernel starts → startup manager begins | From kernel startup until the program that starts services begins. |
| Startup manager begins → login prompt | From startup manager start until the console shows `login:`. |
| VM starts → login prompt | From starting the virtual machine until the console shows `login:`. |
| Login prompt → shell ready | From `login:` appearing until the command shell is ready. |
| Service command starts → finishes | How long a start, stop, or status command takes to return. |
| Shutdown requested → VM powers off | From the shutdown request until the virtual machine is off. |
| Required services ready | Until the services named by that test report that they are ready. This does not necessarily mean the desktop is ready. |

## How to read summaries

- **Median** is the middle result after sorting the runs. Half the runs were faster and half were slower. It is often easier to compare than an average when a few runs are unusually slow.
- **Mean** is the arithmetic average. A few unusually slow runs can move it more than they move the median.
- **Minimum–maximum** gives the fastest and slowest recorded runs.
- **P95** is the time by which 95% of measured runs had finished. **P99** is the same idea for 99% of runs and needs more samples to be useful.
- **SD** means standard deviation: how much the results varied around their average.
- **Paired runs** compare systems in repeated rounds using the same test setup. A **paired difference** subtracts the second system's time from the first; the column title says which is first. For a time difference, a negative number means the first system took less time.
- A **95% interval** is a range showing uncertainty in the measured difference. If it crosses zero, the runs do not clearly establish which system was faster.
- Some older tables put two values in one cell separated by `/`. The heading says which system is first. Newer overview tables use separate columns to make this clearer.

## Memory and file-size terms

- **RSS** is the process's resident RAM footprint, including shared pages.
- **PSS** divides shared pages among the processes that use them. It is a better estimate of each process's share, but it is still a memory snapshot rather than total system memory.
- **KiB** is 1,024 bytes. **MiB** is 1,024 KiB.
- **Stripped executable size** is the file size after debug-only information has been removed. It is not the amount of RAM the running service uses.

## Keep comparisons in context

Check the init-system version, guest distribution, kernel, workload, and test endpoint before comparing numbers. Historical runs use older Rynit releases and are not measurements of current Rynit. A row from one workload is not a universal ranking, and a smaller time or memory number does not by itself measure reliability, compatibility, or desktop readiness.
