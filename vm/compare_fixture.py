"""Generate native service definitions from one shared benchmark workload."""

from pathlib import Path

FIXTURE = "/usr/lib/rynit/compare-boot"
WORKLOAD = {
    "pid1-ready": ("oneshot", f"{FIXTURE} mark pid1-ready", ()),
    "mounts": ("oneshot", "/usr/bin/mount -a", ("pid1-ready",)),
    "hostname": ("oneshot", "/usr/lib/rynit/rynit-hostname", ("pid1-ready",)),
    "loopback": ("oneshot", "/usr/bin/ip link set lo up", ("pid1-ready",)),
    "getty": ("exec", "/usr/bin/agetty --keep-baud 115200 ttyS0 vt220", ("mounts", "hostname")),
    "a": ("notify", f"{FIXTURE} worker a", ("mounts",)),
    "b": ("notify", f"{FIXTURE} worker b", ("loopback",)),
    "c": ("notify", f"{FIXTURE} worker c", ("a", "b")),
    "ready": ("oneshot", f"{FIXTURE} report", ("getty", "a", "b", "c")),
    "shutdown": ("exec", f"{FIXTURE} shutdown", ("ready",)),
}


def stage_compare(path: Path, *, rival=None):
    rynit = path / "rynit"
    dinit = path / "dinit"
    for directory in (rynit, dinit, path / "empty"):
        directory.mkdir(parents=True)
    (path / "dinit.environment").write_text("!clear\nPATH=/usr/bin:/usr/sbin\nHOME=/\nLANG=C.UTF-8\n")
    (rynit / "compare.target").write_text("[Unit]\nDescription=Matched console workload\nRequires=ready.service\n")
    (dinit / "compare").write_text("type = internal\ndepends-on = ready\n")
    (rynit / "compare-shutdown.target").write_text("[Unit]\nDescription=Matched console and shutdown workload\nRequires=shutdown.service\n")
    (dinit / "compare-shutdown").write_text("type = internal\ndepends-on = shutdown\n")
    for name, (kind, command, depends) in WORKLOAD.items():
        native = ["[Unit]", f"Description=Matched benchmark {name}"]
        if depends:
            native.append("Requires=" + " ".join(f"{item}.service" for item in depends))
        native += ["[Service]", f"Type={kind}", f"ExecStart={command}", "TimeoutStartSec=30s"]
        if name == "getty":
            native += ["Console=yes", "NoNewPrivileges=no", "Restart=always"]
        (rynit / f"{name}.service").write_text("\n".join(native) + "\n")

        external = [f"type = {'scripted' if kind == 'oneshot' else 'process'}", f"command = {command}", "start-timeout = 30"]
        if kind != "oneshot":
            external.append(f"restart = {'true' if name == 'getty' else 'false'}")
        if kind == "notify":
            external.append("ready-notification = pipevar:DINIT_COMPARE_READY_FD")
        external += [f"depends-on = {item}" for item in depends]
        (dinit / name).write_text("\n".join(external) + "\n")

    if rival == "s6":
        stage_s6(path)
    elif rival == "openrc":
        stage_openrc(path)
    elif rival == "runit":
        stage_runit(path)
    elif rival == "systemd":
        stage_systemd(path)
    elif rival == "busybox":
        stage_busybox(path)
    elif rival == "sysvinit":
        stage_sysvinit(path)
    elif rival == "shepherd":
        stage_shepherd(path)
    elif rival == "finit":
        stage_finit(path)


def stage_finit(path: Path):
    """Stage the shared console workload as native Finit services."""
    source = path / "finit"
    source.mkdir()
    (source / "finit.conf").write_text(
        "# Pinned Finit 4.17 console comparison fixture.\n"
        "runlevel 2\n"
        "task [S] /usr/lib/rynit/compare/finit/sysinit -- Shared early setup\n"
        "service [2345] notify:systemd name:compare-a /usr/lib/rynit/compare-boot worker a -- Worker A\n"
        "service [2345] notify:systemd name:compare-b /usr/lib/rynit/compare-boot worker b -- Worker B\n"
        "service [2345] <service/compare-a/ready,service/compare-b/ready> notify:systemd name:compare-c /usr/lib/rynit/compare-boot worker c -- Worker C\n"
        "service [2345] notify:systemd name:compare-getty /usr/lib/rynit/compare-boot getty -- Serial getty\n"
        "task [2] <service/compare-a/ready,service/compare-b/ready,service/compare-c/ready,service/compare-getty/ready> /usr/lib/rynit/compare-boot report -- Readiness report\n"
    )
    sysinit = source / "sysinit"
    sysinit.write_text(
        "#!/bin/sh\n"
        "set -eu\n"
        "/usr/lib/rynit/compare-boot mark pid1-ready finit\n"
        "mount -a\n"
        "if [ -r /etc/hostname ]; then cat /etc/hostname >/proc/sys/kernel/hostname; fi\n"
        "/usr/bin/ip link set lo up\n"
        "printf '\\nRYNIT_FINIT_PID1_READY\\n' >/dev/ttyS0\n"
    )
    sysinit.chmod(0o755)
    shutdown = source / "root-read-only"
    shutdown.write_text("""#!/bin/sh
set -eu
options=$(findmnt -nro OPTIONS /)
case ",$options," in
    *,ro,*) printf 'RYNIT_COMPARE_FINIT_ROOT_READ_ONLY\\n' >/dev/ttyS0 ;;
    *) echo RYNIT_COMPARE_TEST_FAILED finit-root-writable >/dev/ttyS0; exit 1 ;;
esac
""")
    shutdown.chmod(0o755)


def stage_busybox(path: Path):
    """Stage a serial-console workload for BusyBox init's inittab model."""
    source = path / "busybox"
    source.mkdir()
    (source / "inittab").write_text(
        "::sysinit:/usr/lib/rynit/busybox/sysinit\n"
        "::once:/usr/lib/rynit/busybox/ready\n"
        "::once:/usr/lib/rynit/busybox/shutdown-watch\n"
        "::respawn:/usr/lib/rynit/busybox/worker c\n"
        "::respawn:/usr/lib/rynit/busybox/worker a\n"
        "::respawn:/usr/lib/rynit/busybox/worker b\n"
        "ttyS0::respawn:/usr/lib/rynit/busybox/getty\n"
        "::ctrlaltdel:/usr/bin/systemctl --force --force poweroff\n"
        "::shutdown:/usr/lib/rynit/busybox/shutdown-final\n"
    )
    scripts = {
        "sysinit": f"""#!/bin/sh
set -eu
{FIXTURE} mark pid1-ready busybox
printf '\\nRYNIT_BUSYBOX_PID1_READY\\n' >/dev/ttyS0
mkdir -p /run/rynit-compare
if ! grep -q ' /run ' /proc/mounts; then
    mount -t tmpfs -o mode=755,size=16M tmpfs /run
fi
mkdir -p /run/rynit-compare
mkdir -p /run/rynit-compare/ready
mount -a
/usr/bin/busybox hostname -F /etc/hostname
ip link set lo up
""",
        "worker": """#!/bin/sh
set -eu
name=${1:?worker name required}
case "$name" in
    a)
        exec /usr/lib/rynit/compare-boot worker a init-notify
        ;;
    b)
        exec /usr/lib/rynit/compare-boot worker b init-notify
        ;;
    c)
        /usr/lib/rynit/compare-boot await a b
        exec /usr/lib/rynit/compare-boot worker c init-notify
        ;;
    *) exit 2 ;;
esac
""",
        "ready": f"""#!/bin/sh
set -eu
{FIXTURE} await a b c getty
{FIXTURE} mark service-ready busybox
{FIXTURE} report
printf '\\nRYNIT_BUSYBOX_READY workers=a,b,c getty=started\\n' >/dev/ttyS0
""",
        "getty": """#!/bin/sh
set -eu
touch /run/rynit-compare/ready/getty
exec /usr/bin/agetty --local-line --keep-baud 115200 ttyS0 vt220
""",
        "shutdown-watch": """#!/bin/sh
set -eu
case " $(</proc/cmdline) " in
    *" rynit.compare_shutdown=1 "*) exec /usr/lib/rynit/compare-boot shutdown ;;
    *) exit 0 ;;
esac
""",
        "shutdown-final": """#!/bin/sh
set -eu
trap 'echo RYNIT_COMPARE_TEST_FAILED busybox-shutdown >&2' EXIT
sync
mount -o remount,ro /
options=$(findmnt -nro OPTIONS /)
case ",$options," in
    *,ro,*) printf 'RYNIT_COMPARE_BUSYBOX_ROOT_READ_ONLY\\n' >/dev/ttyS0 ;;
    *) exit 1 ;;
esac
trap - EXIT
""",
    }
    for name, contents in scripts.items():
        script = source / name
        script.write_text(contents)
        script.chmod(0o755)


def stage_sysvinit(path: Path):
    """Stage the same serial-console workload for SysVinit's inittab model."""
    source = path / "sysvinit"
    source.mkdir()
    (source / "inittab").write_text(
        "id:3:initdefault:\n"
        "si::sysinit:/usr/lib/rynit/sysvinit/sysinit\n"
        "a1:3:respawn:/usr/lib/rynit/sysvinit/worker a\n"
        "b1:3:respawn:/usr/lib/rynit/sysvinit/worker b\n"
        "c1:3:respawn:/usr/lib/rynit/sysvinit/worker c\n"
        "rd:3:once:/usr/lib/rynit/sysvinit/ready\n"
        "pw:3:once:/usr/lib/rynit/sysvinit/shutdown-watch\n"
        "s0:3:respawn:/usr/lib/rynit/sysvinit/getty\n"
        "ca:12345:ctrlaltdel:/usr/lib/rynit/sysvinit/shutdown -t1 -h now\n"
        "h0:0:wait:/usr/lib/rynit/sysvinit/shutdown-final\n"
    )
    scripts = {
        "sysinit": f"""#!/bin/sh
set -eu
{FIXTURE} mark pid1-ready sysvinit
printf '\\nRYNIT_SYSVINIT_PID1_READY\\n' >/dev/ttyS0
if ! grep -q ' /run ' /proc/mounts; then
    mount -t tmpfs -o mode=755,size=16M tmpfs /run
fi
mkdir -p /run/rynit-compare
mkdir -p /run/rynit-compare/ready
mount -a
cat /etc/hostname >/proc/sys/kernel/hostname
ip link set lo up
""",
        "worker": """#!/bin/sh
set -eu
name=${1:?worker name required}
case "$name" in
    a)
        exec /usr/lib/rynit/compare-boot worker a init-notify
        ;;
    b)
        exec /usr/lib/rynit/compare-boot worker b init-notify
        ;;
    c)
        /usr/lib/rynit/compare-boot await a b
        exec /usr/lib/rynit/compare-boot worker c init-notify
        ;;
    *) exit 2 ;;
esac
""",
        "ready": f"""#!/bin/sh
set -eu
{FIXTURE} await a b c getty
{FIXTURE} mark service-ready sysvinit
{FIXTURE} report
printf '\\nRYNIT_SYSVINIT_READY workers=a,b,c getty=started\\n' >/dev/ttyS0
""",
        "getty": """#!/bin/sh
set -eu
touch /run/rynit-compare/ready/getty
exec /usr/bin/agetty --local-line --keep-baud 115200 ttyS0 vt220
""",
        "shutdown-watch": """#!/bin/sh
set -eu
case " $(</proc/cmdline) " in
    *" rynit.compare_shutdown=1 "*) exec /usr/lib/rynit/compare-boot shutdown ;;
    *) exit 0 ;;
esac
""",
        "shutdown-final": """#!/bin/sh
set -eu
trap 'echo RYNIT_COMPARE_TEST_FAILED sysvinit-shutdown >&2' EXIT
sync
mount -o remount,ro /
options=$(findmnt -nro OPTIONS /)
case ",$options," in
    *,ro,*) printf 'RYNIT_COMPARE_SYSVINIT_ROOT_READ_ONLY\\n' >/dev/ttyS0 ;;
    *) exit 1 ;;
esac
trap - EXIT
exec /usr/lib/rynit/sysvinit/halt -p -f
""",
    }
    for name, contents in scripts.items():
        script = source / name
        script.write_text(contents)
        script.chmod(0o755)


def stage_shepherd(path: Path):
    """Stage the matched workload as GNU Shepherd services."""
    source = path / "shepherd"
    source.mkdir()
    (source / "init.scm").write_text("""(use-modules (shepherd service))

(define (run-once name requirements)
  (service (list (string->symbol name))
           #:requirement (map string->symbol requirements)
           #:start (lambda ()
                     (zero? (system* "/usr/lib/rynit/shepherd/worker" name)))
           #:one-shot? #t))

(define (run-long name requirements)
  (service (list (string->symbol name))
           #:requirement (map string->symbol requirements)
           #:start (make-forkexec-constructor
                    (list "/usr/lib/rynit/shepherd/worker" name))
           #:stop (make-kill-destructor)
           #:respawn? #t))

(define services
  (list (run-once "pid1-ready" '())
        (service '(root-read-only)
                 #:requirement '(pid1-ready)
                 #:start (lambda () #t)
                 #:stop (lambda _
                          (unless (zero? (system* "/usr/lib/rynit/shepherd/worker" "root-read-only"))
                            (error "failed to remount root read-only"))
                          #f))
        (run-once "mounts" '("root-read-only"))
        (run-once "hostname" '("root-read-only"))
        (run-once "loopback" '("root-read-only"))
        (run-long "a" '("pid1-ready" "mounts"))
        (run-long "b" '("pid1-ready" "loopback"))
        (run-long "c" '("pid1-ready" "a" "b"))
        (run-long "getty" '("mounts" "hostname"))
        (run-once "ready" '("getty" "a" "b" "c"))
        (run-long "shutdown" '("ready"))))

(register-services services)
(start-in-the-background (if (getenv "RYNIT_COMPARE_SHUTDOWN") '(shutdown) '(ready)))
(let ((port (open-file "/dev/ttyS0" "a")))
  (display "\\nRYNIT_SHEPHERD_PID1_READY\\n" port)
  (force-output port)
  (close-port port))
""")
    (source / "init.sh").write_text("""#!/bin/sh
set -eu
if ! grep -q ' /run ' /proc/mounts; then
    mount -t tmpfs -o mode=755,size=16M tmpfs /run
fi
mkdir -p /run/shepherd /run/rynit-compare
mkdir -p /run/rynit-compare/ready
exec /usr/bin/shepherd --config=/etc/shepherd.scm
""")
    (source / "init.sh").chmod(0o755)
    worker = source / "worker"
    worker.write_text("""#!/bin/sh
set -eu
name=${1:?service name required}
runtime=/run/rynit-compare
case "$name" in
    pid1-ready)
        exec /usr/lib/rynit/compare-boot mark pid1-ready shepherd
        ;;
    mounts)
        mount -a
        ;;
    hostname)
        cat /etc/hostname >/proc/sys/kernel/hostname
        ;;
    loopback)
        /usr/bin/ip link set lo up
        ;;
    a)
        exec /usr/lib/rynit/compare-boot worker a init-notify
        ;;
    b)
        exec /usr/lib/rynit/compare-boot worker b init-notify
        ;;
    c)
        /usr/lib/rynit/compare-boot await a b
        exec /usr/lib/rynit/compare-boot worker c init-notify
        ;;
    getty)
        : >"$runtime/ready/getty"
        exec /usr/bin/agetty --keep-baud 115200 ttyS0 vt220
        ;;
    shutdown)
        exec /usr/lib/rynit/compare-boot shutdown
        ;;
    root-read-only)
        sync
        mount -o remount,ro /
        options=$(findmnt -nro OPTIONS /)
        case ",$options," in
            *,ro,*) printf 'RYNIT_COMPARE_SHEPHERD_ROOT_READ_ONLY\\n' >/dev/ttyS0 ;;
            *) echo RYNIT_COMPARE_TEST_FAILED shepherd-root-writable >&2; exit 1 ;;
        esac
        ;;
    ready)
        /usr/lib/rynit/compare-boot await a b c getty
        /usr/lib/rynit/compare-boot mark service-ready shepherd
        /usr/lib/rynit/compare-boot report
        printf '\\nRYNIT_SHEPHERD_READY workers=a,b,c getty=started\\n' >/dev/ttyS0
        ;;
    *) exit 2 ;;
esac
""")
    worker.chmod(0o755)


def stage_s6(path: Path):
    source = path / "s6"
    for bundle, member in [("compare", "ready"), ("compare-shutdown", "shutdown")]:
        directory = source / bundle
        (directory / "contents.d").mkdir(parents=True)
        (directory / "type").write_text("bundle\n")
        (directory / "contents.d" / member).touch()
    for name, (kind, command, dependencies) in WORKLOAD.items():
        directory = source / name
        (directory / "dependencies.d").mkdir(parents=True)
        for dependency in dependencies:
            (directory / "dependencies.d" / dependency).touch()
        oneshot = kind == "oneshot"
        (directory / "type").write_text("oneshot\n" if oneshot else "longrun\n")
        (directory / "timeout-up").write_text("30000\n")
        if oneshot:
            (directory / "up").write_text(command + "\n")
        else:
            environment = ""
            if kind == "notify":
                (directory / "notification-fd").write_text("3\n")
                environment = "export S6_COMPARE_READY_FD=3\n"
            script = directory / "run"
            script.write_text("#!/usr/bin/sh\n" + environment + "exec " + command + "\n")
            script.chmod(0o755)


def stage_openrc(path: Path):
    source = path / "openrc"
    source.mkdir()
    for name, (kind, command, dependencies) in WORKLOAD.items():
        script = ["#!/usr/bin/openrc-run"]
        if dependencies:
            script += ["depend() {", "    need " + " ".join(f"compare-{unit}" for unit in dependencies), "}"]
        if kind == "oneshot":
            script += ["start() {", f"    {command}", "}"]
        else:
            executable, _, args = command.partition(" ")
            if kind == "notify":
                args += " openrc-notify"
                script += ["notify=fd:3"]
            script += ["supervisor=supervise-daemon", f"command={executable}",
                       f"command_args='{args}'"]
            if name == "getty":
                script += ["respawn_max=0"]
        service = source / f"compare-{name}"
        service.write_text("\n".join(script) + "\n")
        service.chmod(0o755)


def stage_runit(path: Path):
    runtime = "/run/rynit-compare"
    source = path / "runit"
    stages = source / "stages"
    stages.mkdir(parents=True)
    stage2 = ["#!/usr/bin/bash", "set -Eeuo pipefail",
              "trap 'echo RYNIT_COMPARE_TEST_FAILED runit-stage2-line=$LINENO' ERR"]
    for name, (kind, command, dependencies) in WORKLOAD.items():
        if kind == "oneshot":
            if name == "ready":
                script = ["#!/usr/bin/bash", "set -Eeuo pipefail",
                          f"{FIXTURE} await {' '.join(dependencies)}", command,
                          f": >{runtime}/ready/ready",
                          "exec /usr/bin/sleep infinity"]
            else:
                script = ["#!/usr/bin/bash", "set -Eeuo pipefail",
                          f"trap 'echo RYNIT_COMPARE_TEST_FAILED runit-{name}-line=$LINENO' ERR"]
                if dependencies:
                    script.append(f"{FIXTURE} await {' '.join(dependencies)}")
                script += [command, f": >{runtime}/ready/{name}", "exec /usr/bin/sleep infinity"]
            directory = source / "services" / name
            directory.mkdir(parents=True)
            (directory / "run").write_text("\n".join(script) + "\n")
            (directory / "run").chmod(0o755)
            continue
        script = ["#!/usr/bin/bash", "set -Eeuo pipefail",
                  f"trap 'echo RYNIT_COMPARE_TEST_FAILED runit-{name}-line=$LINENO' ERR"]
        if dependencies:
            script.append(f"{FIXTURE} await {' '.join(dependencies)}")
        if kind == "notify":
            command += " runit-notify"
        elif name == "getty":
            script.append(f": >{runtime}/ready/getty")
        script.append(f"exec {command}")
        directory = source / "services" / name
        directory.mkdir(parents=True)
        (directory / "run").write_text("\n".join(script) + "\n")
        (directory / "run").chmod(0o755)
    stage2.append(f"exec /usr/bin/runsvdir -P {runtime}/services")
    (stages / "2").write_text("\n".join(stage2) + "\n")


def stage_graph_scale(source: Path, count: int):
    for number in range(count):
        requirement = f"Requires=graph-load-{(number - 1) // 2:04d}.service\n" if number else ""
        (source / f"graph-load-{number:04d}.service").write_text(
            f"[Unit]\nDescription=Inactive graph fixture {number}\n{requirement}"
            f"[Service]\nType=exec\nExecStart=/usr/bin/true {number}\n"
            "Environment=GRAPH_FIXTURE=1\nRestart=on-failure\nTimeoutStartSec=5s\n"
        )


def stage_systemd(path: Path):
    source = path / "systemd"
    source.mkdir()
    for target, member in [("compare", "ready"), ("compare-shutdown", "shutdown")]:
        (source / f"{target}.target").write_text(
            "[Unit]\nDescription=Matched console workload\nDefaultDependencies=no\n"
            f"Requires=compare-{member}.service\nAfter=compare-{member}.service\n"
        )
    for name, (kind, command, dependencies) in WORKLOAD.items():
        unit = ["[Unit]", f"Description=Matched benchmark {name}", "DefaultDependencies=no",
                "Conflicts=shutdown.target", "Before=shutdown.target"]
        if dependencies:
            required = " ".join(f"compare-{item}.service" for item in dependencies)
            unit += [f"Requires={required}", f"After={required}"]
        mode = "exec" if kind == "exec" else kind
        unit += ["[Service]", f"Type={mode}", f"ExecStart={command}", "TimeoutStartSec=30s",
                 "StandardOutput=null", "StandardError=tty", "TTYPath=/dev/console"]
        if kind == "oneshot":
            unit += ["RemainAfterExit=yes"]
        if name == "getty":
            unit += ["Restart=always", "RestartSec=0"]
        (source / f"compare-{name}.service").write_text("\n".join(unit) + "\n")
