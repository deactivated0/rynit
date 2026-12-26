# Artix malformed-configuration reload recovery

## Result

A disposable Artix KVM boot passed a strict malformed-unit reload scenario. `rynctl daemon-reload` rejected a service containing `UnknownRecoveryDirective` and reported `unsupported or invalid directive [Service] UnknownRecoveryDirective`. PID 1 kept the last committed graph usable: the previously active `reloadable.service` remained active with the same main PID, and the invalid service did not enter the graph. After correcting the unit, a new reload succeeded, the repaired service started, and the original service remained active with the same PID. The full reload lifecycle then completed; QEMU exited 0, the root filesystem was read-only, and no managed mounts remained.

The first stricter harness attempt was not counted: its expected diagnostic string omitted the `[Service]` section that Rynit actually prints. The disposable failure directory remains under `vm/state/reload-test-ab7glvof`; the assertion was corrected to the observed full message, and the passing rerun is the result below.

## Configuration and measurements

- Artix x86_64, kernel `7.3.8-artix1-1`; package versions are in package-versions.txt.
- QEMU/KVM, Q35, host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO storage and network, serial console. The test uses a temporary QCOW2 overlay over the linked image chain in image-chain.txt; all VM images and output are under `$RYNIT_STORAGE`.
- Manager initialization: 381 ms. Reload target readiness: 2,430 ms. These are fixture measurements, not a boot-speed comparison.
- The temporary test overlay was deleted after the successful run.
- No GPU, passthrough, or gaming test ran.

The separate Dinit recovery trace on the same base image reached the serial login prompt with QEMU exit 0. The test overlay did not change the base image.

## Reproduce

From the repository root:

```sh
python3 vm/lab.py --timeout 180 test reload \
  --image vm/state/artix-supervision-pressure-r1.qcow2
python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-supervision-pressure-r1.qcow2
PYTHONPATH=vm python3 -m unittest vm.test_lab
cd benchmarks/results/malformed-config-recovery-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c image-sha256.txt
```

Raw JSON and serial traces plus harness snapshots are included. SHA256SUMS covers this report's files.
