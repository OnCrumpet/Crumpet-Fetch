//! Which of a project's releases are of one and the same program.
//!
//! Some projects keep several programs in one place and name each release after the
//! one it is of: `desktop-v2025.11.2`, `cli-v2025.12.0`. Their version numbers have
//! nothing to do with each other: the higher one is no update of the other program.
//!
//! The words before the number tell them apart, and what the files are called decides:
//! a project that only changed how it names its releases (`app-1.0`, then `v1.1`) goes
//! on calling its files the same, and is one program all along.
//!
//! Programs that a device could have beside each other are apps of their own, each with
//! a page: Ente's Photos and its Auth both have a file for Android. One that comes as a
//! release per system (Standard Notes' `desktop` and `mobile`) is one app on one page.
//! That is Andrew's rule of December 8, 2026; where the files do not tell, the project
//! keeps one page. A program's page goes by the project and the program's own word:
//! `github:ente/ente#auth`.

use crate::model::{AppSummary, Release};
use crate::version::label;
use std::collections::BTreeSet;

/// Words of a file's name that say what it is for or how it is packed, not whose it is.
const NOT_A_NAME: [&str; 44] = [
    "linux",
    "windows",
    "win",
    "win32",
    "win64",
    "macos",
    "mac",
    "osx",
    "darwin",
    "android",
    "ubuntu",
    "debian",
    "fedora",
    "x86",
    "x64",
    "amd64",
    "x32",
    "i386",
    "i686",
    "arm64",
    "aarch64",
    "arm",
    "armv7",
    "armv7l",
    "universal",
    "setup",
    "installer",
    "install",
    "portable",
    "release",
    "stable",
    "beta",
    "nightly",
    "latest",
    "appimage",
    "deb",
    "rpm",
    "exe",
    "msi",
    "dmg",
    "apk",
    "zip",
    "tar",
    "flatpak",
]; // (not shown)

/// The program a file is of, by its name: "Harbor-CLI_2.1.0_amd64.deb" is "harbor-cli".
fn program(file: &str) -> Option<String> {
    let small = file.to_lowercase();
    let says_nothing = |word: &&str| {
        NOT_A_NAME.contains(word) || word.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit())
    };
    let words: Vec<&str> = small
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .skip_while(says_nothing)
        .take_while(|word| !says_nothing(word))
        .collect();
    (!words.is_empty()).then(|| words.join("-"))
}

/// One program of a project: what its releases and its files are called, and the
/// releases, in the order they were given.
struct Program<'a> {
    labels: BTreeSet<String>,
    files: BTreeSet<String>,
    releases: Vec<(usize, &'a Release)>,
}

impl<'a> Program<'a> {
    fn join(&mut self, other: Program<'a>) {
        self.labels.extend(other.labels);
        self.files.extend(other.files);
        self.releases.extend(other.releases);
        self.releases.sort_by_key(|(at, _)| *at);
    }

    /// The systems it has a file for, as far as the files' names say.
    fn systems(&self) -> BTreeSet<&'static str> {
        let files = self.releases.iter().flat_map(|(_, release)| &release.assets);
        files
            .filter_map(|asset| asset.info.clone().or_else(|| crate::asset::classify(&asset.name)))
            .filter_map(|info| match info.os {
                crate::asset::TargetOs::Known(os) => Some(os.label()),
                _ => None,
            })
            .collect()
    }

    /// The word its page goes by: the shortest of its releases' ("cli", not the
    /// "cli-hotfix" there was once), so that it stays the same whichever of them are
    /// among the newest. Empty where some of its releases are named after nothing but
    /// their version: that is the project's main program.
    fn word(&self) -> &str {
        self.labels.iter().min_by_key(|label| (label.len(), label.as_str())).map_or("", String::as_str)
    }
}

fn found(releases: &[Release]) -> Vec<Program<'_>> {
    let mut groups: Vec<Program> = Vec::new();
    for (at, release) in releases.iter().enumerate() {
        let label = label(&release.version);
        let mut group = Program {
            labels: [label].into(),
            files: files(std::slice::from_ref(release)),
            releases: vec![(at, release)],
        };
        // Taken together with every group it has the label or a file's name in common with.
        let (same, others): (Vec<Program>, Vec<Program>) = groups
            .into_iter()
            .partition(|had| !had.labels.is_disjoint(&group.labels) || !had.files.is_disjoint(&group.files));
        for had in same {
            group.join(had);
        }
        groups = others;
        groups.push(group);
    }
    // Releases without a file (a tag of the documentation) are no program to choose.
    groups.retain(|group| group.releases.iter().any(|(_, release)| !release.assets.is_empty()));
    groups.sort_by_key(|group| group.releases[0].0);
    groups
}

/// The releases, program by program, each in the order they were given. One group for
/// nearly every project there is.
pub(crate) fn programs(releases: &[Release]) -> Vec<Vec<&Release>> {
    let groups = found(releases);
    // One whose files say nothing of whose they are is no program of its own.
    if groups.iter().any(|group| group.files.is_empty()) {
        return vec![releases.iter().collect()];
    }
    groups.into_iter().map(|group| group.releases.into_iter().map(|(_, release)| release).collect()).collect()
}

/// Words of a release's name that say which devices it is for, not which program it is.
const FOR_A_DEVICE: [&str; 10] =
    ["android", "desktop", "ios", "linux", "mac", "macos", "mobile", "phone", "windows", "win"]; // (not shown)

/// What a project publishes beside its app that is no app to look for, though its files
/// alone would give it a page. Kept by hand, as `owner/repo#word`.
const NO_PAGE: &[&str] = &[
    // The small program that downloads Mullvad's installer.
    "mullvad/mullvadvpn-app#desktop-installer-downloader", // (not shown)
];

/// One of the apps a project publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Page {
    /// What its id has after the project's: `auth` in `ente/ente#auth`. Empty for the
    /// one that goes by the project's own id.
    pub word: String,
    /// What a person would call it: "Ente Auth".
    pub name: String,
    labels: BTreeSet<String>,
    versions: BTreeSet<String>,
}

impl Page {
    pub fn has(&self, version: &str) -> bool {
        self.versions.contains(version)
    }

    /// Is an app installed at `version` this one? (Its release may be long gone from the
    /// list. A version read from the program itself, "2.1.0", says nothing of which.)
    pub fn installed_at(&self, version: &str) -> bool {
        let mine = label(version);
        self.has(version) || (!mine.is_empty() && self.labels.contains(&mine))
    }

    /// The project's `app` as this one of its programs.
    pub fn of(&self, app: &AppSummary) -> AppSummary {
        let mut app = app.clone();
        if !self.word.is_empty() {
            app.id.key = format!("{}#{}", app.id.project(), self.word);
            app.name = self.name.clone();
        }
        app
    }
}

/// The apps that the project `owner/repo` publishes, where they are several, each with a
/// page of its own. Empty where it is one app, as nearly every project is, and where its
/// releases do not tell.
pub(crate) fn pages(project: &str, releases: &[Release]) -> Vec<Page> {
    let mut groups = found(releases);
    // Extensions for a browser, a server's files: nothing any device here is known to take.
    groups.retain(|group| {
        let id = format!("{project}#{}", group.word());
        !group.systems().is_empty() && !NO_PAGE.iter().any(|one| one.eq_ignore_ascii_case(&id))
    });
    if groups.iter().any(|group| group.files.is_empty()) {
        return Vec::new();
    }
    let apart = |one: &Program, other: &Program| one.systems().is_disjoint(&other.systems());
    let compete = |groups: &[Program]| {
        groups.iter().enumerate().any(|(at, one)| groups[at + 1..].iter().any(|other| !apart(one, other)))
    };
    // Each for devices of its own: one app, in a release per system.
    if !compete(&groups) {
        return Vec::new();
    }
    // The same of two among others, where their names say no more than which device each
    // is for: "notes-desktop" and "notes-mobile", not Ente's "cli" and "photos".
    let beyond_the_device = |group: &Program| -> BTreeSet<String> {
        let words =
            |label: &String| label.split('-').filter(|word| !FOR_A_DEVICE.contains(word)).collect::<Vec<_>>().join("-");
        group.labels.iter().map(words).collect()
    };
    let mut joined: Vec<Program> = Vec::new();
    for group in groups {
        let same =
            joined.iter_mut().find(|had| apart(had, &group) && beyond_the_device(had) == beyond_the_device(&group));
        match same {
            Some(had) => had.join(group),
            None => joined.push(group),
        }
    }
    if joined.len() < 2 || joined.iter().any(|group| !group.word().is_empty() && !valid_word(group.word())) {
        return Vec::new();
    }
    joined
        .into_iter()
        .map(|group| Page {
            word: group.word().to_string(),
            name: named(project, group.word(), |name| group.files.contains(name)),
            versions: group.releases.iter().map(|(_, release)| release.version.clone()).collect(),
            labels: group.labels,
        })
        .collect()
}

/// Can this stand after the `#` of an id?
pub(crate) fn valid_word(word: &str) -> bool {
    (1..=60).contains(&word.len())
        && !word.starts_with('-')
        && word.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Of a project's releases, those of the program its page goes by `word` for. None where
/// it has no such program among these.
pub(crate) fn of_word(project: &str, word: &str, releases: Vec<Release>) -> Option<Vec<Release>> {
    let mine = pages(project, &releases)
        .into_iter()
        .find(|page| page.labels.contains(word))
        .map(|page| page.versions)
        // (Among few releases it may be the only one, or have none beside it that it
        // competes with. It is that program all the same.)
        .or_else(|| {
            let group = found(&releases).into_iter().find(|group| group.labels.contains(word))?;
            Some(group.releases.iter().map(|(_, release)| release.version.clone()).collect())
        })?;
    Some(releases.into_iter().filter(|release| mine.contains(&release.version)).collect())
}

/// Are these the names of a project with more than one program? Asked of the few newest
/// releases, to know whether to look at more: the others may be older. A project whose
/// one word is its own name (`harbor-v2.1`) has one program.
pub(crate) fn may_be(project: &str, releases: &[Release]) -> bool {
    let repo = squash(project.rsplit('/').next().unwrap_or(project));
    let labels: BTreeSet<String> = releases.iter().map(|release| label(&release.version)).collect();
    labels.len() > 1 || labels.iter().any(|label| !label.is_empty() && squash(label) != repo)
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// What these releases' files are called, as whose they are.
pub(crate) fn files(releases: &[Release]) -> BTreeSet<String> {
    releases
        .iter()
        .flat_map(|release| &release.assets)
        .filter(|asset| asset.info.is_some() || crate::asset::classify(&asset.name).is_some())
        .filter_map(|asset| program(&asset.name))
        .collect()
}

/// What to call the program that `word` stands for in this project. `has_file`: is there
/// a file of it by this name?
pub(crate) fn named(project: &str, word: &str, has_file: impl Fn(&str) -> bool) -> String {
    let (owner, repo) = project.split_once('/').unwrap_or(("", project));
    // "clients" and "apps" say nothing of whose they are: there it is the owner's name.
    let nobodys = ["app", "apps", "client", "clients", "desktop", "monorepo", "mobile", "packages", "releases"]; // (not shown)
    let whose = if nobodys.contains(&repo.to_lowercase().as_str()) { owner } else { repo };
    // Files called by the word alone are of a program with a name of its own (Ente's
    // "Ensu"), and a word that begins with the project's name has it already.
    let whole = has_file(word) || squash(word).starts_with(&squash(whose));
    let words = if whole { word.to_string() } else { format!("{whose}-{word}") };
    let written = |word: &str| match word {
        "api" | "cli" | "gui" | "sdk" | "tui" | "vpn" => word.to_uppercase(),
        _ if word.contains(|c: char| c.is_uppercase()) => word.to_string(),
        _ => {
            let mut letters = word.chars();
            letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
        }
    };
    crate::merge::spoken_name(&words).split(' ').map(written).collect::<Vec<_>>().join(" ")
}

/// Of these programs, the one an installed version is of. None where its release is of
/// none of them (long gone from the list, or named in a way of its own).
pub(crate) fn of_installed<'a, 'b>(programs: &'b [Vec<&'a Release>], installed: &str) -> Option<&'b Vec<&'a Release>> {
    let has = |is: &dyn Fn(&Release) -> bool| programs.iter().find(|group| group.iter().any(|release| is(release)));
    has(&|release| release.version == installed).or_else(|| {
        let mine = label(installed);
        // (An installed version may have been read from the program itself, "2.1.0",
        // and then says nothing of the kind.)
        (!mine.is_empty()).then(|| has(&|release| label(&release.version) == mine)).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_says_whose_it_is() {
        for (file, whose) in [
            ("Harbor-CLI_2.1.0_amd64.deb", Some("harbor-cli")),
            ("Harbor.Setup.2.1.exe", Some("harbor")),
            ("harbor-linux-x64-2.1.0.zip", Some("harbor")),
            ("linux-harbor-v2.zip", Some("harbor")),
            ("v2.1.0-x86_64.AppImage", None),
        ] {
            assert_eq!(program(file).as_deref(), whose, "{file}");
        }
    }

    fn release(version: &str, files: &[&str]) -> Release {
        let assets = files.iter().map(|name| crate::model::Asset { name: name.to_string(), ..Default::default() });
        Release {
            version: version.to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: assets.collect(),
        }
    }

    fn told(project: &str, releases: &[Release]) -> Vec<(String, String)> {
        pages(project, releases).into_iter().map(|page| (page.word, page.name)).collect()
    }

    // (The tags and files these projects had on GitHub on 2026-12-24, a few of each.)

    fn ente() -> Vec<Release> {
        let cli = ["ente-cli-v0.4.10-linux-amd64.tar.gz", "ente-cli-v0.4.10-windows-amd64.zip", "SHA256SUMS"];
        let ensu = ["Ensu-0.1.23-1.x86_64.rpm", "ensu-v0.1.23.apk", "Ensu_0.1.23_amd64.AppImage"];
        let auth = ["ente-auth-v4.4.27-installer.exe", "ente-auth-v4.4.27-x86_64.AppImage", "ente-auth-v4.4.27.apk"];
        vec![
            release("ente-cli-v0.4.10", &cli),
            release("locker-v1.0.15", &["ente-locker-v1.0.15.apk", "SHA256SUMS"]),
            release("photos-v1.3.72", &["ente-photos-v1.3.72.apk", "SHA256SUMS"]),
            release("ensu-v0.1.23", &ensu),
            release("fdroid-v1.3.54", &[]),
            release("auth-v4.4.27", &auth),
            release("photos-v1.3.71", &["ente-photos-v1.3.71.apk", "SHA256SUMS"]),
        ]
    }

    #[test]
    fn programs_for_the_same_device_have_a_page_each() {
        let pairs = |all: &[(&str, &str)]| -> Vec<(String, String)> {
            all.iter().map(|(word, name)| (word.to_string(), name.to_string())).collect()
        };
        let all = [
            ("ente-cli", "Ente CLI"),
            ("locker", "Ente Locker"),
            ("photos", "Ente Photos"),
            ("ensu", "Ensu"),
            ("auth", "Ente Auth"),
        ];
        assert_eq!(told("ente/ente", &ente()), pairs(&all));
        // Bitwarden's extensions and its server's files are for no device by themselves.
        let desktop = ["bit-Bitwarden-2026.11.2-amd64.deb", "oss-Bitwarden-Installer-2026.11.2.exe"];
        let cli =
            ["bitwarden-cli-2026.11.2-npm-build.zip", "bw-bit-linux-2026.11.2.zip", "bw-oss-windows-2026.11.2.zip"];
        let bitwarden = [
            release("web-v2026.11.5", &["web-2026.11.5-selfhosted-open-source.zip"]),
            release("desktop-v2026.11.2", &desktop),
            release("browser-v2026.11.2", &["bit-dist-chrome-2026.11.2.zip", "bit-browser-source-2026.11.2.zip"]),
            release("cli-v2026.11.2", &cli),
            release("cli-hotfix-v2026.11.1", &["bw-bit-linux-2026.11.1.zip"]),
        ];
        let both = [("desktop", "Bitwarden Desktop"), ("cli", "Bitwarden CLI")];
        assert_eq!(told("bitwarden/clients", &bitwarden), pairs(&both));
    }

    #[test]
    fn a_release_per_system_is_one_app() {
        // By what the files are called, and a helper of its own beside it has no page.
        let mullvad = [
            release("android/2026.14", &["MullvadVPN-2026.14.apk"]),
            release("2026.6", &["MullvadVPN-2026.6.exe", "MullvadVPN-2026.6_amd64.deb"]),
            release("desktop/installer-downloader/1.2.1", &["Install.Mullvad.VPN.dmg", "Install.Mullvad.VPN.exe"]),
        ];
        assert_eq!(told("mullvad/mullvadvpn-app", &mullvad), []);
        // By the systems alone: no device could have both.
        let mobile = release("@standardnotes/mobile@3.203.7", &["app-prod-release.apk"]);
        let desktop = release("@standardnotes/desktop@3.203.7", &["standard-notes-3.203.7-linux-amd64.deb"]);
        let clipper = release("@standardnotes/clipper@1.1.612", &["standard-notes-clipper-1.1.612.chromium.zip"]);
        let notes = [mobile, desktop, clipper];
        assert_eq!(told("standardnotes/app", &notes), []);
        // Beside something that does compete, the two are still one.
        let mut more = notes.to_vec();
        more.push(release("@standardnotes/cli@1.0", &["sn-cli-linux-amd64.tar.gz"]));
        let names: Vec<String> = told("standardnotes/app", &more).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["Standardnotes Mobile", "Standardnotes CLI"]);
        assert_eq!(of_word("standardnotes/app", "standardnotes-desktop", more).unwrap().len(), 2);
    }

    #[test]
    fn where_the_files_do_not_tell_a_project_keeps_one_page() {
        // Two names for the releases, and files that say nothing of whose they are.
        let nameless =
            [release("desktop-v2", &["v2-x86_64.AppImage"]), release("cli-v2", &["harbor-linux-x86_64.tar.gz"])];
        assert_eq!(told("ann/harbor", &nameless), []);
        // Named otherwise since, with the same files: one program all along.
        let renamed = [release("v2.0", &["Harbor-2.0.apk"]), release("harbor-v1.0", &["Harbor-1.0.apk"])];
        assert_eq!(told("ann/harbor", &renamed), []);
        // The main program beside a tool: it goes by the project's own id.
        let main = [release("v2.0", &["Harbor-2.0.exe"]), release("tool-v1.0", &["harbor-tool-1.0.exe"])];
        assert_eq!(told("ann/harbor", &main)[0].0, "");
        assert_eq!(told("ann/harbor", &main)[1], ("tool".to_string(), "Harbor Tool".to_string()));
    }

    #[test]
    fn a_programs_releases_are_found_by_its_word() {
        let of = |word: &str, releases: Vec<Release>| -> Option<Vec<String>> {
            let mine = of_word("ente/ente", word, releases)?;
            Some(mine.into_iter().map(|release| release.version).collect())
        };
        assert_eq!(of("photos", ente()).unwrap(), ["photos-v1.3.72", "photos-v1.3.71"]);
        assert_eq!(of("auth", ente()).unwrap(), ["auth-v4.4.27"]);
        // Also where only it is among those looked at, and never another's.
        assert_eq!(of("auth", ente().split_off(5)[..1].to_vec()).unwrap(), ["auth-v4.4.27"]);
        assert_eq!(of("cast", ente()), None);
        assert!(may_be("ente/ente", &ente()[..2]) && !may_be("ann/harbor", &[release("harbor-v1", &[])]));
        assert!(!may_be("ann/harbor", &[release("v1.0", &[]), release("release-0.9", &[])]));
    }
}
