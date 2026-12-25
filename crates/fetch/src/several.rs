//! Which of a project's releases are of one and the same program.
//!
//! Some projects keep several programs in one place and name each release after the
//! one it is of: `desktop-v2025.11.2`, `cli-v2025.12.0`. Their version numbers have
//! nothing to do with each other: the higher one is no update of the other program.
//!
//! The words before the number tell them apart, and what the files are called decides:
//! a project that only changed how it names its releases (`app-1.0`, then `v1.1`) goes
//! on calling its files the same, and is one program all along.

use crate::model::Release;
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

/// The releases, program by program, each in the order they were given. One group for
/// nearly every project there is.
pub(crate) fn programs(releases: &[Release]) -> Vec<Vec<&Release>> {
    struct Group<'a> {
        labels: BTreeSet<String>,
        files: BTreeSet<String>,
        releases: Vec<(usize, &'a Release)>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for (at, release) in releases.iter().enumerate() {
        let label = label(&release.version);
        let files = release
            .assets
            .iter()
            .filter(|asset| asset.info.is_some() || crate::asset::classify(&asset.name).is_some())
            .filter_map(|asset| program(&asset.name));
        let mut group = Group { labels: [label].into(), files: files.collect(), releases: vec![(at, release)] };
        // Taken together with every group it has the label or a file's name in common with.
        let (same, others): (Vec<Group>, Vec<Group>) = groups
            .into_iter()
            .partition(|had| !had.labels.is_disjoint(&group.labels) || !had.files.is_disjoint(&group.files));
        for had in same {
            group.labels.extend(had.labels);
            group.files.extend(had.files);
            group.releases.extend(had.releases);
        }
        groups = others;
        groups.push(group);
    }
    // Releases without a file (a tag of the documentation) are no program to choose.
    groups.retain(|group| group.releases.iter().any(|(_, release)| !release.assets.is_empty()));
    // One whose files say nothing of whose they are is no program of its own.
    if groups.iter().any(|group| group.files.is_empty()) {
        return vec![releases.iter().collect()];
    }
    for group in &mut groups {
        group.releases.sort_by_key(|(at, _)| *at);
    }
    groups.sort_by_key(|group| group.releases[0].0);
    groups.into_iter().map(|group| group.releases.into_iter().map(|(_, release)| release).collect()).collect()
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
}
