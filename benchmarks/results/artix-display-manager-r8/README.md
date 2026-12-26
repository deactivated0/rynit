# Artix SDDM greeter capture attempt

The current SDDM greeter process test passed on the preserved Artix image
`artix.sddm.r10.qcow2`: SDDM, its Qt greeter, and Xorg were running, and the
guest powered off with the root filesystem read-only and no managed mounts.
The run used Artix kernel `7.3.7-artix1-1` and `rynit-artix 0.1.0-14`.
Machine-readable and serial evidence are preserved here.

I also tried capturing the VGA surface with QMP `screendump`. It returned a
1280x800 black frame. The lab QEMU binary reports only the `none` display
backend, so this frame cannot establish whether SDDM rendered pixels. The
blank capture is retained as a failed attempt; no visual-rendering claim is
made. Add a supported display backend to the isolated QEMU toolchain, or use
guest-side X11 capture, before treating greeter pixels and input as covered.

The test used a linked snapshot and placed temporary boot files and overlays
under `$HOME/.cache/rynit-vm`; it did not write to the Games2 source image.
The SDDM process test can be repeated with:

```sh
export RYNIT_LAB_STATE=/path/to/writable/vm-state
python3 vm/lab.py --timeout 120 test display-manager-greeter \
  --image /path/to/artix.sddm.r10.qcow2
```

`greeter-process.json` has `frame_capture: false`. The failed QMP frame is
`greeter-qmp-blank.ppm`; `qemu-display-backends.txt` records the frontend
limitation observed in this environment.
