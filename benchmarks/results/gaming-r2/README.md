# Per-game profiles and cgroup cleanup in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The optional `rynit-gaming` package (0.1.0-2) was built and installed in a
4-vCPU, 4 GiB Artix KVM guest with the stock guest kernel and VirtIO storage.
The package SHA-256 was
`a35a79c2e5221eaca8e7ea2da8a1860396cf0c58aa9be84c92c0b2d584e158ea`.
The setup and tests used a disposable overlay of that guest.

| Check | Evidence |
| --- | --- |
| Disabled launch | The command ran directly in the original session cgroup and created no launch cgroup. |
| Saved per-game profile | The named launch read CPU weight 600 and I/O weight 300 in its own cgroup. |
| Global fallback | Unlabeled launches and launches without a saved profile read CPU weight 300 and I/O weight 200. |
| Label validation | A label with a path segment was rejected. |
| Failed exec and game crash | The exec error propagated, a SIGKILL exit returned 137, and the launch cgroups were removed. |
| Detached descendant | The launcher kept the cgroup through the descendant's lifetime and then returned the leader's exit status of 42. |
| Cancellation | SIGTERM to the launcher ended the selected workload and removed its cgroup. A concurrent sibling remained running. |
| Shutdown and recovery | The gaming and smoke tests powered off cleanly. The preserved Dinit entry reached the recovery console. |

After each launch group was removed, the session's CPU weight matched its
initial value. The first fixture run stopped when a shell error trap treated the
expected detached-leader exit code as a failure marker. The initial trace is in
`initial/`. The fixture now checks expected nonzero statuses explicitly.
The passing run verified both enabled controllers. Passing serial trace

## Reproduce

Use the packaged r19 Artix guest as the backing image and choose a fresh output
path if the artifact already exists.

```sh
python3 vm/lab.py --timeout 100 deploy --base vm/state/artix.zram-r19.qcow2 \
    --output vm/state/artix.gaming-r2.qcow2 --linked --build-in-guest --with-extras gaming
python3 vm/lab.py test gaming --image vm/state/artix.gaming-r2.qcow2
python3 vm/lab.py test smoke --image vm/state/artix.gaming-r2.qcow2
python3 vm/lab.py test dinit --image vm/state/artix.gaming-r2.qcow2
```

These tests measured cgroup behavior using synthetic processes. Physical gaming
performance and input latency require native execution or suitable GPU
passthrough. Session-manager interoperability and cleanup after SIGKILL of the
launcher itself remain open.
