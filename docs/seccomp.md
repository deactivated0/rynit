# Service syscall filtering

Add the hardened seccomp profile to a system or user service on native
x86-64 Linux:

```ini
[Service]
ExecStart=/usr/bin/example-worker
SeccompProfile=hardened
```

`NoNewPrivileges=yes` is required and is the default. The manager installs the
filter in the service child just before exec, after setting credentials and
capabilities. The kernel applies it to the service and its descendants.
A kernel or architecture that cannot install the profile causes launch to
fail. Omitting `SeccompProfile` uses the ordinary launch path.
[Linux seccomp filter documentation](https://docs.kernel.org/userspace-api/seccomp_filter.html)

The hardened profile returns `EPERM` for these native system calls:

| Area | System calls |
| --- | --- |
| BPF | `bpf` |
| Cross-process access | `ptrace`, `process_vm_readv`, `process_vm_writev`, `pidfd_getfd` |
| Kernel modules and power | `init_module`, `finit_module`, `delete_module`, `kexec_load`, `kexec_file_load`, `reboot` |
| Mount and swap | `mount`, `umount2`, `pivot_root`, `open_tree`, `open_tree_attr`, `move_mount`, `fsopen`, `fsconfig`, `fsmount`, `fspick`, `mount_setattr`, `swapon`, `swapoff` |
| io_uring | `io_uring_setup`, `io_uring_enter`, `io_uring_register` |

The filter checks the system-call ABI before inspecting native syscall
numbers. Unsupported ABIs terminate the process with `SIGSYS`. Other native
syscalls remain available under the usual kernel permission checks.
[seccomp syscall reference](https://man7.org/linux/man-pages/man2/seccomp.2.html)

Use the profile for services that can operate with these calls denied.
Filesystem, network, and account isolation require separate controls.
Applications that require io_uring or the other listed calls need a
different service configuration. The profile is evaluated per syscall,
inside the kernel. PID 1 remains outside the service filter.

The Artix guest tests exercised successful and denied syscalls with matching
credentials and verified inheritance across exec in both manager modes.
[Guest results and reproduction](../benchmarks/results/seccomp-r23/README.md)
