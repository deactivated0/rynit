# Boot scheduling

Rynit defaults to a static critical-path priority based on each unit's `StartupEstimate`. The scheduler continues to honor dependency readiness and the configured startup concurrency. Start an instrumented boot with `rynit.learn=1`, then run `rynalyze learn` after the boot target reaches readiness. Repeat on at least two boots with the same target, CPU count, and startup job limit to establish an estimate.

Add `rynit.schedule=adaptive` to opt into using learned estimates. It also collects a new sample that `rynalyze learn` can save after boot. User managers accept `--learn` and `--schedule adaptive` with the same semantics. Specify `rynit.jobs=N` at boot or `--jobs N` in a user manager to fix the concurrency cap. The selected policy leaves resource limits and service requirements in effect.

PID 1 measures the first successful activation of each service in the boot closure, from launch until the service's readiness condition is satisfied. It excludes targets and services that had to restart before readiness. The snapshot freezes when the entire target reaches readiness. Reloading the graph discards the snapshot. Collection runs in memory, and the separate `rynalyze` process publishes the profile transactionally. Re-running the trainer in the same boot cannot count the same observations twice.

Profiles are versioned and scoped to the boot target, available CPU count, overall job limit, and any storage startup limit. Individual estimates are keyed to the loaded unit definition. Two matching observations are required before using an estimate. The trainer weights the previous estimate at 75% and bounds each new measurement to between one quarter and four times that estimate. The adaptive scheduler calculates the longest estimated downstream path among the units in the active boot closure. For units without a usable estimate, it uses the configured static cost. Missing, unreadable, or wholly stale profiles select the static policy. The serial readiness marker reports the effective policy and the number of estimates used.

System profiles live in `/var/lib/rynit/scheduler`. User profiles live under `$XDG_STATE_HOME/rynit/scheduler/` or `~/.local/state/rynit/scheduler/`. The estimate reflects the observed operating conditions. Editing an external executable can change its startup behavior without changing the unit definition, so retrain after significant changes to the workload or guest hardware.

Profile files are optional local caches using the `RYNIT-SCHEDULE-1`
version marker. The filename scopes a profile to its target, available CPU
count, overall job limit, and optional storage job limit. The header also
records the last boot UUID and manager epoch. Unit entries contain a unit
name, a 16-digit hexadecimal definition fingerprint, startup duration in
microseconds, and an observation count. Readers reject files over 1 MiB,
more than 4,096 entries, duplicate or invalid unit names, invalid timing
values, and mismatched context. Missing, wholly stale, unreadable, or invalid
profiles leave the manager on the static policy; `rynalyze learn` replaces an
invalid profile when it saves valid observations. The writer serializes
updates with a lock, syncs a private temporary file, atomically renames it,
and syncs the profile directory.

The learned policy changes priority within the selected overall concurrency cap. Load-dependent adjustment during startup has separate release gates. A 30-pair Artix Labwc session study measured desktop-ready time from authenticated login; adaptive's paired median was 67.7 ms faster, but the 95% interval ranged from 237.2 ms faster to 276.9 ms slower and included zero. The adaptive user-manager readiness median was 23 ms slower. This does not establish a repeatable desktop benefit, so static remains the default. The KVM/Pixman result does not measure physical graphics or gaming performance. [Desktop scheduler study](../benchmarks/results/artix-desktop-scheduler-r30/README.md)

A current-release Artix KVM comparison ran 30 matched pairs for each of four
console workload conditions with the job cap fixed at two. It isolates learned
priority ordering from pressure-aware concurrency. The paired median favored
adaptive by 114.5 ms at idle (95% bootstrap interval 55.5–160.5 ms faster),
while CPU, memory, and storage intervals crossed zero. All 240 evaluation
boots reached the complete workload readiness check and shut down cleanly.
This is one synthetic service graph, not an end-to-end or desktop result;
static remains the default. [Current-release study and raw data](../benchmarks/results/scheduler-current-r58-r1/README.md)

A production `0.1.0-61` Artix image was tested in 30 alternating static/adaptive
pairs under each of four conditions. The base image, kernel, initramfs, guest
resources, and two-job cap matched across all conditions; each condition used
three training boots and the same learned-profile procedure. Adaptive was
599.5 ms slower at the paired median under idle load (95% bootstrap interval
441–771 ms later; 4/30 pairs faster) and 511.5 ms slower under bounded memory
pressure (275.5–630 ms later; 6/30 faster). CPU pressure did not establish a
winner (+195 ms, interval −61.5 to +315.5; 11/30 faster). Storage pressure
also did not establish a winner (−148.5 ms, interval −280.5 to +99; 17/30
faster). All 240 evaluation boots and 12 training boots reached their checks
and shut down cleanly; memory PSI `some` was positive in every memory run.
Because learned priority did not win consistently, static remains the default.
The test used one synthetic workload on a 33-layer QCOW2 image on a Ryzen 5
3600 host and does not establish desktop or gaming performance. [Production
r61 results, raw samples, and checksums](../benchmarks/results/scheduler-production-r61-r1/README.md)

## CPU topology

The default job limit follows available logical CPUs. Select it explicitly
with `rynit.jobs=logical` or `--jobs logical`. Set `rynit.jobs=cores` on the
Rynit kernel command line, or `--jobs cores` for a user manager, to count
physical cores available at manager startup. The manager checks its effective
CPU affinity and counts each group of SMT siblings that intersects that
affinity once. The cap also respects the usual available logical parallelism
and stays between 1 and 64. [Linux CPU topology interface](https://docs.kernel.org/admin-guide/abi-stable-files.html#abi-file-stable-sysfs-devices-system-cpu)

The core count is a one-time input. It applies to starting services and
leaves service CPU affinity and SMT settings under their existing control.
When topology discovery fails, the manager reports `cores-fallback` and uses
the available logical CPUs. The serial readiness record reports the effective
cap and the selected source. A numeric cap continues to select the requested
value directly. The learned scheduler and storage limit work with each mode.
[SMT benchmark](../benchmarks/results/topology-r25/README.md)

## Pressure-aware concurrency

The optional `--concurrency adaptive` user-manager argument or
`rynit.concurrency=adaptive` kernel argument enables a pressure-aware cap. The
configured `rynit.jobs` value remains the upper bound. At eligible service
launches, Rynit compares kernel CPU and memory PSI cumulative stall time across
100 ms or longer intervals. Memory `some` stalls at 10% halves the current cap
(rounded up), down to one; memory `full` stalls at 1% caps it at one. Otherwise,
CPU `some` stalls at 20% halves the current cap (rounded up), with a floor of
two. When pressure clears, the cap increases by one slot per sample up to the
configured maximum. Sampling occurs only while a launch candidate is waiting,
and only when at least 100 ms have passed. Missing, unsupported, or malformed
PSI data leaves the configured cap as the fallback. Static concurrency remains
the default. The readiness record reports the configured maximum, last
effective cap, and minimum cap observed. This policy does not change service
cgroups or throttle services that are already running; it only delays starting
additional units. It needs repeated workload-specific matched Artix KVM tests
before any default change.

A production Artix `0.1.0-61` follow-up held priority ordering static and
compared only concurrency admission across 31 alternating pair IDs per
condition. The trace-validated paired median difference (adaptive minus
static) was +6 ms at idle (95% bootstrap interval -51.5 to +44 ms), +412 ms
under CPU pressure (+230 to +507 ms), +409 ms under memory pressure (+305 to
+520 ms), and -26.5 ms under storage pressure (-73 to +5.5 ms). Idle and
storage intervals include zero; adaptive was slower under CPU and memory
pressure. It reduced the minimum queue cap to one in all CPU and memory boots,
but this did not improve target readiness. Thirty complete trace-backed pairs
remain for idle and storage, and 31 for CPU and memory. One idle attempt timed
out before PID 1 during ext4 journal recovery; one storage static result lacked
its serial trace and is excluded. Static remains the default. The run used a
33-layer production image on a Ryzen 5 3600 with four guest CPUs and 4 GiB RAM;
it does not compare another init system or measure desktop or gaming
performance. [Report, plot, raw samples, and checksums](../benchmarks/results/concurrency-production-r61-r1/README.md)

A follow-up source build raised the CPU-pressure minimum from one launch to two.
Across 30 matched CPU-pressure pairs, adaptive readiness was 57 ms slower at
the paired median (95% bootstrap interval −59 to +157.5 ms), with 13 of 30
pairs faster; the interval includes zero. The observed minimum was two jobs for
adaptive and four for static. This confirms that the cap change engages, but
does not establish a readiness advantage. The optional policy remains
opt-in. Run settings, all paired samples, traces, and checksums

Adaptive PSI state is included in the supported PID 1 re-execution handoff:
the saved reader availability, stall baselines, monotonic sample time, and
current cap are validated and restored with their inherited descriptors. One
Artix KVM test re-executed PID 1 with adaptive concurrency, an encrypted
filesystem, and swap active; it verified the same PID 1 and storage identities
afterward. This validates handoff behavior only and provides no evidence that
adaptive concurrency improves boot time. [Adaptive re-exec report](../benchmarks/results/reexec-adaptive-pressure-artix-r1/README.md)

## Storage startup admission

Add `rynit.storage-jobs=N` to the kernel command line or `--storage-jobs N` to a user manager. The limit ranges from 1 to 64 and is bounded by the overall startup job limit. Without this option, all ready units share the same startup queue.

With the limit enabled, mount, automount and swap startups use the storage queue. A readiness-based service can opt in with `StartupClass=storage` in its `[Service]` section. Use it for a oneshot, notify, or forking service whose startup does significant storage work. The slot becomes available when the service leaves the starting state. Ongoing I/O from ready services is outside startup admission.

The dispatcher chooses the highest-ranked eligible unit across the queues. When the storage limit is reached, independent work can use any remaining startup slot. Dependency ordering, deadlines and restart policy still apply. The serial readiness record includes the effective overall and storage limits. Capped learned profiles use separate filenames, and releases before the introduction of `StartupClass` require fresh timing samples. [Storage admission results](../benchmarks/results/storage-admission-r20/README.md)

Thirty-pair CPU, idle, storage, and bounded-memory studies found no repeatable
readiness-time improvement over static admission. Under CPU pressure, adaptive
reduced the launch cap to one in every boot; the paired median difference was
+11 ms (adaptive slower), with a 95% bootstrap interval from -140.5 to +185.5
ms. Under memory pressure, it also reached one job in every boot; the paired
median difference was -67 ms, with an interval from -167 to +161 ms. The
memory fixture confirmed positive global PSI `some` deltas in all 60 runs. At
idle and under storage pressure, both policies stayed at four jobs; paired
median differences were +39.5 ms and +53 ms respectively, and both intervals
included zero. Static admission remains the default. The reports link raw logs
and configuration: [CPU pressure](../benchmarks/results/concurrency-cpu-r30/README.md),
[idle](../benchmarks/results/concurrency-idle-r30/README.md), [storage pressure](../benchmarks/results/concurrency-storage-r30/README.md),
[memory pressure](../benchmarks/results/concurrency-memory-r30/README.md).

## Matched KVM study

```sh
vm/lab.py deploy --build-in-guest --base vm/state/artix.logging.clean.qcow2 \
  --output vm/state/artix.scheduler.qcow2
benchmarks/schedule.py --image vm/state/artix.scheduler.qcow2 --pairs 30
benchmarks/concurrency.py --image vm/state/artix.scheduler.qcow2 --pairs 30
```

The harness trains each pressure condition separately. It then boots both policies from the same trained read-only backing image, alternating order on successive pairs. Each timed boot uses a disposable write overlay and enables the same timing instrumentation. The workload combines three chains of real arithmetic and synchronized filesystem writes. CPU pressure starts up to four arithmetic workers. Storage pressure runs sustained synchronized writes in a VirtIO guest disk. The bounded memory profile touches 512 MiB under a 256 MiB `MemoryHigh` and 768 MiB `MemoryMax` cgroup and records PSI deltas. The idle condition keeps the workload topology and uses no background pressure workers.

Checks require the correct effective policy and pressure worker count, readiness of every workload unit, and a synchronized shutdown. The harness retains raw serial logs, training results, per-run timings, the guest image hashes, and paired differences. The study uses the serial console for reporting and leaves login out of the workload. The console-login milestone is measured separately by the ordinary boot benchmark. Desktop behavior and comparative performance against other init systems require different runs.

## Current release desktop policy check

Rynit `0.1.0-68` was tested in 30 counterbalanced static/adaptive pairs on the same Artix image with three profile-training boots. Each training boot recorded six startup durations. All 60 evaluation boots reached authenticated login and the Labwc/PipeWire desktop-ready marker, and shut down cleanly. Static median login-to-desktop readiness was 7,300.4 ms; adaptive was 7,343.8 ms. The paired adaptive-minus-static median was +41.1 ms (95% bootstrap interval −12.1 to +113.1 ms; adaptive faster in 10/30 pairs). Because the interval includes zero, this run does not establish a winner; static remains the default. Adaptive's median desktop user-manager readiness was 59.5 ms versus 38.0 ms for static.

This is a headless QEMU/KVM run with Labwc/Pixman on a Ryzen 5 3600 host, not a physical GPU, gaming, or native boot measurement. Host page-cache state was uncontrolled. The full configuration, per-boot JSON, serial traces, plot, and checksum manifest are in the current-r68 report.
