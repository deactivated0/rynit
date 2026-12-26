# Log-store flock regression rerun

A release test run previously reported `EWOULDBLOCK` in two temporary archive
writer opens after a writer had been dropped. The failures were not reproduced
in this rerun. The test harness executes the Rust test binaries with their
normal parallel test-thread behavior.

- 20/20 repetitions of `cargo test --locked --release -p rynit log_store::tests`
  passed. These run the log-store tests together, including writer exclusivity,
  recovery, prior-boot reads, rotation and vacuum.
- 30/30 repetitions of `cargo test --locked --release -p rynit --lib` passed.
  These exercise the complete 92-test core library target and its normal
  parallel test execution.

The repeated-run harness captured each command's status and stopped immediately
on failure. It discarded successful verbose test output, so it is not a set of
50 independent per-test transcripts. The earlier two failures remain unexplained;
this rerun shows they are not readily reproducible, not that a race is
impossible. No code change was made to the locking implementation.

Reproduce from the repository root:

```sh
python3 - <<'PY'
import subprocess
for command, count in [
    (['cargo', 'test', '--locked', '--release', '-p', 'rynit', 'log_store::tests'], 20),
    (['cargo', 'test', '--locked', '--release', '-p', 'rynit', '--lib'], 30),
]:
    for run in range(1, count + 1):
        result = subprocess.run(command, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True)
        if result.returncode:
            raise SystemExit(f'{run}/{count} failed:\n{result.stdout}')
    print(f'{count}/{count} passed: {" ".join(command)}')
PY
```
