# SDDM and Wayland PID 1 re-execution, r68 / Artix-22 TCG diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope

This run extends the existing SDDM re-execution test to the r68 core package
set and `rynit-artix 0.1.0-22`. It also probes the new SDDM runtime-directory
pre-start directly. The package set was installed into the prior Artix SDDM
fixture, then the lab re-execution units were refreshed. Package archives and
the live SDDM/Wayland test reports are documented in the [package report](../package-r68-sddm-live-tcg-r1/README.md).

QEMU used TCG, four vCPUs, 4 GiB, and an emulated Bochs display with headless
rendering. This is a functional diagnostic, not a boot or gaming benchmark.
There was no physical GPU, passthrough, frame capture, or game workload.

## Pre-start probe and result

Before starting `graphical.target`, the test verified SDDM was inactive and
ensured `/run/sddm` was absent. The `sddm.service` `ExecStartPre` recreated it
with the SDDM account's expected ownership and mode:

```text
RYNIT_SDDM_PRESTART_PROBE_REMOVED path=/run/sddm
RYNIT_SDDM_PRESTART_READY uid=974 gid=974 mode=755
```

The authenticated Wayland session became ready, then PID 1 re-executed while
preserving PID 1, SDDM, Xorg, the user manager, session D-Bus, Labwc, PipeWire,
WirePlumber, and eight system-service process identities. The test emitted
`RYNIT_DISPLAY_MANAGER_REEXEC_SUCCESS` and `RYNIT_DISPLAY_MANAGER_REEXEC_TEST_COMPLETE`.

The run finished with a non-forced shutdown, root read-only, zero managed
mounts, and QEMU status 0. A separate boot of the same image reached the Dinit
recovery login and exited QEMU 0. `qemu-img check` reported no errors.

The one TCG run does not establish native timing, KVM performance, repeated-run
reliability statistics, physical display behavior, or gaming performance.

## Checksummed artifacts

All VM artifacts are under `$RYNIT_WORKSPACE/vm/state`:

| Artifact | SHA-256 |
|---|---|
| `artix-sddm-r68-artix22-tcg-r3.qcow2` | `048405280dfe6ffcfcc1e68e9528d40c9543b06d805177fdb91bca902e482243` |
| `artix-sddm-r68-artix22-tcg-r3-deploy.serial` | `6284eae6c3b40b30250326cdcdfc9181cfc47116d5d3e226932de3133906ba98` |
| `artix-sddm-r68-artix22-tcg-r3-deploy.json` | `aa3ff366da62985f3f762f806b382cf7abc6215bb7debaee42e017cd825cb0b8` |
| `artix-sddm-r68-artix22-tcg-r3-display-manager-reexec-test.serial` | `dbae497c8821de3fa1b0129c00884b6f629197bdd16de85cb216364fd4c4c66b` |
| `artix-sddm-r68-artix22-tcg-r3-display-manager-reexec-test.json` | `da6d8e08bf680d847bd134db05d74028b08ed3b971e7bda04e0b41809e91e044` |
| `artix-sddm-r68-artix22-tcg-r3-dinit-test.serial` | `a1b254bcdd83711ef074897626f0257331155930800cbbf04a9c4a907ad54147` |
| `artix-sddm-r68-artix22-tcg-r3-dinit-test.json` | `e3a667b4ad25cb726412c7957fac91f4eee92a5ca1b34583553cc216074942a5` |
