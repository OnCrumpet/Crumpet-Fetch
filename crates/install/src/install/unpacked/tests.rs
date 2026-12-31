use super::*;
use std::io::Write;

/// A made-up home: `Applications`, the menu and the person's commands, as Linux has them.
fn home(name: &str) -> (PathBuf, Dirs) {
    let home = std::env::temp_dir().join(format!("crumpet-unpacked-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let dirs = Dirs {
        downloads: home.join("Downloads"),
        applications: home.join("Applications"),
        menu: home.join(".local").join("share").join("applications"),
        flatpak: home.join("no-flatpak"),
        elevate: home.join("no-pkexec"),
        terminal: None,
        flatpak_roots: Vec::new(),
        programs: vec![home.join("usr-bin")],
        cache: home.join("cache"),
        config: home.join("config"),
        desktop: None,
    };
    (home, dirs)
}

/// The first bytes of a program for this computer's processor, then `rest`.
fn program(rest: &str) -> Vec<u8> {
    let processor: u16 = match std::env::consts::ARCH {
        "aarch64" => 183,
        "x86" => 3,
        "arm" => 40,
        "riscv64" => 243,
        _ => 62,
    };
    let mut bytes = b"\x7fELF\x02\x01\x01".to_vec();
    bytes.resize(16, 0);
    bytes.extend(3u16.to_le_bytes());
    bytes.extend(processor.to_le_bytes());
    bytes.resize(4200, 0);
    bytes.extend(rest.as_bytes());
    bytes
}

const WINDOW: &str = "libwayland-client.so.0"; // (not shown)

enum Piece<'a> {
    File(&'a str, &'a [u8]),
    Runs(&'a str, &'a [u8]),
    Link(&'a str, &'a str),
    Hard(&'a str, &'a str),
}
use Piece::*;

/// A tar with these in it, in the names given, whatever they say.
fn tar_of(pieces: &[Piece]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for piece in pieces {
        let mut header = tar::Header::new_gnu();
        let (name, bytes, mode) = match piece {
            File(name, bytes) => (*name, *bytes, 0o644),
            Runs(name, bytes) => (*name, *bytes, 0o755),
            Link(name, to) | Hard(name, to) => {
                header.set_link_name_literal(to).unwrap();
                (*name, &b""[..], 0o777)
            }
        };
        header.set_entry_type(match piece {
            Link(..) => tar::EntryType::Symlink,
            Hard(..) => tar::EntryType::Link,
            _ => tar::EntryType::Regular,
        });
        // (Written into the header as it is: `set_path` refuses the names a test of
        // bad ones needs.)
        header.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        tar.append(&header, bytes).unwrap();
    }
    tar.into_inner().unwrap()
}

fn gz(bytes: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

fn put(home: &Path, bytes: &[u8]) -> PathBuf {
    let file = home.join("archive");
    std::fs::write(&file, bytes).unwrap();
    file
}

fn unpack(home: &Path, dirs: &Dirs, id: &str, bytes: &[u8], name: &str) -> Result<Unpacked> {
    let folder = folder_for(dirs, id);
    let project = id.rsplit('/').next().unwrap();
    install(dirs, &put(home, bytes), &folder, &[project, name], &mut |_, _| true)
}

fn app(dirs: &Dirs, id: &str) -> PathBuf {
    folder_for(dirs, id).join("app")
}

const LUMEN: &str = "github:lumen-labs/lumen";

#[test]
fn an_archive_becomes_a_folder_that_starts_its_program() {
    let (home, dirs) = home("plain");
    let window = program(WINDOW);
    let entry = b"[Desktop Entry]\nName=Lumen\nExec=env A=1 /opt/lumen/lumen-bin %U\nIcon=lumen\nCategories=Graphics;Viewer;\nStartupWMClass=Lumen\n[Desktop Action new]\nExec=other\n";
    let archive = gz(&tar_of(&[
        File("lumen-1.2/share/lumen.desktop", entry),
        File("lumen-1.2/share/icons/48x48/lumen.png", b"small"),
        File("lumen-1.2/share/icons/256x256/lumen.png", b"large"),
        Runs("lumen-1.2/lumen-bin", &window),
        Runs("lumen-1.2/lumen-updater", &window),
        Runs("lumen-1.2/chrome-sandbox", &window),
        File("lumen-1.2/libdraw.so.1.0", &window),
        Link("lumen-1.2/libdraw.so", "libdraw.so.1.0"),
        Hard("lumen-1.2/same", "lumen-1.2/share/icons/48x48/lumen.png"),
    ]));
    let done = unpack(&home, &dirs, LUMEN, &archive, "lumen-1.2-linux-x86_64.tar.gz").unwrap();
    let run = folder_for(&dirs, LUMEN).join("run");
    assert_eq!(done, Unpacked::Ready(run.clone()));
    let app = app(&dirs, LUMEN);
    // The folder named with the version is left out.
    let text = std::fs::read_to_string(&run).unwrap();
    assert!(text.contains(&format!("exec '{}'", app.join("lumen-bin").display())), "{text}");
    assert_eq!(std::fs::read(app.join("same")).unwrap(), b"small");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::read_link(app.join("libdraw.so")).unwrap(), Path::new("libdraw.so.1.0"));
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&run), mode(&app.join("lumen-bin"))), (0o755, 0o755));
    }
    // What its own menu entry says is what the store's says.
    let menu = menu_of(&dirs, &run).unwrap();
    assert_eq!((menu.categories.as_str(), menu.window.as_str()), ("Graphics;Viewer;", "Lumen"));
    assert_eq!(std::fs::read(icon_of(&dirs, &run).unwrap()).unwrap(), b"large");
    let entry = super::super::add_menu_entry(&dirs, LUMEN, "Lumen", &run).unwrap();
    let entry = std::fs::read_to_string(entry).unwrap();
    for line in ["Categories=Graphics;Viewer;", "StartupWMClass=Lumen", "Terminal=false", "Icon="] {
        assert!(entry.lines().any(|said| said.starts_with(line)), "{line} in {entry}");
    }
    // It has a window: no command, and nothing left of the work.
    assert!(!home.join(".local/bin").exists());
    let mut left: Vec<String> = std::fs::read_dir(folder_for(&dirs, LUMEN))
        .unwrap()
        .map(|file| file.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    left.sort();
    assert_eq!(left, ["app", "came-with.json", "run"]);
    assert_eq!(folder_of(&dirs, &run), Some(folder_for(&dirs, LUMEN)));
    assert_eq!(folder_of(&dirs, &app.join("run")), None);
    assert!(super::super::remove_placed(&dirs, &run) && !folder_for(&dirs, LUMEN).exists());
    let _ = std::fs::remove_dir_all(home);
}

/// Every way of packing a maker uses is read, by what the file is and not its name.
#[test]
fn every_usual_way_of_packing_is_read() {
    let (home, dirs) = home("packed");
    let hx = program("");
    let tar = tar_of(&[Runs("hx", &hx)]);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // (From a zip packed on Windows, which says nothing of what may run.)
    zip.start_file("folder/hx", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(&hx).unwrap();
    let zip = zip.finish().unwrap().into_inner();
    let xz = include_bytes!("hx.tar.xz").to_vec();
    let zst = ruzstd::encoding::compress_to_vec(&tar[..], ruzstd::encoding::CompressionLevel::Fastest);
    let bz = |bytes: &[u8]| {
        let mut packed = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        packed.write_all(bytes).unwrap();
        packed.finish().unwrap()
    };
    // (With something in it that does not get smaller, as pictures and music do not.)
    let mut seed = 7u32;
    let noise = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    });
    let bz2 = bz(&tar_of(&[Runs("hx", &hx), File("song.ogg", &noise.take(2_000_000).collect::<Vec<u8>>())]));
    // Several one after the other, as what compresses on all processors at once writes them:
    // `pbzip2`'s, and `pzstd`'s with a note of its own before each.
    let two_bz2: Vec<u8> = tar.chunks(tar.len() / 2 + 1).flat_map(bz).collect();
    let mut two_zst = Vec::new();
    for half in tar.chunks(tar.len() / 2 + 1) {
        two_zst.extend(b"\x50\x2a\x4d\x18\x04\0\0\0note");
        two_zst.extend(ruzstd::encoding::compress_to_vec(half, ruzstd::encoding::CompressionLevel::Fastest));
    }
    for (name, bytes) in [
        ("tar", tar.clone()),
        ("tar.gz", gz(&tar)),
        ("zip", zip),
        ("tar.xz", xz),
        ("tar.zst", zst),
        ("tar.bz2", bz2),
        ("two.tar.bz2", two_bz2),
        ("two.tar.zst", two_zst),
    ] {
        let id = format!("github:helix/{}", name.replace('.', "-"));
        let done = unpack(&home, &dirs, &id, &bytes, "hx-linux").unwrap();
        // (The one made beforehand, by `xz`, is for one processor alone.)
        if name == "tar.xz" && std::env::consts::ARCH != "x86_64" {
            assert_eq!(done, Unpacked::NoProgram);
            continue;
        }
        assert!(matches!(done, Unpacked::Ready(_)), "{name}: {done:?}");
        assert!(app(&dirs, &id).join("hx").is_file(), "{name}");
    }
    // One file alone, packed or not, is named after the archive.
    for bytes in [hx.clone(), gz(&hx)] {
        let id = "github:kube/kubectl";
        unpack(&home, &dirs, id, &bytes, "kubectl-v1.30-linux-amd64").unwrap();
        assert!(app(&dirs, id).join("kubectl").is_file());
    }
    let refused = unpack(&home, &dirs, "github:a/b", b"7z\xbc\xaf\x27\x1c not read here", "b.7z");
    assert!(refused.is_err());
    assert!(!folder_for(&dirs, "github:a/b").exists(), "nothing is left of one that could not be read");
    let _ = std::fs::remove_dir_all(home);
}

/// Names and links that lead out of the folder are never followed.
#[test]
#[cfg(unix)]
fn nothing_is_written_outside_its_folder() {
    let (home, dirs) = home("escape");
    std::fs::write(home.join("mine"), "mine").unwrap();
    let lumen = program(WINDOW);
    let outside = home.join("mine").display().to_string();
    let archive = tar_of(&[
        Runs("lumen", &lumen),
        File("../../../../mine", b"theirs"),
        File("../up", b"theirs"),
        File(&format!("{}/new", home.display()), b"theirs"),
        Link("out", "../../../.."),
        File("out/up", b"theirs"),
        Link("whole", &outside),
        Link("dot", "."),
        Link("round", "dot/../.."),
        Hard("copied", &outside),
        Hard("copied2", "../../../../mine"),
    ]);
    let done = unpack(&home, &dirs, LUMEN, &archive, "lumen").unwrap();
    assert!(matches!(done, Unpacked::Ready(_)));
    assert_eq!(std::fs::read_to_string(home.join("mine")).unwrap(), "mine");
    for name in ["up", "new"] {
        assert!(!home.join(name).exists() && !dirs.applications.join(name).exists(), "{name}");
    }
    let app = app(&dirs, LUMEN);
    // (`out` was a folder of the archive's own by the time its link was looked at.)
    assert!(app.join("out").symlink_metadata().unwrap().is_dir());
    for name in ["whole", "round", "copied", "copied2"] {
        assert!(app.join(name).symlink_metadata().is_err(), "{name}");
    }
    let _ = std::fs::remove_dir_all(home);
}

/// The same of a zip, which says its names and links in ways of its own.
#[test]
#[cfg(unix)]
fn nothing_is_written_outside_its_folder_from_a_zip() {
    let (home, dirs) = home("escape-zip");
    std::fs::write(home.join("mine"), "mine").unwrap();
    let plain = zip::write::SimpleFileOptions::default();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("lumen", plain.unix_permissions(0o755)).unwrap();
    zip.write_all(&program(WINDOW)).unwrap();
    // (Names of one length, put into the finished file as they are: the writer would
    // mend them.)
    let names = ["../../../../mine", "../up", "/tmp/crumpet-unpacked-zip-escape"];
    for name in names {
        zip.start_file("_".repeat(name.len()), plain).unwrap();
        zip.write_all(b"theirs").unwrap();
    }
    zip.add_symlink("out", "../../../..", plain).unwrap();
    zip.add_symlink("again", "lumen", plain).unwrap();
    let mut zip = zip.finish().unwrap().into_inner();
    for name in names {
        let stands = "_".repeat(name.len()).into_bytes();
        for at in 1..zip.len() - stands.len() {
            let whole = zip[at - 1] != b'_' && zip.get(at + stands.len()) != Some(&b'_');
            if whole && zip[at..].starts_with(&stands) {
                zip[at..at + stands.len()].copy_from_slice(name.as_bytes());
            }
        }
    }
    let done = unpack(&home, &dirs, LUMEN, &zip, "lumen").unwrap();
    assert!(matches!(done, Unpacked::Ready(_)));
    assert_eq!(std::fs::read_to_string(home.join("mine")).unwrap(), "mine");
    assert!(!Path::new(names[2]).exists());
    let app = app(&dirs, LUMEN);
    assert!(!app.join("up").exists() && !folder_for(&dirs, LUMEN).join("up").exists());
    assert!(app.join("out").symlink_metadata().is_err());
    assert_eq!(std::fs::read_link(app.join("again")).unwrap(), Path::new("lumen"), "a link is one here too");
    let _ = std::fs::remove_dir_all(home);
}

/// A small archive cannot fill the disk with files.
#[test]
fn an_archive_holds_only_so_much() {
    let (home, _) = home("much");
    let mut go_on = |_: u64, _: Option<u64>| true;
    let mut into = Into {
        top: home.clone(),
        files: BTreeMap::new(),
        links: Vec::new(),
        written: MOST_BYTES - 3,
        progress: &mut go_on,
    };
    into.file(Path::new("a"), &mut &b"123"[..], false).unwrap();
    assert!(into.file(Path::new("b"), &mut &b"1"[..], false).is_err(), "more than fits");
    into.written = 0;
    into.files = (0..MOST_FILES).map(|n| (PathBuf::from(n.to_string()), Known::default())).collect();
    assert!(into.file(Path::new("c"), &mut &b"1"[..], false).is_err(), "too many");
    let _ = std::fs::remove_dir_all(home);
}

/// Which file is the program, in archives as makers pack them; and none where it could
/// be any of several.
#[test]
fn the_program_is_told_from_what_it_brings_along() {
    let (home, dirs) = home("choose");
    let (window, tool) = (program(WINDOW), program(""));
    let mut other = program("");
    other[18] = 0x16; // An IBM mainframe's.
    let pick = |id: &str, name: &str, pieces: &[Piece]| match unpack(&home, &dirs, id, &tar_of(pieces), name).unwrap() {
        Unpacked::Ready(_) => came_with(&folder_for(&dirs, id)).map(|came| (came.program, came.terminal)),
        _ => None,
    };
    let is = |program: &str, terminal: bool| Some((program.to_string(), terminal));
    // Named otherwise than its project, and alone.
    assert_eq!(
        pick("github:BurntSushi/ripgrep", "ripgrep-15.0-x86_64-linux", &[Runs("rg", &tool), File("doc/rg.1", b"x")]),
        is("rg", true)
    );
    // For both kinds of processor: this computer's, though the other has the shorter name.
    if std::env::consts::ARCH == "x86_64" {
        let mut narrow = window.clone();
        narrow[18] = 3;
        let both = [Runs("TideGame.x86", &narrow), Runs("TideGame.x86_64", &window)];
        assert_eq!(pick("github:tide/game", "TideGame", &both), is("TideGame.x86_64", false));
        assert_eq!(pick("github:tide/old", "TideGame", &both[..1]), is("TideGame.x86", false));
    }
    // Beside its helpers, one of them larger than it.
    assert_eq!(
        pick(
            "github:zed/zed",
            "zed-linux-x86_64.tar.gz",
            &[
                Runs("zed.app/bin/zed", &tool),
                Runs("zed.app/libexec/zed-editor", &window),
                Runs("zed.app/lib/ld.so", &tool)
            ]
        ),
        is("bin/zed", true),
    );
    // A script that starts Java, with Java itself in the folder.
    let script = b"#!/bin/sh\nexec java\n";
    assert_eq!(
        pick(
            "github:a/orchard",
            "orchard-3",
            &[Runs("bin/orchard.sh", script), Runs("jbr/bin/java", &window), Runs("install.sh", script)]
        ),
        is("bin/orchard.sh", false)
    );
    // Several, none called as the app is: not guessed at.
    assert_eq!(pick("github:a/tools", "suite-1.0", &[Runs("one", &tool), Runs("two", &tool)]), None);
    // No program at all, or one for other computers.
    assert_eq!(pick("github:a/fonts", "fonts-linux", &[File("a.ttf", b"x"), Runs("install.sh", script)]), None);
    assert_eq!(pick("github:a/frame", "frame-linux", &[Runs("frame", &other)]), None);
    assert!(!folder_for(&dirs, "github:a/frame").exists());
    // An AppImage in an archive is handed back, to be put in place as one.
    let mut image = program("");
    image[8..11].copy_from_slice(b"AI\x02");
    let done = unpack(&home, &dirs, "github:a/boxed", &tar_of(&[Runs("Boxed.AppImage", &image)]), "boxed").unwrap();
    assert!(matches!(&done, Unpacked::AppImage(file) if std::fs::read(file).unwrap() == image), "{done:?}");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn an_update_keeps_what_the_person_has_in_the_folder() {
    let (home, dirs) = home("update");
    let (first, second) = (program(&format!("{WINDOW} 1")), program(&format!("{WINDOW} 2")));
    let one = tar_of(&[
        Runs("lumen-1/lumen", &first),
        File("lumen-1/same.ini", b"as it comes"),
        File("lumen-1/new.ini", b"first"),
        File("lumen-1/gone.txt", b"only in the first"),
        File("lumen-1/kept.txt", b"changed, then dropped"),
        Link("lumen-1/old-link", "gone.txt"),
    ]);
    let two = tar_of(&[
        Runs("lumen-2/lumen", &second),
        File("lumen-2/same.ini", b"as it comes"),
        File("lumen-2/new.ini", b"second"),
        File("lumen-2/clash", b"the maker's"),
    ]);
    unpack(&home, &dirs, LUMEN, &one, "lumen").unwrap();
    let app = app(&dirs, LUMEN);
    let write = |name: &str, text: &str| {
        std::fs::create_dir_all(app.join(name).parent().unwrap()).unwrap();
        std::fs::write(app.join(name), text).unwrap();
    };
    write("saves/one.sav", "mine");
    write("same.ini", "my own settings");
    write("new.ini", "my other settings");
    write("kept.txt", "my words");
    write("clash", "mine too");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/nowhere", app.join("my-link")).unwrap();
    // It updated itself.
    std::fs::write(app.join("lumen"), program("its own newer one")).unwrap();

    unpack(&home, &dirs, LUMEN, &two, "lumen").unwrap();
    let read = |name: &str| std::fs::read_to_string(app.join(name)).unwrap_or_default();
    assert_eq!(std::fs::read(app.join("lumen")).unwrap(), second, "the program is the new one");
    assert_eq!(read("saves/one.sav"), "mine");
    assert_eq!(read("same.ini"), "my own settings", "the maker's did not change");
    assert_eq!((read("new.ini").as_str(), read("new.ini.yours").as_str()), ("second", "my other settings"));
    assert_eq!((read("clash").as_str(), read("clash.yours").as_str()), ("the maker's", "mine too"));
    assert_eq!(read("kept.txt"), "my words");
    assert!(!app.join("gone.txt").exists() && app.join("old-link").symlink_metadata().is_err());
    assert!(!app.join("lumen.yours").exists());
    #[cfg(unix)]
    assert_eq!(std::fs::read_link(app.join("my-link")).unwrap(), Path::new("/nowhere"));
    assert!(!folder_for(&dirs, LUMEN).join("before").exists());

    // One that cannot be read, has no program in it, or is called off leaves it be.
    let archive = put(&home, &one);
    let folder = folder_for(&dirs, LUMEN);
    assert!(matches!(install(&dirs, &archive, &folder, &["lumen"], &mut |_, _| false), Err(Error::Cancelled)));
    assert!(unpack(&home, &dirs, LUMEN, &gz(&one)[..200], "lumen").is_err());
    assert_eq!(unpack(&home, &dirs, LUMEN, &tar_of(&[File("a", b"b")]), "lumen").unwrap(), Unpacked::NoProgram);
    assert_eq!(std::fs::read(app.join("lumen")).unwrap(), second);
    assert!(!folder.join("new").exists());
    let _ = std::fs::remove_dir_all(home);
}

/// What was the person's before an update is theirs after it, whatever the new version has
/// in its place, and after the next one too.
#[test]
fn an_update_never_loses_what_the_person_has() {
    let (home, dirs) = home("clash");
    let lumen = program(WINDOW);
    let version = |ini: &str, more: &[Piece]| {
        let mut pieces = vec![Runs("lumen", &lumen), File("new.ini", ini.as_bytes())];
        pieces.extend(more.iter().map(|piece| match piece {
            File(name, bytes) => File(name, bytes),
            Runs(name, bytes) => Runs(name, bytes),
            Link(name, to) | Hard(name, to) => Link(name, to),
        }));
        tar_of(&pieces)
    };
    let app = app(&dirs, LUMEN);
    let folder = folder_for(&dirs, LUMEN);
    unpack(&home, &dirs, LUMEN, &version("1", &[File("lib64/a.so", b"a"), File("saves/none", b"-")]), "lumen").unwrap();
    std::fs::write(app.join("new.ini"), "my first").unwrap();
    std::fs::write(app.join("saves/one.sav"), "saved").unwrap();
    // A folder of the maker's is a link now, and the one with something of the person's a file.
    let second = version("2, longer", &[File("lib/a.so", b"a"), Link("lib64", "lib"), File("saves", b"a file")]);
    unpack(&home, &dirs, LUMEN, &second, "lumen").unwrap();
    let read = |name: &str| std::fs::read_to_string(app.join(name)).unwrap_or_default();
    assert_eq!((read("saves").as_str(), read("saves.yours/one.sav").as_str()), ("a file", "saved"));
    assert!(!app.join("saves.yours/none").exists() && !app.join("lib64.yours").exists(), "the maker's are not theirs");
    assert!(!folder.join("before").exists(), "nothing is left to stand in the way of the next one");
    // They change the same settings again.
    std::fs::write(app.join("new.ini"), "my second").unwrap();
    unpack(&home, &dirs, LUMEN, &version("3 is longer still", &[]), "lumen").unwrap();
    assert_eq!(read("new.ini"), "3 is longer still");
    assert_eq!((read("new.ini.yours").as_str(), read("new.ini.yours-2").as_str()), ("my first", "my second"));
    assert_eq!(read("saves.yours/one.sav"), "saved");
    let _ = std::fs::remove_dir_all(home);
}

/// They moved a folder to another disk and left a link: it leads there after an update too.
#[test]
#[cfg(unix)]
fn a_folder_the_person_moved_away_stays_where_it_is() {
    let (home, dirs) = home("moved");
    let lumen = program(WINDOW);
    let version =
        |save: &str| tar_of(&[Runs("lumen", &lumen), File("saves/none", b"-"), File("maps/a", save.as_bytes())]);
    unpack(&home, &dirs, LUMEN, &version("1"), "lumen").unwrap();
    let app = app(&dirs, LUMEN);
    for name in ["saves", "maps"] {
        std::fs::rename(app.join(name), home.join(name)).unwrap();
        std::fs::write(home.join(name).join("one.sav"), "saved").unwrap();
        std::os::unix::fs::symlink(home.join(name), app.join(name)).unwrap();
    }
    unpack(&home, &dirs, LUMEN, &version("newer"), "lumen").unwrap();
    assert_eq!(std::fs::read_to_string(app.join("saves/one.sav")).unwrap(), "saved");
    // There is something new of the maker's in this one: both are kept.
    assert_eq!(std::fs::read_to_string(app.join("maps/a")).unwrap(), "newer");
    assert_eq!(std::fs::read_to_string(app.join("maps.yours/one.sav")).unwrap(), "saved");
    assert_eq!(std::fs::read_to_string(home.join("maps/a")).unwrap(), "1", "and nothing is written there");
    let _ = std::fs::remove_dir_all(home);
}

/// The power went after the new version was in place, and they went on using it: what they
/// saved in it since is not lost for what they had before.
#[test]
#[cfg(unix)]
fn what_was_saved_after_an_update_was_cut_short_is_kept_too() {
    let (home, dirs) = home("used-since");
    let one = program(WINDOW);
    let version = |text: &[u8]| {
        tar_of(&[Runs("lumen", &one), File("saves/none", b"-"), File("same.ini", b"as it comes"), File("a", text)])
    };
    unpack(&home, &dirs, LUMEN, &version(b"1"), "lumen").unwrap();
    let (folder, app) = (folder_for(&dirs, LUMEN), app(&dirs, LUMEN));
    // As it is where the update to another version was cut off: both are there.
    unpack(&home, &dirs, "github:ann/other", &version(b"1"), "lumen").unwrap();
    std::fs::rename(&app, folder.join("before")).unwrap();
    std::fs::copy(folder.join(CAME_WITH), folder.join(BEFORE_WITH)).unwrap();
    std::fs::rename(self::app(&dirs, "github:ann/other"), &app).unwrap();
    let before = folder.join("before");
    std::fs::rename(before.join("saves"), home.join("saves")).unwrap();
    std::fs::write(home.join("saves/old.sav"), "old").unwrap();
    std::os::unix::fs::symlink(home.join("saves"), before.join("saves")).unwrap();
    std::fs::write(before.join("same.ini"), "mine, before").unwrap();
    std::fs::write(app.join("saves/new.sav"), "new").unwrap();
    std::fs::write(app.join("same.ini"), "mine, since").unwrap();

    unpack(&home, &dirs, LUMEN, &version(b"2"), "lumen").unwrap();
    let read = |name: &str| std::fs::read_to_string(app.join(name)).unwrap_or_default();
    assert_eq!((read("saves/new.sav").as_str(), read("saves.yours/old.sav").as_str()), ("new", "old"));
    assert_eq!((read("same.ini").as_str(), read("same.ini.yours").as_str()), ("mine, since", "mine, before"));
    let _ = std::fs::remove_dir_all(home);
}

/// What cannot be read cannot be moved, and is not deleted either.
#[test]
#[cfg(unix)]
fn what_could_not_be_moved_is_left_where_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let (home, dirs) = home("closed");
    let archive = tar_of(&[Runs("lumen", &program(WINDOW))]);
    unpack(&home, &dirs, LUMEN, &archive, "lumen").unwrap();
    let (folder, closed) = (folder_for(&dirs, LUMEN), app(&dirs, LUMEN).join("saves"));
    std::fs::create_dir(&closed).unwrap();
    std::fs::write(closed.join("one.sav"), "saved").unwrap();
    let may = |place: &Path, mode| std::fs::set_permissions(place, std::fs::Permissions::from_mode(mode)).unwrap();
    may(&closed, 0);
    // (An administrator reads everything: then there is nothing to try.)
    if std::fs::read_dir(&closed).is_err() {
        unpack(&home, &dirs, LUMEN, &archive, "lumen").unwrap();
        assert!(folder.join("before/saves").is_dir());
        assert!(unpack(&home, &dirs, LUMEN, &archive, "lumen").is_err(), "nor by the next one");
        may(&folder.join("before/saves"), 0o755);
        unpack(&home, &dirs, LUMEN, &archive, "lumen").unwrap();
        assert_eq!(std::fs::read_to_string(closed.join("one.sav")).unwrap(), "saved");
        assert!(!folder.join("before").exists());
    }
    may(&closed, 0o755);
    let _ = std::fs::remove_dir_all(home);
}

/// The power goes between the two moves of an update: the next one finds the person's
/// files, wherever they were left.
#[test]
fn an_update_that_was_cut_short_is_mended_by_the_next() {
    let (home, dirs) = home("cut");
    let archive = |text: &str| tar_of(&[Runs("lumen", &program(WINDOW)), File("a.ini", text.as_bytes())]);
    unpack(&home, &dirs, LUMEN, &archive("1"), "lumen").unwrap();
    let (folder, app) = (folder_for(&dirs, LUMEN), app(&dirs, LUMEN));
    std::fs::write(app.join("one.sav"), "mine").unwrap();
    // After the first move: there is no program at all.
    std::fs::rename(&app, folder.join("before")).unwrap();
    unpack(&home, &dirs, LUMEN, &archive("2"), "lumen").unwrap();
    assert_eq!(std::fs::read_to_string(app.join("one.sav")).unwrap(), "mine");
    // After the second: the new one is there, and the person's files are not in it yet.
    std::fs::rename(&app, folder.join("before")).unwrap();
    std::fs::copy(folder.join(CAME_WITH), folder.join(BEFORE_WITH)).unwrap();
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("lumen"), program(WINDOW)).unwrap();
    std::fs::write(app.join("a.ini"), "3").unwrap();
    unpack(&home, &dirs, LUMEN, &archive("4"), "lumen").unwrap();
    assert_eq!(std::fs::read_to_string(app.join("one.sav")).unwrap(), "mine");
    assert_eq!(std::fs::read_to_string(app.join("a.ini")).unwrap(), "4");
    assert!(!folder.join("before").exists() && !folder.join(BEFORE_WITH).exists());
    let _ = std::fs::remove_dir_all(home);
}

/// A program for the terminal can be typed there, and is only ever given a name nobody
/// else has; the command goes when the program does.
#[test]
#[cfg(target_os = "linux")]
fn a_program_for_the_terminal_gets_its_command() {
    let (home, dirs) = home("command");
    let bin = home.join(".local/bin");
    let script = b"#!/bin/sh\necho \"ran $*\"\n";
    let id = "github:a/say";
    unpack(&home, &dirs, id, &tar_of(&[Runs("say-linux-amd64", script)]), "say-linux-amd64").unwrap();
    let command = bin.join("say");
    let said = std::process::Command::new(&command).args(["one", "two  words"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), "ran one two  words\n");
    // The next version keeps it.
    unpack(&home, &dirs, id, &tar_of(&[Runs("say-linux-amd64", script)]), "say").unwrap();
    assert!(command.is_file());
    assert!(super::super::remove_placed(&dirs, &folder_for(&dirs, id).join("run")));
    assert!(!command.exists());
    // They write one of their own over it: it is theirs from then on.
    unpack(&home, &dirs, id, &tar_of(&[Runs("say", script)]), "say").unwrap();
    std::fs::write(&command, "mine").unwrap();
    assert!(remove(&folder_for(&dirs, id)));
    assert_eq!(std::fs::read_to_string(&command).unwrap(), "mine");
    // The person's own is never replaced, nor removed.
    std::fs::write(&command, "mine").unwrap();
    unpack(&home, &dirs, id, &tar_of(&[Runs("say", script)]), "say").unwrap();
    assert_eq!(std::fs::read_to_string(&command).unwrap(), "mine");
    assert!(remove(&folder_for(&dirs, id)));
    assert_eq!(std::fs::read_to_string(&command).unwrap(), "mine");
    // Nor is one of the system's put in the shade.
    std::fs::remove_file(&command).unwrap();
    std::fs::create_dir_all(home.join("usr-bin")).unwrap();
    std::fs::write(home.join("usr-bin/say"), "the system's").unwrap();
    unpack(&home, &dirs, id, &tar_of(&[Runs("say", script)]), "say").unwrap();
    assert!(!command.exists());
    // Started where there is no terminal, and none to open: it says so.
    let said = std::process::Command::new(folder_for(&dirs, id).join("run"))
        .env("PATH", home.join("none"))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(!said.status.success() && String::from_utf8_lossy(&said.stderr).contains("used in a terminal"), "{said:?}");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn names_are_told_from_versions_and_systems() {
    for (said, name) in [
        ("kubectl-v1.30-linux-amd64", "kubectl"),
        ("Lumen Editor", "lumeneditor"),
        ("gh_2.60_linux_amd64.tar.gz", "gh"),
        ("nvim-linux-x86_64.tar.gz", "nvim"),
        ("7zip-24-x64", "7zip"),
        ("TideGame.x86_64", "tidegame"),
    ] {
        assert_eq!(plain(said), name, "{said}");
    }
    for (said, name) in [
        ("kubectl-linux-amd64", "kubectl"),
        ("tool-v1.2", "tool"),
        ("TideGame.x86_64", "TideGame"),
        ("yt-dlp_linux", "yt-dlp"),
        ("kube-vip", "kube-vip"),
        ("log-viewer", "log-viewer"),
        ("-odd", "-odd"),
    ] {
        assert_eq!(typed(said), name, "{said}");
    }
    assert_eq!(without_ending("Lumen-1.2.tar.gz"), "Lumen-1.2");
    assert_eq!(without_ending(".zip"), ".zip");
}

/// What an app was unpacked into stays its folder when its project is renamed: the
/// person's files are in it.
#[test]
fn an_app_keeps_its_folder_under_another_name() {
    use crumpet_fetch::library::Library;
    use crumpet_fetch::model::{AppId, AppSummary};
    let (home, dirs) = home("renamed");
    let archive = tar_of(&[Runs("lumen", &program("one"))]);
    let Ok(Unpacked::Ready(run)) = unpack(&home, &dirs, LUMEN, &archive, "lumen") else { panic!() };
    let summary = AppSummary::new(AppId::parse("github:bea/shine").unwrap(), "Shine");
    let mut here = InstalledApp::new(&summary, "1", "Archive", "lumen.tar", 0);
    let own = folder_for(&dirs, "github:bea/shine");
    here.path = Some(run.display().to_string());
    assert_eq!(folder_for_app(&dirs, "github:bea/shine", Some(&here)), own, "one the person keeps is theirs");
    here.store_managed = true;
    assert_eq!(folder_for_app(&dirs, "github:bea/shine", Some(&here)), run.parent().unwrap());

    // It becomes an AppImage: the folder stays, with what the person saved in it, until
    // the app is removed.
    let image = dirs.applications.join("Shine.AppImage");
    std::fs::write(&image, "an AppImage").unwrap();
    here.path = Some(image.display().to_string());
    here.left_behind = vec![run.display().to_string()];
    let library = Library { library: vec![here.clone()], ..Library::default() };
    assert!(crate::install::clear_left_behind(&dirs, &library, None).is_empty());
    assert!(run.is_file());
    assert!(crate::install::remove_app(&dirs, &Library::default(), &here));
    assert!(!image.exists() && !run.parent().unwrap().exists());
    std::fs::remove_dir_all(&home).unwrap();
}
