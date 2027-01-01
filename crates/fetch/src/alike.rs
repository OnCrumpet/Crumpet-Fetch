//! Apps of the same kind, which someone looking for one would also want to be shown.
//!
//! A person who types "chrome" may be after Chromium, Brave or Ungoogled Chromium, and
//! none of those has "chrome" in its name, so no source's search brings them up. That
//! these belong together is a human judgement, kept by hand in `data/alike.json`. A
//! search that names one member of a group lists the others straight after it.
//!
//! This is not `related`, whose families are ways to use one service and are shown as
//! one app. These are different apps, each shown as itself.

use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::{FormFactor, Platform};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    /// What the members have in common: "Browsers built on Chromium".
    pub name: String,
    /// Other words for the job they do, beside those of the name: "sign", "merge".
    #[serde(default)]
    pub words: Vec<String>,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Member {
    pub name: String,
    #[serde(default)]
    pub summary: String,
    /// The ids it goes by, best first. Left out in the file for an app that
    /// `essentials` already has, and filled in from there.
    #[serde(default)]
    pub ids: Vec<String>,
    /// Other things a person types for it: "chrome" for Google Chrome.
    #[serde(default)]
    pub words: Vec<String>,
    /// Names of other programs it does the work of, which are not in the list: GIMP
    /// for "photoshop". Someone who typed one is shown that program first wherever a
    /// source has it, and these after it.
    #[serde(default)]
    pub stands_in: Vec<String>,
}

/// The bundled list. A broken file means no groups, not a store that will not start.
pub fn groups() -> &'static [Group] {
    static LIST: OnceLock<Vec<Group>> = OnceLock::new();
    LIST.get_or_init(|| parse(include_str!("../data/alike.json")))
}

pub fn parse(json: &str) -> Vec<Group> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        groups: Vec<Group>,
    }
    let mut groups = serde_json::from_str::<File>(json).map(|f| f.groups).unwrap_or_default();
    for group in &mut groups {
        for member in &mut group.members {
            if member.ids.is_empty() {
                if let Some(known) = crate::essentials::all().iter().find(|app| app.name == member.name) {
                    member.ids = known.ids.clone();
                    member.summary = known.summary.clone();
                }
            }
            // Only ids the store could open are kept.
            member.ids.retain(|id| AppId::parse(id).is_some_and(|id| crate::model::valid_key(id.source, &id.key)));
        }
        group.members.retain(|member| !member.name.trim().is_empty() && !member.ids.is_empty());
    }
    // One member alone has nothing to be shown beside.
    groups.retain(|group| group.members.len() > 1);
    groups
}

/// What a search names among these apps.
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    pub group: &'a Group,
    /// Which of its members.
    pub at: usize,
    /// It is not the member's own name that was typed but that of a program it stands
    /// in for ("photoshop").
    pub stands_in: bool,
}

/// The group a search names a member of, and which member: the words typed are that
/// member's name, one of its other words, or a program it stands in for, whatever the
/// spacing and capitals.
pub fn named<'a>(list: &'a [Group], query: &str) -> Option<Named<'a>> {
    let squash =
        |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
    let query = squash(query);
    // (One or two letters only as the very name of a member: "go", "r".)
    if query.len() < 3 && !list.iter().flat_map(|group| &group.members).any(|m| squash(&m.name) == query) {
        return None;
    }
    let has = |words: &[String]| words.iter().any(|word| squash(word) == query);
    list.iter().find_map(|group| {
        let at = group.members.iter().position(|m| squash(&m.name) == query || has(&m.words) || has(&m.stands_in))?;
        let member = &group.members[at];
        Some(Named { group, at, stands_in: squash(&member.name) != query && !has(&member.words) })
    })
}

/// A word without the ending that says who does it or when, so that "editor", "edit"
/// and "editing" are one word, and "player" is not "playlist". (The first four letters
/// were compared before, and "prime video" was a search for game launchers by "prim".)
pub(crate) fn stem(word: &str) -> String {
    const ENDINGS: &[&str] = &["ings", "ing", "ers", "er", "ors", "or", "ed", "es", "s", "e"]; // (not shown)
    let shorter = ENDINGS.iter().find_map(|end| word.strip_suffix(end).filter(|rest| rest.chars().count() >= 3));
    shorter.unwrap_or(word).to_string()
}

/// Words of a request that say nothing of the job: "take a screenshot", "free video
/// editor".
const ASKING: &[&str] = &[
    // (not shown)
    "take",
    "make",
    "get",
    "find",
    "want",
    "need",
    "how",
    "app",
    "apps",
    "program",
    "programs",
    "software",
    "tool",
    "tools",
    "free",
    "good",
    "simple",
    "easy",
    "some",
    "something",
    "online",
];

/// The group a search describes without naming any of its members: "edit a pdf",
/// "play music". Every telling word of the search must be one of the words for the
/// group's job, which are its name's and those the list gives it; what its members are
/// called does not count ("microsoft to do" is no search for an office suite). A
/// search of one word, or one that fits several groups, means none.
pub fn for_task<'a>(list: &'a [Group], query: &str) -> Option<&'a Group> {
    let stems = |text: &str| -> Vec<String> {
        let telling = crate::similar::telling_words(text);
        telling.iter().filter(|word| !ASKING.contains(&word.as_str())).map(|word| stem(word)).collect()
    };
    let asked = stems(query);
    if query.split_whitespace().count() < 2 || asked.is_empty() {
        return None;
    }
    let mut meant = list.iter().filter(|group| {
        let spoken = stems(&format!("{} {}", group.name, group.words.join(" ")));
        asked.iter().all(|word| spoken.contains(word))
    });
    let only = meant.next()?;
    meant.next().is_none().then_some(only)
}

impl Member {
    /// Is this app the member, at any of its sources?
    pub fn is(&self, id: &AppId) -> bool {
        let text = id.to_string();
        self.ids.iter().any(|known| known.eq_ignore_ascii_case(&text))
    }

    /// The version of it this device can use: the first id whose source applies here.
    pub fn here(&self, sources: &[SourceKind], platform: &Platform) -> Option<AppSummary> {
        // As with the essentials: a TV's build often goes by another name on Google
        // Play than the phone's, which is the one the list has.
        let on_tv = platform.form_factor == FormFactor::Tv;
        let here: Vec<AppId> = self
            .ids
            .iter()
            .filter_map(|id| AppId::parse(id))
            .filter(|id| !(on_tv && id.source == SourceKind::GooglePlay))
            .filter(|id| sources.contains(&id.source))
            .filter(|id| id.source != SourceKind::Recipe || crate::recipe::made_for(&id.key, platform))
            .collect();
        // On Linux a winget entry is the Windows build, run through Proton, and Google
        // Play's is Android's: only where nothing else has it.
        let borrowed = |id: &&AppId| {
            platform.os == crate::platform::Os::Linux
                && matches!(id.source, SourceKind::Winget | SourceKind::GooglePlay)
        };
        let id = here.iter().find(|id| !borrowed(id)).or(here.first())?.clone();
        let mut app = AppSummary::new(id, self.name.clone());
        app.summary = self.summary.clone();
        Some(app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_list_is_whole() {
        let raw: serde_json::Value = serde_json::from_str(include_str!("../data/alike.json")).unwrap();
        let written: usize =
            raw["groups"].as_array().unwrap().iter().map(|group| group["members"].as_array().unwrap().len()).sum();
        let kept: usize = groups().iter().map(|group| group.members.len()).sum();
        assert_eq!(kept, written, "a member has no usable id, or names an app the essentials do not have");
        for group in groups() {
            for member in &group.members {
                assert!(!member.summary.is_empty(), "{} says nothing about itself", member.name);
            }
        }
    }

    #[test]
    fn a_search_that_describes_a_job_means_the_group_that_does_it() {
        let meant = |query: &str| for_task(groups(), query).map(|group| group.name.as_str());
        // Editing a PDF is not reading one.
        assert_eq!(meant("edit a pdf"), Some("PDF editors"));
        assert_eq!(meant("pdf editor"), Some("PDF editors"));
        assert_eq!(meant("pdf reader"), Some("PDF readers"));
        assert_eq!(meant("play my music"), Some("Music players"));
        assert_eq!(meant("take a screenshot"), Some("Screenshot tools"));
        // One word is a name to look up, not a job; and words no group has mean none.
        assert_eq!(meant("pdf"), None);
        assert_eq!(meant("knit a scarf"), None);
        // An app's name with a word or its beginning in common is that app's name.
        for name in [
            "Google Keep",
            "Prime Video",
            "Clash of Clans",
            "Amazon Alexa",
            "MySQL Workbench",
            "Google Meet",
            "Free Download Manager",
            "Microsoft To Do",
            "Google Photos",
            "Proton Pass",
            "Home Assistant",
            "Snappy Driver Installer Origin",
            "Microsoft Authenticator",
            "Google Messages",
            "Clip Studio Paint",
        ] {
            assert_eq!(meant(name), None, "{name}");
        }
    }

    #[test]
    fn no_word_could_mean_two_of_them() {
        // "mullvad" is a browser and a VPN: a word like that names neither. And a word
        // under three letters is looked up only as a member's name.
        let squash = |text: &str| -> String {
            text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
        };
        let mut seen: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
        for member in groups().iter().flat_map(|group| &group.members) {
            // (One may stand in for another of its group where that is not to be had:
            // KeePassDX for KeePass on a phone.)
            let for_another = |name: &&String| groups().iter().any(|g| g.members.iter().any(|m| m.name == **name));
            let stands_in = member.stands_in.iter().filter(|name| !for_another(name));
            for word in std::iter::once(&member.name).chain(&member.words).chain(stands_in) {
                assert!(squash(word).len() >= 3 || *word == member.name, "{word} is too short to be looked up");
                let earlier = seen.insert(squash(word), &member.name);
                assert!(earlier.is_none_or(|name| name == member.name), "{word} names {earlier:?} and {}", member.name);
            }
        }
    }

    #[test]
    fn a_search_names_a_member_by_its_name_or_another_word_for_it() {
        let found = |query: &str| named(groups(), query).map(|named| named.group.members[named.at].name.as_str());
        assert_eq!(found("chrome"), Some("Google Chrome"));
        assert_eq!(found("Google  Chrome"), Some("Google Chrome"));
        assert_eq!(found("ungoogled-chromium"), Some("Ungoogled Chromium"));
        assert_eq!(found("librewolf"), Some("LibreWolf"));
        assert_eq!(found("Excel"), Some("Microsoft 365"), "what people call a part of it");
        assert_eq!(found("OpenOffice"), Some("LibreOffice"), "and what it stands in for");
        let stands_in = |query: &str| named(groups(), query).is_some_and(|named| named.stands_in);
        assert!(stands_in("Photoshop") && stands_in("LastPass") && !stands_in("chrome"));
        assert_eq!(found("google"), None, "part of a name is not the name");
        assert_eq!(found("browser"), None);
        assert_eq!(found("br"), None);
    }

    #[test]
    fn a_member_is_offered_from_the_first_source_this_device_has() {
        let group = named(groups(), "chromium").unwrap().group;
        let ungoogled = group.members.iter().find(|m| m.name == "Ungoogled Chromium").unwrap();
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let app = ungoogled.here(&[SourceKind::Aur, SourceKind::Flathub], &linux).unwrap();
        assert_eq!(app.id.to_string(), "flathub:io.github.ungoogled_software.ungoogled_chromium");
        assert_eq!(ungoogled.here(&[SourceKind::Aur], &linux).unwrap().id.source, SourceKind::Aur);
        assert!(
            ungoogled.here(&[SourceKind::FDroid], &linux).is_none(),
            "nothing for a device with none of its sources"
        );
        assert!(ungoogled.is(&AppId::parse("aur:Ungoogled-Chromium-Bin").unwrap()), "whatever the capitals");
    }
}
