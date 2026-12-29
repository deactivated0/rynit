# Live notification-service re-execution: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Three separate QEMU snapshot boots re-executed PID 1 while `Type=exec`, `Type=simple`, and `Type=notify` foreground services were active together. The test used the linked image deployed from the persistent Artix/Dinit base on Games2. PID 1 and every service retained its PID and `/proc` start time in each run. Each service's post-re-exec log marker appeared exactly once, and the notification service's `WATCHDOG=1` datagram was received exactly once by the restored manager.

| Run | PID 1 start time | Exec PID / start | Simple PID / start | Notify PID / start | Target ready | Shutdown |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 9 → 9 | 232 / 215 → same | 231 / 215 → same | 229 / 212 → same | 337 ms | orderly; root read-only; 0 managed mounts; QEMU 0 |
| 2 | 9 → 9 | 240 / 207 → same | 239 / 207 → same | 237 / 206 → same | 304 ms | orderly; root read-only; 0 managed mounts; QEMU 0 |
| 3 | 12 → 12 | 222 / 189 → same | 221 / 189 → same | 219 / 188 → same | 47 ms | orderly; root read-only; 0 managed mounts; QEMU 0 |

The same linked image also booted through its Dinit recovery entry to serial login in 8,308.7 ms (QEMU status 0). The linked test image passed `qemu-img check` and occupies about 15 MiB; the original Artix base remains the backing image.

These are functional checks, not a boot benchmark. Initialization and target-ready times varied substantially between snapshot boots and do not show a speed advantage. The test covered one no-watchdog notification socket; it did not exercise `WatchdogSec`, accepted connections, path/timer watches, mounted storage, or successful-exec restore failure.

## Implementation and limits

- The handoff now includes each active notify service's manager-side datagram socket, validated against its unit and source token. Restore registers that socket in the existing event loop and restores its token in the service process record.
- Re-exec remains refused for services with `WatchdogSec`, because watchdog deadlines are not part of the supported restore state. Other unsupported active states remain refused before `execve`.
- A feature-gated diagnostic records `RYNIT_NOTIFY_EVENT_RECEIVED` only for the VM test kernel argument. Ordinary builds do not include this test-only event log.
- `vm/guest-deploy.sh` now removes only known legacy core executables when `pacman` confirms they are unowned, allowing saved package archives to install over a binary-only development image without masking package-owned conflicts.
- The test-only `0.1.0-58` package archives and their hashes are in the package artifact directory. Raw traces, including the two aborted setup attempts, are in `raw/`; `SHA256SUMS` verifies them and `SOURCE_SHA256SUMS` identifies the source inputs.
- The Rust workspace all-target tests, strict feature Clippy, format checks, shell syntax checks, and all 51 VM harness tests passed. The full QEMU re-exec and Dinit runs are preserved in `raw/`.
- No GPU test or GPU passthrough was run. No host init, bootloader, or essential host configuration was changed.

## Reproduction

Install the saved test packages into a linked overlay from the Games2 Artix base, then repeat the re-exec and Dinit checks:

```sh
python vm/lab.py --timeout 90 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-notify-r1 \
  --linked --base vm/state/artix.rynit.qcow2 \
  --output vm/state/artix.reexec-notify-r1.qcow2

python vm/lab.py --timeout 90 test reexec-notify \
  --image vm/state/artix.reexec-notify-r1.qcow2
python vm/lab.py --timeout 90 test dinit \
  --image vm/state/artix.reexec-notify-r1.qcow2
```
