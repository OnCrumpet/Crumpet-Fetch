//! Whether a torrent holds an app another source lists, as Radarr and Sonarr decide
//! it for films and series: on evidence, never on a name alone.
//!
//! A torrent is a way to download files other people share, and anyone can name one
//! anything. Joined by its name alone, a torrent of 25 MB named like a 2 GB app (its
//! sounds, say) was offered as a source of that app. So a torrent joins an app only
//! where an id the indexer gives says it is that app, or where its name, read as a
//! release name (title, version, platform, year, who put it together), names the
//! app and one more fact agrees with the app's own listing: a size that could be it,
//! the year it came out, its maker's name, a platform it is made for. Otherwise it
//! is a search result of its own.

use crate::platform::Os;

/// A torrent's name read as a release name: "debian-12.8.0-amd64-netinst.iso",
/// "Sintel (2010) [Blender Foundation]".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    /// The words before its version, year, platform, brackets and build words,
    /// in small letters.
    pub title: Vec<String>,
    /// The same words as the name writes them ("SuperTuxKart", "0 A.D."): what a
    /// result made only of torrents is called.
    pub name: String,
    /// "2.1", "1.0.3", "Build 12345", where the name gives one.
    pub version: Option<String>,
    pub platform: Option<Os>,
    /// A year written as one: in brackets, or after the title.
    pub year: Option<u16>,
    /// Who put it together, after the last dash or in brackets ("Blender").
    pub group: Option<String>,
    /// What else it says of itself: "portable", "netinst", "deluxe".
    pub tags: Vec<String>,
}

/// Words that say how a copy was made or what it holds, not what it is.
const BUILD: &[&str] = &[
    "setup",
    "installer",
    "install",
    "portable",
    "x64",
    "x86",
    "x86_64",
    "amd64",
    "arm64",
    "64bit",
    "32bit",
    "final",
    "patch",
    "multilingual",
    "multi",
    "full",
    "iso",
    "appimage",
    "deb",
    "rpm",
    "flatpak",
    "snap",
    "proper",
    "update",
    "src",
    "source",
    "netinst",
];

/// Words that name an edition of the same app.
const EDITION: &[&str] = &[
    "edition",
    "deluxe",
    "ultimate",
    "complete",
    "goty",
    "definitive",
    "gold",
    "premium",
    "remastered",
    "collection",
    "enhanced",
    "directors",
    "cut",
    "anniversary",
];

/// Words that say what kind of program it is ("VLC media player" for VLC).
const KIND: &[&str] =
    &["media", "player", "browser", "editor", "studio", "app", "desktop", "client", "suite", "launcher"];

fn platform_of(word: &str) -> Option<Os> {
    Some(match word {
        "windows" | "win" | "win32" | "win64" | "pc" => Os::Windows,
        "linux" => Os::Linux,
        "mac" | "macos" | "osx" => Os::MacOs,
        "android" | "apk" => Os::Android,
        "ios" | "ipa" => Os::Ios,
        _ => return None,
    })
}

fn year_of(word: &str) -> Option<u16> {
    let year: u16 = word.parse().ok().filter(|_| word.len() == 4)?;
    (1970..=2100).contains(&year).then_some(year)
}

/// A version as release names write it: "v2.1", "2.1.0", "build12345", "b123".
fn version_of(word: &str) -> Option<String> {
    let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit() || c == '.');
    if let Some(rest) = word.strip_prefix('v').filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
        return digits(rest).then(|| rest.to_string());
    }
    if let Some(rest) = word.strip_prefix("build").filter(|rest| digits(rest)) {
        return Some(format!("Build {rest}"));
    }
    (word.contains('.') && digits(word) && word.starts_with(|c: char| c.is_ascii_digit())).then(|| word.to_string())
}

/// Read a torrent's name as a release name.
pub fn parse(name: &str) -> Release {
    let mut release = Release::default();
    let mut text = name.trim().to_string();
    // What is in brackets says how it was made, or its year: never its title.
    let mut bracketed = Vec::new();
    while let (Some(open), Some(close)) = (text.find(['(', '[', '{']), text.find([')', ']', '}'])) {
        if close <= open {
            break;
        }
        bracketed.push(text[open + 1..close].to_string());
        text.replace_range(open..=close, " ");
    }
    // Who put it together, after the last dash, written as one word: "-Blender".
    if let Some(at) = text.rfind('-') {
        let after = text[at + 1..].trim();
        let word = !after.is_empty() && after.len() <= 16 && after.chars().all(|c| c.is_ascii_alphanumeric());
        if word && version_of(&after.to_lowercase()).is_none() && year_of(after).is_none() {
            release.group = Some(after.to_string());
            text.truncate(at);
        }
    }
    for inside in &bracketed {
        for word in inside.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let lower = word.to_lowercase();
            if let Some(year) = year_of(&lower) {
                release.year.get_or_insert(year);
            } else if let Some(os) = platform_of(&lower) {
                release.platform.get_or_insert(os);
            } else if release.group.is_none() && !BUILD.contains(&lower.as_str()) {
                release.group = Some(word.to_string());
            } else {
                release.tags.push(lower);
            }
        }
    }
    // Dots and underscores stand for spaces; a dot between digits is a version's.
    let words = split_words(&text);
    let mut titled = true;
    for word in words {
        let lower = word.to_lowercase();
        if let Some(version) = version_of(&lower) {
            release.version.get_or_insert(version);
            titled = false;
        } else if let Some(os) = platform_of(&lower) {
            release.platform.get_or_insert(os);
            titled = false;
        } else if BUILD.contains(&lower.as_str()) || EDITION.contains(&lower.as_str()) {
            release.tags.push(lower);
            titled = false;
        } else if titled {
            release.title.push(lower);
            if !release.name.is_empty() {
                release.name.push(' ');
            }
            release.name.push_str(&word);
        } else if let Some(year) = year_of(&lower) {
            release.year.get_or_insert(year);
        } else {
            release.tags.push(lower);
        }
    }
    // A year last in the title is the year it came out, unless it is all of it
    // ("1917") or the title needs it ("Doom 2016": kept, and a match on the name
    // without it is tried too, see `names_it`).
    release
}

fn split_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, c) in chars.iter().enumerate() {
        let between_digits =
            *c == '.' && i > 0 && chars[i - 1].is_ascii_digit() && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if c.is_alphanumeric() || between_digits {
            word.push(*c);
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// What an app's own listing says of it, for a torrent that might hold it.
#[derive(Debug, Clone, Default)]
pub struct Listed {
    /// Its names, as the store and its id write them.
    pub names: Vec<String>,
    /// Who made and published it.
    pub makers: Vec<String>,
    /// The room it takes, as its store says (download or installed), in bytes.
    pub size: Option<u64>,
    pub year: Option<u16>,
    /// The systems it is made for, where the store says.
    pub systems: Vec<Os>,
    /// Its Steam app number, where it is a Steam game.
    pub steam_app: Option<String>,
}

/// The torrent, as its indexer gave it.
#[derive(Debug, Clone, Default)]
pub struct Offered {
    pub name: String,
    /// All its files together, in bytes, where known.
    pub size: Option<u64>,
    /// A Steam app number the indexer gave for it (a Torznab attribute).
    pub steam_app: Option<String>,
}

/// Why a torrent was joined to an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// The indexer gave the app's own id.
    Id,
    /// Its name names the app, and so does this.
    Size,
    Year,
    Maker,
    Platform,
}

/// Does the release name the app: its title is one of the app's names, with at most
/// words that say what kind of program it is after it?
fn names_it(release: &Release, listed: &Listed) -> bool {
    let names: Vec<String> = listed.names.iter().map(|n| squash(n)).filter(|n| n.chars().count() >= 3).collect();
    let words = &release.title;
    // (The words after it may also be its maker's: "0 A.D. - Wildfire Games".)
    let makers: Vec<String> = listed.makers.iter().flat_map(|m| m.split_whitespace()).map(squash).collect();
    (1..=words.len()).any(|k| {
        let rest = &words[k..];
        let rest_ok =
            rest.iter().all(|w| KIND.contains(&w.as_str()) || year_of(w).is_some() || makers.contains(&squash(w)));
        rest_ok && names.contains(&squash(&words[..k].join(" ")))
    })
}

/// Could a torrent of this size be the app? Packed, it is smaller than what it
/// installs, but not by much more than three quarters, and not much larger. 25 MB
/// against a 2 GB app is not it. [Bounds chosen, not measured.]
fn plausible(torrent: u64, store: u64) -> bool {
    torrent >= store / 4 && torrent <= store.saturating_mul(3)
}

/// Does this torrent hold this app, and on what evidence? `None`: it is not joined,
/// and is a search result of its own.
pub fn joins(listed: &Listed, offered: &Offered) -> Option<Evidence> {
    if let (Some(theirs), Some(ours)) = (&offered.steam_app, &listed.steam_app) {
        return (theirs.trim() == ours.trim()).then_some(Evidence::Id);
    }
    let release = parse(&offered.name);
    if !names_it(&release, listed) {
        return None;
    }
    // A fact that disagrees outweighs one that agrees: a 25 MB torrent of a large
    // app, or one of another year, is something else of the same name.
    if let (Some(torrent), Some(store)) = (offered.size, listed.size) {
        if torrent > 0 && store > 0 && !plausible(torrent, store) {
            return None;
        }
    }
    if let (Some(theirs), Some(ours)) = (release.year, listed.year) {
        if theirs != ours {
            return None;
        }
    }
    if let (Some(os), false) = (release.platform, listed.systems.is_empty()) {
        if !listed.systems.contains(&os) {
            return None;
        }
    }
    if let (Some(torrent), Some(store)) = (offered.size, listed.size) {
        if torrent > 0 && store > 0 {
            return Some(Evidence::Size);
        }
    }
    if release.year.is_some() && listed.year.is_some() {
        return Some(Evidence::Year);
    }
    let said = squash(&offered.name);
    if listed.makers.iter().map(|m| squash(m)).any(|maker| maker.chars().count() >= 3 && said.contains(&maker)) {
        return Some(Evidence::Maker);
    }
    if release.platform.is_some_and(|os| listed.systems.contains(&os)) {
        return Some(Evidence::Platform);
    }
    None
}

/// How likely a torrent is to work here, to order them by (more is likelier; between
/// two alike, the one more people share comes first): made for this system; then a
/// Windows build where this is Linux (it runs through Proton); then one that names no
/// system; then one for another system.
pub fn likelihood(name: &str, here: Os) -> u8 {
    match parse(name).platform {
        Some(os) if os == here => 4,
        Some(Os::Windows) if here == Os::Linux => 3,
        None => 2,
        Some(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    /// SuperTuxKart, as an app's listing has it (free software, shared by torrent too).
    fn kart(size: u64, year: u16) -> Listed {
        Listed {
            names: vec!["SuperTuxKart".to_string()],
            makers: vec!["SuperTuxKart Team".to_string()],
            size: Some(size),
            year: Some(year),
            systems: vec![Os::Linux, Os::Windows],
            steam_app: None,
        }
    }

    #[test]
    fn release_names_are_read_into_their_parts() {
        let r = parse("debian-12.8.0-amd64-netinst.iso");
        assert_eq!(r.title, ["debian"]);
        assert_eq!(r.version.as_deref(), Some("12.8.0"));
        let r = parse("Sintel (2010) [Blender Foundation]");
        assert_eq!(r.title, ["sintel"]);
        assert_eq!(r.name, "Sintel");
        assert_eq!(r.year, Some(2010));
        assert_eq!(r.group.as_deref(), Some("Blender"));
        let r = parse("VLC media player 3.0.21 Windows x64");
        assert_eq!(r.title, ["vlc", "media", "player"]);
        assert_eq!(r.version.as_deref(), Some("3.0.21"));
        assert_eq!(r.platform, Some(Os::Windows));
    }

    /// A 25 MB torrent named after an app of 700 MB is something else of that name (its
    /// music, say), and is not offered as the app.
    #[test]
    fn a_torrent_far_too_small_for_the_app_is_not_it() {
        let offered = Offered { name: "SuperTuxKart".into(), size: Some(25 * MB), steam_app: None };
        assert_eq!(joins(&kart(700 * MB, 2024), &offered), None);
    }

    #[test]
    fn a_torrent_named_for_the_app_and_of_its_size_is_it() {
        let offered = Offered { name: "SuperTuxKart 1.4 [Linux]".into(), size: Some(650 * MB), steam_app: None };
        assert_eq!(joins(&kart(700 * MB, 2024), &offered), Some(Evidence::Size));
        // Its maker named, where no size is known.
        let listed = Listed {
            names: vec!["0 A.D.".into()],
            makers: vec!["Wildfire Games".into()],
            systems: vec![Os::Linux],
            ..Listed::default()
        };
        let offered = Offered { name: "0 A.D. - Wildfire Games [Linux]".into(), size: None, steam_app: None };
        assert_eq!(joins(&listed, &offered), Some(Evidence::Maker));
    }

    #[test]
    fn a_torrent_of_another_year_is_another_thing() {
        let offered = Offered { name: "SuperTuxKart (2007)".into(), size: None, steam_app: None };
        assert_eq!(joins(&kart(700 * MB, 2024), &offered), None);
    }

    /// The name alone is never enough.
    #[test]
    fn a_name_alone_joins_nothing() {
        let listed = Listed { names: vec!["SuperTuxKart".into()], ..Listed::default() };
        let offered = Offered { name: "SuperTuxKart".into(), size: None, steam_app: None };
        assert_eq!(joins(&listed, &offered), None);
    }

    /// (Ids made up for the test.)
    #[test]
    fn an_id_from_the_indexer_decides() {
        let listed = Listed { steam_app: Some("100".into()), ..kart(700 * MB, 2024) };
        let same = Offered { name: "anything".into(), size: None, steam_app: Some("100".into()) };
        assert_eq!(joins(&listed, &same), Some(Evidence::Id));
        let other = Offered { name: "SuperTuxKart".into(), size: Some(650 * MB), steam_app: Some("42".into()) };
        assert_eq!(joins(&listed, &other), None);
    }

    #[test]
    fn a_torrent_for_another_system_is_not_offered_as_this_one() {
        let offered = Offered { name: "SuperTuxKart 1.4 macOS".into(), size: Some(650 * MB), steam_app: None };
        assert_eq!(joins(&kart(700 * MB, 2024), &offered), None);
        assert!(likelihood("SuperTuxKart 1.4 Linux", Os::Linux) > likelihood("SuperTuxKart 1.4 Windows", Os::Linux));
        assert!(likelihood("SuperTuxKart 1.4 Windows", Os::Linux) > likelihood("SuperTuxKart 1.4 macOS", Os::Linux));
    }
}
