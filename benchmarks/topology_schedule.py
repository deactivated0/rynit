#!/usr/bin/env python3
"""Measure Rynit's logical and physical job limits with matching host and guest SMT."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import socket
import subprocess
import tempfile
import time

from boot import describe, lab, sha256
from compare import describe_paired, disk_chain
from schedule import TARGET, boot, save

MODES = ("logical", "cores")
PRESSURE = ("idle", "cpu")


def host_siblings(cpu):
    file = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/core_cpus_list")
    mask = set()
    for part in file.read_text().strip().split(","):
        start, _, end = part.partition("-")
        mask.update(range(int(start), int(end or start) + 1))
    return mask


def parse_host_cpus(value):
    """Select two distinct pairs of SMT siblings in guest CPU order."""
    cpus = tuple(int(cpu) for cpu in value.split(","))
    available = os.sched_getaffinity(0)
    if len(cpus) != 4 or len(set(cpus)) != 4 or not set(cpus) <= available:
        raise ValueError("specify four distinct, available host CPUs")
    groups = [host_siblings(cpu) for cpu in cpus]
    if (groups[0] != groups[1] or groups[2] != groups[3]
            or groups[0] & groups[2] or any(len(group) != 2 for group in groups)):
        raise ValueError("specify two distinct pairs of SMT siblings")
    return cpus


def monitor_command(stream, command):
    stream.write(json.dumps({"execute": command, "id": command}).encode() + b"\r\n")
    while line := stream.readline(65536):
        message = json.loads(line)
        if message.get("id") != command:
            continue
        if "return" in message:
            return message["return"]
        raise RuntimeError(f"{command}: {message.get('error', 'missing QMP response')}")
    raise RuntimeError(f"QEMU monitor closed during {command}")


def place_vcpus(child, path, host_cpus):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
        connection.settimeout(3)
        deadline = time.monotonic() + 3
        while True:
            try:
                connection.connect(str(path))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                if child.poll() is not None or time.monotonic() >= deadline:
                    raise
                time.sleep(0.01)
        with connection.makefile("rwb", buffering=0) as stream:
            if "QMP" not in json.loads(stream.readline(65536)):
                raise RuntimeError("missing QEMU monitor greeting")
            monitor_command(stream, "qmp_capabilities")
            vcpus = sorted(monitor_command(stream, "query-cpus-fast"), key=lambda cpu: cpu["cpu-index"])
            if [cpu.get("cpu-index") for cpu in vcpus] != list(range(4)):
                raise RuntimeError("unexpected QEMU vCPU allocation")
            for index, (guest, host) in enumerate(zip(vcpus, host_cpus, strict=True)):
                props = guest.get("props", {})
                if (props.get("socket-id"), props.get("core-id"), props.get("thread-id")) != (0, index // 2, index % 2):
                    raise RuntimeError("unexpected QEMU vCPU core or thread topology")
                tid = guest.get("thread-id")
                if not isinstance(tid, int) or tid <= 0 or not Path(f"/proc/{child.pid}/task/{tid}").is_dir():
                    raise RuntimeError("QEMU reported an invalid vCPU thread ID")
                os.sched_setaffinity(tid, {host})
                if os.sched_getaffinity(tid) != {host}:
                    raise RuntimeError("kernel did not retain vCPU affinity")
            monitor_command(stream, "cont")
    return dict(enumerate(host_cpus))


def topology_qemu(options, control):
    args = lab.qemu(options.image, options.memory, options.cpus, snapshot=True)
    args[args.index("-smp") + 1] = "4,sockets=1,cores=2,threads=2"
    if options.amd:
        args[args.index("-cpu") + 1] = "host,topoext=on"
    return args + ["-S", "-qmp", f"unix:{control},server=on,wait=off"]


def effective_limit(log):
    marker = re.search(
        r"^RYNIT_READY target=schedule-lab\.target .*? jobs=(\d+) storage_jobs=(\d+) job_policy=(\S+)",
        log.read_text(errors="replace"), re.MULTILINE,
    )
    return marker.groups() if marker else None


def capture(options, pressure, limit, log):
    with tempfile.TemporaryDirectory(prefix="rynit-qmp-", dir=lab.vm_temp_dir()) as directory:
        control = Path(directory) / "qmp.sock"
        mapping = {}

        def on_start(child):
            mapping.update(place_vcpus(child, control, options.host_cpus))

        result = boot(options.image, options.image, options, pressure, "static", log,
                      qemu_args=topology_qemu(options, control), on_start=on_start, jobs=limit)
    if not result["error"]:
        expected = (str(4 if limit == "logical" else 2), "0", limit)
        if effective_limit(log) != expected:
            result["error"] = "guest used an unexpected startup job limit"
        elif result.get("shutdown_forced") is not False or result.get("shutdown_root_read_only") is not True:
            result["error"] = "guest did not shut down cleanly"
        else:
            result["effective_jobs"] = int(expected[0])
    result["vcpu_to_host_cpu"] = mapping
    result["job_limit"] = limit
    save(log.with_suffix(".json"), result)
    return result


def verify(options, root):
    cases = (
        ("restricted", "exec taskset --cpu-list 0,1 /usr/bin/rynit", ("1", "0", "cores")),
        ("unavailable", "mount -t tmpfs -o ro,nodev,nosuid,noexec tmpfs /sys/devices/system/cpu && exec /usr/bin/rynit",
         ("4", "0", "cores-fallback")),
    )
    for name, prepare, expected in cases:
        log = root / f"{name}.serial"
        with tempfile.TemporaryDirectory(prefix="rynit-qmp-", dir=lab.vm_temp_dir()) as directory:
            control = Path(directory) / "qmp.sock"
            args = lab.guest_kernel(topology_qemu(options, control), "init=/usr/bin/bash",
                                    f"rynit.target={TARGET} rynit.jobs=cores", image=options.image)
            inject = ('test "$(cat /sys/class/dmi/id/product_name)" = RynitLab && '
                      f"test \"$$\" = 1 && {prepare}")
            result = lab.supervise(args, log, options.timeout, inject=inject,
                                   success="RYNIT_SCHEDULE_TEST_COMPLETE",
                                   on_start=lambda child: place_vcpus(child, control, options.host_cpus))
        if (effective_limit(log) != expected or result.get("shutdown_forced") is not False
                or result.get("shutdown_root_read_only") is not True):
            raise RuntimeError(f"unexpected effective startup limit or shutdown in {name}. See {log}")
        result.update(effective_jobs=int(expected[0]), job_policy=expected[2])
        save(log.with_suffix(".json"), result)
        print(f"{name}: {expected[2]} selected {expected[0]} startup jobs", flush=True)


def summarize(pairs):
    complete = [row for row in pairs if all(not row[mode]["error"] for mode in MODES)]
    metrics = ("manager_init_ms", "target_ready_ms", "host_target_signal_ms")
    return {
        "attempted_pairs": len(pairs),
        "complete_pairs": len(complete),
        **{mode: {key: describe([pair[mode][key] for pair in complete]) for key in metrics} for mode in MODES},
        "cores_minus_logical": {
            key: describe_paired([pair["cores"][key] - pair["logical"][key] for pair in complete])
            for key in metrics
        },
    }


def checkpoint(path, value):
    staged = path.with_suffix(".next")
    save(staged, value)
    staged.replace(path)


def resume_pairs(directory, count):
    samples = directory / "samples.json"
    rows = json.loads(samples.read_text()) if samples.is_file() else []
    if len(rows) > count or any(
        row.get("pair") != number or not all(mode in row and "error" in row[mode] for mode in MODES)
        or row.get("order") != list(MODES if number % 2 else MODES[::-1])
        for number, row in enumerate(rows, start=1)
    ):
        raise ValueError(f"invalid saved pair sequence in {directory}")
    interrupted = [entry for entry in directory.iterdir()
                   if (match := re.fullmatch(r"(\d+)-(?:logical|cores)\.(?:json|serial)", entry.name))
                   and int(match[1]) > len(rows)]
    if interrupted:
        archive = directory / "interrupted" / str(time.time_ns())
        archive.mkdir(parents=True)
        for entry in interrupted:
            entry.rename(archive / entry.name)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--host-cpus", required=True, help="two SMT sibling pairs in guest CPU order")
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=25)
    parser.add_argument("--pressure", choices=PRESSURE, nargs="+", default=PRESSURE)
    command = parser.add_mutually_exclusive_group()
    command.add_argument("--verify", action="store_true", help="verify restricted affinity and missing topology in two guest boots")
    command.add_argument("--resume", type=Path, help="continue an interrupted run with matching inputs")
    options = parser.parse_args()
    if min(options.pairs, options.timeout) < 1 or options.memory < 1024 or len(set(options.pressure)) != len(options.pressure):
        parser.error("invalid VM limits, repetitions or pressure profiles")
    if os.geteuid() == 0:
        parser.error("run the benchmark as an unprivileged user")
    try:
        options.host_cpus = parse_host_cpus(options.host_cpus)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    options.image = options.image.resolve()
    if not options.image.is_file() or not lab.is_state_child(options.image):
        parser.error("use a prepared guest in vm/state")
    options.cpus = 4
    cpuinfo = Path("/proc/cpuinfo").read_text()
    options.amd = "AuthenticAMD" in cpuinfo
    runs = lab.ROOT / "benchmarks" / "runs"
    root = options.resume.resolve() if options.resume else runs / f"cpu-topology-{time.time_ns()}"
    kernel, initramfs = lab.ensure_boot_files(options.image)
    configuration = {
        "target": TARGET, "guest_vcpus": options.cpus, "guest_cores": 2, "guest_threads_per_core": 2,
        "guest_memory_mib": options.memory, "guest_cpu_model": "host,topoext=on" if options.amd else "host",
        "vcpu_to_host_cpu": dict(enumerate(options.host_cpus)),
        "pairs": 0 if options.verify else options.pairs, "pressure": [] if options.verify else list(options.pressure),
        "order": "alternate first variant",
        "host_cache": "uncontrolled", "host_kernel": platform.release(),
        "host_cpu": next((line.split(":", 1)[1].strip() for line in cpuinfo.splitlines() if line.startswith("model name")), None),
        "qemu": subprocess.check_output(["qemu-system-x86_64", "--version"], text=True, env=lab.env()).splitlines()[0],
        "kernel_sha256": sha256(kernel), "initramfs_sha256": sha256(initramfs),
        "disk_chain": disk_chain(options.image),
    }
    if options.resume:
        if root.parent != runs or not (root / "configuration.json").is_file():
            parser.error("use an existing topology study directory under benchmarks/runs")
        prior = json.loads((root / "configuration.json").read_text())
        if prior != json.loads(json.dumps(configuration)):
            parser.error("resume requires the same benchmark inputs and host configuration")
    else:
        root.mkdir(parents=True)
        checkpoint(root / "configuration.json", configuration)
    print(root, flush=True)
    if options.verify:
        verify(options, root)
        return 0
    summary = {}
    for pressure in options.pressure:
        directory = root / pressure
        directory.mkdir(exist_ok=bool(options.resume))
        pairs = resume_pairs(directory, options.pairs) if options.resume else []
        for number in range(len(pairs) + 1, options.pairs + 1):
            order = MODES if number % 2 else MODES[::-1]
            row = {"pair": number, "order": order}
            for mode in order:
                result = capture(options, pressure, mode, directory / f"{number:03d}-{mode}.serial")
                row[mode] = result
                print(f"{pressure} {number}/{options.pairs} {mode}: {result['error'] or result['target_ready_ms']}", flush=True)
            pairs.append(row)
            checkpoint(directory / "samples.json", pairs)
        summary[pressure] = summarize(pairs)
        checkpoint(root / "summary.json", summary)
    return int(any(data["attempted_pairs"] != data["complete_pairs"] for data in summary.values()))


if __name__ == "__main__":
    raise SystemExit(main())
