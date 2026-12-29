# `rynalyze overhead` pkgrel 69 Artix validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Rynit `0.1.0-69` built and installed in the disposable Artix VM. The analyzer
overhead smoke printed cumulative user/system CPU time and minor/major page
faults, reached the expected completion marker, and shut down without forced
cleanup. The same candidate booted through the preserved Dinit recovery route
to the console login prompt. Both QEMU runs exited with status 0. The deploy
log reports a clean QCOW2 check.

This used QEMU TCG, not KVM. The timings below are functional-run timings and
must not be compared as boot-performance results. No GPU test or passthrough
was run, and no host boot configuration was changed.

## Checks

- `rynalyze` host tests: 6 passed; strict binary-scoped Clippy and formatting
  passed.
- Artix package build/check: visible Rust test suites total 253 passed and
  zero failed; shell completion checks passed.
- Guest `rynalyze overhead`: reported CPU totals and page-fault counts, then
  printed `RYNIT_ANALYZER_OVERHEAD_COMPLETE`.
- Rynit smoke: `smoke.target` ready; shutdown was not forced, root was
  read-only, no managed mounts remained, and QEMU exited 0.
- Dinit recovery: `DINIT_RECOVERY_READY` and `rynit-lab login:` appeared;
  QEMU exited 0.
- Deployment: `rynalyze verify` accepted 150 units and 125 ordering edges;
  the deployment log reports no QCOW2 check errors.

## Artifacts

- Artix QCOW2 candidate
- Package archives
- Deployment output
- Rynit smoke trace
- Dinit recovery trace

### SHA-256

| Artifact | SHA-256 |
| --- | --- |
| Artix QCOW2 candidate | `b1fe7dd6128b2d47fc271fcd506e85d583a6186d487cda164648255120ad70d5` |
| `rynit-0.1.0-69-x86_64.pkg.tar.zst` | `192a4f3cc172cb59a09bf72ca6e0e30f26eb2d32388890d4e011a0a5b769ba60` |
| `rynit-services-0.1.0-69-x86_64.pkg.tar.zst` | `35a936af16ee99f23c302cdaccf1e3d5897581c1a14cfd135f775bfc807c6e21` |
| `rynit-tools-0.1.0-69-x86_64.pkg.tar.zst` | `4b13a3b2d2a85baf84a79df0b2c0f29ededbc5ea14283e5d970e44850c3ba021` |
