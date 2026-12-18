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
//!
//! [Since 0.10.1 nothing joins a torrent to an app by this reading: a size that
//! could fit turned out to be no evidence that an app's maker offers it this way,
//! and only a maker's own torrent is a source of an app (see `merge::same_app`).
//! The reading is kept for what it still does: naming a result made of torrents,
//! and saying what system one is for.]

use crate::platform::{Arch, Os};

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
    /// The processor it is built for, where the name says ("x86_64", "win64", "arm64").
    pub arch: Option<Arch>,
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
        "linux" | "linux64" | "linux32" => Os::Linux,
        "mac" | "macos" | "osx" => Os::MacOs,
        "android" | "apk" => Os::Android,
        "ios" | "ipa" => Os::Ios,
        _ => return None,
    })
}

fn arch_of(word: &str) -> Option<Arch> {
    Some(match word {
        "x86_64" | "amd64" | "x64" | "win64" | "64bit" | "linux64" => Arch::X86_64,
        "aarch64" | "arm64" | "armv8" => Arch::Aarch64,
        "i386" | "i686" | "x86" | "win32" | "32bit" | "linux32" => Arch::X86,
        "armhf" | "armv7" | "armv7l" | "arm32" => Arch::Arm32,
        "riscv64" => Arch::Riscv64,
        _ => return None,
    })
}

/// A word that marks a version as not final: "rc1", "beta2", "alpha".
fn prerelease(word: &str) -> bool {
    ["rc", "beta", "alpha", "pre", "preview"]
        .iter()
        .any(|start| word.strip_prefix(start).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit())))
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
    // ("x86_64" is one word, though an underscore elsewhere stands for a space.)
    let mut text = name.trim().replace("x86_64", "amd64").replace("X86_64", "amd64");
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
        let word =
            !after.is_empty() && after.len() <= 16 && after.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let lower = after.to_lowercase();
        // ("-win64" is the system it is for, "-rc1" part of its version: no group.)
        let says_what = platform_of(&lower).is_some()
            || arch_of(&lower).is_some()
            || prerelease(&lower)
            || BUILD.contains(&lower.as_str());
        if word && !says_what && version_of(&lower).is_none() && year_of(after).is_none() {
            release.group = Some(after.to_string());
            text.truncate(at);
        }
    }
    for inside in &bracketed {
        for word in inside.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let lower = word.to_lowercase();
            if let Some(arch) = arch_of(&lower) {
                release.arch.get_or_insert(arch);
            }
            if let Some(year) = year_of(&lower) {
                release.year.get_or_insert(year);
            } else if let Some(os) = platform_of(&lower) {
                release.platform.get_or_insert(os);
            } else if release.group.is_none() && !BUILD.contains(&lower.as_str()) && arch_of(&lower).is_none() {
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
        if let Some(arch) = arch_of(&lower) {
            release.arch.get_or_insert(arch);
        }
        if let Some(version) = version_of(&lower) {
            release.version.get_or_insert(version);
            titled = false;
        } else if prerelease(&lower) && release.version.is_some() && !titled {
            // "0.9.3-rc1": part of the version before it.
            if let Some(version) = release.version.as_mut() {
                if !version.contains('-') {
                    version.push('-');
                    version.push_str(&lower);
                }
            }
        } else if let Some(os) = platform_of(&lower) {
            release.platform.get_or_insert(os);
            titled = false;
        } else if BUILD.contains(&lower.as_str()) || EDITION.contains(&lower.as_str()) || arch_of(&lower).is_some() {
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

/// What a torrent's files say it is for, by their endings, once its file list is
/// known: a program for Windows (.exe, .msi), a Mac (.dmg, .pkg), Android (.apk), or
/// Linux (.AppImage, .deb, .rpm, .flatpak, a Linux tarball). `None` where they say
/// nothing of a system, or more than one.
pub fn system_of_files(files: &[(String, u64)]) -> Option<Os> {
    let mut found: Option<Os> = None;
    for (name, _) in files {
        let small = name.to_lowercase();
        let ends = |endings: &[&str]| endings.iter().any(|end| small.ends_with(end));
        let os = if ends(&[".exe", ".msi", ".msix"]) {
            Os::Windows
        } else if ends(&[".dmg", ".pkg"]) {
            Os::MacOs
        } else if ends(&[".apk"]) {
            Os::Android
        } else if ends(&[".appimage", ".deb", ".rpm", ".flatpak"])
            || (small.contains("linux") && ends(&[".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"]))
        {
            Os::Linux
        } else {
            continue;
        };
        match found {
            None => found = Some(os),
            Some(other) if other != os => return None,
            Some(_) => {}
        }
    }
    found
}

/// What a torrent is for: the system and processor its name gives, its files' where
/// the name says no system.
pub fn made_for(name: &str, files: &[(String, u64)]) -> (Option<Os>, Option<Arch>) {
    let release = parse(name);
    (release.platform.or_else(|| system_of_files(files)), release.arch)
}

/// How well a torrent fits this device, to order and narrow them by (more fits
/// better): made for this system and its processor (4); for this system, its
/// processor not said (3); a Windows build where this is Linux, which runs through
/// Proton (2, an x86 one only); nothing said (1); for another system or another
/// processor (0).
pub fn fit(system: Option<Os>, arch: Option<Arch>, here: Os, here_arch: Arch) -> u8 {
    let arch_ok = arch.is_none_or(|arch| arch == here_arch);
    match system {
        Some(os) if os == here && arch_ok => {
            if arch.is_some() {
                4
            } else {
                3
            }
        }
        Some(Os::Windows) if here == Os::Linux && arch.is_none_or(|arch| matches!(arch, Arch::X86_64 | Arch::X86)) => 2,
        None if arch_ok => 1,
        _ => 0,
    }
}

/// How likely a torrent is to work here, by its name alone (see [`fit`]).
pub fn likelihood(name: &str, here: Os) -> u8 {
    let release = parse(name);
    fit(release.platform, release.arch, here, Arch::X86_64)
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
        assert_eq!(r.arch, Some(Arch::X86_64));
        // Joined by dashes: the system and processor are read, never taken for who
        // put it together, and a pre-release stays part of its version.
        let r = parse("SuperTuxKart-1.4-win64");
        assert_eq!((r.platform, r.arch, r.group.as_deref()), (Some(Os::Windows), Some(Arch::X86_64), None));
        assert_eq!(r.version.as_deref(), Some("1.4"));
        let r = parse("supertuxkart-0.9.3-rc1");
        assert_eq!((r.version.as_deref(), r.group.as_deref()), (Some("0.9.3-rc1"), None));
        let r = parse("SuperTuxKart 1.4 Linux x86_64");
        assert_eq!((r.platform, r.arch), (Some(Os::Linux), Some(Arch::X86_64)));
        let r = parse("SuperTuxKart 1.4 Linux aarch64");
        assert_eq!((r.platform, r.arch), (Some(Os::Linux), Some(Arch::Aarch64)));
    }

    /// A torrent's files say what it is for where its name does not.
    #[test]
    fn its_files_say_what_system_it_is_for() {
        let files = |names: &[&str]| names.iter().map(|n| (n.to_string(), 1u64)).collect::<Vec<_>>();
        assert_eq!(system_of_files(&files(&["SuperTuxKart/setup.exe", "readme.txt"])), Some(Os::Windows));
        assert_eq!(system_of_files(&files(&["SuperTuxKart-1.4.dmg"])), Some(Os::MacOs));
        assert_eq!(system_of_files(&files(&["stk.apk"])), Some(Os::Android));
        assert_eq!(system_of_files(&files(&["SuperTuxKart-1.4-linux-x86_64.tar.xz"])), Some(Os::Linux));
        assert_eq!(system_of_files(&files(&["a.exe", "b.dmg"])), None, "more than one system says none");
        assert_eq!(system_of_files(&files(&["data.zip"])), None);
        assert_eq!(made_for("SuperTuxKart 1.4", &files(&["x.AppImage"])), (Some(Os::Linux), None));
    }

    /// Made for this system and processor fits best; a Windows build on Linux runs
    /// through Proton; another processor fits as little as another system.
    #[test]
    fn a_build_for_this_device_fits_best() {
        let here = (Os::Linux, Arch::X86_64);
        let f = |os, arch| fit(os, arch, here.0, here.1);
        assert_eq!(f(Some(Os::Linux), Some(Arch::X86_64)), 4);
        assert_eq!(f(Some(Os::Linux), None), 3);
        assert_eq!(f(Some(Os::Windows), Some(Arch::X86_64)), 2);
        assert_eq!(f(None, None), 1);
        assert_eq!(f(Some(Os::Linux), Some(Arch::Aarch64)), 0);
        assert_eq!(f(Some(Os::Android), None), 0);
        assert_eq!(f(Some(Os::Windows), Some(Arch::Aarch64)), 0);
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
