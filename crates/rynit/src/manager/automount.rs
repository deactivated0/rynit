use super::{ChildRole, Manager, Phase, Source, activation::Watch, child::MountCommand};
use crate::autofs::{self, Request};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::io::Errno;
use rustix::process::Signal;
use std::io;
use std::time::Duration;

const RETRY_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct Automount {
    pub events: OwnedFd,
    pub control: OwnedFd,
    pending: Option<Request>,
    last_attempt_monotonic_ns: u64,
}

impl Automount {
    fn last_attempt_timestamp(&self) -> Option<u64> {
        (self.last_attempt_monotonic_ns != u64::MAX).then_some(self.last_attempt_monotonic_ns)
    }

    fn set_last_attempt_timestamp(&mut self, timestamp: Option<u64>) {
        debug_assert_ne!(timestamp, Some(u64::MAX));
        self.last_attempt_monotonic_ns = timestamp.unwrap_or(u64::MAX);
    }
}

impl Automount {
    pub(super) fn new(events: OwnedFd, control: OwnedFd) -> Self {
        Self {
            events,
            control,
            pending: None,
            last_attempt_monotonic_ns: u64::MAX,
        }
    }

    pub(super) fn restore_handoff(
        events: OwnedFd,
        control: OwnedFd,
        expected_mount_id: u64,
        last_attempt_monotonic_ns: Option<u64>,
    ) -> io::Result<Self> {
        autofs::validate_events(&events)?;
        if autofs::control_mount_id(&control)? != expected_mount_id {
            return Err(io::Error::other(
                "autofs control descriptor mount identity changed",
            ));
        }
        Ok(Self {
            events,
            control,
            pending: None,
            last_attempt_monotonic_ns: last_attempt_monotonic_ns.unwrap_or(u64::MAX),
        })
    }

    pub(super) fn fd(&self) -> BorrowedFd<'_> {
        self.events.as_fd()
    }

    pub(super) fn handoff_state(&self) -> (Option<Request>, Option<u64>) {
        (self.pending, self.last_attempt_timestamp())
    }

    fn acknowledge(&mut self, success: bool) {
        if let Some(request) = self.pending.take() {
            let _ = autofs::respond(&self.control, request, success);
        }
    }
}

impl Drop for Automount {
    fn drop(&mut self) {
        if super::RESTORING.get() {
            return;
        }
        let _ = autofs::catatonic(&self.control);
    }
}

impl Manager {
    fn auto_watch(&mut self, id: usize) -> Option<&mut Automount> {
        let token = self.states[id].watch?;
        let Source::Activation(watch, _) = self.sources.get_mut(&token.get())? else {
            return None;
        };
        match watch.as_mut() {
            Watch::Automount(auto) => Some(auto),
            _ => None,
        }
    }

    pub(super) fn automount_event(&mut self, id: usize) -> io::Result<()> {
        let target = self
            .graph
            .trigger_target(id)
            .ok_or_else(|| io::Error::other("missing backing mount"))?;
        let accepting = self.states[id].phase == Phase::Active && self.shutdown.is_none();
        let Some(watch) = self.auto_watch(id) else {
            return Ok(());
        };
        let mut packet = [0; autofs::PACKET_SIZE];
        match rustix::io::read(&watch.events, &mut packet[..]) {
            Ok(len) if len == packet.len() => {}
            Err(Errno::AGAIN | Errno::INTR) => return Ok(()),
            Err(err) => return Err(err.into()),
            _ => return Err(io::Error::other("short or closed autofs notification pipe")),
        }
        let request = Request::parse(&packet)?;
        if !accepting || watch.pending.is_some() {
            if watch.pending != Some(request) {
                let _ = autofs::respond(&watch.control, request, false);
            }
            return Ok(());
        }
        watch.pending = Some(request);
        match request {
            Request::Mount(_) => self.automount_access(id, target),
            Request::Expire(_) => self.automount_expiry_request(id, target),
        }
        Ok(())
    }

    fn automount_access(&mut self, id: usize, target: usize) {
        if self.states[target].phase == Phase::Active {
            // A queued packet can outlive a successful explicit mount.
            // Compare kernel IDs without looking up the triggering path.
            let child = self
                .mounts
                .get(&id)
                .copied()
                .and_then(|trigger| u64::try_from(trigger).ok())
                .and_then(|trigger| autofs::first_mount_below(trigger).ok());
            match child {
                Some(Some(actual)) => {
                    let still_mounted = self.mounts.get(&target) == Some(&u128::from(actual));
                    self.reply_automount(id, still_mounted);
                    if still_mounted {
                        // A successful path lookup refreshes the kernel's
                        // autofs idle timer. Keep the manager deadline aligned
                        // so we do not issue an early, ineligible expiry ioctl.
                        self.arm_automount_expiry(id, target);
                    }
                    return;
                }
                Some(None) => {
                    let request = self.auto_watch(id).and_then(|watch| watch.pending.take());
                    self.mounts.remove(&target);
                    self.states[target].set_flag(super::SERVICE_DESIRED, false);
                    self.states[target]
                        .store_failure("backing mount was removed externally".into());
                    self.set_phase(target, Phase::Failed);
                    self.propagate_loss(target);
                    if let Some(watch) = self.auto_watch(id) {
                        watch.pending = request;
                    }
                }
                None => {
                    self.reply_automount(id, false);
                    return;
                }
            }
        }
        if self
            .boot_config
            .masked
            .contains(&self.graph.units[target].name)
            || self.states[target].phase == Phase::Stopping
            || (self.states[target].phase == Phase::Failed && self.mounts.contains_key(&target))
        {
            self.reply_automount(id, false);
        } else if self.states[target].phase.terminal() {
            let now_ns = self.monotonic_ns_at(std::time::Instant::now());
            let Some(watch) = self.auto_watch(id) else {
                return;
            };
            if watch
                .last_attempt_timestamp()
                .is_some_and(|at| now_ns.saturating_sub(at) < RETRY_INTERVAL.as_nanos() as u64)
            {
                watch.acknowledge(false);
                return;
            }
            watch.set_last_attempt_timestamp(Some(now_ns));
            self.activate(target);
        }
    }

    fn automount_expiry_request(&mut self, id: usize, target: usize) {
        let unpinned = self.graph.required_by[target]
            .iter()
            .all(|&dependent| self.states[usize::from(dependent)].phase.terminal());
        #[cfg(feature = "vm-reexec-test")]
        eprintln!(
            "RYNIT_VM_AUTOMOUNT_EXPIRY unit={} backing={} active={} unpinned={}",
            self.graph.units[id].name,
            self.graph.units[target].name,
            self.states[target].phase == Phase::Active,
            unpinned
        );
        if self.states[target].phase == Phase::Active && unpinned {
            self.stop_mount(target, true);
        } else {
            self.reply_automount(id, false);
        }
    }

    fn reply_automount(&mut self, id: usize, success: bool) {
        if let Some(watch) = self.auto_watch(id) {
            watch.acknowledge(success);
        }
    }

    pub(super) fn backing_mount_changed(&mut self, target: usize, phase: Phase) {
        let Some(id) = self.graph.automount_for(target) else {
            return;
        };
        if phase == Phase::Active || phase.terminal() {
            if let Some(watch) = self.auto_watch(id) {
                let success = match watch.pending {
                    Some(Request::Mount(_)) => phase == Phase::Active,
                    Some(Request::Expire(_)) => phase == Phase::Inactive,
                    None => false,
                };
                watch.acknowledge(success);
            }
            if self.states[id].phase == Phase::Stopping && phase.terminal() {
                self.continue_automount_stop(id, target);
            } else if self.states[id].phase == Phase::Active && self.states[id].process.is_none() {
                self.arm_automount_expiry(id, target);
            }
        }
    }

    fn arm_automount_expiry(&mut self, id: usize, target: usize) {
        let timeout = self.graph.units[id]
            .automount_spec()
            .map_or(0, |spec| spec.idle_secs);
        let delay = (timeout != 0 && self.shutdown.is_none() && self.mounts.contains_key(&target))
            .then_some(timeout * 1_000);
        self.deadline(id, delay);
    }

    pub(super) fn automount_timer(&mut self, id: usize) {
        #[cfg(feature = "vm-reexec-test")]
        eprintln!(
            "RYNIT_VM_AUTOMOUNT_TIMER unit={} active={} worker={}",
            self.graph.units[id].name,
            self.states[id].phase == Phase::Active,
            self.states[id].process.is_some()
        );
        if let Some(worker) = &self.states[id].process {
            worker.signal(Signal::KILL);
            return;
        }
        let Some(target) = self.graph.trigger_target(id) else {
            return;
        };
        if self.shutdown.is_some() || self.states[target].phase != Phase::Active {
            return;
        }
        // Detach jobs have a separate quota so a batch of expiry workers
        // cannot prevent the unmount operations they are waiting for.
        if self.automount_expirations >= self.jobs {
            self.deadline(id, Some(250));
            return;
        }
        let control = self
            .auto_watch(id)
            .ok_or_else(|| io::Error::other("missing autofs descriptor"))
            .and_then(|watch| watch.control.try_clone());
        match control.and_then(|fd| self.spawn_job(id, MountCommand::Expire(fd))) {
            Ok(worker) => {
                self.automount_expirations += 1;
                self.pids.insert(worker.pid, (id, ChildRole::Main));
                self.states[id].process = Some(worker);
                let timeout = self.graph.units[target].stop_ms.saturating_add(5_000);
                self.deadline(id, Some(timeout));
            }
            Err(err) => {
                self.logs
                    .push(self.elapsed_ms(), id, "err", err.to_string().as_bytes());
                self.arm_automount_expiry(id, target);
            }
        }
    }

    pub(super) fn expire_worker_exited(&mut self, id: usize) {
        self.automount_expirations -= 1;
        let Some(target) = self.graph.trigger_target(id) else {
            return;
        };
        if self.states[id].phase == Phase::Stopping {
            if self.states[id].watch.is_none() {
                self.queue_unmount(id);
            } else {
                self.continue_automount_stop(id, target);
            }
        } else if self.states[id].phase == Phase::Active {
            #[cfg(feature = "vm-reexec-test")]
            eprintln!(
                "RYNIT_VM_AUTOMOUNT_EXPIRE_WORKER_DONE unit={} backing_active={}",
                self.graph.units[id].name,
                self.graph
                    .trigger_target(id)
                    .is_some_and(|target| self.states[target].phase == Phase::Active)
            );
            self.arm_automount_expiry(id, target);
        }
    }

    pub(super) fn stop_automount(&mut self, id: usize, clear_failure: bool) {
        if self.states[id].phase == Phase::Stopping {
            return;
        }
        let Some(target) = self.graph.trigger_target(id) else {
            self.stop_mount(id, clear_failure);
            return;
        };
        if self.states[id].watch.is_none() {
            self.stop_mount(id, clear_failure);
            return;
        }
        self.states[id].set_flag(super::SERVICE_DESIRED, false);
        if clear_failure {
            self.states[id].failure = None;
        }
        self.set_phase(id, Phase::Stopping);
        self.reply_automount(id, false);
        self.deadline(id, None);
        if self.mounts.contains_key(&target) || !self.states[target].phase.terminal() {
            self.states[target].set_flag(super::SERVICE_RESTART_AFTER_STOP, false);
            self.propagate_loss(target);
            self.stop_mount(target, true);
        }
        self.continue_automount_stop(id, target);
    }

    fn continue_automount_stop(&mut self, id: usize, target: usize) {
        // A synchronous backing stop can reenter this method via set_phase.
        if self.states[id].watch.is_none() || !self.states[target].phase.terminal() {
            return;
        }
        if self.mounts.contains_key(&target) {
            self.complete_mount_stop(id, Some("the backing mount could not be unmounted".into()));
            return;
        }
        if let Some(token) = self.states[id].watch.take() {
            self.remove_watch(token);
        }
        if let Some(worker) = &self.states[id].process {
            worker.signal(Signal::TERM);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
        } else {
            self.queue_unmount(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Automount;

    #[test]
    fn last_attempt_timestamp_keeps_zero_distinct_from_absence() {
        let (events, _events_peer) = rustix::pipe::pipe().unwrap();
        let (control, _control_peer) = rustix::pipe::pipe().unwrap();
        let mut watch = Automount::new(events, control);
        assert_eq!(watch.last_attempt_timestamp(), None);
        watch.set_last_attempt_timestamp(Some(0));
        assert_eq!(watch.last_attempt_timestamp(), Some(0));
        watch.set_last_attempt_timestamp(Some(u64::MAX - 1));
        assert_eq!(watch.last_attempt_timestamp(), Some(u64::MAX - 1));
        watch.set_last_attempt_timestamp(None);
        assert_eq!(watch.last_attempt_timestamp(), None);
    }
}
