use super::{
    ChildRole, Manager, Phase, WORK_BUDGET,
    activation::Watch,
    automount::Automount,
    child::{MountCommand, MountJob, Process},
};
use crate::autofs;
use rustix::process::Signal;
use std::io;

/// Compact unit-to-kernel-identity index. The graph bounds its size, and
/// preallocation keeps successful mount transitions out of the allocator.
pub(super) struct MountTable(Vec<(usize, u128)>);

impl MountTable {
    pub(super) fn try_with_capacity(capacity: usize) -> io::Result<Self> {
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(capacity)
            .map_err(io::Error::other)?;
        Ok(Self(entries))
    }

    pub(super) fn get(&self, unit: &usize) -> Option<&u128> {
        let index = self.0.binary_search_by_key(unit, |entry| entry.0).ok()?;
        Some(&self.0[index].1)
    }

    pub(super) fn contains_key(&self, unit: &usize) -> bool {
        self.0.binary_search_by_key(unit, |entry| entry.0).is_ok()
    }

    pub(super) fn insert(&mut self, unit: usize, identity: u128) -> Option<u128> {
        match self.0.binary_search_by_key(&unit, |entry| entry.0) {
            Ok(index) => Some(std::mem::replace(&mut self.0[index].1, identity)),
            Err(index) => {
                self.0.insert(index, (unit, identity));
                None
            }
        }
    }

    pub(super) fn remove(&mut self, unit: &usize) -> Option<u128> {
        let index = self.0.binary_search_by_key(unit, |entry| entry.0).ok()?;
        Some(self.0.remove(index).1)
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &usize> {
        self.0.iter().map(|entry| &entry.0)
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, (usize, u128)> {
        self.0.iter()
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
}

impl<'a> IntoIterator for &'a MountTable {
    type Item = &'a (usize, u128);
    type IntoIter = std::slice::Iter<'a, (usize, u128)>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl Manager {
    pub(super) fn stop_mount(&mut self, id: usize, clear_failure: bool) {
        let state = &mut self.states[id];
        state.set_flag(super::SERVICE_DESIRED, false);
        if state.phase == Phase::Stopping {
            self.update_dependents(id);
            return;
        }
        if clear_failure {
            state.failure = None;
        }
        if let Some(child) = &state.process {
            child.signal(Signal::TERM);
            self.set_phase(id, Phase::Stopping);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
        } else if self.mounts.contains_key(&id) {
            self.queue_unmount(id);
        } else {
            self.complete_mount_stop(id, None);
        }
    }

    pub(super) fn queue_unmount(&mut self, id: usize) {
        self.set_phase(id, Phase::Stopping);
        self.pending_unmounts.insert(id);
    }

    pub(super) fn launch_unmounts(&mut self) -> bool {
        for _ in 0..WORK_BUDGET {
            if self.unmounts_running >= self.jobs {
                return false;
            }
            let Some(id) = self.pending_unmounts.iter().copied().find(|&id| {
                self.graph.required_by[id].iter().all(|&dependent| {
                    let dependent = usize::from(dependent);
                    let phase = self.states[dependent].phase;
                    (phase.terminal() || phase == Phase::Waiting)
                        && (self.graph.units[id].crypt.is_none()
                            || !self.mounts.contains_key(&dependent))
                })
            }) else {
                return false;
            };
            self.pending_unmounts.remove(&id);
            let Some(&identity) = self.mounts.get(&id) else {
                self.complete_mount_stop(id, None);
                continue;
            };
            match self.spawn_job(id, MountCommand::Detach(identity)) {
                Ok(process) => {
                    self.unmounts_running += 1;
                    self.pids.insert(process.pid, (id, ChildRole::Main));
                    self.states[id].process = Some(process);
                    self.deadline(id, Some(self.graph.units[id].stop_ms));
                }
                Err(err) => self.complete_mount_stop(id, Some(format!("unmount worker: {err}"))),
            }
        }
        !self.pending_unmounts.is_empty()
    }

    pub(super) fn finish_mount_process(
        &mut self,
        id: usize,
        child: Process,
        result: Option<String>,
    ) {
        self.finish_process_sources(&child.tokens);
        self.deadline(id, None);

        let job = match child.mount_job {
            Some(MountJob::Detach) => {
                self.unmounts_running -= 1;
                if result.is_none() {
                    self.mounts.remove(&id);
                }
                self.complete_mount_stop(id, result.map(|reason| format!("unmount: {reason}")));
                return;
            }
            Some(MountJob::Expire) => {
                self.expire_worker_exited(id);
                return;
            }
            other => other,
        };
        let (identity, watch) = match job {
            Some(MountJob::Attach(reply)) => {
                let mut bytes = [0; size_of::<u64>()];
                let identity =
                    match rustix::io::retry_on_intr(|| rustix::io::read(&reply, &mut bytes[..])) {
                        Ok(n) if n == bytes.len() => u64::from_ne_bytes(bytes),
                        _ => 0,
                    };
                (u128::from(identity), None)
            }
            Some(MountJob::CryptAttach(reply)) => {
                let mut bytes = [0; size_of::<u128>()];
                let identity =
                    match rustix::io::retry_on_intr(|| rustix::io::read(&reply, &mut bytes[..])) {
                        Ok(n) if n == bytes.len() => u128::from_ne_bytes(bytes),
                        _ => 0,
                    };
                (identity, None)
            }
            Some(MountJob::Automount { reply, events }) => match autofs::receive_control(reply) {
                Ok((identity, control)) => (
                    u128::from(identity),
                    Some(Watch::Automount(Automount::new(events, control))),
                ),
                Err(_) => (0, None),
            },
            _ => (0, None),
        };
        if identity != 0 {
            self.mounts.insert(id, identity);
        }
        if self.states[id].phase != Phase::Stopping {
            let failure = self.states[id]
                .take_failure()
                .or(result)
                .or_else(|| (identity == 0).then(|| "mount worker returned no identity".into()));
            if failure.is_none() {
                let installed = watch.map_or(Ok(()), |watch| self.install_watch(id, watch));
                if let Err(error) = installed {
                    self.states[id].store_failure(format!("autofs watch: {error}"));
                } else {
                    self.mark_ready(id);
                    return;
                }
            } else {
                self.states[id].set_failure(failure);
            }
            self.states[id].set_flag(super::SERVICE_DESIRED, false);
        }
        if identity != 0 {
            self.queue_unmount(id);
        } else {
            self.complete_mount_stop(id, None);
        }
    }

    pub(super) fn complete_mount_stop(&mut self, id: usize, result: Option<String>) {
        let state = &mut self.states[id];
        let restart = state.take_flag(super::SERVICE_RESTART_AFTER_STOP);
        let failure = state.take_failure().or(result);
        state.set_failure(failure);
        let phase = if state.failure.is_some() {
            Phase::Failed
        } else {
            Phase::Inactive
        };
        self.set_phase(id, phase);
        if phase == Phase::Failed {
            self.propagate_loss(id);
        } else if restart && self.shutdown.is_none() {
            self.activate(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MountTable;

    #[test]
    fn mount_table_keeps_unit_order_and_reuses_reserved_storage() {
        let mut mounts = MountTable::try_with_capacity(4).unwrap();
        let capacity = mounts.0.capacity();

        assert_eq!(mounts.insert(9, 90), None);
        assert_eq!(mounts.insert(2, 20), None);
        assert_eq!(mounts.insert(5, 50), None);
        assert_eq!(mounts.keys().copied().collect::<Vec<_>>(), [2, 5, 9]);
        assert_eq!(mounts.get(&5), Some(&50));
        assert!(mounts.contains_key(&9));
        assert_eq!(mounts.insert(5, 55), Some(50));
        assert_eq!(mounts.remove(&2), Some(20));
        assert_eq!(mounts.insert(3, 30), None);

        assert_eq!(mounts.0.capacity(), capacity);
        assert_eq!(mounts.keys().copied().collect::<Vec<_>>(), [3, 5, 9]);
        let entries = (&mounts)
            .into_iter()
            .map(|(unit, identity)| (*unit, *identity))
            .collect::<Vec<_>>();
        assert_eq!(entries, [(3, 30), (5, 55), (9, 90)]);
    }

    #[test]
    fn mount_table_reservation_fails_without_panicking_on_overflow() {
        assert!(MountTable::try_with_capacity(usize::MAX).is_err());
    }
}
