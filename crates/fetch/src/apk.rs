//! What an Android app's own manifest says of the devices it is for.
//!
//! Android TV shows an app on its home screen only where one of its activities is in
//! the category `android.intent.category.LEANBACK_LAUNCHER`, and Google Play takes an
//! app for a TV's only where it says it does not need a touch screen
//! (`android.hardware.touchscreen`, `required="false"`; left out, it is needed).
//! [Android's own documentation, developer.android.com/training/tv.] F-Droid's index
//! keeps neither, and a GitHub release says nothing at all: the manifest is asked.
//!
//! An APK is a zip file, and its manifest a few kilobytes of it: read from a server
//! by asking for those parts of the file alone (see [`Http::get_range`]), so that a
//! page can say it before anything is downloaded. It also names the parts the app is made
//! of, which [`crate::trackers`] goes through.

use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::Controls;
use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;

/// The most of a zip's list of files, and of a manifest, that is read. (Large apps
/// list some ten thousand files, about a megabyte.)
const MOST_LIST: u64 = 4 * 1024 * 1024;
const MOST_MANIFEST: u64 = 2 * 1024 * 1024;
/// A zip ends with where its list is: 22 bytes, and a comment of up to 65,535.
const TAIL: u64 = 22 + 65_535;

/// The devices an APK's manifest says it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manifest {
    /// It has a place on a TV's home screen.
    pub tv_launcher: bool,
    /// It needs a touch screen: Android takes it so unless the manifest says otherwise.
    pub needs_touch: bool,
    /// It names a game controller, needed or not.
    pub gamepad: bool,
}

impl Manifest {
    /// Read from a manifest as an APK holds it (Android's binary XML).
    pub fn parse(bytes: &[u8]) -> Option<Manifest> {
        let mut found = Manifest { tv_launcher: false, needs_touch: true, gamepad: false };
        let mut any = false;
        elements(bytes, |Element { tag, name, required, .. }| {
            any = true;
            match (tag, name) {
                ("category", Some("android.intent.category.LEANBACK_LAUNCHER")) => found.tv_launcher = true,
                ("uses-feature", Some("android.hardware.touchscreen")) => found.needs_touch = required,
                ("uses-feature", Some("android.hardware.gamepad")) => found.gamepad = true,
                _ => {}
            }
        })?;
        any.then_some(found)
    }

    /// How it is used, for [`crate::model::AppSummary::fit_for_tv`].
    pub fn controls(&self) -> Controls {
        Controls {
            remote: self.tv_launcher && !self.needs_touch,
            // On a TV's home screen, by its makers' choice, yet said to need touch.
            partly: self.tv_launcher && self.needs_touch,
            gamepad: self.gamepad,
            needs_touch: self.needs_touch && !self.tv_launcher,
            ..Default::default()
        }
    }
}

/// What an APK's manifest names: the app itself, and the parts of its code Android may
/// start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    /// The app's Android name (`org.schabi.newpipe`).
    pub package: String,
    /// The class of each activity, service, receiver and provider, as the manifest writes
    /// it. Not everything in the app: code nothing outside starts is not named.
    pub parts: Vec<String>,
}

/// The most the names of an app's parts come to. (The largest apps have some two thousand
/// parts. Any number of them can point at one long name, so a small file could fill the
/// memory with copies of it.)
const MOST_PARTS: usize = 512 * 1024;

impl Contents {
    /// Read from a manifest as an APK holds it (Android's binary XML). `None` too where it
    /// names more parts than an app has.
    pub fn parse(bytes: &[u8]) -> Option<Contents> {
        let mut found = Contents::default();
        let mut room = Some(MOST_PARTS);
        elements(bytes, |element| match (element.tag, element.name) {
            ("manifest", _) if found.package.is_empty() => found.package = element.package.unwrap_or_default().into(),
            ("activity" | "service" | "receiver" | "provider", Some(name)) => {
                // (Each takes some room however short its name is.)
                room = room.and_then(|room| room.checked_sub(name.len() + 32));
                if room.is_some() {
                    found.parts.push(name.to_string());
                }
            }
            _ => {}
        })?;
        room?;
        (!found.package.is_empty() || !found.parts.is_empty()).then_some(found)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// The longest string that is read, in its own units. (Tags, permissions and features
/// are far shorter.)
const MOST_NAME: usize = 1024;

/// One string of a binary XML's string pool (its chunk, from its first byte). Read when
/// it is asked for, and only if it is no longer than a name is: a pool may point any
/// number of its entries at the same few megabytes, and copying them all out filled the
/// memory from a file of a few kilobytes.
fn string(chunk: &[u8], index: usize) -> Option<String> {
    let (header, count, flags, start) = (u16_at(chunk, 2)?, u32_at(chunk, 8)?, u32_at(chunk, 16)?, u32_at(chunk, 20)?);
    if index >= count {
        return None;
    }
    let mut at = start.checked_add(u32_at(chunk, header.checked_add(index.checked_mul(4)?)?)?)?;
    let text = |at: usize, units: usize, each: usize| -> Option<&[u8]> {
        chunk.get(at..at.checked_add(units.checked_mul(each)?)?).filter(|_| units <= MOST_NAME)
    };
    if flags & 0x100 != 0 {
        // Its length in characters, then in bytes: one byte each, or two.
        at += if chunk.get(at)? & 0x80 != 0 { 2 } else { 1 };
        let first = *chunk.get(at)? as usize;
        let long = first & 0x80 != 0;
        let length = if long { (first & 0x7f) << 8 | *chunk.get(at + 1)? as usize } else { first };
        at += if long { 2 } else { 1 };
        return Some(String::from_utf8_lossy(text(at, length, 1)?).into_owned());
    }
    let first = u16_at(chunk, at)?;
    let long = first & 0x8000 != 0;
    let length = if long { (first & 0x7fff) << 16 | u16_at(chunk, at + 2)? } else { first };
    at += if long { 4 } else { 2 };
    let units: Vec<u16> =
        text(at, length, 2)?.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    Some(String::from_utf16_lossy(&units))
}

/// One element of a manifest: its tag, its `android:name`, its `android:required` (true
/// where it has none), and the `package` of the manifest itself.
struct Element<'a> {
    tag: &'a str,
    name: Option<&'a str>,
    required: bool,
    package: Option<&'a str>,
}

/// Each element of a binary XML.
/// [The format as Android's `ResourceTypes.h` lays it out.]
fn elements(bytes: &[u8], mut each: impl FnMut(Element)) -> Option<()> {
    const NAME: usize = 0x0101_0003;
    const REQUIRED: usize = 0x0101_028e;
    if u16_at(bytes, 0)? != 0x0003 {
        return None;
    }
    let mut pool: &[u8] = &[];
    let mut ids: Vec<usize> = Vec::new();
    let mut at = u16_at(bytes, 2)?;
    while let (Some(kind), Some(size)) = (u16_at(bytes, at), u32_at(bytes, at + 4)) {
        let Some(chunk) = at.checked_add(size).filter(|_| size >= 8).and_then(|end| bytes.get(at..end)) else { break };
        match kind {
            0x0001 if pool.is_empty() => pool = chunk,
            // Which attribute each of the first strings is: a name may be left out of
            // the strings (shrunk apps do), the number is what Android goes by.
            0x0180 => ids = (8..size).step_by(4).filter_map(|at| u32_at(chunk, at)).collect(),
            0x0102 => {
                let head = u16_at(chunk, 2)?;
                let tag = string(pool, u32_at(chunk, head + 4)?).unwrap_or_default();
                let (start, step, count) =
                    (u16_at(chunk, head + 8)?, u16_at(chunk, head + 10)?, u16_at(chunk, head + 12)?);
                // An attribute is 20 bytes: with less between two, a few bytes would do
                // for any number of them.
                if count > 0 && step < 20 {
                    return None;
                }
                let (mut name, mut required, mut package) = (None, true, None);
                for index in 0..count {
                    let attribute = head + start + index * step;
                    let which = u32_at(chunk, attribute + 4)?;
                    let kind = *chunk.get(attribute + 15)?;
                    let data = u32_at(chunk, attribute + 16)?;
                    match ids.get(which) {
                        Some(&NAME) if kind == 0x03 => name = Some(data),
                        // A yes or no: 0 is no.
                        Some(&REQUIRED) if kind == 0x12 => required = data != 0,
                        // (An attribute of the manifest's own, not one of Android's: it
                        // has no number, only its name.)
                        _ if tag == "manifest" && package.is_none() && kind == 0x03 => {
                            let named = string(pool, which).is_some_and(|name| name == "package"); // (not shown)
                            package = named.then_some(data);
                        }
                        _ => {}
                    }
                }
                let name = name.and_then(|index| string(pool, index));
                let package = package.and_then(|index| string(pool, index));
                each(Element { tag: &tag, name: name.as_deref(), required, package: package.as_deref() });
            }
            _ => {}
        }
        at += size;
    }
    Some(())
}

/// Where a zip's list of files is, and how long: from the file's last bytes.
fn list_at(tail: &[u8]) -> Option<(u64, u64)> {
    let end = tail.windows(4).rposition(|four| four == b"PK\x05\x06")?;
    let (length, at) = (u32_at(tail, end + 12)?, u32_at(tail, end + 16)?);
    Some((at as u64, length as u64))
}

/// A file in a zip, as its list says.
struct Entry<'a> {
    name: &'a [u8],
    /// Where it starts, and its length there.
    at: u64,
    length: u64,
    /// Packed (`Some(true)`), as it is (`Some(false)`), or in a way not read here.
    packed: Option<bool>,
}

/// Each file in a zip's list, in order.
fn entries(list: &[u8]) -> impl Iterator<Item = Entry<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if list.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (name, extra, comment) = (u16_at(list, at + 28)?, u16_at(list, at + 30)?, u16_at(list, at + 32)?);
        let entry = Entry {
            name: list.get(at + 46..at + 46 + name)?,
            at: u32_at(list, at + 42)? as u64,
            length: u32_at(list, at + 20)? as u64,
            packed: match u16_at(list, at + 10)? {
                0 => Some(false),
                8 => Some(true),
                _ => None,
            },
        };
        at += 46 + name + extra + comment;
        Some(entry)
    })
}

/// A file's part: where it starts, and how long.
type Part<'a> = &'a mut dyn FnMut(u64, u64) -> Option<Vec<u8>>;

/// The list of files of a zip of `size` bytes, from any part of it `part` can give.
fn list_of(size: u64, part: Part) -> Option<Vec<u8>> {
    let tail_from = size.saturating_sub(TAIL);
    let tail = part(tail_from, size - tail_from)?;
    let (at, length) = list_at(&tail)?;
    if length > MOST_LIST || at.checked_add(length)? > size {
        return None;
    }
    // A small app's list came with the end of the file already.
    match at.checked_sub(tail_from) {
        Some(from) => Some(tail.get(from as usize..(from + length) as usize)?.to_vec()),
        None => part(at, length),
    }
}

/// What a file in the zip holds, unpacked: `None` where it is longer than `most`, there
/// or once unpacked.
fn unpacked(entry: &Entry, size: u64, most: u64, part: Part) -> Option<Vec<u8>> {
    if entry.length > most {
        return None;
    }
    // The entry's own head comes first: 30 bytes, its name and padding of its own.
    let head = 30 + entry.name.len() as u64 + 8192;
    let mut bytes = part(entry.at, (head + entry.length).min(size.checked_sub(entry.at)?))?;
    let from = 30 + u16_at(&bytes, 26)? + u16_at(&bytes, 28)?;
    let until = from.checked_add(entry.length as usize).filter(|until| *until <= bytes.len())?;
    if !entry.packed? {
        bytes.truncate(until);
        bytes.drain(..from);
        return Some(bytes);
    }
    let mut plain = Vec::new();
    flate2::read::DeflateDecoder::new(&bytes[from..until]).take(most + 1).read_to_end(&mut plain).ok()?;
    (plain.len() as u64 <= most).then_some(plain)
}

/// The manifest of an APK of `size` bytes, as it is in the file, from any part of it
/// `part` can give.
fn manifest_bytes(size: u64, part: Part) -> Option<Vec<u8>> {
    let list = list_of(size, part)?;
    let entry = entries(&list).find(|entry| entry.name == b"AndroidManifest.xml")?;
    unpacked(&entry, size, 4 * MOST_MANIFEST, part).filter(|_| entry.length <= MOST_MANIFEST)
}

#[cfg(test)]
fn read(size: u64, mut part: impl FnMut(u64, u64) -> Option<Vec<u8>>) -> Option<Manifest> {
    Manifest::parse(&manifest_bytes(size, &mut part)?)
}

/// What was seen in one APK's manifest.
#[derive(Clone, Default)]
struct Seen {
    manifest: Option<Manifest>,
    /// Read only where it was asked for: much longer than the rest, and seldom needed.
    contents: Option<Option<Contents>>,
    /// The server could not be asked, which says nothing of the file.
    unasked: bool,
}

/// The manifest of the APK at this address, asking only for the parts it is in. Each
/// file is asked about once a run, whatever it answered; with `contents`, once more where
/// those were not read or the server could not be asked. `sha256` is the file's, where its
/// source says: some put a new file in the place of the last, at the same address.
fn read_at(http: &dyn Http, url: &str, size: u64, sha256: &str, contents: bool) -> Seen {
    static ASKED: Mutex<Option<HashMap<String, Seen>>> = Mutex::new(None);
    if size == 0 {
        return Seen::default();
    }
    let file = format!("{size} {sha256} {url}");
    if let Some(known) = ASKED.lock().unwrap().get_or_insert_with(Default::default).get(&file) {
        if !contents || (known.contents.is_some() && !known.unasked) {
            return known.clone();
        }
    }
    let mut unasked = false;
    let bytes = manifest_bytes(size, &mut |from, length| {
        let part = http.get_range(url, from, length);
        // (A server that gives no parts of a file answers the same every time.)
        unasked |= part.as_ref().is_err_and(|e| !matches!(e, Error::Unsupported(_)));
        part.ok()
    });
    let manifest = bytes.as_deref().and_then(Manifest::parse);
    let contents = contents.then(|| bytes.as_deref().and_then(Contents::parse));
    let mut found = Seen { manifest, contents, unasked };
    let mut asked = ASKED.lock().unwrap();
    let asked = asked.get_or_insert_with(Default::default);
    if unasked {
        // (What was read of it before still stands.)
        found.manifest = asked.get(&file).and_then(|before| before.manifest);
    }
    asked.insert(file, found.clone());
    found
}

/// The devices the APK at this address says it is for. `None` where the server gives no
/// parts of a file, or it is no APK.
pub fn manifest_at(http: &dyn Http, url: &str, size: u64) -> Option<Manifest> {
    read_at(http, url, size, "", false).manifest
}

/// What the manifest of the APK at this address names. `None` as for [`manifest_at`], and
/// an error where the server could not be asked: later it may be. `sha256` is the file's,
/// where it is known.
pub fn contents_at(http: &dyn Http, url: &str, size: u64, sha256: Option<&str>) -> Result<Option<Contents>> {
    match read_at(http, url, size, sha256.unwrap_or_default(), true) {
        Seen { unasked: true, .. } => Err(Error::Network(format!("no part of {url} came"))), // (not shown)
        seen => Ok(seen.contents.flatten()),
    }
}

/// The most one file of an app's code is once unpacked. (Android's own tools stop at
/// 65,536 methods a file, some ten megabytes.)
const MOST_CODE: u64 = 128 * 1024 * 1024;
/// And of all of an app's code: several times what the largest apps have. (A small file
/// can be made to unpack to any amount of it, by naming the same bytes many times.)
const MOST_CODE_IN_ALL: u64 = 1024 * 1024 * 1024;
/// The most classes one file of code can define: it numbers its types with sixteen bits.
const MOST_CLASSES: usize = 65_536;
/// And all of an app's code. (The largest apps have some three hundred thousand. Any
/// number of heads can point at the same classes, and going through them all again for each
/// kept an install from ever ending.)
const MOST_CLASSES_IN_ALL: usize = 2_000_000;

/// Every class in the APK on this device, each told as `com.example.Name`: from the files
/// its code is in (`classes.dex`, `classes2.dex`, …), one at a time. `None` where it is no
/// APK, or a part of its code cannot be read or is more than an app has, whatever was told
/// by then.
pub fn classes_in(file: &std::path::Path, each: &mut dyn FnMut(&str)) -> Option<()> {
    use std::io::{Seek, SeekFrom};
    let mut open = std::fs::File::open(file).ok()?;
    let size = open.metadata().ok()?.len();
    let mut part = |from: u64, length: u64| -> Option<Vec<u8>> {
        open.seek(SeekFrom::Start(from)).ok()?;
        let mut bytes = Vec::new();
        (&open).take(length).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == length).then_some(bytes)
    };
    let list = list_of(size, &mut part)?;
    let (mut left, mut room) = (MOST_CODE_IN_ALL, MOST_CLASSES_IN_ALL);
    for entry in entries(&list) {
        if entry.name.starts_with(b"classes") && entry.name.ends_with(b".dex") {
            let code = unpacked(&entry, size, MOST_CODE.min(left), &mut part)?;
            classes(&code, &mut room, each)?;
            // (Each also takes time however short it is.)
            left = left.checked_sub((code.len() as u64).max(entry.length).max(64 * 1024))?;
        }
    }
    (left < MOST_CODE_IN_ALL).then_some(())
}

/// The classes one file of code holds. [The format as Android's documentation lays it
/// out, source.android.com/docs/core/runtime/dex-format.]
///
/// From version 41 one file may hold several, one after another, each with its own head,
/// and every address in them counts from the start of the whole. `room` is how many classes
/// may still come.
fn classes(code: &[u8], room: &mut usize, each: &mut dyn FnMut(&str)) -> Option<()> {
    let mut at = 0usize;
    loop {
        let head = code.get(at..at.checked_add(0x70)?)?;
        let version: u32 = std::str::from_utf8(head.strip_prefix(b"dex\n")?.get(..3)?).ok()?.parse().ok()?;
        classes_of(code, head, room, each)?;
        match version {
            ..=40 => return Some(()),
            // How long it is, to where the next begins.
            41 => at = at.checked_add(u32_at(head, 0x20).filter(|length| *length >= 0x70)?)?,
            // Not known here: what else it holds would be missed.
            _ => return None,
        }
        if at >= code.len() {
            return Some(());
        }
    }
}

/// The classes one head in a file of code names.
fn classes_of(code: &[u8], head: &[u8], room: &mut usize, each: &mut dyn FnMut(&str)) -> Option<()> {
    let (strings, types) = (u32_at(head, 0x3c)?, u32_at(head, 0x44)?);
    let (count, defined) = (u32_at(head, 0x60)?, u32_at(head, 0x64)?);
    // (Thirty-two bytes each: a count the file has no room for is not gone through.)
    if count > MOST_CLASSES || count.checked_mul(32)?.checked_add(defined)? > code.len() {
        return None;
    }
    *room = room.checked_sub(count)?;
    for index in 0..count {
        let of_type = u32_at(code, defined + index * 32)?;
        let of_string = u32_at(code, types.checked_add(of_type.checked_mul(4)?)?)?;
        let mut at = u32_at(code, strings.checked_add(of_string.checked_mul(4)?)?)?;
        // Its length comes first, in as many bytes as have their top bit set and one more:
        // five at the most.
        let length = code.get(at..)?.iter().take(5).position(|byte| byte & 0x80 == 0)?;
        at += length;
        let text = code.get(at + 1..)?;
        let end = text.iter().take(MOST_NAME).position(|byte| *byte == 0)?;
        // `Lcom/example/Name;`
        let name = String::from_utf8_lossy(&text[..end]);
        if let Some(name) = name.strip_prefix('L').and_then(|name| name.strip_suffix(';')) {
            each(&name.replace('/', "."));
        }
    }
    Some(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A binary manifest of these elements: tag, `android:name`, `android:required`. The
    /// name of a `manifest` is its `package`.
    fn manifest(elements: &[(&str, &str, Option<bool>)]) -> Vec<u8> {
        // "name" and "required" come first, as the two numbers below name them; left
        // empty, as a shrunk app has them.
        let mut words = vec![String::new(), String::new(), "package".to_string()];
        for (tag, name, _) in elements {
            words.extend([tag.to_string(), name.to_string()]);
        }
        let (mut offsets, mut text) = (Vec::new(), Vec::new());
        for word in &words {
            offsets.extend((text.len() as u32).to_le_bytes());
            text.extend([word.len() as u8, word.len() as u8]);
            text.extend(word.as_bytes());
            text.push(0);
        }
        while text.len() % 4 != 0 {
            text.push(0);
        }
        let chunk = |kind: u16, header: u16, body: Vec<u8>| -> Vec<u8> {
            let mut all = Vec::new();
            all.extend(kind.to_le_bytes());
            all.extend(header.to_le_bytes());
            all.extend((8 + body.len() as u32).to_le_bytes());
            all.extend(body);
            all
        };
        let mut pool = Vec::new();
        for value in [words.len() as u32, 0, 0x100, 28 + offsets.len() as u32, 0] {
            pool.extend(value.to_le_bytes());
        }
        pool.extend(offsets);
        pool.extend(text);
        let mut body = chunk(1, 28, pool);
        body.extend(chunk(0x180, 8, [0x0101_0003u32, 0x0101_028e].iter().flat_map(|id| id.to_le_bytes()).collect()));
        for (index, (tag, _, required)) in elements.iter().enumerate() {
            let mut element = vec![0; 8];
            element.extend(u32::MAX.to_le_bytes());
            element.extend((3 + 2 * index as u32).to_le_bytes());
            for value in [20u16, 20, 1 + required.is_some() as u16, 0, 0, 0] {
                element.extend(value.to_le_bytes());
            }
            let mut attribute = |which: u32, kind: u8, data: u32| {
                element.extend(u32::MAX.to_le_bytes());
                element.extend(which.to_le_bytes());
                element.extend(u32::MAX.to_le_bytes());
                element.extend([8, 0, 0, kind]);
                element.extend(data.to_le_bytes());
            };
            attribute(if *tag == "manifest" { 2 } else { 0 }, 0x03, 4 + 2 * index as u32);
            if let Some(required) = required {
                attribute(1, 0x12, if *required { u32::MAX } else { 0 });
            }
            body.extend(chunk(0x102, 16, element));
        }
        chunk(3, 8, body)
    }

    /// An APK that holds this manifest, after a file of other bytes.
    fn apk(manifest: &[u8], packed: bool) -> Vec<u8> {
        zip(&[("AndroidManifest.xml", manifest)], packed)
    }

    fn zip(files: &[(&str, &[u8])], packed: bool) -> Vec<u8> {
        let mut all = vec![7u8; 200_000];
        let mut list = Vec::new();
        for (name, held) in files {
            one_of(name.as_bytes(), held, packed, &mut all, &mut list);
        }
        let at = all.len() as u32;
        all.extend(&list);
        all.extend(b"PK\x05\x06");
        all.extend([0; 8]);
        all.extend((list.len() as u32).to_le_bytes());
        all.extend(at.to_le_bytes());
        all.extend([0; 2]);
        all
    }

    fn one_of(name: &[u8], held: &[u8], packed: bool, all: &mut Vec<u8>, list: &mut Vec<u8>) {
        let data = match packed {
            false => held.to_vec(),
            true => {
                let mut to = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
                to.write_all(held).unwrap();
                to.finish().unwrap()
            }
        };
        let method: u16 = if packed { 8 } else { 0 };
        let entry = all.len() as u32;
        all.extend(b"PK\x03\x04");
        all.extend([0; 22]);
        all.extend((name.len() as u16).to_le_bytes());
        all.extend(4u16.to_le_bytes());
        all.extend(name);
        all.extend([0; 4]);
        all.extend(&data);
        list.extend(b"PK\x01\x02");
        list.extend([0; 6]);
        list.extend(method.to_le_bytes());
        list.extend([0; 8]);
        list.extend((data.len() as u32).to_le_bytes());
        list.extend((held.len() as u32).to_le_bytes());
        list.extend((name.len() as u16).to_le_bytes());
        list.extend([0; 12]);
        list.extend(entry.to_le_bytes());
        list.extend(name);
    }

    /// A file of code that holds these classes, and names another it does not hold.
    pub(crate) fn dex(held: &[&str]) -> Vec<u8> {
        let mut code = b"dex\n035\0".to_vec();
        code.resize(0x70, 0);
        let named: Vec<String> =
            held.iter().chain(&["com.elsewhere.Only"]).map(|name| format!("L{};", name.replace('.', "/"))).collect();
        let (mut strings, mut types, mut classes) = (Vec::new(), Vec::new(), Vec::new());
        for (index, name) in named.iter().enumerate() {
            strings.extend((code.len() as u32).to_le_bytes());
            types.extend((index as u32).to_le_bytes());
            code.push(name.len() as u8);
            code.extend(name.as_bytes());
            code.push(0);
            if index < held.len() {
                classes.extend((index as u32).to_le_bytes());
                classes.extend([0; 28]);
            }
        }
        for (count, at, table) in [(0x38, 0x3c, strings), (0x40, 0x44, types), (0x60, 0x64, classes)] {
            let each = if count == 0x60 { 32 } else { 4 };
            let (length, from) = (table.len() as u32 / each, code.len() as u32);
            code[count..count + 4].copy_from_slice(&length.to_le_bytes());
            code[at..at + 4].copy_from_slice(&from.to_le_bytes());
            code.extend(table);
        }
        code
    }

    /// An APK on this device whose manifest names this service.
    pub(crate) fn apk_naming(file: &std::path::Path, service: &str) {
        let named = manifest(&[("manifest", "org.example.app", None), ("service", service, None)]);
        std::fs::write(file, apk(&named, true)).unwrap();
    }

    /// An APK on this device with these classes, in two files of code.
    pub(crate) fn apk_with(file: &std::path::Path, first: &[&str], second: &[&str]) {
        let named = manifest(&[("manifest", "org.example.app", None), ("activity", ".Main", None)]);
        let files: [(&str, &[u8]); 3] =
            [("AndroidManifest.xml", &named), ("classes.dex", &dex(first)), ("classes2.dex", &dex(second))];
        std::fs::write(file, zip(&files, true)).unwrap();
    }

    #[test]
    fn a_manifest_names_the_app_and_its_parts() {
        let found = Contents::parse(&manifest(&[
            ("manifest", "org.example.app", None),
            ("uses-permission", "android.permission.INTERNET", None),
            ("activity", ".Main", None),
            ("service", "com.adjust.sdk.Service", None),
            ("meta-data", "com.google.android.gms.ads.APPLICATION_ID", None),
        ]))
        .unwrap();
        assert_eq!(found.package, "org.example.app");
        assert_eq!(found.parts, [".Main", "com.adjust.sdk.Service"], "only what is code of its own");
    }

    #[test]
    fn every_class_of_an_app_on_this_device_is_told() {
        let file = std::env::temp_dir().join(format!("crumpet-classes-{}.apk", std::process::id()));
        apk_with(&file, &["org.example.app.Main"], &["com.adjust.sdk.Adjust", "a.b"]);
        let mut told = Vec::new();
        classes_in(&file, &mut |name| told.push(name.to_string())).unwrap();
        assert_eq!(told, ["org.example.app.Main", "com.adjust.sdk.Adjust", "a.b"]);
        // Never a panic, however its code is written.
        let code = dex(&["org.example.app.Main"]);
        for at in 0..code.len() {
            let mut wrong = code.clone();
            wrong[at] = 0xff;
            let _ = classes(&wrong, &mut 100, &mut |_| {});
            let _ = classes(&code[..at], &mut 100, &mut |_| {});
        }
        // Two in one file, as version 41 has them: the second's addresses count from the
        // start of the first.
        let mut both = dex(&["org.example.app.Main"]);
        both[4..8].copy_from_slice(b"041\0");
        let (first, mut second) = (both.len(), dex(&["com.adjust.sdk.Adjust"]));
        both[0x20..0x24].copy_from_slice(&(first as u32).to_le_bytes());
        second[4..8].copy_from_slice(b"041\0");
        let length = second.len() as u32;
        second[0x20..0x24].copy_from_slice(&length.to_le_bytes());
        for at in [0x3c, 0x44, 0x64] {
            let moved = u32_at(&second, at).unwrap() + first;
            second[at..at + 4].copy_from_slice(&(moved as u32).to_le_bytes());
        }
        let strings = u32_at(&second, 0x3c).unwrap() - first;
        for at in [strings, strings + 4] {
            let moved = u32_at(&second, at).unwrap() + first;
            second[at..at + 4].copy_from_slice(&(moved as u32).to_le_bytes());
        }
        both.extend(second);
        let mut told = Vec::new();
        assert!(classes(&both, &mut 2, &mut |name| told.push(name.to_string())).is_some());
        assert_eq!(told, ["org.example.app.Main", "com.adjust.sdk.Adjust"]);
        // A version not known here may hold more than is seen: not gone through.
        both[4..8].copy_from_slice(b"042\0");
        assert_eq!(classes(&both, &mut 2, &mut |_| {}), None);
        std::fs::write(&file, b"not an app").unwrap();
        assert_eq!(classes_in(&file, &mut |_| {}), None);
        std::fs::remove_file(&file).unwrap();
    }

    /// A few megabytes that name the same code tens of thousands of times are given up on,
    /// not unpacked for hours.
    #[test]
    fn an_app_made_to_unpack_without_end_is_given_up_on() {
        let file = std::env::temp_dir().join(format!("crumpet-endless-{}.apk", std::process::id()));
        let mut code = dex(&["a.B"]);
        code.resize(32 * 1024 * 1024, 0);
        let (mut all, mut list) = (Vec::new(), Vec::new());
        one_of(b"classes.dex", &code, true, &mut all, &mut list);
        let list = list.repeat(20_000);
        let at = all.len() as u32;
        all.extend(&list);
        all.extend(b"PK\x05\x06");
        all.extend([0; 8]);
        all.extend((list.len() as u32).to_le_bytes());
        all.extend(at.to_le_bytes());
        all.extend([0; 2]);
        assert!(all.len() < 3 * 1024 * 1024, "{}", all.len());
        std::fs::write(&file, all).unwrap();
        let mut told = 0;
        assert_eq!(classes_in(&file, &mut |_| told += 1), None);
        assert_eq!(told, 32, "a gigabyte and no more");
        std::fs::remove_file(&file).unwrap();
    }

    /// Any number of heads in one file of code can point at the same classes: a few kilobytes
    /// kept an install going for days.
    #[test]
    fn the_same_classes_under_many_heads_are_not_gone_through_for_each() {
        let (heads, count) = (60usize, MOST_CLASSES as u32);
        let mut code = Vec::new();
        let name = 0x70 * heads;
        for _ in 0..heads {
            let mut head = b"dex\n041\0".to_vec();
            head.resize(0x70, 0);
            let tables = [(0x38, 1), (0x3c, name + 8), (0x40, 1), (0x44, name + 12), (0x60, count as usize)];
            for (at, value) in tables.into_iter().chain([(0x20, 0x70), (0x64, name + 16)]) {
                head[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
            }
            code.extend(head);
        }
        code.extend(b"\x05La/B;\0\0"); // (its length, itself, its end; and one to fill up)
        code.truncate(name + 8);
        code.extend((name as u32).to_le_bytes());
        code.extend([0; 4]);
        code.resize(code.len() + 32 * count as usize, 0);
        let mut told = 0;
        assert_eq!(
            classes(&code, &mut MOST_CLASSES_IN_ALL.clone(), &mut |name| told += (name == "a.B") as usize),
            None
        );
        assert_eq!(told, MOST_CLASSES_IN_ALL / MOST_CLASSES * MOST_CLASSES);
        // And over an app's files together.
        let file = std::env::temp_dir().join(format!("crumpet-heads-{}.apk", std::process::id()));
        let one = &code[..];
        let few: Vec<u8> = {
            // (Its first head alone, as an older version's: it is the only one read.)
            let mut few = one.to_vec();
            few[4..8].copy_from_slice(b"035\0");
            few
        };
        let names: Vec<String> = (1..=40).map(|n| format!("classes{n}.dex").replace("s1.", "s.")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), &few[..])).collect();
        std::fs::write(&file, zip(&files, true)).unwrap();
        assert_eq!(classes_in(&file, &mut |_| {}), None);
        std::fs::write(&file, zip(&files[..3], true)).unwrap();
        let mut told = 0;
        classes_in(&file, &mut |_| told += 1).unwrap();
        assert_eq!(told, 3 * MOST_CLASSES);
        std::fs::remove_file(&file).unwrap();
    }

    /// The names of an app's parts are kept, and any number of them can point at one string.
    #[test]
    fn a_manifest_with_more_parts_than_any_app_has_says_nothing_of_them() {
        let name = format!("org.example.{}", "a".repeat(88));
        let with = |count: usize| {
            let mut all = vec![("manifest", "org.example.app", None)];
            all.resize(1 + count, ("service", name.as_str(), None));
            manifest(&all)
        };
        assert_eq!(Contents::parse(&with(3_000)).unwrap().parts.len(), 3_000);
        assert_eq!(Contents::parse(&with(6_000)), None);
    }

    #[test]
    fn a_manifest_says_whether_it_is_for_a_tv() {
        let launcher = ("category", "android.intent.category.LEANBACK_LAUNCHER", None);
        let touch = |required| ("uses-feature", "android.hardware.touchscreen", required);
        let tv = Manifest::parse(&manifest(&[launcher, touch(Some(false))])).unwrap();
        assert!(tv.controls().remote && !tv.controls().needs_touch);
        // On the TV's home screen, but it never said it does without touch.
        let half = Manifest::parse(&manifest(&[launcher])).unwrap();
        assert!(half.controls().partly && !half.controls().remote && !half.controls().needs_touch);
        // An ordinary phone app, which says nothing of either.
        let phone = Manifest::parse(&manifest(&[("category", "android.intent.category.LAUNCHER", None)])).unwrap();
        assert!(phone.controls().needs_touch && !phone.controls().remote);
        assert!(Manifest::parse(&manifest(&[touch(None)])).unwrap().needs_touch);
    }

    #[test]
    fn only_the_parts_the_manifest_is_in_are_asked_for() {
        let wanted = manifest(&[("category", "android.intent.category.LEANBACK_LAUNCHER", None)]);
        for packed in [true, false] {
            let file = apk(&wanted, packed);
            let mut asked = 0;
            let found = read(file.len() as u64, |from, length| {
                asked += length;
                file.get(from as usize..(from + length) as usize).map(<[u8]>::to_vec)
            });
            assert!(found.unwrap().tv_launcher);
            assert!(asked < 100_000, "{asked} bytes of {}", file.len());
        }
    }

    /// A pool whose every entry is the same long string, and an element with 65,535
    /// attributes in no room at all, are answered at once.
    #[test]
    fn a_manifest_made_to_fill_the_memory_is_not_unfolded() {
        let mut bytes = manifest(&[("category", "android.intent.category.LEANBACK_LAUNCHER", None)]);
        let whole = Manifest::parse(&bytes);
        assert!(whole.is_some());
        // The element's own part: its attributes' size (after the start, 20) made 0.
        let step = bytes.len() - 20 - 12 + 2;
        assert_eq!(bytes[step..step + 2], [20, 0]);
        bytes[step..step + 4].copy_from_slice(&[0, 0, 0xff, 0xff]);
        assert_eq!(Manifest::parse(&bytes), None);

        let (count, long) = (500_000u32, 0x7fffusize);
        let mut pool = Vec::new();
        for value in [count, 0, 0x100, 28 + 4 * count, 0] {
            pool.extend(value.to_le_bytes());
        }
        pool.extend(vec![0; 4 * count as usize]);
        pool.extend([1, 0x80 | (long >> 8) as u8, long as u8]);
        pool.extend(vec![b'a'; long]);
        let mut chunk = vec![1, 0, 28, 0];
        chunk.extend((8 + pool.len() as u32).to_le_bytes());
        chunk.extend(pool);
        // (16 GB, were it written out.)
        assert_eq!(string(&chunk, 0), None, "no name is that long");
        assert_eq!(string(&chunk, count as usize), None);
    }

    #[test]
    fn what_is_no_apk_or_is_cut_short_says_nothing() {
        let whole = manifest(&[("category", "android.intent.category.LEANBACK_LAUNCHER", Some(true))]);
        assert_eq!(Manifest::parse(b""), None);
        assert_eq!(Manifest::parse(b"<manifest/>"), None);
        // Never a panic, wherever it stops or whichever byte is wrong.
        for end in 0..whole.len() {
            let _ = Manifest::parse(&whole[..end]);
            let mut wrong = whole.clone();
            wrong[end] = 0xff;
            let _ = Manifest::parse(&wrong);
        }
        let file = apk(&whole, true);
        for at in file.len() - 400..file.len() {
            let mut wrong = file.clone();
            wrong[at] = 0xff;
            let _ = read(wrong.len() as u64, |from, length| {
                wrong.get(from as usize..from.checked_add(length)? as usize).map(<[u8]>::to_vec)
            });
        }
        assert_eq!(read(3, |_, _| Some(vec![1, 2, 3])), None);
    }

    /// Run by hand: `cargo test -p crumpet-fetch --lib apk -- --ignored --nocapture`,
    /// with `APK_URL` and `APK_SIZE` set.
    #[cfg(feature = "net")]
    #[test]
    #[ignore = "asks a real server"]
    fn a_real_apk_on_a_real_server() {
        let (url, size) = (std::env::var("APK_URL").unwrap(), std::env::var("APK_SIZE").unwrap());
        let http = crate::http::NetHttp::new(None);
        println!("{url}: {:?}", manifest_at(&http, &url, size.parse().unwrap()));
    }
}
