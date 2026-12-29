# How to read Rynit benchmark tables

This guide explains the tables in the [benchmark overview](README.md), the project [README](../README.md), and the detailed reports under `benchmarks/results/`. The overview is meant for a quick comparison. Detailed reports include extra measurements so the results can be checked.

## A quick way to read a table

1. Pick the row for the system you want to understand.
2. Read the column title. It tells you what the number measures.
3. Compare two numbers only when they measure the same thing in the same kind of test.

For time or RAM, smaller numbers mean less time or memory. **Not measured** means no usable result was collected; it never means zero. The current boot-speed table has no timed runs, so it cannot tell us which system is faster. Older results name the Rynit version they tested.

## First, check whether a number is a speed result

- **Basic boot check** means the virtual machine reached the screen or service that the test expected. It shows that the setup worked, not how fast it was.
- **TCG** is QEMU's software-emulation mode. It can check whether a system works. Its times are not used to compare speed.
- **KVM** is QEMU's hardware-acceleration mode. The planned speed comparisons require it.
- **Not measured** means no valid timing was collected. It does not mean zero milliseconds.
- **`n`** is the number of usable test runs. If `n=0`, there is no timing summary to report.
- **ms** means milliseconds. 1,000 ms equals one second. Always check the column title to see which event the time belongs to.
- **Init system / startup program** means the program that starts and watches the computer's services.

## What the timing checkpoints mean

| Timer starts and stops at… | In everyday words |
|---|---|
| Kernel starts → startup program starts | Time from the kernel beginning to the service-starting program beginning. |
| Startup program starts → login prompt appears | Time from that program starting until the console shows `login:`. |
| VM starts → login prompt appears | Time from powering on the virtual machine until `login:` appears. |
| Login prompt appears → shell is ready | Time from `login:` appearing until a user can run a shell command. |
| Service command starts → finishes | How long a command such as `rynctl start` takes to return. |
| Shutdown requested → VM powers off | Time from asking the system to shut down until the virtual machine is off. |
| Required services ready | Time until the services named by the test report that they are running. This does not automatically mean the desktop is ready. |

## How to read summaries

- **Median** is the middle result when all runs are sorted from fastest to slowest. Half the runs took less time and half took more. It is less affected by one unusually slow run than an average is.
- **Mean** is the average of all runs. An unusually slow run can raise it.
- **Minimum–maximum** shows the fastest and slowest run.
- **P95** is the time by which 95 out of 100 runs would be expected to finish. **P99** uses 99 out of 100 and needs many more runs for a useful estimate.
- **SD** (standard deviation) is a number describing how much the runs varied. A larger SD means the times were less consistent.
- **Paired runs** test both systems in repeated rounds with the same setup. A **paired difference** compares the two times from each round. The column title says which system is subtracted from which. For time, a negative difference means the first named system took less time.
- A **95% uncertainty range** shows which differences still fit the results. If the range includes zero, the test does not clearly show that either system was faster.
- Some older tables put two values in one cell separated by `/`. The column heading tells you which system comes first. Newer overview tables put them in separate columns.

## Memory and file-size terms

- **RSS** is how much RAM is mapped into a process, including pages shared with other processes.
- **PSS** splits shared RAM between the programs using it. It estimates each program's share, but it is not the computer's total RAM use.
- **KiB** is 1,024 bytes. **MiB** is 1,024 KiB (1,048,576 bytes).
- **Stripped program size** is the executable file size after removing debug-only information. It is a disk size, not the RAM used while the program runs.

## Keep comparisons in context

Before comparing numbers, check the software versions, Linux distribution, kernel, services being started, and the event the timer ends at. Older runs used earlier Rynit releases. A result from one test does not rank systems for every computer. A lower time or RAM number alone does not tell you how reliable the system is or whether a full desktop is ready.
