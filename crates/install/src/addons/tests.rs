use super::games::{all_in, find_in, in_prefixes, is_of, prefixes, Places};
use super::*;
use crumpet_fetch::model::SourceKind;
use crumpet_fetch::platform::Platform;
use std::io::Write;

/// One file of a zip, as a hostile one may be written: any name, kind and flags.
struct Raw {
    name: Vec<u8>,
    data: Vec<u8>,
    mode: u32,
    flags: u16,
    /// What it says it unpacks to, where that is not true.
    says: Option<u32>,
}

fn raw(name: &str, data: &[u8]) -> Raw {
    Raw { name: name.as_bytes().to_vec(), data: data.to_vec(), mode: 0, flags: 0x800, says: None }
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 })
    })
}

/// A zip written by hand: a library would not write the ones that matter here.
fn zip_of(files: &[Raw]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for file in files {
        let at = out.len() as u32;
        let mut both = Vec::new();
        both.extend(file.flags.to_le_bytes());
        both.extend([0, 0, 0, 0, 0x21, 0x5a]);
        both.extend(crc(&file.data).to_le_bytes());
        both.extend((file.data.len() as u32).to_le_bytes());
        both.extend(file.says.unwrap_or(file.data.len() as u32).to_le_bytes());
        both.extend((file.name.len() as u16).to_le_bytes());
        both.extend([0, 0]);
        out.extend(b"PK\x03\x04\x14\x00");
        out.extend(&both);
        out.extend(&file.name);
        out.extend(&file.data);
        list.extend(b"PK\x01\x02\x14\x03\x14\x00");
        list.extend(&both);
        list.extend([0; 6]);
        list.extend((file.mode << 16).to_le_bytes());
        list.extend(at.to_le_bytes());
        list.extend(&file.name);
    }
    let (at, count) = (out.len() as u32, (files.len() as u16).to_le_bytes());
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count);
    out.extend(count);
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn plain_zip(files: &[(&str, &str)]) -> Vec<u8> {
    zip_of(&files.iter().map(|(name, text)| raw(name, text.as_bytes())).collect::<Vec<_>>())
}

/// A site that has one file.
struct Site(Vec<u8>);

impl Http for Site {
    fn get(&self, url: &str) -> Result<String> {
        panic!("nothing is asked but the file: {url}")
    }
    fn download(&self, _: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        use sha2::Digest;
        std::fs::create_dir_all(dest.parent().unwrap())?;
        if !progress(self.0.len() as u64, None) {
            return Err(Error::Cancelled);
        }
        std::fs::write(dest, &self.0)?;
        Ok(crumpet_fetch::http::hex(&sha2::Sha256::digest(&self.0)))
    }
}

/// A device of its own for one test, gone when the test is over.
struct Device {
    root: PathBuf,
    dirs: Dirs,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn device(tag: &str) -> Device {
    let root = std::env::temp_dir().join(format!("crumpet-addons-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut dirs = Dirs::for_current_user();
    dirs.config = root.join("config");
    dirs.cache = root.join("cache");
    dirs.applications = root.join("Applications");
    dirs.downloads = root.join("Downloads");
    std::fs::create_dir_all(&root).unwrap();
    Device { root, dirs }
}

const ADDONS: &str = "_retail_/Interface/AddOns";

impl Device {
    /// World of Warcraft, as it is today and as it first was, with the person's settings.
    fn warcraft(&self) -> GameFolder {
        let path = self.root.join("World of Warcraft");
        write(path.join("_retail_/Wow.exe"), "MZ");
        write(path.join("_classic_era_/WowClassic.exe"), "MZ");
        write(path.join("_retail_/WTF/Config.wtf"), "SET mine");
        // Left by an uninstall: no program, so not the game.
        write(path.join("_classic_/WTF/Config.wtf"), "SET old");
        let places = Places { os: Os::Windows, warcraft: vec![path], steam: vec![], roaming: None, luanti: vec![] };
        find_in(&places, &[], &Place::Warcraft(vec![])).pop().unwrap()
    }

    /// A game from Steam made with Unity, for Windows, on Linux.
    fn unity(&self) -> GameFolder {
        let steam = self.root.join("steamapps");
        write(
            steam.join("appmanifest_892970.acf"),
            "\"AppState\"\n{\n\"name\" \"Vikings\"\n\"StateFlags\" \"4\"\n\"installdir\" \"Vikings Game\"\n}",
        );
        write(steam.join("common/Vikings Game/vikings.exe"), "MZ");
        write(steam.join("common/Vikings Game/vikings_Data/level0"), "a level");
        let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![steam], roaming: None, luanti: vec![] };
        find_in(&places, &[], &Place::BepInEx(892970)).pop().unwrap()
    }

    fn put(&self, package: &Package, folder: &GameFolder, zip: Vec<u8>) -> Result<Installed> {
        install(&Site(zip), &self.dirs, package, folder, None, &mut |_, _| true)
    }

    /// The same, with a yes to the question that comes, if one does.
    fn take_over(&self, package: &Package, folder: &GameFolder, zip: Vec<u8>) -> Result<Installed> {
        let first = self.put(package, folder, zip.clone());
        let Err(Error::Told(told)) = &first else { return first };
        let Action::TakeOver(text) = &told.action else { return first };
        install(&Site(zip), &self.dirs, package, folder, Some(text), &mut |_, _| true)
    }
}

fn package(id: &str, version: &str, place: Place) -> Package {
    Package {
        id: AppId::new(SourceKind::Own, id),
        name: id.rsplit('/').next().unwrap().to_string(),
        version: version.into(),
        url: "https://files.example/one.zip".into(),
        file_name: "one.zip".into(),
        size: None,
        sha256: None,
        place,
        needs: vec![],
        others: vec![],
    }
}

fn retail(id: &str, version: &str) -> Package {
    package(id, version, Place::Warcraft(vec![Warcraft::Retail]))
}

/// Everything in a folder, with what is in each file: to tell whether anything changed.
fn all_of(folder: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(next) = waiting.pop() {
        for entry in std::fs::read_dir(next).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/");
            if entry.file_type().unwrap().is_dir() {
                waiting.push(path);
                found.push((format!("{name}/"), String::new()));
            } else {
                found.push((name, std::fs::read_to_string(&path).unwrap_or_default()));
            }
        }
    }
    found.sort();
    found
}

fn names(folder: &Path) -> Vec<String> {
    all_of(folder).into_iter().map(|(name, _)| name).filter(|name| !name.ends_with('/')).collect()
}

fn said(result: Result<Installed>) -> Told {
    result.expect_err("it was installed").told("it")
}

const BAGS: [(&str, &str); 3] =
    [("Bags/Bags.toc", "## Title: Bags"), ("Bags/bags.lua", "print(1)"), ("Bags/art/bag.tga", "picture")];

#[test]
fn an_add_on_goes_into_the_versions_it_is_for_and_leaves_no_trace_when_removed() {
    let device = device("warcraft");
    let game = device.warcraft();
    assert_eq!(game.game, Game::Warcraft(vec![Warcraft::Retail, Warcraft::ClassicEra]));
    let before = all_of(&game.path);
    let mut files = BAGS.to_vec();
    files.extend([("Bags/LICENSE", "free"), ("Bags/thing.xyz", "?"), ("README.md", "hello"), ("docs/a.txt", "hello")]);
    let every = package("bags", "1.0", Place::Warcraft(Warcraft::ALL.to_vec()));
    let done = device.put(&every, &game, plain_zip(&files)).unwrap();
    assert_eq!(done.versions, ["_retail_", "_classic_era_"]);
    assert_eq!(done.needs_launch_option, None);
    assert!(done.next_step().contains("/reload"));
    for version in ["_retail_", "_classic_era_"] {
        let addons = game.path.join(version).join("Interface/AddOns");
        // Its own folder and nothing beside it; what the game cannot use stays out.
        assert_eq!(names(&addons), ["Bags/Bags.toc", "Bags/LICENSE", "Bags/art/bag.tga", "Bags/bags.lua"]);
    }
    assert!(!game.path.join("_classic_/Interface").exists());
    assert_eq!(installed(&device.dirs).unwrap(), std::slice::from_ref(&done));
    assert!(names(&device.dirs.cache).is_empty(), "the download is gone");
    assert_eq!(remove(&device.dirs, &done).unwrap(), Removed::default());
    assert_eq!(all_of(&game.path), before);
    assert!(installed(&device.dirs).unwrap().is_empty());
    assert!(matches!(remove(&device.dirs, &done), Err(Error::NotFound(_))));
}

#[test]
fn a_file_made_to_do_harm_is_refused_whole_and_the_game_is_as_it_was() {
    let device = device("hostile");
    let (warcraft, unity) = (device.warcraft(), device.unity());
    let before = all_of(&device.root);
    let mode = |name: &str, mode: u32| Raw { mode, ..raw(name, b"../../WTF") };
    let locked = Raw { flags: 0x801, ..raw("Bags/a.lua", b"0123456789abcdef") };
    let larger = Raw { says: Some(3), ..raw("Bags/a.lua", b"more than it says") };
    let long = format!("Bags/{}.lua", "a".repeat(241));
    let deep = format!("Bags/{}a.lua", "a/".repeat(30));
    let mut hostile: Vec<(&str, Vec<Raw>)> = [
        "/etc/cron.d/x.lua",
        "../x.lua",
        "Bags/../../../WTF/Config.wtf",
        "Bags/./a.lua",
        "Bags//a.lua",
        "C:/x.lua",
        "Bags/C:x.lua",
        "Bags/a.lua:hidden",
        "..\\..\\WTF\\Config.wtf",
        "Bags\\a.lua",
        "\\\\server\\share\\a.lua",
        "Bags/aux.lua",
        "Bags/NUL",
        "Bags/com1.lua",
        "Bags/LPT¹.txt",
        "Bags/a.lua ",
        "Bags/a.lua.",
        "Bags /a.lua",
        "Bags/a\0.lua",
        "Bags/a\n.lua",
        "Bags/a?.lua",
        long.as_str(),
        deep.as_str(),
    ]
    .into_iter()
    .map(|name| (name, vec![raw(name, b"x")]))
    .collect();
    hostile.extend([
        ("a link", vec![mode("Bags/link.lua", 0o120777)]),
        ("a link to a folder, and a file through it", vec![mode("Bags/art", 0o120777), raw("Bags/art/a.lua", b"x")]),
        ("a device", vec![mode("Bags/a.lua", 0o020666)]),
        ("a pipe", vec![mode("Bags/a.lua", 0o010666)]),
        ("a folder that is a file", vec![mode("Bags/a.lua", 0o040755)]),
        ("a file that is a folder", vec![mode("Bags/a.lua/", 0o100644)]),
        ("two that differ in capitals", vec![raw("Bags/A.lua", b"x"), raw("Bags/a.lua", b"y")]),
        ("two folders that differ in capitals", vec![raw("Bags/Art/a.lua", b"x"), raw("Bags/art/b.lua", b"y")]),
        ("two of one name", vec![raw("Bags/a.lua", b"x"), raw("Bags/a.lua", b"y")]),
        ("a file in a file", vec![raw("Bags/a.lua", b"x"), raw("Bags/a.lua/b.lua", b"y")]),
        ("one that is locked", vec![locked]),
        ("one larger than it says", vec![larger]),
    ]);
    let loader = [("P/BepInEx/core/BepInEx.dll", "MZ"), ("P/winhttp.dll", "MZ")];
    for (what, files) in hostile {
        // Each into every kind of game: beside what would be a good add-on by itself.
        let with = |good: &[(&str, &str)]| {
            let mut all: Vec<Raw> = good.iter().map(|(name, text)| raw(name, text.as_bytes())).collect();
            all.extend(files.iter().map(|one| Raw { name: one.name.clone(), data: one.data.clone(), ..*one }));
            zip_of(&all)
        };
        let told = said(device.put(&retail("bags", "1"), &warcraft, with(&BAGS)));
        assert!(told.summary.contains("nothing was installed"), "{what}: {told:?}");
        for place in [Place::BepInEx(892970), Place::BepInExItself(892970)] {
            // (That one shows once it is unpacked, and a pack's other files never are.)
            if what == "one larger than it says" && place == Place::BepInExItself(892970) {
                continue;
            }
            let told = said(device.put(&package("a/Mod", "1", place), &unity, with(&loader)));
            assert!(told.summary.contains("nothing was installed"), "{what}: {told:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&device.dirs.config);
    let _ = std::fs::remove_dir_all(&device.dirs.cache);
    assert_eq!(all_of(&device.root), before);
}

#[test]
fn a_small_file_that_unpacks_to_a_huge_one_is_refused_before_it_does() {
    let device = device("bomb");
    let game = device.warcraft();
    let packed = |sizes: &[usize]| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("Bags/Bags.toc", how).unwrap();
        for (at, size) in sizes.iter().enumerate() {
            zip.start_file(format!("Bags/{at}.tga"), how).unwrap();
            zip.write_all(&vec![0u8; *size]).unwrap();
        }
        zip.finish().unwrap().into_inner()
    };
    let mib = 1024 * 1024;
    let bomb = packed(&[50 * mib, 50 * mib]);
    assert!(bomb.len() < mib / 4, "{}", bomb.len());
    let told = said(device.put(&retail("bags", "1"), &game, bomb));
    assert!(told.summary.contains("larger than an add-on should be"), "{told:?}");
    // A picture that is all one colour packs as well, and is no bomb.
    device.put(&retail("bags", "1"), &game, packed(&[20 * mib])).unwrap();
    // The same, saying that it unpacks to three bytes: found out while it is unpacked, and
    // not once it has filled the disk.
    let mut lying = packed(&[20 * mib]);
    let size = (20 * mib as u32).to_le_bytes();
    while let Some(at) = lying.windows(4).position(|four| four == size) {
        lying[at..at + 4].copy_from_slice(&3u32.to_le_bytes());
    }
    let mut pieces = 0;
    let result = install(&Site(lying), &device.dirs, &retail("bags", "2"), &game, None, &mut |_, _| {
        pieces += 1;
        true
    });
    assert!(said(result).summary.contains("nothing was installed") && pieces < 5, "{pieces}");
    // Too many files.
    let many: Vec<Raw> = (0..30_001).map(|n| raw(&format!("Bags/{n}.lua"), b"")).collect();
    assert_eq!(said(device.put(&retail("many", "1"), &game, zip_of(&many))).summary, told.summary);
    // Two entries of the list that are one and the same piece of the file.
    let mut shared = zip_of(&[raw("Bags/Bags.toc", b"x"), raw("Bags/a.lua", b"12345"), raw("Bags/b.lua", b"12345")]);
    let last = shared.windows(4).rposition(|four| four == b"PK\x01\x02").unwrap();
    let middle = shared[..last].windows(4).rposition(|four| four == b"PK\x01\x02").unwrap();
    let where_it_is: Vec<u8> = shared[middle + 42..middle + 46].to_vec();
    shared[last + 42..last + 46].copy_from_slice(&where_it_is);
    let told = said(device.put(&retail("shared", "1"), &game, shared));
    assert!(told.detail.contains("overlap"), "{told:?}");
}

#[test]
fn a_program_among_an_add_ons_files_refuses_all_of_it_and_is_named() {
    let device = device("programs");
    let (game, unity) = (device.warcraft(), device.unity());
    let before = all_of(&game.path);
    let ends = "exe dll bat cmd ps1 js vbs lnk so dylib sh scr msi com jar hta reg EXE so.1";
    for end in ends.split(' ') {
        // Also in a folder that would not have been put in at all.
        for name in [format!("Bags/deep/run.{end}"), format!("other/run.{end}"), format!("run.{end}")] {
            let mut files = BAGS.to_vec();
            files.push((&name, "x"));
            let told = said(device.put(&retail("bags", "1"), &game, plain_zip(&files)));
            assert!(told.detail.ends_with(&name), "{name}: {told:?}");
        }
    }
    assert_eq!(all_of(&game.path), before);
    // A plug-in for BepInEx is a library, and may be; what a person would start may not.
    let mod_of = package("maker/Mod", "1", Place::BepInEx(892970));
    let told = said(device.put(&mod_of, &unity, plain_zip(&[("Mod.dll", "MZ"), ("setup.bat", "x")])));
    assert!(told.detail.ends_with("setup.bat"), "{told:?}");
    // Nor may a pack of the loader bring a library or a script the loader does not have.
    let pack = package("maker/BepInExPack", "1", Place::BepInExItself(892970));
    for more in ["P/version.dll", "P/other.sh", "P/BepInEx/core/run.exe", "P/vikings_Data/Managed/a.dll"] {
        let files = [("P/BepInEx/core/BepInEx.dll", "MZ"), ("P/winhttp.dll", "MZ"), (more, "MZ")];
        assert!(said(device.put(&pack, &unity, plain_zip(&files))).detail.ends_with(more), "{more}");
    }
}

#[test]
fn only_folders_with_a_toc_of_their_own_name_are_add_ons() {
    let device = device("toc");
    let game = device.warcraft();
    let zip = plain_zip(&[
        ("Bags_Options/Bags_Options-Classic.toc", "x"),
        ("Bags_Data/bags_data_Mainline.toc", "x"),
        ("Wrapped-1.0/Bags/Bags.toc", "x"),
        ("Other/Bags.toc", "x"),
        ("Bags/BagsMore.toc", "x"),
    ]);
    device.put(&retail("bags", "1"), &game, zip).unwrap();
    let put = ["Bags_Data/bags_data_Mainline.toc", "Bags_Options/Bags_Options-Classic.toc"];
    assert_eq!(names(&game.path.join(ADDONS)), put);
    for none in [&[("Bags.toc", "x")][..], &[("Bags/readme.txt", "x")], &[("Bags-1.0/Bags.toc", "x")]] {
        let told = said(device.put(&retail("none", "1"), &game, plain_zip(none)));
        assert!(told.summary.starts_with("There is no add-on"), "{told:?}");
    }
}

#[test]
fn a_newer_version_takes_the_place_of_the_older_and_keeps_what_is_the_persons() {
    let device = device("update");
    let game = device.warcraft();
    let addons = game.path.join(ADDONS);
    device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    // The person changed one file, and put one there of their own.
    write(addons.join("Bags/bags.lua"), "print('mine')");
    write(addons.join("Bags/art/own.tga"), "my picture");
    let newer = [("Bags/Bags.toc", "2"), ("Bags/bags.lua", "print(2)"), ("Bags/new.lua", "new")];
    let done = device.put(&retail("bags", "2"), &game, plain_zip(&newer)).unwrap();
    let read = |name: &str| std::fs::read_to_string(addons.join(name)).unwrap();
    assert_eq!(names(&addons), ["Bags/Bags.toc", "Bags/art/own.tga", "Bags/bags.lua", "Bags/new.lua"]);
    assert_eq!((read("Bags/Bags.toc"), read("Bags/bags.lua")), ("2".into(), "print(2)".into()));
    let kept = done.replaced.clone().unwrap().join(ADDONS).join("Bags/bags.lua");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "print('mine')");
    assert_eq!(installed(&device.dirs).unwrap(), std::slice::from_ref(&done), "one entry, the newer");
    // Theirs stays when the add-on goes, and what they changed is kept elsewhere.
    write(addons.join("Bags/new.lua"), "changed");
    let removed = remove(&device.dirs, &done).unwrap();
    assert_eq!(names(&addons), ["Bags/art/own.tga"]);
    let kept = removed.kept.unwrap().join(ADDONS).join("Bags/new.lua");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "changed");
}

#[test]
fn one_version_of_the_game_is_updated_without_the_others() {
    let device = device("parted");
    let game = device.warcraft();
    let era = game.path.join("_classic_era_/Interface/AddOns/Bags/Bags.toc");
    let both = Place::Warcraft(vec![Warcraft::Retail, Warcraft::ClassicEra]);
    device.put(&package("bags", "1", both), &game, plain_zip(&[("Bags/Bags.toc", "one")])).unwrap();
    let newer = device.put(&retail("bags", "2"), &game, plain_zip(&[("Bags/Bags.toc", "two")])).unwrap();
    assert_eq!(std::fs::read_to_string(&era).unwrap(), "one");
    let all = installed(&device.dirs).unwrap();
    let kept: Vec<_> = all.iter().map(|one| (one.version.as_str(), one.versions.join(","), one.files.len())).collect();
    assert_eq!(kept, [("1", "_classic_era_".to_string(), 1), ("2", "_retail_".to_string(), 1)]);
    remove(&device.dirs, &newer).unwrap();
    assert!(era.is_file() && !game.path.join("_retail_/Interface").exists());
}

#[test]
fn what_somebody_else_put_there_is_only_replaced_with_a_yes_and_then_kept() {
    let device = device("take-over");
    let game = device.warcraft();
    // (As Windows would spell it: the same folder there, and to the game on Linux.)
    let addons = game.path.join("_retail_/interface/addons");
    write(addons.join("bags/bags.toc"), "by hand");
    write(addons.join("bags/Own.lua"), "work of years");
    let before = all_of(&game.path);
    let told = said(device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)));
    assert_eq!(told.action, Action::TakeOver("bags".into()));
    assert_eq!(all_of(&game.path), before);
    assert!(!device.dirs.config.join("addons-replaced").exists());

    let done = device.take_over(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    assert_eq!(names(&addons), ["bags/Bags.toc", "bags/art/bag.tga", "bags/bags.lua"]);
    let kept = done.replaced.clone().unwrap();
    assert_eq!(names(&kept), ["_retail_/interface/addons/bags/Own.lua", "_retail_/interface/addons/bags/bags.toc"]);
    remove(&device.dirs, &done).unwrap();
    assert!(addons.is_dir() && names(&addons).is_empty() && !addons.join("bags").exists());

    // What another of Crumpet's add-ons put there is not taken over with any yes.
    device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    let told = said(device.take_over(&retail("copy", "1"), &game, plain_zip(&BAGS)));
    assert_eq!(told.summary, "Remove bags first: it has files in the same place.");
}

#[test]
fn a_move_that_fails_half_way_is_taken_back() {
    let device = device("half-way");
    let game = device.warcraft();
    device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    let addons = game.path.join(ADDONS);
    let (before, kept) = (all_of(&game.path), installed(&device.dirs).unwrap());
    // While it is being unpacked, something comes to stand where the last file goes: the
    // old ones are out and others are in by the time that is found.
    let last = addons.join("Bags/z/last.lua");
    let newer = plain_zip(&[("Bags/Bags.toc", "2"), ("Bags/bags.lua", "2"), ("Bags/z/last.lua", "2")]);
    let mut turn = 0;
    let done = install(&Site(newer.clone()), &device.dirs, &retail("bags", "2"), &game, None, &mut |_, _| {
        turn += 1;
        if turn == 3 {
            write(last.clone(), "from elsewhere");
        }
        true
    });
    assert_eq!(said(done).summary, "Something else changed the game's folder meanwhile, so nothing was done.");
    std::fs::remove_dir_all(addons.join("Bags/z")).unwrap();
    assert_eq!(all_of(&game.path), before);
    assert_eq!(installed(&device.dirs).unwrap(), kept);
    // Stopped by the person, at any moment before the moves.
    for stop in 0..4 {
        let mut turn = 0;
        let done = install(&Site(newer.clone()), &device.dirs, &retail("bags", "2"), &game, None, &mut |_, _| {
            turn += 1;
            turn <= stop
        });
        assert!(matches!(done, Err(Error::Cancelled)), "{stop}: {done:?}");
        assert_eq!(all_of(&game.path), before);
    }
}

#[test]
fn a_change_the_power_cut_off_is_taken_back_by_the_next_one() {
    let device = device("power");
    let game = device.warcraft();
    device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    let before = all_of(&game.path);
    let root = std::fs::canonicalize(&game.path).unwrap();
    let (staging, new) = (format!("{STAGING}cut"), format!("{ADDONS}/New/New.toc"));
    let toc = format!("{ADDONS}/Bags/Bags.toc");
    let doing = Doing {
        game: root.clone(),
        staging: staging.clone(),
        moves: vec![
            (toc.clone(), format!("{staging}/old/{toc}")),
            (format!("{staging}/new/{new}"), new.clone()),
            (format!("{staging}/new/{toc}"), toc.clone()),
        ],
        folders: vec![format!("{ADDONS}/New")],
        new: vec![],
    };
    // Two of its three moves were made, and then nothing more.
    write(root.join(&staging).join("new").join(&toc), "never arrived");
    write(root.join(&new), "new");
    std::fs::create_dir_all(root.join(&staging).join("old").join(ADDONS).join("Bags")).unwrap();
    std::fs::rename(root.join(&toc), root.join(&staging).join("old").join(&toc)).unwrap();
    let mut kept = Kept::open(&device.dirs).unwrap();
    kept.doing.push(doing);
    // And another of a disk that is not here: it waits.
    let away = Doing { game: device.root.join("away"), staging, ..Doing::default() };
    kept.doing.push(away.clone());
    kept.save(&device.dirs).unwrap();

    kept.mend(&device.dirs).unwrap();
    assert_eq!(all_of(&game.path), before);
    assert_eq!(Kept::open(&device.dirs).unwrap(), kept);
    assert_eq!((kept.doing, kept.spent), (vec![away], vec![]));
}

#[test]
fn a_list_that_cannot_be_read_stops_everything_and_is_not_written_over() {
    let device = device("damaged");
    let game = device.warcraft();
    let done = device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    let file = Kept::file(&device.dirs);
    std::fs::write(&file, "{\"installed\":[").unwrap();
    assert!(installed(&device.dirs).is_err() && remove(&device.dirs, &done).is_err());
    let told = said(device.put(&retail("bags", "2"), &game, plain_zip(&BAGS)));
    assert!(told.summary.contains("can't be read"), "{told:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"installed\":[");
}

#[cfg(unix)]
#[test]
fn links_in_the_games_folder_are_never_followed() {
    use std::os::unix::fs::symlink;
    let device = device("links");
    let game = device.warcraft();
    let elsewhere = device.root.join("elsewhere");
    write(elsewhere.join("Bags/bags.lua"), "print(1)");
    std::fs::create_dir_all(game.path.join("_retail_/Interface")).unwrap();
    symlink(&elsewhere, game.path.join(ADDONS)).unwrap();
    for result in [
        device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)),
        device.take_over(&retail("bags", "1"), &game, plain_zip(&BAGS)),
    ] {
        assert!(said(result).summary.starts_with("A folder of the game leads somewhere else"));
    }
    std::fs::remove_file(game.path.join(ADDONS)).unwrap();
    // An add-on's folder that is a link, as those who write add-ons have theirs.
    std::fs::create_dir_all(game.path.join(ADDONS)).unwrap();
    symlink(elsewhere.join("Bags"), game.path.join(ADDONS).join("Bags")).unwrap();
    assert!(device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).is_err());
    assert!(device.take_over(&retail("bags", "1"), &game, plain_zip(&BAGS)).is_err());
    std::fs::remove_file(game.path.join(ADDONS).join("Bags")).unwrap();

    // One that came to be a link after it was put there: what it leads to stays, though
    // it is the same to the letter.
    let done = device.put(&retail("bags", "1"), &game, plain_zip(&BAGS)).unwrap();
    std::fs::remove_dir_all(game.path.join(ADDONS).join("Bags")).unwrap();
    symlink(elsewhere.join("Bags"), game.path.join(ADDONS).join("Bags")).unwrap();
    remove(&device.dirs, &done).unwrap();
    assert_eq!(names(&elsewhere), ["Bags/bags.lua"]);
    // A record that somebody changed leads nowhere else either.
    let mut kept = Kept::open(&device.dirs).unwrap();
    let mut astray = done.clone();
    astray.files = vec![Put {
        path: "../elsewhere/Bags/bags.lua".into(),
        size: 8,
        sha256: sha256_of(&elsewhere.join("Bags/bags.lua")).unwrap(),
        settings: false,
    }];
    kept.installed.push(astray.clone());
    kept.save(&device.dirs).unwrap();
    remove(&device.dirs, &astray).unwrap();
    assert_eq!(names(&elsewhere), ["Bags/bags.lua"]);
}

#[test]
fn a_download_that_is_not_what_was_offered_is_not_opened() {
    let device = device("download");
    let game = device.warcraft();
    let (zip, before) = (plain_zip(&BAGS), all_of(&game.path));
    let right = zip.len() as u64;
    for size in [right - 1, right + 1] {
        let wrong = Package { size: Some(size), ..retail("bags", "1") };
        assert!(device.put(&wrong, &game, zip.clone()).is_err(), "{size} of {right}");
    }
    let wrong = Package { sha256: Some("0".repeat(64)), ..retail("bags", "1") };
    assert!(matches!(device.put(&wrong, &game, zip.clone()), Err(Error::DigestMismatch { .. })));
    for url in ["http://files.example/one.zip", "file:///etc/passwd", "HTTPS.example"] {
        let wrong = Package { url: url.into(), ..retail("bags", "1") };
        assert!(said(device.put(&wrong, &game, zip.clone())).summary.contains("no secure address"), "{url}");
    }
    assert!(device.put(&retail("bags", "1"), &game, b"<html>Not found</html>".to_vec()).is_err());
    // For another game, or for a version of this one that is not here.
    let elsewhere = package("a/Mod", "1", Place::BepInEx(1));
    assert_eq!(said(device.put(&elsewhere, &game, zip.clone())).summary, "This add-on is for another game.");
    let classic = package("bags", "1", Place::Warcraft(vec![Warcraft::Classic]));
    assert!(said(device.put(&classic, &game, zip.clone())).summary.contains("isn't on this device"));
    assert_eq!(all_of(&game.path), before);
    let good = Package { size: Some(right), sha256: Some(sum(&zip).to_uppercase()), ..retail("bags", "1") };
    device.put(&good, &game, zip).unwrap();
}

fn sum(bytes: &[u8]) -> String {
    use sha2::Digest;
    crumpet_fetch::http::hex(&sha2::Sha256::digest(bytes))
}

/// As the pack for Valheim is laid out (5.4.2202, looked into on 2026-12-29).
const PACK: [(&str, &str); 11] = [
    ("BepInExPack_V/BepInEx/config/BepInEx.cfg", "the pack's settings"),
    ("BepInExPack_V/BepInEx/core/BepInEx.dll", "MZ core"),
    ("BepInExPack_V/BepInEx/plugins/Shows.dll", "MZ shows"),
    ("BepInExPack_V/changelog.txt", "x"),
    ("BepInExPack_V/doorstop_config.ini", "[General]"),
    ("BepInExPack_V/doorstop_libs/libdoorstop_x64.so", "ELF"),
    ("BepInExPack_V/start_game_bepinex.sh", "#!/bin/sh"),
    ("BepInExPack_V/winhttp.dll", "MZ loader"),
    ("README.md", "x"),
    ("icon.png", "x"),
    ("manifest.json", "{}"),
];

#[test]
fn the_loader_goes_into_the_games_folder_and_plug_ins_into_the_loaders() {
    let device = device("bepinex");
    let game = device.unity();
    assert_eq!((game.name.as_str(), game.build), ("Vikings", Build::Proton));
    let before = all_of(&game.path);
    assert!(!loader_is_here(&game));
    let pack = package("v/maker/BepInExPack_V", "5.4", Place::BepInExItself(892970));
    let loader = device.put(&pack, &game, plain_zip(&PACK)).unwrap();
    assert!(loader_is_here(&game));
    let theirs = ["vikings.exe", "vikings_Data/level0"];
    let mut there = vec![
        "BepInEx/config/BepInEx.cfg",
        "BepInEx/core/BepInEx.dll",
        "BepInEx/plugins/Shows.dll",
        "doorstop_config.ini",
        "doorstop_libs/libdoorstop_x64.so",
        "start_game_bepinex.sh",
    ];
    there.extend(theirs);
    there.push("winhttp.dll");
    assert_eq!(names(&game.path), there);
    let option = "WINEDLLOVERRIDES=\"winhttp=n,b\" %command%";
    assert_eq!(loader.needs_launch_option.as_deref(), Some(option));

    // The game has written its own settings since.
    write(game.path.join("BepInEx/config/BepInEx.cfg"), "mine");
    write(game.path.join("BepInEx/config/theirs.cfg"), "mine too");
    let files = [
        ("manifest.json", "{}"),
        ("Mod.dll", "MZ"),
        ("assets/bundle", "x"),
        ("Hook.mm.dll", "MZ"),
        ("BepInEx/Plugins/sub/More.dll", "MZ"),
        ("patchers/Patch.dll", "MZ"),
        ("core/Lib.dll", "MZ"),
        ("config/BepInEx.cfg", "the mod's"),
        ("config/theirs.cfg", "the mod's"),
        ("config/mod.cfg", "the mod's"),
    ];
    let plug_in = package("v/maker/Mod", "1", Place::BepInEx(892970));
    let done = device.put(&plug_in, &game, plain_zip(&files)).unwrap();
    assert_eq!(done.needs_launch_option.as_deref(), Some(option));
    let mut put: Vec<&str> = done.files.iter().map(|put| put.path.as_str()).collect();
    put.sort();
    let wanted = [
        "BepInEx/config/mod.cfg",
        "BepInEx/core/maker-Mod/Lib.dll",
        "BepInEx/monomod/maker-Mod/Hook.mm.dll",
        "BepInEx/patchers/maker-Mod/Patch.dll",
        "BepInEx/plugins/maker-Mod/Mod.dll",
        "BepInEx/plugins/maker-Mod/bundle",
        "BepInEx/plugins/maker-Mod/manifest.json",
        "BepInEx/plugins/maker-Mod/sub/More.dll",
    ];
    assert_eq!(put, wanted);
    let read = |name: &str| std::fs::read_to_string(game.path.join(name)).unwrap();
    assert_eq!(
        (read("BepInEx/config/BepInEx.cfg"), read("BepInEx/config/theirs.cfg")),
        ("mine".into(), "mine too".into())
    );

    // A newer loader goes in around what the plug-in has in the loader's own folder.
    let newer = Package { version: "5.5".into(), ..pack.clone() };
    let loader = device.put(&newer, &game, plain_zip(&PACK)).unwrap();
    assert!(read("BepInEx/core/maker-Mod/Lib.dll") == "MZ" && loader.replaced.is_none());

    // The plug-in's settings are changed by the game, and outlive an update and a removal.
    write(game.path.join("BepInEx/config/mod.cfg"), "changed");
    let newer = Package { version: "2".into(), ..plug_in };
    let done = device.put(&newer, &game, plain_zip(&[("Mod.dll", "MZ 2"), ("config/mod.cfg", "new")])).unwrap();
    assert_eq!(
        (read("BepInEx/config/mod.cfg"), read("BepInEx/plugins/maker-Mod/Mod.dll")),
        ("changed".into(), "MZ 2".into())
    );
    assert!(!game.path.join("BepInEx/patchers").exists());
    let root = std::fs::canonicalize(&game.path).unwrap();
    let removed = remove(&device.dirs, &done).unwrap();
    assert_eq!(removed.left, [root.join("BepInEx/config/mod.cfg")]);
    remove(&device.dirs, &loader).unwrap();
    let left = ["BepInEx/config/BepInEx.cfg", "BepInEx/config/mod.cfg", "BepInEx/config/theirs.cfg"];
    assert_eq!(names(&game.path), [&left[..], &theirs[..]].concat());
    std::fs::remove_dir_all(game.path.join("BepInEx")).unwrap();
    assert_eq!(all_of(&game.path), before);
}

#[test]
fn a_loader_of_the_persons_own_is_left_and_counts_as_there() {
    let device = device("own-loader");
    let game = device.unity();
    let pack = package("v/maker/BepInExPack_V", "5.4", Place::BepInExItself(892970));
    let plug_in = Package {
        needs: vec![(pack.id.clone(), "5.4".into()), (AppId::new(SourceKind::Own, "v/maker/Lib"), "2.0".into())],
        ..package("v/maker/Mod", "1", Place::BepInEx(892970))
    };
    assert_eq!(missing(&device.dirs, &plug_in, &game).unwrap(), plug_in.needs);
    write(game.path.join("winhttp.dll"), "theirs");
    write(game.path.join("BepInEx/core/BepInEx.dll"), "theirs");
    write(game.path.join("BepInEx/plugins/Other.dll"), "theirs");
    assert_eq!(missing(&device.dirs, &plug_in, &game).unwrap(), plug_in.needs[1..]);
    assert!(matches!(said(device.put(&pack, &game, plain_zip(&PACK))).action, Action::TakeOver(_)));
    let done = device.take_over(&pack, &game, plain_zip(&PACK)).unwrap();
    assert_eq!(names(&done.replaced.unwrap()), ["BepInEx/core/BepInEx.dll", "winhttp.dll"]);
    assert!(game.path.join("BepInEx/plugins/Other.dll").is_file(), "other plug-ins are not the loader's");
    // An older one than is needed is missing; a newer one is not.
    let lib = |version: &str| package("v/maker/Lib", version, Place::BepInEx(892970));
    for (version, there) in [("1.9", false), ("2.0.1", true)] {
        device.put(&lib(version), &game, plain_zip(&[("Lib.dll", version)])).unwrap();
        assert_eq!(missing(&device.dirs, &plug_in, &game).unwrap().is_empty(), there, "{version}");
    }
}

#[test]
fn a_game_built_for_linux_needs_a_pack_with_a_start_script() {
    let device = device("native");
    let mut game = device.unity();
    std::fs::rename(game.path.join("vikings.exe"), game.path.join("vikings.x86_64")).unwrap();
    game.build = Build::Linux;
    let pack = package("v/maker/BepInExPack_V", "5.4", Place::BepInExItself(892970));
    let only_windows: Vec<_> = PACK.into_iter().filter(|(name, _)| !name.ends_with(".sh")).collect();
    let told = said(device.put(&pack, &game, plain_zip(&only_windows)));
    assert!(told.summary.contains("isn't made for the version of the game"), "{told:?}");
    let done = device.put(&pack, &game, plain_zip(&PACK)).unwrap();
    assert_eq!(done.needs_launch_option.as_deref(), Some("./start_game_bepinex.sh %command%"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |name: &str| std::fs::metadata(game.path.join(name)).unwrap().permissions().mode() & 0o111;
        assert!(mode("start_game_bepinex.sh") != 0 && mode("BepInEx/core/BepInEx.dll") == 0);
    }
}

#[test]
fn two_files_of_a_plug_in_do_not_take_each_others_place() {
    let device = device("flat");
    let game = device.unity();
    let plug_in = package("maker/Mod", "1", Place::BepInEx(892970));
    let told = said(device.put(&plug_in, &game, plain_zip(&[("en/words.json", "a"), ("fr/words.json", "b")])));
    assert!(told.detail.contains("same place"), "{told:?}");
    for name in ["..", "maker/..", "a b/c", ".git/x", "maker/CON:"] {
        let id = AppId::new(SourceKind::Own, name);
        assert!(full_name(&id).is_err() || !full_name(&id).unwrap().starts_with('.'), "{name}");
    }
    assert_eq!(full_name(&AppId::new(SourceKind::Own, "game/maker-Mod_1")).unwrap(), "maker-Mod_1");
}

#[test]
fn games_are_found_where_launchers_put_them_and_only_with_their_program() {
    let device = device("found");
    let game = "drive_c/Program Files (x86)/World of Warcraft/_retail_/Wow.exe";
    let home = device.root.join("home");
    let own = crate::winrun::root(&device.dirs);
    let steam = home.join("steamapps");
    let at = [
        own.join("battle.net/prefix"),
        home.join("Games/battlenet"),
        home.join("Games/Heroic/Prefixes/default/wow/pfx"),
        home.join(".var/app/com.usebottles.bottles/data/bottles/bottles/wow"),
        steam.join("compatdata/123/pfx"),
        home.join(".wine"),
    ];
    at.iter().for_each(|prefix| write(prefix.join(game), "MZ"));
    write(home.join("Games/other/drive_c/Program Files/World of Warcraft/_retail_/WTF/x"), "no game");
    let warcraft = in_prefixes(&prefixes(&own, &home, std::slice::from_ref(&steam)));
    let places = Places { os: Os::Linux, warcraft, steam: vec![steam], roaming: None, luanti: vec![] };
    let mut found: Vec<PathBuf> = all_in(&places, &[]).into_iter().map(|game| game.path).collect();
    let mut wanted: Vec<PathBuf> =
        at.iter().map(|prefix| prefix.join("drive_c/Program Files (x86)/World of Warcraft")).collect();
    found.sort();
    wanted.sort();
    assert_eq!(found, wanted);

    // By hand: the folder itself, one in it, or the one it is in; never one without the game.
    let platform = Platform::preset("windows-x64").unwrap();
    let mine = device.warcraft();
    for choice in [mine.path.clone(), mine.path.join("_retail_"), device.root.clone()] {
        let folder = remember_folder(&device.dirs, &platform, &choice).unwrap();
        assert!(folder.chosen && folder.path == mine.path, "{choice:?}");
    }
    assert_eq!(Kept::open(&device.dirs).unwrap().folders, [mine.path]);
    let here = |id: &str| is_here(&device.dirs, &platform, &AppId::parse(id).unwrap());
    assert!(here("launcher:battle-net/world-of-warcraft"), "in the folder that was chosen");
    assert!(!here("steam:2379780") && !here("steam:1"));
    assert!(remember_folder(&device.dirs, &platform, &home).is_err());
}

#[test]
fn a_manifest_that_leads_out_of_steams_folder_is_not_followed() {
    let device = device("manifest");
    let game = device.unity();
    let steam = device.root.join("steamapps");
    let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![steam.clone()], roaming: None, luanti: vec![] };
    let is_this = |folder: &GameFolder, id: &str| {
        is_of(folder, crumpet_fetch::addons::games::game(&AppId::parse(id).unwrap()).unwrap())
    };
    assert!(is_this(&game, "steam:892970") && !is_this(&game, "steam:2379780"));
    assert_eq!(all_in(&places, &[]), [game]);
    write(device.root.join("steamapps/other/x.exe"), "MZ");
    write(device.root.join("steamapps/other/x_Data/a"), "x");
    for (flags, folder, found) in [(4, "Vikings Game", 1), (1026, "Vikings Game", 0), (4, "../other", 0), (4, "..", 0)]
    {
        let text = format!("\"name\" \"V\"\n\"StateFlags\" \"{flags}\"\n\"installdir\" \"{folder}\"\n");
        write(steam.join("appmanifest_892970.acf"), &text);
        assert_eq!(find_in(&places, &[], &Place::BepInExItself(892970)).len(), found, "{flags} {folder}");
    }
}

#[test]
fn what_is_needed_is_installed_first_and_a_circle_ends() {
    let with = |id: &str, version: &str, needs: &[&str]| Package {
        needs: needs.iter().map(|need| (AppId::new(SourceKind::Own, *need), "1".to_string())).collect(),
        ..retail(id, version)
    };
    let all = [
        with("mod", "1", &["lib", "loader", "elsewhere"]),
        with("lib", "1", &["loader"]),
        with("loader", "1", &[]),
        with("lib", "2", &["loader"]),
        with("round", "1", &["about"]),
        with("about", "1", &["round"]),
    ];
    let order: Vec<(&str, &str)> = plan(&all).iter().map(|one| (one.name.as_str(), one.version.as_str())).collect();
    assert_eq!(order, [("loader", "1"), ("lib", "2"), ("mod", "1"), ("about", "1"), ("round", "1")]);
}

/// Windows says no to whoever would write to a program that is open; a stand-in for that
/// is a file somebody else has for themselves.
#[cfg(windows)]
#[test]
fn a_game_that_is_open_is_not_changed() {
    use std::os::windows::fs::OpenOptionsExt;
    let device = device("open");
    let game = device.unity();
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(game.path.join("vikings.exe")).unwrap();
    let plug_in = package("maker/Mod", "1", Place::BepInEx(892970));
    let zip = plain_zip(&[("Mod.dll", "MZ")]);
    assert_eq!(said(device.put(&plug_in, &game, zip.clone())).summary, "Close the game first.");
    drop(held);
    device.put(&plug_in, &game, zip).unwrap();
}

/// Balatro on Linux, its loader and a mod, each as its maker's file has it.
#[test]
fn a_mod_for_balatro_goes_where_the_game_saves_and_its_loader_beside_the_game() {
    let device = device("balatro");
    let steam = device.root.join("steamapps");
    write(
        steam.join("appmanifest_2379780.acf"),
        "\"AppState\"\n{\n\"name\" \"Balatro\"\n\"StateFlags\" \"4\"\n\"installdir\" \"Balatro\"\n}",
    );
    write(steam.join("common/Balatro/Balatro.exe"), "MZ");
    let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![steam.clone()], roaming: None, luanti: vec![] };
    let place = |folder: &str| Place::Balatro { folder: folder.to_string() };
    let game = find_in(&places, &[], &place("Fox")).pop().unwrap();
    assert_eq!(find_in(&places, &[], &Place::Lovely), std::slice::from_ref(&game));
    assert!(all_in(&places, &[]).contains(&game));
    let fox = Package {
        needs: vec![(AppId::new(SourceKind::Own, "ann/smods"), String::new())],
        ..package("ann/fox", "2", place("Fox"))
    };
    let packed = [
        ("Fox-main/fox.lua", "print(1)"),
        ("Fox-main/lovely/a.toml", "[manifest]"),
        ("Fox-main/assets/1x/fox.png", "picture"),
        ("Fox-main/LICENSE", "free"),
        ("Fox-main/.github/a.json", "{}"),
        ("Fox-main/tools/pack.py", "import os"),
    ];
    // Never started: there is no folder for mods yet, and none is made up.
    assert_eq!(said(device.put(&fox, &game, plain_zip(&packed))).summary, "Start Balatro once first.");
    let saves = steam.join("compatdata/2379780/pfx/drive_c/users/steamuser/AppData/Roaming/Balatro");
    write(saves.join("1/profile.jkr"), "mine");
    let before = all_of(&device.root.join("steamapps"));

    let done = device.put(&fox, &game, plain_zip(&packed)).unwrap();
    assert_eq!(
        names(&saves),
        [
            "1/profile.jkr",
            "Mods/Fox/LICENSE",
            "Mods/Fox/assets/1x/fox.png",
            "Mods/Fox/fox.lua",
            "Mods/Fox/lovely/a.toml"
        ]
    );
    assert_eq!(done.needs_launch_option.as_deref(), Some("WINEDLLOVERRIDES=\"winmm=n,b\" %command%"));
    assert_eq!((done.game.as_path(), done.outside.as_deref()), (game.path.as_path(), Some(saves.as_path())));
    let loader = package("a/lovely-injector", "0.9", Place::Lovely);
    assert!(!loader_is_here(&game));
    let told = said(device.put(&loader, &game, plain_zip(&[("winmm.dll", "MZ"), ("other.dll", "MZ")])));
    assert!(told.detail.contains("other.dll"), "{told:?}");
    let lovely = device.put(&loader, &game, plain_zip(&[("winmm.dll", "MZ")])).unwrap();
    assert_eq!(names(&game.path), ["Balatro.exe", "winmm.dll"]);
    assert!(loader_is_here(&game));

    // What the person unpacked there counts as there; a name that only begins alike does not.
    assert_eq!(missing(&device.dirs, &fox, &game).unwrap().len(), 1);
    write(saves.join("Mods/smodsextra/main.lua"), "x");
    assert_eq!(missing(&device.dirs, &fox, &game).unwrap().len(), 1);
    write(saves.join("Mods/smods-main/config.toml"), "left behind");
    assert_eq!(missing(&device.dirs, &fox, &game).unwrap().len(), 1);
    write(saves.join("Mods/smods-main/lovely/core.toml"), "x");
    assert_eq!(missing(&device.dirs, &fox, &game).unwrap(), []);
    for name in ["smodsextra", "smods-main"] {
        std::fs::remove_dir_all(saves.join("Mods").join(name)).unwrap();
    }

    // Two mods in one file, a mod without a folder around it, and one with a library in it.
    let two = plain_zip(&[("One/a.lua", "1"), ("Two/lovely/a.toml", "2"), ("README.md", "x")]);
    let both = device.put(&package("ann/two", "1", place("Pair")), &game, two).unwrap();
    assert_eq!(
        both.files.iter().map(|put| put.path.as_str()).collect::<Vec<_>>(),
        ["Mods/One/a.lua", "Mods/Two/lovely/a.toml"]
    );
    let bare = plain_zip(&[("README.md", "x"), ("lovely/a.toml", "1"), ("src/a.lua", "2")]);
    let bare = device.put(&package("ann/bare", "1", place("Bare")), &game, bare).unwrap();
    assert_eq!(
        bare.files.iter().map(|put| put.path.as_str()).collect::<Vec<_>>(),
        ["Mods/Bare/README.md", "Mods/Bare/lovely/a.toml", "Mods/Bare/src/a.lua"]
    );
    let library = plain_zip(&[("Bad/a.lua", "1"), ("Bad/a.dll", "MZ")]);
    assert!(said(device.put(&package("ann/bad", "1", place("Bad")), &game, library)).detail.contains("Bad/a.dll"));

    // Another mod may not have the same folder, and all of it goes without a trace.
    let told = said(device.put(&package("bob/fox", "1", place("Fox")), &game, plain_zip(&packed)));
    assert_eq!(told.summary, "Remove fox first: it has files in the same place.");
    // (The first made the folder that they are all in, so it goes last.)
    for one in [&lovely, &both, &bare, &done] {
        remove(&device.dirs, one).unwrap();
    }
    assert_eq!(all_of(&device.root.join("steamapps")), before);
}

const API_FOR: &str = "1.5.78.11833";
const MANAGED: &str = "hollow_knight_Data/Managed";

/// The game's own code, as far as it is looked at: its version, two bytes to a letter.
fn code(version: &str, more: &str) -> String {
    version.chars().flat_map(|c| [c, '\0']).collect::<String>() + more
}

fn api(version: &str) -> Package {
    package("list/hk-modding/api", version, Place::HollowKnightApi { made_for: API_FOR.into() })
}

fn api_files(version: &str) -> Vec<u8> {
    let code = code(API_FOR, &format!("ModHooks {version}"));
    plain_zip(&[("Assembly-CSharp.dll", &code), ("MMHOOK.dll", "MZ"), ("mscorlib.dll", "MZ api's"), ("README.md", "x")])
}

impl Device {
    /// Hollow Knight as Steam has it for Linux.
    fn hollow_knight(&self) -> GameFolder {
        let steam = self.root.join("steamapps");
        write(
            steam.join("appmanifest_367520.acf"),
            "\"AppState\"\n{\n\"name\" \"Hollow Knight\"\n\"StateFlags\" \"4\"\n\"installdir\" \"Hollow Knight\"\n}",
        );
        let game = steam.join("common/Hollow Knight");
        write(game.join("hollow_knight.x86_64"), "ELF");
        write(game.join(MANAGED).join("Assembly-CSharp.dll"), &code(API_FOR, "Team's"));
        write(game.join(MANAGED).join("mscorlib.dll"), "MZ game's");
        let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![steam], roaming: None, luanti: vec![] };
        find_in(&places, &[], &api("1").place).pop().unwrap()
    }
}

#[test]
fn the_modding_api_gives_the_games_own_files_back_exactly() {
    let device = device("hollow");
    let game = device.hollow_knight();
    let before = all_of(&game.path);
    let ours = |name: &str| game.path.join(MANAGED).join(name);
    let read = |name: &str| std::fs::read_to_string(ours(name)).unwrap();

    let first = device.put(&api("77"), &game, api_files("77")).unwrap();
    assert!(read("Assembly-CSharp.dll").contains("ModHooks 77") && loader_is_here(&game));
    assert_eq!((first.needs_launch_option.as_ref(), first.replaced.as_ref()), (None, None));
    assert!(!ours("README.md").exists());
    remove(&device.dirs, &first).unwrap();
    assert_eq!(all_of(&game.path), before);

    // A newer one after it: what is kept is still the game's own, not the older API's.
    device.put(&api("77"), &game, api_files("77")).unwrap();
    let second = device.put(&api("78"), &game, api_files("78")).unwrap();
    assert!(read("Assembly-CSharp.dll").contains("ModHooks 78"));
    remove(&device.dirs, &second).unwrap();
    assert_eq!(all_of(&game.path), before);

    // One that has a file less puts that one back, and keeps the others.
    device.put(&api("77"), &game, api_files("77")).unwrap();
    let fewer = plain_zip(&[("Assembly-CSharp.dll", &code(API_FOR, "ModHooks 79"))]);
    let fewer = device.put(&api("79"), &game, fewer).unwrap();
    assert_eq!(read("mscorlib.dll"), "MZ game's");
    remove(&device.dirs, &fewer).unwrap();
    assert_eq!(all_of(&game.path), before);
}

#[test]
fn a_game_that_steam_changed_since_keeps_what_steam_put_there() {
    let device = device("hollow-updated");
    let game = device.hollow_knight();
    let ours = |name: &str| game.path.join(MANAGED).join(name);
    let done = device.put(&api("77"), &game, api_files("77")).unwrap();
    let need = Package {
        needs: vec![(api("77").id, "77".into())],
        ..package("m/Mod", "1", Place::HollowKnight { folder: "Mod".into() })
    };
    assert_eq!(missing(&device.dirs, &need, &game).unwrap(), []);

    // Steam brings a new version of the game: the API is gone from it, and said to be.
    let newer = code("1.6.0.1", "Team's newer");
    std::fs::write(ours("Assembly-CSharp.dll"), &newer).unwrap();
    assert!(!loader_is_here(&game));
    assert_eq!(missing(&device.dirs, &need, &game).unwrap().len(), 1);
    // This API is not for it, and nothing is changed.
    let now = all_of(&game.path);
    let told = said(device.put(&api("77"), &game, api_files("77")));
    assert!(told.summary.contains("isn't made for the version") && told.detail.contains(API_FOR), "{told:?}");
    assert_eq!(all_of(&game.path), now);
    // Taken out, it leaves the new code, and not the old one that was kept.
    remove(&device.dirs, &done).unwrap();
    assert_eq!(std::fs::read_to_string(ours("Assembly-CSharp.dll")).unwrap(), newer);
    assert_eq!(std::fs::read_to_string(ours("mscorlib.dll")).unwrap(), "MZ game's");
    assert_eq!(names(&game.path).len(), 3, "{:?}", names(&game.path));

    // An update of the same version (Steam checked the files): the API goes in again, and
    // what is kept is what Steam put there.
    let again = code(API_FOR, "Team's again");
    std::fs::write(ours("Assembly-CSharp.dll"), code(API_FOR, "Team's")).unwrap();
    device.put(&api("77"), &game, api_files("77")).unwrap();
    std::fs::write(ours("Assembly-CSharp.dll"), &again).unwrap();
    let done = device.put(&api("77"), &game, api_files("77")).unwrap();
    // What is kept gone, nothing is taken out: the game would be without its code.
    let kept = game.path.join(".crumpet-originals");
    std::fs::rename(&kept, device.root.join("away")).unwrap();
    assert!(remove(&device.dirs, &done).unwrap_err().told("").detail.contains("Steam"));
    assert!(loader_is_here(&game));
    std::fs::rename(device.root.join("away"), &kept).unwrap();
    remove(&device.dirs, &done).unwrap();
    assert_eq!(std::fs::read_to_string(ours("Assembly-CSharp.dll")).unwrap(), again);

    // Somebody else's API is only replaced with a yes, and then put back like the game's own.
    let theirs = code(API_FOR, "ModHooks theirs");
    std::fs::write(ours("Assembly-CSharp.dll"), &theirs).unwrap();
    assert_eq!(missing(&device.dirs, &need, &game).unwrap(), []);
    assert!(matches!(said(device.put(&api("77"), &game, api_files("77"))).action, Action::TakeOver(_)));
    let done = device.take_over(&api("77"), &game, api_files("77")).unwrap();
    remove(&device.dirs, &done).unwrap();
    assert_eq!(std::fs::read_to_string(ours("Assembly-CSharp.dll")).unwrap(), theirs);
}

#[test]
fn a_mod_for_hollow_knight_has_its_library_straight_in_its_own_folder() {
    let device = device("hollow-mods");
    let game = device.hollow_knight();
    let before = all_of(&game.path);
    let put = |id: &str, folder: &str, zip: Vec<u8>| {
        device.put(&package(id, "1", Place::HollowKnight { folder: folder.into() }), &game, zip)
    };
    let paths = |done: &Installed| done.files.iter().map(|put| put.path.replace(MANAGED, "")).collect::<Vec<_>>();
    let court = put("l/mods/Pale-Court", "Pale Court", plain_zip(&[("a.dll", "MZ"), ("art/a.png", "x")])).unwrap();
    assert_eq!(paths(&court), ["/Mods/Pale Court/a.dll", "/Mods/Pale Court/art/a.png"]);
    let wrapped = put("l/mods/W", "W", plain_zip(&[("W-1/w.dll", "MZ"), ("W-1/lib/x.txt", "x")])).unwrap();
    assert_eq!(paths(&wrapped), ["/Mods/W/lib/x.txt", "/Mods/W/w.dll"].iter().rev().copied().collect::<Vec<_>>());
    for (what, zip) in [
        ("no library", plain_zip(&[("a.png", "x")])),
        ("two folders side by side", plain_zip(&[("a/a.dll", "MZ"), ("b/b.dll", "MZ")])),
        ("a program", plain_zip(&[("a.dll", "MZ"), ("setup.exe", "MZ")])),
    ] {
        assert!(said(put("l/mods/N", "N", zip)).summary.contains("nothing was installed"), "{what}");
    }
    // Its folder has the name on the list, and its key can't: it is still known to be there.
    let need = |id: &str| Package {
        needs: vec![(AppId::new(SourceKind::Own, id), String::new())],
        ..package("m/M", "1", Place::HollowKnight { folder: "M".into() })
    };
    write(game.path.join(MANAGED).join("Mods/Isma's Embrace/settings.json"), "left behind");
    assert_eq!(missing(&device.dirs, &need("l/mods/Isma-s-Embrace"), &game).unwrap().len(), 1);
    write(game.path.join(MANAGED).join("Mods/Isma's Embrace/a.dll"), "MZ");
    assert_eq!(missing(&device.dirs, &need("l/mods/Isma-s-Embrace"), &game).unwrap(), []);
    std::fs::remove_dir_all(game.path.join(MANAGED).join("Mods/Isma's Embrace")).unwrap();
    assert_eq!(missing(&device.dirs, &need("l/mods/Isma-s-Embrace"), &game).unwrap().len(), 1);

    // A mod that is one library and no zip, and its file for the system the game is built for.
    let bare = Package {
        file_name: "One Mod.dll".into(),
        others: vec![crumpet_fetch::addons::ForSystem {
            os: Os::Linux,
            url: "https://files.example/linux.dll".into(),
            file_name: "For Linux.dll".into(),
            sha256: Some(sum(b"MZ library")),
        }],
        sha256: Some(sum(b"something else")),
        ..package("l/mods/One", "1", Place::HollowKnight { folder: "One".into() })
    };
    let one = device.put(&bare, &game, b"MZ library".to_vec()).unwrap();
    assert_eq!(paths(&one), ["/Mods/One/For Linux.dll"]);
    assert_eq!(std::fs::read(game.path.join(&one.files[0].path)).unwrap(), b"MZ library");
    assert!(names(&device.dirs.cache).is_empty());
    for one in [&one, &wrapped, &court] {
        remove(&device.dirs, one).unwrap();
    }
    assert_eq!(all_of(&game.path), before);
}

fn kerbal(id: &str, rules: &str, conflicts: &[&str]) -> Package {
    let ids = conflicts.iter().map(|id| AppId::new(SourceKind::Own, *id)).collect();
    let made_for = crumpet_fetch::addons::kerbal::MadeFor { from: Some("1.12.3".into()), ..Default::default() };
    let rules = serde_json::from_str(rules).unwrap();
    package(
        id,
        "1",
        Place::Kerbal(crumpet_fetch::addons::kerbal::Install { rules, made_for, conflicts: ids, instead: vec![] }),
    )
}

impl Device {
    /// Kerbal Space Program as Steam has it for Linux.
    fn kerbal(&self) -> GameFolder {
        let steam = self.root.join("steamapps");
        write(
            steam.join("appmanifest_220200.acf"),
            "\"AppState\"\n{\n\"name\" \"Kerbal\"\n\"StateFlags\" \"4\"\n\"installdir\" \"Kerbal\"\n}",
        );
        let game = steam.join("common/Kerbal");
        write(game.join("KSP.x86_64"), "ELF");
        // Its launcher is made with Unity too.
        write(game.join("Launcher.exe"), "MZ");
        write(game.join("Launcher_Data/level0"), "a level");
        write(game.join("GameData/Squad/part.cfg"), "the game's");
        write(game.join("readme.txt"), "=====\r\nKERBAL\r\nVersion 1.12.5\r\n");
        let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![steam], roaming: None, luanti: vec![] };
        find_in(&places, &[], &kerbal("x", "[]", &[]).place).pop().unwrap()
    }
}

#[test]
fn a_mod_for_kerbal_goes_where_its_rules_say_and_nowhere_among_the_games_own() {
    let device = device("kerbal");
    let game = device.kerbal();
    assert_eq!(game.build, Build::Linux);
    let before = all_of(&game.path);
    let find = r#"[{"find":"Mod","install_to":"GameData"},{"file":"Ships/VAB","install_to":"Ships"}]"#;
    let files = plain_zip(&[("x/GameData/Mod/a.dll", "MZ"), ("Ships/VAB/a.craft", "ship"), ("tool.exe", "MZ")]);
    let done = device.put(&kerbal("k/c/Mod", find, &[]), &game, files).unwrap();
    let paths: Vec<_> = done.files.iter().map(|put| put.path.as_str()).collect();
    assert_eq!(paths, ["GameData/Mod/a.dll", "Ships/VAB/a.craft"]);
    assert_eq!((done.needs_launch_option.as_ref(), done.steam), (None, 220200));

    let whole = r#"[{"file":"GameData","install_to":"GameData"}]"#;
    let other = |rules: &str, files: &[(&str, &str)]| {
        let now = all_of(&game.path);
        let told = said(device.put(&kerbal("k/c/Other", rules, &[]), &game, plain_zip(files)));
        assert_eq!(all_of(&game.path), now);
        told
    };
    let among = other(whole, &[("GameData/squad/part.cfg", "mine")]);
    assert!(among.detail.contains("game's own files"), "{among:?}");
    assert!(other(whole, &[("GameData/Other/run.exe", "MZ")]).summary.contains("holds a program"));
    let twice = r#"[{"find":"a.cfg","install_to":"GameData"},{"find":"b.cfg","install_to":"GameData","as":"A.cfg"}]"#;
    assert!(other(twice, &[("a.cfg", "1"), ("b.cfg", "2")]).detail.contains("same place"));
    let out = r#"[{"find":"a.cfg","install_to":"GameData","as":".."}]"#;
    assert!(other(out, &[("a.cfg", "1")]).detail.contains("leads out"));
    assert!(other(find, &[("Else/a.cfg", "1")]).summary.contains("no add-on for this game"));
    // Two mods may share a folder, but not a file.
    let shared = other(whole, &[("GameData/Mod/b.cfg", "1"), ("GameData/Mod/a.dll", "MZ 2")]);
    assert!(shared.summary.starts_with("Remove Mod first"), "{shared:?}");

    remove(&device.dirs, &done).unwrap();
    assert_eq!(all_of(&game.path), before);
}

#[test]
fn a_mod_for_kerbal_is_not_put_in_beside_one_it_cannot_be_with_or_in_an_older_game() {
    let device = device("kerbal-with");
    let game = device.kerbal();
    let whole = r#"[{"file":"GameData","install_to":"GameData"}]"#;
    let file = |name: &str| plain_zip(&[(&format!("GameData/{name}/a.cfg"), "1")]);
    let first = device.put(&kerbal("k/c/First", whole, &[]), &game, file("First")).unwrap();
    let second = kerbal("k/c/Second", whole, &["k/c/First"]);
    // (Said before anything is fetched.)
    let told = said(install(&Site(vec![]), &device.dirs, &second, &game, None, &mut |_, _| panic!("fetched")));
    assert_eq!(told.summary, "Remove First first: it doesn't work together with this one.");

    // What it needs is there by another that does as well, in any version; or by hand.
    let id = |id: &str| AppId::new(SourceKind::Own, id);
    let mut needs = kerbal("k/c/Third", whole, &[]);
    needs.needs = vec![(id("k/c/Wanted"), "v1.10".into()), (id("k/c/Module"), "2".into())];
    assert_eq!(missing(&device.dirs, &needs, &game).unwrap().len(), 2);
    let Place::Kerbal(install) = &mut needs.place else { panic!() };
    install.instead = vec![(id("k/c/Wanted"), id("k/c/First"))];
    write(game.path.join("GameData/Module.4.2.dll"), "MZ");
    assert_eq!(missing(&device.dirs, &needs, &game).unwrap(), []);
    // Versions are told apart as CKAN does: an epoch before one comes first.
    needs.needs = vec![(id("k/c/First"), "2:0.1".into())];
    assert_eq!(missing(&device.dirs, &needs, &game).unwrap().len(), 1);
    needs.needs = vec![(id("k/c/First"), "0:1".into())];
    assert_eq!(missing(&device.dirs, &needs, &game).unwrap(), []);

    remove(&device.dirs, &first).unwrap();
    std::fs::write(game.path.join("readme.txt"), "Version 1.11.2\n").unwrap();
    let told = said(device.put(&second, &game, file("Second")));
    assert!(told.summary.contains("isn't made for the version") && told.detail.contains("1.11.2"), "{told:?}");
    std::fs::write(game.path.join("readme.txt"), "?").unwrap();
    assert!(said(device.put(&second, &game, file("Second"))).summary.contains("can't be told"));
}

#[test]
fn what_is_for_luanti_goes_among_its_kind_and_says_what_to_do_next() {
    use crumpet_fetch::addons::Luanti;
    let device = device("luanti");
    let home = device.root.join("home");
    // One from a package and one from Flathub; the older Flatpak was never started.
    write(home.join(".minetest/worlds/mine/world.mt"), "gameid = nodes");
    write(home.join(".var/app/org.luanti.luanti/.minetest/minetest.conf"), "x");
    let luanti = super::games::luanti_folders(Os::Linux, &home, None, None);
    let places = Places { os: Os::Linux, warcraft: vec![], steam: vec![], roaming: None, luanti };
    let of = |kind, name: &str| package(&format!("c/l/ann/{name}"), "31", Place::Luanti { kind, folder: name.into() });
    let found = find_in(&places, &[], &of(Luanti::Mod, "x").place);
    assert_eq!((found.len(), all_in(&places, &[]).len()), (2, 2));
    let is_this = |id: &str| is_of(&found[0], crumpet_fetch::addons::games::game(&AppId::parse(id).unwrap()).unwrap());
    assert!(is_this("flathub:org.luanti.luanti") && !is_this("launcher:battle-net/world-of-warcraft"));
    let before = all_of(&home);
    let game = &found[1];

    let files = [("nodes-1/game.conf", "title = Nodes"), ("nodes-1/mods/a/init.lua", "--")];
    let nodes = device.put(&of(Luanti::Game, "nodes"), game, plain_zip(&files)).unwrap();
    let paths = |done: &Installed| done.files.iter().map(|put| put.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&nodes), ["games/nodes/game.conf", "games/nodes/mods/a/init.lua"]);
    assert!(nodes.game.ends_with("org.luanti.luanti/.minetest") && nodes.steam == 0);
    let files = [("init.lua", "--"), ("tools/pack.sh", "rm"), (".luacheckrc", "x"), ("textures/a.png", "x")];
    let mobs = device.put(&of(Luanti::Mod, "mobs"), game, plain_zip(&files)).unwrap();
    assert_eq!(paths(&mobs), ["mods/mobs/init.lua", "mods/mobs/textures/a.png"]);
    let paint = device.put(&of(Luanti::Texture, "paint"), game, plain_zip(&[("a.png", "x")])).unwrap();
    assert_eq!(paths(&paint), ["textures/paint/a.png"]);
    let steps = [&nodes, &mobs, &paint].map(|one| (one.needs_launch_option.is_none(), one.next_step()));
    for ((no_option, step), word) in steps.into_iter().zip(["make a world", "turn the mod on", "texture pack on"]) {
        assert!(no_option && step.contains(word), "{step}");
    }
    // What says that it is one kind and is another is not put in.
    for (kind, files) in [
        (Luanti::Mod, [("game.conf", "x"), ("mods/a/init.lua", "--")]),
        (Luanti::Texture, [("init.lua", "--"), ("a.png", "x")]),
        (Luanti::Game, [("a/game.conf", "x"), ("b/game.conf", "x")]),
        (Luanti::Mod, [("a/readme.txt", "x"), ("a/b/init.lua", "--")]),
    ] {
        let told = said(device.put(&of(kind, "other"), game, plain_zip(&files)));
        assert!(told.summary.contains("no add-on for this game"), "{told:?}");
    }
    // A mod that Luanti put there itself counts, and is not written over unasked.
    let mut needs = of(Luanti::Mod, "wolves");
    needs.needs = vec![(AppId::new(SourceKind::Own, "c/l/eve/sky"), String::new())];
    assert_eq!(missing(&device.dirs, &needs, game).unwrap().len(), 1);
    write(game.path.join("mods/sky/init.lua"), "theirs");
    assert_eq!(missing(&device.dirs, &needs, game).unwrap(), []);
    let sky = device.put(&of(Luanti::Mod, "sky"), game, plain_zip(&[("init.lua", "--")]));
    assert!(matches!(said(sky).action, Action::TakeOver(_)));
    std::fs::remove_dir_all(game.path.join("mods/sky")).unwrap();

    for one in [&paint, &mobs, &nodes] {
        remove(&device.dirs, one).unwrap();
    }
    assert_eq!(all_of(&home), before);
    // A folder that was named to it is used in place of the usual one.
    let named = super::games::luanti_folders(Os::Windows, &home, Some(&home), Some(home.join("mine")));
    assert_eq!(named, [home.join("mine")]);
}

/// What an add-on needs comes with it, and goes with the last one that needs it. What the
/// person asked for by itself stays.
#[test]
fn an_add_on_comes_with_what_it_needs_and_takes_it_along_again() {
    use crate::community;
    let device = device("brings-along");
    let folder = device.unity();
    let id = |name: &str| AppId::new(SourceKind::AddOns, format!("thunderstore/valheim/a/{name}"));
    let make = |name: &str, needs: &[&str]| Package {
        id: id(name),
        name: name.to_string(),
        version: "1.0.0".to_string(),
        url: format!("https://site/{name}.zip"),
        file_name: format!("{name}.zip"),
        size: None,
        sha256: None,
        place: Place::BepInEx(892970),
        needs: needs.iter().map(|name| (id(name), "1.0.0".to_string())).collect(),
        others: Vec::new(),
    };
    let all = [make("One", &["Library"]), make("Two", &["Library", "Asked"]), make("Library", &["Deep"])];
    let all = [&all[..], &[make("Deep", &[]), make("Asked", &[])]].concat();
    let find = |id: &AppId, _: Option<&str>| Ok(all.iter().find(|one| one.id == *id).unwrap().clone());
    let site = Site(plain_zip(&[("plugins/mod.dll", "MZ")]));
    let mut shares = Vec::new();
    let mut add = |name: &str| {
        let package = find(&id(name), None).unwrap();
        let mut progress = |done: u64, total: Option<u64>| {
            shares.push(done * 100 / total.unwrap());
            true
        };
        let game =
            community::IntoGame { http: &site, dirs: &device.dirs, find: &find, folder: &folder, only_one: true };
        game.put_in(package, None, &mut progress).unwrap().message
    };
    let there = || {
        let mut names: Vec<String> = installed(&device.dirs).unwrap().into_iter().map(|one| one.name).collect();
        names.sort();
        names.join(" ")
    };
    let said = add("One");
    assert!(said.contains("came with what it needs: Deep, Library."), "{said}");
    assert_eq!(there(), "Deep Library One");
    assert!(!add("Asked").contains("came with"));
    add("Two");
    assert!(shares.iter().all(|share| *share <= 100) && shares.iter().any(|share| *share >= 50), "{shares:?}");

    let platform = Platform::preset("arch-desktop").unwrap_or_else(Platform::detect);
    let remove = |name: &str| community::remove(&device.dirs, &platform, &id(name), &mut || true).unwrap();
    remove("One");
    assert_eq!(there(), "Asked Deep Library Two");
    remove("Two");
    assert_eq!(there(), "Asked");
    remove("Asked");
    assert_eq!(there(), "");
}

type Gone = (&'static str, fn(&Dirs));

/// Add-ons for a game made with Unity as their site has them, each a file with one plug-in.
struct Shelf<'a> {
    device: &'a Device,
    folder: &'a GameFolder,
    all: Vec<Package>,
    /// Which one's file can't be fetched, and what happens meanwhile.
    gone: Option<Gone>,
    /// What another window does while this one's file is fetched.
    meanwhile: Option<(&'a str, &'a (dyn Fn() + Sync))>,
}

/// Write down of these add-ons whether nobody asked for them.
fn mark_brought(dirs: &Dirs, game: &Path, ids: &[String], brought: bool) {
    let mut kept = Kept::open(dirs).unwrap();
    let its = |one: &&mut Installed| one.game == game && ids.contains(&one.id);
    kept.installed.iter_mut().filter(its).for_each(|one| one.brought = brought);
    kept.save(dirs).unwrap();
}

fn on_the_shelf(name: &str) -> AppId {
    AppId::new(SourceKind::AddOns, format!("thunderstore/valheim/a/{name}"))
}

/// One of them, with what it needs and in which version at least.
fn shelved(name: &str, version: &str, needs: &[(&str, &str)]) -> Package {
    Package {
        id: on_the_shelf(name),
        url: format!("https://site/{name}.zip"),
        needs: needs.iter().map(|(name, least)| (on_the_shelf(name), least.to_string())).collect(),
        ..package(name, version, Place::BepInEx(892970))
    }
}

impl Http for Shelf<'_> {
    fn get(&self, url: &str) -> Result<String> {
        panic!("nothing is asked but the files: {url}")
    }
    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        if let Some((_, does)) = self.meanwhile.filter(|(name, _)| url.ends_with(&format!("/{name}.zip"))) {
            does();
        }
        if let Some((name, meanwhile)) = self.gone.filter(|(name, _)| url.ends_with(&format!("/{name}.zip"))) {
            meanwhile(&self.device.dirs);
            return Err(Error::NotFound(format!("{name} is gone, so nothing was installed.")));
        }
        Site(plain_zip(&[("plugins/mod.dll", "MZ")])).download(url, dest, progress)
    }
}

impl<'a> Shelf<'a> {
    fn new(device: &'a Device, folder: &'a GameFolder, all: Vec<Package>) -> Shelf<'a> {
        Shelf { device, folder, all, gone: None, meanwhile: None }
    }

    /// Its newest version. (As on some lists, there is no other to ask for.)
    fn find(&self, id: &AppId, version: Option<&str>) -> Result<Package> {
        let one = self.all.iter().find(|one| one.id == *id).unwrap();
        match version.is_some_and(|version| version != one.version) {
            true => Err(Error::NotFound("Only the newest can be had.".into())),
            false => Ok(one.clone()),
        }
    }

    fn add(&self, name: &str, take_over: Option<&str>) -> Result<String> {
        self.add_while(name, take_over, &mut |_, _| true)
    }

    fn add_while(
        &self,
        name: &str,
        take_over: Option<&str>,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        let find = |id: &AppId, version: Option<&str>| self.find(id, version);
        let (dirs, folder) = (&self.device.dirs, self.folder);
        let game = crate::community::IntoGame { http: self, dirs, find: &find, folder, only_one: true };
        Ok(game.put_in(self.find(&on_the_shelf(name), None)?, take_over, progress)?.message)
    }

    fn remove(&self, name: &str) -> Option<String> {
        let platform = Platform::preset("arch-desktop").unwrap_or_else(Platform::detect);
        crate::community::remove(&self.device.dirs, &platform, &on_the_shelf(name), &mut || true).unwrap()
    }

    /// The names of what is in the game; in brackets what only came with another.
    fn there(&self) -> String {
        let all = installed(&self.device.dirs).unwrap().into_iter();
        let mut names: Vec<String> =
            all.map(|one| if one.brought { format!("({})", one.name) } else { one.name }).collect();
        names.sort();
        names.join(" ")
    }
}

fn asked(result: Result<String>) -> String {
    match result.expect_err("it was installed").told("it").action {
        Action::TakeOver(text) => text,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_name_that_begins_alike_or_a_file_left_behind_does_not_count_as_there() {
    let device = device("alike");
    let there = |folder: &GameFolder, key: &str| put_by_somebody(folder, &AppId::new(SourceKind::Own, key));
    let kerbal = device.kerbal();
    let data = kerbal.path.join("GameData");
    for (name, counts) in [
        ("ModuleManager.ConfigCache", false),
        ("ModuleManager.TechTree", false),
        ("ModuleManager.4.2.3.dll.bak", false),
        ("ModuleManager.Extra.dll", false),
        ("ModuleManagerWatchDog.dll", false),
        ("ModuleManager.dll", true),
        ("ModuleManager.4.2.3.dll", true),
    ] {
        write(data.join(name), "x");
        assert_eq!(there(&kerbal, "ckan/kerbal/ckan/ModuleManager"), counts, "{name}");
        std::fs::remove_file(data.join(name)).unwrap();
    }

    // A folder stays behind too, with what the game wrote into it.
    for (file, counts) in [
        ("PluginData/settings.cfg", false),
        ("readme.txt", false),
        ("Parts/Engine/part.cfg", true),
        ("Plugins/Engine.dll", true),
    ] {
        write(data.join("Engine").join(file), "x");
        assert_eq!(there(&kerbal, "ckan/kerbal/ckan/Engine"), counts, "{file}");
        std::fs::remove_file(data.join("Engine").join(file)).unwrap();
    }

    let home = device.root.join("luanti");
    let luanti = GameFolder { game: Game::Luanti, path: home.clone(), ..kerbal };
    for (folder, counts) in [
        ("mobs_sky", false),
        ("mobs-sky", false),
        ("mobs_2", false),
        ("mobs-1.2-sky", false),
        ("mobsters", false),
        ("mobs", true),
        ("Mobs-main", true),
        ("mobs-master", true),
        ("mobs-1.2.3", true),
        ("mobs_v2", true),
        ("mobs-1.0.0-beta-0827a", true),
    ] {
        let path = home.join("mods").join(folder);
        write(path.join("notes.txt"), "left behind");
        assert!(!there(&luanti, "contentdb/luanti/ann/mobs"), "{folder}");
        write(path.join("init.lua"), "--");
        assert_eq!(there(&luanti, "contentdb/luanti/ann/mobs"), counts, "{folder}");
        std::fs::remove_dir_all(&path).unwrap();
    }
    // A packed one that lies beside them is none that Luanti has.
    write(home.join("mods/mobs"), "x");
    assert!(!there(&luanti, "contentdb/luanti/ann/mobs"));
}

#[test]
fn a_yes_holds_for_what_was_named_and_the_next_thing_in_the_way_is_asked_about() {
    let device = device("one-yes");
    let folder = device.unity();
    let shelf =
        Shelf::new(&device, &folder, vec![shelved("One", "1", &[("Library", "1")]), shelved("Library", "1", &[])]);
    let plugins = folder.path.join("BepInEx/plugins");
    write(plugins.join("a-Library/old.dll"), "their library");
    write(plugins.join("a-One/old.dll"), "their one");
    std::fs::create_dir_all(plugins.join("a-Library/saves/empty")).unwrap();
    let before = all_of(&folder.path);
    // One question at a time, and until all are answered everything is where it was.
    assert_eq!(asked(shelf.add("One", None)), "a-Library");
    assert_eq!(asked(shelf.add("One", Some("a-One"))), "a-Library");
    assert_eq!(all_of(&folder.path), before);
    let both = asked(shelf.add("One", Some("a-Library")));
    assert_eq!(both, "a-Library and a-One");
    assert_eq!((all_of(&folder.path), shelf.there()), (before, String::new()));
    let said = shelf.add("One", Some(&both)).unwrap();
    assert_eq!(names(&plugins), ["a-Library/mod.dll", "a-One/mod.dll"]);
    let kept = device.dirs.config.join("addons-replaced");
    let found: Vec<String> = names(&kept).iter().map(|name| name.split_once('/').unwrap().1.to_string()).collect();
    let wanted = ["BepInEx/plugins/a-Library/old.dll", "BepInEx/plugins/a-One/old.dll"];
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(wanted.iter().all(|one| found.iter().any(|found| found == one)), "{found:?}");
    assert!(said.contains(&format!("What was there before is kept in {}", kept.display())), "{said}");
}

#[test]
fn a_yes_to_many_things_holds_for_exactly_those() {
    let device = device("many");
    let game = device.kerbal();
    let whole = r#"[{"file":"GameData","install_to":"GameData"}]"#;
    let zip = |names: &[u8]| {
        let names: Vec<String> = names.iter().map(|name| format!("GameData/Mod/{name}.cfg")).collect();
        plain_zip(&names.iter().map(|name| (name.as_str(), "new")).collect::<Vec<_>>())
    };
    let old = |name: u8| game.path.join(format!("GameData/Mod/{name}.cfg"));
    (1..=6).for_each(|name| write(old(name), "old"));
    let package = kerbal("k/c/Mod", whole, &[]);
    let told = said(device.put(&package, &game, zip(&[1, 2, 3, 4, 5])));
    assert_eq!(
        told.summary,
        "1.cfg, 2.cfg, 3.cfg and 2 more are already in the game, and something else put them there."
    );
    assert!(told.detail.starts_with("The first is in ") && told.detail.contains("1.cfg"), "{told:?}");
    let Action::TakeOver(text) = told.action else { panic!() };
    // The same words, and not the same files.
    let put = |names: &[u8]| install(&Site(zip(names)), &device.dirs, &package, &game, Some(&text), &mut |_, _| true);
    assert_eq!(said(put(&[1, 2, 3, 4, 6])).action, Action::TakeOver(text.clone()));
    assert_eq!(std::fs::read_to_string(old(6)).unwrap(), "old");
    let done = put(&[1, 2, 3, 4, 6]).unwrap();
    assert_eq!((done.files.len(), names(&done.replaced.unwrap()).len()), (5, 5));
    assert_eq!(std::fs::read_to_string(old(5)).unwrap(), "old");
    assert_eq!(named(&["a"]), "a");
    assert_eq!(named(&["a", "b", "c"]), "a, b and c");
}

#[test]
fn what_is_needed_comes_in_its_newest_version_and_that_has_to_be_new_enough() {
    let device = device("least");
    let folder = device.unity();
    let all = |least: &str| vec![shelved("One", "1", &[("Library", least)]), shelved("Library", "2.10", &[])];
    let told = Shelf::new(&device, &folder, all("3.0")).add("One", None).unwrap_err().told("it");
    assert!(told.summary.starts_with("This add-on needs Library 3.0 or newer"), "{told:?}");
    assert!(told.detail.contains("2.10") && installed(&device.dirs).unwrap().is_empty(), "{told:?}");
    let shelf = Shelf::new(&device, &folder, all("2.9"));
    shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Library) One");
}

#[test]
fn what_does_as_well_as_a_library_stays_for_the_one_that_uses_it() {
    let device = device("as-well");
    let game = device.kerbal();
    let whole = r#"[{"file":"GameData","install_to":"GameData"}]"#;
    let id = |name: &str| AppId::new(SourceKind::AddOns, format!("ckan/kerbal/ckan/{name}"));
    let put = |name: &str, needs: &str, instead: &str| {
        let mut one = kerbal(name, whole, &[]);
        one.id = id(name);
        one.needs = vec![(id(needs), String::new())].into_iter().filter(|_| !needs.is_empty()).collect();
        let Place::Kerbal(install) = &mut one.place else { panic!() };
        install.instead = vec![(id(needs), id(instead))];
        device.put(&one, &game, plain_zip(&[(&format!("GameData/{name}/a.cfg"), "1")])).unwrap()
    };
    put("Skies", "", "");
    mark_brought(&device.dirs, &game.path, &[id("Skies").to_string()], true);
    put("First", "Skies", "");
    assert_eq!(put("Second", "Clouds", "Skies").needs, [id("Skies").to_string()]);
    let platform = Platform::preset("arch-desktop").unwrap_or_else(Platform::detect);
    let remove = |name: &str| crate::community::remove(&device.dirs, &platform, &id(name), &mut || true).unwrap();
    remove("First");
    assert!(game.path.join("GameData/Skies/a.cfg").is_file());
    remove("Second");
    assert!(!game.path.join("GameData/Skies").exists());
}

#[test]
fn an_add_on_that_fails_takes_out_again_what_came_for_it() {
    let device = device("fails");
    let folder = device.unity();
    let all = vec![
        shelved("One", "1", &[("Library", ""), ("Asked", "")]),
        shelved("Library", "1", &[("Deep", "")]),
        shelved("Deep", "1", &[]),
        shelved("Asked", "1", &[]),
    ];
    let mut shelf = Shelf::new(&device, &folder, all);
    shelf.add("Asked", None).unwrap();
    let before = all_of(&folder.path);
    shelf.gone = Some(("One", |_| {}));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert_eq!((told.summary.as_str(), told.detail.as_str()), ("One is gone, so nothing was installed.", ""));
    assert_eq!((shelf.there(), all_of(&folder.path)), ("Asked".to_string(), before.clone()));
    // Stopped by the person, when all but the last is in.
    shelf.gone = None;
    let stopped = shelf.add_while("One", None, &mut |done, _| done < 2000);
    assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    assert_eq!((shelf.there(), all_of(&folder.path)), ("Asked".to_string(), before));
    // Where they can't be taken out either, it is said which are still there.
    shelf.gone = Some(("One", |dirs| std::fs::write(Kept::file(dirs), "{").unwrap()));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert!(told.detail.ends_with("is still there: Deep, Library."), "{told:?}");
}

#[test]
fn what_was_updated_for_an_add_on_that_fails_is_said() {
    let device = device("fails-updated");
    let folder = device.unity();
    let with = |version: &str| vec![shelved("One", "1", &[("Library", version)]), shelved("Library", version, &[])];
    Shelf::new(&device, &folder, with("1")).add("Library", None).unwrap();
    write(folder.path.join("BepInEx/plugins/a-Library/mod.dll"), "changed");
    let mut shelf = Shelf::new(&device, &folder, with("2"));
    shelf.gone = Some(("One", |_| {}));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert_eq!((shelf.there().as_str(), installed(&device.dirs).unwrap()[0].version.as_str()), ("Library", "2"));
    let kept = installed(&device.dirs).unwrap()[0].replaced.clone().unwrap();
    assert!(told.detail.contains("stay updated: Library."), "{told:?}");
    assert!(told.detail.ends_with(&format!("kept in {}.", kept.display())), "{told:?}");
}

#[test]
fn what_another_needs_by_now_is_not_taken_out_after_a_failure() {
    let device = device("fails-needed");
    let folder = device.unity();
    let all = vec![
        shelved("One", "1", &[("Library", ""), ("Alone", "")]),
        shelved("Library", "1", &[("Deep", "")]),
        shelved("Deep", "1", &[]),
        shelved("Alone", "1", &[]),
    ];
    let mut shelf = Shelf::new(&device, &folder, all);
    // Another window puts one in that needs the library, while the first is still fetching.
    shelf.gone = Some(("One", |dirs| {
        let mut kept = Kept::open(dirs).unwrap();
        let other = Installed {
            id: "other".into(),
            name: "Other".into(),
            needs: vec![on_the_shelf("Library").to_string()],
            brought: true,
            files: vec![],
            ..kept.installed[0].clone()
        };
        kept.installed.push(other);
        kept.save(dirs).unwrap();
    }));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert_eq!(shelf.there(), "(Deep) (Library) (Other)");
    assert!(told.detail.ends_with("needs it by now: Library, Deep."), "{told:?}");
}

#[test]
fn what_nothing_reaches_any_more_goes_with_an_update_and_in_a_circle() {
    let device = device("unreached");
    let folder = device.unity();
    let with = |version: &str, needs: &[(&str, &str)]| {
        vec![
            shelved("One", version, needs),
            shelved("Two", "1", &[("Shared", "")]),
            shelved("X", "1", &[("Y", ""), ("Shared", "")]),
            shelved("Y", "1", &[("X", "")]),
            shelved("Shared", "1", &[]),
            shelved("Stray", "1", &[]),
        ]
    };
    let mut shelf = Shelf::new(&device, &folder, with("1", &[("X", "")]));
    for name in ["One", "Two", "Stray"] {
        shelf.add(name, None).unwrap();
    }
    mark_brought(&device.dirs, &folder.path, &[on_the_shelf("Stray").to_string()], true);
    assert_eq!(shelf.there(), "(Shared) (Stray) (X) (Y) One Two");
    // An update that needs neither of the two that need each other.
    shelf.all = with("2", &[]);
    let said = shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Shared) (Stray) One Two");
    assert!(said.contains("nothing needs it any more: ") && said.contains('X') && said.contains('Y'), "{said}");
    // And the same when the one that they came for goes.
    shelf.all = with("3", &[("X", "")]);
    shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Shared) (Stray) (X) (Y) One Two");
    shelf.remove("One");
    assert_eq!(shelf.there(), "(Shared) (Stray) Two");
    // One that nothing needs, and that was updated just now, was asked for with that.
    shelf.all = vec![shelved("Stray", "2", &[])];
    shelf.add("Stray", None).unwrap();
    assert_eq!(shelf.there(), "(Shared) (Stray) Two");
}

/// The file of one of these mods.
fn file_of(folder: &GameFolder, name: &str) -> PathBuf {
    folder.path.join(format!("BepInEx/plugins/a-{name}/mod.dll"))
}

/// Nothing that was changed since can be kept from now on, so that it can't be taken out either.
fn nothing_can_be_kept(device: &Device) {
    std::fs::write(device.dirs.config.join("addons-replaced"), "no folder").unwrap();
}

#[test]
fn an_add_on_does_not_go_in_without_what_another_window_took_out_meanwhile() {
    let device = device("needs-gone");
    let folder = device.unity();
    let all = || {
        let needs = [("Library", "")];
        vec![shelved("One", "1", &needs), shelved("Two", "1", &needs), shelved("Library", "1", &[])]
    };
    let other = Shelf::new(&device, &folder, all());
    other.add("One", None).unwrap();
    let takes_one_out = || assert_eq!(other.remove("One"), None);
    let mut shelf = Shelf::new(&device, &folder, all());
    shelf.meanwhile = Some(("Two", &takes_one_out));
    let told = shelf.add("Two", None).unwrap_err().told("it");
    assert!(told.summary.contains("taken out of the game meanwhile"), "{told:?}");
    assert_eq!((told.action, shelf.there()), (Action::TryAgain, String::new()));
    shelf.meanwhile = None;
    shelf.add("Two", None).unwrap();
    assert_eq!(shelf.there(), "(Library) Two");
}

#[test]
fn what_is_needed_further_down_and_goes_meanwhile_is_missed_too() {
    let device = device("needs-deeper");
    let folder = device.unity();
    let all = || {
        let library = shelved("Library", "1", &[("Deep", "")]);
        // (And one that names itself, which is no reason to refuse it.)
        let one = shelved("One", "1", &[("Alone", ""), ("Library", ""), ("One", "")]);
        let two = shelved("Two", "1", &[("Deep", "")]);
        vec![one, two, library, shelved("Deep", "1", &[]), shelved("Alone", "1", &[])]
    };
    let other = Shelf::new(&device, &folder, all());
    other.add("Two", None).unwrap();
    let takes_two_out = || assert_eq!(other.remove("Two"), None);
    let mut shelf = Shelf::new(&device, &folder, all());
    shelf.meanwhile = Some(("One", &takes_two_out));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert!(told.summary.contains("taken out of the game meanwhile"), "{told:?}");
    assert_eq!((told.detail.as_str(), shelf.there()), ("", String::new()));
    // What another window took out by itself is not said to be there, and the rest goes too.
    let takes_the_library_out = || assert_eq!(other.remove("Library"), None);
    shelf.meanwhile = Some(("One", &takes_the_library_out));
    let told = shelf.add("One", None).unwrap_err().told("it");
    assert_eq!((told.detail.as_str(), shelf.there()), ("", String::new()));
    shelf.meanwhile = None;
    shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Alone) (Deep) (Library) One");
    // The person did without it before, so that it is gone is nothing new.
    shelf.add("Library", None).unwrap();
    shelf.remove("Deep");
    shelf.remove("One");
    shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Alone) Library One");
}

#[test]
fn an_add_on_is_taken_out_by_how_things_are_at_that_moment() {
    let device = device("old-list");
    let folder = device.unity();
    let all = || {
        let needs = [("Library", "")];
        let library = shelved("Library", "1", &[("Deep", "")]);
        vec![shelved("One", "1", &needs), shelved("Two", "1", &needs), library, shelved("Deep", "1", &[])]
    };
    let shelf = Shelf::new(&device, &folder, all());
    let both: HashSet<String> = ["Library", "Deep"].map(|name| on_the_shelf(name).to_string()).into();
    let after = |another_window: &dyn Fn()| {
        shelf.add("One", None).unwrap();
        let without_one: Vec<Installed> =
            installed(&device.dirs).unwrap().into_iter().filter(|one| one.name != "One").collect();
        another_window();
        let mut gone = Vec::new();
        let game = &folder.path;
        crate::community::take_out_unused_of(&without_one, &device.dirs, game, &both, |_| false, &mut gone).unwrap();
        let there = shelf.there();
        for name in ["One", "Two", "Library"] {
            shelf.remove(name);
        }
        assert_eq!(shelf.there(), "");
        (gone.into_iter().map(|one| one.name).collect::<Vec<_>>(), there)
    };
    let said = |names: &[&str], there: &str| (names.iter().map(|name| name.to_string()).collect(), there.to_string());
    let one_is_out = || {
        let one = installed(&device.dirs).unwrap().into_iter().find(|one| one.name == "One").unwrap();
        remove(&device.dirs, &one).unwrap();
    };
    assert_eq!(after(&one_is_out), said(&["Library", "Deep"], ""));
    let another_needs_it = || {
        one_is_out();
        shelf.add("Two", None).unwrap();
    };
    assert_eq!(after(&another_needs_it), said(&[], "(Deep) (Library) Two"));
    let it_is_asked_for = || {
        one_is_out();
        shelf.add("Library", None).unwrap();
    };
    assert_eq!(after(&it_is_asked_for), said(&[], "(Deep) Library"));
    let it_is_out_already = || {
        one_is_out();
        let library = installed(&device.dirs).unwrap().into_iter().find(|one| one.name == "Library").unwrap();
        remove(&device.dirs, &library).unwrap();
    };
    assert_eq!(after(&it_is_out_already), said(&["Deep"], ""));
}

#[test]
fn what_is_in_some_versions_of_the_game_is_one_add_on_and_does_for_the_others() {
    let device = device("versions-wanted");
    let game = device.warcraft();
    let both = vec![Warcraft::Retail, Warcraft::ClassicEra];
    let bags = |place: &[Warcraft]| package("bags", "1", Place::Warcraft(place.to_vec()));
    device.put(&bags(&both), &game, plain_zip(&BAGS)).unwrap();
    let id = bags(&both).id.to_string();
    mark_brought(&device.dirs, &game.path, std::slice::from_ref(&id), true);
    // Asked for in one of them, it is the person's in all.
    device.put(&bags(&both[..1]), &game, plain_zip(&BAGS)).unwrap();
    let all = installed(&device.dirs).unwrap();
    assert_eq!(all.iter().map(|one| (one.versions.len(), one.brought)).collect::<Vec<_>>(), [(1, false); 2]);
    // While it is to be taken out, another window puts it into one more version: it is not
    // said to be out then.
    let everywhere = || crate::community::remove_of(&installed(&device.dirs).unwrap(), &device.dirs, &id);
    everywhere().unwrap();
    device.put(&bags(&both[..1]), &game, plain_zip(&BAGS)).unwrap();
    let before = installed(&device.dirs).unwrap();
    device.put(&bags(&both), &game, plain_zip(&BAGS)).unwrap();
    let told = crate::community::remove_of(&before, &device.dirs, &id).unwrap_err().told("it");
    assert_eq!((told.action, installed(&device.dirs).unwrap()[0].versions.len()), (Action::TryAgain, 2));
    // The other way round, it is out of all of them once the last that is known is out.
    device.put(&bags(&both[..1]), &game, plain_zip(&BAGS)).unwrap();
    let before = installed(&device.dirs).unwrap();
    assert_eq!(before.len(), 2);
    remove(&device.dirs, &before[0]).unwrap();
    assert_eq!(crate::community::remove_of(&before, &device.dirs, &id).unwrap(), None);
    assert_eq!(installed(&device.dirs).unwrap(), []);
    device.put(&bags(&both), &game, plain_zip(&BAGS)).unwrap();
    device.put(&bags(&both[..1]), &game, plain_zip(&BAGS)).unwrap();
    // One that has it in only some of its versions goes in, as nothing was taken out.
    remove(&device.dirs, &all[0]).unwrap();
    let one = Package { needs: vec![(bags(&both).id, String::new())], ..package("one", "1", Place::Warcraft(both)) };
    let kept = Kept::open(&device.dirs).unwrap();
    assert_eq!((kept.installed.len(), missing_of(&kept, &one, &game).len()), (1, 1));
    let coming = Coming { needed: false, later: HashSet::new(), there: HashSet::from([id]) };
    assert!(still_has_its_needs(&kept, &one, &game, &coming).is_ok());
    assert!(still_has_its_needs(&Kept::default(), &one, &game, &coming).is_err());
}

#[test]
fn what_the_person_asks_for_while_it_comes_with_another_is_theirs() {
    let device = device("asked-meanwhile");
    let folder = device.unity();
    let all = || {
        let one = shelved("One", "1", &[("Library", "")]);
        vec![one, shelved("Library", "1", &[("Deep", "")]), shelved("Deep", "1", &[])]
    };
    let other = Shelf::new(&device, &folder, all());
    let asks_for_it = || assert!(other.add("Library", None).is_ok());
    // While it is fetched for the other, and that comes in as well.
    let mut shelf = Shelf::new(&device, &folder, all());
    shelf.meanwhile = Some(("Library", &asks_for_it));
    let said = shelf.add("One", None).unwrap();
    assert_eq!(shelf.there(), "(Deep) Library One");
    assert!(said.contains("It came with what it needs: Deep. "), "{said}");
    shelf.remove("One");
    assert_eq!(shelf.there(), "(Deep) Library");
    shelf.remove("Library");
    assert_eq!(shelf.there(), "");
    // It came with the other in an older version, while the person was fetching a newer one.
    let older = {
        let library = shelved("Library", "0.9", &[]);
        Shelf::new(&device, &folder, vec![shelved("One", "1", &[("Library", "")]), library])
    };
    let comes_with_one = || assert!(older.add("One", None).is_ok());
    shelf.meanwhile = Some(("Library", &comes_with_one));
    shelf.add("Library", None).unwrap();
    assert_eq!(shelf.there(), "(Deep) Library One");
    shelf.remove("One");
    shelf.remove("Library");
    // The other fails, and it was asked for before it was in, or after.
    for when in ["Library", "One"] {
        shelf.gone = Some(("One", |_| {}));
        shelf.meanwhile = Some((when, &asks_for_it));
        let told = shelf.add("One", None).unwrap_err().told("it");
        assert_eq!(shelf.there(), "(Deep) Library", "{when}");
        assert!(!told.detail.contains("updated") && !told.detail.contains("Library"), "{told:?}");
        shelf.remove("Library");
        assert_eq!(shelf.there(), "", "{when}");
    }
}

#[test]
fn what_came_along_and_cannot_be_taken_out_is_named() {
    let device = device("stuck");
    let folder = device.unity();
    let with = |version: &str, needs: &[(&str, &str)]| {
        let library = shelved("Library", "1", &[("Deep", "")]);
        vec![shelved("One", version, needs), library, shelved("Deep", "1", &[])]
    };
    let names_both = |said: &str| said.contains("could not be taken out") && said.contains(": Library, Deep.");
    let mut shelf = Shelf::new(&device, &folder, with("1", &[("Library", "")]));
    shelf.add("One", None).unwrap();
    write(file_of(&folder, "Library"), "changed");
    nothing_can_be_kept(&device);
    let said = shelf.remove("One").unwrap();
    assert!(said.starts_with("One is out of the game.") && names_both(&said), "{said}");
    assert_eq!(shelf.there(), "(Deep) (Library)");
    // With an update that needs it no more, the add-on is in all the same.
    shelf.add("One", None).unwrap();
    shelf.all = with("2", &[]);
    let said = shelf.add("One", None).unwrap();
    assert!(said.starts_with("One is in Vikings.") && names_both(&said), "{said}");
    assert_eq!(shelf.there(), "(Deep) (Library) One");
    // Once it can be, what was changed in it is said to be kept.
    let kept = device.dirs.config.join("addons-replaced");
    std::fs::remove_file(&kept).unwrap();
    shelf.all = with("3", &[("Library", "")]);
    shelf.add("One", None).unwrap();
    shelf.all = with("4", &[]);
    let said = shelf.add("One", None).unwrap();
    assert!(said.contains(&format!("What you changed in it is kept in {}", kept.display())), "{said}");
    assert_eq!(shelf.there(), "One");
}

#[test]
fn every_copy_of_a_game_has_its_own_add_ons() {
    let device = device("copies");
    let first = device.unity();
    let second = GameFolder { path: first.path.with_file_name("Second"), ..first.clone() };
    copy_aside(&first.path, &second.path).unwrap();
    let all = || {
        let needs = [("Library", "")];
        vec![shelved("One", "1", &needs), shelved("Two", "1", &needs), shelved("Library", "1", &[])]
    };
    let (here, there) = (Shelf::new(&device, &first, all()), Shelf::new(&device, &second, all()));
    here.add("One", None).unwrap();
    there.add("Two", None).unwrap();
    // What another copy's needs has nothing to do with this one's, nor the other way round.
    here.remove("One");
    assert_eq!(here.there(), "(Library) Two");
    assert!(!file_of(&first, "Library").exists() && file_of(&second, "Library").exists());
    here.add("One", None).unwrap();
    there.remove("Two");
    assert_eq!(here.there(), "(Library) One");
    assert!(file_of(&first, "Library").exists() && !file_of(&second, "Library").exists());
    // It goes out of every copy, and where that fails in one, it is said which.
    there.add("One", None).unwrap();
    here.remove("One");
    assert_eq!(here.there(), "");
    for stuck in [&first, &second] {
        here.add("One", None).unwrap();
        there.add("One", None).unwrap();
        write(file_of(stuck, "One"), "changed");
        nothing_can_be_kept(&device);
        let platform = Platform::preset("arch-desktop").unwrap_or_else(Platform::detect);
        let remove = || crate::community::remove(&device.dirs, &platform, &on_the_shelf("One"), &mut || true);
        let told = remove().unwrap_err().told("it");
        assert!(told.summary.contains(&stuck.path.display().to_string()), "{told:?}");
        assert!(told.detail.starts_with("It is out of another copy."), "{told:?}");
        assert_eq!(told.action, Action::TryAgain);
        assert_eq!(here.there(), "(Library) One");
        assert!(file_of(stuck, "One").exists() && file_of(stuck, "Library").exists());
        // In the only one that has it, nothing came of it.
        assert!(remove().unwrap_err().told("it").summary.contains("everything is as it was"));
        std::fs::remove_file(device.dirs.config.join("addons-replaced")).unwrap();
        assert!(remove().unwrap().unwrap().contains("What you changed in it is kept in"));
        assert_eq!(here.there(), "");
        std::fs::remove_dir_all(device.dirs.config.join("addons-replaced")).unwrap();
    }
}

#[test]
fn what_stays_after_a_failure_is_said_with_where_things_are_kept() {
    let device = device("fails-stays");
    let folder = device.unity();
    let all = || {
        let needs = [("Library", "")];
        vec![shelved("One", "1", &needs), shelved("Two", "1", &needs), shelved("Library", "1", &[])]
    };
    let kept = device.dirs.config.join("addons-replaced");
    let fails = |meanwhile: &(dyn Fn() + Sync), takes_over: bool| {
        if takes_over {
            write(file_of(&folder, "Library"), "theirs");
        }
        let mut shelf = Shelf::new(&device, &folder, all());
        shelf.gone = Some(("One", |_| {}));
        shelf.meanwhile = Some(("One", meanwhile));
        shelf.add("One", takes_over.then_some("a-Library")).unwrap_err().told("it").detail
    };
    let shelf = Shelf::new(&device, &folder, all());
    write(file_of(&folder, "Library"), "theirs");
    assert_eq!(asked(shelf.add("One", None)), "a-Library");
    let is_kept = format!("What was there before is kept in {}", kept.display());
    // It can't be taken out again.
    let cannot_be_kept = || {
        write(file_of(&folder, "Library"), "changed");
        nothing_can_be_kept(&device);
    };
    std::fs::remove_dir_all(folder.path.join("BepInEx")).unwrap();
    let said = fails(&cannot_be_kept, false);
    assert!(said.ends_with("could not be taken out again and is still there: Library."), "{said}");
    assert_eq!(shelf.there(), "(Library)");
    std::fs::remove_file(&kept).unwrap();
    shelf.remove("Library");
    // Another needs it by now, and what it took the place of stays where it is kept.
    let needs_it = || assert!(shelf.add("Two", None).is_ok());
    let said = fails(&needs_it, true);
    assert!(said.contains("another add-on needs it by now: Library.") && said.contains(&is_kept), "{said}");
    assert_eq!(shelf.there(), "(Library) Two");
    shelf.remove("Two");
    // What it took the place of can't be put back.
    #[cfg(unix)]
    {
        std::fs::remove_dir_all(&kept).unwrap();
        let leads_away = || {
            let its = std::fs::read_dir(&kept).unwrap().flatten().next().unwrap().path();
            std::os::unix::fs::symlink("/nowhere", its.join("link")).unwrap();
        };
        let said = fails(&leads_away, true);
        assert!(said.contains(&is_kept), "{said}");
        assert_eq!(shelf.there(), "");
        assert!(!file_of(&folder, "Library").exists());
    }
}

#[test]
fn no_mod_for_kerbal_takes_the_place_of_a_folder() {
    let device = device("kerbal-folders");
    let game = device.kerbal();
    write(game.path.join("Ships/VAB/a.craft"), "the game's");
    write(game.path.join("GameData/Theirs/a.cfg"), "theirs");
    write(game.path.join("GameData/note"), "theirs");
    let before = all_of(&game.path);
    let put = |into: &str, name: &str| {
        let rules = format!(r#"[{{"find":"a.cfg","install_to":"{into}","as":"{name}"}}]"#);
        device.take_over(&kerbal("k/c/Mod", &rules, &[]), &game, plain_zip(&[("a.cfg", "x")]))
    };
    for (into, name) in [("GameData", "squad"), ("GameData", "SquadExpansion"), ("Ships", "vab"), ("Ships", "SPH")] {
        let told = said(put(into, name));
        assert!(told.detail.contains("one of the game's own folders"), "{into}/{name}: {told:?}");
    }
    let told = said(put("GameData", "Theirs"));
    assert_eq!(told.summary, "The add-on has a file where a folder is already, so nothing was installed.");
    assert!(put("GameData/note", "b.cfg").is_err());
    assert_eq!(all_of(&game.path), before);
    // The other way round, where a whole folder is the add-on's own.
    let game = device.unity();
    write(game.path.join("BepInEx/plugins/a-Mod"), "theirs");
    assert!(device.take_over(&shelved("Mod", "1", &[]), &game, plain_zip(&[("Mod.dll", "MZ")])).is_err());
    assert_eq!(names(&game.path.join("BepInEx")), ["plugins/a-Mod"]);
}

#[test]
fn a_cut_off_change_ends_also_where_steam_put_the_games_file_back() {
    let device = device("cut-and-verified");
    let game = device.hollow_knight();
    let root = std::fs::canonicalize(&game.path).unwrap();
    let own = format!("{MANAGED}/Assembly-CSharp.dll");
    let read = || std::fs::read_to_string(root.join(&own)).unwrap();
    let (first, again) = (read(), code(API_FOR, "Team's again"));
    let staging = format!("{STAGING}cut");
    let cut_off = |moves: Vec<(String, String)>| {
        let mut kept = Kept::open(&device.dirs).unwrap();
        // (The first of them was made, and then nothing more.)
        let (from, to) = (root.join(&moves[0].0), root.join(&moves[0].1));
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(from, to).unwrap();
        kept.doing.push(Doing { game: root.clone(), staging: staging.clone(), moves, ..Doing::default() });
        kept.save(&device.dirs).unwrap();
        std::fs::write(root.join(&own), &again).unwrap();
        kept.mend(&device.dirs).unwrap();
        assert_eq!((kept.doing, read()), (vec![], again.clone()));
        assert!(!root.join(&staging).exists());
    };
    let kept = || all_of(&device.dirs.config.join("addons-replaced")).into_iter().map(|(_, text)| text);
    // While it was put in: the game's own was put away, and the new one was not there yet.
    write(root.join(&staging).join("new").join(&own), "never arrived");
    cut_off(vec![(own.clone(), store(&own)), (format!("{staging}/new/{own}"), own.clone())]);
    assert!(kept().any(|text| text == first) && !root.join(store(&own)).exists());
    // While it was taken out: its own was gone, and the game's was not back yet.
    device.put(&api("77"), &game, api_files("77")).unwrap();
    cut_off(vec![(own.clone(), format!("{staging}/old/{own}")), (store(&own), own.clone())]);
    assert!(kept().any(|text| text.contains("ModHooks 77")));
    remove(&device.dirs, &installed(&device.dirs).unwrap()[0]).unwrap();
    assert_eq!(read(), again);
}

#[test]
fn a_file_that_steam_updated_after_a_cut_is_not_taken_for_the_add_ons() {
    let device = device("cut-and-updated");
    let game = device.hollow_knight();
    let root = std::fs::canonicalize(&game.path).unwrap();
    let own = format!("{MANAGED}/Assembly-CSharp.dll");
    let read = || std::fs::read_to_string(root.join(&own)).unwrap();
    let (first, staging) = (read(), format!("{STAGING}cut"));
    let moves = vec![(own.clone(), store(&own)), (format!("{staging}/new/{own}"), own.clone())];
    // Both moves were made, and then nothing more; `after` is what is there now.
    let cut_off = |new: Vec<Put>, after: &str| {
        write(root.join(store(&own)), &first);
        std::fs::create_dir_all(root.join(&staging)).unwrap();
        std::fs::write(root.join(&own), after).unwrap();
        let mut kept = Kept::open(&device.dirs).unwrap();
        let laid = Laid { files: new, folders: BTreeSet::new(), moves: moves.clone(), originals: vec![] };
        kept.doing.push(laid.doing(&root, staging.clone()).unwrap());
        kept.save(&device.dirs).unwrap();
        let mut kept = Kept::open(&device.dirs).unwrap();
        kept.mend(&device.dirs).unwrap();
        assert!(kept.doing.is_empty() && !root.join(store(&own)).exists() && !root.join(&staging).exists());
        read()
    };
    let put = Put { path: own.clone(), size: 3, sha256: sum(b"api"), settings: false };
    let aside = device.dirs.config.join("addons-replaced");
    assert_eq!(cut_off(vec![put.clone()], "api"), first);
    // (An older version of Crumpet did not write down what it put there.)
    assert_eq!(cut_off(vec![], "api"), first);
    assert!(!aside.exists());
    assert!(!serde_json::to_string(&Doing::default()).unwrap().contains("new"));
    assert_eq!(cut_off(vec![put], "newer"), "newer");
    assert!(all_of(&aside).into_iter().any(|(_, text)| text == first));
}

#[test]
fn what_somebody_wrote_after_a_cut_stays_where_things_were_put_back() {
    let device = device("cut-and-written");
    let game = device.hollow_knight();
    let root = std::fs::canonicalize(&game.path).unwrap();
    let own = format!("{MANAGED}/Assembly-CSharp.dll");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
    let game_s = read(&own);
    let staging = || format!("{STAGING}cut");
    // Every move was made, and then nothing more; `after` is what is at `path` now.
    let cut_off = |doing: Doing, path: &str, after: Option<&str>| {
        for (from, to) in &doing.moves {
            std::fs::create_dir_all(root.join(to).parent().unwrap()).unwrap();
            std::fs::rename(root.join(from), root.join(to)).unwrap();
        }
        let mut kept = Kept::open(&device.dirs).unwrap();
        kept.doing.push(doing);
        kept.save(&device.dirs).unwrap();
        if let Some(after) = after {
            std::fs::write(root.join(path), after).unwrap();
        }
        let mut kept = Kept::open(&device.dirs).unwrap();
        kept.mend(&device.dirs).unwrap();
        assert!(kept.doing.is_empty() && !root.join(staging()).exists());
    };
    let replaced = device.dirs.config.join("addons-replaced");

    // While an add-on is taken out: the game's own is back, and Steam had a newer one.
    device.put(&api("77"), &game, api_files("77")).unwrap();
    let the_apis = read(&own);
    let taken_out = || {
        let one = installed(&device.dirs).unwrap().remove(0);
        taking_out(&root, &one, staging(), &Aside::new(&device.dirs, "x")).unwrap().0
    };
    cut_off(taken_out(), &own, None);
    assert_eq!((read(&own), read(&store(&own))), (the_apis.clone(), game_s));
    cut_off(taken_out(), &own, Some("steam's newer one"));
    assert_eq!(read(&own), "steam's newer one");
    assert!(all_of(&replaced).into_iter().any(|(_, text)| text == the_apis));

    // While what an add-on took the place of was put back.
    let aside = device.root.join("aside");
    let theirs = "Mods/theirs/notes.txt";
    write(aside.join(theirs), "theirs");
    let put_back = || putting_back(&root, inside(&aside).unwrap().0, staging(), &aside).unwrap();
    cut_off(put_back(), theirs, None);
    assert!(!root.join("Mods").exists());
    cut_off(put_back(), theirs, Some("what they wrote since"));
    assert_eq!(read(theirs), "what they wrote since");

    // Also what has a name that no add-on may have.
    #[cfg(unix)]
    {
        write(aside.join("aux.txt"), "theirs");
        std::fs::remove_dir_all(root.join("Mods")).unwrap();
        cut_off(put_back(), theirs, None);
        assert!(!root.join("aux.txt").exists());
    }

    // An update that leaves one of the game's own files alone again puts that back, too.
    write(root.join(store(&own)), "the game's");
    std::fs::rename(root.join(&own), root.join("away")).unwrap();
    let laid = |moves| Laid { files: vec![], folders: BTreeSet::new(), moves, originals: vec![] };
    let update = || laid(vec![(store(&own), own.clone())]).doing(&root, staging()).unwrap();
    std::fs::create_dir_all(root.join(staging())).unwrap();
    cut_off(update(), &own, None);
    assert_eq!((read(&store(&own)).as_str(), root.join(&own).exists()), ("the game's", false));
    cut_off(update(), &own, Some("steam's newer one"));
    assert_eq!(read(&own), "steam's newer one");
}

#[test]
fn a_folder_that_was_to_be_replaced_is_back_in_its_place_when_that_fails() {
    let device = device("folder-back");
    let game = device.warcraft();
    let addons = game.path.join(ADDONS);
    write(addons.join("Bags/art/old.tga"), "theirs");
    let before = all_of(&game.path);
    let Action::TakeOver(yes) = said(device.put(&retail("bags", "1"), &game, plain_zip(&BAGS))).action else {
        panic!()
    };
    // One of the new files is lost while they are unpacked: the old folder is out and another
    // file is in by the time that is found.
    let mut turn = 0;
    let done = install(&Site(plain_zip(&BAGS)), &device.dirs, &retail("bags", "1"), &game, Some(&yes), &mut |_, _| {
        turn += 1;
        if turn == 4 {
            let entries = std::fs::read_dir(&game.path).unwrap().flatten();
            let staging = entries.map(|entry| entry.path()).find(|path| path.to_string_lossy().contains(STAGING));
            std::fs::remove_file(staging.unwrap().join("new").join(ADDONS).join("Bags/bags.lua")).unwrap();
        }
        true
    });
    assert!(said(done).summary.contains("everything is as it was"));
    assert_eq!(all_of(&game.path), before);
    assert_eq!(Kept::open(&device.dirs).unwrap().doing, []);
    assert!(names(&device.dirs.config.join("addons-replaced")).is_empty());
}

#[test]
fn an_update_does_not_make_what_came_along_the_persons_own() {
    let device = device("update-brought");
    let folder = device.unity();
    let with = |version: &str| vec![shelved("One", "1", &[("Library", "1")]), shelved("Library", version, &[])];
    Shelf::new(&device, &folder, with("1.0")).add("One", None).unwrap();
    let shelf = Shelf::new(&device, &folder, with("1.1"));
    shelf.add("Library", None).unwrap();
    assert_eq!(shelf.there(), "(Library) One");
    // In the version that is there, it was the person who asked for it.
    shelf.add("Library", None).unwrap();
    assert_eq!(shelf.there(), "Library One");
    shelf.remove("One");
    assert_eq!(shelf.there(), "Library");
}

#[test]
fn only_what_came_for_an_add_on_goes_with_it() {
    let device = device("unrelated");
    let folder = device.unity();
    let all = vec![
        shelved("One", "1", &[("Library", "")]),
        shelved("Library", "1", &[("Deep", "")]),
        shelved("Deep", "1", &[]),
        shelved("Other", "1", &[]),
    ];
    let shelf = Shelf::new(&device, &folder, all);
    shelf.add("One", None).unwrap();
    shelf.add("Other", None).unwrap();
    mark_brought(&device.dirs, &folder.path, &[on_the_shelf("Other").to_string()], true);
    shelf.remove("One");
    assert_eq!(shelf.there(), "(Other)");
}

#[test]
fn it_is_said_where_things_are_kept_and_an_update_does_not_forget_it() {
    let device = device("said");
    let folder = device.unity();
    let with = |version: &str| vec![shelved("One", version, &[("Library", "1")]), shelved("Library", "1", &[])];
    let mut shelf = Shelf::new(&device, &folder, with("1"));
    let mod_of = |name: &str| folder.path.join(format!("BepInEx/plugins/a-{name}/mod.dll"));
    write(mod_of("One"), "theirs");
    let question = asked(shelf.add("One", None));
    shelf.add("One", Some(&question)).unwrap();
    let kept = |name: &str| {
        let all = installed(&device.dirs).unwrap();
        all.into_iter().find(|one| one.name == name).unwrap().replaced
    };
    let first = kept("One").unwrap();
    shelf.all = with("2");
    let said = shelf.add("One", None).unwrap();
    assert!(!said.contains("kept in"), "nothing was replaced this time: {said}");
    assert_eq!(kept("One").as_ref(), Some(&first));
    // What the person changed since is kept beside what was there first.
    write(mod_of("One"), "changed");
    shelf.all = with("3");
    let said = shelf.add("One", None).unwrap();
    assert!(said.contains(&format!("kept in {}", first.display())), "{said}");
    assert_eq!((kept("One").as_ref(), names(&first).len()), (Some(&first), 2));

    // When they go: every folder, and the settings that stay.
    write(mod_of("One"), "changed");
    write(mod_of("Library"), "changed");
    let mut all = Kept::open(&device.dirs).unwrap();
    let settings = "BepInEx/config/one.cfg";
    write(folder.path.join(settings), "changed");
    let put = Put { path: settings.into(), size: 1, sha256: String::new(), settings: true };
    all.installed.iter_mut().find(|one| one.name == "One").unwrap().files.push(put);
    all.save(&device.dirs).unwrap();
    let said = shelf.remove("One").unwrap();
    let kept = device.dirs.config.join("addons-replaced");
    assert_eq!(said.matches(&kept.display().to_string()).count(), 2, "{said}");
    assert!(said.contains("Settings that were changed since stay") && said.contains("one.cfg"), "{said}");
}

#[test]
fn the_copy_of_a_game_is_named_where_there_are_several() {
    let device = device("several");
    let folder = device.unity();
    let shelf = Shelf::new(&device, &folder, vec![shelved("One", "1", &[])]);
    let find = |id: &AppId, version: Option<&str>| shelf.find(id, version);
    let said = |only_one: bool| {
        let dirs = &device.dirs;
        let game = crate::community::IntoGame { http: &shelf, dirs, find: &find, folder: &folder, only_one };
        game.put_in(shelved("One", "1", &[]), None, &mut |_, _| true).unwrap().message
    };
    let path = folder.path.display().to_string();
    assert!(!said(true).contains(&path) && said(false).contains(&path));
}
