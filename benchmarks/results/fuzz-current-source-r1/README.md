# Current-source fuzz smoke

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This run exercised all seven current fuzz targets from source commit
`131df60`. The code used libFuzzer coverage instrumentation with
`--sanitizer none`; it was not an AddressSanitizer or memory-safety run. The
available Zig linker wrapper rejected Rust's nightly ASan runtime archive, so
the campaign used the supported no-sanitizer mode rather than claiming an
ASan result.

| Target | Runs | Elapsed | Average runs/s | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| unit | 2,124,603 | 21 s | 101,171 | 29 MiB |
| ipc_request | 7,136,304 | 6 s | 1,189,384 | 26 MiB |
| log_stream | 465,867 | 6 s | 77,644 | 27 MiB |
| reexec_manifest | 9,011,075 | 6 s | 1,501,845 | 26 MiB |
| reexec_lifecycle | 8,730,786 | 6 s | 1,455,131 | 26 MiB |
| reexec_scheduler | 8,109,166 | 6 s | 1,351,527 | 26 MiB |
| reexec_handoff | 1,566,123 | 6 s | 261,020 | 29 MiB |

The seven runs completed 37,143,924 inputs without a reported crash. These
short runs are smoke coverage only; they do not replace the earlier
30-minute sanitizer campaign or prove the absence of defects. The retained
logs and generated corpus are under the Games2-backed `vm/state` and ignored
fuzz corpus paths; raw logs are not committed.

The unit fuzz target previously used `usize` graph IDs after the graph API
changed its adjacency and topological IDs to `u16`. Commit `131df60` updates
those invariants and the fuzz lockfile package version. All fuzz targets
compiled and ran with the current source after that fix.
