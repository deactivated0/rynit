# Current-source PID 1 endurance run (r121)

The Rynit 0.1.0-48 Artix image completed a 554-second workload with 610 one-shot launches, 6,050 status IPC requests, and 60 spaced PID 1 resource samples. The VM used KVM, four vCPUs, and 4096 MiB RAM. The image/package versions and hashes are in `configuration.json`; `endurance.serial` contains the raw guest log.

## Measurements

- PID 1 held 12 file descriptors and one thread in all 60 samples.
- RSS stayed at 3,500 KiB in all samples.
- PSS ranged from 2,139 to 2,142 KiB, ending at 2,139 KiB.
- The run reached `endurance-lab.target`, powered off without forced shutdown, left the root read-only with zero managed mounts, and exited QEMU with status 0.

This is a stability run, not a boot performance comparison. The measured RSS and PSS are above the aspirational 2 MiB RSS and 1 MiB PSS targets.

## Harness revalidation

The first harness pass reported a missing final marker even though all 60 sample lines were present and QEMU completed clean poweroff. Shutdown raced the service output pipe and truncated its final summary and marker. The serial record retains that original harness error in `endurance.json`. The current host validator now gates on sample 60 but continues through VM exit; it validates every sample, stable descriptor count, one manager thread, bounded sample memory, absence of the guest failure marker, and orderly poweroff. The captured run passes those checks. `endurance_summary_complete` is false because the output summary line was truncated; the individual measurements remain intact.

## Reproduction

On a first run, use a filesystem with at least 24.5 GiB free for kernel extraction scratch for this 12 GiB virtual image, then run:

```sh
export RYNIT_LAB_STATE=/path/with/free-space/rynit-vm
python3 vm/lab.py --timeout 900 test endurance \
  --image "$RYNIT_LAB_STATE/artix.gaming-current-r121.qcow2"
```

The test script emits 60 samples at nine-second intervals. See [the endurance workload](../../../vm/guest-endurance-test.sh) and [the host result validator](../../../vm/lab.py).
