# Artix current-source package validation r2

The repository's QEMU 11.1.3/KVM lab built all seven split Artix x86_64
packages from the current workspace and installed them in a disposable
linked guest. The core `rynit` PKGBUILD check passed 145 tests. The deploy
guest reached `RYNIT_DEPLOY_COMPLETE`; `qemu-img check` found no QCOW2 errors.
All seven unsigned package archives and checksums are retained in
artifact build r3.

## Guest checks

- Rynit PID 1 reached `smoke.target`, completed orderly shutdown, remounted
  root read-only, and reported zero managed mounts.
- The Dinit recovery entry reached `DINIT_RECOVERY_READY` and the serial login
  prompt.
- The `rynit-gaming` integration passed cgroup lifecycle, OOM and cleanup
  checks. Its paired synthetic CPU workload ran 30 balanced/performance pairs.
  The performance profile reduced median P99 work interval by 0.954 ms
  (95% median-rank interval 0.501–1.297 ms lower). P50's interval crosses
  zero. This workload is not a game, FPS, Radeon or physical gaming result.
- Across 60 one-second idle samples, PID 1 runtime and context-switch deltas
  were zero; each sample remained in `do_epoll_wait`. This covers the sampled
  idle test only.
- Artix service and storage integration reached `artix-lab.target` and shut
  down cleanly.

The tested QCOW2 remains transient under `/tmp`; the current package archives
and raw deployment/test reports are retained here. SHA-256 sums cover every
JSON report and serial transcript in this directory.
