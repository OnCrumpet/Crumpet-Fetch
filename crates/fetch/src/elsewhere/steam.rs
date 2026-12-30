//! The games the person added to Steam themselves ("Add a Non-Steam Game"), from the file
//! Steam keeps them in (`shortcuts.vdf`). What Steam itself installed is
//! [`crate::source::steam::installed_games`].

use super::*;

const STEAM: Launcher = Launcher::Steam;

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    let sandbox = places.sandbox(STEAM);
    let mut seen = std::collections::HashSet::new();
    let mut accounts: Vec<(std::time::SystemTime, PathBuf, bool)> = Vec::new();
    for root in &places.steam_roots {
        // (`~/.steam/steam` leads to the same folder as `~/.local/share/Steam`.)
        if !std::fs::canonicalize(root).is_ok_and(|real| seen.insert(real)) {
            continue;
        }
        for account in folders_in(&root.join("userdata")) {
            let config = account.join("config"); // (not shown)
                                                 // The account that used Steam last wrote its own settings last. (Only when they
                                                 // were written is asked here.)
            let used = ["localconfig.vdf", "shortcuts.vdf"] // (not shown)
                .iter()
                .find_map(|file| std::fs::metadata(config.join(file)).ok()?.modified().ok());
            if let Some(used) = used {
                accounts.push((used, account, root.starts_with(&sandbox)));
            }
        }
    }
    let wanted = places.steamid.as_deref().and_then(folder_of);
    if let Some(wanted) = &wanted {
        accounts.retain(|(_, account, _)| account.file_name().is_some_and(|name| name.to_string_lossy() == *wanted));
    }
    accounts.sort();
    let Some((_, account, flatpak)) = accounts.pop() else { return };
    let config = account.join("config"); // (not shown)
    let Some(bytes) = finder.read(STEAM, &config.join("shortcuts.vdf")) else { return };
    let Some(shortcuts) = shortcuts(&bytes) else {
        finder.unread(STEAM, &config.join("shortcuts.vdf"));
        return;
    };
    for shortcut in shortcuts {
        one(finder, &config, flatpak, &shortcut);
    }
}

fn one(finder: &mut Finder, config: &Path, flatpak: bool, shortcut: &Shortcut) {
    // A shortcut another launcher made to a game of its own: that is listed with it.
    const OTHERS: [&str; 10] = [
        "heroic://", // (not shown)
        "lutris:",
        "bottles:",
        "bottles-cli",
        "itch://",                   // (not shown)
        "com.epicgames.launcher://", // (not shown)
        "goggalaxy://",              // (not shown)
        "uplay://",                  // (not shown)
        "origin2://",                // (not shown)
        "amazon-games://",           // (not shown)
    ];
    let runs = format!("{} {}", shortcut.exe, shortcut.options);
    if shortcut.hidden || OTHERS.iter().any(|other| runs.contains(other)) {
        return;
    }
    let program = whole_path(first_word(&shortcut.exe));
    let own = program.as_ref().is_some_and(|program| finder.places.own.iter().any(|own| program.starts_with(own)));
    if own || program.as_ref().is_some_and(|program| !program.exists()) {
        return;
    }
    let id = match shortcut.id {
        // Steam did not write it down before 2022: it is made of what the shortcut says.
        0 => {
            let mut sum = flate2::Crc::new();
            sum.update(shortcut.exe.as_bytes());
            sum.update(shortcut.name.as_bytes());
            sum.sum() | 0x8000_0000
        }
        id => id,
    };
    // (Steam starts a shortcut by this number, and a game of its own by the plain one.)
    let address = format!("steam://rungameid/{}", (u64::from(id) << 32) | 0x0200_0000); // (not shown)
    let through = Through { flatpak, folder: program, own_name: true, ..Through::new(STEAM, Ask::Address(address)) };
    let picture_of = |end: &str| {
        let files = ["png", "jpg", "jpeg", "webp"].map(|kind| config.join("grid").join(format!("{id}{end}.{kind}")));
        files.into_iter().map(|file| picture(Some(file))).find(|path| !path.is_empty()).unwrap_or_default()
    };
    let (cover, icon) = (picture_of("p"), picture(whole_path(first_word(&shortcut.icon))));
    if let Some(copy) = finder.add(id_at(STEAM, false, &id.to_string()), &shortcut.name, through) {
        (copy.cover, copy.icon, copy.last) = (cover, icon, shortcut.last);
    }
}

/// The folder Steam keeps an account's own files in: the lower half of its long number.
fn folder_of(steamid: &str) -> Option<String> {
    let long: u64 = steamid.parse().ok()?;
    (long > 0xFFFF_FFFF).then(|| (long & 0xFFFF_FFFF).to_string())
}

/// What a shortcut starts, without its quotes.
fn first_word(said: &str) -> &str {
    let said = said.trim();
    said.strip_prefix('"').map_or(said, |rest| rest.split('"').next().unwrap_or(rest))
}

#[derive(Debug, Default)]
struct Shortcut {
    id: u32,
    name: String,
    exe: String,
    icon: String,
    options: String,
    hidden: bool,
    last: u64,
}

/// The shortcuts in Steam's file: a map of maps, each entry a byte for its kind (0 a map,
/// 1 a text, 2 a number of four bytes, 8 the end of a map), its name, and its value.
/// `None` where it is something else, or ends in the middle.
fn shortcuts(bytes: &[u8]) -> Option<Vec<Shortcut>> {
    fn text<'a>(bytes: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
        let rest = bytes.get(*at..)?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        *at += end + 1;
        Some(&rest[..end])
    }
    let mut found: Vec<Shortcut> = Vec::new();
    let (mut at, mut deep) = (0, 0usize);
    // (Never made up at all: Steam writes nothing, or an empty map.)
    while at < bytes.len() {
        let kind = bytes[at];
        at += 1;
        if kind == 8 {
            // (The last one ends the file itself.)
            match deep {
                0 => return Some(found),
                _ => deep -= 1,
            }
            continue;
        }
        let name = String::from_utf8_lossy(text(bytes, &mut at)?).to_lowercase();
        // One shortcut is a map in the map that is the whole file.
        let shortcut = found.last_mut().filter(|_| deep == 2);
        match kind {
            0 => {
                if deep == 1 && found.len() < MOST_ENTRIES {
                    found.push(Shortcut::default());
                }
                deep += 1;
            }
            1 => {
                let value = String::from_utf8_lossy(text(bytes, &mut at)?).into_owned();
                let Some(shortcut) = shortcut else { continue };
                match name.as_str() {
                    "appname" => shortcut.name = value,
                    "exe" => shortcut.exe = value,
                    "icon" => shortcut.icon = value,
                    "launchoptions" => shortcut.options = value,
                    _ => {}
                }
            }
            2 => {
                let value = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?);
                at += 4;
                let Some(shortcut) = shortcut else { continue };
                match name.as_str() {
                    "appid" => shortcut.id = value,
                    "ishidden" => shortcut.hidden = value != 0,
                    "lastplaytime" => shortcut.last = u64::from(value),
                    _ => {}
                }
            }
            _ => return None,
        }
    }
    (deep == 0).then_some(found)
}
