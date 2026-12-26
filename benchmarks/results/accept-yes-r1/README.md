# Accept=yes socket service validation

This result validates native stream `Accept=yes` behavior on the current Rynit source. The r3 deployment is the final run after making listener acceptance nonblocking and excluding accept-mode listener FDs from the service environment.

- The full Rust workspace test suite passed (185 tests); strict Clippy and formatting checks passed.
- A manager integration test started two Unix stream clients close together and verified that two independently supervised `/bin/cat` executions echoed the correct request bytes. It also verified that an accept-mode process does not inherit `RYNIT_LISTEN_FDS`. A third connection exercised the shared echo-client fixture.
- `vm/lab.py deploy --linked` built the current release binaries and staged an Artix KVM image based on `artix-current-desktop-v57.qcow2`.
- `vm/lab.py test socket` passed on the r3 image. The guest reached `socket-lab.target`, verified accepted-stream stdin/stdout behavior, shut down with zero managed mounts, and did not force shutdown.
- `vm/lab.py test dinit` passed on the same r3 image and reached `DINIT_RECOVERY_READY`.
- `qemu-img check` reported no image errors for the r3 image.

Raw deployment, socket-test, and Dinit-recovery serial logs and JSON reports for r2 and r3 are retained beside this file and listed in `SHA256SUMS`. The current linked test image is `/tmp/rynit-lab-state/artix-accept-yes-r3.qcow2`. The VM test demonstrates one serialized process per accepted connection, not parallel service instances, templates, or physical network performance. The Artix package was not rebuilt for this milestone; the current release binaries were deployed directly into the disposable guest.
