# Current-source restart policy validation r1

The current source was built inside an isolated Artix guest as
`rynit 0.1.0-54` (the prior package image was `0.1.0-53`). Its PKGBUILD check
passed 145 tests. The installed image then passed the Artix
`restart-policies` target and a separate Dinit recovery boot under QEMU/KVM.
QEMU snapshot and disposable linked-overlay modes isolated test writes from
the installed image.

Validated in the guest:

- `on-success` restarts after a successful exit.
- `on-failure` does not restart a clean exit and does restart a nonzero exit.
- Signal exits and watchdog expiry exercise abnormal, abort, and watchdog
  restart behavior.
- A separate guest test configured `RestartSec=250ms` and verified that the
  first two retry intervals increased. It measured 375.8 ms and 554.9 ms from
  process start to process start, including the 50 ms test command runtime and
  guest scheduling overhead. Bounds account for this overhead; these are
  functional timing checks, not precision benchmarks.
- The host target was reached, root was remounted read-only, no managed mounts
  remained, and shutdown was not forced.

Rynit reported manager initialization in 472 ms and target readiness in
973 ms in the restart-condition boot; the separate delay test reached its
target in 464 ms. Dinit recovery reached its marker and serial login. Rynit shutdown was
not forced, remounted root read-only, left zero managed mounts, and exited
QEMU with status 0. These are single-run functional-test timings, not
benchmark claims. `qemu-img check` reported no image errors. The deploy wrapper
installed the packages and its guest reported `RYNIT_DEPLOY_COMPLETE`; its
optional package-export phase stopped at the former 2 GiB preflight. A
standalone export command with a 1.5 GiB scratch preflight then successfully
exported the three current core packages, which are retained in the r2 package
artifact directory. The QCOW2 remains transient in `/tmp`. Reports and serial
transcripts are retained here with SHA-256 sums.
