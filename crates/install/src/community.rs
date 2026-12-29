//! An add-on that other people made, put into what it is for in one go: found there, with
//! everything it needs before it, and taken out again with what nothing else needs. For a
//! game that is [`crate::addons`]'s work, for an app [`crate::extensions`]'s; whoever shows
//! a button for it needs no more than this.

use crate::install::{Dirs, Outcome};
use crate::{addons, extensions};
use crumpet_fetch::addons::apps::{Extension, Key as AppKey};
use crumpet_fetch::addons::games::Key as GameKey;
use crumpet_fetch::addons::Package;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::Platform;
use crumpet_fetch::told::{Action, Told};
use crumpet_fetch::Catalog;

/// How many add-ons one may bring along. [A guess: the longest seen, a mod for Kerbal Space
/// Program, needs 25.]
const MOST: usize = 80;

/// Is this an add-on that is put in and taken out here?
pub fn is_one(id: &AppId) -> bool {
    matches!(id.source, SourceKind::AddOns | SourceKind::Extensions)
}

/// Put this version of an add-on, or the newest, into its game or app, after what it needs.
/// One that is there already is brought up to date. `take_over`: the person said that what
/// stands in its place may go (see `told::Action::TakeOver`).
pub fn add(
    catalog: &Catalog,
    dirs: &Dirs,
    platform: &Platform,
    id: &AppId,
    version: Option<&str>,
    take_over: bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let http = catalog.http();
    if id.source == SourceKind::Extensions {
        let here = extensions::installed(dirs)?.iter().any(|one| one.id == id.to_string());
        return into_its_app(http.as_ref(), dirs, platform, &catalog.extension(id, version, here)?, progress);
    }
    let there = addons::installed(dirs)?;
    let here = |id: &AppId| there.iter().any(|one| one.id == id.to_string());
    let find = |id: &AppId, version: Option<&str>| catalog.add_on_package(id, version, here(id));
    let package = find(id, version)?;
    let games = addons::find_game(dirs, platform, &package.place);
    let Some(folder) = chosen(dirs, id, &games)? else { return Err(not_here(id, platform)) };
    into_its_game(http.as_ref(), dirs, &find, package, folder, take_over, progress)
}

/// The game to put it into, of those on this device: where it is already, else the first
/// that was found.
fn chosen<'a>(dirs: &Dirs, id: &AppId, games: &'a [addons::GameFolder]) -> Result<Option<&'a addons::GameFolder>> {
    let here = addons::installed(dirs)?;
    let has_it =
        |folder: &&addons::GameFolder| here.iter().any(|one| one.id == id.to_string() && one.game == folder.path);
    Ok(games.iter().find(has_it).or(games.first()))
}

pub(crate) fn into_its_game(
    http: &dyn Http,
    dirs: &Dirs,
    find: &dyn Fn(&AppId, Option<&str>) -> Result<Package>,
    package: Package,
    folder: &addons::GameFolder,
    take_over: bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let (id, name) = (package.id.clone(), package.name.clone());
    let before = addons::installed(dirs)?;
    let mut packages = vec![package];
    let mut looked_at = 0;
    while let Some(package) = packages.get(looked_at) {
        for (needed, version) in addons::missing(dirs, package, folder)? {
            let newer = |one: &Package| version.is_empty() || !crumpet_fetch::version::is_newer(&version, &one.version);
            if packages.iter().any(|one| one.id == needed && newer(one)) {
                continue;
            }
            if packages.len() >= MOST {
                return Err(Told::new("This add-on needs too many others to be installed from here.").into());
            }
            packages.push(find(&needed, Some(version.as_str()).filter(|version| !version.is_empty()))?);
        }
        looked_at += 1;
    }

    let order = addons::plan(&packages);
    let count = order.len() as u64;
    let known = |id: &str| before.iter().any(|one| one.id == id && one.game == folder.path);
    let (mut brought, mut next, mut launch_option) = (Vec::new(), String::new(), None);
    let mut said = vec![format!("{name} is in {}.", folder.name)];
    for (at, package) in order.into_iter().enumerate() {
        // (A thousand for each: the size of most is not known before its turn.)
        let mut part = |done: u64, total: Option<u64>| {
            let share = total.filter(|total| *total > 0).map_or(0, |total| (done.min(total)) * 1000 / total);
            progress(at as u64 * 1000 + share, Some(count * 1000))
        };
        let done = addons::install(http, dirs, package, folder, take_over, &mut part)?;
        let itself = package.id == id;
        if !itself && !known(&done.id) {
            // (At once: what comes after it may fail, and it then has nobody.)
            addons::mark_brought(dirs, &folder.path, std::slice::from_ref(&done.id), true)?;
            brought.push(package.name.clone());
        }
        if itself {
            addons::mark_brought(dirs, &folder.path, std::slice::from_ref(&done.id), false)?;
            next = done.next_step().to_string();
        }
        launch_option = done.needs_launch_option.or(launch_option);
    }
    if !brought.is_empty() {
        said.push(format!("It came with what it needs: {}.", brought.join(", ")));
    }
    said.push(match launch_option {
        Some(option) => format!(
            "One step is left, once for this game: in Steam, open its Properties and set the launch options to {option}"
        ),
        None => next,
    });
    Ok(outcome(said))
}

fn into_its_app(
    http: &dyn Http,
    dirs: &Dirs,
    platform: &Platform,
    extension: &Extension,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let copies = extensions::copies(dirs, platform.os, &extension.id);
    let before = extensions::installed(dirs)?;
    let has_it = |copy: &&extensions::AppCopy| {
        let is_it = |one: &extensions::Installed| one.id == extension.id.to_string() && one.is_in(copy);
        before.iter().any(is_it)
    };
    let Some(copy) = copies.iter().find(has_it).or(copies.first()) else {
        return Err(not_here(&extension.id, platform));
    };
    let done = extensions::install(http, dirs, extension, copy, progress)?;
    let mut said = vec![format!("{} is in {}.", done.name, copy.app.name)];
    said.extend(done.next_step().map(str::to_string));
    Ok(outcome(said))
}

fn outcome(said: Vec<String>) -> Outcome {
    let message = said.join(" ");
    Outcome { message, file: None, store_managed: false, flatpak_app: None, package: None, source: None }
}

/// Take an add-on out of its game or app, wherever it is on this device, and with it what
/// only came along for it. One that is there no more is only taken off the list. What is
/// said: where what the person changed in it is kept, if anything is.
pub fn remove(dirs: &Dirs, platform: &Platform, id: &AppId, going: &mut dyn FnMut() -> bool) -> Result<Option<String>> {
    let text = id.to_string();
    if id.source == SourceKind::Extensions {
        for one in extensions::installed(dirs)?.iter().filter(|one| one.id == text) {
            extensions::remove(dirs, platform.os, one, going)?;
        }
        return Ok(None);
    }
    let mut kept = None;
    for one in addons::installed(dirs)?.iter().filter(|one| one.id == text) {
        kept = addons::remove(dirs, one)?.kept.or(kept);
        // One at a time, since what goes may be the last that needed another.
        loop {
            let there = addons::installed(dirs)?;
            let needed = |other: &addons::Installed| {
                there.iter().any(|one| one.game == other.game && one.id != other.id && one.needs.contains(&other.id))
            };
            let Some(alone) = there.iter().find(|other| other.brought && other.game == one.game && !needed(other))
            else {
                break;
            };
            kept = addons::remove(dirs, alone)?.kept.or(kept);
        }
    }
    Ok(kept.map(|folder| format!("What you changed in it is kept in {}.", folder.display())))
}

/// What an add-on is for is not on this device: said with the way to its page, where it is
/// had. World of Warcraft can be in a folder that nobody would look in, which the person
/// can point out.
fn not_here(id: &AppId, platform: &Platform) -> Error {
    let (name, page) = match id.source {
        SourceKind::Extensions => {
            let app = AppKey::read(&id.key).and_then(|key| crumpet_fetch::addons::apps::of(key.site).next());
            (app.map(|app| app.name), app.map(|app| app.id(platform)))
        }
        _ => {
            let game = GameKey::read(&id.key).and_then(|key| key.game());
            (game.map(|game| game.name), game.map(|game| game.id()))
        }
    };
    let Some(name) = name else { return Told::new("This add-on can't be installed from here.").into() };
    let action = match page {
        Some(page) if page.source == SourceKind::Launchers => Action::FindGame,
        Some(page) => Action::OpenPage(page),
        None => Action::None,
    };
    let detail = match action {
        Action::FindGame => "If it is, choose the folder it is in.".to_string(),
        _ => format!("The add-on goes into {name}. If it was only just installed, start it once first."),
    };
    Told::new(format!("{name} wasn't found on this device.")).detail(detail).action(action).into()
}
