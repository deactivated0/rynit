# Multiple path conditions in Artix KVM

Rynit `0.1.0-32` was rebuilt as an Artix package inside the disposable guest and tested on `vm/state/artix.multi-path-r42.qcow2`. The host init and boot settings were not changed.

A single `.path` unit now accepts up to 32 distinct conditions. The Artix fixture watches two different `PathExists=` paths; it confirms both can activate the same service, preserves reattachment after a missing ancestor is replaced, and does not follow a symlinked ancestor. The same activation run also passes timer repeat/cancel, persistent catch-up, explicit calendar scheduling and clean shutdown. It prints `RYNIT_ACTIVATION_TEST_COMPLETE`; QEMU exits zero.

The Dinit recovery boot on the same package image exits zero and reaches its console login. Workspace coverage includes all three path condition modes in one unit, duplicate coalescing, rule-count bounds, graph-cache serialization, independent triggering, and protection against treating a disappearing `PathExists=` condition as a trigger. The full `cargo test --workspace` run passed 53 library and 19 manager integration tests, as well as the CLI/helper suites.

JSON summaries, raw serial logs, and the built package are included. The QCOW2 is retained at `$RYNIT_WORKSPACE/vm/state/artix.multi-path-r42.qcow2`.
