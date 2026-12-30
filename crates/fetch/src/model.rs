//! Plain data shared by sources, the catalog and the UIs.

use crate::asset::AssetInfo;
use crate::compat::Verdict;
use crate::plan::InstallPlan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    GitHub,
    /// Flathub, the Flatpak app repository.
    Flathub,
    /// Codeberg (a Forgejo instance).
    Codeberg,
    Aur,
    /// Repositories configured for pacman on this machine (Arch, CachyOS, ...).
    Pacman,
    /// Repositories configured for apt on this machine (Debian, Ubuntu, PPAs, ...).
    Apt,
    /// Repositories configured for dnf on this machine (Fedora and its relatives).
    Dnf,
    /// Repositories configured for zypper on this machine (openSUSE).
    Zypper,
    /// Repositories configured for apk on this machine (Alpine, postmarketOS).
    Apk,
    /// Websites opened like apps on a Linux TV.
    Web,
    /// GitLab.com projects that publish files with their releases.
    GitLab,
    /// Homebrew casks: Mac apps, with the address and checksum of each download.
    Homebrew,
    /// The Windows Package Manager's community repository.
    Winget,
    /// The Snap Store.
    Snap,
    /// OpenStore, the app store of Ubuntu Touch.
    OpenStore,
    /// F-Droid, the catalog of free Android apps.
    FDroid,
    /// Steam. The store hands over to the Steam app, which installs and runs things.
    Steam,
    /// The Mac App Store, handed over to in the same way.
    MacAppStore,
    /// The Microsoft Store: Windows apps and the Xbox app's PC games, handed over to
    /// the Store app.
    MicrosoftStore,
    /// GOG: games for Windows, macOS and Linux, bought on its website.
    Gog,
    /// Google Play: well-known apps by name; Google Play itself says more and installs it.
    GooglePlay,
    /// A list of apps on the person's own server or storage, added in Settings.
    Own,
    /// Apps fetched from their makers' websites, by following a shared recipe.
    Recipe,
    /// Torrents the person brought: a pasted magnet link, an opened `.torrent` file.
    Torrent,
    /// F-Droid-format repositories other than F-Droid's own: IzzyOnDroid, the
    /// Guardian Project's, a maker's own, one the person added (see `crate::fdroid`).
    /// Each is shown under its own name, never as "F-Droid".
    Repo,
    /// The person's own files of games for older consoles, in folders they chose (see
    /// `crate::retro`): the key is where the file is.
    Retro,
    /// A Flatpak store the person added, beside Flathub (see `source::flatpaks`):
    /// `<Flatpak's name for it>/<app id>`. Each is shown under its own name.
    FlatpakStore,
    /// The Epic Games Store.
    Epic,
    /// Amazon Games: the games of its that are on this device (see [`crate::source::theirs`]).
    Amazon,
    /// Games played through their maker's own launcher (Battle.net, Ubisoft Connect),
    /// from a list kept by hand: the launcher installs and runs them.
    Launchers,
    /// Games streamed from Microsoft's computers and played in the browser, with an Xbox
    /// Game Pass membership: those the person already has among their apps (see
    /// [`crate::source::theirs`]).
    XboxCloud,
    /// itch.io, where makers put up their own games (see `source::itch`): the key is
    /// `<maker>/<game>`, as its page's address has them.
    Itch,
    /// Games another program on this device installed or keeps (Lutris, Bottles, a
    /// shortcut in Steam), of which no store Crumpet knows has an id: the key names the
    /// program and what it calls the game (see [`crate::elsewhere`]).
    Elsewhere,
    /// FreeToGame's list of games for Windows and the browser that cost nothing to play:
    /// each opens its page there (see `source::freetogame`).
    FreeToGame,
    /// What other players made for a game, from the sites they publish it on (see
    /// `source::addons`): `<site>/<game>/<whose>/<name>`. Each is shown as its site's.
    AddOns,
    /// What others made for an app, from the site that has them (see `source::extensions`):
    /// `<site>/<whose>/<name>`. Each is shown as its site's.
    Extensions,
    /// Apps for a home server, which run by themselves and are used from other devices,
    /// from a list kept by hand (see [`crate::servers`]).
    Server,
    /// Hugging Face: AI models that run on the person's own device.
    HuggingFace,
    /// Windows programs from Scoop's lists: `<list>/<name>` (see `source::scoop`).
    Scoop,
    /// The list of AppImages kept at AppImageHub (see `source::appimagehub`).
    AppImageHub,
    /// deb-get's list of the .deb files makers publish themselves (see `source::debget`).
    DebGet,
    /// The Android apps people share settings for in Obtainium's list, by package name
    /// (see `source::obtainium`).
    Obtainium,
    /// Open fonts, from Fontsource (see `source::fonts`).
    Fonts,
    /// Newer versions of the apps already on a Mac, from their makers' own feeds.
    Sparkle,
}

/// What kind of place a source is, for listing the many there are in a few groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceGroup {
    /// Stores and packages of apps.
    Apps,
    /// Hosts of open-source projects, where makers publish their own files.
    OpenSource,
    Games,
    /// Whatever the person added: other people's stores and lists.
    Added,
}

impl SourceGroup {
    pub const ALL: [SourceGroup; 4] =
        [SourceGroup::Apps, SourceGroup::OpenSource, SourceGroup::Games, SourceGroup::Added];

    pub fn label(self) -> &'static str {
        match self {
            SourceGroup::Apps => "Sources: apps",
            SourceGroup::OpenSource => "Sources: open source",
            SourceGroup::Games => "Sources: games",
            SourceGroup::Added => "Added by you",
        }
    }
}

impl SourceKind {
    pub const ALL: [SourceKind; 44] = {
        use SourceKind::*;
        [
            GitHub,
            Flathub,
            Codeberg,
            Aur,
            Pacman,
            Apt,
            Dnf,
            Zypper,
            Apk,
            Web,
            GitLab,
            Homebrew,
            Winget,
            Snap,
            OpenStore,
            FDroid,
            Steam,
            MacAppStore,
            MicrosoftStore,
            Gog,
            GooglePlay,
            Own,
            Recipe,
            Torrent,
            Repo,
            Retro,
            FlatpakStore,
            Epic,
            Amazon,
            Launchers,
            XboxCloud,
            Itch,
            Elsewhere,
            FreeToGame,
            AddOns,
            Extensions,
            Server,
            HuggingFace,
            Scoop,
            AppImageHub,
            DebGet,
            Obtainium,
            Fonts,
            Sparkle,
        ]
    };

    /// Which group it is listed in.
    pub fn group(self) -> SourceGroup {
        match self {
            kind if kind.is_forge() => SourceGroup::OpenSource,
            kind if kind.has_only_games()
                || matches!(kind, SourceKind::Retro | SourceKind::Elsewhere | SourceKind::AddOns) =>
            {
                SourceGroup::Games
            }
            SourceKind::Own | SourceKind::FlatpakStore => SourceGroup::Added,
            _ => SourceGroup::Apps,
        }
    }

    /// Does this store sell or give games and nothing else? No app is looked for there.
    pub fn has_only_games(self) -> bool {
        matches!(
            self,
            SourceKind::Steam
                | SourceKind::Gog
                | SourceKind::Epic
                | SourceKind::Amazon
                | SourceKind::Launchers
                | SourceKind::XboxCloud
                | SourceKind::Itch
                | SourceKind::FreeToGame
        )
    }

    /// Is nothing to be found or offered there? All that is known of such a place is what
    /// the person has from it already, which keeps its page, starts and can be removed
    /// (see [`crate::source::theirs`]). It is no source to switch on or off, or to list
    /// among the others.
    pub fn lists_nothing(self) -> bool {
        matches!(self, SourceKind::Amazon | SourceKind::XboxCloud)
    }

    /// Does this one only have newer versions of what is on the device already? Then there
    /// is nothing in it to search or to browse, and a client offers neither.
    pub fn only_updates(self) -> bool {
        matches!(self, SourceKind::Sparkle)
    }

    /// A code host whose projects publish release files (as opposed to a package repository).
    pub fn is_forge(self) -> bool {
        matches!(self, SourceKind::GitHub | SourceKind::Codeberg | SourceKind::GitLab)
    }

    /// A list that people keep of what others make, each entry leading to its maker's own
    /// file. Anybody's app can get on it, and nobody there says for whom it is.
    pub fn is_a_kept_list(self) -> bool {
        matches!(self, SourceKind::AppImageHub | SourceKind::Obtainium | SourceKind::DebGet | SourceKind::Scoop)
    }

    pub fn label(self) -> &'static str {
        match self {
            SourceKind::GitHub => "GitHub",
            SourceKind::Flathub => "Flathub",
            SourceKind::Codeberg => "Codeberg",
            SourceKind::Aur => "AUR",
            SourceKind::Pacman => "pacman repositories",
            SourceKind::Apt => "apt repositories",
            SourceKind::Dnf => "dnf repositories",
            SourceKind::Zypper => "zypper repositories",
            SourceKind::Apk => "apk repositories",
            SourceKind::Web => "Web apps",
            SourceKind::GitLab => "GitLab",
            SourceKind::Homebrew => "Homebrew",
            SourceKind::Winget => "winget",
            SourceKind::Snap => "Snap Store",
            SourceKind::OpenStore => "OpenStore",
            SourceKind::FDroid => "F-Droid",
            SourceKind::Steam => "Steam",
            SourceKind::MacAppStore => "Mac App Store",
            SourceKind::MicrosoftStore => "Microsoft Store",
            SourceKind::Gog => "GOG",
            SourceKind::GooglePlay => "Google Play",
            SourceKind::Own => "Your own sources",
            SourceKind::Recipe => "Direct",
            SourceKind::Torrent => "Torrents",
            SourceKind::Repo => "App repositories",
            SourceKind::Retro => "Retro games",
            SourceKind::FlatpakStore => "Flatpak stores",
            SourceKind::Epic => "Epic Games",
            SourceKind::Amazon => "Amazon Games",
            SourceKind::Launchers => "Game launchers",
            SourceKind::XboxCloud => "Xbox Cloud Gaming",
            SourceKind::Itch => "itch.io",
            SourceKind::Elsewhere => "Other launchers",
            SourceKind::FreeToGame => "FreeToGame",
            SourceKind::AddOns => "Game add-ons",
            SourceKind::Extensions => "App add-ons",
            SourceKind::Server => "Home server apps",
            SourceKind::HuggingFace => "Hugging Face",
            SourceKind::Scoop => "Scoop",
            SourceKind::AppImageHub => "AppImageHub",
            SourceKind::DebGet => "deb-get",
            SourceKind::Obtainium => "Obtainium",
            SourceKind::Fonts => "Fontsource",
            SourceKind::Sparkle => "Mac app updates",
        }
    }
    /// What the source is, in a line, for where it is shown by itself with room for
    /// more than its name (a TV's tiles of the sources to browse, Home's panel of
    /// them): what a person would want to know before going in.
    pub fn about(self) -> &'static str {
        match self {
            SourceKind::GitHub => "Open-source projects, from their makers' release pages",
            SourceKind::Flathub => "Linux apps, sandboxed, the same on every distribution",
            SourceKind::Codeberg => "Open-source projects hosted in Europe",
            SourceKind::Aur => "Arch Linux's community recipes, built on this device",
            SourceKind::Pacman => "This system's own packages",
            SourceKind::Apt => "This system's own packages",
            SourceKind::Dnf => "This system's own packages",
            SourceKind::Zypper => "This system's own packages",
            SourceKind::Apk => "This system's own packages",
            SourceKind::Web => "Websites that open like apps",
            SourceKind::GitLab => "Open-source projects, from their makers' release pages",
            SourceKind::Homebrew => "Mac apps, and command-line tools for Linux, kept up to date by volunteers",
            SourceKind::Winget => "Windows apps, from Microsoft's community list",
            SourceKind::Snap => "Linux apps, sandboxed, from Canonical's store",
            SourceKind::OpenStore => "Apps made for Ubuntu Touch, by its community",
            SourceKind::FDroid => "Free and open-source Android apps",
            SourceKind::Steam => "Games from Valve's store, played through Steam",
            SourceKind::MacAppStore => "Apple's own store for the Mac",
            SourceKind::MicrosoftStore => "Microsoft's own store for Windows",
            SourceKind::Gog => "Games you own outright, without copy protection",
            SourceKind::GooglePlay => "Android apps, installed by Google Play",
            SourceKind::Own => "Lists of apps you added yourself",
            SourceKind::Recipe => "Apps fetched from the websites of those who make them",
            SourceKind::Torrent => "Files you brought as torrents",
            SourceKind::Repo => "Android apps from IzzyOnDroid and makers' own repositories",
            SourceKind::Retro => "Games for older consoles, from your own folders",
            SourceKind::FlatpakStore => "Linux apps from Flatpak stores you added yourself",
            SourceKind::Epic => "Epic's store, which gives away a game every week",
            SourceKind::Amazon => "Games from Amazon Games that are on this device",
            SourceKind::Launchers => {
                "Games played through Battle.net, Ubisoft Connect, the EA app and Rockstar's launcher"
            }
            SourceKind::XboxCloud => "Games played in the browser, with an Xbox Game Pass membership",
            SourceKind::Itch => "Independent games, put up by the people who make them",
            SourceKind::Elsewhere => "Games that other programs on this device installed",
            SourceKind::FreeToGame => "Free-to-play games for Windows and the browser, from FreeToGame.com",
            SourceKind::AddOns => "Made by other players, for World of Warcraft and a few other games",
            SourceKind::Extensions => "Made by others, for VSCodium, Blender, Kodi and GNOME",
            SourceKind::Server => "Apps that run at home and are used from every device in the house",
            SourceKind::HuggingFace => "AI models that run on your own device",
            SourceKind::Scoop => "Windows programs that need no administrator password",
            SourceKind::AppImageHub => "Linux apps that are one file each, from their makers",
            SourceKind::DebGet => "Packages for Debian and Ubuntu, from the makers themselves",
            SourceKind::Obtainium => "Android apps from their makers, by a list Obtainium's users keep",
            SourceKind::Fonts => "Open-source fonts for every app on this device",
            SourceKind::Sparkle => "Newer versions of the apps already on your Mac, from their makers",
        }
    }
    pub fn prefix(self) -> &'static str {
        match self {
            SourceKind::GitHub => "github",
            SourceKind::Flathub => "flathub",
            SourceKind::Codeberg => "codeberg",
            SourceKind::Aur => "aur",
            SourceKind::Pacman => "pacman",
            SourceKind::Apt => "apt",
            SourceKind::Dnf => "dnf",
            SourceKind::Zypper => "zypper",
            SourceKind::Apk => "apk",
            SourceKind::Web => "web",
            SourceKind::GitLab => "gitlab",
            SourceKind::Homebrew => "brew",
            SourceKind::Winget => "winget",
            SourceKind::Snap => "snap",
            SourceKind::OpenStore => "openstore",
            SourceKind::FDroid => "fdroid",
            SourceKind::Steam => "steam",
            SourceKind::MacAppStore => "mas",
            SourceKind::MicrosoftStore => "msstore",
            SourceKind::Gog => "gog",
            SourceKind::GooglePlay => "play",
            SourceKind::Own => "own",
            SourceKind::Recipe => "recipe",
            SourceKind::Torrent => "torrent",
            SourceKind::Repo => "repo",
            SourceKind::Retro => "retro",
            SourceKind::FlatpakStore => "flatpak",
            SourceKind::Epic => "epic",
            SourceKind::Amazon => "amazon",
            SourceKind::Launchers => "launcher",
            SourceKind::XboxCloud => "xcloud",
            SourceKind::Itch => "itch",
            SourceKind::Elsewhere => "elsewhere",
            SourceKind::FreeToGame => "freetogame",
            SourceKind::AddOns => "addon",
            SourceKind::Extensions => "ext",
            SourceKind::Server => "server",
            SourceKind::HuggingFace => "hf",
            SourceKind::Scoop => "scoop",
            SourceKind::AppImageHub => "appimage",
            SourceKind::DebGet => "debget",
            SourceKind::Obtainium => "obtainium",
            SourceKind::Fonts => "font",
            SourceKind::Sparkle => "sparkle",
        }
    }
}

/// `github:owner/repo` or `aur:package`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppId {
    pub source: SourceKind,
    pub key: String,
}

impl AppId {
    pub fn new(source: SourceKind, key: impl Into<String>) -> Self {
        AppId { source, key: key.into() }
    }

    pub fn parse(s: &str) -> Option<AppId> {
        let (prefix, key) = s.split_once(':')?;
        let source = match prefix {
            "github" => SourceKind::GitHub,
            "flathub" => SourceKind::Flathub,
            "codeberg" => SourceKind::Codeberg,
            "aur" => SourceKind::Aur,
            "pacman" => SourceKind::Pacman,
            "apt" => SourceKind::Apt,
            "dnf" => SourceKind::Dnf,
            "zypper" => SourceKind::Zypper,
            "apk" => SourceKind::Apk,
            "web" => SourceKind::Web,
            "gitlab" => SourceKind::GitLab,
            "brew" => SourceKind::Homebrew,
            "winget" => SourceKind::Winget,
            "snap" => SourceKind::Snap,
            "openstore" => SourceKind::OpenStore,
            "fdroid" => SourceKind::FDroid,
            "steam" => SourceKind::Steam,
            "mas" => SourceKind::MacAppStore,
            "msstore" => SourceKind::MicrosoftStore,
            "gog" => SourceKind::Gog,
            "play" => SourceKind::GooglePlay,
            "own" => SourceKind::Own,
            "recipe" => SourceKind::Recipe,
            "torrent" => SourceKind::Torrent,
            "repo" => SourceKind::Repo,
            "retro" => SourceKind::Retro,
            "flatpak" => SourceKind::FlatpakStore,
            "epic" => SourceKind::Epic,
            "amazon" => SourceKind::Amazon,
            "launcher" => SourceKind::Launchers,
            "xcloud" => SourceKind::XboxCloud,
            "itch" => SourceKind::Itch,
            "elsewhere" => SourceKind::Elsewhere,
            "freetogame" => SourceKind::FreeToGame,
            "addon" => SourceKind::AddOns,
            "ext" => SourceKind::Extensions,
            "server" => SourceKind::Server,
            "hf" => SourceKind::HuggingFace,
            "scoop" => SourceKind::Scoop,
            "appimage" => SourceKind::AppImageHub,
            "debget" => SourceKind::DebGet,
            "obtainium" => SourceKind::Obtainium,
            "font" => SourceKind::Fonts,
            "sparkle" => SourceKind::Sparkle,
            _ => return None,
        };
        (!key.is_empty()).then(|| AppId::new(source, key))
    }
}

impl AppId {
    /// The project on GitHub this is of, `owner/repo`: the key without the program that a
    /// project of several has after a `#` (`ente/ente#auth`, see `several`). Anywhere
    /// else the key as it is.
    pub fn project(&self) -> &str {
        match (self.source, self.key.split_once('#')) {
            (SourceKind::GitHub, Some((project, _))) => project,
            _ => &self.key,
        }
    }

    /// The id of the whole project, for what is known of all its apps.
    pub fn of_whole_project(&self) -> AppId {
        AppId::new(self.source, self.project())
    }

    /// The same id, however its capitals are written?
    pub fn same(&self, other: &AppId) -> bool {
        self.source == other.source && self.key.eq_ignore_ascii_case(&other.key)
    }

    /// Which of the project's programs, where the id says: `auth`.
    pub fn program(&self) -> Option<&str> {
        self.key.split_once('#').filter(|_| self.source == SourceKind::GitHub).map(|(_, program)| program)
    }
}

impl AppId {
    /// Understand what people paste: a repository URL, `owner/repo`, an AUR package page,
    /// or an id. Returns `None` for anything that looks like ordinary search words.
    pub fn from_user_input(input: &str) -> Option<AppId> {
        let input = input.trim();
        if input.contains(char::is_whitespace) || input.is_empty() {
            return None;
        }
        if let Some(id) = AppId::parse(input) {
            return valid_key(id.source, &id.key).then_some(id);
        }
        // A magnet link: the torrent is kept, so that it has a page to show.
        if let Some(torrent) = crate::torrent::from_magnet(input) {
            let id = AppId::new(SourceKind::Torrent, torrent.hash.clone());
            crate::torrent::remember(torrent);
            return Some(id);
        }
        // Flathub's own install links, which its website's Install button gives:
        // `appstream://org.gimp.GIMP` and `flatpak+https://dl.flathub.org/repo/appstream/
        // org.gimp.GIMP.flatpakref` (or the same without `flatpak+`). The app's page in
        // Crumpet Market, not an install: the person installs from there.
        if let Some(name) = input.strip_prefix("appstream://").or_else(|| input.strip_prefix("appstream:")) {
            let name = name.trim_end_matches(".desktop");
            return valid_key(SourceKind::Flathub, name).then(|| AppId::new(SourceKind::Flathub, name));
        }
        let plain = input.strip_prefix("flatpak+").unwrap_or(input);
        if let Some(file) = plain.strip_prefix("https://dl.flathub.org/repo/appstream/") {
            let name = file.split(['?', '#']).next().unwrap_or("").trim_end_matches(".flatpakref");
            return valid_key(SourceKind::Flathub, name).then(|| AppId::new(SourceKind::Flathub, name));
        }
        let stripped = input.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
        if let Some(rest) = stripped.strip_prefix("aur.archlinux.org/packages/") {
            let name = rest.split(['/', '?', '#']).next().unwrap_or("");
            return valid_key(SourceKind::Aur, name).then(|| AppId::new(SourceKind::Aur, name));
        }
        if let Some(rest) = stripped.strip_prefix("flathub.org/") {
            // flathub.org/apps/org.example.App, with an optional language in front.
            let name = rest.split(['?', '#']).next().unwrap_or("").split('/').rfind(|p| !p.is_empty()).unwrap_or("");
            return valid_key(SourceKind::Flathub, name).then(|| AppId::new(SourceKind::Flathub, name));
        }
        if let Some(rest) = stripped.strip_prefix("gitlab.com/") {
            // gitlab.com/group/subgroup/project, up to the "/-/" that starts a page inside it.
            let path = rest.split(['?', '#']).next().unwrap_or("").split("/-/").next().unwrap_or("");
            let key = path.trim_matches('/').trim_end_matches(".git").to_string();
            return valid_key(SourceKind::GitLab, &key).then(|| AppId::new(SourceKind::GitLab, key));
        }
        let last = |rest: &str| -> String {
            rest.split(['?', '#']).next().unwrap_or("").split('/').rfind(|p| !p.is_empty()).unwrap_or("").to_string()
        };
        if let Some(rest) = stripped.strip_prefix("store.steampowered.com/app/") {
            let id = rest.split(['/', '?', '#']).next().unwrap_or("");
            return valid_key(SourceKind::Steam, id).then(|| AppId::new(SourceKind::Steam, id));
        }
        // glasswing.itch.io/tidewater: the maker is in the name of the place.
        if let Some(key) = crate::source::itch::key_of(input) {
            return Some(AppId::new(SourceKind::Itch, key));
        }
        if let Some(rest) = stripped.strip_prefix("apps.apple.com/") {
            // apps.apple.com/us/app/some-name/id123456789
            let id =
                rest.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").trim_start_matches("id");
            return valid_key(SourceKind::MacAppStore, id).then(|| AppId::new(SourceKind::MacAppStore, id));
        }
        for site in ["apps.microsoft.com/", "microsoft.com/"] {
            // apps.microsoft.com/detail/9NCBCSZSJRSB, or the older
            // microsoft.com/en-us/p/some-name/9ncbcszsjrsb and .../store/productId/...
            if let Some(rest) = stripped.strip_prefix(site) {
                let path = rest.split(['?', '#']).next().unwrap_or("");
                let on_store = site.starts_with("apps.") || path.contains("/p/") || path.contains("/store/");
                let id = path.rsplit('/').find(|part| !part.is_empty()).unwrap_or("").to_ascii_uppercase();
                return (on_store && valid_key(SourceKind::MicrosoftStore, &id))
                    .then(|| AppId::new(SourceKind::MicrosoftStore, id));
            }
        }
        if let Some(rest) = stripped.strip_prefix("play.google.com/store/apps/details") {
            // play.google.com/store/apps/details?id=org.mozilla.firefox&hl=en
            let query = rest.split('#').next().unwrap_or("").split_once('?').map_or("", |(_, query)| query);
            let name = query.split('&').find_map(|pair| pair.strip_prefix("id=")).unwrap_or("");
            return valid_key(SourceKind::GooglePlay, name).then(|| AppId::new(SourceKind::GooglePlay, name));
        }
        if stripped.starts_with("thunderstore.io/") {
            return crate::addons::games::from_page(stripped);
        }
        if let Some(id) = crate::addons::apps::from_page(stripped) {
            return Some(id);
        }
        if let Some(rest) = stripped.strip_prefix("f-droid.org/") {
            let name = last(rest);
            return valid_key(SourceKind::FDroid, &name).then(|| AppId::new(SourceKind::FDroid, name));
        }
        if let Some(rest) = stripped.strip_prefix("snapcraft.io/") {
            let name = last(rest);
            return valid_key(SourceKind::Snap, &name).then(|| AppId::new(SourceKind::Snap, name));
        }
        if let Some(rest) = stripped.strip_prefix("open-store.io/app/") {
            let name = last(rest);
            return valid_key(SourceKind::OpenStore, &name).then(|| AppId::new(SourceKind::OpenStore, name));
        }
        if let Some(rest) = stripped.strip_prefix("formulae.brew.sh/cask/") {
            let name = last(rest);
            return valid_key(SourceKind::Homebrew, &name).then(|| AppId::new(SourceKind::Homebrew, name));
        }
        if let Some(rest) = stripped.strip_prefix("formulae.brew.sh/formula/") {
            let name = format!("formula/{}", last(rest)); // (not shown)
            return valid_key(SourceKind::Homebrew, &name).then(|| AppId::new(SourceKind::Homebrew, name));
        }
        if let Some(rest) = stripped.strip_prefix("fontsource.org/fonts/") {
            let name = rest.split(['/', '?', '#']).next().unwrap_or("").to_string();
            return valid_key(SourceKind::Fonts, &name).then(|| AppId::new(SourceKind::Fonts, name));
        }
        if let Some(rest) = stripped.strip_prefix("codeberg.org/") {
            let mut parts = rest.split(['?', '#']).next().unwrap_or("").split('/').filter(|p| !p.is_empty());
            let key = format!("{}/{}", parts.next()?, parts.next()?.trim_end_matches(".git"));
            return valid_key(SourceKind::Codeberg, &key).then(|| AppId::new(SourceKind::Codeberg, key));
        }
        if let Some(rest) = stripped.strip_prefix("huggingface.co/").or_else(|| stripped.strip_prefix("hf.co/")) {
            // huggingface.co/owner/model, and any page inside it. (Its data sets, its small
            // websites and its own pages are no models.)
            let mut parts = rest.split(['?', '#']).next().unwrap_or("").split('/').filter(|p| !p.is_empty());
            let (owner, model) = (parts.next()?, parts.next()?);
            let other = ["datasets", "spaces", "docs", "blog", "api", "collections", "papers", "models", "learn"]; // (not shown)
            let key = format!("{owner}/{model}");
            return (!other.contains(&owner) && valid_key(SourceKind::HuggingFace, &key))
                .then(|| AppId::new(SourceKind::HuggingFace, key));
        }
        // One of a project's several apps, as an id has it. (After a web address a `#` is
        // a place on the page, and before a number an issue.)
        let app = |(_, program): (&str, &str)| program.starts_with(|c: char| c.is_ascii_alphabetic());
        if input.split_once('#').is_some_and(app) && valid_key(SourceKind::GitHub, input) {
            return Some(AppId::new(SourceKind::GitHub, input));
        }
        let path = stripped.strip_prefix("github.com/").unwrap_or(stripped);
        // Without the host, only a bare `owner/repo` counts; `a/b/c` is not a repository.
        let had_host = path.len() != stripped.len();
        let mut parts = path.split(['?', '#']).next().unwrap_or("").split('/').filter(|p| !p.is_empty());
        let (owner, repo, extra) = (parts.next()?, parts.next()?, parts.next());
        if extra.is_some() && !had_host {
            return None;
        }
        let key = format!("{owner}/{}", repo.trim_end_matches(".git"));
        valid_key(SourceKind::GitHub, &key).then(|| AppId::new(SourceKind::GitHub, key))
    }
}

/// The app's own page at the place it is downloaded from: the repository, the
/// package's page, the store's listing. `distro` is the Linux system's name, which
/// decides whose package pages a system package is looked up on. `None` where the
/// source has no page to show, or its pages go by something other than the key.
pub fn source_page(id: &AppId, distro: &str) -> Option<String> {
    if !valid_key(id.source, &id.key) {
        return None;
    }
    let key = id.project();
    let distro = distro.to_ascii_lowercase();
    Some(match id.source {
        SourceKind::GitHub => format!("https://github.com/{key}"),
        SourceKind::Codeberg => format!("https://codeberg.org/{key}"),
        SourceKind::GitLab => format!("https://gitlab.com/{key}"),
        SourceKind::HuggingFace => format!("https://huggingface.co/{key}"),
        SourceKind::Flathub => format!("https://flathub.org/apps/{key}"),
        SourceKind::Aur => format!("https://aur.archlinux.org/packages/{key}"),
        SourceKind::Snap => format!("https://snapcraft.io/{key}"),
        SourceKind::OpenStore => format!("https://open-store.io/app/{key}"),
        SourceKind::FDroid => format!("https://f-droid.org/packages/{key}"),
        SourceKind::Homebrew if key.starts_with("formula/") => format!("https://formulae.brew.sh/{key}"),
        SourceKind::Homebrew => format!("https://formulae.brew.sh/cask/{key}"),
        SourceKind::Scoop => {
            let (list, name) = key.split_once('/')?;
            format!("https://github.com/{}/blob/HEAD/bucket/{name}.json", crate::source::scoop::repository_of(list)?)
        }
        SourceKind::AppImageHub => format!("https://appimage.github.io/{key}/"),
        SourceKind::DebGet => format!("https://github.com/wimpysworld/deb-get/blob/main/01-main/packages/{key}"),
        SourceKind::Obtainium => "https://apps.obtainium.imranr.dev/".to_string(),
        SourceKind::Fonts => format!("https://fontsource.org/fonts/{key}"),
        // (An app's own feed is no page, and where its maker's site is it does not say.)
        SourceKind::Sparkle => return None,
        SourceKind::Winget => format!("https://winget.run/pkg/{}", key.replacen('.', "/", 1)),
        SourceKind::Steam => format!("https://store.steampowered.com/app/{key}"),
        SourceKind::MacAppStore => format!("https://apps.apple.com/app/id{key}"),
        SourceKind::MicrosoftStore => format!("https://apps.microsoft.com/detail/{key}"),
        SourceKind::GooglePlay => format!("https://play.google.com/store/apps/details?id={key}"),
        SourceKind::Web => format!("https://{key}/"),
        SourceKind::Itch => return crate::source::itch::page(key),
        SourceKind::AddOns => crate::addons::games::page(key)?,
        SourceKind::Extensions => crate::addons::apps::Key::read(key)?.page(),
        // A system package: the page of that name in the distribution's own list.
        SourceKind::Pacman => format!("https://archlinux.org/packages/?name={key}"),
        SourceKind::Apt if ["ubuntu", "mint", "pop", "zorin", "elementary"].iter().any(|d| distro.contains(d)) => {
            format!("https://packages.ubuntu.com/search?keywords={key}&exact=1")
        }
        SourceKind::Apt => format!("https://packages.debian.org/search?keywords={key}&exact=1"),
        SourceKind::Dnf => format!("https://packages.fedoraproject.org/search?query={key}"),
        SourceKind::Zypper => format!("https://software.opensuse.org/package/{key}"),
        // (postmarketOS's own packages are not on it; [its own list's address was not
        // checked, so it is not linked].)
        SourceKind::Apk => format!("https://pkgs.alpinelinux.org/packages?name={key}"),
        // GOG's and Epic's pages go by a name, which the game's entry carries; a list someone
        // added themselves has no page. An app from its maker's website has that
        // website, which its entry carries as its homepage.
        // A torrent has no page anywhere: it is only its own description.
        // A repository's apps have no pages of their own that go by the key, nor do
        // those of a Flatpak store.
        // A file of the person's own has none either, nor has a game at Amazon or
        // on the list of launchers' games.
        SourceKind::Gog
        | SourceKind::Epic
        | SourceKind::Amazon
        | SourceKind::Launchers
        // (A cloud game's page needs its name in its address, so its entry carries it.)
        | SourceKind::XboxCloud
        // (FreeToGame's pages go by a word, which its entries carry.)
        | SourceKind::FreeToGame
        // (A server's page is its maker's, which its entry carries.)
        | SourceKind::Server
        | SourceKind::Own
        | SourceKind::Recipe
        | SourceKind::Torrent
        | SourceKind::Repo
        | SourceKind::Retro
        | SourceKind::Elsewhere
        | SourceKind::FlatpakStore => return None,
    })
}

/// How well an app suits the device it is offered on, where that is worth saying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Made for a remote and a big screen.
    TvReady,
    /// Usable with a remote or a gamepad, though not made for it.
    TvWorkable,
    /// Made for a desk: it wants a mouse and a keyboard.
    Desk,
    /// Made for phones: it wants a touch screen.
    Phone,
    /// Works well on a phone, by the word of somebody who tried it on one
    /// (LinuxPhoneApps.org), though nothing says its makers meant it for one.
    WorksOnPhones,
    /// On a gaming handheld: a controller drives it, or Valve found it playable on the
    /// Steam Deck.
    WorksOnHandhelds,
    /// On a gaming handheld: Valve lists it as unsupported on the Steam Deck.
    DeckUnsupported,
    /// Nothing says how it fits a TV: said on a TV only ("Not checked on TVs"),
    /// never "made for a desk" (Andrew, 2026-12-21).
    NotChecked,
}

/// Keys end up in URLs, so they are checked against what the source allows in names.
/// The store itself, where it is published. Someone using it already has it: it is
/// not recommended to them, though a search can still find it.
/// [Only its GitHub releases: no other source was known to carry it on 2026-12-09.]
pub const ITSELF: &str = "github:OnCrumpet/Crumpet-Store"; // (not shown)
/// Where it was published as Bilby, before it became Crumpet Store.
pub const ITSELF_AS_BILBY: &str = "github:AndrewGBest/Bilby"; // (not shown)

/// The name its repository has now. GitHub answers a request for either of the others
/// under this one, so an update asked for as [`ITSELF`] comes back with this id. The
/// library goes on keeping the store under [`ITSELF`]: every copy published up to
/// 0.10.2 looks for a newer one by that id alone, and would otherwise not find it.
pub const ITSELF_AS_MARKET: &str = "github:OnCrumpet/Crumpet-Market"; // (not shown)

/// Whether `id` is the store itself (see [`ITSELF`]), under any of its names, however
/// it is capitalised.
pub fn is_itself(id: &AppId) -> bool {
    names_itself(&id.to_string())
}

/// The same, of an id as it is written.
pub fn names_itself(id: &str) -> bool {
    [ITSELF, ITSELF_AS_BILBY, ITSELF_AS_MARKET].iter().any(|own| id.eq_ignore_ascii_case(own))
}

/// Do two ids, as written, mean the one app? Capitals aside, and with the store the
/// same app under each of its names.
pub fn same_app(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other) || (names_itself(one) && names_itself(other))
}

pub fn valid_key(source: SourceKind, key: &str) -> bool {
    let ok = |part: &str, extra: &[char]| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') || extra.contains(&c))
    };
    match source {
        // Its project may publish several programs, each with a page: `owner/repo#auth`.
        SourceKind::GitHub if key.contains('#') => key
            .split_once('#')
            .is_some_and(|(project, program)| valid_key(source, project) && crate::several::valid_word(program)),
        SourceKind::GitHub | SourceKind::Codeberg | SourceKind::HuggingFace => {
            matches!(key.split_once('/'), Some((owner, repo)) if ok(owner, &[]) && ok(repo, &[]))
        }
        SourceKind::Recipe => crate::recipe::valid_id(key),
        SourceKind::Torrent => crate::torrent::valid_hash(key) && key == key.to_ascii_lowercase(),
        SourceKind::Retro => std::path::Path::new(key).is_absolute(),
        SourceKind::Elsewhere => crate::elsewhere::key_ok(key),
        // The person's source, then the app's id within it.
        SourceKind::Own => {
            matches!(key.split_once('/'), Some((source, app)) if ok(source, &[]) && ok(app, &[]) && key.len() <= 120)
        }
        // group/project, or group/subgroup/.../project.
        SourceKind::GitLab => {
            let parts: Vec<&str> = key.split('/').collect();
            (2..=6).contains(&parts.len()) && parts.iter().all(|part| ok(part, &[]))
        }
        // Arch and Debian package names may also contain `+` and `@`; so may cask names.
        // None begins with `-`: the name is handed to a package manager, which would
        // read it as an option.
        // (A Homebrew program for the command line is `formula/<name>`: a cask can have
        // the same name and be another thing.)
        SourceKind::Homebrew if key.starts_with("formula/") => {
            valid_key(source, &key["formula/".len()..]) && !key["formula/".len()..].starts_with("formula/")
        }
        // The list it is on, and its name there.
        SourceKind::Scoop => matches!(key.split_once('/'), Some((list, name))
            if crate::source::scoop::repository_of(list).is_some() && ok(name, &['+']) && !name.starts_with('-')),
        SourceKind::AppImageHub | SourceKind::DebGet => {
            key.len() <= 128 && ok(key, &['+']) && !key.starts_with('-') && !key.contains("..")
        }
        // A Mac app's bundle identifier.
        SourceKind::Sparkle => key.len() <= 155 && ok(key, &[]) && !key.starts_with('-') && !key.contains(".."),
        SourceKind::Fonts => {
            key.len() <= 80
                && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !key.is_empty()
        }
        SourceKind::Aur
        | SourceKind::Pacman
        | SourceKind::Apt
        | SourceKind::Dnf
        | SourceKind::Zypper
        | SourceKind::Apk
        | SourceKind::Homebrew => ok(key, &['+', '@']) && !key.starts_with('-'),
        SourceKind::Snap => key.len() <= 40 && ok(key, &[]) && !key.starts_with('-'),
        // A number the store gave the app.
        SourceKind::Steam | SourceKind::MacAppStore | SourceKind::Gog | SourceKind::FreeToGame => {
            (1..=12).contains(&key.len()) && key.chars().all(|c| c.is_ascii_digit())
        }
        SourceKind::Amazon => crate::account::amazon_key_ok(key),
        SourceKind::Itch => crate::account::itch_key_ok(key),
        SourceKind::Launchers => crate::launchers::key_ok(key),
        SourceKind::AddOns => crate::addons::games::Key::read(key).is_some(),
        SourceKind::Extensions => crate::addons::apps::Key::read(key).is_some(),
        SourceKind::Server => crate::servers::key_ok(key),
        // A namespace of Epic's: 32 letters and digits, or a word for its oldest games.
        SourceKind::Epic => {
            (1..=64).contains(&key.len())
                && !key.starts_with('-')
                && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        }
        // A product id: twelve capitals and digits (9NCBCSZSJRSB), or fourteen for a
        // program the Store lists but does not package itself (XPDC2RH70K22MN).
        // (A game in Xbox Cloud Gaming goes by the same.)
        SourceKind::MicrosoftStore | SourceKind::XboxCloud => {
            matches!(key.len(), 12 | 14) && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        }
        // Publisher.Package, as winget writes them.
        SourceKind::Winget => key.len() <= 128 && key.contains('.') && ok(key, &['+']),
        // A click package's name: the app's, a dot, and its maker's.
        SourceKind::OpenStore => {
            key.len() <= 128 && key.contains('.') && !key.starts_with('-') && !key.contains("..") && ok(key, &[])
        }
        // An Android package name: at least two dotted parts.
        SourceKind::FDroid | SourceKind::GooglePlay | SourceKind::Obtainium => {
            key.len() <= 255 && key.split('.').count() >= 2 && key.split('.').all(|part| ok(part, &[]))
        }
        // The repository's short name, then the app's package name in it.
        SourceKind::Repo => matches!(key.split_once('/'), Some((repo, package))
            if ok(repo, &[]) && repo.len() <= 40 && valid_key(SourceKind::FDroid, package)),
        // Flatpak's name for the store, then the app's id in it.
        SourceKind::FlatpakStore => matches!(key.split_once('/'), Some((remote, id))
            if crate::source::flatpaks::valid_remote(remote) && valid_key(SourceKind::Flathub, id)),
        // A reverse-DNS application id: at least three dotted parts.
        SourceKind::Flathub => {
            key.len() <= 255 && key.split('.').count() >= 3 && key.split('.').all(|part| ok(part, &[]))
        }
        // A host name: labels of letters, digits and hyphens, with at least one dot.
        SourceKind::Web => {
            key.len() <= 253
                && key.contains('.')
                && key.split('.').all(|label| {
                    !label.is_empty()
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                })
        }
    }
}

impl std::fmt::Display for AppId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.source.prefix(), self.key)
    }
}

impl AppSummary {
    /// Whether it belongs on a TV: it can be used with a remote or a game controller,
    /// by its source's word or because it was made for a TV, or it is something to
    /// watch, listen to or play. What a TV recommends keeps to these; a search there
    /// still finds the rest, marked as made for another kind of device.
    pub fn suits_tv(&self) -> bool {
        self.controls.remote
            || self.controls.gamepad
            || self.categories.iter().any(|kind| matches!(*kind, "video" | "music" | "games" | "scores"))
            || matches!(
                self.id.source,
                SourceKind::Steam
                    | SourceKind::Gog
                    | SourceKind::Epic
                    | SourceKind::Amazon
                    | SourceKind::Launchers
                    | SourceKind::XboxCloud
                    | SourceKind::Itch
                    | SourceKind::FreeToGame
            )
    }

    /// The kind of device it was made for, where that is not a TV: "For phones" for
    /// what Android's stores carry or its makers made for touch, "For desktop" where
    /// its makers say it needs a mouse or a keyboard (a TV's screen is large). `None`
    /// where it suits a TV or can be used on one, is a website (which a TV's browser
    /// opens as well as any), or nothing says. (Never at odds with
    /// [`AppSummary::fit_for_tv`], which the app's page shows.)
    pub fn made_for_other_than_tv(&self) -> Option<&'static str> {
        if self.suits_tv() || matches!(self.id.source, SourceKind::Web | SourceKind::XboxCloud) {
            return None;
        }
        match self.fit_for_tv() {
            Fit::Phone => Some("For phones"),
            Fit::Desk => Some("For desktop"),
            _ => None,
        }
    }

    /// How well it suits a TV, from what is known of how it is driven (see [`Fit`]).
    ///
    /// What each level rests on: `TvReady` on the store's own list of what is made
    /// for a TV and the websites it marks as fit for one (`controls.remote`).
    /// `TvWorkable` on somebody's word that a controller drives it: Steam's "full" or
    /// "partial" controller support, the gamepad flag a source or the store's lists
    /// set; and on its being a website, which a TV's browser drives with a pointer.
    /// `Phone` on its coming from one of Android's stores, or its makers requiring
    /// touch. `Desk` on its makers' word that it needs a mouse or keyboard (AppStream
    /// `requires`). Everything else is `NotChecked`: nothing says.
    ///
    /// The kind of app it is counts for nothing here: being a game, a video player
    /// or a music app once made it "workable", and a wine-bottle manager, a crossword
    /// and a video downloader were all marked as fit for the sofa. (What a TV
    /// *recommends* still goes by kind: see [`AppSummary::suits_tv`].)
    /// (Until 0.10.2 everything else was `Desk`, a guess: on postmarketOS every
    /// package read "made for a desk".)
    ///
    /// How it is driven is taken from every source it is known at this run, not
    /// from this listing alone (see `merge::driven`): a controller that Steam says
    /// drives a game drives the copy GOG sells too.
    pub fn fit_for_tv(&self) -> Fit {
        let controls = crate::merge::driven(self);
        // A website is driven by Crumpet Browser with a remote; made for a TV where
        // the browser shows it in its own TV interface (see `browser_profiles`).
        if self.id.source == SourceKind::Web {
            return match crate::browser_profiles::tv_interface(&self.id.key) {
                true => Fit::TvReady,
                false => Fit::TvWorkable,
            };
        }
        if controls.remote {
            Fit::TvReady
        } else if controls.gamepad || controls.partly || self.id.source == SourceKind::Web {
            Fit::TvWorkable
        } else if matches!(
            self.id.source,
            SourceKind::GooglePlay | SourceKind::FDroid | SourceKind::Repo | SourceKind::Obtainium
        ) || controls.needs_touch
        {
            Fit::Phone
        } else if controls.needs_mouse {
            Fit::Desk
        } else {
            Fit::NotChecked
        }
    }

    /// The same for whichever device is in hand, said only where the app was made
    /// for another kind: on a TV always (how well it suits one is what a person
    /// there wants to know, "Not checked on TVs" included); on a phone, what was made
    /// for one, and what its makers say needs a desk. A desk is told nothing: what is
    /// made for a TV or a phone and runs on a desk at all is used there with a mouse
    /// as well as anything. Where nothing says, a phone is told nothing either.
    pub fn fit(&self, device: crate::platform::FormFactor) -> Option<Fit> {
        use crate::platform::FormFactor;
        match device {
            // (Nobody drives a font.)
            FormFactor::Tv if self.id.source == SourceKind::Fonts => None,
            FormFactor::Tv => Some(self.fit_for_tv()),
            FormFactor::Mobile => {
                let controls = crate::merge::driven(self);
                // What its makers made for a phone is a phone's app wherever it is from.
                // Their word that it needs a desk comes before a tester's that it works.
                if controls.touch || controls.needs_touch {
                    Some(Fit::Phone)
                } else if controls.declared_desk() {
                    Some(Fit::Desk)
                } else if controls.phone_tested {
                    Some(Fit::WorksOnPhones)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// The same for the device itself, a gaming handheld included, however it is used
    /// just now. There, what works with its own controls says so (a controller drives
    /// it, or Valve found it playable on the Steam Deck), and so does what its makers
    /// say needs a mouse or keyboard and what Valve lists as unsupported on the Deck.
    /// Where nothing says, nothing is said: it has a touch screen, and most have
    /// something to move a pointer with, so an app is not beyond use there.
    pub fn fit_here(&self, device: &crate::platform::Platform) -> Option<Fit> {
        if !device.handheld {
            return self.fit(device.form_factor);
        }
        let controls = crate::merge::driven(self);
        // (Its own listing's word alone: Valve tests the copy Steam sells, and what
        // stops that one, an anti-cheat say, need not be in another shop's.)
        if self.controls.deck_unsupported {
            Some(Fit::DeckUnsupported)
        } else if controls.gamepad || controls.remote || controls.deck_playable {
            Some(Fit::WorksOnHandhelds)
        } else if controls.needs_mouse {
            Some(Fit::Desk)
        } else {
            None
        }
    }

    /// An app known only by id and name; the source fills in what else it has.
    pub fn new(id: AppId, name: impl Into<String>) -> AppSummary {
        AppSummary {
            id,
            project: None,
            name: name.into(),
            author: String::new(),
            summary: String::new(),
            popularity: None,
            homepage: String::new(),
            license: None,
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: None,
            warning: None,
            origin: None,
            installed_version: None,
            installed_size: None,
            links: Vec::new(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
            also_needs: None,
            cloud_saves: false,
            through_proton: false,
            owned: false,
            beside: None,
            released: None,
            to_come: false,
            adds_to: None,
        }
    }
}

/// What an app is known to work with besides a mouse and keyboard, by its source's
/// word or because of what opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Controls {
    pub remote: bool,
    pub gamepad: bool,
    /// A controller does some of it (Steam's "partial" support): enough to say it
    /// can be used from a sofa, not enough to say it "works with a gamepad".
    pub partly: bool,
    /// Made to be used on a phone's screen: Flathub's `isMobileFriendly`, or the
    /// same rule applied to its makers' AppStream data in a distribution's catalog
    /// (see `appstream::relations`).
    pub touch: bool,
    /// Its makers say it needs a mouse or a keyboard: every input its AppStream data
    /// requires is one of those two.
    pub needs_mouse: bool,
    /// Its makers say it needs a screen larger than a phone's: its AppStream data
    /// requires 768 logical pixels or more on the shortest side.
    pub needs_big_screen: bool,
    /// Its makers say it needs a touch screen: touch is all its AppStream data
    /// requires.
    pub needs_touch: bool,
    /// Somebody else tried it on a phone and it works well there: LinuxPhoneApps.org
    /// rates it 4 or 5 of 5 (see `phoneapps`). Its makers may not have meant it for one.
    pub phone_tested: bool,
    /// Valve tested it on the Steam Deck and found it plays there, as it comes
    /// ("Verified") or with some help from the Deck's trackpads, touch screen or
    /// settings ("Playable").
    pub deck_playable: bool,
    /// Valve tested it on the Steam Deck and lists it as unsupported there.
    pub deck_unsupported: bool,
}

impl Controls {
    /// Everything either says (what one source says of an app holds for the others).
    pub fn join(&mut self, other: Controls) {
        self.remote |= other.remote;
        self.gamepad |= other.gamepad;
        self.partly |= other.partly;
        self.touch |= other.touch;
        self.needs_mouse |= other.needs_mouse;
        self.needs_big_screen |= other.needs_big_screen;
        self.needs_touch |= other.needs_touch;
        self.phone_tested |= other.phone_tested;
        self.deck_playable |= other.deck_playable;
        self.deck_unsupported |= other.deck_unsupported;
    }

    /// Its makers say it is for a desk: it needs a mouse or keyboard, or a large
    /// screen. Only then does Crumpet say "made for a desk".
    pub fn declared_desk(&self) -> bool {
        self.needs_mouse || self.needs_big_screen
    }
}

/// A video a store publishes for an app: a trailer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Video {
    pub name: String,
    /// A still picture of it, to show before it is played.
    pub thumbnail: String,
    pub url: String,
}

/// Something an app's makers wrote for the people who use it: an announcement, a
/// note on what they are working on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct News {
    pub title: String,
    /// The day it was written, as `YYYY-MM-DD`.
    pub date: String,
    /// Who signed it, where the source says.
    pub by: String,
    /// How it begins, as plain text.
    pub text: String,
    /// Where the whole of it is.
    pub link: String,
    /// What sort of post it is, for the word shown on it.
    pub kind: NewsKind,
    /// A picture to show with it before it is opened: the first one in the post,
    /// or the still of a video it carries. Empty where it has neither.
    pub picture: String,
    /// That picture stands for a video.
    pub video: bool,
    /// Where the post's video is: a short clip Steam keeps (an MP4 file on its own
    /// servers, which Crumpet Market plays itself), or a YouTube page, which only
    /// YouTube may play (see [`News::video_is_youtube`]). Empty where it has none.
    pub video_url: String,
    /// How many pictures the post has in all.
    pub pictures: usize,
    /// The version it is about, where it is a version's notes and says which
    /// ("2.51"). The interface titles such a post "Version 2.51" in the person's own
    /// language when it has no title of its own.
    pub version: String,
}

impl News {
    /// Is its video on YouTube? YouTube's terms let its videos be played only on its
    /// own pages and player, and it gives nobody an address of the stream itself, so
    /// such a video is opened where YouTube plays it.
    pub fn video_is_youtube(&self) -> bool {
        self.video_url.starts_with("https://www.youtube.com/")
    }
}

/// What sort of thing a post from an app's makers is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewsKind {
    /// A new version and what is in it.
    Update,
    /// Anything else they wanted to say.
    #[default]
    Announcement,
    /// Something with dates: a sale, a free weekend.
    Event,
}

impl NewsKind {
    /// Told from the post's own marks where the source gives any (`notes`: it is
    /// marked as release notes), and otherwise from its title. [The title's words
    /// are a guess: a post titled "Winter Sale" is an event, one titled "Patch 2.3"
    /// an update, and a post that mentions neither is an announcement.]
    pub fn of(title: &str, notes: bool) -> NewsKind {
        let title = title.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| title.contains(word));
        let update = ["patch", "hotfix", "update ", "changelog", "release notes", "is out"]; // (not shown)
        let event = ["sale", "% off", "free weekend", "festival", "event", "tournament"]; // (not shown)
        if notes || has(&update) {
            NewsKind::Update
        } else if has(&event) {
            NewsKind::Event
        } else {
            NewsKind::Announcement
        }
    }
}

/// A price cut: how much is off, and what it cost before.
#[derive(Debug, Clone, PartialEq)]
pub struct Discount {
    /// Out of a hundred. 0 where the store gave the old price and no figure.
    pub percent: u8,
    /// The usual price, as the store words it: "$59.99".
    pub was: String,
}

impl Discount {
    /// From a usual and a present price in hundredths, where the present one is less.
    pub fn between(usual: u64, now: u64, said: u8, was: String) -> Option<Discount> {
        if usual == 0 || now >= usual || was.is_empty() {
            return None;
        }
        let worked_out = ((usual - now) * 100 + usual / 2) / usual;
        let percent = if (1..=100).contains(&said) { said } else { worked_out.min(100) as u8 };
        Some(Discount { percent, was })
    }
}

/// What a game store sells or gives beside its games, by the store's own word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// A part of a game to try it by.
    Demo,
    /// More for a game (DLC): of no use without it.
    AddOn,
    Soundtrack,
    /// A film, a series, a trailer.
    Video,
    /// A program: Wallpaper Engine.
    Program,
    /// Something else that is not played, such as a device.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppSummary {
    pub id: AppId,
    /// The number a code host knows the project by, which nobody else's can have (see
    /// `guard::Seen::project`).
    pub project: Option<u64>,
    pub name: String,
    pub author: String,
    pub summary: String,
    /// Stars on GitHub, votes on the AUR.
    pub popularity: Option<u64>,
    pub homepage: String,
    pub license: Option<String>,
    /// The kinds of app it is, as its source files it: keys of `categories::ALL`, the
    /// most telling first, at most two.
    pub categories: Vec<&'static str>,
    /// For a game, its kind: a key of `categories::GAME_KINDS`.
    pub game_kind: Option<&'static str>,
    /// Version if the source's listing already knows it (the AUR does, GitHub search does not).
    pub version: Option<String>,
    /// Short label for the file that would be installed, e.g. "AppImage · x86_64".
    /// Filled in once releases were checked against this machine.
    pub install_label: Option<String>,
    /// Flagged by the source (AUR "out of date").
    pub warning: Option<String>,
    /// Where exactly it comes from, when the source has several places: the repository
    /// name (`cachyos-v3`, `extra`, `noble-updates/main`).
    pub origin: Option<String>,
    /// The version the system's package manager already has installed, if any.
    pub installed_version: Option<String>,
    /// How much room it takes once installed, in bytes, where the source says.
    pub installed_size: Option<u64>,
    /// Other pages its makers name, each by what it is for (`bugs`, `donate`,
    /// `source`, `help`) and its address. Only `https` ones are kept.
    pub links: Vec<(&'static str, String)>,
    /// Licence agreements its listing names (winget's `LicenseUrl` and `Agreements`):
    /// what installing it accepts for the person (see `agreements`).
    pub agreements: Vec<crate::agreements::Agreement>,
    /// Star rating from people who use it, where a ratings service knows the app.
    pub rating: Option<Rating>,
    /// Address of the app's own icon, when the source gives one.
    pub icon_url: Option<String>,
    /// How many times its recent releases' files were downloaded, where the host counts.
    pub downloads: Option<u64>,
    /// The source has confirmed that the app is published by its own developer.
    pub verified: bool,
    /// Recent interest on a 0..1 scale, where the source measures it (the AUR's
    /// "popularity", which fades when people stop voting).
    pub momentum: Option<f32>,
    /// What it costs where it is sold, as that store words it: "Free", "$9.99". `None`
    /// for sources where everything is free of charge.
    pub price: Option<String>,
    /// Sold for less than usual right now, by its store's own word.
    pub discount: Option<Discount>,
    /// What it is known to be worked with from the sofa. Nothing set means "not
    /// known", never "it does not".
    pub controls: Controls,
    /// For people of 18 or over, by its source's own word (Steam's "adult only"
    /// descriptors, an age rating of 18, a site listed as adult). Hidden unless the
    /// person has said to show such things.
    pub adult: bool,
    /// The youngest age its rating is for (PEGI 12, ESRB Teen, an app's own content
    /// rating), where its source says: Family mode's age hides what is above it.
    pub min_age: Option<u8>,
    /// Gambling or piracy: not for adults only, but not for a family either. Shown
    /// like anything else, never recommended, and gone in Family mode.
    pub restricted: bool,
    /// The room it takes once installed, as its store says before it is installed:
    /// Flathub's installed size, the disk space a Steam game's page asks for, the
    /// Mac App Store's size. `None` where the store says nothing of it.
    pub space: Option<u64>,
    /// Another company's account, and the launcher it plays through, that a game
    /// needs as well as the store it is bought at (Steam says so: "Ubisoft Connect
    /// account"). `None` where nothing else is needed, or nothing is said.
    pub also_needs: Option<AlsoNeeds>,
    /// Its saves are kept in its store's cloud (Steam Cloud, GOG's cloud saves), by
    /// the store's own word. `false` where nothing is said.
    pub cloud_saves: bool,
    /// A Windows game that Steam on this device, Linux, runs through Proton, by
    /// Steam's word of the systems it is for. What players report of how it runs is
    /// ProtonDB's (see `meta::protondb`).
    pub through_proton: bool,
    /// The person's account at itch.io has it, by itch.io's word. Anybody puts anything up
    /// there: only what they have got themselves is joined with another store's game (see
    /// `merge`). `false` for every other source, which has no need of it.
    pub owned: bool,
    /// What it is where its store says that it is not a game itself: a search at Steam
    /// finds a game's soundtrack and add-ons beside it. `None` for a game, and where
    /// nothing is said, which is every other store.
    pub beside: Option<Beside>,
    /// The day it came out, or is to (see `to_come`), as `YYYY-MM-DD`, where its source
    /// says one with what it lists.
    pub released: Option<String>,
    /// Its store lists it, and says that it is not out yet.
    pub to_come: bool,
    /// The game it is an add-on to, where its source says which with what it lists: a
    /// list shows it under that game (see `addons::under_their_games`).
    pub adds_to: Option<AddsTo>,
}

/// The game an add-on is for: its id, and what it is called there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddsTo {
    pub id: AppId,
    pub name: String,
}

/// A store's own artwork for the top of an app's page (see `Source::page_art`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Art {
    /// Wide, to fill the top of the page: 1920x620 at Steam, about 2560x670 at GOG.
    pub hero: Option<String>,
    /// The same at twice the size, where the store has one (Steam's 3840x1240), for
    /// a window wider than the plain one can fill sharply.
    pub hero_large: Option<String>,
    /// Tall, a game's cover: Steam's 600x900, GOG's box art.
    pub poster: Option<String>,
}

/// An account at another company that a game needs, and where known, the launcher
/// it is played through and that launcher's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlsoNeeds {
    /// Whose account: "Ubisoft", "EA".
    pub account: String,
    /// The launcher: "Ubisoft Connect", "EA app".
    pub launcher: Option<String>,
    /// Where the launcher is to be had.
    pub page: Option<String>,
}

/// An average star rating and how many people gave one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    /// 0.0 to 5.0.
    pub stars: f32,
    pub count: u32,
    /// How many gave one star, two, ... five.
    pub spread: [u32; 5],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// `sha256:<hex>` when the source publishes one, or `sha512:<hex>`.
    pub digest: Option<String>,
    /// Set by sources that know exactly what the asset is (the AUR); otherwise the
    /// file name is classified.
    pub info: Option<AssetInfo>,
    /// The software source a package file sets up for itself when it is installed,
    /// as its maker's recipe says (`dl.google.com`): said on the page before it is
    /// installed. A package that sets one up unannounced is not installed (see
    /// `install::package`).
    pub adds_source: Option<String>,
    /// A snap with classic confinement: installed with `--classic`, outside the snap
    /// sandbox, and said so before the password.
    pub classic: bool,
}

impl Asset {
    /// Could what arrives have been changed on the way without anyone noticing? A file
    /// at an `http://` address with no SHA-256 to hold it against. An update of such a
    /// file waits for the person.
    pub fn may_be_changed_on_the_way(&self) -> bool {
        let checked = self.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")); // (not shown)
        let checked = checked.is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()));
        self.url.to_ascii_lowercase().starts_with("http://") && !checked
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub published: String,
    pub prerelease: bool,
    /// How many times this release's files were downloaded, where the host counts.
    pub downloads: Option<u64>,
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// A file from a release that works on this machine, and how to install it.
#[derive(Debug, Clone)]
pub struct InstallOption {
    pub asset: Asset,
    pub info: AssetInfo,
    pub verdict: Verdict,
    pub plan: InstallPlan,
}

impl InstallOption {
    pub fn label(&self) -> String {
        self.info.label()
    }
}

/// A file that was filtered out, with the reason shown to the person on request.
#[derive(Debug, Clone, PartialEq)]
pub struct HiddenAsset {
    pub name: String,
    pub reason: String,
    /// The file itself, so it can still be downloaded by someone who knows better.
    pub asset: Asset,
}

#[derive(Debug, Clone)]
pub struct ResolvedRelease {
    pub version: String,
    pub published: String,
    pub prerelease: bool,
    pub notes: String,
    /// Best first.
    pub options: Vec<InstallOption>,
    pub hidden: Vec<HiddenAsset>,
}

#[derive(Debug, Clone)]
pub struct AppDetails {
    pub summary: AppSummary,
    /// The newest release that has something for this machine. `None` if no release does.
    pub release: Option<ResolvedRelease>,
    /// Why `release` is `None`, in words.
    pub unavailable_reason: Option<String>,
    /// Every recent release that has something for this machine, newest first, so an
    /// older version can be chosen. Includes `release`.
    pub versions: Vec<ResolvedRelease>,
    /// The days its versions came out, newest first, whether or not each has a
    /// file for this machine: how often it is worked on (see `advice::health`).
    pub history: Vec<String>,
    /// What its store ticks off besides what the summary says: accessibility, sound,
    /// controllers, in the order they are shown in (Steam's games; see `marks`).
    pub marks: Vec<crate::marks::Mark>,
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    if bytes == 0 {
        return String::new();
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 || value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A time in seconds since 1970 as its `YYYY-MM-DD` date (Howard Hinnant's
/// civil-from-days). Empty for no time at all.
pub fn date_from_unix(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since the Unix epoch for a `YYYY-MM-DD` date (Howard Hinnant's days-from-civil).
pub(crate) fn days_from_date(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// How many days ago a `YYYY-MM-DD` date was. `None` when it cannot be read or
/// lies in the future.
pub fn days_since(date: &str, now_unix: u64) -> Option<i64> {
    let days = (now_unix / 86_400) as i64 - days_from_date(date)?;
    (days >= 0).then_some(days)
}

/// "today", "3 days ago", "5 months ago", "2 years ago" for a `YYYY-MM-DD` date.
/// Empty when the date cannot be read or lies in the future.
pub fn age_label(date: &str, now_unix: u64) -> String {
    let Some(then) = days_from_date(date) else { return String::new() };
    let days = (now_unix / 86_400) as i64 - then;
    let plural = |n: i64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    match days {
        d if d < 0 => String::new(),
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        d if d < 60 => plural(d, "day"),
        d if d < 730 => plural(d / 30, "month"),
        d => plural(d / 365, "year"),
    }
}

pub fn human_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.0}k", n as f64 / 1000.0)
    } else if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_well_an_app_suits_a_tv_is_told_from_how_it_is_driven() {
        use crate::platform::FormFactor;
        // Each its own id: how an app is driven is remembered by id for the run
        // (`merge::driven`), so two made-up apps must not share one.
        let made_up = std::sync::atomic::AtomicU32::new(0);
        let at = |source: SourceKind| {
            let n = made_up.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            AppSummary::new(AppId::new(source, format!("fit-test-{n}")), "X")
        };
        // Marked as made for a TV (the store's own list, its makers' word).
        let mut made = at(SourceKind::Flathub);
        made.controls.remote = true;
        assert_eq!(made.fit_for_tv(), Fit::TvReady);
        // A website is Crumpet Browser's to drive: workable, unless the browser has
        // a TV interface for it (see `browser_profiles`).
        assert_eq!(at(SourceKind::Web).fit_for_tv(), Fit::TvWorkable);
        // Somebody says a controller drives it, wholly or partly: usable, not made for it.
        let mut pad = at(SourceKind::Flathub);
        pad.controls.gamepad = true;
        assert_eq!(pad.fit_for_tv(), Fit::TvWorkable);
        let mut partly = at(SourceKind::Steam);
        partly.controls.partly = true;
        assert_eq!(partly.fit_for_tv(), Fit::TvWorkable);
        // Being a game, or something to watch or listen to, says nothing of how it is
        // driven: a game no store calls controller-ready is not checked on a TV.
        assert_eq!(at(SourceKind::Steam).fit_for_tv(), Fit::NotChecked);
        let mut player = at(SourceKind::Flathub);
        player.categories = vec!["video", "games"];
        assert_eq!(player.fit_for_tv(), Fit::NotChecked);
        assert_eq!(at(SourceKind::Web).fit_for_tv(), Fit::TvWorkable, "the TV's browser drives any site");
        // Nothing says so: not checked, never "made for a desk" (on postmarketOS every
        // package once read so); from Android's stores, a phone app.
        assert_eq!(at(SourceKind::Flathub).fit_for_tv(), Fit::NotChecked);
        assert_eq!(at(SourceKind::FDroid).fit_for_tv(), Fit::Phone);
        assert_eq!(at(SourceKind::Obtainium).fit_for_tv(), Fit::Phone);
        // Its makers say it needs a mouse: made for a desk. Touch alone: a phone's.
        let mut desk = at(SourceKind::Apk);
        desk.controls.needs_mouse = true;
        assert_eq!(desk.fit_for_tv(), Fit::Desk);
        assert_eq!(desk.fit(FormFactor::Mobile), Some(Fit::Desk));
        let mut big = at(SourceKind::Apt);
        big.controls.needs_big_screen = true;
        assert_eq!(big.fit_for_tv(), Fit::NotChecked, "a TV's screen is big");
        assert_eq!(big.fit(FormFactor::Mobile), Some(Fit::Desk));
        let mut touch = at(SourceKind::Apk);
        touch.controls.needs_touch = true;
        assert_eq!(touch.fit_for_tv(), Fit::Phone);
        // On other devices it is said only of what was made for another kind, and
        // where nothing says, nothing is said.
        assert_eq!(at(SourceKind::Flathub).fit(FormFactor::Tv), Some(Fit::NotChecked));
        assert_eq!(at(SourceKind::Flathub).fit(FormFactor::Desktop), None);
        assert_eq!(at(SourceKind::Fonts).fit(FormFactor::Tv), None, "a font is not driven");
        assert_eq!(desk.fit(FormFactor::Desktop), None);
        assert_eq!(at(SourceKind::FDroid).fit(FormFactor::Mobile), None);
        assert_eq!(at(SourceKind::GitHub).fit(FormFactor::Mobile), None);
        assert_eq!(at(SourceKind::Apk).fit(FormFactor::Mobile), None);
        let mut phone = at(SourceKind::Apk);
        phone.controls.touch = true;
        assert_eq!(phone.fit(FormFactor::Mobile), Some(Fit::Phone));
    }

    #[test]
    fn a_tv_app_is_one_for_a_remote_or_to_watch_listen_or_play() {
        let app = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "App");
        let mut tool = app("flathub:org.example.Tool");
        assert!(!tool.suits_tv());
        // Nothing says what it is for: nothing is said.
        assert_eq!(tool.made_for_other_than_tv(), None);
        let mut desk = app("flathub:org.example.Desk");
        desk.controls.needs_mouse = true;
        assert_eq!(desk.made_for_other_than_tv(), Some("For desktop"));
        // A large screen is what a TV has; an Android app on the TV's home screen that
        // never said it does without touch can be used there.
        let mut big = app("flathub:org.example.Big");
        big.controls.needs_big_screen = true;
        assert_eq!(big.made_for_other_than_tv(), None);
        let mut launcher = app("fdroid:org.example.launcher");
        launcher.controls.partly = true;
        assert_eq!((launcher.fit_for_tv(), launcher.made_for_other_than_tv()), (Fit::TvWorkable, None));
        tool.controls.remote = true;
        assert!(tool.suits_tv());
        let mut player = app("flathub:org.example.Player");
        player.categories = vec!["video"];
        assert!(player.suits_tv());
        let mut match_day = app("web:nhl.com");
        match_day.categories = vec!["scores"];
        assert!(match_day.suits_tv());
        assert!(app("steam:620").suits_tv());
        assert_eq!(app("play:com.example.notes").made_for_other_than_tv(), Some("For phones"));
        // A website opens in a TV's browser as well as anywhere.
        assert_eq!(app("web:example.com").made_for_other_than_tv(), None);
    }

    #[test]
    fn bilby_knows_itself_however_it_is_spelled() {
        assert!(is_itself(&AppId::parse("github:andrewgbest/bilby").unwrap()));
        assert!(is_itself(&AppId::parse(ITSELF).unwrap()));
        assert!(is_itself(&AppId::parse("github:oncrumpet/crumpet-market").unwrap()));
        assert!(same_app(ITSELF, ITSELF_AS_MARKET) && same_app("github:a/B", "github:A/b"));
        assert!(!same_app(ITSELF, "github:someone/Crumpet-Market") && !same_app("github:a/b", "github:a/c"));
        assert!(!is_itself(&AppId::parse("github:someone/bilby").unwrap()));
    }

    #[test]
    fn dates_from_seconds() {
        assert_eq!(date_from_unix(0), "");
        assert_eq!(date_from_unix(86_400), "1970-01-02");
        assert_eq!(date_from_unix(1_700_000_000), "2023-11-14");
        assert_eq!(date_from_unix(1_709_164_800), "2024-02-29");
    }

    #[test]
    fn ids_round_trip() {
        let id = AppId::parse("github:sharkdp/bat").unwrap();
        assert_eq!(id.source, SourceKind::GitHub);
        assert_eq!(id.to_string(), "github:sharkdp/bat");
        assert_eq!(AppId::parse("aur:paru").unwrap().key, "paru");
        assert!(AppId::parse("nope").is_none());
        assert!(AppId::parse("npm:left-pad").is_none());
        // A package name is handed to a package manager: never one it would read as an option.
        for kind in [SourceKind::Aur, SourceKind::Pacman, SourceKind::Apt, SourceKind::Dnf, SourceKind::Snap] {
            assert!(!valid_key(kind, "-Syu") && !valid_key(kind, "--overwrite"), "{kind:?}");
            assert!(valid_key(kind, "g++-13") || kind == SourceKind::Snap);
        }
    }

    #[test]
    fn pasted_links_are_understood() {
        let gh = |s: &str| AppId::from_user_input(s).map(|id| id.to_string());
        assert_eq!(gh("https://github.com/sharkdp/bat").as_deref(), Some("github:sharkdp/bat"));
        assert_eq!(gh("https://github.com/sharkdp/bat/releases/tag/v0.24.0").as_deref(), Some("github:sharkdp/bat"));
        assert_eq!(gh("github.com/sharkdp/bat.git").as_deref(), Some("github:sharkdp/bat"));
        assert_eq!(gh("https://codeberg.org/forgejo/forgejo").as_deref(), Some("codeberg:forgejo/forgejo"));
        assert_eq!(gh("ann/lamps#wall").as_deref(), Some("github:ann/lamps#wall"));
        assert_eq!(gh("github:ann/lamps#wall").as_deref(), Some("github:ann/lamps#wall"));
        assert_eq!(gh("https://github.com/ann/lamps#readme").as_deref(), Some("github:ann/lamps"));
        assert_eq!(gh("ann/lamps#12").as_deref(), Some("github:ann/lamps"));
        assert_eq!(gh("codeberg.org/fern/notes/releases").as_deref(), Some("codeberg:fern/notes"));
        assert_eq!(gh("codeberg:fern/notes").as_deref(), Some("codeberg:fern/notes"));
        assert_eq!(gh("https://codeberg.org/fern"), None);
        assert_eq!(gh("  sharkdp/bat ").as_deref(), Some("github:sharkdp/bat"));
        assert_eq!(gh("github:sharkdp/bat").as_deref(), Some("github:sharkdp/bat"));
        assert_eq!(gh("https://aur.archlinux.org/packages/paru-bin").as_deref(), Some("aur:paru-bin"));
        // Flathub's install links, as its website's Install button gives them.
        assert_eq!(gh("appstream://org.gimp.GIMP").as_deref(), Some("flathub:org.gimp.GIMP"));
        assert_eq!(gh("appstream:org.gimp.GIMP.desktop").as_deref(), Some("flathub:org.gimp.GIMP"));
        assert_eq!(
            gh("flatpak+https://dl.flathub.org/repo/appstream/org.gimp.GIMP.flatpakref").as_deref(),
            Some("flathub:org.gimp.GIMP")
        );
        assert_eq!(
            gh("https://dl.flathub.org/repo/appstream/org.gimp.GIMP.flatpakref").as_deref(),
            Some("flathub:org.gimp.GIMP")
        );
        assert_eq!(gh("appstream://../etc/passwd"), None, "not an app's id");
        assert_eq!(gh("aur:yay").as_deref(), Some("aur:yay"));
        // The Microsoft Store's pages, new and old, and its id in either case.
        assert_eq!(
            gh("https://apps.microsoft.com/detail/9NCBCSZSJRSB?hl=en-US&gl=US").as_deref(),
            Some("msstore:9NCBCSZSJRSB")
        );
        assert_eq!(gh("https://apps.microsoft.com/detail/xpdc2rh70k22mn").as_deref(), Some("msstore:XPDC2RH70K22MN"));
        assert_eq!(
            gh("https://www.microsoft.com/en-us/p/spotify-music/9ncbcszsjrsb").as_deref(),
            Some("msstore:9NCBCSZSJRSB")
        );
        assert_eq!(gh("https://www.microsoft.com/en-us/windows"), None);
        assert_eq!(gh("msstore:9NCBCSZSJRSB").as_deref(), Some("msstore:9NCBCSZSJRSB"));
        assert_eq!(gh("msstore:spotify"), None);
        assert_eq!(
            gh("https://play.google.com/store/apps/details?hl=en&id=org.mozilla.firefox&gl=CA").as_deref(),
            Some("play:org.mozilla.firefox")
        );
        assert_eq!(gh("https://play.google.com/store/apps/details?id=../x"), None);
        assert_eq!(gh("https://play.google.com/store/search?q=firefox"), None);
        // Ordinary searches are left alone.
        for words in ["bat", "text editor", "a/b/c", "", "https://example.com", "../etc", "github:../x", "c++/thing?x"]
        {
            assert_eq!(gh(words), None, "{words:?}");
        }
    }

    #[test]
    fn ages() {
        let now = 1_700_000_000; // 2023-11-14
        assert_eq!(age_label("2023-11-14", now), "today");
        assert_eq!(age_label("2023-11-13T23:00:00Z", now), "yesterday");
        assert_eq!(age_label("2023-11-04", now), "10 days ago");
        assert_eq!(age_label("2023-08-14", now), "3 months ago");
        assert_eq!(age_label("2020-11-14", now), "3 years ago");
        assert_eq!(age_label("2024-01-01", now), "", "future dates say nothing");
        assert_eq!(age_label("", now), "");
        assert_eq!(age_label("not-a-date", now), "");
        assert_eq!(age_label("2023-13-40", now), "");
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "");
        assert_eq!(human_size(900), "900 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(150 * 1024 * 1024), "150 MB");
        assert_eq!(human_count(950), "950");
        assert_eq!(human_count(48_200), "48k");
    }

    #[test]
    fn every_source_with_a_page_links_to_the_apps_own_page_there() {
        let page = |id: &str, distro: &str| source_page(&AppId::parse(id).unwrap(), distro);
        assert_eq!(page("github:owner/app", "").unwrap(), "https://github.com/owner/app");
        assert_eq!(page("aur:paru-bin", "CachyOS").unwrap(), "https://aur.archlinux.org/packages/paru-bin");
        assert_eq!(page("flathub:org.example.App", "").unwrap(), "https://flathub.org/apps/org.example.App");
        assert_eq!(page("pacman:vlc", "Arch Linux").unwrap(), "https://archlinux.org/packages/?name=vlc");
        assert!(page("apt:vlc", "Ubuntu 24.04").unwrap().starts_with("https://packages.ubuntu.com/"));
        assert!(page("apt:vlc", "Debian GNU/Linux 13").unwrap().starts_with("https://packages.debian.org/"));
        assert_eq!(page("steam:620", "").unwrap(), "https://store.steampowered.com/app/620");
        assert_eq!(page("winget:VideoLAN.VLC", "").unwrap(), "https://winget.run/pkg/VideoLAN/VLC");
        assert!(page("gog:1207658924", "").is_none(), "its page goes by a name, not this number");
    }

    #[test]
    fn what_was_tried_on_a_phone_works_on_phones_but_is_not_made_for_them() {
        use crate::platform::FormFactor;
        let mut app = AppSummary::new(AppId::parse("flathub:org.example.Tried").unwrap(), "Tried");
        app.controls.phone_tested = true;
        assert_eq!(app.fit(FormFactor::Mobile), Some(Fit::WorksOnPhones));
        assert_eq!(app.fit(FormFactor::Desktop), None);
        assert_eq!(app.fit_for_tv(), Fit::NotChecked, "a phone says nothing of a TV");
        app.controls.touch = true;
        assert_eq!(app.fit(FormFactor::Mobile), Some(Fit::Phone), "its makers' word comes first");
        // Another app: what was once said of an entry stands (see `merge::driven`).
        let mut app = AppSummary::new(AppId::parse("flathub:org.example.TriedDesk").unwrap(), "Tried");
        app.controls = Controls { phone_tested: true, needs_big_screen: true, ..Default::default() };
        assert_eq!(app.fit(FormFactor::Mobile), Some(Fit::Desk), "so does their word that it needs a desk");
    }

    #[test]
    fn on_a_handheld_an_app_says_whether_its_controls_are_enough() {
        use crate::platform::Platform;
        let deck = Platform::preset("steam-deck").unwrap();
        assert_eq!(deck.friendly(), "This handheld");
        let at = |source, key: &str, controls| {
            let mut app = AppSummary::new(AppId::new(source, key), key);
            app.controls = controls;
            app
        };
        let none = Controls::default();
        let said = |app: AppSummary| app.fit_here(&deck);
        let steam = SourceKind::Steam;
        assert_eq!(said(at(steam, "990001", Controls { gamepad: true, ..none })), Some(Fit::WorksOnHandhelds));
        assert_eq!(said(at(steam, "990002", Controls { deck_playable: true, ..none })), Some(Fit::WorksOnHandhelds));
        // Valve's own test comes before the makers' word that a controller works.
        let refused = Controls { gamepad: true, deck_unsupported: true, ..none };
        assert_eq!(said(at(steam, "990003", refused)), Some(Fit::DeckUnsupported));
        assert_eq!(
            said(at(SourceKind::Flathub, "hh.a.Mouse", Controls { needs_mouse: true, ..none })),
            Some(Fit::Desk)
        );
        assert_eq!(said(at(SourceKind::Flathub, "hh.a.Unknown", none)), None, "nothing known, nothing said");
        // "Playable" on the Deck's trackpads is no word for a TV or its remote.
        let playable = at(steam, "990004", Controls { deck_playable: true, ..none });
        assert_eq!(playable.fit_for_tv(), Fit::NotChecked);
        assert_eq!(playable.fit_here(&Platform::preset("linux-x64-arch").unwrap()), None);
    }

    #[test]
    fn every_source_is_listed_once_and_in_its_group() {
        let all: std::collections::HashSet<SourceKind> = SourceKind::ALL.into_iter().collect();
        assert_eq!(all.len(), SourceKind::ALL.len(), "none twice");
        let of =
            |group: SourceGroup| SourceKind::ALL.into_iter().filter(|kind| kind.group() == group).collect::<Vec<_>>();
        assert_eq!(of(SourceGroup::OpenSource), [SourceKind::GitHub, SourceKind::Codeberg, SourceKind::GitLab]);
        assert_eq!(of(SourceGroup::Added), [SourceKind::Own, SourceKind::FlatpakStore]);
        let games = of(SourceGroup::Games);
        assert!([SourceKind::Steam, SourceKind::Retro, SourceKind::XboxCloud].iter().all(|kind| games.contains(kind)));
        assert!(!games.contains(&SourceKind::Flathub) && of(SourceGroup::Apps).contains(&SourceKind::Flathub));
    }
}
