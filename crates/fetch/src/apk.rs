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
//! page can say it before anything is downloaded.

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
        elements(bytes, |tag, name, required| {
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

/// Each element of a binary XML: its tag, its `android:name` and its
/// `android:required` (true where it has none).
/// [The format as Android's `ResourceTypes.h` lays it out.]
fn elements(bytes: &[u8], mut each: impl FnMut(&str, Option<&str>, bool)) -> Option<()> {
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
                let (mut name, mut required) = (None, true);
                for index in 0..count {
                    let attribute = head + start + index * step;
                    let which = u32_at(chunk, attribute + 4)?;
                    let kind = *chunk.get(attribute + 15)?;
                    let data = u32_at(chunk, attribute + 16)?;
                    match ids.get(which) {
                        Some(&NAME) if kind == 0x03 => name = Some(data),
                        // A yes or no: 0 is no.
                        Some(&REQUIRED) if kind == 0x12 => required = data != 0,
                        _ => {}
                    }
                }
                each(&tag, name.and_then(|index| string(pool, index)).as_deref(), required);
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

/// The manifest's entry in that list: where it starts in the file, its length there,
/// and whether it is packed.
fn manifest_in(list: &[u8]) -> Option<(u64, u64, bool)> {
    let mut at = 0;
    while list.get(at..at + 4)? == b"PK\x01\x02" {
        let (name, extra, comment) = (u16_at(list, at + 28)?, u16_at(list, at + 30)?, u16_at(list, at + 32)?);
        if list.get(at + 46..at + 46 + name)? == b"AndroidManifest.xml" {
            let packed = match u16_at(list, at + 10)? {
                0 => false,
                8 => true,
                _ => return None,
            };
            return Some((u32_at(list, at + 42)? as u64, u32_at(list, at + 20)? as u64, packed));
        }
        at += 46 + name + extra + comment;
    }
    None
}

/// The manifest of an APK of `size` bytes, from any part of it `part` can give
/// (where it starts, and how long).
fn read(size: u64, mut part: impl FnMut(u64, u64) -> Option<Vec<u8>>) -> Option<Manifest> {
    let tail_from = size.saturating_sub(TAIL);
    let tail = part(tail_from, size - tail_from)?;
    let (at, length) = list_at(&tail)?;
    if length > MOST_LIST || at.checked_add(length)? > size {
        return None;
    }
    // A small app's list came with the end of the file already.
    let list = match at.checked_sub(tail_from) {
        Some(from) => tail.get(from as usize..(from + length) as usize)?.to_vec(),
        None => part(at, length)?,
    };
    let (entry, length, packed) = manifest_in(&list)?;
    if length > MOST_MANIFEST {
        return None;
    }
    // The entry's own head comes first: 30 bytes, its name and padding of its own.
    let bytes = part(entry, (30 + 19 + 8192 + length).min(size.checked_sub(entry)?))?;
    let from = 30 + u16_at(&bytes, 26)? + u16_at(&bytes, 28)?;
    let data = bytes.get(from..from.checked_add(length as usize)?)?;
    if !packed {
        return Manifest::parse(data);
    }
    let mut plain = Vec::new();
    flate2::read::DeflateDecoder::new(data).take(4 * MOST_MANIFEST).read_to_end(&mut plain).ok()?;
    Manifest::parse(&plain)
}

/// The manifest of the APK at this address, asking only for the parts it is in.
/// `None` where the server gives no parts, or the file is no APK. Each file is asked
/// about once a run, whatever it answered.
pub fn manifest_at(http: &dyn Http, url: &str, size: u64) -> Option<Manifest> {
    static ASKED: Mutex<Option<HashMap<String, Option<Manifest>>>> = Mutex::new(None);
    if size == 0 {
        return None;
    }
    if let Some(known) = ASKED.lock().unwrap().get_or_insert_with(Default::default).get(url) {
        return *known;
    }
    let found = read(size, |from, length| http.get_range(url, from, length).ok());
    ASKED.lock().unwrap().get_or_insert_with(Default::default).insert(url.to_string(), found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A binary manifest of these elements: tag, `android:name`, `android:required`.
    fn manifest(elements: &[(&str, &str, Option<bool>)]) -> Vec<u8> {
        // "name" and "required" come first, as the two numbers below name them; left
        // empty, as a shrunk app has them.
        let mut words = vec![String::new(), String::new()];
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
        for (index, (_, _, required)) in elements.iter().enumerate() {
            let mut element = vec![0; 8];
            element.extend(u32::MAX.to_le_bytes());
            element.extend((2 + 2 * index as u32).to_le_bytes());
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
            attribute(0, 0x03, 3 + 2 * index as u32);
            if let Some(required) = required {
                attribute(1, 0x12, if *required { u32::MAX } else { 0 });
            }
            body.extend(chunk(0x102, 16, element));
        }
        chunk(3, 8, body)
    }

    /// An APK that holds this manifest, after a file of other bytes.
    fn apk(manifest: &[u8], packed: bool) -> Vec<u8> {
        let data = match packed {
            false => manifest.to_vec(),
            true => {
                let mut to = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
                to.write_all(manifest).unwrap();
                to.finish().unwrap()
            }
        };
        let method: u16 = if packed { 8 } else { 0 };
        let mut all = vec![7u8; 200_000];
        let mut list = Vec::new();
        let name = b"AndroidManifest.xml";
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
        list.extend((manifest.len() as u32).to_le_bytes());
        list.extend((name.len() as u16).to_le_bytes());
        list.extend([0; 12]);
        list.extend(entry.to_le_bytes());
        list.extend(name);
        let at = all.len() as u32;
        all.extend(&list);
        all.extend(b"PK\x05\x06");
        all.extend([0; 8]);
        all.extend((list.len() as u32).to_le_bytes());
        all.extend(at.to_le_bytes());
        all.extend([0; 2]);
        all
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
