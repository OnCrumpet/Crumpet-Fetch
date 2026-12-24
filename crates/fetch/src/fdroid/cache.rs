//! One repository, kept on the device: asked seldom, read cheaply.
//!
//! What costs what, and how each is kept small:
//!
//! * **Asking whether anything changed** is one small request for `entry.jar`
//!   (F-Droid's is under 3 KB), at most every [`ASK_EVERY`], and conditional: the
//!   server is shown the `ETag` and `Last-Modified` it gave last time and answers
//!   "not modified" with no body. The `timestamp` inside the signed entry then says
//!   whether the index is another one than the one kept.
//! * **Catching up** uses the repository's list of changes since the state kept
//!   here, where it offers one (`diffs` in the entry): for F-Droid a day's changes
//!   are tens of kilobytes where the index is 78 MB.
//! * **Reading the index whole** happens the first time, when the repository offers
//!   no list of changes from the state kept (too old, or a small repository that
//!   makes none), or when the person's language changed: then apart from whatever
//!   the person is doing, which goes on with the texts there are, and not on a
//!   connection known to be paid for by the megabyte (see [`on_metered_connection`]).
//!   The file is downloaded to
//!   disk, its sha256 is held against the signed entry's, and it is read as it
//!   streams by, one app at a time (see `index::stream`).
//! * **What is kept** is `apps.jsonl`: one line an app, holding only what Crumpet
//!   uses, in the person's language and English (for F-Droid about a quarter of
//!   its index), and `list.json`: every app's name, summary and icon, with where
//!   its line is (about a megabyte for F-Droid). A search reads the second, once,
//!   and holds it; an app's page reads that app's one line of the first.
//!
//! Nothing here is ever fetched for a search of F-Droid itself: that goes to
//! F-Droid's search service (see `source::fdroid`).
//!
//! Folder: `<cache>/repos/<id>/` with `state.json`, `repo.json`, `apps.jsonl`,
//! `list.json`.
//!
//! [Run from an Arch Linux VM against f-droid.org, guardianproject.info, microg.org
//! and briarproject.org on 2026-12-18: first read, "not modified", and a catch-up
//! by list of changes. Not run on a phone: how long the first read of F-Droid's
//! index takes there is not measured.]

use super::index::{self, Entry, EntryFile, Package, RepoInfo};
use super::jar;
use super::refused;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::told::{Action, Told};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock, TryLockError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often a repository is asked whether it changed, at most.
pub const ASK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// How long one that failed is left alone, where there is something kept to read
/// meanwhile, and where there is nothing: every search and every page of its apps would
/// otherwise wait for a server that is down, one after the other.
const TRY_AGAIN: Duration = Duration::from_secs(10 * 60);
const TRY_AGAIN_FOR_THE_FIRST: Duration = Duration::from_secs(60);
/// The most an index or a list of changes may weigh. F-Droid's archive, the
/// largest known, is 127 MB.
const INDEX_AT_MOST: u64 = 400 << 20;

/// Whether the connection is known to be paid for by the megabyte.
static METERED: AtomicBool = AtomicBool::new(false);

/// Say whether this device is on a connection paid for by the megabyte, where the
/// client knows (Android says). While it is, a change of language does not fetch an
/// index again that is here already: 78 MB for F-Droid. Everything else goes on.
pub fn on_metered_connection(yes: bool) {
    METERED.store(yes, Ordering::Relaxed);
}

/// The lock on a repository's folder. One for the whole program, not one for each
/// [`Repo`]: a client makes new ones whenever a setting changes, while the old ones may
/// still be writing there.
fn lock_on(dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    LOCKS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).entry(dir.to_path_buf()).or_default().clone()
}

/// What is remembered of a repository between runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct State {
    /// The entry's `timestamp` of the index that `apps.jsonl` was made from. 0:
    /// nothing is kept yet.
    pub timestamp: u64,
    /// What the server said of `entry.jar` last time, to show it next time.
    pub etag: Option<String>,
    pub modified: Option<String>,
    /// When it last answered (Unix seconds), whatever it said.
    pub asked: u64,
    /// When asking it last failed, if it has not answered since.
    pub tried: u64,
    /// The language the kept texts were chosen for.
    pub language: String,
    /// The fingerprint the kept index was signed under.
    pub fingerprint: String,
    pub apps: u64,
}

/// What asking a repository came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refreshed {
    /// Asked recently enough: no request was made.
    NotDue,
    /// Asked, and it is as it was.
    Unchanged,
    /// Caught up by a list of changes.
    CaughtUp,
    /// Its index was read whole.
    ReadWhole,
}

/// What a search needs of an app, held for all of a repository's apps at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// The icon's place under the repository's address.
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub added: u64,
    pub updated: u64,
    /// Where its line starts in `apps.jsonl`.
    at: u64,
}

#[derive(Debug, Default)]
pub struct Listing {
    pub rows: Vec<Row>,
    by_id: HashMap<String, usize>,
}

impl Listing {
    pub fn get(&self, id: &str) -> Option<&Row> {
        self.by_id.get(id).map(|at| &self.rows[*at])
    }
}

pub struct Repo {
    /// Its short name in app ids and folder names: `izzyondroid`.
    pub id: String,
    /// What it is shown as before its own name is known.
    pub name: String,
    pub address: String,
    /// The fingerprint its `entry.jar` must be signed under.
    pub fingerprint: String,
    dir: PathBuf,
    http: Arc<dyn Http>,
    language: Arc<RwLock<String>>,
    /// With which state of the folder it was read from: another `Repo` may have
    /// brought that up to date since.
    listing: Mutex<Option<(u64, String, Arc<Listing>)>>,
    /// Held while it is being asked or rewritten, so that two at once do not.
    busy: Arc<Mutex<()>>,
    /// Why it was last refused, for a client to show.
    problem: Mutex<Option<Told>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// How many seconds ago that was. A time still to come (the clock was wrong then, or is
/// now) is long ago, not never.
fn since(at: u64) -> u64 {
    now().checked_sub(at).unwrap_or(u64::MAX)
}

/// One line of `apps.jsonl`, as far as a search needs it.
#[derive(Deserialize)]
struct BriefLine {
    id: String,
    app: BriefApp,
}

#[derive(Deserialize)]
struct BriefApp {
    #[serde(default)]
    metadata: index::Metadata,
}

#[derive(Deserialize)]
struct Line {
    app: Package,
}

impl Repo {
    pub fn new(
        id: &str,
        name: &str,
        address: &str,
        fingerprint: &str,
        cache: &Path,
        http: Arc<dyn Http>,
        language: Arc<RwLock<String>>,
    ) -> Repo {
        let dir = cache.join("repos").join(id);
        Repo {
            id: id.to_string(),
            name: name.to_string(),
            address: address.trim_end_matches('/').to_string(),
            fingerprint: jar::fingerprint(fingerprint).unwrap_or_default(),
            busy: lock_on(&dir),
            dir,
            http,
            language,
            listing: Mutex::new(None),
            problem: Mutex::new(None),
        }
    }

    fn language(&self) -> String {
        let language = self.language.read().map(|l| l.clone()).unwrap_or_default();
        if language.trim().is_empty() {
            "en".to_string()
        } else {
            language
        }
    }

    pub fn state(&self) -> State {
        std::fs::read(self.dir.join("state.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, state: &State) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_whole(&self.dir.join("state.json"), &serde_json::to_vec(state)?)
    }

    /// Whether anything of it is kept to read.
    pub fn kept(&self) -> bool {
        self.state().timestamp > 0 && self.dir.join("apps.jsonl").is_file()
    }

    /// Whether it is time to ask it again.
    pub fn due(&self) -> bool {
        let state = self.state();
        !self.resting(&state) && (state.timestamp == 0 || since(state.asked) >= ASK_EVERY.as_secs())
    }

    /// Whether it failed so lately that it is not asked again yet.
    fn resting(&self, state: &State) -> bool {
        let pause = if state.timestamp > 0 { TRY_AGAIN } else { TRY_AGAIN_FOR_THE_FIRST };
        state.tried > 0 && since(state.tried) < pause.as_secs()
    }

    /// What to say while nothing of it is kept and it is not asked again yet.
    pub fn not_here_yet(&self) -> Error {
        self.problem().map_or_else(
            || Error::Network(format!("The list from {} did not arrive. Try again.", self.name)),
            Error::from,
        )
    }

    /// Whether what is kept has its texts in another language than the person's.
    fn in_another_language(&self, state: &State) -> bool {
        state.timestamp > 0 && plain(&state.language) != plain(&self.language())
    }

    /// Read the index again in the person's language, where they changed it: apart from
    /// whatever is being done, which goes on with the texts there are.
    pub fn follow_language(self: &Arc<Self>) {
        // (The folders being read again now: every page of a repository's apps asks.)
        static UNDER_WAY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
        let under_way = || UNDER_WAY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let wanted = |repo: &Repo| {
            let state = repo.state();
            repo.in_another_language(&state) && !repo.resting(&state) && !METERED.load(Ordering::Relaxed)
        };
        if !wanted(self) || under_way().contains(&self.dir) {
            return;
        }
        under_way().push(self.dir.clone());
        let repo = self.clone();
        std::thread::spawn(move || {
            let _ = repo.refresh_where(true, wanted);
            under_way().retain(|dir| *dir != repo.dir);
        });
    }

    /// Why it was last refused, if it was and has not been read properly since: as
    /// it is told, for a client's list of repositories.
    pub fn problem(&self) -> Option<Told> {
        self.problem.lock().ok()?.clone()
    }

    /// The `repo` block as kept: its own name and description, and what it calls
    /// its categories and anti-features.
    pub fn info(&self) -> RepoInfo {
        std::fs::read(self.dir.join("repo.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// The repository's own name for itself, in the person's language, once read.
    pub fn own_name(&self) -> Option<String> {
        index::said(&self.info().name, &self.language()).map(|name| name.trim().to_string()).filter(|n| !n.is_empty())
    }

    /// Ask the repository whether it changed, and take in what did. Unless `force`,
    /// not more often than [`ASK_EVERY`]. What is kept stays as it was whenever
    /// this fails: a refused signature changes nothing on the device.
    ///
    /// Only `force` takes the texts of a new language too, which is the whole index
    /// again; [`Repo::follow_language`] does that apart.
    pub fn refresh(&self, force: bool) -> Result<Refreshed> {
        // Where it is being brought up to date already, what is kept is read meanwhile.
        if !force && self.kept() && matches!(self.busy.try_lock(), Err(TryLockError::WouldBlock)) {
            return Ok(Refreshed::NotDue);
        }
        self.refresh_where(force, |repo| force || repo.due())
    }

    /// The same, where `wanted` still holds once it is this one's turn.
    fn refresh_where(&self, force: bool, wanted: impl Fn(&Repo) -> bool) -> Result<Refreshed> {
        let _busy = self.busy.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !wanted(self) {
            return Ok(Refreshed::NotDue);
        }
        let done = self.refresh_now(force);
        // Looking at a repository that is not added yet leaves nothing where it fails.
        if done.is_err() && (!force || self.kept()) {
            let _ = self.save(&State { tried: now(), ..self.state() });
        }
        if let Ok(mut problem) = self.problem.lock() {
            *problem = done.as_ref().err().map(|error| error.told(&self.name));
        }
        done
    }

    fn refresh_now(&self, translate: bool) -> Result<Refreshed> {
        let mut state = self.state();
        let translate = translate && !METERED.load(Ordering::Relaxed);
        let language = match self.in_another_language(&state) && !translate {
            true => state.language.clone(),
            false => self.language(),
        };
        // What the server gave last time is only shown to it while what it stood
        // for is still here.
        let kept = self.kept() && state.fingerprint == self.fingerprint;
        let (etag, modified) = if kept { (state.etag.clone(), state.modified.clone()) } else { (None, None) };
        let url = format!("{}/entry.jar", self.address);
        let answer = self.http.get_if_changed(&url, etag.as_deref(), modified.as_deref(), jar::JAR_AT_MOST)?;
        let same_language = plain(&state.language) == plain(&language);
        let Some(answer) = answer else {
            if same_language {
                state.asked = now();
                state.tried = 0;
                self.save(&state)?;
                return Ok(Refreshed::Unchanged);
            }
            // Unchanged, but kept for another language: asked for in full.
            let again = self.http.get_if_changed(&url, None, None, jar::JAR_AT_MOST)?;
            let again = again
                .ok_or_else(|| Error::Network(format!("The list from {} did not arrive. Try again.", self.name)))?;
            return self.take(again, state, &language);
        };
        self.take(answer, state, &language)
    }

    /// A newly fetched `entry.jar`: check it, and bring what is kept up to it.
    fn take(&self, answer: crate::http::Changed, mut state: State, language: &str) -> Result<Refreshed> {
        let signed = jar::verify(&answer.bytes, Some(&self.fingerprint)).map_err(|why| refused(&self.name, &why))?;
        let entry = Entry::read(&signed.entry)?;
        let kept = self.kept() && state.fingerprint == self.fingerprint;
        let same_language = plain(&state.language) == plain(language);
        let outcome =
            if kept && (entry.timestamp < state.timestamp || same_language && entry.timestamp == state.timestamp) {
                // The same index; or an older one, from a mirror that lags or from
                // someone replaying an old signed file. Either way what is here stays, also
                // where it would be read again for another language.
                Refreshed::Unchanged
            } else {
                let diff = entry
                    .diffs
                    .get(&state.timestamp.to_string())
                    .filter(|diff| kept && same_language && diff.size < entry.index.size);
                let apps = match diff {
                    Some(diff) => self.read(diff, language, true),
                    None => self.read(&entry.index, language, false),
                }?;
                state.timestamp = entry.timestamp;
                state.language = language.to_string();
                state.fingerprint = self.fingerprint.clone();
                state.apps = apps;
                // The list a search reads, made anew and kept beside.
                if let Ok(mut listing) = self.listing.lock() {
                    *listing = None;
                }
                let _ = std::fs::remove_file(self.dir.join("list.json"));
                let rows = self.read_rows(language);
                let _ = write_whole(&self.dir.join("list.json"), &serde_json::to_vec(&rows).unwrap_or_default());
                if diff.is_some() {
                    Refreshed::CaughtUp
                } else {
                    Refreshed::ReadWhole
                }
            };
        state.etag = answer.etag;
        state.modified = answer.modified;
        state.asked = now();
        state.tried = 0;
        self.save(&state)?;
        Ok(outcome)
    }

    /// Download an index or a list of changes, hold it against the checksum the
    /// signed entry gives, and write `apps.jsonl` and `repo.json` anew from it.
    /// Says how many apps are kept after.
    fn read(&self, file: &EntryFile, language: &str, changes: bool) -> Result<u64> {
        if file.size > INDEX_AT_MOST {
            return Err(Told::new(format!("{}'s list of apps is too large to read.", self.name))
                .detail(format!(
                    "Its signed entry gives {} as {} MB. Crumpet Market reads at most {} MB.",
                    file.name,
                    file.size.div_ceil(1 << 20),
                    INDEX_AT_MOST >> 20
                ))
                .into());
        }
        std::fs::create_dir_all(&self.dir)?;
        let download = self.dir.join("index.download");
        let url = format!("{}{}", self.address, file.name);
        let fetched = self.http.download(&url, &download, &mut |so_far, _| so_far <= file.size.max(1 << 20) * 2);
        let checked = fetched.and_then(|sha256| {
            if sha256.eq_ignore_ascii_case(&file.sha256) {
                Ok(())
            } else {
                Err(Told::new(format!("{}'s list of apps arrived damaged.", self.name))
                    .detail(format!(
                        "{url} should have the SHA-256 {}, as the repository's signed entry says, and has {sha256}. \
                         Nothing was changed.",
                        file.sha256
                    ))
                    .action(Action::TryAgain)
                    .into())
            }
        });
        let done = checked.and_then(|()| {
            let from = std::fs::File::open(&download)?;
            if changes {
                self.apply(from, language)
            } else {
                self.write_whole(from, language)
            }
        });
        let _ = std::fs::remove_file(&download);
        done
    }

    /// `apps.jsonl` and `repo.json` from a whole index.
    fn write_whole(&self, from: impl Read, language: &str) -> Result<u64> {
        let fresh = self.dir.join("apps.jsonl.new");
        let mut out = BufWriter::new(std::fs::File::create(&fresh)?);
        let mut repo = Value::Null;
        let mut count = 0u64;
        index::stream(from, &mut |block| repo = block, &mut |id, mut app| {
            if !crate::model::valid_key(crate::model::SourceKind::FDroid, &id) || !app.is_object() {
                return Ok(());
            }
            index::slim(&mut app);
            index::prune(&mut app, language);
            write_line(&mut out, &id, &app)?;
            count += 1;
            Ok(())
        })?;
        out.flush()?;
        drop(out);
        index::slim_repo(&mut repo);
        index::prune_repo(&mut repo, language);
        write_whole(&self.dir.join("repo.json"), &serde_json::to_vec(&repo)?)?;
        std::fs::rename(&fresh, self.dir.join("apps.jsonl"))?;
        Ok(count)
    }

    /// The same from what is kept and a list of changes laid over it.
    fn apply(&self, from: impl Read, language: &str) -> Result<u64> {
        // The changes, down to what is kept of an app: small beside the list itself.
        let mut changed: HashMap<String, Value> = HashMap::new();
        let mut repo_changes = Value::Null;
        index::stream(from, &mut |block| repo_changes = block, &mut |id, mut app| {
            if crate::model::valid_key(crate::model::SourceKind::FDroid, &id) {
                index::slim(&mut app);
                index::prune_changes(&mut app, language);
                changed.insert(id, app);
            }
            Ok(())
        })?;
        let fresh = self.dir.join("apps.jsonl.new");
        let mut out = BufWriter::new(std::fs::File::create(&fresh)?);
        let mut count = 0u64;
        let old = BufReader::new(std::fs::File::open(self.dir.join("apps.jsonl"))?);
        for line in old.lines() {
            let line = line?;
            let Some(id) = id_of(&line) else { continue };
            match changed.remove(id) {
                // Untouched: copied as it is, not read.
                None => {
                    out.write_all(line.as_bytes())?;
                    out.write_all(b"\n")?;
                    count += 1;
                }
                // Taken away.
                Some(Value::Null) => {}
                Some(changes) => {
                    let Ok(Value::Object(mut whole)) = serde_json::from_str::<Value>(&line) else { continue };
                    let mut app = whole.remove("app").unwrap_or(Value::Null);
                    index::merge(&mut app, changes);
                    index::prune(&mut app, language);
                    write_line(&mut out, id, &app)?;
                    count += 1;
                }
            }
        }
        // What is left is new.
        let mut added: Vec<(String, Value)> = changed.into_iter().filter(|(_, app)| app.is_object()).collect();
        added.sort_by(|a, b| a.0.cmp(&b.0));
        for (id, changes) in added {
            let mut app = Value::Null;
            index::merge(&mut app, changes);
            index::prune(&mut app, language);
            write_line(&mut out, &id, &app)?;
            count += 1;
        }
        out.flush()?;
        drop(out);
        if repo_changes.is_object() {
            let mut repo = std::fs::read(self.dir.join("repo.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .unwrap_or(Value::Null);
            index::slim_repo(&mut repo_changes);
            index::merge(&mut repo, repo_changes);
            index::prune_repo(&mut repo, language);
            write_whole(&self.dir.join("repo.json"), &serde_json::to_vec(&repo)?)?;
        }
        std::fs::rename(&fresh, self.dir.join("apps.jsonl"))?;
        Ok(count)
    }

    /// Every app's name and summary, from `list.json`, read once and held until the
    /// repository next changes. Empty where nothing is kept.
    pub fn listing(&self) -> Arc<Listing> {
        let mut held = self.listing.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = self.state();
        if let Some((_, _, listing)) =
            held.as_ref().filter(|(at, language, _)| (*at, language) == (state.timestamp, &state.language))
        {
            return listing.clone();
        }
        let kept: Option<Vec<Row>> =
            std::fs::read(self.dir.join("list.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        // Without the list (a folder from before there was one, a list that was
        // lost), the apps themselves are read for it.
        let rows = kept.unwrap_or_else(|| self.read_rows(&self.language()));
        let by_id = rows.iter().enumerate().map(|(at, row)| (row.id.clone(), at)).collect();
        let listing = Arc::new(Listing { rows, by_id });
        *held = Some((state.timestamp, state.language, listing.clone()));
        listing
    }

    /// The same read from `apps.jsonl` itself, line by line.
    fn read_rows(&self, language: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let Ok(file) = std::fs::File::open(self.dir.join("apps.jsonl")) else { return rows };
        let mut reader = BufReader::new(file);
        let (mut at, mut line) = (0u64, String::new());
        loop {
            line.clear();
            let Ok(read) = reader.read_line(&mut line) else { break };
            if read == 0 {
                break;
            }
            if let Ok(brief) = serde_json::from_str::<BriefLine>(&line) {
                let metadata = brief.app.metadata;
                let text = |texts: &index::Texts| {
                    index::said(texts, language).map(|text| text.trim().to_string()).unwrap_or_default()
                };
                let name = text(&metadata.name);
                rows.push(Row {
                    name: if name.is_empty() { brief.id.clone() } else { name },
                    summary: text(&metadata.summary),
                    icon: index::said(&metadata.icon, language)
                        .map(|icon| icon.name.clone())
                        .filter(|name| index::in_repository(name)),
                    categories: metadata.categories,
                    added: metadata.added,
                    updated: metadata.updated,
                    id: brief.id,
                    at,
                });
            }
            at += read as u64;
        }
        rows
    }

    /// One app, whole, from its line.
    pub fn app(&self, id: &str) -> Option<Package> {
        let at = self.listing().get(id)?.at;
        let mut file = std::fs::File::open(self.dir.join("apps.jsonl")).ok()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut line = String::new();
        BufReader::new(file).read_line(&mut line).ok()?;
        // The file may have been rewritten since the list was made.
        (id_of(&line) == Some(id)).then_some(())?;
        serde_json::from_str::<Line>(&line).ok().map(|line| line.app)
    }

    /// The apps whose name, summary or id has every word of `query`, best first: a
    /// name that is the query, then one that starts with it, then one that has it,
    /// then the rest; newest change first among equals.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Row> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let whole = words.join(" ");
        let listing = self.listing();
        let mut found: Vec<(u8, &Row)> = listing
            .rows
            .iter()
            .filter_map(|row| {
                let name = row.name.to_lowercase();
                let rest = format!("{} {}", row.summary.to_lowercase(), row.id.to_lowercase());
                words.iter().all(|word| name.contains(word) || rest.contains(word)).then(|| {
                    let rank = if name == whole {
                        0
                    } else if name.starts_with(&whole) {
                        1
                    } else if words.iter().all(|word| name.contains(word)) {
                        2
                    } else {
                        3
                    };
                    (rank, row)
                })
            })
            .collect();
        found.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| b.1.updated.cmp(&a.1.updated)).then_with(|| a.1.id.cmp(&b.1.id))
        });
        found.into_iter().take(limit).map(|(_, row)| row.clone()).collect()
    }

    /// Forget everything kept of it.
    pub fn forget(&self) {
        let _busy = self.busy.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = std::fs::remove_dir_all(&self.dir);
        if let Ok(mut listing) = self.listing.lock() {
            *listing = None;
        }
    }
}

/// The language without its country: "pt" of "pt-BR".
fn plain(language: &str) -> String {
    language.replace('_', "-").split('-').next().unwrap_or("").to_ascii_lowercase()
}

/// A line of `apps.jsonl` always starts `{"id":"<id>","app":`, and an id has
/// nothing in it that JSON writes another way, so it is read without reading the
/// line.
fn id_of(line: &str) -> Option<&str> {
    line.strip_prefix("{\"id\":\"")?.split_once("\",\"app\":").map(|(id, _)| id)
}

fn write_line(out: &mut impl Write, id: &str, app: &Value) -> Result<()> {
    out.write_all(b"{\"id\":\"")?;
    out.write_all(id.as_bytes())?;
    out.write_all(b"\",\"app\":")?;
    serde_json::to_writer(&mut *out, app)?;
    out.write_all(b"}\n")?;
    Ok(())
}

/// Written beside and moved into place, so that a file is never half there.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let beside = path.with_extension("new");
    std::fs::write(&beside, bytes)?;
    std::fs::rename(&beside, path)?;
    Ok(())
}
