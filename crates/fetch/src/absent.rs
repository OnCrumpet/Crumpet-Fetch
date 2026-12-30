//! What a search says when the app that was typed is not to be had on this device.
//!
//! Someone who types "davinci resolve" was shown Kdenlive, and "waze" on a computer
//! brought up a programmer's tool called wazero, with no word that the app itself is
//! not there. This works out which of four things can be said, and says nothing where
//! none of them is known to be true:
//!
//! * no source has it for this device (a short list kept by hand, `data/absent.json`),
//! * it is there for other devices only (the same list, and the lists of well-known
//!   apps: `essentials`, `alike`, and the names known on Google Play),
//! * it has closed (the list by hand),
//! * no app of that name was found at all.
//!
//! The name alone cannot tell the first two: small projects on code hosts are called
//! "waze" and "davinci-resolve", so a rule by name would be silent just there. And a
//! source that has the app itself always ends the remark, so that an entry nobody has
//! taken out does no harm.

use crate::catalog::{SearchOutcome, NOT_HERE};
use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::{Arch, FormFactor, Os, Platform};
use serde::Deserialize;
use std::sync::OnceLock;

/// The app that was typed is not to be had here, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Absent {
    /// What its makers call it; for a name nobody knows, what was typed.
    pub name: String,
    pub why: Why,
    /// Its makers' own page, where the list has one: an `https` address.
    pub site: Option<String>,
    /// What the results beside this are.
    pub beside: Beside,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// No source has it for this device, though its makers do, on their own page.
    NoSource,
    /// No source has it for this device, and neither have its makers: they have it for
    /// these.
    MadeFor(Vec<Device>),
    /// The sources have it for these devices, of which this is none. (Never "only"
    /// these: the lists it is known from are not everything the sources have.)
    OfferedFor(Vec<Device>),
    /// Its makers ended it, in this year, and moved people to another app.
    Closed { by: String, year: u16, now: String },
    /// No app of that name was found.
    Unknown,
}

/// What the results are that stand beside such a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// Each does the same job.
    SameJob,
    /// The first do the same job, and the rest are only what else matched.
    SameJobFirst,
    /// What matched best of what was typed, and no more is known of them.
    Closest,
}

/// A kind of device an app can be for, as people call it.
/// In the order they are named in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Windows,
    MacOs,
    Linux,
    Android,
    Ios,
}

impl Device {
    /// (Android is said of phones: a TV's build of an app often goes by another name,
    /// which the lists do not have.)
    pub fn label(self) -> &'static str {
        match self {
            Device::Android => "Android phones",
            Device::Windows => "Windows",
            Device::MacOs => "Mac",
            Device::Linux => "Linux",
            Device::Ios => "iPhone",
        }
    }

    fn of(platform: &Platform) -> Device {
        match platform.os {
            Os::Android => Device::Android,
            Os::Windows => Device::Windows,
            Os::MacOs => Device::MacOs,
            Os::Linux => Device::Linux,
            Os::Ios => Device::Ios,
        }
    }

    /// The device a source's apps are for, where all of them are for one.
    fn served_by(source: SourceKind) -> Option<Device> {
        use SourceKind::*;
        match source {
            GooglePlay | FDroid => Some(Device::Android),
            Winget | MicrosoftStore => Some(Device::Windows),
            Homebrew | MacAppStore => Some(Device::MacOs),
            Flathub | Snap | Aur | Pacman | Apt | Dnf | Zypper | Apk => Some(Device::Linux),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Entry {
    name: String,
    #[serde(default)]
    words: Vec<String>,
    makers: Vec<String>,
    #[serde(default, rename = "for")]
    made_for: Vec<Device>,
    #[serde(default)]
    site: Option<String>,
    #[serde(default)]
    closed: Option<Closed>,
    /// Who says so. Not shown: kept for whoever looks after the list.
    #[cfg_attr(not(test), allow(dead_code))]
    #[serde(default)]
    from: String,
}

#[derive(Debug, Deserialize)]
struct Closed {
    by: String,
    year: u16,
    now: String,
}

fn parse(json: &str) -> Option<Vec<Entry>> {
    #[derive(Deserialize)]
    struct File {
        apps: Vec<Entry>,
    }
    serde_json::from_str::<File>(json).ok().map(|file| file.apps)
}

/// The bundled list. A broken file means no remarks, not a store that will not start.
fn entries() -> &'static [Entry] {
    static LIST: OnceLock<Vec<Entry>> = OnceLock::new();
    LIST.get_or_init(|| parse(include_str!("../data/absent.json")).unwrap_or_default())
}

/// The names on the list: none of them is a slip of the fingers for another app's.
pub(crate) fn names() -> Vec<&'static str> {
    entries().iter().flat_map(|entry| std::iter::once(&entry.name).chain(&entry.words)).map(String::as_str).collect()
}

/// Small letters without their accents, so that "brutal legend" is "Brütal Legend" and
/// "pokemon" is "Pokémon": people leave them out as they type. (Those of most languages
/// written in Latin letters. Any other letter is left as it is.)
pub(crate) fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            // An accent written as a character of its own, after its letter.
            '\u{300}'..='\u{36f}' => {}
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => out.push('g'),
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => out.push('i'),
            'ł' | 'ĺ' | 'ļ' | 'ľ' => out.push('l'),
            'ñ' | 'ń' | 'ņ' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => out.push('o'),
            'ŕ' | 'ř' => out.push('r'),
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ţ' | 'ť' | 'ț' => out.push('t'),
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            _ => out.push(c),
        }
    }
    out
}

pub(crate) fn squash(text: &str) -> String {
    folded(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

pub(crate) fn words(text: &str) -> Vec<String> {
    folded(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// The name of an app on the list, where it was typed with words its name does not have
/// ("arc browser"): sources that want every word of it in the name find nothing.
pub(crate) fn to_ask_by_name(query: &str) -> Option<&'static str> {
    let entry = entry_for(&squash(query)).filter(|entry| entry.closed.is_none())?;
    let name = words(&entry.name);
    words(query).iter().any(|word| !name.contains(word)).then_some(entry.name.as_str())
}

fn entry_for(typed: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| squash(&e.name) == typed || e.words.iter().any(|w| squash(w) == typed))
}

/// Where a search was made: what this device can use, and what of it is asked.
pub(crate) struct Here<'a> {
    pub platform: &'a Platform,
    /// Every source for this device, switched off or not.
    pub sources: &'a [SourceKind],
    /// Those of them that had no say in this search: switched off, or they did not answer.
    pub unheard: &'a [SourceKind],
    /// What was found by the app's own name, where that was not what was typed (see
    /// `to_ask_by_name`).
    pub named: &'a [AppSummary],
    /// What was found and is not shown, since Family mode is on. It is not called missing.
    pub kept_back: &'a [AppSummary],
    /// Nothing may lead out of the store: Family mode is on.
    pub family_mode: bool,
    /// The person wants what everyone knows recommended, and so groups of a kind.
    pub essentials: bool,
}

impl Here<'_> {
    /// Has every catalog this device can use had its say? What is said to be nowhere here
    /// may be just in the one that was not heard, the stores the person added among them.
    /// Not counting websites, torrents, add-ons, fonts, AI models, what runs on a server and
    /// newer versions of what is here, which are no place an app is "offered" at; nor,
    /// for what is known to be no game, the stores that have only `games`.
    fn catalogs_heard(&self, games: bool) -> bool {
        use SourceKind::{AddOns, Extensions, Fonts, HuggingFace, Server, Sparkle, Torrent, Web};
        let of_no_matter = |kind: &SourceKind| {
            kind.is_forge()
                || matches!(kind, Torrent | Web | AddOns | Extensions | Fonts | HuggingFace | Server | Sparkle)
                || (!games && kind.has_only_games())
        };
        self.unheard.iter().all(of_no_matter)
    }

    /// And every code host: a program may be had here from its project alone (RustDesk on
    /// Windows), which no list says.
    fn projects_heard(&self) -> bool {
        !self.unheard.iter().any(|kind| kind.is_forge())
    }
}

/// What can be said of the app that was typed, once every source has answered.
/// `left_out` are the names of what was found and has nothing for this device, or was not
/// looked into.
pub(crate) fn of(query: &str, outcome: &SearchOutcome, left_out: &[String], here: &Here) -> Option<Absent> {
    let typed = squash(query);
    if typed.is_empty() || !outcome.answered {
        return None;
    }
    // (An app shown for another device, as the person may ask for, is not to be had.)
    let to_be_had = |app: &&AppSummary| app.install_label.as_deref() != Some(NOT_HERE);
    let apps: Vec<&AppSummary> = outcome.apps.iter().chain(here.kept_back).filter(to_be_had).collect();
    let said = |name: String, why: Why, site: Option<&String>| Absent {
        name,
        why,
        site: site.filter(|_| !here.family_mode).cloned(),
        beside: beside(query, outcome, here.essentials),
    };
    let entry = entry_for(&typed);
    let (known_name, ids, packaged) = known(&typed);
    // One of the sources for this device is known to have it: it is among the results,
    // or that source is switched off or did not answer.
    let had_here = ids.iter().any(|id| usable(id, here)) || (packaged && here.platform.os == Os::Linux);
    if had_here || apps.iter().any(|app| ids.contains(&app.id)) {
        return None;
    }
    if let Some(entry) = entry {
        if apps.iter().copied().chain(here.named).any(|app| is_the_app(app, entry)) {
            return None;
        }
        if let Some(Closed { by, year, now }) = &entry.closed {
            let why = Why::Closed { by: by.clone(), year: *year, now: now.clone() };
            return Some(said(entry.name.clone(), why, None));
        }
        // (Its makers' own project on a code host would have been on the list.)
        if !here.catalogs_heard(false) {
            return None;
        }
        let mine = Device::of(here.platform);
        // (What is made for computers is not made for the TV they may be used as.)
        if entry.made_for.contains(&mine) && here.platform.form_factor == FormFactor::Desktop {
            // The list does not say for which processors, and the usual one goes for all.
            let usual = here.platform.can_run(Arch::X86_64) || mine == Device::MacOs;
            return usual.then(|| said(entry.name.clone(), Why::NoSource, entry.site.as_ref()));
        }
        if !entry.made_for.is_empty() {
            return Some(said(entry.name.clone(), Why::MadeFor(entry.made_for.clone()), entry.site.as_ref()));
        }
    } else {
        // Another word for an app kept on record, which then leads the results ("ms teams").
        let other_word = crate::alike::named(crate::alike::groups(), query)
            .is_some_and(|named| !named.stands_in && squash(&named.group.members[named.at].name) != typed);
        let all_heard = here.catalogs_heard(true) && here.projects_heard();
        if other_word || !all_heard || apps.iter().any(|app| goes_by(query, app)) {
            return None;
        }
    }
    if let Some(name) = known_name {
        let mut devices: Vec<Device> = Vec::new();
        for device in ids.iter().filter_map(|id| Device::served_by(id.source)) {
            if !devices.contains(&device) {
                devices.push(device);
            }
        }
        devices.sort_unstable();
        // For this very system, only not from a source this device can use (Google Play
        // on a phone without it): a longer story than this can tell.
        let mine = devices.contains(&Device::of(here.platform));
        let tv = here.platform.form_factor == FormFactor::Tv;
        let told = !devices.is_empty() && (!mine || (tv && here.platform.os == Os::Android));
        return told.then(|| said(name.to_string(), Why::OfferedFor(devices), None));
    }
    (here.kept_back.is_empty() && unknown(query, outcome, left_out))
        .then(|| said(query.trim().to_string(), Why::Unknown, None))
}

impl Absent {
    /// The same, with what was found after the search itself (torrents, which are asked
    /// for apart): nobody is told that no app has a name which one of those bears, nor
    /// while they are still `awaited`.
    pub fn after(&self, late: &[AppSummary], awaited: bool) -> Option<Absent> {
        let unknown = self.why == Why::Unknown;
        let found = late.iter().any(|app| bears(&self.name, &app.name));
        let mut said = (!unknown || !(awaited || found)).then(|| self.clone())?;
        // Torrents come after the rest, whatever they are of.
        if said.beside == Beside::SameJob && late.iter().any(|app| app.id.source == SourceKind::Torrent) {
            said.beside = Beside::SameJobFirst;
        }
        Some(said)
    }

    /// The website the page is on, as people write it: "blackmagicdesign.com".
    pub fn site_name(&self) -> Option<&str> {
        let host = self.site.as_deref()?.strip_prefix("https://")?.split('/').next()?;
        Some(host.strip_prefix("www.").unwrap_or(host))
    }
}

/// The well-known app called this, as the lists have it: its name, the ids it goes by
/// at every source, and whether Linux distributions have packages of it.
fn known(typed: &str) -> (Option<&'static str>, Vec<AppId>, bool) {
    let mut name = None;
    let mut ids: Vec<&str> = Vec::new();
    let mut packaged = false;
    for app in crate::essentials::all().iter().filter(|app| squash(&app.name) == typed) {
        name = name.or(Some(app.name.as_str()));
        ids.extend(app.ids.iter().map(String::as_str));
        packaged |= !app.pkg.is_empty();
    }
    for member in crate::alike::groups().iter().flat_map(|group| &group.members) {
        // (Not by its other words: those may be another program's name.)
        if squash(&member.name) == typed {
            name = name.or(Some(member.name.as_str()));
            ids.extend(member.ids.iter().map(String::as_str));
        }
    }
    // The ways of using a service that are kept together are the service.
    if let Some(family) = crate::related::family_named(crate::related::families(), typed) {
        ids.extend(family.members.iter().map(|member| member.id.as_str()));
    }
    let mut ids: Vec<AppId> = ids.into_iter().filter_map(AppId::parse).collect();
    if let Some((package, called)) = crate::source::play::named(typed) {
        name = name.or(Some(called));
        ids.push(AppId::new(SourceKind::GooglePlay, package));
    }
    (name, ids, packaged)
}

/// Can this device use what goes by this id, as far as is known without asking?
fn usable(id: &AppId, here: &Here) -> bool {
    // (As in `essentials`: a TV's build often goes by another name on Google Play.)
    let phones = here.platform.form_factor == FormFactor::Tv && id.source == SourceKind::GooglePlay;
    let made = id.source != SourceKind::Recipe || crate::recipe::made_for(&id.key, here.platform);
    here.sources.contains(&id.source) && !phones && made
}

/// Is this result the app of the entry, and not something else of its name? Packages on
/// Linux are named after the app and carry their packager's name, and a Homebrew cask
/// names no maker at all, so those are taken at their name. So is what a store lists that
/// the person added, who chose to go by it, or a repository in F-Droid's format, most of
/// which are such. Everywhere else the listing has to be its makers'.
fn is_the_app(app: &AppSummary, entry: &Entry) -> bool {
    let named = std::iter::once(&entry.name).chain(&entry.words).any(|name| crate::rank::is_named(name, app));
    let author = squash(&app.author);
    let theirs = entry.makers.iter().any(|maker| author.contains(&squash(maker)));
    let packaged = crate::essentials::distribution(app.id.source)
        || matches!(
            app.id.source,
            SourceKind::Aur
                | SourceKind::Homebrew
                | SourceKind::Scoop
                | SourceKind::AppImageHub
                | SourceKind::DebGet
                | SourceKind::Obtainium
        );
    let added = matches!(app.id.source, SourceKind::Own | SourceKind::FlatpakStore | SourceKind::Repo);
    let of_their_site = app.id.source == SourceKind::Web || app.id.source == SourceKind::Recipe;
    named && !crate::merge::is_shop_game(app) && (theirs || packaged || added || of_their_site)
}

/// Does this result go by the name that was typed, so that it may be the app? Its
/// listing may say more after it ("Duolingo - Language Lessons") or its makers' name
/// beside it ("Amazon Kindle", by Amazon). On a code host, where anyone may take any
/// name, only what enough people use; and no game that merely begins with the word.
/// (Where this is wrong nothing is said, as before: the smaller fault of the two.)
fn goes_by(query: &str, app: &AppSummary) -> bool {
    let (wanted, name, author) = (words(query), words(&app.name), words(&app.author));
    let with_makers = wanted.iter().all(|word| name.contains(word))
        && name.iter().all(|word| wanted.contains(word) || author.contains(word));
    let says_more = name.starts_with(&wanted) && !crate::merge::is_shop_game(app);
    let anyones = app.id.source.is_forge() && !crate::rank::can_be_taken_at_its_name(app);
    (crate::rank::is_named(query, app) || with_makers || says_more) && !anyones
}

/// Does this name hold what was typed, or begin it ("VLC", for "vlc media player")?
fn bears(query: &str, name: &str) -> bool {
    let (typed, called) = (words(query), words(name));
    let begins = !called.is_empty() && typed.starts_with(&called) && called.concat().chars().count() >= 3;
    squash(name).contains(&squash(query)) || begins
}

/// Was a name typed that nothing found bears? Never said of words that describe an app:
/// then what was found speaks of them.
fn unknown(query: &str, outcome: &SearchOutcome, left_out: &[String]) -> bool {
    let typed = words(query);
    let whole = outcome.meant.is_none() && outcome.about.is_none();
    let a_name = typed.len() <= 4 && squash(query).chars().count() >= 3;
    // A name in Chinese, Russian or Arabic letters may be that of what was found under its
    // English one ("黑神话悟空" is "Black Myth: Wukong" at Steam).
    let comparable = !squash(query).chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    // With no results at all the page says so already.
    if !whole || !comparable || !a_name || outcome.apps.is_empty() {
        return false;
    }
    let kind = crate::categories::ALL.iter().any(|kind| words(kind.title).iter().any(|word| typed.contains(word)));
    // (Only by four letters and more: "noted" is not "not".)
    // One word begins the other ("backup" is spoken of in "Encrypted backups"), or they
    // differ in how they end ("recording", "recorder"), or by a hyphen ("ebook", "e-books").
    let has = |called: &[String], word: &String| {
        let stem = crate::alike::stem(word);
        let long = word.chars().count() >= 4;
        called.iter().any(|said| {
            said.starts_with(word)
                || (said.chars().count() >= 4 && word.starts_with(said))
                || (stem.chars().count() >= 4 && crate::alike::stem(said) == stem)
        }) || (long && called.windows(2).any(|two| two.concat().starts_with(word)))
    };
    let spoken_of = |app: &AppSummary| {
        // (By its makers' name too: they typed that, and found what they make.)
        let called = words(&format!("{} {} {}", app.name, app.author, app.summary));
        let key = squash(&app.id.key);
        bears(query, &app.name) || key.contains(&squash(query)) || typed.iter().all(|word| has(&called, word))
    };
    !kind && !outcome.apps.iter().any(spoken_of) && !left_out.iter().any(|name| bears(query, name))
}

/// What the results are: of the same kind as what was typed, where they are kept on
/// record as that, or only what matched best.
fn beside(query: &str, outcome: &SearchOutcome, essentials: bool) -> Beside {
    let groups = crate::alike::groups();
    let group = crate::alike::named(groups, query).filter(|_| essentials).map(|named| named.group);
    let of_its_kind = |app: &AppSummary| group.is_some_and(|g| g.members.iter().any(|member| member.is(&app.id)));
    match outcome.apps.iter().take_while(|app| of_its_kind(app)).count() {
        0 => Beside::Closest,
        many if many == outcome.apps.len() => Beside::SameJob,
        _ => Beside::SameJobFirst,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: &[SourceKind] =
        &[SourceKind::GitHub, SourceKind::Winget, SourceKind::MicrosoftStore, SourceKind::Steam];
    const LINUX: &[SourceKind] = &[SourceKind::GitHub, SourceKind::Flathub, SourceKind::Pacman, SourceKind::Aur];
    const ANDROID: &[SourceKind] = &[SourceKind::GitHub, SourceKind::FDroid, SourceKind::GooglePlay];

    fn app(id: &str, name: &str, author: &str) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
        app.author = author.into();
        app
    }

    fn found(apps: &[AppSummary]) -> SearchOutcome {
        SearchOutcome { apps: apps.to_vec(), answered: true, ..SearchOutcome::default() }
    }

    fn on(device: &str, query: &str, outcome: &SearchOutcome) -> Option<Absent> {
        without(&[], device, query, outcome)
    }

    /// The same where these had no say: switched off, or they did not answer.
    fn without(unheard: &[SourceKind], device: &str, query: &str, outcome: &SearchOutcome) -> Option<Absent> {
        let platform = Platform::preset(device).unwrap();
        let sources = match platform.os {
            Os::Windows => WINDOWS,
            Os::Android => ANDROID,
            _ => LINUX,
        };
        let here = Here {
            platform: &platform,
            sources,
            unheard,
            named: &[],
            kept_back: &[],
            family_mode: false,
            essentials: true,
        };
        of(query, outcome, &[], &here)
    }

    fn why(device: &str, query: &str, apps: &[AppSummary]) -> Option<Why> {
        on(device, query, &found(apps)).map(|absent| absent.why)
    }

    #[test]
    fn the_list_is_sound() {
        let list = parse(include_str!("../data/absent.json")).expect("the list can be read");
        let mut seen = std::collections::HashSet::new();
        for entry in &list {
            assert!(entry.from.starts_with("https://") && !entry.makers.is_empty(), "{}: who says so", entry.name);
            for name in entry.words.iter().chain([&entry.name]) {
                assert!(seen.insert(squash(name)), "{name} is there twice");
            }
            let site = entry.site.as_deref();
            assert!(site.is_none_or(|site| site.starts_with("https://")), "{}", entry.name);
            // A page to get it from says little without what it is for.
            assert!(site.is_none() || !entry.made_for.is_empty(), "{}", entry.name);
        }
    }

    #[test]
    fn an_app_no_source_has_is_said_to_be_at_its_makers() {
        let kdenlive = || app("winget:KDE.Kdenlive", "Kdenlive", "");
        let remote = app("winget:elpideus.DaVinciResolveRPC", "DaVinci Resolve RPC", "elpideus");
        let small = app("github:someone/davinci-resolve", "davinci-resolve", "someone");
        let said = on("windows-x64", "davinci resolve", &found(&[kdenlive(), remote, small])).unwrap();
        assert_eq!((said.name.as_str(), &said.why), ("DaVinci Resolve", &Why::NoSource));
        assert_eq!(said.site_name(), Some("blackmagicdesign.com"));
        assert_eq!(said.beside, Beside::SameJobFirst);
        assert_eq!(on("windows-x64", "davinci", &found(&[kdenlive()])).unwrap().beside, Beside::Closest);
        // Once a source has it from its makers, or a distribution packages it, no word.
        let theirs = app("msstore:XPSOMEDAY1", "DaVinci Resolve", "Blackmagic Design Pty Ltd");
        assert_eq!(why("windows-x64", "DaVinci Resolve", &[theirs]), None);
        assert_eq!(
            why("linux-x64-arch", "davinci resolve", &[app("aur:davinci-resolve", "davinci-resolve", "x")]),
            None
        );
        // Nor where a store that may have it had no say. A code host is none.
        let (some, not_from) =
            (found(&[kdenlive()]), |unheard| without(&[unheard], "windows-x64", "ardour", &found(&[])));
        // A store the person added is as good as any.
        for theirs in
            ["repo:workshop/org.example.resolve", "own:workshop-apps/resolve", "flatpak:teapot/org.example.Resolve"]
        {
            assert_eq!(why("linux-x64-arch", "davinci resolve", &[app(theirs, "DaVinci Resolve", "")]), None);
        }
        for added in [SourceKind::Own, SourceKind::FlatpakStore] {
            assert_eq!(without(&[added], "linux-x64-arch", "davinci resolve", &some), None);
        }
        assert_eq!(without(&[SourceKind::Aur], "linux-x64-arch", "davinci resolve", &some), None);
        assert_eq!(not_from(SourceKind::Winget), None);
        assert_eq!(not_from(SourceKind::GitHub).unwrap().why, Why::NoSource);
        assert_eq!(not_from(SourceKind::Gog).unwrap().why, Why::NoSource, "nor is a store of games");
        assert_eq!(without(&[SourceKind::Flathub], "linux-tv", "filezilla", &some), None);
        assert_eq!(why("linux-x64-arch", "davinci resolve", &[kdenlive()]), Some(Why::NoSource));
        assert_eq!(why("linux-arm64-debian", "davinci resolve", &[kdenlive()]), None, "for that processor nobody says");
        // A cask names the website it is from as its author.
        assert_eq!(why("macos-arm64", "arc", &[app("brew:arc", "Arc", "arc.net")]), None);
        assert_eq!(why("macos-arm64", "arc", &[]), Some(Why::NoSource));
        // Not on a TV, whose makers have none for it.
        let tv = why("linux-tv", "davinci resolve", &[kdenlive()]);
        assert!(matches!(tv, Some(Why::MadeFor(_))), "{tv:?}");
    }

    #[test]
    fn what_its_makers_do_not_make_for_this_system_is_said_so() {
        let arc = app("winget:Quadren.Arc.Prerelease", "Arc", "Quadren");
        assert_eq!(why("linux-x64-debian", "arc", &[arc]), Some(Why::MadeFor(vec![Device::Windows, Device::MacOs])));
        let named_so = app("msstore:9NBLGGH2SJJT", "The Unarchiver", "someone else");
        assert_eq!(why("windows-x64", "the unarchiver", &[named_so]), Some(Why::MadeFor(vec![Device::MacOs])));
    }

    #[test]
    fn an_app_for_other_devices_is_said_to_be_for_those() {
        let android = Some(Why::OfferedFor(vec![Device::Android]));
        let wazero = || app("winget:Tetrate.wazero", "wazero", "Tetrate");
        let small = app("github:someone/waze", "waze", "someone");
        assert_eq!(why("windows-x64", "waze", &[wazero(), small]), android);
        assert_eq!(why("linux-tv", "Waze", &[wazero()]), android);
        assert_eq!(why("windows-x64", "google authenticator", &[wazero()]), android);
        let others = found(&[wazero()]);
        assert_eq!(without(&[SourceKind::GitHub], "windows-x64", "waze", &others), None, "a project may have it");
        assert_eq!(without(&[SourceKind::Winget], "windows-x64", "zotero", &others), None, "or a store");
        // It is there where its own source is, also when that did not answer.
        assert_eq!(why("android-arm64", "waze", &[wazero()]), None);
        let pcsx2 = why("android-arm64", "PCSX2", &[]);
        assert_eq!(pcsx2, Some(Why::OfferedFor(vec![Device::Windows, Device::Linux])));
        // Its name on the list has an accent.
        assert_eq!(why("windows-x64", "Pokémon GO", &[wazero()]), android);
        assert_eq!(why("windows-x64", "pokemon go", &[wazero()]), android);
        // One a store here has by that name from its makers is no other app.
        assert_eq!(why("windows-x64", "uber", &[app("msstore:9WZDNCRFHXRD", "Uber", "Uber Technologies Inc.")]), None);
        assert_eq!(why("windows-x64", "kindle", &[app("winget:Amazon.Kindle", "Amazon Kindle", "Amazon")]), None);
        let longer = app("msstore:9WZDNCRCV5XN", "Duolingo - Language Lessons", "Duolingo Inc.");
        assert_eq!(why("windows-x64", "duolingo", &[longer]), None);
        assert_eq!(why("linux-x64-arch", "lyft", &[app("steam:1", "Lyft Tycoon", "Steam")]), android, "a game");
        // A website is for every device.
        assert_ne!(why("linux-x64-arch", "Firefox", &[wazero()]), android);
    }

    #[test]
    fn a_service_that_closed_is_said_to_have() {
        let addon = app("winget:the-sz.SkypeFocusFix", "SkypeFocusFix", "the-sz");
        for device in ["windows-x64", "linux-x64-arch", "android-arm64"] {
            let said = on(device, "skype", &found(std::slice::from_ref(&addon))).unwrap();
            assert!(matches!(&said.why, Why::Closed { year: 2025, now, .. } if now == "Microsoft Teams"), "{said:?}");
        }
    }

    #[test]
    fn letters_are_compared_without_their_accents() {
        assert_eq!(words("Brütal LEGEND: Poke\u{301}mon Łódź"), ["brutal", "legend", "pokemon", "lodz"]);
        assert_eq!(squash("Ragnarök Straße"), "ragnarokstrasse");
        assert_eq!(squash("原神"), "原神");
    }

    #[test]
    fn a_name_nobody_has_is_said_so_only_when_all_have_answered() {
        let game = || app("gog:1430123043", "Chroma Squad", "Behold Studios");
        assert_eq!(why("linux-x64-arch", "ableton live", &[game()]), Some(Why::Unknown));
        assert_eq!(on("linux-x64-arch", " Ableton Live ", &found(&[game()])).unwrap().name, "Ableton Live");
        // Some name holds it, or the words begin with a name.
        assert_eq!(why("linux-x64-arch", "chroma", &[game()]), None);
        assert_eq!(why("linux-x64-arch", "chroma squad deluxe", &[game()]), None);
        // The words describe what was found, or a kind of app.
        let mut recorder = app("flathub:org.example.Kooha", "Kooha", "");
        recorder.summary = "Record your screen with a guitar tuner".into();
        assert_eq!(why("linux-x64-arch", "guitar tuner", &[recorder]), None);
        let mut keeper = app("flathub:org.example.Keep", "Keepsake", "");
        keeper.summary = "Encrypted, incremental backups of e-books to any storage".into();
        for typed in ["backup", "backups", "incremental backup", "encrypting", "ebook"] {
            assert_eq!(why("linux-x64-arch", typed, std::slice::from_ref(&keeper)), None, "{typed}");
        }
        assert_eq!(why("linux-x64-arch", "video thing", &[game()]), None);
        assert_eq!(why("linux-x64-arch", "ableton live", &[]), None, "the page says that nothing was found");
        // What is no place an app is offered at is not waited for.
        for unheard in [SourceKind::Fonts, SourceKind::HuggingFace, SourceKind::Server, SourceKind::Sparkle] {
            assert!(without(&[unheard], "linux-x64-arch", "ableton live", &found(&[game()])).is_some(), "{unheard:?}");
        }
        for unheard in [SourceKind::GitHub, SourceKind::Flathub] {
            assert_eq!(without(&[unheard], "linux-x64-arch", "ableton live", &found(&[game()])), None);
        }
        assert_eq!(why("linux-x64-arch", "黑神话悟空", &[game()]), None, "its name there may be the English one");
        // Typed without its accents, or by who makes it.
        for (typed, name) in [("brutal legend", "Brütal Legend"), ("pokemon tcg", "Poke\u{301}mon TCG Pocket")] {
            assert_eq!(why("linux-x64-arch", typed, &[app("steam:225260", name, "")]), None, "{typed}");
        }
        assert_eq!(why("linux-x64-arch", "behold studios", &[game()]), None);
        // A project of that name was found, and has nothing for this device.
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let here = Here {
            platform: &platform,
            sources: LINUX,
            unheard: &[],
            named: &[],
            kept_back: &[],
            family_mode: false,
            essentials: true,
        };
        assert_eq!(of("ableton live", &found(&[game()]), &["ableton-live-tools".into()], &here), None);
    }

    #[test]
    fn what_comes_later_is_heard_before_a_name_is_called_unknown() {
        let game = app("gog:1430123043", "Chroma Squad", "Behold Studios");
        let said = on("linux-x64-arch", "ableton live", &found(std::slice::from_ref(&game))).unwrap();
        assert_eq!(said.after(&[], true), None);
        assert_eq!(said.after(&[app("torrent:x", "Ableton Live tutorial", "")], false), None);
        assert_eq!(said.after(&[game], false), Some(said.clone()));
        let waze = on("windows-x64", "waze", &found(&[])).unwrap();
        assert_eq!(waze.after(&[], true), Some(waze.clone()), "known without them");
        // What comes last is not of the kind of what stood there before.
        let same = on("windows-x64", "davinci resolve", &found(&[app("winget:KDE.Kdenlive", "Kdenlive", "")])).unwrap();
        assert_eq!(same.beside, Beside::SameJob);
        let late = [app("torrent:x", "DaVinci Resolve tutorial", "")];
        assert_eq!(same.after(&late, false).unwrap().beside, Beside::SameJobFirst);
    }

    #[test]
    fn family_mode_is_led_to_no_website() {
        let platform = Platform::preset("windows-x64").unwrap();
        let here = Here {
            platform: &platform,
            sources: WINDOWS,
            unheard: &[],
            named: &[],
            kept_back: &[],
            family_mode: true,
            essentials: true,
        };
        let said = of("davinci resolve", &found(&[]), &[], &here).unwrap();
        assert_eq!((said.why, said.site), (Why::NoSource, None));
    }
}
