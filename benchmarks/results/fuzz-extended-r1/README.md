# Extended parser and IPC fuzzing

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Three unprivileged, optimized libFuzzer campaigns ran for 300 seconds each on
the same Rynit source snapshot. `cargo-fuzz 0.13.2` used the Rust 1.102.0
nightly toolchain. Its default build enables AddressSanitizer, debug assertions,
and overflow checks. The host was x86-64 on Linux 7.3.4-1-cachyos with a Ryzen
5 3600. The source digest below hashes sorted files in `crates/rynit/src` and
`fuzz/fuzz_targets`:

```text
3ce8bda36eab9ed528b6521b9afc40b9e694d06d812d059b0531245737dd17d5
```

| Target | Max input | Executions | New corpus entries | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| `unit` | 16,384 B | 3,884,249 | 5,160 | 522 MiB |
| `ipc_request` | 2,048 B | 71,402,156 | 17 | 514 MiB |
| `log_stream` | 8,192 B | 23,453,332 | 409 | 515 MiB |

All three campaigns exited successfully without crash artifacts, AddressSanitizer
reports, or timeout findings. The unit campaign exercised service, target,
mount, socket, timer, path, and dependency-graph parsing; its second run started
from the corpus retained by the first run and reached calendar matching code.
The IPC and log campaigns cover bounded protocol and log-record decoders.
These runs improve parser robustness evidence; they do not cover privileged
manager operations, kernel interfaces, or prove absence of defects.

The complete captured output is retained in `unit.log`, `ipc_request.log`, and
`log_stream.log`. Reproduce with the recorded 300-second limits:

```sh
CARGO_TARGET_DIR=/path/to/scratch cargo +nightly fuzz run unit -- \
  -max_len=16384 -max_total_time=300 -verbosity=0 -print_final_stats=1
CARGO_TARGET_DIR=/path/to/scratch cargo +nightly fuzz run ipc_request -- \
  -max_len=2048 -max_total_time=300 -verbosity=0 -print_final_stats=1
CARGO_TARGET_DIR=/path/to/scratch cargo +nightly fuzz run log_stream -- \
  -max_len=8192 -max_total_time=300 -verbosity=0 -print_final_stats=1
```

The checked-in seed corpus and command output are sufficient to repeat these
campaigns. Host caches, CPU contention, and temperature were not controlled.
Multi-hour fuzzing, process-supervision fault injection, and resource-pressure
endurance remain open.
