//! Does It ARM: whether a Mac app or game runs natively on Apple's own chips, through
//! Rosetta 2 (Apple's translation of programs made for Intel), or was reported not to.
//!
//! * `GET https://raw.githubusercontent.com/ThatGuySam/doesitarm/master/README.md`: the list
//!   itself, some 1,400 apps, a line each: name, address, how it runs, where that was seen.
//!   (The website is made from it and is not read.)
//!
//! The list names no bundle ids and no makers. An app is a line of it only by its Homebrew
//! cask, the address of its code, its Steam id, or its exact name together with its website
//! or its maker (the maker being whose site the line links to). Never by name alone, and
//! not where two lines would do.
//!
//! No line says when it was written: some are of the last weeks, some of 2020, when hardly
//! anything ran natively. An app that was native then still is; one "not yet supported" may
//! have been for years. So that is said as a report that may be old ([`Runs::describe`]),
//! never as a certainty, and [`Report::said`] has the list's own words beside it.
//!
//! The list is under CC BY 4.0, which asks for its author, a link, the licence, and to say
//! what was changed: only the words before a line's links are taken, and sorted into [`Runs`].
//!
//! [Read on 2026-12-29: 1,431 lines, 333 KB (77 KB as sent).]

use super::{plain_name, wikidata::Identity, Credit, Ids, Known, Matched, CC_BY_4};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const LIST: &str = "https://raw.githubusercontent.com/ThatGuySam/doesitarm/master/README.md";
const NAME: &str = "Does It ARM"; // (not shown)
const PAGE: &str = "https://github.com/ThatGuySam/doesitarm#the-apps";
const AUTHORS: &str = "Sam Carlton and contributors"; // (not shown)
/// How long the list on disk is used before it is fetched again.
const KEPT_FOR: u64 = 4 * super::DAY;
/// Fewer lines than this are not the list: it moved, or is written another way now.
const AT_LEAST: usize = 200;

/// How an app runs on a Mac with one of Apple's chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Runs {
    /// Made for them.
    Native,
    /// Made for Intel, and translated by Rosetta 2.
    Rosetta,
    /// Reported not to run on them, at some time (see the module's words on age).
    ReportedNot,
}

impl Runs {
    /// In words for a person, no surer than the list is.
    pub fn describe(self) -> &'static str {
        match self {
            Runs::Native => "Made for Apple's chips",
            Runs::Rosetta => "Runs on Apple's chips through Rosetta 2",
            Runs::ReportedNot => "Was reported not to run on Apple's chips. The report may be old.",
        }
    }
}

/// What Does It ARM says of an app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub runs: Runs,
    /// The version it is native in, where the list names one ("13.5"): an older one may
    /// not be. Empty where it names none.
    pub since: String,
    /// The list's own words, in English ("Yes, works via Rosetta 2 translation"). They hold
    /// what [`Runs`] cannot: that only a beta is native, say.
    pub said: String,
    pub credit: Credit,
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Line {
    name: String,
    /// The address its name links to: the app's site, its code or a store's page.
    link: String,
    runs: Runs,
    since: String,
    said: String,
    /// Its Homebrew casks and Steam ids, from the links after it.
    casks: Vec<String>,
    steam: Vec<String>,
}

/// The list as it is kept on disk.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct List {
    read_at: u64,
    lines: Vec<Line>,
}

/// Whether this program runs on a Mac with one of Apple's chips.
pub fn here() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// What the app is looked up by, to tell when to do it again; `None` where there is nothing
/// but its name.
pub(super) fn inputs(known: &Known, ids: &Ids, identity: Option<&Identity>) -> Option<String> {
    let id = |slot: &Option<(String, Matched)>| slot.as_ref().map(|(id, _)| id.clone()).unwrap_or_default();
    let (sites, makers) = (sites(known, identity), makers(known, identity));
    let casks: Vec<&str> = casks(known).collect();
    let by = [casks.join(","), id(&ids.repository), id(&ids.steam), sites.join(","), makers.join(",")];
    by.iter().any(|one| !one.is_empty()).then(|| format!("{}|{}", known.name, by.join("|")))
}

/// What the list says of the app, or `None` where no line of it is surely this app's.
/// `dir` is where the list is kept between one app and the next.
pub(super) fn report(
    http: &dyn Http,
    dir: &Path,
    known: &Known,
    ids: &Ids,
    identity: Option<&Identity>,
    now: u64,
) -> Result<Option<Report>> {
    let lines = lines(http, dir, now)?;
    Ok(find(&lines, known, ids, identity).map(|(line, matched)| Report {
        runs: line.runs,
        since: line.since.clone(),
        said: line.said.clone(),
        credit: Credit { by: AUTHORS.to_string(), ..Credit::new(NAME, PAGE, CC_BY_4, matched) },
    }))
}

/// The list, from disk while that is recent enough.
fn lines(http: &dyn Http, dir: &Path, now: u64) -> Result<Vec<Line>> {
    // One at a time: two pages opened together fetch it once.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    // (The number goes up when more is read of a line.)
    let file = dir.join("doesitarm-1.json");
    let kept: List =
        std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    // (A clock that was ahead and was set right leaves a list from the future: read again.)
    if kept.lines.len() >= AT_LEAST && now.checked_sub(kept.read_at).is_some_and(|age| age < KEPT_FOR) {
        return Ok(kept.lines);
    }
    let lines = read(&super::get(http, LIST)?);
    if lines.len() < AT_LEAST {
        return Err(Error::Parse(format!("{LIST} is not the list it was"))); // (not shown)
    }
    let list = List { read_at: now, lines };
    if let Ok(text) = serde_json::to_vec(&list) {
        let _ = std::fs::create_dir_all(dir);
        // Beside it, then into place; named for this program, as another may do the same.
        let partial = file.with_extension(format!("{}.part", std::process::id()));
        if std::fs::write(&partial, text).and_then(|()| std::fs::rename(&partial, &file)).is_err() {
            let _ = std::fs::remove_file(&partial);
        }
    }
    Ok(list.lines)
}

/// The lines that say how an app runs. Those that say it is not known, or that it runs in a
/// virtual machine with Windows, say nothing of the Mac app and are left out.
fn read(text: &str) -> Vec<Line> {
    text.lines().filter_map(line).collect()
}

/// `* [Name](https://its.site) - ✅ Yes, Native Apple Silicon Support as of v1.2 - [Release Notes](…) …`
fn line(text: &str) -> Option<Line> {
    let (name, rest) = text.strip_prefix("* [")?.split_once("](")?;
    let (link, rest) = rest.split_once(") - ")?;
    // The words end where the links begin.
    let (words, links) = rest.split_at(rest.find("[").unwrap_or(rest.len()));
    let words = words.trim().trim_end_matches('-').trim_end();
    let icon = words.chars().next()?;
    // (Some of these signs are followed by one that asks for the coloured picture.)
    let said = words[icon.len_utf8()..].trim_start_matches('\u{fe0f}').trim();
    let runs = match icon {
        '✅' => Runs::Native,
        '✳' if said.to_lowercase().contains("rosetta") => Runs::Rosetta,
        // (Nor does it say anything of the chips that there is no Mac version at all.)
        '🚫' | '⏹' if !said.contains("No official macOS version") => Runs::ReportedNot, // (not shown)
        _ => return None,
    };
    let after = |all: &str, before: &str| -> Vec<String> {
        let ids = all.split(before).skip(1).map(|rest| rest.split([')', '/', '?', '#', ' ']).next().unwrap_or(""));
        ids.filter(|id| !id.is_empty()).map(str::to_string).collect()
    };
    Some(Line {
        name: name.trim().to_string(),
        link: link.trim().to_string(),
        runs,
        since: if runs == Runs::Native { since(said) } else { String::new() },
        said: said.chars().take(200).collect(),
        casks: after(links, "formulae.brew.sh/cask/"),
        steam: after(links, "store.steampowered.com/app/"),
    })
}

/// The version in "as of v13.5", "from v24.1" or "verified in v0.2.15"; not one said of
/// something else ("v3.5.12 works via Rosetta 2").
fn since(said: &str) -> String {
    let words: Vec<&str> = said.split_whitespace().collect();
    let version = words.windows(2).find_map(|pair| {
        let version = pair[1].trim_end_matches(['.', ',', ';', ')']);
        let version = version.strip_prefix('v').unwrap_or(version);
        (["of", "from", "in"].contains(&pair[0]) && version.starts_with(|c: char| c.is_ascii_digit()))
            .then(|| version.to_string())
    });
    version.unwrap_or_default()
}

/// The line that is this app's, and what says so. The surest way first; where a way finds
/// more than one line, the one with the app's name, else none at all.
fn find<'a>(lines: &'a [Line], known: &Known, ids: &Ids, identity: Option<&Identity>) -> Option<(&'a Line, Matched)> {
    let name = plain_name(&known.name);
    let named = |line: &Line| !name.is_empty() && plain_name(&line.name) == name;
    let pick = |fits: &dyn Fn(&Line) -> bool| -> Option<Option<&'a Line>> {
        let found: Vec<&Line> = lines.iter().filter(|line| fits(line)).collect();
        match found.as_slice() {
            [] => None,
            [only] => Some(Some(only)),
            several => {
                let named: Vec<&&Line> = several.iter().filter(|line| named(line)).collect();
                Some(if let [only] = named.as_slice() { Some(only) } else { None })
            }
        }
    };
    let casks: Vec<&str> = casks(known).collect();
    if let Some(found) = pick(&|line| line.casks.iter().any(|cask| casks.contains(&cask.as_str()))) {
        return found.map(|line| (line, Matched::Package));
    }
    if let Some((code, matched)) = &ids.repository {
        let code = code.to_lowercase();
        let same = |line: &Line| super::code_address(&line.link).is_some_and(|link| link.to_lowercase() == code);
        if let Some(found) = pick(&same) {
            return found.map(|line| (line, *matched));
        }
    }
    if let Some((app, matched)) = &ids.steam {
        // A line about something else may link to a game to show what it says: the name too.
        if let Some(found) = pick(&|line| named(line) && line.steam.contains(app)) {
            return found.map(|line| (line, *matched));
        }
    }
    let sites = sites(known, identity);
    let host = |line: &Line| super::domain(&line.link).filter(|host| !SHARED.iter().any(|shared| within(host, shared)));
    let same_site =
        |line: &Line| host(line).is_some_and(|host| sites.iter().any(|s| within(&host, s) || within(s, &host)));
    if let Some(found) = pick(&|line| named(line) && same_site(line)) {
        return found.map(|line| (line, Matched::NameAndWebsite));
    }
    // Whose site it is: a part of its host that is the maker's whole name (`panic.com`).
    let makers = makers(known, identity);
    let by_maker = |line: &Line| {
        host(line).is_some_and(|host| {
            let mut parts: Vec<&str> = host.split('.').collect();
            parts.pop();
            parts.iter().any(|part| part.len() > 2 && makers.iter().any(|maker| *maker == plain_name(part)))
        })
    };
    pick(&|line| named(line) && by_maker(line)).flatten().map(|line| (line, Matched::NameAndDeveloper))
}

/// Places where many makers' apps are: that two apps are there says nothing. (Their code's
/// address is compared whole, before.)
const SHARED: [&str; 14] = [
    "apps.apple.com",
    "itunes.apple.com",
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "sourceforge.net",
    "store.steampowered.com",
    "web.archive.org",
    "docs.google.com",
    "sites.google.com",
    "formulae.brew.sh",
    "setapp.sjv.io",
    "twitter.com",
    "youtube.com",
];

/// Whether `host` is `site` or a part of it (`help.elgato.com` of `elgato.com`).
fn within(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

fn casks(known: &Known) -> impl Iterator<Item = &str> {
    known.packages.iter().filter(|(repo, _)| repo == "homebrew_casks").map(|(_, name)| name.as_str())
}

/// The hosts of the app's own site, as its source and its Wikidata item give it.
fn sites(known: &Known, identity: Option<&Identity>) -> Vec<String> {
    let theirs = identity.map(|identity| identity.website.as_str());
    let mut sites: Vec<String> = known.website.as_deref().into_iter().chain(theirs).filter_map(super::domain).collect();
    sites.dedup();
    sites
}

/// Its makers' names, to compare, without what kind of company each is.
fn makers(known: &Known, identity: Option<&Identity>) -> Vec<String> {
    const KINDS: [&str; 10] = ["inc", "llc", "ltd", "limited", "gmbh", "corp", "corporation", "ab", "bv", "co"]; // (not shown)
    let theirs = identity.map(|identity| identity.developers.as_slice()).unwrap_or_default();
    let mut makers: Vec<String> = std::iter::once(&known.developer)
        .chain(theirs)
        .map(|maker| {
            let mut words: Vec<&str> = maker.split([' ', ',', '.']).filter(|word| !word.is_empty()).collect();
            while words.len() > 1 && words.last().is_some_and(|last| KINDS.contains(&last.to_lowercase().as_str())) {
                words.pop();
            }
            plain_name(&words.join(" "))
        })
        .filter(|maker| !maker.is_empty())
        .collect();
    makers.dedup();
    makers
}
