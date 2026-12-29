# ExecReload package-check follow-up

## Findings

The initial Artix package-check failure remains unconfirmed. Its saved serial
trace did not retain the failing `rynctl` stderr, so the assertion that failed
cannot be reconstructed from that run.

Saved Artix TCG artifacts provide two additional non-reproductions using the
historical 500 ms `TimeoutStartSec` version of the manager integration test:

- A full workspace test run passed all 253 library tests and all 52 manager
  integration tests, including
  `exec_reload_reports_failure_and_enforces_the_service_deadline`.
- Eight concurrent invocations of that exact test each exited successfully.

The first full-suite attempt in this investigation had one separate failure:
the socket-activation test received `NetworkUnreachable` because the guest
loopback interface was not up. Bringing up `lo` before the suite made the
full workspace tests and shell-completion check pass. That fixture issue did
not reproduce as an `ExecReload` failure.

## Conclusion and limits

The historical test passed with its 500 ms deadline in the saved full-suite
run and in the eight-process stress run. At this report's source checkpoint,
the test used a 5 s deadline for the immediate-failure case and a separate
100 ms deadline check. The later current source restored the original 500 ms
case and added captured `rynctl` output to the assertions. A retained trace of
the original failure now shows that the command returned status 1 but its
stderr did not contain the expected exit-status wording; the old trace still
does not contain the actual stderr. Available evidence therefore does not
identify the original package-check cause. No service-manager behavior was
changed based on a speculative cause.

These were TCG functional checks, not performance measurements. The saved
source snapshot's `manager.rs` SHA-256 was
`c099c23b8e527cabca3c9f7a8ebca690f361e15133c99f01293f6a264fe37f6d` and
contained the historical 500 ms case. Raw traces and VM images remain in
ignored local Games2 VM state and are not included in this report.
