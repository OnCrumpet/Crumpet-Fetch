//! What a downloaded Flatpak file says it is, and a clean copy of it to hand to
//! Flatpak.
//!
//! A bundle begins with a header its maker filled in: which app it is, and beside
//! that where to get its runtime, where later versions come from and which keys to
//! trust. Flatpak acts on all of it, before it asks anything and even when the
//! install then fails. So the file itself is never handed over: a copy is, whose
//! header is written here and holds only what the app's own files need, under the
//! one name that was read and checked.
//!
//! (Flatpak can do the same with `build-import-bundle` and `build-bundle`, but packs
//! the whole app again: over five minutes for one of 160 MB, measured with Flatpak
//! 1.14.6. Copying takes as long as copying.)
//!
//! The file is one GVariant, an OSTree static delta of the type
//! `(a{sv}tayay(a{sv}aya(say)sstayay)aya(uayttay)a(yaytt))`. Its first part, the
//! dictionary, is the header, and the app's files are in it too, under names that
//! begin with `deltas/`. In a GVariant what is of no fixed length is found by where
//! it ends: a table at the end of what holds it, whose numbers are as wide as that
//! thing's length needs.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::Told;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// What a bundle's header says of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Bundle {
    /// `app/org.example.App/x86_64/stable`, or `runtime/…`: what Flatpak would
    /// install it as.
    pub reference: String,
    /// The place it names for getting its runtime, if any.
    pub runtime_repo: Option<String>,
    parts: Vec<Part>,
    /// Where the header ends, and the numbers after it which say where the rest of
    /// the file's parts end.
    header: u64,
    ends: Vec<u64>,
    /// Where those numbers begin.
    table: u64,
}

/// One entry of the header: its name, and where it lies in the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Part {
    name: String,
    at: u64,
    length: u64,
}

impl Bundle {
    /// The app's id, where this is an app (and is named as one would be).
    pub fn app(&self) -> Option<&str> {
        let mut words = self.reference.strip_prefix("app/")?.split('/');
        let id = words.next().filter(|id| super::flatpak_app_id_ok(id))?;
        (words.filter(|word| !word.is_empty()).count() == 2).then_some(id)
    }
}

/// Which entries a clean copy keeps. The ones left out by name are where the runtime
/// and later versions come from and the keys for them; one not known here is left out
/// as well. (`ostree.`: how the file is laid out. `deltas/`: the app's files, and the
/// signature its maker put on them.)
fn kept(name: &str) -> bool {
    matches!(name, "flatpak" | "ref" | "metadata" | "appdata" | "icon-64" | "icon-128") // (not shown)
        || name == "ostree.endianness"
        || name.starts_with("deltas/")
}

/// How many ends the whole file's table has: one for each of its parts that has no
/// fixed length, but the last.
const ENDS: usize = 6;
/// More entries than any bundle has (one for each 32 MB or so of the app, and a few).
const MOST_ENTRIES: u64 = 100_000;

fn unreadable() -> Error {
    Told::new("This Flatpak file could not be read, so it was not installed.")
        .detail("It is damaged, or was made in a way Crumpet Market does not know.")
        .into()
}

fn aligned(at: u64) -> u64 {
    at.next_multiple_of(8)
}

/// How wide the numbers are in the table of something `length` long.
fn width(length: u64) -> u64 {
    match length {
        0 => 0,
        1..=0xff => 1,
        0x100..=0xffff => 2,
        0x1_0000..=0xffff_ffff => 4,
        _ => 8,
    }
}

/// The same, for something that is `content` long before its table of `count` numbers.
fn width_with(content: u64, count: u64) -> u64 {
    [1, 2, 4, 8].into_iter().find(|wide| width(content + count * wide) <= *wide).unwrap_or(8)
}

fn read_at(file: &mut File, at: u64, length: u64) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes).map_err(|_| unreadable())?;
    Ok(bytes)
}

fn number(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |sum, byte| (sum << 8) | u64::from(*byte))
}

/// Read what `file` is. Anything not exactly as a bundle is laid out is refused: what
/// is guessed at here Flatpak might take another way.
pub(super) fn read(file: &Path) -> Result<Bundle> {
    let mut file = File::open(file)?;
    let whole = file.metadata()?.len();
    let wide = width(whole);
    let table = whole.checked_sub(ENDS as u64 * wide).filter(|_| whole > 0).ok_or_else(unreadable)?;
    let ends = read_at(&mut file, table, ENDS as u64 * wide)?;
    // Written last first.
    let ends: Vec<u64> = ends.chunks(wide as usize).rev().map(number).collect();
    let header = ends[0];
    // After the header: a number of eight bytes, then the other parts, one after another.
    let mut least = aligned(header).saturating_add(8);
    for end in &ends[1..] {
        if *end < least || *end > table {
            return Err(unreadable());
        }
        least = *end;
    }

    // The header: its entries, then where each of them ends.
    let wide = width(header);
    if header == 0 {
        return Err(unreadable());
    }
    let first = header.checked_sub(wide).ok_or_else(unreadable)?;
    let entries_end = number(&read_at(&mut file, first, wide)?);
    let count = header.checked_sub(entries_end).filter(|size| size % wide == 0).ok_or_else(unreadable)? / wide;
    if count > MOST_ENTRIES {
        return Err(unreadable());
    }
    let mut bundle = Bundle { header, ends: ends[1..].to_vec(), table, ..Bundle::default() };
    let mut at = 0;
    for end in read_at(&mut file, entries_end, count * wide)?.chunks(wide as usize).map(number) {
        at = aligned(at);
        if end <= at || end > entries_end {
            return Err(unreadable());
        }
        let length = end - at;
        let (name, value, value_length) = entry(&mut file, at, length)?;
        if bundle.parts.iter().any(|part| part.name == name) {
            return Err(unreadable());
        }
        match name.as_str() {
            "ref" => bundle.reference = text(&mut file, value, value_length)?, // (not shown)
            "runtime-repo" => bundle.runtime_repo = Some(text(&mut file, value, value_length)?), // (not shown)
            _ => {}
        }
        bundle.parts.push(Part { name, at, length });
        at = end;
    }
    if bundle.reference.is_empty() {
        return Err(unreadable());
    }
    Ok(bundle)
}

/// An entry's name, and where its value lies: the name comes first, the value at the
/// next multiple of eight, and where the name ends stands at the very end.
fn entry(file: &mut File, at: u64, length: u64) -> Result<(String, u64, u64)> {
    let wide = width(length);
    let last = length.checked_sub(wide).ok_or_else(unreadable)?;
    let name_end = number(&read_at(file, at + last, wide)?);
    let value = aligned(name_end);
    if name_end == 0 || name_end > 4096 || value >= last {
        return Err(unreadable());
    }
    let mut name = read_at(file, at, name_end)?;
    let ended = name.pop() == Some(0) && !name.contains(&0);
    let name = String::from_utf8(name).ok().filter(|_| ended).ok_or_else(unreadable)?;
    Ok((name, at + value, last - value))
}

/// A value that is a line of text: the text, a zero, and then its type (a zero and `s`).
fn text(file: &mut File, at: u64, length: u64) -> Result<String> {
    if !(3..=4096).contains(&length) {
        return Err(unreadable());
    }
    let bytes = read_at(file, at, length)?;
    let text = bytes.strip_suffix(b"\0\0s").filter(|text| !text.contains(&0)).ok_or_else(unreadable)?;
    String::from_utf8(text.to_vec()).map_err(|_| unreadable())
}

/// An entry that holds a line of text, as it is written.
fn text_entry(name: &str, value: &str) -> Vec<u8> {
    let mut made = [name.as_bytes(), b"\0"].concat();
    let name_end = made.len() as u64;
    made.resize(aligned(name_end) as usize, 0);
    made.extend_from_slice(value.as_bytes());
    made.extend_from_slice(b"\0\0s");
    let wide = width_with(made.len() as u64, 1);
    made.extend_from_slice(&name_end.to_le_bytes()[..wide as usize]);
    made
}

/// Write the clean copy of `from`, which `bundle` was read from, to `to`: the same app,
/// with nothing in its header but what [`kept`] lets through, and `runtime_repo` as the
/// place for its runtime (which only ever is an address of this program's own).
pub(super) fn write_clean(bundle: &Bundle, from: &Path, to: &Path, runtime_repo: Option<&str>) -> Result<()> {
    let mut from = File::open(from)?;
    let mut to = std::io::BufWriter::new(File::create(to)?);
    let (mut at, mut ends) = (0u64, Vec::new());
    let zeros = [0u8; 8];
    let pad = |to: &mut std::io::BufWriter<File>, at: u64| -> Result<u64> {
        to.write_all(&zeros[..(aligned(at) - at) as usize])?;
        Ok(aligned(at))
    };
    for part in bundle.parts.iter().filter(|part| kept(&part.name)) {
        at = pad(&mut to, at)?;
        copy(&mut from, part.at, part.length, &mut to)?;
        at += part.length;
        ends.push(at);
    }
    if let Some(address) = runtime_repo {
        let entry = text_entry("runtime-repo", address); // (not shown)
        at = pad(&mut to, at)?;
        to.write_all(&entry)?;
        at += entry.len() as u64;
        ends.push(at);
    }
    let wide = width_with(at, ends.len() as u64);
    for end in &ends {
        to.write_all(&end.to_le_bytes()[..wide as usize])?;
    }
    let header = at + wide * ends.len() as u64;

    // The rest as it is, only nearer the beginning.
    let start = pad(&mut to, header)?;
    let old_start = aligned(bundle.header);
    copy(&mut from, old_start, bundle.table - old_start, &mut to)?;
    let table = start + (bundle.table - old_start);
    let wide = width_with(table, ENDS as u64);
    let moved = bundle.ends.iter().rev().map(|end| end - old_start + start).chain([header]);
    for end in moved {
        to.write_all(&end.to_le_bytes()[..wide as usize])?;
    }
    to.flush()?;
    Ok(())
}

fn copy(from: &mut File, at: u64, length: u64, to: &mut impl Write) -> Result<()> {
    from.seek(SeekFrom::Start(at))?;
    match std::io::copy(&mut from.take(length), to)? == length {
        true => Ok(()),
        false => Err(unreadable()),
    }
}

#[cfg(test)]
pub(super) mod tests;
