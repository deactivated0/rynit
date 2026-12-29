# PID 1 re-exec with `Type=exec`: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The current test unit is `Type=exec`. On the final feature-gated Artix package image, both successful re-exec and an injected `ENOENT` from `execve` passed. The successful path preserved PID 1's start time and the service PID/start time. The failure path returned an error to the original manager, which remained responsive and preserved the same service identity. The service's signal-triggered log record arrived exactly once after each scenario.

| Check | Successful re-exec | Injected `execve` failure |
| --- | ---: | ---: |
| Manager init / target ready | 55 ms / 83 ms | 18 ms / 47 ms |
| PID 1 start time | 9 before and after | 8 before and after |
| Service PID | 223 before and after | 218 before and after |
| Service start time | 136 before and after | 124 before and after |
| Post-handoff log marker | Exactly one | Exactly one |
| Shutdown | Not forced; root read-only; zero managed mounts | Not forced; root read-only; zero managed mounts |
| QEMU status | 0 | 0 |

Dinit recovery on the same package image reached console login in 5,044.3 ms and exited QEMU with status 0. These are functional checks on a test target; their readiness times are not competitive boot measurements.

The first Type=exec attempt was correctly refused. The preserved trace showed three process tokens but only two log readers: `finish_exec` removed the exec-status source but left its token in `Process.tokens`. The manager now removes that token when the exec handshake completes. The final run then passed with the same strict two-log-reader preflight; the earlier refusal was not treated as a pass.

The first diagnostic called the process-token count `log_pipes`; it included the stale exec-status token and was not a count of actual pipes. That field name has since been corrected to `process_tokens`. This text-only correction followed the final guest run; the re-exec success and injected-`ENOENT` paths exercised in QEMU do not use that refusal diagnostic. Focused Rynit tests and Clippy passed after the correction. The package archive hashes identify the exact guest packages used; `SOURCE_SHA256SUMS` covers the current workspace source.

## Configuration and limits

- Artix Linux x86_64 guest, QEMU/KVM, 4 vCPUs, 4096 MiB RAM.
- Linked QCOW2 overlay in QEMU snapshot mode, serial console, 120 s scenario timeout.
- `vm-reexec-test` is a feature-gated fault-injection client and executable path, excluded from normal packages.
- Final package archives and checksums are in `test packages`.
- The initial refusal logs from two diagnostic builds and the final successful/failure/Dinit logs are preserved under `raw/`.
- Workspace tests, feature-enabled Clippy with `-D warnings`, formatting, 48 VM harness tests, and shell syntax checks passed.
- This still does not validate notify/forking services, activation sources, sockets, mounted storage, a full desktop unit set, or rollback after the replacement image has already started and fails restore.
- No GPU test, GPU passthrough, or physical host boot test was performed.

## Reproduction

Build the test image inside the guest from the existing disposable Artix/Dinit base:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 1800 deploy \
  --build-in-guest --vm-reexec-test --linked \
  --base /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec-exec-type-r3.qcow2
```

Run the live exec service handoff, the injected failure recovery, and Dinit recovery:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test reexec --image /tmp/rynit-lab-state/artix-reexec-exec-type-r3.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test reexec-failure --image /tmp/rynit-lab-state/artix-reexec-exec-type-r3.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test dinit --image /tmp/rynit-lab-state/artix-reexec-exec-type-r3.qcow2
```

`SHA256SUMS` covers the captured raw outputs; `SOURCE_SHA256SUMS` covers the current code, test harness, unit definition, and package recipe used for the final build.
