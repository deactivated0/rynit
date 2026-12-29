# A plain-language guide to Rynit benchmark tables

This guide explains the labels used in the project README, the benchmark overview, and detailed experiment reports. A table records one particular test setup. Its numbers describe that setup; they do not automatically predict results on every computer.

## Start here

- Each **row** is a system, build, workload, or test run. The first column usually says which one.
- Each **column** says what was counted or timed. Read it before comparing the numbers.
- For time and memory, a **smaller number is lower**. That does not by itself prove a system is better overall.
- **Not measured** means there is no usable number. It never means zero.
- A **functional check** says the test reached its expected screen or service. It checks that the setup worked; it does not say how fast it was.
- **30 runs** means the test was repeated 30 times. Fewer runs can be useful for checking function, but are weak evidence for comparing speed.
- Compare two results only when they use the same workload, finish point, and sufficiently similar machine setup. Check the report's notes for differences.

## Boot and readiness times

| Table label | What it means |
|---|---|
| Kernel starts → init starts | Time from the Linux kernel beginning work until the program that starts services begins. |
| Init starts → `login:` appears | Time spent after the init program starts until the console shows a login prompt. |
| VM powers on → `login:` appears | Time from starting the virtual machine until its console shows the login prompt. |
| QEMU starts → `login:` appears | Time from the benchmark harness launching QEMU until the guest shows the login prompt. If QEMU loads the kernel directly, this does not include firmware or bootloader time. |
| `login:` appears → shell can run commands | Time from the prompt appearing until a user has logged in and can run a command. |
| Services ready / target ready | Time until the services selected for that test report that they are ready. This does not automatically mean a user can log in or that a desktop is ready. |
| Desktop ready | Time until the desktop components named by that test report are running and usable for its checks. |
| Service command response | How long a control command takes to return. Unless the report says otherwise, this is not the same as the service doing all of its work. |
| Shutdown requested → VM is off | Time from asking the guest to shut down until the virtual machine exits. |
| Manager initialization | Time for the init program to set up its manager. This is only one part of the full boot. |

Times use one of these units:

| Unit | In everyday terms |
|---|---|
| ns (nanosecond) | One billionth of a second. Used for tiny code operations. |
| µs (microsecond) | One millionth of a second. 1,000 µs = 1 ms. |
| ms (millisecond) | One thousandth of a second. 1,000 ms = 1 second. |

## Typical and unusual results

| Term | Plain meaning |
|---|---|
| Median | The middle result after sorting runs from shortest to longest. Half the runs are at or below it, and half are at or above it. |
| Mean / average | Add the results and divide by the number of runs. One unusually slow run can pull the average upward. |
| Min–max / range | The fastest and slowest results seen in the test. |
| SD / standard deviation | A measure of how much results varied. A larger value means runs were less consistent. |
| P95 / 95th percentile | The value at or below which 95% of the measured runs finished. It describes the slower end of the results. |
| P99 / 99th percentile | The value at or below which 99% of measured runs finished. It needs many runs; 30 runs are not enough for a useful P99. |
| `n` / sample count | Number of usable runs included in the result. Failed or incomplete runs should be described separately. |
| Paired runs | Both options are tested in repeated rounds under the same setup, so each round can be compared with its matching round. |
| Paired difference: A minus B | The report subtracts B's result from A's result in each matching round. For a time measurement, a negative result means A took less time than B. |
| 95% interval / uncertainty range | A range showing how uncertain the measured difference is. If it crosses zero, the runs do not clearly show which option was lower. That does not prove they are exactly equal. |
| Bootstrap interval | An uncertainty range estimated by repeatedly re-sampling the recorded runs. It is still limited by the amount and quality of the original data. |

Some tables combine several summaries in one cell, for example `median (mean, min–max, SD, P95)`. The labels inside the parentheses follow the definitions above. If a table says `A − B`, keep that subtraction order in mind before deciding which result is lower.

## RAM and other resource measurements

| Term | Plain meaning |
|---|---|
| RSS | RAM mapped by a process, including memory pages it shares with other programs. Shared pages can therefore be counted more than once across processes. |
| PSS | RAM attributed to a process after shared pages are divided among the programs using them. It is a fairer per-process estimate, but still is not the computer's total RAM use. |
| KiB | 1,024 bytes. |
| MiB | 1,024 KiB, or 1,048,576 bytes. |
| CPU time | Time a process actually spent running on a processor; it is different from wall-clock time while waiting. |
| CPU cycles / instructions | Hardware counts of processor work. They help explain a run but are not the same as seconds or user-visible speed. |
| Page faults | Times a program needed the operating system to map or load a memory page. Some are normal and do not mean a crash. |
| Context switches | Times the processor stopped running one task and started another. |
| Wakeups | Events that make a sleeping task runnable. More wakeups can mean more background activity, but the number alone does not measure its impact. |
| PSI / pressure stall | Kernel counters for time tasks were delayed because CPU, memory, or storage was under pressure. A larger pressure value means more waiting in that test. |
| Threads / processes / file descriptors | Counts of running execution paths, programs, or open kernel-managed handles. These are counts, not time measurements. |
| Allocation | A request for memory from an allocator. Fewer allocations can reduce work, but only measured end-to-end results show whether users benefit. |

## Build and experiment labels

| Label | Plain meaning |
|---|---|
| Static / adaptive scheduling | Static uses the configured ordering and estimates. Adaptive can change scheduling using collected information or current conditions. |
| Sync / async launch | Sync waits for the launch result in the current path; async lets the manager continue while it completes. The report defines the exact measured boundary. |
| Capped / uncapped | A workload limit is applied or not applied. Check the report for what resource was limited. |
| Text / compiled graph | Services are read from their human-readable files, or from a generated cache of those definitions. |
| Baseline / candidate | The existing version being compared with a proposed change. “Candidate” does not mean it was accepted; the report says whether it was kept. |
| ns/call | Nanoseconds for one call of a small code operation. This microbenchmark is not a full boot time. |
| Stripped binary size | Disk space used by the executable after debug-only information was removed. It is not the RAM used while running. |
| LTO | A compiler option that can optimize across more of the program when linking. |
| PGO | Profile-guided optimization: compiler decisions use information gathered from a representative run. |
| `opt-level` | Rust compiler optimization setting. `s` and `z` try to reduce file size; `3` prioritizes runtime speed. Results depend on the program and workload. |
| SHA-256 | A fingerprint used to check whether a file matches the recorded artifact. It is not a speed score. |
| QEMU exit code | Whether the virtual-machine process exited successfully. Read the guest checks too: an exit code alone does not show every service worked. |

## Emulation and hardware acceleration

- **KVM** lets QEMU use the host processor's virtualization support. It is required for the project's controlled boot-speed comparisons.
- **TCG** is QEMU's software emulation. It is useful for checking boot, recovery, and service behavior, but its timing is not a fair measure of real boot speed.
- A VM test without a physical graphics card does not measure real gaming or GPU performance.

## A quick check before trusting a comparison

1. Check which Rynit and competitor versions were tested.
2. Check the distribution, kernel, services, VM settings, and the event the timer ends at.
3. Check how many valid runs were included and whether failed boots are reported.
4. For a paired difference, read the subtraction order and the uncertainty range.
5. Read the limitations below the table. A result can describe one workload well without ranking systems for every computer.
