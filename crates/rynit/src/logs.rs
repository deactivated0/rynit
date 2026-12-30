use crate::ipc::{MAX_RESPONSE, json_string};
use crate::log_protocol::Cursor;
use std::collections::VecDeque;
use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_RECORDS: usize = 96;
pub const MAX_LINE: usize = 768;
pub const MAX_REMOVED_UNIT_NAME: usize = 4096;

enum UnitName {
    Live(usize),
    Removed(Box<str>),
}

struct Record {
    at_ms: u64,
    wall_ms: u128,
    seq: u64,
    unit: UnitName,
    level: &'static str,
    text: String,
}

pub struct Logs {
    ring: VecDeque<Record>,
    pub cursor: Cursor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapshotUnit {
    Live(u32),
    Removed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotRecord {
    pub at_ms: u64,
    pub wall_ms: u128,
    pub seq: u64,
    pub unit: SnapshotUnit,
    /// `0` info, `1` err, `2` warning.
    pub level: u8,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogsSnapshot {
    pub cursor: Cursor,
    pub records: Vec<SnapshotRecord>,
}

pub struct Filter {
    pub unit: Option<usize>,
    pub after: u64,
    pub since: u128,
    pub json: bool,
    pub errors: bool,
    pub limit: usize,
}

impl Logs {
    pub fn new() -> Self {
        Self {
            ring: VecDeque::new(),
            cursor: Cursor {
                epoch: monotonic_epoch(),
                seq: 0,
            },
        }
    }

    pub fn push(&mut self, at_ms: u64, unit: usize, level: &'static str, bytes: &[u8]) {
        self.push_with_wall_ms(at_ms, wall_clock_ms(), unit, level, bytes);
    }

    pub(crate) fn push_with_wall_ms(
        &mut self,
        at_ms: u64,
        wall_ms: u128,
        unit: usize,
        level: &'static str,
        bytes: &[u8],
    ) {
        if self.ring.capacity() < MAX_RECORDS
            && self
                .ring
                .try_reserve_exact(MAX_RECORDS.saturating_sub(self.ring.len()))
                .is_err()
        {
            return;
        }
        let raw = &bytes[..bytes.len().min(MAX_LINE)];
        if let Ok(valid) = std::str::from_utf8(raw) {
            self.push_decoded(at_ms, wall_ms, unit, level, valid);
            return;
        }
        let mut scratch = [0; MAX_LINE];
        let decoded = {
            let len = decode_lossy_prefix(raw, &mut scratch);
            // Every byte in the scratch buffer is copied from valid UTF-8 or
            // encoded from a Rust char, so this conversion cannot fail.
            let Ok(valid) = std::str::from_utf8(&scratch[..len]) else {
                return;
            };
            valid
        };
        self.push_decoded(at_ms, wall_ms, unit, level, decoded);
    }

    fn push_decoded(
        &mut self,
        at_ms: u64,
        wall_ms: u128,
        unit: usize,
        level: &'static str,
        decoded: &str,
    ) {
        let mut end = decoded.len().min(MAX_LINE);
        if end < decoded.len() {
            while !decoded.is_char_boundary(end) {
                end -= 1;
            }
        }

        let full = self.ring.len() == MAX_RECORDS;
        // Complete every fallible allocation before evicting a saved record.
        let mut text = if full {
            let Some(record) = self.ring.front_mut() else {
                return;
            };
            if record.text.capacity() < end
                && record
                    .text
                    .try_reserve_exact(end.saturating_sub(record.text.len()))
                    .is_err()
            {
                return;
            }
            let Some(record) = self.ring.pop_front() else {
                return;
            };
            record.text
        } else {
            let mut text = String::new();
            if text.try_reserve_exact(end).is_err() {
                return;
            }
            text
        };
        text.clear();
        append_sanitized(&mut text, &decoded[..end]);
        self.advance_cursor();
        self.ring.push_back(Record {
            at_ms,
            wall_ms,
            seq: self.cursor.seq,
            unit: UnitName::Live(unit),
            level,
            text,
        });
    }

    fn advance_cursor(&mut self) {
        self.cursor.seq = match self.cursor.seq.checked_add(1) {
            Some(seq) => seq,
            None => {
                self.ring.clear();
                self.cursor.epoch = next_epoch(self.cursor.epoch);
                1
            }
        };
    }

    pub fn snapshot(&self) -> std::io::Result<LogsSnapshot> {
        let mut records = Vec::new();
        records
            .try_reserve_exact(self.ring.len())
            .map_err(std::io::Error::other)?;
        for record in &self.ring {
            let unit =
                match &record.unit {
                    UnitName::Live(id) => SnapshotUnit::Live(u32::try_from(*id).map_err(|_| {
                        std::io::Error::other("live log unit exceeds snapshot range")
                    })?),
                    UnitName::Removed(name) => SnapshotUnit::Removed(try_clone_string(name)?),
                };
            let level = match record.level {
                "info" => 0,
                "err" => 1,
                "warning" => 2,
                _ => return Err(std::io::Error::other("unknown log severity")),
            };
            records.push(SnapshotRecord {
                at_ms: record.at_ms,
                wall_ms: record.wall_ms,
                seq: record.seq,
                unit,
                level,
                text: try_clone_string(&record.text)?,
            });
        }
        let snapshot = LogsSnapshot {
            cursor: self.cursor,
            records,
        };
        snapshot.validate(usize::MAX)?;
        Ok(snapshot)
    }

    pub fn from_snapshot(snapshot: LogsSnapshot, unit_count: usize) -> std::io::Result<Self> {
        snapshot.validate(unit_count)?;
        let mut ring = VecDeque::new();
        ring.try_reserve(snapshot.records.len())
            .map_err(std::io::Error::other)?;
        for record in snapshot.records {
            let unit = match record.unit {
                SnapshotUnit::Live(id) => UnitName::Live(usize::try_from(id).map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "live log snapshot unit is out of bounds",
                    )
                })?),
                SnapshotUnit::Removed(name) => UnitName::Removed(name.into_boxed_str()),
            };
            let level = match record.level {
                0 => "info",
                1 => "err",
                2 => "warning",
                _ => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "log snapshot severity is out of bounds",
                    ));
                }
            };
            ring.push_back(Record {
                at_ms: record.at_ms,
                wall_ms: record.wall_ms,
                seq: record.seq,
                unit,
                level,
                text: record.text,
            });
        }
        Ok(Self {
            ring,
            cursor: snapshot.cursor,
        })
    }

    pub fn remap(&mut self, positions: &[Option<usize>], lookup: impl Fn(usize) -> Box<str>) {
        for record in &mut self.ring {
            if let UnitName::Live(old) = record.unit {
                record.unit =
                    positions[old].map_or_else(|| UnitName::Removed(lookup(old)), UnitName::Live);
            }
        }
    }

    pub fn batch<'a>(&self, requested: Cursor, name: impl Fn(usize) -> &'a str) -> String {
        let after = if requested.epoch == self.cursor.epoch {
            requested.seq
        } else {
            0
        };
        let lost = self.ring.front().map_or(0, |record| {
            record.seq.saturating_sub(1).saturating_sub(after)
        });
        let mut result = format!("{}\t{}\t{lost}\n", self.cursor.epoch, self.cursor.seq);
        for record in self.ring.iter().filter(|record| record.seq > after) {
            let unit = match &record.unit {
                UnitName::Live(id) => name(*id),
                UnitName::Removed(unit) => unit,
            };
            if result.len() + unit.len() + record.text.len() + 96 > MAX_RESPONSE {
                break;
            }
            let _ = writeln!(
                result,
                "{}\t{}\t{}\t{}\t{}\t{}",
                record.seq, record.at_ms, record.wall_ms, record.level, unit, record.text
            );
        }
        result
    }

    pub fn render<'a>(&self, filter: Filter, name: impl Fn(usize) -> &'a str) -> String {
        let Filter {
            unit,
            after,
            since,
            json,
            errors,
            limit,
        } = filter;
        let mut out = String::new();
        let matches = |record: &&Record| {
            unit.is_none_or(|id| matches!(record.unit, UnitName::Live(unit) if unit == id))
                && record.seq > after
                && record.wall_ms >= since
                && (!errors || record.level == "err")
        };
        let total = self.ring.iter().filter(matches).count();
        for record in self
            .ring
            .iter()
            .filter(matches)
            .skip(total.saturating_sub(limit))
        {
            if out.len() > 44 * 1024 {
                break;
            }
            let unit = match &record.unit {
                UnitName::Live(id) => name(*id),
                UnitName::Removed(unit) => unit,
            };
            if json {
                let _ = write!(
                    out,
                    "{{\"seq\":{},\"monotonic_ms\":{},\"timestamp_ms\":{},\"unit\":",
                    record.seq, record.at_ms, record.wall_ms
                );
                json_string(&mut out, unit);
                out.push_str(",\"priority\":");
                json_string(&mut out, record.level);
                out.push_str(",\"message\":");
                json_string(&mut out, &record.text);
                out.push_str("}\n");
            } else {
                let _ = writeln!(
                    out,
                    "[{:>8} ms] {unit} {}: {}",
                    record.at_ms, record.level, record.text
                );
            }
        }
        out
    }
}

fn append_sanitized(text: &mut String, decoded: &str) {
    let mut copied = 0;
    for (offset, ch) in decoded.char_indices() {
        if ch != '\t' && ch.is_control() {
            text.push_str(&decoded[copied..offset]);
            copied = offset + ch.len_utf8();
        }
    }
    text.push_str(&decoded[copied..]);
}

/// Reproduces `String::from_utf8_lossy` for the bounded input prefix without
/// allocating. Invalid sequences are replaced in a fixed-size stack buffer.
fn decode_lossy_prefix(input: &[u8], output: &mut [u8; MAX_LINE]) -> usize {
    const REPLACEMENT: &[u8] = "\u{fffd}".as_bytes();

    let mut input_offset = 0;
    let mut output_len = 0;
    while input_offset < input.len() {
        match std::str::from_utf8(&input[input_offset..]) {
            Ok(valid) => {
                let copied = copy_utf8_prefix(valid, &mut output[output_len..]);
                output_len += copied;
                break;
            }
            Err(error) => {
                let valid_len = error.valid_up_to();
                let valid =
                    match std::str::from_utf8(&input[input_offset..input_offset + valid_len]) {
                        Ok(valid) => valid,
                        Err(_) => return output_len,
                    };
                let copied = copy_utf8_prefix(valid, &mut output[output_len..]);
                output_len += copied;
                if copied != valid.len() || output_len + REPLACEMENT.len() > output.len() {
                    break;
                }
                output[output_len..output_len + REPLACEMENT.len()].copy_from_slice(REPLACEMENT);
                output_len += REPLACEMENT.len();
                input_offset += valid_len
                    + error
                        .error_len()
                        .unwrap_or(input.len() - input_offset - valid_len);
            }
        }
    }
    output_len
}

fn copy_utf8_prefix(input: &str, output: &mut [u8]) -> usize {
    let mut copied = 0;
    for (offset, ch) in input.char_indices() {
        let len = ch.len_utf8();
        if copied + len > output.len() {
            break;
        }
        output[copied..copied + len].copy_from_slice(&input.as_bytes()[offset..offset + len]);
        copied += len;
    }
    copied
}

fn try_clone_string(value: &str) -> std::io::Result<String> {
    let mut clone = String::new();
    clone
        .try_reserve_exact(value.len())
        .map_err(std::io::Error::other)?;
    clone.push_str(value);
    Ok(clone)
}

pub(crate) fn wall_clock_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn monotonic_epoch() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    (now.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(now.tv_nsec as u64)
        .max(1)
}

fn next_epoch(previous: u64) -> u64 {
    let current = monotonic_epoch();
    if current == previous {
        previous.wrapping_add(1).max(1)
    } else {
        current
    }
}

impl LogsSnapshot {
    pub fn validate(&self, unit_count: usize) -> std::io::Result<()> {
        if self.cursor.epoch == 0 || self.records.len() > MAX_RECORDS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "log snapshot identity or record count is invalid",
            ));
        }
        let mut previous = None;
        for record in &self.records {
            if record.seq == 0
                || record.seq > self.cursor.seq
                || previous.is_some_and(|seq: u64| seq.checked_add(1) != Some(record.seq))
                || record.level > 2
                || record.text.len() > MAX_LINE
                || record
                    .text
                    .chars()
                    .any(|character| character != '\t' && character.is_control())
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "log snapshot record is invalid",
                ));
            }
            match &record.unit {
                SnapshotUnit::Live(unit) if *unit as usize >= unit_count => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "live log snapshot unit is out of bounds",
                    ));
                }
                SnapshotUnit::Removed(name)
                    if name.is_empty()
                        || name.len() > MAX_REMOVED_UNIT_NAME
                        || name.as_bytes().contains(&0) =>
                {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "removed log snapshot unit name is invalid",
                    ));
                }
                _ => {}
            }
            previous = Some(record.seq);
        }
        if self
            .records
            .last()
            .is_some_and(|record| record.seq != self.cursor.seq)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "log snapshot cursor does not match its newest record",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Logs, MAX_LINE, MAX_RECORDS, decode_lossy_prefix};

    #[test]
    fn log_ring_reserves_its_fixed_capacity_lazily_once() {
        let mut logs = Logs::new();
        assert_eq!(logs.ring.capacity(), 0);

        logs.push(0, 0, "info", b"first record");
        let capacity = logs.ring.capacity();
        assert!(capacity >= MAX_RECORDS);

        for index in 1..MAX_RECORDS + 32 {
            logs.push(index as u64, 0, "info", b"subsequent record");
        }

        assert_eq!(logs.ring.capacity(), capacity);
        assert_eq!(logs.ring.len(), MAX_RECORDS);
    }

    #[test]
    fn full_ring_reuses_oldest_message_buffer_without_retaining_its_contents() {
        let mut logs = Logs::new();
        logs.push(0, 0, "info", b"a longer message in the oldest slot");
        let oldest = logs.ring[0].text.as_ptr();
        for _ in 1..MAX_RECORDS {
            logs.push(0, 0, "info", b"keep");
        }

        logs.push(1, 0, "err", b"\0new\tmessage");

        let newest = logs.ring.back().unwrap();
        assert_eq!(newest.text.as_ptr(), oldest);
        assert_eq!(newest.text, "new\tmessage");
        assert_eq!(logs.ring.len(), MAX_RECORDS);
        assert_eq!(logs.ring[0].seq, 2);
        assert_eq!(newest.seq, MAX_RECORDS as u64 + 1);
    }

    #[test]
    fn sanitization_copies_only_kept_ranges_and_preserves_tabs() {
        let mut logs = Logs::new();
        logs.push(
            0,
            0,
            "info",
            "start\u{0008}\u{007f}\u{0085} done\tok".as_bytes(),
        );

        assert_eq!(logs.ring[0].text, "start done\tok");
    }

    #[test]
    fn lossy_utf8_expansion_stays_within_snapshot_record_limit() {
        let mut bytes = Vec::with_capacity(MAX_LINE);
        bytes.push(b'a');
        bytes.extend(std::iter::repeat_n(0xff, MAX_LINE - 1));

        let mut logs = Logs::new();
        logs.push(0, 0, "info", &bytes);

        let snapshot = logs.snapshot().expect("log snapshot remains valid");
        let message = &snapshot.records[0].text;
        assert!(message.len() <= MAX_LINE);
        assert!(message.is_char_boundary(message.len()));
        assert!(message.starts_with('a'));
        assert!(message.ends_with('\u{fffd}'));

        let restored = Logs::from_snapshot(snapshot.clone(), 1).expect("snapshot restores");
        assert_eq!(
            restored.snapshot().expect("restored snapshot is valid"),
            snapshot
        );
    }

    #[test]
    fn bounded_stack_decoder_matches_standard_lossy_utf8_conversion() {
        let mut state = 0x8f31_29a7_u32;
        for length in 0..=MAX_LINE + 16 {
            let mut bytes = vec![0; length];
            for byte in &mut bytes {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *byte = state as u8;
            }

            let input = &bytes[..bytes.len().min(MAX_LINE)];
            let expected = String::from_utf8_lossy(input);
            let mut scratch = [0; MAX_LINE];
            let decoded_len = decode_lossy_prefix(input, &mut scratch);
            let decoded = std::str::from_utf8(&scratch[..decoded_len])
                .expect("decoder only writes valid UTF-8");
            let mut expected_end = expected.len().min(MAX_LINE);
            while !expected.is_char_boundary(expected_end) {
                expected_end -= 1;
            }
            assert_eq!(decoded, &expected[..expected_end], "input length {length}");
        }
    }

    #[test]
    fn log_sequence_rollover_starts_a_new_epoch_without_wrapping() {
        let mut logs = Logs::new();
        logs.push(0, 0, "info", b"old epoch");
        let previous_epoch = logs.cursor.epoch;
        logs.cursor.seq = u64::MAX;

        logs.push(1, 0, "info", b"new epoch");

        assert_ne!(logs.cursor.epoch, previous_epoch);
        assert_eq!(logs.cursor.seq, 1);
        let snapshot = logs.snapshot().expect("rolled log snapshot is valid");
        assert_eq!(snapshot.records.len(), 1);
        assert_eq!(snapshot.records[0].text, "new epoch");
    }
}
