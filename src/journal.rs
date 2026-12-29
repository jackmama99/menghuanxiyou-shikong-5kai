//! Small, local JSONL journal for slot actions.
//!
//! The writer is deliberately narrower than the old WinForms journal.  It
//! records only an action name, a slot id, a result, and an optional stop
//! reason.  Values are sanitized at construction and again at write time so a
//! caller cannot accidentally persist credentials, URLs, or verification
//! codes in a run journal.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Number of independently scheduled game slots in the supervisor.
pub const SLOT_COUNT: usize = 5;

/// A single redacted JSONL record.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct JournalEntry {
    /// Unix time in milliseconds.  An integer keeps the format dependency-free.
    pub timestamp_ms: u64,
    /// A known action name, such as `师门` or `退出队伍`.
    pub action: String,
    /// Zero-based slot id, matching `coordinator::SlotEvent`.
    pub slot: Option<usize>,
    /// Result reported by the runner.
    pub result: String,
    /// Why execution stopped, when it stopped before a normal result.
    pub stop_reason: Option<String>,
}

impl JournalEntry {
    /// Build an entry using the current wall-clock time.
    pub fn new(
        action: impl AsRef<str>,
        slot: Option<usize>,
        result: impl AsRef<str>,
        stop_reason: Option<&str>,
    ) -> Self {
        Self::at(now_millis(), action, slot, result, stop_reason)
    }

    /// Build an entry with an explicit timestamp, useful for deterministic
    /// tests and replay imports.
    pub fn at(
        timestamp_ms: u64,
        action: impl AsRef<str>,
        slot: Option<usize>,
        result: impl AsRef<str>,
        stop_reason: Option<&str>,
    ) -> Self {
        Self {
            timestamp_ms,
            action: redact(action.as_ref()),
            slot,
            result: redact(result.as_ref()),
            stop_reason: stop_reason.map(|value| redact(value.as_ref())),
        }
    }

    fn sanitized(&self) -> Self {
        Self {
            timestamp_ms: self.timestamp_ms,
            action: redact(&self.action),
            slot: self.slot,
            result: redact(&self.result),
            stop_reason: self.stop_reason.as_deref().map(redact),
        }
    }
}

/// A named receipt for one slot.  It can be converted to a journal entry with
/// [`SlotReceipt::entry`].
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SlotReceipt {
    pub slot: usize,
    pub action: String,
    pub result: String,
    pub stop_reason: Option<String>,
}

impl SlotReceipt {
    /// Create a receipt.  Slot ids are zero-based and must be in `0..5`.
    pub fn new(
        slot: usize,
        action: impl AsRef<str>,
        result: impl AsRef<str>,
        stop_reason: Option<&str>,
    ) -> Result<Self, JournalError> {
        if slot >= SLOT_COUNT {
            return Err(JournalError::InvalidSlot(slot));
        }
        Ok(Self {
            slot,
            action: redact(action.as_ref()),
            result: redact(result.as_ref()),
            stop_reason: stop_reason.map(|value| redact(value.as_ref())),
        })
    }

    pub fn entry(&self) -> JournalEntry {
        JournalEntry::new(
            &self.action,
            Some(self.slot),
            &self.result,
            self.stop_reason.as_deref(),
        )
    }
}

#[derive(Debug)]
pub enum JournalError {
    Io(io::Error),
    Json(serde_json::Error),
    InvalidSlot(usize),
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "journal I/O error: {error}"),
            Self::Json(error) => write!(f, "journal JSON error: {error}"),
            Self::InvalidSlot(slot) => write!(f, "slot {slot} is outside 0..{SLOT_COUNT}"),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<io::Error> for JournalError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for JournalError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Append-only JSONL storage.  Each call writes one complete line and flushes
/// it before returning, so a process stop loses at most the current record.
#[derive(Clone, Debug)]
pub struct JsonlJournal {
    path: PathBuf,
}

impl JsonlJournal {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&self, entry: &JournalEntry) -> Result<(), JournalError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut writer = BufWriter::new(file);
        let safe = entry.sanitized();
        serde_json::to_writer(&mut writer, &safe)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        Ok(())
    }

    pub fn append_receipt(&self, receipt: &SlotReceipt) -> Result<(), JournalError> {
        self.append(&receipt.entry())
    }

    /// Read all complete, non-empty records.  A malformed line is reported so
    /// callers do not mistake a damaged journal for a clean run.
    pub fn read(&self) -> Result<Vec<JournalEntry>, JournalError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let reader = BufReader::new(file);
        let mut entries = Vec::new();
        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            entries.push(serde_json::from_str::<JournalEntry>(&line)?);
        }
        Ok(entries)
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

/// Remove values which must never cross the journal boundary.  This keeps the
/// implementation dependency-free while covering the labels used by the old
/// `RunJournal22` sanitizer and common URL/query forms.
pub fn redact(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let lower: Vec<char> = value.to_lowercase().chars().collect();
    let labels: &[&[char]] = &[
        &['a', 'p', 'i', 'k', 'e', 'y'],
        &['a', 'p', 'i', '_', 'k', 'e', 'y'],
        &['a', 'p', 'i', '-', 'k', 'e', 'y'],
        &['a', 'p', 'i', ' ', 'k', 'e', 'y'],
        &['p', 'a', 's', 's', 'w', 'o', 'r', 'd'],
        &['p', 'a', 's', 's', 'w', 'd'],
        &['p', 'w', 'd'],
        &['t', 'o', 'k', 'e', 'n'],
        &['s', 'e', 'c', 'r', 'e', 't'],
        &['密', '钥'],
        &['密', '码'],
        &['验', '证', '码'],
        &['账', '号'],
        &['账', '户'],
        &['帐', '号'],
        &['角', '色', '名'],
        &['昵', '称'],
    ];
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        let remaining = &lower[i..];
        let is_url = ["http://", "https://", "www."]
            .iter()
            .any(|prefix| starts_with_text(remaining, prefix));
        if is_url {
            out.push_str("[REDACTED]");
            i += remaining
                .iter()
                .position(|c| c.is_whitespace())
                .unwrap_or(remaining.len());
            continue;
        }

        let matched = labels.iter().find(|label| remaining.starts_with(label));
        if let Some(label) = matched {
            let previous_is_word =
                i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_');
            let starts_ascii_word = label[0].is_ascii_alphanumeric();
            if !starts_ascii_word || !previous_is_word {
                out.push_str("[REDACTED]");
                i += label.len();
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == ':' || chars[i] == '=') {
                    i += 1;
                    while i < chars.len() && chars[i].is_whitespace() {
                        i += 1;
                    }
                    while i < chars.len() && !chars[i].is_whitespace() {
                        i += 1;
                    }
                }
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn starts_with_text(value: &[char], prefix: &str) -> bool {
    let mut prefix_chars = prefix.chars();
    for value_char in value.iter().copied() {
        match prefix_chars.next() {
            Some(prefix_char) if value_char == prefix_char => {}
            Some(_) => return false,
            None => return true,
        }
    }
    prefix_chars.next().is_none()
}
