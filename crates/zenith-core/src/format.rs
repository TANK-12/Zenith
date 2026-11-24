//! The store's plain-text files: what each holds and how it reads back.
//! Each starts with a `zenith-<kind> 0` line, so a later format can tell
//! them apart.

/// FNV-1a, 64 bit: a small checksum that catches partial or damaged writes.
/// It is not a defence against deliberate tampering.
pub(crate) fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Why a rollback happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Someone asked for it with [`crate::Store::rollback`].
    Asked,
    /// The version failed its start check, so the store fell back by itself.
    FailedStart,
}

impl Reason {
    fn word(self) -> &'static str {
        match self {
            Reason::Asked => "asked",
            Reason::FailedStart => "failed-start",
        }
    }

    fn from_word(word: &str) -> Option<Reason> {
        match word {
            "asked" => Some(Reason::Asked),
            "failed-start" => Some(Reason::FailedStart),
            _ => None,
        }
    }
}

/// One change to a unit, as the history records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The unit was installed as this version.
    Installed {
        /// Always 1 in v0.
        version: u64,
    },
    /// An update made version `to` while `from` was current.
    Updated {
        /// The version that was current before.
        from: u64,
        /// The new version.
        to: u64,
    },
    /// The pointer went back from `from` to `to`, and the data was restored
    /// from the snapshot taken before `from` was made.
    RolledBack {
        /// The version left behind.
        from: u64,
        /// The version now current.
        to: u64,
        /// Why it happened.
        reason: Reason,
    },
    /// A rollback was undone: the pointer went forward from `from` to `to`,
    /// and the data kept when that rollback left `to` came back.
    RolledForward {
        /// The version left behind.
        from: u64,
        /// The version now current.
        to: u64,
    },
}

impl Change {
    /// The version that is current once this change is done.
    pub fn now_current(&self) -> u64 {
        match *self {
            Change::Installed { version } => version,
            Change::Updated { to, .. }
            | Change::RolledBack { to, .. }
            | Change::RolledForward { to, .. } => to,
        }
    }

    /// Whether this change made, left or returned to `version`.
    pub fn touches(&self, version: u64) -> bool {
        match *self {
            Change::Installed { version: v } => v == version,
            Change::Updated { from, to }
            | Change::RolledBack { from, to, .. }
            | Change::RolledForward { from, to } => from == version || to == version,
        }
    }

    pub(crate) fn encode(&self) -> String {
        match *self {
            Change::Installed { version } => format!("installed {version}"),
            Change::Updated { from, to } => format!("updated {from} {to}"),
            Change::RolledBack { from, to, reason } => {
                format!("rolled-back {from} {to} {}", reason.word())
            }
            Change::RolledForward { from, to } => format!("rolled-forward {from} {to}"),
        }
    }

    pub(crate) fn decode(text: &str) -> Option<Change> {
        let words: Vec<&str> = text.split(' ').collect();
        let num = |i: usize| words.get(i)?.parse::<u64>().ok();
        match (*words.first()?, words.len()) {
            ("installed", 2) => Some(Change::Installed { version: num(1)? }),
            ("updated", 3) => Some(Change::Updated {
                from: num(1)?,
                to: num(2)?,
            }),
            ("rolled-back", 4) => Some(Change::RolledBack {
                from: num(1)?,
                to: num(2)?,
                reason: Reason::from_word(words[3])?,
            }),
            ("rolled-forward", 3) => Some(Change::RolledForward {
                from: num(1)?,
                to: num(2)?,
            }),
            _ => None,
        }
    }
}

/// One numbered line of a unit's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Counts up from 1 with no gaps.
    pub seq: u64,
    /// What happened.
    pub change: Change,
}

const HISTORY_HEAD: &str = "zenith-history 0";

pub(crate) fn encode_history(events: &[Event]) -> Vec<u8> {
    let mut text = format!("{HISTORY_HEAD}\n");
    for event in events {
        text.push_str(&format!("{} {}\n", event.seq, event.change.encode()));
    }
    text.into_bytes()
}

pub(crate) fn decode_history(bytes: &[u8]) -> Option<Vec<Event>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    if lines.next()? != HISTORY_HEAD || !text.ends_with('\n') {
        return None;
    }
    let mut events = Vec::new();
    for line in lines {
        let (seq, change) = line.split_once(' ')?;
        let seq: u64 = seq.parse().ok()?;
        if seq != events.len() as u64 + 1 {
            return None;
        }
        events.push(Event {
            seq,
            change: Change::decode(change)?,
        });
    }
    Some(events)
}

/// The intent record written before a change starts moving files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Journal {
    /// The history number this change will take.
    pub event: u64,
    pub change: Change,
}

const JOURNAL_HEAD: &str = "zenith-journal 0";

impl Journal {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let body = format!(
            "{JOURNAL_HEAD}\nevent {}\nchange {}\n",
            self.event,
            self.change.encode()
        );
        format!("{body}sum {:016x}\n", fnv64(body.as_bytes())).into_bytes()
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Journal> {
        let text = std::str::from_utf8(bytes).ok()?;
        let at = text.rfind("sum ")?;
        let (body, sum) = text.split_at(at);
        if sum != format!("sum {:016x}\n", fnv64(body.as_bytes())) {
            return None;
        }
        let mut lines = body.lines();
        if lines.next()? != JOURNAL_HEAD {
            return None;
        }
        let event = lines.next()?.strip_prefix("event ")?.parse().ok()?;
        let change = Change::decode(lines.next()?.strip_prefix("change ")?)?;
        lines.next().is_none().then_some(Journal { event, change })
    }
}

/// One file of a version, as its manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub path: String,
    pub size: u64,
    pub hash: u64,
}

const MANIFEST_HEAD: &str = "zenith-manifest 0";

pub(crate) fn encode_manifest(entries: &[Entry]) -> Vec<u8> {
    let mut text = format!("{MANIFEST_HEAD}\n");
    for e in entries {
        text.push_str(&format!("{:016x} {} {}\n", e.hash, e.size, e.path));
    }
    text.into_bytes()
}

pub(crate) fn decode_manifest(bytes: &[u8]) -> Option<Vec<Entry>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    if lines.next()? != MANIFEST_HEAD {
        return None;
    }
    lines
        .map(|line| {
            let mut parts = line.splitn(3, ' ');
            let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
            let size = parts.next()?.parse().ok()?;
            let path = parts.next()?.to_string();
            Some(Entry { path, size, hash })
        })
        .collect()
}

/// What a version knows about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Meta {
    pub version: u64,
    /// The version that was current when this one was made (none for an install).
    pub previous: Option<u64>,
}

const META_HEAD: &str = "zenith-version 0";

impl Meta {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let previous = self
            .previous
            .map_or_else(|| "none".to_string(), |p| p.to_string());
        format!(
            "{META_HEAD}\nversion {}\nprevious {previous}\n",
            self.version
        )
        .into_bytes()
    }

    pub(crate) fn decode(bytes: &[u8]) -> Option<Meta> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.lines();
        if lines.next()? != META_HEAD {
            return None;
        }
        let version = lines.next()?.strip_prefix("version ")?.parse().ok()?;
        let previous = match lines.next()?.strip_prefix("previous ")? {
            "none" => None,
            p => Some(p.parse().ok()?),
        };
        Some(Meta { version, previous })
    }
}

/// The completeness marker: it names a checksum of the manifest and meta
/// files, so a marker only counts for the exact files it was written after.
pub(crate) fn marker(manifest: &[u8], meta: &[u8]) -> Vec<u8> {
    let mut both = Vec::with_capacity(manifest.len() + meta.len() + 1);
    both.extend_from_slice(manifest);
    both.push(0);
    both.extend_from_slice(meta);
    format!("zenith-complete 0 {:016x}\n", fnv64(&both)).into_bytes()
}

pub(crate) fn encode_pointer(version: u64) -> Vec<u8> {
    format!("{version}\n").into_bytes()
}

pub(crate) fn decode_pointer(bytes: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let version: u64 = text.strip_suffix('\n')?.parse().ok()?;
    (version >= 1).then_some(version)
}
