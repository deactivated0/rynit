# Rynit parser fuzzing

For a bounded campaign that keeps build output, working corpora, temporary
files, and crash artifacts on the checkout's filesystem, use
[`scripts/fuzz-smoke.sh`](../scripts/fuzz-smoke.sh). It defaults to the four
targets with checked-in corpora and 100,000 iterations per target. It checks
that configured Cargo caches are on the same Games2 filesystem before
building. The default sanitizer is AddressSanitizer; use `--sanitizer none`
when the host linker cannot link the Rust sanitizer runtime. This disables
runtime sanitizers while retaining libFuzzer coverage instrumentation and
target assertions.

Run the configuration, IPC, log-stream, and re-execution-manifest fuzz targets inside the development VM with Rust nightly and `cargo-fuzz` installed. These targets need no privileges; they can also run under an unprivileged developer account.

```sh
cargo +nightly fuzz run unit -- -max_len=16384 -max_total_time=60
cargo +nightly fuzz run ipc_request -- -max_len=2048 -max_total_time=60
cargo +nightly fuzz run log_stream -- -max_len=8192 -max_total_time=60
cargo +nightly fuzz run reexec_manifest -- -max_len=16384 -max_total_time=60
```

The unit target exercises service, target, mount, automount, socket, timer and path grammar. A corpus input beginning with `# graph` enumerates unit filenames and definitions separated by `---` on its own line. Compiled graphs must preserve topological order, dependency reciprocity, trigger targets and startup cost bounds. The IPC target calls the same bounded packet decoder as the manager and checks accepted command and argument invariants. The log target covers cursor, entry and batch decoders, including sequence arithmetic at integer limits. The checked-in unit corpus supplies individual and graph inputs. Generated corpora and crash artifacts belong to the testing workspace. These targets require no privileges.

Extended 180-second campaigns ran against all three targets with no crashes, timeouts, or sanitizer reports. LibFuzzer minimized the resulting corpora and added unique parser, IPC, and log-stream inputs to the project seed corpus. The full logs, execution counts, coverage counts, and reproducible commands are recorded in [fuzz hardening r117](../benchmarks/results/fuzz-hardening-r117/README.md). These longer host-side fuzz runs were unprivileged; VM fault-injection and endurance testing remain separate release work.

Three additional 300-second optimized, AddressSanitizer-enabled campaigns ran against the current source snapshot. The unit parser completed 3,884,249 cases, IPC decoding 71,402,156, and log-stream decoding 23,453,332, with no crash artifacts or sanitizer reports. Full logs, seeds, toolchain details, and reproduction commands are retained in [extended fuzz results r1](../benchmarks/results/fuzz-extended-r1/README.md). These unprivileged parser tests do not replace VM process-supervision fault injection or multi-hour resource-pressure endurance.

The v1 re-execution descriptor manifest round-trips accepted inputs to enforce canonical encoding. A 60-second unprivileged campaign ran 11,104,192 cases with coverage 271 and no crashes; the seed and generated corpus are in `corpus/reexec_manifest/`. The run log and toolchain details are in [the campaign report](../benchmarks/results/reexec-manifest-fuzz-r122/README.md). This codec does not yet carry full manager state or enable `daemon-reexec`.

The `reexec_lifecycle` target similarly decodes bounded per-unit lifecycle snapshots, re-encodes accepted records, and checks round-trip equality. Its seed corpus contains a valid minimal snapshot. The latest 61-second campaign completed 9,007,719 cases with final coverage 334 and no crashes; raw output and current source/corpus hashes are in [the r2 report](../benchmarks/results/reexec-lifecycle-fuzz-r2/README.md). An earlier campaign is retained as [r1](../benchmarks/results/reexec-lifecycle-fuzz-r1/README.md). It validates only the current unit-state projection, not a complete manager handoff. Run it with `cargo +nightly fuzz run reexec_lifecycle -- -max_len=65536 -max_total_time=60`.

The `reexec_scheduler` target fuzzes bounded scheduling state (ready queues, deadlines, boot samples, adaptive ranks, and counters) with a seeded valid snapshot. A 61-second campaign completed 7,740,872 inputs with coverage 500 and no crashes; raw output and hashes are in [the scheduler report](../benchmarks/results/reexec-scheduler-fuzz-r1/README.md). This is not a full manager restore test. Run it with `cargo +nightly fuzz run reexec_scheduler -- -max_len=65536 -max_total_time=60`.


The `reexec_handoff` target fuzzes the versioned envelope combining descriptor, lifecycle, scheduler, request, log-reader, bounded log-ring, path-watch, socket, automount, and timer activation state, including cross-generation and source/FD ownership checks. Accepted envelopes round-trip through the codec. The current v8 campaign completed 2,626,506 inputs with no crash artifacts or sanitizer findings; two 100,000-input replays also passed. The checked-in corpus now contains 1,669 seeds, and nine unique candidates from the final replay are retained separately in [the v8 report](../benchmarks/results/reexec-timer-activation-v8-fuzz-r1/README.md). Rust tests retain v5–v7 compatibility seeds. Historical campaigns remain available in [v7](../benchmarks/results/reexec-automount-v7-fuzz-r1/README.md), [v6](../benchmarks/results/reexec-socket-activation-v6-fuzz-r1/README.md), [v5 log-ring](../benchmarks/results/reexec-handoff-fuzz-r5/README.md), [path-watch/subject-FD](../benchmarks/results/reexec-path-watch-v5-subject-fds-fuzz-r1/README.md), [r4](../benchmarks/results/reexec-handoff-fuzz-r4/README.md), [r3](../benchmarks/results/reexec-handoff-fuzz-r3/README.md), [r1](../benchmarks/results/reexec-handoff-fuzz-r1/README.md), and [r2](../benchmarks/results/reexec-handoff-fuzz-r2/README.md).


The four-target 30-minute sanitizer release-gate campaign completed on 2026-12-18: unit parsing/graph compilation, IPC requests, log streams, and re-execution manifests processed 710,575,290 inputs in 7,204 reported seconds with no crash artifacts or sanitizer findings. The complete per-target results, logs, source/corpus hashes, and reproduction commands are in [fuzz release gate r1](../benchmarks/results/fuzz-release-gate-r1/README.md). This is parser/decoder robustness evidence, not lifecycle or full system validation.

On 2026-12-30, the current source also completed 100,000 coverage-guided
inputs each for unit parsing, IPC requests, log streams, and re-exec handoffs
without crashes or assertion failures. These four runs used `--sanitizer
none`; they are not ASan results. Their source version, input bounds,
coverage counters, toolchain, and limitations are recorded in the
[current-source report](../benchmarks/results/fuzz-current-host-r1/README.md).
