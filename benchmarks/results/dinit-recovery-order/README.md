# Dinit recovery marker ordering

One earlier concurrent recovery test reached the serial login but timed out waiting for `DINIT_RECOVERY_READY`; the serial trace and result are retained. Six subsequent isolated boots of the unchanged image all passed. The missing marker's cause was not established.

The previous guest configuration allowed the marker and getty to start independently. The updated configuration has getty wait for the marker's successful start or failure. The marker writes directly to the guest serial TTY and drains its output before exiting. Dinit's `waits-for` relationship still allows getty to start when the marker fails; a two-second start timeout and one-second stop timeout bound the diagnostic service. See the [Dinit service documentation](https://davmac.org/projects/dinit/man-pages-html/dinit-service.5.html). The initial provisioned image uses the original echo marker until deployment installs the Rust fixture.

Ten isolated boots of the updated image observed both the marker and login prompt. These are functional checks, not proof that the original race caused the earlier missing record or that all timing failures are eliminated. Before observations · After observations

A disposable overlay then replaced the marker command with a nonexistent executable, checked that the intended fault and soft dependency were configured, and booted the Dinit recovery entry. The login prompt appeared despite the missing marker. Fault setup · Fault boot · Result

The Rynit smoke test also completed with a clean shutdown. Smoke trace

```sh
vm/lab.py --timeout 12 test dinit --image vm/state/artix.recovery-order.qcow2
vm/lab.py --timeout 45 test dinit-marker-failure --image vm/state/artix.recovery-order.qcow2
vm/lab.py --timeout 120 test smoke --image vm/state/artix.recovery-order.qcow2
```
