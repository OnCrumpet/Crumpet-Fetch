#[cfg(target_os = "linux")]
use super::super::launch::not_while_busy;
use super::super::tests::planning_and_installing::temp_dirs;
use super::*;
use std::sync::Mutex;

const KEY: &str = "made-up-key-of-ada";

/// Only one install at a time may have a sign-in lent to it here.
static ONE: Mutex<()> = Mutex::new(());

/// itch.io, and the place its files lie at, holding one file.
struct Itch(Vec<u8>);

impl Http for Itch {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
    fn signed_leads_to(&self, url: &str, authorization: &str) -> Result<String> {
        assert_eq!(
            (url, authorization),
            ("https://api.itch.io/uploads/81/download?download_key_id=91", format!("Bearer {KEY}").as_str())
        );
        Ok("https://files.example.net/one?good=1".into())
    }
    fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        assert_eq!(url, "https://files.example.net/one?good=1");
        std::fs::create_dir_all(dest.parent().unwrap())?;
        std::fs::write(dest, &self.0)?;
        Ok("0".repeat(64))
    }
}

fn a_file(name: &str, os: Os) -> Asset {
    let url = ItchDownload { game: 7, upload: 81, download_key: 91, os }.name();
    Asset { name: name.into(), size: 0, url, digest: None, info: None, adds_source: None, classic: false }
}

/// What is in an archive: a name, how it is marked, and what is in it. One marked `L` is a link.
type Held<'a> = &'a [(&'a str, u32, &'a [u8])];
const LINK: u32 = 0o120777;

fn zipped(held: Held) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, mode, what) in held {
        let how = zip::write::SimpleFileOptions::default().unix_permissions(mode & 0o777);
        if *mode == LINK {
            zip.add_symlink(*name, std::str::from_utf8(what).unwrap(), how).unwrap();
        } else {
            zip.start_file(*name, how).unwrap();
            zip.write_all(what).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

/// The same as a `.tar.gz`, each name written as it is, however bad.
fn tarred(held: Held) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, mode, what) in held {
        let mut header = tar::Header::new_gnu();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_mode(mode & 0o7777);
        if *mode == LINK {
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_link_name(std::str::from_utf8(what).unwrap()).unwrap();
        }
        header.set_size(if *mode == LINK { 0 } else { what.len() as u64 });
        header.set_cksum();
        tar.append(&header, if *mode == LINK { &[][..] } else { what }).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn unpacked(tag: &str, name: &str, archive: &[u8]) -> (PathBuf, Result<()>) {
    let root = std::env::temp_dir().join(format!("crumpet-itch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let fresh = root.join("game");
    std::fs::create_dir_all(&fresh).unwrap();
    std::fs::write(root.join("archive"), archive).unwrap();
    let done = unpack(&root.join("archive"), name, &fresh, MOST, &mut |_, _| true).map(|_| ());
    (fresh, done)
}

/// (But for the list of what a game brought, which is in the folder of each: see `carried`.)
fn everything_in(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(here) = folders.pop() {
        for entry in std::fs::read_dir(here).unwrap().flatten() {
            match entry.file_type().unwrap().is_dir() {
                true => folders.push(entry.path()),
                false if entry.file_name() == super::super::carried::LIST => {}
                false => found.push(entry.path().strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/")),
            }
        }
    }
    found.sort();
    found
}

#[test]
fn an_archives_names_and_links_stay_in_the_games_folder() {
    // (At a place from the top of the disk that is this test's own.)
    let out = std::env::temp_dir().join(format!("crumpet-itch-out-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let from_the_top = out.to_string_lossy().replace('\\', "/");
    let held: Held = &[
        ("game/run.sh", 0o644, b"#!/bin/sh\n"),
        ("../out.txt", 0o644, b"out"),
        (&from_the_top, 0o644, b"out"),
        ("game/../../out.txt", 0o644, b"out"),
        ("up", LINK, b".."),
        ("away", LINK, b"/etc"),
        ("round", LINK, b"game/../../elsewhere"),
        ("nowhere", LINK, b"not-there"),
        ("game/lib.so", LINK, b"lib.so.1"),
        ("game/lib.so.1", 0o644, b"a part"),
    ];
    for (tag, name, archive) in [("zip", "a.zip", zipped(held)), ("tar", "a.tar.gz", tarred(held))] {
        let (fresh, done) = unpacked(tag, name, &archive);
        done.unwrap();
        let mut whole = vec!["game/lib.so.1", "game/run.sh"];
        if cfg!(unix) {
            whole.insert(0, "game/lib.so");
        }
        assert_eq!(everything_in(&fresh), whole, "{tag}");
        assert_eq!(everything_in(fresh.parent().unwrap()).len(), whole.len() + 1, "{tag}: only the archive beside it");
        assert!(!out.exists());
        // A script packed without its mark is one all the same, and what is none is not.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name: &str| std::fs::metadata(fresh.join(name)).unwrap().permissions().mode() & 0o7111;
            assert_eq!((mode("game/run.sh"), mode("game/lib.so.1")), (0o111, 0), "{tag}");
        }
        let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
    }
}

#[test]
fn every_archive_it_says_it_unpacks_is_unpacked() {
    let xz = include_bytes!("../../../tests/fixtures/itch-game.tar.xz");
    let bz2 = include_bytes!("../../../tests/fixtures/itch-game.tar.bz2");
    // (Packed in pieces, as `pbzip2` does.)
    let streams = include_bytes!("../../../tests/fixtures/itch-game-streams.tar.bz2");
    let each = [("xz", "Game.TAR.XZ", &xz[..]), ("bz2", "game.tbz2", &bz2[..]), ("bz2s", "game.tar.bz2", &streams[..])];
    for (tag, name, archive) in each {
        assert!(crumpet_fetch::source::itch::unpacks(name));
        let (fresh, done) = unpacked(tag, name, archive);
        done.unwrap();
        assert_eq!(everything_in(&fresh), ["glasswing/data/moth.txt", "glasswing/glasswing.sh"]);
        assert_eq!(std::fs::read(fresh.join("glasswing/data/moth.txt")).unwrap().len(), 10_000);
        let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
    }
    for (tag, name) in [("n1", "a.zip"), ("n2", "a.tar.gz"), ("n3", "a.tar.xz"), ("n4", "a.tar.bz2")] {
        let (fresh, done) = unpacked(tag, name, b"<html>not an archive</html>");
        assert!(done.is_err(), "{name}");
        let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
    }
}

/// What an archive says of a file before the file itself is kept in memory: not without end.
#[test]
fn an_archive_that_says_without_end_of_a_file_is_given_up_on() {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::XHeader);
    header.set_path("more-of-the-next").unwrap();
    // (`<its own length> comment=aaa…` and a line's end, as such a record is written.)
    let length = 8 * A_NAME;
    let start = format!("{length} comment=");
    header.set_size(length);
    header.set_cksum();
    let filler = std::io::repeat(b'a').take(length - start.len() as u64 - 1);
    tar.append(&header, start.as_bytes().chain(filler).chain(&b"\n"[..])).unwrap();
    let mut header = tar::Header::new_gnu();
    header.set_path("a.txt").unwrap();
    header.set_size(1);
    header.set_cksum();
    tar.append(&header, &b"a"[..]).unwrap();
    let (fresh, done) = unpacked("name", "a.tgz", &tar.into_inner().unwrap().finish().unwrap());
    assert!(done.is_err());
    let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
}

#[test]
fn a_makers_own_words_are_read_and_nothing_else_in_them_followed() {
    let text = r#"
# how to start it
[[prereqs]]
name = "vcredist-2010-x64"
path = "not-an-action"

[[actions]]
name = "Manual" # a page
path = "https://example.org/manual"

[[actions]]
name = "play"
platform = 'windows'
path = "bin\\Glass{{EXT}}"
args = [
  "-w", # in a window
  'a "b"',
]
sandbox = true
[actions.locales.de]
name = "spielen"

[[actions]]
path = """many"""
"#;
    let read = actions_in(text);
    assert_eq!(read.len(), 2, "{read:?}");
    assert_eq!((read[0].name.as_str(), read[0].path.as_str()), ("Manual", "https://example.org/manual"));
    let play = ItchAction {
        name: "play".into(),
        path: "bin\\Glass{{EXT}}".into(),
        platform: "windows".into(),
        args: Some(vec!["-w".into(), "a \"b\"".into()]),
    };
    assert_eq!(read[1], play);

    let folder = std::env::temp_dir().join(format!("crumpet-itch-said-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("game/bin")).unwrap();
    std::fs::write(folder.join("game/bin/glass.exe"), b"MZ..").unwrap();
    std::fs::write(folder.join("game/readme.txt"), b"MZ..").unwrap();
    let said = |manifest: &str| {
        std::fs::write(folder.join("game/.itch.toml"), manifest).unwrap();
        said_by_its_maker(&folder, Os::Windows).pop().map(|(_, start)| start)
    };
    let start = said(text).unwrap();
    assert_eq!((start.program, start.words), (Path::new("game").join("bin").join("glass.exe"), play.args.unwrap()));
    std::fs::write(folder.join("out.exe"), b"MZ..").unwrap();
    // (With something beside the folder, that is not the only one any more.)
    std::fs::remove_file(folder.join("out.exe")).unwrap();
    std::fs::write(folder.with_extension("exe"), b"MZ..").unwrap();
    let beside = folder.file_name().unwrap().to_string_lossy().to_string();
    for elsewhere in [
        format!("../../{beside}.exe"),
        folder.with_extension("exe").to_string_lossy().replace('\\', "/"),
        "readme.txt".into(),
        "bin".into(),
        "https://example.org/a.exe".into(),
        "missing.exe".into(),
    ] {
        assert_eq!(said(&format!("[[actions]]\nname = \"play\"\npath = \"{elsewhere}\"")), None, "{elsewhere}");
    }
    assert_eq!(said("[[actions]]\npath = \"bin/glass.exe\"\nplatform = \"osx\""), None);
    // Told what, it does not say in a way that is read: then it is not known how it starts.
    for args in ["\"-w\"", "[\"-w\", 5]", "[\"-w\""] {
        assert_eq!(said(&format!("[[actions]]\npath = \"bin/glass.exe\"\nargs = {args}")), None, "{args}");
    }
    // An editor beside the game is not the game, unless it is called what starts it.
    std::fs::write(folder.join("game/editor.exe"), b"MZ, and the larger one").unwrap();
    let starts = |name: &str, path: &str| {
        let words = format!("[[actions]]\nname = \"{name}\"\npath = \"{path}\"\nargs = [\"-w\"]");
        std::fs::write(folder.join("game/.itch.toml"), words).unwrap();
        let start = start_in(&folder, Os::Windows, "itch:tarn/glass").unwrap();
        (start.program.file_name().unwrap().to_string_lossy().to_string(), start.words.len())
    };
    std::fs::write(folder.join("game/glass.exe"), b"MZ").unwrap();
    assert_eq!(starts("Editor", "editor.exe"), ("glass.exe".into(), 0));
    assert_eq!(starts("play", "editor.exe"), ("editor.exe".into(), 1));
    assert_eq!(starts("Glass", "glass.exe"), ("glass.exe".into(), 1), "and it is told what its maker says");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_file(folder.with_extension("exe"));
}

/// A program as this device would have it, `size` long.
fn elf(machine: u16, size: usize) -> Vec<u8> {
    let mut program = b"\x7fELF\x02\x01\x01".to_vec();
    program.resize(size.max(20), 0);
    program[16] = 2;
    program[18..20].copy_from_slice(&machine.to_le_bytes());
    program
}

#[test]
fn the_program_is_the_one_that_looks_most_like_the_game() {
    let folder = std::env::temp_dir().join(format!("crumpet-itch-guess-{}", std::process::id()));
    let guessed = |files: &[(&str, &[u8])], os: Os| {
        let _ = std::fs::remove_dir_all(&folder);
        for (name, what) in files {
            std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            std::fs::write(folder.join(name), what).unwrap();
        }
        let start = guess(&folder, os, "itch:tarn/glasswing");
        start.map(|start| start.program.to_string_lossy().replace('\\', "/"))
    };
    let unity: &[(&str, &[u8])] = &[
        ("g/UnityCrashHandler64.exe", b"MZ too, and the larger one"),
        ("g/Glass Wing.exe", b"MZ"),
        ("g/Tool.exe", b"MZ larger"),
        ("g/Data/Glasswing.exe", b"MZ"),
        ("g/Glasswing.txt", b"MZ"),
    ];
    assert_eq!(guessed(unity, Os::Windows).as_deref(), Some("g/Glass Wing.exe"));
    let helped: &[(&str, &[u8])] = &[("UnityCrashHandler64.exe", b"MZ the larger one"), ("Tide.exe", b"MZ")];
    assert_eq!(guessed(helped, Os::Windows).as_deref(), Some("Tide.exe"));
    let other = if cfg!(target_arch = "x86_64") { 183 } else { 62 };
    let here = if cfg!(target_arch = "x86_64") { 62 } else { 183 };
    let (small, large, foreign) = (elf(here, 100), elf(here, 900), elf(other, 5000));
    let native: &[(&str, &[u8])] = &[
        ("helper", &small),
        ("Main.x86_64", &large),
        ("glasswing.arm64", &foreign),
        ("libglasswing.so", &large),
        ("install-glasswing.sh", b"#!/bin/sh"),
        ("lib/glasswing", &small),
    ];
    assert_eq!(guessed(native, Os::Linux).as_deref(), Some("Main.x86_64"));
    // Its own script is there for a reason.
    let scripted: &[(&str, &[u8])] = &[("glasswing.x86_64", &large), ("run.sh", b"#!/bin/sh")];
    assert_eq!(guessed(scripted, Os::Linux).as_deref(), Some("run.sh"));
    assert_eq!(guessed(&[("index.html", b"<html>")], Os::Linux), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(target_os = "linux")]
#[test]
fn a_game_for_linux_is_set_up_updated_started_from_its_folder_and_removed_whole() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dirs = temp_dirs("itch-linux");
    let app = Some(ForApp { id: "itch:tarn/glasswing", here: None });
    let asset = a_file("Glasswing 1.zip", Os::Linux);
    let opened = Mutex::new(Vec::new());
    let open = |path: &Path| {
        opened.lock().unwrap().push(path.to_path_buf());
        Ok(())
    };
    let script = b"#!/bin/sh\nprintf '%s|' \"$PWD\" \"$@\"\n";
    let manifest = b"[[actions]]\nname = \"play\"\npath = \"bin/tide\"\nargs = [\"it's\", \"$HOME\"]\n";
    let one = zipped(&[("g/bin/tide", 0o644, script), ("g/.itch.toml", 0o644, manifest)]);
    let set_up = |held: Vec<u8>| carry_out(app, &Itch(held), &dirs, &asset, &open, &[], &mut |_, _| true);
    itch_account::take_back();
    let said = set_up(one.clone()).unwrap_err().to_string();
    assert!(said.contains("Sign in to itch.io"), "{said}");
    itch_account::lend(KEY.into());
    let done = set_up(one).unwrap();
    assert!(done.store_managed);
    let program = done.file.unwrap();
    let folder = folder_of(&dirs, &program).unwrap();
    let heard = |program: &Path| {
        let heard = not_while_busy(|| std::process::Command::new(program).arg("more").output()).unwrap();
        String::from_utf8(heard.stdout).unwrap()
    };
    assert_eq!(heard(&program), format!("{}|it's|$HOME|more|", folder.join("game/g/bin").display()));
    // Putting it into the menu asks the game nothing: it would be started.
    std::fs::write(folder.join("game/g/save.dat"), b"mine").unwrap();
    super::super::add_menu_entry(&dirs, "itch:tarn/glasswing", "Glasswing", &program).unwrap();
    // A newer version is the same place, keeps what the person has there, and where it cannot
    // be unpacked the older one stays.
    assert!(set_up(b"cut short".to_vec()).is_err());
    assert!(heard(&program).contains("it's"));
    let two = zipped(&[("g/glasswing.sh", 0o755, b"#!/bin/sh\nprintf two\n")]);
    let newer = set_up(two).unwrap().file.unwrap();
    assert_eq!((newer.clone(), heard(&newer).as_str()), (program.clone(), "two"));
    assert_eq!(std::fs::read(folder.join("game/g/save.dat")).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&dirs.downloads).unwrap().count(), 0, "the archive is not kept");
    assert!(opened.lock().unwrap().is_empty());
    // Nothing in it starts it: shown, and not said to be installed.
    let page = zipped(&[("index.html", 0o644, b"<html>")]);
    let other = Some(ForApp { id: "itch:tarn/other", here: None });
    let shown = carry_out(other, &Itch(page), &dirs, &asset, &open, &[], &mut |_, _| true).unwrap();
    itch_account::take_back();
    assert!(!shown.store_managed && opened.lock().unwrap().len() == 1);
    assert!(super::super::remove_placed(&dirs, &program) && !folder.exists());
    // It can be removed all the same.
    let unpacked = shown.file.unwrap();
    assert!(unpacked.is_dir());
    assert!(super::super::remove_app(&dirs, &Default::default(), &an_entry("itch:tarn/other", &unpacked, false)));
    assert_eq!(everything_in(&dirs.applications.join("itch")), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn a_game_for_windows_gets_a_windows_of_its_own_and_is_not_started_by_installing_it() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut dirs = temp_dirs("itch-windows");
    let runner = dirs.cache.join("programs");
    dirs.programs = vec![runner.clone()];
    std::fs::create_dir_all(&runner).unwrap();
    // A stand-in for Proton: leaves a mark where it is, and says what it was given.
    let says = "#!/bin/sh\ntouch \"$(dirname \"$0\")/was-run\"\nprintf '%s|' \"$PWD\" \"$@\"\n";
    crate::test_program::a_program(&runner.join("umu-run"), says);
    let app = Some(ForApp { id: "itch:tarn/glasswing", here: None });
    itch_account::lend(KEY.into());
    let set_up = |name: &str, held: Vec<u8>| {
        carry_out(app, &Itch(held), &dirs, &a_file(name, Os::Windows), &|_| Ok(()), &[], &mut |_, _| true)
    };
    let alone = set_up("Glasswing.exe", b"MZ one program".to_vec()).unwrap().file.unwrap();
    let home = crate::winrun::folder_of(&dirs, &alone).unwrap();
    assert!(home.join("game/Glasswing.exe").is_file() && home.join("prefix").is_dir());
    let zip = zipped(&[("Glasswing/Glasswing.exe", 0o644, b"MZ in a folder"), ("Glasswing/a.pak", 0o644, b"a")]);
    let program = set_up("glasswing-win.zip", zip).unwrap().file.unwrap();
    let refused = set_up("Glasswing.exe", b"<html>an error</html>".to_vec());
    itch_account::take_back();
    assert_eq!(program, alone, "a newer version is started by the same");
    assert!(refused.is_err() && !runner.join("was-run").exists(), "nothing was run to install it");
    let heard = not_while_busy(|| std::process::Command::new(&program).output()).unwrap();
    let game = home.join("game/Glasswing");
    let wanted = format!("{}|{}|", game.display(), game.join("Glasswing.exe").display());
    assert_eq!(String::from_utf8(heard.stdout).unwrap(), wanted);
    assert!(super::super::remove_placed(&dirs, &program) && !home.exists());
    let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
}

/// An AppImage, a package or a phone's app from itch.io goes the way each of them always
/// goes: only its address is asked of itch.io first.
#[test]
fn any_other_file_is_fetched_with_the_sign_in_too() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dirs = temp_dirs("itch-other");
    let asset = a_file("Glasswing.dmg", Os::MacOs);
    let saved = |http: &Itch| {
        super::super::execute(&super::super::save_only(), &asset, http, &dirs, &|_| Ok(()), &mut |_, _| true)
    };
    itch_account::take_back();
    assert!(saved(&Itch(Vec::new())).unwrap_err().to_string().contains("Sign in to itch.io"));
    itch_account::lend(KEY.into());
    let done = saved(&Itch(b"a disk".to_vec()));
    itch_account::take_back();
    assert_eq!(std::fs::read(done.unwrap().file.unwrap()).unwrap(), b"a disk");
    let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
}

/// What the library has of a game that `path` starts.
#[cfg(target_os = "linux")]
fn an_entry(id: &str, path: &Path, store_managed: bool) -> crumpet_fetch::library::InstalledApp {
    let app = crumpet_fetch::model::AppSummary::new(crumpet_fetch::model::AppId::parse(id).unwrap(), "Glasswing");
    let mut entry = crumpet_fetch::library::InstalledApp::new(&app, "1.0", "Game", "a.zip", 0);
    entry.path = Some(path.display().to_string());
    entry.store_managed = store_managed;
    entry
}

#[test]
fn a_second_name_for_a_file_stays_in_the_folder() {
    let out = std::env::temp_dir().join(format!("crumpet-itch-another-{}", std::process::id()));
    std::fs::write(&out, b"the person's own").unwrap();
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    let mut put = |name: &str, link: Option<&str>, what: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_path(name).unwrap();
        header.set_mode(0o644);
        if let Some(link) = link {
            header.set_entry_type(tar::EntryType::Link);
            header.as_gnu_mut().unwrap().linkname[..link.len()].copy_from_slice(link.as_bytes());
        }
        header.set_size(what.len() as u64);
        header.set_cksum();
        tar.append(&header, what).unwrap();
    };
    put("g/one", None, b"one");
    put("g/two", Some("g/one"), b"");
    put("g/taken", Some(out.to_str().unwrap()), b"");
    put("g/up", Some("../archive"), b"");
    let (fresh, done) = unpacked("hard", "a.tgz", &tar.into_inner().unwrap().finish().unwrap());
    done.unwrap();
    assert_eq!(everything_in(&fresh), ["g/one", "g/two"]);
    assert_eq!(std::fs::read(fresh.join("g/two")).unwrap(), b"one");
    let _ = std::fs::remove_dir_all(fresh.parent().unwrap());
    let _ = std::fs::remove_file(&out);
}

#[test]
fn unpacking_ends_when_it_is_stopped_and_at_more_than_a_game_can_be() {
    let root = std::env::temp_dir().join(format!("crumpet-itch-ends-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("game")).unwrap();
    let held: Held = &[("a", 0o644, b"aaaaa"), ("b", 0o644, b"bbbbb"), ("c", 0o644, b"ccccc")];
    std::fs::write(root.join("a.zip"), zipped(held)).unwrap();
    std::fs::write(root.join("a.tgz"), tarred(held)).unwrap();
    for name in ["a.zip", "a.tgz"] {
        let with = |bytes: u64, files: usize, on: bool| {
            unpack(&root.join(name), name, &root.join("game"), Most { bytes, files }, &mut |_, _| on)
        };
        assert!(matches!(with(100, 10, false), Err(Error::Cancelled)), "{name}");
        assert!(with(15, 3, true).is_ok(), "{name}");
        assert!(with(14, 3, true).is_err() && with(15, 2, true).is_err(), "{name}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_name_that_is_none_to_windows_is_known() {
    for odd in ["CON", "con.txt", "Nul", "aux .txt", "COM1", "lpt9.log", "COM\u{b9}", "a.txt:b", "c:", "end.", "end "] {
        assert!(means_another(odd), "{odd}");
    }
    for plain in ["console", "com", "com10", "glass.exe", ".itch.toml", "nullify", "a b.txt"] {
        assert!(!means_another(plain), "{plain}");
    }
    assert_eq!(plain(Path::new("game/con.txt")).is_none(), cfg!(windows));
}

/// Nothing of the person's, nor what opens the file, is anywhere but where it belongs.
#[cfg(target_os = "linux")]
#[test]
fn setting_up_notes_no_key_leaves_no_file_starts_nothing_and_stays_in_its_folder() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dirs = temp_dirs("itch-tidy");
    let app = Some(ForApp { id: "itch:tarn/glasswing", here: None });
    let set_up = |name: &str, held: Vec<u8>| {
        carry_out(app, &Itch(held), &dirs, &a_file(name, Os::Linux), &|_| Ok(()), &[], &mut |_, _| true)
    };
    itch_account::lend(KEY.into());
    let script = b"#!/bin/sh\ntouch \"$(dirname \"$0\")/was-run\"\n";
    let (done, said) = super::super::journal::keep(|| set_up("../../../../up.sh", script.to_vec()));
    let said = said.join("\n");
    assert!(!said.is_empty() && !said.contains("good=1") && !said.contains(KEY), "{said}");
    let program = done.unwrap().file.unwrap();
    let home = folder_of(&dirs, &program).unwrap();
    let inside = everything_in(&home);
    assert!(inside.iter().any(|name| name.starts_with("game/") && name.ends_with("up.sh")), "{inside:?}");
    super::super::add_menu_entry(&dirs, "itch:tarn/glasswing", "Glasswing", &program).unwrap();
    assert!(!home.join("game/was-run").exists(), "putting it in the menu started it");
    assert!(set_up("b.zip", b"not an archive".to_vec()).is_err());
    // Where the file does not come, what is said of it names the place and no more.
    struct Broken;
    impl Http for Broken {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
        fn signed_leads_to(&self, _: &str, _: &str) -> Result<String> {
            Ok("https://files.example.net/one?good=1".into())
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Unsupported(format!("{url} is larger than it may be.")))
        }
    }
    let asset = a_file("c.zip", Os::Linux);
    let alone = carry_out(app, &Broken, &dirs, &asset, &|_| Ok(()), &[], &mut |_, _| true).unwrap_err();
    let saved =
        super::super::execute(&super::super::save_only(), &asset, &Broken, &dirs, &|_| Ok(()), &mut |_, _| true);
    itch_account::take_back();
    for error in [alone, saved.unwrap_err()] {
        assert_eq!(error.to_string(), "files.example.net is larger than it may be.");
    }
    assert_eq!(std::fs::read_dir(&dirs.downloads).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
}

/// A game for Linux, set up in folders of the test's own again and again.
#[cfg(target_os = "linux")]
struct Shop {
    dirs: Dirs,
    id: &'static str,
    _one: std::sync::MutexGuard<'static, ()>,
}

#[cfg(target_os = "linux")]
impl Shop {
    fn new(tag: &str) -> Shop {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        itch_account::lend(KEY.into());
        Shop { dirs: temp_dirs(tag), id: "itch:tarn/glasswing", _one }
    }

    /// With a stand-in for Proton, which does `more` when it is started.
    fn with_proton(tag: &str, more: &str) -> Shop {
        let mut shop = Shop::new(tag);
        let runner = shop.dirs.cache.join("programs");
        shop.dirs.programs = vec![runner.clone()];
        std::fs::create_dir_all(&runner).unwrap();
        let says = format!("#!/bin/sh\necho \"$@\" >> \"$WINEPREFIX/../told\"\n{more}");
        crate::test_program::a_program(&runner.join("umu-run"), &says);
        shop
    }

    fn set_up(&self, name: &str, os: Os, held: Vec<u8>) -> Result<Outcome> {
        let app = Some(ForApp { id: self.id, here: None });
        carry_out(app, &Itch(held), &self.dirs, &a_file(name, os), &|_| Ok(()), &[], &mut |_, _| true)
    }

    fn linux(&self, held: Held) -> Result<PathBuf> {
        self.set_up("a.zip", Os::Linux, zipped(held)).map(|done| done.file.unwrap())
    }
}

#[cfg(target_os = "linux")]
impl Drop for Shop {
    fn drop(&mut self) {
        itch_account::take_back();
        let _ = std::fs::remove_dir_all(self.dirs.downloads.parent().unwrap());
    }
}

/// What a real installer would do: put a program into the Windows it runs in.
#[cfg(target_os = "linux")]
const INSTALLS: &str = "mkdir -p \"$WINEPREFIX/drive_c/Program Files/Tide\"
printf app > \"$WINEPREFIX/drive_c/Program Files/Tide/Tide.exe\"
";
#[cfg(target_os = "linux")]
const INSTALLER: &[u8] = b"MZ..Nullsoft.NSIS.exehead..";
#[cfg(target_os = "linux")]
const SCRIPT: &[u8] = b"#!/bin/sh\n";

#[cfg(target_os = "linux")]
#[test]
fn what_the_person_saved_is_where_the_next_version_looks_for_it() {
    for (tag, one, two, saved, kept) in [
        // The folder is called after the version, on a Mac's archive too.
        (
            "itch-v1",
            &["Glasswing-1.0/play.sh", "Glasswing-1.0/a.pak"][..],
            &["Glasswing-1.1/play.sh", "Glasswing-1.1/a.pak", "__MACOSX/Glasswing-1.1/._a.pak"][..],
            "Glasswing-1.0/saves/one.dat",
            &["Glasswing-1.1/a.pak", "Glasswing-1.1/play.sh", "Glasswing-1.1/saves/one.dat"][..],
        ),
        // It has one no longer, or has one now.
        ("itch-v2", &["G/play.sh"], &["play.sh", "a.pak"], "G/one.dat", &["a.pak", "one.dat", "play.sh"]),
        (
            "itch-v3",
            &["play.sh", "a.pak"],
            &["G/play.sh", "G/a.pak"],
            "one.dat",
            &["G/a.pak", "G/one.dat", "G/play.sh"],
        ),
        // The same folder in both is the same one, whatever else is new.
        (
            "itch-v4",
            &["bin/play.sh"],
            &["bin/play.sh", "read.me"],
            "bin/one.dat",
            &["bin/one.dat", "bin/play.sh", "read.me"],
        ),
    ] {
        let shop = Shop::new(tag);
        let what = |name: &str| if name.ends_with(".sh") { SCRIPT } else { b"no program" };
        let held = |names: &[&'static str]| names.iter().map(|name| (*name, 0o755, what(name))).collect::<Vec<_>>();
        let home = folder_of(&shop.dirs, &shop.linux(&held(one)).unwrap()).unwrap();
        let save = home.join("game").join(saved);
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, b"forty hours").unwrap();
        shop.linux(&held(two)).unwrap();
        let mut left = everything_in(&home.join("game"));
        left.retain(|name| !name.contains("__MACOSX"));
        assert_eq!(left, kept, "{tag}");
        assert!(!home.join("game.replaced").exists());
        // And once more, from there.
        shop.linux(&held(one)).unwrap();
        assert!(home.join("game").join(saved).is_file(), "{tag}: {:?}", everything_in(&home));
    }
}

/// The library is told to remove the file that started the version before.
#[cfg(target_os = "linux")]
#[test]
fn an_update_never_takes_a_games_folder_away() {
    let shop = Shop::with_proton("itch-replaced", "");
    let native = shop.linux(&[("play.sh", 0o755, SCRIPT)]).unwrap();
    let game = native.parent().unwrap().join("game");
    std::fs::write(game.join("save.dat"), b"forty hours").unwrap();
    let library = crumpet_fetch::library::Library::default();
    let replaced = |old: &Path| super::super::remove_replaced(&shop.dirs, &library, shop.id, old);
    // As on Windows, where the program itself is what is started, and the next has another name.
    assert!(!replaced(&game.join("play.sh")) && game.join("save.dat").is_file());
    // The next version is for Windows alone, and is somewhere else.
    let proton = shop.set_up("t.exe", Os::Windows, b"MZ the game".to_vec()).unwrap().file.unwrap();
    assert!(!replaced(&native) && game.join("save.dat").is_file());
    // Removing the game removes both.
    let entry = an_entry(shop.id, &proton, true);
    assert!(super::super::remove_app(&shop.dirs, &library, &entry));
    assert!(!native.parent().unwrap().exists() && !proton.parent().unwrap().exists());
    // Another source's app of such a name removes nothing here.
    assert!(folders_of(&shop.dirs, "github:tarn/glasswing").is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn an_installer_is_run_in_the_games_own_windows_and_leaves_what_was_saved() {
    let shop = Shop::with_proton("itch-installer", INSTALLS);
    let set_up = |name: &str, held: Vec<u8>| shop.set_up(name, Os::Windows, held).unwrap().file.unwrap();
    // First the game's files, zipped; then the maker makes an installer.
    let first = set_up("tide.zip", zipped(&[("Tide.exe", 0o644, b"MZ the game")]));
    let home = crate::winrun::folder_of(&shop.dirs, &first).unwrap();
    std::fs::write(home.join("game/save.dat"), b"forty hours").unwrap();
    let next = set_up("setup.zip", zipped(&[("Setup.exe", 0o644, INSTALLER), ("setup-1.bin", 0o644, b"all of it")]));
    let text = std::fs::read_to_string(&next).unwrap();
    assert!(text.contains("Tide/Tide.exe"), "{text}");
    assert!(std::fs::read_to_string(home.join("told")).unwrap().contains("Setup.exe /S"));
    let left = everything_in(&home);
    assert!(left.contains(&"game/save.dat".to_string()), "{left:?}");
    assert!(!left.iter().any(|name| name.contains("etup")), "the installer is not kept: {left:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn what_looks_like_an_installer_and_is_the_game_is_started_beside_its_files() {
    let shop = Shop::with_proton("itch-no-installer", "");
    let held = |data: &'static [u8]| zipped(&[("g/Tide.exe", 0o644, INSTALLER), ("g/data.pak", 0o644, data)]);
    let set_up = |data| shop.set_up("tide.zip", Os::Windows, held(data)).unwrap().file.unwrap();
    let program = set_up(b"one");
    let home = crate::winrun::folder_of(&shop.dirs, &program).unwrap();
    let starts = || crate::winrun::started_by(&home).unwrap();
    assert_eq!(starts(), home.join("game/g/Tide.exe"));
    assert!(!home.join("Tide.exe").exists(), "not twice");
    // The next version of it is the one that is started.
    std::fs::write(home.join("game/g/save.dat"), b"forty hours").unwrap();
    set_up(b"two");
    assert_eq!(starts(), home.join("game/g/Tide.exe"));
    assert_eq!(std::fs::read(home.join("game/g/data.pak")).unwrap(), b"two");
    assert!(home.join("game/g/save.dat").is_file());
}

/// Whatever is in its place is started: also where the game was begun while it was updated.
#[cfg(target_os = "linux")]
#[test]
fn a_game_begun_while_its_update_was_tried_stays_as_it_was() {
    // (The stand-in has the game's folder open from its second start on.)
    let begins = "cd \"$WINEPREFIX/../game\" 2>/dev/null && { sleep 5 >/dev/null 2>&1 & }\ntrue\n";
    let shop = Shop::with_proton("itch-begun", begins);
    let held = |data: &'static [u8]| zipped(&[("Tide.exe", 0o644, INSTALLER), ("data.pak", 0o644, data)]);
    let program = shop.set_up("tide.zip", Os::Windows, held(b"one")).unwrap().file.unwrap();
    let home = program.parent().unwrap();
    assert!(shop.set_up("tide.zip", Os::Windows, held(b"two")).unwrap_err().to_string().contains("Close the game"));
    assert_eq!(crate::winrun::started_by(home), Some(home.join("game/Tide.exe")));
    assert_eq!(std::fs::read(home.join("game/data.pak")).unwrap(), b"one");
    assert!(!home.join("Tide.exe").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_newer_version_that_nothing_starts_leaves_the_one_that_works() {
    let shop = Shop::with_proton("itch-nothing", INSTALLS);
    let page = || zipped(&[("index.html", 0o644, b"<html>")]);
    let program = shop.linux(&[("play.sh", 0o755, SCRIPT)]).unwrap();
    let game = program.parent().unwrap().join("game");
    let said = shop.set_up("b.zip", Os::Linux, page()).unwrap_err().to_string();
    assert!(said.contains("the one you have stays"), "{said}");
    assert_eq!(everything_in(&game), ["play.sh"]);
    // The same where an installer put the older one into its Windows.
    let program = shop.set_up("setup.exe", Os::Windows, INSTALLER.to_vec()).unwrap().file.unwrap();
    assert!(shop.set_up("b.zip", Os::Windows, page()).is_err());
    assert!(program.is_file() && !program.parent().unwrap().join("game").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_game_that_is_running_is_not_replaced() {
    let shop = Shop::new("itch-running");
    let program = shop.linux(&[("g/play.sh", 0o755, SCRIPT)]).unwrap();
    let game = program.parent().unwrap().join("game");
    let next = || shop.linux(&[("g/play.sh", 0o755, b"#!/bin/sh\n# two\n")]);
    // One that was started from another place, and has the game's folder open.
    let mut running = std::process::Command::new("sleep").arg("60").current_dir(game.join("g")).spawn().unwrap();
    let refused = next().unwrap_err().to_string();
    // And one that lies in there itself, wherever it was started from.
    let sleep = std::fs::canonicalize("/bin/sleep").unwrap();
    let copied = std::process::Command::new("cp").arg(&sleep).arg(game.join("sleep")).status().unwrap();
    assert!(copied.success());
    running.kill().unwrap();
    running.wait().unwrap();
    let mut inside =
        not_while_busy(|| std::process::Command::new(game.join("sleep")).arg("60").current_dir("/").spawn()).unwrap();
    let fresh = shop.dirs.cache.join("fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    let begun_since = super::super::gog::put_in_place(&fresh, &game, Brought::default(), &|_| None);
    inside.kill().unwrap();
    inside.wait().unwrap();
    assert!(refused.contains("Close the game first"), "{refused}");
    assert!(begun_since.unwrap_err().to_string().contains("Close the game first"));
    assert_eq!(std::fs::read(game.join("g/play.sh")).unwrap(), SCRIPT);
    next().unwrap();
    assert!(std::fs::read(game.join("g/play.sh")).unwrap().ends_with(b"# two\n"));
}

/// A game that says which version of it was started, and what of the person's it found.
#[cfg(target_os = "linux")]
const SAYS: &str = "basename \"$PWD\"\ncat one.dat 2>/dev/null || echo begun anew\n";

/// The same game for both kinds of system, whose folder is called after its version.
#[cfg(target_os = "linux")]
impl Shop {
    fn version(&self, os: Os, version: &str) -> Result<PathBuf> {
        let (name, text) = match os {
            Os::Windows => ("Tide.exe", "MZ the game".to_string()),
            _ => ("play.sh", format!("#!/bin/sh\n{SAYS}")),
        };
        let held = [(format!("{version}/{name}"), text.as_str()), ("start.sh".to_string(), version)];
        let held: Vec<(&str, u32, &[u8])> =
            held.iter().map(|(name, text)| (name.as_str(), 0o755, text.as_bytes())).collect();
        self.set_up("a.zip", os, zipped(&held)).map(|done| done.file.unwrap())
    }
}

/// Press "Play": what the game says, where it starts.
#[cfg(target_os = "linux")]
fn press(start: &Path) -> Option<String> {
    let run = not_while_busy(|| std::process::Command::new(start).output()).unwrap();
    run.status.success().then(|| String::from_utf8_lossy(&run.stdout).to_string())
}

#[cfg(target_os = "linux")]
fn held_in(home: &Path) -> Vec<String> {
    everything_in(home).into_iter().filter(|name| name.contains(".crumpet-start")).collect()
}

/// Started before what was saved is there, the game would begin anew, and save that over it.
#[cfg(target_os = "linux")]
#[test]
fn a_new_version_is_not_started_before_what_was_saved_is_in_it() {
    let shop = Shop::with_proton("itch-held", SAYS);
    // The script of the one before starts the new one too, where that is in a folder of the same name.
    let kinds = [Os::Linux, Os::Windows].into_iter().flat_map(|os| [(os, false), (os, true)]);
    for ((os, on_two_disks), next) in kinds.flat_map(|kind| [(kind, "G-1.0"), (kind, "G-1.1")]) {
        let mut refused = 0;
        for after in 0.. {
            let start = shop.version(os, "G-1.0").unwrap();
            let home = start.parent().unwrap();
            std::fs::write(home.join("game/G-1.0/one.dat"), b"forty hours").unwrap();
            // And one that an update before could not move.
            std::fs::create_dir_all(home.join("game.kept-1/G-1.0")).unwrap();
            std::fs::write(home.join("game.kept-1/G-1.0/two.dat"), b"ten hours").unwrap();
            let (happened, said) = (Rc::new(Cell::new(false)), Rc::new(std::cell::RefCell::new(None)));
            let (happens, says, pressed) = (happened.clone(), said.clone(), start.clone());
            let the_games = home.join("game/start.sh");
            carried::on_two_disks(on_two_disks);
            carried::then(Some((
                after,
                Box::new(move || {
                    happens.set(true);
                    let own = std::fs::read_to_string(the_games).unwrap_or_default();
                    assert!(
                        ["", "G-1.0", "G-1.1"].contains(&own.as_str()),
                        "nothing stands in for the game's own: {own}"
                    );
                    *says.borrow_mut() = press(&pressed);
                }),
            )));
            let updated = shop.version(os, next);
            carried::then(None);
            carried::on_two_disks(false);
            assert_eq!(updated.unwrap(), start);
            match said.borrow().as_deref() {
                Some(said) => assert!(said.ends_with("forty hours"), "{os:?}, {on_two_disks}, at {after}: {said}"),
                None => refused += u32::from(happened.get()),
            }
            assert_eq!(press(&start).unwrap(), format!("{next}\nforty hours"));
            assert!(home.join("game").join(next).join("two.dat").is_file() && !home.join("game.kept-1").exists());
            assert_eq!(held_in(home), [""; 0]);
            std::fs::remove_dir_all(home).unwrap();
            if !happened.get() {
                break;
            }
        }
        assert!(refused > 5, "{os:?}: {refused}");
    }
}

/// Cut short anywhere, "Play" starts the version that is there, and the next update finds it all.
#[cfg(target_os = "linux")]
#[test]
fn an_update_cut_short_leaves_something_that_starts_the_game() {
    let shop = Shop::with_proton("itch-cut", SAYS);
    for os in [Os::Linux, Os::Windows] {
        let mut started = std::collections::BTreeSet::new();
        for after in 0.. {
            let start = shop.version(os, "G-1.0").unwrap();
            let home = start.parent().unwrap();
            std::fs::write(home.join("game/G-1.0/one.dat"), b"forty hours").unwrap();
            carried::then(Some((after, Box::new(|| std::panic::resume_unwind(Box::new(()))))));
            let update = std::panic::AssertUnwindSafe(|| shop.version(os, "G-1.1"));
            let was_cut = std::panic::catch_unwind(update).is_err();
            carried::then(None);
            // (Between the one that goes and the one that comes there is none for a moment.)
            if home.join("game").is_dir() {
                let said = press(&start).unwrap_or_else(|| panic!("{os:?}, cut at {after}: nothing starts"));
                let version = said.lines().next().unwrap().to_string();
                assert!(home.join("game").join(&version).is_dir(), "{os:?}, cut at {after}: {said}");
                started.insert((held_in(home).is_empty(), version));
            }
            // Also where that comes to nothing: what starts it has its name again.
            let nothing = zipped(&[("index.html", 0o644, b"<html>")]);
            assert!(shop.set_up("b.zip", os, nothing).is_err());
            assert_eq!(held_in(home), [""; 0], "{os:?}, cut at {after}");
            if home.join("game").is_dir() {
                assert!(press(&start).is_some(), "{os:?}, cut at {after}");
            }
            assert_eq!(shop.version(os, "G-1.2").unwrap(), start);
            assert_eq!(press(&start).unwrap(), "G-1.2\nforty hours", "{os:?}, cut at {after}");
            assert_eq!(held_in(home), [""; 0]);
            std::fs::remove_dir_all(home).unwrap();
            if !was_cut {
                break;
            }
        }
        let held = ["G-1.0", "G-1.1"].map(|version| started.contains(&(false, version.to_string())));
        assert_eq!(held, [true, true], "{os:?}: both were started while they were held");
    }
}

/// One that an installer put into its Windows, begun while a version that needs none is fetched.
#[cfg(target_os = "linux")]
#[test]
fn a_game_in_its_windows_that_is_begun_meanwhile_is_not_replaced() {
    let shop = Shop::with_proton("itch-meanwhile", INSTALLS);
    let start = shop.set_up("setup.exe", Os::Windows, INSTALLER.to_vec()).unwrap().file.unwrap();
    let (text, installed) = (std::fs::read(&start).unwrap(), started_in(start.parent().unwrap()).unwrap());
    let mut playing = None;
    let mut begins = || {
        let sleeps = || std::process::Command::new("sleep").arg("60").current_dir(installed.parent().unwrap()).spawn();
        playing.get_or_insert_with(|| sleeps().unwrap());
        true
    };
    let app = Some(ForApp { id: shop.id, here: None });
    let next = Itch(zipped(&[("Tide.exe", 0o644, b"MZ the game")]));
    let asset = a_file("tide.zip", Os::Windows);
    let done = carry_out(app, &next, &shop.dirs, &asset, &|_| Ok(()), &[], &mut |_, _| begins());
    let mut playing = playing.unwrap();
    playing.kill().unwrap();
    playing.wait().unwrap();
    assert!(done.unwrap_err().to_string().contains("Close the game first"));
    assert_eq!(std::fs::read(&start).unwrap(), text);
}

/// It is asked whether the game runs, and then it is written through to the disk for minutes.
#[cfg(target_os = "linux")]
#[test]
fn a_game_begun_at_any_moment_of_an_update_keeps_its_folder() {
    let shop = Shop::new("itch-began");
    // By hand, from its own folder; or by the script, which has not come to the game yet.
    for by_script in [false, true] {
        let (mut refused, mut done) = (0, 0);
        for after in 0.. {
            let start = shop.version(Os::Linux, "G-1.0").unwrap();
            let home = start.parent().unwrap();
            let game = home.join("game/G-1.0");
            std::fs::write(game.join("one.dat"), b"ten hours").unwrap();
            let text = std::fs::read(&start).unwrap();
            let playing = Rc::new(std::cell::RefCell::new(None));
            let happened = Rc::new(Cell::new(false));
            let (begins, happens) = (playing.clone(), happened.clone());
            let (script, from, own) = (start.clone(), game.clone(), text.clone());
            carried::then(Some((
                after,
                Box::new(move || {
                    happens.set(true);
                    let is_held = std::fs::read(&script).unwrap() != own;
                    if !from.is_dir() || by_script && is_held {
                        return;
                    }
                    let mut plays = std::process::Command::new("sh");
                    plays.args(["-c", "read wait; echo forty hours > \"$GAME/one.dat\"", "sh"]).env("GAME", &from);
                    match by_script {
                        true => plays.arg(&script).current_dir("/"),
                        false => plays.current_dir(&from),
                    };
                    *begins.borrow_mut() = Some(plays.stdin(std::process::Stdio::piped()).spawn().unwrap());
                }),
            )));
            let update = shop.version(Os::Linux, "G-1.1");
            carried::then(None);
            let begun = playing.borrow_mut().take();
            if let Some(mut begun) = begun {
                drop(begun.stdin.take());
                assert!(begun.wait().unwrap().success(), "{after}: it saved into a folder that is gone");
                assert!(update.unwrap_err().to_string().contains("Close the game first"), "{after}");
                assert_eq!(std::fs::read(&start).unwrap(), text, "{after}");
                assert_eq!(press(&start).unwrap(), "G-1.0\nforty hours\n", "{after}");
                refused += 1;
            } else {
                assert_eq!(press(&update.unwrap()).unwrap(), "G-1.1\nten hours", "{after}");
                done += 1;
            }
            assert_eq!(held_in(home), [""; 0]);
            std::fs::remove_dir_all(home).unwrap();
            if !happened.get() {
                break;
            }
        }
        assert!(refused > 0 && done > 1, "{by_script}: {refused} {done}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn two_apps_do_not_install_one_game_at_once() {
    let shop = Shop::new("itch-turns");
    let program = shop.linux(&[("play.sh", 0o755, SCRIPT)]).unwrap();
    let home = program.parent().unwrap();
    // While it is fetched, the other is told to install it.
    let app = Some(ForApp { id: shop.id, here: None });
    let mut other = None;
    let held = Itch(zipped(&[("play.sh", 0o755, SCRIPT)]));
    let again = |other: &mut Option<String>| {
        if other.is_none() {
            *other = Some(shop.linux(&[("play.sh", 0o755, b"#!/bin/sh\n# other\n")]).unwrap_err().to_string());
        }
        true
    };
    let asset = a_file("a.zip", Os::Linux);
    carry_out(app, &held, &shop.dirs, &asset, &|_| Ok(()), &[], &mut |_, _| again(&mut other)).unwrap();
    assert!(other.unwrap().contains("already being downloaded"));
    assert_eq!(std::fs::read(home.join("game/play.sh")).unwrap(), SCRIPT);
    // Its mark is not left behind.
    assert!(super::super::remove_placed(&shop.dirs, &program));
    assert_eq!(std::fs::read_dir(shop.dirs.applications.join("itch")).unwrap().count(), 0);
}

/// A game through its whole life here: installed, played, updated to versions that are packed
/// another way each time, and removed.
#[cfg(target_os = "linux")]
#[test]
fn what_was_saved_follows_the_game_through_every_way_it_is_packed() {
    // (The program is called `*`. Behind `|`, a file the version before brought and this one does
    // not: it could be the person's, and is kept, once.)
    for (tag, versions) in [
        ("file-of-that-name", &["Glasswing/* Glasswing/a.pak", "* a.pak"][..]),
        ("into-a-folder", &["* a.pak", "Glasswing/* Glasswing/a.pak", "Glasswing/* Glasswing/a.pak"]),
        ("beside", &["G-1.0/* G-1.0/a.pak read.me", "G-1.1/* G-1.1/a.pak read.me", "G-1.2/* read.me | G-1.2/a.pak"]),
        ("beside-once", &["G-1.0/* read.me", "G-1.1/* | read.me", "G-1.2/* | read.me"]),
        ("beside-later", &["G-1.0/*", "G-1.1/* read.me", "* | read.me"]),
        ("deeper", &["*", "G-1.1/*", "G-1.2/bin/*", "G-1.3/bin/* G-1.3/a.pak", "* a.pak"]),
        ("two-folders", &["G-1.0/* extras/art.png", "G-1.1/* extras/art.png", "G-1.1/bin/* extras/art.png"]),
    ] {
        for (os, program, what) in [(Os::Linux, "Glasswing", SCRIPT), (Os::Windows, "Glasswing.exe", b"MZ".as_slice())]
        {
            let shop = Shop::with_proton(&format!("itch-life-{tag}-{}", program.len()), "");
            let names = |list: &str| list.replace('*', program).split(' ').map(str::to_string).collect::<Vec<_>>();
            let mut entry = None;
            for (turn, version) in versions.iter().enumerate() {
                let (brings, keeps) = version.split_once(" | ").unwrap_or((version, ""));
                let brings = names(brings);
                let what = |name: &str| if name.ends_with(program) { what } else { b"no program" };
                let held: Vec<_> = brings.iter().map(|name| (name.as_str(), 0o755, what(name))).collect();
                let starts = shop.set_up("a.zip", os, zipped(&held)).unwrap().file.unwrap();
                let home = starts.parent().unwrap();
                let beside = started_in(home).unwrap().parent().unwrap().to_path_buf();
                let save = beside.join("saves/one.dat");
                if turn == 0 {
                    std::fs::create_dir_all(beside.join("saves")).unwrap();
                    std::fs::write(&save, b"forty hours").unwrap();
                }
                let there = std::fs::read(&save).unwrap_or_default();
                assert_eq!(there, b"forty hours", "{tag} {turn}: {:?}", everything_in(home));
                let game = home.join("game");
                let mut wanted = [brings, names(keeps)].concat();
                wanted.retain(|name| !name.is_empty());
                wanted.push(save.strip_prefix(&game).unwrap().to_string_lossy().to_string());
                wanted.sort();
                assert_eq!(everything_in(&game), wanted, "{tag} {turn}");
                assert!(!home.join("game.replaced").exists());
                entry = Some(an_entry(shop.id, &starts, true));
            }
            assert!(super::super::remove_app(&shop.dirs, &Default::default(), &entry.unwrap()));
            assert_eq!(everything_in(&shop.dirs.applications), Vec::<String>::new(), "{tag}");
        }
    }
}

/// While an update is fetched, the person removes the game: it stays, whole, and so does its
/// entry, since the answer is no.
#[cfg(target_os = "linux")]
#[test]
fn a_game_is_not_removed_while_it_is_updated() {
    for (os, program, what) in [(Os::Linux, "play.sh", SCRIPT), (Os::Windows, "play.exe", b"MZ".as_slice())] {
        let shop = Shop::with_proton(&format!("itch-leaving-{program}"), "");
        let held = zipped(&[("a.pak", 0o644, b"a"), (program, 0o755, what)]);
        let starts = shop.set_up("a.zip", os, held.clone()).unwrap().file.unwrap();
        let save = starts.parent().unwrap().join("game/one.dat");
        std::fs::write(&save, b"forty hours").unwrap();
        let entry = an_entry(shop.id, &starts, true);
        let library = crumpet_fetch::library::Library::default();
        let mut answers = Vec::new();
        let app = Some(ForApp { id: shop.id, here: None });
        carry_out(app, &Itch(held), &shop.dirs, &a_file("a.zip", os), &|_| Ok(()), &[], &mut |_, _| {
            answers.push(super::super::remove_app(&shop.dirs, &library, &entry));
            answers.push(super::super::remove_placed(&shop.dirs, &starts));
            true
        })
        .unwrap();
        assert!(answers.len() > 1 && !answers.contains(&true), "{answers:?}");
        assert!(is_still_here(&shop.dirs, &entry) && starts.is_file());
        assert_eq!(std::fs::read(&save).unwrap(), b"forty hours");
        // Afterwards it can be.
        assert!(super::super::remove_app(&shop.dirs, &library, &entry) && !is_still_here(&shop.dirs, &entry));
        assert_eq!(everything_in(&shop.dirs.applications), Vec::<String>::new());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_game_its_installer_put_in_is_not_updated_while_it_runs() {
    let shop = Shop::with_proton("itch-installed-runs", INSTALLS);
    let next = || shop.set_up("setup.exe", Os::Windows, INSTALLER.to_vec());
    let launcher = next().unwrap().file.unwrap();
    let home = launcher.parent().unwrap();
    let ran = || std::fs::read_to_string(home.join("told")).unwrap().lines().count();
    let before = ran();
    let program = started_in(home).unwrap();
    let refused = |mut running: std::process::Child| {
        // A program that was just started does not say yet what it was told.
        let words = format!("/proc/{}/cmdline", running.id());
        let begun = std::time::Instant::now();
        while std::fs::read(&words).unwrap().is_empty() {
            assert!(begun.elapsed().as_secs() < 30, "it says nothing of itself");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let said = next().unwrap_err().told("Tide");
        running.kill().unwrap();
        running.wait().unwrap();
        assert_eq!(said.summary, "Close the game first, then try again.");
        assert_eq!(said.detail, "Or something else has its folder open.");
    };
    // By the folder it is started from, or by what Proton was told to run.
    refused(std::process::Command::new("sleep").arg("60").current_dir(program.parent().unwrap()).spawn().unwrap());
    // (It waits by itself: one it started would be told the same until it is another program.)
    let mut waits = std::process::Command::new("sh");
    waits.args(["-c", "read line"]).arg(&program).stdin(std::process::Stdio::piped());
    refused(waits.spawn().unwrap());
    assert_eq!(ran(), before, "its installer was not started");
    // Begun while the new one was fetched.
    let mut begun = None;
    let app = Some(ForApp { id: shop.id, here: None });
    let held = Itch(zipped(&[("setup.exe", 0o644, INSTALLER)]));
    let done = carry_out(app, &held, &shop.dirs, &a_file("a.zip", Os::Windows), &|_| Ok(()), &[], &mut |_, _| {
        begun.get_or_insert_with(|| {
            std::process::Command::new("sleep").arg("60").current_dir(program.parent().unwrap()).spawn().unwrap()
        });
        true
    });
    let mut begun = begun.unwrap();
    begun.kill().unwrap();
    begun.wait().unwrap();
    assert!(done.unwrap_err().to_string().contains("Close the game first"));
    assert_eq!(ran(), before, "its installer was not started");
    // Something else that runs in that Windows is not the game.
    let mut other = std::process::Command::new("sleep").arg("60").current_dir(home.join("prefix")).spawn().unwrap();
    let done = next();
    other.kill().unwrap();
    other.wait().unwrap();
    done.unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn where_the_new_version_does_not_look_for_what_was_saved_the_person_is_told() {
    let shop = Shop::with_proton("itch-kinds", INSTALLS);
    let archive = || zipped(&[("g/Tide.exe", 0o644, b"MZ the game")]);
    let set_up = |name: &str, os, held| shop.set_up(name, os, held).unwrap();
    let stays = |done: &Outcome| done.message.split_once(" is still in ").map(|(_, at)| at.to_string());
    let first = shop.set_up("a.zip", Os::Linux, zipped(&[("g/play.sh", 0o755, SCRIPT)])).unwrap();
    assert_eq!(stays(&first), None);
    let own = first.file.unwrap().parent().unwrap().join("game/g");
    // For Linux until now; then for Windows; then as an installer; then not.
    let second = set_up("a.zip", Os::Windows, archive());
    assert_eq!(stays(&second), Some(format!("{}.", own.display())), "{}", second.message);
    let windows = second.file.clone().unwrap().parent().unwrap().to_path_buf();
    assert_eq!(stays(&set_up("a.zip", Os::Windows, archive())), None, "only when it changes");
    let third = set_up("setup.exe", Os::Windows, INSTALLER.to_vec());
    assert_eq!(stays(&third), Some(format!("{}.", windows.join("game/g").display())));
    assert_eq!(stays(&set_up("setup.exe", Os::Windows, INSTALLER.to_vec())), None);
    let last = set_up("a.zip", Os::Windows, archive());
    let installed = windows.join("prefix/drive_c/Program Files/Tide");
    assert_eq!(stays(&last), Some(format!("{}.", installed.display())));
}

#[cfg(target_os = "linux")]
#[test]
fn a_first_install_that_fails_leaves_nothing() {
    let shop = Shop::new("itch-failed-first");
    assert!(shop.set_up("a.zip", Os::Linux, b"cut short".to_vec()).is_err());
    let itchs = shop.dirs.applications.join("itch");
    assert_eq!(std::fs::read_dir(&itchs).unwrap().count(), 0);
}

/// What every other Windows program is set up with, a game of itch.io's is too.
#[cfg(target_os = "linux")]
#[test]
fn a_windows_game_is_set_up_with_what_the_others_are() {
    use crate::winrun::{Choices, Proton};
    /// Everything it was asked for, in turn. Nothing but the game is to be had.
    struct Asked(Itch, Mutex<Vec<String>>);
    impl Http for Asked {
        fn get(&self, url: &str) -> Result<String> {
            self.1.lock().unwrap().push(url.to_string());
            Err(Error::NotFound(url.into()))
        }
        fn signed_leads_to(&self, url: &str, key: &str) -> Result<String> {
            self.1.lock().unwrap().push("the game".into());
            self.0.signed_leads_to(url, key)
        }
        fn download(&self, url: &str, to: &Path, on: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.0.download(url, to, on)
        }
    }
    let shop = Shop::with_proton("itch-ready", "");
    let general = crate::winrun::general_choices(&shop.dirs);
    Choices { proton: Proton::Cachyos, ..Choices::default() }.write(&general).unwrap();
    let http = Asked(Itch(zipped(&[("Tide.exe", 0o644, b"MZ")])), Mutex::default());
    let app = Some(ForApp { id: shop.id, here: None });
    let asset = a_file("a.zip", Os::Windows);
    carry_out(app, &http, &shop.dirs, &asset, &|_| Ok(()), &[], &mut |_, _| true).unwrap();
    let asked = http.1.into_inner().unwrap();
    assert!(asked[0].contains("proton-cachyos") && asked[1] == "the game", "{asked:?}");

    // Python, which sets it up, is named before the install starts, and only for that.
    let platform = crumpet_fetch::platform::Platform::preset("linux-x64-debian").unwrap();
    let needs = |os: Os, dirs: &Dirs| {
        let asset = a_file("a.zip", os);
        let info = crumpet_fetch::asset::AssetInfo {
            format: crumpet_fetch::asset::Format::ItchGame,
            ..crumpet_fetch::asset::classify("a.AppImage").unwrap()
        };
        let plan = crumpet_fetch::plan::plan(&asset, &info, &platform);
        let verdict = crumpet_fetch::compat::evaluate(&info, &platform);
        crate::needs::first(&platform, dirs, &crumpet_fetch::model::InstallOption { asset, info, verdict, plan })
    };
    let without = Dirs { programs: Vec::new(), ..shop.dirs.clone() };
    assert_eq!(needs(Os::Windows, &without).unwrap().name, "Python");
    assert_eq!((needs(Os::Linux, &without), needs(Os::Windows, &shop.dirs)), (None, None));
}

/// What the person played into is what the game reads after an update, through every kind of
/// file a game comes as.
#[cfg(target_os = "linux")]
#[test]
fn a_save_the_game_came_with_is_kept_by_an_update() {
    let shop = Shop::new("itch-came-with");
    let held: Held = &[("g/play.sh", 0o755, SCRIPT), ("g/save.dat", 0o644, b"new game"), ("g/a.pak", 0o644, b"one")];
    let next: Held = &[("g/play.sh", 0o755, SCRIPT), ("g/save.dat", 0o644, b"new game"), ("g/a.pak", 0o644, b"two")];
    let game = shop.linux(held).unwrap().parent().unwrap().join("game/g");
    std::fs::write(game.join("save.dat"), b"forty hours").unwrap();
    for (name, bytes) in [("a.zip", zipped(next)), ("a.tar.gz", tarred(next))] {
        let said = shop.set_up(name, Os::Linux, bytes).unwrap().message;
        let own = "Your own version of a file is used, and the game's is beside it:";
        assert!(said.ends_with(&format!("{own} {}.", game.join("save.dat").display())), "{said}");
        assert_eq!(std::fs::read(game.join("save.dat")).unwrap(), b"forty hours", "{name}");
        assert_eq!(std::fs::read(game.join("save.dat (came with the game)")).unwrap(), b"new game");
        assert_eq!(std::fs::read(game.join("a.pak")).unwrap(), b"two", "and the rest is the new version");
        assert_eq!(everything_in(&game).len(), 4, "{:?}", everything_in(&game));
    }
}

/// Cut short between putting the new version in place and moving what was saved. Then the person
/// plays, and then it is done again.
#[cfg(target_os = "linux")]
#[test]
fn a_save_left_by_an_update_that_was_cut_short_is_kept_beside_the_newer_one() {
    let shop = Shop::new("itch-halfway");
    let held: Held = &[("play.sh", 0o755, SCRIPT)];
    // (What is said before it is removed: its folder goes with all that is in it.)
    let entry = InstalledApp { id: shop.id.to_string(), ..Default::default() };
    assert_eq!(super::super::saves_go_too(&shop.dirs, &entry), None);
    let home = shop.linux(held).unwrap().parent().unwrap().to_path_buf();
    assert!(super::super::saves_go_too(&shop.dirs, &entry).is_some_and(|said| said.contains("Saved games")));
    std::fs::write(home.join("game/save.dat"), b"forty hours").unwrap();
    std::fs::rename(home.join("game"), home.join("game.replaced")).unwrap();
    std::fs::create_dir_all(home.join("game")).unwrap();
    std::fs::write(home.join("game/play.sh"), SCRIPT).unwrap();
    let list = super::super::carried::LIST;
    std::fs::copy(home.join("game.replaced").join(list), home.join("game").join(list)).unwrap();
    let old = std::fs::File::options().write(true).open(home.join("game.replaced/save.dat")).unwrap();
    old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
    std::fs::write(home.join("game/save.dat"), b"one minute").unwrap();
    let said = shop.set_up("a.zip", Os::Linux, zipped(held)).unwrap().message;
    let other = home.join("game/save.dat (older)");
    assert_eq!(std::fs::read(home.join("game/save.dat")).unwrap(), b"one minute");
    assert_eq!(std::fs::read(&other).unwrap(), b"forty hours");
    let wanted = format!("was kept: {}. To go on from it, give it the name save.dat.", other.display());
    assert!(said.ends_with(&wanted), "{said}");
    assert!(!home.join("game.replaced").exists());
}

/// What cannot be moved is said, and does not keep the game from being updated ever again.
#[cfg(target_os = "linux")]
#[test]
fn saves_that_cannot_be_moved_are_said_to_be_where_they_are() {
    let shop = Shop::new("itch-stuck");
    let held: Held = &[("play.sh", 0o755, SCRIPT)];
    let home = shop.linux(held).unwrap().parent().unwrap().to_path_buf();
    // The game was moved to a disk that is not there now.
    std::fs::remove_dir_all(home.join("game")).unwrap();
    std::os::unix::fs::symlink(home.join("no such disk"), home.join("game")).unwrap();
    for stays in ["game.replaced", "game.kept-1", "game.kept-1"] {
        let said = shop.set_up("a.zip", Os::Linux, zipped(held)).unwrap().message;
        let folder = home.join(stays);
        let wanted = format!("the rest is still in {}. The next update tries again.", folder.display());
        assert!(said.ends_with(&wanted), "{said}");
        assert!(std::fs::read_link(folder).is_ok());
    }
    // Once that disk is back, it is said no more.
    std::fs::create_dir(home.join("no such disk")).unwrap();
    let said = shop.set_up("a.zip", Os::Linux, zipped(held)).unwrap().message;
    assert_eq!(said, "Fetched from itch.io into your Applications folder.");
}
