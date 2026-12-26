#!/usr/bin/env python3
"""Exercise exact inherited descriptor layouts without a running manager."""

import errno
import fcntl
import os
import select
import signal
import socket
import sys
from contextlib import ExitStack
from pathlib import Path


def consumer(expected_inodes):
    assert os.environ["LISTEN_PID"] == str(os.getpid())
    assert os.environ["LISTEN_FDS"] == "3"
    assert os.environ["LISTEN_FDNAMES"] == "second.socket:first.socket:third.socket"
    assert "LISTEN_PIDFDID" not in os.environ
    assert "RYNIT_LISTEN_FDS" not in os.environ
    for fd, inode in zip(range(3, 6), expected_inodes, strict=True):
        assert os.fstat(fd).st_ino == int(inode)
        assert fcntl.fcntl(fd, fcntl.F_GETFD) & fcntl.FD_CLOEXEC == 0
    try:
        os.fstat(60)
    except OSError as error:
        assert error.errno == errno.EBADF
    else:
        raise AssertionError("original high listener descriptor leaked through exec")
    notify = int(os.environ["RYNIT_NOTIFY_FD"])
    assert notify >= 6
    with socket.socket(fileno=notify) as notifier:
        notifier.send(b"READY=1")


def single_consumer(inode):
    assert os.environ["LISTEN_PID"] == str(os.getpid())
    assert os.environ["LISTEN_FDS"] == "1"
    assert os.environ["LISTEN_FDNAMES"] == "third.socket"
    assert "RYNIT_NOTIFY_FD" not in os.environ
    assert os.fstat(3).st_ino == int(inode)


def spawn(binary, mappings, manifest, *, args, notify=None):
    env = os.environ.copy()
    env.pop("RYNIT_NOTIFY_FD", None)
    env.update(RYNIT_LISTEN_FDS=manifest, LISTEN_PID="1", LISTEN_FDS="99",
               LISTEN_FDNAMES="stale", LISTEN_PIDFDID="999")
    if notify is not None:
        env["RYNIT_NOTIFY_FD"] = str(notify)
    actions = [(os.POSIX_SPAWN_DUP2, src, target) for src, target in mappings]
    pid = os.posix_spawn(binary, (binary, "--", *args), env, file_actions=actions)
    pidfd = os.pidfd_open(pid)
    try:
        if not select.select([pidfd], [], [], 5)[0]:
            signal.pidfd_send_signal(pidfd, signal.SIGKILL)
            os.waitpid(pid, 0)
            raise AssertionError("adapter or consumer hung")
        return os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])
    finally:
        os.close(pidfd)


def test(binary):
    with ExitStack() as stack:
        first = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_STREAM))
        first.bind(("127.0.0.1", 0))
        first.listen()
        second = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        second.bind(("127.0.0.1", 0))
        third = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_STREAM))
        third.bind(("127.0.0.1", 0))
        third.listen()
        rx, tx = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        stack.enter_context(rx)
        stack.enter_context(tx)
        rx.settimeout(2)

        def high(fd):
            copy = fcntl.fcntl(fd, fcntl.F_DUPFD_CLOEXEC, 80)
            stack.callback(os.close, copy)
            return copy

        first_fd, second_fd, third_fd, notify_fd = [high(s.fileno()) for s in (first, second, third, tx)]
        inodes = [str(os.fstat(fd).st_ino) for fd in (second_fd, first_fd, third_fd)]
        status = spawn(binary, [(first_fd, 3), (second_fd, 4), (notify_fd, 5), (third_fd, 60)],
                       "second.socket=4,first.socket=3,third.socket=60", notify=5,
                       args=(sys.executable, str(Path(__file__).resolve()), "--consumer", *inodes))
        assert status == 0, status
        assert rx.recv(128) == b"READY=1"
        print("Verified cyclic remap, notification relocation, descriptor identity and exec inheritance")

        inode = str(os.fstat(third_fd).st_ino)
        status = spawn(binary, [(third_fd, 3)], "third.socket=3",
                       args=(sys.executable, str(Path(__file__).resolve()), "--single-consumer", inode))
        assert status == 0, status
        print("Verified a prepositioned listener without a native notifier")

        unrelated = stack.enter_context(open(os.devnull, "rb"))
        occupied = spawn(binary, [(high(unrelated.fileno()), 3), (third_fd, 60)],
                         "third.socket=60", args=("/usr/bin/true",))
        assert occupied == 1, occupied
        stream = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_STREAM))
        invalid = spawn(binary, [(high(stream.fileno()), 3)], "unbound.socket=3", args=("/usr/bin/true",))
        assert invalid == 1, invalid
        alias = spawn(binary, [(second_fd, 3)], "second.socket=3", notify=3, args=("/usr/bin/true",))
        assert alias == 1, alias
        print("Verified rejection of unrelated occupied slots, non-listening streams and notifier aliases")


if __name__ == "__main__":
    if sys.argv[1] == "--consumer":
        consumer(sys.argv[2:])
    elif sys.argv[1] == "--single-consumer":
        single_consumer(sys.argv[2])
    else:
        test(str(Path(sys.argv[1]).resolve(strict=True)))
