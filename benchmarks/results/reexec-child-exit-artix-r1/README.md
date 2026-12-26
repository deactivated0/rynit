# Re-exec child-exit recovery on Artix r66

**Result: passed on the final disposable image.** The test deterministically exits a supervised child after re-exec preflight and before `execve`. The replacement rejects the stale process state, Rynit restores the previous manager, reaps the exited child, and propagates the required-service failure to its target.

## Test setup

- Artix Linux r66, 4 vCPUs, 4 GiB RAM, KVM, host CPU, VirtIO disk and network.
- QEMU used a serial console with display output disabled. No GPU device, GPU passthrough, or gaming test was used.
- The test package was built and installed inside the guest with `vm-reexec-test`. The test-only `rynit.vm-reexec-child-exit=1` injection is restricted to the `RynitLab` DMI product.
- The service is `reexec-live.service` (`Restart=no`), required by `reexec-live.target`. The injected kill uses the service pidfd and waits with `WEXITED | WNOHANG | WNOWAIT`, leaving the child unreaped so the replacement must detect the race itself.

## Final Rynit result

The guest reported `RYNIT_REEXEC_CHILD_EXIT_RECOVERED` with all assertions true: PID 1 retained its start time; the service and required target failed; `MainPID=0`; the child process and its cgroup were gone; restart count was zero; the pre-exit log marker appeared once and the post-exit marker did not appear; and the recovered manager answered IPC. Shutdown was unforced, the root filesystem was read-only, no managed mounts remained, and QEMU exited 0.

The VM harness measured 923 ms to manager initialization and 1,231 ms to target readiness. These are functional test timings, not competitive boot benchmarks.

## Dinit recovery

The same final image booted through Dinit recovery to the serial login prompt. QEMU exited 0; the harness measured 12,421 ms to its recovery marker and 13,539 ms to login readiness.

## Source checks

- `cargo test -p rynit --features vm-reexec-test`: all package tests passed, including the unreaped-child pidfd regression test.
- Strict all-target Clippy with the VM re-exec test feature and `cargo fmt --check`: passed.
- `PYTHONPATH=vm python3 -m unittest vm.test_lab`: 90 tests passed.
- `qemu-img check` reported no image errors. The final linked QCOW2 chain and all temporary images are under `$RYNIT_WORKSPACE/vm/state`.

## Failure records retained

The iteration exposed and fixed several distinct problems; these failed attempts remain available so the passing result is auditable:

1. r1 showed that checking `/proc/self/fdinfo` alone accepts an exited but unreaped child.
2. r2 showed that rejecting that child in the replacement also requires the rollback image to adopt the original descriptors so it can reap the child.
3. r3 and r4 exposed verifier timing and rollback-reap gaps. r5 confirmed target failure propagation, which is the correct state when a required service exits.
4. The first r6 run passed the guest checks but the host harness compared a marker prefix as a complete line. The final rerun used the same image and passed the harness.

The test covers this specific post-preflight child-exit race. It does not establish recovery from arbitrary replacement PID 1 termination, loader failure, or panic-abort.

## Artifacts

- Final image: `artix-r66-reexec-child-exit-r6.qcow2`
- Final Rynit serial trace: `artix-r66-reexec-child-exit-r6-reexec-test.serial`
- Final Dinit recovery trace: `artix-r66-reexec-child-exit-r6-dinit-test.serial`
- Final host reports: Rynit · Dinit
- Earlier attempts: `r1` · `r2` · `r3` · `r4` · `r5` · first r6 harness result
- Artifact hashes: `SHA256SUMS`
