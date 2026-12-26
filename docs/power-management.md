# Suspend and hibernate

`rynctl suspend` and `rynctl hibernate` send the corresponding request to
`loginctl`, supplied by Artix's optional `elogind` package. Elogind handles
D-Bus sleep inhibitors, notifies registered clients to prepare, runs configured
sleep hooks and requests the kernel sleep state. Rynit does not write directly
to `/sys/power/state` or bypass login-session authorization. The command returns
when elogind accepts or rejects the request; it does not wait for resume.

```sh
rynctl suspend
rynctl hibernate
```

These operations use system scope. `--user`, unit filters, `--json`, `--now`
and `--no-block` are rejected because they do not apply to a system sleep
request. `--quiet` suppresses delegated standard output and preserves the
loginctl exit status. If elogind or `loginctl` is not installed, Rynit reports
the exec error. Kernel and hardware support for suspend/hibernate depends on
the machine and its sleep configuration; the headless QEMU environment cannot
validate real suspend/resume or disk hibernation.

Elogind implements its login manager independently of systemd and exposes
`loginctl suspend` and `loginctl hibernate` for this purpose. See the [elogind
loginctl manual](https://manpages.debian.org/trixie/elogind/loginctl.1.en.html)
and [elogind project documentation](https://github.com/elogind/elogind#differences-relative-to-systemd).
