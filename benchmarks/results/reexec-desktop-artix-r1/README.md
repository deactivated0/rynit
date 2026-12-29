# Headless desktop session across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Four independent Artix KVM snapshot boots reached an authenticated headless Labwc/PipeWire session, re-executed PID 1 from a supervised root service, and completed clean shutdown. Every success marker confirms unchanged identity for PID 1, the user manager, session D-Bus, Labwc, PipeWire, and WirePlumber. Dinit recovery reached its marker and serial login on the same saved-package image.

| Measurement | Result |
| --- | ---: |
| PID 1 initialization | 13–17 ms |
| Rynit test target ready | 1,095–1,734 ms |
| Serial login prompt | 3,026–3,408 ms |
| Headless desktop ready | 6,585–7,793 ms |
| User manager ready | 38–48 ms |
| Desktop process group | 86,008–86,416 KiB RSS; 52,924–53,212 KiB PSS; 24 threads |
| Desktop teardown | 5.306–10.672 ms |
| Dinit recovery login | 5,215.636 ms |
| QEMU status | 0 for all four desktop boots and Dinit recovery |

The desktop PSS above is for the six measured processes in each JSON report. These functional-test timings are not a boot benchmark or a comparison against Dinit. No GPU, passthrough, or game test was run.

Host validation passed: `cargo test --locked -p rynit`, strict all-target Clippy, `cargo check --locked -p rynit --examples`, guest shell syntax, and all 63 VM harness tests. The same-line getty readiness-marker regression test and both desktop re-exec readiness parser tests were rerun directly; all three passed.

## Re-exec fix

The first attempt was refused because `serial-getty.service` has `Console=yes`. The handoff validator also assumed every active service had manager-owned stdout/stderr log pipes. A console service owns its `/dev/console` descriptors in its own process and has no manager log pipes. The handoff now accepts zero manager-owned log sources for console services while continuing to require a live main pidfd, stable active lifecycle state, matching process identity, and any expected cgroup and notification descriptors. Four later boots verified that the six reported processes retained their identities through re-exec.

The two refusal traces are retained to show the failures encountered while adding this case. The successful serial trace contains:

```text
RYNIT_DESKTOP_REEXEC_SUCCESS pid1_same=1 user_manager_same=1 dbus_same=1 labwc_same=1 pipewire_same=1 wireplumber_same=1
```

## Reproduction

Replay the saved test-only package set into a disposable linked image from the saved Artix desktop base. The desktop test command was run four times against this image:

```sh
RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
CARGO_TARGET_DIR=/tmp/rynit-cargo-target \
PYTHONPATH=vm python vm/lab.py --timeout 120 deploy \
  --base /tmp/rynit-compare-r61/artix.r61.desktop-r20.qcow2 \
  --output /tmp/rynit-compare-r61/artix.r61.desktop-reexec-replay.qcow2 \
  --linked --vm-reexec-test \
  --install-packages $RYNIT_WORKSPACE/packaging/artifacts/2026-12-15-reexec-desktop-r1

RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
PYTHONPATH=vm python vm/lab.py --timeout 120 test desktop-reexec \
  --image /tmp/rynit-compare-r61/artix.r61.desktop-reexec-replay.qcow2

RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
PYTHONPATH=vm python vm/lab.py --timeout 120 test dinit \
  --image /tmp/rynit-compare-r61/artix.r61.desktop-reexec-replay.qcow2
```

The test package archives are saved in `packaging/artifacts/2026-12-15-reexec-desktop-r1`. The package replay deployment path was added to the VM harness so re-running these tests does not need an in-guest rebuild. The linked QCOW2 was disposable and was removed from `/tmp` after validation to recover temporary storage. Raw deployment and serial traces, JSON from all four boots, and SHA-256 checksums are stored here.

## Scope

This covers one synthetic headless Labwc/PipeWire user session, its system serial getty, and the listed service identities across same-PID re-exec in four boots. It does not establish coverage for every service in a normal Artix installation, a display manager, physical graphics, or gaming performance. It is a reliability result, not evidence that Rynit boots faster than Dinit.
