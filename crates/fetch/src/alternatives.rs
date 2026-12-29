//! Apps that can stand in for a well-known one, by the word of two lists kept by
//! people who tried them: switching.software (CC BY-SA 4.0) and Awesome Privacy (CC0).
//!
//! `data/alternatives.json` is made from both by `scripts/alternatives.py`, with the ids
//! each app goes by here. Shown among the similar apps on a page (see `similar`), after
//! what the hand-kept groups say, with a credit to the lists the app is on.

use crate::alike::Member;
use crate::meta::{Credit, Matched, CC0, CC_BY_SA_4};
use crate::model::{AppId, AppSummary, SourceKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct List {
    /// The apps to go to.
    apps: Vec<Member>,
    instead: Vec<Instead>,
}

/// An app, and what the lists would have in its place.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Instead {
    /// What it is called: "Adobe Photoshop", "Photoshop".
    names: Vec<String>,
    /// Who makes it, as stores begin their names.
    makers: Vec<String>,
    /// The ids it is known by to go by.
    ids: Vec<String>,
    /// The lists that say so, each with its page.
    from: BTreeMap<String, String>,
    /// By the names they have among the apps, the most recommended first.
    apps: Vec<String>,
}

/// What can stand in for one app, and who says so.
#[derive(Debug, Clone)]
pub struct Found<'a> {
    pub apps: Vec<&'a Member>,
    pub credits: Vec<Credit>,
}

fn list() -> &'static List {
    static LIST: OnceLock<List> = OnceLock::new();
    LIST.get_or_init(|| List::parse(include_str!("../data/alternatives.json")))
}

/// What can stand in for this app, by any of its ids or by its name and who makes it.
/// `None` where the lists say nothing of it.
pub fn to(app: &AppSummary, ids: &[&AppId]) -> Option<Found<'static>> {
    list().to(app, ids)
}

/// Where an app is listed under the name its makers gave it, and not under one a
/// packager or anybody at all chose ("notion" is a window manager at Arch).
fn names_are_the_makers(kind: SourceKind) -> bool {
    use SourceKind::*;
    !(kind.is_forge()
        || matches!(kind, Pacman | Apt | Dnf | Zypper | Apk | Aur | Snap | OpenStore | Torrent | Own | FlatpakStore))
}

impl Instead {
    /// Is the app made by whoever makes this one? A name alone can be anybody's: a game
    /// called Line, somebody's messenger called Messenger.
    fn made_by(&self, app: &AppSummary) -> bool {
        // (winget's ids begin with who publishes it: `Valve.Steam`.)
        let publisher = match app.id.source {
            SourceKind::Winget => app.id.key.split('.').next().unwrap_or(""),
            _ => "",
        };
        let said = [app.author.as_str(), publisher].map(crate::merge::squashed);
        let theirs = |maker: &String| {
            let maker = crate::merge::squashed(maker);
            said.iter().any(|who| who.starts_with(&maker))
        };
        // (Homebrew names no maker, and lets in one program of a name.)
        self.makers.iter().any(theirs) || (app.id.source == SourceKind::Homebrew && app.author.is_empty())
    }
}

impl List {
    fn parse(json: &str) -> List {
        let mut list: List = serde_json::from_str(json).unwrap_or_default();
        for app in &mut list.apps {
            // Only ids the store could open are kept.
            app.ids.retain(|id| AppId::parse(id).is_some_and(|id| crate::model::valid_key(id.source, &id.key)));
        }
        list
    }

    fn to(&self, app: &AppSummary, ids: &[&AppId]) -> Option<Found<'_>> {
        let named = |instead: &&Instead| {
            let by_id = ids.iter().any(|id| {
                let id = id.to_string();
                instead.ids.iter().any(|known| known.eq_ignore_ascii_case(&id))
            });
            by_id
                || (names_are_the_makers(app.id.source)
                    && instead.names.iter().any(|name| name.eq_ignore_ascii_case(app.name.trim()))
                    && instead.made_by(app))
        };
        let instead = self.instead.iter().find(named)?;
        let apps: Vec<&Member> =
            instead.apps.iter().filter_map(|name| self.apps.iter().find(|app| app.name == *name)).collect();
        let credits = instead.from.iter().map(|(source, page)| {
            let licence = if source == "switching.software" { CC_BY_SA_4 } else { CC0 };
            Credit::of_list(source, page, licence, Matched::Named)
        });
        Some(Found { apps, credits: credits.collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> AppSummary {
        AppSummary::new(AppId::parse(id).unwrap(), name)
    }

    fn names(id: &str, name: &str) -> Vec<String> {
        let app = app(id, name);
        to(&app, &[&app.id]).map(|found| found.apps.iter().map(|app| app.name.clone()).collect()).unwrap_or_default()
    }

    #[test]
    fn the_bundled_list_is_whole() {
        let list = list();
        assert!(list.instead.len() > 100 && list.apps.len() > 70);
        for instead in &list.instead {
            assert!(!instead.makers.is_empty(), "{instead:?}");
            assert!(!instead.names.is_empty() && !instead.apps.is_empty() && !instead.from.is_empty(), "{instead:?}");
            for page in instead.from.values() {
                assert!(page.starts_with("https://"), "{page}");
            }
            for name in &instead.apps {
                let app = list.apps.iter().find(|app| app.name == *name);
                assert!(app.is_some_and(|app| !app.ids.is_empty()), "{name} has no id that can be opened");
                assert!(!instead.names.contains(name), "{name} is no alternative to itself");
            }
        }
    }

    #[test]
    fn an_app_is_known_by_its_id_or_by_the_name_its_makers_gave_it() {
        assert_eq!(names("play:com.whatsapp", "Whatever it is called here")[0], "Signal");
        let made_by = |id: &str, name: &str, author: &str| {
            let mut app = app(id, name);
            app.author = author.to_string();
            to(&app, &[&app.id]).is_some()
        };
        assert!(made_by("msstore:XPFD4T9N395QN6", "Adobe Photoshop", "Adobe Inc."));
        assert!(made_by("winget:Autodesk.Maya", "Maya", "") && made_by("brew:sketchup", "SketchUp", ""));
        // A name alone can be anybody's.
        assert!(!made_by("steam:1234567", "Line", "Some Studio") && !made_by("steam:1234567", "Line", ""));
        assert!(!made_by("play:com.example.messenger", "Messenger", "Example Apps"));
        assert!(!made_by("winget:Example.Pocket", "Pocket", ""));
        // Under a packager's name only by its id: at Arch "notion" is a window manager.
        assert!(names("pacman:notion", "notion").is_empty());
        assert!(names("github:somebody/discord", "discord").is_empty());
        assert!(names("flathub:org.example.Nothing", "Nothing known").is_empty());
    }

    #[test]
    fn whoever_recommends_them_is_credited() {
        let mut photoshop = app("msstore:XPFD4T9N395QN6", "Photoshop");
        photoshop.author = "Adobe Inc.".to_string();
        let credits = to(&photoshop, &[&photoshop.id]).unwrap().credits;
        let said: Vec<_> = credits.iter().map(|c| (c.source.as_str(), c.licence.as_str(), c.link.as_str())).collect();
        assert_eq!(
            said,
            [
                ("Awesome Privacy", "CC0 1.0", "https://github.com/Lissy93/awesome-privacy"),
                ("switching.software", "CC BY-SA 4.0", "https://switching.software/replaces/adobe-photoshop/"),
            ]
        );
        assert!(List::parse("not json").to(&photoshop, &[]).is_none());
    }
}
