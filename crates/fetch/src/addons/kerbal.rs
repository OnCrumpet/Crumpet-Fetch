//! What Kerbal Space Program's list of mods (CKAN) says of one: which of its files go where,
//! and which versions of the game it is for.
//!
//! By CKAN's description of its format
//! (<https://github.com/KSP-CKAN/CKAN/blob/master/Spec.md>), and where that leaves something
//! open, as CKAN's own program does it (`ModuleInstallDescriptor.cs`; MIT). \[Both read on
//! 2026-12-29.\]

use crate::model::AppId;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};

/// How a mod is put into the game.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Install {
    /// Which of its files go where.
    pub rules: Vec<Rule>,
    pub made_for: MadeFor,
    /// The mods that it can't be in the game with.
    pub conflicts: Vec<AppId>,
    /// For one that it needs, others that do as well where they are in the game already.
    pub instead: Vec<(AppId, AppId)>,
}

/// The versions of the game a mod is made for: from one to another, either of which may not be
/// said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeFor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// For just these. A mod that doesn't say so is taken to go with 1.12.5 where it names
    /// 1.12.3: what its maker had. (CKAN leaves this to each program.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strict: bool,
}

impl MadeFor {
    /// Is it for this version of the game (1.12.5)?
    pub fn fits(&self, game: &str) -> bool {
        let parts = |version: &str| -> Option<Vec<u32>> { version.split('.').map(|part| part.parse().ok()).collect() };
        let Some(game) = parts(game) else { return false };
        let within = |bound: &Option<String>, wanted: std::cmp::Ordering| {
            let Some(bound) = bound else { return true };
            let Some(mut bound) = parts(bound) else { return false };
            bound.truncate(if self.strict { 4 } else { 2 });
            // (1.12 is all of 1.12.x: compared as far as it is said.)
            let order = game[..bound.len().min(game.len())].cmp(&bound[..bound.len().min(game.len())]);
            order.is_eq() || order == wanted
        };
        within(&self.from, std::cmp::Ordering::Greater) && within(&self.to, std::cmp::Ordering::Less)
    }

    /// As it is said to a person.
    pub fn said(&self) -> String {
        match (&self.from, &self.to) {
            (Some(from), Some(to)) if from != to => format!("{from} to {to}"),
            (Some(one), _) | (_, Some(one)) => one.clone(),
            _ => String::new(),
        }
    }
}

/// One of CKAN's install directives. It names a file or folder of the mod's by its path
/// (`file`), by its name wherever it is (`find`) or by a pattern (`find_regexp`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_regexp: Option<String>,
    pub install_to: String,
    /// What the file or folder is called in the game.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub filter: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub filter_regexp: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub include_only: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub include_only_regexp: Vec<String>,
}

/// A word, or a list of them: CKAN's format has either in many places.
pub(crate) fn one_or_many<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<Either>::deserialize(from)? {
        None => Vec::new(),
        Some(Either::One(one)) => vec![one],
        Some(Either::Many(many)) => many,
    })
}

/// A rule, ready to be used.
struct Ready<'a> {
    rule: &'a Rule,
    /// Where it leads, from the game's folder.
    into: &'a str,
    source: Regex,
    filters: Vec<Regex>,
    only: Vec<Regex>,
}

/// The folders of the game that a mod may put files into, besides those in `GameData`. CKAN
/// also knows the game's own folder and those of its scenarios and missions: hardly a mod
/// uses them, and beside the game's program is no place for somebody's files.
const SHIPS: [&str; 6] = ["Ships", "Ships/VAB", "Ships/SPH", "Ships/Script", "Ships/@thumbs/VAB", "Ships/@thumbs/SPH"]; // (not shown)
/// Where the game's own parts are, which no mod is put among.
pub const GAMES_OWN: [&str; 2] = ["GameData/Squad", "GameData/SquadExpansion"]; // (not shown)
const GAME_DATA: &str = "GameData"; // (not shown)

impl Rule {
    /// What CKAN does with a mod that says nothing: its folder goes into `GameData`.
    pub fn usual(identifier: &str) -> Rule {
        Rule { find: Some(identifier.to_string()), install_to: GAME_DATA.to_string(), ..Rule::default() }
    }

    /// None for one that can't be followed here.
    fn ready(&self) -> Option<Ready<'_>> {
        let into = self.install_to.trim_end_matches('/');
        let in_data = into == GAME_DATA || into.strip_prefix(GAME_DATA).is_some_and(|rest| rest.starts_with('/'));
        let leads_out = into.split('/').any(|part| matches!(part, "" | "." | ".."));
        let below = |own: &&str| into.to_lowercase().starts_with(&own.to_lowercase());
        let among =
            GAMES_OWN.iter().any(|own| below(own) && matches!(into.as_bytes().get(own.len()), None | Some(b'/')));
        if leads_out || among || !(in_data || SHIPS.contains(&into)) {
            return None;
        }
        if self.name.as_ref().is_some_and(|name| name.contains(['/', '\\'])) {
            return None;
        }
        // (A small pattern can stand for a huge one: `regex` refuses those, and goes through
        // what it takes in a time that grows only with the text.)
        let pattern = |text: &str| Regex::new(text).ok();
        let all = |texts: &[String]| texts.iter().map(|text| pattern(text)).collect::<Option<Vec<_>>>();
        let named = |path: &str| regex::escape(path.trim_matches('/'));
        let source = match (&self.file, &self.find, &self.find_regexp) {
            (Some(file), None, None) => format!("(?i)^{}(/|$)", named(file)),
            (None, Some(name), None) => format!("(?i)(?:^|/){}(/|$)", named(name)),
            (None, None, Some(found)) => format!("(?i){found}"),
            _ => return None,
        };
        Some(Ready {
            rule: self,
            into,
            source: pattern(&source)?,
            filters: all(&self.filter_regexp)?,
            only: all(&self.include_only_regexp)?,
        })
    }
}

impl Ready<'_> {
    fn wants(&self, path: &str) -> bool {
        let named = |names: &[String]| {
            path.split('/').any(|part| names.iter().any(|name| name.to_lowercase() == part.to_lowercase()))
        };
        if named(&self.rule.filter) || self.filters.iter().any(|filter| filter.is_match(path)) {
            return false;
        }
        let everything = self.rule.include_only.is_empty() && self.only.is_empty();
        everything || named(&self.rule.include_only) || self.only.iter().any(|only| only.is_match(path))
    }

    /// Where a file that it names goes.
    fn leads(&self, path: &str) -> String {
        // The file or folder that is meant: the shortest beginning of the path that still is
        // named. What it is in is left away.
        let ends = path.match_indices('/').map(|(at, _)| at).rev();
        let named = ends.take_while(|end| self.source.is_match(&path[..*end])).last().unwrap_or(path.len());
        let start = path[..named].rfind('/').map_or(0, |at| at + 1);
        let inner = &path[start..];
        let below = inner.find('/').map_or("", |at| &inner[at + 1..]);
        let first = inner.split('/').next().unwrap_or_default();
        let renamed = self.rule.name.as_deref().filter(|name| !name.trim().is_empty());
        // (`GameData` of the mod's goes onto the game's, not into it.)
        let own = [GAME_DATA, "Ships", "Missions"].iter().any(|own| own.eq_ignore_ascii_case(first)); // (not shown)
        match renamed {
            Some(name) if below.is_empty() => format!("{}/{name}", self.into),
            Some(name) => format!("{}/{name}/{below}", self.into),
            None if own && !below.is_empty() => format!("{}/{below}", self.into),
            None => format!("{}/{inner}", self.into),
        }
    }
}

/// Can all of these be followed here?
pub fn can_follow(rules: &[Rule]) -> bool {
    !rules.is_empty() && rules.iter().all(|rule| rule.ready().is_some())
}

/// Where each of these files goes, by its place in the list and as a path from the game's
/// folder. None where a rule can't be followed, or names nothing that is there: the list and
/// the file don't go together then. (The paths are the mod's own, and are for whoever writes
/// them to check.)
pub fn places(rules: &[Rule], paths: &[String]) -> Option<Vec<(usize, String)>> {
    let mut found: Vec<(usize, String)> = Vec::new();
    for rule in rules {
        let rule = rule.ready()?;
        // By its name alone, the topmost of that name is meant.
        let at = |path: &String| rule.source.find(path).map(|found| found.start());
        let topmost = rule.rule.find.as_ref().and_then(|_| paths.iter().filter_map(at).min());
        let before = found.len();
        for (index, path) in paths.iter().enumerate() {
            let named = at(path).is_some_and(|at| topmost.is_none_or(|topmost| at == topmost));
            if named && rule.wants(path) {
                let to = rule.leads(path);
                if !found.contains(&(index, to.clone())) {
                    found.push((index, to));
                }
            }
        }
        if found.len() == before && !paths.iter().any(|path| at(path).is_some()) {
            return None;
        }
    }
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(json: &str) -> Vec<Rule> {
        serde_json::from_str(json).unwrap()
    }

    fn placed(json: &str, paths: &[&str]) -> Option<Vec<String>> {
        let paths: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
        Some(places(&rules(json), &paths)?.into_iter().map(|(_, to)| to).collect())
    }

    #[test]
    fn each_kind_of_rule_puts_files_where_ckan_does() {
        let some = |all: &[&str]| Some(all.iter().map(|one| one.to_string()).collect::<Vec<_>>());
        let files = ["Mod-1.2/GameData/Mod/a.cfg", "Mod-1.2/GameData/Mod/Plugins/a.dll", "Mod-1.2/Extras/Mod/b.cfg"];
        // By its name: the topmost, and nothing else of that name further in.
        let deeper = ["x/Mod/a.cfg", "x/y/Mod/b.cfg"];
        assert_eq!(placed(r#"[{"find":"mod","install_to":"GameData"}]"#, &deeper), some(&["GameData/Mod/a.cfg"]));
        // By its path, and a folder that is the game's own is not put into itself.
        let whole = r#"[{"file":"Mod-1.2/GameData","install_to":"GameData"}]"#;
        assert_eq!(placed(whole, &files), some(&["GameData/Mod/a.cfg", "GameData/Mod/Plugins/a.dll"]));
        // By a pattern, with another name, and without some of it.
        let dll = r#"[{"find_regexp":"Plugins/.*\\.DLL$","install_to":"GameData/Other","as":"b.dll"}]"#;
        assert_eq!(placed(dll, &files), some(&["GameData/Other/b.dll"]));
        let without = r#"[{"find":"Mod","install_to":"GameData","filter":"plugins"},{"file":"Mod-1.2/Extras/Mod/b.cfg","install_to":"Ships/VAB"}]"#;
        let mine = ["Mod/a.cfg", "Mod/Plugins/a.dll", "Mod-1.2/Extras/Mod/b.cfg"];
        assert_eq!(placed(without, &mine), some(&["GameData/Mod/a.cfg", "Ships/VAB/b.cfg"]));
        let pattern = r#"[{"find":"Mod","install_to":"GameData","filter_regexp":["\\.dll$"]}]"#;
        assert_eq!(placed(pattern, &mine[..2]), some(&["GameData/Mod/a.cfg"]));
        let only = r#"[{"find":"Mod","install_to":"GameData","include_only":["Plugins"]}]"#;
        assert_eq!(placed(only, &mine[..2]), some(&["GameData/Mod/Plugins/a.dll"]));
        let renamed = r#"[{"find":"Mod","install_to":"GameData","as":"New"}]"#;
        assert_eq!(placed(renamed, &mine[..2]), some(&["GameData/New/a.cfg", "GameData/New/Plugins/a.dll"]));
    }

    #[test]
    fn a_rule_that_leads_elsewhere_or_names_nothing_is_not_followed() {
        for (what, rule) in [
            ("the game's own folder", r#"[{"file":"a.dll","install_to":"GameRoot"}]"#),
            ("out of the game", r#"[{"file":"a.dll","install_to":"GameData/../.."}]"#),
            ("a folder that only begins alike", r#"[{"file":"a.dll","install_to":"GameDataX"}]"#),
            ("among the game's own", r#"[{"file":"a.dll","install_to":"GameData/squad/Parts"}]"#),
            ("saves", r#"[{"file":"a.dll","install_to":"Scenarios"}]"#),
            ("a name that is a path", r#"[{"file":"a.dll","install_to":"GameData","as":"../a.dll"}]"#),
            ("a pattern not known here", r#"[{"find_regexp":"(?<!x)a","install_to":"GameData"}]"#),
            ("two sources", r#"[{"file":"a.dll","find":"a.dll","install_to":"GameData"}]"#),
            ("none", "[]"),
        ] {
            assert!(!can_follow(&rules(rule)), "{what}");
            assert_eq!(placed(rule, &["a.dll"]), None, "{what}");
        }
        assert_eq!(placed(r#"[{"find":"Mod","install_to":"GameData"}]"#, &["Other/a.cfg"]), None);
    }

    #[test]
    fn a_mod_is_for_the_versions_it_names() {
        let made = |from: Option<&str>, to: Option<&str>, strict| MadeFor {
            from: from.map(str::to_string),
            to: to.map(str::to_string),
            strict,
        };
        assert!(made(Some("1.8"), Some("1.12"), false).fits("1.12.5"));
        assert!(made(None, None, true).fits("1.3.1"));
        assert!(!made(Some("1.8"), None, false).fits("1.7.3") && !made(None, Some("1.11"), false).fits("1.12.5"));
        // 1.9 is before 1.12, whatever the letters say.
        assert!(made(Some("1.9"), None, false).fits("1.12.5"));
        // The last number is not held to, unless the mod says that it is.
        assert!(made(Some("1.12.3"), Some("1.12.3"), false).fits("1.12.5"));
        assert!(!made(Some("1.12.3"), Some("1.12.3"), true).fits("1.12.5"));
        assert!(made(Some("1.12.3"), Some("1.12"), true).fits("1.12.5"));
        assert!(!made(Some("any"), None, false).fits("1.12.5") && !made(None, None, false).fits("unknown"));
        assert_eq!(made(Some("1.8"), Some("1.12"), false).said(), "1.8 to 1.12");
    }
}
