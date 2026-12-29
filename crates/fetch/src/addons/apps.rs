//! The apps that have add-ons of their own here, on which site, how the key of such an
//! add-on is written, and where on the device each app is.

use crate::dirs::Dirs;
use crate::model::{AddsTo, AppId, SourceKind};
use crate::platform::{LinuxFamily, Os, Platform};
use std::path::{Path, PathBuf};
use Site::{Blender, Gnome, Kodi, OpenVsx};

/// A site that publishes add-ons for apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Site {
    /// open-vsx.org, for editors made from the open part of Visual Studio Code.
    OpenVsx,
    /// extensions.blender.org.
    Blender,
    /// Kodi's own list. (There are others, which are no concern of this one.)
    Kodi,
    /// extensions.gnome.org.
    Gnome,
}

impl Site {
    pub const ALL: [Site; 4] = [OpenVsx, Blender, Kodi, Gnome];

    /// What it is called in its add-ons' keys.
    pub fn word(self) -> &'static str {
        match self {
            OpenVsx => "open-vsx", // (not shown)
            Blender => "blender",  // (not shown)
            Kodi => "kodi",        // (not shown)
            Gnome => "gnome",      // (not shown)
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OpenVsx => "Open VSX",           // (not shown)
            Blender => "Blender Extensions", // (not shown)
            Kodi => "Kodi's add-ons",
            Gnome => "GNOME Extensions", // (not shown)
        }
    }
}

/// An app that has add-ons at one of the sites.
#[derive(Debug, PartialEq, Eq)]
pub struct App {
    pub site: Site,
    pub name: &'static str,
    /// Its listings. An add-on names the one that this device has it from (see [`App::id`]).
    ids: &'static [(SourceKind, &'static str)],
    /// What people type for it.
    pub words: &'static [&'static str],
    /// Its name is in the names of other apps ("GNOME Calculator"), so that alone does not
    /// ask for its add-ons.
    pub everyday: bool,
    programs: &'static [&'static str],
    flatpak: Option<&'static str>,
    /// In the Applications folder of a Mac.
    mac: Option<&'static str>,
    /// Its number at Steam, and its program in the folder Steam puts it in.
    steam: Option<(&'static str, &'static str)>,
}

/// \[Seen on 2026-12-29: each Flathub, winget and Homebrew name in `alike.json` or
/// `essentials.json`; that Arch's `code` is set to Open VSX, in Arch's own
/// `product_json.diff`.\] Another editor that uses Open VSX is one more entry. Microsoft's
/// Visual Studio Code is not among them: neither its licence nor Open VSX says that the one
/// may be filled from the other.
pub const APPS: &[App] = &[
    // (not shown)
    App {
        site: OpenVsx,
        name: "VSCodium",
        ids: &[
            (SourceKind::Flathub, "com.vscodium.codium"),
            (SourceKind::Winget, "VSCodium.VSCodium"),
            (SourceKind::Homebrew, "vscodium"),
            (SourceKind::GitHub, "VSCodium/vscodium"),
        ],
        words: &["vscodium", "codium"],
        everyday: false,
        programs: &["codium"],
        flatpak: Some("com.vscodium.codium"),
        mac: Some("VSCodium.app/Contents/Resources/app/bin/codium"),
        steam: None,
    },
    App {
        site: OpenVsx,
        name: "Code - OSS",
        ids: &[(SourceKind::Pacman, "code")],
        words: &["code oss"], // (not shown)
        everyday: false,
        programs: &["code-oss"],
        flatpak: None,
        mac: None,
        steam: None,
    },
    App {
        site: Blender,
        name: "Blender",
        ids: &[
            (SourceKind::Flathub, "org.blender.Blender"),
            (SourceKind::Winget, "BlenderFoundation.Blender"),
            (SourceKind::Homebrew, "blender"),
            (SourceKind::Steam, "365670"),
            (SourceKind::Snap, "blender"),
        ],
        words: &["blender"],
        everyday: false,
        programs: &["blender"],
        flatpak: Some("org.blender.Blender"),
        mac: Some("Blender.app/Contents/MacOS/Blender"),
        steam: Some(("365670", if cfg!(windows) { "blender.exe" } else { "blender" })),
    },
    App {
        site: Kodi,
        name: "Kodi",
        ids: &[
            (SourceKind::Flathub, "tv.kodi.Kodi"),
            (SourceKind::Winget, "XBMCFoundation.Kodi"),
            (SourceKind::Homebrew, "kodi"),
        ],
        words: &["kodi"],
        everyday: false,
        programs: &["kodi"],
        flatpak: Some("tv.kodi.Kodi"),
        mac: Some("Kodi.app/Contents/MacOS/Kodi"),
        steam: None,
    },
    App {
        site: Gnome,
        name: "GNOME Shell", // (not shown)
        ids: &[
            (SourceKind::Pacman, "gnome-shell"),
            (SourceKind::Apt, "gnome-shell"),
            (SourceKind::Dnf, "gnome-shell"),
            (SourceKind::Zypper, "gnome-shell"),
            (SourceKind::Apk, "gnome-shell"),
            // The app that lists and sets the extensions, where the shell itself is in no
            // store of this device.
            (SourceKind::Flathub, "org.gnome.Extensions"),
        ],
        words: &["gnome shell", "gnome"], // (not shown)
        everyday: true,
        programs: &["gnome-shell"],
        flatpak: None,
        mac: None,
        steam: None,
    },
];

/// The store that apps come from on this system, for naming one listing of several.
fn usual_store(platform: &Platform) -> SourceKind {
    match (platform.os, platform.linux.as_ref().map(|linux| linux.family)) {
        (Os::Windows, _) => SourceKind::Winget,
        (Os::MacOs, _) => SourceKind::Homebrew,
        (_, Some(LinuxFamily::Arch)) => SourceKind::Pacman,
        (_, Some(LinuxFamily::Debian)) => SourceKind::Apt,
        (_, Some(LinuxFamily::Fedora)) => SourceKind::Dnf,
        (_, Some(LinuxFamily::Suse)) => SourceKind::Zypper,
        (_, Some(LinuxFamily::Alpine)) => SourceKind::Apk,
        _ => SourceKind::Flathub,
    }
}

impl App {
    /// Its listing for this device: at the usual store, else at Flathub, else its first.
    pub fn id(&self, platform: &Platform) -> AppId {
        let at = |store: SourceKind| self.ids.iter().find(|(source, _)| *source == store);
        let (source, key) = at(usual_store(platform)).or_else(|| at(SourceKind::Flathub)).unwrap_or(&self.ids[0]);
        AppId::new(*source, *key)
    }

    pub fn adds_to(&self, platform: &Platform) -> AddsTo {
        AddsTo { id: self.id(platform), name: self.name.to_string() }
    }

    fn is(&self, id: &AppId) -> bool {
        self.ids.iter().any(|(source, key)| {
            let own = AppId::new(*source, *key);
            own.source == id.source && own.key.eq_ignore_ascii_case(&id.key) || crate::merge::known_same(&own, id)
        })
    }

    /// Each copy of it on this device, the likeliest to be used first.
    pub fn here(&self, dirs: &Dirs, os: Os) -> Vec<Here> {
        let mut found: Vec<Here> = Vec::new();
        let mut add = |program: PathBuf, flatpak: Option<&'static str>| {
            let real = std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone());
            if program.is_file() && !found.iter().any(|one| one.real == real && one.flatpak == flatpak) {
                found.push(Here { program, flatpak, real });
            }
        };
        for name in self.programs {
            for folder in &dirs.programs {
                if os == Os::Windows {
                    // (`codium.cmd` starts the editor's command line; `codium.exe` has none.)
                    add(folder.join(format!("{name}.cmd")), None);
                    add(folder.join(format!("{name}.exe")), None);
                } else {
                    add(folder.join(name), None);
                }
            }
        }
        if let Some(id) = self.flatpak.filter(|_| os == Os::Linux) {
            if dirs.flatpak_roots.iter().any(|root| root.join("app").join(id).join("current").exists()) {
                let flatpak = match dirs.flatpak.components().count() {
                    1 => dirs.programs.iter().map(|folder| folder.join(&dirs.flatpak)).find(|path| path.is_file()),
                    _ => Some(dirs.flatpak.clone()),
                };
                if let Some(flatpak) = flatpak {
                    add(flatpak, Some(id));
                }
            }
        }
        if let Some(path) = self.mac.filter(|_| os == Os::MacOs) {
            add(Path::new("/Applications").join(path), None);
        }
        if os == Os::Windows {
            for program in self.on_windows() {
                add(program, None);
            }
        }
        if let Some((number, program)) = self.steam {
            let libraries = crate::source::steam::default_libraries(os);
            if let Some((folder, _)) = crate::source::steam::installed_folder(&libraries, number) {
                let inside = match self.mac.filter(|_| os == Os::MacOs) {
                    Some(app) => folder.join(app),
                    None => folder.join(program),
                };
                add(inside, None);
            }
        }
        found
    }

    /// Where its own installer puts it. \[As their installers are documented; not tried on a
    /// real Windows.\]
    fn on_windows(&self) -> Vec<PathBuf> {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let programs = folder("ProgramFiles"); // (not shown)
        match self.site {
            OpenVsx if self.name == "VSCodium" => {
                let own = folder("LOCALAPPDATA").map(|own| own.join("Programs")); // (not shown)
                own.into_iter().chain(programs).map(|at| at.join("VSCodium").join("bin").join("codium.cmd")).collect()
            }
            Blender => {
                // One folder for each version: the newest first.
                let Some(home) = programs.map(|at| at.join("Blender Foundation")) else { return Vec::new() }; // (not shown)
                let mut versions: Vec<PathBuf> =
                    std::fs::read_dir(home).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
                let name = |path: &PathBuf| path.file_name().unwrap_or_default().to_string_lossy().to_string();
                versions
                    .sort_by(|a, b| crate::version::compare(&name(b), &name(a)).unwrap_or(std::cmp::Ordering::Equal));
                versions.into_iter().map(|version| version.join("blender.exe")).collect()
            }
            Kodi => programs.into_iter().map(|at| at.join("Kodi").join("kodi.exe")).collect(),
            _ => Vec::new(),
        }
    }
}

/// A copy of an app on this device: the program to run, and as which Flatpak if it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    /// The app's own program, or `flatpak`.
    pub program: PathBuf,
    pub flatpak: Option<&'static str>,
    real: PathBuf,
}

/// The app of this id, if it has add-ons here.
pub fn app(id: &AppId) -> Option<&'static App> {
    APPS.iter().find(|app| app.is(id))
}

/// The apps that a site's add-ons are for.
pub fn of(site: Site) -> impl Iterator<Item = &'static App> {
    APPS.iter().filter(move |app| app.site == site)
}

/// The add-on's key, taken apart: `<site>/<whose>/<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key<'a> {
    pub site: Site,
    /// At Open VSX the namespace it is published under. At Blender's site the kind it is
    /// filed under (`add-ons`), at GNOME's its number there, at Kodi's always `official`.
    pub whose: &'a str,
    /// At Blender's site, its page's name; elsewhere what the app itself calls it.
    pub name: &'a str,
}

/// Whose the add-ons in Kodi's own list are.
pub const KODIS: &str = "official"; // (not shown)

impl<'a> Key<'a> {
    /// `None` for anything that is not written just so: its parts end up in addresses and on
    /// command lines.
    pub fn read(key: &'a str) -> Option<Key<'a>> {
        let mut parts = key.split('/');
        let (site, whose, name) = (parts.next()?, parts.next()?, parts.next()?);
        let site = Site::ALL.into_iter().find(|known| known.word() == site)?;
        let plain = |part: &str| {
            (1..=128).contains(&part.len())
                && !part.starts_with(['.', '-', '@'])
                && !part.contains("..")
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') || (c == '@' && site == Gnome))
        };
        let whose_ok = match site {
            OpenVsx => true,
            Blender => matches!(whose, "add-ons" | "themes"), // (not shown)
            Kodi => whose == KODIS,
            Gnome => whose.len() <= 9 && whose.chars().all(|c| c.is_ascii_digit()),
        };
        (parts.next().is_none() && whose_ok && plain(whose) && plain(name)).then_some(Key { site, whose, name })
    }

    pub fn id(&self) -> AppId {
        AppId::new(SourceKind::Extensions, format!("{}/{}/{}", self.site.word(), self.whose, self.name))
    }

    /// The add-on's page at its site.
    pub fn page(&self) -> String {
        let Key { whose, name, .. } = self;
        match self.site {
            OpenVsx => format!("https://open-vsx.org/extension/{whose}/{name}"),
            Blender => format!("https://extensions.blender.org/{whose}/{name}/"),
            Kodi => format!("https://kodi.tv/addons/{}/{name}/", crate::source::extensions::kodi::RELEASE),
            Gnome => format!("https://extensions.gnome.org/extension/{whose}/"),
        }
    }
}

/// The add-on whose page this is, from the address without `https://`. (GNOME's pages do not
/// name what the shell calls the extension.)
pub fn from_page(address: &str) -> Option<AppId> {
    let path = address.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let (site, whose, name) = match parts[..] {
        ["open-vsx.org", "extension", whose, name, ..] => (OpenVsx, whose, name),
        ["extensions.blender.org", whose, name, ..] => (Blender, whose, name),
        ["kodi.tv", "addons", _, name, ..] => (Kodi, KODIS, name),
        _ => return None,
    };
    let key = Key { site, whose, name }.id();
    Key::read(&key.key).is_some().then_some(key)
}

/// One version of an app's add-on, as its site offers it for this device: what finding hands
/// to installing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    pub id: AppId,
    pub site: Site,
    /// What the app itself calls it: `redhat.java`, `dash-to-dock@micxgx.gmail.com`.
    pub word: String,
    pub name: String,
    pub version: String,
    /// The file to hand to the app. `None` where the app fetches it itself (Kodi, GNOME).
    pub file: Option<File>,
    /// The oldest version of the app that it works in, and the first in which it no longer
    /// does, where the site says so and the app is asked by its number (Blender).
    pub app_from: Option<String>,
    pub app_before: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// At the site's own host, with `https`.
    pub url: String,
    pub name: String,
    pub size: Option<u64>,
    /// 64 letters of hexadecimal. Every site that has files says it, so one without is not
    /// installed.
    pub sha256: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_read_only_where_it_is_written_just_so() {
        for (key, page) in [
            ("open-vsx/redhat/java", "https://open-vsx.org/extension/redhat/java"),
            ("blender/add-ons/direct-dim", "https://extensions.blender.org/add-ons/direct-dim/"),
            ("kodi/official/script.trakt", "https://kodi.tv/addons/omega/script.trakt/"),
            ("gnome/307/dash-to-dock@micxgx.gmail.com", "https://extensions.gnome.org/extension/307/"),
        ] {
            let read = Key::read(key).unwrap();
            assert_eq!(read.page(), page);
            assert_eq!(read.id().to_string(), format!("ext:{key}"));
            assert_eq!(AppId::parse(&format!("ext:{key}")), Some(read.id()));
            assert!(crate::model::valid_key(SourceKind::Extensions, key));
        }
        for wrong in [
            "open-vsx/redhat",
            "open-vsx/redhat/java/1",
            "open-vsx/redhat/--force",
            "open-vsx/../java",
            "open-vsx/redhat/java?x=1",
            "open-vsx/redhat/a@b",
            "blender/approval-queue/direct-dim",
            "kodi/elsewhere/script.trakt",
            "kodi/official/script.trakt)",
            "gnome/x/dash@dock",
            "gnome/307/a b",
            "elsewhere/a/b",
        ] {
            assert_eq!(Key::read(wrong), None, "{wrong}");
            assert!(!crate::model::valid_key(SourceKind::Extensions, wrong), "{wrong}");
        }
    }

    #[test]
    fn a_pasted_page_leads_to_the_add_on() {
        for (page, key) in [
            ("https://open-vsx.org/extension/redhat/java/changes", "open-vsx/redhat/java"),
            ("https://extensions.blender.org/themes/nord/", "blender/themes/nord"),
            ("https://kodi.tv/addons/nexus/script.trakt/", "kodi/official/script.trakt"),
        ] {
            assert_eq!(AppId::from_user_input(page).map(|id| id.key).as_deref(), Some(key));
        }
        assert_eq!(AppId::from_user_input("https://extensions.blender.org/approval-queue/nord/"), None);
    }

    #[test]
    fn an_app_is_known_by_each_of_its_listings_and_named_by_the_one_for_the_device() {
        for app in APPS {
            for (source, key) in app.ids {
                assert!(crate::model::valid_key(*source, key), "{key}");
                assert_eq!(super::app(&AppId::new(*source, *key)), Some(app));
            }
        }
        let on = |platform: &str, app: &str| {
            let platform = Platform::preset(platform).unwrap();
            APPS.iter().find(|one| one.name == app).unwrap().id(&platform).to_string()
        };
        assert_eq!(on("windows-x64", "Blender"), "winget:BlenderFoundation.Blender");
        assert_eq!(on("linux-x64-debian", "Blender"), "flathub:org.blender.Blender");
        assert_eq!(on("linux-x64-debian", "GNOME Shell"), "apt:gnome-shell");
        assert_eq!(super::app(&AppId::parse("winget:Microsoft.VisualStudioCode").unwrap()), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_and_a_flatpak_are_two_copies_and_a_link_to_one_is_none() {
        let home = std::env::temp_dir().join(format!("crumpet-apps-here-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (bin, again) = (home.join("bin"), home.join("again"));
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(&bin, &again).unwrap();
        std::fs::write(bin.join("codium"), "").unwrap();
        std::fs::write(bin.join("flatpak"), "").unwrap();
        let root = home.join("flatpak");
        std::fs::create_dir_all(root.join("app/com.vscodium.codium/current")).unwrap();
        let dirs = Dirs {
            programs: vec![bin.clone(), again],
            flatpak: "flatpak".into(),
            flatpak_roots: vec![root],
            ..Dirs::for_current_user()
        };
        let found: Vec<(PathBuf, Option<&str>)> =
            APPS[0].here(&dirs, Os::Linux).into_iter().map(|one| (one.program, one.flatpak)).collect();
        assert_eq!(found, [(bin.join("codium"), None), (bin.join("flatpak"), Some("com.vscodium.codium"))]);
        let _ = std::fs::remove_dir_all(&home);
    }
}
