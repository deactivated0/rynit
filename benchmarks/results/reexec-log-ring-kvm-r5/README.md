# Log-ring handoff audit Artix KVM check r5

The current Rynit source was compiled as an optimized x86_64 release binary with Rust release debug assertions enabled, then installed into a disposable linked Artix image based on the prior source-ownership audit. The VM runner used the existing Artix/KVM setup. The base image, Dinit entry, host init, and host boot configuration were preserved.

## Results

- Rynit smoke: manager initialization **14 ms**; `smoke.target` readiness **32 ms**; no forced shutdown, root remounted read-only, zero managed mounts remaining, QEMU status 0.
- Persistent logging: both boots succeeded. First boot manager initialization **11 ms**, target readiness **41 ms**; second boot **6 ms** and **32 ms**. The fixture exercises persistent log recovery, full-root ENOSPC handling/recovery, previous-boot reads, vacuuming, and writer-crash recovery. Both shut down cleanly, read-only, with zero managed mounts and QEMU status 0.
- Dinit recovery: recovery marker reached in **2,236 ms**, serial login readiness **3,238 ms**, QEMU status 0.
- The debug manager audit ran during Rynit service-manager boots and round-tripped the six-section handoff snapshot, including the bounded log ring.

The linked QCOW2 and raw JSON/serial/boot-timeline evidence are retained under `/tmp/rynit-lab-state`; this report includes copied raw test artifacts. The image remains layered on temporary Artix base images and is not a standalone image. This run deployed a current release binary directly; it did **not** rebuild the Artix packages or run the full package check. The host workspace suite, Clippy, and formatting checks passed separately. PID 1 `execve` restoration is still not implemented.

A separate earlier current-source VM image reached a headless Labwc desktop-ready marker and SDDM greeter; see [desktop validation](../artix-desktop-current-source-r1/README.md). This r5 overlay was tested through serial login readiness only. No GPU test or passthrough was attempted; the host has one GPU, and this user explicitly excluded those tests.
