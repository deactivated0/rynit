# Artix headless desktop and gaming lifecycle — 2026-12-14

## Scope

Functional validation of the rebuilt Artix packages in an isolated QEMU/KVM guest. The test image uses linked QCOW2 overlays, a 4-vCPU/4-GiB guest, serial console, no host display backend, and `RYNIT_LAB_DISK_CACHE=writeback`. The cache override was used for functional testing on the slow, nearly full spinning Games2 volume; this configuration is unsuitable for boot-time comparisons. The desktop is headless Labwc with Pixman. No host bootloader, init, or essential configuration was modified.

## Results

- All seven packages (`rynit`, `rynit-tools`, `rynit-services`, `rynit-artix`, `rynit-compat`, `rynit-migrate`, and `rynit-gaming`) were built and installed in the guest. Their archives are in the package artifact directory.
- `desktop-gaming-long-start`: exit 0, no harness error. Rynit initialized in 11 ms; `interactive-lab.target` readiness was 616 ms. The getty printed `rynit-lab login: RYNIT_READY ...` without a newline, and the parser recognized the readiness marker. The authenticated headless session reported desktop readiness at 19,316 ms from boot, manager readiness at 35 ms, teardown at 12.7 ms, and aggregate desktop RSS/PSS of 78,912/49,657 KiB (23 threads). The slow total includes boot, login, and session startup; it is not a desktop startup comparison.
- The session's dummy gaming probe observed CPU weight 300 and I/O weight `default 200`, then verified cgroup cleanup. It did not launch a game, collect frame times, or exercise a GPU.
- `desktop-audio`: exit 0, no harness error. Emulated Intel HDA/PipeWire playback was captured at 44.1 kHz stereo and contained the expected 523 Hz and 877 Hz tones. Desktop readiness was 6,505 ms in this separate run.
- `dinit`: exit 0, no harness error. The image booted to the preserved Dinit recovery login; measured harness boot success was 3,127 ms.
- The full host-side VM harness suite passed: `PYTHONPATH=vm python3 -m unittest vm.test_lab` (36 tests). The focused same-line readiness parser test also passed as part of that suite.
- `qemu-img check` reported no errors for `artix-desktop-gaming-v8-r8-long-start.qcow2`.

## Artifacts and limits

The raw JSON, exit codes, serial logs, and setup logs in `raw/` preserve the successful and diagnostic attempts. `raw/SHA256SUMS` records their checksums. The final linked image is `vm/state/artix-desktop-gaming-v8-r8-long-start.qcow2` with SHA-256 `b796691f0cbfc9ba2c391741551c258207da06c3feb68d97835beff1d8e8463d`. Its backing chain includes `vm/state/artix-desktop-gaming-v8-r2.qcow2`, `vm/state/artix.base.qcow2`, and intermediate files, including `/tmp/rynit-lab-state/artix-timer-v8-r1.qcow2` and `/tmp/rynit-lab-state/artix-handoff-v7-automount-r1.qcow2`. Keep the entire chain available to boot this linked image; the top layer is not standalone. The two `/tmp` layers occupy about 3.8 GiB; a read-only zlib size estimate for them is about 1.82 GiB, while Games2 has about 1.2 GiB free. I did not attempt to write a flattened copy because it could exhaust the volume. `/tmp` is volatile, so the linked image may need to be rebuilt after a host reboot. Source, package archives, test logs, and the original Artix/Dinit base are stored on Games2.

These results establish only package/install, desktop-session, virtual-audio, gaming cgroup lifecycle, parser, and Dinit recovery behavior in this VM. They do not establish production readiness, lower boot time than Dinit, competitive performance, or real-game performance. No GPU gaming test or passthrough was run, as requested.
