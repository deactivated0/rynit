# Finit console fixture functional check (TCG)

This check validates the corrected Finit console fixture and its tmpfiles
error gate. It is not a boot-speed sample. QEMU used TCG software emulation;
the KVM-only competitive matrix did not run.

## Result

- Finit 4.17 reached the PID 1 dispatch marker, all required service-ready
  markers, and the serial login prompt.
- The official functional validator returned `pass` and rejects any `tmpfiles:`
  error even when readiness and login markers also appear.
- The guest emitted no `tmpfiles:` error after the fixture adaptation.
- The guest root filesystem was verified as ext4.
- The refreshed QCOW2 overlay passed `qemu-img check`.
- QEMU used 4 vCPUs and 4096 MiB with TCG. No timings from this run are
  included in the competitive tables.

## Fixture adaptation

Finit 4.17's tmpfiles parser does not implement systemd path specifiers, ACL
or file-attribute rules, or Btrfs subvolume directives. In this empty ext4
console fixture, the guest moves these unused Arch rules to names that Finit's
`*.conf` search ignores: `home.conf`, `portables.conf`,
`systemd-nspawn.conf`, `journal-nocow.conf`, `systemd-tmp.conf`,
`systemd.conf`, and `tpm2-tss-fapi.conf`. The original files remain in the
disposable guest with the `.rynlab-disabled` suffix. The `/tmp` and `/var/tmp`
`q` fallback rules become `d` directory rules on ext4; their original file is
preserved as `tmp.conf.rynlab-original`.

This adapts only the empty console comparison workload. It does not establish
general compatibility between Finit's limited tmpfiles parser and Arch's full
tmpfiles configuration. Finit remains unmeasured in the KVM timing matrix.

## Reproduction and artifact integrity

The guest overlay was refreshed from `arch.compare-finit-r7.qcow2` using the
repository's `refresh-finit-bootstrap` lab command with `RYNIT_LAB_ACCEL=tcg`.
The functional validator ran from commit `2f0f2711d322a31a97e34502a98f19ffd032fd87`
with QEMU 11.1.3. The overlay and raw serial traces stay under
`/mnt/Games2/rynit/vm/state/` and are not committed.

| Artifact | SHA-256 |
| --- | --- |
| `arch.compare-finit-r9.qcow2` | `06b21d10aee404299c20972893b9b7760f185bf10fd9fc4b6e105c9dc792aaeb` |
| `finit-r9-functional/finit.serial` | `6c498692e4f69ca8b55a92ce1d25de578ad54275a4c7d9ce5155e7a84dd78b9e` |
| `finit-r9-functional/finit.diagnostics` | `2cdb39ceaf04e55cf15059e79ea18c330b751a97df3a95b553382553bcec9d85` |

The VM-state directory was on `/mnt/Games2`; its filesystem reported about
13.1 GB free after the run. No GPU, passthrough, or game test ran.
