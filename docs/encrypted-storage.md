# Key-file LUKS volumes

Rynit can unlock local LUKS volumes before mounting their filesystems or
activating swap. It closes managed mappings after their dependent storage
stops. Install Artix's `cryptsetup` package for the storage worker. The
worker invokes cryptsetup for the cryptographic and device-mapper operations.
Every graph containing a `.crypt` unit receives the generated
`rynit-device-mapper.service`; each mapping requires it, and it loads
`dm_crypt` before an open is attempted. This avoids depending on the kernel's
on-demand `char-major-10-236` alias path during parallel cold-boot unlocks.
On Artix, a `.crypt` unit automatically requires `udev-coldplug.service`
when the `rynit-artix` package provides it, keeping udev available through
mapping shutdown. Other configurations must arrange device discovery and
mapper events before starting the unit. [cryptsetup reference](https://gitlab.com/cryptsetup/cryptsetup/-/blob/main/man/cryptsetup.8.adoc)

## Use crypttab and fstab

Enable `rynit.fstab=native rynit.crypttab=native` on the Rynit guest boot
entry. Native crypttab uses `/etc/crypttab`. A record supplies the mapping
name, a block device path under `/dev` or `UUID=`, a key file, and optional
comma-separated options. The UUID identifies the LUKS header. Device
discovery must publish its alias in `/dev/disk/by-uuid`.

```text
data UUID=12345678-1234-5678-9abc-def012345678 /etc/rynit/keys/data luks
```

This generates `data.crypt` and makes an fstab entry using
`/dev/mapper/data` depend on it. Managed devices may also back other `.crypt`
units. A key file on a managed local mount adds a dependency on that mount.
The graph validator rejects cycles.

| Option | Meaning |
| --- | --- |
| `luks` | Unlock a LUKS volume. The worker recognizes LUKS1 and LUKS2 identities. |
| `readonly` | Open the device mapper read-only. Use compatible filesystem mount options. |
| `nofail` | The generated cryptsetup target can succeed if this mapping fails. An fstab consumer keeps its own failure policy. |
| `noauto` | Skip automatic activation by the cryptsetup target. An active dependent or a manual start can still request the mapping. |

```sh
rynalyze verify --fstab /etc/fstab --crypttab /etc/crypttab
rynalyze compile --fstab /etc/fstab --crypttab /etc/crypttab
rynctl list-units --all --type=crypt
rynctl status data.crypt
```

The compiled graph validates both files before reuse. Recompile after
changing either. Existing encryption for the root filesystem stays with the
initramfs. This loader accepts key files. Interactive, TPM, removable key
providers and other crypttab options require separate integration.

## Define a mapping directly

A file named `data.crypt` defines the device name `/dev/mapper/data`.
Explicit units also work without the crypttab generator.

```ini
[Crypt]
What=/dev/vdb1
KeyFile=/etc/rynit/keys/data
TimeoutStartSec=30s
TimeoutStopSec=5s
```

Key files must be root-owned regular files between 1 byte and 64 KiB with
no permissions for group or other users. Their directory chain must be
root owned and protected from other writers. Symlinks in that chain or at
the key file are rejected. The worker opens the key and reads it through a
descriptor path supplied to cryptsetup. The key contents stay outside unit
definitions, command arguments and Rynit logs.

Rynit rejects an already-active mapping and checks the device-mapper UUID
and name before closing a managed mapping. Use a dedicated name for each
Rynit unit. Administrators and other managers should coordinate changes to
those names. [Linux device-mapper attributes](https://docs.kernel.org/admin-guide/abi-testing-files.html#abi-file-testing-sysfs-block-dm)

[Encrypted data and swap Artix KVM results](../benchmarks/results/luks-r29/README.md) · [Earlier Artix guest results](../benchmarks/results/luks-r28/README.md)
