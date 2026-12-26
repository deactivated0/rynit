# Artix elogind and PAM verification on KVM

The `rynit-artix 0.1.0-3` package supervises the foreground elogind daemon. The guest verified that its main PID owns `org.freedesktop.login1`, that `seat0` exists, and that an unprivileged process cannot traverse the private readiness socket directory. A fixture exercised Artix's stock PAM `login` account and session stack for a disposable non-root user. It checked the inherited `XDG_SESSION_ID`, the ownership and mode of `/run/user/1001`, and a successful `loginctl` query as that user. PAM closed the session and Rynit shut down cleanly. Session verification · Guest package build

The same image passed D-Bus restart, udev coldplug and VirtIO hotplug tests, and the Dinit recovery entry reached a serial login. Five direct-kernel boots reached both `artix-session.target` and the serial login prompt. These runs check startup of the selected target. Graphical readiness and interactive authentication remain separate checks. Device and bus regression · Dinit recovery · Direct boot records

An early terminal fixture depended on a missing `libutempter.so.0`. Subsequent terminal-based attempts did not complete a test login. The passing check uses the real PAM account and session API directly and preserves the distribution's PAM configuration. Initial terminal attempt · Serial fixture attempt

A subsequent suite verified authentication and logout through the normal serial getty path. [Interactive console evidence](../artix-interactive/README.md)

The verified fixture image is `vm/state/artix.session.login.qcow2`. Its backing images are `artix.session.r3.qcow2` and `artix.fstab.verified.qcow2`. Checksums for the image chain and the exported package are in `vm/state/session.sha256`.

```sh
vm/lab.py --timeout 65 test session --image vm/state/artix.session.login.qcow2
vm/lab.py --timeout 70 test artix --image vm/state/artix.session.login.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.session.login.qcow2
benchmarks/boot.py --runs 5 --target artix-session.target --image vm/state/artix.session.login.qcow2
```
