# Current-source Rynit PID 1 binary size

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This one-build-per-profile check measures stripped x86-64 Rynit binaries from
source commit `246024d`, built on 2026-12-28 with Rust `1.101.0` and the
Games2 Zig `cc` wrapper `0.17.1`. `CARGO_PROFILE_RELEASE_STRIP=symbols` was
applied to both builds. Cargo's registry cache, build outputs, and temporary
files were kept on Games2.

| Profile | Optimization level | LTO | Codegen units | Panic strategy | Stripped binary size |
|---|---:|---|---:|---|---:|
| Portable release | `3` | fat | 1 | unwind | 1,758,544 bytes |
| Compact | `z` | fat | 1 | unwind | 1,401,504 bytes |

The compact binary is 357,040 bytes smaller (20.3%). Both files are stripped,
dynamically linked x86-64 PIE executables. The portable build emitted a Zig
linker warning that it ignored the deprecated link optimization setting `1`;
the build still completed. This warning and the Zig linker make the exact
sizes toolchain-specific.

This is a binary-size measurement only. It did not measure boot time, service
latency, RSS, or PSS, and it does not compare Rynit with another init system.
The prior 30-pair `opt-level=z` study in
[compiler-opt-z-r1](../compiler-opt-z-r1/README.md) covers an older source
revision and must not be applied as a current-source performance result.
Retain the portable release default until current-source runtime comparisons
can be made.

The exact stripped binaries are retained on Games2 at:

- `vm/state/build/release-profile-portable/release/rynit`
- `vm/state/build/release-profile-compact/release/rynit`

The machine-readable measurements and SHA-256 values are in
[result.json](result.json). The binaries and VM/build caches are not included
in Git.
