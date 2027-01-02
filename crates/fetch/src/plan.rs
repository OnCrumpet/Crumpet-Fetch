//! What would be done with a file on this device, decided before anything is fetched:
//! open it, place it, hand it to a package manager, build it, and with which words.
//! Finding needs this to say what a button will do; installing (`install`) carries the
//! plan out.

use crate::asset::{AssetInfo, Format};
use crate::model::Asset;
use crate::platform::{LinuxFamily, Os, Platform};
use crate::teacake::PlayHere;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Open the downloaded file with the system's handler (installer, package manager UI).
    OpenFile,
    /// Make executable and move to the per-user applications folder.
    PlaceAppImage,
    /// Unpack an archive (or take a bare program) into a folder of its own in the
    /// per-user applications folder, and put the program in it among the person's apps.
    PlaceArchive,
    /// Put a font's files among the person's own fonts, where every app finds them.
    PlaceFont,
    /// Fetch a newer version of an app that is on this Mac, check its maker's signature,
    /// and put it in place of the one that is there.
    UpdateMacApp,
    /// The same with a version that its maker wants the person to choose: never done with
    /// nobody there.
    UpgradeMacApp,
    /// Nothing to run: show the file in the downloads folder.
    Reveal,
    /// Ask Android's package installer to install the APK.
    AndroidInstaller,
    /// Nothing is downloaded by the store; the person runs this command. Only a last
    /// resort now: when there is no way to run it for them.
    ShowCommand,
    /// The store runs the plan's command itself. One that starts with `sudo` is run
    /// through the desktop's own password prompt instead.
    RunCommand,
    /// The store builds a package from the AUR and installs it, step by step, with
    /// nothing to answer on the way but the system's password (see `aur`).
    BuildFromAur,
    /// Put a website in the app list, to open in Crumpet Browser.
    WebApp,
    /// Have Flatpak install the app from Flathub.
    Flatpak,
    /// Hand a downloaded `.click` package to Ubuntu Touch's own installing service.
    Click,
    /// Have Flatpak install a downloaded `.flatpak` bundle.
    FlatpakBundle,
    /// Hand over to another store's own app (Steam, the Mac App Store), which does
    /// the installing. Nothing is downloaded by this store.
    OpenStore,
    /// Set a Windows installer up to run on Linux through Proton (see `winrun`).
    WindowsApp,
    /// Set an Android app up to run on Linux through Teacake (see `teacake`).
    AndroidApp,
    /// Open an app's page in Google Play, in the Android on this Linux, and wait for the
    /// person to install it there (see the installer's `teacake`).
    GooglePlay,
    /// Set Google Play up on this Linux first. Only ever after the person was told what
    /// comes and said yes, so a client asks for it by itself: no install carries it out.
    SetUpGooglePlay,
    /// Hand a torrent's link to a torrent client, which does the downloading.
    Torrent,
    /// Fetch a game's installer from GOG with the person's sign-in, and set it up
    /// (see `gog`).
    GogGame,
    /// Have Legendary download a game the person owns at Epic.
    EpicGame,
    /// Fetch a game's files from itch.io with the person's sign-in, and put them in a
    /// folder of their own (see `itch`).
    ItchGame,
    /// Open the launcher of the game's maker on it, which installs and runs it.
    OpenLauncher,
    /// Put a community add-on into the game it is for. Which files go where is said by
    /// `Catalog::add_on_package`, not by this plan: nothing else carries it out.
    AddOn,
    /// Hand an add-on to the app it is for, which puts it in. What to hand over is said by
    /// `Catalog::extension`, not by this plan: nothing else carries it out.
    Extension,
    /// Set an app for a home server up to run by itself, on this computer or another (see
    /// `servers`).
    ServerApp,
    /// Hand a downloaded package file (`.deb`, `.rpm`, pacman's) to the system's own
    /// package manager, which installs it with what it needs, through the password
    /// prompt. From then on it is that manager's package: see [`PackageTool`].
    SystemPackage,
    /// Run a downloaded installer with no questions asked (`/S`): Crumpet Market's own
    /// on Windows, over the copy that installer put in place, which moves the running
    /// program aside, puts the new one there and starts it (see the store's
    /// `packaging/windows/installer.nsi`). Chosen by the store for its own update only.
    RunSilently,
    /// Put a downloaded AI model where the app that runs it keeps its own (see
    /// `install::model`).
    AiModel,
    /// Fetch a whole operating system that goes beside this one. Installing it is asked for
    /// by itself once it is here, with the person there to choose (see the installer's
    /// `new_system`): nothing of it is done by an install.
    NewSystem,
}

/// Which package manager installs a package file here, as the plan's command names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageTool {
    /// Debian, Ubuntu and what is built on them: `apt-get`, which brings what the
    /// package depends on (`dpkg -i` would not).
    Apt,
    /// Fedora and its relatives.
    Dnf,
    /// openSUSE.
    Zypper,
    /// A Fedora system that is one image (Silverblue, Kinoite, Bazzite): the package is
    /// added on top of the image, and is there from the next start.
    RpmOstree,
    Pacman,
}

impl PackageTool {
    /// The tool a [`Action::SystemPackage`] plan's command names (`sudo apt install ./x.deb`).
    pub fn of(plan: &InstallPlan) -> Option<PackageTool> {
        let mut words = plan.command.as_deref()?.split_whitespace();
        (words.next()? == "sudo").then_some(())?;
        Some(match words.next()? {
            "apt" => PackageTool::Apt,
            "dnf" => PackageTool::Dnf,
            "zypper" => PackageTool::Zypper,
            "rpm-ostree" => PackageTool::RpmOstree,
            "pacman" => PackageTool::Pacman,
            _ => return None,
        })
    }

    /// The source a package it installed is known by afterwards: the one that lists
    /// the system's packages, and takes them off again (see `install::removal`).
    pub fn source(self) -> crate::model::SourceKind {
        use crate::model::SourceKind;
        match self {
            PackageTool::Apt => SourceKind::Apt,
            // On one image too: its packages are rpm's, and `removal` knows to ask
            // rpm-ostree for one added on top.
            PackageTool::Dnf | PackageTool::RpmOstree => SourceKind::Dnf,
            PackageTool::Zypper => SourceKind::Zypper,
            PackageTool::Pacman => SourceKind::Pacman,
        }
    }

    /// Its name, as the person would type it.
    pub fn name(self) -> &'static str {
        match self {
            PackageTool::Apt => "apt",
            PackageTool::Dnf => "dnf",
            PackageTool::Zypper => "zypper",
            PackageTool::RpmOstree => "rpm-ostree",
            PackageTool::Pacman => "pacman",
        }
    }
}

/// The package manager that installs a file of this kind here, where there is one
/// that can. A `.deb` on a system that is one image has none: its root cannot be
/// changed that way.
pub fn package_tool(format: Format, p: &Platform) -> Option<PackageTool> {
    let linux = p.linux.as_ref()?;
    match format {
        Format::Deb if linux.dpkg && !linux.image => Some(PackageTool::Apt),
        Format::Rpm if linux.rpm && linux.family == LinuxFamily::Suse && !linux.image => Some(PackageTool::Zypper),
        Format::Rpm if linux.rpm && linux.image => Some(PackageTool::RpmOstree),
        Format::Rpm if linux.rpm => Some(PackageTool::Dnf),
        Format::PacmanPkg if linux.pacman && !linux.image => Some(PackageTool::Pacman),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub action: Action,
    /// Label for the button: "Install", "Download", "Build from AUR".
    pub verb: String,
    /// What will happen, one short sentence per step.
    pub steps: Vec<String>,
    /// Terminal equivalent, for people who prefer it (and required for [`Action::ShowCommand`]).
    pub command: Option<String>,
}

/// Whether a file of this kind ("Portable archive · x86_64", as an option's label
/// says) is only fetched, not installed: its button says "Download" (see `plan`), and a
/// list's button for it says the same. On Linux a program in an archive is installed.
pub fn only_downloaded(label: &str, os: Os) -> bool {
    let kind = label.split(" · ").next().unwrap_or(label);
    if os == Os::Linux && [Format::Archive, Format::Binary].iter().any(|f| f.label() == kind) {
        return false;
    }
    [Format::Ipa, Format::Archive, Format::Binary, Format::ApkBundle, Format::Torrent].iter().any(|f| f.label() == kind)
}

/// Is a program that comes as this file unpacked and installed on this system? Linux's
/// are (a 7z archive aside, which hardly any maker packs one for Linux in).
/// [On Windows and macOS they are still only downloaded: Scoop's lists say what is in
/// such an archive on Windows, and are read for that.]
fn is_unpacked(name: &str, os: Os) -> bool {
    os == Os::Linux && !name.to_ascii_lowercase().ends_with(".7z")
}

/// The step that says that an Android app will run in Droidloom, by which an app's page
/// knows it too.
pub(crate) const IN_DROIDLOOM: &str = "Teacake installs the app in Droidloom, the Android on this computer";

pub fn plan(asset: &Asset, info: &AssetInfo, p: &Platform) -> InstallPlan {
    let file = safe_file_name(&asset.name);
    let mut steps = vec![format!("Download {file}")];
    if checkable_digest(asset).is_some() {
        steps.push("Check it against the SHA-256 published with the release".to_string());
    }
    let (action, verb, command) = match info.format {
        Format::Apk if p.runs_android() => {
            if crate::compat::in_droidloom(info, p) {
                steps.push(IN_DROIDLOOM.to_string());
            } else {
                steps.push(
                    "The first time, Crumpet Market also gets what Android apps need to run here, up to about 650 MB"
                        .to_string(),
                );
                steps.push("Teacake installs the app and adds it to your apps".to_string());
            }
            steps.push("Removing it removes what you saved in it too".to_string());
            (Action::AndroidApp, "Install", None)
        }
        Format::Apk => {
            steps.push("Android asks you to confirm the install".to_string());
            (Action::AndroidInstaller, "Install", None)
        }
        Format::Exe | Format::Msi if p.runs_windows() => {
            steps.push(
                "The first time, Crumpet Market fetches what Windows programs need to run here (about 700 MB, and 2 GB of space)".to_string(),
            );
            steps.push("Crumpet Market runs the installer for you, in a folder of the app's own".to_string());
            steps.push("The app is added to your apps, and removing it removes everything it brought".to_string());
            (Action::WindowsApp, "Install", None)
        }
        Format::Exe | Format::Msi | Format::Msix => {
            steps.push("Windows opens the installer".to_string());
            (Action::OpenFile, "Install", None)
        }
        Format::Dmg | Format::MacPkg => {
            steps.push("macOS opens it; drag the app to Applications or follow the installer".to_string());
            (Action::OpenFile, "Install", None)
        }
        // The package manager is asked directly: a desktop without a program that opens
        // a package file (a TV, a tiling desktop, XFCE on Debian) left the person with a
        // file in Downloads, and the library saying it was installed.
        Format::Deb | Format::Rpm | Format::PacmanPkg if package_tool(info.format, p).is_some() => {
            let tool = package_tool(info.format, p).unwrap_or(PackageTool::Apt);
            let manager = tool.name();
            steps.push(format!("Your system asks for your password, and {manager} installs it with what it needs"));
            // Said before anything is fetched: from then on the system trusts that
            // place for its updates.
            if let Some(source) = &asset.adds_source {
                steps.push(format!(
                    "It sets up {source} as a software source, so it updates with the rest of the system"
                ));
            }
            if tool == PackageTool::RpmOstree {
                steps.push("It is there once the computer has restarted".to_string());
            }
            let typed = match tool {
                PackageTool::Pacman => format!("sudo pacman -U ./{file}"),
                _ => format!("sudo {manager} install ./{file}"),
            };
            (Action::SystemPackage, "Install", Some(typed))
        }
        // Where its manager cannot be asked (a `.deb` on a system that is one image),
        // the system's own installer may still know what to do with it.
        Format::Deb | Format::Rpm | Format::PacmanPkg => {
            steps.push("Your software installer opens the package and asks for your password".to_string());
            (Action::OpenFile, "Install", None)
        }
        Format::Flatpak => {
            steps.push("Flatpak installs the bundle for your user account; no password is needed".to_string());
            (Action::FlatpakBundle, "Install", Some(format!("flatpak install --user ./{file}")))
        }
        Format::FlathubApp if asset.url.starts_with(crate::source::flathub::FEDORA_REMOTE) => {
            return InstallPlan {
                action: Action::Flatpak,
                verb: "Install".to_string(),
                steps: vec![
                    "Flatpak downloads it from Fedora Flatpaks and checks it".to_string(),
                    "Your system may ask you to confirm".to_string(),
                    "From then on Flatpak keeps it up to date".to_string(),
                ],
                command: Some(format!("flatpak install fedora {}", asset.name)), // (not shown)
            };
        }
        Format::FlathubApp if crate::source::flatpaks::asset_from(asset).is_some() => {
            let (remote, what) = crate::source::flatpaks::asset_from(asset).unwrap_or_default();
            return InstallPlan {
                action: Action::Flatpak,
                verb: "Install".to_string(),
                steps: vec![
                    "Flatpak downloads it from the store you added and checks it".to_string(),
                    "What it needs to run may come from Flathub".to_string(),
                    "It is installed for you alone, so no password is needed".to_string(),
                    "From then on Flatpak keeps it up to date".to_string(),
                ],
                command: Some(format!("flatpak install --user {remote} {what}")), // (not shown)
            };
        }
        Format::FlathubApp => {
            return InstallPlan {
                action: Action::Flatpak,
                verb: "Install".to_string(),
                steps: vec![
                    "Flatpak downloads it from Flathub and checks it".to_string(),
                    "Your system may ask you to confirm".to_string(),
                    "From then on Flatpak keeps it up to date".to_string(),
                ],
                command: Some(format!("flatpak install flathub {}", asset.name)), // (not shown)
            };
        }
        Format::Click => {
            steps.push("Ubuntu Touch installs it and puts it among your apps".to_string());
            (Action::Click, "Install", None)
        }
        Format::Snap => {
            steps.push("Install the snap".to_string());
            (Action::OpenFile, "Install", Some(format!("sudo snap install --dangerous ./{file}")))
        }
        Format::AppImage => {
            steps.push("Mark it executable and move it to ~/Applications".to_string());
            (Action::PlaceAppImage, "Install", None)
        }
        Format::Ipa => {
            steps.push("Hand it to your sideloading app (AltStore, SideStore, ...)".to_string());
            (Action::OpenFile, "Download", None)
        }
        Format::Archive | Format::Binary if is_unpacked(&asset.name, p.os) => {
            steps.push("Unpack it into a folder of its own in ~/Applications, and add it to your apps".to_string());
            steps.push("Removing it removes that folder, with anything the app saved in it".to_string());
            (Action::PlaceArchive, "Install", None)
        }
        Format::Archive | Format::Binary | Format::ApkBundle => {
            steps.push("Show it in your downloads folder; unpack and run it from there".to_string());
            (Action::Reveal, "Download", None)
        }
        Format::AiModel if asset.url.starts_with(crate::source::huggingface::POCKETPAL) => {
            return InstallPlan {
                action: Action::OpenStore,
                verb: "Get it in PocketPal AI".to_string(),
                steps: vec![
                    "Crumpet Market opens PocketPal AI, a free and open app that runs AI models, on this one"
                        .to_string(),
                    "There you choose the file and press download".to_string(),
                    "From then on it runs on this device".to_string(),
                ],
                command: None,
            };
        }
        Format::SystemImage => {
            steps.push("You choose how much room it gets beside this system, whose files stay".to_string());
            steps.push("It starts at the next restart. If that doesn't work, this system comes back".to_string());
            (Action::NewSystem, "Install", None)
        }
        Format::AiModel | Format::NewerAiModel => {
            steps.push("Put it into Jan, a free and open app that runs AI models".to_string());
            steps.push("From then on it runs on this device".to_string());
            // [Both on by default. The web through a service called Exa:
            // docs.jan.ai/desktop/web-search. Commands only where the system can shut them
            // in: a folder of the chat's own, no network and nothing of the person's files
            // (Jan 0.8.8's `tauri-plugin-agent-tools/src/tools/jail.rs`).]
            steps.push(
                "Jan may search the web, and run commands in a closed-off folder. Buttons below what you write switch both off"
                    .to_string(),
            );
            (Action::AiModel, "Install", None)
        }
        Format::WebApp => {
            return InstallPlan {
                action: Action::WebApp,
                verb: if info.tv { "Add to this TV" } else { "Add to my apps" }.to_string(),
                steps: vec![
                    format!("Put {} among this device's apps", asset.name),
                    if info.tv {
                        "It opens in Crumpet Browser, a browser made for remotes".to_string()
                    } else {
                        "It opens in the browser you already use".to_string()
                    },
                    "Nothing is downloaded; remove it from your library at any time".to_string(),
                ],
                command: None,
            };
        }
        Format::RepoPackage => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            let linux = p.linux.as_ref();
            // Each asks no questions: the store cannot answer them.
            let (manager, command) = if linux.is_some_and(|l| l.family == crate::platform::LinuxFamily::Alpine) {
                ("apk", format!("sudo apk add --no-interactive {name}")) // (not shown)
            } else if linux.is_some_and(|l| l.pacman) {
                ("pacman", format!("sudo pacman -S --noconfirm --needed {name}"))
            } else if linux.is_some_and(|l| l.family == crate::platform::LinuxFamily::Suse) {
                ("zypper", format!("sudo zypper --non-interactive install {name}"))
            } else if linux.is_some_and(|l| l.rpm) {
                ("dnf", format!("sudo dnf install -y {name}")) // (not shown)
            } else {
                ("apt", format!("sudo apt-get install -y {name}")) // (not shown)
            };
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    format!("{manager} downloads it from your system's repositories and checks its signature"),
                    "Your system asks for your password".to_string(),
                    format!("From then on {manager} keeps it up to date with the rest of the system"),
                ],
                command: Some(command),
            };
        }
        Format::GogGame => {
            let made_for = crate::gog_titles::parts_of(&asset.url).map(|(_, os)| os);
            let extra = crate::gog_titles::game_of(&asset.url).is_some();
            let last = match (made_for, p.os) {
                (Some("windows" | "linux"), crate::platform::Os::Linux) if extra => {
                    "It is put into the game it is for, which has to be installed here already"
                }
                (Some("windows"), crate::platform::Os::Linux) => {
                    "It is set up to run on Linux through Proton, in a folder of its own"
                }
                (Some("linux"), crate::platform::Os::Linux) => {
                    "It is unpacked into a folder of its own in your Applications folder"
                }
                _ => "The installer is opened, and installs the game as it would from GOG's website",
            };
            return InstallPlan {
                action: Action::GogGame,
                verb: "Install".to_string(),
                steps: vec![
                    "Crumpet Market fetches the game's installer from GOG, with your sign-in there".to_string(),
                    "Each file is checked against what GOG says it should be".to_string(),
                    last.to_string(),
                ],
                command: None,
            };
        }
        // Sold by a store the person added: bought there, and installed from here.
        Format::StoreApp if crate::source::live::buying_page(&asset.url).is_some() => {
            return InstallPlan {
                action: Action::OpenStore,
                verb: "See it at its store".to_string(),
                steps: vec![
                    format!("Crumpet Market opens the app's page at {}, where you can buy it", asset.name),
                    "You pay there, in your browser: Crumpet Market has no part in it".to_string(),
                    "Signed in to that store in Settings, you can then install it from here".to_string(),
                ],
                command: None,
            };
        }
        // A list of games, not a store: what is behind its page is the makers' own.
        Format::StoreApp if crate::source::freetogame::page_ok(&asset.url) => {
            return InstallPlan {
                action: Action::OpenStore,
                verb: "See it on FreeToGame".to_string(),
                steps: vec![
                    "Crumpet Market opens the game's page at FreeToGame, a website that lists free-to-play games"
                        .to_string(),
                    "From there you go on to the game's own site, to play it or to install it".to_string(),
                    "Crumpet Market downloads nothing itself".to_string(),
                ],
                command: None,
            };
        }
        Format::ItchGame => {
            let made_for = crate::account::ItchDownload::read(&asset.url).map(|download| download.os);
            let last = match (made_for, p.os) {
                (Some(crate::platform::Os::Windows), crate::platform::Os::Linux) => {
                    "It is set up to run on Linux through Proton, in a folder of its own"
                }
                _ => "It is put into a folder of its own in your Applications folder",
            };
            return InstallPlan {
                action: Action::ItchGame,
                verb: "Install".to_string(),
                steps: vec![
                    format!("Crumpet Market fetches {file} from itch.io, with your sign-in there"),
                    last.to_string(),
                ],
                command: None,
            };
        }
        Format::EpicGame => {
            let last = match p.os {
                crate::platform::Os::Linux => "It is set up to run on Linux through Proton, in a folder of its own",
                _ => "It is put into a folder of its own in your Applications folder",
            };
            return InstallPlan {
                action: Action::EpicGame,
                verb: "Install".to_string(),
                steps: vec![
                    "Legendary, an open program for Epic's games, downloads it with your sign-in there".to_string(),
                    "Each piece is checked against what Epic says it should be".to_string(),
                    last.to_string(),
                ],
                command: None,
            };
        }
        Format::AddOn => {
            return InstallPlan {
                action: Action::AddOn,
                verb: "Add to the game".to_string(),
                steps: vec![
                    "Crumpet Market downloads the add-on and what it needs".to_string(),
                    "They are put into the game's own folder, so the game has to be installed first".to_string(),
                ],
                command: None,
            };
        }
        Format::Extension => {
            return InstallPlan {
                action: Action::Extension,
                verb: "Add to the app".to_string(),
                steps: vec!["The app has to be installed first. It puts the add-on in itself.".to_string()],
                command: None,
            };
        }
        Format::ServerApp => {
            return InstallPlan {
                action: Action::ServerApp,
                verb: "Install".to_string(),
                steps: vec![
                    "It is kept apart from the rest of the computer it runs on, and needs no administrator rights"
                        .to_string(),
                    "It starts together with that computer".to_string(),
                    "You make your account in it first. Then your other devices can open it too".to_string(),
                ],
                command: None,
            };
        }
        Format::LauncherGame => {
            let launcher = &asset.name;
            let mut steps = vec![
                format!("{launcher} is opened, and is installed first where it isn't here"),
                "There you sign in, and the game is installed and started".to_string(),
                "Crumpet Market downloads nothing itself".to_string(),
            ];
            if p.os == crate::platform::Os::Linux {
                steps.insert(1, format!("{launcher} is a Windows program, and runs through Proton here"));
            }
            return InstallPlan {
                action: Action::OpenLauncher,
                verb: format!("Open in {launcher}"),
                steps,
                command: None,
            };
        }
        Format::StoreApp if p.os == Os::Linux && asset.url.starts_with("https://play.google.com/") => {
            // (The button says what every other source's does. That it is
            // Google Play's is on the card's title.)
            let (action, steps) = match p.google_play_here() {
                PlayHere::Ready => (
                    Action::GooglePlay,
                    [
                        "Google Play opens on this app, in a window of its own",
                        "You press Install there. The first time, you sign in to Google. Crumpet Market never sees your account",
                        "Then it is in your Library and among your apps. Google Play keeps it up to date",
                    ],
                ),
                _ => (
                    Action::SetUpGooglePlay,
                    [
                        "The first time, Google Play has to be set up. You see what that means before anything happens",
                        "Your system asks for your password once. After that, all apps install without this step",
                        "Google Play then opens on this app. You sign in to Google there, and Crumpet Market never sees your account",
                    ],
                ),
            };
            return InstallPlan {
                action,
                verb: "Install".to_string(),
                steps: steps.iter().map(|step| step.to_string()).collect(),
                command: None,
            };
        }
        Format::StoreApp => {
            let scheme = asset.url.split("://").next().unwrap_or("");
            let (store, verb) = match scheme {
                "steam" if asset.url.starts_with("steam://install/") => ("Steam", "Install with Steam"),
                "steam" => ("Steam", "See it in Steam"),
                "macappstore" => ("the App Store", "Get on the App Store"),
                "ms-windows-store" => ("the Microsoft Store", "Get from the Microsoft Store"),
                "https" if asset.url.starts_with("https://www.gog.com/") => ("GOG's website", "Get it on GOG"),
                "https" if asset.url.starts_with("https://store.epicgames.com/") => {
                    ("Epic's website", "Get it on Epic")
                }
                "https" if crate::source::itch::key_of(&asset.url).is_some() => ("itch.io", "Get it on itch.io"),
                "https" if asset.url.starts_with("https://play.google.com/") => {
                    ("Google Play", "Get it on Google Play")
                }
                _ => ("its store's page", "Open its store page"),
            };
            return InstallPlan {
                action: Action::OpenStore,
                verb: verb.to_string(),
                steps: vec![
                    format!("Crumpet Market opens {store} on this app"),
                    "That store asks for anything it needs (an account, a payment) and installs it".to_string(),
                    "Crumpet Market downloads nothing itself".to_string(),
                ],
                command: None,
            };
        }
        Format::SnapStore => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            let mut steps = vec!["snapd downloads it from the Snap Store and checks its signature".to_string()];
            // Classic confinement: snapd refuses it without being told, and it is
            // not held in.
            if asset.classic {
                steps.push("It runs outside the snap sandbox, with the access you have".to_string());
            }
            steps.push("Your system asks for your password".to_string());
            steps.push("From then on snapd keeps it up to date by itself".to_string());
            let classic = if asset.classic { " --classic" } else { "" };
            // One with no stable version says which channel it is from, "foo (latest/edge)".
            let channel = asset
                .name
                .split_once(" (")
                .and_then(|(_, rest)| rest.strip_suffix(')'))
                .filter(|c| c.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)))
                .map(|channel| format!(" --channel={channel}")) // (not shown)
                .unwrap_or_default();
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps,
                command: Some(format!("sudo snap install {name}{channel}{classic}")), // (not shown)
            };
        }
        Format::ScoopPackage => {
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    "The first time, Crumpet Market sets up Scoop, which installs it, and git, which Scoop needs"
                        .to_string(),
                    "Scoop downloads it from its publisher, checks it, and puts it in a folder of your own".to_string(),
                    "No administrator password is needed".to_string(),
                ],
                command: Some(format!("scoop install {}", asset.name)), // (not shown)
            };
        }
        Format::BrewFormula => {
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    "The first time, Crumpet Market sets up Homebrew, which installs it, with git and curl if they are missing, and your system asks for your password"
                        .to_string(),
                    "Homebrew downloads it ready built, checks it, and puts it in a folder of its own".to_string(),
                    "Nothing else of your system is changed".to_string(),
                ],
                command: Some(format!("brew install {}", asset.name)), // (not shown)
            };
        }
        Format::Font => {
            return InstallPlan {
                action: Action::PlaceFont,
                verb: "Install".to_string(),
                steps: vec![
                    "Crumpet Market downloads its files and checks each against its SHA-256".to_string(),
                    "They go among your own fonts, with their licence, and every app can use them".to_string(),
                ],
                command: None,
            };
        }
        Format::MacUpdate | Format::MacUpgrade => {
            let asks = info.format == Format::MacUpgrade;
            let first = asks
                .then(|| "Its maker wants you to choose this version yourself: it may need a new licence".to_string());
            let steps = [
                "Crumpet Market downloads it from the app's maker and checks the maker's signature".to_string(),
                "It takes the place of the version you have, with your settings kept".to_string(),
            ];
            return InstallPlan {
                action: if asks { Action::UpgradeMacApp } else { Action::UpdateMacApp },
                verb: "Update".to_string(),
                steps: first.into_iter().chain(steps).collect(),
                command: None,
            };
        }
        Format::WingetPackage => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    "winget downloads the installer from its publisher and checks it".to_string(),
                    "Windows may ask you to confirm".to_string(),
                ],
                command: Some(format!(
                    "winget install --id {name} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity"
                )),
            };
        }
        Format::Torrent => {
            return InstallPlan {
                action: Action::Torrent,
                // (It says it is a torrent: the button is never one a store's would be.)
                verb: "Download torrent".to_string(),
                steps: vec![
                    "The torrent client chosen in Settings takes it: Crumpet Market's own, unless you changed that"
                        .to_string(),
                    "It is downloaded from other people, and every piece is checked".to_string(),
                    "Nothing in it is opened or run by Crumpet Market".to_string(),
                ],
                command: None,
            };
        }
        Format::AurBuild => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            // What Crumpet Market does, as a person would type it, whatever AUR helper
            // is installed: shown as "paru -S", it read as if paru did the work, with
            // its own questions and its view of the script, which it does not. (paru
            // and yay ask on a terminal and run sudo, which a window cannot answer.)
            let command = format!("git clone https://aur.archlinux.org/{name}.git && cd {name} && makepkg -si"); // (not shown)
            steps = vec![
                "Crumpet Market fetches the build script, which another user wrote, from the AUR".to_string(),
                "It installs what the build needs, and your system asks for your password".to_string(),
                "It builds the package on this computer, which can take a while".to_string(),
                "It installs the package, and your system asks for your password again".to_string(),
            ];
            (Action::BuildFromAur, "Build and install", Some(command))
        }
    };
    InstallPlan { action, verb: verb.to_string(), steps, command }
}

/// The published SHA-256 for this file, if there is one the store can check.
pub fn checkable_digest(asset: &Asset) -> Option<&str> {
    let hex = asset.digest.as_deref()?.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// The SHA-512 a source gives for a file, where it gives that one (OpenStore).
pub fn checkable_sha512(asset: &Asset) -> Option<&str> {
    let hex = asset.digest.as_deref()?.strip_prefix("sha512:")?;
    (hex.len() == 128 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// A file name that cannot escape the downloads folder, whatever the release calls it.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The only links handed to another store: its own scheme followed by a number, or its
/// own website. Built by this store from a checked id; checked again before opening.
pub fn store_link_ok(url: &str) -> bool {
    let number = |rest: &str| (1..=12).contains(&rest.len()) && rest.chars().all(|c| c.is_ascii_digit());
    // The Microsoft Store's ids are capitals and digits, not a number.
    let product = |rest: &str| crate::model::valid_key(crate::model::SourceKind::MicrosoftStore, rest);
    [
        "steam://install/",
        "steam://store/",
        "steam://rungameid/",
        "macappstore://apps.apple.com/app/id",
        "https://store.steampowered.com/app/",
        "https://apps.apple.com/app/id",
    ]
    .iter()
    .any(|prefix| url.strip_prefix(prefix).is_some_and(number))
        || ["ms-windows-store://pdp/?ProductId=", "https://apps.microsoft.com/detail/"]
            .iter()
            .any(|prefix| url.strip_prefix(prefix).is_some_and(product))
        // GOG's pages go by a name in small letters, and so do Epic's.
        || url.strip_prefix("https://www.gog.com/en/game/").is_some_and(crate::source::gog::slug_ok)
        || url.strip_prefix("https://store.epicgames.com/en-US/p/").is_some_and(crate::source::epic::slug_ok)
        // itch.io's have the maker in the place's own name.
        || crate::source::itch::key_of(url).and_then(|key| crate::source::itch::page(&key)).as_deref() == Some(url)
        || url.strip_prefix("https://www.xbox.com/play/games/").and_then(|rest| rest.split_once('/')).is_some_and(
            |(name, id)| {
                let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
                name.chars().all(plain) && crate::model::valid_key(crate::model::SourceKind::XboxCloud, id)
            },
        )
        // Google Play's go by the app's Android name.
        || url
            .strip_prefix("https://play.google.com/store/apps/details?id=")
            .is_some_and(|name| crate::model::valid_key(crate::model::SourceKind::GooglePlay, name))
        || crate::source::freetogame::page_ok(url)
        || crate::source::live::buying_page(url).is_some()
        || crate::source::huggingface::pocketpal_link_ok(url)
}
