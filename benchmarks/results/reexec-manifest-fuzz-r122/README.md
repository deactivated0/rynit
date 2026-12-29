# Re-execution descriptor manifest fuzzing, r122

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `reexec_manifest` target fuzzes the bounded v1 descriptor-manifest decoder and checks that every accepted input re-encodes to the same canonical byte stream. This exercises format parsing, versioning, descriptor roles, ownership flags, bounds, duplicate-FD checks, mandatory core descriptors, role-to-owner consistency, maximum-size acceptance, and round-trip behavior. It does not test a PID 1 state snapshot or `execve` handoff because neither is implemented.

| Item | Result |
| --- | ---: |
| Campaign duration | 61 seconds |
| Executions | 11,104,192 |
| LibFuzzer coverage | 271 counters, 532 features |
| Maximum input | 16,384 bytes |
| Peak RSS | 484 MiB |
| Crashes / artifacts | 0 / 0 |

The campaign ran unprivileged with Rust 1.102.0-nightly (`e25a27c33`) and cargo-fuzz 0.13.2. The corpus began with the 164-byte `minimal` manifest seed containing all five required manager descriptors and was expanded by LibFuzzer. The command and full output are retained in `fuzz.log`; generated seeds are under `fuzz/corpus/reexec_manifest`.

Reproduce from the repository root:

```sh
cargo +nightly fuzz run reexec_manifest -- -max_len=16384 -max_total_time=60
```

This fuzz run supplements the ten decoder unit tests and 30 manager integration tests. It is not evidence that the manager can safely re-execute.
