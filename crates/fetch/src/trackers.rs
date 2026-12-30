//! Trackers in Android apps: code from companies that count, profile and advertise to the
//! people who use an app, told by the names it goes by.
//!
//! The list is Exodus Privacy's (`data/trackers.json`, made by `scripts/trackers.py`; see
//! `data/SOURCES.md`). It comes with Crumpet Fetch and is searched on the device: Exodus
//! Privacy is never asked about an app, so it learns of none.
//!
//! An app is looked at in two ways. Before it is fetched, by the parts its manifest names
//! ([`in_parts`]), for a few kilobytes: a tracker with a part of its own is seen, others
//! are not, so finding none there says nothing and is not said. Once it is on the device,
//! by every class in it ([`in_file`]), as Exodus Privacy does.
//!
//! What is found is code that is in the app. Whether it runs, and what it sends, is not
//! seen this way.

use crate::meta::{Credit, Matched, ODBL};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::OnceLock;

/// The trackers found in one app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trackers {
    /// By name. Empty only where the whole file was gone through.
    pub found: Vec<Tracker>,
    /// Every class in the file was gone through; else only what its manifest names, and
    /// there may be more.
    pub whole: bool,
    /// How many trackers were looked for.
    pub looked_for: usize,
    pub credit: Credit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracker {
    pub name: String,
    /// What it is for, in Exodus Privacy's words: "Analytics", "Advertisement",
    /// "Location", "Profiling", "Identification", "Crash reporting".
    #[serde(default)]
    pub kinds: Vec<String>,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(flatten)]
    tracker: Tracker,
    /// How the names of its code begin; one with a dot in front, what they have in them.
    code: Vec<String>,
}

/// The list, and where in it to look for a name: by its first two words.
struct List {
    all: Vec<Listed>,
    by_start: HashMap<String, Vec<(usize, usize)>>,
    /// Those that may be anywhere in a name.
    anywhere: Vec<(usize, usize)>,
}

/// The first two words of a name: `com.adjust` of `com.adjust.sdk.Adjust`.
fn start(name: &str) -> &str {
    let mut dots = name.match_indices('.').map(|(at, _)| at);
    dots.nth(1).map_or(name, |at| &name[..at])
}

fn list() -> &'static List {
    static LIST: OnceLock<List> = OnceLock::new();
    LIST.get_or_init(|| {
        // (A broken file means no list, not a program that will not start.)
        let all: Vec<Listed> = serde_json::from_str(include_str!("../data/trackers.json")).unwrap_or_default();
        let mut by_start: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut anywhere = Vec::new();
        for (index, listed) in all.iter().enumerate() {
            for (which, code) in listed.code.iter().enumerate() {
                match code.starts_with('.') {
                    true => anywhere.push((index, which)),
                    false => by_start.entry(start(code).to_string()).or_default().push((index, which)),
                }
            }
        }
        List { all, by_start, anywhere }
    })
}

/// Is `name` this code, or in it? `com.tune` is `com.tune.Tune`, and not `com.tunein.App`.
fn is(name: &str, code: &str) -> bool {
    match name.strip_prefix(code) {
        Some(rest) => code.ends_with('.') || rest.is_empty() || rest.starts_with(['.', '$']),
        None => false,
    }
}

/// The trackers in the list one name belongs to.
fn note(name: &str, found: &mut BTreeSet<usize>) {
    let list = list();
    let likely = list.by_start.get(start(name)).into_iter().flatten();
    found.extend(likely.filter(|(index, which)| is(name, &list.all[*index].code[*which])).map(|(index, _)| *index));
    let anywhere = list.anywhere.iter();
    found.extend(
        anywhere.filter(|(index, which)| name.contains(&list.all[*index].code[*which])).map(|(index, _)| *index),
    );
}

fn told(found: BTreeSet<usize>, whole: bool) -> Trackers {
    let list = list();
    Trackers {
        found: found.into_iter().map(|index| list.all[index].tracker.clone()).collect(),
        whole,
        looked_for: list.all.len(),
        credit: Credit::new(
            "Exodus Privacy", // (not shown)
            "https://reports.exodus-privacy.eu.org/trackers/",
            ODBL,
            Matched::File,
        ),
    }
}

/// The trackers whose parts an app's manifest names, or `None` where it names none:
/// there may be others in it all the same.
pub fn in_parts(contents: &crate::apk::Contents) -> Option<Trackers> {
    let mut found = BTreeSet::new();
    for name in &contents.parts {
        note(name, &mut found);
    }
    (!found.is_empty()).then(|| told(found, false))
}

/// The trackers in an app's file on this device, by every class in it: none found is said
/// too. `None` where it is no app that can be read.
pub fn in_file(file: &Path) -> Option<Trackers> {
    let mut found = BTreeSet::new();
    crate::apk::classes_in(file, &mut |name| note(name, &mut found))?;
    (!list().all.is_empty()).then(|| told(found, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_whole_and_every_name_on_it_finds_its_tracker() {
        let list = list();
        assert!(list.all.len() > 400, "{}", list.all.len());
        for listed in &list.all {
            for code in &listed.code {
                let name = format!("x{code}Name").replacen(if code.starts_with('.') { "" } else { "x" }, "", 1);
                let name = if code.ends_with('.') { name } else { code.clone() };
                let mut found = BTreeSet::new();
                note(&name, &mut found);
                let names: Vec<&str> = found.iter().map(|index| list.all[*index].tracker.name.as_str()).collect();
                assert!(names.contains(&listed.tracker.name.as_str()), "{name}: {names:?}");
            }
        }
    }

    #[test]
    fn a_name_that_only_begins_alike_is_not_the_tracker() {
        assert!(is("com.tune.Tune", "com.tune") && is("com.tune", "com.tune") && is("com.tune.A", "com.tune."));
        assert!(!is("com.tunein.App", "com.tune"));
        assert!(is("com.example.Ads$Loader", "com.example.Ads") && !is("com.example.AdsNot", "com.example.Ads"));
    }

    #[test]
    fn a_manifest_shows_some_trackers_and_a_file_all_of_them() {
        let contents = |parts: &[&str]| crate::apk::Contents {
            package: "org.example.app".into(),
            parts: parts.iter().map(|part| part.to_string()).collect(),
        };
        assert_eq!(in_parts(&contents(&[".Main", "org.example.app.Service"])), None, "none seen is not none there");
        let some = in_parts(&contents(&[".Main", "com.adjust.sdk.AdjustReferrerReceiver"])).unwrap();
        assert_eq!(some.found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Adjust"]);
        assert!(!some.whole && !some.found[0].kinds.is_empty());

        let file = std::env::temp_dir().join(format!("crumpet-trackers-{}.apk", std::process::id()));
        crate::apk::tests::apk_with(&file, &["org.example.app.Main"], &["com.adjust.sdk.Adjust", "org.acra.ACRA"]);
        let all = in_file(&file).unwrap();
        assert!(all.whole);
        assert_eq!(all.found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["ACRA", "Adjust"]);
        crate::apk::tests::apk_with(&file, &["org.example.app.Main"], &[]);
        assert_eq!(in_file(&file).unwrap().found, [], "none in the whole file is worth saying");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(in_file(&file), None);
    }
}
