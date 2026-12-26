//! Service seccomp policies installed only in the child, just before exec.

use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    Hardened,
}

impl Profile {
    pub(crate) fn parse(value: &str) -> io::Result<Self> {
        match value {
            "hardened" => Ok(Self::Hardened),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SeccompProfile must be hardened",
            )),
        }
    }

    #[cfg(all(target_arch = "x86_64", target_pointer_width = "64"))]
    pub(crate) fn install(self) -> io::Result<()> {
        match self {
            Self::Hardened => x86_64::install(),
        }
    }

    #[cfg(not(all(target_arch = "x86_64", target_pointer_width = "64")))]
    pub(crate) fn install(self) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(libc::EOPNOTSUPP))
    }
}

#[cfg(all(target_arch = "x86_64", target_pointer_width = "64"))]
mod x86_64 {
    use super::io;
    use linux_raw_sys::general as nr;
    use linux_raw_sys::ptrace::*;
    use std::mem::offset_of;

    const DENY: &[u32] = &[
        nr::__NR_bpf,
        nr::__NR_ptrace,
        nr::__NR_process_vm_readv,
        nr::__NR_process_vm_writev,
        nr::__NR_pidfd_getfd,
        nr::__NR_init_module,
        nr::__NR_finit_module,
        nr::__NR_delete_module,
        nr::__NR_kexec_load,
        nr::__NR_kexec_file_load,
        nr::__NR_reboot,
        nr::__NR_mount,
        nr::__NR_umount2,
        nr::__NR_pivot_root,
        nr::__NR_open_tree,
        nr::__NR_open_tree_attr,
        nr::__NR_move_mount,
        nr::__NR_fsopen,
        nr::__NR_fsconfig,
        nr::__NR_fsmount,
        nr::__NR_fspick,
        nr::__NR_mount_setattr,
        nr::__NR_swapon,
        nr::__NR_swapoff,
        nr::__NR_io_uring_setup,
        nr::__NR_io_uring_enter,
        nr::__NR_io_uring_register,
    ];

    const fn statement(code: u32, k: u32) -> sock_filter {
        sock_filter {
            code: code as u16,
            jt: 0,
            jf: 0,
            k,
        }
    }

    const fn branch(condition: u32, value: u32, yes: u8, no: u8) -> sock_filter {
        sock_filter {
            code: (BPF_JMP | condition | BPF_K) as u16,
            jt: yes,
            jf: no,
            k: value,
        }
    }

    const fn load(field: usize) -> sock_filter {
        statement(BPF_LD | BPF_W | BPF_ABS, field as u32)
    }

    const fn ret(action: u32) -> sock_filter {
        statement(BPF_RET | BPF_K, action)
    }

    const PROLOGUE: [sock_filter; 9] = [
        load(offset_of!(seccomp_data, arch)),
        branch(BPF_JEQ, AUDIT_ARCH_X86_64, 1, 0),
        ret(SECCOMP_RET_KILL_PROCESS),
        load(offset_of!(seccomp_data, nr)),
        branch(BPF_JGE, nr::__X32_SYSCALL_BIT, 0, 1),
        ret(SECCOMP_RET_KILL_PROCESS),
        // The legacy x32 range is also reserved with the ABI bit clear.
        branch(BPF_JGE, 512, 0, 2),
        branch(BPF_JGT, 547, 1, 0),
        ret(SECCOMP_RET_KILL_PROCESS),
    ];

    const PROGRAM_LEN: usize = PROLOGUE.len() + 2 * DENY.len() + 1;
    static PROGRAM: [sock_filter; PROGRAM_LEN] = {
        let mut program = [ret(SECCOMP_RET_ALLOW); PROGRAM_LEN];
        let mut index = 0;
        while index < PROLOGUE.len() {
            program[index] = PROLOGUE[index];
            index += 1;
        }
        let mut syscall = 0;
        while syscall < DENY.len() {
            program[index] = branch(BPF_JEQ, DENY[syscall], 0, 1);
            program[index + 1] = ret(SECCOMP_RET_ERRNO | libc::EPERM as u32);
            index += 2;
            syscall += 1;
        }
        program
    };

    pub(super) fn install() -> io::Result<()> {
        const {
            assert!(PROGRAM_LEN <= 4096);
        }
        let program = sock_fprog {
            len: PROGRAM_LEN as u16,
            filter: PROGRAM.as_ptr().cast_mut(),
        };
        // SAFETY: the immutable instructions and descriptor are valid for
        // this synchronous kernel call. The kernel copies the instructions.
        // The caller is the newly forked child with no_new_privs already set.
        let result =
            unsafe { libc::syscall(libc::SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0u32, &program) };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::Unit;
    use std::path::PathBuf;

    #[test]
    fn validates_profile_before_launch_and_requires_no_new_privileges() {
        let parse = |config: &str| {
            Unit::parse(
                "filtered.service",
                &format!("[Service]\nExecStart=/bin/true\n{config}"),
                PathBuf::new(),
            )
        };
        assert!(
            parse("SeccompProfile=hardened")
                .unwrap()
                .seccomp_profile
                .is_some()
        );
        assert!(parse("SeccompProfile=unknown").is_err());
        assert!(parse("SeccompProfile=hardened\nNoNewPrivileges=no").is_err());
        assert!(parse("NoNewPrivileges=no").is_ok());
    }
}
