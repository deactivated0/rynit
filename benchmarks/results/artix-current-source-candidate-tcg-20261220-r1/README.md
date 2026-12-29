# Current-source Artix package candidate: TCG validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-20  
Scope: rebuild and install all seven Rynit Artix packages from the current workspace source in a disposable guest, then validate boot, Dinit recovery, and a headless desktop session. This is functional evidence under QEMU TCG, not release certification or a competitive performance benchmark.

## Build and install

The disposable linked candidate uses `artix-current-source-r68-tcg-r3.qcow2` as its backing image. The source packages were built inside Artix with Rust 1.100.1 / LLVM 23.1.7 using four emulated vCPUs and 4 GiB guest RAM. Core and optional `makepkg` checks passed **297 tests, 0 failed**, plus shell completion checks. Package versions and SHA-256 digests are in `SHA256SUMS`.

| Package | Version |
|---|---:|
| `rynit` | `0.1.0-68` |
| `rynit-tools` | `0.1.0-68` |
| `rynit-services` | `0.1.0-68` |
| `rynit-artix` | `0.1.0-22` |
| `rynit-compat` | `0.1.0-5` |
| `rynit-migrate` | `0.1.0-6` |
| `rynit-gaming` | `0.1.0-23` |

## Runtime payload comparison

Each of the seven newly built package archives was compared with its same-named archive in `artix-current-source-r68-tcg-r3`. All **68 non-metadata payload files** were byte-identical. `.PKGINFO`, `.BUILDINFO`, and `.MTREE` were excluded from the comparison. This confirms the rebuild introduced no runtime payload change relative to that retained r68 package set; it does not convert TCG checks into performance evidence.

`rynalyze verify` validated **198 units and 186 ordering edges** after installation. The Artix desktop dependencies were present, including Labwc, Wayland utilities, PipeWire, WirePlumber, NetworkManager, seatd, polkit, and SDDM. During deployment, the guest reported that remounting `/` was busy; the deployment's root-sync fallback completed and emitted `RYNIT_DEPLOY_ROOT_SYNCED_RW` before `RYNIT_DEPLOY_COMPLETE`. QEMU exited 0.

## Functional checks

| Check | Result |
|---|---|
| Rynit smoke | `smoke.target`, manager init 550 ms, target ready 1,495 ms; orderly shutdown, root read-only, zero managed mounts, QEMU 0 |
| Dinit recovery | `DINIT_RECOVERY_READY` and console login; QEMU 0 |
| Rynit desktop | Authenticated headless Labwc/PipeWire session and clean logout; QEMU 0 |
| Dinit desktop | Authenticated headless Labwc/PipeWire session and clean logout; QEMU 0 |

All timing values came from TCG and are functional diagnostics only. They do not establish boot or desktop performance. No GPU test or GPU passthrough was used.

The candidate image passed `qemu-img check`. The backing image SHA-256 remained `eae90d900083edf4bde6aff4a6012d6f79650617dfc57c5149d56d011d2c3b01`; the candidate SHA-256 is recorded in the manifest. The candidate is a disposable overlay based on the retained r68 Artix image, rather than a new ISO installation. KVM comparative studies and release-candidate KVM validation remain open because this account cannot open `/dev/kvm` (`EACCES`).

## Evidence

- Guest build, package checks, install, and `rynalyze verify` serial log and summary
- Rynit smoke serial log and summary
- Dinit recovery serial log and summary
- Rynit desktop serial log and summary
- Dinit desktop serial log and summary
- Disposable candidate image
- Built package artifacts
