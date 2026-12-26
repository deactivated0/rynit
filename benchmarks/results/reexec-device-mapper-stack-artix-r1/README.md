# Stacked device-mapper PID 1 re-exec test

**Result: passed for this Artix configuration.** This is functional reliability evidence for one stacked storage topology. It is not a boot-speed comparison and does not show that Rynit outperforms Dinit or another init system.

## Configuration

- Artix Linux x86_64 guest, reported release `7.3.9-artix1-1`.
- QEMU/KVM `q35`, host CPU passthrough, 4 vCPUs, 4096 MiB RAM, VirtIO storage and networking.
- A linked QCOW2 image at `vm/state/artix-luks-ipcfix2.qcow2`, backed by `luks-tools-only.qcow2`. Both are under `$RYNIT_WORKSPACE/vm/state`.
- Installed packages: `rynit`, `rynit-tools`, and `rynit-services` `0.1.0-66`; `rynit-artix` `0.1.0-21`. Package hashes are in package-sha256.txt; the image hash is in image-sha256.txt.
- Test-only VirtIO disks: 96 MiB LUKS data, 32 MiB encrypted swap, and 96 MiB stacked mapping. No GPU, GPU passthrough, or game-performance test was run.

## What passed

The test activated a LUKS base mapping, a dm-linear mapping layered over it, an ext4 filesystem on the top mapping, and a separate encrypted swap mapping. It then re-executed PID 1 and verified that the PID 1 start identity, both device-mapper identities and table, mount identity, service state, log contents, and filesystem data remained unchanged. The guest emitted `RYNIT_REEXEC_DM_STACK_SUCCESS` with every identity check set to `1`.

The run also verified invalid-key and foreign-mapper rejection, partial-open cleanup, refusal to reload an invalid crypttab, hot-unbind/rebind recovery for all three VirtIO disks, and orderly service shutdown. The strict malformed-crypttab check captured `/etc/crypttab:10: expected LUKS name, device and key file`; the test emitted `RYNIT_LUKS_INVALID_RELOAD_REJECTED reason=crypttab-validation`. The Rynit test QEMU exited with status 0; shutdown was not forced, the root filesystem was read-only, and no managed mounts remained.

Rynit initialized in 190 ms and the test target reported ready in 9,796 ms from QEMU launch. These are single-run fixture timings, not benchmark results. A separate Dinit recovery boot emitted `DINIT_RECOVERY_READY`, reached the serial login prompt, and QEMU exited with status 0 after the harness stopped at that prompt; this boot verifies recovery availability, not Dinit shutdown.

The image deployment's `rynalyze verify` accepted 194 units and 178 ordering edges. Its package-install shell could not remount `/` read-only while the deployment shell still held it busy, so it emitted `RYNIT_DEPLOY_ROOT_SYNCED_RW`; deployment then completed, the image passed `qemu-img check`, and both subsequent boot tests shut down cleanly.

## Reproduce

All commands run the lab tools from the repository root. They create VM files only below the Games2 state directory.

```bash
python3 vm/lab.py --timeout 300 --verbose deploy \
  --install-packages vm/state/packages/overlay \
  --vm-reexec-test --linked \
  --base vm/state/luks-tools-only.qcow2 \
  --output vm/state/artix-luks-ipcfix2.qcow2

python3 vm/lab.py --timeout 1800 test luks \
  --image vm/state/artix-luks-ipcfix2.qcow2

python3 vm/lab.py --timeout 600 test dinit \
  --image vm/state/artix-luks-ipcfix2.qcow2
```

The final LUKS case uses a disposable overlay created by the lab harness. Traces, JSON summaries, source snapshots, the VM harness log, and checksums are included in this directory. `lab.py`, `guest-luks-setup.sh`, `guest-luks-linear-layer.sh`, `guest-luks-test.sh`, and `ipc.rs` are the source snapshots used or relevant to the run.

## Failed attempts and correction

The first build-and-deploy attempt did not publish an image; its retained JSON reports `RYNIT_DEPLOY_FAILED line=145`. The packages produced in that guest were exported under `vm/state/packages/overlay`, then installed on a clean base in the successful deployment above. The initial strict test also stopped on an assertion mismatch: the parser rejected the malformed file with the diagnostic shown above, while the test incorrectly expected the literal phrase `invalid crypttab`. The assertion now checks the parser's actual path and reason. `first-assertion-mismatch.txt` records the observed failure; its original serial file was overwritten by the final rerun.

The host VM harness passed 97 tests after the test change. See vm-harness.txt. This closes only the tested LUKS-to-dm-linear topology; other device-mapper targets and the SDDM-backed PID 1 handoff remain open.
