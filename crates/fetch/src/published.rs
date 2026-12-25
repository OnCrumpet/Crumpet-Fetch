//! The lists Crumpet publishes online for every copy to read (the shared recipes and
//! run recipes), and how a copy of any age reads them without being broken by an
//! entry written for a newer one. The promise is in `docs/VERSIONING.md`; in short:
//!
//! * Each entry may say which versions of Crumpet Fetch it is for (`"fetch":
//!   ">=0.11.0"`). Several copies of one entry, for versions that do not overlap,
//!   may stand side by side; a reader takes the newest that fits it.
//! * A change of the list's own form goes in a file of its own (`index-v2.json`),
//!   so that the file older copies read is never one they refuse.
//! * An entry a reader cannot use is left out alone, and the copy of it that last
//!   worked is kept; never the whole list.
//!
//! What this file says when a list is wrong is for whoever publishes it, at a
//! terminal, in English, and is marked so that `scripts/i18n.py` passes it by.

use serde_json::Value;
use std::path::Path;

/// The version of Crumpet Fetch this is, which an entry's range is matched against.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The form of list this copy reads (`index-v2.json`). A list saying it is in a newer
/// form is not read: a change of meaning goes in a file of its own, which this copy
/// does not know to fetch, so such a list here is a mistake, and what was last read
/// stands.
pub const LIST_FORMAT: u32 = 2;

/// A version as a range compares it: three numbers, the missing ones nought. What
/// follows a `-` or `+` (`0.11.0-dev`) is not looked at.
type Ver = [u64; 3];

fn ver(text: &str) -> Option<Ver> {
    let core = text.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut out = [0; 3];
    let mut parts = core.split('.');
    for slot in &mut out {
        match parts.next() {
            Some(part) => *slot = part.parse().ok()?,
            None => break,
        }
    }
    (parts.next().is_none() && !core.is_empty()).then_some(out)
}

/// The versions of Crumpet Fetch an entry is for: `>=0.11.0`, `>=0.10.0, <0.11.0`,
/// `=0.10.1`, or `*` for every one. Each part is one of `>=`, `>`, `<=`, `<` and `=`
/// with a version; all of them must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    /// The lowest version, and whether it is in.
    from: Option<(Ver, bool)>,
    /// The highest, and whether it is in.
    to: Option<(Ver, bool)>,
}

impl Range {
    pub const ANY: Range = Range { from: None, to: None };

    /// `None` for a range this copy cannot read: an entry with one is not known to be
    /// for it or not, so it is treated as one it cannot read.
    pub fn parse(text: &str) -> Option<Range> {
        let mut range = Range::ANY;
        if text.trim() == "*" {
            return Some(range);
        }
        for part in text.split(',') {
            let part = part.trim();
            let (op, rest) =
                [">=", "<=", ">", "<", "="].iter().find_map(|op| part.strip_prefix(op).map(|r| (*op, r)))?;
            let at = ver(rest)?;
            let (from, to) = match op {
                ">=" => (Some((at, true)), None),
                ">" => (Some((at, false)), None),
                "<=" => (None, Some((at, true))),
                "<" => (None, Some((at, false))),
                _ => (Some((at, true)), Some((at, true))),
            };
            // Two lower bounds: the higher holds. Two upper: the lower.
            if let Some(from) = from {
                range.from = Some(match range.from {
                    Some(had) if (had.0, !had.1) > (from.0, !from.1) => had,
                    _ => from,
                });
            }
            if let Some(to) = to {
                range.to = Some(match range.to {
                    Some(had) if (had.0, had.1) < (to.0, to.1) => had,
                    _ => to,
                });
            }
        }
        Some(range)
    }

    /// Is `version` (normally [`VERSION`]) in it? A version that cannot be read is in
    /// none but `*`.
    pub fn fits(&self, version: &str) -> bool {
        let Some(v) = ver(version) else { return *self == Range::ANY };
        let above = self.from.is_none_or(|(from, with)| v > from || (with && v == from));
        let below = self.to.is_none_or(|(to, with)| v < to || (with && v == to));
        above && below
    }

    /// Do the two have a version in common? (Taken as a line, not as the versions
    /// there are: `>0.10.0` and `<0.10.1` are said to overlap, which is the safe
    /// mistake for a check that they do not.)
    pub fn overlaps(&self, other: &Range) -> bool {
        let from = match (self.from, other.from) {
            (Some(a), Some(b)) => Some(if (a.0, !a.1) > (b.0, !b.1) { a } else { b }),
            (a, b) => a.or(b),
        };
        let to = match (self.to, other.to) {
            (Some(a), Some(b)) => Some(if (a.0, a.1) < (b.0, b.1) { a } else { b }),
            (a, b) => a.or(b),
        };
        match (from, to) {
            (Some((from, from_in)), Some((to, to_in))) => from < to || (from == to && from_in && to_in),
            _ => true,
        }
    }

    /// Where it starts, for taking the newest of the entries that fit.
    fn lowest(&self) -> Ver {
        self.from.map(|(at, _)| at).unwrap_or_default()
    }
}

/// The range an entry says, `*` where it says none. `None` where it says one this copy
/// cannot read.
pub fn range_of(entry: &Value) -> Option<Range> {
    match entry.get("fetch") {
        None | Some(Value::Null) => Some(Range::ANY),
        Some(Value::String(text)) => Range::parse(text),
        Some(_) => None,
    }
}

/// The entries of a published list, under `key` (`recipes`). `None` for what is not
/// such a list, or one in a newer form than [`LIST_FORMAT`].
pub fn entries(text: &str, key: &str) -> Option<Vec<Value>> {
    let list: Value = serde_json::from_str(text).ok()?;
    list.as_object()?;
    let format = list.get("format").map_or(Some(1), Value::as_u64)?;
    if format == 0 || format > u64::from(LIST_FORMAT) {
        return None;
    }
    match list.get(key) {
        Some(Value::Array(all)) => Some(all.clone()),
        None => Some(Vec::new()),
        Some(_) => None,
    }
}

/// What a reader of one version makes of a list's entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Chosen<T> {
    /// For each id, the newest entry that fits and can be used, in the order the
    /// list first names them.
    pub chosen: Vec<T>,
    /// Ids with an entry that fits but cannot be used here (broken, in a newer form
    /// of entry, or with a range this copy cannot read). Their last good copies stand.
    pub unreadable: Vec<String>,
    /// Ids whose every entry is for other versions: this copy does not offer them.
    pub left_out: Vec<String>,
    /// Those of `left_out` that a newer version has an entry for.
    pub for_newer: Vec<String>,
}

/// For each id the list names, the entry this version uses: of those whose range fits
/// `version`, the one `read` can use whose range starts latest (the first listed of
/// those that start together). `read` turns an entry into what is used, or `None`
/// where it cannot.
pub fn choose<T>(entries: Vec<Value>, version: &str, read: impl Fn(Value) -> Option<T>) -> Chosen<T> {
    // (Sets beside the lists: this is asked of every entry, and a list may hold many.)
    let mut named: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut order: Vec<String> = Vec::new();
    let mut best: std::collections::HashMap<String, (Ver, T)> = std::collections::HashMap::new();
    let mut unreadable: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut for_newer: std::collections::HashSet<String> = std::collections::HashSet::new();
    let this = ver(version);
    for entry in entries {
        // An entry with no id cannot be told apart from any other: nothing to keep.
        let Some(id) = entry.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
        if named.insert(id.clone()) {
            order.push(id.clone());
        }
        let Some(range) = range_of(&entry) else {
            unreadable.insert(id);
            continue;
        };
        if !range.fits(version) {
            if this.is_some_and(|this| range.lowest() > this) {
                for_newer.insert(id);
            }
            continue;
        }
        let start = range.lowest();
        match read(entry) {
            Some(used) if best.get(&id).is_none_or(|(had, _)| start > *had) => {
                best.insert(id, (start, used));
            }
            Some(_) => {}
            None => {
                unreadable.insert(id);
            }
        }
    }
    // An id with an entry that was used is not unreadable, whatever else of it was.
    let (mut chosen, mut cannot, mut left_out) = (Vec::new(), Vec::new(), Vec::new());
    for id in order {
        match best.remove(&id) {
            Some((_, used)) => chosen.push(used),
            None if unreadable.contains(&id) => cannot.push(id),
            None => left_out.push(id),
        }
    }
    let for_newer = left_out.iter().filter(|id| for_newer.contains(*id)).cloned().collect();
    Chosen { chosen, unreadable: cannot, left_out, for_newer }
}

/// What is used, given what a list held (`None` where none could be read) and the
/// copies that last worked: each id the list holds and this copy can use; for one it
/// holds and cannot, the last good copy; with no list at all, every last good copy.
pub fn with_last_good<T: Clone>(listed: Option<&Chosen<T>>, kept: &[T], id: impl Fn(&T) -> &str) -> Vec<T> {
    let Some(listed) = listed else { return kept.to_vec() };
    let mut all = listed.chosen.clone();
    all.extend(kept.iter().filter(|one| listed.unreadable.iter().any(|gone| gone == id(one))).cloned());
    all
}

/// Write `text` to `path` whole: to a file beside it, then over it, so that a copy
/// stopped half way never leaves half a list.
pub fn keep(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let beside = path.with_extension("json.part"); // (not shown)
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, path)
}

/// What is wrong with a list as a reader of `version` would take it, for the checks
/// where lists are published: the list itself not read, an entry that fits and is
/// refused (`why` says why, `None` where it is fine), a range that cannot be read,
/// and two entries of one id whose ranges overlap.
pub fn problems(text: &str, key: &str, version: &str, why: impl Fn(&Value) -> Option<String>) -> Vec<String> {
    let Some(entries) = entries(text, key) else {
        let not_read = format!("it is not a list of {key} that Crumpet Fetch {version} reads"); // (not shown)
        return vec![not_read];
    };
    let mut said = Vec::new();
    let mut ranges: Vec<(String, Range)> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let id = entry.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let what = format!("{} (entry {})", if id.is_empty() { "?" } else { &id }, at + 1); // (not shown)
        if id.is_empty() {
            said.push(format!("{what}: it has no id")); // (not shown)
            continue;
        }
        let Some(range) = range_of(entry) else {
            said.push(format!("{what}: its \"fetch\" is not a range such as \">=0.11.0\"")); // (not shown)
            continue;
        };
        if ranges.iter().any(|(had, other)| *had == id && other.overlaps(&range)) {
            let why = format!("another entry of {id} is for some of the same versions"); // (not shown)
            said.push(format!("{what}: {why}"));
        }
        if range.fits(version) {
            if let Some(why) = why(entry) {
                let refused = format!("Crumpet Fetch {version} refuses it"); // (not shown)
                said.push(format!("{what}: {refused}: {why}"));
            }
        }
        ranges.push((id, range));
    }
    said
}

#[cfg(test)]
mod tests;
