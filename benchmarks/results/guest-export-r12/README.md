# Guest package export verification

The `0.1.0-12` split packages were built and installed in Artix KVM, then exported through a 512 MiB scratch filesystem mounted only inside a disposable guest boot. The host read that filesystem with `debugfs`; it did not mount it. The guest build, artifact export, service smoke test and Dinit recovery boot completed successfully. Build trace · Export trace · Smoke trace · Dinit trace

Re-exporting the same image verified the individual package archives and produced published package files identical to their image-scoped copies. The earlier interrupted export was also recovered from the preserved image. This workflow needs space for the guest build overlay and up to 512 MiB for the scratch filesystem; it does not need two raw copies of the guest disk. Initial provisioning and the explicit offline `extract-kernel` fallback still use the older full-disk extraction and may require substantially more free space.

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --linked \
  --base vm/state/artix.rlimits.verified.qcow2 \
  --output vm/state/artix.export.r12.qcow2
vm/lab.py --timeout 120 test smoke --image vm/state/artix.export.r12.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.export.r12.qcow2
```
