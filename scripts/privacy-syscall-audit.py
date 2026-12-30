#!/usr/bin/env python3
"""Trace IPv4/IPv6 socket creation and connect calls in a child process tree."""

import argparse
import ctypes
import os
import platform
import signal
import sys

PTRACE_TRACEME = 0
PTRACE_PEEKDATA = 2
PTRACE_SYSCALL = 24
PTRACE_GETREGS = 12
PTRACE_SETOPTIONS = 0x4200
PTRACE_GETEVENTMSG = 0x4201
PTRACE_O_TRACESYSGOOD = 0x00000001
PTRACE_O_TRACEFORK = 0x00000002
PTRACE_O_TRACEVFORK = 0x00000004
PTRACE_O_TRACECLONE = 0x00000008
PTRACE_O_TRACEEXEC = 0x00000010
PTRACE_O_EXITKILL = 0x00100000
PTRACE_EVENT_FORK = 1
PTRACE_EVENT_VFORK = 2
PTRACE_EVENT_CLONE = 3
WAIT_WALL = 0x40000000
SYSCALL_STOP = signal.SIGTRAP | 0x80
AF_INET = 2
AF_INET6 = 10


class Registers(ctypes.Structure):
    _fields_ = [(name, ctypes.c_ulong) for name in (
        "r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi "
        "orig_rax rip cs eflags rsp ss fs_base gs_base ds es fs gs"
    ).split()]


libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.restype = ctypes.c_long


def ptrace(request, pid, address=0, data=0):
    ctypes.set_errno(0)
    result = libc.ptrace(
        ctypes.c_uint(request),
        ctypes.c_int(pid),
        ctypes.c_void_p(address),
        ctypes.c_void_p(data),
    )
    error = ctypes.get_errno()
    if result == -1 and error:
        raise OSError(error, os.strerror(error))
    return result


def sockaddr_family(pid, address):
    if not address:
        return None
    try:
        return int(ptrace(PTRACE_PEEKDATA, pid, address) & 0xFFFF)
    except OSError:
        return None


def trace(command):
    child = os.fork()
    if child == 0:
        ptrace(PTRACE_TRACEME, 0)
        os.execvpe(command[0], command, os.environ)

    _, status = os.waitpid(child, 0)
    if not os.WIFSTOPPED(status):
        raise RuntimeError("tracee did not enter the initial ptrace stop")
    options = (
        PTRACE_O_TRACESYSGOOD
        | PTRACE_O_TRACEFORK
        | PTRACE_O_TRACEVFORK
        | PTRACE_O_TRACECLONE
        | PTRACE_O_TRACEEXEC
        | PTRACE_O_EXITKILL
    )
    ptrace(PTRACE_SETOPTIONS, child, 0, options)
    pids = {child}
    entering = {child: True}
    exits = {}
    events = []
    ptrace(PTRACE_SYSCALL, child)

    while pids:
        try:
            pid, status = os.waitpid(-1, WAIT_WALL)
        except ChildProcessError:
            if pids:
                raise RuntimeError(f"lost ptrace wait state for process IDs {sorted(pids)}")
            break
        if os.WIFEXITED(status):
            exits[pid] = os.WEXITSTATUS(status)
            pids.discard(pid)
            entering.pop(pid, None)
            continue
        if os.WIFSIGNALED(status):
            exits[pid] = 128 + os.WTERMSIG(status)
            pids.discard(pid)
            entering.pop(pid, None)
            continue
        if not os.WIFSTOPPED(status):
            continue

        stop_signal = os.WSTOPSIG(status)
        event = status >> 16
        if event in (PTRACE_EVENT_FORK, PTRACE_EVENT_VFORK, PTRACE_EVENT_CLONE):
            new_pid = ctypes.c_ulong()
            ptrace(PTRACE_GETEVENTMSG, pid, 0, ctypes.addressof(new_pid))
            pids.add(int(new_pid.value))
            entering[int(new_pid.value)] = True
        elif stop_signal == SYSCALL_STOP:
            registers = Registers()
            ptrace(PTRACE_GETREGS, pid, 0, ctypes.addressof(registers))
            if entering.get(pid, True):
                number = int(registers.orig_rax)
                args = (int(registers.rdi), int(registers.rsi), int(registers.rdx))
                if number == 41 and args[0] in (AF_INET, AF_INET6):
                    events.append((pid, "socket", f"domain={args[0]} type={args[1]} protocol={args[2]}"))
                elif number == 42:
                    family = sockaddr_family(pid, args[1])
                    if family in (AF_INET, AF_INET6):
                        events.append((pid, "connect", f"domain={family} fd={args[0]}"))
            entering[pid] = not entering.get(pid, True)
            stop_signal = 0
        elif stop_signal in (signal.SIGTRAP, signal.SIGSTOP):
            stop_signal = 0

        ptrace(PTRACE_SYSCALL, pid, 0, stop_signal)

    return exits, events


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--expect-network",
        choices=("none", "present"),
        default="none",
        help="fail if IPv4/IPv6 socket/connect observations do not match",
    )
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("provide a command after --")
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        parser.error("this syscall-number tracer currently supports Linux x86_64 only")

    exits, events = trace(command)
    for pid, call, details in events:
        print(f"NETWORK_SYSCALL pid={pid} call={call} {details}")
    print(f"TRACE_SUMMARY processes={len(exits)} network_events={len(events)}")
    bad_exit = max(exits.values(), default=0)
    expected_events = args.expect_network == "present"
    mismatch = bool(events) != expected_events
    if mismatch:
        print(f"TRACE_EXPECTATION_FAILED expected_network={args.expect_network}", file=sys.stderr)
    return bad_exit or int(mismatch)


if __name__ == "__main__":
    raise SystemExit(main())
