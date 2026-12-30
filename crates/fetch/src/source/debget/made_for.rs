//! Makers who build a package for each release of Debian and Ubuntu say which in the
//! file's name ("veracrypt-1.26.31-Ubuntu-26.04-amd64.deb", "WineGUI-v5.1.0-noble.deb").
//! deb-get's entries know each maker's own way of saying it, in lines of shell that are not
//! run here: the names say it plainly enough.

use crate::asset::{classify, TargetArch};
use crate::model::Asset;

/// A release of Debian or Ubuntu by when it came out, as year and month: what is built
/// for one runs on those after it, mostly, and not on those before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MadeFor {
    ubuntu: bool,
    when: u32,
}

/// Names of releases, with whether it is Ubuntu's, and when it came out.
const NAMES: [(&str, bool, u32); 22] = [
    ("buster", false, 1907),          // (not shown)
    ("bullseye", false, 2108),        // (not shown)
    ("bookworm", false, 2306),        // (not shown)
    ("trixie", false, 2508),          // (not shown)
    ("forky", false, 2706),           // (not shown)
    ("xenial", true, 1604),           // (not shown)
    ("bionic", true, 1804),           // (not shown)
    ("focal", true, 2004),            // (not shown)
    ("groovy", true, 2010),           // (not shown)
    ("hirsute", true, 2104),          // (not shown)
    ("impish", true, 2110),           // (not shown)
    ("jammy", true, 2204),            // (not shown)
    ("kinetic", true, 2210),          // (not shown)
    ("lunar", true, 2304),            // (not shown)
    ("mantic", true, 2310),           // (not shown)
    ("noble", true, 2404),            // (not shown)
    ("oracular", true, 2410),         // (not shown)
    ("plucky", true, 2504),           // (not shown)
    ("questing", true, 2510),         // (not shown)
    ("resolute", true, 2604),         // (not shown)
    ("stonking", true, 2610),         // (not shown)
    ("sid", false, NEWER_THAN_KNOWN), // (not shown)
];

const NEWER_THAN_KNOWN: u32 = u32::MAX;

/// Debian's numbers, with when each came out.
const DEBIAN: [(&str, u32); 5] = [("10", 1907), ("11", 2108), ("12", 2306), ("13", 2508), ("14", 2706)];

impl MadeFor {
    /// The release a system is. None where its name is not known here: one newer than this
    /// list, or a system built on Debian with names of its own (Devuan).
    pub(super) fn system(ubuntu: bool, codename: &str) -> Option<MadeFor> {
        let (_, _, when) = NAMES.iter().find(|(name, ..)| *name == codename)?;
        Some(MadeFor { ubuntu, when: *when })
    }

    /// The release a file's name says it was built for, where it says one.
    fn said_by(file: &str) -> Option<MadeFor> {
        let file = file.to_lowercase();
        let words: Vec<&str> =
            file.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
        words.iter().enumerate().find_map(|(at, word)| {
            if let Some((_, ubuntu, when)) = NAMES.iter().find(|(name, ..)| name == word) {
                return Some(MadeFor { ubuntu: *ubuntu, when: *when });
            }
            // "ubuntu2604", or "ubuntu" and "26" and "04" with something between them.
            let system = ["ubuntu", "debian", "deb"].into_iter().find(|name| word.starts_with(name))?; // (not shown)
            let mut next = words[at + 1..].iter().copied();
            // ("deb" by itself is only what kind of file it is, whatever number follows.)
            let number = match &word[system.len()..] {
                "" if system == "deb" => return None, // (not shown)
                "" => next.next()?,
                joined => joined,
            };
            if system != "ubuntu" {
                let (_, when) = DEBIAN.iter().find(|(known, _)| *known == number)?;
                return Some(MadeFor { ubuntu: false, when: *when });
            }
            let month = next.next().filter(|month| matches!(*month, "04" | "10")).unwrap_or("04");
            let when = match number.len() {
                2 => format!("{number}{month}"),
                4 => number.to_string(),
                _ => return None,
            };
            // ("ubuntu64" is the processor.)
            when.parse().ok().filter(|when| (1400..3200).contains(when)).map(|when| MadeFor { ubuntu: true, when })
        })
    }

    /// How well a file for `file` suits this system, the higher the better; `None`: not at all.
    fn suits(self, file: Option<MadeFor>) -> Option<(u8, u32)> {
        match file {
            Some(file) if file == self => Some((3, 0)),
            // One for every release, as far as its name goes.
            None => Some((2, 0)),
            Some(file) if file.when > self.when => None,
            Some(file) => Some((u8::from(file.ubuntu == self.ubuntu), file.when)),
        }
    }

    /// Of files that differ in the release they were built for, those that suit this one
    /// best: chosen for each processor by itself, as not all have the same.
    pub(super) fn choose(self, assets: &mut Vec<Asset>) {
        let suits: Vec<(TargetArch, Option<(u8, u32)>)> = assets
            .iter()
            .map(|asset| {
                let arch = classify(&asset.name).map_or(TargetArch::Unknown, |info| info.arch);
                (arch, self.suits(MadeFor::said_by(&asset.name)))
            })
            .collect();
        let best = |arch: &TargetArch| suits.iter().filter(|(of, _)| of == arch).filter_map(|(_, suits)| *suits).max();
        let mut keep = suits.iter().map(|(arch, suits)| suits.is_some() && *suits == best(arch));
        assets.retain(|_| keep.next().unwrap_or(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Asset {
        Asset {
            name: name.to_string(),
            size: 1,
            url: String::new(),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        }
    }

    /// Files of real projects on deb-get's list, as they were named in December 2026.
    #[test]
    fn the_package_built_for_this_release_is_chosen() {
        let chosen = |ubuntu: bool, codename: &str, files: &[&str]| -> Vec<String> {
            let mut assets: Vec<Asset> = files.iter().map(|name| file(name)).collect();
            MadeFor::system(ubuntu, codename).expect(codename).choose(&mut assets);
            assets.into_iter().map(|asset| asset.name).collect()
        };
        let lact = [
            "lact-0.10.2-0.amd64.debian-12.deb",
            "lact-0.10.2-0.amd64.ubuntu-2404.deb",
            "lact-0.10.2-0.amd64.ubuntu-2604.deb",
        ];
        assert_eq!(chosen(true, "resolute", &lact), [lact[2]]);
        assert_eq!(chosen(true, "noble", &lact), [lact[1]]);
        assert_eq!(chosen(false, "bookworm", &lact), [lact[0]]);
        assert_eq!(chosen(true, "stonking", &lact), [lact[2]], "none for it: the newest before it");
        assert_eq!(MadeFor::system(false, "daedalus"), None, "not one of Debian's own names");
        assert!(chosen(true, "jammy", &lact).is_empty(), "all of them ask for newer libraries");

        let veracrypt = [
            "veracrypt-1.26.31-Debian-13-amd64.deb",
            "veracrypt-1.26.31-Ubuntu-24.04-amd64.deb",
            "veracrypt-1.26.31-Ubuntu-26.04-amd64.deb",
            "veracrypt-1.26.31-Ubuntu-26.04-arm64.deb",
        ];
        assert_eq!(chosen(true, "resolute", &veracrypt), [veracrypt[2], veracrypt[3]], "one for each processor");
        assert_eq!(chosen(false, "trixie", &veracrypt), [veracrypt[0]]);

        let winegui = ["WineGUI-v5.1.0-forky.deb", "WineGUI-v5.1.0-noble.deb", "WineGUI-v5.1.0-trixie.deb"];
        assert_eq!(chosen(true, "resolute", &winegui), [winegui[1]], "Ubuntu's own before Debian's");

        let bleachbit = ["bleachbit_6.0.6-0_all_ubuntu2204.deb", "bleachbit_6.0.6-0_all_debian12.deb"];
        assert_eq!(chosen(false, "trixie", &bleachbit), [bleachbit[1]]);

        // Names that say nothing of a release are left as they are.
        let others = ["trivy_0.77.0_Linux-64bit.deb", "fastfetch-linux-amd64.deb", "app-deb_12.1_amd64.deb"];
        assert_eq!(chosen(true, "resolute", &others), others);
        assert_eq!(MadeFor::said_by("app-ubuntu64.deb"), None, "that is a processor");
        assert_eq!(MadeFor::said_by("app-ubuntu-32.deb"), None);
        let one_marked = ["lightning_26.1_ubuntu2604_amd64.deb", "lightning_26.1_amd64.deb"];
        assert_eq!(chosen(false, "trixie", &one_marked), [one_marked[1]]);
        assert_eq!(chosen(true, "resolute", &one_marked), [one_marked[0]]);
    }
}
