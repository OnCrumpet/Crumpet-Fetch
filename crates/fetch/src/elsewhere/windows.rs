//! The launchers of single makers, and the smaller ones: Battle.net, the EA app, Ubisoft
//! Connect, Rockstar's, Riot's, Amazon Games, Legacy Games, and what Microsoft's own app
//! installed. All on Windows, and Battle.net on a Mac as well.
//!
//! They keep their games in the list of what Windows can uninstall, in keys of the registry
//! of their own, or in a file. Where, was read in Playnite and its extensions (MIT) and in
//! Lutris (GPL-3.0) on 2026-12-29; none of their code is here.
//!
//! The Humble App is missing: the one file that lists its games also holds a key of the
//! person's account.
//!
//! \[None of these was read on a real Windows or Mac.\]

use super::*;
use registry::Section;

pub(super) fn find(finder: &mut Finder) {
    if finder.places.os == Os::MacOs {
        battle_net(finder, None);
    }
    if finder.places.os != Os::Windows {
        return;
    }
    let listed_there = [Launcher::BattleNet, Launcher::Ea, Launcher::Rockstar, Launcher::Riot];
    let programs: Vec<Section> = UNINSTALL.iter().flat_map(|key| finder.registry(&listed_there, key)).collect();
    let battle_net_is = programs.iter().find(|one| one.get("UninstallString").contains("-uid=battle.net")); // (not shown)
    let program = battle_net_is.and_then(|one| whole_path(one.get("InstallLocation"))); // (not shown)
    battle_net(finder, program.map(|folder| folder.join("Battle.net.exe"))); // (not shown)
    ea(finder, &programs);
    ubisoft(finder, &programs);
    rockstar(finder, &programs);
    riot(finder, &programs);
    amazon(finder);
    legacy(finder);
    xbox(finder);
}

const UNINSTALL: [&str; 3] = [
    "HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
    "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",              // (not shown)
    "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",               // (not shown)
];

/// The id Crumpet has for a maker's game by the number or word its launcher knows it by,
/// and what it is called; else one of this module's own.
fn made_by(finder: &Finder, list: &str, launcher: Launcher, code: &str) -> (AppId, Option<String>) {
    let games = finder.places.launchers.iter().filter(|one| one.id == list).flat_map(|one| &one.games);
    match games.into_iter().find(|game| !code.is_empty() && game.code == code) {
        Some(game) => (AppId::new(SourceKind::Launchers, format!("{list}/{}", game.id)), Some(game.name.clone())),
        None => (id_at(launcher, false, code), None),
    }
}

/// What Battle.net calls a game it installed, and what it is asked for it by. One that is
/// not here is not shown: nothing on the device says what it is called.
const BATTLE_NET: [(&str, &str, &str); 32] = [
    ("wow", "WoW", "World of Warcraft"),              // (not shown)
    ("diablo3", "D3", "Diablo III"),                  // (not shown)
    ("s2", "S2", "StarCraft II"),                     // (not shown)
    ("s1", "S1", "StarCraft"),                        // (not shown)
    ("hs_beta", "WTCG", "Hearthstone"),               // (not shown)
    ("heroes", "Hero", "Heroes of the Storm"),        // (not shown)
    ("prometheus", "Pro", "Overwatch"),               // (not shown)
    ("viper", "VIPR", "Call of Duty: Black Ops 4"),   // (not shown)
    ("odin", "ODIN", "Call of Duty: Modern Warfare"), // (not shown)
    ("w3", "W3", "Warcraft III: Reforged"),           // (not shown)
    ("lazarus", "LAZR", "Call of Duty: Modern Warfare 2 Campaign Remastered"), // (not shown)
    ("zeus", "ZEUS", "Call of Duty: Black Ops Cold War"), // (not shown)
    ("wlby", "WLBY", "Crash Bandicoot 4: It's About Time"), // (not shown)
    ("osi", "OSI", "Diablo II: Resurrected"),         // (not shown)
    ("rtro", "RTRO", "Blizzard Arcade Collection"),   // (not shown)
    ("fore", "FORE", "Call of Duty: Vanguard"),       // (not shown)
    ("anbs", "ANBS", "Diablo Immortal"),              // (not shown)
    ("auks", "AUKS", "Call of Duty"),                 // (not shown)
    ("fenris", "Fen", "Diablo IV"),                   // (not shown)
    ("fen", "Fen", "Diablo IV"),                      // (not shown)
    ("w1r", "W1R", "Warcraft: Remastered"),           // (not shown)
    ("w2r", "W2R", "Warcraft II: Remastered"),        // (not shown)
    ("aris", "ARIS", "Doom: The Dark Ages"),          // (not shown)
    ("scorpio", "SCOR", "Sea of Thieves"),            // (not shown)
    ("arkansas", "ARK", "The Outer Worlds 2"),        // (not shown)
    ("libra", "LBRA", "Tony Hawk's Pro Skater 3 + 4"), // (not shown)
    ("pinta", "PNTA", "Call of Duty: Modern Warfare III"), // (not shown)
    ("aqua", "AQUA", "Avowed"),                       // (not shown)
    ("d1", "D1", "Diablo"),                           // (not shown)
    ("w1", "W1", "Warcraft: Orcs & Humans"),          // (not shown)
    ("w2", "W2", "Warcraft II: Battle.net Edition"),  // (not shown)
    ("gryphon", "GRY", "Warcraft Rumble"),            // (not shown)
];

/// Battle.net's own list of what it installed (`product.db`), which is the same on Windows
/// and a Mac.
fn battle_net(finder: &mut Finder, program: Option<PathBuf>) {
    let list = finder.places.shared.join("Battle.net/Agent/product.db"); // (not shown)
    let Some(bytes) = finder.read(Launcher::BattleNet, &list) else { return };
    for install in parts(&bytes, 1).take(MOST_ENTRIES) {
        let uid = text(install, 1).to_lowercase();
        let folder = parts(install, 3).next().map(|settings| text(settings, 1)).unwrap_or_default();
        let Some((_, code, name)) = BATTLE_NET.iter().find(|(said, ..)| *said == uid) else { continue };
        let Some(folder) = whole_path(&folder) else { continue };
        let (id, listed) = made_by(finder, "battle-net", Launcher::BattleNet, code);
        let ask = Ask::Words(vec![format!("--exec=launch {code}")]); // (not shown)
        let through =
            Through { program: program.clone(), folder: Some(folder), ..Through::new(Launcher::BattleNet, ask) };
        finder.add(id, listed.as_deref().unwrap_or(name), through);
    }
}

/// The parts with this number in a message of Protocol Buffers. What breaks off in the
/// middle ends there.
fn parts(bytes: &[u8], wanted: u64) -> impl Iterator<Item = &[u8]> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        fn number(rest: &mut &[u8]) -> Option<u64> {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let (byte, more) = rest.split_first()?;
                *rest = more;
                value |= u64::from(byte & 0x7f) << shift;
                if byte & 0x80 == 0 {
                    return Some(value);
                }
            }
            None
        }
        loop {
            let key = number(&mut rest)?;
            let long = match key & 7 {
                0 => {
                    number(&mut rest)?;
                    continue;
                }
                1 => 8,
                2 => usize::try_from(number(&mut rest)?).ok()?,
                5 => 4,
                _ => return None,
            };
            let part = rest.get(..long)?;
            rest = &rest[long..];
            if key == wanted << 3 | 2 {
                return Some(part);
            }
        }
    })
}

fn text(message: &[u8], number: u64) -> String {
    parts(message, number).next().map(|text| String::from_utf8_lossy(text).into_owned()).unwrap_or_default()
}

/// What stands in the first `<name …>…</name>` of an XML file, with the few signs it writes
/// in another way put back. (The two files read here are small and plain.)
fn in_tag(xml: &str, name: &str) -> Option<String> {
    // (`<contentIDs>` begins as `<contentID>` does.)
    let mut marks = xml.split('<').filter_map(|mark| mark.strip_prefix(name));
    let mark = marks.find(|mark| mark.starts_with(['>', ' ', '\t', '\r', '\n']))?;
    Some(unmarked(mark.split_once('>')?.1.trim()))
}

/// The value of an attribute of the first `<name …>`.
fn in_mark(xml: &str, name: &str, attribute: &str) -> Option<String> {
    let mut marks = xml.split('<').filter_map(|mark| mark.strip_prefix(name));
    let mark = marks.find(|mark| mark.starts_with(char::is_whitespace))?.split('>').next()?;
    let (_, rest) = mark.split_once(&format!("{attribute}=\""))?;
    Some(unmarked(rest.split('"').next()?))
}

fn unmarked(said: &str) -> String {
    let said = said.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    said.replace("&amp;", "&")
}

/// Each game of EA's has a note with it that says what it is called and by what number it
/// is asked for. It is a part of the game, and there as well where Steam or Epic installed
/// it. So what uninstalls the game has to be EA's too:
/// `C:\Program Files\Common Files\EAInstaller\<game>\Cleanup.exe`, or a program beside the
/// note. (Steam's own entries, `Steam App <number>`, name Steam there.)
fn ea(finder: &mut Finder, programs: &[Section]) {
    for program in programs {
        let uninstall = program.get("UninstallString").to_lowercase(); // (not shown)
        let by_ea = ["eainstaller", "__installer"].iter().any(|part| uninstall.contains(part));
        if !by_ea || program.name().starts_with("Steam App ") {
            continue;
        }
        let Some(folder) = whole_path(program.get("InstallLocation")) else { continue }; // (not shown)
        let note = folder.join("__Installer/installerdata.xml");
        // (Asked first: a folder of another program's that may not be looked into is no game of
        // EA's that is missing.)
        if !note.is_file() {
            continue;
        }
        let Some(bytes) = finder.read(Launcher::Ea, &note) else { continue };
        let xml = String::from_utf8_lossy(&bytes);
        let Some(id) = in_tag(&xml, "contentID").filter(|id| plain_word(id)) else { continue }; // (not shown)
        let name = match program.get("DisplayName") {
            "" => in_tag(&xml, "gameTitle").unwrap_or_default(), // (not shown)
            name => name.to_string(),
        };
        let ask = Ask::Address(format!("origin2://game/launch?offerIds={id}")); // (not shown)
        let through = Through { folder: Some(folder), ..Through::new(Launcher::Ea, ask) };
        finder.add(id_at(Launcher::Ea, false, &id), &name, through);
    }
}

fn ubisoft(finder: &mut Finder, programs: &[Section]) {
    let keys = [
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs", // (not shown)
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\Ubisoft\\Launcher\\Installs",              // (not shown)
    ];
    let installs: Vec<Section> = keys.iter().flat_map(|key| finder.registry(&[Launcher::Ubisoft], key)).collect();
    for install in installs {
        let number = install.name();
        let Some(folder) = whole_path(install.get("InstallDir")) else { continue }; // (not shown)
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let entry = format!("Uplay Install {number}"); // (not shown)
        let said = programs.iter().find(|one| one.name() == entry).map(|one| one.get("DisplayName"));
        let (id, listed) = made_by(finder, "ubisoft-connect", Launcher::Ubisoft, number);
        let name = said.filter(|name| !name.is_empty()).map(str::to_string).or(listed);
        let name = name.unwrap_or_else(|| folder_name(&folder));
        let ask = Ask::Address(format!("uplay://launch/{number}")); // (not shown)
        finder.add(id, &name, Through { folder: Some(folder), ..Through::new(Launcher::Ubisoft, ask) });
    }
}

fn rockstar(finder: &mut Finder, programs: &[Section]) {
    let launcher = programs.iter().find(|one| one.get("DisplayName") == "Rockstar Games Launcher"); // (not shown)
    let Some(launcher) = launcher.and_then(|one| whole_path(one.get("InstallLocation"))) else { return }; // (not shown)
    for program in programs {
        let uninstall = program.get("UninstallString"); // (not shown)
        let Some((asked, id)) = uninstall.rsplit_once("-uninstall=") else { continue };
        let Some(folder) = whole_path(program.get("InstallLocation")) else { continue }; // (not shown)
        let theirs = asked.contains("Rockstar Games"); // (not shown)
        if !theirs || !plain_word(id.trim()) {
            continue;
        }
        let through = Through {
            program: Some(launcher.join("Launcher.exe")), // (not shown)
            folder: Some(folder.clone()),
            ..Through::new(
                Launcher::Rockstar,
                Ask::Words(vec!["-launchTitleInFolder".to_string(), folder.display().to_string()]), // (not shown)
            )
        };
        finder.add(id_at(Launcher::Rockstar, false, id.trim()), program.get("DisplayName"), through);
        // (not shown)
    }
}

fn riot(finder: &mut Finder, programs: &[Section]) {
    for program in programs {
        let uninstall = program.get("UninstallString"); // (not shown)
        let after = |word: &str| {
            let word = uninstall.split_once(word)?.1.split_whitespace().next()?;
            plain_word(word).then(|| word.to_string())
        };
        let (Some(product), Some(line)) = (after("--uninstall-product="), after("--uninstall-patchline=")) else {
            continue;
        };
        // (The client itself is there in the same way.)
        let client = uninstall.strip_prefix('"').and_then(|rest| rest.split('"').next()).and_then(whole_path);
        let Some(client) = client.filter(|_| product != "riot_client") else { continue };
        let words = vec![format!("--launch-product={product}"), format!("--launch-patchline={line}")];
        let through = Through {
            program: Some(client),
            folder: whole_path(program.get("InstallLocation")), // (not shown)
            ..Through::new(Launcher::Riot, Ask::Words(words))
        };
        finder.add(id_at(Launcher::Riot, false, &format!("{product}.{line}")), program.get("DisplayName"), through);
        // (not shown)
    }
}

fn amazon(finder: &mut Finder) {
    let list = finder.places.local.join("Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite"); // (not shown)
    let Some(db) = finder.read(Launcher::Amazon, &list) else { return };
    let Some(games) = crate::sqlite::table(&db, "DbSet") else {
        // (not shown)
        finder.unread(Launcher::Amazon, &list);
        return;
    };
    for row in games.rows.iter().take(MOST_ENTRIES) {
        let (id, folder) = (games.get(row, "Id").text(), games.get(row, "InstallDirectory").text()); // (not shown)
        let Some(folder) = whole_path(folder) else { continue };
        if games.get(row, "Installed").number() != 1.0 || !plain_word(id) {
            continue;
        }
        let ask = Ask::Address(format!("amazon-games://play/{id}")); // (not shown)
        let through = Through { folder: Some(folder), ..Through::new(Launcher::Amazon, ask) };
        finder.add(heroic::amazon_id(id), games.get(row, "ProductTitle").text(), through);
        // (not shown)
    }
}

/// Legacy Games' launcher has no way to be asked for a game. It writes down which file of
/// the game is the one to start, and its own shortcuts start that.
fn legacy(finder: &mut Finder) {
    for game in finder.registry(&[Launcher::LegacyGames], "HKEY_CURRENT_USER\\Software\\Legacy Games") {
        // (not shown)
        let (id, file) = (game.get("InstallerUUID"), game.get("GameExe")); // (not shown)
        let Some(folder) = whole_path(game.get("InstDir")) else { continue }; // (not shown)
        let Some(program) = inside(&folder, file).filter(|_| plain_word(id)) else { continue };
        let name = match game.get("ProductName") {
            "" => game.name(),
            name => name,
        };
        let through = Through {
            program: Some(program),
            folder: Some(folder),
            ..Through::new(Launcher::LegacyGames, Ask::Words(Vec::new()))
        };
        finder.add(id_at(Launcher::LegacyGames, false, id), name, through);
    }
}

/// What the Xbox app and the Microsoft Store installed as games: Windows has a key for
/// each, which says where it is, and a file there says what it is.
fn xbox(finder: &mut Finder) {
    let key = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\GamingServices\\PackageRepository\\Root"; // (not shown)
    for game in finder.registry(&[Launcher::Xbox], key) {
        let folder = game.get("Root").trim_start_matches(r"\\?\"); // (not shown)
        let Some(folder) = whole_path(folder) else { continue };
        let Some(bytes) = finder.read(Launcher::Xbox, &folder.join("MicrosoftGame.config")) else { continue }; // (not shown)
        let xml = String::from_utf8_lossy(&bytes);
        // `Maker.Tidewater_1.0.2.0_x64__8wekyb3d8bbwe`: Windows starts it by the first and
        // the last part, and the name of the program in it.
        let package = game.get("Package"); // (not shown)
        let (Some(name), Some((_, maker))) = (package.split('_').next(), package.rsplit_once('_')) else { continue };
        let program = in_mark(&xml, "Executable", "Id").unwrap_or_else(|| "Game".to_string()); // (not shown)
        if ![name, maker, &program].into_iter().all(plain_word) {
            continue;
        }
        let called = in_mark(&xml, "ShellVisuals", "DefaultDisplayName").unwrap_or_default(); // (not shown)
                                                                                              // (A name that is kept in another file is written as where to find it.)
        let called = if called.is_empty() || called.starts_with("ms-resource") {
            folder.parent().map(folder_name).unwrap_or_default()
        } else {
            called
        };
        let store = in_tag(&xml, "StoreId").filter(|id| crate::model::valid_key(SourceKind::MicrosoftStore, id)); // (not shown)
        let id = match store {
            Some(id) => AppId::new(SourceKind::MicrosoftStore, id),
            None => id_at(Launcher::Xbox, false, &format!("{name}_{maker}")),
        };
        let ask = Ask::Words(vec![format!("shell:AppsFolder\\{name}_{maker}!{program}")]); // (not shown)
        let through = Through {
            program: Some(finder.places.windows.join("explorer.exe")),
            folder: Some(folder),
            ..Through::new(Launcher::Xbox, ask)
        };
        finder.add(id, &called, through);
    }
}
