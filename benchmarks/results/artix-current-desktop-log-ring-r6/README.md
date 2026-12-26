# Current-source Artix desktop and greeter check r6

A current-source optimized Rynit binary with release debug assertions was installed into a disposable linked Artix desktop image based on the retained current-source v57 desktop fixture. This image was booted under QEMU/KVM without a host display backend.

## Results

- Authenticated desktop session reached `interactive-lab.target`; desktop readiness was **4,716 ms** after VM start. Rynit's user manager was ready in **41 ms**. Labwc, D-Bus, PipeWire, WirePlumber, the polkit agent, and the Rynit user manager were observed alive. Logout completed, QEMU returned 0, and desktop teardown took **6.7 ms**.
- The SDDM greeter scenario reached a live SDDM PID, greeter PID, and Xorg PID, then shut down cleanly. The serial marker followed the unterminated getty prompt; the host parser now accepts that form, with a regression test.
- Dinit recovery reached its marker and serial login in **2,158 ms** and **3,161 ms**, respectively; QEMU returned 0.
- All three Rynit scenarios used the release binary with debug assertions, so manager snapshot audits ran during the tests. The workspace tests, Clippy, and format check pass; all 33 QEMU-runner Python unit tests pass.

The retained QCOW2 layer depends on Artix backing images under `/tmp/rynit-lab-state`; copied raw boot JSON and serial traces are in `raw/`. This is process/session readiness in a headless virtual display. It does not verify rendered image quality, physical-seat behavior, Radeon performance, FPS, frame times, or input latency. No GPU gaming test or GPU passthrough was attempted.
