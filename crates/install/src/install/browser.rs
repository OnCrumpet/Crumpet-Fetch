//! The browsers a web app can open in: Crumpet Browser on a TV, and on a computer one that
//! can give a site a window of its own.

use super::flatpak::flatpak_app_installed;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::Platform;
use std::path::{Path, PathBuf};

/// The name Crumpet Browser's Flatpak goes by.
pub const BROWSER_FLATPAK: &str = "io.github.oncrumpet.browser";
/// The name it went by as Longboard: a copy from then is still found and used.
const LONGBOARD_FLATPAK: &str = "io.github.andrewgbest.Longboard";

/// How Crumpet Browser is started on this device: the program, and what goes before
/// anything it is told (nothing for a file of its own; "run" and its name for Flatpak).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TvBrowser {
    pub program: PathBuf,
    pub before: Vec<String>,
}

impl TvBrowser {
    /// The whole argument list for starting it with `args`.
    pub fn args(&self, args: &[String]) -> Vec<String> {
        self.before.iter().chain(args).cloned().collect()
    }

    /// The same, when it has to write into `folder`: a Flatpak is shut off from the
    /// person's files unless a folder is opened to it for this one run.
    pub fn args_writing(&self, args: &[String], folder: &Path) -> Vec<String> {
        let mut all = self.args(args);
        if self.before.first().is_some_and(|first| first == "run") {
            all.insert(1, format!("--filesystem={}", folder.display()));
        }
        all
    }
}

/// A browser that can show one website in a window of its own, with no tabs or
/// address bar: what makes a website on a computer feel like an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppBrowser {
    pub program: PathBuf,
    /// What comes before the address (`run <id>` for a Flatpak).
    pub before: Vec<String>,
    /// What the browser's windows of this kind are called, by which the desktop ties
    /// a window to its menu entry and so to its icon.
    family: &'static str,
}

impl AppBrowser {
    /// The whole argument list for opening `url` as an app.
    pub fn args(&self, url: &str) -> Vec<String> {
        self.before.iter().cloned().chain([format!("--app={url}")]).collect()
    }

    /// The name the browser gives the window it opens for `url`.
    pub fn window_class(&self, url: &str) -> String {
        let rest = url.trim_start_matches("https://");
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        format!("{}-{host}__{}-Default", self.family, path.replace('/', "_"))
    }
}

/// The browser links open in, as the desktop names it (`firefox`, `brave-browser`,
/// `com.google.chrome`): the id of its menu entry, in small letters and without
/// `.desktop`. Read from the lists the desktop keeps of which app opens what, the
/// person's own before the system's.
pub fn default_browser(dirs: &Dirs) -> Option<String> {
    let mut lists: Vec<PathBuf> = Vec::new();
    if let Some(config) = dirs.config.parent() {
        // A desktop's own list comes before the general one.
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
        lists.extend(desktops.split(':').filter(|d| !d.is_empty()).map(|d| config.join(format!("{d}-mimeapps.list"))));
        lists.push(config.join("mimeapps.list"));
    }
    lists.push(dirs.menu.join("mimeapps.list"));
    lists.push(PathBuf::from("/etc/xdg/mimeapps.list"));
    lists.push(PathBuf::from("/usr/share/applications/mimeapps.list"));
    lists.iter().filter_map(|list| std::fs::read_to_string(list).ok()).find_map(|text| browser_in_list(&text))
}

/// What a "which app opens what" list says opens web links.
pub(super) fn browser_in_list(text: &str) -> Option<String> {
    let mut in_defaults = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_defaults = line == "[Default Applications]"; // a file format's heading (not shown)
            continue;
        }
        let Some((kind, apps)) = line.split_once('=').filter(|_| in_defaults) else { continue };
        if !matches!(kind.trim(), "x-scheme-handler/https" | "x-scheme-handler/http") {
            continue;
        }
        // Several may be listed; the first is the one used.
        let first = apps.split(';').map(str::trim).find(|app| !app.is_empty())?;
        let id = first.strip_suffix(".desktop").unwrap_or(first).to_lowercase();
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        return (!id.is_empty() && id.chars().all(plain)).then_some(id);
    }
    None
}

/// Such a browser, when this device has one: Chrome, Chromium, Brave, Edge or Vivaldi,
/// as a program on the PATH or as a Flatpak. (Firefox cannot do this.) The browser the
/// person's links already open in is the one used when it can; otherwise another that
/// is installed.
pub fn find_app_browser(dirs: &Dirs) -> Option<AppBrowser> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    const PROGRAMS: [(&str, &str); 10] = [
        ("google-chrome-stable", "chrome"),
        ("google-chrome", "chrome"),
        ("chromium", "chrome"),
        ("chromium-browser", "chrome"),
        ("brave-browser", "brave"),
        ("brave", "brave"),
        ("microsoft-edge-stable", "msedge"),
        ("microsoft-edge", "msedge"),
        ("vivaldi-stable", "vivaldi"),
        ("vivaldi", "vivaldi"),
    ];
    const FLATPAKS: [(&str, &str); 6] = [
        ("com.google.Chrome", "chrome"),
        ("org.chromium.Chromium", "chrome"),
        ("com.brave.Browser", "brave"),
        ("com.microsoft.Edge", "msedge"),
        ("com.vivaldi.Vivaldi", "vivaldi"),
        ("io.github.ungoogled_software.ungoogled_chromium", "chrome"),
    ];
    // Every one that is here, each with the name the desktop would know it by.
    let mut here: Vec<(String, AppBrowser)> = Vec::new();
    for (name, family) in PROGRAMS {
        if let Some(program) = dirs.programs.iter().map(|dir| dir.join(name)).find(|p| p.is_file()) {
            here.push((name.to_string(), AppBrowser { program, before: Vec::new(), family }));
        }
    }
    for (id, family) in FLATPAKS {
        if flatpak_app_installed(dirs, id) {
            let browser =
                AppBrowser { program: dirs.flatpak.clone(), before: vec!["run".to_string(), id.to_string()], family };
            here.push((id.to_lowercase(), browser));
        }
    }
    // The usual browser first, when it is one of them. A program and its menu entry
    // do not always share a whole name (`google-chrome-stable`, `google-chrome`).
    let usual = default_browser(dirs);
    let is_usual = |name: &str| {
        usual.as_deref().is_some_and(|usual| usual == name || usual.starts_with(name) || name.starts_with(usual))
    };
    let chosen = here.iter().position(|(name, _)| is_usual(name)).unwrap_or(0);
    (!here.is_empty()).then(|| here.swap_remove(chosen).1)
}

/// One of the browsers people use most, as a computer's web apps can open in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownBrowser {
    /// What the choice of it is kept as: "firefox".
    pub key: &'static str,
    /// Its name, as it calls itself.
    pub name: &'static str,
    /// The name its app windows go by, for a browser that can give a website a
    /// window of its own (the Chromium family); `None` for one that opens it in a
    /// tab (Firefox).
    family: Option<&'static str>,
    /// The programs it is started as, on the PATH.
    programs: &'static [&'static str],
    /// Its Flatpaks.
    flatpaks: &'static [&'static str],
    /// Where it is installed from, by source, in the order they are tried.
    from: &'static [(SourceKind, &'static str)],
}

/// The browsers offered for a computer's web apps, installed or not. [The program
/// and package names are the distributions' and Flathub's as of 2026-12-13; only
/// Firefox, Chromium and Brave were tried on this machine.]
pub const KNOWN_BROWSERS: [KnownBrowser; 7] = [
    KnownBrowser {
        key: "firefox",
        name: "Firefox", // (its own name in every language: not shown)
        family: None,
        programs: &["firefox", "firefox-esr"],
        flatpaks: &["org.mozilla.firefox"],
        from: &[
            (SourceKind::Flathub, "org.mozilla.firefox"),
            (SourceKind::Pacman, "firefox"),
            (SourceKind::Dnf, "firefox"),
            (SourceKind::Zypper, "MozillaFirefox"),
            (SourceKind::Apk, "firefox"),
            (SourceKind::Apt, "firefox-esr"),
        ],
    },
    KnownBrowser {
        key: "chromium",
        name: "Chromium", // (its own name in every language: not shown)
        family: Some("chrome"),
        programs: &["chromium", "chromium-browser"],
        flatpaks: &["org.chromium.Chromium", "io.github.ungoogled_software.ungoogled_chromium"],
        from: &[
            (SourceKind::Pacman, "chromium"),
            (SourceKind::Flathub, "org.chromium.Chromium"),
            (SourceKind::Dnf, "chromium"),
            (SourceKind::Zypper, "chromium"),
            (SourceKind::Apk, "chromium"),
            (SourceKind::Apt, "chromium"),
        ],
    },
    KnownBrowser {
        key: "chrome",
        name: "Google Chrome", // (its own name in every language: not shown)
        family: Some("chrome"),
        programs: &["google-chrome-stable", "google-chrome"],
        flatpaks: &["com.google.Chrome"],
        from: &[(SourceKind::Flathub, "com.google.Chrome")],
    },
    KnownBrowser {
        key: "brave",
        name: "Brave", // (its own name in every language: not shown)
        family: Some("brave"),
        programs: &["brave-browser", "brave"],
        flatpaks: &["com.brave.Browser"],
        from: &[(SourceKind::Flathub, "com.brave.Browser")],
    },
    KnownBrowser {
        key: "edge",
        name: "Microsoft Edge", // (its own name in every language: not shown)
        family: Some("msedge"),
        programs: &["microsoft-edge-stable", "microsoft-edge"],
        flatpaks: &["com.microsoft.Edge"],
        from: &[(SourceKind::Flathub, "com.microsoft.Edge")],
    },
    KnownBrowser {
        key: "vivaldi",
        name: "Vivaldi", // (its own name in every language: not shown)
        family: Some("vivaldi"),
        programs: &["vivaldi-stable", "vivaldi"],
        flatpaks: &["com.vivaldi.Vivaldi"],
        from: &[(SourceKind::Flathub, "com.vivaldi.Vivaldi")],
    },
    KnownBrowser {
        key: "crumpet-browser",
        name: "Crumpet Browser", // (its own name in every language: not shown)
        family: None,
        programs: &[],
        flatpaks: &[],
        from: &[(SourceKind::GitHub, crumpet_fetch::source::web::BROWSER)],
    },
];

impl KnownBrowser {
    /// Does it give a website a window of its own (as against a tab)?
    pub fn own_window(&self) -> bool {
        self.family.is_some() || self.key == "crumpet-browser"
    }

    /// Where to install it from, of the sources this device uses: the first that has
    /// it. (The page it opens on chooses the best of its sources as any page does.)
    pub fn install_id(&self, sources: &[SourceKind]) -> Option<AppId> {
        self.from.iter().find(|(kind, _)| sources.contains(kind)).map(|(kind, key)| AppId::new(*kind, *key))
    }

    /// How to start it on this device, if it is here.
    pub fn here(&self, dirs: &Dirs) -> Option<WebOpener> {
        if self.key == "crumpet-browser" {
            return find_tv_browser(dirs).map(|tv| WebOpener {
                browser: *self,
                program: tv.program,
                before: tv.before,
            });
        }
        let program =
            self.programs.iter().find_map(|name| dirs.programs.iter().map(|dir| dir.join(name)).find(|p| p.is_file()));
        if let Some(program) = program {
            return Some(WebOpener { browser: *self, program, before: Vec::new() });
        }
        self.flatpaks.iter().find(|id| flatpak_app_installed(dirs, id)).map(|id| WebOpener {
            browser: *self,
            program: dirs.flatpak.clone(),
            before: vec!["run".to_string(), id.to_string()],
        })
    }

    /// Is this the browser the desktop's menu entry `entry` ("firefox",
    /// "org.mozilla.firefox", "brave-browser") is?
    fn is_entry(&self, entry: &str) -> bool {
        let entry = entry.to_lowercase();
        self.programs.iter().chain(self.flatpaks).any(|name| {
            let name = name.to_lowercase();
            entry == name || entry.starts_with(&name) || name.starts_with(&entry)
        })
    }
}

/// A browser on this device, ready to open a website in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebOpener {
    pub browser: KnownBrowser,
    pub program: PathBuf,
    /// What comes before the address (`run <id>` for a Flatpak).
    pub before: Vec<String>,
}

impl WebOpener {
    /// The whole argument list for opening `url`: in a window of its own where the
    /// browser can give it one, else in a tab.
    pub fn args(&self, url: &str) -> Vec<String> {
        let opened = match (self.browser.family, self.browser.key) {
            (Some(_), _) => format!("--app={url}"),
            (None, "crumpet-browser") => format!("--url={url}"),
            (None, _) => url.to_string(),
        };
        self.before.iter().cloned().chain([opened]).collect()
    }

    /// The name the browser gives the window it opens for `url`, where it opens one of
    /// its own (by which the desktop gives the window the site's icon).
    pub fn window_class(&self, url: &str) -> Option<String> {
        let family = self.browser.family?;
        let rest = url.trim_start_matches("https://");
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        Some(format!("{family}-{host}__{}-Default", path.replace('/', "_")))
    }
}

/// The browser chosen for a computer's web apps (its `key`), or "" for the system's
/// own: set by whoever runs the installs (the Store, from its settings).
static CHOSEN: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

/// Choose the browser web apps open in, by its key; "" for the system's own.
pub fn choose_web_browser(key: &str) {
    *CHOSEN.write().unwrap() = key.to_string();
}

/// The browser chosen for web apps, by its key ("" for the system's own).
pub fn chosen_web_browser() -> String {
    CHOSEN.read().unwrap().clone()
}

/// The known browser the desktop opens links in, when it is one of them.
pub fn system_web_browser(dirs: &Dirs) -> Option<KnownBrowser> {
    let entry = default_browser(dirs)?;
    // Only one that is here: Bazzite's own list names Firefox, which it does not have
    // until it is installed, and Settings said "Firefox" of the system's browser.
    KNOWN_BROWSERS.iter().find(|browser| browser.is_entry(&entry) && browser.here(dirs).is_some()).copied()
}

/// Every known browser on this device. (Linux only, for now.)
pub fn installed_web_browsers(dirs: &Dirs) -> Vec<WebOpener> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    KNOWN_BROWSERS.iter().filter_map(|browser| browser.here(dirs)).collect()
}

/// What a web app opens in on this computer: the browser chosen for them, where it
/// is here; else the system's own browser, where that is a known one; else none,
/// and the desktop's opener is used. [A chosen browser that is not here yet (its
/// install not done) is passed over until it is.]
pub fn web_opener(dirs: &Dirs) -> Option<WebOpener> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let chosen = chosen_web_browser();
    let named = KNOWN_BROWSERS.iter().find(|browser| browser.key == chosen);
    named
        .and_then(|browser| browser.here(dirs))
        .or_else(|| system_web_browser(dirs).and_then(|browser| browser.here(dirs)))
}

/// A browser that can show a website in a window of its own, to install on a device
/// that has none: Chromium, from wherever this device gets its apps.
pub fn app_browser_to_install(platform: &Platform, sources: &[SourceKind]) -> Option<AppId> {
    use crumpet_fetch::platform::{LinuxFamily, Os};
    if platform.os != Os::Linux {
        return None;
    }
    let has = |kind: SourceKind| sources.contains(&kind);
    let suse = platform.linux.as_ref().is_some_and(|l| l.family == LinuxFamily::Suse);
    Some(if has(SourceKind::Pacman) {
        AppId::new(SourceKind::Pacman, "chromium")
    } else if has(SourceKind::Flathub) {
        AppId::new(SourceKind::Flathub, "org.chromium.Chromium")
    } else if has(SourceKind::Dnf) && !suse {
        AppId::new(SourceKind::Dnf, "chromium")
    } else if has(SourceKind::Zypper) {
        AppId::new(SourceKind::Zypper, "chromium")
    } else if has(SourceKind::Apt) {
        AppId::new(SourceKind::Apt, "chromium")
    } else if has(SourceKind::Apk) {
        AppId::new(SourceKind::Apk, "chromium")
    } else {
        return None;
    })
}

/// Crumpet Browser, when it is on this device, however it got there: the AppImage the store
/// placed (or the folder it was unpacked into), its Flatpak, or one on the PATH.
pub fn find_tv_browser(dirs: &Dirs) -> Option<TvBrowser> {
    let own = |program: PathBuf| TvBrowser { program, before: Vec::new() };
    let placed = std::fs::read_dir(&dirs.applications)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            // (Named Longboard before it was Crumpet Browser.)
            if !name.starts_with("crumpet-browser") && !name.starts_with("longboard") {
                return None;
            }
            if name.ends_with(".appimage") && path.is_file() {
                return Some(path);
            }
            // Unpacked, on a system where AppImages cannot start as they are.
            let unpacked = path.join("AppRun");
            (name.ends_with(".appdir") && unpacked.is_file()).then_some(unpacked)
        })
        .next();
    if let Some(program) = placed {
        return Some(own(program));
    }
    for id in [BROWSER_FLATPAK, LONGBOARD_FLATPAK] {
        if flatpak_app_installed(dirs, id) {
            return Some(TvBrowser { program: dirs.flatpak.clone(), before: vec!["run".to_string(), id.to_string()] });
        }
    }
    let path = std::env::var_os("PATH")?;
    ["crumpet-browser", "longboard"]
        .iter()
        .find_map(|name| std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file()))
        .map(own)
}
