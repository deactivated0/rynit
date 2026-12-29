# Logical and physical-core boot job limits in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Artix r25 adds an optional core-count job cap based on the manager's effective
affinity and Linux's SMT sibling groups. The default uses available logical
parallelism. The Rust tests cover sparse CPU masks, malformed and overlapping
sibling lists, and unavailable topology. The packaged VM smoke suite and
Dinit recovery both passed. [Configuration guide](../../../docs/scheduling.md#cpu-topology) · Smoke test · Dinit recovery

Two additional boots exercised the packaged PID 1. Restricting its affinity
to two siblings of one guest core selected one startup job. Hiding the CPU
topology sysfs files in a disposable guest triggered the fallback and selected
four startup jobs. Both reached full target readiness and shut down cleanly.
Restricted trace · Fallback trace

The measured guest had four vCPUs as two cores with two threads each. The
harness paused QEMU before boot, obtained the four vCPU thread IDs through
QMP, pinned them to host CPUs `2,8,3,9` on the Ryzen 5 3600 and read back each
affinity mask. QEMU's helper threads and unrelated host tasks retained their
normal scheduling. The host file caches and background activity were
uncontrolled. [QEMU CPU topology options](https://www.qemu.org/docs/master/system/invocation.html) · [QMP reference](https://www.qemu.org/docs/master/interop/qemu-qmp-ref.html)

Both variants boot the same image, kernel, initramfs and service graph
under static critical-path priority. The console fixture uses three chains
of real arithmetic and synchronized filesystem writes. Under CPU pressure,
four additional arithmetic workers run throughout startup. The runner
alternates variant order and verifies the effective job cap, completion of
all workload units, and read-only root on shutdown. Time is measured from
manager entry until the complete target is ready. The timed workload covers
services, with no desktop or gaming measurements. Pilot samples

## Results

The two pressure conditions completed 30 pairs each. Differences are the
physical-core cap minus the logical cap. The lower cap delayed median paired
readiness without background pressure. Under CPU pressure the interval
crossed zero. Rynit retains logical concurrency as its default. Full statistics · Idle samples · CPU pressure samples · [Paired differences](paired-differences.svg) · Configuration and image hashes

| Background pressure | Logical median | Core-cap median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Idle | 520.5 ms | 543.5 ms | +34.0 ms | +29 to +39 ms |
| Four CPU workers | 721.5 ms | 762.0 ms | +31.5 ms | −9 to +106 ms |

The first recording attempt for CPU pair 27 stopped when the host workspace
ran out of space. The harness preserved its partial trace and resumed at
pair 27 after the generated debug cache was moved to temporary storage.
All 56 already-completed pairs were retained. The statistics use complete
pairs, with the failed recorder attempt available separately. Interrupted trace

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.graph-r24.qcow2 --output vm/state/artix.topology-r25.qcow2
python3 benchmarks/topology_schedule.py --host-cpus 2,8,3,9 --pairs 30 \
  --image vm/state/artix.topology-r25.qcow2
python3 benchmarks/topology_schedule.py --host-cpus 2,8,3,9 --verify \
  --image vm/state/artix.topology-r25.qcow2
python3 benchmarks/schedule_plot.py RUN_DIRECTORY paired-differences.svg
```

Pass two available SMT sibling pairs in guest CPU order when reproducing on
another host. The harness validates the input against host sysfs.
