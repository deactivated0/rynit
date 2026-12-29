# Artix desktop service continuity during PID 1 re-execution

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Four independent KVM snapshot boots of the Artix r66 desktop guest reached a headless Labwc/PipeWire session and re-executed Rynit PID 1. All four runs preserved the same active system-service roster, restart counts, and each active service main PID plus Linux process start time. Six system-service processes were active in every run. The test requires NetworkManager, seatd, polkit, system D-Bus, elogind, and udevd; the identity census also includes the serial getty and every other active system service.

The existing session checks also preserved the user manager, session D-Bus, Labwc, PipeWire, and WirePlumber identities. Each desktop test completed its user-manager teardown, reached the test logout marker, and QEMU returned status 0. The same image's Dinit recovery entry reached its readiness marker and serial login, with QEMU status 0.

| Run | PID 1 init (ms) | Rynit target ready (ms) | Serial login (ms) | Desktop ready (ms) | Desktop process PSS (KiB) | Active system-service processes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1,036 | 6,372 | 6,987.630 | 18,418.306 | 51,941 | 6 |
| 2 | 300 | 6,490 | 6,272.884 | 18,479.954 | 52,053 | 6 |
| 3 | 233 | 5,359 | 5,981.702 | 17,782.545 | 51,722 | 6 |
| 4 | 344 | 5,927 | 6,271.142 | 17,657.765 | 51,872 | 6 |

These are functional timings from QEMU start for this image and workload, not comparative boot measurements. The desktop PSS is the six measured user-session processes in the JSON records; it excludes the additional system services.

## What the test checks

The supervised root fixture snapshots active system service units using authenticated rynctl --system queries immediately before and after daemon-reexec. For every active service except the trigger service that performs the re-exec, it compares active membership, MainPID, /proc/PID/stat start time when a main process exists, and NRestarts. Active one-shot services are represented with MainPID=0 and their restart count. It refuses the test if D-Bus, elogind, or udevd is missing or has no live main process.

The desktop fixture separately compares PID 1 start time, the user-manager PID, the session-bus owner PID, and the Labwc, PipeWire, and WirePlumber main PIDs. The guest harness rejects a missing or malformed service-census marker and requires at least three live system-service processes.

## Guest and test configuration

- Artix Linux x86_64, kernel 7.3.8-artix1-1, Rynit 0.1.0-66.
- KVM/Q35, four vCPUs, 4 GiB RAM, VirtIO disk and networking, QEMU serial console.
- The Rynit target explicitly starts NetworkManager, seatd, and polkit together with the Artix session target and the re-exec socket.
- NetworkManager 1.58.1-3 and seatd 0.9.3-1 were installed in the disposable guest. The deployment serial also records the polkit package version.
- Labwc ran with WLR_BACKENDS=headless and WLR_RENDERER=pixman; QEMU used no display output. No physical GPU, GPU passthrough, or gaming test was run.
- Each desktop run used a QEMU snapshot of the same QCOW2 image. The image and all scratch state are under $RYNIT_WORKSPACE/vm/state.

The package-install serial includes one post-transaction udev reload-hook warning: the deployment shell used init=/usr/bin/bash, so the hook could not connect to a running udev daemon. Pacman continued, the package queries and rynalyze verify passed, and later boots started udevd and passed the service-continuity test. This records package-hook behavior in the unbooted deployment environment; it is not evidence that the hook itself succeeded.

## Reproduction

From the repository root on Games2, deploy the desktop and re-exec fixtures into a new linked image:

    PYTHONPATH=vm python3 vm/lab.py --timeout 180 deploy --refresh-fixtures --vm-reexec-test --desktop-guest --linked --base vm/state/artix-r66-desktop.qcow2 --output vm/state/artix-r66-desktop-expanded-reexec-r4.qcow2

Run the desktop scenario four times; each invocation boots a fresh QEMU snapshot:

    PYTHONPATH=vm python3 vm/lab.py --timeout 180 test desktop-reexec --image vm/state/artix-r66-desktop-expanded-reexec-r4.qcow2

Check the retained Dinit recovery entry on that image:

    PYTHONPATH=vm python3 vm/lab.py --timeout 120 test dinit --image vm/state/artix-r66-desktop-expanded-reexec-r4.qcow2

Raw serial traces, per-run JSON, the Dinit recovery record, diagnostic failures, and the VM harness test log are in raw. Verify their manifest with:

    sha256sum -c benchmarks/results/reexec-desktop-artix-r4/SHA256SUMS

## Failures retained

Three earlier test attempts identified setup issues and remain in the raw evidence: the initial image lacked the re-exec target fixtures; a first census attempt incorrectly queried system IPC as the unprivileged desktop user; and a later target required NetworkManager before the VM installer included that optional Artix package. The fixture refresh, root-run census, and desktop package list were corrected before the four successful runs. A separate fixture-refresh deployment also caught missing test-only system service definitions before rynalyze verify; that path now stages the definitions explicitly.

## Scope

This validates one headless Artix desktop service combination and same-PID PID 1 re-execution. It does not cover SDDM re-execution, every possible Artix service set, physical Wayland rendering, gaming performance, or competitive boot performance. It makes no speed claim.
