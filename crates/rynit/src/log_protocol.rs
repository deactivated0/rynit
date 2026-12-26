use crate::{config, ipc};
use std::fmt::Write;
use std::io;

pub const MAX_RECORD_BYTES: usize = 2_560;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub epoch: u64,
    pub seq: u64,
}

impl Cursor {
    pub fn request(self) -> String {
        format!("{} {}", self.epoch, self.seq)
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let (epoch, seq) = text.split_once(' ').ok_or_else(invalid)?;
        Ok(Self {
            epoch: number(epoch)?,
            seq: number(seq)?,
        })
    }
}

pub struct Batch<'a> {
    pub epoch: u64,
    pub available: u64,
    pub lost: u64,
    pub records: &'a str,
}

impl<'a> Batch<'a> {
    pub fn parse(text: &'a str, requested: Cursor) -> io::Result<Self> {
        let (header, records) = text.split_once('\n').ok_or_else(invalid)?;
        let mut fields = header.split('\t');
        let epoch = number(fields.next().ok_or_else(invalid)?)?;
        let available = number(fields.next().ok_or_else(invalid)?)?;
        let lost = number(fields.next().ok_or_else(invalid)?)?;
        if epoch == 0
            || fields.next().is_some()
            || (!records.is_empty() && !records.ends_with('\n'))
        {
            return Err(invalid());
        }
        let from = if epoch == requested.epoch {
            requested.seq
        } else {
            0
        };
        let mut seq = from.checked_add(lost).ok_or_else(invalid)?;
        for line in records.lines() {
            seq = seq.checked_add(1).ok_or_else(invalid)?;
            if Entry::parse(line)?.seq != seq {
                return Err(invalid());
            }
        }
        if seq > available || (records.is_empty() && seq != available) {
            return Err(invalid());
        }
        Ok(Self {
            epoch,
            available,
            lost,
            records,
        })
    }
}

pub struct Entry<'a> {
    pub seq: u64,
    pub monotonic_ms: u64,
    pub timestamp_ms: u128,
    pub priority: &'a str,
    pub unit: &'a str,
    pub message: &'a str,
}

impl<'a> Entry<'a> {
    pub fn parse(line: &'a str) -> io::Result<Self> {
        if line.len() + 1 > MAX_RECORD_BYTES {
            return Err(invalid());
        }
        let mut fields = line.splitn(6, '\t');
        let seq = number(fields.next().ok_or_else(invalid)?)?;
        let monotonic_ms = number(fields.next().ok_or_else(invalid)?)?;
        let timestamp_ms = number(fields.next().ok_or_else(invalid)?)?;
        let priority = fields.next().ok_or_else(invalid)?;
        let unit = fields.next().ok_or_else(invalid)?;
        let message = fields.next().ok_or_else(invalid)?;
        if seq == 0
            || !matches!(priority, "info" | "warning" | "err")
            || !config::valid_name(unit)
            || message.chars().any(|c| c != '\t' && c.is_control())
        {
            return Err(invalid());
        }
        Ok(Self {
            seq,
            monotonic_ms,
            timestamp_ms,
            priority,
            unit,
            message,
        })
    }

    pub fn render(&self, output: &mut String, boot: &str, json: bool) {
        let Self {
            seq,
            monotonic_ms,
            timestamp_ms,
            priority,
            unit,
            message,
        } = self;
        if json {
            let _ = write!(
                output,
                "{{\"seq\":{seq},\"monotonic_ms\":{monotonic_ms},\"timestamp_ms\":{timestamp_ms},\"boot_id\":"
            );
            ipc::json_string(output, boot);
            for (key, value) in [("unit", unit), ("priority", priority), ("message", message)] {
                let _ = write!(output, ",\"{key}\":");
                ipc::json_string(output, value);
            }
            output.push_str("}\n");
        } else {
            let _ = writeln!(
                output,
                "[{monotonic_ms:>8} ms] {unit} {priority}: {message}"
            );
        }
    }
}

fn number<T: std::str::FromStr>(text: &str) -> io::Result<T> {
    text.parse().map_err(|_| invalid())
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid log stream frame")
}
