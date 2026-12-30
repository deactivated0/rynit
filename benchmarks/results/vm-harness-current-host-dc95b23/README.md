# VM harness current-host validation

The VM harness's host-side state and safety tests passed against checkout
`dc95b23`:

- `TMPDIR=/mnt/Games2/rynit/vm/state/tmp python3 -m unittest -v
  vm.test_lab_state`: 26 passed, 0 failed.
- The suite includes Games2 path enforcement, low-space refusal before
  provisioning, artifact cleanup behavior, and the marker parser case where
  a `login:` prompt and the readiness marker share one line.
- `python3 -m py_compile vm/lab.py vm/test_lab_state.py` passed.
- A direct call to the QEMU KVM preflight rejected KVM because this account
  cannot read and write `/dev/kvm`, with the expected diagnostic.

No QEMU process or VM was started. QEMU executables are absent from the
standard binary paths and the Games2 tool bundle. These tests validate the
harness logic only; they do not replace the remaining Artix guest tests or
benchmark runs.

All test temporary files were directed to Games2.
