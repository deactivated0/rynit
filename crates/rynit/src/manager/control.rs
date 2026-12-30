use super::activation::Watch;
use super::{
    Action, ChildRole, Client, Cursor, Goal, Isolation, MAX_CLIENTS, Manager, MountTable, Phase,
    SocketPath, Source,
};
use crate::{config, ipc, logs::Filter, scheduler};
use rustix::event::epoll::{self, EventData, EventFlags as E};
use rustix::fd::{AsRawFd, OwnedFd};
use rustix::io::Errno;
use rustix::net::{self, SocketAddrUnix, SocketFlags};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::time::{Duration, Instant};

const DEPENDENCY_OUTPUT_LIMIT: usize = 55 * 1024;
const DEPENDENCY_LIMIT_MARKER: &str = "… listing limited\n";
const LISTENER_RETRY_NS: u64 = 250_000_000;

pub(super) struct ListenerBackoff {
    retry_ns: u64,
}

impl Default for ListenerBackoff {
    fn default() -> Self {
        Self { retry_ns: u64::MAX }
    }
}

impl ListenerBackoff {
    fn pause(&mut self, epoll: &OwnedFd, listener: &OwnedFd, now_ns: u64) -> io::Result<()> {
        let retry_ns = if self.retry_ns == u64::MAX {
            now_ns.saturating_add(LISTENER_RETRY_NS).min(u64::MAX - 1)
        } else {
            self.retry_ns
        };
        epoll::modify(
            epoll,
            listener,
            EventData::new_u64(super::LISTENER),
            E::empty(),
        )?;
        self.retry_ns = retry_ns;
        Ok(())
    }

    pub(super) fn resume_if_due(
        &mut self,
        epoll: &OwnedFd,
        listener: &OwnedFd,
        now_ns: u64,
    ) -> io::Result<bool> {
        if self.retry_ns == u64::MAX || now_ns < self.retry_ns {
            return Ok(false);
        }
        epoll::modify(epoll, listener, EventData::new_u64(super::LISTENER), E::IN)?;
        self.retry_ns = u64::MAX;
        Ok(true)
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        (self.retry_ns != u64::MAX).then_some(self.retry_ns)
    }

    fn paused(&self) -> bool {
        self.retry_ns != u64::MAX
    }
}

fn accept_needs_backoff(error: Errno) -> bool {
    matches!(
        error,
        Errno::MFILE | Errno::NFILE | Errno::NOMEM | Errno::NOBUFS
    )
}

pub(super) fn bind(user: bool, uid: u32) -> io::Result<(OwnedFd, File, SocketPath)> {
    let dir = ipc::runtime_dir(user)?;
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    let meta = fs::symlink_metadata(&dir)?;
    let allowed = if user { 0 } else { 0o011 };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & (0o077 & !allowed) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe runtime directory",
        ));
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dir.join("lock"))?;
    if !lock.metadata()?.is_file() {
        return Err(io::Error::other("runtime lock is not a regular file"));
    }
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    let path = dir.join("control");
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let fd = ipc::socket(SocketFlags::NONBLOCK)?;
    net::bind(&fd, &SocketAddrUnix::new(&path)?)?;
    let path = SocketPath(path);
    fs::set_permissions(&path.0, fs::Permissions::from_mode(0o600))?;
    net::listen(&fd, MAX_CLIENTS as i32)?;
    Ok((fd, lock, path))
}

const MAX_LOG_WAITERS: usize = 8;

enum Reply {
    Now(u8, String),
    Static(u8, &'static str),
    Pending(usize, Goal),
    WaitForLogs(Cursor),
    Reexec,
}

impl From<String> for Reply {
    fn from(value: String) -> Self {
        Self::Now(0, value)
    }
}

impl Manager {
    fn load_graph(&self) -> io::Result<config::Graph> {
        super::load_graph(
            &self.config_dirs,
            self.uid,
            self.native_fstab,
            self.native_crypttab,
            self.compiled_graph,
        )
    }

    pub(super) fn accept_clients(&mut self) -> io::Result<()> {
        if self.listener_backoff.paused() {
            // A failed daemon-reexec can restore the old manager while the
            // candidate's epoll modification remains visible on the shared
            // epoll instance. Reassert the old pause before returning.
            self.listener_backoff.pause(
                &self.epoll,
                &self.listener,
                self.monotonic_ns_at(Instant::now()),
            )?;
            return Ok(());
        }
        for _ in 0..8 {
            let fd = match net::accept_with(
                &self.listener,
                SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
            ) {
                Ok(fd) => fd,
                Err(Errno::AGAIN) => break,
                Err(Errno::INTR | Errno::CONNABORTED) => continue,
                Err(error) if accept_needs_backoff(error) => {
                    self.listener_backoff.pause(
                        &self.epoll,
                        &self.listener,
                        self.monotonic_ns_at(Instant::now()),
                    )?;
                    break;
                }
                Err(_) => break,
            };
            if !net::sockopt::socket_peercred(&fd).is_ok_and(|peer| peer.uid.as_raw() == self.uid) {
                continue;
            }
            if self.clients.len() + self.log_waiters.len() >= MAX_CLIENTS {
                ipc::respond(fd, 1, "manager IPC is busy\n");
                continue;
            }
            if self.reply_to_ready_query(&fd) {
                continue;
            }
            let deadline_monotonic_ns =
                self.monotonic_ns_at(Instant::now() + Duration::from_secs(2));
            if let Ok(token) = self.add_source(
                Source::Client(Client {
                    fd,
                    deadline_monotonic_ns,
                    goal: None,
                    start_accepted: false,
                }),
                E::IN | E::RDHUP,
            ) {
                self.clients.insert((deadline_monotonic_ns, token));
            }
        }
        Ok(())
    }

    // Only queries that always reply immediately can bypass client
    // registration. Lifecycle operations, re-exec and log followers keep the
    // ordinary epoll path. Peek so deferred and late requests stay queued.
    fn reply_to_ready_query(&mut self, fd: &OwnedFd) -> bool {
        let mut packet = [0; ipc::MAX_REQUEST];
        let Ok((_, length)) = net::recv(
            fd,
            &mut packet[..],
            net::RecvFlags::PEEK | net::RecvFlags::TRUNC,
        ) else {
            return false;
        };
        let Some((command, arg)) = packet
            .get(..length)
            .and_then(|packet| ipc::decode_request(packet).ok().flatten())
        else {
            return false;
        };
        if !matches!(
            command,
            "is-active"
                | "is-failed"
                | "system-state"
                | "logs-fetch"
                | "logs"
                | "logs-json"
                | "logs-err"
                | "logs-err-json"
        ) {
            return false;
        }

        // No other reader shares this socket. The first packet is still
        // queued, and consuming it avoids closing with unread request data.
        let mut consumed = [0; ipc::MAX_REQUEST];
        match ipc::request(fd, &mut consumed) {
            Ok(Some(_)) => match self.handle(command, arg) {
                Reply::Now(code, body) => ipc::respond(fd, code, &body),
                Reply::Static(code, body) => ipc::respond(fd, code, body),
                _ => ipc::respond(fd, 1, "control query could not reply immediately\n"),
            },
            Ok(None) => {}
            Err(error) => ipc::respond(fd, 2, &format!("{error}\n")),
        }
        true
    }

    pub(super) fn client_event(&mut self, token: u64) {
        let Some(Source::Client(mut client)) = self.sources.remove(&token) else {
            return;
        };
        // Pending connections aren't a request stream. Any further data or
        // hangup closes the connection and does not cancel the unit job.
        self.clients.remove(&(client.deadline_monotonic_ns, token));
        if client.goal.is_some() {
            return;
        }
        let mut request = [0; ipc::MAX_REQUEST];
        match ipc::request(&client.fd, &mut request) {
            Ok(Some((command, arg))) => match self.handle(command, arg) {
                Reply::Now(code, body) => ipc::respond(client.fd, code, &body),
                Reply::Static(code, body) => ipc::respond(client.fd, code, body),
                Reply::Reexec => {
                    let client_fd = client.fd.as_raw_fd();
                    self.clients.insert((client.deadline_monotonic_ns, token));
                    self.sources.insert(token, Source::Client(client));
                    if let Err(error) = self.perform_reexec(token, client_fd) {
                        let message = error.to_string();
                        if message.contains("descriptor flags could not be restored")
                            || message.contains("descriptor rollback failed")
                        {
                            self.reexec_fatal = Some(message.clone());
                        }
                        if let Some(Source::Client(client)) = self.remove_source(token) {
                            self.clients.remove(&(client.deadline_monotonic_ns, token));
                            ipc::respond(
                                client.fd,
                                1,
                                &format!("daemon-reexec refused: {message}\n"),
                            );
                        }
                    }
                }
                Reply::WaitForLogs(cursor) => {
                    self.log_waiters.insert(token);
                    self.sources
                        .insert(token, Source::LogWaiter(client.fd, cursor));
                }
                Reply::Pending(id, goal) => {
                    if goal == Goal::Start
                        && self.graph.units[id].kind == config::Kind::Simple
                        && self.states[id].phase == Phase::Active
                    {
                        client.start_accepted = true;
                    }
                    client.goal = Some((id, goal));
                    client.deadline_monotonic_ns = self
                        .monotonic_ns_at(Instant::now() + Duration::from_secs(ipc::JOB_TIMEOUT));
                    self.clients.insert((client.deadline_monotonic_ns, token));
                    self.sources.insert(token, Source::Client(client));
                }
            },
            Ok(None) => {}
            Err(error) => ipc::respond(client.fd, 2, &format!("{error}\n")),
        }
    }

    pub(super) fn accept_start_job(&mut self, id: usize) {
        for &(_, token) in &self.clients {
            if let Some(Source::Client(client)) = self.sources.get_mut(&token)
                && client.goal == Some((id, Goal::Start))
            {
                client.start_accepted = true;
            }
        }
    }

    pub(super) fn complete_jobs(&mut self) {
        if self.clients.is_empty() {
            return;
        }
        let mut complete = [(0, 0, Goal::Start); MAX_CLIENTS];
        let mut used = 0;
        for &(_, token) in &self.clients {
            let Some(Source::Client(client)) = self.sources.get(&token) else {
                continue;
            };
            let Some((id, goal)) = client.goal else {
                continue;
            };
            let state = &self.states[id];
            let code = match goal {
                Goal::Start if client.start_accepted => 0,
                Goal::Start if state.flag(super::SERVICE_CONDITION_SKIPPED) => 0,
                Goal::Start if state.phase == Phase::Active => 0,
                Goal::Start
                    if (state.phase.terminal() || !state.flag(super::SERVICE_DESIRED))
                        && !state.flag(super::SERVICE_RESTART_AFTER_STOP) =>
                {
                    1
                }
                Goal::Stop if state.phase.terminal() => u8::from(state.phase == Phase::Failed),
                Goal::Stop
                    if state.flag(super::SERVICE_DESIRED)
                        && !state.flag(super::SERVICE_RESTART_AFTER_STOP) =>
                {
                    1
                }
                Goal::Reload if let Some((code, _)) = &state.reload_result => *code,
                Goal::Isolate
                    if self.isolation.is_none()
                        && self.target == id
                        && state.phase == Phase::Active =>
                {
                    0
                }
                Goal::Isolate if self.isolation.is_none() && state.phase.terminal() => 1,
                _ => continue,
            };
            complete[used] = (token, code, goal);
            used += 1;
        }
        for &(token, code, goal) in &complete[..used] {
            let Some(Source::Client(client)) = self.remove_source(token) else {
                continue;
            };
            self.clients.remove(&(client.deadline_monotonic_ns, token));
            let message = if code == 0 {
                String::new()
            } else if goal == Goal::Reload {
                client
                    .goal
                    .and_then(|(id, _)| self.states[id].reload_result.as_ref())
                    .map_or_else(
                        || "ExecReload failed\n".into(),
                        |(_, error)| format!("{error}\n"),
                    )
            } else if goal == Goal::Isolate {
                client
                    .goal
                    .and_then(|(id, _)| self.states[id].failure.as_deref())
                    .unwrap_or("target isolation did not complete")
                    .to_owned()
                    + "\n"
            } else {
                let reason = client
                    .goal
                    .and_then(|(id, _)| self.states[id].failure.as_deref())
                    .unwrap_or("unit job cancelled or unit stopped before readiness");
                format!("{reason}\n")
            };
            ipc::respond(client.fd, code, &message);
        }
    }

    pub(super) fn complete_log_waiters(&mut self) {
        let seq = self.logs.cursor.seq;
        if self.notified_log_seq == seq {
            return;
        }
        self.notified_log_seq = seq;
        let mut complete = [0; MAX_LOG_WAITERS];
        let mut used = 0;
        for &token in &self.log_waiters {
            if let Some(Source::LogWaiter(_, cursor)) = self.sources.get(&token)
                && cursor.seq < seq
            {
                complete[used] = token;
                used += 1;
            }
        }
        for &token in &complete[..used] {
            self.log_waiters.remove(&token);
            if let Some(Source::LogWaiter(fd, cursor)) = self.remove_source(token) {
                let batch = self.logs.batch(cursor, |id| &self.graph.units[id].name);
                ipc::respond(fd, 0, &batch);
            }
        }
    }

    pub(super) fn reload(&mut self) -> io::Result<()> {
        if self.shutdown.is_some() {
            return Err(io::Error::other("shutdown in progress"));
        }
        let next = self
            .load_graph()?
            .with_enabled_units(&self.graph.units[self.target].name, &self.boot_wants)?;
        if let Some(name) = &self.boot_config.default_target
            && next.lookup(name).is_none()
        {
            return Err(io::Error::other(
                "reload would remove the configured default target",
            ));
        }
        let mut positions = super::try_vec_with_capacity(self.graph.units.len())?;
        positions.extend(self.graph.units.iter().map(|unit| next.lookup(&unit.name)));
        let target = positions[self.target]
            .ok_or_else(|| io::Error::other("reload would remove the boot target"))?;
        if let Some(job) = &self.isolation {
            let next_keep = scheduler::try_boot_units(&next, job.target)?;
            if job.keep.len() != next.units.len()
                || positions[job.target] != Some(job.target)
                || positions
                    .iter()
                    .enumerate()
                    .any(|(id, &new)| job.keep[id] && new != Some(id))
                || job.keep != next_keep
            {
                return Err(io::Error::other(
                    "reload would invalidate active target isolation",
                ));
            }
        }
        for (old, state) in self.states.iter().enumerate() {
            if state.phase.terminal()
                && state.reload_process.is_none()
                && !self.mounts.contains_key(&old)
            {
                continue;
            }
            let previous = &self.graph.units[old];
            let unchanged = positions[old].is_some_and(|new| {
                let same_edges = |old_edges: &[u16], new_edges: &[u16]| {
                    old_edges
                        .iter()
                        .map(|&id| positions[usize::from(id)])
                        .eq(new_edges.iter().copied().map(usize::from).map(Some))
                };
                *previous == next.units[new]
                    && same_edges(&self.graph.requires[old], &next.requires[new])
                    && same_edges(&self.graph.wants[old], &next.wants[new])
                    && same_edges(&self.graph.prerequisites[old], &next.prerequisites[new])
            });
            if !unchanged {
                return Err(io::Error::other(format!(
                    "stop {} before changing its definition or dependency graph",
                    previous.name
                )));
            }
        }

        let next_unit_count = next.units.len();
        let mut states = super::try_vec_with_capacity(next_unit_count)?;
        states.resize_with(next_unit_count, super::Service::default);
        let dependencies = super::try_vec_with_capacity(next_unit_count)?;

        let mut process_capacity = 0;
        let mut source_capacity = MAX_CLIENTS;
        let mut storage_capacity = 0;
        let mut mount_capacity = 0;
        for unit in &next.units {
            process_capacity += usize::from(unit.kind.is_service() || unit.kind.is_storage_job());
            mount_capacity += usize::from(unit.kind.is_storage_job());
            source_capacity += super::source_capacity_for_unit(
                unit,
                self.async_launch,
                self.system && self.cgroup_root.is_some(),
            );
            storage_capacity += usize::from(
                self.storage_jobs.is_some() && (unit.storage_startup || unit.kind.is_storage_job()),
            );
        }

        // Preflight graph-sized event-loop state before replacing the live
        // graph. Reload can grow a graph beyond its startup size, so its next
        // activation and scheduling burst must not trigger infallible growth.
        self.activation_seen
            .try_reserve(next_unit_count.saturating_sub(self.activation_seen.len()))
            .map_err(io::Error::other)?;
        self.activation_selected
            .try_reserve(next_unit_count.saturating_sub(self.activation_selected.len()))
            .map_err(io::Error::other)?;
        self.loss_stack
            .try_reserve(next_unit_count.saturating_sub(self.loss_stack.len()))
            .map_err(io::Error::other)?;
        self.ready
            .try_reserve(next_unit_count.saturating_sub(self.ready.len()))
            .map_err(io::Error::other)?;
        self.storage_ready
            .try_reserve(storage_capacity.saturating_sub(self.storage_ready.len()))
            .map_err(io::Error::other)?;

        self.pids
            .try_reserve(process_capacity.saturating_sub(self.pids.len()))
            .map_err(io::Error::other)?;
        self.sources
            .try_reserve(source_capacity.saturating_sub(self.sources.len()))
            .map_err(io::Error::other)?;

        let mut mounts = MountTable::try_with_capacity(mount_capacity)?;
        for &(old, identity) in &self.mounts {
            if let Some(new) = positions[old] {
                mounts.insert(new, identity);
            }
        }
        let mut pending_unmounts = BTreeSet::new();
        for &old in &self.pending_unmounts {
            if let Some(new) = positions[old] {
                pending_unmounts.insert(new);
            }
        }

        let masked_units = super::mask_index(&next, &self.boot_config.masked)?;
        self.deadlines.prepare_capacity(next_unit_count)?;
        self.reload_deadlines.prepare_capacity(next_unit_count)?;
        self.deadlines.reset_prepared(next_unit_count);
        self.reload_deadlines.reset_prepared(next_unit_count);
        for (old, mut state) in std::mem::take(&mut self.states).into_iter().enumerate() {
            if let Some(new) = positions[old] {
                state.set_flag(super::SERVICE_QUEUED, false);
                if let Some(deadline) = state.deadline_timestamp() {
                    let _ = self.deadlines.insert(deadline, new);
                }
                if let Some(deadline) = state.reload_deadline_timestamp() {
                    let _ = self.reload_deadlines.insert(deadline, new);
                }
                states[new] = state;
            }
        }
        for (index, _) in self.pids.values_mut() {
            if let Some(new) = positions[*index] {
                *index = new;
            }
        }
        self.mounts = mounts;
        self.pending_unmounts = pending_unmounts;
        self.sources.retain(|_, source| {
            let index = match source {
                Source::Log(reader) => &mut reader.unit,
                Source::Exec(status) => &mut status.unit,
                Source::LogWaiter(..) => return true,
                Source::Notify(_, id) | Source::Cgroup(_, id) | Source::Activation(_, id) => id,
                Source::Client(client) => {
                    let Some((id, _)) = &mut client.goal else {
                        return true;
                    };
                    id
                }
            };
            if let Some(new) = positions[*index] {
                *index = new;
                true
            } else {
                if let Source::Client(client) = source {
                    ipc::respond(&client.fd, 4, "unit removed during configuration reload\n");
                }
                false
            }
        });
        self.clients
            .retain(|(_, token)| self.sources.contains_key(token));
        self.logs.remap(&positions, |id| {
            self.graph.units[id].name.clone().into_boxed_str()
        });
        self.target = target;
        // Replacing the graph invalidates timings and any learned ranks tied
        // to the old definition set, even when a unit keeps its name.
        self.boot_samples = None;
        if self.boot_result.is_none() {
            self.boot_priorities = None;
        }
        self.graph = next;
        self.masked_units = masked_units;
        self.states = states;
        self.dependencies = dependencies;
        self.activation_seen.resize(self.states.len(), false);
        self.activation_seen.fill(false);
        self.activation_selected.clear();
        self.rebuild_dependency_counts();
        self.ready.clear();
        self.storage_ready.clear();
        for id in 0..self.states.len() {
            self.schedule(id);
        }
        Ok(())
    }

    fn handle(&mut self, command: &str, arg: &str) -> Reply {
        let result = match command {
            "system-state" if arg.is_empty() => {
                let ready = self.states[self.target].phase == Phase::Active;
                let (code, state) = if self.shutdown.is_some() {
                    (1, "stopping")
                } else if !ready && self.boot_result.is_none() {
                    (1, "starting")
                } else if !ready || self.states.iter().any(|state| state.phase == Phase::Failed) {
                    (1, "degraded")
                } else {
                    (0, "running")
                };
                return Reply::Now(code, format!("{state}\n"));
            }
            "get-default" if arg.is_empty() => format!(
                "{}\n",
                self.boot_config
                    .default_target
                    .as_deref()
                    .unwrap_or("default.target")
            ),
            "summary" if arg.is_empty() => self.summary(),
            "summary-json" if arg.is_empty() => self.summary_json(),
            "launch-mode" if arg.is_empty() => {
                format!("{}\n", if self.async_launch { "async" } else { "sync" })
            }
            "list" | "list-files" => match arg.parse::<usize>() {
                Ok(cursor) => self.list(cursor, command == "list-files"),
                Err(_) => return Reply::Now(2, "invalid listing cursor\n".into()),
            },
            "list-timers" | "list-sockets" => match arg.parse::<usize>() {
                Ok(cursor) => self.list_activation(cursor, command == "list-sockets"),
                Err(_) => return Reply::Now(2, "invalid activation listing cursor\n".into()),
            },
            "times" => match arg.parse::<usize>() {
                Ok(cursor) => self.times(cursor),
                Err(_) => return Reply::Now(2, "invalid timing cursor\n".into()),
            },
            "graph" => match arg.parse::<usize>() {
                Ok(cursor) => self.graph_page(cursor),
                Err(_) => return Reply::Now(2, "invalid graph cursor\n".into()),
            },
            "logs-fetch" | "logs-wait" => {
                let Ok(cursor) = Cursor::parse(arg) else {
                    return Reply::Now(2, "invalid log cursor\n".into());
                };
                if cursor.epoch == self.logs.cursor.epoch && cursor.seq > self.logs.cursor.seq {
                    return Reply::Now(2, "log cursor is ahead of the manager\n".into());
                }
                if command == "logs-wait" && cursor == self.logs.cursor {
                    if self.log_waiters.len() >= MAX_LOG_WAITERS {
                        return Reply::Now(1, "too many log followers\n".into());
                    }
                    return Reply::WaitForLogs(cursor);
                }
                self.logs.batch(cursor, |id| &self.graph.units[id].name)
            }
            "logs" | "logs-json" | "logs-err" | "logs-err-json" => {
                let (name, after, since) = match parse_logs(arg) {
                    Ok(value) => value,
                    Err(err) => return Reply::Now(2, format!("{err}\n")),
                };
                let id = if name.is_empty() {
                    None
                } else if let Some(id) = self.graph.lookup(name) {
                    Some(id)
                } else {
                    return Reply::Now(4, format!("unit {name} could not be found\n"));
                };
                self.logs.render(
                    Filter {
                        unit: id,
                        after,
                        since,
                        json: command.ends_with("json"),
                        errors: command.contains("err"),
                        limit: 24,
                    },
                    |id| &self.graph.units[id].name,
                )
            }
            "boot-samples" => match arg.parse::<usize>() {
                Ok(cursor) => {
                    return match self.boot_samples_page(cursor) {
                        Ok(body) => Reply::Now(0, body),
                        Err(err) => Reply::Now(1, format!("{err}\n")),
                    };
                }
                Err(_) => return Reply::Now(2, "invalid sample cursor\n".into()),
            },
            "daemon-reload" if arg.is_empty() => {
                return match self.reload() {
                    Ok(()) => Reply::Now(0, String::new()),
                    Err(err) => Reply::Now(1, format!("{err}\n")),
                };
            }
            "daemon-reexec" if arg.is_empty() => {
                if !self.system {
                    return Reply::Now(1, "daemon-reexec requires the system manager\n".into());
                }
                return Reply::Reexec;
            }
            "poweroff" | "reboot" | "halt" if arg.is_empty() => {
                if !self.system {
                    return Reply::Now(1, "power operations require the system manager\n".into());
                }
                let action = match command {
                    "reboot" => Action::Reboot,
                    "halt" => Action::Halt,
                    _ => Action::Poweroff,
                };
                self.begin_shutdown(action);
                String::new()
            }
            "exit" if arg.is_empty() && !self.system => {
                self.begin_shutdown(Action::Exit);
                String::new()
            }
            "status"
            | "show"
            | "show-json"
            | "cat"
            | "dependencies"
            | "is-active"
            | "is-failed"
            | "start"
            | "start-nowait"
            | "stop"
            | "stop-nowait"
            | "restart"
            | "restart-nowait"
            | "reload"
            | "reload-nowait"
            | "reload-or-restart"
            | "reload-or-restart-nowait"
            | "reset-failed"
            | "enable"
            | "disable"
            | "is-enabled"
            | "mask"
            | "unmask"
            | "set-default"
            | "isolate" => {
                if command == "reset-failed" && arg.is_empty() {
                    let failed_count = self
                        .states
                        .iter()
                        .filter(|state| state.phase == Phase::Failed)
                        .count();
                    let mut failed = match super::try_vec_with_capacity(failed_count) {
                        Ok(failed) => failed,
                        Err(error) => {
                            return Reply::Now(1, format!("reset-failed: {error}\n"));
                        }
                    };
                    for (id, state) in self.states.iter().enumerate() {
                        if state.phase == Phase::Failed {
                            failed.push(id);
                        }
                    }
                    for id in failed {
                        self.stop_single(id, true);
                        self.states[id].retries = 0;
                        self.states[id].restarts = 0;
                    }
                    return Reply::Now(0, String::new());
                }
                if !config::valid_name(arg) {
                    return Reply::Now(2, "invalid unit name\n".into());
                }
                let Some(id) = self.graph.lookup(arg) else {
                    return Reply::Now(4, format!("unit {arg} could not be found\n"));
                };
                let phase = self.states[id].phase;
                match command {
                    "status" => {
                        return Reply::Now(
                            if phase == Phase::Active { 0 } else { 3 },
                            self.describe(id),
                        );
                    }
                    "show" | "show-json" => self.properties(id, command == "show-json"),
                    "cat"
                        if self.native_fstab
                            && self.graph.units[id].source
                                == std::path::Path::new(crate::fstab::PATH) =>
                    {
                        crate::fstab::describe(&self.graph.units[id])
                    }
                    "cat"
                        if self.native_crypttab
                            && self.graph.units[id].source
                                == std::path::Path::new(crate::crypttab::PATH) =>
                    {
                        crate::crypttab::describe(&self.graph.units[id])
                    }
                    "cat" => match config::read_owned(&self.graph.units[id].source, self.uid) {
                        Ok(content) => {
                            format!("# {}\n{content}", self.graph.units[id].source.display())
                        }
                        Err(err) => return Reply::Now(1, format!("{err}\n")),
                    },
                    "dependencies" => match self.dependencies(id) {
                        Ok(body) => body,
                        Err(_) => {
                            return Reply::Static(1, "dependency listing could not be allocated\n");
                        }
                    },
                    "is-active" => {
                        return Reply::Static(
                            if phase == Phase::Active { 0 } else { 3 },
                            phase.status_line(),
                        );
                    }
                    "is-failed" => {
                        return Reply::Static(
                            if phase == Phase::Failed { 0 } else { 1 },
                            phase.status_line(),
                        );
                    }
                    "is-enabled" => {
                        let state = self.unit_file_state(arg);
                        return Reply::Now(u8::from(state != "enabled"), format!("{state}\n"));
                    }
                    "enable" | "disable" | "mask" | "unmask" | "set-default" => {
                        return match self.configure_boot(command, id) {
                            Ok(()) => Reply::Now(0, String::new()),
                            Err(err) => Reply::Now(1, format!("{err}\n")),
                        };
                    }
                    "isolate" => {
                        if self.graph.units[id].kind != config::Kind::Target {
                            return Reply::Now(1, "isolate requires a target unit\n".into());
                        }
                        if self.boot_config.masked.contains(arg) {
                            return Reply::Now(1, "target is masked\n".into());
                        }
                        if self.isolation.is_some() {
                            return Reply::Now(
                                1,
                                "another target isolation is in progress\n".into(),
                            );
                        }
                        let keep = match scheduler::try_boot_units(&self.graph, id) {
                            Ok(keep) => keep,
                            Err(error) => return Reply::Now(1, format!("{error}\n")),
                        };
                        let pending = self
                            .states
                            .iter()
                            .zip(&keep)
                            .filter(|(state, keep)| !**keep && !state.phase.terminal())
                            .count();
                        self.isolation = Some(Isolation {
                            target: id,
                            keep,
                            pending,
                        });
                        for index in (0..self.graph.topo.len()).rev() {
                            let unit = usize::from(self.graph.topo[index]);
                            if self.isolation.as_ref().is_some_and(|job| !job.keep[unit])
                                && !self.states[unit].phase.terminal()
                            {
                                self.states[unit]
                                    .set_flag(super::SERVICE_RESTART_AFTER_STOP, false);
                                self.stop_single(unit, true);
                            }
                        }
                        self.advance_isolation();
                        if self.isolation.is_none() && self.states[id].phase == Phase::Active {
                            return Reply::Now(0, String::new());
                        }
                        return Reply::Pending(id, Goal::Isolate);
                    }
                    "reset-failed" => {
                        if phase == Phase::Failed {
                            self.stop_single(id, true);
                            self.states[id].retries = 0;
                            self.states[id].restarts = 0;
                        }
                        String::new()
                    }
                    _ => {
                        if self.shutdown.is_some() {
                            return Reply::Now(1, "shutdown in progress\n".into());
                        }
                        let operation = command.trim_end_matches("-nowait");
                        let operation = if operation == "reload-or-restart" {
                            match phase {
                                Phase::Active
                                    if !self.graph.units[id].reload_command.is_empty() =>
                                {
                                    "reload"
                                }
                                Phase::Active => "restart",
                                _ => "start",
                            }
                        } else {
                            operation
                        };
                        if matches!(operation, "start" | "restart")
                            && self.boot_config.masked.contains(arg)
                        {
                            return Reply::Now(1, "unit is masked\n".into());
                        }
                        match operation {
                            "reload" if self.graph.units[id].kind.is_service() => {
                                if phase != Phase::Active {
                                    return Reply::Now(1, "unit is not active\n".into());
                                }
                                if !self.graph.units[id].reload_command.is_empty() {
                                    if self.states[id].reload_process.is_some() {
                                        return Reply::Now(1, "reload is already running\n".into());
                                    }
                                    let process = match self.spawn_reload(id) {
                                        Ok(process) => process,
                                        Err(error) => {
                                            return Reply::Now(
                                                1,
                                                format!(
                                                    "reload command failed to start: {error}\n"
                                                ),
                                            );
                                        }
                                    };
                                    let pid = process.pid;
                                    let deadline = Instant::now()
                                        + Duration::from_millis(self.graph.units[id].start_ms);
                                    self.pids.insert(pid, (id, ChildRole::Reload));
                                    self.states[id].reload_result = None;
                                    let deadline_ns = self.monotonic_ns_at(deadline);
                                    self.states[id]
                                        .set_reload_deadline_timestamp(Some(deadline_ns));
                                    let _ = self.reload_deadlines.insert(deadline_ns, id);
                                    self.states[id].reload_process = Some(Box::new(process));
                                    if command.ends_with("-nowait") {
                                        return Reply::Now(0, String::new());
                                    }
                                    return Reply::Pending(id, Goal::Reload);
                                }
                                let Some(process) = self.states[id].process.as_ref() else {
                                    return Reply::Now(
                                        1,
                                        "active unit has no reloadable main process\n".into(),
                                    );
                                };
                                return match process.signal_main(rustix::process::Signal::HUP) {
                                    Ok(()) => Reply::Now(0, String::new()),
                                    Err(error) => {
                                        Reply::Now(1, format!("reload signal failed: {error}\n"))
                                    }
                                };
                            }
                            "reload" => {
                                return Reply::Now(
                                    1,
                                    "reload is available for service units only\n".into(),
                                );
                            }
                            "start" => {
                                if self
                                    .isolation
                                    .as_ref()
                                    .is_some_and(|isolation| !isolation.keep[id])
                                {
                                    return Reply::Now(
                                        1,
                                        "unit is outside the target being isolated\n".into(),
                                    );
                                }
                                if matches!(phase, Phase::Stopping | Phase::Cleaning) {
                                    return Reply::Now(
                                        1,
                                        "unit is stopping; try again after it has stopped\n".into(),
                                    );
                                }
                                self.activate(id);
                            }
                            "stop" => {
                                self.states[id].set_flag(super::SERVICE_RESTART_AFTER_STOP, false);
                                self.propagate_loss(id);
                                self.stop_single(id, true);
                            }
                            "restart" => {
                                if self
                                    .isolation
                                    .as_ref()
                                    .is_some_and(|isolation| !isolation.keep[id])
                                {
                                    return Reply::Now(
                                        1,
                                        "unit is outside the target being isolated\n".into(),
                                    );
                                }
                                if phase == Phase::Cleaning {
                                    return Reply::Now(1, "unit cgroup is still draining\n".into());
                                }
                                let restart_after_stop = self.states[id].process.is_some()
                                    || phase == Phase::Stopping
                                    || (phase == Phase::Active
                                        && (!self.graph.units[id].stop_command.is_empty()
                                            || !self.graph.units[id].stop_post.is_empty()))
                                    || (self.graph.units[id].kind == config::Kind::Socket
                                        && (self.socket_child_running(id)
                                            || phase == Phase::Stopping))
                                    || self.mounts.contains_key(&id);
                                self.states[id].set_flag(
                                    super::SERVICE_RESTART_AFTER_STOP,
                                    restart_after_stop,
                                );
                                self.stop_single(id, true);
                                if !self.states[id].flag(super::SERVICE_RESTART_AFTER_STOP) {
                                    self.activate(id);
                                }
                            }
                            _ => return Reply::Now(2, "unsupported operation\n".into()),
                        }
                        if command.ends_with("-nowait") {
                            String::new()
                        } else {
                            return Reply::Pending(
                                id,
                                if operation == "stop" {
                                    Goal::Stop
                                } else {
                                    Goal::Start
                                },
                            );
                        }
                    }
                }
            }
            _ => return Reply::Now(2, format!("unsupported command or arguments: {command}\n")),
        };
        result.into()
    }

    fn configure_boot(&mut self, operation: &str, id: usize) -> io::Result<()> {
        if self.shutdown.is_some() {
            return Err(io::Error::other(
                "boot settings unavailable during shutdown",
            ));
        }
        let name = &self.graph.units[id].name;
        let mut next = self.boot_config.clone();
        match operation {
            "enable" if !next.masked.contains(name) => {
                next.enabled.insert(name.clone());
            }
            "enable" => return Err(io::Error::other("unit is masked")),
            "disable" => {
                next.enabled.remove(name);
            }
            "mask"
                if id != self.target
                    && name != next.default_target.as_deref().unwrap_or("default.target") =>
            {
                next.masked.insert(name.clone());
            }
            "mask" => {
                return Err(io::Error::other(
                    "cannot mask a current or default boot target",
                ));
            }
            "unmask" => {
                next.masked.remove(name);
            }
            "set-default" if name.ends_with(".target") && !next.masked.contains(name) => {
                next.default_target = Some(name.clone())
            }
            _ => {
                return Err(io::Error::other(
                    "default boot unit must be an unmasked target",
                ));
            }
        }
        if matches!(operation, "enable" | "set-default") {
            let list = super::try_clone_strings(next.enabled.iter())?;
            let target = if operation == "set-default" || self.system {
                next.default_target.as_deref().unwrap_or("default.target")
            } else {
                &self.graph.units[self.target].name
            };
            self.load_graph()?.with_enabled_units(target, &list)?;
        }
        next.save(self.system, self.uid)?;
        self.boot_config = next;
        match operation {
            "mask" => self.set_masked(id, true),
            "unmask" => self.set_masked(id, false),
            _ => {}
        }
        if operation == "unmask" && self.states[id].phase == Phase::Inactive {
            self.service_socket_phase(id, Phase::Inactive);
        }
        Ok(())
    }

    fn summary(&self) -> String {
        let (policy, estimates) = self.schedule_policy();
        format!(
            "Default target: {} ({})\nManager initialization: {} ms\nScheduling: {} ({} estimates)\nUnits: {}  Running processes: {}  Cgroups: {}\n",
            self.graph.units[self.target].name,
            self.states[self.target].phase.name(),
            self.init_ms,
            policy.name(),
            estimates,
            self.states.len(),
            self.pids
                .values()
                .filter(|(_, role)| *role == ChildRole::Main)
                .count(),
            if self.cgroup_root.is_some() {
                "v2"
            } else {
                "unavailable"
            }
        )
    }

    fn summary_json(&self) -> String {
        let (policy, estimates) = self.schedule_policy();
        let target = &self.graph.units[self.target].name;
        let active_state = self.states[self.target].phase.name();
        let failed_units = self
            .states
            .iter()
            .filter(|state| state.phase == Phase::Failed)
            .count();
        let system_state = if self.shutdown.is_some() {
            "stopping"
        } else if active_state != "active" && self.boot_result.is_none() {
            "starting"
        } else if active_state != "active" || failed_units > 0 {
            "degraded"
        } else {
            "running"
        };
        let cgroup_mode = if self.cgroup_root.is_some() {
            "v2"
        } else {
            "unavailable"
        };
        let running_processes = self.pids.len();
        let mut out = String::with_capacity(target.len() + 192);
        out.push('{');
        for (key, value) in [
            ("default_target", target.as_str()),
            ("active_state", active_state),
            ("system_state", system_state),
            ("scheduling_policy", policy.name()),
            ("cgroup_mode", cgroup_mode),
        ] {
            if out.len() > 1 {
                out.push(',');
            }
            out.push('"');
            out.push_str(key);
            out.push_str("\":");
            ipc::json_string(&mut out, value);
        }
        for (key, value) in [
            ("manager_initialization_ms", self.init_ms),
            ("trained_estimates", estimates as u64),
            ("unit_count", self.states.len() as u64),
            ("running_process_count", running_processes as u64),
            ("failed_unit_count", failed_units as u64),
        ] {
            if out.len() > 1 {
                out.push(',');
            }
            let _ = write!(out, "\"{key}\":{value}");
        }
        out.push_str("}\n");
        out
    }

    fn unit_file_state(&self, unit: &str) -> &'static str {
        if self.boot_config.masked.contains(unit) {
            "masked"
        } else if self.boot_config.enabled.contains(unit) {
            "enabled"
        } else {
            "disabled"
        }
    }

    fn list(&self, cursor: usize, files: bool) -> String {
        let mut out = String::new();
        for (id, unit) in self.graph.units.iter().enumerate().skip(cursor).take(96) {
            let _ = writeln!(
                out,
                "{}\t{}\t{}",
                unit.name,
                if files {
                    self.unit_file_state(&unit.name)
                } else {
                    self.states[id].phase.name()
                },
                unit.description
            );
        }
        out
    }

    fn list_activation(&self, cursor: usize, sockets: bool) -> String {
        let end = cursor.saturating_add(96).min(self.graph.units.len());
        let next = if end == self.graph.units.len() {
            0
        } else {
            end
        };
        let mut out = format!("{next}\n");
        let kind = if sockets {
            config::Kind::Socket
        } else {
            config::Kind::Timer
        };
        for id in cursor..end {
            let unit = &self.graph.units[id];
            if unit.kind != kind {
                continue;
            }
            let target = unit
                .activation
                .as_ref()
                .map_or("", |watch| watch.unit.as_str());
            let detail = if sockets {
                self.socket_description(id).unwrap_or_default()
            } else {
                self.timer_remaining(id)
                    .map_or("-".into(), |time| time.to_string())
            };
            let _ = writeln!(
                out,
                "{}\t{}\t{target}\t{detail}",
                unit.name,
                self.states[id].phase.name()
            );
        }
        out
    }

    fn timer_remaining(&self, id: usize) -> Option<u64> {
        let token = self.states[id].watch?;
        let Some(Source::Activation(watch, _)) = self.sources.get(&token.get()) else {
            return None;
        };
        match watch.as_ref() {
            Watch::Timer(timer) => timer.remaining_ms(),
            Watch::Path(_) | Watch::Socket(_) | Watch::Automount(_) => None,
        }
    }

    fn describe(&self, id: usize) -> String {
        let unit = &self.graph.units[id];
        let mut status = format!(
            "{} — {}\n     Loaded: {}\n     Active: {}\n",
            unit.name,
            unit.description,
            unit.source.display(),
            self.states[id].phase.name()
        );
        status.push_str(&self.properties(id, false));
        status.push_str(&self.logs.render(
            Filter {
                unit: Some(id),
                after: 0,
                since: 0,
                json: false,
                errors: false,
                limit: 8,
            },
            |id| &self.graph.units[id].name,
        ));
        status
    }

    fn properties(&self, id: usize, json: bool) -> String {
        let unit = &self.graph.units[id];
        let state = &self.states[id];
        let group = state
            .process
            .as_ref()
            .and_then(|child| child.group.as_ref())
            .or_else(|| state.cleanup.as_ref().map(|clean| &clean.group));
        let small_file =
            |name| group.and_then(|group| fs::read_to_string(group.path.join(name)).ok());
        let usage = small_file("cpu.stat").and_then(|entries| {
            entries
                .lines()
                .find_map(|line| line.strip_prefix("usage_usec ")?.parse::<u64>().ok())
        });
        let memory =
            small_file("memory.current").and_then(|value| value.trim().parse::<u64>().ok());
        let tasks = small_file("pids.current").and_then(|value| value.trim().parse::<u64>().ok());
        let pid = state
            .process
            .as_ref()
            .map_or(0, |process| process.pid.as_raw_pid());
        let duration = state
            .ready_at_ms()
            .zip(state.start_at_ms())
            .map(|(end, start)| end.saturating_sub(start));
        let mut out = String::new();
        let listen = self.socket_description(id);
        let mount = unit.mount.as_deref();
        let automount = unit.automount_spec();
        let strings = [
            ("Id", unit.name.as_str()),
            ("Description", unit.description.as_str()),
            ("LoadState", "loaded"),
            ("UnitFileState", self.unit_file_state(&unit.name)),
            ("Delegate", if unit.delegate { "yes" } else { "no" }),
            ("ActiveState", state.phase.name()),
            ("FragmentPath", unit.source.to_str().unwrap_or("")),
            (
                "ControlGroup",
                group.and_then(|group| group.path.to_str()).unwrap_or(""),
            ),
            ("Result", state.failure.as_deref().unwrap_or("")),
            (
                "Triggers",
                unit.activation
                    .as_ref()
                    .map_or("", |watch| watch.unit.as_str()),
            ),
            ("Listen", listen.as_deref().unwrap_or("")),
            ("What", mount.map_or("", |spec| spec.what.as_str())),
            (
                "Where",
                mount
                    .map(|spec| spec.where_.as_path())
                    .or_else(|| automount.map(|spec| spec.path.as_path()))
                    .and_then(|path| path.to_str())
                    .unwrap_or(""),
            ),
            (
                "Type",
                mount
                    .map(|spec| spec.filesystem.as_str())
                    .or_else(|| unit.kind.service_type())
                    .unwrap_or(""),
            ),
            (
                "PIDFile",
                unit.pid_file
                    .as_deref()
                    .and_then(|path| path.to_str())
                    .unwrap_or(""),
            ),
        ];
        let numbers = [
            ("MainPID", Some(pid as u64)),
            ("StartupMS", duration),
            ("ObservedRuntimeUSec", state.observed_runtime_us()),
            ("NRestarts", Some(state.restarts.into())),
            ("CPUUsageUSec", usage),
            ("MemoryCurrent", memory),
            ("TasksCurrent", tasks),
            ("NextTriggerMS", self.timer_remaining(id)),
            (
                "MountID",
                self.mounts
                    .get(&id)
                    .filter(|_| unit.swap.is_none() && unit.crypt.is_none())
                    .and_then(|&identity| u64::try_from(identity).ok()),
            ),
            (
                "MappingActive",
                unit.crypt
                    .as_ref()
                    .map(|_| u64::from(self.mounts.contains_key(&id))),
            ),
            (
                "SwapActive",
                unit.swap
                    .as_ref()
                    .map(|_| u64::from(self.mounts.contains_key(&id))),
            ),
            (
                "TimeoutIdleUSec",
                automount.map(|spec| spec.idle_secs * 1_000_000),
            ),
        ];
        if json {
            out.push('{');
            for (key, value) in strings {
                let _ = write!(out, "\"{key}\":");
                ipc::json_string(&mut out, value);
                out.push(',');
            }
            for (key, value) in numbers {
                let _ = write!(
                    out,
                    "\"{key}\":{},",
                    value.map_or("null".into(), |value| value.to_string())
                );
            }
            let _ = writeln!(out, "\"Ready\":{}}}", state.phase == Phase::Active);
        } else {
            for (key, value) in strings {
                let _ = writeln!(out, "{key}={value}");
            }
            for (key, value) in numbers {
                let _ = writeln!(
                    out,
                    "{key}={}",
                    value.map_or("n/a".into(), |value| value.to_string())
                );
            }
            let _ = writeln!(
                out,
                "Ready={}",
                if state.phase == Phase::Active {
                    "yes"
                } else {
                    "no"
                }
            );
            if let Some(members) = group.and_then(|group| group.processes().ok()) {
                let _ = write!(out, "Processes=");
                for pid in members.into_iter().take(32) {
                    let _ = write!(out, "{pid} ");
                }
                out.push('\n');
            }
        }
        out
    }

    fn dependencies(&self, root: usize) -> io::Result<String> {
        let mut out = String::new();
        let mut queued = super::try_vec_with_capacity(self.states.len())?;
        queued.resize(self.states.len(), false);
        queued[root] = true;
        let mut todo = super::try_vec_with_capacity(self.states.len())?;
        todo.push((root, 0));
        while let Some((id, depth)) = todo.pop() {
            let row_start = out.len();
            let name = &self.graph.units[id].name;
            let state = self.states[id].phase.name();
            let indent: usize = depth * 2;
            let row_bytes = indent
                .saturating_add(name.len())
                .saturating_add(state.len())
                .saturating_add(4);
            out.try_reserve(row_bytes).map_err(io::Error::other)?;
            let _ = writeln!(out, "{:indent$}{} ({})", "", name, state, indent = indent);
            if out.len().saturating_add(DEPENDENCY_LIMIT_MARKER.len()) > DEPENDENCY_OUTPUT_LIMIT {
                out.truncate(row_start);
                out.push_str(DEPENDENCY_LIMIT_MARKER);
                break;
            }
            for &dep in self.graph.requires[id]
                .iter()
                .chain(&self.graph.wants[id])
                .rev()
            {
                let dep = usize::from(dep);
                if !queued[dep] {
                    queued[dep] = true;
                    todo.push((dep, (depth + 1).min(16)));
                }
            }
        }
        Ok(out)
    }

    fn boot_samples_page(&self, cursor: usize) -> io::Result<String> {
        if self.boot_result != Some(true) {
            return Err(io::Error::other("boot target has not reached readiness"));
        }
        let samples = self.boot_samples.as_ref().ok_or_else(|| {
            io::Error::other(
                "boot samples unavailable; start with learning enabled before reloading",
            )
        })?;
        if cursor > self.graph.units.len() {
            return Err(io::Error::other("invalid sample cursor"));
        }
        let end = cursor
            .saturating_add(scheduler::PAGE)
            .min(self.graph.units.len());
        let next = if end < self.graph.units.len() { end } else { 0 };
        let context = &self.schedule_context;
        let mut out = format!(
            "{}\t{}\t{}\t{}\t{next}",
            self.logs.cursor.epoch, context.target, context.cpus, context.jobs
        );
        if let Some(cap) = context.storage_jobs {
            let _ = write!(out, "\t{cap}");
        }
        out.push('\n');
        for id in cursor..end {
            let duration = samples.durations[id];
            if duration != 0 {
                let unit = &self.graph.units[id];
                let _ = writeln!(
                    out,
                    "{}\t{:016x}\t{duration}",
                    unit.name,
                    scheduler::fingerprint(unit)
                );
            }
        }
        Ok(out)
    }

    fn times(&self, cursor: usize) -> String {
        let mut out = String::new();
        if cursor == 0 {
            let boot_end = self.states[self.target]
                .ready_at_ms()
                .map_or("-".into(), |ms| ms.to_string());
            let _ = writeln!(
                out,
                "@\t{}\t{boot_end}\t{}\t{}",
                self.init_ms,
                self.graph.units[self.target].name,
                std::process::id()
            );
        }
        for (id, unit) in self.graph.units.iter().enumerate().skip(cursor).take(96) {
            let state = &self.states[id];
            let start = state.start_at_ms().map_or("-".into(), |ms| ms.to_string());
            let end = state.ready_at_ms().map_or("-".into(), |ms| ms.to_string());
            let runtime = state
                .observed_runtime_us()
                .map_or_else(|| "-".into(), |value| value.to_string());
            let _ = writeln!(
                out,
                "{}\t{start}\t{end}\t{}\t{runtime}",
                unit.name,
                state.phase.name()
            );
        }
        out
    }

    fn graph_page(&self, cursor: usize) -> String {
        let mut out = String::new();
        // One complete adjacency row fits even at the largest supported degree.
        for (id, unit) in self.graph.units.iter().enumerate().skip(cursor).take(1) {
            let _ = write!(out, "{}", unit.name);
            for &dep in &self.graph.prerequisites[id] {
                let _ = write!(out, "\t{}", self.graph.units[usize::from(dep)].name);
            }
            out.push('\n');
        }
        out
    }
}

fn parse_logs(arg: &str) -> io::Result<(&str, u64, u128)> {
    let mut fields = arg.split(' ');
    let name = fields.next().unwrap_or_default();
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid log filter");
    let after = fields
        .next()
        .unwrap_or("0")
        .parse()
        .map_err(|_| invalid())?;
    let since = fields
        .next()
        .unwrap_or("0")
        .parse()
        .map_err(|_| invalid())?;
    if fields.next().is_some() {
        return Err(invalid());
    }
    Ok((name, after, since))
}

#[cfg(test)]
mod tests {
    use super::{LISTENER_RETRY_NS, ListenerBackoff, accept_needs_backoff};
    use rustix::buffer::spare_capacity;
    use rustix::event::epoll::{self, EventData, EventFlags};
    use rustix::io::Errno;
    use rustix::pipe::pipe;
    use rustix::time::Timespec;

    #[test]
    fn accept_resource_exhaustion_uses_backoff() {
        for error in [Errno::MFILE, Errno::NFILE, Errno::NOMEM, Errno::NOBUFS] {
            assert!(accept_needs_backoff(error), "{error}");
        }
        for error in [Errno::AGAIN, Errno::INTR, Errno::CONNABORTED] {
            assert!(!accept_needs_backoff(error), "{error}");
        }
    }

    #[test]
    fn listener_backoff_suppresses_readiness_until_retry_deadline() {
        const TOKEN: u64 = super::super::LISTENER;
        let (reader, writer) = pipe().unwrap();
        let epoll = epoll::create(epoll::CreateFlags::CLOEXEC).unwrap();
        epoll::add(&epoll, &reader, EventData::new_u64(TOKEN), EventFlags::IN).unwrap();
        let mut backoff = ListenerBackoff::default();
        let now_ns = 10;
        let retry_ns = now_ns + LISTENER_RETRY_NS;
        backoff.pause(&epoll, &reader, now_ns).unwrap();
        assert_eq!(backoff.deadline(), Some(retry_ns));
        epoll::modify(&epoll, &reader, EventData::new_u64(TOKEN), EventFlags::IN).unwrap();
        backoff.pause(&epoll, &reader, now_ns + 1).unwrap();
        assert_eq!(backoff.deadline(), Some(retry_ns));

        rustix::io::write(&writer, b"ready").unwrap();
        let immediate = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let mut events: Vec<epoll::Event> = Vec::with_capacity(1);
        assert_eq!(
            epoll::wait(&epoll, spare_capacity(&mut events), Some(&immediate)).unwrap(),
            0
        );
        assert!(
            !backoff
                .resume_if_due(&epoll, &reader, retry_ns - 1)
                .unwrap()
        );
        assert_eq!(
            epoll::wait(&epoll, spare_capacity(&mut events), Some(&immediate)).unwrap(),
            0
        );
        assert!(backoff.resume_if_due(&epoll, &reader, retry_ns).unwrap());
        assert_eq!(backoff.deadline(), None);
        assert_eq!(
            epoll::wait(&epoll, spare_capacity(&mut events), Some(&immediate)).unwrap(),
            1
        );
        assert_eq!(events[0].data.u64(), TOKEN);
    }
}
