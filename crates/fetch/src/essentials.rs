//! The apps and websites people look for by name, and the ids each goes by.
//!
//! Which id is Firefox at winget, at Homebrew and on Google Play, what kind of app it is
//! and which devices it suits are facts no source says of the others, so they are kept by
//! hand in `data/essentials.json`. How high any of them stands is not in it: that is
//! worked out from public numbers (`charts`), and the order of the file means
//! nothing.
//!
//! The store uses the list in two ways: rows on the home page showing what is most used,
//! in the version this device can use; and extra weight in a search, so that the app
//! itself comes before its namesakes. Both can be switched off in Settings, which leaves
//! only what the sources themselves say.

use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::{FormFactor, Platform};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Essential {
    pub name: String,
    pub summary: String,
    /// browse, media, chat, games, work or tools.
    pub kind: String,
    /// Where it sits in the list of categories, when that is not what its kind says.
    #[serde(default)]
    pub category: String,
    /// The ids it goes by, best first.
    pub ids: Vec<String>,
    /// The names it goes by in Linux distributions' own repositories (`firefox`,
    /// `firefox-esr`, `MozillaFirefox`): whichever of them the device's package
    /// manager really has is offered, before a Windows build run through Proton.
    /// (Not ids: which manager a device has, and what its lists hold, is only known
    /// on the device.)
    #[serde(default)]
    pub pkg: Vec<String>,
    /// The kinds of device it suits (`desktop`, `tv`, `mobile`). Empty for all of them.
    #[serde(default, rename = "for")]
    pub suits: Vec<String>,
    /// Google Play has one app of it for phones and TVs both.
    #[serde(default)]
    pub play_on_tv: bool,
}

/// What the lists call this kind of device.
fn form(platform: &Platform) -> &'static str {
    match platform.form_factor {
        FormFactor::Desktop => "desktop",
        FormFactor::Mobile => "mobile",
        FormFactor::Tv => "tv",
    }
}

/// The bundled list. A broken file means no list, not a store that will not start;
/// ids that could not be opened are dropped.
pub fn all() -> &'static [Essential] {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        apps: Vec<Essential>,
    }
    static LIST: OnceLock<Vec<Essential>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut apps =
            serde_json::from_str::<File>(include_str!("../data/essentials.json")).map(|f| f.apps).unwrap_or_default();
        for app in &mut apps {
            app.ids.retain(|id| AppId::parse(id).is_some_and(|id| crate::model::valid_key(id.source, &id.key)));
        }
        apps.retain(|app| !app.name.trim().is_empty() && !app.ids.is_empty());
        apps
    })
}

/// Is this app one of them, at any of its sources, and one that suits this kind of
/// device? An office suite is not lifted in a search on a TV.
pub fn is_essential(id: &AppId, platform: &Platform) -> bool {
    all().iter().any(|app| app.suits_device(platform) && app.goes_by(id))
}

/// A Linux distribution's own package manager, whichever the device has.
pub(crate) fn distribution(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper | SourceKind::Apk)
}

/// The sources that the lists of well-known apps may pick from here. Not F-Droid, nor the
/// repositories like it, on a Linux that runs their apps through Teacake: the lists name its apps for phones, and what
/// is put forward here is made for this system.
pub fn to_pick_from(sources: &[SourceKind], platform: &Platform) -> Vec<SourceKind> {
    let android_here = |kind: &SourceKind| {
        platform.os == crate::platform::Os::Linux && matches!(kind, SourceKind::FDroid | SourceKind::Repo)
    };
    sources.iter().filter(|kind| !android_here(kind)).copied().collect()
}

impl Essential {
    /// Is `id` this app at one of its sources: one of its ids, or a distribution's
    /// package of it by one of the names the list has (`pkg`)? Debian's `firefox-esr`
    /// is Firefox, which no comparing of names with "Mozilla Firefox" finds out.
    pub fn goes_by(&self, id: &AppId) -> bool {
        let text = id.to_string();
        self.ids.iter().any(|known| known.eq_ignore_ascii_case(&text))
            || (distribution(id.source) && self.pkg.contains(&id.key))
    }

    pub fn suits_device(&self, platform: &Platform) -> bool {
        self.suits.is_empty() || self.suits.iter().any(|kind| kind == form(platform))
    }

    /// The category it is filed under (a key of `categories::ALL`): the one it names,
    /// or the usual one for its kind.
    pub fn shelf(&self) -> &str {
        if !self.category.is_empty() {
            return &self.category;
        }
        match self.kind.as_str() {
            "browse" => "browsers",
            "media" => "video",
            "chat" => "chat",
            "games" => "games",
            "work" => "office",
            _ => "utilities",
        }
    }

    /// The version of it this device can use: the first id whose source applies here.
    /// A service that has an app of its own for this kind of device is shown as that
    /// app and not as its website: Plex HTPC on a TV, Plex's desktop app on a computer.
    pub fn here(&self, sources: &[SourceKind], platform: &Platform) -> Option<AppSummary> {
        self.here_with(sources, platform, &|_| false)
    }

    /// The same, where the device can say what its own package manager has (`has`):
    /// then a distribution's own package of it is offered where the list's first
    /// choices are not to be had.
    ///
    /// On Linux a program made for this system comes before a Windows one run through
    /// Proton, whatever the order of the list: where the list's first choice here is
    /// the Windows build from winget, the distribution's package is offered instead
    /// (`pkg`, where `has` finds one), else the service's own Linux program, else
    /// another native form the list has (a snap), and the Windows build only where
    /// there is none of those. (On a Debian without Flatpak, Firefox, VLC and
    /// LibreOffice were all offered as Windows programs, beside the distribution's
    /// own packages of them.)
    pub fn here_with(
        &self,
        sources: &[SourceKind],
        platform: &Platform,
        has: &dyn Fn(&AppId) -> bool,
    ) -> Option<AppSummary> {
        // An Android TV's build of an app often goes by another name on Google Play
        // than the phone's, which is the one the list has: a TV is not offered those,
        // unless the list says that the one app is for both.
        let on_tv = platform.form_factor == FormFactor::Tv;
        let touch = platform.linux.as_ref().is_some_and(|linux| linux.ubuntu_touch);
        let mut usable: Vec<AppId> = self
            .ids
            .iter()
            .filter_map(|id| AppId::parse(id))
            .filter(|id| !(on_tv && id.source == SourceKind::GooglePlay && !self.play_on_tv))
            // Makers publish .deb and .rpm packages, neither of which Ubuntu Touch
            // installs: Google Chrome led its home page with nothing to install.
            .filter(|id| !(touch && id.source == SourceKind::Recipe))
            .filter(|id| sources.contains(&id.source))
            .filter(|id| id.source != SourceKind::Recipe || crate::recipe::made_for(&id.key, platform))
            .collect();
        let linux = platform.os == crate::platform::Os::Linux;
        let foreign = |id: &AppId| linux && matches!(id.source, SourceKind::Winget | SourceKind::GooglePlay);
        // (The list has Google Play's first, for phones. On a Linux it is the last resort.)
        usable.sort_by_key(|id| linux && id.source == SourceKind::GooglePlay);
        // The distribution's own package, by whichever of its names the device has.
        let manager = sources.iter().copied().find(|kind| linux && distribution(*kind));
        let packaged = || {
            let manager = manager?;
            self.pkg.iter().map(|name| AppId::new(manager, name)).find(|id| has(id))
        };
        // The list's first choice stands, unless it is a Windows build on Linux.
        let first = usable.first().cloned()?;
        let listed = match foreign(&first) {
            true => packaged().unwrap_or(first),
            false => first,
        };
        let families = crate::related::families();
        // Only where the list names the service by its website: an app the list
        // names itself is the one meant.
        let for_tv = (on_tv || listed.source == SourceKind::Web)
            .then(|| crate::related::family_of(families, &listed.to_string()))
            .flatten()
            .and_then(|family| family.first_here(sources, platform))
            .filter(|first| first.official && if on_tv { first.made_for_tv } else { !first.is_website() })
            .and_then(|first| AppId::parse(&first.id));
        // The only version the list has for this device is a program for another
        // system, run through a translation (a Windows launcher on Linux), and the
        // service has one made for this system: that one is offered, as itself, by
        // its own name. The other stays one of the ways listed on its page.
        let native = crate::related::family_of(families, &listed.to_string())
            .filter(|family| {
                family.members.iter().any(|m| m.id.eq_ignore_ascii_case(&listed.to_string()) && m.foreign_on(platform))
            })
            .and_then(|family| family.first_here(sources, platform))
            .filter(|first| !first.foreign_on(platform) && !first.is_website());
        if let Some(native) = native {
            let mut app = AppSummary::new(AppId::parse(&native.id)?, native.label.clone());
            self.describe(&mut app, false);
            // What the list itself says of that app, where it has it; else the few
            // words the service's own list has for it.
            app.summary = all()
                .iter()
                .find(|known| known.name == native.label)
                .map(|known| known.summary.clone())
                .unwrap_or_else(|| native.note.clone());
            return Some(app);
        }
        // Or the list itself has another form of it made for this system, further
        // down: its snap.
        let listed = match foreign(&listed) {
            true => usable.iter().find(|id| !foreign(id) && id.source != SourceKind::Web).cloned().unwrap_or(listed),
            false => listed,
        };
        let made_for_tv = for_tv.is_some();
        let mut app = AppSummary::new(for_tv.unwrap_or(listed), self.name.clone());
        app.summary = self.summary.clone();
        self.describe(&mut app, made_for_tv);
        Some(app)
    }

    /// What the list knows of it that its source may not say: the kind of app it is,
    /// and that it is used with a remote, where it is the service's TV app or the list
    /// names TVs among the devices it suits.
    fn describe(&self, app: &mut AppSummary, made_for_tv: bool) {
        if let Some(kind) = crate::categories::by_key(self.shelf()) {
            app.categories = vec![kind.key];
        }
        app.controls.remote = made_for_tv || self.suits.iter().any(|kind| kind == "tv");
    }
}

/// Is this the title of one of the rows that hold a kind of app ("Games")?
pub fn is_kind_row(title: &str) -> bool {
    crate::categories::ROWS.iter().any(|(row, _)| *row == title)
}

/// The row a listed website belongs in, by what the site is for: websites sit among
/// the apps of their kind where there is a row of it, and "" is for the rest.
fn kind_of_site(site: &crate::source::web::Site) -> &'static str {
    match site.kind.as_str() {
        "watch" | "listen" => "media",
        "play" => "games",
        "social" => "chat",
        // A shop, a newspaper or a league is no utility: they have categories of their own,
        // and stand among the web apps.
        _ => match crate::categories::key_of_site(site) {
            "news" | "shopping" | "scores" | "food" | "finance" | "health" | "reading" => "",
            _ => "tools",
        },
    }
}

/// The first of the rows, of what is most used of every kind.
pub const MOST_POPULAR: &str = "Most popular";
/// How many it holds. The rest are in the rows of their kinds.
const LEADING: usize = 12;
/// How many a row of one kind holds; its category's page has them all.
const IN_A_ROW: usize = 30;

/// The home page's row for what is filed under one of these categories: the first that
/// has one. Shopping, news and the like have none, only a category.
fn row_of(categories: &[&str]) -> &'static str {
    let row = |key: &&str| match *key {
        "browsers" => "browse",
        "video" | "music" => "media",
        "chat" => "chat",
        "games" | "launchers" => "games",
        "office" | "graphics" | "photos" | "studio" | "planning" => "work",
        "develop" => "develop",
        "utilities" | "files" | "privacy" | "systems" => "tools",
        _ => "",
    };
    categories.iter().map(row).find(|row| !row.is_empty()).unwrap_or("")
}

/// Rows for the home page: what is most used first, then by kind, each with the most used
/// first, by what the stores count (`charts`). Only what this device can use, and only
/// what is counted anywhere: what nobody has a number for is in its category and in a
/// search, and not put forward. A row with a single thing in it is left out, and nothing
/// is in two rows. `has` says whether the device's package manager has something (see
/// [`Essential::here_with`]).
pub fn rows_with(
    sources: &[SourceKind],
    platform: &Platform,
    has: &dyn Fn(&AppId) -> bool,
    charts: &crate::charts::Charts,
) -> Vec<(String, Vec<AppSummary>)> {
    let on_tv = platform.form_factor == FormFactor::Tv;
    let mut found: Vec<(f32, &'static str, AppSummary)> = Vec::new();
    let mut add = |score: f32, kind: &'static str, app: AppSummary| {
        // (Two entries can come to the same app, where one stood in for another.)
        let known = |seen: &AppSummary| seen.id == app.id || seen.name.eq_ignore_ascii_case(&app.name);
        if score > 0.0 && !kind.is_empty() && !found.iter().any(|(_, _, seen)| known(seen)) {
            found.push((score, kind, app));
        }
    };
    // Only what suits this kind of device: a TV is for watching and playing, not for
    // spreadsheets.
    for app in all().iter().filter(|app| app.suits_device(platform)) {
        let kind = KINDS.iter().find(|(kind, _)| *kind == app.kind).map_or("", |(kind, _)| kind);
        if let Some(here) = app.here_with(sources, platform, has) {
            add(charts.of_known(app).score, kind, here);
        }
    }
    let named = |id: &str| all().iter().any(|app| app.ids.iter().any(|known| known.eq_ignore_ascii_case(id)));
    if sources.contains(&SourceKind::Web) {
        for site in crate::source::web::sites().iter().filter(|site| !site.adult) {
            if !named(&format!("web:{}", site.host)) {
                add(charts.of_site(&site.host).score, kind_of_site(site), crate::source::web::summary_of(&site.host));
            }
        }
    }
    // Flathub's most used that no list here names.
    if sources.contains(&SourceKind::Flathub) {
        let arch = crate::source::flathub::arch_here(platform.arch);
        let families = crate::related::families();
        for charted in charts.flathub() {
            let Some(app) = charted.summary(Some(arch)) else { continue };
            let id = app.id.to_string();
            // (Nor a service's own app where the list has the service.)
            let of_a_known_service = crate::related::family_of(families, &id).is_some_and(|family| {
                let own = |member: &&crate::related::Member| member.official || !member.same_as.is_empty();
                family.members.iter().filter(own).any(|member| member.id.eq_ignore_ascii_case(&id))
                    && family.members.iter().filter(own).any(|member| named(&member.id))
            });
            let suits = match platform.form_factor {
                FormFactor::Tv => app.suits_tv(),
                FormFactor::Mobile => app.controls.touch,
                FormFactor::Desktop => true,
            };
            if suits && !of_a_known_service && !named(&id) {
                add(charts.of_ids([id.as_str()]).score, row_of(&app.categories), app);
            }
        }
    }
    // The order of the lists above decides nothing: a tie goes by name.
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase())));
    // On a TV the first row, too, is for things to watch, hear and play.
    let leads = |kind: &str| !on_tv || matches!(kind, "media" | "games");
    let mut leading: Vec<AppSummary> = Vec::new();
    let mut rest: Vec<(&'static str, AppSummary)> = Vec::new();
    for (_, kind, app) in found {
        match leading.len() < LEADING && leads(kind) {
            true => leading.push(app),
            false => rest.push((kind, app)),
        }
    }
    // The rows in the order that suits the device: things to watch and play first on
    // a TV, a browser first on a computer.
    let order: &[&str] = match platform.form_factor {
        FormFactor::Tv => &["media", "games", "tools", "chat", "browse", "work"],
        FormFactor::Mobile => &["chat", "media", "games", "browse", "tools", "work"],
        FormFactor::Desktop => &["browse", "media", "chat", "games", "work", "tools", "develop"],
    };
    let mut rows = vec![(MOST_POPULAR.to_string(), leading)];
    for (kind, title) in order.iter().filter_map(|kind| KINDS.iter().find(|(known, _)| known == kind)) {
        let of_it = rest.iter().filter(|(of, _)| of == kind).map(|(_, app)| app.clone());
        rows.push((title.to_string(), of_it.take(IN_A_ROW).collect()));
    }
    rows.retain(|(_, apps)| apps.len() >= 2);
    rows
}

/// The kinds of app the home page has a row of, with its title.
const KINDS: [(&str, &str); 7] = [
    ("browse", "Web browsers"),
    ("media", "Music and video"),
    ("chat", "Chat and social"),
    ("games", "Games"),
    ("work", "Work and create"),
    ("tools", "Utilities"),
    ("develop", "Developer tools"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::tests::told;

    fn rows(sources: &[SourceKind], platform: &Platform) -> Vec<(String, Vec<AppSummary>)> {
        rows_with(sources, platform, &|_| false, &told())
    }

    fn device(preset: &str) -> Platform {
        Platform::preset(preset).unwrap()
    }

    fn tv() -> Platform {
        let mut p = device("linux-x64-debian");
        p.form_factor = FormFactor::Tv;
        p
    }

    fn touch() -> Platform {
        let mut p = device("linux-x64-debian");
        p.form_factor = FormFactor::Mobile;
        p
    }

    /// Found on a Debian without Flatpak: Firefox, VLC and LibreOffice were offered
    /// as Windows programs from winget, on a machine whose own package manager has
    /// all three (Firefox as `firefox-esr`, and installed).
    #[test]
    fn a_distributions_own_package_is_offered_before_a_windows_build() {
        let debian = device("linux-x64-debian");
        let sources = [SourceKind::Apt, SourceKind::Winget, SourceKind::Web];
        let has = |id: &AppId| ["firefox-esr", "vlc", "libreoffice"].contains(&id.key.as_str());
        let offered = |name: &str, sources: &[SourceKind], platform: &Platform, has: &dyn Fn(&AppId) -> bool| {
            let app = all().iter().find(|app| app.name == name).unwrap();
            app.here_with(sources, platform, has).map(|app| (app.id.to_string(), app.name))
        };
        for (name, id) in [("Firefox", "apt:firefox-esr"), ("VLC", "apt:vlc"), ("LibreOffice", "apt:libreoffice")] {
            // By the name everyone knows it by, not the package's.
            assert_eq!(offered(name, &sources, &debian, &has), Some((id.to_string(), name.to_string())));
        }
        // Each is in the rows once, as that package.
        let rows = rows_with(&sources, &debian, &has, &told());
        let ids: Vec<String> = rows.iter().flat_map(|(_, apps)| apps).map(|app| app.id.to_string()).collect();
        assert!(ids.contains(&"apt:firefox-esr".to_string()) && !ids.contains(&"winget:Mozilla.Firefox".to_string()));

        // Its Flatpak still leads where the device has Flathub.
        let with_flathub = [SourceKind::Flathub, SourceKind::Apt, SourceKind::Winget];
        assert_eq!(offered("Firefox", &with_flathub, &debian, &has).unwrap().0, "flathub:org.mozilla.firefox");
        // What the package manager does not have, and nothing else is made for Linux:
        // the Windows build, which is then the only way.
        assert_eq!(offered("Zoom", &sources, &debian, &has).unwrap().0, "winget:Zoom.Zoom");
        assert_eq!(offered("Firefox", &sources, &debian, &|_| false).unwrap().0, "winget:Mozilla.Firefox");
        // Windows is offered what it was: nothing there is asked of a package manager.
        let windows = device("windows-x64");
        let all_has = |_: &AppId| true;
        assert_eq!(offered("Firefox", &[SourceKind::Winget], &windows, &all_has).unwrap().0, "winget:Mozilla.Firefox");

        // And the package is that app wherever the two meet: one card, one page.
        let (esr, winget) = (AppId::parse("apt:firefox-esr").unwrap(), AppId::parse("winget:Mozilla.Firefox").unwrap());
        assert!(crate::merge::known_same(&esr, &winget));
        assert!(is_essential(&esr, &debian));
        // (Only a package manager's: someone's project called that is not it.)
        assert!(!is_essential(&AppId::parse("flathub:firefox-esr").unwrap(), &debian));
    }

    /// Chrome on a Debian with no Flatpak was offered only as its Windows build.
    /// Google's own package, by its recipe, comes first there now; each other system
    /// keeps what it had, and Flathub's still leads where there is Flatpak.
    #[test]
    fn a_makers_own_package_is_offered_before_a_windows_build() {
        let chrome = |sources: &[SourceKind], platform: &str| {
            let app = all().iter().find(|app| app.name == "Google Chrome").unwrap();
            app.here_with(sources, &device(platform), &|_| false).map(|app| app.id.to_string())
        };
        let debian = [SourceKind::Apt, SourceKind::Recipe, SourceKind::Winget, SourceKind::Web];
        assert_eq!(chrome(&debian, "linux-x64-debian").as_deref(), Some("recipe:google-chrome"));
        let with_flathub = [SourceKind::Flathub, SourceKind::Apt, SourceKind::Recipe, SourceKind::Winget];
        assert_eq!(chrome(&with_flathub, "linux-x64-debian").as_deref(), Some("flathub:com.google.Chrome"));
        assert_eq!(
            chrome(&[SourceKind::Recipe, SourceKind::Winget], "windows-x64").as_deref(),
            Some("winget:Google.Chrome")
        );
        assert_eq!(
            chrome(&[SourceKind::Recipe, SourceKind::Homebrew], "macos-arm64").as_deref(),
            Some("brew:google-chrome")
        );
        // So do the other makers' own packages, where the list has nothing else made for Linux.
        let on_debian = |name: &str| {
            let app = all().iter().find(|app| app.name == name).unwrap();
            app.here_with(&debian, &device("linux-x64-debian"), &|_| false).map(|app| app.id.to_string())
        };
        for (name, id) in [
            ("Zoom", "recipe:zoom"),
            ("Slack", "recipe:slack"),
            ("Microsoft Edge", "recipe:microsoft-edge"),
            ("Visual Studio Code", "recipe:visual-studio-code"),
            ("Sublime Text", "recipe:sublime-text"),
            ("Steam", "recipe:steam"),
        ] {
            assert_eq!(on_debian(name).as_deref(), Some(id), "{name}");
        }
        // Ubuntu Touch installs no maker's package.
        assert_eq!(chrome(&[SourceKind::Recipe, SourceKind::OpenStore], "ubuntu-touch"), None);
    }

    #[test]
    fn a_services_own_app_is_shown_before_its_website_on_a_computer() {
        let desktop = device("linux-x64-debian");
        let plex = all().iter().find(|app| app.name == "Plex").unwrap();
        // With Flathub: Plex's desktop app. Without it: the website. On a TV: Plex HTPC.
        let with_flathub = [SourceKind::Web, SourceKind::Flathub];
        assert_eq!(plex.here(&with_flathub, &desktop).unwrap().id.to_string(), "flathub:tv.plex.PlexDesktop");
        assert_eq!(plex.here(&[SourceKind::Web], &desktop).unwrap().id.to_string(), "web:plex.tv");
        assert_eq!(plex.here(&with_flathub, &tv()).unwrap().id.to_string(), "flathub:tv.plex.PlexHTPC");
        // The same for the others the list names by their website.
        let spotify = all().iter().find(|app| app.name == "Spotify").unwrap();
        assert_eq!(spotify.here(&with_flathub, &desktop).unwrap().id.to_string(), "flathub:com.spotify.Client");
        // YouTube has no app of its own for a computer: its website stays first, ahead
        // of the apps others made for it.
        let youtube = all().iter().find(|app| app.name == "YouTube").unwrap();
        assert_eq!(youtube.here(&with_flathub, &desktop).unwrap().id.to_string(), "web:youtube.com");
        let family = crate::related::family_of(crate::related::families(), "web:plex.tv").unwrap();
        let order: Vec<&str> = family.here(&with_flathub, &desktop).iter().map(|m| m.id.as_str()).collect();
        assert_eq!(order[..2], ["flathub:tv.plex.PlexDesktop", "flathub:com.plexamp.Plexamp"], "{order:?}");
        assert!(
            order.iter().position(|id| *id == "web:plex.tv") < order.iter().position(|id| id.ends_with("PlexHTPC"))
        );
    }

    #[test]
    fn the_list_is_sound() {
        let list = all();
        assert!(list.len() >= 120, "{}", list.len());
        let mut names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), list.len(), "each app once");
        let kinds = ["browse", "media", "chat", "games", "work", "tools"];
        let forms = ["desktop", "tv", "mobile"];
        for app in list {
            assert!(!app.summary.is_empty() && kinds.contains(&app.kind.as_str()), "{}", app.name);
            assert!(crate::categories::keys().contains(&app.shelf()), "{}: {}", app.name, app.shelf());
            assert!(app.suits.iter().all(|f| forms.contains(&f.as_str())), "{}", app.name);
        }
        // Every website on it is one the store lists by hand, and none is for adults
        // or otherwise unfit to recommend.
        for id in list.iter().flat_map(|a| &a.ids).filter_map(|id| id.strip_prefix("web:")) {
            let site = crate::source::web::listed(id).unwrap_or_else(|| panic!("{id} is not in web.json"));
            assert!(!site.adult && !crate::source::web::restricted_host(id), "{id}");
        }
        let desk = device("linux-x64-debian");
        assert!(is_essential(&AppId::parse("flathub:org.videolan.VLC").unwrap(), &desk));
        assert!(is_essential(&AppId::parse("winget:videolan.vlc").unwrap(), &desk), "at any of its sources");
        assert!(!is_essential(&AppId::parse("github:someone/vlc").unwrap(), &desk));
    }

    #[test]
    fn nothing_is_in_two_rows_and_websites_sit_with_the_apps_of_their_kind() {
        let sources = [SourceKind::Flathub, SourceKind::Apt, SourceKind::GitHub, SourceKind::Web];
        for platform in [device("linux-x64-debian"), tv(), touch()] {
            let rows = rows(&sources, &platform);
            assert_eq!(rows[0].0, MOST_POPULAR);
            let mut seen = std::collections::HashSet::new();
            for (title, apps) in &rows {
                for app in apps {
                    assert!(seen.insert(app.name.to_lowercase()), "{} is shown twice (again in {title})", app.name);
                }
            }
            // No row is only websites, and none is called after them.
            assert!(rows.iter().all(|(title, _)| !title.contains("Web apps")));
            let has = |title: &str, id: &str| {
                rows.iter().any(|(row, apps)| row == title && apps.iter().any(|app| app.id.to_string() == id))
            };
            // A site the list of apps does not name is in the row of its kind.
            assert!(has("Music and video", "web:vimeo.com"));
            assert!(has("Utilities", "web:duckduckgo.com"));
            // What nobody has a number for is not put forward.
            assert!(!rows.iter().flat_map(|(_, apps)| apps).any(|app| app.name == "ProtonUp-Qt"));
        }
        // Without the websites source there are none.
        let without = rows(&[SourceKind::Flathub], &device("linux-x64-debian"));
        assert!(without.iter().flat_map(|(_, apps)| apps).all(|a| a.id.source != SourceKind::Web));
    }

    #[test]
    fn each_device_gets_the_version_it_can_use() {
        let on = |sources: &[SourceKind]| -> Vec<(String, Vec<String>)> {
            rows(sources, &device("linux-x64-debian"))
                .into_iter()
                .map(|(title, apps)| (title, apps.into_iter().map(|a| a.id.to_string()).collect()))
                .collect()
        };
        let linux = on(&[SourceKind::Flathub, SourceKind::Apt, SourceKind::GitHub, SourceKind::Web]);
        assert_eq!(linux[0].0, MOST_POPULAR);
        assert!(linux[0].1.contains(&"flathub:org.videolan.VLC".to_string()), "{:?}", linux[0].1);
        assert!(linux[0].1.contains(&"web:youtube.com".to_string()), "{:?}", linux[0].1);
        assert!(!linux.iter().flat_map(|(_, ids)| ids).any(|id| id.starts_with("winget:") || id.starts_with("brew:")));
        let windows = on(&[SourceKind::Winget, SourceKind::GitHub, SourceKind::Web]);
        assert!(windows.iter().any(|(_, ids)| ids.contains(&"winget:Mozilla.Firefox".to_string())));
        // Flathub's most used are put forward where Flathub is, whoever has heard of them.
        let has = |rows: &[(String, Vec<String>)], id: &str| rows.iter().any(|(_, ids)| ids.iter().any(|i| i == id));
        assert!(has(&linux, "flathub:org.example.Unheard") && !has(&windows, "flathub:org.example.Unheard"));
        // With no web apps and no package source, what is left is what there is.
        assert!(on(&[SourceKind::GitHub]).is_empty());
    }

    #[test]
    fn what_leads_depends_on_the_kind_of_device() {
        let sources = [SourceKind::Flathub, SourceKind::Web, SourceKind::GitHub];
        let names = |platform: &Platform| -> Vec<(String, Vec<String>)> {
            rows(&sources, platform)
                .into_iter()
                .map(|(t, apps)| (t, apps.into_iter().map(|a| a.name).collect()))
                .collect()
        };
        let has = |row: &[String], name: &str| row.iter().any(|n| n == name);

        // A computer leads with what is most used of every kind, by the numbers.
        let desk = names(&device("linux-x64-debian"));
        assert!(desk[0].1.len() == LEADING);
        for name in ["YouTube", "Spotify", "VLC", "Google Chrome"] {
            assert!(has(&desk[0].1, name), "{name}: {:?}", desk[0].1);
        }
        assert_eq!(desk[1].0, "Web browsers");

        // A TV leads with things to watch, hear and play, and has no office suite at all.
        let tv = names(&tv());
        for name in ["YouTube", "Spotify", "VLC", "Netflix"] {
            assert!(has(&tv[0].1, name), "{name}: {:?}", tv[0].1);
        }
        assert!(!has(&tv[0].1, "Firefox") && !has(&tv[0].1, "Zoom") && !has(&tv[0].1, "Flatseal"));
        assert_eq!(tv[1].0, "Music and video");
        assert!(!tv.iter().flat_map(|(_, row)| row).any(|n| n == "LibreOffice" || n == "Visual Studio Code"));
        assert!(!tv.iter().any(|(title, _)| title == "Work and create" || title == "Developer tools"));
        // An Android TV's too: Google Play has one VLC for phones and TVs both, and
        // Netflix's for a TV goes by another name than the phone's the list has.
        let sources = [SourceKind::GooglePlay, SourceKind::Web];
        let android = rows(&sources, &device("android-tv"));
        let from = |name: &str| android[0].1.iter().find(|app| app.name == name).map(|app| app.id.source);
        assert_eq!((from("VLC"), from("YouTube").is_some()), (Some(SourceKind::GooglePlay), true));
        assert_ne!(from("Netflix"), Some(SourceKind::GooglePlay));
        // Flathub's own go to a TV only where they are to watch, hear or play.
        assert!(tv.iter().flat_map(|(_, row)| row).any(|n| n == "Unheard Of"));
        assert!(!tv.iter().flat_map(|(_, row)| row).any(|n| n == "Mission Center"));

        // A touch screen leads with what people use on phones.
        let touch_rows = names(&touch());
        assert!(has(&touch_rows[0].1, "Facebook") && has(&touch_rows[0].1, "YouTube"), "{:?}", touch_rows[0].1);
        assert_eq!(touch_rows[1].0, "Chat and social");
        assert!(!touch_rows.iter().flat_map(|(_, row)| row).any(|n| n == "Mission Center"), "made for a mouse");

        // The lift in a search follows the device too.
        let office = AppId::parse("flathub:org.libreoffice.LibreOffice").unwrap();
        assert!(is_essential(&office, &device("linux-x64-debian")) && !is_essential(&office, &self::tv()));
        let kodi = AppId::parse("flathub:tv.kodi.Kodi").unwrap();
        assert!(is_essential(&kodi, &self::tv()) && is_essential(&kodi, &device("linux-x64-debian")));
    }

    /// Nobody's hand decides the order: with the numbers turned about, so are the rows.
    #[test]
    fn the_order_is_the_numbers_and_not_the_lists() {
        let sources = [SourceKind::Flathub, SourceKind::Web];
        let desk = device("linux-x64-debian");
        for (_, apps) in rows(&sources, &desk) {
            let charts = told();
            let scores: Vec<f32> = apps.iter().map(|app| charts.of(&app.id).score).collect();
            assert!(scores.is_sorted_by(|a, b| a >= b), "{scores:?}");
            assert!(scores.iter().all(|score| *score > 0.0));
        }
        // With no numbers but the bundled ones there are rows all the same.
        let bundled = rows_with(&sources, &desk, &|_| false, &crate::charts::Charts::bundled());
        assert!(bundled.iter().any(|(title, apps)| title == MOST_POPULAR && apps.len() == LEADING));
        assert!(bundled.len() >= 5, "{}", bundled.len());
    }
}
