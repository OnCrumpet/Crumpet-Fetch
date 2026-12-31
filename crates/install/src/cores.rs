//! A core for RetroArch, fetched for the person: what plays the games of one console.
//!
//! RetroArch comes without any, and has a menu that fetches them from its makers' own
//! server. Nobody should have to find that menu, so this does what it does: the core comes
//! from the same folder, is checked against the list there (a CRC-32 of the core, as
//! RetroArch compares them), and goes where RetroArch keeps its own. Which core, and
//! whether one may be fetched, is `crumpet_fetch::retro::retroarch`'s to say.
//!
//! Which ones were fetched here is written down beside the library, for every Crumpet app.
//! Those, and no others, can be brought up to date ([`newer`], [`renew`]): one that the person
//! put in, updated or locked in RetroArch is theirs, and stays as it is. A core is made again
//! each day, but its sum changes only with what is in it, so "newer" is a real change.
//!
//! [The list and the folders were read on 2026-12-30. libretro names no rule for other
//! programs that fetch from there, for or against.]

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{Http, Now};
use crumpet_fetch::library::{read, write_private};
use crumpet_fetch::retro::retroarch::{CoreHere, CoreToFetch};
use crumpet_fetch::told::Told;
use crumpet_fetch::turn::Turn;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The most a core may be, unpacked. (The largest, MAME's, was about 400 MB.)
const LARGEST: u64 = 1 << 30;

/// The cores Crumpet's apps fetched, each by its path with the sums (CRC-32) it may have: that
/// of the one put there last, after that of the one before, which is still there where the last
/// step was cut off, or RetroArch had it open.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Fetched {
    cores: BTreeMap<String, Vec<u32>>,
}

impl Fetched {
    /// Where it is kept, for a library kept at `library`.
    fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let before = name.strip_suffix("library.json").unwrap_or_default(); // (not shown)
        library.with_file_name(format!("{before}fetched-cores.json")) // (not shown)
    }

    /// None where there is no such file, or nothing in it that can be read: then every core
    /// is taken for the person's own.
    fn open(library: &Path) -> Fetched {
        read(&Self::file(library)).ok().flatten().unwrap_or_default()
    }

    fn sums(&self, core: &CoreToFetch) -> &[u32] {
        self.cores.get(core.path().to_string_lossy().as_ref()).map(Vec::as_slice).unwrap_or_default()
    }

    /// This one goes there now.
    fn add(library: &Path, core: &CoreToFetch, crc: u32) -> Result<()> {
        let file = Self::file(library);
        let _turn = Turn::wait(&file);
        let mut all = Self::open(library);
        let there = all.ours(core).filter(|there| *there != crc);
        all.cores.insert(core.path().to_string_lossy().into_owned(), there.into_iter().chain([crc]).collect());
        write_private(&file, serde_json::to_string_pretty(&all)?.as_bytes())
    }

    /// The sum of the core that is there, if a Crumpet app put it there and the person has not
    /// locked it.
    fn ours(&self, core: &CoreToFetch) -> Option<u32> {
        let sums = self.sums(core);
        if sums.is_empty() || core.is_locked() {
            return None;
        }
        sum_of(&core.path()).ok().filter(|sum| sums.contains(sum))
    }
}

/// The CRC-32 of a file. (Not of what a link leads to, which is somebody else's.)
fn sum_of(path: &Path) -> std::io::Result<u32> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let (mut file, mut sum) = (std::fs::File::open(path)?, flate2::Crc::new());
    let mut part = vec![0; 1 << 16];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(sum.sum()),
            came => sum.update(&part[..came]),
        }
    }
}

/// A core there is a newer version of.
#[derive(Clone, Debug, PartialEq)]
pub struct Newer {
    pub here: CoreHere,
    /// The sum (CRC-32) of that version.
    pub sum: u32,
}

/// Of the cores that are here, those a Crumpet app fetched and that there is a newer one of
/// now. Asks the server only where there is one of those. Reads files: not on the thread that
/// draws. `library` is where the library is kept.
pub fn newer(http: Arc<dyn Http>, library: &Path, here: Vec<CoreHere>) -> Result<Vec<Newer>> {
    let fetched = Fetched::open(library);
    let http = Now(http);
    let mut lists: BTreeMap<String, String> = BTreeMap::new();
    let mut found = Vec::new();
    for here in here.into_iter().filter(|here| !fetched.sums(&here.core).is_empty() && !here.core.is_locked()) {
        let core = &here.core;
        if !lists.contains_key(&core.from) {
            let list = format!("{}.index-extended", core.from); // (not shown)
            lists.insert(core.from.clone(), http.get(&list)?);
        }
        let Some(sum) = listed(&lists[&core.from], &format!("{}.zip", core.file)) else { continue }; // (not shown)
                                                                                                     // (The file itself is read only where it may be another: some are very large.)
        if fetched.sums(core) != [sum] && fetched.ours(core).is_some_and(|there| there != sum) {
            found.push(Newer { here, sum });
        }
    }
    Ok(found)
}

/// Of these, those that are still to bring up to date: another window or app may have done it
/// since, or the person updated or locked one in RetroArch. Asks nobody, and reads files.
pub fn still_newer(library: &Path, found: Vec<Newer>) -> Vec<Newer> {
    let fetched = Fetched::open(library);
    found.into_iter().filter(|one| fetched.ours(&one.here.core).is_some_and(|there| there != one.sum)).collect()
}

/// Put the newest in place of one that [`newer`] named, and say whether it was: not where that
/// one became the person's own meanwhile. The one that is there stays where the newest does
/// not come.
pub fn renew(
    http: Arc<dyn Http>,
    library: &Path,
    core: &CoreToFetch,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<bool> {
    match Fetched::open(library).ours(core) {
        Some(_) => fetch(http, library, core, progress),
        None => Ok(false),
    }
}

/// Fetch it and put it where RetroArch finds it. `progress` is told what came of how much,
/// and stops it with a no. `library` is where the library is kept. Says whether it was put
/// there: a core of the person's own that is there, or came meanwhile, stays.
pub fn fetch(
    http: Arc<dyn Http>,
    library: &Path,
    core: &CoreToFetch,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<bool> {
    // (The cores are made anew each day: a list from yesterday would not fit what comes.)
    let http = Now(http);
    let list = http.get(&format!("{}.index-extended", core.from))?; // (not shown)
    let packed_name = format!("{}.zip", core.file); // (not shown)
    let crc = listed(&list, &packed_name)
        .ok_or_else(|| Told::new("RetroArch's makers have no core for these games just now."))?;
    std::fs::create_dir_all(&core.into)?;
    // (Beside where it goes, so that it is moved there in one step; and of names RetroArch
    // takes for no core.)
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let own = format!("{}-{}", std::process::id(), now.as_nanos());
    let packed = core.into.join(format!(".{packed_name}.{own}"));
    let fresh = core.into.join(format!(".{}.{own}", core.file));
    clear_left(&core.into, &core.file);
    let done = http
        .download(&format!("{}{packed_name}", core.from), &packed, progress)
        .and_then(|_| unpack(&packed, &core.file, crc, &fresh))
        .and_then(|()| {
            let path = core.path();
            // (A link that leads nowhere is there too.)
            let there = std::fs::symlink_metadata(&path).is_ok();
            if there && Fetched::open(library).ours(core).is_none() {
                return Ok(false);
            }
            // (Written down before: were it cut off in between, the one that is there is still
            // known for one of ours. Where it cannot be, the core is as good, and is only
            // never brought up to date.)
            let _ = Fetched::add(library, core, crc);
            std::fs::rename(&fresh, &path).map_err(|e| in_use(e, &path))?;
            Ok(true)
        });
    let _ = std::fs::remove_file(&packed);
    let _ = std::fs::remove_file(&fresh);
    done
}

/// Windows does not let go of a core that RetroArch has open.
fn in_use(e: std::io::Error, core: &Path) -> Error {
    match cfg!(windows) && core.exists() && matches!(e.raw_os_error(), Some(5 | 32)) {
        true => Told::new("What plays these games is in use.").detail("Close RetroArch, then try again.").into(),
        false => e.into(),
    }
}

/// What a fetch that was cut off left there, a day ago or more: another may be going now.
fn clear_left(folder: &Path, file: &str) {
    let day = Duration::from_secs(24 * 3600);
    let old = |entry: &std::fs::DirEntry| {
        let changed = entry.metadata().and_then(|about| about.modified()).ok();
        changed.and_then(|at| at.elapsed().ok()).is_some_and(|age| age > day)
    };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_str().is_some_and(|name| name.starts_with(&format!(".{file}.")));
        if ours && old(&entry) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What the list says the core's CRC-32 is. Its lines are "2026-12-29 cedfd54e mesen_libretro.so.zip".
fn listed(list: &str, name: &str) -> Option<u32> {
    list.lines().find_map(|line| {
        let mut words = line.split_whitespace().skip(1);
        let crc = u32::from_str_radix(words.next()?, 16).ok()?;
        (words.next()? == name).then_some(crc)
    })
}

/// The one file of this name in the package, if it is what the list says.
fn unpack(packed: &Path, name: &str, crc: u32, to: &Path) -> Result<()> {
    let damaged = || {
        Error::from(
            Told::new("What plays these games came damaged, so it was not put in.").detail("Try again in a while."),
        )
    };
    let mut zip = zip::ZipArchive::new(std::fs::File::open(packed)?).map_err(|_| damaged())?;
    let entry = zip.by_name(name).map_err(|_| damaged())?;
    // (What is read is compared with the package's own sum as it is unpacked, by `zip`.)
    if entry.crc32() != crc || entry.size() > LARGEST {
        return Err(damaged());
    }
    let mut file = std::fs::File::create(to)?;
    let size = entry.size();
    let (mut entry, mut came, mut part) = (entry.take(LARGEST), 0, vec![0; 1 << 16]);
    loop {
        // (What cannot be read came damaged. What cannot be written is this device's trouble.)
        let read = entry.read(&mut part).map_err(|_| damaged())?;
        if read == 0 {
            break;
        }
        file.write_all(&part[..read])?;
        came += read as u64;
    }
    file.sync_all()?;
    if came != size {
        return Err(damaged());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a list and a package.
    struct Server {
        list: String,
        packed: Vec<u8>,
    }

    impl Http for Server {
        fn get(&self, url: &str) -> Result<String> {
            assert_eq!(url, "https://cores.example/latest/.index-extended");
            Ok(self.list.clone())
        }

        fn download(
            &self,
            url: &str,
            dest: &Path,
            progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            assert_eq!(url, "https://cores.example/latest/moss_libretro.so.zip");
            if !progress(1, Some(2)) {
                std::fs::write(dest, b"half")?;
                return Err(Error::Cancelled);
            }
            std::fs::write(dest, &self.packed)?;
            Ok(String::new())
        }
    }

    fn packed(name: &str, what: &[u8]) -> (Vec<u8>, u32) {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(what).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let crc = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap().by_index(0).unwrap().crc32();
        (bytes, crc)
    }

    fn core(name: &str) -> CoreToFetch {
        let into: PathBuf = std::env::temp_dir().join(format!("crumpet-cores-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&into);
        CoreToFetch { from: "https://cores.example/latest/".into(), file: "moss_libretro.so".into(), into }
    }

    /// Beside the folder of cores.
    fn library(core: &CoreToFetch) -> PathBuf {
        core.into.with_extension("kept").join("library.json")
    }

    fn done(core: &CoreToFetch) {
        let _ = std::fs::remove_dir_all(&core.into);
        let _ = std::fs::remove_dir_all(core.into.with_extension("kept"));
    }

    /// A server that has this one, made on this day.
    fn has(what: &[u8], day: u32) -> Arc<Server> {
        let (packed, crc) = packed("moss_libretro.so", what);
        Arc::new(Server { list: format!("2026-12-{day} {crc:08x} moss_libretro.so.zip\n"), packed })
    }

    fn left(core: &CoreToFetch) -> Vec<String> {
        let entries = std::fs::read_dir(&core.into).unwrap().flatten();
        entries.map(|entry| entry.file_name().to_string_lossy().to_string()).collect()
    }

    #[test]
    fn a_core_goes_where_retroarch_keeps_its_own() {
        let core = core("in");
        let (packed, crc) = packed("moss_libretro.so", b"plays moss");
        let list = format!("2026-12-29 00000001 amoss_libretro.so.zip\n2026-12-29 {crc:08x} moss_libretro.so.zip\n");
        let server = Arc::new(Server { list, packed });
        fetch(server.clone(), &library(&core), &core, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(core.into.join("moss_libretro.so")).unwrap(), b"plays moss");
        assert_eq!(left(&core), ["moss_libretro.so"], "and nothing else is left there");
        // What was left by one that was cut off goes, and what one is fetching now stays.
        let old = std::fs::File::create(core.into.join(".moss_libretro.so.zip.1")).unwrap();
        old.set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600)).unwrap();
        std::fs::write(core.into.join(".moss_libretro.so.zip.2"), b"").unwrap();
        fetch(server.clone(), &library(&core), &core, &mut |_, _| true).unwrap();
        assert!(!left(&core).contains(&".moss_libretro.so.zip.1".into()) && left(&core).len() == 2);
        std::fs::remove_file(core.into.join(".moss_libretro.so.zip.2")).unwrap();
        // Stopped: what was there stays.
        assert!(matches!(fetch(server.clone(), &library(&core), &core, &mut |_, _| false), Err(Error::Cancelled)));
        assert_eq!(left(&core), ["moss_libretro.so"]);
        done(&core);
    }

    #[test]
    fn a_core_fetched_here_is_brought_up_to_date_and_the_persons_own_is_not() {
        let core = core("newer");
        let (library, path) = (library(&core), core.path());
        let here = || vec![CoreHere { core: core.clone(), systems: vec!["NES"] }];
        let is_newer = |server: &Arc<Server>| !newer(server.clone(), &library, here()).unwrap().is_empty();
        let still = |sum| !still_newer(&library, vec![Newer { here: here().remove(0), sum }]).is_empty();
        let now = || std::fs::read(&path).unwrap();
        fetch(has(b"first", 28), &library, &core, &mut |_, _| true).unwrap();
        // Made again the next day, and the same.
        assert!(!is_newer(&has(b"first", 29)));
        let second = has(b"second", 30);
        assert!(is_newer(&second));
        // Stopped: the one that was there stays, and is still ours.
        assert!(renew(second.clone(), &library, &core, &mut |_, _| false).is_err());
        assert!(now() == b"first" && is_newer(&second));
        renew(second.clone(), &library, &core, &mut |_, _| true).unwrap();
        assert!(now() == b"second" && !is_newer(&second) && left(&core).len() == 1);
        // Written down, and not put there: it was cut off, or RetroArch had the core open. More
        // than once, too, it is still ours and still an older one.
        let third = has(b"third", 31);
        let crc = listed(&third.list, "moss_libretro.so.zip").unwrap();
        for _ in 0..3 {
            Fetched::add(&library, &core, crc).unwrap();
            assert!(is_newer(&third) && is_newer(&has(b"fourth", 31)));
            assert!(still(crc) && !still(sum_of(&path).unwrap()));
        }
        // Locked in RetroArch, as either version of it does that.
        for lock in ["moss_libretro.lck", "moss_libretro.so.lck"] {
            std::fs::write(core.into.join(lock), b"").unwrap();
            assert!(!is_newer(&third), "{lock}");
            assert!(!renew(third.clone(), &library, &core, &mut |_, _| true).unwrap(), "{lock}");
            assert!(now() == b"second" && !still(0), "{lock}");
            std::fs::remove_file(core.into.join(lock)).unwrap();
        }
        assert!(renew(third.clone(), &library, &core, &mut |_, _| true).unwrap());
        assert!(now() == b"third" && !is_newer(&third));
        // Put in by the person since, or updated by RetroArch itself: also while the newest is
        // on its way.
        let fourth = has(b"fourth", 31);
        let meanwhile = &mut |_, _| std::fs::write(&path, b"theirs").is_ok();
        assert!(!renew(fourth.clone(), &library, &core, meanwhile).unwrap());
        assert!(now() == b"theirs" && !is_newer(&fourth) && !still(0));
        assert!(!renew(fourth, &library, &core, &mut |_, _| true).unwrap());
        assert!(now() == b"theirs" && left(&core).len() == 1);
        done(&core);
    }

    /// Fails the test when it is asked anything.
    struct Nobody;

    impl Http for Nobody {
        fn get(&self, url: &str) -> Result<String> {
            panic!("asked for {url}");
        }

        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("asked for {url}");
        }
    }

    #[test]
    fn nobody_is_asked_where_no_core_was_fetched_here() {
        let core = core("theirs");
        std::fs::create_dir_all(&core.into).unwrap();
        std::fs::write(core.path(), b"theirs").unwrap();
        let here = vec![CoreHere { core: core.clone(), systems: vec!["NES"] }];
        assert!(newer(Arc::new(Nobody), &library(&core), here).unwrap().is_empty());
        done(&core);
    }

    #[test]
    fn what_is_not_as_the_list_says_is_not_put_in() {
        let core = core("bad");
        let (good, crc) = packed("moss_libretro.so", b"plays moss");
        let line = |crc: u32| format!("2026-12-29 {crc:08x} moss_libretro.so.zip\n");
        let other = packed("other.so", b"plays moss").0;
        for (list, packed) in [
            (line(crc ^ 1), good.clone()),
            (line(crc), other),
            (line(crc), good[..good.len() / 2].to_vec()),
            (String::new(), good),
        ] {
            assert!(fetch(Arc::new(Server { list, packed }), &library(&core), &core, &mut |_, _| true).is_err());
            assert!(!core.into.exists() || left(&core).is_empty());
        }
        done(&core);
    }
}
