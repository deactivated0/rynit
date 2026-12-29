# Dependency listing scratch reuse diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This native-host study evaluated reusing the manager's existing activation
scratch buffers in `list-dependencies`, instead of creating a visited bitmap
and traversal stack for each request. The candidate preserved the 55 KiB
response cap and passed a temporary diamond-graph regression test, including a
follow-up activation. The source change was not retained because the paired
latency results did not show a repeatable improvement.

## Paired results

Both studies used two concurrently running unprivileged user managers with the
same 4,096-unit dependency graph. Each request launched a fresh `rynctl`
process and included process startup, dynamic loading, authenticated local
IPC, traversal, and the capped 56,295-byte response. The request order
alternated within 30 blocks of 20 pairs, for 600 requests per build. Each
manager had 100 warmup requests. The baseline is source commit `e2d32d7`; the
candidate was a local unmerged patch whose SHA-256 is in `result.json`.

| Paired study | Baseline median | Candidate median | Candidate minus baseline, block median | 95% bootstrap interval | Candidate faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 994.462 µs | 993.134 µs | −0.534 µs | −6.249 to +1.055 µs | 316 / 600 |
| 2 | 995.554 µs | 995.874 µs | +1.906 µs | −2.870 to +4.123 µs | 300 / 600 |

Both intervals include zero, and the two block-median estimates have opposite
signs. The candidate's slightly lower first-run median is not a supported
performance gain. Reusing the activation stack could also retain up to 32 KiB
for a 4,096-unit graph after a listing request. The existing implementation
was kept.

## Limits

These are command-response diagnostics on an AMD Ryzen 5 3600 host running
kernel `7.4.0-lfs-x86_64`. Both managers ran concurrently and background host
load was uncontrolled. The result is not a boot, shutdown, KVM, TCG, or
cross-init-system benchmark. It does not fill any timing cell in the public
init-system comparison table. The second study's 600 raw paired samples remain
on Games2; their size and SHA-256 are recorded in `result.json`.
