use super::{
    ChildRole, Manager, Phase, WORK_BUDGET,
    activation::Watch,
    automount::Automount,
    child::{MountCommand, MountJob, Process},
};
use crate::autofs;
use rustix::process::Signal;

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
