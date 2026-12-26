# Artix serial console authentication on KVM

The guest booted the packaged Artix session profile and presented the ordinary `agetty` prompt on `ttyS0`. The recorder waited for `interactive-lab.target` and the prompt before submitting credentials. The `login` PAM stack rejected the wrong password and then accepted the disposable account's correct password. The resulting non-root Bash session verified its real controlling TTY, elogind session name, and private runtime directory. The recorder ran a command through that shell and confirmed that logout returned to the getty prompt. Interactive trace · Recorded events

The test account and its generated password exist only in the disposable boot snapshot and read-only seed disk. The recorder ended the interactive boot after observing logout. A separate session test on the same image verified a clean Rynit shutdown. The Dinit recovery entry also reached its serial login prompt. Session shutdown · Dinit recovery

```sh
vm/lab.py --timeout 45 test interactive --image vm/state/artix.session.interactive.qcow2
vm/lab.py --timeout 65 test session --image vm/state/artix.session.interactive.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.session.interactive.qcow2
```
