# Socket activation handoff v6: Artix KVM validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope

This run validates the v6 socket-activation snapshot codec during a real Rynit boot, the socket activation services, clean shutdown, and the Dinit recovery entry. It does not execute `daemon-reexec`: the snapshot still has no descriptor transfer or manager restore path. These are correctness and recovery checks, not competitive performance results.

The guest used a disposable 12 GiB QCOW2 overlay over `vm/state/artix.base.qcow2`, QEMU's `q35,accel=kvm`, host CPU passthrough, and VirtIO storage/network. The installed guest was prepared from current source with debug manager audits enabled. Its package check reported **123 validated units and 94 ordering edges**. The base image SHA-256 was `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`.

The overlay is `/tmp/rynit-lab-state/artix-handoff-v6-socket-guestbuild-r2.qcow2` (SHA-256 `e2ecbad6b813a21b5ce1da11d552cbc0fbe75e07ad9f409f7c6d86d4434fe87b`). `qemu-img check` found no errors. The 2.93 GiB overlay is left in `/tmp` rather than copied to the nearly full Games2 filesystem; it is disposable and is not part of the package deliverable. Raw guest serial logs and JSON summaries are preserved in `raw/`.

## Results

| Check | Result |
|---|---|
| In-guest source package build/install | Passed; core, services, and tools packages installed; 123 units and 94 ordering edges validated |
| Socket activation target | Passed; manager init 12 ms, target readiness 1,322 ms |
| Socket behaviors | Passed Unix, TCP, UDP, protected IPC, restart/drain, and supervised `Accept=yes` stream connections |
| Rynit shutdown | QEMU status 0; not forced; root read-only; 0 managed mounts; kernel poweroff at 10,627 ms |
| Dinit recovery | Passed; `DINIT_RECOVERY_READY` and serial login prompt observed; QEMU status 0 |
| Login-line readiness parser regression | Passed targeted test and full `vm.test_lab` suite (34 tests) |

The socket target's readiness value is not a full desktop boot measurement. This run did not start a graphical desktop, compare another init, measure gaming, or run a GPU test. No GPU passthrough was configured.

## Reproduction

The guest image is transient. Rebuild it from the unchanged base with:

```sh
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py deploy --build-in-guest --debug-manager-audit --linked \
  --base vm/state/artix.base.qcow2 \
  --output /tmp/rynit-lab-state/artix-handoff-v6-socket-guestbuild-r3.qcow2
```

Then run:

```sh
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py test socket \
  --image /tmp/rynit-lab-state/artix-handoff-v6-socket-guestbuild-r3.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py test dinit \
  --image /tmp/rynit-lab-state/artix-handoff-v6-socket-guestbuild-r3.qcow2
PYTHONPATH=vm python3 -m unittest vm.test_lab
```

The package files installed in the guest are retained under `packaging/artifacts/2026-12-14-reexec-v6`. This run's raw reports, serial output, and their checksums are in `raw/` and `SHA256SUMS`.
