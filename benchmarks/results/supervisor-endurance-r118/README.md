# PID 1 IPC, memory, and descriptor endurance

The Artix guest completed a 554-second endurance run on the packaged Rynit image. The driver performed 6,050 `is-active` IPC requests and 610 one-shot service starts. It checked service-cgroup removal after each of the 600 measured lifecycle cycles and after the warm-up cycles. Every 9-second interval it recorded PID 1 fd count, RSS, PSS, and thread count.

All 60 samples reported 12 open descriptors, 3,440 KiB RSS, 2,112 KiB PSS, and one thread. The measured maximum RSS/PSS stayed at baseline, below the test's 8 MiB growth bound. All measured cgroups were removed. The guest reached `RYNIT_ENDURANCE_TEST_COMPLETE`, then shut down without forcing cleanup, remounted the root filesystem read-only, and left zero managed mounts. QEMU exited with status 0.

The test ran as a service in a disposable QEMU/KVM overlay over Artix image r116; its setup only installs temporary test units and the test script into that overlay. The backing image passed `qemu-img check` after the run and retains the Dinit recovery entry. This single-guest run establishes short-duration stability for this workload; multi-hour endurance, memory pressure, and cross-kernel repetitions remain release work. The first harness attempt exposed a serial prompt framing bug and was not counted; the final run below passed the corrected end-to-end verifier.

```sh
python vm/lab.py --timeout 900 test endurance \
  --image vm/state/artix.shutdown-interrupt-r116.qcow2
```

Evidence: guest setup trace · 60-sample serial trace · machine-readable shutdown report.
