# Current Rynit Artix desktop and recovery validation — 2026-12-14

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

This is a functional rerun of the saved Rynit `0.1.0-58` packages on a fresh linked Artix guest derived from the persistent Artix/Dinit base. The guest installed the packages with pacman, then booted Rynit as PID 1. It used QEMU/KVM with VirtIO storage, four vCPUs, 4 GiB RAM, the guest Artix `7.3.8-artix1-1` kernel, and the harness default disk cache (`none`). The desktop test was headless Labwc with Pixman software rendering.

The desktop image was created under `/tmp/rynit-lab-state/` and occupied about 1.6 GiB. Games2 had about 1 GiB free, so the image was not copied or flattened onto Games2. The image is scratch-only and may be gone after a host restart; the raw serial logs and JSON reports are preserved here. The saved logs have a verified SHA-256 manifest.

## Rynit desktop boot

The test authenticated through the guest serial getty, started the packaged user manager and desktop session, checked Labwc and PipeWire/WirePlumber readiness, then shut the session down cleanly.

| Measurement | Result |
|---|---:|
| PID 1 initialization | 11 ms |
| `interactive-lab.target` ready | 717 ms after guest boot |
| Serial login prompt | 2,228 ms after QEMU start |
| Authenticated login | 4,706 ms after QEMU start |
| Headless desktop ready | 4,921 ms after QEMU start |
| User manager target ready | 35 ms |
| Desktop test teardown | 5.32 ms |
| Desktop process group RSS / PSS | 85,444 / 52,704 KiB |
| Desktop process group threads | 24 |
| QEMU test exit | 0 |

This is one functional run, not a performance distribution or a comparison with another init. Its QEMU software-rendered desktop is not a physical GPU, frame-rate, or gaming test.

## Parser regression and Dinit recovery

The serial parser regression test was rerun directly:

```text
PYTHONPATH=vm python3 -m unittest \
  test_lab.BootReadinessTests.test_manager_marker_can_follow_an_unterminated_getty_prompt
Ran 1 test — OK
```

The regression fixture places `RYNIT_READY` after `rynit-lab login:` on the same unterminated serial line. The current desktop boot also reached its readiness marker and authenticated login successfully.

The same guest image booted its preserved Dinit recovery entry: `DINIT_RECOVERY_READY` was detected at 2,416 ms, the serial login prompt appeared at 3,417 ms, and QEMU exited 0. This validates the recovery path; it is not a Dinit-versus-Rynit timing comparison.

## Preserved evidence and limits

Raw deployment, export, desktop, and Dinit serial logs and JSON are in `raw/`. Verify them with:

```sh
(cd benchmarks/results/artix-current-r58-desktop/raw && sha256sum -c SHA256SUMS)
```

The release package archives are in `current-r58-release`; the matching Artix integration package is in `desktop-v8-r2`. No host init, bootloader, or essential configuration was modified. No GPU gaming test or passthrough was run.
