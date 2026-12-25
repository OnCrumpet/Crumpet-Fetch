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
use crate::version::{label, number};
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

    /// Is this one and the same program as `other`? By a label they share, or by what
    /// their files are called: a project that only changed how it names its releases.
    /// Two programs may each bring a file of one name (the shell's completions): where
    /// both have files the other has not, and one of those is called by its program's
    /// own label, they are two.
    fn same(&self, other: &Program) -> bool {
        if !self.labels.is_disjoint(&other.labels) {
            return true;
        }
        if self.files.is_disjoint(&other.files) {
            return false;
        }
        // Named alike but for the device ("harbor", "harbor-android").
        let bare = |label: &String| label.split('-').filter(|word| !for_any(word)).collect::<Vec<_>>().join("-");
        let bares = |one: &Program| -> BTreeSet<String> { one.labels.iter().map(bare).collect() };
        let alike = !bares(self).is_disjoint(&bares(other));
        let alone = |one: &Program, beside: &Program| -> (bool, bool) {
            // ("app-release.apk" is no name, unless its release has one of its own.)
            let unnamed = alike || one.labels.iter().any(|label| label.split('-').all(for_any));
            let counts = |file: &&String| !unnamed || *file != "app"; // (not shown)
            let own: Vec<&String> = one.files.difference(&beside.files).filter(counts).collect();
            // (A word that the other's own files have as well is the project's name.)
            let theirs = |label: &str| beside.files.difference(&one.files).any(|file| has_words(file, label));
            let says = |label: &str| !label.split('-').all(for_any) && !theirs(label);
            let called = |file: &str| one.labels.iter().any(|label| has_words(file, label) && says(label));
            (!own.is_empty(), own.iter().any(|file| called(file)))
        };
        let ((mine, by_mine), (theirs, by_theirs)) = (alone(self, other), alone(other, self));
        !(mine && theirs && (by_mine || by_theirs))
    }

    /// The word its page goes by: the shortest of its releases' ("cli", not the
    /// "cli-hotfix" there was once), so that it stays the same whichever of them are
    /// among the newest. Empty where some of its releases are named after nothing but
    /// their version: that is the project's main program.
    fn word(&self) -> &str {
        self.labels.iter().min_by_key(|label| (label.len(), label.as_str())).map_or("", String::as_str)
    }
}

/// Are the words of `label` ("ente-cli") among those of a file's name, in a row?
fn has_words(file: &str, label: &str) -> bool {
    !label.is_empty() && format!("-{file}-").contains(&format!("-{label}-"))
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
        let (same, others): (Vec<Program>, Vec<Program>) = groups.into_iter().partition(|had| had.same(&group));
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
    // One whose files say nothing of whose they are is no program of its own. (Unless
    // they are for no system at all: an editor's extension, a server's `.jar`. Those
    // say nothing against the others being programs.)
    if groups.iter().any(|group| group.files.is_empty() && !group.systems().is_empty()) {
        return vec![releases.iter().collect()];
    }
    groups.into_iter().map(|group| group.releases.into_iter().map(|(_, release)| release).collect()).collect()
}

/// Words of a release's name that say which devices it is for, not which program it is.
const FOR_A_DEVICE: [&str; 10] =
    ["android", "desktop", "ios", "linux", "mac", "macos", "mobile", "phone", "windows", "win"]; // (not shown)

/// Does this word of a release's name say nothing of which program it is?
fn for_any(word: &str) -> bool {
    word.is_empty() || word == "app" || FOR_A_DEVICE.contains(&word) // (not shown)
}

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

/// Which of a project's releases are of the app that is installed.
#[derive(Debug)]
pub(crate) enum Whose<'a> {
    /// The project is one app, as nearly every project is, or its files do not tell.
    TheProjects,
    /// It has several, and these are the installed one's.
    Of(Vec<&'a Release>),
    /// None of these is known to be: the app may have releases further back.
    Nobodys,
}

/// By the names of two releases of `project` alone (their labels): may they be of one
/// program? Not where one has a word the other has not that is neither the project's or
/// its owner's name nor a device's: "cli" and "photos", or "cli" and nothing.
fn kin(project: &str, one: &str, other: &str) -> bool {
    let project = project.to_lowercase();
    let of_project: BTreeSet<&str> = project.split(|c: char| !c.is_alphanumeric()).collect();
    let words = |label| -> BTreeSet<&str> { str::split(label, '-').filter(|word| !for_any(word)).collect() };
    let (one, other) = (words(one), words(other));
    let beyond =
        |words: &BTreeSet<&'_ str>| words.difference(&of_project).map(|w| w.to_string()).collect::<BTreeSet<_>>();
    let (more, others_more) = (beyond(&one), beyond(&other));
    // (A project called `photos-auth` may have a program for each of the two words.)
    let two_parts = !one.is_empty() && !other.is_empty() && one.is_disjoint(&other);
    !two_parts
        && more.is_empty() == others_more.is_empty()
        && (more.is_subset(&others_more) || others_more.is_subset(&more))
}

/// Whose of `project`'s releases an app installed at `installed` is. An app that was
/// installed under the project's own id, before each had a page, is known by its version
/// alone. Where that is not sure, it is said: it is not to be updated to another app.
pub(crate) fn whose<'a>(project: &str, releases: &'a [Release], installed: &str) -> Whose<'a> {
    let programs = programs(releases);
    let mine = label(installed);
    // Files called by no name, or by one that many have ("app-release.apk"), make one
    // program of whatever there is. There the releases' names tell, and a file with a
    // name that one of another name has in common with them.
    let named = |release: &Release| -> BTreeSet<String> {
        files(std::slice::from_ref(release)).into_iter().filter(|name| name != "app").collect()
        // (not shown)
    };
    let of = |group: &[&'a Release]| {
        let mut kept: Vec<&'a Release> =
            group.iter().copied().filter(|release| kin(project, &label(&release.version), &mine)).collect();
        // (Step by step: first the name changed and then the file.)
        loop {
            let its_files: BTreeSet<String> = kept.iter().flat_map(|release| named(release)).collect();
            let its_labels: BTreeSet<String> = kept.iter().map(|release| label(&release.version)).collect();
            let ours = |release: &&Release| {
                its_labels.contains(&label(&release.version)) || !named(release).is_disjoint(&its_files)
            };
            let more: Vec<&Release> = group.iter().copied().filter(ours).collect();
            let grew = more.len() > kept.len();
            kept = more;
            // (No further than one step from a program with a name of its own: a release
            // that once held two of them would lead on to the other.)
            if !grew || !kin(project, &mine, "") {
                break;
            }
        }
        match kept.len() {
            0 => Whose::Nobodys,
            all if all == releases.len() => Whose::TheProjects,
            _ => Whose::Of(kept),
        }
    };
    if let Some(group) = of_installed(&programs, installed) {
        return of(group);
    }
    // A program with a name of its own, and none of these releases has it.
    if !kin(project, &mine, "") {
        return Whose::Nobodys;
    }
    let is_main = |program: &&Vec<&Release>| program.iter().any(|one| kin(project, &label(&one.version), &mine));
    let bare = installed.starts_with(|c: char| c.is_ascii_digit());
    if programs.len() < 2 {
        // (Named `v1.0` once and `desktop-v2.0` now, it is that. Named `cli-v2.0` now, the
        // main program may only have had no release for long. Only a number may have been
        // read from the program itself, which then is most likely the one there is.)
        return match programs.first() {
            Some(only) if is_main(&only) => of(only),
            Some(_) if !bare => Whose::Nobodys,
            _ => Whose::TheProjects,
        };
    }
    // Where another program had a release of that number, it may be that one: which of
    // them is not known.
    let anothers = programs
        .iter()
        .filter(|program| !is_main(program))
        .any(|program| program.iter().any(|release| number(&release.version) == number(installed)));
    let mains: Vec<_> = programs.iter().filter(is_main).collect();
    match mains[..] {
        [main] if !(bare && anothers) => of(main),
        // A release per system is one app, whichever of them it was.
        [_, _, ..] if pages(project, releases).is_empty() => {
            let theirs =
                releases.iter().filter(|one| mains.iter().any(|main| main.iter().any(|had| std::ptr::eq(*had, *one))));
            Whose::Of(theirs.collect())
        }
        [] if bare && pages(project, releases).is_empty() => Whose::TheProjects,
        _ => Whose::Nobodys,
    }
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

    #[test]
    fn a_file_that_two_programs_both_bring_does_not_make_them_one() {
        let shared = "completions.tar.gz";
        let of = |word: &str, releases: &[Release]| -> Vec<String> {
            let mine = of_word("ann/lamps", word, releases.to_vec()).unwrap();
            mine.into_iter().map(|release| release.version).collect()
        };
        // Whether both are called by their own name or only one is.
        for desk in ["lamps-desk-1.2.deb", "lamps-1.2.deb"] {
            let both = [
                release("cli-v2.0", &["lamps-cli-linux-amd64.tar.gz", shared]),
                release("desk-v1.2", &[desk, shared]),
                release("cli-v1.9", &["lamps-cli-linux-amd64.tar.gz", shared]),
            ];
            assert_eq!(programs(&both).len(), 2, "{desk}");
            assert_eq!(of("desk", &both), ["desk-v1.2"], "{desk}");
            assert_eq!(of("cli", &both), ["cli-v2.0", "cli-v1.9"], "{desk}");
        }
        // One that changed how it names its releases, and brings one file more, is one.
        let renamed = [release("v1.1", &["harbor.deb", shared]), release("harbor-app-1.0", &["harbor.deb"])];
        assert_eq!(programs(&renamed).len(), 1);
    }

    /// The releases that are an installed app's, by its version alone.
    fn mine(project: &str, releases: &[Release], installed: &str) -> Option<Vec<String>> {
        let names = |mine: Vec<&Release>| mine.into_iter().map(|release| release.version.clone()).collect();
        match whose(project, releases, installed) {
            Whose::TheProjects => Some(names(releases.iter().collect())),
            Whose::Of(mine) => Some(names(mine)),
            Whose::Nobodys => None,
        }
    }

    #[test]
    fn an_installed_app_is_never_taken_for_another_of_its_project() {
        // Its own releases are too far back to be among these.
        assert_eq!(mine("ente/ente", &ente()[1..3], "auth-v4.4.0"), None);
        assert_eq!(mine("ente/ente", &ente()[2..3], "auth-v4.4.0"), None);
        assert_eq!(mine("ente/ente", &ente(), "auth-v4.4.0").unwrap(), ["auth-v4.4.27"]);
        // A number says nothing: another of them may have had it too, further back.
        assert_eq!(mine("ente/ente", &ente(), "4.4.27"), None);
        assert_eq!(mine("ente/ente", &ente(), "9.9"), None);
        // Something beside them that no device takes changes nothing.
        let (cli, app) = (release("cli-v3.0", &["hbr-linux-amd64.zip"]), release("v1.2", &["harbor-1.2.deb"]));
        let beside = [release("code-v9.0", &["9.0.vsix"]), cli.clone(), app.clone()];
        assert_eq!(mine("ann/harbor", &beside, "cli-v2.0").unwrap(), ["cli-v3.0"]);
        // The main program goes by the project's name or by none.
        for old in ["v1.0", "harbor-v1.0", "release-1.0"] {
            assert_eq!(mine("ann/harbor", &beside, old).unwrap(), ["v1.2"], "{old}");
        }
        // (A number read from the program, which the command had, and one nobody had.)
        assert_eq!(mine("ann/harbor", &beside, "3.0"), None);
        assert_eq!(mine("ann/harbor", &beside, "0.9").unwrap(), ["v1.2"]);
        // Nor is the only one with a file for a device taken for the one that is missing.
        let others = [release("cli-v3.0", &["hbr-linux-amd64.zip"]), release("code-v9.0", &["9.0.vsix"])];
        for old in ["v1.0", "desktop-v1.0"] {
            assert_eq!(mine("ann/harbor", &others, old), None, "{old}");
        }
        let half = [
            release("photos-v3.0", &["app-release.apk"]),
            release("auth-v1.1", &["app-release.apk", "harbor-auth-1.1.deb"]),
        ];
        assert_eq!(mine("ann/harbor", &half, "auth-v1.0").unwrap(), ["auth-v1.1"]);
        // Once released together, and each by itself since.
        let since = [
            release("auth-v3.0", &["harbor-auth.apk"]),
            release("photos-v2.0", &["harbor-photos.apk"]),
            release("v1.0", &["harbor-photos.apk", "harbor-auth.apk"]),
        ];
        assert_eq!(mine("ann/harbor", &since, "photos-v2.0").unwrap(), ["photos-v2.0", "v1.0"]);
        let shared = "completions.tar.gz";
        let two = [
            release("cli-v2.0", &["lamps-cli-linux-amd64.tar.gz", shared]),
            release("desk-v1.2", &["app-x86_64.AppImage", shared]),
        ];
        assert_eq!(mine("ann/lamps", &two, "desk-v1.2").unwrap(), ["desk-v1.2"]);
        let named = [
            release("harbor-v3.0", &["harbor-linux-amd64.tar.gz", shared]),
            release("harbor-desktop-v1.0", &["harbor-desktop_1.0_amd64.deb", shared]),
        ];
        assert_eq!(mine("ann/harbor", &named, "harbor-desktop-v1.0").unwrap(), ["harbor-desktop-v1.0"]);
        // Files that are called alike, or by no name, say nothing: the releases' names do.
        for file in ["app-release.apk", "x86_64.AppImage"] {
            let alike = [release("photos-v3.0", &[file]), release("auth-v1.1", &[file])];
            assert_eq!(mine("ann/harbor", &alike, "auth-v1.0").unwrap(), ["auth-v1.1"], "{file}");
            let command = [release("cli-v3.0", &[file]), release("v1.1", &[file])];
            for old in ["v1.0", "v1.1"] {
                assert_eq!(mine("ann/harbor", &command, old).unwrap(), ["v1.1"], "{file}, {old}");
            }
        }
        // Only the command had a release lately: it is not the main program's next.
        assert_eq!(mine("ann/harbor", &[cli], "v1.0"), None);
    }

    #[test]
    fn a_project_named_after_two_programs_has_two() {
        assert_eq!(mine("ann/photos-auth", &[release("auth-v2.0", &["auth.apk"])], "photos-v1.0"), None);
    }

    #[test]
    fn one_app_goes_on_being_updated_however_its_releases_are_named() {
        let one =
            |version: &str, files: &[&str], installed: &str| mine("ann/harbor", &[release(version, files)], installed);
        for (now, old) in [("v2.0", "v1.0"), ("v2.0", "1.0"), ("v2.0", "harbor-1.0"), ("desktop-v2.0", "v1.0")] {
            assert_eq!(one(now, &["harbor.deb"], old).unwrap(), [now], "{old}");
        }
        // Named for a part of the project's name, on any site.
        let named = [release("harbor-v2.1", &["Harbor-2.1.AppImage"])];
        for old in ["2.0", "v1.0", "harbor-1.0"] {
            assert_eq!(mine("ann/harbor-app", &named, old).unwrap(), ["harbor-v2.1"], "{old}");
        }
        assert_eq!(mine("ann/harbor-app", &[release("v2.5", &["Harbor.AppImage"])], "harbor-1.0").unwrap(), ["v2.5"]);
        // By the project's name, its owner's and a device's together, on a site where only
        // a few releases are looked at; and by a name that is neither.
        for now in ["harbor-desktop-v2.0", "app-android-v2.0", "@ann/desktop@2.0"] {
            assert_eq!(one(now, &["harbor.deb"], "v1.0").unwrap(), [now]);
        }
        assert_eq!(one("studio-v2.1", &["studio.deb"], "2.0").unwrap(), ["studio-v2.1"]);
        let command = "harbor-cli-linux-amd64.tar.gz";
        let device = [
            release("harbor-v2.0", &["Harbor-2.0.apk", command]),
            release("harbor-android-v1.0", &["app-release.apk", command]),
        ];
        assert_eq!(mine("ann/harbor", &device, "harbor-android-v1.0").unwrap().len(), 2);
        // First the name changed, then the file.
        let steps = [
            release("studio-v3.0", &["studio.deb"]),
            release("studio-v2.0", &["harbor.deb"]),
            release("v1.0", &["harbor.deb"]),
        ];
        for old in ["2.0", "v1.0"] {
            assert_eq!(mine("ann/harbor", &steps, old).unwrap().len(), 3, "{old}");
        }
        // The files stayed the same while the name changed, twice over.
        let renamed = [release("borealis-2.0", &["harbor.deb"]), release("aurora-1.0", &["harbor.deb"])];
        assert_eq!(mine("ann/harbor", &renamed, "aurora-1.0").unwrap().len(), 2);
        let beside = release("v2.0", &["Harbor_x64-setup.exe", "harbor-cli-linux.tar.gz"]);
        let grown = [beside, release("app-v1.0", &["Harbor_x64-setup.exe", "Harbor.app.tar.gz"])];
        assert_eq!(mine("ann/harbor", &grown, "app-v1.0").unwrap().len(), 2);
        let thrice = [
            release("harbor-v3.0", &["Harbor-3.0.apk", command]),
            release("app-v2.0", &["app-release.apk", command]),
            release("v1.0", &["app-release.apk", command]),
        ];
        assert_eq!(mine("ann/harbor", &thrice, "v1.0").unwrap().len(), 3);
        // A command of its own beside the app, and the app's file renamed with the tags.
        let command = "lamp-cli-linux-amd64.tar.gz";
        let now = release("lamp-v2.0", &["Lamp-Desktop-2.0.deb", command]);
        let both = [now, release("v1.0", &["Lamp-1.0.deb", command])];
        assert_eq!(mine("ann/lamp", &both, "v1.0").unwrap().len(), 2);
        // A release per system, and only a number to go by.
        let phone = release("android-v3.1", &["harbor-3.1.apk"]);
        let both = [phone, release("desktop-v2.0", &["harbor-desk-2.0.deb"])];
        assert_eq!(mine("ann/harbor", &both, "1.0").unwrap().len(), 2);
    }
}
