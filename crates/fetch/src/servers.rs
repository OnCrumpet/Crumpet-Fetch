//! Apps for a home server (Jellyfin, Audiobookshelf): programs that run by themselves on a
//! computer at home and are used from the other devices in the house.
//!
//! Their makers publish each as a container image. The lists others keep of them are not
//! used as they stand: many entries have a password written in them, name no fixed version
//! or ask for the run of the whole computer. So the list is kept by hand, each entry tried
//! first, in the same repository as the recipes. It comes with Crumpet Market
//! (`data/servers.json`) and is fetched again as the recipes are, so that a new version of
//! a server is offered without a new release of the store.
//!
//! **What the list can ask for is little, on purpose.** An entry names an image by its
//! checksum, the folders it keeps its things in, the port it listens on, and plain words
//! to tell it. It has no way to ask for administrator rights, a device, the person's own
//! files (they choose those themselves) or the computer's network: there is no field for
//! any of it, and [`Server::problem`] turns down whatever is not in shape. How an app is
//! run is written in `crumpet-fetch-install`'s `servers`, not in the list.

use crate::computer::Computer;
use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::{Arch, Os};
use crate::published;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where the list is published.
pub const SHARED: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/servers.json";

/// The form one entry is written in. A newer one is left out.
pub const FORMAT: u32 = 1;

/// The places images may come from: where the makers of the apps on the list publish them.
const REGISTRIES: [&str; 1] = ["ghcr.io/"];

/// What a part may be allowed besides nothing, inside its own container. None of these
/// reaches outside it. (A database's image gives its folder to a user of its own and then
/// runs as that user, which takes all of them.)
const RIGHTS: [&str; 5] = ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"];

/// The ways of making an app's first account that are known (see `install::servers`).
const ACCOUNTS: [&str; 2] = ["jellyfin", "audiobookshelf"];

/// One app for a home server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Server {
    #[serde(default)]
    pub format: u32,
    /// The versions of Crumpet Fetch this entry is for (see `docs/VERSIONING.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch: Option<String>,
    /// Lower-case letters, digits and hyphens: `jellyfin`.
    pub id: String,
    /// With the word that tells it from the app one watches in: "Jellyfin Server".
    pub name: String,
    pub maker: String,
    pub summary: String,
    #[serde(default)]
    pub about: String,
    pub homepage: String,
    /// Where its code is.
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub licence: String,
    #[serde(default)]
    pub icon: String,
    /// A key of `categories::ALL`.
    #[serde(default)]
    pub kind: String,
    /// What else a person types who wants one of these.
    #[serde(default)]
    pub words: Vec<String>,
    pub version: String,
    /// The day this version came out, `YYYY-MM-DD`.
    #[serde(default)]
    pub published: String,
    /// The number it is reached at, unless something else on the computer has it already.
    pub port: u16,
    /// How its first account is made, where Crumpet Market knows how (`ACCOUNTS`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    /// The person's own folders it can be given.
    #[serde(default)]
    pub folders: Vec<Folder>,
    /// What it is made of. The first is the one that is opened.
    pub parts: Vec<Part>,
    /// The apps it is used with, by their ids at every source.
    #[serde(default)]
    pub apps: Vec<String>,
}

/// A folder of the person's own that a server is of use with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Folder {
    /// One of [`FOLDERS`]' keys.
    pub key: String,
    /// Where the app sees it.
    pub at: String,
    /// The app puts things there itself (the podcasts it downloads). Any other folder it
    /// can only read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writes: bool,
}

/// One program of an app: most are a single one, some bring a database.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Part {
    pub name: String,
    pub image: String,
    /// The image's checksum, for every kind of processor at once: exactly this is run.
    pub digest: String,
    /// What is downloaded, in bytes, by processor.
    #[serde(default)]
    pub sizes: BTreeMap<String, u64>,
    /// The room it takes once unpacked, in MB.
    #[serde(default)]
    pub room: u64,
    /// The port it listens on in its container, where that is not the app's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listens: Option<u16>,
    /// What it is told as it starts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub says: BTreeMap<String, String>,
    /// Names it is told a password by, and a word for each: the password is made up when
    /// the app is installed, and is the same for the same word in every part.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secrets: BTreeMap<String, String>,
    /// The folders it keeps its own things in.
    #[serde(default)]
    pub keeps: Vec<Keeps>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rights: Vec<String>,
    /// Asked inside its container: it is up once each of these ends well and says something.
    pub ready: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Keeps {
    pub name: String,
    pub at: String,
    /// It makes these again by itself: not worth a copy before an update.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

/// The kinds of folder an app can be given, and what each is called.
pub const FOLDERS: [(&str, &str); 6] = [
    ("video", "Films and series"),
    ("music", "Music"),
    ("audiobooks", "Audiobooks"),
    ("podcasts", "Podcasts"),
    ("photos", "Photos"),
    ("books", "Books"),
];

/// What a kind of folder is called.
pub fn folder_name(key: &str) -> &'static str {
    FOLDERS.iter().find(|(one, _)| *one == key).map(|(_, name)| *name).unwrap_or("Folder")
}

/// Is this the key of a server app: `jellyfin`?
pub fn key_ok(key: &str) -> bool {
    (1..=40).contains(&key.len())
        && !key.starts_with('-')
        && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The address a server's entry carries: `crumpet-server:jellyfin`. It is never handed to
/// anything; the install reads it back with [`asked_in`].
pub fn address(id: &str) -> String {
    format!("crumpet-server:{id}") // (not shown)
}

/// The server in such an address.
pub fn asked_in(address: &str) -> Option<&str> {
    address.strip_prefix("crumpet-server:").filter(|id| key_ok(id))
}

/// Safe wherever it is written down: no space, no quote, nothing a file of settings or a
/// command line gives a meaning to.
fn word_ok(text: &str) -> bool {
    (1..=200).contains(&text.len())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ':' | ',' | '=' | '-'))
}

/// A folder inside a container: `/config`.
fn place_ok(path: &str) -> bool {
    path.len() > 1
        && path.starts_with('/')
        && !path.contains([':', ',', '='])
        && word_ok(path)
        && path[1..].split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

impl Part {
    /// The image as it is asked for: by its checksum.
    pub fn pinned(&self) -> String {
        format!("{}@{}", self.image, self.digest) // (not shown)
    }

    fn problem(&self) -> Option<&'static str> {
        let image = REGISTRIES.iter().any(|from| {
            self.image.strip_prefix(from).is_some_and(|rest| {
                word_ok(rest) && !rest.contains([':', ',', '=']) && !rest.contains("..") && !rest.contains("//")
            })
        });
        let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        let digest = self.digest.strip_prefix("sha256:").is_some_and(|sum| sum.len() == 64 && sum.chars().all(hex)); // (not shown)
        let mut kept = std::collections::HashSet::new();
        let ready = |asked: &Vec<String>| !asked.is_empty() && asked.iter().all(|word| word_ok(word));
        Some(if !key_ok(&self.name) {
            "a part has no plain name" // (not shown)
        } else if !image {
            "an image is from a place that is not known here" // (not shown)
        } else if !digest {
            "an image has no checksum" // (not shown)
        } else if !self.says.iter().all(|(name, word)| name_ok(name) && word_ok(word)) {
            "a part is told something that is no plain word" // (not shown)
        } else if !self.secrets.iter().all(|(name, word)| name_ok(name) && key_ok(word)) {
            "a password has no plain name" // (not shown)
        } else if !self.keeps.iter().all(|one| key_ok(&one.name) && place_ok(&one.at) && kept.insert(&one.name)) {
            "a folder is not in shape" // (not shown)
        } else if !self.rights.iter().all(|right| RIGHTS.contains(&right.as_str())) {
            "a part asks for a right that none may have" // (not shown)
        } else if self.ready.is_empty() || !self.ready.iter().all(ready) {
            "nothing says when a part is up" // (not shown)
        } else {
            return None;
        })
    }
}

impl Server {
    pub fn app_id(&self) -> AppId {
        AppId::new(SourceKind::Server, self.id.clone())
    }

    /// The part that is opened.
    pub fn main(&self) -> &Part {
        &self.parts[0]
    }

    /// The port the main part listens on in its container.
    pub fn listens(&self) -> u16 {
        self.main().listens.unwrap_or(self.port)
    }

    /// What is downloaded for this processor, in bytes: nothing where the list does not say.
    pub fn download(&self, processor: &str) -> u64 {
        self.parts.iter().filter_map(|part| part.sizes.get(processor)).sum()
    }

    /// The room its images take once unpacked, in bytes.
    pub fn room(&self) -> u64 {
        self.parts.iter().map(|part| part.room.saturating_mul(1_000_000)).fold(0, u64::saturating_add)
    }

    /// Does it run on this kind of processor?
    pub fn runs_on(&self, processor: &str) -> bool {
        self.parts.iter().all(|part| part.sizes.contains_key(processor))
    }

    /// Is this what the other is, down to every image?
    pub fn same_images(&self, other: &Server) -> bool {
        let images = |server: &Server| server.parts.iter().map(Part::pinned).collect::<Vec<_>>();
        images(self) == images(other)
    }

    /// What is wrong with this entry, for whoever writes one.
    pub fn problem(&self) -> Option<String> {
        let plain = |text: &str, most: usize| {
            !text.trim().is_empty() && text.len() <= most && !text.chars().any(char::is_control)
        };
        let page =
            |text: &str| text.starts_with("https://") && text.len() <= 300 && !text.contains(char::is_whitespace);
        let pages = page(&self.homepage) && [&self.code, &self.icon].into_iter().all(|at| at.is_empty() || page(at));
        let mut names = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        let known = |key: &str| FOLDERS.iter().any(|(one, _)| *one == key);
        let an_id = |id: &String| AppId::parse(id).is_some_and(|id| crate::model::valid_key(id.source, &id.key));
        let wrong = if self.format > FORMAT {
            "its form is newer than this reads" // (not shown)
        } else if !key_ok(&self.id) {
            "its id is no plain word" // (not shown)
        } else if !plain(&self.name, 60) || !plain(&self.maker, 60) || !plain(&self.summary, 200) {
            "it needs a name, a maker and a summary" // (not shown)
        } else if !word_ok(&self.version) || self.version.contains('/') {
            "its version is no plain word" // (not shown)
        } else if !pages {
            "its pages have to be on https" // (not shown)
        } else if self.parts.is_empty() || !self.parts.iter().all(|part| names.insert(&part.name)) {
            "it has no parts, or two by one name" // (not shown)
        } else if self.port < 1024 || self.listens() < 1024 {
            "its port is one that only an administrator can open" // (not shown)
        } else if !self.account.is_empty() && !ACCOUNTS.contains(&self.account.as_str()) {
            "how its first account is made is not known here" // (not shown)
        } else if !self.folders.iter().all(|one| known(&one.key) && place_ok(&one.at) && keys.insert(&one.key)) {
            "one of the person's folders is not in shape" // (not shown)
        } else if let Some(wrong) = self.parts.iter().find_map(Part::problem) {
            wrong
        } else if !self.apps.iter().all(an_id) {
            "one of its apps is no id" // (not shown)
        } else {
            return None;
        };
        Some(format!("\"{}\": {wrong}", self.id)) // (not shown)
    }
}

/// A published list as a copy of `version` reads it (see [`published::choose`]).
pub fn listed(text: &str, version: &str) -> Option<published::Chosen<Server>> {
    Some(published::choose(published::entries(text, "servers")?, version, |entry| {
        serde_json::from_value::<Server>(entry).ok().filter(|server| server.problem().is_none())
    }))
}

/// The list that came with this version.
pub fn bundled() -> Vec<Server> {
    listed(include_str!("../data/servers.json"), published::VERSION).map(|list| list.chosen).unwrap_or_default()
}

/// The list as text, the way it is published.
pub fn as_text(servers: &[Server]) -> String {
    let list = serde_json::json!({ "format": published::LIST_FORMAT, "servers": servers });
    serde_json::to_string_pretty(&list).unwrap_or_default() + "\n"
}

/// Which apps go with which server, by the lists read so far: for a page or a search that
/// has only an app's id and asks, without waiting for anyone.
static TOGETHER: std::sync::RwLock<BTreeMap<String, Vec<String>>> = std::sync::RwLock::new(BTreeMap::new());

pub(crate) fn note_together(servers: &[Server]) {
    let mut together = TOGETHER.write().unwrap_or_else(|e| e.into_inner());
    for server in servers {
        together.insert(server.id.clone(), server.apps.clone());
    }
}

/// The apps a server is used with, by their ids, the best first. Which of them this device
/// can have is the asker's to see to.
pub fn apps_of(server: &str) -> Vec<AppId> {
    let together = TOGETHER.read().unwrap_or_else(|e| e.into_inner());
    together.get(server).into_iter().flatten().filter_map(|id| AppId::parse(id)).collect()
}

/// The server an app is used with (Jellyfin Server, for Jellyfin's app on Flathub): by any
/// of the ids the app is known by (see `merge::sources_of`).
pub fn server_of(id: &AppId) -> Option<AppId> {
    if id.source == SourceKind::Server {
        return None;
    }
    let id = id.to_string();
    let known = crate::merge::sources_of(&id);
    let is_it = |one: &String| one.eq_ignore_ascii_case(&id) || known.iter().any(|k| k.id.eq_ignore_ascii_case(one));
    let together = TOGETHER.read().unwrap_or_else(|e| e.into_inner());
    let (server, _) = together.iter().find(|(_, apps)| apps.iter().any(is_it))?;
    Some(AppId::new(SourceKind::Server, server.clone()))
}

/// Sunshine sends a computer's games to Moonlight on another device. It is no app of this
/// list (it needs the screen and the graphics card, so it is installed as any program is),
/// and the two go together all the same.
const SUNSHINE: &[&str] = &[
    "flathub:dev.lizardbyte.app.Sunshine",
    "winget:LizardByte.Sunshine",
    "github:LizardByte/Sunshine",
    // (From its makers' own package lists, or built from the AUR.)
    "apt:sunshine",
    "dnf:Sunshine",
    "pacman:sunshine",
    "aur:sunshine",
    "aur:sunshine-bin",
];
/// Moonshine does the same on Linux, each app on a screen of its own that nobody sees.
const MOONSHINE: &[&str] = &["github:hgaiser/moonshine", "aur:moonshine-bin", "aur:moonshine"];
const MOONLIGHT: &[&str] = &[
    "flathub:com.moonlight_stream.Moonlight",
    "winget:MoonlightGameStreamingProject.Moonlight",
    "brew:moonlight",
    "play:com.limelight",
    "github:moonlight-stream/moonlight-qt",
    "github:moonlight-stream/moonlight-android",
];

fn among(list: &[&str], id: &AppId) -> bool {
    let id = id.to_string();
    list.iter().any(|one| one.eq_ignore_ascii_case(&id))
}

/// Is it Sunshine, from any source it is known in?
pub fn is_sunshine(id: &AppId) -> bool {
    among(SUNSHINE, id)
}

/// Is it Moonlight, which shows what the other two send?
pub fn is_moonlight(id: &AppId) -> bool {
    among(MOONLIGHT, id)
}

/// Is it Moonshine?
pub fn is_moonshine(id: &AppId) -> bool {
    among(MOONSHINE, id)
}

/// What sends this computer's apps to the person's other devices, the best for it first.
///
/// Moonshine where it runs: an app gets a screen of its own, and the computer stays free.
/// It needs Linux on an ordinary processor and a graphics card that makes video through
/// Vulkan, which its makers name as NVIDIA's RTX, AMD's from RDNA 2 on and Intel's Arc.
/// Everywhere else, and where the card is not known, Sunshine shows the whole screen.
pub fn senders(computer: &Computer) -> Vec<AppId> {
    let fits = computer.os == Os::Linux
        && computer.arch == Arch::X86_64
        && computer.graphics.iter().any(|card| makes_video(&card.name));
    let order: [&[&str]; 2] = if fits { [MOONSHINE, SUNSHINE] } else { [SUNSHINE, &[]] };
    order.into_iter().flatten().filter_map(|id| AppId::parse(id)).collect()
}

/// What opens another computer's apps on a device like this one.
pub fn screen_for(os: Os) -> Option<AppId> {
    let source = match os {
        Os::Linux => SourceKind::Flathub,
        Os::Windows => SourceKind::Winget,
        Os::MacOs => SourceKind::Homebrew,
        Os::Android => return AppId::parse("github:moonlight-stream/moonlight-android"), // (not shown)
        _ => return None,
    };
    MOONLIGHT.iter().filter_map(|id| AppId::parse(id)).find(|id| id.source == source)
}

/// (By the name the system gives the card: "NVIDIA GeForce RTX 3060", "TU102 [GeForce RTX
/// 2080 Ti]", "Navi 23 [Radeon RX 6600/6600 XT]", "DG2 [Arc A770]".)
fn makes_video(card: &str) -> bool {
    let card = card.to_lowercase();
    let words: Vec<&str> = card.split(|c: char| !c.is_alphanumeric()).collect();
    let after = |word: &str| words.iter().position(|one| *one == word).and_then(|at| words.get(at + 1)).copied();
    let number = |text: Option<&str>| -> u32 {
        text.map(|text| text.chars().take_while(char::is_ascii_digit).collect::<String>())
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(0)
    };
    // (RDNA 2 began with the RX 6000s, and with Navi 21.)
    words.contains(&"rtx") || words.contains(&"arc") || number(after("rx")) >= 6000 || number(after("navi")) >= 21
}

/// The other half of Sunshine, Moonshine and Moonlight, by its ids, the best first.
pub fn other_half(id: &AppId) -> Vec<AppId> {
    let other = if is_sunshine(id) || is_moonshine(id) {
        MOONLIGHT
    } else if among(MOONLIGHT, id) {
        SUNSHINE
    } else {
        &[]
    };
    other.iter().filter_map(|id| AppId::parse(id)).collect()
}

/// Put a server and the app it is used with next to each other in what a search found, in
/// the place of whichever stands higher: Jellyfin and Jellyfin Server.
pub(crate) fn beside_their_apps(apps: &mut Vec<AppSummary>) {
    let servers: Vec<AppId> =
        apps.iter().filter(|app| app.id.source == SourceKind::Server).map(|app| app.id.clone()).collect();
    for server in servers {
        let its_app = apps.iter().position(|app| server_of(&app.id).as_ref() == Some(&server));
        let (Some(app), Some(at)) = (its_app, apps.iter().position(|one| one.id == server)) else { continue };
        let (first, second) = (app.min(at), app.max(at));
        let second = apps.remove(second);
        apps.insert(first + 1, second);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_is_offered_the_sender_that_runs_on_it() {
        let with = |os, arch, card: &str| {
            let preset = if os == Os::Linux { "linux-x64-debian" } else { "windows-x64" };
            let mut computer = Computer::unknown(&crate::platform::Platform::preset(preset).unwrap());
            computer.arch = arch;
            computer.graphics = vec![crate::computer::Graphics { name: card.into(), memory: None }];
            is_moonshine(&senders(&computer)[0])
        };
        for card in [
            "TU102 [GeForce RTX 2080 Ti]",
            "Navi 23 [Radeon RX 6600/6600 XT]",
            "DG2 [Arc A770]",
            "AMD Radeon RX 9070 XT",
        ] {
            assert!(with(Os::Linux, Arch::X86_64, card), "{card}");
            assert!(!with(Os::Linux, Arch::Aarch64, card) && !with(Os::Windows, Arch::X86_64, card), "{card}");
        }
        for card in [
            "NVIDIA GeForce GTX 1060",
            "Radeon RX 580",
            "Navi 10 [Radeon RX 5700]",
            "Intel UHD Graphics 620",
            "",
            "Matrox March",
        ] {
            assert!(!with(Os::Linux, Arch::X86_64, card), "{card}");
        }
    }

    #[test]
    fn every_system_has_a_way_to_open_another_computers_apps() {
        for (os, source) in [
            (Os::Linux, SourceKind::Flathub),
            (Os::Windows, SourceKind::Winget),
            (Os::MacOs, SourceKind::Homebrew),
            (Os::Android, SourceKind::GitHub),
        ] {
            let id = screen_for(os).unwrap_or_else(|| panic!("{os:?}"));
            assert!(is_moonlight(&id) && id.source == source, "{os:?}: {id}");
        }
    }

    #[test]
    fn sunshine_and_moonlight_are_each_others_other_half() {
        let id = |id: &str| AppId::parse(id).unwrap();
        for one in SUNSHINE.iter().chain(MOONLIGHT) {
            let others = other_half(&id(one));
            assert!(others.iter().all(|other| is_sunshine(other) != is_sunshine(&id(one))), "{one}");
            assert!(others.iter().any(|other| other_half(other).contains(&id(one))), "{one}");
        }
        assert!(other_half(&id("flathub:org.videolan.VLC")).is_empty());
    }

    #[test]
    fn the_list_that_comes_with_it_is_in_shape() {
        let list = listed(include_str!("../data/servers.json"), published::VERSION).unwrap();
        assert!(list.unreadable.is_empty(), "{:?}", list.unreadable);
        assert!(!list.chosen.is_empty());
        for server in &list.chosen {
            assert_eq!(server.problem(), None);
            assert!(crate::categories::ALL.iter().any(|kind| kind.key == server.kind), "{}", server.kind);
            assert!(server.name.contains("Server"), "told apart from the app it is used with: {}", server.name);
            assert!(server.runs_on("x86_64") && server.room() > server.download("x86_64"), "{}", server.id);
        }
        assert_eq!(listed(&as_text(&list.chosen), published::VERSION).unwrap().chosen, list.chosen);
    }

    /// What somebody who got at the list could try.
    #[test]
    fn an_entry_cannot_ask_for_more_than_an_app_may_have() {
        let turned_down = |change: &dyn Fn(&mut Server)| {
            let mut server = bundled().remove(0);
            change(&mut server);
            assert!(server.problem().is_some(), "{server:?}");
        };
        turned_down(&|s| s.id = "../jellyfin".into());
        turned_down(&|s| s.port = 443);
        turned_down(&|s| s.parts[0].listens = Some(80));
        turned_down(&|s| s.account = "another".into());
        turned_down(&|s| s.version = "1\nExecStartPre=/bin/sh".into());
        turned_down(&|s| s.homepage = "javascript:alert(1)".into());
        turned_down(&|s| s.folders[0].key = "home".into());
        turned_down(&|s| s.folders[0].at = "/media:rw,exec".into());
        turned_down(&|s| s.parts[0].image = "example.org/jellyfin".into());
        turned_down(&|s| s.parts[0].image = "ghcr.io/jellyfin/jellyfin:latest".into());
        turned_down(&|s| s.parts[0].digest = "sha256:12".into());
        turned_down(&|s| s.parts[0].digest = String::new());
        turned_down(&|s| s.parts[0].rights = vec!["SYS_ADMIN".into()]);
        turned_down(&|s| s.parts[0].keeps[0].at = "/config/../../etc".into());
        turned_down(&|s| s.parts[0].keeps[0].at = "/config\nPodmanArgs=--privileged".into());
        turned_down(&|s| s.parts[0].keeps[1].name = "config".into());
        turned_down(&|s| drop(s.parts[0].says.insert("A".into(), "b\nNetwork=host".into())));
        turned_down(&|s| drop(s.parts[0].says.insert("A".into(), "%h$(id)".into())));
        turned_down(&|s| s.parts[0].ready = vec![vec!["sh".into(), "-c".into(), "a; b".into()]]);
        turned_down(&|s| s.parts.clear());
        turned_down(&|s| s.parts.push(s.parts[0].clone()));
        turned_down(&|s| s.format = FORMAT + 1);
    }

    #[test]
    fn a_server_and_the_app_it_is_used_with_know_each_other() {
        note_together(&bundled());
        let id = |text: &str| AppId::parse(text).unwrap();
        let app = id("flathub:org.jellyfin.JellyfinDesktop");
        assert!(apps_of("jellyfin").contains(&app));
        assert_eq!(server_of(&app).unwrap().to_string(), "server:jellyfin");
        assert_eq!(server_of(&id("flathub:org.videolan.VLC")), None);
        assert_eq!(server_of(&id("server:jellyfin")), None);
    }

    #[test]
    fn a_search_shows_them_next_to_each_other() {
        note_together(&bundled());
        let found = |ids: &[&str]| -> Vec<String> {
            let mut apps: Vec<AppSummary> =
                ids.iter().map(|id| AppSummary::new(AppId::parse(id).unwrap(), "Jellyfin")).collect();
            beside_their_apps(&mut apps);
            apps.iter().map(|app| app.id.to_string()).collect()
        };
        let (app, server, other) = ("flathub:org.jellyfin.JellyfinDesktop", "server:jellyfin", "aur:jellyfin-tui");
        assert_eq!(found(&[app, other, server]), [app, server, other]);
        assert_eq!(found(&[server, other, app]), [server, app, other]);
        assert_eq!(found(&[other, server]), [other, server]);
        assert_eq!(found(&[other, app]), [other, app]);
    }

    #[test]
    fn its_address_says_which_and_nothing_else() {
        assert_eq!(asked_in(&address("jellyfin")), Some("jellyfin"));
        assert_eq!(asked_in("crumpet-server:../x"), None);
        assert_eq!(asked_in("https://example.org/jellyfin"), None);
    }
}
