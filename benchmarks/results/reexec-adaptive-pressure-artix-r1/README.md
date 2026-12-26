# Adaptive pressure state across PID 1 re-exec

## Result

One Artix x86_64 KVM run exercised adaptive startup concurrency during the
existing LUKS storage re-execution test. The guest reported
`concurrency=adaptive`, verified readable CPU and memory PSI counters, and then
called `rynctl daemon-reexec` while an encrypted data filesystem, two LUKS
mappings, and swap were active. It verified that PID 1 retained its start time,
mapper device identities stayed the same, the data mount and swap stayed
active, and encrypted data remained readable after the handoff. The serial log
contains:

```text
RYNIT_REEXEC_STORAGE_SUCCESS pid1_same=1 crypt_mappings_same=1 swap_active=1 mounted_data_same=1
```

The test then passed its existing storage ownership, partial-open cleanup,
hotplug recovery, malformed-config rejection, and orderly shutdown checks.
The guest shut down without forced kills, remounted root read-only, left zero
managed mounts, and QEMU exited 0. A separate boot of the same image selected
the preserved Dinit entry, emitted `DINIT_RECOVERY_READY`, and reached the
serial login prompt.

This is one functional re-execution run, not a repeated reliability campaign
or a competitive boot benchmark. The readiness measurement includes the LUKS
fixture and is not comparable to a normal boot: PID 1 initialized in 9 ms and
the fixture target was ready in 1,628 ms. No GPU, game, or passthrough test was
run.

## Implementation and verification

The handoff snapshot now includes PSI reader availability, cumulative CPU and
memory stall baselines, the last sample's monotonic time, the current adaptive
cap, and typed inherited PSI descriptors. Restore validates descriptor roles
against the saved reader state and reinstates the cap and sample baseline.
Handoff decoding remains compatible with v9 snapshots; descriptor manifest v2
is accepted when it contains no new PSI roles.

Host verification passed 168 `rynit` library tests plus the binary test suites,
the login-prompt-line readiness regression, and all 73 VM harness tests. The
full four-crate workspace test suite passed with default features and again
with all features plus the required LLVM profile-generation flag. Strict
all-target/all-feature Clippy, formatting, Python syntax, and guest shell syntax
checks passed. The guest rebuilt the Artix packages from this source and passed
the LUKS test and Dinit recovery boot. The first harness attempt used the wrong
readiness field name (`scheduler` instead of `concurrency`); the assertion was
corrected, then extended to require live PSI counters and rerun successfully.
The current handoff decoder completed a 61-second AddressSanitizer fuzz run
over the copied 1,669-input corpus: 2,261,536 executions, edge coverage 3,589,
feature count 6,736, and no crash or sanitizer finding. Thirty-seven new
SHA-1-named coverage inputs were promoted to the checked-in corpus after
content-name validation. A 100,000-execution replay over the expanded corpus
also passed, producing five more validated seeds; the handoff corpus now has
1,711 inputs. The starting corpus checksums are retained. Detailed serial
logs, JSON reports, fuzz summaries, and package archives are stored under
`raw/` and
`packaging/artifacts/2026-12-15-reexec-adaptive-pressure-artix-r1/`.
Verify retained artifacts with `SHA256SUMS`.

The standard Artix smoke suite also passed against this build. Its guest fixture
previously expected `daemon-reexec` to refuse a state that the current
supported restore now accepts. I updated it to require unchanged PID 1 start
time and an active default target after re-exec, and made the harness require
that marker. The refreshed fixture reached smoke-target readiness in 186 ms,
login in 3,008 ms, and shut down without forced kills, with root read-only,
zero managed mounts, and QEMU status 0. This is a functional smoke run, not a
competitive boot result. Its raw logs and JSON report are in `raw/`.

## Reproduction

The run used a disposable linked QCOW2 image in `/dev/shm` to avoid writing a
multi-gigabyte test chain to the nearly full Games2 filesystem. Rebuild from
the checked-in Artix base image with a scratch directory that has at least 3
GiB free:

```sh
mkdir -p /var/tmp/rynit-lab
RYNIT_LAB_STATE=/var/tmp/rynit-lab RYNIT_LAB_SCRATCH=/var/tmp/rynit-lab \
  python3 vm/lab.py --timeout 1800 deploy --build-in-guest --with-extras artix --linked \
  --base vm/state/artix.base.qcow2 \
  --output /var/tmp/rynit-lab/artix.adaptive-reexec-artix.qcow2

RYNIT_LAB_STATE=/var/tmp/rynit-lab RYNIT_LAB_SCRATCH=/var/tmp/rynit-lab \
  python3 vm/lab.py --timeout 300 test luks \
  --image /var/tmp/rynit-lab/artix.adaptive-reexec-artix.qcow2

RYNIT_LAB_STATE=/var/tmp/rynit-lab RYNIT_LAB_SCRATCH=/var/tmp/rynit-lab \
  python3 vm/lab.py --timeout 120 test dinit \
  --image /var/tmp/rynit-lab/artix.adaptive-reexec-artix.qcow2
```

The test disk was kept in volatile `/dev/shm`; only source, package archives,
reports, and raw logs were retained in the repository. Games2 had 459 MiB free,
which was insufficient for the linked image's backing chain. Reproduction
requires sufficient temporary disk space.

The final disposable overlay's SHA-256 was
`d4924c2bddcbcdb6c15558a0c155aafa702f029d3c20c890f9cf28b8f0ee0855`. This hash
covers that QCOW2 layer only, not its backing images. `SHA256SUMS` covers the
retained raw reports, serial logs, and package archives.
