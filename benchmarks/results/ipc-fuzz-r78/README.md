# IPC and parser hardening r78

The control socket packet parser is now a bounded, pure decoder shared by the PID 1 receive path and a coverage-guided fuzz target. It rejects packets over `MAX_REQUEST`, invalid UTF-8, unknown protocol versions, incomplete fields, invalid command bytes, and control characters in arguments. Unit tests cover valid, empty, malformed and oversized packets.

Coverage-guided libFuzzer runs completed with no crash or sanitizer finding for the IPC decoder, structured log stream, and unit parser/graph compiler. Commands, tool versions, execution counts and coverage counters are recorded in the [parser fuzz report](../parser-fuzz-r1/README.md). The full workspace test suite passed, including the manager integration case that sends malformed and oversized requests and confirms the manager remains responsive.

Rynit `0.1.0-37` was rebuilt and installed inside a disposable Artix guest. The packaged smoke suite completed, including authenticated IPC, lifecycle and failure checks, gaming broker launch, and orderly read-only-root shutdown. The same image booted the preserved Dinit recovery entry to its explicit recovery marker and login prompt. The dedicated gaming lifecycle suite also passed.

The smoke test initially exposed a fixture setup error: it launched the unprivileged gaming client before starting `gaming-control.socket`. The fixture now activates the socket before testing the broker. The recorded run reports exit status 23 and the detached child's output exactly as asserted. This changes test setup only; the separate gaming package test verifies the broker's lifecycle and cgroup cleanup.

- Rynit smoke serial trace
- Rynit smoke report
- Dinit recovery trace
- Dedicated gaming lifecycle trace

Reproduce the user-space checks with:

```sh
cargo test --workspace
cargo +nightly fuzz run ipc_request -- -max_len=2048 -max_total_time=60
cargo +nightly fuzz run log_stream -- -max_len=8192 -max_total_time=60
cargo +nightly fuzz run unit -- -max_len=16384 -max_total_time=60
python vm/lab.py --timeout 240 test smoke --image vm/state/artix.ipc-fuzz-r78.qcow2
python vm/lab.py --timeout 300 test dinit --image vm/state/artix.ipc-fuzz-r78.qcow2
```

The 60-second fuzz durations are initial release-hardening samples. Longer fuzz campaigns, multi-hour descriptor and memory endurance, and broader IPC authorization stress remain open.
