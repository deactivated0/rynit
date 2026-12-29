# Current-source Rynit PID 1 binary size (r2)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This one-build-per-profile size check used source commit
`11b8d77fffd76a0f048c43520b7d3129e6128bee` on 2026-12-29. Both x86-64
Linux ELF binaries were built with Rust `1.101.0`, Zig `0.17.1`, fat LTO,
one codegen unit, `panic=unwind`, and symbol stripping. The compact build
changed only the optimization level from `3` to `z`.

| Profile | Optimization level | LTO | Codegen units | Panic strategy | Stripped PID 1 size |
|---|---:|---|---:|---|---:|
| Portable release | `3` | fat | 1 | unwind | 1,762,816 bytes |
| Compact | `z` | fat | 1 | unwind | 1,408,432 bytes |

The compact output is 354,384 bytes smaller, a 20.1% reduction relative to
the portable output. Both files are stripped, dynamically linked x86-64 PIE
executables. The portable build emitted a Zig warning that it ignored the
deprecated linker optimization setting `1`; the build completed successfully.
These sizes are specific to this source and toolchain.

This check measures binary size only. It contains one build per profile and
does not measure boot time, service latency, RSS, PSS, or any competing init
system. It does not establish a runtime improvement. KVM access is unavailable
to this account, so these results do not fill a boot timing cell.

The exact binaries are retained on Games2, outside Git:

- `vm/state/build/current-binary-size-r2/portable/rynit`
- `vm/state/build/current-binary-size-r2/compact/rynit`

Their SHA-256 digests and machine-readable build details are in
[`result.json`](result.json).
