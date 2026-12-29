# High-concurrency ExecReload manager test

This host correctness run exercises the current manager integration suite with
32 test threads. The `ExecReload=/usr/bin/false` case still uses its historical
`TimeoutStartSec=500ms`, and its assertions print the captured `rynctl` output
if the exit status or error text is unexpected.

## Result

Two consecutive runs each passed all 59 manager integration tests. The first
finished in 7.20 seconds; the second finished in 7.02 seconds. The second run's
captured output is retained outside Git on Games2 at
`vm/state/exec-reload-manager-32-thread-20261229.txt` with SHA-256
`fb261fc111868d3d33eabbb0e444610e57864d0c86951497436210f6c80ab2c5`.

This is another non-reproduction. It ran on the x86-64 host, not in the Artix
TCG guest used for the original package check, so it does not establish the
cause of that historical failure.

## What the original trace shows

The retained initial Artix trace,
`vm/state/artix.compare-rynit-current-r1-deploy.serial`, records a panic at
`manager.rs:1062:5`. At that source revision, line 1061 had already checked
that `rynctl reload` returned status 1. The failing line then checked for
`ExecReload exited with status 1` in `failed.stderr`. The old assertion did
not print `failed.stderr`, and the actual error text cannot be recovered.
That trace's SHA-256 is
`d2fe768afcd6472e1e7608552325a70dd8758ae03128f3051b3d10c1cb9d81cb`.

`ExecReload timed out` is one possible missing message because the original
fixture had a 500 ms deadline and the timeout path also returns status 1.
Nothing in the retained output proves that this was the message, so the root
cause remains unconfirmed. Current assertions include the captured command
output to make a future recurrence diagnosable.

## Reproduction

The two runs used Rust and Cargo 1.101.0, the current source at commit
`ea60507`, and the existing Games2 Zig linker wrappers. Cargo's home, target,
and temporary directories were all on Games2.

```sh
cargo test --locked --offline -p rynit --test manager -- --test-threads=32
```

No VM, KVM, TCG, GPU, or game test ran in this host check. It is not a
performance result.
