# ExecReload Artix validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope

Validate the `ExecReload=` implementation in the isolated Artix Linux x86_64 KVM guest. This is a functional check, not a performance benchmark.

## Configuration

- Candidate image: `vm/state/artix.exec-reload-r79.qcow2`
- Base image: `vm/state/artix.ipc-fuzz-r78.qcow2`
- Storage: linked QCOW2 overlay on `$RYNIT_WORKSPACE/vm/state`
- Guest profile: the Rynit Artix lab profile, with its GRUB Dinit recovery entry retained
- Candidate package: Rynit package build 37 and matching Artix integration package build 14
- Commands: `python vm/lab.py --timeout 240 test reload|smoke|dinit --image vm/state/artix.exec-reload-r79.qcow2`

## Results

All three QEMU runs exited with status 0 and reported no runner error.

| Check | Result |
|---|---|
| Reload behavior | `RYNIT_RELOAD_TEST_COMPLETE`; hook received matching `MAINPID` and `RYNIT_MAINPID`, sent HUP to the same main process, and `reload-or-restart` preserved that PID. Inactive reload returned status 3; inactive reload-or-restart started the service. |
| Boot smoke | `smoke.target` ready at 2713 ms; console login marker at 13935 ms; graceful shutdown and read-only root confirmed. |
| Dinit recovery | GRUB selected `Artix Linux (Dinit recovery)`; console login marker at 23312 ms. |

Artifacts are the matching `artix.exec-reload-r79-{reload-test,smoke-test,dinit-test}.{json,serial}` files in the VM state directory. The general smoke run includes expected negative tests that print spawn errors while checking denial and missing-executable paths; the runner and smoke target completed successfully.

## Limits

This confirms behavior on this VM image and kernel configuration. It does not establish native hardware reliability, boot performance improvement, or full CLI compatibility. Physical Radeon RX 590 gaming measurements still require native execution or suitable GPU passthrough; software-rendered VM results would not be representative.
