# Minimal Artix base: current package installation under TCG

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-20  
Scope: install the already tested seven-package Rynit set into a linked overlay on the minimal Artix base, then validate Rynit boot, Dinit recovery, and headless desktop sessions. These are functional TCG checks, not release certification or performance comparisons.

## Installation

The starting image was the existing minimal Artix installation `artix.base.qcow2`, with a 12 GiB virtual disk. Its SHA-256 stayed `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`; all changes are in the disposable linked candidate image.

The first package install attempt exposed stale Artix package metadata: the desktop package request received HTTP 404s for packages that had moved. That disposable attempt failed without changing the base. The VM desktop installer now runs `pacman -Syu --needed --noconfirm` before installing the desktop dependencies. The next run completed the 214-package transaction, installed the Rynit packages, generated the updated initramfs, and shut down QEMU with status 0. The guest verifier accepted **150 units and 125 ordering edges**.

One install-shell hook printed `Failed to connect to udev via varlink: Connection refused` while refreshing udev rules because this package-install boot uses `init=/usr/bin/bash` and has no running udev service. The transaction continued through all post-transaction hooks and completed. The subsequent Rynit and Dinit boots and desktop checks passed. The deployment also printed the existing busy-root remount warning and completed its explicit root-sync fallback.

## Functional checks

| Check | Result |
|---|---|
| Rynit smoke | `smoke.target`, manager init 391 ms, target ready 1,483 ms; orderly shutdown, root read-only, zero managed mounts, QEMU 0 |
| Dinit recovery | `DINIT_RECOVERY_READY` and console login; QEMU 0 |
| Rynit desktop | Authenticated headless Labwc/PipeWire session and clean logout; QEMU 0 |
| Dinit desktop | Authenticated headless Labwc/PipeWire session and clean logout; QEMU 0 |
| VM harness regression | 159 tests passed, 0 failed; shell syntax check passed |

Timing fields are TCG diagnostics only and do not establish performance. No GPU test or GPU passthrough was run.

## Evidence and hashes

The linked image passed `qemu-img check`. Its package payloads come from the seven-package set in the [current-source package report](../artix-current-source-candidate-tcg-20261220-r1/README.md), whose payloads were byte-identical to the retained r68 package set. The candidate image, unchanged base, deployment scripts, and raw serial/JSON results are listed in `SHA256SUMS`.

- Deployment and package installation serial log and summary
- Rynit smoke serial log and summary
- Dinit recovery serial log and summary
- Rynit desktop serial log and summary
- Dinit desktop serial log and summary
- Disposable candidate image
- VM harness regression log
