//! What an app needs from the system before it will run, and where to get it.
//!
//! An AppImage is one file that mounts itself to start, and for that it leans on FUSE.
//! Most AppImages in circulation carry the older start-up code, which loads
//! `libfuse.so.2`; recent distributions ship FUSE 3 only, so the file downloads,
//! installs and then closes at once with a message few people will ever see. The
//! store can tell beforehand, say so, and install the missing piece from the
//! distribution's own repository.
//!
//! [verified 2026-11-21: Crumpet Browser's AppImage, built with electron-builder, contains
//! the text `libfuse.so.2` in its first megabyte; run on a system without that
//! library it prints "AppImages require FUSE to run" and closes.]

use crate::install::Dirs;
use crumpet_fetch::model::{AppId, InstallOption, SourceKind};
use crumpet_fetch::plan::Action;
use crumpet_fetch::platform::{LinuxFamily, Os, Platform};
use crumpet_fetch::told::{First, Helper};
use std::path::{Path, PathBuf};

/// Something missing, in words, and the package that provides it when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// Short, for a button: "Install FUSE".
    pub action: String,
    /// The line for the person, with [`NAME`] where the app's name goes. Empty
    /// where there is nothing for them to know before installing: the app is
    /// unpacked to run without it ([`UNPACKED`] says so among the steps).
    pub why: String,
    /// What "More info" says, with [`NAME`] where the app's name goes.
    pub detail: String,
    /// The package in the system's repositories that provides it.
    pub package: Option<AppId>,
}

pub use crumpet_fetch::told::NAME;

/// The step an AppImage's install shows when it is unpacked to run without FUSE.
pub const UNPACKED: &str = "Unpacked, so it runs without FUSE";

/// What this system has of FUSE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fuse {
    /// `libfuse.so.2`, which the older AppImage start-up code loads.
    pub library: bool,
    /// `fusermount` or `fusermount3`, which the newer start-up code runs.
    pub mounter: bool,
}

/// Look for FUSE where the system keeps libraries and programs.
pub fn fuse_here() -> Fuse {
    let folders = [
        "/usr/lib",
        "/usr/lib64",
        "/lib",
        "/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/lib/aarch64-linux-gnu",
        "/usr/lib/arm-linux-gnueabihf",
    ];
    let library = folders.iter().any(|folder| {
        std::fs::read_dir(folder)
            .is_ok_and(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().starts_with("libfuse.so.2")))
    });
    let on_path = |program: &str| {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
    };
    Fuse { library, mounter: on_path("fusermount") || on_path("fusermount3") }
}

/// Does this AppImage carry the older start-up code, which needs `libfuse.so.2`?
/// `None` when the file cannot be read.
pub fn wants_fuse_library(appimage: &Path) -> Option<bool> {
    use std::io::Read;
    let mut start = vec![0u8; 2 * 1024 * 1024];
    let mut file = std::fs::File::open(appimage).ok()?;
    let mut filled = 0;
    while filled < start.len() {
        match file.read(&mut start[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    let needle = b"libfuse.so.2";
    Some(start[..filled].windows(needle.len()).any(|window| window == needle))
}

/// The names the FUSE 2 library's package goes by on this kind of system, best first.
pub fn fuse_packages(platform: &Platform) -> Vec<AppId> {
    let Some(linux) = platform.linux.as_ref().filter(|_| platform.os == Os::Linux) else { return Vec::new() };
    let (source, names): (SourceKind, &[&str]) = match linux.family {
        // Debian 13 and Ubuntu 24.04 renamed it; older ones have the plain name.
        LinuxFamily::Debian => (SourceKind::Apt, &["libfuse2t64", "libfuse2"]),
        LinuxFamily::Arch => (SourceKind::Pacman, &["fuse2"]),
        LinuxFamily::Fedora => (SourceKind::Dnf, &["fuse-libs"]),
        LinuxFamily::Suse => (SourceKind::Zypper, &["libfuse2"]),
        LinuxFamily::Alpine | LinuxFamily::CrumpetOs | LinuxFamily::Other => return Vec::new(),
    };
    names.iter().map(|name| AppId::new(source, *name)).collect()
}

/// The newer FUSE's package, for an AppImage whose start-up code needs only its
/// mounting tool (`fusermount3`), not FUSE 2's library. The same name everywhere.
pub fn fuse3_packages(platform: &Platform) -> Vec<AppId> {
    let Some(linux) = platform.linux.as_ref().filter(|_| platform.os == Os::Linux) else { return Vec::new() };
    let source = match linux.family {
        LinuxFamily::Debian => SourceKind::Apt,
        LinuxFamily::Arch => SourceKind::Pacman,
        LinuxFamily::Fedora => SourceKind::Dnf,
        LinuxFamily::Suse => SourceKind::Zypper,
        LinuxFamily::Alpine | LinuxFamily::CrumpetOs | LinuxFamily::Other => return Vec::new(),
    };
    vec![AppId::new(source, "fuse3")]
}

/// Where this system's own packages come from. None on a read-only image, which takes
/// packages only on top of itself, and on a system without a package manager.
fn own_packages(platform: &Platform) -> Option<SourceKind> {
    let linux = platform.linux.as_ref().filter(|linux| platform.os == Os::Linux && !linux.image)?;
    Some(match linux.family {
        LinuxFamily::Debian => SourceKind::Apt,
        LinuxFamily::Arch => SourceKind::Pacman,
        LinuxFamily::Fedora => SourceKind::Dnf,
        LinuxFamily::Suse => SourceKind::Zypper,
        LinuxFamily::Alpine => SourceKind::Apk,
        LinuxFamily::CrumpetOs | LinuxFamily::Other => return None,
    })
}

/// The package in this system's own repositories that sets up `helper`, where it is
/// one a client may offer by itself, with nobody having asked for an app that needs it:
/// Flatpak and Podman on any Linux with a package manager, snapd on Ubuntu (whose own it
/// is; Debian and the rest offer the Snap Store nowhere by default). None on a read-only
/// image, which comes with Flatpak, and for anything else. For an app that needs it, ask
/// [`to_install`].
pub fn set_up_package(platform: &Platform, helper: Helper) -> Option<AppId> {
    let source = own_packages(platform)?;
    let linux = platform.linux.as_ref()?;
    match helper {
        // (Whether it is there already is for the asker to say: see `servers::Podman::ready`.)
        Helper::Podman => Some(AppId::new(source, "podman")),
        Helper::Flatpak if !linux.flatpak => Some(AppId::new(source, "flatpak")),
        Helper::Snapd if !linux.snap && source == SourceKind::Apt && is_ubuntu(&linux.distro) => {
            Some(AppId::new(source, "snapd"))
        }
        _ => None,
    }
}

/// What to install for `helper` on this system when something the person asked for needs
/// it, best first: the first of them that the sources here have. Empty where nothing is
/// known to provide it, or where the client has a way of its own to put it in (Steam by
/// `source::steam::steam_itself`, Crumpet Browser through its own page).
pub fn to_install(platform: &Platform, helper: Helper) -> Vec<AppId> {
    let own = |names: &dyn Fn(SourceKind) -> &'static str| {
        own_packages(platform).map(|source| AppId::new(source, names(source))).into_iter().collect::<Vec<AppId>>()
    };
    match helper {
        Helper::Flatpak => set_up_package(platform, helper).into_iter().collect(),
        Helper::Snapd => {
            let Some(linux) = platform.linux.as_ref().filter(|linux| !linux.snap) else { return Vec::new() };
            // Linux Mint keeps snapd out on purpose; Arch, openSUSE and Alpine have no
            // package of it.
            match own_packages(platform) {
                Some(source @ (SourceKind::Apt | SourceKind::Dnf)) if !linux.distro.to_lowercase().contains("mint") => {
                    vec![AppId::new(source, "snapd")]
                }
                _ => Vec::new(),
            }
        }
        // (A Mac comes with one, which its own tools bring in when it is first asked for.)
        Helper::Python if platform.os == Os::Windows => {
            vec![AppId::new(SourceKind::Winget, "Python.Python.3.14")]
        }
        Helper::Python => own(&|source| match source {
            SourceKind::Pacman => "python",
            _ => "python3",
        }),
        Helper::GameMode => own(&|_| "gamemode"),
        Helper::MangoHud => own(&|_| "mangohud"),
        Helper::Podman => own(&|_| "podman"),
        Helper::Fuse => {
            let mut packages = fuse_packages(platform);
            packages.extend(fuse3_packages(platform));
            packages
        }
        // An app like any other: the one Flathub has is newer than most systems' own.
        Helper::TorrentApp => match platform.os {
            Os::Linux => {
                let mut apps = own(&|_| "qbittorrent");
                let flatpak = platform.linux.as_ref().is_some_and(|linux| linux.flatpak);
                if flatpak {
                    apps.insert(0, AppId::new(SourceKind::Flathub, "org.qbittorrent.qBittorrent"));
                }
                apps
            }
            Os::Windows => vec![AppId::new(SourceKind::Winget, "qBittorrent.qBittorrent")],
            Os::MacOs => vec![AppId::new(SourceKind::Homebrew, "qbittorrent")],
            _ => Vec::new(),
        },
        Helper::Steam | Helper::Browser | Helper::PasswordPrompt => Vec::new(),
    }
}

/// What installing `option` cannot do without and is not on this device: the launcher a
/// game is played through, Python for what sets Windows programs up on Linux. Asked before
/// an install starts, so that a client can say so on the app's page and put it in first.
/// An install started without it fails with the same in its error
/// ([`Action::InstallFirst`](crumpet_fetch::told::Action), or `Install`).
pub fn first(platform: &Platform, dirs: &Dirs, option: &InstallOption) -> Option<First> {
    let python = |missing: bool| {
        (missing && platform.os == Os::Linux).then(|| First {
            name: "Python".to_string(),
            any: to_install(platform, Helper::Python),
            ..First::default()
        })
    };
    let for_windows = |url: &str| crumpet_fetch::gog_titles::parts_of(url).is_some_and(|(_, os)| os == "windows");
    match option.plan.action {
        Action::OpenLauncher => {
            let (program, _) = crumpet_fetch::launchers::asked_in(&option.asset.url)?;
            if crate::install::launcher::is_here(dirs, program) {
                return None;
            }
            Some(First {
                name: option.asset.name.clone(),
                any: program.page(platform).into_iter().collect(),
                ..First::default()
            })
        }
        Action::WindowsApp => python(crate::winrun::lacks_python(dirs)),
        // (Its build for Linux needs none.)
        Action::GogGame if for_windows(&option.asset.url) => python(crate::winrun::lacks_python(dirs)),
        // (Legendary, which fetches it, is a Python program of its own.)
        Action::EpicGame => python(crate::winrun::python(dirs).is_none()),
        Action::AiModel if crate::ai_models::Jan::here(dirs).is_none() => Some(jan(platform.os)),
        // (Whether PocketPal AI is on an Android is known once it is asked to open.)
        Action::Flatpak if !to_install(platform, Helper::Flatpak).is_empty() => Some(First {
            name: crate::first::name_of(Helper::Flatpak).to_string(),
            any: to_install(platform, Helper::Flatpak),
            ..First::default()
        }),
        // (A game of itch.io's is for this system or for Windows: its address says.)
        Action::ItchGame => {
            let file = crumpet_fetch::account::ItchDownload::read(&option.asset.url)?;
            python(file.os == Os::Windows && crate::winrun::lacks_python(dirs))
        }
        _ => None,
    }
}

/// Does this app bring a source of apps with it (Flatpak, snapd)? A client asks for the PIN
/// before one, where one is set, and looks anew at what this device has after it. (Arch has
/// snapd in the AUR only.)
pub fn brings_a_source(app: &AppId) -> Option<Helper> {
    let own = matches!(
        app.source,
        SourceKind::Pacman | SourceKind::Aur | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper | SourceKind::Apk
    );
    match app.key.to_lowercase().as_str() {
        "flatpak" if own => Some(Helper::Flatpak),
        "snapd" if own => Some(Helper::Snapd),
        _ => None,
    }
}

/// Jan, the app that runs AI models on a computer, and what it can be had as here.
pub fn jan(os: Os) -> First {
    let any = match os {
        Os::Linux => vec![AppId::new(SourceKind::Flathub, crumpet_fetch::jan::FLATPAK)],
        Os::Windows => vec![AppId::new(SourceKind::Winget, "Jan.Jan")], // (not shown)
        Os::MacOs => vec![AppId::new(SourceKind::Homebrew, "jan")],     // (not shown)
        _ => Vec::new(),
    };
    First { name: "Jan".to_string(), any, ..First::default() }
}

/// PocketPal AI, which runs them on an Android phone or tablet: its makers' own file, which
/// is put in from here, else from Google Play.
pub fn pocketpal() -> First {
    let any = vec![
        AppId::new(SourceKind::GitHub, "a-ghorbani/pocketpal-ai"),
        AppId::new(SourceKind::GooglePlay, "com.pocketpalai"), // (not shown)
    ];
    First { name: "PocketPal AI".to_string(), any, ..First::default() }
}

/// Is this Ubuntu, or one of its official flavours, by the name the system gives?
fn is_ubuntu(distro: &str) -> bool {
    let distro = distro.to_lowercase();
    ["ubuntu", "kubuntu", "xubuntu", "lubuntu"].iter().any(|name| distro.contains(name))
    // (not shown)
}

/// Will an AppImage start here? `file` is the AppImage when it is already on the
/// device (then its own start-up code is looked at); before that, the answer goes by
/// what most AppImages need. `offered` says whether the system's repositories have a
/// package, so only one that can really be installed is proposed.
pub fn for_appimage(
    platform: &Platform,
    fuse: Fuse,
    file: Option<&Path>,
    offered: &dyn Fn(&AppId) -> bool,
) -> Option<Need> {
    if platform.os != Os::Linux {
        return None;
    }
    let wants_library = file.and_then(wants_fuse_library);
    let (missing, sure) = match wants_library {
        Some(true) => (!fuse.library, true),
        Some(false) => (!fuse.mounter, true),
        // Not downloaded yet: most need the library; a few get by with the newer FUSE.
        None => (!fuse.library, false),
    };
    if !missing {
        return None;
    }
    // One with the newer start-up code needs only FUSE 3's mounting tool.
    let (version, package) = match wants_library {
        Some(false) => (3, fuse3_packages(platform).into_iter().find(|id| offered(id))),
        _ => (2, fuse_packages(platform).into_iter().find(|id| offered(id))),
    };
    let _ = sure;
    // The store takes care of it: say what will happen, not what to go and do. With
    // no package to be had the app is unpacked instead, which needs no FUSE at all,
    // and there is nothing to say before installing.
    let (why, detail) = match &package {
        Some(_) => (
            format!("{NAME} needs FUSE. Crumpet Market installs it along with the app."),
            match version {
                3 => "It needs FUSE 3 to run, which this system does not have. Your system will ask for your password. If FUSE cannot be installed, Crumpet Market unpacks the app so that it runs without it.",
                _ => "It needs FUSE 2 to run, which this system does not have. Your system will ask for your password. If FUSE cannot be installed, Crumpet Market unpacks the app so that it runs without it.",
            }
            .to_string(),
        ),
        None => (String::new(), String::new()),
    };
    Some(Need { action: "Install FUSE".to_string(), why, detail, package })
}

/// The AppImage the store placed for an app, when its path says it is one.
pub fn as_appimage(path: &Path) -> Option<PathBuf> {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")).then(|| path.to_path_buf())
}

/// `rpm-ostree`, on a system that is one read-only image (Fedora Kinoite, Silverblue
/// and their kin). Such a system has no package manager in the usual sense: a package
/// is added on top of the image with `rpm-ostree install`, and is there from the next
/// start. Fedora took FUSE 2 out of these images on purpose and names this as the way
/// to put it back (<https://fedoraproject.org/wiki/Changes/AtomicDesktopDropFuse2>).
pub fn layering_here() -> Option<PathBuf> {
    if !Path::new("/run/ostree-booted").exists() {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join("rpm-ostree")).find(|tool| tool.is_file())
}

/// Add FUSE 2 on top of the system's image. It takes effect at the next restart.
///
/// `fuse-libs` is the library older AppImages load and `fuse` the program it runs to
/// mount; the library alone is tried if the pair cannot be had. `--idempotent` makes
/// asking twice harmless. rpm-ostree asks for the password itself where one is
/// needed. [Written from Fedora's and rpm-ostree's documentation; not run on such a
/// system by the author.]
pub fn layer_fuse(rpm_ostree: &Path) -> crumpet_fetch::Result<()> {
    use std::process::{Command, Stdio};
    let mut said = String::new();
    for packages in [&["fuse", "fuse-libs"][..], &["fuse-libs"][..]] {
        // Tried again while the file is busy: that is no answer about the pair.
        let ran = crate::install::not_while_busy(|| {
            Command::new(rpm_ostree)
                .args(["install", "-y", "--idempotent"])
                .args(packages)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
        });
        match ran {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => {
                said = String::from_utf8_lossy(&output.stderr)
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            }
            Err(e) => said = e.to_string(),
        }
    }
    Err(crumpet_fetch::told::Told::new("FUSE could not be added to this system.")
        .detail(format!("rpm-ostree said: {said}"))
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_app_asked_for_needs_has_something_to_install() {
        let on = |preset: &str, helper| {
            let mut platform = Platform::preset(preset).unwrap();
            if let Some(linux) = platform.linux.as_mut() {
                (linux.flatpak, linux.snap) = (false, false);
            }
            to_install(&platform, helper).iter().map(AppId::to_string).collect::<Vec<String>>().join(" ")
        };
        assert_eq!(on("linux-x64-debian", Helper::Python), "apt:python3");
        assert_eq!(on("linux-x64-arch", Helper::Python), "pacman:python");
        // Where snapd is not the system's own it is still put in for a snap that was asked for.
        assert_eq!(on("linux-arm64-debian", Helper::Snapd), "apt:snapd");
        assert_eq!(on("linux-x64-fedora", Helper::Snapd), "dnf:snapd");
        assert_eq!(on("linux-x64-arch", Helper::Snapd), "");
        assert_eq!(on("linux-x64-fedora", Helper::GameMode), "dnf:gamemode");
        assert_eq!(on("linux-x64-arch", Helper::MangoHud), "pacman:mangohud");
        assert_eq!(on("linux-x64-debian", Helper::TorrentApp), "apt:qbittorrent");
        assert_eq!(on("windows-x64", Helper::TorrentApp), "winget:qBittorrent.qBittorrent");
        assert_eq!(on("windows-x64", Helper::Python), "winget:Python.Python.3.14");
        assert_eq!(on("macos-arm64", Helper::TorrentApp), "brew:qbittorrent");
        // Each is an id its own source takes.
        for preset in ["linux-x64-debian", "linux-x64-arch", "windows-x64", "macos-arm64"] {
            for helper in [Helper::Python, Helper::TorrentApp, Helper::GameMode, Helper::MangoHud, Helper::Flatpak] {
                for id in to_install(&Platform::preset(preset).unwrap(), helper) {
                    assert!(crumpet_fetch::model::valid_key(id.source, &id.key), "{id}");
                }
            }
        }
        let with_flatpak = Platform::preset("linux-x64-debian").unwrap();
        assert_eq!(to_install(&with_flatpak, Helper::TorrentApp)[0].to_string(), "flathub:org.qbittorrent.qBittorrent");
        // Linux Mint keeps snapd out: nothing is put in against its word.
        let mut mint = Platform::preset("linux-arm64-debian").unwrap();
        let linux = mint.linux.as_mut().unwrap();
        (linux.snap, linux.distro) = (false, "Linux Mint 22".to_string());
        assert!(to_install(&mint, Helper::Snapd).is_empty());
    }

    /// What runs programs for Windows needs Python, and a client hears of it beforehand.
    #[test]
    #[cfg(unix)]
    fn python_is_asked_for_before_what_cannot_be_set_up_without_it() {
        use crumpet_fetch::model::Asset;
        let root = std::env::temp_dir().join(format!("bilby-needs-python-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut dirs =
            Dirs { applications: root.join("apps"), programs: vec![root.join("bin")], ..Dirs::for_current_user() };
        std::fs::create_dir_all(&dirs.programs[0]).unwrap();
        let linux = Platform::preset("linux-x64-debian").unwrap();
        let asked = |dirs: &Dirs, platform: &Platform, action: Action, url: &str| {
            let info = crumpet_fetch::asset::classify("setup.exe").unwrap();
            let asset = Asset { name: "setup.exe".to_string(), url: url.to_string(), ..Asset::default() };
            let mut plan = crumpet_fetch::plan::plan(&asset, &info, platform);
            plan.action = action;
            let verdict = crumpet_fetch::compat::evaluate(&info, platform);
            first(platform, dirs, &InstallOption { asset, info, verdict, plan }).map(|first| first.any[0].to_string())
        };
        let gog = |os: &str| crumpet_fetch::gog_titles::name_of(9, os);
        let all = |dirs: &Dirs, platform: &Platform| {
            [
                asked(dirs, platform, Action::WindowsApp, ""),
                asked(dirs, platform, Action::EpicGame, ""),
                asked(dirs, platform, Action::GogGame, &gog("windows")),
                asked(dirs, platform, Action::GogGame, &gog("linux")),
            ]
        };
        let python = || Some("apt:python3".to_string());
        assert_eq!(all(&dirs, &linux), [python(), python(), python(), None]);
        assert!(all(&dirs, &Platform::preset("windows-x64").unwrap()).iter().all(Option::is_none));
        // The store's own copy of what runs them is a Python program too; a system's own is
        // that system's to keep whole, but what fetches Epic's games is not.
        let own = dirs.applications.join("Windows/.runner");
        std::fs::create_dir_all(&own).unwrap();
        crate::test_program::a_program(&own.join("umu-run"), "#!/usr/bin/env python3\n");
        assert_eq!(all(&dirs, &linux), [python(), python(), python(), None]);
        std::fs::remove_dir_all(&own).unwrap();
        crate::test_program::a_program(&dirs.programs[0].join("umu-run"), "#!/usr/bin/env python3\n");
        assert_eq!(all(&dirs, &linux), [None, python(), None, None]);
        std::fs::write(dirs.programs[0].join("python3"), "").unwrap();
        assert!(all(&dirs, &linux).iter().all(Option::is_none));
        dirs.programs.clear();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_runs_ai_models_can_be_had_on_every_system_that_offers_them() {
        let had = |os| jan(os).any.iter().map(AppId::to_string).collect::<Vec<String>>().join(" ");
        assert_eq!(had(Os::Linux), "flathub:ai.jan.Jan");
        assert_eq!(had(Os::Windows), "winget:Jan.Jan");
        assert_eq!(had(Os::MacOs), "brew:jan");
        for id in jan(Os::MacOs).any.iter().chain(&jan(Os::Windows).any).chain(&pocketpal().any) {
            assert!(crumpet_fetch::model::valid_key(id.source, &id.key), "{id}");
        }
        assert!(jan(Os::Android).any.is_empty());
    }

    #[test]
    fn flatpak_is_set_up_from_the_systems_own_package_and_snapd_only_on_ubuntu() {
        let without = |preset: &str| {
            let mut platform = Platform::preset(preset).unwrap();
            if let Some(linux) = platform.linux.as_mut() {
                linux.flatpak = false;
            }
            platform
        };
        let ubuntu = without("linux-x64-debian");
        assert_eq!(set_up_package(&ubuntu, Helper::Flatpak).unwrap().to_string(), "apt:flatpak");
        assert_eq!(set_up_package(&ubuntu, Helper::Snapd).unwrap().to_string(), "apt:snapd");
        let debian = without("linux-arm64-debian");
        assert_eq!(set_up_package(&debian, Helper::Snapd), None, "not Debian's own: not offered");
        assert_eq!(set_up_package(&without("linux-x64-fedora"), Helper::Flatpak).unwrap().to_string(), "dnf:flatpak");
        assert_eq!(set_up_package(&without("linux-x64-arch"), Helper::Flatpak).unwrap().to_string(), "pacman:flatpak");
        // Nothing to set up where it is there already, on a read-only image, or off Linux.
        assert_eq!(set_up_package(&Platform::preset("linux-x64-debian").unwrap(), Helper::Flatpak), None);
        let mut image = without("linux-x64-fedora");
        image.linux.as_mut().unwrap().image = true;
        assert_eq!(set_up_package(&image, Helper::Flatpak), None);
        // What runs an app for a home server, by either way of asking.
        assert_eq!(set_up_package(&debian, Helper::Podman).unwrap().to_string(), "apt:podman");
        assert_eq!(to_install(&debian, Helper::Podman), [AppId::new(SourceKind::Apt, "podman")]);
        assert_eq!(set_up_package(&image, Helper::Podman), None);
        assert!(to_install(&image, Helper::Podman).is_empty());
        assert_eq!(set_up_package(&Platform::preset("windows-x64").unwrap(), Helper::Flatpak), None);
    }

    fn all(_: &AppId) -> bool {
        true
    }

    #[test]
    fn a_system_without_fuse_two_is_told_before_and_after_downloading() {
        let debian = Platform::preset("linux-x64-debian").unwrap();
        let modern = Fuse { library: false, mounter: true };
        // Before downloading: one line saying it is installed along with the app, the
        // version and the password for More info, and the package to install.
        let before = for_appimage(&debian, modern, None, &all).unwrap();
        assert_eq!(before.why, "{name} needs FUSE. Crumpet Market installs it along with the app.");
        assert!(before.detail.contains("FUSE 2") && before.detail.contains("password"), "{}", before.detail);
        assert_eq!(before.package.unwrap().to_string(), "apt:libfuse2t64");
        // An older Debian has it under the plain name.
        let older = for_appimage(&debian, modern, None, &|id| id.key == "libfuse2").unwrap();
        assert_eq!(older.package.unwrap().to_string(), "apt:libfuse2");
        // No package to be had: it is unpacked, which is one of its steps, and there is
        // nothing to warn of.
        let none = for_appimage(&debian, modern, None, &|_| false).unwrap();
        assert!(none.package.is_none() && none.why.is_empty() && none.detail.is_empty(), "{none:?}");

        // With the library, nothing is said; nor on Windows.
        assert!(for_appimage(&debian, Fuse { library: true, mounter: false }, None, &all).is_none());
        assert!(for_appimage(&Platform::preset("windows-x64").unwrap(), modern, None, &all).is_none());
        assert_eq!(fuse_packages(&Platform::preset("linux-x64-arch").unwrap())[0].to_string(), "pacman:fuse2");
        assert_eq!(fuse_packages(&Platform::preset("linux-x64-fedora").unwrap())[0].to_string(), "dnf:fuse-libs");
    }

    #[test]
    fn a_downloaded_appimage_is_looked_at_for_what_it_really_needs() {
        let dir = std::env::temp_dir().join(format!("bilby-needs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("Old.AppImage");
        std::fs::write(&old, [b"\x7fELF....".as_slice(), b"dlopen libfuse.so.2 failed", &[0u8; 64]].concat()).unwrap();
        let new = dir.join("New.AppImage");
        std::fs::write(&new, b"\x7fELF.... fusermount3 static runtime").unwrap();
        assert_eq!((wants_fuse_library(&old), wants_fuse_library(&new)), (Some(true), Some(false)));
        assert_eq!(wants_fuse_library(&dir.join("gone")), None);

        let debian = Platform::preset("linux-x64-debian").unwrap();
        let modern = Fuse { library: false, mounter: true };
        let need = for_appimage(&debian, modern, Some(&old), &all).unwrap();
        assert!(need.detail.contains("needs FUSE 2"), "{}", need.detail);
        assert!(for_appimage(&debian, modern, Some(&new), &all).is_none(), "the newer kind runs on FUSE 3");
        // Without the mounting tool either: FUSE 3 is what it needs, and what is offered.
        let bare = for_appimage(&debian, Fuse { library: false, mounter: false }, Some(&new), &all).unwrap();
        assert!(bare.detail.contains("needs FUSE 3"), "{}", bare.detail);
        assert_eq!(bare.package.map(|id| id.to_string()).as_deref(), Some("apt:fuse3"));
        assert!(as_appimage(&old).is_some() && as_appimage(&dir.join("app.deb")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(all(test, unix))]
mod layering_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn fuse_is_added_on_top_of_a_read_only_system_and_a_refusal_is_reported() {
        let dir = std::env::temp_dir().join(format!("bilby-layer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\necho \"$@\" >> {}/asked\n{body}\n", dir.display())).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // Still open for writing for a moment, as a file only just written can be: the
        // pair is asked for all the same, not the library alone.
        let works = tool("works", "exit 0");
        let held = std::fs::OpenOptions::new().append(true).open(&works).unwrap();
        let lets_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            drop(held);
        });
        assert!(layer_fuse(&works).is_ok());
        lets_go.join().unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("asked")).unwrap().lines().last(),
            Some("install -y --idempotent fuse fuse-libs")
        );
        // Without the pair, the library alone.
        std::fs::remove_file(dir.join("asked")).unwrap();
        assert!(layer_fuse(&tool("one", "case \"$*\" in *' fuse '*) exit 1;; esac; exit 0")).is_ok());
        assert_eq!(
            std::fs::read_to_string(dir.join("asked")).unwrap().lines().last(),
            Some("install -y --idempotent fuse-libs")
        );
        // One line, and what rpm-ostree said for More info.
        let refused = layer_fuse(&tool("refuses", "echo 'error: Not authorized' >&2; exit 1")).unwrap_err().told("");
        assert_eq!(refused.summary, "FUSE could not be added to this system.");
        assert!(refused.detail.contains("Not authorized"), "{refused:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
