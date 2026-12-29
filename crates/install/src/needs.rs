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

use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::{LinuxFamily, Os, Platform};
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

/// The package in this system's own repositories that sets up `helper`, where it is
/// one that is set up that way: Flatpak on any Linux with a package manager, snapd
/// on Ubuntu (whose own it is; Debian and the rest offer the Snap Store nowhere by
/// default), Podman on any. None on a read-only image, which comes with Flatpak and takes packages
/// only on top of itself, and for anything else.
pub fn set_up_package(platform: &Platform, helper: crumpet_fetch::told::Helper) -> Option<AppId> {
    use crumpet_fetch::told::Helper;
    let linux = platform.linux.as_ref().filter(|linux| platform.os == Os::Linux && !linux.image)?;
    let source = match linux.family {
        LinuxFamily::Debian => SourceKind::Apt,
        LinuxFamily::Arch => SourceKind::Pacman,
        LinuxFamily::Fedora => SourceKind::Dnf,
        LinuxFamily::Suse => SourceKind::Zypper,
        LinuxFamily::Alpine => SourceKind::Apk,
        LinuxFamily::CrumpetOs | LinuxFamily::Other => return None,
    };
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
    fn flatpak_is_set_up_from_the_systems_own_package_and_snapd_only_on_ubuntu() {
        use crumpet_fetch::told::Helper;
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
