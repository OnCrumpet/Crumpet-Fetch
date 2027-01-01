//! Trying an operating system in a window: a maker's disc image, which the store fetched,
//! is opened in GNOME Boxes, which runs it as a virtual machine. The system in use is left
//! as it is.
//!
//! Crumpet runs no virtual machines itself. It says whether this computer can
//! ([`why_not`]), gets Boxes where it is missing ([`boxes`], put in like anything that is
//! needed first), finds the image in what arrived ([`image_in`]) and hands it over
//! ([`opens_with`]). Boxes then shows what it made of it, and the person presses Create.
//!
//! On Linux only: that is where Boxes is.
//! [Tried on 2027-01-01 with Boxes 50.2 from Flathub and Debian 13.8's image, on Ubuntu
//! 26.04 and on Crumpet OS, both in virtual machines. Not on a real computer, nor on ARM.]

use crate::install::{flatpak_app_installed, Dirs};
use crumpet_fetch::asset::{classify, TargetArch};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::{Arch, Os, Platform};
use crumpet_fetch::told::First;
use std::path::{Path, PathBuf};

/// Boxes on Flathub, which may read the person's files (its `filesystems` say `host`).
pub const BOXES: &str = "org.gnome.Boxes"; // (not shown)

/// The least memory this is offered with: two systems share it. (Debian's, Ubuntu's and
/// Fedora's desktops ask for 2 to 4 GB each. A "4 GB" computer says it has a little less.)
const MEMORY: u64 = 7 << 29;
/// The least room on the disk Boxes keeps its machines on, for one that is only looked at.
const ROOM: u64 = 8 << 30;

/// What a system shut in a virtual machine cannot be for: one that runs virtual machines of
/// its own for everything.
const NEEDS_THE_WHOLE_COMPUTER: [&str; 1] = ["qubes-os"]; // (not shown)

/// Whether the processor runs virtual machines for this person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Virtual {
    Ready,
    /// It could, and the kernel does not offer it: nearly always a switch in the firmware.
    Off,
    /// It is on, and this account may not use it.
    NotAllowed,
    /// The processor does not say that it can.
    Lacking,
}

/// What this computer has for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    pub virtual_machines: Virtual,
    /// In bytes. `None` where it could not be told, which holds nothing up.
    pub memory: Option<u64>,
    /// Free where Boxes keeps its machines.
    pub free: Option<u64>,
}

impl Machine {
    /// A made-up one that can, for a demo or a preview of another device.
    pub const MADE_UP: Machine =
        Machine { virtual_machines: Virtual::Ready, memory: Some(16 << 30), free: Some(200 << 30) };

    /// This one. Reads files and starts small programs: not for the thread that draws.
    pub fn here(platform: &Platform, dirs: &Dirs) -> Machine {
        // (Boxes keeps its machines in the person's own folder, where the settings are too.)
        let computer = crumpet_fetch::computer::Computer::here(platform, &dirs.config);
        let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        Machine {
            virtual_machines: virtual_machines(Path::new("/dev/kvm"), &info),
            memory: computer.as_ref().and_then(|computer| computer.memory),
            free: computer.as_ref().and_then(|computer| computer.free),
        }
    }
}

/// `kvm` is the kernel's door to it, `cpuinfo` what the kernel says of the processor.
fn virtual_machines(kvm: &Path, cpuinfo: &str) -> Virtual {
    match std::fs::OpenOptions::new().read(true).write(true).open(kvm) {
        Ok(_) => Virtual::Ready,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Virtual::NotAllowed,
        // (A PC's processor lists it also where the firmware keeps it off. An ARM one does
        // not say either way.)
        Err(_) => {
            let listed = cpuinfo
                .lines()
                .filter(|line| line.starts_with("flags"))
                .any(|line| line.split_whitespace().any(|flag| flag == "vmx" || flag == "svm"));
            if listed {
                Virtual::Off
            } else {
                Virtual::Lacking
            }
        }
    }
}

/// Is trying a system in a window for this kind of device at all? Where not, nothing is said
/// of it.
pub fn is_for(platform: &Platform) -> bool {
    platform.os == Os::Linux && matches!(platform.arch, Arch::X86_64 | Arch::Aarch64)
}

/// Why `system` (its page's id, "recipe:debian") can't be tried in a window on this
/// computer, in a sentence. `None`: it can.
pub fn why_not(machine: &Machine, system: &str) -> Option<&'static str> {
    if NEEDS_THE_WHOLE_COMPUTER.iter().any(|name| system.rsplit(':').next() == Some(name)) {
        return Some("It runs virtual machines of its own, so it needs a whole computer.");
    }
    match machine.virtual_machines {
        Virtual::Lacking => return Some("This computer's processor can't run another system in a window."),
        Virtual::Off => {
            return Some("Virtualization is turned off. Turn it on in this computer's BIOS or UEFI settings.");
        }
        Virtual::NotAllowed => return Some("Your account on this computer isn't allowed to use virtualization."),
        Virtual::Ready => {}
    }
    if machine.memory.is_some_and(|memory| memory < MEMORY) {
        return Some("It needs 4 GB of memory, and this computer has less.");
    }
    if machine.free.is_some_and(|free| free < ROOM) {
        return Some("It needs 8 GB of free disk space.");
    }
    None
}

/// The disc image a download brought that this computer can start: `place` is the file
/// itself, or the folder its `files` are in. `None` where there is none, or several, which
/// says nothing of which is meant.
pub fn image_in(platform: &Platform, place: &Path, files: &[(String, u64)]) -> Option<PathBuf> {
    let is_image = |name: &str| {
        let arch = classify(&format!("{name}.torrent")).map(|known| known.arch); // (not shown)
        let fits = match arch {
            Some(TargetArch::One(arch)) => arch == platform.arch,
            Some(TargetArch::Foreign(_)) => false,
            _ => true,
        };
        name.to_ascii_lowercase().ends_with(".iso") && fits
    };
    if place.is_file() {
        return place.file_name()?.to_str().is_some_and(is_image).then(|| place.to_path_buf());
    }
    let mut images = files.iter().map(|(path, _)| path.as_str()).filter(|path| is_image(path));
    let (image, None) = (images.next()?, images.next()) else { return None };
    // (Never out of the folder, whatever the torrent calls its files. A client may count
    // the torrent's own folder in a file's path, or not.)
    let parts: Vec<&str> = image.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
    if parts.contains(&"..") {
        return None;
    }
    let whole: PathBuf = parts.iter().collect();
    let within: PathBuf = parts.iter().skip(1).collect();
    [place.join(whole), place.join(within)].into_iter().find(|path| path.is_file())
}

/// What was found out of an image that arrived, this time Crumpet runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// Nobody lists it, or what is listed could not be read: nothing to check it against.
    Unchecked,
    /// Its maker's list is not what its maker signed.
    Altered,
}

/// What is to be done with an image that is all here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It is its maker's.
    Open,
    /// It is opened, and the person is told that it was not checked.
    OpenUnchecked,
    /// It is not what its maker published: never opened.
    Differs,
    /// What its maker published was tampered with: never opened.
    Altered,
    /// Not looked at yet: it is, before anything else.
    CheckFirst,
}

/// `checked` is what is kept of it (`Torrent::checked`), `found` what was found out since
/// Crumpet started.
pub fn verdict(checked: &str, found: Option<Found>) -> Verdict {
    match (checked, found) {
        (crumpet_fetch::torrent::MATCHES, _) => Verdict::Open,
        (crumpet_fetch::torrent::DIFFERS, _) => Verdict::Differs,
        (_, Some(Found::Altered)) => Verdict::Altered,
        (_, Some(Found::Unchecked)) => Verdict::OpenUnchecked,
        (_, None) => Verdict::CheckFirst,
    }
}

/// Is what arrived (`names`: the download's own name and its files') an older release than
/// the page offers now? `offered` is the name of the file it offers, and `version` its
/// version. Where that name does not say the version, nothing tells, and it is not.
pub fn is_older(version: &str, offered: &str, names: &[&str]) -> bool {
    let named = names.iter().any(|name| !name.is_empty());
    named && !version.is_empty() && offered.contains(version) && !names.iter().any(|name| name.contains(version))
}

/// Boxes, and what it can be had as: from Flathub, with Flatpak put in before it where that
/// is missing.
pub fn boxes() -> First {
    First { name: "Boxes".to_string(), any: vec![AppId::new(SourceKind::Flathub, BOXES)], ..First::default() }
}

/// How `image` is opened in Boxes: a program and what it is told. `None` where Boxes is not
/// here. The one from Flathub, which has all it needs; else the system's own.
/// [The system's own was not tried.]
pub fn opens_with(dirs: &Dirs, image: &Path) -> Option<(PathBuf, Vec<String>)> {
    let image = image.to_string_lossy().into_owned();
    if flatpak_app_installed(dirs, BOXES) {
        return Some((dirs.flatpak.clone(), vec!["run".to_string(), BOXES.to_string(), image]));
    }
    let own = dirs.programs.iter().map(|folder| folder.join("gnome-boxes")).find(|program| program.is_file())?;
    Some((own, vec![image]))
}

#[cfg(test)]
mod tests;
