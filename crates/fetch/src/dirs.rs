//! The folders and programs an install uses on this device, in one value, so that
//! tests can point every one of them somewhere harmless.

use std::path::{Path, PathBuf};

/// Where the store puts things.
#[derive(Debug, Clone)]
pub struct Dirs {
    pub downloads: PathBuf,
    /// Per-user folder for AppImages.
    pub applications: PathBuf,
    /// Where the desktop looks for app-menu entries (`~/.local/share/applications`).
    pub menu: PathBuf,
    /// The Flatpak program (`flatpak`, found on the PATH).
    pub flatpak: PathBuf,
    /// The program that asks for the password and runs a command as administrator
    /// (`pkexec`, from polkit).
    pub elevate: PathBuf,
    /// A terminal to open for installs that need one, and how it takes a command to
    /// run. `None` when none was found.
    pub terminal: Option<(PathBuf, &'static str)>,
    /// Flatpak's installations: system-wide and per-user. Installed apps are in `app/<id>`.
    pub flatpak_roots: Vec<PathBuf>,
    /// The folders programs are looked for in (the PATH), for finding a browser that
    /// can show a website in a window of its own.
    pub programs: Vec<PathBuf>,
    pub cache: PathBuf,
    /// Crumpet's settings folder: the shared library, and a folder for each client.
    pub config: PathBuf,
    /// The person's desktop folder, where a web app also gets an icon. `None` where
    /// there is none to be found.
    pub desktop: Option<PathBuf>,
}

impl Dirs {
    /// Bilby became Crumpet Store, and its folders (settings and library, cache,
    /// downloads) are now the shared `crumpet` ones every Crumpet app uses. Each of
    /// Bilby's that is here while Crumpet's is not yet is moved across, and what the
    /// settings and library say of the old places follows. Each folder by itself: one
    /// Crumpet folder being there already (another Crumpet program made it, or this
    /// one made its cache) does not strand the others. `true` when anything moved.
    /// Only for folders named the usual way: one a test or a phone gives is its own.
    /// To be called before anything is made in these folders.
    pub fn move_from_bilby(&self) -> bool {
        let named = |dir: &Path| dir.file_name().is_some_and(|name| name == "crumpet");
        let old = |dir: &Path| dir.with_file_name("bilby");
        let pairs: Vec<(PathBuf, PathBuf)> = [&self.config, &self.cache, &self.downloads]
            .into_iter()
            .filter(|dir| named(dir))
            .map(|dir| (old(dir), dir.clone()))
            .collect();
        let mut moved = Vec::new();
        for (from, to) in &pairs {
            if from.is_dir() && !to.exists() && std::fs::rename(from, to).is_ok() {
                moved.push((from.clone(), to.clone()));
            }
        }
        // What the library and settings say of the old places: a downloaded file, a
        // torrent's folder. (As written in the file: on Windows, each \ doubled.)
        let files = ["state.json", "library.json", "store/settings.json"].map(|name| self.config.join(name));
        for state in files.iter().filter(|_| !moved.is_empty()) {
            let Ok(text) = std::fs::read_to_string(state) else { continue };
            let in_json = |path: &Path| {
                let quoted = serde_json::to_string(&path.display().to_string()).unwrap_or_default();
                quoted.trim_matches('"').to_string()
            };
            let mut text = text;
            for (from, to) in &moved {
                let (from, to) = (in_json(from), in_json(to));
                for end in ["/", "\\\\", "\""] {
                    text = text.replace(&format!("{from}{end}"), &format!("{to}{end}"));
                }
            }
            let _ = std::fs::write(state, text);
        }
        !moved.is_empty()
    }

    pub fn for_current_user() -> Dirs {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
        let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_else(std::env::temp_dir);
        let cache = if cfg!(target_os = "windows") {
            var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"))
        } else if cfg!(target_os = "macos") {
            home.join("Library").join("Caches")
        } else {
            var("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"))
        };
        let config = if cfg!(target_os = "windows") {
            var("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
        } else if cfg!(target_os = "macos") {
            home.join("Library").join("Application Support")
        } else {
            var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
        };
        Dirs {
            downloads: var("XDG_DOWNLOAD_DIR").unwrap_or_else(|| downloads_folder(&home, &config)).join("crumpet"),
            applications: home.join("Applications"),
            menu: var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")).join("applications"),
            flatpak: PathBuf::from("flatpak"),
            elevate: PathBuf::from("pkexec"),
            terminal: find_terminal(),
            flatpak_roots: vec![
                PathBuf::from("/var/lib/flatpak"),
                var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")).join("flatpak"),
            ],
            programs: std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default(),
            cache: cache.join("crumpet"),
            desktop: desktop_folder(&home, &config),
            config: config.join("crumpet"),
        }
    }
}

/// The downloads folder: on Linux the one the desktop itself names (`~/Téléchargements`),
/// else `Downloads` in the home folder. Someone who already has downloads of Crumpet's
/// in the latter keeps them there: they would not be found in another place, and a
/// paused one would begin again.
fn downloads_folder(home: &Path, config: &Path) -> PathBuf {
    let usual = home.join("Downloads");
    if ["crumpet", "bilby"].iter().any(|ours| usual.join(ours).is_dir()) {
        return usual;
    }
    let named = std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| in_user_dirs(&text, "XDG_DOWNLOAD_DIR", home)); // (not shown)
                                                                         // Turned off is written as the home folder itself.
    named.filter(|folder| folder.is_dir() && folder != home).unwrap_or(usual)
}

/// The desktop folder: on Linux the one the desktop itself names (it may be called
/// something else in another language, or be turned off), else `Desktop` in the home
/// folder where that exists.
pub(super) fn desktop_folder(home: &Path, config: &Path) -> Option<PathBuf> {
    let named =
        std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| desktop_in_user_dirs(&text, home));
    // Turned off is written as the home folder itself.
    named.or_else(|| Some(home.join("Desktop"))).filter(|folder| folder.is_dir() && folder != home)
}

/// What `user-dirs.dirs` says the desktop folder is.
pub(super) fn desktop_in_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    in_user_dirs(text, "XDG_DESKTOP_DIR", home) // (not shown)
}

/// The folder one line of `user-dirs.dirs` names.
fn in_user_dirs(text: &str, which: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| line.trim().strip_prefix(which)?.strip_prefix('='))?;
    let value = value.trim().trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => value.starts_with('/').then(|| PathBuf::from(value)),
    }
}

/// A terminal on this machine and the option that makes it run a command.
pub fn find_terminal() -> Option<(PathBuf, &'static str)> {
    const KNOWN: [(&str, &str); 9] = [
        ("konsole", "-e"),
        ("gnome-terminal", "--"),
        ("kgx", "-e"),
        ("xfce4-terminal", "-x"),
        ("alacritty", "-e"),
        ("kitty", "-e"),
        ("foot", "-e"),
        ("x-terminal-emulator", "-e"),
        ("xterm", "-e"),
    ];
    let path = std::env::var_os("PATH")?;
    KNOWN.iter().find_map(|(name, flag)| {
        std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file()).map(|p| (p, *flag))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilbys_folders_move_to_crumpets_once_and_the_settings_follow() {
        let root = std::env::temp_dir().join(format!("crumpet-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let at = |name: &str| root.join(name).join("crumpet");
        let dirs = Dirs {
            downloads: at("Downloads"),
            applications: root.join("Applications"),
            menu: root.join("menu"),
            flatpak: PathBuf::from("flatpak"),
            elevate: PathBuf::from("pkexec"),
            terminal: None,
            flatpak_roots: Vec::new(),
            programs: Vec::new(),
            cache: at("cache"),
            config: at("config"),
            desktop: None,
        };
        let old = |dir: &Path| dir.with_file_name("bilby");
        for dir in [&dirs.config, &dirs.cache, &dirs.downloads] {
            std::fs::create_dir_all(old(dir)).unwrap();
        }
        let file = old(&dirs.downloads).join("game.tar.gz");
        std::fs::write(&file, b"x").unwrap();
        let kept = format!(
            r#"{{"torrents":[{{"place":{:?}}}],"other":"{}-elsewhere"}}"#,
            file.display().to_string(),
            old(&dirs.downloads).display()
        );
        std::fs::write(old(&dirs.config).join("state.json"), &kept).unwrap();
        assert!(dirs.move_from_bilby());
        assert!(!old(&dirs.config).exists() && dirs.downloads.join("game.tar.gz").is_file());
        let now = std::fs::read_to_string(dirs.config.join("state.json")).unwrap();
        // As JSON writes it: on Windows, each \ doubled.
        let moved = serde_json::to_string(&dirs.downloads.join("game.tar.gz").display().to_string()).unwrap();
        assert!(now.contains(&moved), "{now}");
        // A name that only begins like the old folder is somebody else's.
        assert!(now.contains("bilby-elsewhere"), "{now}");
        // Once: Crumpet's folders are here now.
        assert!(!dirs.move_from_bilby());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn downloads_go_to_the_folder_the_desktop_names() {
        let root = std::env::temp_dir().join(format!("crumpet-downloads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, config) = (root.join("home"), root.join("config"));
        std::fs::create_dir_all(home.join("Pobrane")).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        assert_eq!(downloads_folder(&home, &config), home.join("Downloads"), "nothing is named");
        std::fs::write(config.join("user-dirs.dirs"), "# x\nXDG_DOWNLOAD_DIR=\"$HOME/Pobrane\"\n").unwrap();
        assert_eq!(downloads_folder(&home, &config), home.join("Pobrane"));
        // Downloads made before stay where they are.
        std::fs::create_dir_all(home.join("Downloads").join("crumpet")).unwrap();
        assert_eq!(downloads_folder(&home, &config), home.join("Downloads"));
        // Turned off, or a folder that is not there.
        std::fs::remove_dir_all(home.join("Downloads")).unwrap();
        for named in ["$HOME/", "$HOME/Gone"] {
            std::fs::write(config.join("user-dirs.dirs"), format!("XDG_DOWNLOAD_DIR=\"{named}\"")).unwrap();
            assert_eq!(downloads_folder(&home, &config), home.join("Downloads"), "{named}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
