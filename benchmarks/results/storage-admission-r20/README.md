# Storage startup admission on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The stock Artix guest ran packaged Rynit `0.1.0-20` on four host-passthrough
vCPUs, 4 GiB RAM and VirtIO storage. Both variants used the same guest image,
static critical-path ranks, four overall startup slots and identical
configuration. One variant capped storage startups at one slot. The other
used the ordinary scheduler.

Three independent oneshots make synchronized writes to separate files. An
arithmetic service is eligible at the same time. The storage-pressure profile
adds a separate worker that writes and synchronizes a fourth file throughout
startup. The idle profile has no background worker. These are synthetic startup
workloads, and both variants must reach complete target readiness.

The guest reports each job's launch and successful completion times. The
harness checks the effective job limits, the readiness of all required units,
the absence of overlapping tagged startup intervals with the cap, and a
clean shutdown. The timing uses the guest's monotonic clock. Host file caches
and background activity are uncontrolled. The user-manager test verifies
that a queued high-priority disk job cannot block general work, including
with a live reload followed by stopping the running disk job.
[Admission settings](../../../docs/scheduling.md) · [Integration test](../../../crates/rynit/tests/manager.rs)

## Results

| Workload and metric | Uncapped median | Capped median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Idle, full target | 176.0 ms | 174.5 ms | −1 ms | −5 to +2 ms |
| Idle, arithmetic service | 167.0 ms | 168.5 ms | 0 ms | −1 to +4 ms |
| Storage pressure, full target | 177.5 ms | 177.0 ms | −1 ms | −3 to +3 ms |
| Storage pressure, arithmetic service | 170.0 ms | 170.0 ms | 0 ms | −4 to +2 ms |

All 30 pairs completed in the storage-pressure series and all 30 completed in
the idle rerun. Tagged startup intervals overlapped in every uncapped boot
and in none of the capped boots. The paired timing intervals include zero for
both readiness metrics. The measured workload did not establish a speedup,
so storage admission remains opt-in. [Paired differences plot](paired-differences.svg) · Storage-pressure samples · Idle rerun samples

The initial idle series completed 29 of 30 pairs. In pair 9 the kernel poweroff
message split the root-read-only field. The original recorder marked the
attempt incomplete. The decoder now reconstructs that record and a regression
test preserves the exact split. The first uncapped idle sample took 3,618 ms
and remains in the initial statistics. The storage-pressure series had no
recorded failures. Initial series · Interrupted serial line · Long idle sample

The packaged normal boot and Dinit recovery checks passed. Two capped training
boots produced usable adaptive estimates. A damaged capped profile fell back
to static scheduling and the same target reached readiness. These learning
checks validate profile scoping and failure recovery. Smoke trace · Recovery trace · Capped learning · Profile fault trace

## Reproduce

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.gaming-r2.qcow2 --output vm/state/artix.storage-r20.qcow2
python3 benchmarks/storage_schedule.py --pairs 30 --image vm/state/artix.storage-r20.qcow2
vm/lab.py test dinit --image vm/state/artix.storage-r20.qcow2
python3 benchmarks/schedule.py --storage-jobs 1 --pairs 1 --training 2 \
  --pressure idle --image vm/state/artix.storage-r20.qcow2
python3 benchmarks/schedule.py --storage-jobs 1 --verify-fallback \
  --image vm/state/artix.storage-r20.qcow2
```
