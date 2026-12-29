# Current-source `rynctl` command response profile

This native host microbenchmark compared `rynctl` built with the default
`opt-level=3` release profile against a same-source `opt-level=z` candidate.
Both builds used fat LTO, one codegen unit, dynamic glibc linkage, and the same
Rust toolchain. A single unprivileged Rynit user manager provided an active
two-unit graph. Each measured operation launched a fresh `rynctl` process and
included process startup, dynamic loading, IPC, and response handling.

The run used 30 counterbalanced profile pairs, with 50 requests per profile in
each pair and 100 warmups for each operation/profile combination. Differences
are `opt-level=z` minus `opt-level=3`; confidence intervals are bootstrap
intervals over the 30 paired block medians.

For plain-language definitions of medians and uncertainty ranges, see the
[benchmark reading guide](../../reading-guide.md).

| Operation | Standard build median (ms) | Smaller-file build median (ms) | Time change: smaller minus standard (µs) | 95% uncertainty range (µs) | Pairs where smaller build was quicker (out of 30) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `is-active default.target` | 0.5621 | 0.5436 | −19.382 | −21.563 to −14.174 | 30/30 |
| `status default.target` | 0.5712 | 0.5535 | −16.789 | −21.609 to −13.668 | 30/30 |
| `list-units --all` | 0.5704 | 0.5539 | −16.439 | −19.978 to −14.070 | 30/30 |

Across the 1,500 individual requests per profile and operation, P95 was
0.633/0.606 ms for `is-active`, 0.642/0.621 ms for unit status, and
0.645/0.623 ms for `list-units` (`opt-level=3`/`z`). P99 and the full
mean/min/max/sample-deviation values are in [`result.json`](result.json).

The stripped `rynctl` executable fell from 434,768 to 407,352 bytes, a
27,416-byte (6.3%) reduction. The candidate was 2.9–3.4% faster at the paired
median in these three command paths. This supports the tools package using
`opt-level=z` for `rynctl`; the PID 1 executable and other tools remain on
`opt-level=3`.

## Scope and limits

- Host CPU: AMD Ryzen 5 3600; kernel: `7.4.0-lfs-x86_64`.
- The manager was a non-PID-1 user manager with one active target and one
  completed `RemainAfterExit` oneshot service.
- Host page cache and background load were uncontrolled.
- This is one native host command-response study, not a boot benchmark or a
  comparison with another init system. It does not fill the README's KVM
  timing table.
- A separate single-run user-manager snapshot reached the target in 11.889 ms
  and measured 3,480 KiB RSS / 1,716 KiB PSS. During a two-second idle window,
  `/proc` reported zero CPU ticks and zero context switches. Those readings
  describe this user manager, not PID 1, and are not part of the paired CLI
  comparison.

`tests/rynctl-profile-smoke.sh` passed on the host: both profiles produced
identical stdout, stderr, and exit codes for 20 CLI cases, including the three
measured operations and JSON/list/status output. The package staging function
also copied the byte-identical compact executable into a temporary
`rynit-tools` package directory. A full Artix `makepkg` check remains unrun in
this environment.

The 9,000 raw latency samples remain on Games2 and are not committed. Their
SHA-256 and sample count are recorded in `result.json`; the local filesystem
path is intentionally omitted from the public report.
`scripts/build.sh rynctl-compact` rebuilds the tested candidate.
