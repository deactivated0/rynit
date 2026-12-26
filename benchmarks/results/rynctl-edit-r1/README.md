# `rynctl edit` and user enablement: Artix VM validation

## Configuration

The Artix x86_64 guest ran under QEMU/KVM with four host-passthrough vCPUs, 4 GiB RAM, VirtIO storage, and a disposable linked QCOW2 overlay. The final guest-side package build produced `rynit 0.1.0-47`, `rynit-services 0.1.0-47`, `rynit-tools 0.1.0-47`, and `rynit-artix 0.1.0-17`. Package artifacts and the overlay remain in `$HOME/.cache/rynit-vm` to avoid filling the Games2 filesystem.

## Results

- `rynctl --user edit quickshell` edited the user unit through a controlled test editor, validated the edited file, and reloaded the running user manager. The same session then exercised `enable --now` and `disable --now` against the unit. Quickshell itself was replaced by `/usr/bin/sleep`; this checks Rynit unit management, not Quickshell or rendered graphics.
- System-scope `rynctl edit default.target` seeded `/etc/rynit/system/default.target`, launched the test editor without a shell, and completed `daemon-reload`.
- The Rynit smoke test completed its service, failure, cgroup, logging, and poweroff checks. The kernel powered off with the root filesystem read-only and no managed mounts remaining.
- The separately selectable Dinit recovery entry reached its console login.
- The workspace test suite and `cargo fmt --all --check` passed on the source used for `rynit 0.1.0-46`.

The first smoke attempt exposed a readiness race in its ExecStartPost cancellation fixture: a marker was written immediately before `exec`, so the test could issue stop while the shell was still transitioning. The fixture now waits until both cgroup processes are the expected `/usr/bin/sleep` executable. Both the refreshed r50 fixture and the final r51 package image passed and logged `RYNIT_EXEC_START_POST_VERIFIED`. `raw/first-smoke-r49.*` preserves the failed initial attempt; the corrected passing runs are also retained.

## Evidence

`raw/` contains the serial transcripts and machine-readable VM summaries for the package build, desktop session, Dinit recovery, and smoke boot. `SHA256SUMS` covers those files. The desktop session is headless, so this run makes no claim about rendered pixels, real Quickshell behavior, Radeon performance, or game frame times.
