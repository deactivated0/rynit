# Rynit Artix 0.1.0-68 / SDDM package 0.1.0-22, live TCG validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Configuration

The disposable base was the previously validated Artix SDDM fixture. Its
installed package set was upgraded to the seven saved packages below: core,
tools, services, compatibility, migration, and gaming `0.1.0-68`-source
packages, plus the updated Artix package `0.1.0-22`. The SDDM change only
altered service/package files, so the Artix package reused the unchanged
`rynit-service-ready` binary from `0.1.0-21`; its ordinary build still compiles
the helper from source. The Artix package check ran, `pacman -U` accepted the
runtime dependencies, and `rynalyze verify` passed in the package-only build
record. The `--nodeps` makepkg path is not a clean dependency-checked rebuild
of all seven packages.

Tests used QEMU TCG with four vCPUs and 4 GiB. The display-manager test used
QEMU's emulated Bochs display with headless rendering. No physical GPU,
passthrough, frame capture, or gaming workload was used.

## SDDM pre-start probe

The display-manager fixture now verifies the service pre-start directly. It
confirms SDDM is inactive, ensures `/run/sddm` is absent before starting
`graphical.target`, then waits for SDDM. The service's `ExecStartPre` recreates
the directory. Both greeter-only and autologin boots emitted:

```text
RYNIT_SDDM_PRESTART_PROBE_REMOVED path=/run/sddm
RYNIT_SDDM_PRESTART_READY uid=974 gid=974 mode=755
```

The package archive contains that `ExecStartPre`, depends on `coreutils`, and
omits the old `rynit-sddm.conf` rule. This covers both the no-optional-account
packaging issue and the actual SDDM startup path when SDDM is installed.

## Results

- Autologin reached the authenticated Wayland session with SDDM PID 316, Xorg
  PID 400, user manager PID 803, and session 1. The guest reported SDDM PSS
  12,113 KiB; this TCG sample is diagnostic only.
- Greeter-only reached SDDM PID 313, greeter PID 720, and Xorg PID 397.
- Both display-manager boots shut down without force, remounted root read-only,
  left zero managed mounts, and exited QEMU with status 0.
- The same upgraded image reached the Dinit recovery login and exited QEMU 0.
- `qemu-img check` reported no errors.

These tests prove functional service startup and recovery for this fixture.
They do not establish native display behavior, physical GPU output, game
performance, comparative boot speed, or production readiness.

## Checksummed artifacts

All VM artifacts and package archives are under `$RYNIT_WORKSPACE/vm/state`.

### Image and guest runs

| Artifact | SHA-256 |
|---|---|
| `artix-sddm-r68-artix22-tcg-r2.qcow2` | `9ba547c01628259b23b8082c5b6dfd2e1291ac54b518603cba0fd9def4a12b0f` |
| `artix-sddm-r68-artix22-tcg-r1-deploy.serial` | `10d29b07e96296fb4991befad6ecf07a4df733fab39a3cc38a4886c9803dda9b` |
| `artix-sddm-r68-artix22-tcg-r1-deploy.json` | `5c10e42190a075b492cd54eb03a69db86758a1465da10a4da2f822a617e2909a` |
| `artix-sddm-r68-artix22-tcg-r2-deploy.serial` | `2fc90c7cbf934fbb3ec6717d91037d93facd67583a0c72797b7660da38bfa8aa` |
| `artix-sddm-r68-artix22-tcg-r2-deploy.json` | `3fc86f735f1c578b88fe90c3346b64ebd84c3ad02a9d47e4b1d27ff1a44b1e74` |
| `artix-sddm-r68-artix22-tcg-r2-display-manager-test.serial` | `e2f4354e455e5398c9741de8baa6ebc0aff6babeab18b27cce578c5706b1233d` |
| `artix-sddm-r68-artix22-tcg-r2-display-manager-test.json` | `3b5ce61d83781debe7c87d9461173d4100d7980907a2915b730068311928d0f6` |
| `artix-sddm-r68-artix22-tcg-r2-display-manager-greeter-test.serial` | `d45d1aa08ead358781ff5a026a5c6569fbe258797236c73f2fac343ce552f521` |
| `artix-sddm-r68-artix22-tcg-r2-display-manager-greeter-test.json` | `767b9f47139c6460fc4652e98ad9c9b04c08a7c1861b3f58b79bf250f8d53baa` |
| `artix-sddm-r68-artix22-tcg-r2-dinit-test.serial` | `abd6ec549e67ea3b1558852a7ee7f5f976b013d291522826bc392817a078b56a` |
| `artix-sddm-r68-artix22-tcg-r2-dinit-test.json` | `f180e79b1bde67792ff245f1606e49e19c2d5b4dcd79f7ee3d2cc75225eb5093` |

### Package set

| Package | SHA-256 |
|---|---|
| `rynit-0.1.0-68-x86_64.pkg.tar.zst` | `1236cb4d7fd83be46593a46fc9209384247993979dad3bd07322b7c102755047` |
| `rynit-artix-0.1.0-22-x86_64.pkg.tar.zst` | `a4a1fd7c0dc4969b036f780c1bbaa5e7d429feba5ee889b16fbdbb53720bcd21` |
| `rynit-compat-0.1.0-5-x86_64.pkg.tar.zst` | `6fee68c319c138c70a2c09d3573c18ce962c2e1c8a8dba26f7e54e31e3095c2c` |
| `rynit-gaming-0.1.0-23-x86_64.pkg.tar.zst` | `5a664220df2e5cc50a7d3ea2d5ed33fd5f39cba25e0f2935705a2ef821888d0c` |
| `rynit-migrate-0.1.0-6-x86_64.pkg.tar.zst` | `257e3f5e395e1a4a7b6766308317e821e1b186ac560604c57ea31bcdd16eafa1` |
| `rynit-services-0.1.0-68-x86_64.pkg.tar.zst` | `edb831fa4e3b719a9b276655bf80b9807094933189f483852b921d38d72c0352` |
| `rynit-tools-0.1.0-68-x86_64.pkg.tar.zst` | `01f0cfaf29ee46dc2d9d16952168a979b94e3f2a1171dc361ce59cadb0698924` |
