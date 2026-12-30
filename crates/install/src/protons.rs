//! Proton-CachyOS, for the Windows programs a person chooses it for.
//!
//! `umu-run` fetches and renews two builds of Proton by itself: its own, built from Valve's,
//! and GE-Proton. Any other it takes from a folder it is pointed at. Proton-CachyOS
//! (<https://github.com/CachyOS/proton-cachyos>, Valve's Proton under its mix of open
//! licences) is one: this fetches it from its GitHub releases, checks it against the SHA-256
//! GitHub publishes for it, and keeps it beside the launcher:
//!
//! ```text
//! Applications/Windows/.protons/proton-cachyos-11.0-20261015-slr-x86_64/   a version of it
//! Applications/Windows/.protons/cachyos                                   the one in use (a link)
//! ```
//!
//! A program that is running keeps the version it was started with: a newer one goes in a
//! folder of its own, and the one before it stays until the next.

use crate::install::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::turn::Turn;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What people call it.
pub const CACHYOS: &str = "Proton-CachyOS";

const NEWEST: &str = "https://api.github.com/repos/CachyOS/proton-cachyos/releases/latest"; // (not shown)

/// One published build of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The name of its folder: "proton-cachyos-11.0-20261015-slr-x86_64".
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Build {
    /// "11.0-20261015".
    pub fn version(&self) -> &str {
        version_in(&self.name)
    }
}

fn version_in(name: &str) -> &str {
    let rest = name.strip_prefix("proton-cachyos-").unwrap_or(name);
    rest.split("-slr").next().unwrap_or(rest)
}

fn home(dirs: &Dirs) -> PathBuf {
    crate::winrun::root(dirs).join(".protons")
}

/// Where the one in use is, whether or not it is there.
pub(crate) fn link(root: &Path) -> PathBuf {
    root.join(".protons").join("cachyos")
}

/// The one in use, where it is here and whole, for the programs kept in `root`.
pub(crate) fn in_use(root: &Path) -> Option<PathBuf> {
    let folder = link(root).canonicalize().ok()?;
    is_whole(&folder).then_some(folder)
}

/// `umu-run` starts nothing without the first, and nothing starts without the second.
fn is_whole(folder: &Path) -> bool {
    ["toolmanifest.vdf", "proton"].iter().all(|file| folder.join(file).is_file())
    // (not shown)
}

/// The version that is here: "11.0-20261015".
pub fn here(dirs: &Dirs) -> Option<String> {
    let folder = in_use(&crate::winrun::root(dirs))?;
    Some(version_in(&folder.file_name()?.to_string_lossy()).to_string())
}

/// The newest version there is for this kind of processor (`std::env::consts::ARCH`).
pub fn newest(http: &dyn Http, arch: &str) -> Result<Build> {
    #[derive(Deserialize)]
    struct Release {
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
        #[serde(default)]
        size: u64,
        digest: Option<String>,
    }
    // (Not the builds for newer processors only, "x86_64_v3": its makers say to take the plain
    // one unless one knows better.)
    let ending = match arch {
        "aarch64" => "-slr-arm64.tar.xz",
        _ => "-slr-x86_64.tar.xz",
    };
    let release: Release = serde_json::from_str(&http.get(NEWEST)?)?;
    let found = release.assets.into_iter().find_map(|asset| {
        let name = asset.name.strip_suffix(".tar.xz").filter(|_| asset.name.ends_with(ending))?.to_string();
        // It becomes a folder's name.
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
        if !name.starts_with("proton-cachyos-") || !name.chars().all(plain) || name.contains("..") {
            return None;
        }
        let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?.to_string();
        Some(Build { name, url: asset.browser_download_url, sha256, size: asset.size })
    });
    found.ok_or_else(|| Error::NotFound(format!("{CACHYOS} has no build for this device.")))
}

/// One at a time, whichever Crumpet app it is (Market, Games, the command line): a second
/// would unpack into the same folder, or take away what the first puts there. `progress` is
/// asked meanwhile whether to go on waiting. (The lock is beside the folder, which
/// [`remove`] takes away whole.)
fn one_at_a_time(dirs: &Dirs, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Turn> {
    // (With no folder to keep the lock in there would be none.)
    std::fs::create_dir_all(crate::winrun::root(dirs))?;
    loop {
        match Turn::now(&home(dirs)) {
            Some(turn) => return Ok(turn),
            None if !progress(0, None) => return Err(Error::Cancelled),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Have it here: the newest, fetched where it is not. Where the newest cannot be had and
/// there is one, that one does. `progress` is told how much of the download has come.
pub fn put_in(http: &dyn Http, dirs: &Dirs, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<PathBuf> {
    let _one = one_at_a_time(dirs, progress)?;
    let had = in_use(&crate::winrun::root(dirs));
    let put = newest(http, std::env::consts::ARCH).and_then(|build| fetch(http, dirs, &build, progress));
    match (put, had) {
        (Err(Error::Cancelled), _) => Err(Error::Cancelled),
        (Err(e), Some(had)) => {
            crate::install::journal::note(format!("{CACHYOS} could not be updated: {e}"));
            Ok(had)
        }
        (done, _) => done,
    }
}

fn fetch(
    http: &dyn Http,
    dirs: &Dirs,
    build: &Build,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let home = home(dirs);
    let folder = home.join(&build.name);
    if is_whole(&folder) {
        point_at(&home, &build.name)?;
        return Ok(folder);
    }
    std::fs::create_dir_all(&home)?;
    let parcel = home.join("coming.tar.xz");
    let coming = home.join("coming");
    let clear = || {
        let _ = std::fs::remove_file(&parcel);
        let _ = std::fs::remove_dir_all(&coming);
    };
    clear();
    let unpacked = (|| {
        let known = (build.size > 0).then_some(build.size);
        let actual = http.download(&build.url, &parcel, &mut |done, total| progress(done, total.or(known)))?;
        if !actual.eq_ignore_ascii_case(&build.sha256) {
            return Err(Error::DigestMismatch { expected: build.sha256.clone(), actual });
        }
        unpack(&parcel, &coming, &mut || progress(build.size, known))?;
        // Everything is in one folder of its own.
        let inside = coming.join(&build.name);
        if !is_whole(&inside) {
            return Err(Error::Parse(format!("{CACHYOS} was not in the file that was fetched.")));
        }
        // On the disk before it is called whole: after a power cut there would be empty files.
        on_the_disk(&inside);
        // (Left by one that was cut short.)
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::rename(&inside, &folder)?;
        Ok(())
    })();
    clear();
    unpacked?;
    let before = home.join("cachyos").canonicalize().ok();
    point_at(&home, &build.name)?;
    tidy(&home, &[Some(folder.clone()), before]);
    Ok(folder)
}

/// Wait until everything written to the disk that `folder` is on is there.
fn on_the_disk(folder: &Path) {
    #[cfg(target_os = "linux")]
    if let Ok(folder) = std::fs::File::open(folder) {
        use std::os::fd::AsRawFd;
        // Safety: the descriptor is open for as long as the call takes.
        unsafe { libc::syncfs(folder.as_raw_fd()) };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = folder;
}

/// Unpack a `.tar.xz`. (The `tar` crate writes nothing outside `into`, whatever a name in the
/// archive says.)
fn unpack(parcel: &Path, into: &Path, going: &mut dyn FnMut() -> bool) -> Result<()> {
    std::fs::create_dir_all(into)?;
    let packed = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(parcel)?);
    let mut archive = tar::Archive::new(lzma_rust2::XzReader::new(packed, true));
    for entry in archive.entries()? {
        if !going() {
            return Err(Error::Cancelled);
        }
        entry?.unpack_in(into)?;
    }
    Ok(())
}

/// Make this version the one in use, in one step: a program may be starting.
fn point_at(home: &Path, name: &str) -> Result<()> {
    if home.join("cachyos").read_link().is_ok_and(|now| now == Path::new(name)) {
        return Ok(());
    }
    #[cfg(unix)]
    {
        let next = home.join("cachyos.next"); // (not shown)
        let _ = std::fs::remove_file(&next);
        std::os::unix::fs::symlink(name, &next)?;
        std::fs::rename(&next, home.join("cachyos"))?;
        Ok(())
    }
    #[cfg(not(unix))]
    Err(Error::Unsupported(format!("{CACHYOS} is for Linux."))) // (not shown)
}

/// Versions no longer wanted go: all but these.
fn tidy(home: &Path, keep: &[Option<PathBuf>]) {
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let named = entry.file_name().to_string_lossy().starts_with("proton-cachyos-");
        let kept = keep.iter().flatten().any(|one| one.file_name() == Some(&entry.file_name()));
        if named && !kept && !is_running(&entry.path()) && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Is it chosen for anything here: in general, or for one program?
pub fn is_chosen(dirs: &Dirs) -> bool {
    use crate::winrun::{app_choices, general_choices, root, Choices, Proton};
    let said = |file: &Path| Choices::read(file).proton == Proton::Cachyos;
    let folders = std::fs::read_dir(root(dirs)).into_iter().flatten().flatten();
    said(&general_choices(dirs)) || folders.map(|entry| app_choices(&entry.path())).any(|file| said(&file))
}

/// Is there something it is wanted for? Chosen in general, it is only where Windows programs
/// are `offered` (see `crumpet_fetch::switches::Switches::windows_apps`) or some are here:
/// switched off with none here, nothing is fetched or kept for them. The choice stays.
pub fn is_wanted(dirs: &Dirs, offered: bool) -> bool {
    use crate::winrun::{is_set_up, root};
    let programs =
        || std::fs::read_dir(root(dirs)).into_iter().flatten().flatten().any(|entry| is_set_up(&entry.path()));
    is_chosen(dirs) && (offered || programs())
}

/// Nothing is to run on it any more: what it takes on the disk (about 1.5 GB a version)
/// goes. Not while a program still runs on it, nor where it was chosen again meanwhile: the
/// next time does it then. (`offered` as in [`is_wanted`].)
pub fn remove(dirs: &Dirs, offered: bool) {
    let home = home(dirs);
    if !home.exists() {
        return;
    }
    let Some(_one) = Turn::now(&home) else { return };
    if !is_wanted(dirs, offered) && !is_running(&home) {
        let _ = std::fs::remove_dir_all(home);
    }
}

/// Was a program that is still running started from this folder? Proton is named where it was
/// started (`…/proton waitforexitandrun`), and Wine's own programs by the file they run.
fn is_running(folder: &Path) -> bool {
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let inside = format!("{}/", folder.display());
    let names_it = |process: PathBuf| {
        let told = std::fs::read(process.join("cmdline")).unwrap_or_default(); // (not shown)
        String::from_utf8_lossy(&told).contains(&inside)
            || std::fs::read_link(process.join("exe")).is_ok_and(|file| file.starts_with(&folder))
    };
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|entry| names_it(entry.path()))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::winrun::{general_choices, Choices, Proton};
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;

    const FIRST: &[u8] = include_bytes!("../testdata/proton-cachyos-1.tar.xz");
    const SECOND: &[u8] = include_bytes!("../testdata/proton-cachyos-2.tar.xz");

    /// Its releases as GitHub lists them, with version `.0` the newest. `.2`: does what is
    /// fetched match what GitHub says of it?
    struct GitHub(&'static str, &'static [u8], bool);

    impl Http for GitHub {
        fn get(&self, url: &str) -> Result<String> {
            assert_eq!(url, NEWEST);
            let sum = match self.2 {
                true => crumpet_fetch::http::hex(&Sha256::digest(self.1)),
                false => "0".repeat(64),
            };
            let asset = |file: &str| {
                format!(
                    r#"{{"name":"{file}","size":{},"digest":"sha256:{sum}","browser_download_url":"https://example.invalid/{file}"}}"#,
                    self.1.len()
                )
            };
            let name = format!("proton-cachyos-{}-slr", self.0);
            let files = ["arm64.sha512sum", "arm64.tar.xz", "x86_64.sha512sum", "x86_64_v3.tar.xz", "x86_64.tar.xz"];
            Ok(format!(r#"{{"assets":[{}]}}"#, files.map(|end| asset(&format!("{name}-{end}"))).join(",")))
        }
        fn download(&self, _: &str, dest: &Path, go: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::write(dest, self.1)?;
            if !go(self.1.len() as u64, None) {
                return Err(Error::Cancelled);
            }
            Ok(crumpet_fetch::http::hex(&Sha256::digest(self.1)))
        }
    }

    struct Offline;
    impl Http for Offline {
        fn get(&self, _: &str) -> Result<String> {
            Err(Error::Network("offline".into()))
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Network("offline".into()))
        }
    }

    /// A program that runs from this file until it is stopped. (The shell, waiting for a line:
    /// some systems' `sleep` ends at once under another name. Told its usual name, only the
    /// file it runs from says which it is.)
    fn a_game(program: &Path) -> std::process::Child {
        use std::os::unix::process::CommandExt;
        std::fs::copy("/bin/sh", program).unwrap();
        crate::install::not_while_busy(|| {
            let mut game = std::process::Command::new(program);
            game.arg0("sh").args(["-c", "read _"]).stdin(std::process::Stdio::piped()).spawn()
        })
        .unwrap()
    }

    fn dirs(name: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("crumpet-protons-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Dirs { applications: root.join("Applications"), ..Dirs::for_current_user() }
    }

    #[test]
    fn the_plain_build_for_this_processor_is_the_one_taken() {
        let github = GitHub("11.0-20261015", FIRST, true);
        let build = newest(&github, "x86_64").unwrap();
        assert_eq!(build.name, "proton-cachyos-11.0-20261015-slr-x86_64");
        assert_eq!((build.version(), build.size), ("11.0-20261015", FIRST.len() as u64));
        assert_eq!(newest(&github, "aarch64").unwrap().name, "proton-cachyos-11.0-20261015-slr-arm64");
        assert!(newest(&GitHub("../../evil", FIRST, true), "x86_64").is_err(), "a name that leads elsewhere");
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn it_is_checked_put_in_and_renewed_and_the_one_before_is_kept_a_while() {
        let dirs = dirs("put-in");
        let home = home(&dirs);
        let mut on = |_: u64, _: Option<u64>| true;
        let kept = || {
            let folders = std::fs::read_dir(&home).into_iter().flatten().flatten();
            let mut names: Vec<_> = folders.map(|entry| entry.file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        // Not what GitHub says it is: nothing of it stays.
        let wrong = put_in(&GitHub("11.0-1", FIRST, false), &dirs, &mut on);
        assert!(matches!(wrong, Err(Error::DigestMismatch { .. })), "{wrong:?}");
        assert!(kept().is_empty() && here(&dirs).is_none());
        // Stopped: the same.
        let stopped = put_in(&GitHub("11.0-1", FIRST, true), &dirs, &mut |_, _| false);
        assert!(matches!(stopped, Err(Error::Cancelled)) && kept().is_empty());

        let folder = put_in(&GitHub("11.0-1", FIRST, true), &dirs, &mut on).unwrap();
        assert_eq!(here(&dirs).as_deref(), Some("11.0-1"));
        assert_eq!(std::fs::metadata(folder.join("proton")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read(folder.join("files/bin/wine")).unwrap(), b"wine", "its links are there");
        assert!(!home.join("evil").exists() && !crate::winrun::root(&dirs).join("evil").exists());
        // The network gone, the one that is here does.
        assert_eq!(put_in(&Offline, &dirs, &mut on).unwrap().canonicalize().unwrap(), folder);

        // The newest is here already: nothing is fetched, nor put in its place.
        let fetched = std::cell::Cell::new(false);
        std::fs::write(folder.join("mark"), "").unwrap();
        let mut hears = |_: u64, _: Option<u64>| {
            fetched.set(true);
            true
        };
        assert_eq!(put_in(&GitHub("11.0-1", FIRST, true), &dirs, &mut hears).unwrap(), folder);
        assert!(!fetched.get() && folder.join("mark").is_file());
        // Older ones go as a newer one comes, but for one that a program still runs on.
        let old = |version: &str| {
            let folder = home.join(format!("proton-cachyos-{version}-slr-x86_64"));
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        old("10.0-1");
        let played = old("10.0-2").join("game");
        let mut game = a_game(&played);
        // Stopped while it is unpacked: the one that is here stays in use.
        let asked = std::cell::Cell::new(0);
        let stopped = put_in(&GitHub("11.0-2", SECOND, true), &dirs, &mut |_, _| {
            asked.set(asked.get() + 1);
            asked.get() < 3
        });
        assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
        assert_eq!(here(&dirs).as_deref(), Some("11.0-1"));
        put_in(&GitHub("11.0-2", SECOND, true), &dirs, &mut on).unwrap();
        assert_eq!(here(&dirs).as_deref(), Some("11.0-2"));
        game.kill().unwrap();
        game.wait().unwrap();
        let mut left = kept();
        assert_eq!(left.remove(1), "proton-cachyos-10.0-2-slr-x86_64", "a game runs on it");
        std::fs::remove_dir_all(played.parent().unwrap()).unwrap();
        let both = ["cachyos", "proton-cachyos-11.0-1-slr-x86_64", "proton-cachyos-11.0-2-slr-x86_64"];
        assert_eq!(left, both, "a program may still run on the one before");
        // Not while a program runs on it, nor while it is chosen.
        let program = folder.join("files/bin/game");
        let mut game = a_game(&program);
        remove(&dirs, true);
        assert!(here(&dirs).is_some(), "a game still runs on it");
        game.kill().unwrap();
        game.wait().unwrap();
        let chosen = Choices { proton: Proton::Cachyos, ..Choices::default() };
        chosen.write(&general_choices(&dirs)).unwrap();
        remove(&dirs, true);
        assert!(here(&dirs).is_some(), "it was chosen again");
        Choices::default().write(&general_choices(&dirs)).unwrap();

        // While another is at it, waiting can be given up.
        {
            let _other = one_at_a_time(&dirs, &mut on).unwrap();
            let given_up = put_in(&Offline, &dirs, &mut |_, _| false);
            assert!(matches!(given_up, Err(Error::Cancelled)), "{given_up:?}");
        }
        remove(&dirs, true);
        assert!(here(&dirs).is_none() && !home.exists());
        let _ = std::fs::remove_dir_all(dirs.applications.parent().unwrap());
    }

    /// Chosen, a program starts on it; and on the one it would have without that choice where
    /// it is not here (any more).
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn a_program_starts_on_it_where_it_is_chosen_and_here() {
        use crate::winrun::{app_choices, general_choices, proton_for, root, write_launcher, Choices, Proton};
        let dirs = dirs("starts");
        let folder = root(&dirs).join("some app");
        std::fs::create_dir_all(folder.join("prefix")).unwrap();
        let runner = dirs.applications.join("umu-run");
        std::fs::write(&runner, "#!/bin/sh\necho \"${PROTONPATH:-standard}\" > \"$WINEPREFIX/../ran\"\n").unwrap();
        std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launcher = write_launcher(&folder, &runner, Path::new("/somewhere/app.exe")).unwrap();
        let ran = || {
            let mut run = std::process::Command::new(&launcher);
            assert!(crate::install::not_while_busy(|| run.env_remove("PROTONPATH").status()).unwrap().success());
            std::fs::read_to_string(folder.join("ran")).unwrap().trim().to_string()
        };
        let cachyos = Choices { proton: Proton::Cachyos, ..Choices::default() };
        assert!(!is_chosen(&dirs));
        cachyos.write(&app_choices(&folder)).unwrap();
        assert_eq!(Choices::read(&app_choices(&folder)), cachyos);
        assert!(is_chosen(&dirs));
        assert_eq!(ran(), "standard", "not here");
        put_in(&GitHub("11.0-1", FIRST, true), &dirs, &mut |_, _| true).unwrap();
        assert_eq!(Path::new(&ran()).canonicalize().unwrap(), in_use(&root(&dirs)).unwrap());
        assert_eq!(proton_for(&folder), Some(CACHYOS));
        // In general, and another for this program.
        cachyos.write(&general_choices(&dirs)).unwrap();
        Choices { proton: Proton::Ge, ..Choices::default() }.write(&app_choices(&folder)).unwrap();
        assert!(is_chosen(&dirs));
        assert_eq!(ran(), "GE-Proton");
        // With Windows programs switched off it is still wanted for those that are here, and
        // once none is, no more. The choice stays, for when they are switched on again.
        assert!(is_wanted(&dirs, false));
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(is_chosen(&dirs) && is_wanted(&dirs, true) && !is_wanted(&dirs, false));
        remove(&dirs, true);
        assert!(here(&dirs).is_some());
        remove(&dirs, false);
        assert!(here(&dirs).is_none() && is_chosen(&dirs));
        let _ = std::fs::remove_dir_all(dirs.applications.parent().unwrap());
    }

    /// A program is set up on the Proton it is then started on: this one where it is chosen and
    /// can be had, else the one chosen in general.
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn a_program_is_set_up_on_the_one_it_starts_on() {
        use crate::winrun::{app_choices, install_in, proton_for, root};
        /// GitHub, or nothing at all; and no list of run recipes.
        struct Net(bool);
        impl Http for Net {
            fn get(&self, url: &str) -> Result<String> {
                match self.0 && url == NEWEST {
                    true => GitHub("11.0-1", FIRST, true).get(url),
                    false => Err(Error::NotFound(url.to_string())),
                }
            }
            fn download(&self, url: &str, to: &Path, go: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                GitHub("11.0-1", FIRST, true).download(url, to, go)
            }
        }
        let mut dirs = dirs("set-up");
        let above = dirs.applications.parent().unwrap().to_path_buf();
        (dirs.config, dirs.cache, dirs.programs) = (above.join("config"), above.join("cache"), vec![above.join("bin")]);
        std::fs::create_dir_all(&dirs.programs[0]).unwrap();
        let says = "#!/bin/sh\necho \"${PROTONPATH:-standard}\" >> \"$WINEPREFIX/../ran\"\n\
            mkdir -p \"$WINEPREFIX/drive_c/Program Files/Thing\"\n\
            echo app > \"$WINEPREFIX/drive_c/Program Files/Thing/Thing.exe\"\n";
        crate::test_program::a_program(&dirs.programs[0].join("umu-run"), says);
        let installer = above.join("ThingSetup.exe");
        std::fs::write(&installer, b"MZ..some installer of no known kind..").unwrap();
        let folder = root(&dirs).join("thing");
        let set_up = |net: bool, goes_on: bool| {
            let _ = std::fs::remove_file(folder.join("ran"));
            let url = "https://example.org/ThingSetup.exe";
            let launcher = install_in(&folder, &Net(net), &dirs, url, &installer, &[], &mut |_, _| goes_on)?;
            let mut run = std::process::Command::new(launcher);
            assert!(crate::install::not_while_busy(|| run.env_remove("PROTONPATH").status()).unwrap().success());
            let ran = std::fs::read_to_string(folder.join("ran")).unwrap();
            Ok(ran.lines().map(|line| Path::new(line).canonicalize().unwrap_or(line.into())).collect::<Vec<_>>())
        };
        std::fs::create_dir_all(&folder).unwrap();
        Choices { proton: Proton::Cachyos, ..Choices::default() }.write(&app_choices(&folder)).unwrap();
        // It cannot be had, and nothing else is chosen; then another is, in general.
        let ran: Result<Vec<PathBuf>> = set_up(false, true);
        assert_eq!(ran.unwrap(), [Path::new("standard"), Path::new("standard")]);
        assert_eq!(proton_for(&folder), None);
        Choices { proton: Proton::Ge, ..Choices::default() }.write(&general_choices(&dirs)).unwrap();
        assert_eq!(set_up(false, true).unwrap(), [Path::new("GE-Proton"), Path::new("GE-Proton")]);
        assert_eq!(proton_for(&folder), Some("GE-Proton"));
        // Stopped while it is fetched, nothing is set up.
        assert!(matches!(set_up(true, false), Err(Error::Cancelled)) && !folder.join("ran").exists());
        // It is fetched, and both run on it.
        let ran = set_up(true, true).unwrap();
        let here = in_use(&root(&dirs)).unwrap();
        assert_eq!(ran, [here.clone(), here]);
        assert_eq!(proton_for(&folder), Some(CACHYOS));
        let _ = std::fs::remove_dir_all(&above);
    }

    /// Two Crumpet apps at once: the second waits, and does not take away what the first is
    /// putting there. (Each with a lock of its own on the same file, as two programs have.)
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn a_second_app_waits_for_the_first() {
        let dirs = dirs("two");
        std::fs::create_dir_all(crate::winrun::root(&dirs)).unwrap();
        let other = Turn::now(&home(&dirs)).unwrap();
        let waiting = home(&dirs).join("coming");
        std::fs::create_dir_all(&waiting).unwrap();
        remove(&dirs, true);
        assert!(waiting.is_dir(), "not taken away under the other's hands");
        let mut other = Some(other);
        let mut waited = 0;
        let put = put_in(&GitHub("11.0-1", FIRST, true), &dirs, &mut |_, _| {
            if other.is_some() {
                assert!(waiting.is_dir());
                waited += 1;
            }
            if waited == 2 {
                other = None;
            }
            true
        });
        assert!(put.is_ok() && waited == 2, "{put:?} {waited}");
        remove(&dirs, true);
        assert!(!home(&dirs).exists());
        let _ = std::fs::remove_dir_all(dirs.applications.parent().unwrap());
    }
}
