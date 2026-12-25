//! What a person should be told about a program before they install it, where the
//! source that offers it says nothing.
//!
//! winget still has the chat app of a service that closed last year, Dolphin at a
//! version from 2016, and a "beta" older than the finished program beside it. On
//! Linux, where Windows programs can be set up through Proton, it also brings up
//! programs that look after Windows itself, or work through a driver that Proton does
//! not load: they install, and then cannot do what they are for.
//!
//! Nothing is hidden for this: the program is still listed, says what is the matter
//! with it, and stands after what does the same job here. Which programs, and who
//! says so, is kept by hand in `data/cautions.json`; that a test version is behind the
//! finished one is worked out from the two (`behind`).

use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::sync::OnceLock;

/// What is the matter with a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// The service it is for has closed.
    Closed,
    /// Its makers have another app in its place.
    Replaced,
    /// Its makers say they no longer look after it.
    Unmaintained,
    /// Its source has only an old version.
    Old,
    /// Someone else put up a copy of it, or a version they changed.
    Copy,
    /// It is a trial of a program that has to be bought.
    Trial,
    /// (On Linux, from here on.) It looks after Windows itself.
    Windows,
    /// It needs a driver of its own in Windows.
    Driver,
    /// It adds to another Windows program.
    Addon,
    /// People report trouble with it.
    Fails,
}

/// What a test version says that is older than the finished one.
pub const TEST_BEHIND: &str = "Out of date: this test version is older than the finished one.";

/// What one of several version lines says that a newer one is offered beside.
const OLDER_LINE: &str = "This is an older version of the app. A newer one is offered beside it.";

const OLD: &str = "Out of date: its makers have a newer version than the one offered here.";
const COPY: &str = "Not from its makers: this is someone else's copy of the app, or a version they changed.";
const TRIAL: &str = "It has to be bought: this is a trial.";
const FOR_WINDOWS: &str =
    "Made to look after Windows itself. Here it would see only the small copy of Windows it runs in.";
const DRIVER: &str = "It probably won't work here: it needs a Windows driver, which doesn't run on Linux.";
const ADDON: &str = "An add-on for another Windows program, which it won't find here.";
const FAILS: &str = "People report trouble with it on Linux. It may not work here.";

impl Why {
    /// In a sentence. (The words "no longer maintained" and "out of date" are what
    /// `advice::health` and a client's tiles know such a warning by.)
    pub fn sentence(self) -> &'static str {
        match self {
            Why::Closed => "No longer maintained: the service it is for has closed.",
            Why::Replaced => "No longer maintained: its makers have replaced it with another app.",
            Why::Unmaintained => "No longer maintained: its makers have stopped looking after it.",
            Why::Old => OLD,
            Why::Copy => COPY,
            Why::Trial => TRIAL,
            Why::Windows => FOR_WINDOWS,
            Why::Driver => DRIVER,
            Why::Addon => ADDON,
            Why::Fails => FAILS,
        }
    }

    /// Is it only so on Linux, for a program made for Windows?
    fn on_linux_only(self) -> bool {
        matches!(self, Why::Windows | Why::Driver | Why::Addon | Why::Fails)
    }
}

#[derive(Debug, Deserialize)]
struct Program {
    why: Why,
    ids: Vec<String>,
    /// The version that was looked at: a newer one at the source is not the old one.
    #[serde(default)]
    up_to: Option<String>,
    /// Who says so. Not shown: kept for whoever looks after the list.
    #[cfg_attr(not(test), allow(dead_code))]
    #[serde(default)]
    from: String,
}

fn parse(json: &str) -> Option<Vec<Program>> {
    #[derive(Deserialize)]
    struct File {
        programs: Vec<Program>,
    }
    serde_json::from_str::<File>(json).ok().map(|file| file.programs)
}

/// The bundled list. A broken file means no remarks, not a store that will not start.
fn programs() -> &'static [Program] {
    static LIST: OnceLock<Vec<Program>> = OnceLock::new();
    LIST.get_or_init(|| parse(include_str!("../data/cautions.json")).unwrap_or_default())
}

/// Does `known` name this id? One that ends in a dot stands for all that begin with it.
fn names(known: &str, id: &str) -> bool {
    match known.ends_with('.') {
        true => id.len() > known.len() && id.get(..known.len()).is_some_and(|start| start.eq_ignore_ascii_case(known)),
        false => id.eq_ignore_ascii_case(known),
    }
}

/// What is the matter with this app at this version on this device, if anything is.
pub fn of(id: &AppId, version: Option<&str>, platform: &Platform) -> Option<Why> {
    // (Said of a project, it is said of each app it publishes.)
    let (text, project) = (id.to_string(), id.of_whole_project().to_string());
    let newer = |program: &Program| match (&program.up_to, version) {
        (Some(up_to), Some(version)) => crate::version::is_newer(version, up_to),
        _ => false,
    };
    programs()
        .iter()
        .filter(|program| !program.why.on_linux_only() || platform.os == Os::Linux)
        .find(|program| {
            program.ids.iter().any(|known| names(known, &text) || names(known, &project)) && !newer(program)
        })
        .map(|program| program.why)
}

/// Say it on the app itself, beside what its source says.
pub fn note(app: &mut AppSummary, platform: &Platform) {
    if let Some(why) = of(&app.id, app.version.as_deref(), platform) {
        add(app, why.sentence());
    }
}

fn add(app: &mut AppSummary, said: &str) {
    match &mut app.warning {
        Some(warning) if warning.contains(said) => {}
        Some(warning) => *warning = format!("{warning} {said}"),
        None => app.warning = Some(said.to_string()),
    }
}

/// Does it say that a program made for Windows has trouble doing its job here?
pub fn not_for_linux(app: &AppSummary) -> bool {
    let said = app.warning.as_deref().unwrap_or("");
    [FOR_WINDOWS, DRIVER, ADDON, FAILS].iter().any(|sentence| said.contains(sentence))
}

/// Does it say that someone other than its makers put it up?
pub fn is_a_copy(app: &AppSummary) -> bool {
    app.warning.as_deref().is_some_and(|said| said.contains(COPY))
}

/// Take what is said of a program on Linux out of an app's other words: the sentence,
/// and the rest. See `advice::runs_line`.
pub fn on_linux(warning: &str) -> Option<(&'static str, String)> {
    let said = [FOR_WINDOWS, DRIVER, ADDON, FAILS].into_iter().find(|sentence| warning.contains(sentence))?;
    Some((said, warning.replacen(said, "", 1).split_whitespace().collect::<Vec<_>>().join(" ")))
}

/// Is it said of the app only that this source is behind, or that it is a trial? It is
/// the app all the same, and what someone who typed its name means.
pub fn still_the_app(warning: &str) -> bool {
    [OLD, TRIAL].contains(&warning)
}

/// The id of the finished program a winget id is a test version of:
/// `WinSCP.WinSCP` for `WinSCP.WinSCP.Beta`. Not a nightly or canary build: their
/// entries give one address for whatever is newest and a version nobody keeps up.
pub fn finished_of(id: &AppId) -> Option<AppId> {
    const TEST: &[&str] =
        &["beta", "rc", "alpha", "preview", "prerelease", "pre-release", "insiders", "insider", "eap", "dev"]; // (not shown)
    if id.source != SourceKind::Winget {
        return None;
    }
    let (finished, last) = id.key.rsplit_once('.')?;
    let is_test = TEST.contains(&last.to_lowercase().as_str());
    (is_test && finished.contains('.')).then(|| AppId::new(id.source, finished))
}

/// Say of a test version that the finished one is ahead of it, where that is so.
pub fn behind(app: &mut AppSummary, finished: Option<&str>) {
    if let (Some(test), Some(finished)) = (app.version.as_deref(), finished) {
        if crate::version::is_newer(finished, test) {
            add(app, TEST_BEHIND);
        }
    }
}

/// Say of a winget package that a newer one of the same app is there ("OpenJS.NodeJS.14"
/// beside today's Node.js), where one is among these ids and versions.
pub fn older_line(app: &mut AppSummary, all: &[(AppId, Option<String>)]) {
    if crate::merge::has_newer_sibling(app, all) {
        add(app, OLDER_LINE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: &str, version: &str, device: &str) -> Option<Why> {
        of(&AppId::parse(id).unwrap(), Some(version), &Platform::preset(device).unwrap())
    }

    #[test]
    fn what_is_said_of_a_project_is_said_of_each_app_it_publishes() {
        for id in programs().iter().flat_map(|program| &program.ids).filter(|id| id.starts_with("github:")) {
            for device in ["linux-x64-debian", "windows-x64"] {
                assert_eq!(at(&format!("{id}#desk"), "desk-v1", device), at(id, "desk-v1", device), "{id}");
            }
        }
        assert_eq!(at("github:Upload/ShareX#desk", "desk-v1", "windows-x64"), Some(Why::Copy));
        assert_eq!(at("github:ann/lamps#desk", "desk-v1", "windows-x64"), None);
    }

    #[test]
    fn the_list_is_sound() {
        let list = parse(include_str!("../data/cautions.json")).expect("the list can be read");
        assert!(list.len() > 30);
        let mut seen = std::collections::HashSet::new();
        for program in &list {
            assert!(!program.ids.is_empty() && !program.from.is_empty(), "{program:?}: who says so");
            for id in &program.ids {
                // (A beginning is tried as the beginning of an id: "winget:RevoUninstaller.x".)
                let whole = if id.ends_with('.') { format!("{id}x") } else { id.clone() };
                let whole = AppId::parse(&whole).unwrap_or_else(|| panic!("{id}"));
                assert!(crate::model::valid_key(whole.source, &whole.key), "{id}");
                assert!(seen.insert(id.to_lowercase()), "{id} is there twice");
                // (Or the project itself, where all it makes is for Windows.)
                let for_windows = matches!(whole.source, SourceKind::Winget | SourceKind::GitHub);
                assert!(!program.why.on_linux_only() || for_windows, "{id}");
            }
        }
    }

    #[test]
    fn a_closed_service_and_an_old_version_are_said_until_a_newer_one_comes() {
        assert_eq!(at("winget:Guilded.Guilded", "1.0", "windows-x64"), Some(Why::Closed));
        assert_eq!(at("winget:DolphinEmulator.Dolphin", "5.0", "windows-x64"), Some(Why::Old));
        assert_eq!(at("winget:DolphinEmulator.Dolphin", "2609", "windows-x64"), None, "winget caught up");
        assert_eq!(at("winget:RobRich999.Chromium_Clang.AVX2", "148.0.7759.0", "windows-x64"), Some(Why::Old));
        assert_eq!(at("winget:Docker.DockerDesktop", "4.1", "windows-x64"), None, "the Edge one is another");
        assert_eq!(at("winget:JetBrains.IntelliJIDEA", "2026.3.2", "windows-x64"), None);
    }

    #[test]
    fn what_looks_after_windows_is_told_apart_on_linux_only() {
        assert_eq!(at("winget:CPUID.CPU-Z", "2.1", "linux-x64-arch"), Some(Why::Driver));
        assert_eq!(at("winget:CPUID.CPU-Z", "2.1", "windows-x64"), None);
        assert_eq!(at("winget:Microsoft.PowerToys", "0.99", "linux-x64-arch"), Some(Why::Windows));
        assert_eq!(at("winget:Microsoft.VisualStudioCode", "1.151", "linux-x64-arch"), None);
        let mut app = AppSummary::new(AppId::parse("winget:Piriform.CCleaner.Slim").unwrap(), "CCleaner Slim");
        app.warning = Some("Something else.".into());
        note(&mut app, &Platform::preset("linux-x64-arch").unwrap());
        note(&mut app, &Platform::preset("linux-x64-arch").unwrap());
        assert!(not_for_linux(&app));
        assert_eq!(on_linux(app.warning.as_deref().unwrap()), Some((FOR_WINDOWS, "Something else.".to_string())));
    }

    #[test]
    fn a_test_version_older_than_the_finished_one_says_so() {
        let id = |text: &str| AppId::parse(text).unwrap();
        assert_eq!(finished_of(&id("winget:WinSCP.WinSCP.Beta")), Some(id("winget:WinSCP.WinSCP")));
        assert_eq!(finished_of(&id("winget:JetBrains.PyCharm")), None);
        assert_eq!(finished_of(&id("winget:Someone.Preview")), None, "that is its name");
        assert_eq!(finished_of(&id("winget:Microsoft.Edge.Canary")), None);
        let said = |test: &str, finished: &str| {
            let mut app = AppSummary::new(id("winget:WinSCP.WinSCP.Beta"), "WinSCP Beta");
            app.version = Some(test.to_string());
            behind(&mut app, Some(finished));
            app.warning.is_some()
        };
        assert!(said("6.6.1.beta", "6.7.2") && said("32.0.0-rc1", "33.0.3") && said("1.149.0", "1.151.1"));
        assert!(!said("6.8.0.beta", "6.7.2"));
        assert!(said("6.7.2-beta", "6.7.2"), "the finished version of the same number is newer");
    }
}
