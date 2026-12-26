# Multiple and persistent `OnCalendar` rules in Artix KVM

Rynit `0.1.0-31` was built in the disposable Artix guest and installed on `vm/state/artix.calendar-multi-persistent-r39.qcow2`, based on the preceding Artix lab image. Privileged operations occurred in the VM; host boot configuration was not changed.

The activation fixture schedules one timer with separate noon and 18:00 UTC rules, jumps the disposable guest RTC to 17:59:58 UTC, and verifies the 18:00 activation. A second `Persistent=yes` timer has both hourly and daily rules; with an old timestamp it runs one catch-up and records the latest missed occurrence. The suite also confirms monotonic repeat/cancel, path reattachment, and clean shutdown. Raw serial and JSON results are included; QEMU exits with status 0 and emits `RYNIT_ACTIVATION_TEST_COMPLETE`.

The Dinit recovery boot on this image also exits with status 0 and reaches its console login. The exact QCOW2 remains at `$RYNIT_WORKSPACE/vm/state/artix.calendar-multi-persistent-r39.qcow2`.

`cargo test --workspace` passed after the multi-rule persistent scheduling change: 53 library tests, 18 manager integration tests, 2 service-ready tests, 1 compatibility test, 3 gaming tests, and 3 migration tests. Parser, bounded rule count, cache round-trip, union timing, duplicate coalescing, and persistent latest-occurrence behavior are covered. This does not establish support for timezone databases, fractional seconds, or timers that wake a suspended machine.
