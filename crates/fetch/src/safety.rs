//! What each source does, and does not do, to keep the person safe.
//!
//! Every source says the same five things, in the same order, so that two of
//! them can be compared at a glance. Each line is a fact about the place or the
//! file, never a verdict on one app: a careful project on GitHub can be safer than a
//! careless one anywhere.
//!
//! [The lines are Crumpet Market's own wording of how each source works, written from what
//! the sources publish about themselves. Nobody at those sources has read them.]

use crate::asset::Format;
use crate::model::{AppId, AppSummary, InstallOption, SourceKind};
use crate::plan::{self, Action};

/// How a fact reads: a protection the person gets, something worth knowing, or a
/// risk they take on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Note,
    Risk,
}

/// What a fact is about. The five that every source has come in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Review,
    Build,
    Download,
    Access,
    Updates,
    /// Who publishes this one app, where the source has confirmed it.
    Publisher,
    Other,
}

const IN_ORDER: [About; 5] = [About::Review, About::Build, About::Download, About::Access, About::Updates];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub mark: Mark,
    pub about: About,
    pub text: String,
    /// What a sandboxed app asks to reach beyond its sandbox, under the fact that
    /// says it is sandboxed: each with what it is about ("Files") and what it asks.
    pub permissions: Vec<Permission>,
}

/// One thing an app asks leave for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub mark: Mark,
    /// What it is about: "Files", "Network", "Devices", "Programs".
    pub about: &'static str,
    pub text: String,
}

/// What an app in Droidloom can reach, by Droidloom's own documents.
const IN_DROIDLOOM: &str = "It runs in Droidloom, the Android on this computer. It can open your Documents, Downloads, Music, Pictures and Videos if you allow it there.";
const LOOSE: &str = "Not sandboxed. It can access your files and anything else you can.";

pub(crate) fn fact(mark: Mark, text: &str) -> Fact {
    Fact { mark, about: About::Other, text: text.to_string(), permissions: Vec::new() }
}

/// How much a source does to keep the person safe, as what is said of it here has it:
/// most for one that reviews what it lists and keeps apps in a sandbox (Flathub, the
/// phone and Mac stores); then one that reviews it and that the system's own updates
/// keep up to date (its packages); then one that reviews it; then one that keeps it in
/// a sandbox; none for one where anyone may publish. What decides which of an app's
/// sources leads, wherever it is shown once for all of them, and is best here.
pub fn merit(kind: SourceKind) -> i32 {
    use SourceKind as S;
    let facts = of_source(kind, "");
    let good = |about: About| facts.iter().any(|fact| fact.about == about && fact.mark == Mark::Good);
    let with_system = matches!(
        kind,
        S::Pacman
            | S::Apt
            | S::Dnf
            | S::Zypper
            | S::Apk
            | S::Homebrew
            | S::MicrosoftStore
            | S::MacAppStore
            | S::GooglePlay
    );
    let kept = match (good(About::Review), good(About::Access)) {
        (true, true) => 400,
        (true, false) if with_system => 250,
        (true, false) => 200,
        (false, true) => 100,
        (false, false) => 0,
    };
    kept + if with_system { 50 } else { 0 }
}

/// One of an app's sources, as far as which is best here goes (see [`best_here`]).
#[derive(Clone, Debug, Default)]
pub struct Candidate {
    pub kind: Option<SourceKind>,
    /// The app is installed from it.
    pub installed: bool,
    /// The person owns the app there (bought it).
    pub owned: bool,
    /// Nothing from it installs on this device: never the best.
    pub unusable: bool,
    /// A Windows version, run here through Proton, or an Android one, run through Teacake (on
    /// a Linux whatever `merge::for_android` says is one), where another is made for here.
    pub through_proton: bool,
    /// A search put it first, for a reason of its own (it installs the app for the
    /// person, it is Crumpet Market's pick).
    pub picked: bool,
    /// What it costs, as the source says it ("$17.99", "Free"); empty where it says
    /// nothing.
    pub price: String,
    /// A torrent its maker publishes (see `official`): weighed as its maker's own
    /// download, not as a torrent from anywhere.
    pub official: bool,
    /// A package from a repository the system's makers do not run (Chaotic-AUR, a
    /// person's own; see [`repo_keeper`]): weighed as a maker's own source, not as
    /// the system's.
    pub third_party: bool,
}

/// Why a source is the best here, for the Store to say in its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BestBecause {
    Installed,
    Owned,
    /// The cheapest of them, where the person asked for that.
    LowestPrice,
    /// It does most to keep the person safe, or a search put it first.
    Merit,
}

/// A price as a number of cents (of whatever money it is in): "Free" is nothing,
/// "$17.99", "17,99 €" and "1.299,00 zł" are 1799, 1799 and 129900. `None` for what
/// is not a price. [Read from Steam and GOG prices in dollars, euros and złoty.]
pub fn price_cents(price: &str) -> Option<u64> {
    let price = price.trim();
    if price.eq_ignore_ascii_case("free") || price == "0" {
        return Some(0);
    }
    let said: String = price.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let said = said.trim_matches(['.', ',']);
    if !said.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    // The last mark with one or two digits after it is the one before cents; any
    // other only groups thousands.
    let cents_at = said.rfind(['.', ',']).filter(|at| (1..=2).contains(&(said.len() - at - 1)));
    let (whole, cents) = match cents_at {
        Some(at) => (&said[..at], &said[at + 1..]),
        None => (said, ""),
    };
    let whole: u64 = whole.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    let cents: u64 = format!("{cents:0<2}").parse().ok()?;
    whole.checked_mul(100)?.checked_add(cents)
}

/// What one of them costs, for comparing: what a shop says, and nothing for what
/// is given away (a free software source says no price at all). `None` where a
/// shop does not say.
fn cost(candidate: &Candidate) -> Option<u64> {
    // (A torrent has no price: never the cheapest, nor free.)
    if candidate.kind == Some(SourceKind::Torrent) {
        return None;
    }
    let shop = matches!(
        candidate.kind,
        Some(
            SourceKind::Steam
                | SourceKind::Gog
                | SourceKind::Epic
                | SourceKind::Amazon
                | SourceKind::Launchers
                | SourceKind::XboxCloud
                | SourceKind::Itch
                | SourceKind::FreeToGame
                | SourceKind::MicrosoftStore
                | SourceKind::MacAppStore
                | SourceKind::GooglePlay
        )
    );
    match price_cents(&candidate.price) {
        Some(cents) => Some(cents),
        None if !shop && candidate.price.trim().is_empty() => Some(0),
        None => None,
    }
}

/// Which of an app's sources is best for this device, and why: the one it is
/// installed from; then the one the person owns it at (already paid for, so the
/// cheapest too); then the one that does most to keep them safe ([`merit`]), a
/// little more for one that updates it by itself or that a search put first; never
/// a Windows version through Proton where another is made for here, and never one
/// that costs money where another gives the same app away. Between those alike, the
/// cheaper; then the first.
///
/// With `lowest_price` (the person's setting), the cheapest of those that work
/// here, after the one installed and the one owned; still never a Windows version
/// through Proton before one made for here, however cheap. Said to be for its price
/// only where another costs more.
pub fn best_here(candidates: &[Candidate], lowest_price: bool) -> Option<(usize, BestBecause)> {
    best_here_on(candidates, lowest_price, false)
}

/// Where the kinds of source rank, below what is installed or owned (Andrew's rule,
/// 2026-12-19, "we should always prefer the system repos"): the system's own
/// repositories, then Flathub, then a maker's own package, then the AUR; then the
/// rest as their own merit says (Windows builds through Proton come last of all, in
/// `best_here_on`). On a system that is one image (`image`), where a package is
/// layered on and needs a restart, Flathub comes before the system's packages.
pub fn tier(kind: SourceKind, image: bool) -> i32 {
    use SourceKind as S;
    match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk if image => 350,
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => 500,
        S::Flathub => 400,
        // (Asked only on Ubuntu Touch, where its version is the one made for a phone:
        // LocalSend's desktop AppImage was best there.)
        S::OpenStore => 400,
        // A maker's own: its package from its site, or its project's own releases. (A
        // code host's project is among an app's sources only where something other
        // than the project says it is the app's: see `merge::vouched`.)
        S::Recipe | S::GitHub | S::GitLab | S::Codeberg | S::DebGet => 300,
        // The same files, by way of a list of them.
        S::AppImageHub | S::Obtainium => 290,
        S::Aur => 100,
        other => merit(other).min(299),
    }
}

/// [`best_here`], on a system that is one image or not (see [`tier`]).
pub fn best_here_on(candidates: &[Candidate], lowest_price: bool, image: bool) -> Option<(usize, BestBecause)> {
    let score = |c: &Candidate| {
        let Some(kind) = c.kind else { return i32::MIN };
        let updates = of_source(kind, "").iter().any(|fact| fact.about == About::Updates && fact.mark == Mark::Good);
        let tier = match c.third_party {
            true => tier(SourceKind::Recipe, image),
            false => tier(kind, image),
        };
        tier + if updates { 10 } else { 0 } + if c.picked { 20 } else { 0 }
    };
    // (Higher is better throughout; a price unknown is dearer than any.)
    let cheapness = |c: &Candidate| std::cmp::Reverse(cost(c).unwrap_or(u64::MAX));
    let usable: Vec<(usize, &Candidate)> =
        candidates.iter().enumerate().filter(|(_, c)| !c.unusable && c.kind.is_some()).collect();
    // (A torrent never, where anything else will do: only its name ties it to the
    // app, and given away it was the cheapest, "Cyberpunk_SFX" of 24.9 MB before the
    // game Cyberpunk SFX at $0.85. A maker's own torrent is its download.)
    let named = |c: &Candidate| c.kind != Some(SourceKind::Torrent) || c.official;
    // A paid copy never leads where the same app is given away by a source that
    // names it: LibreOffice at $4.59 from the Microsoft Store was best here over the
    // free one from winget, Krita at $14.99 likewise. (Not where it is installed or
    // owned: those come first.)
    let free_elsewhere = usable.iter().any(|(_, c)| named(c) && cost(c) == Some(0));
    let unpaid = |c: &Candidate| !(free_elsewhere && cost(c).is_some_and(|cents| cents > 0));
    // A game streamed to a browser, for as long as a membership is paid, comes after one to
    // have, however much Microsoft reviews.
    let to_have = |c: &Candidate| c.kind != Some(SourceKind::XboxCloud);
    let best = usable.iter().max_by_key(|(at, c)| {
        let named = named(c);
        let key = match lowest_price {
            false => (c.installed, c.owned, named, to_have(c), !c.through_proton, unpaid(c), score(c), cheapness(c), 0),
            true => (c.installed, c.owned, named, to_have(c), !c.through_proton, unpaid(c), 0, cheapness(c), score(c)),
        };
        (key, std::cmp::Reverse(*at))
    })?;
    let (at, chosen) = *best;
    let because = if chosen.installed {
        BestBecause::Installed
    } else if chosen.owned {
        BestBecause::Owned
    } else if lowest_price
        && cost(chosen).is_some()
        && usable.iter().any(|(_, other)| cost(other).is_none_or(|other| Some(other) > cost(chosen)))
    {
        BestBecause::LowestPrice
    } else {
        BestBecause::Merit
    };
    Some((at, because))
}

/// Five things about a source (none of the person's own files), always in this order: who reviews what it carries,
/// who builds it, how the download is checked, what an app from it can reach, and
/// who updates it. Each is a whole sentence that reads by itself.
///
/// `system` is the name of the system this is ("Arch Linux"), whose own packagers
/// are the ones spoken of for its repositories; on Android ("Android", "Android TV"),
/// every app is held apart by Android.
pub fn of_source(kind: SourceKind, system: &str) -> Vec<Fact> {
    use Mark::{Good, Note, Risk};
    use SourceKind as S;
    // The person's own files come from no source there is something to say of, nor does
    // what another program put here.
    if matches!(kind, S::Retro | S::Elsewhere) {
        return Vec::new();
    }
    // The place itself looks at nothing that is put on it: said of it by name.
    let name = kind.label();
    let unreviewed = format!("{name} has no review process. Anyone can publish there.");
    let packagers = format!("{system}'s packagers review every package.");
    let from_source = format!("{system} builds it from source code.");
    let unbuilt = format!("{name} does not build it. The file comes straight from the developer.");
    let signer = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => system,
        _ => name,
    };
    let signed = format!("Signed by {signer} and checked before it is installed.");
    let by_store = format!("The download is verified by {name}.");
    let store_updates = format!("{name} updates it.");
    let checks = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => (Good, packagers.as_str()),
        S::Flathub => (Good, "Flathub reviews each app when it is first submitted."),
        S::OpenStore => {
            (Note, "OpenStore checks each upload automatically. A person reviews those that ask for unusual access.")
        }
        S::FDroid => (Good, "F-Droid's volunteers read the source code of every app."),
        S::Homebrew => (Good, "Homebrew's maintainers review every change."),
        S::Scoop => (Note, "Scoop's volunteers review each listing. Nobody reviews the app itself."),
        S::AppImageHub => (Risk, "AppImageHub checks that each app starts. Nobody reviews what it does."),
        S::DebGet => (Note, "deb-get's volunteers review each listing. Nobody reviews the app itself."),
        S::Obtainium => {
            (Note, "Volunteers check that a listing leads to the app's own maker. Nobody reviews the app itself.")
        }
        S::Fonts => (Good, "A font is not a program. Nothing in it is run."),
        S::Sparkle => (Risk, "Nobody reviews it. It comes straight from the developer of the app you have."),
        S::MacAppStore => (Good, "Apple reviews every release."),
        S::MicrosoftStore | S::XboxCloud => (Good, "Microsoft reviews apps before listing them."),
        S::GooglePlay => (Good, "Google reviews apps before listing them."),
        S::Steam => (Good, "Steam reviews games before they go on sale."),
        S::Gog => (Good, "GOG picks and tests every game it sells."),
        S::Epic => {
            (Note, "Epic's rules ban malware, and it can turn a game down. Makers publish their games themselves.")
        }
        S::Launchers => {
            (Note, "The game's maker offers it through a launcher of its own. Nobody else reviews it there.")
        }
        S::FreeToGame => (Note, "FreeToGame chooses the games it lists. How it checks them is not known."),
        S::Amazon => (Note, "Amazon chooses the games it gives. How it checks them is not known."),
        S::Server => (Note, "Crumpet Market's maintainers try each version, but nobody reviews its code."),
        S::Winget => (Note, "Microsoft runs automatic checks, and moderators approve each listing."),
        S::Snap => (Note, "The Snap Store runs automatic checks. Few apps are reviewed by a person."),
        S::Recipe => (Note, "Crumpet Market's maintainers review the recipe, but nobody reviews the app."),
        S::Web | S::Retro | S::Elsewhere => (Note, "Nobody reviews it. It is a website like any other."),
        S::HuggingFace => (Note, "Anyone can publish a model there. Hugging Face scans the smaller files for malware."),
        S::GitHub | S::GitLab | S::Codeberg | S::Itch => (Risk, unreviewed.as_str()),
        S::Aur => (Risk, "The AUR has no review process. Other users can report bad packages."),
        S::Own => (Risk, "This list has no review process. Whoever runs it decides what is on it."),
        // Said of each repository by name on an app's page (see `fdroid::who_built`).
        S::Repo => (Note, "Whoever runs a repository decides what is in it."),
        S::FlatpakStore => (Note, "Whoever runs the store decides what is in it."),
        S::AddOns => (Risk, "Other players make add-ons, and anyone can publish one. Nobody has to review it first."),
        // [Blender's and GNOME's sites and Kodi's rules for add-ons, and Open VSX's own word
        // of its "pre-publish checks", read on 2026-12-29. Marked by the least of them.]
        S::Extensions => (
            Risk,
            "Open VSX only runs automatic checks. People review add-ons for Blender, Kodi and GNOME before they appear.",
        ),
        S::Torrent => (Risk, "Nobody reviews a torrent. Anyone can make one and name it anything."),
    };
    let builds = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => (Good, from_source.as_str()),
        S::FDroid => (Good, "F-Droid builds it from source code."),
        S::Flathub => (Note, "Flathub builds it, sometimes by repackaging the developer's own build."),
        S::Aur => (Note, "Your computer builds it, using a script written by a volunteer."),
        S::Web => (Note, "Nothing is installed. The website runs in a browser."),
        S::XboxCloud => {
            (Note, "Nothing is installed. The game runs on Microsoft's computers, and you see it in a browser.")
        }
        S::Own => (Note, "The list's owner decides where the files come from."),
        S::Repo => (Note, "Some repositories build from source. Others pass on the developer's own file."),
        S::FlatpakStore => (Note, "Whoever runs the store builds it, or passes on the developer's own build."),
        S::Torrent => (Risk, "Whoever made the torrent put the files in it. That may not be the developer."),
        S::Itch => (Note, "itch.io does not build it. The file comes straight from whoever put it there."),
        S::HuggingFace => (Note, "Its maker trained it. Whoever published it here made the file you get."),
        S::GitHub | S::GitLab | S::Codeberg => (Note, unbuilt.as_str()),
        S::AddOns => (Note, "Whoever made the add-on builds it, not the maker of the game."),
        S::Extensions => (Note, "Whoever made the add-on builds it, not the maker of the app."),
        S::Homebrew if !system.starts_with("macOS") => (Good, "Homebrew builds it from source code."),
        S::Fonts => (Note, "The files are the ones its designer made."),
        _ => (Note, "The developer builds it."),
    };
    let download = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk | S::Flathub | S::Snap | S::FDroid => (Good, signed.as_str()),
        S::FlatpakStore => (Good, "Signed by the store and checked before it is installed."),
        S::FreeToGame => (Note, "The game comes from its maker's own site. Crumpet Market does not see the files."),
        S::Launchers => (Note, "Its launcher downloads it. Crumpet Market does not see the files."),
        S::HuggingFace if on_android(system) => {
            (Note, "PocketPal AI downloads it. Crumpet Market does not see the file.")
        }
        S::Sparkle => (Good, "Signed by its developer and checked before it is installed."),
        S::Scoop => (Good, "Scoop checks that the download matches its listing."),
        S::Homebrew if !system.starts_with("macOS") => (Good, "Homebrew checks that the download matches its listing."),
        S::Homebrew | S::Winget | S::OpenStore | S::HuggingFace | S::Fonts => {
            (Good, "Crumpet Market checks that the download matches its listing.")
        }
        S::Repo => (Good, "Crumpet Market checks that the download matches the repository's signed list."),
        S::Server => (Good, "Exactly the version that was tried is installed, by its checksum."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay | S::Gog | S::Epic | S::Amazon => {
            (Good, by_store.as_str())
        }
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe | S::AppImageHub | S::DebGet | S::Obtainium => {
            (Note, "Crumpet Market verifies the download when the developer publishes a checksum.")
        }
        S::AddOns => (Note, "Crumpet Market verifies the download when the site publishes a checksum."),
        S::Extensions => (Good, "Checked against its site's checksum, or downloaded by the app itself."),
        S::Aur => (Note, "Downloads are checked only when the build script includes checksums."),
        S::Torrent => (
            Note,
            "Every piece is checked against the torrent. That does not prove the files are what their names say.",
        ),
        // (It publishes no checksum an app could compare with.)
        S::Itch => (Note, "It comes from itch.io over a secure connection. There is no checksum to check it against."),
        S::Web | S::Retro | S::XboxCloud | S::Elsewhere => (Note, "Nothing is downloaded."),
    };
    let reach = match kind {
        S::Flathub | S::FlatpakStore => (Good, "Sandboxed. Each app is limited to its own permissions, shown on its page."),
        S::FDroid | S::GooglePlay | S::Repo => (Good, "Sandboxed. It can only access what you allow."),
        S::HuggingFace => (Note, "A model holds no program. What it may do is up to the app that runs it."),
        S::MacAppStore => (Good, "Sandboxed by macOS."),
        S::Server => {
            (Good, "Kept apart from the rest of the computer it runs on. It can only access the folders you give it.")
        }
        S::Web | S::XboxCloud => (Good, "It can only do what a browser lets a website do."),
        S::Snap | S::OpenStore => (Note, "Usually sandboxed. Some apps ask for full access."),
        S::MicrosoftStore => (Note, "Some apps are sandboxed. Others are ordinary programs."),
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => {
            (
            Note,
            "Not sandboxed. It can access your files and anything else you can, and installing needs administrator rights.",
        )
        }
        S::FreeToGame => (Note, "A browser game can only do what a browser lets a website do. A game for Windows is not sandboxed."),
        S::Homebrew | S::Steam | S::Gog | S::Epic | S::Amazon | S::Launchers | S::Scoop | S::Sparkle => (Note, LOOSE),
        S::Fonts => (Good, "It can access nothing. Your apps only draw letters with it."),
        S::DebGet => (
            Note,
            "Not sandboxed. It can access your files and anything else you can, and installing needs administrator rights.",
        ),
        S::Obtainium => (Good, "Sandboxed by Android. It can only access what you allow."),
        S::Winget => (Note, "Not sandboxed. Many installers ask for administrator rights."),
        // On Android each app is kept apart from the rest by Android itself, wherever
        // its file came from: a GitHub project's APK on a phone was said to "access
        // your files" beside the page's own "Sandboxed by Android".
        S::GitHub | S::GitLab | S::Codeberg | S::Itch if on_android(system) => {
            (Good, "Sandboxed by Android. It can only access what you allow.")
        }
        S::GitHub | S::GitLab | S::Codeberg | S::Itch | S::Own | S::Recipe | S::Torrent | S::Retro | S::Elsewhere | S::AppImageHub => (Risk, LOOSE),
        // [World of Warcraft lets an add-on do only what the game allows; a plugin of
        // BepInEx is a program that runs as part of the game.]
        S::AddOns => (
            Risk,
            "Most add-ons run as part of their game and can access your files like any other program. World of Warcraft limits its add-ons to the game.",
        ),
        S::Extensions => (Risk, "It runs as part of its app and can do whatever the app can."),
        S::Aur => (Risk, "Not sandboxed. The build script can change the whole system while it installs."),
    };
    let updates = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => (Good, "Updated together with the rest of your system."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay => (Good, store_updates.as_str()),
        S::Web => (Good, "Always current. A website needs no updates."),
        S::OpenStore => (Good, "Ubuntu Touch updates it, from its System Settings."),
        S::Gog => (Note, "You update it yourself, from GOG."),
        S::Launchers => (Good, "Its launcher keeps it up to date."),
        S::FreeToGame => (Note, "Crumpet Market does not update it. The game or its maker's launcher does."),
        // (One that Crumpet itself installed has its own word: see `source::theirs`.)
        S::Amazon => (Note, "The app that installed it updates it."),
        S::XboxCloud => (Good, "Always current. Microsoft updates the game on its own computers."),
        S::Epic => (
            Note,
            "Crumpet Market updates a game it downloaded itself. One that Epic's launcher installed is updated there.",
        ),
        S::Itch => (Note, "Crumpet Market updates a game it downloaded itself, while you are signed in to itch.io."),
        S::Torrent => (Note, "Crumpet Market cannot update it. A newer version is another torrent."),
        S::HuggingFace => (Note, "It stays as it is. A newer model is another one to install."),
        // snapd refreshes what it installed, several times a day, and asks nobody.
        S::Snap => (Good, "Updates by itself in the background. You do not need to do anything."),
        _ => (Good, "Crumpet Market updates it, based on your settings."),
    };
    let five = [checks, builds, download, reach, updates];
    five.into_iter().zip(IN_ORDER).map(|((mark, text), about)| Fact { about, ..fact(mark, text) }).collect()
}

/// Who runs an Arch-family repository, by its name, as said in "Reviewed by ...":
/// Arch's own (`core`, `extra`, `multilib` and their testing ones), CachyOS's
/// (`cachyos`, `cachyos-v3`, `cachyos-extra-znver4`, ...), EndeavourOS's. None for
/// any other: Chaotic-AUR, a person's own, anyone's. (Manjaro builds its own
/// `core` and `extra`: there they are the system's, `system`.)
pub fn repo_keeper(repo: &str, system: &str) -> Option<String> {
    const ARCH: [&str; 12] = [
        "core",
        "extra",
        "multilib",
        "core-testing",
        "extra-testing",
        "multilib-testing",
        "testing",
        "community",
        "community-testing",
        "gnome-unstable",
        "kde-unstable",
        "staging",
    ]; // (not shown)
    if ARCH.contains(&repo) {
        return Some(if system.starts_with("Manjaro") { system.to_string() } else { "Arch Linux".to_string() });
    }
    if repo.starts_with("cachyos") {
        return Some("CachyOS".to_string());
    }
    (repo == "endeavouros").then(|| "EndeavourOS".to_string())
}

/// Who an app's source has review it, for the few words on its page ("Reviewed by
/// Arch Linux"): for a pacman package, the keeper of its repository; for the
/// system's other packages, the system; else the source itself.
pub fn reviewer(app: &AppSummary, system: &str) -> String {
    match (app.id.source, app.origin.as_deref()) {
        (SourceKind::Pacman, Some(repo)) if !repo.is_empty() => {
            repo_keeper(repo, system).unwrap_or_else(|| repo.to_string())
        }
        _ => system.to_string(),
    }
}

/// Is this an Arch package from a repository its system's makers do not run?
pub fn third_party(app: &AppSummary, system: &str) -> bool {
    app.id.source == SourceKind::Pacman
        && app.origin.as_deref().is_some_and(|repo| !repo.is_empty() && repo_keeper(repo, system).is_none())
}

/// Is this one of Crumpet's own apps: published by the project that makes Crumpet Market?
fn from_crumpet(id: &AppId) -> bool {
    const MAKER: &str = "OnCrumpet"; // (not shown)
    id.source == SourceKind::GitHub && id.key.split('/').next().is_some_and(|owner| owner.eq_ignore_ascii_case(MAKER))
}

/// The same answers for a copy that is part of the system itself (see
/// `Catalog::is_built_in`): the system brings its new versions, and no store does.
pub fn as_part_of_system(facts: &mut [Fact]) {
    if let Some(updates) = facts.iter_mut().find(|fact| fact.about == About::Updates) {
        *updates = Fact { about: About::Updates, ..fact(Mark::Good, "Updated together with the rest of your system.") };
    }
}

/// The answers for one app and the file that would be installed: its source's, made
/// more exact where more is known, with what the source says of this app alone.
pub fn of_app(app: &AppSummary, option: Option<&InstallOption>, own: Vec<Fact>, system: &str) -> Vec<Fact> {
    let kind = app.id.source;
    // An Arch package is reviewed, built and signed by whoever runs its repository:
    // Arch's packagers for multilib on CachyOS, nobody of the system's for
    // Chaotic-AUR (which builds the AUR's scripts on its own machines).
    let keeper = reviewer(app, system);
    let mut facts = of_source(kind, &keeper);
    if third_party(app, system) {
        let repo = keeper.as_str();
        facts[0] = fact(
            Mark::Risk,
            &format!("Nobody at {system} reviews the {repo} repository. Whoever runs it decides what is in it."),
        );
        let chaotic = repo == "chaotic-aur"; // (not shown)
        facts[1] = match chaotic {
            true => fact(Mark::Note, "Chaotic-AUR builds it from the AUR's script, written by a volunteer."),
            false => fact(Mark::Note, &format!("The {repo} repository builds it.")),
        };
        facts[2] = fact(
            Mark::Note,
            &format!("Checked against the {repo} repository's key before it is installed, where pacman is set up to."),
        );
    }
    // Crumpet's own: "Anyone can publish there" is no warning about whoever made the store
    // the person already trusts. It is no review either, and is not passed off as one.
    if from_crumpet(&app.id) {
        facts[0] = fact(Mark::Note, "Crumpet makes this app, as it makes Crumpet Market. Nobody else has reviewed it.");
    }
    // Whether this very file has a checksum is better than "when one is published".
    // (A maker's website, through its recipe, the same: the recipe says where the
    // checksum is published, or that there is none.)
    let listed = matches!(
        kind,
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg | SourceKind::Own | SourceKind::Recipe
    );
    if let Some(option) = option.filter(|option| listed && option.plan.action != Action::ShowCommand) {
        facts[2] = match plan::checkable_digest(&option.asset) {
            // The page to buy it at, in place of a file. (Files of a signed store
            // without a checksum are left out, so there is one.)
            _ if crate::source::live::buying_page(&option.asset.url).is_some() => fact(
                Mark::Note,
                "Once you have bought it, Crumpet Market checks that the download is the genuine file.",
            ),
            Some(_) => fact(Mark::Good, "Crumpet Market checks that the download is the genuine file."),
            None => fact(Mark::Note, "Crumpet Market cannot check this download. No checksum is published for it."),
        };
        // A Flatpak is sandboxed wherever it was fetched from.
        if option.plan.action == Action::FlatpakBundle {
            facts[3] = fact(Mark::Good, "Sandboxed by Flatpak.");
        }
    }
    // What kind of file it is changes what installing it does, whatever the source.
    if let Some(option) = option.filter(|_| {
        !matches!(
            kind,
            SourceKind::Pacman
                | SourceKind::Apt
                | SourceKind::Dnf
                | SourceKind::Zypper
                | SourceKind::Apk
                | SourceKind::Aur
                | SourceKind::Snap
        )
    }) {
        let format = option.info.format;
        if matches!(format, Format::Deb | Format::Rpm | Format::PacmanPkg | Format::Snap) {
            facts[3] = fact(
                Mark::Risk,
                "Not sandboxed. Installing it needs administrator rights, and it can change the whole system.",
            );
        } else if option.plan.action == Action::AndroidApp {
            // (None is offered where its engine could not: see `teacake::keeps_apart`.)
            // [By Teacake's own description of it, and by its code. Not tried out here.]
            // [What Droidloom shares is by its own documents: these five folders.]
            facts[3] = fact(
                Mark::Note,
                match option.plan.steps.iter().any(|step| step == plan::IN_DROIDLOOM) {
                    true => IN_DROIDLOOM,
                    false => "Teacake's own engine keeps it apart from your files and other apps, and asks before it may use them.",
                },
            );
        } else if matches!(option.plan.action, Action::GooglePlay | Action::SetUpGooglePlay) {
            facts[3] = fact(Mark::Note, IN_DROIDLOOM);
        } else if matches!(format, Format::Apk | Format::ApkBundle) {
            facts[3] = fact(Mark::Good, "Sandboxed by Android. It can only access what you allow.");
        }
        // A package that sets up its maker's own software source is updated by the
        // system from there, as the rest of the system's packages are.
        if let Some(source) =
            option.asset.adds_source.as_deref().filter(|_| option.plan.action == Action::SystemPackage)
        {
            facts[4] = fact(Mark::Good, &format!("Updates with your system, from {source}."));
        }
        // Only fetched, never installed: the next version is fetched the same way.
        if option.plan.action == Action::Reveal {
            facts[4] = fact(Mark::Note, "Crumpet Market downloads new versions. You unpack and run them yourself.");
        }
    }
    // A torrent its maker offers (an image, a large download): the torrent comes
    // from the maker, so its check of every piece is a real one. Nothing in it is
    // installed, opened or kept up to date by the store.
    if let Some(option) = option.filter(|option| kind != SourceKind::Torrent && option.info.format == Format::Torrent) {
        let from = app.origin.clone().filter(|origin| !origin.is_empty()).unwrap_or_else(|| kind.label().to_string());
        facts[2] = fact(
            Mark::Good,
            &format!("The torrent comes from {from}, and every piece is checked against it as it arrives."),
        );
        facts[3] = fact(Mark::Note, "Crumpet Market only downloads it. Nothing in it is opened or installed.");
        facts[4] = fact(Mark::Note, "Crumpet Market cannot update it. A newer version is another download.");
        let _ = option;
    }
    // A maker's own torrent (see `official`): its download by another road, read
    // from its own list of them. Nobody else looked at what is in it, as for any
    // maker's own download.
    if kind == SourceKind::Torrent && app.verified && !app.author.is_empty() {
        let maker = app.author.as_str();
        facts[0] = fact(
            Mark::Note,
            &format!("{maker} made this torrent of its own download. Nobody else reviews what is in it."),
        );
        facts[1] = fact(Mark::Note, &format!("{maker} builds it."));
        facts[2] = fact(Mark::Note, &format!("Every piece is checked against {maker}'s torrent as it arrives."));
        facts[3] = fact(Mark::Note, "Crumpet Market only downloads it. Nothing in it is opened or installed.");
        facts[4] = fact(Mark::Note, "Crumpet Market cannot update it. A newer version is another download.");
    }
    // A snap says for itself whether it is confined, and a Flatpak what it asks to
    // reach: that takes the place of what is said of the source in general.
    let mut own = own;
    // An app from a repository says who looked at it and who built it, which
    // differs from one repository to the next.
    if kind == SourceKind::Repo {
        for slot in [0, 1] {
            if own.first().is_some_and(|said| said.about == IN_ORDER[slot]) {
                facts[slot] = own.remove(0);
            }
        }
    }
    // What Crumpet installed from Amazon Games when it still did that.
    if kind == SourceKind::Amazon {
        for said in own.drain(..) {
            if let Some(slot) = IN_ORDER.iter().position(|about| *about == said.about) {
                facts[slot] = said;
            }
        }
    }
    if matches!(kind, SourceKind::Snap | SourceKind::Flathub | SourceKind::FlatpakStore | SourceKind::OpenStore)
        && !own.is_empty()
    {
        facts[3] = own.remove(0);
    } else if matches!(kind, SourceKind::Flathub | SourceKind::FlatpakStore) {
        // On the app's own page, "shown on its page" would send the person in a circle.
        facts[3] = fact(Mark::Good, "Sandboxed by Flatpak.");
    }
    // Whatever was put in their places, the five are still about the same five things.
    for (fact, about) in facts.iter_mut().zip(IN_ORDER) {
        fact.about = about;
    }
    // Anything else the source says of this one app goes right under that.
    facts.splice(4..4, own);
    // A maker's website Crumpet Market lists, fetched only from the addresses its recipe
    // names: from its maker, whoever that is said to be.
    if kind == SourceKind::Recipe && !app.verified && !app.author.is_empty() {
        let said = format!("Crumpet Market fetches it from {}'s own website.", app.author);
        facts.insert(1, Fact { about: About::Publisher, ..fact(Mark::Good, &said) });
    }
    if app.verified {
        let said = match kind {
            SourceKind::Torrent => format!("Crumpet Market read it from {}'s own list of its torrents.", app.author),
            _ => format!("{} has confirmed that the developer publishes this app.", kind.label()),
        };
        facts.insert(1, Fact { about: About::Publisher, ..fact(Mark::Good, &said) });
    }
    facts
}

/// How far one of a Flatpak's file permissions reaches.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The app's own settings, or something harmless that many share (fonts, themes).
    Own,
    /// Some of the person's own folders, such as Downloads.
    Folders,
    /// Anything not known here: other drives, the system's files, one other app's.
    Elsewhere,
    /// The settings and data of all the person's other apps.
    OtherApps,
    Everything,
}

/// What `entry` ("host", "xdg-download/x:ro") lets the app `id` reach. Only what is
/// known to be harmless is taken for that; anything else is said to reach further.
fn reach_of(id: &str, entry: &str) -> Reach {
    let place = entry.split(':').next().unwrap_or("").trim_end_matches('/');
    // The home folder may be written three ways; then some folders by where they are.
    let place = place.strip_prefix("home/").map_or(place.to_string(), |rest| format!("~/{rest}")); // (not shown)
    let place = [("~/.config", "xdg-config"), ("~/.local/share", "xdg-data"), ("~/.cache", "xdg-cache")] // (not shown)
        .iter()
        .find_map(|(long, short)| {
            let rest = place.strip_prefix(long)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| format!("{short}{rest}"))
        })
        .unwrap_or(place);
    let (top, below) = place.split_once('/').unwrap_or((&place, ""));
    let first = below.split('/').next().unwrap_or("");
    match (top, below) {
        ("host" | "home" | "~", "") | ("", "" | "home" | "var/home") => Reach::Everything, // (not shown)
        ("xdg-config" | "xdg-data" | "xdg-cache" | "xdg-state", "") => Reach::OtherApps,   // (not shown)
        ("~", ".local" | ".var" | ".var/app") => Reach::OtherApps,                         // (not shown)
        // Sockets and the like of the session, not files; "gvfs" is where folders of
        // other computers are.
        ("xdg-run", _) if !below.is_empty() && !first.starts_with("gvfs") => Reach::Own, // (not shown)
        ("", "tmp") => Reach::Own,                                                       // (not shown)
        ("xdg-config", _) if SHARED_SETTINGS.contains(&first) => Reach::Own,             // (not shown)
        ("xdg-data", _) if ["themes", "icons", "fonts"].contains(&first) => Reach::Own,  // (not shown)
        ("xdg-config" | "xdg-data" | "xdg-cache" | "xdg-state", _) if is_its_own(id, first) => Reach::Own, // (not shown)
        ("~", _) if !below.starts_with('.') => Reach::Folders,
        (
            "xdg-download" | "xdg-documents" | "xdg-pictures" | "xdg-music" | "xdg-videos" | "xdg-desktop"
            | "xdg-public-share" | "xdg-templates", // (not shown)
            _,
        ) => Reach::Folders,
        _ => Reach::Elsewhere,
    }
}

/// How the desktop looks (its colours, fonts, themes), which apps of a toolkit read so
/// as to look alike.
const SHARED_SETTINGS: &[&str] =
    &["kdeglobals", "gtk-3.0", "gtk-4.0", "fontconfig", "Kvantum", "qt5ct", "qt6ct", "MangoHud"]; // (not shown)

/// Whether a folder among those apps keep their settings in is the app's own: called
/// what the app is ("GIMP" for org.gimp.GIMP, "google-chrome" for com.google.Chrome).
fn is_its_own(id: &str, folder: &str) -> bool {
    let plain =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let folder = plain(folder);
    let parts: Vec<&str> = id.split('.').collect();
    let Some(last) = parts.last().filter(|_| !folder.is_empty()) else { return false };
    let maker = parts.get(1).copied().unwrap_or("");
    folder == plain(last) || folder == plain(id) || folder == plain(&format!("{maker}{last}"))
}

/// What a Flatpak may reach beyond its sandbox, from the permissions Flathub lists for
/// the app `id`: `filesystems` ("host", "home:ro", "xdg-download"), `devices` ("all",
/// "dri"), `shared` ("network", "ipc"), `sockets` ("wayland", "session-bus") and `talks`,
/// the programs of the session it may give orders to. One fact, that it is sandboxed, with what it asks for under it:
/// always its files and the network, so that "its permissions" is never left for the
/// person to look up.
pub fn of_flatpak(
    id: &str,
    filesystems: &[String],
    devices: &[String],
    shared: &[String],
    sockets: &[String],
    talks: &[String],
) -> Vec<Fact> {
    // ("!host" takes a permission away.)
    let reaches: Vec<(Reach, &String)> =
        filesystems.iter().filter(|entry| !entry.starts_with('!')).map(|entry| (reach_of(id, entry), entry)).collect();
    let any = |wanted: Reach| reaches.iter().any(|(reach, _)| *reach == wanted);
    let asks = |mark: Mark, about: &'static str, text: &str| Permission { mark, about, text: text.to_string() };
    let all: Vec<&String> =
        reaches.iter().filter(|(reach, _)| *reach == Reach::Everything).map(|(_, entry)| *entry).collect();
    let mut permissions = Vec::new();
    // Flatpak's own helper, and the one that starts the session's services: whoever may
    // ask them something can have any command run as the person, sandbox or not. So can
    // whoever has a whole bus, which has no list of whom it may ask.
    let whole_bus = sockets.iter().any(|socket| ["session-bus", "system-bus"].contains(&socket.as_str())); // (not shown)
    let runs_outside = whole_bus
        || talks.iter().any(|name| {
            let name = name.trim_end_matches(".*"); // (not shown)
            ["org.freedesktop.Flatpak", "org.freedesktop.systemd1"] // (not shown)
                .iter()
                .any(|helper| {
                    *helper == name || name == "*" || helper.strip_prefix(name).is_some_and(|r| r.starts_with('.'))
                })
        });
    if runs_outside {
        permissions.push(asks(
            Mark::Risk,
            COMMANDS,
            "It can run programs outside its sandbox, which can do whatever you can.",
        ));
    }
    permissions.push(if !all.is_empty() {
        match all.iter().all(|entry| entry.ends_with(":ro")) {
            // (not shown)
            true => asks(Mark::Risk, FILES, "It can read all your files."),
            false => asks(Mark::Risk, FILES, "It can read and change all your files."),
        }
    } else if any(Reach::OtherApps) {
        asks(Mark::Risk, FILES, "It can reach the settings and data of your other apps.")
    } else if any(Reach::Elsewhere) {
        asks(Mark::Note, FILES, "It can reach other folders on your computer.")
    } else if any(Reach::Folders) {
        asks(Mark::Note, FILES, "It can reach some of your folders, such as Downloads or Pictures.")
    } else {
        asks(Mark::Good, FILES, "It can only open the files you choose.")
    });
    permissions.push(match shared.iter().any(|what| what == "network") {
        true => asks(Mark::Note, NETWORK, "It can use the network."),
        false => asks(Mark::Good, NETWORK, "It cannot use the network."),
    });
    if devices.iter().any(|device| device == "all") {
        permissions.push(asks(Mark::Note, DEVICES, "It can use every device, such as the camera."));
    }
    // Sandboxed all the same, but a sandbox with all the person's files in it holds little.
    let mark = if permissions.iter().any(|p| p.mark == Mark::Risk) { Mark::Note } else { Mark::Good };
    vec![Fact { permissions, ..fact(mark, "Sandboxed. It can reach only what it has permission for.") }]
}

pub const FILES: &str = "Files";
pub const NETWORK: &str = "Network";
pub const DEVICES: &str = "Devices";
pub const COMMANDS: &str = "Programs";

/// Whether a snap is held in, from the `confinement` the Snap Store lists for it:
/// "strict", or "classic" and "devmode", which are not held in at all.
pub fn of_snap(confinement: &str) -> Vec<Fact> {
    let held_in = match confinement {
        "strict" => true,
        "classic" | "devmode" => false,
        _ => return Vec::new(),
    };
    vec![if held_in {
        fact(Mark::Good, "Sandboxed. This snap is confined to the access it declares.")
    } else {
        fact(Mark::Risk, "Not sandboxed. This snap has full access to your system.")
    }]
}

/// Whether an Ubuntu Touch app is held in, from the permissions OpenStore lists for it.
pub fn of_click(permissions: &[String]) -> Vec<Fact> {
    // (Without the first, the lists of files it may read and write do not matter.)
    vec![match permissions.iter().any(|permission| permission == "unconfined") {
        true => fact(Mark::Risk, "Not sandboxed. It can reach everything on this phone that you can."),
        false => fact(Mark::Good, "Sandboxed by Ubuntu Touch. It can only access what you allow."),
    }]
}

/// Is `system` (a platform's `os_name`) Android, on a phone or a TV?
fn on_android(system: &str) -> bool {
    system.starts_with("Android") // (not shown)
}

/// What to say before the first install from a source where nobody checks what is
/// published: a title and the explanation. `None` for the sources that need no such
/// word. On Android (`system` as for [`of_source`]) Android holds every app apart,
/// which is said rather than "runs without a sandbox".
pub fn before_first_install(kind: SourceKind, system: &str) -> Option<(String, String)> {
    let text = match kind {
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg if on_android(system) => format!(
            "{} has no review process. The app comes straight from the developer. Android keeps it apart from your other apps, and it can use only what you allow, but install only what you trust.",
            kind.label()
        ),
        SourceKind::Aur => "The AUR is not a store. It holds build scripts that Arch users share with each other, and nobody reviews them before they appear. The script runs on this computer and installs with administrator rights. Install only what you trust.".to_string(),
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg => format!(
            "{} has no review process. The file comes straight from the developer and runs without a sandbox, so it can do whatever you can. Install only what you trust.",
            kind.label()
        ),
        SourceKind::Itch if on_android(system) => "itch.io has no review process. Anyone can put a game there. Android keeps it apart from your other apps, and it can use only what you allow, but install only what you trust.".to_string(),
        SourceKind::Itch => "itch.io has no review process. Anyone can put a game there, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::AppImageHub => "AppImageHub is a list of apps that come straight from their developers. Each is checked to start, but nobody reviews what it does, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::Torrent => "Nobody reviews a torrent, and anyone can make one and name it anything. The download is checked against the torrent, which does not prove the files are what their names say. Programs from torrents are a common way for malware to spread. Open only what you trust.".to_string(),
        SourceKind::Own => "This app is on a list you added yourself. Nobody but the list's keeper vouches for it, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::Recipe => "Crumpet Market fetches this app from its maker's website by following a shared recipe. Nobody checks the app itself, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::AddOns => "Other players make add-ons, and nobody has to review one before it appears. Most run as part of their game, without a sandbox, so they can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::Extensions => "Others make these add-ons, not the maker of the app. An add-on runs as part of its app, so it can do whatever the app can. Install only what you trust.".to_string(),
        _ => return None,
    };
    let title = match kind {
        SourceKind::Torrent => "Your first torrent".to_string(),
        SourceKind::AddOns => "Your first game add-on".to_string(),
        SourceKind::Extensions => "Your first app add-on".to_string(),
        _ => format!("Your first install from {}", kind.label()),
    };
    Some((title, text))
}

/// The same before the first Android app from such a source on a Linux, where Teacake holds it
/// apart. It says nothing of that source's other files, which are asked about on their own.
/// `None` for the sources that need no such word, and for those that are not a project's own
/// releases: what is said before anything else from them ([`before_first_install`]) goes for
/// this too.
pub fn before_first_android_app(kind: SourceKind) -> Option<(String, String)> {
    let text = format!(
        "{} has no review process. The app comes straight from the developer. Teacake keeps it apart from your files, but install only what you trust.",
        kind.label()
    );
    kind.is_forge().then(|| (format!("Your first Android app from {}", kind.label()), text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_read_as_cents_in_any_money() {
        assert_eq!(price_cents("$17.99"), Some(1799));
        assert_eq!(price_cents("17,99 €"), Some(1799));
        assert_eq!(price_cents("1.299,00 zł"), Some(129_900));
        assert_eq!(price_cents("$1,299"), Some(129_900));
        assert_eq!(price_cents("Free"), Some(0));
        assert_eq!(price_cents("¥ 7,800"), Some(780_000));
        assert_eq!(price_cents("soon"), None);
    }

    fn shop(kind: SourceKind, price: &str) -> Candidate {
        Candidate { kind: Some(kind), price: price.to_string(), ..Candidate::default() }
    }

    /// Cyberpunk 2077 at $59.99 on Steam, which Valve has tested here, and $17.99 on
    /// GOG: Steam is best, unless the person asked for the lowest price.
    #[test]
    fn the_lowest_price_wins_only_where_the_person_asked_for_it() {
        let both = [shop(SourceKind::Steam, "$59.99"), shop(SourceKind::Gog, "$17.99")];
        let steam_first = merit(SourceKind::Steam) >= merit(SourceKind::Gog);
        let usual = best_here(&both, false).unwrap();
        assert_eq!(usual, (if steam_first { 0 } else { 1 }, BestBecause::Merit));
        assert_eq!(best_here(&both, true).unwrap(), (1, BestBecause::LowestPrice));
        // Owned is already paid for: the cheapest of all, setting or not.
        let mut owned = both.clone();
        owned[0].owned = true;
        assert_eq!(best_here(&owned, true).unwrap(), (0, BestBecause::Owned));
        // And installed comes before all.
        let mut installed = both.clone();
        installed[0].installed = true;
        assert_eq!(best_here(&installed, true).unwrap(), (0, BestBecause::Installed));
    }

    /// Andrew's rules (2026-12-19): the system's own repositories lead, then Flathub,
    /// then a maker's own package (Chrome's .deb from its recipe, which may break when
    /// its maker's site changes), then the AUR; a Windows build through Proton is last
    /// of all. Installed, any comes first. On a system that is one image, Flathub
    /// leads over its packages, which are layered on and need a restart.
    #[test]
    fn the_systems_repositories_lead_then_flathub_then_a_makers_package() {
        let repos = [shop(SourceKind::Flathub, ""), shop(SourceKind::Apt, "")];
        assert_eq!(best_here(&repos, false).unwrap().0, 1, "the system's own first");
        assert_eq!(best_here_on(&repos, false, true).unwrap().0, 0, "Flathub first on an image system");
        let phone = [shop(SourceKind::GitHub, ""), shop(SourceKind::OpenStore, "")];
        assert_eq!(best_here_on(&phone, false, true).unwrap().0, 1, "the one made for the phone");
        let aur = [shop(SourceKind::Aur, ""), shop(SourceKind::Recipe, ""), shop(SourceKind::Pacman, "")];
        assert_eq!(best_here(&aur, false).unwrap().0, 2);
        assert_eq!(best_here(&aur[..2], false).unwrap().0, 1, "a maker's package over the AUR");
        let both = [shop(SourceKind::Recipe, ""), shop(SourceKind::Flathub, "")];
        assert_eq!(best_here(&both, false).unwrap(), (1, BestBecause::Merit));
        assert_eq!(best_here(&both, true).unwrap().0, 1, "with the lowest price asked for too");
        let mut installed = both.clone();
        installed[0].installed = true;
        assert_eq!(best_here(&installed, false).unwrap(), (0, BestBecause::Installed));
        let mut proton = shop(SourceKind::Winget, "");
        proton.through_proton = true;
        for native in [SourceKind::Recipe, SourceKind::Flathub, SourceKind::Apt, SourceKind::GitHub] {
            let pair = [proton.clone(), shop(native, "")];
            assert_eq!(best_here(&pair, false).unwrap().0, 1, "{native:?} before a Windows build");
        }
    }

    /// LibreOffice at $4.59 in the Microsoft Store and free from winget, as a Windows
    /// test run found it: the free one is best, though the Store does more to keep
    /// the person safe. Installed or owned, the paid one still comes first.
    #[test]
    fn a_paid_copy_never_leads_over_the_same_app_given_away() {
        let both = [shop(SourceKind::MicrosoftStore, "$4.59"), shop(SourceKind::Winget, "")];
        assert!(merit(SourceKind::MicrosoftStore) > merit(SourceKind::Winget), "the rule is what decides here");
        assert_eq!(best_here(&both, false).unwrap(), (1, BestBecause::Merit));
        assert_eq!(best_here(&both, true).unwrap().0, 1);
        let krita = [shop(SourceKind::MicrosoftStore, "$14.99"), shop(SourceKind::Winget, "Free")];
        assert_eq!(best_here(&krita, false).unwrap().0, 1);
        let mut owned = both.clone();
        owned[0].owned = true;
        assert_eq!(best_here(&owned, false).unwrap(), (0, BestBecause::Owned));
        // A torrent given away is no reason: only its name ties it to the app.
        let torrent = [shop(SourceKind::Steam, "$9.99"), shop(SourceKind::Torrent, "")];
        assert_eq!(best_here(&torrent, false).unwrap().0, 0);
        // Where a shop does not say its price, it is not taken for a paid one.
        let unsaid = [shop(SourceKind::MicrosoftStore, ""), shop(SourceKind::Winget, "")];
        assert_eq!(best_here(&unsaid, false).unwrap().0, 0);
    }

    /// Between two alike, the cheaper; at the same price, the first; a Windows version
    /// through Proton never before one made for here, however cheap.
    #[test]
    fn price_breaks_a_tie_and_never_beats_a_version_made_for_here() {
        let tie = [shop(SourceKind::Gog, "$19.99"), shop(SourceKind::Gog, "$9.99")];
        assert_eq!(best_here(&tie, false).unwrap(), (1, BestBecause::Merit));
        let same = [shop(SourceKind::Gog, "$9.99"), shop(SourceKind::Gog, "$9.99")];
        assert_eq!(best_here(&same, true).unwrap(), (0, BestBecause::Merit));
        let mut proton = shop(SourceKind::Winget, "Free");
        proton.through_proton = true;
        let made_here = shop(SourceKind::Gog, "$9.99");
        assert_eq!(best_here(&[proton.clone(), made_here.clone()], true).unwrap().0, 1);
        // Nothing that does not install here is ever best.
        let mut nothing = shop(SourceKind::Flathub, "");
        nothing.unusable = true;
        assert_eq!(best_here(&[nothing, made_here], false).unwrap().0, 1);
        // A torrent is never best, and has no price to weigh.
        let torrent = [shop(SourceKind::Torrent, ""), shop(SourceKind::Flathub, "")];
        assert_eq!(best_here(&torrent, true).unwrap().0, 1);
        assert_eq!(best_here(&torrent, false).unwrap().0, 1);
        assert_eq!(cost(&torrent[0]), None);
        // A maker's own torrent is weighed as its download: before a torrent from
        // anywhere, and by the usual rules beside the rest.
        let official = Candidate { official: true, ..shop(SourceKind::Torrent, "") };
        assert_eq!(best_here(&[shop(SourceKind::Torrent, ""), official.clone()], false).unwrap().0, 1);
        assert_eq!(best_here(&[official, shop(SourceKind::Torrent, "")], true).unwrap().0, 0);
        // A free software source asks nothing: cheaper than a shop.
        let free = [shop(SourceKind::Steam, "$4.99"), shop(SourceKind::Flathub, "")];
        assert_eq!(best_here(&free, true).unwrap(), (1, BestBecause::LowestPrice));
    }

    /// A maker's own torrent is said to be its, from its own list, and nobody's
    /// review is claimed for it; one from anywhere is said to be anyone's.
    #[test]
    fn a_makers_own_torrent_is_trusted_as_its_download() {
        let mut app =
            AppSummary::new(crate::model::AppId::new(SourceKind::Torrent, "a".repeat(40)), "Debian".to_string());
        app.author = "Debian".to_string();
        app.verified = true;
        let facts = of_app(&app, None, Vec::new(), "Arch Linux");
        let said: Vec<&str> = facts.iter().map(|fact| fact.text.as_str()).collect();
        assert!(
            said.contains(&"Debian made this torrent of its own download. Nobody else reviews what is in it."),
            "{said:?}"
        );
        assert!(said.contains(&"Crumpet Market read it from Debian's own list of its torrents."), "{said:?}");
        assert!(facts.iter().all(|fact| fact.mark != Mark::Risk), "{said:?}");
        let anyone = of_app(&AppSummary { verified: false, ..app }, None, Vec::new(), "Arch Linux");
        assert!(anyone.iter().any(|fact| fact.text.starts_with("Nobody reviews a torrent")));
    }

    /// Every source there is something to say of (see `of_source`).
    fn all() -> impl Iterator<Item = SourceKind> {
        SourceKind::ALL.into_iter().filter(|kind| !matches!(kind, SourceKind::Retro | SourceKind::Elsewhere))
    }

    #[test]
    fn every_source_says_five_things_in_whole_sentences() {
        for kind in all() {
            let facts = of_source(kind, "Arch Linux");
            assert_eq!(facts.len(), 5, "{kind:?}");
            assert!(facts.iter().all(|fact| fact.text.ends_with('.')), "{kind:?}");
        }
        // Whoever does a thing is named: the system for its own packages, the store
        // for what it hands over.
        let said = |kind| of_source(kind, "Arch Linux").into_iter().map(|fact| fact.text).collect::<Vec<_>>();
        assert_eq!(said(SourceKind::Pacman)[0], "Arch Linux's packagers review every package.");
        assert_eq!(said(SourceKind::Pacman)[2], "Signed by Arch Linux and checked before it is installed.");
        assert_eq!(said(SourceKind::Flathub)[2], "Signed by Flathub and checked before it is installed.");
        assert_eq!(said(SourceKind::Steam)[2], "The download is verified by Steam.");
        assert_eq!(said(SourceKind::Steam)[4], "Steam updates it.");
        assert_eq!(
            said(SourceKind::Codeberg)[1],
            "Codeberg does not build it. The file comes straight from the developer."
        );
    }

    #[test]
    fn a_word_comes_first_only_where_nobody_checks_and_nothing_holds_the_app_in() {
        for kind in all() {
            let facts = of_source(kind, "Arch Linux");
            let unchecked = facts[0].mark == Mark::Risk || kind == SourceKind::Recipe;
            let loose = facts[3].mark == Mark::Risk;
            assert_eq!(before_first_install(kind, "Arch Linux").is_some(), unchecked && loose, "{kind:?}");
        }
        assert!(before_first_install(SourceKind::GitLab, "Arch Linux")
            .unwrap()
            .1
            .starts_with("GitLab has no review process."));
        // On Android, Android holds the app apart: never "without a sandbox" there.
        let android = before_first_install(SourceKind::GitHub, "Android TV").unwrap().1;
        assert!(android.contains("Android keeps it apart") && !android.contains("without a sandbox"), "{android}");
        // Nor on a Linux, for an Android app. (A list somebody added has its own word, for all it has.)
        let through = before_first_android_app(SourceKind::Codeberg).unwrap();
        assert!(
            through.1.contains("Teacake keeps it apart") && !through.1.contains("without a sandbox"),
            "{through:?}"
        );
        assert!(before_first_android_app(SourceKind::FDroid).is_none());
        assert!(
            before_first_android_app(SourceKind::Own).is_none() && before_first_install(SourceKind::Own, "").is_some()
        );
        let reach = &of_source(SourceKind::GitHub, "Android")[3];
        assert!(reach.text.starts_with("Sandboxed by Android"), "{}", reach.text);
        // A model on Android is fetched by the app that runs it: not said to be checked here.
        let model = |system| of_source(SourceKind::HuggingFace, system)[2].mark;
        assert_eq!((model("Arch Linux"), model("Android")), (Mark::Good, Mark::Note));
    }

    #[test]
    fn the_lines_follow_the_file_that_would_be_installed() {
        use crate::asset::{AssetInfo, TargetArch, TargetOs};
        use crate::model::{AppId, Asset};
        use crate::platform::{Os, Platform};
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let with = |name: &str, format: Format, own: Vec<Fact>, source: SourceKind, sets_up: Option<&str>| {
            let info = AssetInfo {
                format,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Any,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            };
            let asset = Asset {
                name: name.to_string(),
                size: 1,
                url: String::new(),
                digest: None,
                info: Some(info.clone()),
                adds_source: sets_up.map(str::to_string),
                classic: false,
            };
            let plan = plan::plan(&asset, &info, &platform);
            let verdict = crate::compat::evaluate(&info, &platform);
            let option = InstallOption { asset, info, verdict, plan };
            let app = AppSummary::new(AppId::new(source, "owner/app"), "App".to_string());
            of_app(&app, Some(&option), own, "Debian").into_iter().map(|fact| fact.text).collect::<Vec<String>>()
        };
        let said =
            |name: &str, format: Format, own: Vec<Fact>, source: SourceKind| with(name, format, own, source, None);
        // A package for the system, from GitHub: administrator rights, the whole system.
        let deb = said("app.deb", Format::Deb, Vec::new(), SourceKind::GitHub);
        assert!(deb[3].starts_with("Not sandboxed. Installing it needs administrator rights"), "{deb:?}");
        assert_eq!(deb[4], "Crumpet Market updates it, based on your settings.");
        // A maker's package that sets up the maker's own software source: updated by
        // the system, from there.
        let chrome = with("chrome.deb", Format::Deb, Vec::new(), SourceKind::Recipe, Some("dl.google.com"));
        assert_eq!(chrome[4], "Updates with your system, from dl.google.com.");
        // An Android app on a Linux is not on Android, and is not said to be.
        let mut linux = platform.clone();
        linux.linux.as_mut().unwrap().android = true;
        let info = crate::asset::classify("game.apk").unwrap();
        let asset = Asset {
            name: "game.apk".to_string(),
            size: 1,
            url: String::new(),
            digest: None,
            info: Some(info.clone()),
            adds_source: None,
            classic: false,
        };
        let plan = plan::plan(&asset, &info, &linux);
        assert_eq!(plan.action, Action::AndroidApp);
        assert!(!plan.steps.iter().any(|step| step.starts_with("Android asks")), "{:?}", plan.steps);
        let verdict = crate::compat::through_teacake(&info, &linux);
        let game = InstallOption { asset, info, verdict, plan };
        let app = AppSummary::new(AppId::new(SourceKind::FDroid, "org.example.mines"), "Mines");
        let kept = &of_app(&app, Some(&game), Vec::new(), "")[3];
        assert!(kept.mark == Mark::Note && kept.text.starts_with("Teacake's own engine"), "{}", kept.text);
        // In Droidloom it is another matter, and is said to be.
        linux.linux.as_mut().unwrap().droidloom = true;
        let plan = plan::plan(&game.asset, &game.info, &linux);
        let kept = &of_app(&app, Some(&InstallOption { plan, ..game }), Vec::new(), "")[3];
        assert!(kept.mark == Mark::Note && kept.text.contains("Droidloom") && kept.text.contains("Documents"));
        // An archive is unpacked and kept up to date on Linux, and only fetched elsewhere.
        let archive = said("app.tar.gz", Format::Archive, Vec::new(), SourceKind::GitHub);
        assert_eq!(archive[3], "Not sandboxed. It can access your files and anything else you can.");
        assert_eq!(archive[4], "Crumpet Market updates it, based on your settings.");
        let windows = Platform::preset("windows-x64").unwrap();
        let info = crate::asset::classify("app-windows-x64.zip").unwrap();
        let asset = Asset {
            name: "app-windows-x64.zip".to_string(),
            size: 1,
            url: String::new(),
            digest: None,
            info: Some(info.clone()),
            adds_source: None,
            classic: false,
        };
        let plan = plan::plan(&asset, &info, &windows);
        let verdict = crate::compat::evaluate(&info, &windows);
        let fetched = InstallOption { asset, info, verdict, plan };
        let app = AppSummary::new(AppId::new(SourceKind::GitHub, "owner/app"), "App");
        let kept = &of_app(&app, Some(&fetched), Vec::new(), "Windows 11")[4];
        assert_eq!(kept.text, "Crumpet Market downloads new versions. You unpack and run them yourself.");
        // A snap's own confinement takes the place of the Snap Store's general line.
        let snap = said("app", Format::SnapStore, of_snap("classic"), SourceKind::Snap);
        assert_eq!(snap.len(), 5);
        assert_eq!(snap[3], "Not sandboxed. This snap has full access to your system.");
        assert_eq!(snap[4], "Updates by itself in the background. You do not need to do anything.");
        assert!(of_snap("strict")[0].text.starts_with("Sandboxed.") && of_snap("").is_empty());
    }

    #[test]
    fn a_flatpak_says_what_it_may_reach() {
        let asks = |files: &[&str], devices: &[&str], shared: &[&str]| -> (Mark, Vec<(Mark, &'static str, String)>) {
            let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<String>>();
            let mut facts = of_flatpak("org.example.App", &owned(files), &owned(devices), &owned(shared), &[], &[]);
            assert_eq!(facts.len(), 1, "one fact, with the permissions under it");
            let fact = facts.remove(0);
            assert_eq!(fact.text, "Sandboxed. It can reach only what it has permission for.");
            (fact.mark, fact.permissions.into_iter().map(|p| (p.mark, p.about, p.text)).collect())
        };
        // All files and every device: sandboxed in name, and said to be worth a look.
        let (mark, wide) = asks(&["xdg-config/GIMP:create", "host"], &["all"], &["ipc", "network"]);
        assert_eq!(mark, Mark::Note);
        assert_eq!(
            wide,
            [
                (Mark::Risk, "Files", "It can read and change all your files.".to_string()),
                (Mark::Note, "Network", "It can use the network.".to_string()),
                (Mark::Note, "Devices", "It can use every device, such as the camera.".to_string()),
            ]
        );
        assert_eq!(asks(&["home:ro"], &["dri"], &[]).1[0].2, "It can read all your files.");
        // Some folders, no network.
        let (mark, some) = asks(&["xdg-download", "/tmp"], &[], &[]);
        assert_eq!(mark, Mark::Good);
        assert_eq!(
            some[0],
            (Mark::Note, "Files", "It can reach some of your folders, such as Downloads or Pictures.".to_string())
        );
        assert_eq!(some[1], (Mark::Good, "Network", "It cannot use the network.".to_string()));
        // Its own settings folder is not one of the person's.
        assert_eq!(asks(&["xdg-config/app:create"], &["dri"], &[]).1[0].2, "It can only open the files you choose.");
    }

    #[test]
    fn a_flatpak_only_opens_chosen_files_where_every_permission_is_known_to_be_harmless() {
        let said = |files: &[&str], talks: &[&str]| -> Vec<(Mark, String)> {
            let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<String>>();
            let facts = of_flatpak("org.gimp.GIMP", &owned(files), &[], &[], &[], &owned(talks));
            facts[0].permissions.iter().map(|p| (p.mark, p.text.clone())).collect()
        };
        let harmless = [
            "xdg-config/GIMP",
            "/tmp",
            "xdg-config/kdeglobals:ro",
            "xdg-run/pipewire-0",
            "xdg-data/themes:ro",
            "!host",
        ];
        assert_eq!(said(&harmless, &["org.freedesktop.Notifications"])[0].0, Mark::Good);
        // Drives, the system's own files, one other app's, and anything not known here.
        for wide in ["/run/media", "/media:ro", "/mnt", "host-os", "host-etc", "xdg-data/other-app", "xdg-new"] {
            let first = said(&["xdg-download", wide], &[]).remove(0);
            assert_eq!(first, (Mark::Note, "It can reach other folders on your computer.".to_string()), "{wide}");
        }
        for apps in ["xdg-config", "xdg-data:ro", "~/.config", "home/.var/app"] {
            let first = said(&[apps], &[]).remove(0);
            assert_eq!(first.0, Mark::Risk, "{apps}");
            assert!(first.1.contains("your other apps"), "{apps}");
        }
        for all in ["/", "/home", "~", "home"] {
            assert_eq!(said(&[all], &[])[0].1, "It can read and change all your files.", "{all}");
        }
        for folder in ["home/Games", "~/Games", "xdg-public-share", "xdg-templates"] {
            assert!(said(&[folder], &[])[0].1.contains("some of your folders"), "{folder}");
        }
        // Leave to have commands run for it comes before everything else.
        for talk in ["org.freedesktop.Flatpak", "org.freedesktop.*", "*"] {
            let first = said(&[], &[talk]).remove(0);
            assert_eq!(first.0, Mark::Risk, "{talk}");
            assert!(first.1.contains("outside its sandbox"), "{talk}");
        }
        assert_eq!(said(&[], &["org.freedesktop.FlatpakX"]).len(), 2);
    }

    #[test]
    fn an_arch_package_is_reviewed_by_whoever_runs_its_repository() {
        use crate::model::AppId;
        let from = |repo: &str| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Pacman, "steam"), "Steam".to_string());
            app.origin = Some(repo.to_string());
            app
        };
        // Arch's multilib on CachyOS is Arch's; CachyOS's own is CachyOS's.
        assert_eq!(reviewer(&from("multilib"), "CachyOS"), "Arch Linux");
        assert_eq!(reviewer(&from("cachyos-extra-v3"), "CachyOS"), "CachyOS");
        let facts = of_app(&from("multilib"), None, Vec::new(), "CachyOS");
        assert_eq!(facts[0].text, "Arch Linux's packagers review every package.");
        // Chaotic-AUR is nobody's of Arch's: not reviewed, said who builds it.
        let chaotic = from("chaotic-aur");
        assert!(third_party(&chaotic, "Arch Linux") && !third_party(&from("extra"), "Arch Linux"));
        let facts = of_app(&chaotic, None, Vec::new(), "Arch Linux");
        assert_eq!(facts[0].mark, Mark::Risk);
        assert_eq!(
            facts[0].text,
            "Nobody at Arch Linux reviews the chaotic-aur repository. Whoever runs it decides what is in it."
        );
        assert_eq!(facts[1].text, "Chaotic-AUR builds it from the AUR's script, written by a volunteer.");
        let briefs: Vec<String> = crate::advice::verdict(&facts, SourceKind::Pacman, &reviewer(&chaotic, "Arch Linux"))
            .into_iter()
            .map(|brief| brief.text)
            .collect();
        assert_eq!(briefs[0], "Not reviewed");
        // Manjaro's core is Manjaro's.
        assert_eq!(reviewer(&from("core"), "Manjaro Linux"), "Manjaro Linux");
    }

    #[test]
    fn crumpets_own_app_is_said_to_be_that_and_not_to_be_reviewed() {
        let page = |key: &str| {
            let app = AppSummary::new(AppId::new(SourceKind::GitHub, key), "Browser".to_string());
            let facts = of_app(&app, None, Vec::new(), "Crumpet OS");
            let brief = crate::advice::verdict(&facts, SourceKind::GitHub, "").remove(0);
            (facts[0].mark, facts[0].text.clone(), brief.mark, brief.text)
        };
        let (mark, text, brief_mark, brief) = page("OnCrumpet/Crumpet-Browser");
        assert_eq!((mark, brief_mark, brief.as_str()), (Mark::Note, Mark::Note, "Made by Crumpet"));
        assert!(text.contains("Nobody else has reviewed it"), "{text}");
        // In the system's own image, the system brings its updates, and that is all that differs.
        let app = AppSummary::new(AppId::new(SourceKind::GitHub, "OnCrumpet/Crumpet-Browser"), "Browser".to_string());
        let fetched = of_app(&app, None, Vec::new(), "Crumpet OS");
        let mut built_in = fetched.clone();
        as_part_of_system(&mut built_in);
        assert_eq!(built_in[4].text, "Updated together with the rest of your system.");
        assert_eq!(built_in[..4], fetched[..4]);
        // Anyone else's copy of it is anyone's.
        for other in ["someone/Crumpet-Browser", "OnCrumpets/Crumpet-Browser"] {
            assert_eq!((page(other).0, page(other).3.as_str()), (Mark::Risk, "Not reviewed"), "{other}");
        }
    }

    /// A game played in a browser, on a membership, is on nobody's device.
    #[test]
    fn a_game_to_have_is_better_than_the_same_one_streamed() {
        let steam = Candidate { kind: Some(SourceKind::Steam), price: "$19.99".into(), ..Default::default() };
        let streamed = Candidate { kind: Some(SourceKind::XboxCloud), ..Default::default() };
        for lowest_price in [false, true] {
            let best = best_here_on(&[streamed.clone(), steam.clone()], lowest_price, false).unwrap();
            assert_eq!(best.0, 1, "{lowest_price}");
        }
    }

    #[test]
    fn a_third_party_repository_ranks_as_a_makers_own_source() {
        let chaotic = Candidate { third_party: true, ..shop(SourceKind::Pacman, "") };
        // Flathub above it, as above a maker's own package; the AUR below it.
        let (at, _) = best_here(&[chaotic.clone(), shop(SourceKind::Flathub, "")], false).unwrap();
        assert_eq!(at, 1);
        let (at, _) = best_here(&[shop(SourceKind::Aur, ""), chaotic], false).unwrap();
        assert_eq!(at, 1);
        // Arch's own repositories still lead over Flathub.
        let (at, _) = best_here(&[shop(SourceKind::Flathub, ""), shop(SourceKind::Pacman, "")], false).unwrap();
        assert_eq!(at, 1);
    }
}
