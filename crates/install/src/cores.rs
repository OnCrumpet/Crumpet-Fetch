//! A core for RetroArch, fetched for the person: what plays the games of one console.
//!
//! RetroArch comes without any, and has a menu that fetches them from its makers' own
//! server. Nobody should have to find that menu, so this does what it does: the core comes
//! from the same folder, is checked against the list there (a CRC-32 of the core, as
//! RetroArch compares them), and goes where RetroArch keeps its own. Which core, and
//! whether one may be fetched, is `crumpet_fetch::retro::retroarch`'s to say.
//!
//! [The list and the folders were read on 2026-12-30. libretro names no rule for other
//! programs that fetch from there, for or against.]

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{Http, Now};
use crumpet_fetch::retro::retroarch::CoreToFetch;
use crumpet_fetch::told::Told;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The most a core may be, unpacked. (The largest, MAME's, was about 400 MB.)
const LARGEST: u64 = 1 << 30;

/// Fetch it and put it where RetroArch finds it. `progress` is told what came of how much,
/// and stops it with a no.
pub fn fetch(
    http: Arc<dyn Http>,
    core: &CoreToFetch,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    // (The cores are made anew each day: a list from yesterday would not fit what comes.)
    let http = Now(http);
    let list = http.get(&format!("{}.index-extended", core.from))?; // (not shown)
    let packed_name = format!("{}.zip", core.file); // (not shown)
    let crc = listed(&list, &packed_name)
        .ok_or_else(|| Told::new("RetroArch's makers have no core for these games just now."))?;
    std::fs::create_dir_all(&core.into)?;
    // (Beside where it goes, so that it is moved there in one step; and of names RetroArch
    // takes for no core.)
    let own = std::process::id();
    let packed = core.into.join(format!(".{packed_name}.{own}"));
    let fresh = core.into.join(format!(".{}.{own}", core.file));
    clear_left(&core.into, &core.file);
    let done = http
        .download(&format!("{}{packed_name}", core.from), &packed, progress)
        .and_then(|_| unpack(&packed, &core.file, crc, &fresh))
        .and_then(|()| Ok(std::fs::rename(&fresh, core.into.join(&core.file))?));
    let _ = std::fs::remove_file(&packed);
    let _ = std::fs::remove_file(&fresh);
    done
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
    let came = std::io::copy(&mut entry.take(LARGEST), &mut file).map_err(|_| damaged())?;
    file.sync_all()?;
    if came != size {
        return Err(damaged());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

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
        fetch(server.clone(), &core, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(core.into.join("moss_libretro.so")).unwrap(), b"plays moss");
        assert_eq!(left(&core), ["moss_libretro.so"], "and nothing else is left there");
        // What was left by one that was cut off goes, and what one is fetching now stays.
        let old = std::fs::File::create(core.into.join(".moss_libretro.so.zip.1")).unwrap();
        old.set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600)).unwrap();
        std::fs::write(core.into.join(".moss_libretro.so.zip.2"), b"").unwrap();
        fetch(server.clone(), &core, &mut |_, _| true).unwrap();
        assert!(!left(&core).contains(&".moss_libretro.so.zip.1".into()) && left(&core).len() == 2);
        std::fs::remove_file(core.into.join(".moss_libretro.so.zip.2")).unwrap();
        // Stopped: what was there stays.
        assert!(matches!(fetch(server.clone(), &core, &mut |_, _| false), Err(Error::Cancelled)));
        assert_eq!(left(&core), ["moss_libretro.so"]);
        std::fs::remove_dir_all(&core.into).unwrap();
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
            assert!(fetch(Arc::new(Server { list, packed }), &core, &mut |_, _| true).is_err());
            assert!(!core.into.exists() || left(&core).is_empty());
        }
        let _ = std::fs::remove_dir_all(&core.into);
    }
}
