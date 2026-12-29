# ExecReload regression test in an Artix KVM guest

This run executes the exact integration test named in the project objective:
`exec_reload_reports_failure_and_enforces_the_service_deadline`. It used the
current test source in a disposable Artix Linux x86_64 guest under KVM.

## Result

The test passed: 1 passed, 0 failed, and 59 filtered out. It kept the
`TimeoutStartSec=500ms` failure case and the assertions for exit status,
`ExecReload exited with status 1`, service-active state, and the separate
timeout case. No assertion or deadline was changed for this run. The VM
deployment emitted `RYNIT_DEPLOY_COMPLETE`, powered off cleanly, and passed
`qemu-img check`.

The test also passed in the host integration runner. These runs show that the
failure is not deterministic in the current source. They do not recover the
stderr from the first package-check failure, so its original cause remains
unconfirmed. That old run's saved trace shows exit status 1 followed by a
failed stderr-text assertion, but did not print the captured stderr.

## Configuration

- Source revision: `90192bc` (the current integration-test source).
- Guest: Artix Linux x86_64, 4 KVM vCPUs, 4 GiB RAM.
- Host: AMD Ryzen 5 3600, Linux `7.4.0-lfs-x86_64`, QEMU 11.1.3.
- The test was run through the Games2-backed VM harness in a linked disposable
  overlay. The overlay and serial log remain on Games2 and are not committed.
- No GPU, passthrough, desktop, or game test was run.
