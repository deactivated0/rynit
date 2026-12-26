# Last-day calendar timer verification (Artix KVM r49)

This is functional verification in an isolated Artix x86_64 KVM guest. It is not a competitive boot benchmark.

## Results

- The in-guest Artix build installed `rynit 0.1.0-37`. Its test run passed 56 library tests and 21 manager integration tests, along with all other workspace package suites; no failures were reported.
- `OnCalendar=*-02-last 00:00:00` activated at the asserted month-end boundary in both common year 2035 (February 28) and leap year 2036 (February 29).
- Fractional calendar scheduling also passed in this guest: the `.375` timer fired at `.386652268`, 11,652,268 ns after its target boundary.
- The activation suite also passed persistent/periodic timer behavior, path triggers, and wall-clock rescheduling. QEMU exited 0; shutdown was not forced, the root filesystem returned read-only, and no managed mounts remained.
- The same package image booted the Dinit recovery entry to its console login and QEMU exited 0.
- The deploy log records clean qcow2 checks for the VM overlay and published image.

## Artifacts

- Raw serial traces and structured summaries are retained as `*.serial` and `*.json`.
- `packages/` contains the seven exported package artifacts from the in-guest build.
- The linked bootable image remains at `vm/state/artix.last-day-r49.qcow2`, backed by `vm/state/artix.fractional-calendar-r48.qcow2`; it is not duplicated here.
