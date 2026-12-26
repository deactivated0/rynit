# Multiple `OnCalendar` rules in Artix KVM

Rynit `0.1.0-31` was rebuilt as an Artix package inside the disposable Artix guest and deployed to `vm/state/artix.calendar-multi-r38.qcow2`, backed by the previous Artix desktop integration image. The host init and boot configuration were not changed.

The activation fixture uses two distinct lines, `OnCalendar=*-*-* 12:00:00` and `OnCalendar=*-*-* 18:00:00`. It starts the timer, advances the disposable guest RTC from 2035-01-01 11:14 UTC to 2035-01-02 17:59:58 UTC, and observes one activation at 18:00:00 UTC. The persistent timer also uses two rules (hourly and daily) and catches up once using the latest missed occurrence. The same suite verifies monotonic timer repeat/cancellation and path reattachment. The guest prints `RYNIT_ACTIVATION_TEST_COMPLETE`; QEMU exits zero and reports clean shutdown.

The Dinit recovery boot on this package image also exits zero and reaches the console login. JSON summaries and raw serial logs are retained here. The QCOW2 image remains under `$RYNIT_WORKSPACE/vm/state/`.

`cargo test --workspace` passed on the host development checkout before package build: 53 library tests, 18 manager integration tests, 2 service-ready tests, 1 compatibility test, 3 gaming tests, and 3 migration tests passed. This evidence validates the calendar union, duplicate coalescing, 32-rule bound, timer cache round-trip, and persistent latest-occurrence calculation. It does not validate suspend wakeups, timezone databases, or fractional seconds.
