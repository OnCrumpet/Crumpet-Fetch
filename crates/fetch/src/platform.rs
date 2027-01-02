//! Describes the machine the store runs on.
//!
//! Everything the compatibility engine needs is captured in [`Platform`], a plain value.
//! [`Platform::detect`] fills it in from the running system; [`Platform::preset`] builds
//! one by name, which is what tests, the demo mode and the "preview another device"
//! switch use.

use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Windows,
    Linux,
    MacOs,
    Android,
    Ios,
}

impl Os {
    pub fn label(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Linux => "Linux",
            Os::MacOs => "macOS",
            Os::Android => "Android",
            Os::Ios => "iOS",
        }
    }

    /// Key used in the bundled index (`"os": ["linux", "windows"]`).
    pub fn key(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::MacOs => "macos",
            Os::Android => "android",
            Os::Ios => "ios",
        }
    }
}

impl fmt::Display for Os {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arch {
    X86_64,
    Aarch64,
    X86,
    Arm32,
    Riscv64,
}

impl Arch {
    pub fn label(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::Aarch64 => "arm64",
            Arch::X86 => "x86 (32-bit)",
            Arch::Arm32 => "arm (32-bit)",
            Arch::Riscv64 => "riscv64",
        }
    }
}

impl fmt::Display for Arch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Libc {
    Gnu,
    Musl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinuxFamily {
    Arch,
    Debian,
    Fedora,
    Suse,
    Alpine,
    /// Crumpet OS. Built from Arch's packages, but as one read-only image: pacman is
    /// never used on it, and nothing made for Arch's own (the AUR, its news) applies.
    CrumpetOs,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormFactor {
    Desktop,
    Mobile,
    Tv,
}

impl Platform {
    /// Whether anything is said on this device of how well an app fits it (see
    /// `AppSummary::fit_here`): not on a desk, so nothing is read there to know it.
    pub fn tells_fit(&self) -> bool {
        self.handheld || self.form_factor != FormFactor::Desktop
    }
}

/// Linux-only facts: which package formats can this particular distro install?
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxInfo {
    pub distro: String,
    pub family: LinuxFamily,
    pub libc: Libc,
    pub dpkg: bool,
    pub rpm: bool,
    pub pacman: bool,
    pub flatpak: bool,
    pub snap: bool,
    /// `paru`, `yay`, ... if one is installed.
    pub aur_helper: Option<String>,
    /// The system is one read-only image (Fedora Kinoite or Silverblue, Bazzite,
    /// SteamOS): packages are not installed into it in the ordinary way, and apps are
    /// meant to come as Flatpaks.
    pub image: bool,
    /// This is Ubuntu Touch: a read-only image, looked after by its own updater, whose
    /// apps are click packages. It has Debian's tools but no use for them, and no
    /// Flatpak, nor a way to set it up.
    pub ubuntu_touch: bool,
    /// Windows programs can be set up to run here through Proton (see `winrun`): the
    /// store was told to offer them, and what that needs is on the device.
    pub windows: bool,
    /// Android apps are to be offered here, set up through Teacake (see
    /// [`Platform::offer_android`]).
    pub android: bool,
    /// Droidloom is here, a whole Android that Teacake can run apps in (see
    /// `compat::in_droidloom`): only an administrator can set it up, so the person did.
    pub droidloom: bool,
    /// What is known of Google Play here (see [`Platform::know_google_play`]).
    pub google_play: crate::teacake::PlayHere,
    /// Teacake's own engine can keep Android apps apart here (see `teacake::keeps_apart`).
    pub apart: bool,
    /// Flathub is set up in Flatpak but turned off (stock Fedora, until its
    /// third-party sources are on): its apps are shown with a way to turn it on.
    pub flathub_off: bool,
    /// Arch's multilib repository (32-bit libraries, and Steam with them) is in
    /// pacman.conf but commented out, as a fresh Arch has it: its packages are shown
    /// with a way to turn it on (see `source::system::multilib_off`).
    pub multilib_off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    /// The machine's native CPU architecture.
    pub arch: Arch,
    /// Other architectures this machine can run (emulation, multilib, extra Android ABIs).
    pub also_runs: Vec<Arch>,
    pub linux: Option<LinuxInfo>,
    pub form_factor: FormFactor,
    /// A gaming handheld (a Steam Deck, a ROG Ally: see `handheld`), whichever way it is
    /// used just now: `form_factor` is `Tv` in Steam's big-screen session, driven with
    /// its own controls, and `Desktop` on its desktop.
    pub handheld: bool,
    /// Human readable OS name, e.g. "Ubuntu 24.04" or "Windows".
    pub os_name: String,
    /// On a Mac, which macOS (major, minor): what a Mac's apps may require, and which
    /// of Homebrew's downloads is for it. None elsewhere, or where it could not be read.
    pub macos: Option<(u32, u32)>,
    /// On Android, what is known of the device beyond its processor. None elsewhere.
    pub android: Option<AndroidDevice>,
    /// On Windows: has it the Microsoft Store? A desktop Windows has; Windows Server
    /// has not (`msstore::store_here` asks the real machine). Always false elsewhere.
    /// A fact of its own so that a preset says it, never the machine a test runs on.
    pub windows_store: bool,
    /// The device's memory and its graphics card's, for what needs a certain amount of it
    /// (an AI model). `None` where the system does not say, and on a made-up device.
    pub memory: Option<crate::memory::Memory>,
    /// Jan, which runs AI models, where it is on the device as this is read. Always `None`
    /// on a made-up device.
    pub jan: Option<crate::jan::Jan>,
}

/// What an Android device is, as far as an app's own requirements go (see
/// `compat::android_refuses`). Each is `None` where it is not known, and then
/// nothing is held against an app on its account.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidDevice {
    /// The API level (`Build.VERSION.SDK_INT`): 34 for Android 14. Read from the
    /// system's `ro.build.version.sdk`, which needs no Java.
    pub sdk: Option<u32>,
    /// The names of the features the device has, as
    /// `PackageManager.getSystemAvailableFeatures()` lists them
    /// ("android.hardware.camera", "android.software.leanback"). Only Java can
    /// ask that: a client on Android sets this once at start, before it builds its
    /// catalog (see [`android_says_device`]).
    pub features: Option<Vec<String>>,
    /// Google Play is on the device and switched on: without it (a plain Android, a
    /// phone without Google's apps) nothing can be handed to it, and its apps are not
    /// offered. `None` where it was not asked.
    pub play: Option<bool>,
}

impl AndroidDevice {
    /// Android's own name for an API level, as people know it: 34 is "Android 14".
    pub fn version_name(sdk: u32) -> String {
        let name = match sdk {
            // Older than any list goes back: said by the number, which "Needs … or
            // newer" and "Only for … or older" can both be put round.
            0..=20 => return format!("Android with API level {sdk}"),
            21 => "5.0",
            22 => "5.1",
            23 => "6",
            24 => "7.0",
            25 => "7.1",
            26 => "8.0",
            27 => "8.1",
            28 => "9",
            29 => "10",
            30 => "11",
            31 | 32 => "12",
            33 => "13",
            34 => "14",
            35 => "15",
            36 => "16",
            37 => "17",
            // A level newer than this list: said as the number it is.
            _ => return format!("Android with API level {sdk}"),
        };
        format!("Android {name}") // (not shown)
    }
}

pub const PRESETS: &[&str] = &[
    "windows-x64",
    "windows-arm64",
    "windows-server-x64",
    "linux-x64-debian",
    "linux-x64-fedora",
    "linux-x64-arch",
    "linux-x64-alpine",
    "linux-arm64-debian",
    "ubuntu-touch",
    "macos-arm64",
    "macos-x64",
    "android-arm64",
    "android-arm32",
    "android-tv",
    "linux-tv",
    "linux-tv-fedora",
    "steam-deck",
    "steam-deck-desktop",
    "crumpet-os-tv",
    "crumpet-os-phone",
    "crumpet-os-desk",
    "ios",
];

impl Platform {
    /// Short title, e.g. `Linux · x86_64`.
    /// The device in everyday words, for people who do not know what x86_64 is.
    pub fn friendly(&self) -> &'static str {
        match (self.os, self.form_factor) {
            _ if self.handheld => "This handheld",
            (_, FormFactor::Tv) => "This TV",
            (Os::Windows, _) => "This Windows PC",
            // A Linux phone (postmarketOS, Mobian) is a phone to whoever holds it.
            (Os::Linux, FormFactor::Mobile) => "This phone",
            (Os::Linux, _) => "This Linux computer",
            (Os::MacOs, _) => "This Mac",
            (Os::Android, _) => "This Android device",
            (Os::Ios, _) => "This iPhone or iPad",
        }
    }

    pub fn title(&self) -> String {
        let os = match (self.os, self.form_factor) {
            (Os::Android, FormFactor::Tv) => "Android TV",
            (os, _) => os.label(),
        };
        format!("{os} · {}", self.arch.label())
    }

    /// One fact per line, shown on the "This device" page.
    pub fn facts(&self) -> Vec<(String, String)> {
        let mut out = vec![
            ("Operating system".to_string(), self.os_name.clone()),
            ("Processor".to_string(), self.arch.label().to_string()),
        ];
        if !self.also_runs.is_empty() {
            let list: Vec<_> = self.also_runs.iter().map(|a| a.label()).collect();
            out.push(("Can also run".to_string(), list.join(", ")));
        }
        if let Some(l) = &self.linux {
            out.push((
                "C library".to_string(),
                match l.libc {
                    Libc::Gnu => "glibc",
                    Libc::Musl => "musl",
                }
                .to_string(),
            ));
            let mut formats = Vec::new();
            if l.pacman {
                formats.push("pacman packages");
            }
            if l.dpkg {
                formats.push(".deb");
            }
            // (Not on a system that is one image: a package is layered onto it with
            // rpm-ostree and a restart, which Crumpet Market does not offer.)
            if l.rpm && !l.image {
                formats.push(".rpm");
            }
            if l.libc == Libc::Gnu {
                formats.push("AppImage");
            }
            if l.flatpak {
                formats.push("Flatpak");
            }
            if l.ubuntu_touch {
                formats.push("Ubuntu Touch apps");
            }
            if l.snap {
                formats.push("Snap");
            }
            if self.runs_android() {
                formats.push("Android apps");
            }
            formats.push("portable archives");
            out.push(("Installable formats".to_string(), formats.join(", ")));
            if l.family == LinuxFamily::Arch {
                out.push((
                    "AUR".to_string(),
                    match &l.aur_helper {
                        Some(h) => format!("available (via {h})"),
                        None => "available (via makepkg)".to_string(),
                    },
                ));
            }
        }
        out.push((
            "Interface".to_string(),
            match self.form_factor {
                _ if self.handheld => "Handheld",
                FormFactor::Desktop => "Desktop",
                FormFactor::Mobile => "Mobile",
                FormFactor::Tv => "TV",
            }
            .to_string(),
        ));
        out
    }

    /// Could Windows programs be set up here? An ordinary 64-bit Linux with the
    /// usual C library, and Python for the launcher (or the launcher itself). Not a
    /// device with Ubuntu Touch, though its image for PCs has all three: Proton draws
    /// for a desktop's window system, and a phone's has no place for its windows.
    /// [Not tried there: left out, since nothing was seen to work.]
    pub fn could_run_windows(&self) -> bool {
        self.suits_windows() && (on_path("python3") || on_path("umu-run"))
    }

    /// Could they be, once Python is here? A client puts it in then, and calls
    /// [`offer_windows`](Platform::offer_windows) again.
    pub fn needs_python_for_windows(&self) -> bool {
        self.suits_windows() && !self.runs_windows() && !self.could_run_windows()
    }

    fn suits_windows(&self) -> bool {
        self.os == Os::Linux
            && self.arch == Arch::X86_64
            && self.linux.as_ref().is_some_and(|linux| linux.libc == Libc::Gnu && !linux.ubuntu_touch)
    }

    /// Offer Windows programs here from now on, or stop: only where they could run.
    pub fn offer_windows(&mut self, wanted: bool) {
        let can = wanted && self.could_run_windows();
        if let Some(linux) = self.linux.as_mut() {
            linux.windows = can;
        }
    }

    /// Could Android apps be set up here, through Teacake: is this a device for them, can
    /// its engine keep them apart from the person's files, and is Teacake on it, or a
    /// version of it there to fetch? (Where Flatpak is missing, which
    /// their engine needs, each app says so: that can be put right.)
    pub fn could_run_android(&self) -> bool {
        let to_be_had = crate::teacake::release(self.arch).is_some() || on_path("teacake");
        self.could_run_android_with(self.keeps_android_apart(), to_be_had)
    }

    /// Are Android apps kept apart from the person's files here: by Teacake's own engine
    /// or by Droidloom, an Android of its own? (Where only that can, an app that would go to
    /// the other is not offered: see `compat::through_teacake`.)
    fn keeps_android_apart(&self) -> bool {
        self.linux.as_ref().is_some_and(|linux| linux.apart || linux.droidloom)
    }

    fn could_run_android_with(&self, keeps_apart: bool, to_be_had: bool) -> bool {
        self.suits_teacake() && keeps_apart && to_be_had
    }

    /// Why Android apps cannot be offered here, for the person who asked for them. `None`:
    /// they can. (Only the command tells it, in English.)
    pub fn why_no_android(&self) -> Option<&'static str> {
        self.why_no_android_with(self.keeps_android_apart(), self.could_run_android())
    }

    fn why_no_android_with(&self, keeps_apart: bool, could: bool) -> Option<&'static str> {
        const DEVICE: &str = "they need a 64-bit Linux, and not Ubuntu Touch."; // (not shown)
        const OPEN: &str = "they can be kept apart from your files only on Linux 5.19 or newer, with Landlock on."; // (not shown)
        const NONE: &str = "they need Teacake, which is not here, and there is none to fetch for this processor."; // (not shown)
        match (could, self.suits_teacake()) {
            (true, _) => None,
            (_, false) => Some(DEVICE),
            _ => Some(if keeps_apart { NONE } else { OPEN }),
        }
    }

    /// A 64-bit Linux of either kind Teacake is built for. Not a device with Ubuntu Touch,
    /// which has no Flatpak.
    fn suits_teacake(&self) -> bool {
        self.os == Os::Linux
            && matches!(self.arch, Arch::X86_64 | Arch::Aarch64)
            && self.linux.as_ref().is_some_and(|linux| !linux.ubuntu_touch)
    }

    /// Offer Android apps here from now on, or stop: only where they could run. (On
    /// Android itself they are what it runs, and this changes nothing.)
    pub fn offer_android(&mut self, wanted: bool) {
        let can = self.could_run_android();
        self.switch_android(wanted, can);
    }

    fn switch_android(&mut self, wanted: bool, can: bool) {
        let can = wanted && can;
        if let Some(linux) = self.linux.as_mut() {
            linux.android = can;
        }
    }

    /// Are Android apps offered here, on a Linux?
    pub fn runs_android(&self) -> bool {
        self.suits_teacake() && self.linux.as_ref().is_some_and(|linux| linux.android)
    }

    /// What was found out about Google Play on this Linux. (A client asks the installer's
    /// `teacake::google_play_here` at the start, and after setting it up.)
    pub fn know_google_play(&mut self, is: crate::teacake::PlayHere) {
        if let Some(linux) = self.linux.as_mut() {
            linux.google_play = is;
        }
    }

    /// What is known of Google Play on a Linux where Android apps are offered.
    pub fn google_play_here(&self) -> crate::teacake::PlayHere {
        match &self.linux {
            Some(linux) if self.runs_android() => linux.google_play,
            _ => Default::default(),
        }
    }

    /// Why an app that is only on Google Play cannot be had on this Linux. `None`: it can
    /// be, or there is nothing to say of it.
    pub fn why_no_google_play(&self) -> Option<&'static str> {
        self.google_play_here().why_not(self.form_factor == FormFactor::Tv)
    }

    /// Are Google Play's apps offered on this Linux: it is there, or can be set up?
    pub fn offers_google_play(&self) -> bool {
        self.google_play_here() != Default::default() && self.why_no_google_play().is_none()
    }

    /// Are Windows programs offered here?
    pub fn runs_windows(&self) -> bool {
        self.os == Os::Linux && self.arch == Arch::X86_64 && self.linux.as_ref().is_some_and(|linux| linux.windows)
    }

    pub fn can_run(&self, arch: Arch) -> bool {
        arch == self.arch || self.also_runs.contains(&arch)
    }

    /// A named, fully specified platform. See [`PRESETS`].
    pub fn preset(name: &str) -> Option<Platform> {
        let linux = |distro: &str, family, libc| {
            Some(LinuxInfo {
                distro: distro.to_string(),
                family,
                libc,
                dpkg: family == LinuxFamily::Debian,
                rpm: matches!(family, LinuxFamily::Fedora | LinuxFamily::Suse),
                pacman: family == LinuxFamily::Arch,
                flatpak: !matches!(family, LinuxFamily::Alpine),
                snap: false,
                aur_helper: (family == LinuxFamily::Arch).then(|| "paru".to_string()),
                image: false,
                ubuntu_touch: false,
                windows: false,
                android: false,
                droidloom: false,
                google_play: Default::default(),
                apart: true,
                flathub_off: false,
                multilib_off: false,
            })
        };
        let p = |os, arch, also_runs: &[Arch], linux: Option<LinuxInfo>, ff, os_name: &str| Platform {
            os,
            arch,
            also_runs: also_runs.to_vec(),
            os_name: linux.as_ref().map(|l| l.distro.clone()).unwrap_or_else(|| os_name.to_string()),
            linux,
            form_factor: ff,
            handheld: false,
            // A made-up Mac runs a current macOS.
            macos: (os == Os::MacOs).then_some((15, 0)),
            // A made-up Android device says nothing of its version or features,
            // so nothing is held against an app on their account.
            android: (os == Os::Android).then(AndroidDevice::default),
            // A made-up Windows is a desktop one, with the Store, but for the server's.
            windows_store: os == Os::Windows && !os_name.contains("Server"),
            memory: None,
            jan: None,
        };
        use Arch::*;
        use FormFactor::*;
        Some(match name {
            "windows-x64" => p(Os::Windows, X86_64, &[X86], None, Desktop, "Windows 11"),
            "windows-arm64" => p(Os::Windows, Aarch64, &[X86_64, X86], None, Desktop, "Windows 11 on Arm"),
            "windows-server-x64" => p(Os::Windows, X86_64, &[X86], None, Desktop, "Windows Server 2025"), // (not shown)
            "linux-x64-debian" => {
                p(Os::Linux, X86_64, &[], linux("Ubuntu 24.04", LinuxFamily::Debian, Libc::Gnu), Desktop, "")
            }
            "linux-x64-fedora" => {
                p(Os::Linux, X86_64, &[], linux("Fedora Linux 42", LinuxFamily::Fedora, Libc::Gnu), Desktop, "")
            }
            "linux-x64-arch" => {
                p(Os::Linux, X86_64, &[], linux("Arch Linux", LinuxFamily::Arch, Libc::Gnu), Desktop, "")
            }
            "linux-x64-alpine" => {
                p(Os::Linux, X86_64, &[], linux("Alpine Linux", LinuxFamily::Alpine, Libc::Musl), Desktop, "")
            }
            "linux-arm64-debian" => {
                p(Os::Linux, Aarch64, &[], linux("Debian 13", LinuxFamily::Debian, Libc::Gnu), Desktop, "")
            }
            // A phone with Ubuntu Touch.
            "ubuntu-touch" => {
                let mut phone =
                    p(Os::Linux, Aarch64, &[], linux("Ubuntu Touch 24.04", LinuxFamily::Debian, Libc::Gnu), Mobile, "");
                if let Some(linux) = &mut phone.linux {
                    (linux.ubuntu_touch, linux.image) = (true, true);
                    (linux.dpkg, linux.flatpak) = (false, false);
                }
                phone
            }
            "macos-arm64" => p(Os::MacOs, Aarch64, &[X86_64], None, Desktop, "macOS (Apple silicon)"),
            "macos-x64" => p(Os::MacOs, X86_64, &[], None, Desktop, "macOS (Intel)"),
            "android-arm64" => p(Os::Android, Aarch64, &[Arm32], None, Mobile, "Android"),
            "android-arm32" => p(Os::Android, Arm32, &[], None, Mobile, "Android"),
            "android-tv" => p(Os::Android, Aarch64, &[Arm32], None, Tv, "Android TV"),
            // A small computer or set-top box running Linux, used from the sofa.
            "linux-tv" => {
                p(Os::Linux, X86_64, &[], linux("Debian GNU/Linux 12", LinuxFamily::Debian, Libc::Gnu), Tv, "")
            }
            // The same with Fedora: Plasma Bigscreen on Kinoite.
            "linux-tv-fedora" => {
                let about = linux("Fedora Linux 43", LinuxFamily::Fedora, Libc::Gnu); // (not shown)
                let mut tv = p(Os::Linux, X86_64, &[], about, Tv, "");
                if let Some(linux) = &mut tv.linux {
                    linux.image = true;
                }
                tv
            }
            // A Steam Deck in its gaming mode, and on its desktop.
            "steam-deck" | "steam-deck-desktop" => {
                let mut deck = p(Os::Linux, X86_64, &[], linux("SteamOS", LinuxFamily::Arch, Libc::Gnu), Tv, "");
                deck.handheld = true;
                if name == "steam-deck-desktop" {
                    deck.form_factor = Desktop;
                }
                if let Some(linux) = &mut deck.linux {
                    linux.image = true;
                    linux.aur_helper = None;
                }
                deck
            }
            // Crumpet OS, in each of its three editions.
            "crumpet-os-tv" | "crumpet-os-phone" | "crumpet-os-desk" => {
                let form = match name {
                    "crumpet-os-tv" => Tv,
                    "crumpet-os-phone" => Mobile,
                    _ => Desktop,
                };
                let about = linux("Crumpet OS 1", LinuxFamily::CrumpetOs, Libc::Gnu); // (not shown)
                let mut own = p(Os::Linux, X86_64, &[], about, form, "");
                if let Some(linux) = &mut own.linux {
                    linux.image = true;
                }
                own
            }
            "ios" => p(Os::Ios, Aarch64, &[], None, Mobile, "iOS"),
            _ => return None,
        })
    }

    /// Inspect the running system.
    pub fn detect() -> Platform {
        let os = if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "android") {
            Os::Android
        } else if cfg!(target_os = "ios") {
            Os::Ios
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        };
        let arch = detect_arch(os);
        let linux = (os == Os::Linux).then(detect_linux);
        let also_runs = detect_also_runs(os, arch);
        let os_name = match (&linux, os) {
            (Some(l), _) => l.distro.clone(),
            (None, Os::Android) if detect_form_factor(os) == FormFactor::Tv => "Android TV".to_string(),
            (None, _) => os.label().to_string(),
        };
        let macos = (os == Os::MacOs).then(macos_here).flatten();
        let android = (os == Os::Android).then(|| {
            let said = ANDROID_DEVICE.lock().unwrap().clone();
            AndroidDevice {
                sdk: android::prop("ro.build.version.sdk").and_then(|sdk| sdk.trim().parse().ok()),
                features: said.as_ref().map(|(features, _)| features.clone()),
                play: said.map(|(_, play)| play),
            }
        });
        let windows_store = os == Os::Windows && crate::source::msstore::store_here();
        Platform {
            os,
            arch,
            also_runs,
            linux,
            form_factor: detect_form_factor(os),
            handheld: crate::handheld::Machine::here().is_handheld(),
            os_name,
            macos,
            android,
            windows_store,
            memory: crate::memory::Memory::here(os),
            jan: crate::jan::Jan::here(&crate::dirs::Dirs::for_current_user()),
        }
    }
}

fn arch_from_name(name: &str) -> Option<Arch> {
    Some(match name.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => Arch::X86_64,
        "aarch64" | "arm64" | "arm64-v8a" => Arch::Aarch64,
        "x86" | "i386" | "i586" | "i686" => Arch::X86,
        "arm" | "armv7" | "armeabi-v7a" | "armeabi" => Arch::Arm32,
        "riscv64" => Arch::Riscv64,
        _ => return None,
    })
}

fn detect_arch(os: Os) -> Arch {
    // The architecture this binary was compiled for. Usually that is the machine's
    // architecture, but a 32-bit or emulated build can run on a 64-bit host, so each OS
    // gets a chance to correct it.
    let built = arch_from_name(std::env::consts::ARCH).unwrap_or(Arch::X86_64);
    match os {
        Os::Windows => {
            // PROCESSOR_ARCHITEW6432 is set for a 32-bit process on 64-bit Windows.
            // (An x64 process emulated on Arm sees AMD64 in both; the precise answer
            // needs IsWow64Process2, see docs/DESIGN.md.)
            let native =
                std::env::var("PROCESSOR_ARCHITEW6432").or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE")).ok();
            native.as_deref().and_then(arch_from_name).unwrap_or(built)
        }
        Os::Android => android::abis().first().copied().unwrap_or(built),
        _ => built,
    }
}

fn detect_also_runs(os: Os, arch: Arch) -> Vec<Arch> {
    match (os, arch) {
        // Windows on Arm emulates x86; x64 only from Windows 11 (build 21277). Where
        // the build cannot be read, it is taken to be a current one.
        // 64-bit Windows runs 32-bit programs via WoW64.
        (Os::Windows, Arch::Aarch64) => match windows_build_here().is_some_and(|build| build < 21277) {
            true => vec![Arch::X86],
            false => vec![Arch::X86_64, Arch::X86],
        },
        (Os::Windows, Arch::X86_64) => vec![Arch::X86],
        // Rosetta 2.
        (Os::MacOs, Arch::Aarch64) => vec![Arch::X86_64],
        // The device tells us exactly which ABIs it accepts.
        (Os::Android, _) => android::abis().into_iter().filter(|a| *a != arch).collect(),
        // Linux multilib is rarely set up; 32-bit is offered only when the loader exists.
        (Os::Linux, Arch::X86_64) if Path::new("/lib/ld-linux.so.2").exists() => vec![Arch::X86],
        _ => vec![],
    }
}

/// What Android itself said of the device, where the client asked it (its Java side:
/// a leanback or television feature, or a television UI mode): 0 not asked, 1 a TV,
/// 2 not one. See [`android_says_tv`].
static ANDROID_TV: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The client asked Android whether this is a TV (PackageManager's
/// `android.software.leanback` or `android.hardware.type.television`, or
/// UiModeManager's television mode), and says so before the platform is detected.
/// Google TV and Android TV images need not carry "tv" in `ro.build.characteristics`,
/// which is all that was looked at, so a TV got the phone's layout.
pub fn android_says_tv(tv: bool) {
    ANDROID_TV.store(if tv { 1 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
}

/// What Android itself said of the device, where the client asked it (its Java side):
/// its features, and whether Google Play is there. See [`android_says_device`].
static ANDROID_DEVICE: std::sync::Mutex<Option<(Vec<String>, bool)>> = std::sync::Mutex::new(None);

/// The client asked Android for the device's features
/// (`PackageManager.getSystemAvailableFeatures()`) and whether Google Play
/// (`com.android.vending`) is installed and switched on, and says so before the
/// platform is detected. A plain Android with no Google Play was offered Google Play's
/// apps, which opened Google Play's website, where nothing installs.
pub fn android_says_device(features: Vec<String>, play: bool) {
    *ANDROID_DEVICE.lock().unwrap() = Some((features, play));
}

/// A Linux phone: its desktop is a phone's (Plasma Mobile says `PLASMA_PLATFORM=phone:…`,
/// Phosh names itself in `XDG_CURRENT_DESKTOP`, or is seen running), or the machine
/// says it is a handset (`CHASSIS=handset` in `/etc/machine-info`, as postmarketOS
/// writes it on a phone).
/// [Plasma Mobile's word read on postmarketOS v26.06. There, with Phosh started by
/// greetd, no app is told of a desktop at all: `/usr/libexec/phosh` runs, and that is
/// the only sign. The handset's word as it is documented.]
fn phone_session(env: &dyn Fn(&str) -> Option<String>, machine_info: &str, running: &[String]) -> bool {
    let plasma = env("PLASMA_PLATFORM").is_some_and(|platform| platform.starts_with("phone"));
    let phosh = env("XDG_CURRENT_DESKTOP")
        .is_some_and(|desktop| desktop.split(':').any(|d| d.eq_ignore_ascii_case("phosh")))
        || running
            .iter()
            .any(|line| line.split_whitespace().next().and_then(|program| program.rsplit('/').next()) == Some("phosh"));
    let handset = machine_info.lines().any(|line| {
        line.strip_prefix("CHASSIS=").is_some_and(|chassis| chassis.trim_matches('"') == "handset")
        // (not shown)
    });
    plasma || phosh || handset
}

fn detect_form_factor(os: Os) -> FormFactor {
    match os {
        Os::Android => {
            match ANDROID_TV.load(std::sync::atomic::Ordering::SeqCst) {
                1 => return FormFactor::Tv,
                2 => return FormFactor::Mobile,
                _ => {}
            }
            // Not asked: Android TV / Fire TV images that carry "tv" in
            // ro.build.characteristics (this property needs no Java).
            let ch = android::prop("ro.build.characteristics").unwrap_or_default();
            if ch.split(',').any(|c| c.trim() == "tv") {
                FormFactor::Tv
            } else {
                FormFactor::Mobile
            }
        }
        Os::Ios => FormFactor::Mobile,
        _ => {
            let env = |name: &str| std::env::var(name).ok();
            let machine = std::fs::read_to_string("/etc/machine-info").unwrap_or_default();
            let running = running_commands();
            match couch_session(&env, &running) {
                Some(_) => FormFactor::Tv,
                None if phone_session(&env, &machine, &running) || ubuntu_touch(&os_release()) => FormFactor::Mobile,
                None => FormFactor::Desktop,
            }
        }
    }
}

/// The command lines of running programs (Linux only; empty elsewhere).
fn running_commands() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return vec![] };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|e| std::fs::read(e.path().join("cmdline")).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).replace('\0', " "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// Is this a KDE Plasma desktop? It brings a keyring of its own (KWallet), which is the
/// one to offer first there.
pub fn plasma_session(env: &dyn Fn(&str) -> Option<String>) -> bool {
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|name| env(name))
        .any(|session| session.to_lowercase().split([':', ';', ' ']).any(|part| part == "kde" || part == "plasma"))
}

/// Is this desktop system set up to be used from the sofa? Returns what gave it away.
///
/// A TV is not something a computer reports, so this looks for the sessions people run
/// on one: Plasma Bigscreen, Steam's big-screen session (gamescope), Kodi. An ordinary
/// desktop shown on a television is not detected; Settings has a switch for that.
pub fn couch_session(env: &dyn Fn(&str) -> Option<String>, commands: &[String]) -> Option<&'static str> {
    let session: String = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .iter()
        .filter_map(|name| env(name))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let set = |name: &str| env(name).is_some_and(|v| !v.is_empty() && v != "0");
    let running = |what: &str| commands.iter().any(|c| c.to_lowercase().contains(what));
    if session.contains("bigscreen") || running("plasma.bigscreen") || running("plasma-bigscreen") {
        Some("Plasma Bigscreen")
    } else if session.contains("gamescope") || set("GAMESCOPE_WAYLAND_DISPLAY") || set("SteamTenfoot") {
        Some("Steam's big-screen mode")
    } else if session.contains("kodi") {
        Some("Kodi")
    } else {
        None
    }
}

/// A game controller is plugged in or paired: a hint, not proof, that this is a TV.
pub fn controller_attached() -> bool {
    // The system lists drawing tablets, some mice and virtual pointers as
    // "joysticks" too: only one with a controller's buttons counts.
    cfg!(target_os = "linux")
        && (0..4).any(|n| {
            std::fs::read_to_string(format!("/sys/class/input/js{n}/device/capabilities/key")) // (not shown)
                .is_ok_and(|keys| has_controller_buttons(&keys))
        })
}

/// The system asks for less motion: GNOME's or KDE's animations are off, GTK's own
/// setting says so, or macOS's "Reduce motion" is on. Asked once, as Crumpet Market starts.
/// [Windows and Android are not asked yet. The macOS form is written from Apple's
/// documentation, not tried on a Mac.]
pub fn system_reduces_motion() -> bool {
    let said = |program: &str, args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(program).args(args).stderr(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    if cfg!(target_os = "macos") {
        return said("defaults", &["read", "com.apple.universalaccess", "reduceMotion"]).as_deref() == Some("1");
    }
    if !cfg!(target_os = "linux") {
        return false;
    }
    let gnome = said("gsettings", &["get", "org.gnome.desktop.interface", "enable-animations"]); // (not shown)
    if gnome.as_deref() == Some("false") {
        return true;
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")));
    config.is_some_and(|config| {
        ["kdeglobals", "gtk-3.0/settings.ini", "gtk-4.0/settings.ini"]
            .iter()
            .any(|file| std::fs::read_to_string(config.join(file)).is_ok_and(|text| animations_off_in(&text)))
    })
}

/// Whether a desktop's settings file turns animations off: KDE's `kdeglobals`
/// (`AnimationDurationFactor=0` under `[KDE]`) or GTK's `settings.ini`
/// (`gtk-enable-animations=false` under `[Settings]`).
pub fn animations_off_in(text: &str) -> bool {
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = name;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let off = match (section, key.trim()) {
            ("KDE", "AnimationDurationFactor") => value.trim().parse::<f64>().is_ok_and(|factor| factor == 0.0),
            ("Settings", "gtk-enable-animations") => matches!(value.trim(), "0" | "false"),
            _ => false,
        };
        if off {
            return true;
        }
    }
    false
}

/// The macOS this Mac runs, as `sw_vers` says it. [Not run on a Mac: written from
/// Apple's documentation of `sw_vers`.]
fn macos_here() -> Option<(u32, u32)> {
    let out = std::process::Command::new("sw_vers").arg("-productVersion").output().ok()?;
    macos_version(&String::from_utf8_lossy(&out.stdout))
}

/// Have a program of the system's run without a window of its own. On Windows one made
/// for the console (`reg`, `cmd`, `powershell`) otherwise opens a black window over a
/// client that has none: `reg.exe` did as Crumpet Market started. Nothing elsewhere.
pub fn no_window(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The build of Windows this is, as `ver` says it. [Not run on Windows on Arm.]
fn windows_build_here() -> Option<u32> {
    if !cfg!(windows) {
        return None;
    }
    let out = no_window(std::process::Command::new("cmd").args(["/C", "ver"])).output().ok()?;
    windows_build(&String::from_utf8_lossy(&out.stdout))
}

/// Is this a Windows computer with an Arm processor? A program made for other processors
/// is told that it runs on one of those (see `detect_arch`), but what Windows itself was
/// installed for stands in the registry, the same to every program. Asked once.
/// <https://learn.microsoft.com/en-us/windows/win32/winprog64/wow64-implementation-details>
/// [Not run on Windows on Arm.]
pub fn windows_on_arm(platform: &Platform) -> bool {
    static SAID: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if platform.os != Os::Windows {
        return false;
    }
    platform.arch == Arch::Aarch64
        || cfg!(windows)
            && *SAID.get_or_init(|| {
                let key = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"; // (not shown)
                let mut ask = std::process::Command::new("reg");
                let out = no_window(ask.args(["query", key, "/v", "PROCESSOR_ARCHITECTURE"])).output(); // (not shown)
                out.is_ok_and(|out| registry_says_arm(&String::from_utf8_lossy(&out.stdout)))
            })
}

/// `    PROCESSOR_ARCHITECTURE    REG_SZ    ARM64`
fn registry_says_arm(text: &str) -> bool {
    text.lines().filter(|line| line.contains("REG_SZ")).any(|line| line.trim_end().ends_with("ARM64"))
    // (not shown)
}

/// "Microsoft Windows [Version 10.0.22631.4460]" -> 22631.
pub fn windows_build(text: &str) -> Option<u32> {
    let version = text.split("Version ").nth(1)?.trim_end().trim_end_matches(']');
    version.split('.').nth(2)?.parse().ok()
}

/// "15.1", "14.6.1", "26.0" as (major, minor).
pub fn macos_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().map(|m| m.parse().unwrap_or(0)).unwrap_or(0);
    Some((major, minor))
}

/// Does a device's list of keys (as `/sys/class/input/*/device/capabilities/key`
/// gives it: words in hexadecimal, the highest first) hold any of a joystick's or a
/// gamepad's buttons? Those are numbered 0x120 to 0x13f; a mouse's sit just below.
pub fn has_controller_buttons(keys: &str) -> bool {
    let bits = usize::BITS as usize;
    let words: Vec<u64> = keys.split_whitespace().rev().filter_map(|word| u64::from_str_radix(word, 16).ok()).collect();
    (0x120..=0x13f_usize).any(|button| words.get(button / bits).is_some_and(|word| word >> (button % bits) & 1 == 1))
}

/// What the system says about itself.
pub(crate) fn os_release() -> String {
    std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default()
}

/// Is this Ubuntu Touch, going by its `os-release`? Everything else there reads as the
/// Ubuntu it is built from. [Seen on 24.04-2.x.]
pub fn ubuntu_touch(os_release: &str) -> bool {
    os_release.lines().any(|line| {
        line.trim().strip_prefix("VARIANT_ID=").is_some_and(|v| v.trim_matches(['"', '\'']) == "touch")
        // (not shown)
    })
}

/// Parse the contents of `/etc/os-release` into (pretty name, family).
pub fn parse_os_release(text: &str) -> (String, LinuxFamily) {
    let mut id = String::new();
    let mut like = String::new();
    let mut pretty = String::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"').trim_matches('\'');
        match k.trim() {
            "ID" => id = v.to_lowercase(),
            "ID_LIKE" => like = v.to_lowercase(),
            "PRETTY_NAME" => pretty = v.to_string(),
            _ => {}
        }
    }
    let ids: Vec<&str> = std::iter::once(id.as_str()).chain(like.split_whitespace()).collect();
    let has = |names: &[&str]| ids.iter().any(|i| names.contains(i));
    // (Before Arch, which it says it is like.)
    let family = if id == "crumpetos" {
        LinuxFamily::CrumpetOs
    } else if has(&["arch", "archlinux"]) {
        LinuxFamily::Arch
    } else if has(&["debian", "ubuntu"]) {
        LinuxFamily::Debian
    } else if has(&["fedora", "rhel", "centos"]) {
        LinuxFamily::Fedora
    } else if has(&["suse", "opensuse"]) || id.starts_with("opensuse") {
        LinuxFamily::Suse
    } else if has(&["alpine"]) {
        LinuxFamily::Alpine
    } else {
        LinuxFamily::Other
    };
    if pretty.is_empty() {
        pretty = if id.is_empty() { "Linux".to_string() } else { id };
    }
    (pretty, family)
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

/// Which package managers this is a system of: dpkg's (Debian's), rpm's, pacman's. By
/// the distribution first, for one it is known to be of: another's tools can be
/// installed on it (dpkg on Fedora, to look into packages; a game called `pacman` on
/// Debian) and install nothing there. Only an unknown one goes by the tools it has.
fn package_managers(family: LinuxFamily, has: &dyn Fn(&str) -> bool) -> (bool, bool, bool) {
    match family {
        LinuxFamily::Debian => (has("dpkg"), false, false),
        LinuxFamily::Fedora | LinuxFamily::Suse => (false, has("rpm"), false),
        LinuxFamily::Arch => (false, false, has("pacman")),
        // (Crumpet OS has pacman in its image, which came with the packages it is built
        // from. It has nothing it could change there. Alpine's own is apk.)
        LinuxFamily::Alpine | LinuxFamily::CrumpetOs => (false, false, false),
        LinuxFamily::Other => (has("dpkg"), has("rpm") && !has("dpkg"), has("pacman")),
    }
}

fn detect_linux() -> LinuxInfo {
    let text = os_release();
    let (mut distro, family) = parse_os_release(&text);
    let ubuntu_touch = ubuntu_touch(&text);
    if ubuntu_touch {
        // (It calls itself by the name of the Ubuntu it is built from.)
        distro = distro.replacen("Ubuntu", "Ubuntu Touch", 1);
    }
    // A musl system has musl's loader and no glibc one.
    let has_musl_loader = std::fs::read_dir("/lib")
        .map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("ld-musl-")))
        .unwrap_or(false);
    let has_glibc_loader = ["/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1", "/lib/ld-linux-armhf.so.3"]
        .iter()
        .any(|p| Path::new(p).exists());
    // (Alpine and postmarketOS are musl even where gcompat has put a glibc loader's
    // name beside musl's: that runs some glibc programs, not all.)
    let alpine = family == LinuxFamily::Alpine;
    let libc = if has_musl_loader && (alpine || !has_glibc_loader) { Libc::Musl } else { Libc::Gnu };
    let own = family == LinuxFamily::CrumpetOs;
    let (dpkg, rpm, pacman) = package_managers(family, &on_path);
    LinuxInfo {
        distro,
        family,
        libc,
        dpkg: dpkg && !ubuntu_touch,
        rpm,
        pacman,
        flatpak: on_path("flatpak"),
        // (Ubuntu Touch comes with snapd, but not with `pkexec`, which snaps are set up
        // through here, and snapd refuses a program that asks for itself.)
        snap: on_path("snap") && !ubuntu_touch,
        aur_helper: ["paru", "yay", "pikaur", "aura"].iter().find(|h| on_path(h)).map(|h| h.to_string()),
        image: own || Path::new("/run/ostree-booted").exists() || on_path("steamos-update") || ubuntu_touch,
        ubuntu_touch,
        // Off until the settings say otherwise; see `Platform::offer_windows`.
        windows: false,
        // The same; see `Platform::offer_android`.
        android: false,
        // (`adb` is what Teacake removes an app from it with.)
        droidloom: on_path("droidloomctl") && on_path("adb"),
        google_play: Default::default(),
        apart: crate::teacake::keeps_apart(),
        flathub_off: {
            let mut roots = vec![std::path::PathBuf::from("/var/lib/flatpak")];
            if let Some(home) = std::env::var_os("HOME") {
                roots.push(std::path::PathBuf::from(home).join(".local/share/flatpak"));
            }
            crate::source::flathub::Flathub::turned_off(&roots)
        },
        multilib_off: pacman
            && crate::source::system::multilib_off(&std::fs::read_to_string("/etc/pacman.conf").unwrap_or_default()),
    }
}

mod android {
    use super::Arch;

    #[cfg(target_os = "android")]
    pub fn prop(name: &str) -> Option<String> {
        use std::ffi::{CStr, CString};
        let name = CString::new(name).ok()?;
        let mut buf = [0u8; 92]; // PROP_VALUE_MAX
                                 // SAFETY: buf is PROP_VALUE_MAX bytes, as __system_property_get requires.
        let len = unsafe { libc::__system_property_get(name.as_ptr(), buf.as_mut_ptr().cast()) };
        if len <= 0 {
            return None;
        }
        CStr::from_bytes_until_nul(&buf).ok().map(|s| s.to_string_lossy().into_owned())
    }

    #[cfg(not(target_os = "android"))]
    pub fn prop(_name: &str) -> Option<String> {
        None
    }

    /// ABIs the device accepts, most preferred first (same list as `Build.SUPPORTED_ABIS`).
    pub fn abis() -> Vec<Arch> {
        prop("ro.product.cpu.abilist")
            .unwrap_or_default()
            .split(',')
            .filter_map(|abi| super::arch_from_name(abi.trim()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_windows_computer_with_an_arm_processor_is_known_by_what_its_registry_says() {
        let said = |value: &str| {
            format!("\r\nHKEY_LOCAL_MACHINE\\SYSTEM\r\n    PROCESSOR_ARCHITECTURE    REG_SZ    {value}\r\n\r\n")
        };
        assert!(registry_says_arm(&said("ARM64")));
        assert!(!registry_says_arm(&said("AMD64")) && !registry_says_arm(""));
        assert!(windows_on_arm(&Platform::preset("windows-arm64").unwrap()));
        assert!(!windows_on_arm(&Platform::preset("linux-arm64-debian").unwrap()));
    }

    #[test]
    fn a_linux_phone_is_told_by_its_desktop_or_its_chassis() {
        let with = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        };
        assert!(phone_session(&with(&[("PLASMA_PLATFORM", "phone:handset")]), "", &[]));
        assert!(phone_session(&with(&[("XDG_CURRENT_DESKTOP", "Phosh:GNOME")]), "", &[]));
        assert!(phone_session(&with(&[]), "PRETTY_HOSTNAME=\"Pixel 3a\"\nCHASSIS=\"handset\"\n", &[]));
        assert!(!phone_session(&with(&[("XDG_CURRENT_DESKTOP", "KDE")]), "CHASSIS=\"vm\"\n", &[]));
        assert!(!phone_session(&with(&[("PLASMA_PLATFORM", "desktop")]), "", &[]));
        let running = |line: &str| [line.to_string()];
        assert!(phone_session(&with(&[]), "CHASSIS=\"vm\"\n", &running("/usr/libexec/phosh --unlocked")));
        assert!(!phone_session(&with(&[]), "", &running("/usr/bin/phosh-osk-stevia --allow-replacement")));
        assert!(!phone_session(&with(&[]), "", &running("vi /usr/libexec/phosh")));
    }

    #[test]
    fn ubuntu_touch_is_a_phone_without_debians_packages() {
        let about =
            "PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\nNAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\nVARIANT_ID=touch\n";
        assert!(ubuntu_touch(about) && ubuntu_touch("VARIANT_ID=\"touch\""));
        assert!(!ubuntu_touch("NAME=\"Ubuntu\"\nID=ubuntu\n") && !ubuntu_touch("VARIANT_ID=touchpad"));
        let phone = Platform::preset("ubuntu-touch").unwrap();
        assert_eq!(phone.friendly(), "This phone");
        let formats = phone.facts().into_iter().find(|(name, _)| name == "Installable formats").unwrap().1;
        assert!(!formats.contains(".deb") && !formats.contains("Flatpak"), "{formats}");
        // The image for PCs has what Windows programs need elsewhere.
        let mut pc = Platform::preset("linux-x64-debian").unwrap();
        pc.linux.as_mut().unwrap().ubuntu_touch = true;
        assert!(!pc.could_run_windows());
    }

    #[test]
    fn android_apps_are_offered_on_a_64_bit_linux_only_once_asked_for() {
        // (As if Teacake were there: whether it is depends on who runs this.)
        let asked = |preset: &str| {
            let mut device = Platform::preset(preset).unwrap();
            assert!(!device.runs_android(), "{preset}: off as it comes");
            let can = device.could_run_android_with(true, true);
            for (wanted, can) in [(false, can), (true, false), (true, can)] {
                device.switch_android(wanted, can);
                assert_eq!(device.runs_android(), wanted && can, "{preset}");
            }
            assert!(!device.could_run_android_with(false, true), "the apps would not be kept apart");
            let why = |keeps_apart, could| device.why_no_android_with(keeps_apart, could).unwrap_or_default();
            assert_eq!(why(true, true), "");
            assert!(why(false, false).contains(if can { "Landlock" } else { "64-bit Linux" }));
            assert!(why(true, false).contains(if can { "Teacake" } else { "64-bit Linux" }));
            assert!(!device.could_run_android_with(true, false), "Teacake is not to be had");
            // Droidloom needs no Landlock.
            for (droidloom, apart, kept) in [(false, false, false), (true, false, true), (false, true, true)] {
                if let Some(linux) = device.linux.as_mut() {
                    (linux.droidloom, linux.apart) = (droidloom, apart);
                    assert_eq!(device.keeps_android_apart(), kept);
                }
            }
            device
        };
        for preset in ["linux-x64-arch", "linux-x64-alpine", "linux-arm64-debian"] {
            let mut device = asked(preset);
            assert!(device.runs_android(), "{preset}");
            device.offer_android(false);
            assert!(!device.runs_android(), "{preset}: switched off again");
        }
        for preset in ["windows-x64", "android-arm64", "ubuntu-touch"] {
            assert!(!asked(preset).runs_android(), "{preset}");
            let mut wanted = Platform::preset(preset).unwrap();
            wanted.offer_android(true);
            assert!(!wanted.runs_android() && !wanted.could_run_android(), "{preset}");
        }
    }

    use super::*;

    #[test]
    fn a_windows_build_is_read_as_ver_writes_it() {
        assert_eq!(windows_build("\r\nMicrosoft Windows [Version 10.0.22631.4460]\r\n"), Some(22631));
        assert_eq!(windows_build("Microsoft Windows [Version 10.0.19045.5131]"), Some(19045));
        assert_eq!(windows_build("nothing"), None);
    }

    #[test]
    fn a_macs_version_is_read_as_sw_vers_writes_it() {
        assert_eq!(macos_version("15.1\n"), Some((15, 1)));
        assert_eq!(macos_version("14.6.1"), Some((14, 6)));
        assert_eq!(macos_version("26"), Some((26, 0)));
        assert_eq!(macos_version(""), None);
    }

    #[test]
    fn a_desktop_that_turns_animations_off_is_heard() {
        assert!(animations_off_in("[General]\nfoo=1\n[KDE]\nAnimationDurationFactor=0\n"));
        assert!(!animations_off_in("[KDE]\nAnimationDurationFactor=0.5\n"));
        assert!(animations_off_in("[Settings]\ngtk-enable-animations = false\n"));
        assert!(animations_off_in("[Settings]\ngtk-enable-animations=0"));
        assert!(!animations_off_in("[Settings]\ngtk-enable-animations=true\n"));
        // The same key in another section is something else.
        assert!(!animations_off_in("[Other]\nAnimationDurationFactor=0\n"));
    }

    #[test]
    fn only_a_device_with_a_controllers_buttons_is_a_controller() {
        // A virtual pointer that the system also lists as a joystick (seen on a
        // virtual machine): it has a mouse's buttons and nothing else.
        assert!(!has_controller_buttons("1f0000 0 0 0 0"));
        // A gamepad: its A button (0x130) and the ones after it.
        if usize::BITS == 64 {
            assert!(has_controller_buttons("7cdb000000000000 0 0 0 0"));
            assert!(has_controller_buttons("100000000 0 0 0 0"), "a joystick's trigger alone");
        }
        assert!(!has_controller_buttons("") && !has_controller_buttons("not hex"));
    }

    #[test]
    fn os_release_families() {
        let (name, fam) =
            parse_os_release("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n");
        assert_eq!(name, "Ubuntu 24.04.1 LTS");
        assert_eq!(fam, LinuxFamily::Debian);
        assert_eq!(parse_os_release("ID=endeavouros\nID_LIKE=arch\n").1, LinuxFamily::Arch);
        assert_eq!(parse_os_release("ID=manjaro\nID_LIKE=arch\n").1, LinuxFamily::Arch);
        assert_eq!(parse_os_release("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n").1, LinuxFamily::Suse);
        assert_eq!(parse_os_release("ID=rocky\nID_LIKE=\"rhel centos fedora\"\n").1, LinuxFamily::Fedora);
        assert_eq!(parse_os_release("ID=alpine\n").1, LinuxFamily::Alpine);
        assert_eq!(parse_os_release("ID=nixos\n").1, LinuxFamily::Other);
        assert_eq!(
            parse_os_release("PRETTY_NAME=\"Crumpet OS 2\"\nID=crumpetos\nID_LIKE=arch\n"),
            ("Crumpet OS 2".to_string(), LinuxFamily::CrumpetOs)
        );
    }

    #[test]
    fn another_distributions_tools_do_not_make_it_that_distribution() {
        let everything = |_: &str| true;
        assert_eq!(package_managers(LinuxFamily::Debian, &everything), (true, false, false));
        assert_eq!(package_managers(LinuxFamily::Fedora, &everything), (false, true, false));
        assert_eq!(package_managers(LinuxFamily::Suse, &everything), (false, true, false));
        assert_eq!(package_managers(LinuxFamily::Arch, &everything), (false, false, true));
        assert_eq!(package_managers(LinuxFamily::CrumpetOs, &everything), (false, false, false));
        // One of no known family: by what it has.
        assert_eq!(package_managers(LinuxFamily::Other, &|tool| tool == "rpm"), (false, true, false));
        assert_eq!(package_managers(LinuxFamily::Other, &|tool| tool != "pacman"), (true, false, false));
    }

    #[test]
    fn all_presets_exist() {
        for name in PRESETS {
            assert!(Platform::preset(name).is_some(), "{name}");
        }
        assert!(Platform::preset("amiga").is_none());
    }

    #[test]
    fn sofa_sessions_are_recognised_and_ordinary_desktops_are_not() {
        let with = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        };
        let none: &[String] = &[];
        assert_eq!(couch_session(&with(&[("XDG_CURRENT_DESKTOP", "KDE:Bigscreen")]), none), Some("Plasma Bigscreen"));
        assert_eq!(
            couch_session(&with(&[("DESKTOP_SESSION", "plasma-bigscreen-wayland")]), none),
            Some("Plasma Bigscreen")
        );
        assert_eq!(
            couch_session(&with(&[("XDG_CURRENT_DESKTOP", "gamescope")]), none),
            Some("Steam's big-screen mode")
        );
        assert_eq!(couch_session(&with(&[("SteamTenfoot", "1")]), none), Some("Steam's big-screen mode"));
        assert_eq!(couch_session(&with(&[("XDG_SESSION_DESKTOP", "kodi")]), none), Some("Kodi"));
        // Bigscreen reporting itself as plain KDE is still found by its running shell.
        let shell = ["/usr/bin/plasmashell -p org.kde.plasma.bigscreen".to_string()];
        assert_eq!(couch_session(&with(&[("XDG_CURRENT_DESKTOP", "KDE")]), &shell), Some("Plasma Bigscreen"));
        // Ordinary desktops, and switches that are present but off.
        assert_eq!(
            couch_session(&with(&[("XDG_CURRENT_DESKTOP", "KDE")]), &["/usr/bin/plasmashell".to_string()]),
            None
        );
        assert_eq!(couch_session(&with(&[("XDG_CURRENT_DESKTOP", "GNOME"), ("SteamTenfoot", "0")]), none), None);
        assert_eq!(couch_session(&with(&[]), none), None);
    }

    #[test]
    fn a_linux_phone_is_called_a_phone() {
        let mut phone = Platform::preset("linux-arm64-debian").unwrap();
        assert_eq!(phone.friendly(), "This Linux computer");
        phone.form_factor = FormFactor::Mobile;
        assert_eq!(phone.friendly(), "This phone");
    }

    #[test]
    fn an_image_system_does_not_say_it_installs_rpm_files() {
        let formats = |p: &Platform| p.facts().into_iter().find(|(name, _)| name == "Installable formats").unwrap().1;
        let mut fedora = Platform::preset("linux-x64-fedora").unwrap();
        assert!(formats(&fedora).contains(".rpm"));
        fedora.linux.as_mut().unwrap().image = true;
        assert!(!formats(&fedora).contains(".rpm"), "{}", formats(&fedora));
    }

    #[test]
    fn crumpet_os_offers_nothing_that_needs_pacman() {
        for name in ["crumpet-os-tv", "crumpet-os-phone", "crumpet-os-desk"] {
            let facts = Platform::preset(name).unwrap().facts();
            let formats = &facts.iter().find(|(name, _)| name == "Installable formats").unwrap().1;
            assert_eq!(formats, "AppImage, Flatpak, portable archives");
            assert!(facts.iter().all(|(name, _)| name != "AUR"));
        }
    }

    #[test]
    fn detect_does_not_panic() {
        let p = Platform::detect();
        assert!(!p.title().is_empty());
        assert!(!p.facts().is_empty());
    }
}
