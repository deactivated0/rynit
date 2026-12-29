//! Runtime descriptor inventory and guarded manager handoff support.

use super::activation::Watch;
use super::automount::Automount;
use super::child::{LogLevel, MountJob, Process, ProcessTokens};
use super::{BootSamples, ChildRole, ExitClass, LogReader, Manager, MountTable, Phase, Source};
use crate::reexec::{
    AcceptedConnectionQueueRecord, AutomountSnapshot, BootSampleRecord, ControlClientRecord,
    DescriptorEntry, DescriptorManifest, DescriptorRole, FdInheritanceGuard, HandoffSnapshot,
    LifecycleSnapshot, LogReaderRecord, LogReaderSnapshot, LogRingSnapshot, LogWaiterRecord,
    MountRecord, MountWorkerRecord, PathWatchSnapshot, ProcessRole, RequestSnapshot,
    SchedulerDeadlineRecord, SchedulerQueueRecord, SchedulerSnapshot, SocketActivationSnapshot,
    StorageSnapshot, TimerActivationSnapshot, UnitLifecycleRecord,
};
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use rustix::io::{FdFlags, fcntl_getfd, fcntl_setfd};
#[cfg(feature = "vm-reexec-test")]
use rustix::process::{self, Signal, WaitId, WaitIdOptions as W};
use std::collections::{HashMap, HashSet};
use std::io;
use std::num::NonZeroU64;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

fn nonzero_source_token(source: u64) -> io::Result<NonZeroU64> {
    NonZeroU64::new(source).ok_or_else(|| io::Error::other("activation source token is zero"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Descriptor {
    pub role: &'static str,
    pub process: Option<&'static str>,
    pub unit: Option<usize>,
    pub source: Option<u64>,
    pub fd: RawFd,
}

pub(super) struct InheritedManagerDescriptors {
    pub epoll: OwnedFd,
    pub signal: OwnedFd,
    pub timer: OwnedFd,
    pub listener: OwnedFd,
    pub lock: std::fs::File,
    pub client: OwnedFd,
    pub runtime: Vec<(DescriptorEntry, OwnedFd)>,
}

pub(super) struct HandoffInput {
    pub snapshot: HandoffSnapshot,
    pub descriptors: InheritedManagerDescriptors,
}

impl HandoffInput {
    pub(super) fn load(handoff_fd: RawFd, client_fd: RawFd) -> io::Result<Self> {
        if handoff_fd < 3 || client_fd < 3 || handoff_fd == client_fd {
            return Err(io::Error::other("invalid inherited handoff descriptors"));
        }
        set_raw_cloexec(handoff_fd)?;
        set_raw_cloexec(client_fd)?;
        // SAFETY: set_raw_cloexec verified that the descriptor is open. The
        // borrowed handle cannot outlive this call or close the descriptor.
        let handoff_borrowed = unsafe { BorrowedFd::borrow_raw(handoff_fd) };
        let snapshot = HandoffSnapshot::from_sealed_memfd(handoff_borrowed)?;
        snapshot.validate_supported_reexec(
            u32::try_from(client_fd)
                .map_err(|_| io::Error::other("re-exec client descriptor is invalid"))?,
        )?;
        // SAFETY: the client descriptor was verified open above and remains
        // inherited from the manager until its ownership is transferred.
        let client_borrowed = unsafe { BorrowedFd::borrow_raw(client_fd) };
        let peer =
            rustix::net::sockopt::socket_peercred(client_borrowed).map_err(io::Error::from)?;
        if peer.uid.as_raw() != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "re-exec client is not connected to a privileged peer",
            ));
        }

        let mut entries = super::try_vec_with_capacity(snapshot.manifest.entries.len())?;
        for entry in &snapshot.manifest.entries {
            let raw = i32::try_from(entry.fd)
                .map_err(|_| io::Error::other("handoff descriptor number is invalid"))?;
            if raw < 3 || raw == handoff_fd {
                return Err(io::Error::other(
                    "handoff manifest aliases a reserved descriptor",
                ));
            }
            set_raw_cloexec(raw)?;
            // SAFETY: set_raw_cloexec verified the inherited descriptor is
            // open. The sealed manifest was validated before this loop and
            // rejects duplicate descriptor numbers, so ownership transfers
            // exactly once to this OwnedFd.
            let owned = unsafe { OwnedFd::from_raw_fd(raw) };
            entries.push((*entry, owned));
        }

        // SAFETY: the sealed snapshot was successfully decoded and validated,
        // so this is the inherited memfd whose ownership transfers here.
        drop(unsafe { OwnedFd::from_raw_fd(handoff_fd) });

        let (epoll, signal, timer, listener, lock, client) = {
            let mut take = |role: DescriptorRole| -> io::Result<OwnedFd> {
                let index = entries
                    .iter()
                    .position(|(candidate, _)| candidate.role == role)
                    .ok_or_else(|| io::Error::other("required inherited descriptor is missing"))?;
                Ok(entries.swap_remove(index).1)
            };
            (
                take(DescriptorRole::Epoll)?,
                take(DescriptorRole::Signal)?,
                take(DescriptorRole::ManagerTimer)?,
                take(DescriptorRole::ControlListener)?,
                take(DescriptorRole::ControlLock)?.into(),
                take(DescriptorRole::ControlClient)?,
            )
        };
        let descriptors = InheritedManagerDescriptors {
            epoll,
            signal,
            timer,
            listener,
            lock,
            client,
            runtime: entries,
        };
        Ok(Self {
            snapshot,
            descriptors,
        })
    }
}

fn set_raw_cloexec(fd: RawFd) -> io::Result<()> {
    // SAFETY: F_GETFD only inspects the descriptor flags. The result is used
    // to create a BorrowedFd only after the kernel confirms it is open.
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just verified open and remains owned by the
    // inherited process during this single-threaded startup sequence.
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    let flags = fcntl_getfd(borrowed).map_err(io::Error::from)?;
    fcntl_setfd(borrowed, flags | FdFlags::CLOEXEC).map_err(io::Error::from)
}

fn take_runtime_descriptor(
    runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    role: DescriptorRole,
    process: ProcessRole,
    unit: Option<u32>,
    source: Option<u64>,
) -> io::Result<OwnedFd> {
    take_optional_runtime_descriptor(runtime, role, process, unit, source)?
        .ok_or_else(|| io::Error::other("required runtime descriptor is missing"))
}

fn take_optional_runtime_descriptor(
    runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    role: DescriptorRole,
    process: ProcessRole,
    unit: Option<u32>,
    source: Option<u64>,
) -> io::Result<Option<OwnedFd>> {
    let mut matching = runtime.iter().enumerate().filter(|(_, (entry, _))| {
        entry.role == role
            && entry.process == process
            && entry.unit == unit
            && entry.source == source
    });
    let Some((index, _)) = matching.next() else {
        return Ok(None);
    };
    if matching.next().is_some() {
        return Err(io::Error::other("duplicate runtime descriptor owner"));
    }
    Ok(Some(runtime.swap_remove(index).1))
}

fn take_runtime_descriptor_by_number(
    runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    fd: u32,
    role: DescriptorRole,
    unit: u32,
    source: Option<u64>,
) -> io::Result<OwnedFd> {
    let mut matching = runtime.iter().enumerate().filter(|(_, (entry, _))| {
        entry.fd == fd
            && entry.role == role
            && entry.process == ProcessRole::None
            && entry.unit == Some(unit)
            && entry.source == source
    });
    let Some((index, _)) = matching.next() else {
        return Err(io::Error::other(
            "descriptor number does not match its handoff owner",
        ));
    };
    if matching.next().is_some() {
        return Err(io::Error::other(
            "descriptor number has duplicate handoff owners",
        ));
    }
    Ok(runtime.swap_remove(index).1)
}

fn validate_pidfd_identity(pidfd: &OwnedFd, expected_pid: i32) -> io::Result<()> {
    let fdinfo = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", pidfd.as_raw_fd()))?;
    let actual = fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("Pid:")?.trim().parse::<i32>().ok())
        .ok_or_else(|| io::Error::other("inherited pidfd has no kernel PID identity"))?;
    if actual != expected_pid {
        return Err(io::Error::other(
            "inherited pidfd does not match the snapshot process PID",
        ));
    }
    Ok(())
}

fn pidfd_target_exited(pidfd: &OwnedFd) -> io::Result<bool> {
    match rustix::process::waitid(
        rustix::process::WaitId::PidFd(pidfd.as_fd()),
        rustix::process::WaitIdOptions::EXITED
            | rustix::process::WaitIdOptions::NOHANG
            | rustix::process::WaitIdOptions::NOWAIT,
    ) {
        Ok(None) => Ok(false),
        Ok(Some(_)) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

fn validate_pidfd_target(pidfd: &OwnedFd, expected_pid: i32) -> io::Result<()> {
    validate_pidfd_identity(pidfd, expected_pid)?;
    if pidfd_target_exited(pidfd)? {
        return Err(io::Error::other(
            "inherited pidfd refers to an exited process",
        ));
    }
    Ok(())
}

fn validate_cgroup_event_fd(events: BorrowedFd<'_>, path: &std::path::Path) -> io::Result<()> {
    let expected = std::fs::File::open(path.join("cgroup.events"))?;
    // SAFETY: `stat` is a plain C output structure; zero is a valid initial
    // value and `fstat` initializes it on success.
    let mut actual_metadata: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `events` is a live borrowed descriptor and the metadata pointer
    // is writable for one complete `libc::stat` value.
    if unsafe { libc::fstat(events.as_raw_fd(), &mut actual_metadata) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let expected_metadata = expected.metadata()?;
    if actual_metadata.st_dev as u64 != expected_metadata.dev()
        || actual_metadata.st_ino as u64 != expected_metadata.ino()
    {
        return Err(io::Error::other(
            "inherited cgroup descriptor does not match the service cgroup",
        ));
    }
    Ok(())
}

fn push(
    descriptors: &mut Vec<Descriptor>,
    role: &'static str,
    process: Option<&'static str>,
    unit: Option<usize>,
    source: Option<u64>,
    fd: RawFd,
) -> io::Result<()> {
    if descriptors.len() == descriptors.capacity() {
        descriptors.try_reserve(1).map_err(io::Error::other)?;
    }
    descriptors.push(Descriptor {
        role,
        process,
        unit,
        source,
        fd,
    });
    Ok(())
}

fn try_clone_vec<T: Copy>(values: &[T]) -> io::Result<Vec<T>> {
    let mut clone = super::try_vec_with_capacity(values.len())?;
    clone.extend_from_slice(values);
    Ok(clone)
}

fn try_clone_string(value: &str) -> io::Result<String> {
    let mut clone = String::new();
    clone
        .try_reserve_exact(value.len())
        .map_err(io::Error::other)?;
    clone.push_str(value);
    Ok(clone)
}

fn try_clone_logs_snapshot(
    snapshot: &crate::logs::LogsSnapshot,
) -> io::Result<crate::logs::LogsSnapshot> {
    let mut records = super::try_vec_with_capacity(snapshot.records.len())?;
    for record in &snapshot.records {
        let unit = match &record.unit {
            crate::logs::SnapshotUnit::Live(unit) => crate::logs::SnapshotUnit::Live(*unit),
            crate::logs::SnapshotUnit::Removed(name) => {
                crate::logs::SnapshotUnit::Removed(try_clone_string(name)?)
            }
        };
        records.push(crate::logs::SnapshotRecord {
            at_ms: record.at_ms,
            wall_ms: record.wall_ms,
            seq: record.seq,
            unit,
            level: record.level,
            text: try_clone_string(&record.text)?,
        });
    }
    Ok(crate::logs::LogsSnapshot {
        cursor: snapshot.cursor,
        records,
    })
}

impl Manager {
    /// Capture and round-trip every currently represented manager section.
    /// The returned projection is used for debug audits and the supported
    /// stable-state/foreground-simple exec path; it cannot restore every live
    /// state.
    pub(super) fn capture_handoff(&self) -> io::Result<HandoffSnapshot> {
        let inventory = self.descriptor_inventory()?;
        let mut entries = super::try_vec_with_capacity(inventory.len())?;
        for descriptor in inventory {
            entries.push(DescriptorEntry {
                fd: u32::try_from(descriptor.fd)
                    .map_err(|_| io::Error::other("invalid manager descriptor number"))?,
                role: DescriptorRole::from_name(descriptor.role)?,
                process: ProcessRole::from_name(descriptor.process)?,
                unit: descriptor
                    .unit
                    .map(u32::try_from)
                    .transpose()
                    .map_err(|_| io::Error::other("manager unit index exceeds manifest range"))?,
                source: descriptor.source,
            });
        }
        let manifest = DescriptorManifest {
            graph_digest: crate::config::cache::fingerprint(&self.graph)?,
            target: u32::try_from(self.target)
                .map_err(|_| io::Error::other("manager target index exceeds manifest range"))?,
            unit_count: u32::try_from(self.graph.units.len())
                .map_err(|_| io::Error::other("manager graph exceeds manifest range"))?,
            entries,
        };
        let encoded = manifest.encode()?;
        let decoded = DescriptorManifest::decode(&encoded)?;
        if decoded != manifest {
            return Err(io::Error::other(
                "descriptor manifest round-trip changed state",
            ));
        }
        let lifecycle = self.lifecycle_snapshot()?;
        let encoded = lifecycle.encode()?;
        let decoded = LifecycleSnapshot::decode(&encoded)?;
        if decoded != lifecycle {
            return Err(io::Error::other(
                "unit lifecycle snapshot round-trip changed state",
            ));
        }
        decoded.validate_manifest(&manifest)?;
        let scheduler = self.scheduler_snapshot()?;
        let encoded = scheduler.encode()?;
        let decoded = SchedulerSnapshot::decode(&encoded)?;
        if decoded != scheduler {
            return Err(io::Error::other(
                "scheduler snapshot round-trip changed state",
            ));
        }
        decoded.validate_lifecycle(&lifecycle)?;
        decoded.validate_manifest(&manifest)?;
        let requests = self.request_snapshot()?;
        let log_readers = self.log_reader_snapshot()?;
        let log_ring = LogRingSnapshot {
            graph_digest: manifest.graph_digest,
            target: manifest.target,
            unit_count: manifest.unit_count,
            ring: self.logs.snapshot()?,
        };
        let restored_logs = crate::logs::Logs::from_snapshot(
            try_clone_logs_snapshot(&log_ring.ring)?,
            log_ring.unit_count as usize,
        )?;
        if restored_logs.snapshot()? != log_ring.ring {
            return Err(io::Error::other(
                "log ring reconstruction changed the bounded manager snapshot",
            ));
        }
        let path_watches = self.path_watch_snapshot(
            manifest.graph_digest,
            manifest.target,
            manifest.unit_count,
            monotonic_ns(),
        )?;
        let socket_activations = self.socket_activation_snapshot(
            manifest.graph_digest,
            manifest.target,
            manifest.unit_count,
        )?;
        let automounts =
            self.automount_snapshot(manifest.graph_digest, manifest.target, manifest.unit_count)?;
        let timers = self.timer_activation_snapshot(
            manifest.graph_digest,
            manifest.target,
            manifest.unit_count,
        )?;
        let storage =
            self.storage_snapshot(manifest.graph_digest, manifest.target, manifest.unit_count)?;
        let handoff = HandoffSnapshot {
            manifest,
            lifecycle,
            scheduler: decoded,
            requests,
            log_readers,
            log_ring,
            path_watches,
            socket_activations,
            automounts,
            timers,
            storage,
        };
        let encoded = handoff.encode()?;
        if HandoffSnapshot::decode(&encoded)? != handoff {
            return Err(io::Error::other(
                "complete manager handoff round-trip changed state",
            ));
        }
        Ok(handoff)
    }

    #[cfg(debug_assertions)]
    pub(super) fn audit_descriptor_manifest(&self) -> io::Result<()> {
        self.capture_handoff().map(|_| ())
    }

    pub(super) fn ensure_reexec_supported(
        &self,
        token: u64,
        client_fd: RawFd,
    ) -> io::Result<HandoffSnapshot> {
        let mut activation_counts = [0usize; 4];
        let mut log_count = 0;
        let mut notification_count = 0;
        for source in self.sources.values() {
            match source {
                Source::Log(_) => log_count += 1,
                Source::Notify(..) => notification_count += 1,
                Source::Activation(watch, _) => {
                    activation_counts[match watch.as_ref() {
                        Watch::Timer(_) => 0,
                        Watch::Path(_) => 1,
                        Watch::Socket(_) => 2,
                        Watch::Automount(_) => 3,
                    }] += 1;
                }
                _ => {}
            }
        }
        let mut expected_pids = HashMap::new();
        expected_pids
            .try_reserve(self.pids.len())
            .map_err(io::Error::other)?;
        let mut expected_logs = HashSet::new();
        expected_logs
            .try_reserve(log_count)
            .map_err(io::Error::other)?;
        let mut expected_notifications = HashSet::new();
        expected_notifications
            .try_reserve(notification_count)
            .map_err(io::Error::other)?;
        let mut expected_timers = HashSet::new();
        expected_timers
            .try_reserve(activation_counts[0])
            .map_err(io::Error::other)?;
        let mut expected_paths = HashSet::new();
        expected_paths
            .try_reserve(activation_counts[1])
            .map_err(io::Error::other)?;
        let mut expected_sockets = HashSet::new();
        expected_sockets
            .try_reserve(activation_counts[2])
            .map_err(io::Error::other)?;
        let mut expected_automounts = HashSet::new();
        expected_automounts
            .try_reserve(activation_counts[3])
            .map_err(io::Error::other)?;
        for (&source, runtime) in &self.sources {
            let Source::Activation(watch, id) = runtime else {
                continue;
            };
            let state_is_stable = self.states.get(*id).is_some_and(|state| {
                state.watch.is_some_and(|watch| watch.get() == source)
                    && state.phase == Phase::Active
                    && state.flag(super::SERVICE_DESIRED)
                    && state.process.is_none()
            });
            let unit = u32::try_from(*id)
                .map_err(|_| io::Error::other("activation unit index exceeds snapshot range"))?;
            let graph_unit = self
                .graph
                .units
                .get(*id)
                .ok_or_else(|| io::Error::other("activation unit is outside the graph"))?;
            match watch.as_ref() {
                Watch::Timer(_) => {
                    if !state_is_stable
                        || self.states[*id].deadline_timestamp().is_some()
                        || graph_unit.kind != crate::config::Kind::Timer
                        || !matches!(
                            graph_unit
                                .activation
                                .as_ref()
                                .map(|activation| &activation.trigger),
                            Some(crate::config::Trigger::Timer(_))
                        )
                        || watch.timer_watch_snapshot(source, unit)?.is_none()
                        || !expected_timers.insert(source)
                    {
                        return Err(io::Error::other(
                            "timer activation watch is not in a stable re-executable state",
                        ));
                    }
                }
                Watch::Path(_) => {
                    if !state_is_stable
                        || graph_unit.kind != crate::config::Kind::Path
                        || !matches!(
                            graph_unit
                                .activation
                                .as_ref()
                                .map(|activation| &activation.trigger),
                            Some(crate::config::Trigger::Path(_))
                        )
                        || watch
                            .path_watch_snapshot(source, unit, monotonic_ns())?
                            .is_none()
                        || !expected_paths.insert(source)
                    {
                        return Err(io::Error::other(
                            "path activation watch is not in a stable re-executable state",
                        ));
                    }
                }
                Watch::Socket(_) => {
                    let target = self.graph.trigger_target(*id).ok_or_else(|| {
                        io::Error::other("socket activation target is unavailable")
                    })?;
                    let target = u32::try_from(target).map_err(|_| {
                        io::Error::other("socket target index exceeds snapshot range")
                    })?;
                    if !state_is_stable
                        || graph_unit.kind != crate::config::Kind::Socket
                        || !matches!(
                            graph_unit
                                .activation
                                .as_ref()
                                .map(|activation| &activation.trigger),
                            Some(crate::config::Trigger::Socket(_))
                        )
                        || watch.socket_watch_snapshot(source, unit, target).is_none()
                        || !expected_sockets.insert(source)
                    {
                        return Err(io::Error::other(
                            "socket activation watch is not in a stable re-executable state",
                        ));
                    }
                }
                Watch::Automount(automount) => {
                    let snapshot = watch
                        .automount_watch_snapshot(source, unit, monotonic_ns())
                        .ok_or_else(|| io::Error::other("automount watch snapshot is missing"))?;
                    let backing_active = self.stable_automount_backing(*id);
                    let mount_id = self.mounts.get(id).copied().ok_or_else(|| {
                        io::Error::other("active automount has no recorded mount identity")
                    })?;
                    if !state_is_stable
                        || graph_unit.kind != crate::config::Kind::Automount
                        || !matches!(
                            graph_unit
                                .activation
                                .as_ref()
                                .map(|activation| &activation.trigger),
                            Some(crate::config::Trigger::Automount(_))
                        )
                        || !backing_active.is_some_and(|active| {
                            self.automount_deadline_is_consistent(*id, active)
                        })
                        || snapshot.request_kind != 0
                        || snapshot.request_token != 0
                        || crate::autofs::control_mount_id(&automount.control)?
                            != u64::try_from(mount_id).map_err(|_| {
                                io::Error::other("automount mount identity exceeds u64")
                            })?
                        || !expected_automounts.insert(source)
                    {
                        return Err(io::Error::other(
                            "automount activation watch is not idle and stable for re-exec",
                        ));
                    }
                }
            }
        }
        self.validate_mount_records(
            self.mounts
                .iter()
                .map(|(unit, identity)| (*unit, *identity)),
            &expected_automounts,
        )?;
        for (id, state) in self.states.iter().enumerate() {
            let Some(process) = &state.process else {
                continue;
            };
            let unit = &self.graph.units[id];
            let expected_log_count = unit.output.log_streams(self.accept_service(id));
            let expected_process_tokens =
                expected_log_count + usize::from(unit.kind == crate::config::Kind::Notify);
            if state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.start_timestamp().is_none()
                || !matches!(
                    unit.kind,
                    crate::config::Kind::Simple
                        | crate::config::Kind::Exec
                        | crate::config::Kind::Notify
                        | crate::config::Kind::Forking
                )
                || unit.activation.is_some()
                || unit.mount.is_some()
                || unit.crypt.is_some()
                || unit.swap.is_some()
                || ((unit.kind == crate::config::Kind::Forking) != unit.pid_file.is_some())
                || (unit.watchdog_ms.is_some()
                    && (unit.kind != crate::config::Kind::Notify
                        || state.deadline_timestamp().is_none()))
                || (unit.watchdog_ms.is_none() && state.deadline_timestamp().is_some())
                || usize::from(state.start_pre_index) != unit.start_pre.len()
                || usize::from(state.start_post_index) != unit.start_post.len()
                || state.flag(super::SERVICE_START_POST_MAIN_READY) != !unit.start_post.is_empty()
                || state.flag(super::SERVICE_START_POST_DONE) != !unit.start_post.is_empty()
                || state.flag(super::SERVICE_START_POST_MAIN_EXITED)
                || state.start_post_main_result.is_some()
                || process.pid.as_raw_pid() <= 1
                || process.pidfd.is_none()
                || process.mount_job.is_some()
                || process.handoff.is_some()
                || process.exec_status.is_some()
                || process.tokens.len() != expected_process_tokens
                || process
                    .pidfd
                    .as_ref()
                    .is_none_or(|fd| validate_pidfd_target(fd, process.pid.as_raw_pid()).is_err())
            {
                return Err(io::Error::other(format!(
                    "active unit {} is outside the supported running-service re-exec subset (kind={:?}, phase={:?}, desired={}, console={}, activated={}, storage={}, pid_file={}, watchdog={}, start_pre={}/{}, start_post={}/{}, pid={}, pidfd={}, mount_job={}, fork_handoff={}, exec_status={}, process_tokens={}, pidfd_matches={})",
                    unit.name,
                    unit.kind,
                    state.phase,
                    state.flag(super::SERVICE_DESIRED),
                    unit.output == crate::config::ServiceOutput::Console,
                    unit.activation.is_some(),
                    unit.mount.is_some() || unit.crypt.is_some() || unit.swap.is_some(),
                    unit.pid_file.is_some(),
                    unit.watchdog_ms.is_some(),
                    state.start_pre_index,
                    unit.start_pre.len(),
                    state.start_post_index,
                    unit.start_post.len(),
                    process.pid.as_raw_pid(),
                    process.pidfd.is_some(),
                    process.mount_job.is_some(),
                    process.handoff.is_some(),
                    process.exec_status.is_some(),
                    process.tokens.len(),
                    process.pidfd.as_ref().is_some_and(|fd| {
                        validate_pidfd_target(fd, process.pid.as_raw_pid()).is_ok()
                    }),
                )));
            }
            if let Some(root) = &self.cgroup_root {
                let group = process.group.as_ref().ok_or_else(|| {
                    io::Error::other("active service is missing its cgroup handle")
                })?;
                let expected_path = root.join(&unit.name);
                if group.path != expected_path {
                    return Err(io::Error::other(
                        "active service cgroup path changed since launch",
                    ));
                }
                validate_cgroup_event_fd(group.events.as_fd(), &expected_path)?;
            } else if process.group.is_some() {
                return Err(io::Error::other(
                    "active service cgroup exists without a manager cgroup root",
                ));
            }
            let mut log_count = 0;
            let mut notify_count = 0;
            if process
                .tokens
                .iter()
                .any(|token| match self.sources.get(token) {
                    Some(Source::Log(reader)) if reader.unit == id => {
                        log_count += 1;
                        !expected_logs.insert(*token)
                    }
                    Some(Source::Notify(_, notify_unit))
                        if unit.kind == crate::config::Kind::Notify && *notify_unit == id =>
                    {
                        notify_count += 1;
                        !expected_notifications.insert(*token)
                    }
                    _ => true,
                })
                || log_count != expected_log_count
                || notify_count != usize::from(unit.kind == crate::config::Kind::Notify)
            {
                return Err(io::Error::other(
                    "active service log or notification sources do not match its source tokens",
                ));
            }
            expected_pids.insert(process.pid, (id, ChildRole::Main));
        }

        if !self.system
            || self.shutdown.is_some()
            || self.shutdown_dirty
            || self.isolation.is_some()
            || ((self.concurrency == crate::scheduler::Concurrency::Adaptive)
                != self.pressure.is_some())
            || self.starting != 0
            || self.starting_storage != 0
            || self.pids != expected_pids
            || !self.pending_unmounts.is_empty()
            || self.unmounts_running != 0
            || self.automount_expirations != 0
            || self.states.iter().enumerate().any(|(id, state)| {
                let unit = &self.graph.units[id];
                let active = state.phase == Phase::Active;
                let start_pre_stable = if active {
                    usize::from(state.start_pre_index) == unit.start_pre.len()
                } else {
                    state.start_pre_index == 0
                };
                let start_post_stable = if active {
                    usize::from(state.start_post_index) == unit.start_post.len()
                        && state.flag(super::SERVICE_START_POST_MAIN_READY)
                            == !unit.start_post.is_empty()
                        && state.flag(super::SERVICE_START_POST_DONE) == !unit.start_post.is_empty()
                        && !state.flag(super::SERVICE_START_POST_MAIN_EXITED)
                        && state.start_post_main_result.is_none()
                } else {
                    state.start_post_index == 0
                        && !state.flag(super::SERVICE_START_POST_MAIN_READY)
                        && !state.flag(super::SERVICE_START_POST_DONE)
                        && !state.flag(super::SERVICE_START_POST_MAIN_EXITED)
                        && state.start_post_main_result.is_none()
                };
                !matches!(state.phase, Phase::Inactive | Phase::Active | Phase::Failed)
                    || state.hook_process.is_some()
                    || state.start_pre_group.is_some()
                    || state.start_pre_cleanup.is_some()
                    || !start_pre_stable
                    || state.start_post_process.is_some()
                    || !start_post_stable
                    || !state.stop_state.is_idle()
                    || state.stop_exec_cleanup.is_some()
                    || state.stop_post_index != 0
                    || state.flag(super::SERVICE_STOP_POST_DONE)
                    || state.flag(super::SERVICE_STOP_POST_TIMED_OUT)
                    || state.reload_process.is_some()
                    || state.reload_result.is_some()
                    || state.reload_deadline_timestamp().is_some()
                    || state.watch.is_some_and(|source| {
                        !expected_timers.contains(&source.get())
                            && !expected_paths.contains(&source.get())
                            && !expected_sockets.contains(&source.get())
                            && !expected_automounts.contains(&source.get())
                    })
                    || (unit.kind == crate::config::Kind::Timer
                        && state.phase == Phase::Active
                        && state.watch.is_none())
                    || (unit.kind == crate::config::Kind::Path
                        && state.phase == Phase::Active
                        && state.watch.is_none())
                    || (unit.kind == crate::config::Kind::Socket
                        && state.phase == Phase::Active
                        && state.watch.is_none())
                    || (unit.kind == crate::config::Kind::Automount
                        && state.phase == Phase::Active
                        && state.watch.is_none())
                    || (state.watch.is_some()
                        && (!matches!(
                            unit.kind,
                            crate::config::Kind::Timer
                                | crate::config::Kind::Path
                                | crate::config::Kind::Socket
                                | crate::config::Kind::Automount
                        ) || state.phase != Phase::Active
                            || !state.flag(super::SERVICE_DESIRED)
                            || state.process.is_some()))
                    || state.flag(super::SERVICE_ACTIVATION_PENDING)
                    || state.cleanup.is_some()
                    || (state.deadline_timestamp().is_some()
                        && !((unit.kind == crate::config::Kind::Notify
                            && unit.watchdog_ms.is_some()
                            && state.phase == Phase::Active
                            && state.process.is_some())
                            || (unit.kind == crate::config::Kind::Path
                                && state.phase == Phase::Active
                                && state.flag(super::SERVICE_DESIRED)
                                && state.watch.is_some()
                                && state.process.is_none())
                            || (unit.kind == crate::config::Kind::Automount
                                && state.phase == Phase::Active
                                && state.flag(super::SERVICE_DESIRED)
                                && state.watch.is_some_and(|source| {
                                    expected_automounts.contains(&source.get())
                                })
                                && self.stable_automount_backing(id) == Some(true)
                                && self.automount_deadline_is_consistent(id, true))))
                    || state.flag(super::SERVICE_QUEUED)
                    || state.flag(super::SERVICE_RESTART_AFTER_STOP)
            })
            || self.clients.len() != 1
            || !self.log_waiters.is_empty()
            || !matches!(self.sources.get(&token), Some(Source::Client(client)) if client.fd.as_raw_fd() == client_fd && client.goal.is_none())
            || self.sources.len()
                != expected_logs.len()
                    + expected_notifications.len()
                    + expected_timers.len()
                    + expected_paths.len()
                    + expected_sockets.len()
                    + expected_automounts.len()
                    + 1
            || self.sources.iter().any(|(&source, state)| match state {
                Source::Client(client) => source != token || client.goal.is_some(),
                Source::Log(reader) => {
                    !expected_logs.contains(&source) || reader.unit >= self.states.len()
                }
                Source::Notify(_, unit) => {
                    !expected_notifications.contains(&source)
                        || *unit >= self.states.len()
                        || self.graph.units[*unit].kind != crate::config::Kind::Notify
                }
                Source::Activation(watch, unit) => {
                    let state_is_stable = self.states.get(*unit).is_some_and(|state| {
                        state.watch.is_some_and(|watch| watch.get() == source)
                            && state.phase == Phase::Active
                            && state.flag(super::SERVICE_DESIRED)
                    });
                    self.graph.units.get(*unit).is_none_or(|graph_unit| {
                        let timer = expected_timers.contains(&source)
                            && graph_unit.kind == crate::config::Kind::Timer
                            && matches!(
                                graph_unit
                                    .activation
                                    .as_ref()
                                    .map(|activation| &activation.trigger),
                                Some(crate::config::Trigger::Timer(_))
                            )
                            && matches!(watch.as_ref(), Watch::Timer(_));
                        let path = expected_paths.contains(&source)
                            && graph_unit.kind == crate::config::Kind::Path
                            && matches!(
                                graph_unit
                                    .activation
                                    .as_ref()
                                    .map(|activation| &activation.trigger),
                                Some(crate::config::Trigger::Path(_))
                            )
                            && matches!(watch.as_ref(), Watch::Path(_));
                        let socket = expected_sockets.contains(&source)
                            && graph_unit.kind == crate::config::Kind::Socket
                            && matches!(
                                graph_unit
                                    .activation
                                    .as_ref()
                                    .map(|activation| &activation.trigger),
                                Some(crate::config::Trigger::Socket(_))
                            )
                            && matches!(watch.as_ref(), Watch::Socket(_));
                        let automount = expected_automounts.contains(&source)
                            && graph_unit.kind == crate::config::Kind::Automount
                            && matches!(
                                graph_unit
                                    .activation
                                    .as_ref()
                                    .map(|activation| &activation.trigger),
                                Some(crate::config::Trigger::Automount(_))
                            )
                            && matches!(watch.as_ref(), Watch::Automount(_));
                        !(state_is_stable && (timer || path || socket || automount))
                    })
                }
                _ => true,
            })
        {
            return Err(io::Error::other(
                "manager has runtime state outside the supported PID 1 re-exec subset",
            ));
        }

        if self.boot_wants_from_config {
            let configured = super::boot_config::BootConfig::load(true, self.uid)?;
            if configured.enabled.iter().ne(self.boot_wants.iter()) {
                return Err(io::Error::other(
                    "enabled-unit state changed since this manager built its graph",
                ));
            }
        }

        // The next image rebuilds its graph from disk. Refuse when the files
        // visible now no longer describe the graph this manager is running.
        let configured = super::load_graph(
            &self.config_dirs,
            self.uid,
            self.native_fstab,
            self.native_crypttab,
            self.compiled_graph,
        )?;
        let configured =
            configured.with_enabled_units(&self.graph.units[self.target].name, &self.boot_wants)?;
        if crate::config::cache::fingerprint(&configured)?
            != crate::config::cache::fingerprint(&self.graph)?
        {
            return Err(io::Error::other(
                "service configuration changed since this manager loaded it",
            ));
        }

        let snapshot = self.capture_handoff()?;
        self.validate_accepted_connection_queues(&snapshot)?;
        self.validate_live_accepted_connection_queues(&snapshot)?;
        let token_from_snapshot =
            snapshot.validate_supported_reexec(u32::try_from(client_fd).map_err(|_| {
                io::Error::other("re-exec client descriptor is outside snapshot range")
            })?)?;
        if token_from_snapshot != token {
            return Err(io::Error::other(
                "re-exec client token changed during snapshot capture",
            ));
        }
        Ok(snapshot)
    }

    pub(super) fn perform_reexec(&mut self, token: u64, client_fd: RawFd) -> io::Result<()> {
        let snapshot = self.ensure_reexec_supported(token, client_fd)?;
        let handoff_fd = snapshot.to_sealed_memfd()?;
        let handoff_raw = handoff_fd.as_raw_fd();
        let bytes = crate::config::cache::encode_running(
            &self.graph,
            &self.boot_config.encode()?,
            &self.boot_wants,
        )?;
        let (checked, boot, wants) = crate::config::cache::decode_running(&bytes)?;
        super::BootConfig::parse(&boot)?;
        if wants != self.boot_wants
            || crate::config::cache::fingerprint(&checked)? != snapshot.manifest.graph_digest
        {
            return Err(io::Error::other("running configuration failed round trip"));
        }
        let config = crate::reexec::sealed_memfd(&bytes)?;
        let inventory = self.descriptor_inventory()?;
        let source_capacity = inventory
            .len()
            .checked_add(3)
            .ok_or_else(|| io::Error::other("re-exec descriptor count overflows"))?;
        let mut source_fds = super::try_vec_with_capacity(source_capacity)?;
        source_fds.extend(inventory.into_iter().map(|descriptor| descriptor.fd));
        source_fds.extend([client_fd, handoff_raw, config.as_raw_fd()]);
        source_fds.sort_unstable();
        source_fds.dedup();
        let rollback = crate::reexec::create_rollback_bundle(&source_fds)?;
        #[cfg(feature = "vm-reexec-test")]
        let test_fault_fd = reexec_handoff_fault_requested()
            .map(|fault| snapshot.to_sealed_memfd_with_vm_fault(fault))
            .transpose()?;
        #[cfg(feature = "vm-reexec-test")]
        let test_fault_count = usize::from(test_fault_fd.is_some());
        #[cfg(not(feature = "vm-reexec-test"))]
        let test_fault_count = 0;
        let inherited_capacity = source_fds
            .len()
            .checked_add(rollback.descriptors.len())
            .and_then(|count| count.checked_add(1))
            .and_then(|count| count.checked_add(test_fault_count))
            .ok_or_else(|| io::Error::other("re-exec inheritance list size overflows"))?;
        let mut inheritable = super::try_vec_with_capacity(inherited_capacity)?;
        for &fd in &source_fds {
            // SAFETY: the manager owns every descriptor in its inventory,
            // and the handoff and request descriptors remain live until
            // this single-threaded exec attempt returns.
            inheritable.push(unsafe { BorrowedFd::borrow_raw(fd) });
        }
        inheritable.extend(rollback.descriptors.iter().map(AsFd::as_fd));
        inheritable.push(rollback.manifest.as_fd());
        #[cfg(feature = "vm-reexec-test")]
        if let Some(fd) = test_fault_fd.as_ref() {
            inheritable.push(fd.as_fd());
        }
        let guard = FdInheritanceGuard::prepare(&inheritable)?;

        #[cfg(feature = "vm-reexec-test")]
        if reexec_child_exit_requested() {
            self.inject_reexec_child_exit()?;
        }

        let (executable, injected_failure) = reexec_executable();
        let mut command = Command::new(executable);
        command.args(std::env::args_os().skip(1).filter(|arg| {
            let arg = arg.to_string_lossy();
            !arg.starts_with("--rynit-handoff-fd=")
                && !arg.starts_with("--rynit-reexec-client-fd=")
                && !arg.starts_with("--rynit-config-fd=")
                && !arg.starts_with("--rynit-rollback-fd=")
                && !arg.starts_with("--rynit-rollback-notice=")
                && !arg.starts_with("--rynit-test-fail-restore=")
                && !arg.starts_with("--rynit-test-corrupt-handoff-fd=")
        }));
        command.arg(format!("--rynit-config-fd={}", config.as_raw_fd()));
        command.arg(format!("--rynit-handoff-fd={handoff_raw}"));
        command.arg(format!("--rynit-reexec-client-fd={client_fd}"));
        command.arg(format!(
            "--rynit-rollback-fd={}",
            rollback.manifest.as_raw_fd()
        ));
        #[cfg(feature = "vm-reexec-test")]
        if reexec_restore_failure_requested() {
            command.arg("--rynit-test-fail-restore=1");
        }
        #[cfg(feature = "vm-reexec-test")]
        if let Some(fd) = test_fault_fd.as_ref() {
            command.arg(format!(
                "--rynit-test-corrupt-handoff-fd={}",
                fd.as_raw_fd()
            ));
        }
        #[cfg(feature = "vm-reexec-test")]
        if std::fs::read_to_string("/proc/cmdline")?
            .split_ascii_whitespace()
            .any(|arg| arg == "rynit.vm-reexec-config-race=1")
            && std::fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() == "RynitLab"
        {
            use std::io::Write;
            std::fs::File::create_new("/etc/rynit/system/reexec-invalid.service")?
                .write_all(b"[Service]\nInvalidDirective=yes\n")?;
        }
        let error = command.exec();
        let error = if injected_failure && error.kind() == io::ErrorKind::NotFound {
            io::Error::new(error.kind(), format!("VM-injected execve failure: {error}"))
        } else {
            error
        };
        match guard.restore() {
            Ok(()) => Err(error),
            Err(restore) => Err(io::Error::other(format!(
                "exec failed ({error}); descriptor flags could not be restored ({restore})"
            ))),
        }
    }

    #[cfg(feature = "vm-reexec-test")]
    fn inject_reexec_child_exit(&self) -> io::Result<()> {
        let id = self
            .graph
            .units
            .iter()
            .position(|unit| unit.name == "reexec-live.service")
            .ok_or_else(|| io::Error::other("child-exit test service is missing"))?;
        let service = &self.states[id];
        let process = service
            .process
            .as_ref()
            .ok_or_else(|| io::Error::other("child-exit test service is not running"))?;
        let pid = process.pid.as_raw_pid();
        let pidfd = process
            .pidfd
            .as_ref()
            .ok_or_else(|| io::Error::other("child-exit test service has no pidfd"))?;

        process.signal(Signal::KILL);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match process::waitid(
                WaitId::PidFd(pidfd.as_fd()),
                W::EXITED | W::NOHANG | W::NOWAIT,
            ) {
                Ok(Some(_)) => {
                    eprintln!("RYNIT_REEXEC_CHILD_EXIT_INJECTED pid={pid}");
                    return Ok(());
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Ok(None) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "child-exit test process did not exit before re-exec",
                    ));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub(super) fn restore_supported_state(
        &mut self,
        snapshot: HandoffSnapshot,
        client: OwnedFd,
        mut runtime: Vec<(DescriptorEntry, OwnedFd)>,
        allow_exited_processes_for_rollback: bool,
    ) -> io::Result<OwnedFd> {
        let token = snapshot.validate_supported_reexec(
            u32::try_from(client.as_raw_fd())
                .map_err(|_| io::Error::other("re-exec client descriptor is invalid"))?,
        )?;
        let graph_digest = crate::config::cache::fingerprint(&self.graph)?;
        let target = usize::try_from(snapshot.manifest.target)
            .map_err(|_| io::Error::other("handoff target index is invalid"))?;
        if !self.system
            || snapshot.manifest.graph_digest != graph_digest
            || snapshot.manifest.unit_count as usize != self.graph.units.len()
            || target >= self.graph.units.len()
            || self.graph.units[target].kind != crate::config::Kind::Target
            || snapshot.lifecycle.units.len() != self.states.len()
        {
            return Err(io::Error::other(
                "handoff graph or target does not match the current manager configuration",
            ));
        }
        self.validate_accepted_connection_queues(&snapshot)?;
        let mut automount_sources = HashSet::new();
        automount_sources
            .try_reserve(snapshot.automounts.watches.len())
            .map_err(io::Error::other)?;
        for watch in &snapshot.automounts.watches {
            if !automount_sources.insert(watch.source) {
                return Err(io::Error::other(
                    "handoff contains duplicate automount source tokens",
                ));
            }
        }
        let mut restored_mounts = MountTable::try_with_capacity(snapshot.storage.mounts.len())?;
        for mount in &snapshot.storage.mounts {
            let unit = usize::try_from(mount.unit)
                .map_err(|_| io::Error::other("mount unit exceeds platform range"))?;
            if restored_mounts.insert(unit, mount.identity).is_some() {
                return Err(io::Error::other(
                    "storage handoff has a duplicate unit record",
                ));
            }
        }

        let now = Instant::now();
        let now_ns = monotonic_ns();
        let capture_ns = snapshot.lifecycle.capture_monotonic_ns;
        if capture_ns > now_ns {
            return Err(io::Error::other(
                "handoff monotonic timestamp is from the future",
            ));
        }
        self.started = instant_from_monotonic_ns(
            snapshot.lifecycle.manager_started_monotonic_ns,
            capture_ns,
            now,
            now_ns,
        )?
        .ok_or_else(|| io::Error::other("handoff manager start timestamp is missing"))?;
        self.started_monotonic_ns = snapshot.lifecycle.manager_started_monotonic_ns;
        self.init_ms = snapshot.lifecycle.init_ms;
        self.boot_result = snapshot.lifecycle.boot_result;
        self.target = target;
        for (index, (state, record)) in self
            .states
            .iter_mut()
            .zip(&snapshot.lifecycle.units)
            .enumerate()
        {
            state.phase = match record.phase {
                0 => Phase::Inactive,
                3 => Phase::Active,
                7 => Phase::Failed,
                _ => return Err(io::Error::other("unsupported unit lifecycle phase")),
            };
            state.exit_class = match record.exit_class {
                0 => ExitClass::Success,
                1 => ExitClass::Signal,
                2 => ExitClass::Timeout,
                3 => ExitClass::Watchdog,
                4 => ExitClass::Failure,
                _ => return Err(io::Error::other("unsupported unit exit classification")),
            };
            state.set_flag(super::SERVICE_DESIRED, record.flags & 1 != 0);
            state.set_flag(super::SERVICE_CONDITION_SKIPPED, record.flags & 2 != 0);
            state.set_flag(
                super::SERVICE_START_SUCCEEDED,
                record.flags & (1 << 10) != 0,
            );
            let start_pre_index = u8::try_from(record.hook_indices[0])
                .map_err(|_| io::Error::other("start-pre hook index exceeds platform range"))?;
            let start_post_index = u8::try_from(record.hook_indices[1])
                .map_err(|_| io::Error::other("start-post hook index exceeds platform range"))?;
            let stop_post_index = u8::try_from(record.hook_indices[2])
                .map_err(|_| io::Error::other("stop-post hook index exceeds platform range"))?;
            let start_post_main_ready = record.flags & (1 << 3) != 0;
            let start_post_done = record.flags & (1 << 4) != 0;
            let active = record.phase == 3;
            let unit = &self.graph.units[index];
            if state.flag(super::SERVICE_START_SUCCEEDED)
                && (unit.kind != crate::config::Kind::Oneshot || record.phase != 0)
            {
                return Err(io::Error::other(
                    "completed start state is only valid for inactive oneshot units",
                ));
            }
            if (active
                && (usize::from(start_pre_index) != unit.start_pre.len()
                    || usize::from(start_post_index) != unit.start_post.len()
                    || start_post_main_ready != !unit.start_post.is_empty()
                    || start_post_done != !unit.start_post.is_empty()))
                || (!active
                    && (start_pre_index != 0
                        || start_post_index != 0
                        || start_post_main_ready
                        || start_post_done))
                || stop_post_index != 0
            {
                return Err(io::Error::other(
                    "handoff completed start-hook state does not match the unit graph",
                ));
            }
            state.start_pre_index = start_pre_index;
            state.start_post_index = start_post_index;
            state.set_flag(super::SERVICE_START_POST_MAIN_READY, start_post_main_ready);
            state.set_flag(super::SERVICE_START_POST_DONE, start_post_done);
            state.set_flag(super::SERVICE_START_POST_MAIN_EXITED, false);
            state.start_post_main_result = None;
            state.stop_post_index = stop_post_index;
            state.set_flag(super::SERVICE_STOP_POST_DONE, false);
            state.set_flag(super::SERVICE_STOP_POST_TIMED_OUT, false);
            state.retries = record.retries;
            state.restarts = record.restarts;
            let start_monotonic_ns = match record.start_monotonic_ns {
                u64::MAX => None,
                timestamp
                    if timestamp >= snapshot.lifecycle.manager_started_monotonic_ns
                        && timestamp <= capture_ns =>
                {
                    Some(timestamp)
                }
                _ => {
                    return Err(io::Error::other(
                        "unit start timestamp is outside its manager lifetime",
                    ));
                }
            };
            state.set_start_timestamp(start_monotonic_ns);
            let _ = instant_from_deadline_monotonic_ns(
                record.deadline_monotonic_ns,
                capture_ns,
                now,
                now_ns,
            )?;
            state.set_deadline_timestamp(
                (record.deadline_monotonic_ns != u64::MAX).then_some(record.deadline_monotonic_ns),
            );
            state.set_reload_deadline_timestamp(
                (record.reload_deadline_monotonic_ns != u64::MAX)
                    .then_some(record.reload_deadline_monotonic_ns),
            );
            if record.deadline_monotonic_ns != u64::MAX {
                let _ = self.deadlines.insert(record.deadline_monotonic_ns, index);
            }
            if record.ready_monotonic_ns != u64::MAX && record.ready_monotonic_ns > capture_ns {
                return Err(io::Error::other(
                    "unit readiness timestamp is from after the handoff",
                ));
            }
            state.set_start_at_ms((record.start_at_ms != u64::MAX).then_some(record.start_at_ms));
            state.set_ready_at_ms((record.ready_at_ms != u64::MAX).then_some(record.ready_at_ms));
            state.set_observed_runtime_us(
                (record.observed_runtime_us != u64::MAX).then_some(record.observed_runtime_us),
            );
            state.failure = record
                .failure
                .as_deref()
                .map(try_clone_string)
                .transpose()?
                .map(String::into_boxed_str);
        }
        self.rebuild_dependency_counts();

        let scheduler = &snapshot.scheduler;
        let storage_jobs = scheduler
            .storage_jobs
            .map(usize::try_from)
            .transpose()
            .map_err(|_| io::Error::other("storage job limit exceeds platform range"))?;
        self.schedule_context = crate::scheduler::Context {
            target: try_clone_string(&self.graph.units[target].name)?,
            cpus: scheduler.cpus as usize,
            jobs: scheduler.configured_jobs as usize,
            storage_jobs,
        };
        self.jobs = scheduler.configured_jobs as usize;
        self.job_policy = match scheduler.job_policy {
            0 => "logical",
            1 => "fixed",
            2 => "cores",
            3 => "cores-fallback",
            _ => return Err(io::Error::other("unsupported scheduler job policy")),
        };
        self.concurrency = match scheduler.concurrency {
            0 => crate::scheduler::Concurrency::Static,
            1 => crate::scheduler::Concurrency::Adaptive,
            _ => return Err(io::Error::other("unsupported startup concurrency policy")),
        };
        self.effective_jobs = scheduler.effective_jobs as usize;
        self.minimum_jobs = scheduler.minimum_jobs as usize;
        self.starting = 0;
        self.storage_jobs = storage_jobs;
        self.starting_storage = 0;
        self.boot_priorities = scheduler
            .priorities
            .as_deref()
            .map(try_clone_vec)
            .transpose()?
            .map(|ranks| crate::scheduler::Priorities {
                ranks,
                trained: scheduler.priority_trained as usize,
            });
        self.boot_samples = if scheduler.samples.is_empty() {
            None
        } else {
            let mut selected = super::try_vec_with_capacity(scheduler.samples.len())?;
            let mut durations = super::try_vec_with_capacity(scheduler.samples.len())?;
            for sample in &scheduler.samples {
                selected.push(sample.selected);
                durations.push(sample.duration_us);
            }
            Some(BootSamples {
                selected,
                durations,
            })
        };
        self.ready.clear();
        self.storage_ready.clear();
        self.deadlines.clear();
        for (index, state) in self.states.iter().enumerate() {
            if let Some(timestamp) = state.deadline_timestamp() {
                let _ = self.deadlines.insert(timestamp, index);
            }
        }
        self.reload_deadlines.clear();
        for (index, state) in self.states.iter().enumerate() {
            if let Some(timestamp) = state.reload_deadline_timestamp() {
                let _ = self.reload_deadlines.insert(timestamp, index);
            }
        }
        self.mounts = restored_mounts;
        self.pending_unmounts.clear();
        self.unmounts_running = 0;
        self.automount_expirations = 0;
        self.clients.clear();
        self.log_waiters.clear();
        self.sources.clear();
        self.next_token = snapshot.requests.next_source_token;
        self.reap_more = false;
        self.shutdown = None;
        self.shutdown_dirty = false;
        self.shutdown_scheduler = false;
        self.shutdown_pending = 0;
        self.shutdown_blockers.clear();
        self.shutdown_ready.clear();
        self.shutdown_queued.clear();
        self.armed_monotonic_ns = u64::MAX;
        self.notified_log_seq = snapshot.log_ring.ring.cursor.seq;
        self.restore_running_services(
            &snapshot,
            &mut runtime,
            now,
            now_ns,
            allow_exited_processes_for_rollback,
        )?;
        self.restore_timer_watches(&snapshot, &mut runtime)?;
        self.restore_path_watches(&snapshot, &mut runtime, now, now_ns)?;
        self.restore_socket_watches(&snapshot, &mut runtime)?;
        self.restore_accepted_connection_queues(&snapshot, &mut runtime)?;
        self.restore_automount_watches(&snapshot, &mut runtime, now, now_ns)?;
        self.restore_pressure(&snapshot, &mut runtime, now, now_ns)?;
        self.validate_mount_records(
            snapshot
                .storage
                .mounts
                .iter()
                .map(|mount| (mount.unit as usize, mount.identity)),
            &automount_sources,
        )?;
        if !runtime.is_empty() {
            return Err(io::Error::other(
                "unsupported descriptors remain in re-execution handoff",
            ));
        }
        self.logs =
            crate::logs::Logs::from_snapshot(snapshot.log_ring.ring, self.graph.units.len())?;
        let expected_token = snapshot
            .requests
            .clients
            .first()
            .map(|record| record.token)
            .ok_or_else(|| io::Error::other("handoff request client is missing"))?;
        if token != expected_token {
            return Err(io::Error::other(
                "handoff request token changed during restore",
            ));
        }
        Ok(client)
    }

    fn restore_running_services(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
        now: Instant,
        now_ns: u64,
        allow_exited_processes_for_rollback: bool,
    ) -> io::Result<()> {
        let capture_ns = snapshot.lifecycle.capture_monotonic_ns;
        // Keep restored log and notify IDs in one contiguous inline array per
        // unit instead of allocating a token Vec for each active service.
        let mut process_tokens =
            super::try_filled_vec(self.states.len(), ProcessTokens::default())?;
        // Two low bits count log readers; bit 2 records the single notify fd.
        // Counts are established at insertion, avoiding hash lookups over the
        // inline token arrays once the process records are assembled.
        const LOG_TOKEN_COUNT_MASK: u8 = 0b11;
        const NOTIFY_TOKEN_PRESENT: u8 = 0b100;
        let mut process_source_counts = super::try_filled_vec(self.states.len(), 0u8)?;
        for record in &snapshot.log_readers.readers {
            let unit = record.unit as usize;
            let fd = take_runtime_descriptor(
                runtime,
                DescriptorRole::LogReader,
                ProcessRole::None,
                Some(record.unit),
                Some(record.token),
            )?;
            validate_monotonic_timestamp(record.refill_monotonic_ns, capture_ns, now, now_ns)?;
            let reader = LogReader::from_handoff(
                fd,
                unit,
                match record.level {
                    0 => LogLevel::Info,
                    1 => LogLevel::Error,
                    _ => return Err(io::Error::other("invalid service log severity")),
                },
                try_clone_vec(&record.partial_line)?,
                record.dropped,
                record.tokens,
                record.refill_monotonic_ns,
            );
            if self
                .sources
                .insert(record.token, Source::Log(reader))
                .is_some()
            {
                return Err(io::Error::other("duplicate restored log source token"));
            }
            if !process_tokens[unit].try_push(record.token) {
                return Err(io::Error::other(
                    "process has too many restored event sources",
                ));
            }
            let count = &mut process_source_counts[unit];
            let log_count = *count & LOG_TOKEN_COUNT_MASK;
            if log_count == LOG_TOKEN_COUNT_MASK {
                return Err(io::Error::other(
                    "process has too many restored log sources",
                ));
            }
            *count = (*count & !LOG_TOKEN_COUNT_MASK) | (log_count + 1);
        }

        for entry in &snapshot.manifest.entries {
            if entry.role != crate::reexec::DescriptorRole::NotifySocket {
                continue;
            }
            let unit_id = entry
                .unit
                .ok_or_else(|| io::Error::other("notification descriptor has no unit owner"))?;
            let unit = unit_id as usize;
            let source = entry
                .source
                .ok_or_else(|| io::Error::other("notification descriptor has no source token"))?;
            let lifecycle = snapshot.lifecycle.units.get(unit).ok_or_else(|| {
                io::Error::other("notification descriptor unit is outside the lifecycle")
            })?;
            if lifecycle.process_pids[0] == 0
                || self.graph.units[unit].kind != crate::config::Kind::Notify
                || process_source_counts[unit] & NOTIFY_TOKEN_PRESENT != 0
            {
                return Err(io::Error::other(
                    "notification descriptor does not belong to one active notify service",
                ));
            }
            if !process_tokens[unit].try_push(source) {
                return Err(io::Error::other(
                    "process has too many restored event sources",
                ));
            }
            process_source_counts[unit] |= NOTIFY_TOKEN_PRESENT;
            let fd = take_runtime_descriptor(
                runtime,
                DescriptorRole::NotifySocket,
                ProcessRole::None,
                Some(unit_id),
                Some(source),
            )?;
            if self
                .sources
                .insert(source, Source::Notify(fd, unit))
                .is_some()
            {
                return Err(io::Error::other(
                    "duplicate restored notification source token",
                ));
            }
        }

        for (index, record) in snapshot.lifecycle.units.iter().enumerate() {
            let pid = record.process_pids[0];
            if pid == 0 {
                continue;
            }
            let unit = &self.graph.units[index];
            let expected_log_tokens = unit.output.log_streams(self.accept_service(index));
            let source_counts = process_source_counts[index];
            let log_token_count = usize::from(source_counts & LOG_TOKEN_COUNT_MASK);
            let notify_token_count = usize::from(source_counts & NOTIFY_TOKEN_PRESENT != 0);
            if !matches!(
                unit.kind,
                crate::config::Kind::Simple
                    | crate::config::Kind::Exec
                    | crate::config::Kind::Notify
                    | crate::config::Kind::Forking
            ) || unit.activation.is_some()
                || unit.mount.is_some()
                || unit.crypt.is_some()
                || unit.swap.is_some()
                || ((unit.kind == crate::config::Kind::Forking) != unit.pid_file.is_some())
                || (unit.watchdog_ms.is_some()
                    && (unit.kind != crate::config::Kind::Notify
                        || record.deadline_monotonic_ns == u64::MAX))
                || (unit.watchdog_ms.is_none() && record.deadline_monotonic_ns != u64::MAX)
                || self.states[index].phase != Phase::Active
                || !self.states[index].flag(super::SERVICE_DESIRED)
                || self.states[index].start_timestamp().is_none()
                || log_token_count != expected_log_tokens
                || notify_token_count != usize::from(unit.kind == crate::config::Kind::Notify)
            {
                return Err(io::Error::other(
                    "handoff active process is not a supported running service",
                ));
            }
            let pid = rustix::process::Pid::from_raw(pid as i32)
                .ok_or_else(|| io::Error::other("handoff process PID is invalid"))?;
            let pidfd = take_runtime_descriptor(
                runtime,
                DescriptorRole::Pidfd,
                ProcessRole::Main,
                Some(record.unit),
                None,
            )?;
            if allow_exited_processes_for_rollback {
                // The first replacement rejects exited children. Its rollback
                // image must still adopt the original descriptors so its event
                // loop can reap those children and update service state.
                validate_pidfd_identity(&pidfd, pid.as_raw_pid())?;
            } else {
                validate_pidfd_target(&pidfd, pid.as_raw_pid())?;
            }
            let group = match take_optional_runtime_descriptor(
                runtime,
                DescriptorRole::ProcessCgroup,
                ProcessRole::Main,
                Some(record.unit),
                None,
            )? {
                Some(events) => {
                    let root = self.cgroup_root.as_ref().ok_or_else(|| {
                        io::Error::other("handoff has a service cgroup but cgroups are unavailable")
                    })?;
                    let path = root.join(&unit.name);
                    validate_cgroup_event_fd(events.as_fd(), &path)?;
                    Some(crate::cgroup::Group {
                        path,
                        events: std::fs::File::from(events),
                        delegated: unit.delegate,
                    })
                }
                None => None,
            };
            let start_ns = self.states[index]
                .start_timestamp()
                .ok_or_else(|| io::Error::other("active service start time is missing"))?;
            validate_monotonic_timestamp(start_ns, capture_ns, now, now_ns)?;
            let process = Process::from_handoff(
                pid,
                start_ns,
                pidfd,
                group,
                process_tokens[index],
                unit.kind != crate::config::Kind::Forking,
            );
            if self.pids.insert(pid, (index, ChildRole::Main)).is_some() {
                return Err(io::Error::other("duplicate restored process PID"));
            }
            self.states[index].process = Some(process);
        }
        Ok(())
    }

    fn restore_pressure(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
        now: Instant,
        now_ns: u64,
    ) -> io::Result<()> {
        let adaptive = snapshot.scheduler.concurrency == 1;
        let pressure = snapshot.scheduler.pressure;
        if adaptive != pressure.is_some() {
            return Err(io::Error::other(
                "adaptive pressure snapshot does not match the selected scheduler",
            ));
        }
        let Some(pressure) = pressure else {
            self.pressure = None;
            return Ok(());
        };
        let cpu = take_optional_runtime_descriptor(
            runtime,
            DescriptorRole::PressureCpu,
            ProcessRole::None,
            None,
            None,
        )?;
        let memory = take_optional_runtime_descriptor(
            runtime,
            DescriptorRole::PressureMemory,
            ProcessRole::None,
            None,
            None,
        )?;
        validate_monotonic_timestamp(
            pressure.sampled_monotonic_ns,
            snapshot.lifecycle.capture_monotonic_ns,
            now,
            now_ns,
        )?;
        self.pressure = Some(crate::scheduler::pressure::Pressure::restore(
            pressure, self.jobs, cpu, memory,
        )?);
        Ok(())
    }

    fn restore_timer_watches(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    ) -> io::Result<()> {
        for record in &snapshot.timers.watches {
            let id = record.unit as usize;
            let unit = self
                .graph
                .units
                .get(id)
                .ok_or_else(|| io::Error::other("timer unit is outside the restored graph"))?;
            let Some(crate::config::Activation {
                trigger: crate::config::Trigger::Timer(spec),
                ..
            }) = unit.activation.as_deref()
            else {
                return Err(io::Error::other(
                    "timer handoff does not match a compiled timer unit",
                ));
            };
            let state = self
                .states
                .get(id)
                .ok_or_else(|| io::Error::other("timer unit is outside manager state"))?;
            if unit.kind != crate::config::Kind::Timer
                || state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.process.is_some()
                || state.watch.is_some()
            {
                return Err(io::Error::other(
                    "timer handoff unit is not in a stable active state",
                ));
            }
            let fd = take_runtime_descriptor(
                runtime,
                DescriptorRole::TimerWatch,
                ProcessRole::None,
                Some(record.unit),
                Some(record.source),
            )?;
            let timer = super::activation::Timer::restore_handoff(
                fd,
                spec,
                *record,
                self.timer_state_path(id)?,
                self.uid,
            )?;
            self.states[id].watch = Some(nonzero_source_token(record.source)?);
            if self
                .sources
                .insert(
                    record.source,
                    Source::Activation(Box::new(Watch::Timer(timer)), id),
                )
                .is_some()
            {
                return Err(io::Error::other("duplicate restored timer source token"));
            }
        }
        Ok(())
    }

    fn restore_path_watches(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
        now: Instant,
        now_ns: u64,
    ) -> io::Result<()> {
        let capture_ns = snapshot.lifecycle.capture_monotonic_ns;
        for record in &snapshot.path_watches.watches {
            let id = record.unit as usize;
            let unit = self
                .graph
                .units
                .get(id)
                .ok_or_else(|| io::Error::other("path unit is outside the restored graph"))?;
            let Some(crate::config::Activation {
                trigger: crate::config::Trigger::Path(specs),
                ..
            }) = unit.activation.as_deref()
            else {
                return Err(io::Error::other(
                    "path handoff does not match a compiled path unit",
                ));
            };
            let state = self
                .states
                .get(id)
                .ok_or_else(|| io::Error::other("path unit is outside manager state"))?;
            if unit.kind != crate::config::Kind::Path
                || state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.process.is_some()
                || state.watch.is_some()
                || record.monitors.len() != specs.len()
            {
                return Err(io::Error::other(
                    "path handoff unit is not in a stable active state",
                ));
            }

            let fd = take_runtime_descriptor(
                runtime,
                DescriptorRole::ActivationWatch,
                ProcessRole::None,
                Some(record.unit),
                Some(record.source),
            )?;
            let mut subject_fds = super::try_vec_with_capacity(record.monitors.len())?;
            for monitor in &record.monitors {
                let parent = monitor
                    .subject_parent_fd
                    .map(|fd| {
                        take_runtime_descriptor_by_number(
                            runtime,
                            fd,
                            DescriptorRole::PathSubjectParent,
                            record.unit,
                            Some(record.source),
                        )
                    })
                    .transpose()?;
                let directory = monitor
                    .subject_directory_fd
                    .map(|fd| {
                        take_runtime_descriptor_by_number(
                            runtime,
                            fd,
                            DescriptorRole::PathSubjectDirectory,
                            record.unit,
                            Some(record.source),
                        )
                    })
                    .transpose()?;
                subject_fds.push((parent, directory));
            }
            let _ =
                instant_from_monotonic_ns(record.last_fire_monotonic_ns, capture_ns, now, now_ns)?;
            let last_fire_monotonic_ns = (record.last_fire_monotonic_ns != u64::MAX)
                .then_some(record.last_fire_monotonic_ns);
            let watch = super::activation::PathWatch::restore_handoff(
                fd,
                specs,
                record,
                subject_fds,
                last_fire_monotonic_ns,
            )?;
            self.states[id].watch = Some(nonzero_source_token(record.source)?);
            if self
                .sources
                .insert(
                    record.source,
                    Source::Activation(Box::new(Watch::Path(watch)), id),
                )
                .is_some()
            {
                return Err(io::Error::other("duplicate restored path source token"));
            }
        }
        Ok(())
    }

    fn restore_socket_watches(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    ) -> io::Result<()> {
        for record in &snapshot.socket_activations.watches {
            let id = record.unit as usize;
            let unit = self
                .graph
                .units
                .get(id)
                .ok_or_else(|| io::Error::other("socket unit is outside the restored graph"))?;
            let Some(crate::config::Activation {
                trigger: crate::config::Trigger::Socket(spec),
                ..
            }) = unit.activation.as_deref()
            else {
                return Err(io::Error::other(
                    "socket handoff does not match a compiled socket unit",
                ));
            };
            let target = self
                .graph
                .trigger_target(id)
                .ok_or_else(|| io::Error::other("socket activation target is unavailable"))?;
            let target = u32::try_from(target)
                .map_err(|_| io::Error::other("socket target exceeds snapshot range"))?;
            let state = self
                .states
                .get(id)
                .ok_or_else(|| io::Error::other("socket unit is outside manager state"))?;
            if unit.kind != crate::config::Kind::Socket
                || target != record.target
                || state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.process.is_some()
                || state.watch.is_some()
            {
                return Err(io::Error::other(
                    "socket handoff unit is not in a stable active state",
                ));
            }

            let fd = take_runtime_descriptor(
                runtime,
                DescriptorRole::ActivationWatch,
                ProcessRole::None,
                Some(record.unit),
                Some(record.source),
            )?;
            let listener =
                super::socket::Listener::restore_handoff(fd, spec, self.system, self.uid, *record)?;
            self.states[id].watch = Some(nonzero_source_token(record.source)?);
            if self
                .sources
                .insert(
                    record.source,
                    Source::Activation(Box::new(Watch::Socket(listener)), id),
                )
                .is_some()
            {
                return Err(io::Error::other("duplicate restored socket source token"));
            }
        }
        Ok(())
    }

    fn validate_accepted_connection_queues(&self, snapshot: &HandoffSnapshot) -> io::Result<()> {
        for queue in &snapshot.socket_activations.queues {
            let service = queue.unit as usize;
            let service_unit = self.graph.units.get(service).ok_or_else(|| {
                io::Error::other("accepted-connection service is outside the graph")
            })?;
            let backed_by_active_accept_socket = self.graph.triggered_by(service).any(|id| {
                let socket = &self.graph.units[id];
                let accept_stream = socket.kind == crate::config::Kind::Socket
                    && matches!(
                        socket.activation.as_ref().map(|activation| &activation.trigger),
                        Some(crate::config::Trigger::Socket(spec)) if spec.accept && spec.stream
                    );
                accept_stream
                    && snapshot
                        .socket_activations
                        .watches
                        .iter()
                        .any(|watch| watch.unit == id as u32 && watch.target == queue.unit)
            });
            if !matches!(
                service_unit.kind,
                crate::config::Kind::Simple | crate::config::Kind::Exec
            ) || !backed_by_active_accept_socket
            {
                return Err(io::Error::other(
                    "queued accepted connections do not belong to a stable Accept=yes stream service",
                ));
            }
        }
        Ok(())
    }

    fn validate_live_accepted_connection_queues(
        &self,
        snapshot: &HandoffSnapshot,
    ) -> io::Result<()> {
        for queue in &snapshot.socket_activations.queues {
            let service = queue.unit as usize;
            let state = self.states.get(service).ok_or_else(|| {
                io::Error::other("accepted-connection service is outside manager state")
            })?;
            if state.phase != Phase::Active
                || state.process.is_none()
                || state.accepted_connection_count() != queue.fds.len()
            {
                return Err(io::Error::other(
                    "accepted-connection queue is not attached to a stable active service",
                ));
            }
            for (&expected_fd, connection) in queue.fds.iter().zip(state.accepted_connections()) {
                if u32::try_from(connection.as_raw_fd()).ok() != Some(expected_fd) {
                    return Err(io::Error::other(
                        "accepted-connection descriptor order changed during capture",
                    ));
                }
                super::socket::validate_accepted_connection(connection)?;
            }
        }
        Ok(())
    }

    fn restore_accepted_connection_queues(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
    ) -> io::Result<()> {
        for queue in &snapshot.socket_activations.queues {
            let service = queue.unit as usize;
            if self
                .states
                .get(service)
                .ok_or_else(|| {
                    io::Error::other("accepted-connection service is outside manager state")
                })?
                .has_accepted_connections()
            {
                return Err(io::Error::other(
                    "accepted-connection queue already exists during restore",
                ));
            }
            for &raw_fd in &queue.fds {
                let connection = take_runtime_descriptor_by_number(
                    runtime,
                    raw_fd,
                    DescriptorRole::AcceptedConnection,
                    queue.unit,
                    None,
                )?;
                super::socket::validate_accepted_connection(&connection)?;
                self.states[service].queue_accepted_connection(connection);
            }
        }
        Ok(())
    }

    fn restore_automount_watches(
        &mut self,
        snapshot: &HandoffSnapshot,
        runtime: &mut Vec<(DescriptorEntry, OwnedFd)>,
        now: Instant,
        now_ns: u64,
    ) -> io::Result<()> {
        for record in &snapshot.automounts.watches {
            if record.request_kind != 0 || record.request_token != 0 {
                return Err(io::Error::other(
                    "pending autofs requests are not supported during re-exec",
                ));
            }
            let id = record.unit as usize;
            let unit =
                self.graph.units.get(id).ok_or_else(|| {
                    io::Error::other("automount unit is outside the restored graph")
                })?;
            if unit.kind != crate::config::Kind::Automount
                || !matches!(
                    unit.activation
                        .as_ref()
                        .map(|activation| &activation.trigger),
                    Some(crate::config::Trigger::Automount(_))
                )
            {
                return Err(io::Error::other(
                    "automount handoff does not match a compiled automount unit",
                ));
            }
            let state = self
                .states
                .get(id)
                .ok_or_else(|| io::Error::other("automount unit is outside manager state"))?;
            let backing_active = self.stable_automount_backing(id);
            if state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.process.is_some()
                || state.watch.is_some()
                || !backing_active
                    .is_some_and(|active| self.automount_deadline_is_consistent(id, active))
            {
                return Err(io::Error::other(
                    "automount unit is not in a stable state without a pending request",
                ));
            }
            #[cfg(feature = "vm-reexec-test")]
            let deadline_ms = state
                .deadline_timestamp()
                .map(|deadline| {
                    deadline.saturating_sub(self.monotonic_ns_at(Instant::now())) / 1_000_000
                })
                .unwrap_or(u64::MAX);
            #[cfg(feature = "vm-reexec-test")]
            eprintln!(
                "RYNIT_VM_AUTOMOUNT_RESTORED unit={} deadline_ms={} backing_active={}",
                unit.name,
                deadline_ms,
                backing_active == Some(true)
            );
            let mount = snapshot
                .storage
                .mounts
                .iter()
                .find(|mount| mount.unit == record.unit)
                .ok_or_else(|| io::Error::other("automount mount identity is missing"))?;
            let expected_mount_id = u64::try_from(mount.identity)
                .map_err(|_| io::Error::other("automount mount identity exceeds u64"))?;
            let _ = instant_from_monotonic_ns(
                record.last_attempt_monotonic_ns,
                snapshot.lifecycle.capture_monotonic_ns,
                now,
                now_ns,
            )?;
            let last_attempt_monotonic_ns = (record.last_attempt_monotonic_ns != u64::MAX)
                .then_some(record.last_attempt_monotonic_ns);
            let events = take_runtime_descriptor(
                runtime,
                DescriptorRole::ActivationWatch,
                ProcessRole::None,
                Some(record.unit),
                Some(record.source),
            )?;
            let control = take_runtime_descriptor(
                runtime,
                DescriptorRole::ActivationControl,
                ProcessRole::None,
                Some(record.unit),
                Some(record.source),
            )?;
            let automount = Automount::restore_handoff(
                events,
                control,
                expected_mount_id,
                last_attempt_monotonic_ns,
            )?;
            self.states[id].watch = Some(nonzero_source_token(record.source)?);
            if self
                .sources
                .insert(
                    record.source,
                    Source::Activation(Box::new(Watch::Automount(automount)), id),
                )
                .is_some()
            {
                return Err(io::Error::other(
                    "duplicate restored automount source token",
                ));
            }
        }
        Ok(())
    }

    fn validate_mount_records(
        &self,
        records: impl ExactSizeIterator<Item = (usize, u128)>,
        automount_sources: &HashSet<u64>,
    ) -> io::Result<()> {
        let record_count = records.len();
        let mut stored_units = HashSet::new();
        stored_units
            .try_reserve(record_count)
            .map_err(io::Error::other)?;
        let mut mount_identities = HashSet::new();
        mount_identities
            .try_reserve(record_count)
            .map_err(io::Error::other)?;
        for (id, expected_identity) in records {
            if !stored_units.insert(id) {
                return Err(io::Error::other(
                    "storage handoff has a duplicate unit record",
                ));
            }
            if self.mounts.get(&id) != Some(&expected_identity) {
                return Err(io::Error::other(
                    "storage snapshot does not match the manager mount table",
                ));
            }
            let unit =
                self.graph.units.get(id).ok_or_else(|| {
                    io::Error::other("mounted unit is outside the restored graph")
                })?;
            let state = self
                .states
                .get(id)
                .ok_or_else(|| io::Error::other("mounted unit is outside manager state"))?;
            if state.phase != Phase::Active
                || !state.flag(super::SERVICE_DESIRED)
                || state.process.is_some()
                || state.cleanup.is_some()
            {
                return Err(io::Error::other(
                    "mounted unit is not in a stable active state",
                ));
            }
            match unit.kind {
                crate::config::Kind::Mount => {
                    if !mount_identities.insert(expected_identity) {
                        return Err(io::Error::other(
                            "mount handoff has duplicate kernel mount identities",
                        ));
                    }
                    if state.watch.is_some() || state.deadline_timestamp().is_some() {
                        return Err(io::Error::other(
                            "mount unit unexpectedly owns an activation watch",
                        ));
                    }
                    let spec = unit
                        .mount
                        .as_ref()
                        .ok_or_else(|| io::Error::other("mounted unit has no mount definition"))?;
                    let actual = crate::mount_identity::mount_id_at_path(&spec.where_)?;
                    if u128::from(actual) != expected_identity {
                        return Err(io::Error::other(
                            "mounted unit target has a different kernel mount identity",
                        ));
                    }
                }
                crate::config::Kind::Automount => {
                    if !mount_identities.insert(expected_identity) {
                        return Err(io::Error::other(
                            "mount handoff has duplicate kernel mount identities",
                        ));
                    }
                    let Some(backing_active) = self.stable_automount_backing(id) else {
                        return Err(io::Error::other(
                            "automount backing mount is not in a stable state",
                        ));
                    };
                    if !self.automount_deadline_is_consistent(id, backing_active) {
                        return Err(io::Error::other(
                            "automount idle-expiry deadline does not match its backing mount",
                        ));
                    }
                    let source = state.watch.map(NonZeroU64::get).ok_or_else(|| {
                        io::Error::other("active automount has no activation watch")
                    })?;
                    if !automount_sources.contains(&source)
                        || !matches!(
                            self.sources.get(&source),
                            Some(Source::Activation(watch, owner))
                                if *owner == id && matches!(watch.as_ref(), Watch::Automount(_))
                        )
                    {
                        return Err(io::Error::other(
                            "automount mount identity has no restored control watch",
                        ));
                    }
                    let Some(Source::Activation(watch, _)) = self.sources.get(&source) else {
                        return Err(io::Error::other(
                            "automount activation watch changed during validation",
                        ));
                    };
                    let Watch::Automount(automount) = watch.as_ref() else {
                        return Err(io::Error::other(
                            "automount activation watch changed during validation",
                        ));
                    };
                    if u128::from(crate::autofs::control_mount_id(&automount.control)?)
                        != expected_identity
                    {
                        return Err(io::Error::other(
                            "automount control descriptor has a different mount identity",
                        ));
                    }
                }
                crate::config::Kind::Crypt => {
                    if state.watch.is_some() || state.deadline_timestamp().is_some() {
                        return Err(io::Error::other(
                            "crypt unit unexpectedly owns an activation watch",
                        ));
                    }
                    let spec = unit.crypt.as_ref().ok_or_else(|| {
                        io::Error::other("active crypt unit has no mapping definition")
                    })?;
                    crate::device_mapper::validate_mapping(
                        &spec.name,
                        expected_identity,
                        std::path::Path::new(&spec.device),
                    )?;
                }
                crate::config::Kind::Swap => {
                    if state.watch.is_some() || state.deadline_timestamp().is_some() {
                        return Err(io::Error::other(
                            "swap unit unexpectedly owns an activation watch",
                        ));
                    }
                    let spec = unit.swap.as_ref().ok_or_else(|| {
                        io::Error::other("active swap unit has no source definition")
                    })?;
                    crate::storage_identity::validate_active_swap(
                        &spec.path,
                        expected_identity,
                        spec.zram_bytes,
                    )?;
                }
                _ => {
                    return Err(io::Error::other(
                        "storage handoff contains a unit without a stable kernel identity",
                    ));
                }
            }
        }
        for (id, (unit, state)) in self.graph.units.iter().zip(&self.states).enumerate() {
            if matches!(
                unit.kind,
                crate::config::Kind::Mount
                    | crate::config::Kind::Automount
                    | crate::config::Kind::Crypt
                    | crate::config::Kind::Swap
            ) && state.phase == Phase::Active
                && !stored_units.contains(&id)
            {
                return Err(io::Error::other(
                    "active storage unit has no saved kernel identity",
                ));
            }
        }
        Ok(())
    }

    fn stable_automount_backing(&self, id: usize) -> Option<bool> {
        let target = self.graph.trigger_target(id)?;
        if self.graph.units.get(target)?.kind != crate::config::Kind::Mount {
            return None;
        }
        let state = self.states.get(target)?;
        if state.process.is_some()
            || state.deadline_timestamp().is_some()
            || state.cleanup.is_some()
            || state.watch.is_some()
        {
            return None;
        }
        match state.phase {
            Phase::Inactive
                if !state.flag(super::SERVICE_DESIRED) && !self.mounts.contains_key(&target) =>
            {
                Some(false)
            }
            Phase::Active
                if state.flag(super::SERVICE_DESIRED) && self.mounts.contains_key(&target) =>
            {
                Some(true)
            }
            _ => None,
        }
    }

    fn automount_deadline_is_consistent(&self, id: usize, backing_active: bool) -> bool {
        let timeout = self
            .graph
            .units
            .get(id)
            .and_then(|unit| unit.automount_spec())
            .map_or(0, |spec| spec.idle_secs);
        self.states.get(id).is_some_and(|state| {
            state.deadline_timestamp().is_some() == (backing_active && timeout != 0)
        })
    }

    fn storage_snapshot(
        &self,
        graph_digest: [u8; 32],
        target: u32,
        unit_count: u32,
    ) -> io::Result<StorageSnapshot> {
        let mut mounts = super::try_vec_with_capacity(self.mounts.len())?;
        for &(unit, identity) in &self.mounts {
            mounts.push(MountRecord {
                unit: u32::try_from(unit)
                    .map_err(|_| io::Error::other("mount unit exceeds snapshot range"))?,
                identity,
            });
        }
        let mut pending_unmounts = super::try_vec_with_capacity(self.pending_unmounts.len())?;
        for &unit in &self.pending_unmounts {
            pending_unmounts.push(
                u32::try_from(unit)
                    .map_err(|_| io::Error::other("unmount unit exceeds snapshot range"))?,
            );
        }
        let worker_count = self
            .states
            .iter()
            .filter(|state| {
                state
                    .process
                    .as_ref()
                    .is_some_and(|process| process.mount_job.is_some())
            })
            .count();
        let mut workers = super::try_vec_with_capacity(worker_count)?;
        for (unit, state) in self.states.iter().enumerate() {
            let Some(process) = &state.process else {
                continue;
            };
            let Some(job) = &process.mount_job else {
                continue;
            };
            let kind = match job {
                MountJob::Attach(_) => 1,
                MountJob::CryptAttach(_) => 2,
                MountJob::Automount { .. } => 3,
                MountJob::Detach => 4,
                MountJob::Expire => 5,
            };
            workers.push(MountWorkerRecord {
                unit: u32::try_from(unit)
                    .map_err(|_| io::Error::other("mount worker unit exceeds snapshot range"))?,
                process: ProcessRole::Main,
                kind,
            });
        }
        Ok(StorageSnapshot {
            graph_digest,
            target,
            unit_count,
            mounts,
            pending_unmounts,
            workers,
            unmounts_running: u32::try_from(self.unmounts_running)
                .map_err(|_| io::Error::other("unmount worker count exceeds snapshot range"))?,
            automount_expirations: u32::try_from(self.automount_expirations)
                .map_err(|_| io::Error::other("automount expiry count exceeds snapshot range"))?,
        })
    }

    fn path_watch_snapshot(
        &self,
        graph_digest: [u8; 32],
        target: u32,
        unit_count: u32,
        now_monotonic_ns: u64,
    ) -> io::Result<PathWatchSnapshot> {
        let mut watch_count = 0usize;
        let mut monitor_count = 0usize;
        let mut route_count = 0usize;
        let mut encoded_len = crate::reexec::PATH_WATCH_HEADER_LEN;
        for state in self.sources.values() {
            let Source::Activation(watch, _) = state else {
                continue;
            };
            let Some((watch_len, monitors, routes)) = watch.path_watch_snapshot_size()? else {
                continue;
            };
            watch_count = watch_count
                .checked_add(1)
                .ok_or_else(|| io::Error::other("path-watch count overflow"))?;
            monitor_count = monitor_count
                .checked_add(monitors)
                .ok_or_else(|| io::Error::other("path monitor count overflow"))?;
            route_count = route_count
                .checked_add(routes)
                .ok_or_else(|| io::Error::other("path route count overflow"))?;
            encoded_len = encoded_len
                .checked_add(watch_len)
                .ok_or_else(|| io::Error::other("path-watch snapshot length overflow"))?;
            if monitor_count > crate::reexec::MAX_PATH_ROUTES
                || route_count > crate::reexec::MAX_PATH_ROUTES
            {
                return Err(io::Error::other(
                    "path-watch monitor or route count is out of bounds",
                ));
            }
            if encoded_len > crate::reexec::MAX_PATH_WATCH_BYTES {
                return Err(io::Error::other(
                    "path-watch snapshot exceeds maximum length",
                ));
            }
        }
        if watch_count > unit_count as usize {
            return Err(io::Error::other(
                "path-watch count exceeds manager unit count",
            ));
        }
        let mut watches = super::try_vec_with_capacity(watch_count)?;
        for (&source, state) in &self.sources {
            let Source::Activation(watch, unit) = state else {
                continue;
            };
            let unit = u32::try_from(*unit)
                .map_err(|_| io::Error::other("path-watch unit exceeds snapshot range"))?;
            if let Some(snapshot) = watch.path_watch_snapshot(source, unit, now_monotonic_ns)? {
                watches.push(snapshot);
            }
        }
        Ok(PathWatchSnapshot {
            graph_digest,
            target,
            unit_count,
            watches,
        })
    }

    fn socket_activation_snapshot(
        &self,
        graph_digest: [u8; 32],
        target: u32,
        unit_count: u32,
    ) -> io::Result<SocketActivationSnapshot> {
        let watch_count = self
            .sources
            .values()
            .filter(|state| {
                matches!(state, Source::Activation(watch, _) if matches!(watch.as_ref(), Watch::Socket(_)))
            })
            .count();
        let mut watches = super::try_vec_with_capacity(watch_count)?;
        for (&source, state) in &self.sources {
            let Source::Activation(watch, unit) = state else {
                continue;
            };
            let unit_index = u32::try_from(*unit)
                .map_err(|_| io::Error::other("socket activation unit exceeds snapshot range"))?;
            let target_index = self
                .graph
                .trigger_target(*unit)
                .ok_or_else(|| io::Error::other("socket activation target is unavailable"))?;
            let target_index = u32::try_from(target_index)
                .map_err(|_| io::Error::other("socket target exceeds snapshot range"))?;
            if let Some(snapshot) = watch.socket_watch_snapshot(source, unit_index, target_index) {
                watches.push(snapshot);
            }
        }
        // Every activation source token is unique. The in-place unstable sort
        // preserves the canonical wire order without a temporary allocation.
        watches.sort_unstable_by_key(|watch| watch.source);
        let queue_count = self
            .states
            .iter()
            .filter(|state| state.has_accepted_connections())
            .count();
        let mut queues = super::try_vec_with_capacity(queue_count)?;
        for (unit, state) in self.states.iter().enumerate() {
            if !state.has_accepted_connections() {
                continue;
            }
            let connection_count = state.accepted_connection_count();
            let mut fds = super::try_vec_with_capacity(connection_count)?;
            for connection in state.accepted_connections() {
                fds.push(
                    u32::try_from(connection.as_raw_fd())
                        .map_err(|_| io::Error::other("invalid accepted-connection fd"))?,
                );
            }
            if fds.len() != connection_count {
                return Err(io::Error::other(
                    "accepted-connection count changed during snapshot",
                ));
            }
            queues.push(AcceptedConnectionQueueRecord {
                unit: u32::try_from(unit).map_err(|_| {
                    io::Error::other("connection queue unit exceeds snapshot range")
                })?,
                fds,
            });
        }
        Ok(SocketActivationSnapshot {
            graph_digest,
            target,
            unit_count,
            watches,
            queues,
        })
    }

    fn automount_snapshot(
        &self,
        graph_digest: [u8; 32],
        target: u32,
        unit_count: u32,
    ) -> io::Result<AutomountSnapshot> {
        let now_ns = monotonic_ns();
        let watch_count = self
            .sources
            .values()
            .filter(|state| {
                matches!(state, Source::Activation(watch, _) if matches!(watch.as_ref(), Watch::Automount(_)))
            })
            .count();
        let mut watches = super::try_vec_with_capacity(watch_count)?;
        for (&source, state) in &self.sources {
            let Source::Activation(watch, unit) = state else {
                continue;
            };
            let unit = u32::try_from(*unit)
                .map_err(|_| io::Error::other("automount unit exceeds snapshot range"))?;
            if let Some(snapshot) = watch.automount_watch_snapshot(source, unit, now_ns) {
                watches.push(snapshot);
            }
        }
        watches.sort_unstable_by_key(|watch| watch.source);
        Ok(AutomountSnapshot {
            graph_digest,
            target,
            unit_count,
            watches,
        })
    }

    fn timer_activation_snapshot(
        &self,
        graph_digest: [u8; 32],
        target: u32,
        unit_count: u32,
    ) -> io::Result<TimerActivationSnapshot> {
        let watch_count = self
            .sources
            .values()
            .filter(|state| {
                matches!(state, Source::Activation(watch, _) if matches!(watch.as_ref(), Watch::Timer(_)))
            })
            .count();
        let mut watches = super::try_vec_with_capacity(watch_count)?;
        for (&source, state) in &self.sources {
            let Source::Activation(watch, unit) = state else {
                continue;
            };
            let unit = u32::try_from(*unit)
                .map_err(|_| io::Error::other("timer activation unit exceeds snapshot range"))?;
            if let Some(snapshot) = watch.timer_watch_snapshot(source, unit)? {
                watches.push(snapshot);
            }
        }
        watches.sort_unstable_by_key(|watch| watch.source);
        Ok(TimerActivationSnapshot {
            graph_digest,
            target,
            unit_count,
            watches,
        })
    }

    fn request_snapshot(&self) -> io::Result<RequestSnapshot> {
        let mut client_count = 0;
        let mut log_waiter_count = 0;
        for source in self.sources.values() {
            match source {
                Source::Client(_) => client_count += 1,
                Source::LogWaiter(..) => log_waiter_count += 1,
                _ => {}
            }
        }
        let mut clients = super::try_vec_with_capacity(client_count)?;
        let mut log_waiters = super::try_vec_with_capacity(log_waiter_count)?;
        for (&token, source) in &self.sources {
            match source {
                Source::Client(client) => {
                    let (unit, goal) = client.goal.map_or((None, None), |(unit, goal)| {
                        let goal = match goal {
                            super::Goal::Start => 0,
                            super::Goal::Stop => 1,
                            super::Goal::Reload => 2,
                            super::Goal::Isolate => 3,
                        };
                        (Some(unit), Some(goal))
                    });
                    clients.push(ControlClientRecord {
                        token,
                        deadline_monotonic_ns: client.deadline_monotonic_ns,
                        unit: unit
                            .map(u32::try_from)
                            .transpose()
                            .map_err(|_| io::Error::other("client unit exceeds snapshot range"))?,
                        goal,
                        start_accepted: client.start_accepted,
                    });
                }
                Source::LogWaiter(_, cursor) => {
                    log_waiters.push(LogWaiterRecord {
                        token,
                        cursor_epoch: cursor.epoch,
                        cursor_sequence: cursor.seq,
                    });
                }
                _ => {}
            }
        }
        let clients_match = clients.len() == self.clients.len()
            && clients.iter().all(|client| {
                self.clients
                    .contains(&(client.deadline_monotonic_ns, client.token))
            });
        let log_waiters_match = log_waiters.len() == self.log_waiters.len()
            && log_waiters
                .iter()
                .all(|waiter| self.log_waiters.contains(&waiter.token));
        if !clients_match || !log_waiters_match {
            return Err(io::Error::other(
                "manager request indexes do not match their live source records",
            ));
        }
        clients.sort_unstable_by_key(|client| client.token);
        log_waiters.sort_unstable_by_key(|waiter| waiter.token);
        Ok(RequestSnapshot {
            graph_digest: crate::config::cache::fingerprint(&self.graph)?,
            target: u32::try_from(self.target)
                .map_err(|_| io::Error::other("manager target exceeds snapshot range"))?,
            unit_count: u32::try_from(self.graph.units.len())
                .map_err(|_| io::Error::other("manager graph exceeds snapshot range"))?,
            next_source_token: self.next_token,
            clients,
            log_waiters,
        })
    }

    fn log_reader_snapshot(&self) -> io::Result<LogReaderSnapshot> {
        let now_ns = monotonic_ns();
        let reader_count = self
            .sources
            .values()
            .filter(|source| matches!(source, Source::Log(_)))
            .count();
        let mut readers = super::try_vec_with_capacity(reader_count)?;
        for (&token, source) in &self.sources {
            let Source::Log(reader) = source else {
                continue;
            };
            let level = reader.level as u8;
            readers.push(LogReaderRecord {
                token,
                unit: u32::try_from(reader.unit)
                    .map_err(|_| io::Error::other("log-reader unit exceeds snapshot range"))?,
                level,
                partial_line: try_clone_vec(&reader.line)?,
                dropped: reader.dropped,
                tokens: reader.tokens,
                refill_monotonic_ns: reader.refill_monotonic_ns.min(now_ns),
            });
        }
        readers.sort_unstable_by_key(|reader| reader.token);
        Ok(LogReaderSnapshot {
            graph_digest: crate::config::cache::fingerprint(&self.graph)?,
            target: u32::try_from(self.target)
                .map_err(|_| io::Error::other("manager target exceeds snapshot range"))?,
            unit_count: u32::try_from(self.graph.units.len())
                .map_err(|_| io::Error::other("manager graph exceeds snapshot range"))?,
            next_source_token: self.next_token,
            readers,
        })
    }

    fn scheduler_snapshot(&self) -> io::Result<SchedulerSnapshot> {
        let now_ns = monotonic_ns();
        let ready_count = self
            .ready
            .len()
            .checked_add(self.storage_ready.len())
            .ok_or_else(|| io::Error::other("scheduler ready queue size overflows"))?;
        let mut ready = super::try_vec_with_capacity(ready_count)?;
        for &(priority, unit) in &self.ready {
            ready.push(SchedulerQueueRecord {
                unit: u32::try_from(unit.0)
                    .map_err(|_| io::Error::other("ready unit exceeds snapshot range"))?,
                priority,
                storage: false,
            });
        }
        for &(priority, unit) in &self.storage_ready {
            ready.push(SchedulerQueueRecord {
                unit: u32::try_from(unit.0)
                    .map_err(|_| io::Error::other("storage-ready unit exceeds snapshot range"))?,
                priority,
                storage: true,
            });
        }
        ready.sort_unstable_by(|a, b| {
            a.storage
                .cmp(&b.storage)
                .then_with(|| b.priority.cmp(&a.priority))
                .then_with(|| a.unit.cmp(&b.unit))
        });

        let deadline_count = self
            .deadlines
            .iter()
            .count()
            .checked_add(self.reload_deadlines.iter().count())
            .ok_or_else(|| io::Error::other("scheduler deadline queue size overflows"))?;
        let mut deadlines = super::try_vec_with_capacity(deadline_count)?;
        for (deadline_ns, unit) in self.deadlines.iter() {
            deadlines.push(SchedulerDeadlineRecord {
                unit: u32::try_from(unit)
                    .map_err(|_| io::Error::other("deadline unit exceeds snapshot range"))?,
                reload: false,
                monotonic_ns: deadline_ns,
            });
        }
        for (deadline_ns, unit) in self.reload_deadlines.iter() {
            deadlines.push(SchedulerDeadlineRecord {
                unit: u32::try_from(unit)
                    .map_err(|_| io::Error::other("reload unit exceeds snapshot range"))?,
                reload: true,
                monotonic_ns: deadline_ns,
            });
        }
        deadlines
            .sort_unstable_by(|a, b| a.reload.cmp(&b.reload).then_with(|| a.unit.cmp(&b.unit)));

        let samples = if let Some(samples) = &self.boot_samples {
            if samples.selected.len() != samples.durations.len() {
                return Err(io::Error::other(
                    "boot sample arrays have different lengths",
                ));
            }
            let mut records = super::try_vec_with_capacity(samples.selected.len())?;
            for (unit, (&selected, &duration_us)) in
                samples.selected.iter().zip(&samples.durations).enumerate()
            {
                records.push(BootSampleRecord {
                    unit: u32::try_from(unit)
                        .map_err(|_| io::Error::other("boot sample unit exceeds snapshot range"))?,
                    selected,
                    duration_us,
                });
            }
            records
        } else {
            Vec::new()
        };

        let (priority_trained, priorities) = if let Some(priorities) = &self.boot_priorities {
            (
                u32::try_from(priorities.trained)
                    .map_err(|_| io::Error::other("trained count exceeds snapshot range"))?,
                Some(try_clone_vec(&priorities.ranks)?),
            )
        } else {
            (0, None)
        };
        let context = &self.schedule_context;
        Ok(SchedulerSnapshot {
            graph_digest: crate::config::cache::fingerprint(&self.graph)?,
            target: u32::try_from(self.target)
                .map_err(|_| io::Error::other("manager target index exceeds snapshot range"))?,
            unit_count: u32::try_from(self.graph.units.len())
                .map_err(|_| io::Error::other("manager graph exceeds snapshot range"))?,
            cpus: u32::try_from(context.cpus)
                .map_err(|_| io::Error::other("scheduler CPU count exceeds snapshot range"))?,
            configured_jobs: u32::try_from(context.jobs)
                .map_err(|_| io::Error::other("scheduler job limit exceeds snapshot range"))?,
            storage_jobs: context
                .storage_jobs
                .map(u32::try_from)
                .transpose()
                .map_err(|_| io::Error::other("storage job limit exceeds snapshot range"))?,
            effective_jobs: u32::try_from(self.effective_jobs)
                .map_err(|_| io::Error::other("effective job limit exceeds snapshot range"))?,
            minimum_jobs: u32::try_from(self.minimum_jobs)
                .map_err(|_| io::Error::other("minimum job limit exceeds snapshot range"))?,
            starting: u32::try_from(self.starting)
                .map_err(|_| io::Error::other("starting count exceeds snapshot range"))?,
            starting_storage: u32::try_from(self.starting_storage)
                .map_err(|_| io::Error::other("storage starting count exceeds snapshot range"))?,
            concurrency: match self.concurrency {
                crate::scheduler::Concurrency::Static => 0,
                crate::scheduler::Concurrency::Adaptive => 1,
            },
            job_policy: match self.job_policy {
                "logical" => 0,
                "fixed" => 1,
                "cores" => 2,
                "cores-fallback" => 3,
                _ => return Err(io::Error::other("unknown scheduler job policy")),
            },
            reap_more: self.reap_more,
            next_source_token: self.next_token,
            armed_monotonic_ns: self.armed_monotonic_ns,
            priority_trained,
            priorities,
            pressure: self
                .pressure
                .as_ref()
                .map(|pressure| pressure.snapshot(now_ns)),
            ready,
            deadlines,
            samples,
        })
    }

    /// Capture the unit-level lifecycle projection using absolute monotonic
    /// timestamps. Other manager state is intentionally not implied to be
    /// represented by this record set.
    fn lifecycle_snapshot(&self) -> io::Result<LifecycleSnapshot> {
        let now_ns = monotonic_ns();
        let manager_started_ns = self.started_monotonic_ns;
        let mut units = super::try_vec_with_capacity(self.states.len())?;
        for (index, state) in self.states.iter().enumerate() {
            let hook_role = state
                .hook_process
                .as_deref()
                .and_then(|process| self.pids.get(&process.pid).map(|(_, role)| *role));
            let process_pid = |process: Option<&Process>| {
                process
                    .map(|process| {
                        u32::try_from(process.pid.as_raw_pid())
                            .map_err(|_| io::Error::other("invalid supervised process PID"))
                    })
                    .transpose()
                    .map(|pid| pid.unwrap_or(0))
            };
            let process_pids = [
                process_pid(state.process.as_ref())?,
                process_pid(
                    state
                        .hook_process
                        .as_deref()
                        .filter(|_| hook_role == Some(super::ChildRole::StartPre)),
                )?,
                process_pid(state.start_post_process.as_deref())?,
                process_pid(
                    state
                        .hook_process
                        .as_deref()
                        .filter(|_| hook_role == Some(super::ChildRole::StopPost)),
                )?,
                process_pid(state.reload_process.as_deref())?,
            ];
            let flags = state.flags & super::SERVICE_HANDOFF_FLAGS;
            units.push(UnitLifecycleRecord {
                unit: u32::try_from(index)
                    .map_err(|_| io::Error::other("unit index exceeds snapshot range"))?,
                phase: match state.phase {
                    super::Phase::Inactive => 0,
                    super::Phase::Waiting => 1,
                    super::Phase::Starting => 2,
                    super::Phase::Active => 3,
                    super::Phase::Stopping => 4,
                    super::Phase::Cleaning => 5,
                    super::Phase::Backoff => 6,
                    super::Phase::Failed => 7,
                },
                exit_class: match state.exit_class {
                    super::ExitClass::Success => 0,
                    super::ExitClass::Signal => 1,
                    super::ExitClass::Timeout => 2,
                    super::ExitClass::Watchdog => 3,
                    super::ExitClass::Failure => 4,
                },
                retries: state.retries,
                flags,
                restarts: state.restarts,
                hook_indices: [
                    u32::from(state.start_pre_index),
                    u32::from(state.start_post_index),
                    u32::from(state.stop_post_index),
                ],
                start_monotonic_ns: state.start_timestamp().unwrap_or(u64::MAX),
                ready_monotonic_ns: state
                    .ready_at_ms()
                    .map(|elapsed| {
                        manager_started_ns.saturating_add(elapsed.saturating_mul(1_000_000))
                    })
                    .unwrap_or(u64::MAX),
                deadline_monotonic_ns: state.deadline_timestamp().unwrap_or(u64::MAX),
                reload_deadline_monotonic_ns: state.reload_deadline_timestamp().unwrap_or(u64::MAX),
                start_at_ms: state.start_at_ms().unwrap_or(u64::MAX),
                ready_at_ms: state.ready_at_ms().unwrap_or(u64::MAX),
                observed_runtime_us: state.observed_runtime_us().unwrap_or(u64::MAX),
                accepted_connections: u32::try_from(state.accepted_connection_count())
                    .map_err(|_| io::Error::other("accepted connection count overflow"))?,
                process_pids,
                failure: state.failure.as_deref().map(try_clone_string).transpose()?,
            });
        }
        Ok(LifecycleSnapshot {
            graph_digest: crate::config::cache::fingerprint(&self.graph)?,
            target: u32::try_from(self.target)
                .map_err(|_| io::Error::other("manager target index exceeds snapshot range"))?,
            unit_count: u32::try_from(self.graph.units.len())
                .map_err(|_| io::Error::other("manager graph exceeds snapshot range"))?,
            capture_monotonic_ns: now_ns,
            manager_started_monotonic_ns: manager_started_ns,
            next_source_token: self.next_token,
            init_ms: self.init_ms,
            boot_result: self.boot_result,
            units,
        })
    }

    /// Enumerate every descriptor currently owned by the manager. Debug builds
    /// audit ownership on event-loop transitions; production builds call this
    /// only for an explicit re-exec. Duplicate ownership is rejected because a
    /// manifest assigns every descriptor exactly one semantic role.
    pub(super) fn descriptor_inventory(&self) -> io::Result<Vec<Descriptor>> {
        let capacity = 16usize
            .checked_add(self.sources.len())
            .and_then(|count| count.checked_add(self.states.len()))
            .ok_or_else(|| io::Error::other("descriptor inventory size overflows"))?;
        let mut descriptors = super::try_vec_with_capacity(capacity)?;
        push(
            &mut descriptors,
            "epoll",
            None,
            None,
            None,
            self.epoll.as_raw_fd(),
        )?;
        push(
            &mut descriptors,
            "signal",
            None,
            None,
            None,
            self.signal.as_raw_fd(),
        )?;
        push(
            &mut descriptors,
            "manager-timer",
            None,
            None,
            None,
            self.timer.as_raw_fd(),
        )?;
        push(
            &mut descriptors,
            "control-listener",
            None,
            None,
            None,
            self.listener.as_raw_fd(),
        )?;
        push(
            &mut descriptors,
            "control-lock",
            None,
            None,
            None,
            self._lock.as_raw_fd(),
        )?;
        if let Some(pressure) = &self.pressure {
            if let Some(fd) = pressure.cpu_fd() {
                push(&mut descriptors, "pressure-cpu", None, None, None, fd)?;
            }
            if let Some(fd) = pressure.memory_fd() {
                push(&mut descriptors, "pressure-memory", None, None, None, fd)?;
            }
        }

        for (unit, state) in self.states.iter().enumerate() {
            for connection in state.accepted_connections() {
                push(
                    &mut descriptors,
                    "accepted-connection",
                    None,
                    Some(unit),
                    None,
                    connection.as_raw_fd(),
                )?;
            }
            let hook_role = state
                .hook_process
                .as_deref()
                .and_then(|process| self.pids.get(&process.pid).map(|(_, role)| *role));
            for (process_role, process) in [
                ("main", state.process.as_ref()),
                (
                    "start-pre",
                    state
                        .hook_process
                        .as_deref()
                        .filter(|_| hook_role == Some(super::ChildRole::StartPre)),
                ),
                ("start-post", state.start_post_process.as_deref()),
                (
                    "stop-post",
                    state
                        .hook_process
                        .as_deref()
                        .filter(|_| hook_role == Some(super::ChildRole::StopPost)),
                ),
                ("reload", state.reload_process.as_deref()),
            ] {
                if let Some(process) = process {
                    inventory_process(process, process_role, unit, &mut descriptors)?;
                }
            }
            if let Some(group) = &state.start_pre_group {
                push(
                    &mut descriptors,
                    "start-pre-cgroup",
                    None,
                    Some(unit),
                    None,
                    group.events.as_raw_fd(),
                )?;
            }
            if let Some(cleanup) = &state.start_pre_cleanup {
                push(
                    &mut descriptors,
                    "start-pre-cleanup-cgroup",
                    None,
                    Some(unit),
                    None,
                    cleanup.group.events.as_raw_fd(),
                )?;
            }
            if let Some(cleanup) = &state.cleanup {
                push(
                    &mut descriptors,
                    "service-cleanup-cgroup",
                    None,
                    Some(unit),
                    None,
                    cleanup.group.events.as_raw_fd(),
                )?;
            }
        }

        for (&source, item) in &self.sources {
            match item {
                Source::Log(reader) => push(
                    &mut descriptors,
                    "log-reader",
                    None,
                    Some(reader.unit),
                    Some(source),
                    reader.fd.as_raw_fd(),
                )?,
                Source::Exec(status) => push(
                    &mut descriptors,
                    "exec-status",
                    None,
                    Some(status.unit),
                    Some(source),
                    status.fd.as_raw_fd(),
                )?,
                Source::Notify(fd, unit) => push(
                    &mut descriptors,
                    "notify-socket",
                    None,
                    Some(*unit),
                    Some(source),
                    fd.as_raw_fd(),
                )?,
                Source::Client(client) => push(
                    &mut descriptors,
                    "control-client",
                    None,
                    None,
                    Some(source),
                    client.fd.as_raw_fd(),
                )?,
                Source::LogWaiter(fd, _) => push(
                    &mut descriptors,
                    "log-waiter",
                    None,
                    None,
                    Some(source),
                    fd.as_raw_fd(),
                )?,
                Source::Cgroup(file, unit) => push(
                    &mut descriptors,
                    "cgroup-event-source",
                    None,
                    Some(*unit),
                    Some(source),
                    file.as_raw_fd(),
                )?,
                Source::Activation(watch, unit) => {
                    for (index, fd) in watch.raw_fds().into_iter().enumerate() {
                        if let Some(fd) = fd {
                            push(
                                &mut descriptors,
                                watch.descriptor_role(index),
                                None,
                                Some(*unit),
                                Some(source),
                                fd,
                            )?;
                        }
                    }
                    for (directory, fd) in watch.path_subject_fds() {
                        push(
                            &mut descriptors,
                            if directory {
                                "path-subject-directory"
                            } else {
                                "path-subject-parent"
                            },
                            None,
                            Some(*unit),
                            Some(source),
                            fd,
                        )?;
                    }
                }
            }
        }

        let mut seen = HashSet::new();
        seen.try_reserve(descriptors.len())
            .map_err(io::Error::other)?;
        for descriptor in &descriptors {
            if !seen.insert(descriptor.fd) {
                return Err(io::Error::other(format!(
                    "descriptor {} has multiple manager owners",
                    descriptor.fd
                )));
            }
        }
        Ok(descriptors)
    }
}

#[cfg(feature = "vm-reexec-test")]
fn reexec_restore_failure_requested() -> bool {
    std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
        cmdline
            .split_ascii_whitespace()
            .any(|arg| arg == "rynit.vm-reexec-fail-restore=1")
    })
}

#[cfg(feature = "vm-reexec-test")]
fn reexec_child_exit_requested() -> bool {
    std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
        cmdline
            .split_ascii_whitespace()
            .any(|arg| arg == "rynit.vm-reexec-child-exit=1")
    }) && std::fs::read_to_string("/sys/class/dmi/id/product_name")
        .is_ok_and(|product| product.trim() == "RynitLab")
}

#[cfg(feature = "vm-reexec-test")]
fn reexec_handoff_fault_requested() -> Option<crate::reexec::VmHandoffFault> {
    let cmdline = std::fs::read_to_string("/proc/cmdline").ok()?;
    if !cmdline
        .split_ascii_whitespace()
        .any(|arg| arg == "rynit.vm-reexec-test=1")
        || std::fs::read_to_string("/sys/class/dmi/id/product_name")
            .ok()?
            .trim()
            != "RynitLab"
    {
        return None;
    }
    cmdline.split_ascii_whitespace().find_map(|arg| match arg {
        "rynit.vm-reexec-handoff-fault=version" => {
            Some(crate::reexec::VmHandoffFault::UnsupportedEnvelopeVersion)
        }
        "rynit.vm-reexec-handoff-fault=manifest" => {
            Some(crate::reexec::VmHandoffFault::MalformedDescriptorManifest)
        }
        _ => None,
    })
}

fn reexec_executable() -> (&'static str, bool) {
    #[cfg(feature = "vm-reexec-test")]
    {
        let injected_failure = std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
            cmdline
                .split_ascii_whitespace()
                .any(|argument| argument == "rynit.vm-reexec-fail-exec=1")
        });
        if injected_failure {
            return ("/run/rynit/reexec-test-missing-executable", true);
        }
    }
    ("/proc/self/exe", false)
}

pub(super) fn monotonic_ns() -> u64 {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (time.tv_sec.max(0) as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(time.tv_nsec as u64)
}

fn validate_monotonic_timestamp(
    value: u64,
    capture_ns: u64,
    now: Instant,
    now_ns: u64,
) -> io::Result<()> {
    if value == u64::MAX {
        return Err(io::Error::other("handoff monotonic timestamp is missing"));
    }
    if value > capture_ns || capture_ns > now_ns {
        return Err(io::Error::other(
            "handoff contains a future monotonic timestamp",
        ));
    }
    now.checked_sub(Duration::from_nanos(now_ns - value))
        .ok_or_else(|| io::Error::other("handoff timestamp exceeds Instant range"))?;
    Ok(())
}

fn instant_from_monotonic_ns(
    value: u64,
    capture_ns: u64,
    now: Instant,
    now_ns: u64,
) -> io::Result<Option<Instant>> {
    if value == u64::MAX {
        return Ok(None);
    }
    if value > capture_ns || capture_ns > now_ns {
        return Err(io::Error::other(
            "handoff contains a future monotonic timestamp",
        ));
    }
    let elapsed = now_ns - value;
    now.checked_sub(Duration::from_nanos(elapsed))
        .map(Some)
        .ok_or_else(|| io::Error::other("handoff timestamp exceeds Instant range"))
}

fn instant_from_deadline_monotonic_ns(
    value: u64,
    capture_ns: u64,
    now: Instant,
    now_ns: u64,
) -> io::Result<Option<Instant>> {
    if value == u64::MAX {
        return Ok(None);
    }
    if capture_ns > now_ns {
        return Err(io::Error::other(
            "handoff monotonic timestamp is from the future",
        ));
    }
    if value >= now_ns {
        now.checked_add(Duration::from_nanos(value - now_ns))
            .map(Some)
            .ok_or_else(|| io::Error::other("handoff deadline exceeds Instant range"))
    } else {
        now.checked_sub(Duration::from_nanos(now_ns - value))
            .map(Some)
            .ok_or_else(|| io::Error::other("handoff deadline exceeds Instant range"))
    }
}

fn inventory_process(
    process: &Process,
    process_role: &'static str,
    unit: usize,
    descriptors: &mut Vec<Descriptor>,
) -> io::Result<()> {
    if let Some(pidfd) = &process.pidfd {
        push(
            descriptors,
            "pidfd",
            Some(process_role),
            Some(unit),
            None,
            pidfd.as_raw_fd(),
        )?;
    }
    if let Some(group) = &process.group {
        push(
            descriptors,
            "process-cgroup",
            Some(process_role),
            Some(unit),
            None,
            group.events.as_raw_fd(),
        )?;
    }
    if let Some(handoff) = &process.handoff {
        push(
            descriptors,
            "fork-pidfile-runtime",
            Some(process_role),
            Some(unit),
            None,
            handoff.runtime_fd(),
        )?;
    }
    match &process.mount_job {
        Some(MountJob::Attach(reply)) => push(
            descriptors,
            "mount-reply",
            Some(process_role),
            Some(unit),
            None,
            reply.as_raw_fd(),
        )?,
        Some(MountJob::CryptAttach(reply)) => push(
            descriptors,
            "crypt-reply",
            Some(process_role),
            Some(unit),
            None,
            reply.as_raw_fd(),
        )?,
        Some(MountJob::Automount { reply, events }) => {
            push(
                descriptors,
                "automount-reply",
                Some(process_role),
                Some(unit),
                None,
                reply.as_raw_fd(),
            )?;
            push(
                descriptors,
                "automount-events",
                Some(process_role),
                Some(unit),
                None,
                events.as_raw_fd(),
            )?;
        }
        Some(MountJob::Detach | MountJob::Expire) | None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        instant_from_deadline_monotonic_ns, instant_from_monotonic_ns,
        take_runtime_descriptor_by_number, validate_monotonic_timestamp, validate_pidfd_target,
    };
    use crate::reexec::{DescriptorEntry, DescriptorRole, ProcessRole};
    use rustix::fd::AsFd;
    use rustix::fd::AsRawFd;
    use rustix::process::{Pid, PidfdFlags, WaitId, WaitIdOptions as W, pidfd_open};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn restores_deadlines_as_absolute_monotonic_times() {
        let now = Instant::now();
        let restored = instant_from_deadline_monotonic_ns(160, 100, now, 140)
            .unwrap()
            .unwrap();
        assert_eq!(restored.duration_since(now), Duration::from_nanos(20));

        let expired = instant_from_deadline_monotonic_ns(120, 100, now, 140)
            .unwrap()
            .unwrap();
        assert_eq!(now.duration_since(expired), Duration::from_nanos(20));
    }

    #[test]
    fn deadline_restore_rejects_a_future_capture_timestamp() {
        let error = instant_from_deadline_monotonic_ns(160, 150, Instant::now(), 140).unwrap_err();
        assert_eq!(
            error.to_string(),
            "handoff monotonic timestamp is from the future"
        );
    }

    #[test]
    fn lifecycle_timestamps_still_reject_future_values() {
        let error = instant_from_monotonic_ns(160, 150, Instant::now(), 140).unwrap_err();
        assert_eq!(
            error.to_string(),
            "handoff contains a future monotonic timestamp"
        );
    }

    #[test]
    fn raw_handoff_timestamps_preserve_zero_and_reject_missing_or_future_values() {
        let now = Instant::now();
        assert!(validate_monotonic_timestamp(0, 0, now, 0).is_ok());
        assert_eq!(
            validate_monotonic_timestamp(u64::MAX, 0, now, 0)
                .unwrap_err()
                .to_string(),
            "handoff monotonic timestamp is missing"
        );
        assert_eq!(
            validate_monotonic_timestamp(101, 100, now, 100)
                .unwrap_err()
                .to_string(),
            "handoff contains a future monotonic timestamp"
        );
    }

    #[test]
    fn reexec_pidfd_validation_rejects_a_child_that_exited() {
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn child fixture");
        let child_input = child.stdin.take().expect("child stdin pipe");
        let child_pid = Pid::from_raw(child.id() as i32).expect("child PID is nonzero");
        let pidfd = pidfd_open(child_pid, PidfdFlags::empty()).expect("open child pidfd");
        validate_pidfd_target(&pidfd, child_pid.as_raw_pid()).expect("live pidfd identity matches");
        drop(child_input);

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if rustix::process::waitid(
                WaitId::PidFd(pidfd.as_fd()),
                W::EXITED | W::NOHANG | W::NOWAIT,
            )
            .expect("wait for child exit without reaping")
            .is_some()
            {
                break;
            }
            assert!(Instant::now() < deadline, "child fixture did not exit");
            std::thread::sleep(Duration::from_millis(1));
        }

        assert!(validate_pidfd_target(&pidfd, child_pid.as_raw_pid()).is_err());

        child.wait().expect("reap child fixture");

        assert!(validate_pidfd_target(&pidfd, child_pid.as_raw_pid()).is_err());
    }

    #[test]
    fn accepted_descriptor_restore_preserves_queue_order_by_fd_number() {
        let (first, _first_peer) = rustix::net::socketpair(
            rustix::net::AddressFamily::UNIX,
            rustix::net::SocketType::STREAM,
            rustix::net::SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        let (second, _second_peer) = rustix::net::socketpair(
            rustix::net::AddressFamily::UNIX,
            rustix::net::SocketType::STREAM,
            rustix::net::SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        let first_fd = first.as_raw_fd() as u32;
        let second_fd = second.as_raw_fd() as u32;
        let mut runtime = vec![
            (
                DescriptorEntry {
                    fd: second_fd,
                    role: DescriptorRole::AcceptedConnection,
                    process: ProcessRole::None,
                    unit: Some(3),
                    source: None,
                },
                second,
            ),
            (
                DescriptorEntry {
                    fd: first_fd,
                    role: DescriptorRole::AcceptedConnection,
                    process: ProcessRole::None,
                    unit: Some(3),
                    source: None,
                },
                first,
            ),
        ];

        let first = take_runtime_descriptor_by_number(
            &mut runtime,
            first_fd,
            DescriptorRole::AcceptedConnection,
            3,
            None,
        )
        .unwrap();
        let second = take_runtime_descriptor_by_number(
            &mut runtime,
            second_fd,
            DescriptorRole::AcceptedConnection,
            3,
            None,
        )
        .unwrap();
        assert_eq!(first.as_raw_fd() as u32, first_fd);
        assert_eq!(second.as_raw_fd() as u32, second_fd);
        assert!(runtime.is_empty());
    }
}
