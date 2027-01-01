//! What goes in first: an app needs another one (its launcher, Steam, Flatpak, Python), a
//! client installs that, and then goes on with the app itself. The person presses once and
//! is never sent to get something.
//!
//! What a client does with it:
//!
//! 1. Before an install, ask [`missing`]; after one that failed, [`missing_after_all`].
//!    Either gives a [`First`]: what is needed, and what it can be had as here.
//! 2. [`Line::wait`] keeps what was to be installed, or whatever else was asked for.
//! 3. [`look_up`] finds the one to install, with the licences to be accepted for it. It is
//!    installed like any app, and may miss something in its turn: Battle.net on Linux
//!    needs Python, which waits in the same line.
//! 4. As an install ends, [`Line::done`] gives back what can go on now, and
//!    [`Line::let_go`] what cannot (it failed or was cancelled).
//!
//! Nothing here is about a window: the questions, the queue and the words on the page are
//! the client's.

use crate::install::Dirs;
use crate::{needs, winrun};
use crumpet_fetch::agreements::{self, Accepted, Agreement, How};
use crumpet_fetch::catalog::Catalog;
use crumpet_fetch::error::Error;
use crumpet_fetch::http::Http;
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::{AppDetails, AppId, AppSummary, InstallOption, SourceKind};
use crumpet_fetch::plan::{Action, InstallPlan};
use crumpet_fetch::platform::{Os, Platform};
use crumpet_fetch::retro::starts;
use crumpet_fetch::runrecipe;
use crumpet_fetch::source::steam;
use crumpet_fetch::told::{self, First, Helper, Told};

/// What people call a helper.
pub fn name_of(helper: Helper) -> &'static str {
    match helper {
        Helper::Steam => "Steam",
        Helper::Fuse => "FUSE",
        Helper::Browser => "Crumpet Browser",
        Helper::Python => "Python",
        Helper::Flatpak => "Flatpak",
        Helper::Snapd => "snapd",
        Helper::TorrentApp => "qBittorrent",
        Helper::PasswordPrompt => "polkit",
        Helper::GameMode => "GameMode",
        Helper::MangoHud => "MangoHud",
        Helper::Podman => "Podman",
    }
}

/// `helper`, and what to install for it on this device, whose `sources` are searched.
pub fn for_helper(helper: Helper, platform: &Platform, sources: &[SourceKind]) -> First {
    let any = match helper {
        Helper::Steam => {
            let mut any: Vec<AppId> = steam::steam_itself(platform, sources).into_iter().collect();
            // This system's own may not be in its repositories as they are set up (Arch's is
            // in one that is off to begin with, Fedora's in another project's): Flathub's
            // then, with Flatpak before it.
            let flathub = AppId::new(SourceKind::Flathub, "com.valvesoftware.Steam");
            if !needs::to_install(platform, Helper::Flatpak).is_empty() && !any.contains(&flathub) {
                any.push(flathub);
            }
            any
        }
        Helper::Browser => vec![AppId::new(SourceKind::GitHub, crumpet_fetch::source::web::BROWSER)],
        _ => needs::to_install(platform, helper),
    };
    First { name: name_of(helper).to_string(), any, ..First::default() }
}

/// What installing `id` from `option` cannot do without and is not on this device, where
/// that is known before it starts. `lacks_steam` is the client's word: it may be shown for
/// another device than the one it runs on.
pub fn missing(
    id: &AppId,
    option: &InstallOption,
    platform: &Platform,
    dirs: &Dirs,
    sources: &[SourceKind],
    lacks_steam: bool,
) -> Option<First> {
    if option.plan.action == Action::OpenStore && id.source == SourceKind::Steam {
        // (Not for its page on Steam's website, which any browser opens.)
        let through_steam = lacks_steam && option.asset.url.starts_with("steam://");
        return through_steam.then(|| for_helper(Helper::Steam, platform, sources));
    }
    needs::first(platform, dirs, option)
}

/// The same, from what an install that was under way stopped at. None where it stopped at
/// something else.
pub fn missing_after_all(error: &Error, platform: &Platform, sources: &[SourceKind]) -> Option<First> {
    let Error::Told(told) = error else { return None };
    match &told.action {
        told::Action::Install(helper) => Some(for_helper(*helper, platform, sources)),
        told::Action::InstallFirst(first) => Some(first.clone()),
        _ => None,
    }
}

/// The program that one of the person's own console games is started in and that is not here
/// ([`starts::Here::start`]), to be put in like any helper: [`look_up`] finds it, and once it
/// is here the game is started with what [`Catalog::players`] says then. None where nothing
/// to install would put it right.
pub fn for_own_game(missing: &starts::Missing) -> Option<First> {
    let get = missing.get()?;
    Some(First { name: get.name.to_string(), any: vec![get.app.clone()], ..First::default() })
}

/// What was found to install.
#[derive(Debug, Clone)]
pub struct Found {
    pub details: AppDetails,
    /// Its best file for this device.
    pub option: InstallOption,
    pub version: String,
    /// What to call it.
    pub name: String,
    /// The licences installing it accepts that the person has not accepted yet: to be read
    /// and accepted before it is installed.
    pub owed: Vec<Agreement>,
}

/// The first of `first`'s apps that a source here has a file of for this device. `pieces`
/// says what the run recipe of a Windows program puts in with it, by the app, and the
/// installer's name and address: their licences are owed too. Where the one to install comes
/// through Flatpak and there is none, the error's action is to put that in
/// ([`told::Action::Install`]), and this is asked again after it. The same for a Windows
/// program on a Linux without Python; the client then says that Windows programs are offered
/// (`Platform::offer_windows`) before it asks again. Where a source is on the device but
/// turned off, the action is to turn it on.
pub fn look_up(
    first: &First,
    catalog: &Catalog,
    accepted: &[Accepted],
    pieces: &dyn Fn(&AppId, &str, &str) -> Vec<String>,
) -> Result<Found, Box<Told>> {
    let (mut why, mut can_be_mended) = (None, None);
    let platform = &catalog.platform;
    for id in &first.any {
        if let Some(told) = goes_before(id, platform, platform.needs_python_for_windows()) {
            return Err(Box::new(told));
        }
        if id.source == SourceKind::Flathub && !needs::to_install(platform, Helper::Flatpak).is_empty() {
            let flatpak = told::Action::Install(Helper::Flatpak);
            return Err(Box::new(Told::new(crumpet_fetch::compat::NO_FLATPAK).action(flatpak)));
        }
        let details = match catalog.details(id) {
            Ok(details) => details,
            Err(e) => {
                why.get_or_insert(e.told(&first.name));
                continue;
            }
        };
        let Some(release) = details.release.clone().filter(|release| !release.options.is_empty()) else {
            // (What can be put right is said before what cannot.)
            if let Some(reason) = &details.unavailable_reason {
                let told = Told::new(reason.clone());
                match crumpet_fetch::compat::fix_for(reason) {
                    Some(fix) => drop(can_be_mended.get_or_insert(told.action(fix))),
                    None => drop(why.get_or_insert(told)),
                }
            }
            continue;
        };
        let fits = |option: &&InstallOption| {
            let built_for = crumpet_fetch::gog_titles::parts_of(&option.asset.url).map(|(_, system)| system);
            first.build.is_empty() || built_for == Some(first.build.as_str())
        };
        let Some(mut option) = release.options.iter().find(fits).cloned() else { continue };
        bring_flathub(id, &mut option);
        let name = match first.name.is_empty() {
            true => details.summary.name.clone(),
            false => first.name.clone(),
        };
        let owed = licences(&details.summary, &option, accepted, pieces);
        return Ok(Found { option, version: release.version, name, owed, details });
    }
    let nowhere = match first.name.as_str() {
        "" => "What it needs isn't in this device's sources.".to_string(),
        name => format!("{name} isn't in this device's sources."),
    };
    Err(Box::new(can_be_mended.or(why).unwrap_or_else(|| Told::new(nowhere))))
}

/// Python, where `id` is a Windows program and only that is missing for it to be offered.
fn goes_before(id: &AppId, platform: &Platform, needs_python: bool) -> Option<Told> {
    let missing = id.source == SourceKind::Winget && platform.os == Os::Linux && needs_python;
    missing.then(|| crate::said::windows_needs_python().told(""))
}

/// The licences installing this accepts that the person has not accepted yet: its own, and
/// those of the `pieces` its run recipe puts in (see [`look_up`]).
pub fn licences(
    app: &AppSummary,
    option: &InstallOption,
    accepted: &[Accepted],
    pieces: &dyn Fn(&AppId, &str, &str) -> Vec<String>,
) -> Vec<Agreement> {
    match option.plan.action {
        Action::WindowsApp => {
            let mut all = agreements::of_app(app, How::QuietInstaller);
            let pieces = pieces(&app.id, &option.asset.name, &option.asset.url);
            all.extend(pieces.iter().map(|piece| agreements::of_winetricks(piece)));
            agreements::not_yet(&all, accepted).into_iter().cloned().collect()
        }
        _ => owed_by_plan(app, &option.plan, accepted),
    }
}

/// What the run recipe that an install of this Windows program would follow puts in with it,
/// for [`licences`] and [`look_up`]: `name` and `url` are its installer's, `here` the
/// library's entry for it, and `system` as [`runrecipe::system_of`] names it. Asks the
/// published list, so not on the window's thread.
pub fn pieces_put_in(
    http: &dyn Http,
    dirs: &Dirs,
    system: &str,
    (id, here): (&AppId, Option<&InstalledApp>),
    name: &str,
    url: &str,
) -> Vec<String> {
    let (own, kept) = (dirs.config.join("run-recipes"), dirs.cache.join("run-recipes-kept.json"));
    let offers = runrecipe::offers_kept(http, &own, Some(&kept), name, url);
    // (One they chose before is followed again.)
    let folder = winrun::folder_for_app(dirs, &id.to_string(), here);
    let chosen = winrun::chosen_recipe(dirs, &folder, url);
    let picked = runrecipe::pick(&offers, chosen.as_deref(), system);
    picked.map(|offer| offer.recipe.winetricks.clone()).unwrap_or_default()
}

/// The licences this plan tells winget to accept that the person has not accepted yet, or
/// the terms an AI model's maker has for it.
pub fn owed_by_plan(app: &AppSummary, plan: &InstallPlan, accepted: &[Accepted]) -> Vec<Agreement> {
    if app.id.source == SourceKind::HuggingFace {
        return agreements::not_yet(&app.agreements, accepted).into_iter().cloned().collect();
    }
    if plan.action != Action::RunCommand || app.id.source != SourceKind::Winget {
        return Vec::new();
    }
    agreements::not_yet(&agreements::of_app(app, How::Winget), accepted).into_iter().cloned().collect()
}

/// Something that waits for an app to be installed.
#[derive(Debug)]
pub struct After<T> {
    /// The app it waits for, by its id: empty while that is being looked up.
    pub id: String,
    /// What people call that app.
    pub name: String,
    /// Where all of this was asked for (the page of an app, by its id), which shows how
    /// far it is. Empty where it was no page.
    pub page: String,
    /// The app whose install goes on then, by its id, where it is one.
    pub app: Option<String>,
    /// What goes on then.
    pub then: T,
    /// Tells it from the others while it has no `id`.
    pub key: u64,
}

/// Everything that waits for something to be installed first, in the order it was asked
/// for.
#[derive(Debug)]
pub struct Line<T> {
    waiting: Vec<After<T>>,
    keys: u64,
}

impl<T> Default for Line<T> {
    fn default() -> Self {
        Line { waiting: Vec::new(), keys: 0 }
    }
}

fn same(one: &str, other: &str) -> bool {
    !one.is_empty() && one.eq_ignore_ascii_case(other)
}

impl<T> Line<T> {
    /// `then` waits for `name`, asked for from `page`; `app` is the app whose install it
    /// is, if it is one. The key is for [`Line::found`].
    pub fn wait(&mut self, name: &str, page: &str, app: Option<String>, then: T) -> u64 {
        self.keys += 1;
        let (name, page) = (name.to_string(), page.to_string());
        self.waiting.push(After { id: String::new(), name, page, app, then, key: self.keys });
        self.keys
    }

    /// It was looked up: this is the app it waits for. False where it no longer waits.
    pub fn found(&mut self, key: u64, id: &str, name: &str) -> bool {
        let Some(after) = self.waiting.iter_mut().find(|after| after.key == key) else { return false };
        (after.id, after.name) = (id.to_string(), name.to_string());
        true
    }

    pub fn waits(&self, key: u64) -> bool {
        self.waiting.iter().any(|after| after.key == key)
    }

    /// What this page already waits for by that name.
    pub fn asked(&self, name: &str, page: &str) -> Option<&After<T>> {
        self.waiting.iter().find(|after| after.name == name && same(&after.page, page))
    }

    /// Does anything wait for this app?
    pub fn wants(&self, id: &str) -> bool {
        self.waiting.iter().any(|after| same(&after.id, id))
    }

    /// The page an install belongs to: that of whatever waits for it, else its own.
    pub fn page_of(&self, id: &str) -> String {
        self.waiting.iter().find(|after| same(&after.id, id)).map_or_else(|| id.to_string(), |after| after.page.clone())
    }

    /// What a page is waiting for now: the one asked for last, which the others wait for.
    pub fn of_page(&self, page: &str) -> Option<&After<T>> {
        self.waiting.iter().rfind(|after| same(&after.page, page))
    }

    /// Take this one out, for a question to be answered before it goes on.
    pub fn take(&mut self, key: u64) -> Option<After<T>> {
        let at = self.waiting.iter().position(|after| after.key == key)?;
        Some(self.waiting.remove(at))
    }

    /// This app is installed: what waited for it, to go on now.
    pub fn done(&mut self, id: &str) -> Vec<After<T>> {
        self.waiting.extract_if(.., |after| same(&after.id, id)).collect()
    }

    /// This app is not to be had after all: what waited for it, then what waited for that,
    /// to be let go of. The last is what was asked for to begin with.
    pub fn let_go(&mut self, id: &str) -> Vec<After<T>> {
        let mut gone = self.done(id);
        let mut at = 0;
        while at < gone.len() {
            let next = gone[at].app.clone();
            gone.extend(next.map(|id| self.done(&id)).unwrap_or_default());
            at += 1;
        }
        gone
    }

    /// Everything a page waits for, to be let go of. What another page needs as well stays,
    /// and is that page's from now on.
    pub fn let_go_of_page(&mut self, page: &str) -> Vec<After<T>> {
        let mut gone: Vec<After<T>> = self.waiting.extract_if(.., |after| same(&after.page, page)).collect();
        loop {
            let shared = gone.iter().enumerate().find_map(|(at, after)| {
                let app = after.app.as_deref()?;
                let other = self.waiting.iter().find(|other| same(&other.id, app))?;
                Some((at, other.page.clone()))
            });
            let Some((at, page)) = shared else { return gone };
            let mut kept = gone.remove(at);
            kept.page = page;
            self.waiting.push(kept);
        }
    }

    /// Would this app still be waited for, or something that waits for it, if this page let
    /// go of all it waits for?
    pub fn needed_elsewhere(&self, id: &str, page: &str) -> bool {
        self.waiting.iter().filter(|after| same(&after.id, id)).any(|after| {
            let on = after.app.as_deref().filter(|app| !same(app, id));
            !same(&after.page, page) || on.is_some_and(|app| self.needed_elsewhere(app, page))
        })
    }

    /// Everything that waits for this app.
    pub fn waiting_for<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a After<T>> {
        self.waiting.iter().filter(move |after| same(&after.id, id))
    }

    /// What people call this app, where something waits for it.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.waiting.iter().find(|after| same(&after.id, id)).map(|after| after.name.as_str())
    }
}

/// Flatpak has nowhere to take apps from on most systems: where it goes in for an app, Flathub
/// goes in with it, for the one password. Its address says so to `install::execute`. (Someone
/// who installs Flatpak from its own page gets Flatpak alone.)
fn bring_flathub(id: &AppId, option: &mut InstallOption) {
    if id.key == "flatpak" && option.plan.action == Action::RunCommand {
        option.asset.url = crate::install::FLATHUB_REPO.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// World of Warcraft waits for Battle.net, which turns out to wait for Python.
    fn line() -> Line<&'static str> {
        let mut line = Line::default();
        let game = "launcher:battle-net/wow";
        let key = line.wait("Battle.net", game, Some(game.to_string()), "the game");
        assert_eq!(line.of_page(game).unwrap().name, "Battle.net");
        assert!(line.found(key, "winget:Blizzard.BattleNet", "Battle.net"));
        let page = line.page_of("winget:blizzard.battlenet");
        assert_eq!(page, game, "whatever the launcher needs is shown on the game's page");
        let key = line.wait("Python", &page, Some("winget:Blizzard.BattleNet".to_string()), "the launcher");
        assert!(line.found(key, "apt:python3", "Python"));
        line
    }

    #[test]
    fn each_goes_on_as_what_it_waited_for_is_in() {
        let mut line = line();
        assert_eq!(line.of_page("launcher:battle-net/wow").unwrap().name, "Python", "what is going in now");
        let done = line.done("apt:python3");
        assert_eq!(done.iter().map(|after| after.then).collect::<Vec<_>>(), ["the launcher"]);
        assert!(line.wants("winget:Blizzard.BattleNet"), "the game still waits");
        assert_eq!(line.done("winget:Blizzard.BattleNet")[0].then, "the game");
        assert!(line.of_page("launcher:battle-net/wow").is_none());
    }

    #[test]
    fn what_fails_lets_go_of_everything_that_waited_for_it() {
        let mut line = line();
        line.wait("Steam", "steam:570", Some("steam:570".to_string()), "another game");
        let gone: Vec<&str> = line.let_go("apt:python3").into_iter().map(|after| after.then).collect();
        assert_eq!(gone, ["the launcher", "the game"], "what was asked for comes last");
        assert!(line.of_page("steam:570").is_some(), "and nothing else");
        // Not looked up yet, it has no id: nothing is taken for it by an empty one.
        assert!(line.done("").is_empty() && line.let_go("").is_empty());
        assert_eq!(line.let_go_of_page("steam:570").len(), 1);
    }

    /// What one's own game waits for is found and put in like any other helper.
    #[test]
    fn the_program_a_game_of_ones_own_is_missing_is_put_in_first() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-debian").unwrap());
        let here = starts::Here::demo();
        let shelf = crumpet_fetch::demo::games::own_games();
        let first = |key: &str| {
            let game = shelf.games.iter().find(|game| game.system.key == key).unwrap();
            for_own_game(&here.start(&Default::default(), game, false).unwrap_err())
        };
        let glassbox = first("gc").unwrap();
        assert_eq!((glassbox.name.as_str(), glassbox.any.len()), ("Glassbox", 1));
        let found = look_up(&glassbox, &catalog, &[], &|_, _, _| Vec::new()).unwrap();
        assert_eq!(found.details.summary.name, "Glassbox");
        assert!(first("psx").is_none(), "a file that is missing is nothing to install");
    }

    #[test]
    fn an_error_names_what_to_put_in() {
        let arch = Platform::preset("linux-x64-arch").unwrap();
        let sources = [SourceKind::Pacman];
        let python = crate::said::needs("x", "y", Helper::Python);
        let first = missing_after_all(&python, &arch, &sources).unwrap();
        assert_eq!((first.name.as_str(), first.any[0].to_string().as_str()), ("Python", "pacman:python"));
        let steam = crate::said::needs("x", "y", Helper::Steam);
        assert_eq!(missing_after_all(&steam, &arch, &sources).unwrap().any[0].to_string(), "pacman:steam");
        assert!(missing_after_all(&Error::Cancelled, &arch, &sources).is_none());
    }

    /// Steam where there is no Flatpak: Flathub's, with Flatpak before it. Ubuntu's own is
    /// refused without another kind of processor switched on; Arch's is in a repository that
    /// may be off.
    #[test]
    fn steam_comes_through_flatpak_where_this_systems_own_cannot_be_had() {
        let any = |preset: &str, own: SourceKind, flatpak: bool| {
            let mut platform = Platform::preset(preset).unwrap();
            platform.linux.as_mut().unwrap().flatpak = flatpak;
            let mut sources = vec![own];
            sources.extend(flatpak.then_some(SourceKind::Flathub));
            let first = for_helper(Helper::Steam, &platform, &sources);
            (platform, first.any.iter().map(AppId::to_string).collect::<Vec<_>>().join(" "))
        };
        let flathub = "flathub:com.valvesoftware.Steam";
        let (ubuntu, there) = any("linux-x64-debian", SourceKind::Apt, false);
        assert_eq!(there, flathub);
        assert_eq!(any("linux-x64-arch", SourceKind::Pacman, false).1, format!("pacman:steam {flathub}"));
        assert_eq!(any("linux-x64-debian", SourceKind::Apt, true).1, flathub);
        // Looked up, it says what goes in before it.
        let http = std::sync::Arc::new(crumpet_fetch::demo::DemoHttp);
        let catalog = Catalog::new(ubuntu.clone(), http, Default::default());
        let first = for_helper(Helper::Steam, &ubuntu, &[SourceKind::Apt]);
        let told = look_up(&first, &catalog, &[], &|_, _, _| Vec::new()).unwrap_err();
        assert_eq!(told.action, told::Action::Install(Helper::Flatpak));
        // Installing a game needs it; its page on the web, where it is bought, does not.
        let (game, dirs) = (AppId::new(SourceKind::Steam, "440"), Dirs::for_current_user());
        let option = |url: &str| {
            let info = crumpet_fetch::asset::AssetInfo {
                format: crumpet_fetch::asset::Format::StoreApp,
                os: crumpet_fetch::asset::TargetOs::Known(crumpet_fetch::platform::Os::Linux),
                arch: crumpet_fetch::asset::TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            };
            let asset = crumpet_fetch::model::Asset {
                name: "440".to_string(),
                size: 0,
                url: url.to_string(),
                digest: None,
                info: Some(info.clone()),
                adds_source: None,
                classic: false,
            };
            let plan = crumpet_fetch::plan::plan(&asset, &info, &ubuntu);
            let verdict = crumpet_fetch::compat::evaluate(&info, &ubuntu);
            InstallOption { asset, info, verdict, plan }
        };
        let needs = |url: &str| missing(&game, &option(url), &ubuntu, &dirs, &[SourceKind::Apt], true).is_some();
        assert!(needs("steam://install/440") && !needs("https://store.steampowered.com/app/440"));
        // Flathub goes in with Flatpak, and with nothing else.
        let after = |app: &str, action: Action| {
            let mut option = option("https://packages.example.org/");
            option.plan.action = action;
            bring_flathub(&AppId::new(SourceKind::Apt, app), &mut option);
            option.asset.url == crate::install::FLATHUB_REPO
        };
        assert!(after("flatpak", Action::RunCommand));
        assert!(!after("python3", Action::RunCommand) && !after("flatpak", Action::ShowCommand));
    }

    /// Two pages need Battle.net, which itself waits for Python. Cancelled on one of them,
    /// both go on for the other.
    #[test]
    fn what_another_page_needs_too_is_not_let_go_of() {
        let mut line = line();
        let other = "launcher:battle-net/hearthstone";
        assert!(!line.needed_elsewhere("apt:python3", "launcher:battle-net/wow"));
        let key = line.wait("Battle.net", other, Some(other.to_string()), "the other game");
        assert!(line.found(key, "winget:Blizzard.BattleNet", "Battle.net"));
        assert!(line.needed_elsewhere("apt:python3", "launcher:battle-net/wow"));
        let gone = line.let_go_of_page("launcher:battle-net/wow");
        assert_eq!(gone.iter().map(|after| after.then).collect::<Vec<_>>(), ["the game"]);
        assert_eq!(line.of_page(other).unwrap().name, "Python");
        let python = line.of_page(other).unwrap().id.clone();
        assert_eq!(line.done(&python).len(), 1);
        assert_eq!(line.done("winget:Blizzard.BattleNet")[0].then, "the other game");
    }

    #[test]
    fn a_models_own_terms_are_owed_until_they_are_accepted() {
        let mut app = AppSummary::new(AppId::new(SourceKind::HuggingFace, "heronmark/Heron-3B"), "Heron");
        let terms = Agreement { key: "heron".into(), name: "Heron's terms".into(), url: "https://example.com".into() };
        app.agreements = vec![terms.clone()];
        let plan = InstallPlan { action: Action::AiModel, verb: "Install".into(), steps: Vec::new(), command: None };
        assert_eq!(owed_by_plan(&app, &plan, &[]), std::slice::from_ref(&terms));
        let accepted = Accepted { agreement: terms, on: "2026-12-29".into() };
        assert_eq!(owed_by_plan(&app, &plan, &[accepted]), []);
    }

    /// A source with one app, `key`, that installs from these files.
    struct Shelf(SourceKind, &'static str, Vec<crumpet_fetch::model::Asset>);

    impl crumpet_fetch::source::Source for Shelf {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> crumpet_fetch::Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> crumpet_fetch::Result<AppSummary> {
            match key.eq_ignore_ascii_case(self.1) {
                true => Ok(AppSummary::new(AppId::new(self.0, self.1), "Its page's name")),
                false => Err(Error::NotFound(key.to_string())),
            }
        }
        fn releases(&self, _: &str) -> crumpet_fetch::Result<Vec<crumpet_fetch::model::Release>> {
            Ok(vec![crumpet_fetch::model::Release {
                version: "1".to_string(),
                published: String::new(),
                prerelease: false,
                downloads: None,
                notes: String::new(),
                assets: self.2.clone(),
            }])
        }
    }

    fn file(name: &str, url: &str, format: crumpet_fetch::asset::Format, os: Os) -> crumpet_fetch::model::Asset {
        let info = crumpet_fetch::asset::AssetInfo {
            format,
            os: crumpet_fetch::asset::TargetOs::Known(os),
            arch: crumpet_fetch::asset::TargetArch::Unknown,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        };
        let (name, url) = (name.to_string(), url.to_string());
        crumpet_fetch::model::Asset { name, url, info: Some(info), ..Default::default() }
    }

    fn found(
        first: First,
        platform: &Platform,
        shelves: Vec<Shelf>,
        accepted: &[Accepted],
    ) -> Result<Found, Box<Told>> {
        let shelves = shelves.into_iter().map(|shelf| std::sync::Arc::new(shelf) as _).collect();
        let http = std::sync::Arc::new(crumpet_fetch::demo::DemoHttp);
        let catalog = Catalog::with_sources(platform.clone(), http, shelves, Default::default());
        look_up(&first, &catalog, accepted, &|_, _, _| vec!["corefonts".to_string()])
    }

    fn one_of(name: &str, any: &[&str]) -> First {
        let any = any.iter().map(|id| AppId::parse(id).unwrap()).collect();
        First { name: name.to_string(), any, ..First::default() }
    }

    /// What is found comes with the licences that nobody has accepted yet, whoever installs it.
    #[test]
    fn what_is_found_says_whose_licence_is_still_to_be_accepted() {
        use crumpet_fetch::asset::Format;
        let windows = Platform::preset("windows-x64").unwrap();
        let steam = || {
            Shelf(SourceKind::Winget, "Valve.Steam", vec![file("Valve.Steam", "", Format::WingetPackage, Os::Windows)])
        };
        let first = || one_of("Steam", &["winget:Gone.App", "winget:Valve.Steam"]);
        // (The first is not to be had: the next one is.)
        let one = found(first(), &windows, vec![steam()], &[]).unwrap();
        assert_eq!((one.name.as_str(), one.details.summary.id.to_string().as_str()), ("Steam", "winget:Valve.Steam"));
        assert_eq!(one.owed.len(), 1, "winget accepts it for the person");
        let yes: Vec<Accepted> =
            one.owed.iter().map(|owed| Accepted { agreement: owed.clone(), on: String::new() }).collect();
        assert!(found(first(), &windows, vec![steam()], &yes).unwrap().owed.is_empty());
        // Through Proton: the installer's own, and those of the pieces its recipe puts in.
        let mut linux = Platform::preset("linux-x64-debian").unwrap();
        linux.linux.as_mut().unwrap().windows = true;
        let setup = file("Setup.exe", "https://example.org/Setup.exe", Format::Exe, Os::Windows);
        let shelf = Shelf(SourceKind::GitHub, "maker/launcher", vec![setup]);
        let one = found(one_of("", &["github:maker/launcher"]), &linux, vec![shelf], &[]).unwrap();
        assert_eq!((one.name.as_str(), one.owed.len()), ("Its page's name", 2), "{:?}", one.owed);
    }

    /// Flatpak brings Flathub with it; a game's extra content goes into the build it is for.
    #[test]
    fn what_is_found_is_the_file_that_was_asked_for() {
        use crumpet_fetch::asset::Format;
        let linux = Platform::preset("linux-x64-debian").unwrap();
        let package = || Shelf(SourceKind::Apt, "flatpak", vec![file("flatpak", "", Format::RepoPackage, Os::Linux)]);
        let one = found(one_of("Flatpak", &["apt:flatpak"]), &linux, vec![package()], &[]).unwrap();
        assert_eq!((one.option.asset.url.as_str(), one.owed.len()), (crate::install::FLATHUB_REPO, 0));
        let mut linux = linux;
        linux.linux.as_mut().unwrap().windows = true;
        for build in ["linux", "windows"] {
            let game =
                |os: &str| file("A game", &crumpet_fetch::gog_titles::name_of(9, os), Format::GogGame, Os::Linux);
            let shelf = Shelf(SourceKind::Gog, "9", vec![game("linux"), game("windows")]);
            let first = First { build: build.to_string(), ..one_of("", &["gog:9"]) };
            let one = found(first, &linux, vec![shelf], &[]).unwrap();
            assert!(one.option.asset.url.ends_with(build), "{}", one.option.asset.url);
        }
    }

    /// Nothing is a dead end that can be put right: a source that is off is turned on, and
    /// Python goes in before a program for Windows.
    #[test]
    fn what_can_be_put_right_is_what_is_said() {
        use crumpet_fetch::asset::Format;
        let mut fedora = Platform::preset("linux-x64-fedora").unwrap();
        fedora.linux.as_mut().unwrap().flathub_off = true;
        let id = "com.valvesoftware.Steam";
        let shelf = || Shelf(SourceKind::Flathub, id, vec![file(id, "", Format::FlathubApp, Os::Linux)]);
        let steam = one_of("Steam", &["dnf:steam", "flathub:com.valvesoftware.Steam"]);
        let told = found(steam.clone(), &fedora, vec![shelf()], &[]).unwrap_err();
        assert_eq!(told.action, told::Action::TurnOn(told::Switched::Flathub), "{told:?}");
        // One of the others here will do instead.
        let own = Shelf(SourceKind::Dnf, "steam", vec![file("steam", "", Format::RepoPackage, Os::Linux)]);
        let either = one_of("Steam", &["flathub:com.valvesoftware.Steam", "dnf:steam"]);
        assert_eq!(
            found(either, &fedora, vec![shelf(), own], &[]).unwrap().details.summary.id.to_string(),
            "dnf:steam"
        );
        // What only says why not is said too, where nothing can be done.
        let mac = Platform::preset("macos-arm64").unwrap();
        let told = found(one_of("Steam", &["flathub:com.valvesoftware.Steam"]), &mac, vec![shelf()], &[]).unwrap_err();
        assert!(told.action == told::Action::None && !told.summary.contains("isn't in this device's"), "{told:?}");

        let battle_net = AppId::parse("winget:Blizzard.BattleNet").unwrap();
        let python = goes_before(&battle_net, &fedora, true).unwrap();
        assert_eq!(python.action, told::Action::Install(Helper::Python));
        assert!(goes_before(&battle_net, &fedora, false).is_none());
        assert!(goes_before(&battle_net, &Platform::preset("windows-x64").unwrap(), true).is_none());
        assert!(goes_before(&AppId::parse("apt:steam").unwrap(), &fedora, true).is_none());
    }
}
