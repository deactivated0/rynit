#![cfg(target_os = "linux")]

pub mod autofs;
mod calendar;
mod capabilities;
pub mod cgroup;
pub mod config;
pub mod crypttab;
pub mod device_mapper;
pub mod fstab;
pub mod ipc;
mod linux;
pub mod log_protocol;
pub mod log_store;
mod logs;
pub mod manager;
pub mod mount_config;
pub mod mount_identity;
mod mount_namespace;
pub mod notify;
pub mod reexec;
pub mod scheduler;
mod seccomp;
pub mod storage_identity;

#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub fn fuzz_log_ring(data: &[u8], rollover: bool) {
    let mut ring = logs::Logs::new();
    ring.push(0, 0, "info", data);
    if rollover {
        ring.cursor.seq = u64::MAX;
        ring.push(1, 0, "info", data);
    }
    let snapshot = ring.snapshot().expect("bounded log ring must snapshot");
    snapshot
        .validate(1)
        .expect("service output must preserve snapshot invariants");
    let restored =
        logs::Logs::from_snapshot(snapshot.clone(), 1).expect("validated log ring must restore");
    assert_eq!(
        restored
            .snapshot()
            .expect("restored log ring must snapshot"),
        snapshot
    );
}
