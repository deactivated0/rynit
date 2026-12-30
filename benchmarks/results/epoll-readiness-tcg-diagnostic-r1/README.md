# Epoll readiness diagnostic: Artix TCG

**This is a functional diagnostic, not a boot-time benchmark.** It records
which event sources were returned by Rynit's epoll loop in one software-
emulated Artix guest. TCG timing is not comparable to KVM or physical boots.

## Run configuration

- QEMU system emulator 11.1.3 from the private Games2 VM tool bundle
- TCG acceleration, four virtual CPUs, 2 GiB guest memory
- Existing diagnostic Artix image booted with `-snapshot`
- The harness stopped QEMU after the diagnostic summary and its 16 most
  frequent source rows arrived on serial

## Observed output

The guest reached `smoke.target` with a reported manager initialization of
86 ms and target readiness of 292 ms. About one second after startup, the
diagnostic reported:

| Diagnostic field | Value |
| --- | ---: |
| Epoll waits | 67 |
| Nonblocking waits | 0 |
| Empty returns | 0 |
| Returned events | 76 |
| Distinct source tokens | 40 |
| Source rows printed | 16 (the diagnostic's configured limit) |

The most frequent entries were the control listener (16 events), the signal
source (7), and the notify source for `lab-notify.service` (3). The next
13 printed sources each had two events. This observation did not show the
rapid sequence of immediately repeated waits seen in the older KVM trace.
It does not establish that the original KVM workload's source was identified:
the guest workload, emulator, and timing conditions differ, and only the
top 16 of 40 sources were printed.

## Limits and retained trace

QEMU was stopped intentionally after the diagnostic rows. This run did not
test graceful shutdown, and its timing values must not be used for comparisons.
A separate longer TCG smoke attempt on this image returned
`RYNIT_SMOKE_FAILED line=29` when `rynalyze learn` unexpectedly succeeded; that
smoke-test issue remains unresolved by this short capture.

The raw serial capture remains on Games2 at
`/mnt/Games2/rynit/vm/state/artix.epoll-source-diagnostic-20261230-r4-epoll-capture.serial`.
Its SHA-256 is
`dd5eabc8866981b6bdc52328d4e6350fba3d38d2666c1328ebc54cd3904fd34c`.
The post-fix KVM trace and matched boot comparison remain outstanding.
