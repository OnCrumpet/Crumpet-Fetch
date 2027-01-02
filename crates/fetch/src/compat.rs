//! Decides whether a classified asset works on a given [`Platform`], and ranks the ones
//! that do so the store can offer a single "Install" button.

use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::platform::{Arch, FormFactor, Libc, LinuxFamily, Os, Platform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Cannot be used here. Hidden by default.
    Incompatible,
    /// Works, with a caveat (emulation, or the name left the architecture to a guess).
    Compatible,
    /// Built for exactly this machine.
    Native,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub level: Level,
    /// Caveat for `Compatible`, reason for `Incompatible`.
    pub note: Option<String>,
    /// Higher is better. Only meaningful between assets of the same release.
    pub score: i32,
}

/// Why a Flatpak is not for this device: it has no Flatpak. A client offers to set
/// it up where it can (`needs::set_up_package` in Crumpet Fetch's installer).
pub const NO_FLATPAK: &str = "This needs Flatpak.";
/// The same for a snap.
pub const NO_SNAPD: &str = "This needs snapd.";
/// The same for an app of Flathub's, where Flatpak has Flathub turned off.
pub const NO_FLATHUB: &str = "Turn on Flathub to get this.";
/// The same for a package of Arch's multilib repository, where pacman.conf has it
/// commented out (a fresh Arch: Steam is there).
pub const NO_MULTILIB: &str = "Turn on multilib to get this.";

/// What would make something that is not for this device so, by the reason its
/// verdict gives: one of the sources an app needs being set up or turned on. The one
/// place a client learns which reasons have a way out, and which way (see
/// `told::Action`). `None` for every other reason.
pub fn fix_for(reason: &str) -> Option<crate::told::Action> {
    use crate::told::{Action, Helper, Switched};
    match reason {
        NO_FLATPAK => Some(Action::Install(Helper::Flatpak)),
        NO_SNAPD => Some(Action::Install(Helper::Snapd)),
        NO_FLATHUB => Some(Action::TurnOn(Switched::Flathub)),
        NO_MULTILIB => Some(Action::TurnOn(Switched::Multilib)),
        _ => None,
    }
}

impl Verdict {
    pub(crate) fn no(reason: impl Into<String>) -> Verdict {
        Verdict { level: Level::Incompatible, note: Some(reason.into()), score: 0 }
    }
    /// An app of Flathub's installed from Fedora's own Flatpak remote, where Flathub
    /// is off (see `source::flathub::FEDORA_REMOTE`).
    /// Not for this device until a source it needs is turned on: `reason` is one
    /// [`fix_for`] knows.
    pub fn waits_for(reason: &str) -> Verdict {
        Verdict::no(reason)
    }

    /// An AI model larger than the device can hold while it runs.
    pub fn not_enough_memory(needs: u64, has: u64, card: u64) -> Verdict {
        // (Rounded up: "needs about 8 GB, this device has 8 GB" would read as a mistake.)
        let gb = |bytes: u64| bytes.div_ceil(crate::memory::GB);
        let (needs, has, card) = (gb(needs), gb(has), gb(card));
        Verdict::no(match card {
            0 => format!("Needs about {needs} GB of memory free. This device has {has} GB in all."),
            _ => format!(
                "Needs about {needs} GB of memory free. This device has {has} GB, and {card} GB on its graphics card."
            ),
        })
    }

    pub fn from_fedora() -> Verdict {
        Verdict {
            level: Level::Native,
            note: Some("From Fedora Flatpaks, which this system has on.".to_string()),
            score: 0,
        }
    }
    pub fn usable(&self) -> bool {
        self.level != Level::Incompatible
    }
}

/// Does an AI model run on this device? One that fits its memory, on a system that an app
/// which runs models can be set up on.
pub fn model(asset: &crate::model::Asset, p: &Platform) -> Verdict {
    use crate::source::huggingface::{part_of, runner, Runner};
    let Some(runner) = runner(p) else {
        return Verdict::no("No app that runs AI models can be set up on this device.");
    };
    if runner == Runner::Jan && part_of(&asset.name).is_some() {
        return Verdict::no("It comes in several files, which Crumpet Market does not install yet.");
    }
    if asset.info.as_ref().is_some_and(|info| info.format == crate::asset::Format::NewerAiModel) {
        return Verdict::no(format!("This file is newer than {}, which may not open it yet.", runner.name()));
    }
    let verdict = crate::memory::verdict(asset.size, &asset.name, p);
    // (Last: setting Flatpak up is no way out for what would not fit with it either.)
    if verdict.usable() && p.jan.is_none() && p.linux.as_ref().is_some_and(|linux| !linux.flatpak) {
        return Verdict::no(NO_FLATPAK);
    }
    verdict
}

/// Why an app only in Windows' app package format is not installed here, where
/// other Windows programs are.
pub const MSIX_NOT_HERE: &str = "Only in Windows' own app package format (MSIX), which Proton cannot install";

/// What a Windows installer's page says on a Linux that can be made to run it.
pub const VIA_PROTON: &str =
    "Made for Windows. Crumpet Market sets it up to run here through Proton. Most programs work, not all.";

/// The same where it is known not to work well here: the page says so itself.
pub const VIA_PROTON_ONLY: &str = "Made for Windows. Crumpet Market sets it up to run here through Proton.";

/// What an Android app's page says on a Linux where Teacake can be made to run it.
pub const VIA_TEACAKE: &str =
    "Made for Android. Crumpet Market sets it up to run here through Teacake. Many apps work, not all.";

/// What the page of an app on Google Play says on a Linux.
pub const VIA_GOOGLE_PLAY: &str = "Made for Android phones. Many work here, not all.";

/// Why an APK is not offered where its source gives nothing to check it against.
pub const NO_CHECKSUM: &str = "Made for Android, and published without the checksum that is needed to install it here";

/// Why an Android app is not offered where only Teacake's own engine would run it, and that
/// could not keep it apart (see `teacake::keeps_apart`).
pub const NOT_KEPT_APART: &str = "Outside Droidloom, this computer can't keep Android apps apart from your files";

/// Why an Android app is not offered where the person switched them off, and others are here.
pub const ANDROID_OFF: &str = "Made for Android, whose apps are switched off here";

/// Why the Android version is not offered to somebody who has another (made for Linux, or
/// for Windows), and the other way round.
pub const HAVE_ANOTHER: &str = "You have another version of this app. Remove that first to install the Android app.";
pub const HAVE_FOR_ANDROID: &str = "You have the Android app. Remove that first to install this version.";

/// Why an Android app is not offered on a Linux TV.
pub const TOUCH_ON_A_TV: &str = "Made for Android, and not known to work with a controller or remote";

/// Is an APK for a Linux that runs Android apps through Teacake (see
/// [`Platform::runs_android`])? Usable, said plainly, and below anything made for Linux.
/// Asked only of files whose source gives a checksum (see `Catalog::resolve_release`): any
/// other is still "Built for Android" there.
///
/// Its engine has a translator for 64-bit ARM code on an ordinary PC, and nothing for
/// 32-bit code on either. Most of these apps are made for a touch screen, which a mouse
/// stands in for at a desk. A TV has none, so there an app has to ask for a controller,
/// or for Android TV, itself, or its file be named as the one for a TV. What only a phone
/// has is no use to an app here, wherever it runs.
/// [Which Android version the engine passes for is not known here, so none is held
/// against an app. What it cannot run it says itself when it is installed.]
pub fn through_teacake(info: &AssetInfo, p: &Platform) -> Verdict {
    let score = match &info.arch {
        TargetArch::One(a) if *a == p.arch => 6,
        TargetArch::Unknown | TargetArch::Any | TargetArch::Universal => 5,
        TargetArch::One(Arch::Aarch64) => 4,
        TargetArch::One(a) => return Verdict::no(format!("Built for {a} processors")),
        TargetArch::Foreign(a) => return Verdict::no(built_for(a)),
    };
    let on_a_tv = p.form_factor == FormFactor::Tv;
    // The build for a TV after the usual one at a desk, and a test build after either.
    let score = score * 10 - if info.tv && !on_a_tv { 30 } else { 0 } - if info.debug { 5 } else { 0 };
    let asked = info.android.iter().flat_map(|needs| &needs.features);
    if let Some(feature) = asked.into_iter().find(|feature| ONLY_ON_A_PHONE.contains(&feature.as_str())) {
        return Verdict::no(without_feature(feature));
    }
    if on_a_tv && !info.tv {
        let without_touch = ["android.hardware.gamepad", "android.software.leanback"]; // (not shown)
        let asks =
            |needs: &crate::asset::AndroidNeeds| needs.features.iter().any(|f| without_touch.contains(&f.as_str()));
        if !info.android.as_ref().is_some_and(asks) {
            return Verdict::no(TOUCH_ON_A_TV);
        }
    }
    // (Last: setting Flatpak up is no way out for what would not run with it either.)
    if !in_droidloom(info, p) {
        if !p.linux.as_ref().is_some_and(|linux| linux.apart) {
            return Verdict::no(NOT_KEPT_APART);
        }
        if !p.linux.as_ref().is_some_and(|linux| linux.flatpak) {
            return Verdict::no(NO_FLATPAK);
        }
    }
    Verdict { level: Level::Compatible, note: Some(VIA_TEACAKE.to_string()), score }
}

/// Does Teacake run this app in Droidloom on this device, the whole Android that the person
/// set up here, and not in its own engine? Wherever that is there, as Teacake does by itself:
/// more apps work in it. Not one made for an Android so old that a new one refuses it.
/// [Droidloom's is Android 17, which refuses apps made for one before Android 7.]
pub fn in_droidloom(info: &AssetInfo, p: &Platform) -> bool {
    p.linux.as_ref().is_some_and(|linux| linux.droidloom) && droidloom_takes(info)
}

/// The same of the app alone, where Droidloom is known to be there.
pub fn droidloom_takes(info: &AssetInfo) -> bool {
    let made_for = info.android.as_ref().and_then(|needs| needs.target_sdk);
    made_for.is_none_or(|target| target >= 24)
}

/// What an app can require that no computer or TV has, nor the engine makes up for it.
/// (Not a camera or Bluetooth, which many have.)
const ONLY_ON_A_PHONE: [&str; 5] = [
    "android.hardware.telephony",       // (not shown)
    "android.hardware.nfc",             // (not shown)
    "android.hardware.nfc.hce",         // (not shown)
    "android.hardware.type.watch",      // (not shown)
    "android.hardware.type.automotive", // (not shown)
];

/// Is this what is said of a file made for another system, which Crumpet sets up to run
/// here?
pub fn is_borrowed(verdict: &Verdict) -> bool {
    matches!(verdict.note.as_deref(), Some(VIA_PROTON | VIA_PROTON_ONLY | VIA_TEACAKE))
}

/// Why Android would not install this APK on this device, going by what the file's
/// manifest asks and what is known of the device. `None`: nothing known stands in
/// the way. The same checks as F-Droid's client makes (`CompatibilityChecker.kt`):
/// the Android version it needs at least and at most, the version it was made for
/// (Android 14 and newer refuse apps made for very old ones), and the features it
/// requires. What is not known of the device (see `platform::AndroidDevice`) is not
/// held against the app.
/// [Worked out on Linux from made-up devices. Not compared with what a real
/// device's installer says.]
pub fn android_refuses(needs: &crate::asset::AndroidNeeds, device: &crate::platform::AndroidDevice) -> Option<String> {
    use crate::platform::AndroidDevice;
    if let Some(sdk) = device.sdk {
        if needs.min_sdk > sdk {
            return Some(format!("Needs {} or newer", AndroidDevice::version_name(needs.min_sdk)));
        }
        if let Some(max) = needs.max_sdk.filter(|max| sdk > *max) {
            return Some(format!("Only for {} or older", AndroidDevice::version_name(max)));
        }
        // PackageManagerService's MIN_INSTALLABLE_TARGET_SDK, by Android version.
        let oldest_target = match sdk {
            0..=33 => 1,
            34 => 23,
            _ => 24,
        };
        if needs.target_sdk.is_some_and(|target| target < oldest_target) {
            return Some(format!("Made for an Android too old for {} to install", AndroidDevice::version_name(sdk)));
        }
    }
    let have = device.features.as_ref()?;
    needs.features.iter().find(|feature| !have.contains(feature)).map(|missing| without_feature(missing))
}

/// Why an app is not for a device that lacks this feature, which it requires.
fn without_feature(missing: &str) -> String {
    // A whole sentence for each: a feature's name put into one would stay in English
    // inside a translated line.
    let said = match missing {
        "android.hardware.touchscreen" | "android.hardware.faketouch" => {
            "Needs a touch screen, which this device doesn't have"
        }
        "android.hardware.camera" | "android.hardware.camera.any" => "Needs a camera, which this device doesn't have",
        "android.hardware.camera.autofocus" => "Needs a camera that can focus, which this device doesn't have",
        "android.hardware.camera.flash" => "Needs a camera flash, which this device doesn't have",
        "android.hardware.telephony" => "Needs a phone connection, which this device doesn't have",
        "android.hardware.bluetooth" | "android.hardware.bluetooth_le" => {
            "Needs Bluetooth, which this device doesn't have"
        }
        "android.hardware.nfc" => "Needs NFC, which this device doesn't have",
        "android.hardware.location.gps" => "Needs GPS, which this device doesn't have",
        "android.hardware.microphone" => "Needs a microphone, which this device doesn't have",
        "android.hardware.usb.host" => "Needs a USB port for accessories, which this device doesn't have",
        "android.hardware.wifi" => "Needs Wi-Fi, which this device doesn't have",
        "android.software.leanback" => "Needs Android TV, which this device doesn't have",
        other => return format!("Needs a feature this device doesn't have ({other})"),
    };
    said.to_string()
}

pub fn evaluate(info: &AssetInfo, p: &Platform) -> Verdict {
    // An add-on runs in its game, whichever system that is played on: Proton's copy of a
    // Windows game takes the same files.
    // An app's add-on is only offered where its site has one for this device.
    if matches!(info.format, Format::AddOn | Format::Extension) {
        return Verdict { level: Level::Native, note: None, score: 1 };
    }
    // A torrent can be downloaded on any system. Whether what is in it runs here is
    // not something its link says.
    if info.format == Format::Torrent {
        // Unless its name says it is of a program for another system or processor.
        return match (&info.os, &info.arch) {
            (TargetOs::Known(os), _) if *os != p.os => Verdict::no(format!("A torrent of a file built for {os}")),
            (TargetOs::Foreign(name), _) => Verdict::no(format!("A torrent of a file built for {name}")),
            (_, TargetArch::One(arch)) if *arch != p.arch => {
                Verdict::no(format!("A torrent of a file built for {arch} processors"))
            }
            _ => Verdict { level: Level::Compatible, note: None, score: 1 },
        };
    }
    // 0. An app on Google Play, on a Linux whose Android has that or can get it.
    let on_google_play = info.format == Format::StoreApp && info.os == TargetOs::Known(Os::Android);
    if on_google_play && p.os == Os::Linux {
        return match p.why_no_google_play() {
            None if p.offers_google_play() => {
                Verdict { level: Level::Compatible, note: Some(VIA_GOOGLE_PLAY.to_string()), score: 1 }
            }
            why => Verdict::no(why.unwrap_or("Built for Android")),
        };
    }
    //    A Windows installer on a Linux where the store can set Windows programs up
    //    (see `winrun`): usable, said plainly, and below anything made for Linux.
    if p.runs_windows()
        && info.os == TargetOs::Known(Os::Windows)
        && matches!(info.format, Format::Exe | Format::Msi | Format::ItchGame)
    {
        let score = match &info.arch {
            // The one that says it is 64-bit first, then one that does not say.
            TargetArch::One(Arch::X86_64) => 6,
            TargetArch::Unknown | TargetArch::Any | TargetArch::Universal => 5,
            // 32-bit programs run in the same Windows.
            TargetArch::One(Arch::X86) => 4,
            TargetArch::One(a) => return Verdict::no(format!("Built for {a} processors")),
            TargetArch::Foreign(a) => return Verdict::no(built_for(a)),
        };
        let score = if info.debug { score - 3 } else { score };
        // A program of its own before an .msi of the same.
        let score = if info.format == Format::Msi { score - 1 } else { score };
        return Verdict { level: Level::Compatible, note: Some(VIA_PROTON.to_string()), score };
    }
    if p.runs_windows() && info.os == TargetOs::Known(Os::Windows) && info.format == Format::Msix {
        return Verdict::no(MSIX_NOT_HERE);
    }

    // 1. Operating system.
    match &info.os {
        TargetOs::Known(os) if *os == p.os => {}
        TargetOs::Known(os) => return Verdict::no(format!("Built for {os}")),
        TargetOs::Foreign(name) => return Verdict::no(format!("Built for {name}")),
        TargetOs::Unknown => return Verdict::no("File name does not say which system it is for"),
    }

    // 2. Can this system install that kind of package at all?
    if info.tv && p.os == Os::Android && p.form_factor != FormFactor::Tv {
        // Installs, but has no launcher icon and expects a remote: useless on a phone.
        return Verdict::no("Built for Android TV");
    }
    if info.format == Format::ApkBundle {
        return Verdict::no("Split APK bundles need a dedicated installer (not supported yet)");
    }
    // What the APK's own manifest asks of the device, where its source says.
    if let (Os::Android, Some(needs), Some(device)) = (p.os, &info.android, &p.android) {
        if let Some(reason) = android_refuses(needs, device) {
            return Verdict::no(reason);
        }
    }
    if let Some(linux) = &p.linux {
        let missing = match info.format {
            Format::Deb if !linux.dpkg => Some("Debian packages need a Debian/Ubuntu based system"),
            Format::Rpm if !linux.rpm => Some("RPM packages need a Fedora/openSUSE based system"),
            Format::PacmanPkg if !linux.pacman => Some("Pacman packages need an Arch based system"),
            Format::AurBuild if linux.family != LinuxFamily::Arch => Some("The AUR is for Arch based systems"),
            // (apk, Alpine's and postmarketOS's, counts too: its packages were
            // listed there and none could be installed.)
            Format::RepoPackage
                if !(linux.pacman || linux.dpkg || linux.rpm || linux.family == LinuxFamily::Alpine) =>
            {
                Some("No supported package manager on this system")
            }
            Format::Flatpak | Format::FlathubApp if !linux.flatpak => Some(NO_FLATPAK),
            Format::FlathubApp if linux.flathub_off => Some(NO_FLATHUB),
            // (Its snapd is there already: To be told that it needs snapd would lead nowhere.)
            Format::Snap | Format::SnapStore if linux.ubuntu_touch => {
                Some("Snaps can't be installed from here on Ubuntu Touch")
            }
            Format::Snap | Format::SnapStore if !linux.snap => Some(NO_SNAPD),
            Format::Click if !linux.ubuntu_touch => Some("This is an app for Ubuntu Touch phones"),
            Format::AppImage if linux.libc == Libc::Musl => Some("AppImages need glibc; this system uses musl"),
            _ => None,
        };
        if let Some(reason) = missing {
            return Verdict::no(reason);
        }
        // glibc-linked programs do not start on a musl system. The reverse is fine:
        // musl builds are almost always statically linked.
        if info.libc == Some(Libc::Gnu) && linux.libc == Libc::Musl {
            return Verdict::no("Linked against glibc; this system uses musl");
        }
    }

    // 3. CPU architecture.
    let mut level = Level::Native;
    let mut note = None;
    let mut score = 0;
    match &info.arch {
        TargetArch::One(a) if *a == p.arch => {}
        TargetArch::One(a) if p.also_runs.contains(a) => {
            level = Level::Compatible;
            note = Some(emulation_note(*a, p));
        }
        TargetArch::One(a) => return Verdict::no(format!("Built for {a} processors")),
        TargetArch::Foreign(a) => return Verdict::no(built_for(a)),
        TargetArch::Universal | TargetArch::Any => score -= 1,
        TargetArch::Unknown => {
            // The name is silent. Use what such files overwhelmingly are in practice
            // and say that it is an assumption.
            let assumed = match (p.os, info.format) {
                // A lone APK is normally a universal one; AUR recipes build for the host.
                (Os::Android, _)
                | (Os::Ios, _)
                | (
                    _,
                    Format::AurBuild
                    | Format::RepoPackage
                    | Format::FlathubApp
                    | Format::SnapStore
                    | Format::WingetPackage
                    | Format::ScoopPackage
                    | Format::BrewFormula
                    | Format::Font
                    | Format::MacUpdate
                    | Format::MacUpgrade
                    | Format::StoreApp
                    | Format::GogGame
                    | Format::EpicGame
                    | Format::LauncherGame
                    | Format::AddOn
                    | Format::Extension
                    | Format::ServerApp,
                ) => None,
                // macOS downloads without an arch are universal or Intel; both run.
                (Os::MacOs, _) if p.can_run(Arch::X86_64) => None,
                _ => Some(Arch::X86_64),
            };
            match assumed {
                None => score -= 2,
                Some(a) if a == p.arch => {
                    score -= 5;
                }
                Some(a) if p.also_runs.contains(&a) => {
                    level = Level::Compatible;
                    note = Some(format!("Architecture not stated; assumed {a}. {}", emulation_note(a, p)));
                }
                Some(a) => {
                    return Verdict::no(format!("Architecture not stated; such files are normally {a}"));
                }
            }
        }
    }

    // 4. Platform caveats that do not block.
    if p.os == Os::Ios {
        level = Level::Compatible;
        note = Some("iOS cannot install this directly: it is handed to a sideloading tool".to_string());
    }

    // 5. Rank.
    score += format_preference(info.format, p);
    let system_libc = p.linux.as_ref().map(|l| l.libc);
    match (system_libc, info.libc, info.format) {
        // On glibc systems prefer the glibc build when both exist.
        (Some(Libc::Gnu), Some(Libc::Musl), _) => score -= 1,
        // On musl systems a prebuilt program that does not say "musl" is usually
        // glibc-linked. Offer it, but below an explicit musl build and with a warning.
        (Some(Libc::Musl), None, Format::Archive | Format::Binary) => {
            level = Level::Compatible;
            note = Some("May be linked against glibc; this system uses musl".to_string());
        }
        _ => {}
    }
    match (p.form_factor, info.tv) {
        (FormFactor::Tv, true) => score += 20,
        (FormFactor::Tv, false) => {}
        (_, true) => score -= 20,
        (_, false) => {}
    }
    if info.debug {
        score -= 15;
    }
    score += match level {
        Level::Native => 100,
        Level::Compatible => 50,
        Level::Incompatible => 0,
    };
    Verdict { level, note, score }
}

/// Why a file for a processor this device does not have cannot run, where that is one
/// Crumpet does not know how to run at all: by its name, or as a whole sentence where it
/// has none ("Built for another architecture processors" was no sentence).
fn built_for(processor: &str) -> String {
    use crate::asset::{ANOTHER_PROCESSOR, RARE_ON_ANDROID};
    match processor {
        RARE_ON_ANDROID => "Built for a processor that Android rarely runs on".to_string(),
        ANOTHER_PROCESSOR => "Built for another kind of processor".to_string(),
        name => format!("Built for {name} processors"),
    }
}

fn emulation_note(asset_arch: Arch, p: &Platform) -> String {
    match (p.os, p.arch, asset_arch) {
        (Os::Windows, Arch::Aarch64, _) => format!("Runs through Windows' {asset_arch} emulation"),
        (Os::Windows, Arch::X86_64, Arch::X86) => "32-bit program".to_string(),
        (Os::MacOs, Arch::Aarch64, Arch::X86_64) => "Intel build; runs through Rosetta 2".to_string(),
        (Os::Android, _, _) => format!("{asset_arch} build; supported as a secondary ABI"),
        (Os::Linux, _, Arch::X86) => "32-bit program; needs 32-bit libraries".to_string(),
        _ => format!("{asset_arch} build"),
    }
}

/// How natural a format is on this platform, 0..=30. This is what makes an Ubuntu user
/// get the `.deb` and an Arch user the pacman package from the same release.
fn format_preference(format: Format, p: &Platform) -> i32 {
    use Format::*;
    match p.os {
        Os::Windows => match format {
            Msi => 30,
            Exe => 28,
            Msix => 24,
            Archive | ItchGame => 15,
            _ => 5,
        },
        Os::MacOs => match format {
            Dmg => 30,
            MacPkg => 26,
            Archive => 15,
            _ => 5,
        },
        Os::Android => match format {
            Apk => 30,
            _ => 5,
        },
        Os::Ios => match format {
            Ipa => 30,
            _ => 0,
        },
        Os::Linux => {
            let family = p.linux.as_ref().map(|l| l.family).unwrap_or(LinuxFamily::Other);
            // A system that is one read-only image is built around Flatpak: it is set
            // up there, needs no password and no restart, and nothing it lacks (FUSE 2,
            // on Fedora's) gets in the way. A system package there has to be added on
            // top of the image and waits for a restart: the last thing to offer.
            if p.linux.as_ref().is_some_and(|l| l.image) {
                return match format {
                    Click => 32,
                    Flatpak => 30,
                    AppImage => 24,
                    Archive | ItchGame => 14,
                    Binary => 12,
                    Snap | SnapStore => 10,
                    Deb | Rpm | PacmanPkg | RepoPackage | AurBuild => 6,
                    _ => 5,
                };
            }
            let native = match family {
                LinuxFamily::Debian => Some(Deb),
                LinuxFamily::Fedora | LinuxFamily::Suse => Some(Rpm),
                LinuxFamily::Arch => Some(PacmanPkg),
                LinuxFamily::Alpine | LinuxFamily::CrumpetOs | LinuxFamily::Other => None,
            };
            if Some(format) == native {
                return 30;
            }
            // Maintained and updated by the distribution: the first choice when offered.
            if format == RepoPackage {
                return 32;
            }
            match format {
                AppImage => 24,
                Flatpak => 22,
                // Building from the AUR is slower and runs a build script, so a
                // prebuilt package from the same project wins when both exist.
                AurBuild => 20,
                Archive | ItchGame => 14,
                Binary => 12,
                Snap | SnapStore => 10,
                _ => 5,
            }
        }
    }
}

/// The kind of app the person would rather be offered first on Linux, where one app
/// often comes several ways. `Auto` leaves it to what suits the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Prefer {
    #[default]
    Auto,
    Flatpak,
    AppImage,
    /// The system's own kind of package (.deb, .rpm, from its repositories).
    System,
}

impl Prefer {
    /// As kept in settings: "", "flatpak", "appimage", "system".
    pub fn named(name: &str) -> Prefer {
        match name {
            "flatpak" => Prefer::Flatpak,
            "appimage" => Prefer::AppImage,
            "system" => Prefer::System,
            _ => Prefer::Auto,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Prefer::Auto => "",
            Prefer::Flatpak => "flatpak",
            Prefer::AppImage => "appimage",
            Prefer::System => "system",
        }
    }

    pub fn number(self) -> i32 {
        self as i32
    }

    pub fn from_number(n: i32) -> Prefer {
        [Prefer::Auto, Prefer::Flatpak, Prefer::AppImage, Prefer::System].get(n as usize).copied().unwrap_or_default()
    }

    /// Is this the kind asked for?
    pub fn wants(self, format: crate::asset::Format) -> bool {
        use crate::asset::Format::*;
        match self {
            Prefer::Auto => false,
            Prefer::Flatpak => matches!(format, Flatpak | FlathubApp),
            Prefer::AppImage => format == AppImage,
            Prefer::System => matches!(format, Deb | Rpm | PacmanPkg | RepoPackage),
        }
    }

    /// Enough to put the kind asked for ahead of any other that works here. It only
    /// reorders what already runs on the device: nothing unusable is brought back.
    pub const LIFT: i32 = 40;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::classify;

    fn verdict(name: &str, preset: &str) -> Verdict {
        evaluate(&classify(name).unwrap(), &Platform::preset(preset).unwrap())
    }
    fn level(name: &str, preset: &str) -> Level {
        verdict(name, preset).level
    }

    #[test]
    fn a_processor_without_a_name_is_said_in_a_sentence() {
        let built_for = |arch: TargetArch| {
            let mut info = classify("tidewave.apk").unwrap();
            info.arch = arch;
            evaluate(&info, &Platform::preset("android-arm64").unwrap()).note.unwrap()
        };
        assert_eq!(built_for(TargetArch::Foreign("ppc64le")), "Built for ppc64le processors");
        assert_eq!(built_for(crate::fdroid::arch_of_abi("mips")), "Built for a processor that Android rarely runs on");
        assert_eq!(
            built_for(TargetArch::Foreign(crate::asset::ANOTHER_PROCESSOR)),
            "Built for another kind of processor"
        );
    }

    /// postmarketOS (Alpine's apk) listed its packages and installed none of them.
    #[test]
    fn a_repository_package_installs_where_apk_is_the_package_manager() {
        let package = AssetInfo {
            format: Format::RepoPackage,
            os: TargetOs::Known(Os::Linux),
            arch: TargetArch::Unknown,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        };
        assert!(evaluate(&package, &Platform::preset("linux-x64-alpine").unwrap()).usable());
        assert!(evaluate(&package, &Platform::preset("linux-x64-arch").unwrap()).usable());
    }

    /// What a source that is missing or off stands in the way of says so, and has
    /// the way to set it up or turn it on, one kind each.
    #[test]
    fn a_missing_or_switched_off_source_has_its_way_out() {
        use crate::told::{Action, Helper, Switched};
        let flathub = AssetInfo {
            format: Format::FlathubApp,
            os: TargetOs::Known(Os::Linux),
            arch: TargetArch::Unknown,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        };
        let mut fedora = Platform::preset("linux-x64-fedora").unwrap();
        assert!(evaluate(&flathub, &fedora).usable());
        fedora.linux.as_mut().unwrap().flathub_off = true;
        let off = evaluate(&flathub, &fedora);
        assert!(!off.usable(), "no option to install while it is off");
        assert_eq!(off.note.as_deref(), Some(NO_FLATHUB));
        assert_eq!(fix_for(NO_FLATHUB), Some(Action::TurnOn(Switched::Flathub)));
        fedora.linux.as_mut().unwrap().flatpak = false;
        assert_eq!(evaluate(&flathub, &fedora).note.as_deref(), Some(NO_FLATPAK), "Flatpak first");
        assert_eq!(fix_for(NO_FLATPAK), Some(Action::Install(Helper::Flatpak)));
        assert_eq!(fix_for(NO_SNAPD), Some(Action::Install(Helper::Snapd)));
        // Ubuntu Touch has snapd, so there is nothing to install that would help.
        let snap = AssetInfo { format: Format::SnapStore, ..flathub.clone() };
        assert_eq!(evaluate(&snap, &fedora).note.as_deref(), Some(NO_SNAPD));
        let phone = evaluate(&snap, &Platform::preset("ubuntu-touch").unwrap());
        assert!(!phone.usable() && phone.note.as_deref().is_some_and(|why| fix_for(why).is_none()));
        assert_eq!(fix_for("None of the files work here."), None);
    }

    #[test]
    fn a_read_only_system_is_offered_the_flatpak_first_and_a_system_package_last() {
        let mut kinoite = Platform::preset("linux-x64-fedora").unwrap();
        kinoite.linux.as_mut().unwrap().image = true;
        let score = |name: &str, p: &Platform| evaluate(&classify(name).unwrap(), p).score;
        let (appimage, flatpak, rpm) =
            ("Longboard-x86_64.AppImage", "Longboard-x86_64.flatpak", "longboard-1.0.x86_64.rpm");
        assert!(score(flatpak, &kinoite) > score(appimage, &kinoite));
        assert!(score(appimage, &kinoite) > score(rpm, &kinoite));
        // On ordinary Fedora the system's own kind of package still leads.
        let fedora = Platform::preset("linux-x64-fedora").unwrap();
        assert!(score(rpm, &fedora) > score(appimage, &fedora));
    }

    #[test]
    fn crumpet_os_takes_a_flatpak_first_and_nothing_of_arch_s() {
        let (tv, no) = ("crumpet-os-tv", Level::Incompatible);
        let names = ["Longboard-x86_64.AppImage", "Longboard-x86_64.flatpak", "longboard-1.0-1-x86_64.pkg.tar.zst"];
        assert_eq!(best(&names, tv), Some("Longboard-x86_64.flatpak"));
        assert_eq!(level(names[2], tv), no);
        for format in [Format::AurBuild, Format::RepoPackage] {
            let mut info = classify(names[2]).unwrap();
            info.format = format;
            assert_eq!(evaluate(&info, &Platform::preset(tv).unwrap()).level, no, "{format:?}");
        }
    }

    /// Pick the winner the way the catalog does.
    fn best<'a>(names: &[&'a str], preset: &str) -> Option<&'a str> {
        names
            .iter()
            .map(|n| (*n, verdict(n, preset)))
            .filter(|(_, v)| v.usable())
            .max_by_key(|(_, v)| v.score)
            .map(|(n, _)| n)
    }

    const DESKTOP_APP: &[&str] = &[
        "Thing-2.0-x64-Setup.exe",
        "Thing-2.0-arm64-Setup.exe",
        "Thing-2.0-x64.msi",
        "Thing-2.0-win-x64.zip",
        "Thing-2.0-universal.dmg",
        "Thing-2.0-x86_64.AppImage",
        "Thing-2.0-aarch64.AppImage",
        "thing_2.0_amd64.deb",
        "thing_2.0_arm64.deb",
        "thing-2.0-1.x86_64.rpm",
        "thing-2.0-1-x86_64.pkg.tar.zst",
        "thing-2.0-linux-x86_64.tar.gz",
        "thing-2.0-linux-x86_64-musl.tar.gz",
        "Thing-2.0-arm64-v8a.apk",
        "Thing-2.0-armeabi-v7a.apk",
        "Thing-2.0-universal.apk",
        "Thing-2.0.ipa",
    ];

    #[test]
    fn each_platform_gets_its_natural_package() {
        let cases = [
            ("windows-x64", "Thing-2.0-x64.msi"),
            ("windows-arm64", "Thing-2.0-arm64-Setup.exe"),
            ("linux-x64-debian", "thing_2.0_amd64.deb"),
            ("linux-arm64-debian", "thing_2.0_arm64.deb"),
            ("linux-x64-fedora", "thing-2.0-1.x86_64.rpm"),
            ("linux-x64-arch", "thing-2.0-1-x86_64.pkg.tar.zst"),
            ("linux-x64-alpine", "thing-2.0-linux-x86_64-musl.tar.gz"),
            ("macos-arm64", "Thing-2.0-universal.dmg"),
            ("macos-x64", "Thing-2.0-universal.dmg"),
            ("android-arm64", "Thing-2.0-arm64-v8a.apk"),
            ("android-arm32", "Thing-2.0-armeabi-v7a.apk"),
            ("android-tv", "Thing-2.0-arm64-v8a.apk"),
            ("ios", "Thing-2.0.ipa"),
        ];
        for (preset, expected) in cases {
            assert_eq!(best(DESKTOP_APP, preset), Some(expected), "{preset}");
        }
    }

    #[test]
    fn a_windows_installer_is_offered_where_the_store_can_set_it_up_and_ranked_last() {
        let mut linux = Platform::preset("linux-x64-debian").unwrap();
        let on = |p: &Platform, name: &str| evaluate(&classify(name).unwrap(), p);
        // Not offered unless the device was found able and the person wants it.
        assert_eq!(on(&linux, "app-setup-x64.exe").level, Level::Incompatible);
        linux.linux.as_mut().unwrap().windows = true;
        let exe = on(&linux, "app-setup-x64.exe");
        assert_eq!((exe.level, exe.note.as_deref()), (Level::Compatible, Some(VIA_PROTON)));
        assert_eq!(on(&linux, "app-setup.exe").level, Level::Compatible);
        assert!(exe.score > on(&linux, "app-setup.exe").score, "the 64-bit installer is offered first");
        assert_eq!(on(&linux, "app-win32-setup.exe").level, Level::Compatible);
        assert_eq!(on(&linux, "app-windows-arm64-setup.exe").level, Level::Incompatible);
        // Anything made for Linux comes first, even one that needs emulation's caveat.
        for native in ["app-x86_64.AppImage", "app-linux-x86_64.tar.gz", "app_amd64.deb"] {
            assert!(on(&linux, native).score > exe.score, "{native}");
        }
        // A Windows Installer package too (run by msiexec in Proton), after a
        // program of its own; Windows' app packages not, saying why.
        let msi = on(&linux, "app-x64.msi");
        assert_eq!((msi.level, msi.note.as_deref()), (Level::Compatible, Some(VIA_PROTON)));
        assert!(exe.score > msi.score);
        let msix = on(&linux, "app-x64.msix");
        assert_eq!((msix.level, msix.note.as_deref()), (Level::Incompatible, Some(MSIX_NOT_HERE)));
        // Other devices are as before.
        let mut arm = Platform::preset("linux-arm64-debian").unwrap();
        arm.linux.as_mut().unwrap().windows = true;
        assert_eq!(on(&arm, "app-setup-x64.exe").level, Level::Incompatible);
    }

    #[test]
    fn an_android_app_says_whether_teacake_can_run_it_here() {
        let mut pc = Platform::preset("linux-x64-arch").unwrap();
        let apk = |arch: TargetArch, features: &[&str]| AssetInfo {
            arch,
            android: Some(crate::asset::AndroidNeeds {
                features: features.iter().map(|f| f.to_string()).collect(),
                ..Default::default()
            }),
            ..classify("game.apk").unwrap()
        };
        let one = |arch| apk(TargetArch::One(arch), &[]);
        let on = |p: &Platform, info: &AssetInfo| {
            let verdict = through_teacake(info, p);
            (verdict.usable(), verdict.note.unwrap_or_default(), verdict.score)
        };
        let (_, note, own) = on(&pc, &one(Arch::X86_64));
        assert_eq!(note, VIA_TEACAKE);
        let (any, translated) = (on(&pc, &apk(TargetArch::Universal, &[])), on(&pc, &one(Arch::Aarch64)));
        assert!(any.0 && translated.0 && own > any.2 && any.2 > translated.2);
        for old in [Arch::Arm32, Arch::X86] {
            assert_eq!(on(&pc, &one(old)), (false, format!("Built for {old} processors"), 0));
        }
        let arm = Platform::preset("linux-arm64-debian").unwrap();
        assert!(on(&arm, &one(Arch::Aarch64)).0 && !on(&arm, &one(Arch::X86_64)).0, "no translator that way");
        // Without Flatpak, the way to it: but not for what would not run with it either.
        pc.linux.as_mut().unwrap().flatpak = false;
        assert_eq!(on(&pc, &one(Arch::X86_64)).1, NO_FLATPAK);
        assert_ne!(on(&pc, &one(Arch::Arm32)).1, NO_FLATPAK);
        // Droidloom needs none, but has no use for apps made for a very old Android.
        let mut droidloom = pc.clone();
        droidloom.linux.as_mut().unwrap().droidloom = true;
        let made_for = |target_sdk| AssetInfo {
            android: Some(crate::asset::AndroidNeeds { target_sdk, ..Default::default() }),
            ..classify("game.apk").unwrap()
        };
        assert!(on(&droidloom, &one(Arch::X86_64)).0 && on(&droidloom, &made_for(Some(24))).0);
        assert_eq!(on(&droidloom, &made_for(Some(23))).1, NO_FLATPAK);
        // Without Landlock only Droidloom keeps an app apart.
        droidloom.linux.as_mut().unwrap().flatpak = true;
        assert!(on(&droidloom, &made_for(Some(23))).0);
        droidloom.linux.as_mut().unwrap().apart = false;
        assert_eq!(on(&droidloom, &made_for(Some(23))).1, NOT_KEPT_APART);
        assert!(on(&droidloom, &made_for(Some(24))).0);
        assert!(!in_droidloom(&made_for(None), &pc) && in_droidloom(&made_for(None), &droidloom));
        // A TV has no touch screen and no mouse.
        let mut tv = Platform::preset("linux-x64-arch").unwrap();
        tv.form_factor = FormFactor::Tv;
        assert_eq!(on(&tv, &one(Arch::X86_64)).1, TOUCH_ON_A_TV);
        for made_for_one in ["android.hardware.gamepad", "android.software.leanback"] {
            assert!(on(&tv, &apk(TargetArch::Universal, &[made_for_one])).0, "{made_for_one}");
        }
        let named = |name: &str| classify(name).unwrap();
        assert!(named("app-tv.apk").tv && on(&tv, &named("app-tv.apk")).0, "its name says it is for one");
        // At a desk that one stands after every other build that runs, and a test build after
        // the finished one for the same processor.
        let pc = Platform::preset("linux-x64-arch").unwrap();
        let score = |name: &str| on(&pc, &named(name)).2;
        assert!(on(&pc, &named("app-tv.apk")).0 && score("app-tv-x86_64.apk") < score("app-arm64-v8a.apk"));
        assert!(score("app-x86_64-debug.apk") < score("app-x86_64.apk"));
        assert!(score("app-x86_64-debug.apk") > score("app-universal.apk"));
        // What only a phone has, no computer does. A camera, many do.
        for (feature, reason) in [("telephony", "phone connection"), ("nfc", "NFC"), ("type.watch", "type.watch")] {
            let (usable, said, _) = on(&pc, &apk(TargetArch::Universal, &[&format!("android.hardware.{feature}")]));
            assert!(!usable && said.contains(reason), "{feature}: {said}");
        }
        assert!(on(&pc, &apk(TargetArch::Universal, &["android.hardware.camera"])).0);
    }

    #[test]
    fn wrong_os_is_incompatible() {
        assert_eq!(level("Thing-2.0-x64.msi", "linux-x64-debian"), Level::Incompatible);
        assert_eq!(level("Thing-2.0-universal.dmg", "windows-x64"), Level::Incompatible);
        assert_eq!(level("thing_2.0_amd64.deb", "android-arm64"), Level::Incompatible);
        // A Linux binary is not an Android app even on the same CPU.
        assert_eq!(level("thing-2.0-linux-aarch64.tar.gz", "android-arm64"), Level::Incompatible);
        assert_eq!(level("thing-x86_64-unknown-freebsd.tar.gz", "linux-x64-debian"), Level::Incompatible);
    }

    #[test]
    fn wrong_cpu_is_incompatible() {
        assert_eq!(level("thing_2.0_arm64.deb", "linux-x64-debian"), Level::Incompatible);
        assert_eq!(level("Thing-2.0-x86_64.apk", "android-arm64"), Level::Incompatible);
        assert_eq!(level("Thing-2.0-arm64-v8a.apk", "android-arm32"), Level::Incompatible);
        assert_eq!(level("thing-linux-ppc64le.tar.gz", "linux-x64-debian"), Level::Incompatible);
    }

    #[test]
    fn linux_package_formats_follow_the_distro() {
        assert_eq!(level("thing_2.0_amd64.deb", "linux-x64-fedora"), Level::Incompatible);
        assert_eq!(level("thing-2.0-1.x86_64.rpm", "linux-x64-debian"), Level::Incompatible);
        assert_eq!(level("thing-2.0-1-x86_64.pkg.tar.zst", "linux-x64-debian"), Level::Incompatible);
        assert_eq!(level("Thing-2.0-x86_64.AppImage", "linux-x64-fedora"), Level::Native);
    }

    #[test]
    fn musl_and_glibc() {
        assert_eq!(level("t-x86_64-unknown-linux-gnu.tar.gz", "linux-x64-alpine"), Level::Incompatible);
        assert_eq!(level("t-x86_64-unknown-linux-musl.tar.gz", "linux-x64-alpine"), Level::Native);
        assert_eq!(level("t-x86_64-unknown-linux-musl.tar.gz", "linux-x64-debian"), Level::Native);
        assert_eq!(level("Thing-2.0-x86_64.AppImage", "linux-x64-alpine"), Level::Incompatible);
        // Both offered on glibc: the glibc build is preferred.
        assert_eq!(
            best(&["t-x86_64-unknown-linux-musl.tar.gz", "t-x86_64-unknown-linux-gnu.tar.gz"], "linux-x64-debian"),
            Some("t-x86_64-unknown-linux-gnu.tar.gz")
        );
    }

    #[test]
    fn emulation_is_offered_with_a_note_and_ranked_below_native() {
        let v = verdict("Thing-2.0-x64.msi", "windows-arm64");
        assert_eq!(v.level, Level::Compatible);
        assert!(v.note.unwrap().contains("emulation"));
        let v = verdict("thing-x86_64-apple-darwin.tar.gz", "macos-arm64");
        assert_eq!(v.level, Level::Compatible);
        assert!(v.note.unwrap().contains("Rosetta"));
        assert_eq!(level("thing-aarch64-apple-darwin.tar.gz", "macos-x64"), Level::Incompatible);
        assert_eq!(
            best(&["t-x86_64-apple-darwin.tar.gz", "t-aarch64-apple-darwin.tar.gz"], "macos-arm64"),
            Some("t-aarch64-apple-darwin.tar.gz")
        );
        // 32-bit APK on a 64-bit phone that still accepts 32-bit ABIs.
        assert_eq!(level("Thing-2.0-armeabi-v7a.apk", "android-arm64"), Level::Compatible);
    }

    #[test]
    fn unstated_architecture() {
        // Lone APK: treated as universal.
        assert_eq!(level("Thing.apk", "android-arm64"), Level::Native);
        // Windows setup without arch: assumed x64 -> emulated on Arm, fine on x64.
        assert_eq!(level("ThingSetup.exe", "windows-x64"), Level::Native);
        assert_eq!(level("ThingSetup.exe", "windows-arm64"), Level::Compatible);
        // Linux AppImage without arch on an Arm board: hidden, we will not guess wrong.
        assert_eq!(level("Thing.AppImage", "linux-arm64-debian"), Level::Incompatible);
        assert_eq!(level("Thing.dmg", "macos-arm64"), Level::Native);
        // A file that names its arch beats one that does not.
        assert_eq!(
            best(&["Thing.AppImage", "Thing-x86_64.AppImage"], "linux-x64-fedora"),
            Some("Thing-x86_64.AppImage")
        );
    }

    #[test]
    fn tv_builds() {
        let both = ["player-arm64-v8a.apk", "player-androidtv-arm64-v8a.apk"];
        assert_eq!(best(&both, "android-tv"), Some("player-androidtv-arm64-v8a.apk"));
        assert_eq!(best(&both, "android-arm64"), Some("player-arm64-v8a.apk"));
        assert_eq!(level("player-androidtv-arm64-v8a.apk", "android-arm64"), Level::Incompatible);
        // The phone build still works on a TV; it just ranks below the TV build.
        assert_eq!(level("player-arm64-v8a.apk", "android-tv"), Level::Native);
    }

    #[test]
    fn unknown_os_and_bundles_are_hidden() {
        assert_eq!(level("project-1.0.zip", "linux-x64-debian"), Level::Incompatible);
        assert_eq!(level("app.xapk", "android-arm64"), Level::Incompatible);
    }

    #[test]
    fn ios_is_flagged_as_sideload() {
        let v = verdict("Thing-2.0.ipa", "ios");
        assert_eq!(v.level, Level::Compatible);
        assert!(v.note.unwrap().contains("sideloading"));
    }
}
