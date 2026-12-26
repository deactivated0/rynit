# Persistent log validation

The same disposable Artix overlay was used for both boots. The host benchmark launcher supplied four KVM vCPUs, 4 GiB of RAM and the guest's stock Artix kernel. The lab deliberately configured 4 KiB log segments, a 64 KiB archive and synchronized batches.

- The first boot verified a live follower, unit and priority filtering, rotation, manager responsiveness with the writer stopped, a loss report after the writer resumed, and recovery after killing and restarting the writer. At the end of that boot the log archive held 61,153 bytes.
- The second boot read the previous boot's record and kernel boot ID, verified that it was absent from the current boot view, vacuumed the old archive and confirmed the writer could append and seal a new segment. Both boots shut down with their root filesystem remounted read-only.
- The ordinary Rynit smoke test and the Dinit GRUB recovery boot passed on the same packaged guest image.

The tests were run with `vm/lab.py --timeout 75 test logging --image vm/state/artix.logging.clean.qcow2`. The first boot trace, second boot trace, ordinary smoke trace and Dinit recovery trace retain the guest output.

The stripped PID 1 executable was 730,088 bytes in the updated Artix package, compared with 709,608 bytes in the previous package. The archive writer is a separate executable shipped in `rynit-tools`.

A separate console boot run completed all 30 boots with the optional writer disabled. Median manager initialization was 11 ms, median readiness was 34 ms from manager entry and median serial login was 2,289 ms from QEMU launch. The smoke test measured 2,712 KiB RSS and 1,381 KiB PSS for the manager. The previous and current boot series used different image contents and uncontrolled host cache conditions, so they do not isolate logging's cost.

Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)
