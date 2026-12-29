# Dinit recovery after a failed Rynit boot: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The VM test deliberately made `/usr/bin/rynit` unavailable only in a disposable QCOW2 overlay. The guest's GRUB default remained the Rynit entry. That boot reached the initramfs error and emergency shell; a new QEMU boot selected the preserved Dinit entry, ran `DINIT_RECOVERY_READY`, and reached the serial login prompt. The temporary overlay passed `qemu-img check` and was discarded after the successful test.

| Check | Observed result |
| --- | --- |
| GRUB default / entries | Rynit default; Dinit recovery entry present |
| Rynit init failure | Initramfs reported the missing `/usr/bin/rynit` and entered its recovery shell at 5,867 ms |
| Dinit recovery marker | 5,757 ms after the recovery boot started |
| Dinit serial login prompt | 6,771 ms after the recovery boot started |
| QEMU status | 0 for setup, failed Rynit boot, and Dinit recovery |
| Disposable overlay integrity | `qemu-img check`: no errors |

Times include the QEMU firmware, GRUB, kernel, and guest startup. They are recovery observations, not boot comparisons. The Dinit marker is configured only in the Dinit recovery service; the harness also verifies the highlighted GRUB entry before accepting the result.

## Tested rollback procedure

If a separate Rynit boot entry fails while the root filesystem and GRUB remain readable, restart the machine to GRUB and choose **Artix Linux (Dinit recovery)**. Dinit boots the same root filesystem without executing `/usr/bin/rynit`. Keep this entry available. For physical testing, leave Dinit as the default and place Rynit in a separate entry. If the filesystem or bootloader itself is damaged, use the verified Artix rescue ISO instead.

The QEMU test starts from the persistent Artix/Rynit guest, verifies that GRUB defaults to Rynit and contains the Dinit entry, renames the Rynit executable inside a temporary overlay, and boots the failed default entry. It then launches a new QEMU instance, selects Dinit from the menu, and waits for both the Dinit marker and console login. The persistent source image and host were not modified.

## Configuration and limits

- Artix Linux x86_64, QEMU/KVM, 4 vCPUs, 4096 MiB RAM, VirtIO disk and network, serial console.
- The disposable QCOW2 overlay and raw VM state stayed under `/tmp`; they are not a persistent bootable image. Raw JSON and serial traces are preserved in `raw/`, with `SHA256SUMS` and `SOURCE_SHA256SUMS`.
- This validates the BIOS/GRUB recovery path in QEMU when the Rynit init executable is missing. It does not validate UEFI firmware behavior, physical hardware, recovery from filesystem or bootloader damage, or user-authenticated repair commands.
- No physical deployment, GPU test, or GPU passthrough was performed.

## Reproduction

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test rollback --image vm/state/artix.rynit.qcow2
```
