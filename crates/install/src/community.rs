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
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How many add-ons one may bring along. [A guess: the longest seen, a mod for Kerbal Space
/// Program, needs 25.]
const MOST: usize = 80;

/// Is this an add-on that is put in and taken out here?
pub fn is_one(id: &AppId) -> bool {
    matches!(id.source, SourceKind::AddOns | SourceKind::Extensions)
}

/// Put this version of an add-on, or the newest, into its game or app, after what it needs.
/// One that is there already is brought up to date. Where it fails half way, what was put in
/// for it is taken out again.
///
/// `take_over`: the text of the `told::Action::TakeOver` that the person said yes to, as the
/// last call gave it. It holds for what that question named; if anything else is in the way,
/// that is asked about too.
pub fn add(
    catalog: &Catalog,
    dirs: &Dirs,
    platform: &Platform,
    id: &AppId,
    version: Option<&str>,
    take_over: Option<&str>,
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
    let game = IntoGame { http: http.as_ref(), dirs, find: &find, folder, only_one: games.len() == 1 };
    game.put_in(package, take_over, progress)
}

/// The same for one that a page of its own offers ([`crate::carry::Wanted`]), for a client's
/// `Carrier::instead`. None where it is no add-on. A yes to a `told::Action::TakeOver` is among
/// what was `accepted` for it.
pub fn instead(
    catalog: &Catalog,
    dirs: &Dirs,
    platform: &Platform,
    wanted: &crate::carry::Wanted,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Option<Result<Outcome>> {
    let version = Some(wanted.version.as_str()).filter(|version| !version.is_empty());
    let take_over = wanted.accepted.first().map(String::as_str);
    is_one(&wanted.app.id).then(|| add(catalog, dirs, platform, &wanted.app.id, version, take_over, progress))
}

/// The game to put it into, of those on this device: where it is already, else the first
/// that was found.
fn chosen<'a>(dirs: &Dirs, id: &AppId, games: &'a [addons::GameFolder]) -> Result<Option<&'a addons::GameFolder>> {
    let here = addons::installed(dirs)?;
    let has_it =
        |folder: &&addons::GameFolder| here.iter().any(|one| one.id == id.to_string() && one.game == folder.path);
    Ok(games.iter().find(has_it).or(games.first()))
}

/// How much is done of what is done, for whoever shows it; false to stop.
type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>) -> bool;

/// A game that an add-on goes into, and how it and what it needs are had.
pub(crate) struct IntoGame<'a> {
    pub http: &'a dyn Http,
    pub dirs: &'a Dirs,
    pub find: &'a dyn Fn(&AppId, Option<&str>) -> Result<Package>,
    pub folder: &'a addons::GameFolder,
    /// There is no other copy of the game on this device.
    pub only_one: bool,
}

impl IntoGame<'_> {
    pub(crate) fn put_in(&self, package: Package, take_over: Option<&str>, progress: Progress) -> Result<Outcome> {
        let name = package.name.clone();
        let before = addons::installed(self.dirs)?;
        let packages = self.with_what_it_needs(package)?;
        let mut done = Vec::new();
        if let Err(why) = self.each(&packages, &before, take_over, &mut done, progress) {
            let (new, updated) = done.into_iter().partition(is_new);
            return Err(self.taken_back(new, updated, why));
        }
        let is_in = |one: &addons::Installed| done.iter().any(|done| done.add_on.id == one.id);
        // What the older versions needed, and nothing does any more. (Where that can't be taken
        // out, the add-on is in all the same.)
        let needed_before = with_all_they_need(&before, &self.folder.path, is_in);
        let mut gone = Vec::new();
        let unused = take_out_unused(self.dirs, &self.folder.path, &needed_before, is_in, &mut gone);
        Ok(outcome(self.said(&name, &done, &gone, still_there(&unused))))
    }

    /// The add-on, and the newest of each that it needs and that is not in the game, or only
    /// in a version that is too old.
    fn with_what_it_needs(&self, package: Package) -> Result<Vec<Package>> {
        let mut packages = vec![package];
        let mut looked_at = 0;
        while let Some(package) = packages.get(looked_at) {
            let place = package.place.clone();
            let good = |one: &Package, least: &str| least.is_empty() || !addons::older(&place, &one.version, least);
            for (needed, least) in addons::missing(self.dirs, package, self.folder)? {
                if packages.iter().any(|one| one.id == needed && good(one, &least)) {
                    continue;
                }
                if packages.len() >= MOST {
                    return Err(Told::new("This add-on needs too many others to be installed from here.").into());
                }
                // (The version that is named is the oldest that will do. Some lists only have
                // the newest of each.)
                let newest = (self.find)(&needed, None)?;
                if !good(&newest, &least) {
                    return Err(too_old(&newest, &least));
                }
                packages.push(newest);
            }
            looked_at += 1;
        }
        Ok(packages)
    }

    /// Put these in, each after what it needs. `done` has those that are in, also where the
    /// next one fails.
    fn each(
        &self,
        packages: &[Package],
        before: &[addons::Installed],
        take_over: Option<&str>,
        done: &mut Vec<addons::Done>,
        progress: Progress,
    ) -> Result<()> {
        let mut yes = addons::Yes::to(take_over);
        let here = before.iter().filter(|one| one.game == self.folder.path);
        let mut there: HashSet<String> = here.map(|one| one.id.clone()).collect();
        let order = addons::plan(packages);
        let count = order.len() as u64;
        for (at, package) in order.iter().enumerate() {
            // (A thousand for each: the size of most is not known before its turn.)
            let mut part = |done: u64, total: Option<u64>| {
                let share = total.filter(|total| *total > 0).map_or(0, |total| (done.min(total)) * 1000 / total);
                progress(at as u64 * 1000 + share, Some(count * 1000))
            };
            let coming = addons::Coming {
                needed: packages.first().is_none_or(|first| first.id != package.id),
                later: order[at + 1..].iter().map(|one| one.id.to_string()).collect(),
                there: there.clone(),
            };
            there.insert(package.id.to_string());
            done.push(addons::install_with(
                self.http,
                self.dirs,
                package,
                self.folder,
                Some(&coming),
                &mut yes,
                &mut part,
            )?);
        }
        Ok(())
    }

    /// What is said once all of them are in: the last is the one that was asked for.
    fn said(&self, name: &str, done: &[addons::Done], gone: &[Gone], still_there: Option<String>) -> Vec<String> {
        let game = &self.folder.name;
        let mut said = vec![match self.only_one {
            true => format!("{name} is in {game}."),
            false => format!("{name} is in the copy of {game} in {}.", self.folder.path.display()),
        }];
        let needed = &done[..done.len().saturating_sub(1)];
        let brought: Vec<&str> = needed.iter().filter(|one| is_new(one)).map(|one| one.add_on.name.as_str()).collect();
        if !brought.is_empty() {
            said.push(format!("It came with what it needs: {}.", brought.join(", ")));
        }
        said.extend(kept_in(done.iter().filter_map(|one| one.aside.as_ref())));
        if !gone.is_empty() {
            let names: Vec<&str> = gone.iter().map(|one| one.name.as_str()).collect();
            said.push(format!("Taken out, because nothing needs it any more: {}.", names.join(", ")));
        }
        said.extend(what_is_left(gone));
        said.extend(still_there);
        let option = done.iter().rev().find_map(|one| one.add_on.needs_launch_option.as_ref());
        said.extend(match option {
            Some(option) => Some(format!(
                "One step is left, once for this game: in Steam, open its Properties and set the launch options to {option}"
            )),
            None => done.last().map(|one| one.add_on.next_step().to_string()),
        });
        said
    }

    /// Take out what was put in just now for an add-on that failed in the end, the newest
    /// first, and put back what it took the place of. Gives why it failed, with what stays all
    /// the same: what was only `updated`, what something else needs by now (another window may
    /// have put it in meanwhile), and what could not be undone.
    fn taken_back(&self, mut new: Vec<addons::Done>, updated: Vec<addons::Done>, why: Error) -> Error {
        let ours: HashSet<String> = new.iter().map(|one| one.add_on.id.clone()).collect();
        let somebodys = |one: &addons::Installed| !one.brought || !ours.contains(&one.id);
        let mut kept: Vec<PathBuf> = updated.iter().filter_map(|one| one.aside.clone()).collect();
        let mut needed = Vec::new();
        while let Some(one) = new.last() {
            let is_free = |there: &[addons::Installed]| {
                !with_all_they_need(there, &self.folder.path, somebodys).contains(&one.add_on.id)
            };
            match take_out(self.dirs, &one.add_on, is_free) {
                Ok(Out::Now(_) | Out::Before) => {
                    let put_back = |aside: &&PathBuf| addons::put_back(self.dirs, &one.add_on, aside).is_ok();
                    kept.extend(one.aside.as_ref().filter(|aside| !put_back(aside)).cloned());
                }
                Ok(Out::Stays { brought }) => {
                    // (Nothing is said of one that the person asked for by itself meanwhile.)
                    needed.extend(brought.then(|| one.add_on.name.clone()));
                    kept.extend(one.aside.clone());
                }
                // (What it needs stays with it, or the game may not start.)
                Err(_) => break,
            }
            new.pop();
        }
        kept.extend(new.iter().filter_map(|one| one.aside.clone()));
        let names = |all: &[addons::Done]| {
            // (One that another window put in meanwhile can be there in this version already.)
            let changed = all.iter().filter(|one| one.was.as_ref() != Some(&one.add_on.version));
            changed.map(|one| one.add_on.name.clone()).collect::<Vec<_>>().join(", ")
        };
        let updated = names(&updated);
        let (stayed, needed) = (names(&new), needed.join(", "));
        let lines = [
            (!updated.is_empty()).then(|| format!("These were updated first, and stay updated: {updated}.")),
            (!needed.is_empty()).then(|| format!("Still there, because another add-on needs it by now: {needed}.")),
            (!stayed.is_empty())
                .then(|| format!("What was put in first could not be taken out again and is still there: {stayed}.")),
            kept_in(kept.iter()),
        ];
        with_more(why, lines.into_iter().flatten().collect())
    }
}

/// Was it put in where none of it was?
fn is_new(one: &addons::Done) -> bool {
    one.was.is_none()
}

/// An error with more to say after its reason, if there is more.
fn with_more(why: Error, more: Vec<String>) -> Error {
    if more.is_empty() {
        return why;
    }
    let mut told = told(why);
    let reason = Some(told.detail).filter(|detail| !detail.is_empty());
    told.detail = reason.into_iter().chain(more).collect::<Vec<_>>().join(" ");
    told.into()
}

fn told(why: Error) -> Told {
    match why {
        Error::Told(told) => *told,
        other => other.told("this add-on"),
    }
}

/// Where what add-ons took the place of is kept, if they did.
fn kept_in<'a>(folders: impl Iterator<Item = &'a PathBuf>) -> Option<String> {
    let folders = paths(folders);
    (!folders.is_empty()).then(|| format!("What was there before is kept in {folders}."))
}

/// These places, as they are named in a sentence.
fn paths<'a>(all: impl Iterator<Item = &'a PathBuf>) -> String {
    addons::named(&all.map(|path| path.display().to_string()).collect::<Vec<_>>())
}

/// What an add-on needs is only to be had in an older version than it names.
fn too_old(newest: &Package, least: &str) -> Error {
    let name = &newest.name;
    Told::new(format!("This add-on needs {name} {least} or newer, which can't be had yet, so nothing was installed."))
        .detail(format!("The newest version of {name} that can be installed from here is {}.", newest.version))
        .into()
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
/// said: where what the person changed in it is kept, which settings stay, and what came along
/// and could not be taken out, if any of that is so.
///
/// An error is about the add-on itself: it is still in the game, or in one copy of it.
pub fn remove(dirs: &Dirs, platform: &Platform, id: &AppId, going: &mut dyn FnMut() -> bool) -> Result<Option<String>> {
    let text = id.to_string();
    if id.source == SourceKind::Extensions {
        for one in extensions::installed(dirs)?.iter().filter(|one| one.id == text) {
            extensions::remove(dirs, platform.os, one, going)?;
        }
        return Ok(None);
    }
    remove_of(&addons::installed(dirs)?, dirs, &text)
}

/// The same for a game's add-on, with what was `there` when it was looked at.
pub(crate) fn remove_of(there: &[addons::Installed], dirs: &Dirs, id: &str) -> Result<Option<String>> {
    let (mut gone, mut stuck, mut said) = (Vec::new(), Vec::new(), Vec::new());
    for one in there.iter().filter(|one| one.id == id) {
        let its = with_all_they_need(&addons::installed(dirs)?, &one.game, |other| other.id == one.id);
        match take_out(dirs, one, |_| true) {
            Ok(out) => gone.extend(out.now()),
            Err(why) => {
                stuck.push((one, why));
                continue;
            }
        }
        if let Some(there) = still_there(&take_out_unused(dirs, &one.game, &its, |_| false, &mut gone)) {
            said.extend([format!("{} is out of the game.", one.name), there]);
        }
    }
    said.extend(what_is_left(&gone));
    // (Another window may have taken one of them out since.)
    if let Ok(now) = addons::installed(dirs) {
        stuck.retain(|(one, _)| now.iter().any(|other| other.id == one.id && other.game == one.game));
    }
    let Some((one, why)) = stuck.into_iter().next() else {
        return Ok((!said.is_empty()).then(|| said.join(" ")));
    };
    if gone.is_empty() {
        return Err(why);
    }
    let why = told(why);
    let reason = Some(why.detail).filter(|detail| !detail.is_empty());
    said.splice(0..0, ["It is out of another copy.".to_string()].into_iter().chain(reason));
    Err(Told::new(format!("{} could not be taken out of the copy of the game in {}.", one.name, one.game.display()))
        .detail(said.join(" "))
        .action(why.action)
        .into())
}

/// An add-on that was taken out.
pub(crate) struct Gone {
    pub name: String,
    removed: addons::Removed,
}

/// What came of taking an add-on out.
enum Out {
    Now(Gone),
    /// Another window was there first.
    Before,
    /// It may not go, as things are by now.
    Stays {
        brought: bool,
    },
}

impl Out {
    fn now(self) -> Option<Gone> {
        match self {
            Out::Now(gone) => Some(gone),
            Out::Before | Out::Stays { .. } => None,
        }
    }
}

/// Take this add-on out, if it `may` go by what is in the games at that moment.
fn take_out(dirs: &Dirs, one: &addons::Installed, may: impl FnOnce(&[addons::Installed]) -> bool) -> Result<Out> {
    let mut brought = one.brought;
    let may = |there: &[addons::Installed]| {
        brought = there.iter().filter(|other| other.id == one.id && other.game == one.game).all(|one| one.brought);
        may(there)
    };
    let removed = addons::remove_if(dirs, one, may);
    match removed {
        Ok(Some(removed)) => Ok(Out::Now(Gone { name: one.name.clone(), removed })),
        Ok(None) => Ok(Out::Stays { brought }),
        Err(Error::NotFound(_)) => Ok(Out::Before),
        Err(why) => Err(why),
    }
}

/// Of the add-ons `among` these ids, take out of the game each that only came along with
/// another and that nothing the person asked for needs any more, also not through others.
/// `also`: what counts as asked for besides. `gone` has those that are out, also where the
/// next one fails: with that one it ends, since what it needs has to stay with it. The error has
/// the names of those that are still there; none where even that can't be known.
fn take_out_unused(
    dirs: &Dirs,
    game: &Path,
    among: &HashSet<String>,
    also: impl Fn(&addons::Installed) -> bool,
    gone: &mut Vec<Gone>,
) -> std::result::Result<(), Vec<String>> {
    let there = addons::installed(dirs).map_err(|_| Vec::new())?;
    take_out_unused_of(&there, dirs, game, among, also, gone)
}

/// The same, with what was `there` when it was looked at: another window may have changed that
/// since, so for each it is asked again as it goes.
pub(crate) fn take_out_unused_of(
    there: &[addons::Installed],
    dirs: &Dirs,
    game: &Path,
    among: &HashSet<String>,
    also: impl Fn(&addons::Installed) -> bool,
    gone: &mut Vec<Gone>,
) -> std::result::Result<(), Vec<String>> {
    let is_unused = |one: &addons::Installed, there: &[addons::Installed]| {
        one.game == game
            && among.contains(&one.id)
            && !with_all_they_need(there, game, |one| !one.brought || also(one)).contains(&one.id)
    };
    // (The last that was put in first: what it needs was there before it.)
    for one in there.iter().rev().filter(|one| is_unused(one, there)) {
        match take_out(dirs, one, |there| is_unused(one, there)) {
            Ok(out) => gone.extend(out.now()),
            Err(_) => {
                let there = addons::installed(dirs).map_err(|_| Vec::new())?;
                let left = there.iter().rev().filter(|one| is_unused(one, &there));
                let names: Vec<String> = left.map(|one| one.name.clone()).collect();
                return if names.is_empty() { Ok(()) } else { Err(names) };
            }
        }
    }
    Ok(())
}

/// What is said of those that nothing needs any more and that are still there.
fn still_there(unused: &std::result::Result<(), Vec<String>>) -> Option<String> {
    match unused {
        Ok(()) => None,
        Err(names) if names.is_empty() => Some("What came along with it may still be there.".to_string()),
        Err(names) => Some(format!(
            "Nothing needs these any more, but they could not be taken out, and can be removed on their own pages: {}.",
            names.join(", ")
        )),
    }
}

/// The ids of the add-ons in this game that are among the `first`, of what those need, and of
/// what that needs, and so on.
fn with_all_they_need(
    there: &[addons::Installed],
    game: &Path,
    first: impl Fn(&addons::Installed) -> bool,
) -> HashSet<String> {
    let here = || there.iter().filter(|one| one.game == game);
    let mut found = HashSet::new();
    let mut waiting: Vec<&String> = here().filter(|one| first(one)).map(|one| &one.id).collect();
    while let Some(id) = waiting.pop() {
        if found.insert(id.clone()) {
            waiting.extend(here().filter(|one| one.id == *id).flat_map(|one| &one.needs));
        }
    }
    found
}

/// What is said of what stays on the device once add-ons are out, if anything does.
fn what_is_left(gone: &[Gone]) -> Option<String> {
    let kept = paths(gone.iter().filter_map(|one| one.removed.kept.as_ref()));
    let left = paths(gone.iter().flat_map(|one| &one.removed.left));
    let kept = (!kept.is_empty()).then(|| format!("What you changed in it is kept in {kept}."));
    let left = (!left.is_empty()).then(|| format!("Settings that were changed since stay in the game: {left}."));
    let said: Vec<String> = kept.into_iter().chain(left).collect();
    (!said.is_empty()).then(|| said.join(" "))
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
