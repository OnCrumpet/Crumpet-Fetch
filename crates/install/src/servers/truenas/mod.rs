//! A home server with TrueNAS on it, asked over its own interface. Nothing runs over SSH and
//! nothing is changed behind its back: an app set up here is one of TrueNAS's own custom
//! apps, and is on its Apps page too.
//!
//! ```text
//! <pool>/crumpet/<id>          a dataset of the app's own, where <pool> is the one for apps
//!     /<part>/<folder>         what the app keeps: accounts, library, settings
//! <pool>/crumpet/<id>/again    what it makes again by itself
//! ```
//!
//! What is known of the app is written on its dataset (ZFS keeps such notes beside the
//! data, and going back to a snapshot leaves them as they are): what is installed, the
//! version before with its snapshot, the passwords its parts have among themselves, and,
//! only while something is being changed, how far that got.
//!
//! The order of an update is the one on a computer with Podman (see the module above). In
//! place of a copy there is a snapshot, which is there at once and takes no room by itself.
//!
//! **Nobody at home may make a new app theirs.** A port of TrueNAS cannot be opened for this
//! device alone. So until the person has made their account the app is at a port nobody
//! would guess, and it moves to its usual one after that.

mod notes;
mod wire;

use super::alone::{alone, still, Mark};
use super::place::{Folders, Owner, Place};
use super::podman::{no_earlier, not_in_the_middle, not_running, sounds_wrong, Patience, PATIENCE};
use super::remote::Known;
use super::{account, away, long_ago, Found, Installed, Mended, Ready, State, Step, Tell, Updated};
use crate::install::journal;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::{is_local, Http};
use crumpet_fetch::model::human_size;
use crumpet_fetch::servers::{key_ok, Server};
use crumpet_fetch::told::{Action, Told, NAME};
use crumpet_fetch::version::is_newer;
use notes::{compose, held, note, slim, Before, Doing, Notes, Stage, APP, BEFORE, DOING, KEPT, NONE, WORDS};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::ToSocketAddrs;
use std::time::{Duration, Instant};
pub(super) use wire::not_found;
use wire::{meet, reason, Asked, Wire};

/// What stays free on the pool whatever is installed.
const SPARE: u64 = 1_000_000_000;

/// Our own snapshots, among any the person has made.
const SNAPSHOT: &str = "crumpet-market-"; // (not shown)

/// How often an app may be seen fallen over while it starts. (Some stop by themselves once,
/// after setting themselves up.)
const FALLS: u32 = 5;

/// The name of an app among TrueNAS's own.
fn name_of(id: &str) -> String {
    format!("crumpet-{id}") // (not shown)
}

fn pinned(installed: &Installed) -> Vec<String> {
    installed.app.parts.iter().map(|part| part.pinned()).collect()
}

/// Is this folder inside a pool? (A pool as a whole has the system's own things in it too.)
fn in_a_pool(folder: &str) -> bool {
    folder.strip_prefix("/mnt/").is_some_and(|rest| rest.trim_end_matches('/').contains('/'))
}

/// Does it belong to TrueNAS's apps, or to ours? (Those are on whichever pool is for apps, and
/// may be on an earlier one too.)
fn is_ours(folder: &str) -> bool {
    let mut parts = folder.trim_start_matches("/mnt/").split('/').skip(1);
    matches!(parts.next(), Some("crumpet" | ".ix-apps"))
}

/// A name for something of ours that is made now.
fn fresh(what: &str) -> Result<String> {
    let mut four = [0u8; 4];
    getrandom::fill(&mut four).map_err(|e| Error::Unsupported(e.to_string()))?;
    Ok(format!("{what}{}", crumpet_fetch::http::hex(&four)))
}

/// For what is not called off.
fn on(tell: Tell<'_>) -> impl FnMut(Step) -> bool + '_ {
    |step| {
        tell(step);
        true
    }
}

/// The one of these images that is pinned as `wanted`.
fn image_of<'a>(images: &'a Value, wanted: &str) -> Option<&'a Value> {
    let has =
        |image: &&Value| image["repo_digests"].as_array().into_iter().flatten().any(|one| one.as_str() == Some(wanted));
    images.as_array().into_iter().flatten().find(has)
}

fn not_there() -> Error {
    Error::NotFound("This app is not installed there.".into())
}

/// Where it is written who changes an app.
struct Held<'a> {
    nas: &'a TrueNas,
    root: String,
    key: String,
}

impl Mark for Held<'_> {
    fn read(&self) -> Result<String> {
        // (Beside everything else: what takes long there must not look as if nobody were at it.)
        let how = json!({"extra": {"retrieve_children": false}}); // (not shown)
        let said = self.nas.way.beside("pool.dataset.query", json!([[["id", "=", self.root]], how]))?;
        let words = said[0]["user_properties"][&self.key]["value"].as_str().unwrap_or(NONE);
        Ok(if words == NONE { String::new() } else { words.into() })
    }
    fn write(&self, words: &str) -> Result<()> {
        let words = if words.is_empty() { NONE } else { words };
        let note = json!({"user_properties_update": [{"key": self.key, "value": words}]});
        self.nas.way.beside("pool.dataset.update", json!([self.root, note])).map(drop)
    }
}

/// A TrueNAS, as a place for server apps.
pub struct TrueNas {
    known: Known,
    way: Box<dyn Asked>,
    patience: Patience,
    /// The number of this device's key there, to take it off again.
    key: Option<u64>,
}

impl TrueNas {
    /// Add the TrueNAS at `address`, where there is one: sign in once, and have it make a key
    /// for this device, which comes back beside it and is to be kept as a secret.
    pub fn add(address: &str, user: &str, password: &str) -> Result<Option<(TrueNas, String)>> {
        let (address, user) = (address.trim(), user.trim());
        let Some(mut met) = meet(address, user, password)? else { return Ok(None) };
        let name = fresh("Crumpet Market ")?; // (not shown)
        let made = met.talk.ask("api_key.create", json!([{"name": name, "username": user}])).map_err(|e| {
            Error::from(
                Told::new("This takes an administrator of that TrueNAS.")
                    .detail(format!("Your account there may not make a key for this device. TrueNAS said: {e}")),
            )
        })?;
        let key = made["key"].as_str().ok_or_else(|| Error::Parse("no key came back".into()))?.to_string(); // (not shown)
        let name = met.talk.ask("system.info", json!([])).unwrap_or_default();
        let name = name["hostname"].as_str().and_then(|name| name.split('.').next()).filter(|name| !name.is_empty());
        let known = Known {
            name: name.unwrap_or(&met.host).to_string(),
            address: address.into(),
            user: user.into(),
            key: met.certificate,
            ..Known::default()
        };
        Ok(Some((TrueNas::new(known, &key), key)))
    }

    /// One that was added before. Nothing is asked of it yet.
    pub fn new(known: Known, key: &str) -> TrueNas {
        let way = Box::new(Wire::new(&known.address, &known.key, &known.user, key));
        // (Its number is in front of it: `7-…`.)
        let key = key.split('-').next().and_then(|number| number.parse().ok());
        TrueNas { known, way, patience: PATIENCE, key }
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    // ---- Asking.

    fn ask(&self, what: &str, with: Value) -> Result<Value> {
        self.way.ask(what, with)
    }

    /// Have something longer done, and wait for its end. `tell` hears how much of it is done,
    /// in hundredths, and says whether to go on.
    fn have(&self, what: &str, with: Value, tell: &mut dyn FnMut(u64) -> bool) -> Result<()> {
        match self.ask(what, with)?.as_u64() {
            Some(job) => self.wait_for(job, tell),
            None => Ok(()),
        }
    }

    fn wait_for(&self, job: u64, tell: &mut dyn FnMut(u64) -> bool) -> Result<()> {
        let mut since: Option<Instant> = None;
        loop {
            let said = match self.ask("core.get_jobs", json!([[["id", "=", job]]])) {
                Ok(said) => said,
                // (It goes on over there whoever listens, so a network that drops out for a
                // moment is no reason to give it up.)
                Err(e) if away(&e) && since.get_or_insert_with(Instant::now).elapsed() < self.patience.pause * 60 => {
                    std::thread::sleep(self.patience.pause);
                    continue;
                }
                Err(e) => return Err(e),
            };
            since = None;
            let one = &said[0];
            match one["state"].as_str() {
                Some("SUCCESS") | None => return Ok(()),
                Some("FAILED") => {
                    for line in one["logs_excerpt"].as_str().unwrap_or_default().lines() {
                        journal::note(format!("TrueNAS: {line}")); // (not shown)
                    }
                    return Err(Error::Unsupported(reason(&json!({"message": one["error"]}))));
                }
                Some("ABORTED") => return Err(Error::Cancelled),
                _ => {}
            }
            if !tell(one["progress"]["percent"].as_u64().unwrap_or(0)) {
                // (Where it cannot be stopped it ends by itself: a download that nobody uses.)
                let _ = self.ask("core.job_abort", json!([job]));
                return Err(Error::Cancelled);
            }
            std::thread::sleep(self.patience.pause);
        }
    }

    /// Something of ours it is still at, from before the connection broke off, is waited for.
    fn settled(&self, id: &str) -> Result<()> {
        let running = self.ask("core.get_jobs", json!([[["state", "in", ["RUNNING", "WAITING"]]]]))?;
        for job in running.as_array().into_iter().flatten() {
            let ours = job["method"].as_str().is_some_and(|method| method.starts_with("app."))
                && job["arguments"].to_string().contains(&format!("\"{}\"", name_of(id)));
            if let (true, Some(job)) = (ours, job["id"].as_u64()) {
                // (How it ended is found out from what is there.)
                if let Err(e) = self.wait_for(job, &mut |_| true) {
                    if away(&e) {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }

    // ---- Datasets, and what is written on them.

    /// The pool TrueNAS keeps its apps on, once it was told one.
    fn pool(&self) -> Result<Option<String>> {
        Ok(self.ask("docker.config", json!([]))?["pool"].as_str().map(str::to_string))
    }

    /// The dataset all of ours are in.
    fn root(&self) -> Result<String> {
        let pool = self.pool()?.ok_or_else(|| Error::NotFound("no pool for apps".into()))?; // (not shown)
        Ok(format!("{pool}/crumpet")) // (not shown)
    }

    fn dataset(&self, id: &str) -> Result<String> {
        Ok(format!("{}/{id}", self.root()?))
    }

    fn again(&self, id: &str) -> Result<String> {
        Ok(format!("{}/again", self.dataset(id)?)) // (not shown)
    }

    fn there(&self, dataset: &str) -> Result<Option<Value>> {
        let how = json!({"extra": {"retrieve_children": false}}); // (not shown)
        let said = self.ask("pool.dataset.query", json!([[["id", "=", dataset]], how]))?;
        Ok(said.as_array().and_then(|all| all.first().cloned()))
    }

    fn make(&self, dataset: &str, notes: Vec<Value>) -> Result<()> {
        if self.there(dataset)?.is_none() {
            self.ask("pool.dataset.create", json!([{"name": dataset, "user_properties": notes}]))?;
        }
        Ok(())
    }

    fn delete(&self, dataset: &str) -> Result<()> {
        if self.there(dataset)?.is_some() {
            self.ask("pool.dataset.delete", json!([dataset, {"recursive": true, "force": true}]))?;
        }
        Ok(())
    }

    fn notes(&self, id: &str) -> Result<Option<Notes>> {
        if !key_ok(id) || self.pool()?.is_none() {
            return Ok(None);
        }
        let dataset = self.dataset(id)?;
        self.there(&dataset)?.map(|said| Notes::read(&dataset, &said)).transpose()
    }

    fn installed(&self, id: &str) -> Result<(Notes, Installed)> {
        let notes = self.notes(id)?.ok_or_else(not_there)?;
        let app = notes.app.clone().ok_or_else(not_there)?;
        Ok((notes, app))
    }

    fn write(&self, id: &str, notes: Vec<Value>) -> Result<()> {
        self.ask("pool.dataset.update", json!([self.dataset(id)?, {"user_properties_update": notes}])).map(drop)
    }

    /// Do `work` while nobody else changes this app, from here or from another device.
    fn alone<T>(&self, id: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
        if !key_ok(id) {
            return Err(not_there());
        }
        let root = self.root()?;
        self.make(&root, Vec::new())?;
        alone(
            &format!("{}/{id}", self.known.address),
            &Held { nas: self, root, key: held(id) },
            self.patience.beat,
            work,
        )
    }

    fn still(&self, id: &str) -> Result<()> {
        still(&Held { nas: self, root: self.root()?, key: held(id) })
    }

    fn set_doing(&self, doing: &Doing) -> Result<()> {
        self.still(&doing.target.app.id)?;
        self.write(&doing.target.app.id, note(DOING, Some(doing))?)
    }

    /// The change is over: this is how it is now. (That something is being done is the last
    /// of these notes.)
    fn done(&self, id: &str, app: Option<&Installed>, before: Option<&Before>) -> Result<()> {
        self.still(id)?;
        // (Without the app, what is left there is its data.)
        let kept = note(KEPT, app.is_none().then_some(&true))?;
        self.write(id, [note(APP, app)?, note(BEFORE, before)?, kept, note::<Doing>(DOING, None)?].concat())?;
        // Our snapshots nobody goes back to any more.
        let dataset = self.dataset(id)?;
        for name in self.snapshots(&dataset).unwrap_or_default() {
            if before.is_none_or(|before| before.snapshot != name) {
                let _ = self.ask("pool.snapshot.delete", json!([format!("{dataset}@{name}")]));
            }
        }
        Ok(())
    }

    fn snapshots(&self, dataset: &str) -> Result<Vec<String>> {
        let said =
            self.ask("pool.snapshot.query", json!([[["dataset", "=", dataset]], {"select": ["snapshot_name"]}]))?;
        let names = said.as_array().into_iter().flatten().filter_map(|one| one["snapshot_name"].as_str());
        Ok(names.filter(|name| name.starts_with(SNAPSHOT)).map(str::to_string).collect())
    }

    /// The data as it was in a snapshot. What was made of snapshots since goes with it: they
    /// are of the data that is let go.
    fn roll_back(&self, id: &str, name: &str) -> Result<()> {
        let whole = format!("{}@{name}", self.dataset(id)?);
        self.ask("pool.snapshot.rollback", json!([whole, {"recursive": true, "force": true}])).map(drop)
    }

    /// The part of an app that is not worth a snapshot. It has a dataset to itself, so that it
    /// is in none.
    fn make_again(&self, app: &Server) -> Result<()> {
        match app.parts.iter().any(|part| part.keeps.iter().any(|keeps| keeps.again)) {
            true => self.make(&self.again(&app.id)?, Vec::new()),
            false => Ok(()),
        }
    }

    // ---- The app itself.

    /// TrueNAS's own word on how an app is, and its containers.
    fn its_state(&self, id: &str) -> Result<Option<(String, Vec<Value>)>> {
        let said = self.ask("app.query", json!([[["name", "=", name_of(id)]]]))?;
        let one = said.as_array().and_then(|all| all.first());
        Ok(one.map(|one| {
            let containers = one["active_workloads"]["container_details"].as_array().cloned();
            (one["state"].as_str().unwrap_or_default().to_string(), containers.unwrap_or_default())
        }))
    }

    fn found(&self, id: &str, notes: &Notes) -> Result<Option<Found>> {
        let installed = match (&notes.app, &notes.doing) {
            (Some(installed), _) => installed,
            (None, Some(doing)) => &doing.target,
            (None, None) => return Ok(None),
        };
        let state = match self.its_state(id)?.as_ref().map(|(state, _)| state.as_str()) {
            Some("RUNNING") => State::Running,
            Some("DEPLOYING") => State::Starting,
            Some("STOPPED" | "STOPPING") | None if installed.off => State::Off,
            _ => State::Failed,
        };
        // (In the middle of an update, that is the version it had.)
        let switching = notes.doing.as_ref().is_some_and(|doing| doing.stage == Stage::Switching);
        let before = if switching { notes.app.as_ref() } else { notes.before.as_ref().map(|before| &before.installed) };
        let before = before.map(|before| before.app.version.clone());
        Ok(Some(Found { installed: installed.clone(), state, before, unfinished: notes.doing.is_some() }))
    }

    fn stop(&self, id: &str) -> Result<()> {
        match self.its_state(id)? {
            Some((state, _)) if state != "STOPPED" => self.have("app.stop", json!([name_of(id)]), &mut |_| true),
            _ => Ok(()),
        }
    }

    /// Have TrueNAS run it this way from now on, and start it unless it is off.
    fn put(&self, installed: &Installed) -> Result<()> {
        let id = &installed.app.id;
        let notes = self.notes(id)?.ok_or_else(not_there)?;
        let runs = compose(installed, &notes.at, &notes.words);
        if self.its_state(id)?.is_none() {
            let app = json!([{"custom_app": true, "app_name": name_of(id), "custom_compose_config": runs}]);
            self.have("app.create", app, &mut |_| true)?;
            return if installed.off { self.stop(id) } else { Ok(()) };
        }
        self.stop(id)?;
        self.have("app.update", json!([name_of(id), {"custom_compose_config": runs}]), &mut |_| true)?;
        match installed.off {
            true => Ok(()),
            false => self.have("app.start", json!([name_of(id)]), &mut |_| true),
        }
    }

    /// Wait until it answers. Whether it did in that time: if not, it is running and may yet.
    fn comes_up(&self, id: &str, patience: Duration, tell: Tell) -> Result<bool> {
        let (started, mut falls) = (Instant::now(), 0);
        loop {
            if !tell(Step::Starting) {
                return Err(Error::Cancelled);
            }
            match self.its_state(id)?.as_ref().map(|(state, _)| state.as_str()) {
                Some("RUNNING") => return Ok(true),
                Some("CRASHED") => falls += 1,
                Some("DEPLOYING") => {}
                _ if started.elapsed() > self.patience.pause * 15 => falls = FALLS,
                _ => {}
            }
            if falls >= FALLS {
                return Err(Error::Unsupported("It stopped again right after it was started.".into()));
            }
            if started.elapsed() >= patience {
                return Ok(false);
            }
            std::thread::sleep(self.patience.pause);
        }
    }

    fn start(&self, installed: &Installed, patience: Duration, tell: Tell) -> Result<()> {
        tell(Step::Starting);
        self.put(installed)?;
        if installed.off || self.comes_up(&installed.app.id, patience, tell)? {
            return Ok(());
        }
        Err(Error::Unsupported("It was started, but did not answer in time.".into()))
    }

    /// Why it did not start, with the last thing it said itself.
    fn in_its_words(&self, id: &str, why: &Error) -> String {
        let mut said = why.to_string();
        let containers = self.its_state(id).ok().flatten().map(|(_, containers)| containers).unwrap_or_default();
        for number in containers.iter().filter_map(|one| one["id"].as_str()) {
            let lines = self.way.log(&name_of(id), number);
            for line in &lines {
                journal::note(format!("{id}: {line}")); // (not shown)
            }
            if let Some(line) = lines.iter().rev().find(|line| sounds_wrong(line)) {
                said += &format!(" It said: {}", line.trim().chars().take(200).collect::<String>());
                break;
            }
        }
        said
    }

    /// (Every TrueNAS has the same kind of processor.)
    fn download(&self, app: &Server, tell: Tell) -> Result<()> {
        let size = |sizes: &BTreeMap<String, u64>| sizes.get("x86_64").copied().unwrap_or(0);
        let (all, mut before) = (app.download("x86_64"), 0);
        let there = self.ask("app.image.query", json!([]))?;
        for part in &app.parts {
            let its = size(&part.sizes);
            if image_of(&there, &part.pinned()).is_some() {
                before += its;
                continue;
            }
            self.have("app.image.pull", json!([{"image": part.pinned()}]), &mut |percent| {
                tell(Step::Downloading(before + its / 100 * percent.min(100), all))
            })?;
            before += its;
        }
        Ok(())
    }

    /// Let go of the images only `gone` has.
    fn drop_images(&self, gone: &Installed, kept: &[&Installed]) {
        let Ok(images) = self.ask("app.image.query", json!([])) else { return };
        let kept: Vec<String> = kept.iter().flat_map(|one| pinned(one)).collect();
        for wanted in pinned(gone).into_iter().filter(|one| !kept.contains(one)) {
            if let Some(image) = image_of(&images, &wanted) {
                // (Turned down where something else runs it.)
                let _ = self.ask("app.image.delete", json!([image["id"], {"force": false}]));
            }
        }
    }

    fn room_for(&self, app: &Server) -> Result<()> {
        let pool = self.pool()?.unwrap_or_default();
        let free = self.there(&pool)?.and_then(|pool| pool["available"]["parsed"].as_u64());
        let needs = app.room().saturating_add(SPARE);
        match free {
            Some(free) if free < needs => Err(Told::new("There isn't enough room there.")
                .detail(format!("It takes {}, and {} is free on {pool}.", human_size(needs), human_size(free)))
                .into()),
            _ => Ok(()),
        }
    }

    /// The first port from `wanted` on that no app has. Without it, one nobody would guess.
    fn free_port(&self, wanted: Option<u16>) -> Result<u16> {
        let used = self.ask("app.used_ports", json!([]))?;
        let free = |port: &u16| !used.as_array().is_some_and(|used| used.contains(&json!(port)));
        let port = match wanted {
            Some(wanted) => (wanted..=wanted.saturating_add(200)).find(free),
            None => {
                let mut two = [0u8; 2];
                getrandom::fill(&mut two).map_err(|e| Error::Unsupported(e.to_string()))?;
                // (Below the numbers a system hands out by itself.)
                let from = 20_000 + u16::from_le_bytes(two) % 12_000;
                (from..from + 500).find(free)
            }
        };
        port.ok_or_else(|| Error::Unsupported("Every port this app could use is taken by something else.".into()))
    }

    /// The folders of the person's that this app may be given: those it asks for, that are
    /// there and are theirs.
    fn allowed(&self, app: &Server, folders: &Folders) -> Result<Folders> {
        let mut allowed = Folders::new();
        for folder in &app.folders {
            let Some(path) = folders.get(&folder.key).filter(|path| !path.is_empty()) else { continue };
            let stat = self.ask("filesystem.stat", json!([path])).unwrap_or_default();
            let real = stat["realpath"].as_str().unwrap_or(path).trim_end_matches('/').to_string();
            if stat["type"] != "DIRECTORY" || !in_a_pool(&real) || is_ours(&real) {
                return Err(Told::new("That folder can't be used for this.")
                    .detail(format!("Choose a folder inside one of the pools, not {path}."))
                    .into());
            }
            allowed.insert(folder.key.clone(), real);
        }
        Ok(allowed)
    }

    // ---- What a change is made of.

    /// The first start. Data kept from an earlier time has a snapshot before this version may
    /// change it.
    fn set_up(&self, doing: &Doing, tell: Tell) -> Result<()> {
        let (id, app) = (&doing.target.app.id, &doing.target.app);
        let dataset = self.dataset(id)?;
        if self.there(&dataset)?.is_none() {
            self.make(&self.root()?, Vec::new())?;
            // The passwords its parts have among themselves: made up once, and kept.
            let mut words = BTreeMap::new();
            for word in app.parts.iter().flat_map(|part| part.secrets.values()) {
                let mut bytes = [0u8; 24];
                getrandom::fill(&mut bytes).map_err(|e| Error::Unsupported(e.to_string()))?;
                words.entry(word.as_str()).or_insert_with(|| crumpet_fetch::http::hex(&bytes));
            }
            self.make(&dataset, [note(WORDS, Some(&words))?, note(DOING, Some(doing))?].concat())?;
        } else {
            self.set_doing(doing)?;
        }
        self.make_again(app)?;
        if !doing.snapshot.is_empty() && !self.snapshots(&dataset)?.contains(&doing.snapshot) {
            self.ask("pool.snapshot.create", json!([{"dataset": dataset, "name": doing.snapshot}]))?;
        }
        self.start(&doing.target, self.patience.first, tell)
    }

    /// Take away what an install that failed had set up.
    fn take_back(&self, doing: &Doing) -> Result<()> {
        let id = &doing.target.app.id;
        self.take_app(&doing.target)?;
        let dataset = self.dataset(id)?;
        // (There was nothing of it before.)
        if doing.snapshot.is_empty() {
            return self.delete(&dataset);
        }
        if self.snapshots(&dataset)?.contains(&doing.snapshot) {
            self.roll_back(id, &doing.snapshot)?;
        }
        self.done(id, None, None)
    }

    /// Take the app off, of which TrueNAS keeps nothing then.
    fn take_app(&self, installed: &Installed) -> Result<()> {
        let id = &installed.app.id;
        if self.its_state(id)?.is_some() {
            let how = json!({"remove_images": false, "force_remove_custom_app": true}); // (not shown)
            self.have("app.delete", json!([name_of(id), how]), &mut |_| true)?;
        }
        self.drop_images(installed, &[]);
        Ok(())
    }

    /// The new version is in place of `now`, and runs.
    fn switched(&self, doing: &Doing, notes: &Notes, now: &Installed) -> Result<()> {
        let before = Before { installed: slim(now), snapshot: doing.snapshot.clone() };
        self.done(&now.app.id, Some(&doing.target), Some(&before))?;
        if let Some(oldest) = &notes.before {
            self.drop_images(&oldest.installed, &[&doing.target, now]);
        }
        Ok(())
    }

    /// Go back from `from` to `old`, with its data as it was in the snapshot.
    fn back_to(&self, old: &Installed, snapshot: &str, from: &Installed, tell: Tell) -> Result<()> {
        let doing = Doing::new(Stage::GoingBack, old, snapshot);
        self.set_doing(&doing)?;
        self.finish_going_back(&doing, tell)?;
        self.drop_images(from, &[old]);
        Ok(())
    }

    /// The data is as it was in the snapshot. Once: with the connection gone right after, the
    /// app runs, and what is put into it from then on is not to be rolled back too.
    fn data_goes_back(&self, doing: &Doing) -> Result<()> {
        if doing.rolled {
            return Ok(());
        }
        let id = &doing.target.app.id;
        self.stop(id)?;
        self.delete(&self.again(id)?)?;
        self.roll_back(id, &doing.snapshot)?;
        // (Nothing has started it yet.)
        self.set_doing(&Doing { rolled: true, ..doing.clone() })
    }

    fn finish_going_back(&self, doing: &Doing, tell: Tell) -> Result<()> {
        let (target, id) = (&doing.target, &doing.target.app.id);
        tell(Step::GoingBack);
        self.data_goes_back(doing)?;
        self.make_again(&target.app)?;
        // (The way back is not called off: there would be nothing to go to.)
        self.start(target, self.patience.update, &mut on(tell)).map_err(|why| match away(&why) {
            true => why,
            false => not_running(self.in_its_words(id, &why)),
        })?;
        // (An update that failed leaves the older way back as it was. Its snapshot is an older
        // one, which going back to a newer one does not touch.)
        let notes = self.notes(id)?.ok_or_else(not_there)?;
        let older = notes.before.filter(|before| before.snapshot != doing.snapshot);
        self.done(id, Some(target), older.as_ref())
    }

    fn change(&self, id: &str, change: &dyn Fn(&mut Installed), tell: Tell) -> Result<Installed> {
        self.alone(id, || self.change_now(id, change, tell))
    }

    fn change_now(&self, id: &str, change: &dyn Fn(&mut Installed), tell: Tell) -> Result<Installed> {
        self.mended(id, tell)?;
        let (notes, old) = self.installed(id)?;
        let mut new = old.clone();
        change(&mut new);
        if new == old && new.off {
            return Ok(new);
        }
        let doing = Doing::new(Stage::Changing, &new, "");
        self.set_doing(&doing)?;
        self.finish_changing(&doing, &notes, tell)?;
        Ok(new)
    }

    fn finish_changing(&self, doing: &Doing, notes: &Notes, tell: Tell) -> Result<()> {
        let (new, id) = (&doing.target, &doing.target.app.id);
        let why = match self.start(new, self.patience.first, tell) {
            Ok(()) => return self.done(id, Some(new), notes.before.as_ref()),
            Err(e) if away(&e) => return Err(e),
            Err(why) => why,
        };
        let Some(old) = &notes.app else { return Err(why) };
        let why = self.in_its_words(id, &why);
        self.start(old, self.patience.first, &mut on(tell))?;
        self.done(id, Some(old), notes.before.as_ref())?;
        Err(Told::new(format!("{NAME} didn't start that way, so nothing was changed."))
            .plain("The app didn't start that way, so nothing was changed.")
            .detail(why)
            .with_log()
            .into())
    }

    fn undo_copying(&self, notes: &Notes, now: &Installed, tell: Tell) -> Result<()> {
        self.start(now, self.patience.first, &mut on(tell))?;
        self.done(&now.app.id, Some(now), notes.before.as_ref())
    }

    /// An update that was cut off after the new version was put in place. That one may be
    /// converting a large library since, which must not be disturbed: where it runs it is left
    /// to it, and asked again another time.
    fn switch_again(&self, doing: &Doing, notes: &Notes, tell: Tell) -> Result<Mended> {
        let (target, id) = (&doing.target, &doing.target.app.id);
        let now = notes.app.as_ref().ok_or_else(not_there)?;
        let there = self.its_state(id)?.filter(|(state, containers)| {
            let runs = |image: &String| containers.iter().any(|one| one["image"].as_str() == Some(image));
            matches!(state.as_str(), "RUNNING" | "DEPLOYING") && pinned(target).iter().all(runs)
        });
        let up = match there {
            Some((state, _)) if !target.off => Ok(state == "RUNNING"),
            _ => self.put(target).and_then(|()| {
                if target.off {
                    Ok(true)
                } else {
                    self.comes_up(id, self.patience.first, tell)
                }
            }),
        };
        match up {
            Ok(true) => self.switched(doing, notes, now).map(|()| Mended::Finished),
            Ok(false) => Ok(Mended::Starting),
            // (Not the app's doing.)
            Err(e) if away(&e) => Err(e),
            Err(why) => {
                let why = self.in_its_words(id, &why);
                journal::note(format!("It did not start: {why}")); // (not shown)
                                                                   // (It may have been in use since, with nobody here to see that it had come up.
                                                                   // What was put into it then is not for anyone but the person to throw away.)
                if long_ago(doing.since) {
                    return Ok(Mended::Stuck(why));
                }
                self.back_to(now, &doing.snapshot, target, tell).map(|()| Mended::WentBack(why))
            }
        }
    }

    fn take_away(&self, doing: &Doing, notes: &Notes) -> Result<()> {
        let id = &doing.target.app.id;
        self.take_app(&doing.target)?;
        if let Some(before) = &notes.before {
            self.drop_images(&before.installed, &[]);
        }
        if doing.data_too {
            return self.delete(&self.dataset(id)?);
        }
        self.delete(&self.again(id)?)?;
        self.done(id, None, None)
    }

    /// Before something else is done with it.
    fn mended(&self, id: &str, tell: Tell) -> Result<()> {
        self.mend_now(id, tell)?.or_why()
    }

    fn mend_now(&self, id: &str, tell: Tell) -> Result<Mended> {
        let Some(notes) = self.notes(id)? else { return Ok(Mended::Nothing) };
        let Some(doing) = &notes.doing else { return Ok(Mended::Nothing) };
        self.settled(id)?;
        journal::note(format!("Finishing what was cut off: {:?}", doing.stage)); // (not shown)
        let done = match doing.stage {
            Stage::Installing => match self.set_up(doing, tell) {
                Ok(()) => self.done(id, Some(&doing.target), None),
                Err(e) if away(&e) => return Err(e),
                Err(why) => {
                    let why = self.in_its_words(id, &why);
                    // (As after an update: it may have been in use since.)
                    if long_ago(doing.since) {
                        return Ok(Mended::Stuck(why));
                    }
                    return self.take_back(doing).map(|()| Mended::TakenOff(why));
                }
            },
            Stage::Copying => self.undo_copying(&notes, notes.app.as_ref().ok_or_else(not_there)?, tell),
            Stage::Changing => self.finish_changing(doing, &notes, tell),
            Stage::Switching => return self.switch_again(doing, &notes, tell),
            Stage::GoingBack => self.finish_going_back(doing, tell),
            Stage::Removing => self.take_away(doing, &notes),
        };
        done.map(|()| Mended::Finished)
    }

    fn install_now(&self, app: &Server, folders: &Folders, tell: Tell) -> Result<Installed> {
        let id = &app.id;
        self.mended(id, tell)?;
        let notes = self.notes(id)?.unwrap_or_default();
        if let Some(there) = notes.app {
            return Ok(there);
        }
        // (An app that waits for its owner is not where one would look for it. Whether data
        // that was kept has one is only known once the app runs: `has_owner` moves it then.)
        let waits = account::known(app);
        let mut installed = slim(&Installed::of(app.clone(), self.free_port((!waits).then_some(app.port))?));
        installed.shared = !waits;
        installed.folders = self.allowed(app, folders)?;
        self.room_for(app)?;
        self.download(app, tell)?;
        journal::note(format!("Setting up {} {}", app.name, app.version)); // (not shown)
        let snapshot = if notes.kept { fresh(SNAPSHOT)? } else { String::new() };
        let doing = Doing::new(Stage::Installing, &installed, &snapshot);
        match self.set_up(&doing, tell) {
            Ok(()) => {
                self.done(id, Some(&installed), None)?;
                Ok(installed)
            }
            // (Out of reach: finished, or taken back, by `mend`.)
            Err(e) if away(&e) => Err(e),
            Err(Error::Cancelled) => self.take_back(&doing).and(Err(Error::Cancelled)),
            Err(why) => {
                let why = self.in_its_words(id, &why);
                self.take_back(&doing)?;
                Err(Told::new(format!("{NAME} didn't start, so it was taken off again."))
                    .plain("The app didn't start, so it was taken off again.")
                    .detail(why)
                    .action(Action::TryAgain)
                    .with_log()
                    .into())
            }
        }
    }

    fn update_now(&self, app: &Server, tell: Tell) -> Result<Updated> {
        let id = &app.id;
        self.mended(id, tell)?;
        let (notes, now) = self.installed(id)?;
        if now.app.same_images(app) || is_newer(&now.app.version, &app.version) {
            return Ok(Updated::Same);
        }
        let target = slim(&now.updated(app));
        self.room_for(app)?;
        self.download(app, tell)?;
        journal::note(format!("Updating {} from {} to {}", app.name, now.app.version, app.version)); // (not shown)
        let mut doing = Doing::new(Stage::Copying, &target, &fresh(SNAPSHOT)?);
        self.set_doing(&doing)?;
        tell(Step::Copying);
        let copied = self
            .stop(id)
            .and_then(|()| {
                self.ask("pool.snapshot.create", json!([{"dataset": self.dataset(id)?, "name": doing.snapshot}]))
            })
            .and_then(|_| {
                (doing.stage, doing.since) = (Stage::Switching, super::now());
                self.set_doing(&doing)
            });
        match copied {
            Ok(()) => {}
            Err(e) if away(&e) => return Err(e),
            Err(e) => {
                // Nothing of it has changed: as it was, and running again.
                self.undo_copying(&notes, &now, tell)?;
                return Err(Told::new(format!("{NAME} wasn't updated: its data couldn't be copied first."))
                    .plain("The app wasn't updated: its data couldn't be copied first.")
                    .detail(format!("It runs as before. The computer said: {e}"))
                    .action(Action::TryAgain)
                    .into());
            }
        }
        let why = match self.start(&doing.target, self.patience.update, tell) {
            Ok(()) => return self.switched(&doing, &notes, &now).map(|()| Updated::Yes),
            Err(e) if away(&e) => return Err(e),
            Err(why) => why,
        };
        let said = self.in_its_words(id, &why);
        journal::note(format!("It did not start: {said}")); // (not shown)
        self.back_to(&now, &doing.snapshot, &doing.target, tell)?;
        match why {
            Error::Cancelled => Err(Error::Cancelled),
            _ => Ok(Updated::WentBack(said)),
        }
    }

    fn go_back_now(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        let notes = self.notes(id)?.ok_or_else(not_there)?;
        // (Straight from an update that is not finished: it is what the person has enough of.)
        if let (Some(doing), Some(now)) = (&notes.doing, &notes.app) {
            if doing.stage == Stage::Switching && now.app.version == to {
                self.settled(id)?;
                self.back_to(now, &doing.snapshot, &doing.target, tell)?;
                return Ok(now.clone());
            }
        }
        let mended = self.mend_now(id, tell)?;
        let (notes, now) = self.installed(id)?;
        let before = notes.before.filter(|before| before.installed.app.version == to);
        // (It was on its way there already, or another device was quicker.)
        if now.app.version == to && (before.is_none() || mended != Mended::Nothing) {
            return Ok(now);
        }
        let before = before.ok_or_else(no_earlier)?;
        self.download(&before.installed.app, tell)?;
        // (What the person chose since stays: only the version and the data go back.)
        let mut old = Installed { app: before.installed.app, ..now.clone() };
        // (Its data is from before it had an owner, whom anyone at home could become now: to
        // where it was then, until it has one again.)
        if !before.installed.shared {
            (old.port, old.shared) = (before.installed.port, false);
        }
        self.back_to(&old, &before.snapshot, &now, tell)?;
        Ok(old)
    }

    /// Before the app goes and its data stays: where something was cut off, that is to be the
    /// data of a version that ran, and not what one that does not run made of it.
    fn data_to_keep(&self, id: &str, doing: &Doing) -> Result<()> {
        match doing.stage {
            Stage::GoingBack => self.data_goes_back(doing),
            Stage::Switching => not_in_the_middle(self.mend_now(id, &mut |_| true)?),
            Stage::Installing if !doing.snapshot.is_empty() => {
                // (Set up on data from an earlier time, and it does not come up: what stays is
                // that data as it was, and not what this version made of it.)
                if let Mended::Stuck(_) = self.mend_now(id, &mut |_| true)? {
                    journal::note("It never came up. Its data is as it was before it was set up again, without what was added since."); // (not shown)
                    self.take_back(doing)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn remove_now(&self, id: &str, data_too: bool) -> Result<()> {
        self.settled(id)?;
        if let (false, Some(doing)) = (data_too, self.notes(id)?.and_then(|notes| notes.doing)) {
            self.data_to_keep(id, &doing)?;
        }
        let Some(notes) = self.notes(id)? else { return Ok(()) };
        let cut_off = notes.doing.as_ref().map(|doing| &doing.target);
        let Some(target) = notes.app.as_ref().or(cut_off) else {
            return if data_too && notes.kept { self.delete(&self.dataset(id)?) } else { Ok(()) };
        };
        if let Some(cut_off) = cut_off {
            self.drop_images(cut_off, &[target]);
        }
        let mut doing = Doing::new(Stage::Removing, target, "");
        doing.data_too = data_too;
        self.set_doing(&doing)?;
        self.take_away(&doing, &notes)
    }

    /// Where the store itself asks the app something, a password too: only ever at an address of
    /// the home network. A name such as `nas.example.org` does not show that it is one, so it
    /// is looked up.
    fn near(&self, installed: &Installed) -> Result<String> {
        let named = self.address(installed)?;
        if is_local(&named) {
            return Ok(named);
        }
        let host = self.way.host();
        let found = (host.trim_matches(['[', ']']), installed.port).to_socket_addrs();
        let mut found = found.into_iter().flatten().map(|at| format!("http://{at}")); // (not shown)
        Ok(found.find(|at| is_local(at)).unwrap_or(named))
    }

    /// To its usual port, now that it has its owner.
    fn move_in(&self, installed: &Installed) -> Result<()> {
        let port = self.free_port(Some(installed.app.port))?;
        let moved = |one: &mut Installed| (one.port, one.shared) = (port, true);
        self.change(&installed.app.id, &moved, &mut |_| true).map(drop)
    }
}

impl Place for TrueNas {
    fn ready(&self) -> Result<Ready> {
        if self.pool()?.is_none() {
            return Ok(Ready::NeedsPodman);
        }
        let how = self.ask("docker.status", json!([]))?;
        match how["status"].as_str() {
            Some("RUNNING") => Ok(Ready::Yes),
            Some("PENDING" | "INITIALIZING") => Err(Told::new("TrueNAS is still starting its apps.")
                .detail("Try again in a minute.")
                .action(Action::TryAgain)
                .into()),
            _ => Err(Told::new("Apps don't run on that TrueNAS now.")
                .detail(format!("TrueNAS said: {}", how["description"].as_str().unwrap_or_default()))
                .action(Action::TryAgain)
                .into()),
        }
    }

    fn list(&self) -> Result<Vec<Found>> {
        if self.pool()?.is_none() {
            return Ok(Vec::new());
        }
        let root = format!("{}/", self.root()?);
        let how = json!({"extra": {"retrieve_children": false}, "select": ["id"]}); // (not shown)
        let said = self.ask("pool.dataset.query", json!([[["id", "^", root]], how]))?;
        let ids = said.as_array().into_iter().flatten().filter_map(|one| one["id"].as_str()?.strip_prefix(&root));
        let mut all = Vec::new();
        for id in ids.filter(|id| key_ok(id)) {
            match self.find(id) {
                Ok(found) => all.extend(found),
                // (What is written there makes no sense. The others are there all the same.)
                Err(Error::Parse(why)) => journal::note(format!("{id} can't be read: {why}")), // (not shown)
                Err(e) => return Err(e),
            }
        }
        Ok(all)
    }

    fn find(&self, id: &str) -> Result<Option<Found>> {
        match self.notes(id)? {
            Some(notes) => self.found(id, &notes),
            None => Ok(None),
        }
    }

    fn install(&self, app: &Server, folders: &Folders, tell: Tell) -> Result<Installed> {
        if let Some(problem) = app.problem() {
            return Err(Error::Unsupported(problem));
        }
        self.alone(&app.id, || self.install_now(app, folders, tell))
    }

    fn update(&self, app: &Server, tell: Tell) -> Result<Updated> {
        if let Some(problem) = app.problem() {
            return Err(Error::Unsupported(problem));
        }
        self.alone(&app.id, || self.update_now(app, tell))
    }

    fn go_back(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        self.alone(id, || self.go_back_now(id, to, tell))
    }

    fn mend(&self, id: &str, tell: Tell) -> Result<Mended> {
        match self.notes(id)?.is_some_and(|notes| notes.doing.is_some()) {
            true => self.alone(id, || self.mend_now(id, tell)),
            false => Ok(Mended::Nothing),
        }
    }

    fn share(&self, id: &str, shared: bool, _: Tell) -> Result<Installed> {
        let (_, now) = self.installed(id)?;
        match now.shared == shared {
            true => Ok(now),
            false if shared => {
                Err(Error::Unsupported("Make its owner's account first. The other devices can open it then.".into()))
            }
            false => Err(Error::Unsupported("On a TrueNAS, the other devices at home can always open an app.".into())),
        }
    }

    fn always_shared(&self) -> bool {
        true
    }

    fn give_folders(&self, id: &str, folders: &Folders, tell: Tell) -> Result<Installed> {
        let folders = self.allowed(&self.installed(id)?.1.app, folders)?;
        self.change(id, &|one| one.folders = folders.clone(), tell)
    }

    fn turn(&self, id: &str, on: bool, tell: Tell) -> Result<Installed> {
        self.change(id, &|one| one.off = !on, tell)
    }

    fn remove(&self, id: &str, data_too: bool) -> Result<()> {
        match self.notes(id)? {
            Some(_) => self.alone(id, || self.remove_now(id, data_too)),
            None => Ok(()),
        }
    }
    fn kept(&self, id: &str) -> Result<bool> {
        Ok(self.notes(id)?.is_some_and(|notes| notes.kept && notes.doing.is_none()))
    }

    fn address(&self, installed: &Installed) -> Result<String> {
        Ok(format!("http://{}:{}", self.way.host(), installed.port)) // (not shown)
    }

    fn address_at_home(&self, installed: &Installed) -> Option<String> {
        self.address(installed).ok().filter(|_| installed.shared)
    }

    /// (The person's things are in the pools, all of which are in one folder.)
    fn folders_in(&self, at: &str) -> Result<(String, Vec<String>)> {
        let at = if at.starts_with("/mnt/") { at.trim_end_matches('/') } else { "/mnt" }; // (not shown)
        let how = json!([at, [["type", "=", "DIRECTORY"]], {"select": ["name"], "limit": 1000}]); // (not shown)
        let said = self.ask("filesystem.listdir", how)?;
        let names = said.as_array().into_iter().flatten().filter_map(|one| one["name"].as_str());
        let names = names.filter(|name| !name.starts_with('.') && !is_ours(&format!("{at}/{name}")));
        let mut names: Vec<String> = names.map(str::to_string).collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok((at.into(), names))
    }

    fn top(&self) -> &str {
        "/mnt" // (not shown)
    }

    fn may_give(&self, at: &str) -> bool {
        in_a_pool(at) && !is_ours(at)
    }

    /// Tell TrueNAS which pool to keep its apps on: the one with the most room. What runs them
    /// is there already.
    fn get_podman(&self) -> Result<()> {
        let pools = self.ask("pool.query", json!([]))?;
        let healthy = pools.as_array().into_iter().flatten().filter(|pool| pool["healthy"] == true);
        let best = healthy.max_by_key(|pool| pool["free"].as_u64().unwrap_or(0));
        let Some(name) = best.and_then(|pool| pool["name"].as_str()) else {
            return Err(Told::new("That TrueNAS has no pool to keep apps on yet.")
                .detail("Make one from its disks first, on its own page under Storage.")
                .into());
        };
        self.have("docker.update", json!([{"pool": name}]), &mut |_| true)
    }

    fn let_go(&self) -> Result<()> {
        match self.key {
            Some(key) => self.ask("api_key.delete", json!([key])).map(drop),
            None => Ok(()),
        }
    }

    fn has_owner(&self, http: &dyn Http, installed: &Installed) -> Result<bool> {
        let made = account::is_made(http, &installed.app, &self.near(installed)?)?;
        if made && !installed.shared {
            // (Cut off right after the account was made.)
            self.move_in(installed)?;
        }
        Ok(made)
    }

    fn make_owner(&self, http: &dyn Http, installed: &Installed, who: &Owner) -> Result<()> {
        account::make(http, installed, &self.near(installed)?, who)?;
        self.move_in(installed)
    }
}

#[cfg(test)]
mod tests;
