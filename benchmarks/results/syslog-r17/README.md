# Syslog forwarding on Artix KVM

Release 17 adds the opt-in `rynlogd --syslog-socket=PATH` argument. The first guest boot verified the exact RFC 5424 informational datagram for the log-event service. The fixture then kept its Unix datagram socket open without reading while the logger processed a burst and rotated its archive. The guest removed the receiver socket and also verified recovery from an interrupted archive writer. The second boot ran without a receiver and verified previous-boot lookup, vacuum, and graceful archive sealing. Both boots shut down cleanly. First boot · Second boot

The first test uses a controlled datagram receiver. A separate test installed Artix syslog-ng 4.12.0-4 in a disposable overlay. The daemon parsed UTF-8 payloads and the user facility with both info and error severity. The archive retained a record emitted while the daemon was stopped, and forwarding resumed after restart with the same rynlogd PID. The daemon output contained no replay of the outage record. The guest shut down cleanly. Package installation · Daemon integration

General smoke and Dinit recovery also passed. Smoke · Dinit

```sh
vm/lab.py --timeout 100 test syslog --image vm/state/artix.syslog-r17.qcow2
vm/lab.py --timeout 90 test logging --image vm/state/artix.syslog-r17.qcow2
vm/lab.py --timeout 120 test smoke --image vm/state/artix.syslog-r17.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.syslog-r17.qcow2
```
