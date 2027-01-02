//! Crumpet OS, to be put beside the Linux that is in use, without a USB stick.
//!
//! Every release of Crumpet OS has a file that says what there is to install
//! (`crumpet-os.json`), in a list of checksums that is signed. [`release`] finds the newest
//! one, holds it against the key that is in here, and says which files are for this
//! processor. Until there is a release that can make room beside a running Linux,
//! Crumpet OS is offered nowhere, and [`NotYet`] says why.
//!
//! [`Ground`] is what this computer has for it, as far as that can be read without
//! administrator's rights, and [`why_not`] says what is in the way. What is on the disks,
//! and whether the system in use can be made smaller, only Crumpet OS's own installer
//! says, which is started in `crumpet-fetch-install`'s `new_system`. Nothing here writes to
//! a disk.
//!
//! How all of this is meant is written in Crumpet OS's `docs/FROM-MARKET.md`.

use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::compat::Verdict;
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::openpgp::{self, Key, Said};
use crate::platform::{Arch, FormFactor, LinuxFamily, Os, Platform};
use serde::Deserialize;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Its page's id among the recipes.
pub const ID: &str = "crumpet-os";

/// As people know it, and as its installer says what is on a disk.
pub const NAME: &str = "Crumpet OS"; // (not shown): a name, the same in every language

/// Where its releases are. `/latest` is the newest one that is not a test.
const RELEASES: &str = "https://github.com/OnCrumpet/Crumpet-OS/releases";

/// The main key of Crumpet OS, `keys/crumpet-os.pgp` in its repository. It signs nothing
/// itself, and vouches for the key that does.
pub const KEY: Key = Key {
    fingerprint: "4187A8AEF64EE06C579E1790265B1887CB4E8B3C",
    body: "BGsrY4sWCSsGAQQB2kcPAQEHQDb91HEXAH9pZIqX9UTcV4rZ6HBtphdid1PlHgOlSR20",
};

/// The highest `format` of `crumpet-os.json` that is read here.
const FORMAT: u64 = 1;
/// More than any of the three small files has.
const MOST: u64 = 1 << 20;
/// What the installer always leaves free on the system it makes smaller.
const LEFT_FREE: u64 = 10 << 30;

/// One file to install from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub version: String,
    /// Its name, and where it is fetched from.
    pub file: String,
    pub url: String,
    pub edition: Edition,
    pub arch: Arch,
    /// Packed, and unpacked.
    pub bytes: u64,
    pub unpacked: u64,
    pub sha256: String,
    pub unpacked_sha256: String,
    pub needs: Needs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Tv,
    Desk,
    Phone,
}

impl Edition {
    fn of(name: &str) -> Option<Edition> {
        match name {
            "tv" => Some(Edition::Tv),
            "desk" => Some(Edition::Desk),
            "phone" => Some(Edition::Phone),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Edition::Tv => "For a TV",
            Edition::Desk => "For a desk",
            Edition::Phone => "For a phone",
        }
    }
}

/// What a release asks of a computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub uefi: bool,
    /// It starts also where the firmware only starts what is signed.
    pub secure_boot: bool,
    pub memory: u64,
    /// What has to belong to no partition, in one piece, beside another system.
    pub beside: u64,
}

/// Why it is not offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotYet {
    /// Not for this kind of device, or Crumpet OS itself.
    NotHere,
    NoRelease,
    /// Its list is not what Crumpet OS's key signed, or a file is not what the list says.
    NotSigned,
    /// It is written in a way this version cannot read.
    Newer,
    /// From before its installer could make room beside a running Linux.
    OnlyByStick,
    NotForThisProcessor,
    /// It could not be asked. With what was said of it.
    Unreachable(String),
}

impl NotYet {
    pub fn why(&self) -> &str {
        match self {
            NotYet::NotHere => "Crumpet OS can be installed from a computer with Linux on it.",
            NotYet::NoRelease => "Crumpet OS has no public release yet.",
            NotYet::NotSigned => "The newest release of Crumpet OS doesn't match its maker's signature.",
            NotYet::Newer => "The newest release of Crumpet OS needs a newer Crumpet Market.",
            NotYet::OnlyByStick => "The newest release of Crumpet OS can only be installed from a USB stick.",
            NotYet::NotForThisProcessor => "Crumpet OS has no release for this computer's processor yet.",
            NotYet::Unreachable(said) => said,
        }
    }
}

/// `crumpet-os.json`. Keys that are not known here mean nothing.
#[derive(Deserialize)]
struct Written {
    #[serde(default)]
    version: String,
    /// Its installer makes room beside the Linux that is running.
    #[serde(default)]
    beside_running: bool,
    #[serde(default)]
    files: Vec<WrittenFile>,
    #[serde(default)]
    needs: WrittenNeeds,
}

#[derive(Deserialize)]
struct WrittenFile {
    file: String,
    #[serde(rename = "for")]
    what_for: String,
    edition: String,
    processor: String,
    bytes: u64,
    unpacked: u64,
    sha256: String,
    unpacked_sha256: String,
}

#[derive(Deserialize, Default)]
struct WrittenNeeds {
    /// (Where it does not say, what it always needed so far.)
    uefi: Option<bool>,
    secure_boot: Option<bool>,
    memory_bytes: Option<u64>,
    free_bytes_beside: Option<u64>,
}

/// Can it be put beside a system of this kind at all? Where not, nothing is said of it.
pub fn is_for(platform: &Platform) -> bool {
    platform.os == Os::Linux
        && matches!(platform.arch, Arch::X86_64 | Arch::Aarch64)
        && platform.linux.as_ref().is_some_and(|linux| linux.family != LinuxFamily::CrumpetOs && !linux.ubuntu_touch)
}

/// What the newest release has for this processor.
pub fn release(http: &dyn Http, platform: &Platform) -> Result<Vec<Image>, NotYet> {
    release_by(http, platform, &KEY)
}

pub(crate) fn release_by(http: &dyn Http, platform: &Platform, key: &Key) -> Result<Vec<Image>, NotYet> {
    if !is_for(platform) {
        return Err(NotYet::NotHere);
    }
    let unreachable = |e: crate::error::Error| match e {
        crate::error::Error::Status { code: 404, .. } | crate::error::Error::NotFound(_) => NotYet::NoRelease,
        other => NotYet::Unreachable(other.to_string()),
    };
    // One release's own folder: with "latest" in every address, the list could be of one
    // release and a file of the next. (Without any, it leads to the list of them.)
    let at = http.lands_at(&format!("{RELEASES}/latest")).map_err(unreachable)?;
    let Some((_, tag)) = at.split_once("/releases/tag/") else { return Err(NotYet::NoRelease) };
    let folder = format!("{RELEASES}/download/{}", tag.split(['?', '#', '/']).next().unwrap_or_default());
    let small = |name: &str| {
        http.get_if_changed(&format!("{folder}/{name}"), None, None, MOST)
            .map_err(unreachable)?
            .map(|file| file.bytes)
            .ok_or(NotYet::NoRelease)
    };
    let (sums, signature, about) = (small("SHA256SUMS")?, small("SHA256SUMS.gpg")?, small("crumpet-os.json")?);
    read(&folder, &sums, &signature, &about, platform.arch, key)
}

/// The same from the three files, all of them checked.
fn read(
    folder: &str,
    sums: &[u8],
    signature: &[u8],
    about: &[u8],
    arch: Arch,
    key: &Key,
) -> Result<Vec<Image>, NotYet> {
    use sha2::{Digest, Sha256};
    if openpgp::check_vouched(key, sums, signature) != Said::Signed {
        return Err(NotYet::NotSigned);
    }
    let listed = crate::official::sums(&String::from_utf8_lossy(sums));
    let is_listed = |name: &str, sum: &str| listed.iter().any(|(file, its)| file == name && its == sum);
    if !is_listed("crumpet-os.json", &crate::http::hex(&Sha256::digest(about))) {
        return Err(NotYet::NotSigned);
    }
    understood(folder, &listed, about, arch)
}

/// What a description that was checked offers, with the sums that were signed (`listed`).
fn understood(folder: &str, listed: &[(String, String)], about: &[u8], arch: Arch) -> Result<Vec<Image>, NotYet> {
    let is_listed = |name: &str, sum: &str| listed.iter().any(|(file, its)| file == name && its == sum);
    // (Its `format` first: a newer one may be written in quite another way.)
    let whole: serde_json::Value = serde_json::from_slice(about).map_err(|_| NotYet::Newer)?;
    if whole["format"].as_u64() != Some(FORMAT) {
        return Err(NotYet::Newer);
    }
    let written: Written = serde_json::from_value(whole).map_err(|_| NotYet::Newer)?;
    if !written.beside_running {
        return Err(NotYet::OnlyByStick);
    }
    let needs = Needs {
        uefi: written.needs.uefi.unwrap_or(true),
        secure_boot: written.needs.secure_boot.unwrap_or(false),
        memory: written.needs.memory_bytes.unwrap_or(4_000_000_000),
        beside: written.needs.free_bytes_beside.unwrap_or(32 << 30),
    };
    // (`disk` files are for virtual machines, and erase what they are written to.)
    let for_people = written.files.into_iter().filter(|file| file.what_for == "install");
    let mut images = Vec::new();
    for file in for_people {
        let its = match file.processor.as_str() {
            "x86-64" => Arch::X86_64,
            "arm64" => Arch::Aarch64,
            _ => continue,
        };
        // (An edition that came since is for somebody this version cannot tell.)
        let Some(edition) = Edition::of(&file.edition).filter(|_| its == arch) else { continue };
        if !is_listed(&file.file, &file.sha256) || !is_sum(&file.unpacked_sha256) || file.unpacked == 0 {
            return Err(NotYet::NotSigned);
        }
        images.push(Image {
            version: written.version.clone(),
            url: format!("{folder}/{}", file.file),
            file: file.file,
            edition,
            arch: its,
            bytes: file.bytes,
            unpacked: file.unpacked,
            sha256: file.sha256,
            unpacked_sha256: file.unpacked_sha256,
            needs,
        });
    }
    if images.is_empty() {
        return Err(NotYet::NotForThisProcessor);
    }
    Ok(images)
}

fn is_sum(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// What this computer has for it, as far as anyone may look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ground {
    pub uefi: bool,
    /// The firmware only starts what is signed.
    pub secure_boot: bool,
    /// In bytes. `None` where it could not be told, which holds nothing up.
    pub memory: Option<u64>,
    /// The kind of file system this Linux keeps its files on: `btrfs`.
    pub files_on: String,
    /// Free there.
    pub free: Option<u64>,
    /// The largest room on a disk that belongs to no partition.
    pub empty: u64,
    /// What the installer needs of this system and is not there.
    pub lacks: Vec<&'static str>,
    /// Crumpet OS is on one of the disks.
    pub there: bool,
}

/// Programs the way into the installer goes through (see `new_system` in the installer).
const PROGRAMS: [&str; 12] = [
    "pkexec",    // (not shown)
    "unshare",   // (not shown)
    "flock",     // (not shown)
    "setsid",    // (not shown)
    "awk",       // (not shown)
    "xz",        // (not shown)
    "sha256sum", // (not shown)
    "losetup",   // (not shown)
    "lsblk",     // (not shown)
    "mount",     // (not shown)
    "chroot",    // (not shown)
    "udevadm",   // (not shown)
];

impl Ground {
    /// A made-up one that can, for a demo.
    pub fn made_up() -> Ground {
        Ground {
            uefi: true,
            memory: Some(16 << 30),
            files_on: "btrfs".into(),
            free: Some(310 << 30),
            ..Ground::default()
        }
    }

    /// This computer. Reads a few dozen small files: not for the thread that draws.
    pub fn here() -> Ground {
        let programs = std::env::var_os("PATH").unwrap_or_default();
        // (An ordinary account on Debian has no `sbin` in its path, and its tools are there.)
        let mut folders: Vec<_> = std::env::split_paths(&programs).collect();
        folders.extend(["/usr/sbin", "/sbin", "/usr/bin"].map(Into::into));
        let has = |program: &str| folders.iter().any(|folder| folder.join(program).is_file());
        let mut ground = Ground::read(Path::new("/"), &has);
        ground.free = room_at(Path::new(PLACE));
        ground
    }

    /// The same of a system whose files are under `root`, without what is free there.
    fn read(root: &Path, has: &dyn Fn(&str) -> bool) -> Ground {
        let text = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_default();
        let names = |path: &str| -> Vec<String> {
            let found = std::fs::read_dir(root.join(path)).into_iter().flatten().flatten();
            found.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
        };
        let secure = "sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
        let kernel = text("proc/sys/kernel/osrelease");
        let modules = format!("lib/modules/{}/modules", kernel.trim());
        // (Read by the system when it is first asked for, where it is not in the kernel.)
        let erofs = text("proc/filesystems").contains("\terofs")
            || ["dep", "builtin"].iter().any(|list| text(&format!("{modules}.{list}")).contains("/erofs.ko"));
        let mut lacks: Vec<&'static str> = PROGRAMS.into_iter().filter(|program| !has(program)).collect();
        lacks.extend((!erofs).then_some("erofs"));
        // (From inside a Flatpak nothing of this can be done.)
        lacks.extend(root.join(".flatpak-info").exists().then_some("Flatpak"));
        Ground {
            uefi: root.join("sys/firmware/efi").is_dir(),
            // (Four bytes that say what kind of value it is, then the value.)
            secure_boot: std::fs::read(root.join(secure)).is_ok_and(|bytes| bytes.get(4) == Some(&1)),
            memory: crate::computer::memory_of(&text("proc/meminfo")),
            files_on: kind_at(&text("proc/self/mountinfo"), Path::new(PLACE)).unwrap_or_default(),
            free: None,
            empty: names("sys/block").iter().map(|disk| empty_on(root, disk)).max().unwrap_or(0),
            lacks,
            there: names("dev/disk/by-partlabel").iter().any(|label| label.starts_with("crumpet-os_")),
        }
    }
}

/// Where the installer's file is unpacked, which is on the partition that gets smaller.
const PLACE: &str = "/var/tmp";

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn room_at(folder: &Path) -> Option<u64> {
    crate::computer::free_at(folder)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn room_at(_: &Path) -> Option<u64> {
    None
}

/// The kind of file system a folder is on, of `/proc/self/mountinfo`. (The deepest mount
/// above it, and of two on one place the later.)
fn kind_at(mountinfo: &str, folder: &Path) -> Option<String> {
    let mounts = mountinfo.lines().filter_map(|line| {
        let (before, after) = line.split_once(" - ")?;
        let at = before.split(' ').nth(4)?;
        folder.starts_with(at).then(|| (Path::new(at).components().count(), after.split(' ').next().unwrap_or("")))
    });
    mounts.max_by_key(|(deep, _)| *deep).map(|(_, kind)| kind.to_string())
}

/// The largest room on a disk that belongs to no partition, in bytes. None on one that can
/// be taken out, or that holds files without being divided.
fn empty_on(root: &Path, disk: &str) -> u64 {
    // (Discs in files, memory, and what is made out of other disks.)
    if ["loop", "ram", "zram", "sr", "dm-", "md", "nbd", "fd"].iter().any(|other| disk.starts_with(other)) {
        return 0;
    }
    let folder = root.join("sys/block").join(disk);
    let number = |path: &str| std::fs::read_to_string(folder.join(path)).ok()?.trim().parse::<u64>().ok();
    let outside = std::fs::read_link(&folder).is_ok_and(|to| to.to_string_lossy().contains("/usb"));
    let Some(size) = number("size").filter(|_| !outside && number("removable") == Some(0) && number("ro") == Some(0))
    else {
        return 0;
    };
    let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut parts: Vec<(u64, u64)> = inside
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| folder.join(name).join("partition").exists())
        .filter_map(|name| Some((number(&format!("{name}/start"))?, number(&format!("{name}/size"))?)))
        .collect();
    if parts.is_empty() {
        let id = std::fs::read_to_string(folder.join("dev")).unwrap_or_default();
        let known = std::fs::read_to_string(root.join(format!("run/udev/data/b{}", id.trim())));
        // (Where nothing is known of it, it is not called empty.)
        if known.map_or(true, |known| known.contains("E:ID_FS_TYPE=") || known.contains("E:ID_FS_USAGE=")) {
            return 0;
        }
    }
    parts.sort_unstable();
    // (Before and after them all is 1 MB for the list of the partitions.)
    let (mut from, mut largest) = (2048, 0);
    for (start, length) in parts {
        largest = largest.max(start.saturating_sub(from));
        from = from.max(start.saturating_add(length));
    }
    // (Always counted in 512 bytes, whatever the disk is made of.)
    largest.max(size.saturating_sub(2048).saturating_sub(from)).saturating_mul(512)
}

/// Said of the edition for phones, which goes onto one another way.
pub(crate) const FOR_PHONES: &str = "It is made for phones.";

/// Why this can't be installed on this computer, in a sentence. `None`: it can, as far as is
/// to be seen before its installer looks at the disks.
pub fn why_not(ground: &Ground, image: &Image) -> Option<String> {
    let gigabytes = |bytes: u64| bytes.div_ceil(1 << 30);
    let too_little = |needed: u64| {
        ground
            .free
            .filter(|free| *free < needed)
            .map(|_| format!("Its installer needs {} GB of free space while it works.", gigabytes(needed)))
    };
    if image.edition == Edition::Phone {
        return Some(FOR_PHONES.into());
    }
    if !ground.lacks.is_empty() {
        return Some(format!("This system is missing what its installer needs: {}.", ground.lacks.join(", ")));
    }
    // (Where it is there already, its installer starts it once more or takes it away. That
    // needs no more room than unpacking it, and a computer that was made ready for the old
    // system again must not be in the way of removing it.)
    if ground.there {
        return too_little(image.unpacked + (1 << 30));
    }
    if image.needs.uefi && !ground.uefi {
        return Some("It needs UEFI, and this computer starts another way.".into());
    }
    if ground.secure_boot && !image.needs.secure_boot {
        return Some(
            "Secure Boot is on, and this doesn't start with it. Turn it off in this computer's UEFI settings first. If Windows is on here too, have its BitLocker recovery key ready."
                .into(),
        );
    }
    // (What a computer says it has is a little less than what is built in.)
    if ground.memory.is_some_and(|memory| memory < image.needs.memory / 10 * 9) {
        return Some(format!("It needs {} GB of memory, and this computer has less.", gigabytes(image.needs.memory)));
    }
    let files = image.bytes + image.unpacked;
    if ground.empty >= image.needs.beside {
        return too_little(files + (1 << 30));
    }
    if ground.files_on != "btrfs" {
        return Some(
            "There is no free room beside this system, and only a system on Btrfs can be made smaller while it runs. It can be installed from a USB stick."
                .into(),
        );
    }
    let needed = files + image.needs.beside + LEFT_FREE;
    let free = ground.free.filter(|free| *free < needed)?;
    Some(format!("It needs {} GB of free space, and there are {} GB.", gigabytes(needed), free >> 30))
}

/// What is said of the file where Crumpet OS is on a disk already.
const IT_IS_THERE: &str =
    "Crumpet OS is already on this computer. Its installer can start it at the next restart, or remove it.";

/// How long what was found out about the newest release is good for.
const KNOWN_FOR: Duration = Duration::from_secs(60 * 60);

/// And what was seen of this computer. (Somebody makes room, or switches Secure Boot off, and
/// looks at the page again.)
const SEEN_FOR: Duration = Duration::from_secs(5);

type Newest = Result<Arc<[Image]>, NotYet>;

/// Crumpet OS as a page among the recipes: what its newest release has for this computer.
pub struct Offer {
    http: Arc<dyn Http>,
    platform: Platform,
    newest: Mutex<Option<(Instant, Newest)>>,
    ground: Mutex<Option<(Instant, Ground)>>,
    made_up: bool,
}

impl Offer {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Offer {
        Offer { http, platform: platform.clone(), newest: Mutex::new(None), ground: Mutex::new(None), made_up: false }
    }

    /// One with these files for this computer, which nobody asks anyone for: a demo's.
    pub fn made_up(http: Arc<dyn Http>, platform: &Platform, images: Vec<Image>, ground: Ground) -> Offer {
        let offer = Offer { made_up: true, ..Offer::new(http, platform) };
        let far = Instant::now() + Duration::from_secs(60 * 60 * 24 * 365);
        *offer.newest.lock().unwrap() = Some((far, Ok(images.into())));
        *offer.ground.lock().unwrap() = Some((far, ground));
        offer
    }

    /// A demo's, which must never be taken to a real disk.
    pub fn is_made_up(&self) -> bool {
        self.made_up
    }

    /// Its newest release's files for this processor, or why there are none to offer.
    pub fn images(&self) -> Newest {
        let mut newest = self.newest.lock().unwrap();
        if let Some((at, known)) = &*newest {
            // (No connection is a matter of the moment.)
            if at.elapsed() < KNOWN_FOR && !matches!(known, Err(NotYet::Unreachable(_))) {
                return known.clone();
            }
        }
        let mut found: Newest = release(self.http.as_ref(), &self.platform).map(Into::into);
        // (Offline, what was known stays: with it, what was fetched can still be used.)
        if let (Err(NotYet::Unreachable(_)), Some((_, Ok(known)))) = (&found, &*newest) {
            found = Ok(known.clone());
        }
        *newest = Some((Instant::now(), found.clone()));
        found
    }

    /// The one a file of its page is.
    pub fn image(&self, file: &str) -> Option<Image> {
        self.images().ok()?.iter().find(|image| image.file == file).cloned()
    }

    /// What this computer has for it just now.
    pub fn ground(&self) -> Ground {
        let mut seen = self.ground.lock().unwrap();
        if let Some((_, known)) = seen.as_ref().filter(|(at, _)| at.elapsed() < SEEN_FOR) {
            return known.clone();
        }
        let ground = Ground::here();
        *seen = Some((Instant::now(), ground.clone()));
        ground
    }

    /// Why its page has nothing to show, for who asked for that page.
    pub fn missing(&self) -> crate::error::Error {
        match self.images().err().unwrap_or(NotYet::NoRelease) {
            NotYet::Unreachable(why) => crate::error::Error::Network(why),
            other => crate::told::Told::new(other.why()).into(),
        }
    }

    /// Its card. `None` as long as nothing of it can be installed from here.
    pub fn summary(&self) -> Option<AppSummary> {
        self.images().ok()?;
        let mut summary = AppSummary::new(AppId::new(SourceKind::Recipe, ID), NAME);
        summary.summary =
            "An operating system for a TV or a desk, with Crumpet's apps. The system you use now can stay beside it."
                .into();
        summary.author = "Crumpet".into(); // (not shown): a name
        summary.homepage = "https://github.com/OnCrumpet/Crumpet-OS".into();
        summary.license = Some("Apache-2.0".into());
        summary.categories = vec!["systems"];
        summary.origin = Some("github.com".into());
        summary.links = vec![("host", "github.com".into())]; // (not shown)
        Some(summary)
    }

    pub fn releases(&self) -> crate::error::Result<Vec<Release>> {
        let images = self.images().map_err(|_| self.missing())?;
        let assets = images.iter().map(|image| Asset {
            name: image.file.clone(),
            size: image.bytes,
            url: image.url.clone(),
            // (A demo's has none.)
            digest: (!image.sha256.is_empty()).then(|| format!("sha256:{}", image.sha256)),
            info: Some(AssetInfo {
                format: Format::SystemImage,
                os: TargetOs::Unknown,
                arch: TargetArch::One(image.arch),
                libc: None,
                tv: image.edition == Edition::Tv,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        });
        Ok(vec![Release {
            version: images.first().map(|image| image.version.clone()).unwrap_or_default(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: assets.collect(),
        }])
    }

    /// Can this file of its page be installed here?
    pub fn verdict(&self, file: &str) -> Verdict {
        let images = match self.images() {
            Ok(images) => images,
            Err(why) => return Verdict::no(why.why()),
        };
        // (A page opened before a newer release came names files that are gone.)
        let Some(image) = images.iter().find(|image| image.file == file) else {
            return Verdict::no("A newer version came out. Open this page again.");
        };
        let ground = self.ground();
        if let Some(why) = why_not(&ground, image) {
            return Verdict::no(why);
        }
        let fits = (self.platform.form_factor == FormFactor::Tv) == (image.edition == Edition::Tv);
        Verdict {
            level: crate::compat::Level::Compatible,
            // (The one for the other kind of screen says so.)
            note: match ground.there {
                true => Some(IT_IS_THERE.into()),
                false => (!fits).then(|| image.edition.label().into()),
            },
            score: if fits { 90 } else { 80 },
        }
    }
}

#[cfg(test)]
mod tests;
