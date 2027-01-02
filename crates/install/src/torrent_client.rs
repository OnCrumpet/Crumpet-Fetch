//! Crumpet Market's own torrent client, so that torrents need no other program.
//!
//! The work is the `librqbit` library's; this is the small part that fits it to
//! the store: one session for as long as the app runs, started the first time it
//! is needed, which puts files in the person's downloads folder and remembers
//! what it was fetching, so that a download goes on where it stopped the next
//! time the app is opened.
//!
//! Each torrent is shared with others or not, as the person chose for it (and
//! for torrents they made no choice for). A shared one is sent to others while it
//! downloads and once it is here. One that is not shared is fetched by a second
//! session made never to send anything: no list of what it has, no pieces asked
//! for. A torrent whose choice changes is moved from one session to the other,
//! keeping what arrived. [Some clients send less to one that never sends anything
//! back, so a torrent that is not shared may download more slowly: not measured.]
//!
//! [Run on Linux: one session fetching from another on the same computer (the
//! test below), and Debian's own torrent from the internet. Not run on Windows or
//! macOS, and not built for Android.]

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::torrent::{Client, Progress};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions, SessionPersistenceConfig};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Own {
    /// Where the files go.
    folder: PathBuf,
    /// Where the sessions keep what they were doing: the one that shares in this
    /// folder (where the one session there used to be kept its), the one that
    /// does not in `private` inside it.
    notes: PathBuf,
    /// What a torrent the person made no choice for does: shared or not.
    share: Arc<AtomicBool>,
    /// Each torrent's own choice, by what the store knows it by, kept beside the notes.
    chosen: Arc<Mutex<std::collections::HashMap<String, bool>>>,
    /// The link each torrent was added from, for moving one whose description has
    /// not arrived yet. [Not kept between runs: a link can hold a key.]
    links: Mutex<std::collections::HashMap<String, String>>,
    /// What was asked for since the app started, by what the store knows each
    /// by: the torrent's own hash once its description has arrived, `None` until.
    asked: Arc<Mutex<std::collections::HashMap<String, Option<Id20>>>>,
    /// The adding of each torrent that is still under way (its description has yet to
    /// arrive). One that is no longer in here was let go of, or begun again: whatever it
    /// brings is not wanted any more. (Taken before `asked` where both are.)
    adding: Arc<Mutex<std::collections::HashMap<String, Arc<Adding>>>>,
    /// Held while a torrent is put into a session, one at a time: so that one which turns
    /// out not to be wanted is out again before the same one is put in anew.
    putting: Arc<tokio::sync::Mutex<()>>,
    /// The torrents all of which arrived, by hash: kept beside the session's notes,
    /// because one that was stopped from sharing is not looked over again when the
    /// client starts, and would read as not begun.
    arrived: Arc<Mutex<std::collections::HashSet<String>>>,
    /// Peers to try first, besides those the torrent's trackers name (a test's).
    first_peers: Vec<std::net::SocketAddr>,
    /// Find peers only among `first_peers`: no trackers, no DHT (a test's).
    alone: bool,
    /// The session that shares, and the one that sends nothing, each started the
    /// first time it is needed.
    shared: Mutex<Option<Running>>,
    private: Mutex<Option<Running>>,
}

/// One torrent on its way in.
struct Adding {
    /// Into the session that shares, or the other.
    share: bool,
    /// Told when it is not wanted any more, so that it stops asking for it.
    given_up: tokio::sync::Notify,
}

struct Running {
    runtime: tokio::runtime::Runtime,
    session: Arc<Session>,
}

impl Own {
    /// A client that puts files in `folder` and keeps its notes in `notes`.
    /// Nothing is started, and nothing is sent, until a torrent is added (or
    /// `resume` finds one that was not finished).
    pub fn new(folder: &Path, notes: &Path) -> Own {
        let asked = pages_kept(notes);
        Own {
            folder: folder.to_path_buf(),
            notes: notes.to_path_buf(),
            share: Arc::new(AtomicBool::new(false)),
            chosen: Arc::new(Mutex::new(chosen_kept(notes, &asked))),
            links: Mutex::new(Default::default()),
            asked: Arc::new(Mutex::new(asked)),
            adding: Default::default(),
            putting: Default::default(),
            arrived: Arc::new(Mutex::new(arrived_kept(notes))),
            first_peers: Vec::new(),
            alone: false,
            shared: Mutex::new(None),
            private: Mutex::new(None),
        }
    }

    /// Go on with what was being fetched when the app was last closed. Does
    /// nothing, and starts nothing, where there was none. A torrent in the session
    /// that shares, which is not to be shared (all of them, before the person could
    /// choose for each, where sharing was not asked for), moves to the other.
    pub fn resume(&self) {
        for share in [true, false] {
            let was_fetching = std::fs::read_to_string(self.notes_of(share).join("session.json")) // (not shown)
                .map(|notes| notes.contains("info_hash")) // (not shown)
                .unwrap_or(false);
            if was_fetching {
                let _ = self.with(share, |_, _| ());
            }
        }
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for (key, id) in asked {
            if let Some(id) = id.filter(|_| !self.wants_shared(&key)) {
                if self.found_in(true, id) {
                    let _ = self.move_to(&key, id, false);
                }
            }
        }
    }

    /// Where the session that shares, or the one that does not, keeps its notes.
    fn notes_of(&self, share: bool) -> PathBuf {
        match share {
            true => self.notes.clone(),
            false => self.notes.join("private"), // (not shown)
        }
    }

    /// Whether the person wants this torrent shared: their choice for it, else the default.
    fn wants_shared(&self, key: &str) -> bool {
        let chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner()).get(key).copied();
        chosen.unwrap_or_else(|| self.share.load(Ordering::SeqCst))
    }

    /// Whether the session that shares (or the other) has this torrent.
    fn found_in(&self, share: bool, id: Id20) -> bool {
        let running = self.session(share).lock().unwrap_or_else(|e| e.into_inner());
        running.as_ref().is_some_and(|running| running.session.get(TorrentIdOrHash::Hash(id)).is_some())
    }

    /// Is it stopped here with some of its files gone (see `is_lost`)?
    fn has_lost(&self, id: Id20) -> bool {
        let running = self.session(false).lock().unwrap_or_else(|e| e.into_inner());
        let torrent = running.as_ref().and_then(|running| running.session.get(TorrentIdOrHash::Hash(id)));
        torrent.is_some_and(|torrent| is_lost(&torrent, &self.arrived.lock().unwrap_or_else(|e| e.into_inner())))
    }

    fn session(&self, share: bool) -> &Mutex<Option<Running>> {
        if share {
            &self.shared
        } else {
            &self.private
        }
    }

    /// Is this torrent still on its way into the session it is not to be in any more? Then
    /// it is given up there, and is begun again in the other.
    fn begin_again(&self, key: &str, share: bool) -> Result<()> {
        {
            let mut adding = self.adding.lock().unwrap_or_else(|e| e.into_inner());
            match adding.get(key) {
                Some(one) if one.share != share => one.given_up.notify_one(),
                _ => return Ok(()),
            }
            adding.remove(key);
        }
        let link = self.links.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned();
        let begun = link.map_or(Ok(()), |link| self.add(key, &link));
        if begun.is_err() {
            self.asked.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
        }
        begun
    }

    /// Move a torrent into the session that shares (or the other), keeping what has
    /// arrived: taken out of the one it is in, and added to the other over the same
    /// folder, which looks over what is there and goes on.
    fn move_to(&self, key: &str, id: Id20, share: bool) -> Result<()> {
        // (What was lost would be fetched again there, with nobody having asked for it.)
        if self.has_lost(id) {
            return Ok(());
        }
        let torrent = {
            let from = self.session(!share).lock().unwrap_or_else(|e| e.into_inner());
            let Some(from) = from.as_ref() else { return Ok(()) };
            let Some(torrent) = from.session.get(TorrentIdOrHash::Hash(id)) else { return Ok(()) };
            let bytes = torrent.with_metadata(|known| known.torrent_bytes.clone()).ok().filter(|b| !b.is_empty());
            let _ = from.runtime.block_on(from.session.delete(TorrentIdOrHash::Hash(id), false));
            bytes
        };
        let link = self.links.lock().unwrap_or_else(|e| e.into_inner()).get(key).cloned();
        let add = match (torrent, link) {
            (Some(bytes), _) => AddTorrent::from_bytes(bytes),
            (None, Some(link)) if !link.starts_with('/') && !link.starts_with("file://") => AddTorrent::from_url(link), // (not shown)
            // Found again by its hash alone, among those who share it.
            (None, _) => AddTorrent::from_url(format!("magnet:?xt=urn:btih:{}", id.as_string())), // (not shown)
        };
        let options = self.options_for(key);
        self.with(share, |runtime, session| {
            runtime
                .block_on(session.add_torrent(add, Some(options)))
                .map(|_| ())
                .map_err(|e| Error::Unsupported(format!("{e:#}")))
        })?
    }

    /// How a torrent is added: in a folder of its own in the downloads folder,
    /// named for what it is (`torrent-<hash>`, `github-<owner>-<repo>`), so that
    /// what it brings can never take the place of a file the person keeps there;
    /// within that folder over what is there already, so that a download that was
    /// begun goes on.
    fn options_for(&self, key: &str) -> AddTorrentOptions {
        let own: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
            .take(80)
            .collect();
        AddTorrentOptions {
            overwrite: true,
            sub_folder: Some(own.trim_start_matches(['.', '-']).to_string()),
            initial_peers: (!self.first_peers.is_empty()).then(|| self.first_peers.clone()),
            ..Default::default()
        }
    }

    /// Where this client listens for other clients (a test's).
    pub fn listens_at(&self) -> Option<u16> {
        self.with(true, |_, session| session.listen_addr().map(|at| at.port())).ok().flatten()
    }

    /// Make a torrent of a file or folder and offer it to others: its magnet link.
    /// [Only a test uses this: the store makes no torrents.]
    pub fn offer(&self, what: &Path) -> Result<String> {
        self.with(true, |runtime, session| {
            let (made, _) = runtime
                .block_on(session.create_and_serve_torrent(what, Default::default()))
                .map_err(|e| Error::Unsupported(format!("{e:#}")))?;
            Ok(made.as_magnet().to_string())
        })?
    }

    /// Do something with the session that shares (or the other), starting it first
    /// if this is the first time.
    fn with<T>(&self, share: bool, work: impl FnOnce(&tokio::runtime::Runtime, &Arc<Session>) -> T) -> Result<T> {
        let mut running = self.session(share).lock().unwrap_or_else(|e| e.into_inner());
        if running.is_none() {
            *running = Some(self.start(share)?);
        }
        let running = running.as_ref().expect("just started");
        Ok(work(&running.runtime, &running.session))
    }

    /// How the session that shares (or the other) is set up, its notes in `notes`.
    fn options(&self, share: bool, notes: &Path, ipv4_only: bool) -> SessionOptions {
        SessionOptions {
            // Its notes stay in Crumpet Market's own folder, not one of the library's choosing.
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(notes.to_path_buf()) }),
            fastresume: true,
            dht: (!self.alone).then(|| librqbit::SessionOptions::default().dht).flatten().map(|mut dht| {
                dht.persistence = Some(librqbit::dht::DhtPersistenceConfig {
                    dump_interval: None,
                    config_filename: Some(notes.join("dht.json")),
                });
                dht
            }),
            // Others are reached out to and never let in: listening for them would
            // have the system's firewall ask the person about Crumpet Market, and fetching
            // does not need it. [A test's giver listens, to be fetched from.]
            listen: self.alone.then(|| librqbit::ListenerOptions {
                listen_addr: (std::net::Ipv4Addr::LOCALHOST, 0).into(),
                ..Default::default()
            }),
            disable_trackers: self.alone,
            // Never said to the local network which torrents this device has.
            disable_local_service_discovery: true,
            // The session for what is not to be shared sends nothing to anyone.
            disable_upload: !share,
            client_name_and_version: Some(format!("Crumpet Market {}", env!("CARGO_PKG_VERSION"))), // (not shown)
            // (Asked for both where there is only IPv4, it does not start at all.)
            ipv4_only,
            ..Default::default()
        }
    }

    fn start(&self, share: bool) -> Result<Running> {
        let notes = self.notes_of(share);
        std::fs::create_dir_all(&self.folder)?;
        std::fs::create_dir_all(&notes)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("torrents") // (not shown)
            .enable_all()
            .build()
            .map_err(|e| Error::Unsupported(format!("Crumpet Market's torrent client could not start. ({e:#})")))?;
        let session = runtime
            .block_on(Session::new_with_opts(self.folder.clone(), self.options(share, &notes, no_ipv6())))
            .map_err(|e| Error::Unsupported(format!("Crumpet Market's torrent client could not start. ({e:#})")))?;
        // In the session that sends nothing, a torrent all of which is here is
        // stopped: there is nothing more to fetch, and nobody to send it to. Looked
        // at every few seconds, for as long as the app runs.
        let watched = session.clone();
        let (arrived, notes) = (self.arrived.clone(), self.notes.clone());
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                if share {
                    continue;
                }
                let done: Vec<_> = watched.with_torrents(|all| {
                    all.filter(|(_, torrent)| torrent.stats().finished && !torrent.is_paused())
                        .map(|(_, torrent)| torrent.clone())
                        .collect()
                });
                for torrent in done {
                    {
                        let mut arrived = arrived.lock().unwrap_or_else(|e| e.into_inner());
                        if arrived.insert(torrent.info_hash().as_string()) {
                            keep_arrived(&notes, &arrived);
                        }
                    }
                    let _ = watched.pause(&torrent).await;
                }
            }
        });
        Ok(Running { runtime, session })
    }
}

impl Own {
    /// The torrent's own hash, for what the store knows it by: the same for a
    /// magnet link, and learnt once it was added for the address of a file.
    fn id(&self, key: &str) -> Option<Id20> {
        match self.asked.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
            Some(known) => *known,
            // A torrent's own page is known by its hash (`torrent:<hash>`).
            None => Id20::from_str(key.strip_prefix("torrent:").unwrap_or(key)).ok(), // (not shown)
        }
    }
}

impl Client for Own {
    fn add(&self, key: &str, link: &str) -> Result<()> {
        let link = link.trim();
        let remote = ["magnet:", "http://", "https://"].iter().any(|start| link.starts_with(start)); // (not shown)
        self.links.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_string(), link.to_string());
        let share = self.wants_shared(key);
        // What was lost since it arrived is not what it goes on from: stopped, it would stay so.
        if self.id(key).is_some_and(|id| self.has_lost(id)) {
            self.forget(key);
            self.links.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_string(), link.to_string());
        }
        // A file on this computer is read now, so that one that cannot be says so.
        let file = match remote {
            true => None,
            false => Some(
                std::fs::read(link.trim_start_matches("file://")) // (not shown)
                    .map_err(|e| Error::Unsupported(format!("That torrent file could not be read. ({e})")))?,
            ),
        };
        let one = Arc::new(Adding { share, given_up: Default::default() });
        let (key, link) = (key.to_string(), link.to_string());
        let (asked, adding, putting) = (self.asked.clone(), self.adding.clone(), self.putting.clone());
        let notes = self.notes.clone();
        let (options, look) = (self.options_for(&key), self.options_for(&key));
        self.with(share, |runtime, session| {
            {
                let mut adding = adding.lock().unwrap_or_else(|e| e.into_inner());
                // (Asked for again: this one is it, and the one before is given up.)
                if let Some(before) = adding.insert(key.clone(), one.clone()) {
                    before.given_up.notify_one();
                }
                asked.lock().unwrap_or_else(|e| e.into_inner()).entry(key.clone()).or_insert(None);
            }
            // Without waiting for the torrent's description to arrive from others,
            // which can take a while: `progress` says how it is going.
            let session = session.clone();
            runtime.spawn(async move {
                let torrent = match file {
                    Some(bytes) => AddTorrent::from_bytes(bytes),
                    None => AddTorrent::from_url(link),
                };
                // Its description alone first. Until that is here nothing is in the
                // session, and it can be given up at any moment.
                let described = async {
                    let look = AddTorrentOptions { list_only: true, ..look };
                    match session.add_torrent(torrent, Some(look)).await {
                        Ok(AddTorrentResponse::ListOnly(described)) => Ok(described),
                        Ok(_) => Err("it was not described".to_string()), // (not shown)
                        Err(e) => Err(format!("{e:#}")),
                    }
                };
                let described = tokio::select! {
                    described = described => described,
                    _ = one.given_up.notified() => return,
                };
                let wanted = |adding: &std::collections::HashMap<String, Arc<Adding>>| {
                    adding.get(&key).is_some_and(|now| Arc::ptr_eq(now, &one))
                };
                let put = async {
                    let described = described?;
                    let mut options = options;
                    options.only_files = described.only_files;
                    options.initial_peers.get_or_insert_default().extend(described.seen_peers);
                    let torrent = AddTorrent::from_bytes(described.torrent_bytes);
                    session.add_torrent(torrent, Some(options)).await.map_err(|e| format!("{e:#}"))
                };
                let _one_at_a_time = putting.lock().await;
                if !wanted(&adding.lock().unwrap_or_else(|e| e.into_inner())) {
                    return;
                }
                let put = put.await;
                let let_go = {
                    let mut adding = adding.lock().unwrap_or_else(|e| e.into_inner());
                    let wanted = wanted(&adding);
                    let mut asked = asked.lock().unwrap_or_else(|e| e.into_inner());
                    if wanted {
                        adding.remove(&key);
                    }
                    match put {
                        Ok(added) if wanted => {
                            if let Some(handle) = added.into_handle() {
                                asked.insert(key.clone(), Some(handle.info_hash()));
                                keep_pages(&notes, &asked);
                            }
                            None
                        }
                        // Let go of in the moment it was put in. (One that was in there
                        // already is another's.)
                        Ok(AddTorrentResponse::Added(id, _)) => Some(id),
                        Ok(_) => None,
                        Err(e) => {
                            if wanted && asked.get(&key).is_some_and(Option::is_none) {
                                asked.remove(&key);
                            }
                            tracing_note(&e);
                            None
                        }
                    }
                };
                if let Some(id) = let_go {
                    let _ = session.delete(TorrentIdOrHash::Id(id), false).await;
                }
            });
        })
    }

    fn progress(&self, key: &str) -> Option<Progress> {
        let waiting = Progress { waiting: true, ..Progress::default() };
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).contains_key(key);
        // Asking must not start the client: before anything was added, nothing is here.
        let found = self.id(key).and_then(|id| {
            [true, false].into_iter().find_map(|share| {
                let running = self.session(share).lock().unwrap_or_else(|e| e.into_inner());
                running.as_ref()?.session.get(TorrentIdOrHash::Hash(id))
            })
        });
        match found {
            Some(torrent) => Some(progress_of(&torrent, &self.arrived.lock().unwrap_or_else(|e| e.into_inner()))),
            // Asked for, and its description has yet to arrive from others.
            None => asked.then_some(waiting),
        }
    }

    fn all(&self) -> Vec<(String, Progress)> {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let arrived = self.arrived.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut all: Vec<(String, Progress)> = Vec::new();
        for share in [true, false] {
            let running = self.session(share).lock().unwrap_or_else(|e| e.into_inner());
            let Some(running) = running.as_ref() else { continue };
            all.extend(running.session.with_torrents(|torrents| {
                torrents
                    .map(|(_, torrent)| {
                        // By what the store asked for it as, where that was not its own hash.
                        let own = torrent.info_hash();
                        let key = asked.iter().find(|(_, id)| **id == Some(own)).map(|(key, _)| key.clone());
                        (key.unwrap_or_else(|| format!("torrent:{}", own.as_string())), progress_of(torrent, &arrived))
                        // (not shown)
                    })
                    .collect::<Vec<_>>()
            }));
        }
        // And what was asked for and has yet to be found.
        for (key, id) in &asked {
            if id.is_none() {
                all.push((key.clone(), Progress { waiting: true, ..Progress::default() }));
            }
        }
        all.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()).then(a.0.cmp(&b.0)));
        all
    }

    fn forget(&self, key: &str) {
        // Still on its way in: it stops there, and what it brings is not kept.
        let id = {
            let mut adding = self.adding.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(one) = adding.remove(key) {
                one.given_up.notify_one();
            }
            let id = self.id(key);
            // (Another page that asked for the same torrent has it no more either: kept, it
            // would wait for it for good.)
            let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
            asked.retain(|page, of| page != key && (of.is_none() || *of != id));
            drop(asked);
            id
        };
        if let Some(id) = &id {
            let mut arrived = self.arrived.lock().unwrap_or_else(|e| e.into_inner());
            if arrived.remove(&id.as_string()) {
                keep_arrived(&self.notes, &arrived);
            }
        }
        {
            let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
            keep_pages(&self.notes, &asked);
        }
        self.links.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
        for share in [true, false] {
            let running = self.session(share).lock().unwrap_or_else(|e| e.into_inner());
            if let (Some(id), Some(running)) = (id, running.as_ref()) {
                let _ = running.runtime.block_on(running.session.delete(TorrentIdOrHash::Hash(id), false));
            }
        }
        // (A page that was asking for it at that very moment was told that it is there.)
        if id.is_some() {
            let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
            asked.retain(|_, of| *of != id);
            keep_pages(&self.notes, &asked);
        }
    }

    fn share_by_default(&self, share: bool) {
        self.share.store(share, Ordering::SeqCst);
        // Each torrent nobody chose for goes where the default now puts it.
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for (key, id) in asked {
            if let Some(id) = id.filter(|_| !chosen.contains_key(&key)) {
                if self.found_in(!share, id) {
                    let _ = self.move_to(&key, id, share);
                }
            } else if id.is_none() && !chosen.contains_key(&key) {
                let _ = self.begin_again(&key, share);
            }
        }
    }

    fn set_sharing(&self, key: &str, share: bool) -> Result<()> {
        {
            let mut chosen = self.chosen.lock().unwrap_or_else(|e| e.into_inner());
            chosen.insert(key.to_string(), share);
            keep_chosen(&self.notes, &chosen);
        }
        self.begin_again(key, share)?;
        match self.id(key) {
            Some(id) if self.found_in(!share, id) => self.move_to(key, id, share),
            _ => Ok(()),
        }
    }

    fn sharing(&self, key: &str) -> Option<bool> {
        // (What it was chosen to be, which is where it is, or is on its way to.)
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).contains_key(key).then(|| self.wants_shared(key))
    }
}

/// Each torrent's choice to be shared or not, kept beside the notes.
const CHOSEN: &str = "sharing.json"; // (not shown)

/// The choices that were made. Where they are there and cannot be read (cut off half way,
/// as an earlier version wrote them), none of the torrents here now is shared until the
/// person says so: one of them may be one they had stopped.
fn chosen_kept(
    notes: &Path,
    asked: &std::collections::HashMap<String, Option<Id20>>,
) -> std::collections::HashMap<String, bool> {
    let text = match std::fs::read(notes.join(CHOSEN)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Default::default(),
        Err(_) => Vec::new(),
    };
    serde_json::from_slice(&text).unwrap_or_else(|_| {
        let none: std::collections::HashMap<String, bool> = asked.keys().map(|key| (key.clone(), false)).collect();
        keep_chosen(notes, &none);
        none
    })
}

/// Write one of the notes whole, or leave the one there as it is.
fn keep(notes: &Path, name: &str, text: &str) {
    let _ = crumpet_fetch::library::write_private(&notes.join(name), text.as_bytes());
}

fn keep_chosen(notes: &Path, chosen: &std::collections::HashMap<String, bool>) {
    if let Ok(text) = serde_json::to_string(chosen) {
        keep(notes, CHOSEN, &text);
    }
}

const ARRIVED: &str = "arrived.json"; // (not shown)

fn arrived_kept(notes: &Path) -> std::collections::HashSet<String> {
    std::fs::read_to_string(notes.join(ARRIVED))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn keep_arrived(notes: &Path, arrived: &std::collections::HashSet<String>) {
    if let Ok(text) = serde_json::to_string(arrived) {
        keep(notes, ARRIVED, &text);
    }
}

/// Which page each torrent was started from, kept beside the session's own notes
/// so that the list of downloads still leads to the right page after a restart.
const PAGES: &str = "pages.json"; // (not shown)

fn pages_kept(notes: &Path) -> std::collections::HashMap<String, Option<Id20>> {
    let kept: std::collections::HashMap<String, String> = std::fs::read_to_string(notes.join(PAGES))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    kept.into_iter().filter_map(|(page, hash)| Some((page, Some(Id20::from_str(&hash).ok()?)))).collect()
}

fn keep_pages(notes: &Path, asked: &std::collections::HashMap<String, Option<Id20>>) {
    let known: std::collections::HashMap<&String, String> =
        asked.iter().filter_map(|(page, hash)| Some((page, hash.as_ref()?.as_string()))).collect();
    if let Ok(text) = serde_json::to_string(&known) {
        keep(notes, PAGES, &text);
    }
}

/// All of this torrent arrived once, and was stopped from sharing; looked over when the app
/// started, it is not all there any more: its files were deleted, moved or changed. (The
/// library puts empty ones in their place, as long as the real ones.)
fn is_lost(torrent: &librqbit::ManagedTorrent, arrived: &std::collections::HashSet<String>) -> bool {
    if !torrent.is_paused() || !arrived.contains(&torrent.info_hash().as_string()) {
        return false;
    }
    let stats = torrent.stats();
    stats.state.to_string() == "paused" && !stats.finished // (not shown)
}

/// How far one torrent is, with its figures and its files.
fn progress_of(torrent: &librqbit::ManagedTorrent, arrived: &std::collections::HashSet<String>) -> Progress {
    let stats = torrent.stats();
    let name = torrent.name().unwrap_or_default();
    let folder = torrent.output_folder().to_path_buf();
    // One file sits in the folder under its own name; several have the folder.
    let single = folder.join(&name);
    let path = if !name.is_empty() && single.is_file() { single } else { folder };
    // Started afresh, it first looks over what is already there.
    let checking = stats.state.to_string() == "initializing"; // (not shown)
    let speed = stats.live.as_ref().map(|live| live.download_speed.as_bytes()).unwrap_or(0);
    let rest = stats.total_bytes.saturating_sub(stats.progress_bytes);
    let files = torrent
        .with_metadata(|known| {
            let files = known.file_infos.iter().take(2000);
            files.map(|file| (file.relative_filename.to_string_lossy().into_owned(), file.len)).collect()
        })
        .unwrap_or_default();
    let hash = torrent.info_hash().as_string();
    let lost = is_lost(torrent, arrived);
    Progress {
        size: stats.total_bytes,
        speed,
        left: (speed > 0 && rest > 0 && !stats.finished).then(|| rest / speed),
        people: stats.live.as_ref().map(|live| live.snapshot.peer_stats.live),
        uploaded: stats.uploaded_bytes,
        done: match stats.total_bytes {
            0 => 0.0,
            total => (stats.progress_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32,
        },
        finished: stats.finished,
        path: path.to_string_lossy().into_owned(),
        trouble: stats.error.is_some() || lost,
        checking,
        waiting: !checking && !lost && (stats.total_bytes == 0 || (stats.progress_bytes == 0 && stats.live.is_none())),
        name,
        files,
        hash,
    }
}

/// Has this system no IPv6 (switched off as it starts, or left out of its container)?
fn no_ipv6() -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
    only_ipv4(UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).is_ok(), || {
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).is_ok()
    })
}

/// IPv4 alone, where it works and IPv6 does not. Where neither does (no more files may be
/// opened, say) the trouble is another, and the library says which.
fn only_ipv4(six: bool, four: impl FnOnce() -> bool) -> bool {
    !six && four()
}

/// A torrent that could not be added says why where a developer can read it: the
/// page says only that nothing is arriving.
fn tracing_note(why: &str) {
    if std::env::var_os("CRUMPET_DEBUG").is_some() {
        // (not shown)
        eprintln!("torrent: {why}"); // (not shown)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// A torrent let go of, or whose choice to be shared changed, while its description
    /// had yet to arrive.
    #[test]
    fn a_torrent_on_its_way_in_is_let_go_of_or_goes_where_it_is_wanted() {
        let root = std::env::temp_dir().join(format!("bilby-torrent-waiting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let offered = root.join("offered");
        std::fs::create_dir_all(&offered).unwrap();
        std::fs::write(offered.join("harbor.img"), vec![7u8; 300_000]).unwrap();
        let mut giver = Own::new(&offered, &root.join("giver-notes"));
        giver.alone = true;
        giver.share_by_default(true);
        let magnet = giver.offer(&offered.join("harbor.img")).unwrap();
        let giver_at: std::net::SocketAddr =
            (std::net::Ipv4Addr::LOCALHOST, giver.listens_at().expect("it listens")).into();
        // What the taker is told of is a door that opens only when the test says so.
        let door = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let door_at = door.local_addr().unwrap();
        let open = Arc::new(AtomicBool::new(false));
        let opened = open.clone();
        std::thread::spawn(move || {
            for one in door.incoming().flatten() {
                let opened = opened.clone();
                std::thread::spawn(move || {
                    while !opened.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let Ok(other) = std::net::TcpStream::connect(giver_at) else { return };
                    let (mut a, mut b) = (one.try_clone().unwrap(), other.try_clone().unwrap());
                    std::thread::spawn(move || std::io::copy(&mut a, &mut b));
                    let (mut one, mut other) = (one, other);
                    let _ = std::io::copy(&mut other, &mut one);
                });
            }
        });
        let taker = |name: &str| {
            let mut taker = Own::new(&root.join(name), &root.join(format!("{name}-notes")));
            taker.alone = true;
            taker.first_peers = vec![door_at];
            taker
        };
        let hash = crumpet_fetch::torrent::from_magnet(&magnet).unwrap().hash;
        let id = Id20::from_str(&hash).unwrap();
        let (gone, again, moved) = (taker("gone"), taker("again"), taker("moved"));
        for one in [&gone, &again, &moved] {
            one.add("recipe:harbor", &magnet).unwrap();
            assert!(one.progress("recipe:harbor").is_some_and(|progress| progress.waiting));
        }
        gone.forget("recipe:harbor");
        assert_eq!(gone.progress("recipe:harbor"), None);
        again.forget("recipe:harbor");
        again.add("recipe:harbor", &magnet).unwrap();
        // Nothing of it was sent yet, and it is to be shared: it goes to that session.
        moved.set_sharing("recipe:harbor", true).unwrap();
        assert!(moved.progress("recipe:harbor").is_some_and(|progress| progress.waiting));
        open.store(true, Ordering::SeqCst);
        let arrives = |one: &Own| {
            (0..200).any(|_| {
                std::thread::sleep(Duration::from_millis(100));
                one.progress("recipe:harbor").is_some_and(|progress| progress.finished)
            })
        };
        assert!(arrives(&again) && arrives(&moved));
        assert!(moved.found_in(true, id) && !moved.found_in(false, id));
        assert!(again.found_in(false, id));
        // By now it would have arrived there too.
        assert!(gone.all().is_empty() && !gone.found_in(false, id));
        assert!(!root.join("gone").join("recipe-harbor").exists());
        // Asked for by a second page, and let go of by one: neither waits for it.
        again.add("recipe:pinecone", &magnet).unwrap();
        let both = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            again.progress("recipe:pinecone").is_some_and(|progress| progress.finished)
        });
        assert!(both && again.progress("recipe:harbor").is_some_and(|progress| progress.finished));
        again.forget("recipe:pinecone");
        assert_eq!((again.progress("recipe:harbor"), again.progress("recipe:pinecone")), (None, None));
        // Changed back before it was all looked over, or after: in one place only.
        moved.set_sharing("recipe:harbor", false).unwrap();
        assert!(moved.found_in(false, id) && !moved.found_in(true, id));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_note_of_what_is_shared_shares_none_of_them() {
        let notes = std::env::temp_dir().join(format!("crumpet-torrent-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&notes);
        std::fs::create_dir_all(&notes).unwrap();
        let (one, two) = ("a".repeat(40), "b".repeat(40));
        std::fs::write(notes.join(PAGES), format!(r#"{{"{one}":"{one}","{two}":"{two}"}}"#)).unwrap();
        std::fs::write(notes.join(CHOSEN), format!(r#"{{"{one}":fal"#)).unwrap();
        for _ in 0..2 {
            let client = Own::new(&notes, &notes);
            client.share.store(true, Ordering::SeqCst);
            assert!(!client.wants_shared(&one) && !client.wants_shared(&two));
            assert!(client.wants_shared("another"), "one added later goes by the setting");
        }
        let _ = std::fs::remove_dir_all(&notes);
    }

    /// One client offers a file and another, told only where the first is, fetches
    /// all of it: a whole download, with nothing from outside this computer.
    #[test]
    fn a_torrent_is_fetched_from_another_client_without_being_shared() {
        let root = std::env::temp_dir().join(format!("bilby-torrent-client-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let offered = root.join("offered");
        std::fs::create_dir_all(&offered).unwrap();
        let contents: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(offered.join("harbor.img"), &contents).unwrap();

        let mut giver = Own::new(&offered, &root.join("giver-notes"));
        giver.alone = true;
        giver.share_by_default(true);
        let magnet = giver.offer(&offered.join("harbor.img")).unwrap();
        let hash = crumpet_fetch::torrent::from_magnet(&magnet).unwrap().hash;
        let port = giver.listens_at().expect("it listens");

        let mut taker = Own::new(&root.join("fetched"), &root.join("taker-notes"));
        taker.alone = true;
        taker.first_peers = vec![(std::net::Ipv4Addr::LOCALHOST, port).into()];
        assert_eq!(taker.progress(&hash), None, "nothing is here before it is added");
        taker.add(&hash, &magnet).unwrap();
        let mut last = None;
        for _ in 0..300 {
            last = taker.progress(&hash);
            if last.as_ref().is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let progress = last.expect("the torrent is known");
        assert!(progress.finished && progress.done == 1.0 && !progress.trouble && !progress.waiting, "{progress:?}");
        assert_eq!(progress.name, "harbor.img");
        assert_eq!(progress.files, [("harbor.img".to_string(), 3_000_000)]);
        assert_eq!(
            taker.all().iter().map(|(key, p)| (key.as_str(), p.finished)).collect::<Vec<_>>(),
            [(hash.as_str(), true)]
        );
        assert_eq!(std::fs::read(&progress.path).unwrap(), contents, "{}", progress.path);
        // In a folder of its own, never straight in the downloads folder.
        assert_eq!(std::path::Path::new(&progress.path).parent(), Some(root.join("fetched").join(&hash).as_path()));
        // Not to be shared (as the store is set unless the person says): nothing of
        // it was sent to anyone, and all here, it is soon stopped.
        assert_eq!(progress.uploaded, 0);
        assert_eq!(taker.sharing(&hash), Some(false));
        let stopped = || {
            taker
                .with(false, |_, session| session.with_torrents(|all| all.filter(|(_, t)| !t.is_paused()).count() == 0))
                .unwrap()
        };
        for _ in 0..80 {
            if stopped() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(stopped());
        // Shared after all: moved to the session that shares, still all here.
        taker.set_sharing(&hash, true).unwrap();
        assert_eq!(taker.sharing(&hash), Some(true));
        let mut moved = None;
        for _ in 0..100 {
            moved = taker.progress(&hash);
            if moved.as_ref().is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(moved.is_some_and(|progress| progress.finished), "what arrived stays");
        taker.set_sharing(&hash, false).unwrap();
        // Started from an app's page, it is known by that page, also to a client
        // started afresh on the same notes.
        taker.forget(&hash);
        taker.add("recipe:harbor", &magnet).unwrap();
        for _ in 0..100 {
            if taker.progress("recipe:harbor").is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(taker.progress("recipe:harbor").is_some_and(|progress| progress.finished));
        assert_eq!(taker.all()[0].0, "recipe:harbor");
        // Stopped from sharing, it is noted as arrived, so that a client started
        // afresh on the same notes still says it is all here.
        for _ in 0..80 {
            if arrived_kept(&root.join("taker-notes")).len() == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(taker);
        let again = Own::new(&root.join("fetched"), &root.join("taker-notes"));
        assert!(again.id("recipe:harbor").is_some(), "the page it came from is remembered");
        again.resume();
        let mut after = None;
        for _ in 0..100 {
            after = again.progress("recipe:harbor");
            if after.as_ref().is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(after.is_some_and(|progress| progress.finished && !progress.waiting), "still all here after a restart");
        // Deleted while the app was closed: it is not here any more, and comes again when it
        // is asked for.
        let image = again.progress("recipe:harbor").unwrap().path;
        drop(again);
        std::fs::remove_file(&image).unwrap();
        let mut again = Own::new(&root.join("fetched"), &root.join("taker-notes"));
        again.alone = true;
        again.first_peers = vec![(std::net::Ipv4Addr::LOCALHOST, port).into()];
        again.resume();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let now = again.progress("recipe:harbor").expect("it stays on the list");
            assert!(!now.finished, "an empty file is not what arrived");
            if now.trouble && !now.waiting {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "never known to be lost: {now:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(again.all()[0].1.trouble);
        // Shared or not, nothing of it is fetched before it is asked for.
        again.set_sharing("recipe:harbor", true).unwrap();
        let id = again.id("recipe:harbor").unwrap();
        assert!(again.found_in(false, id) && !again.found_in(true, id));
        again.set_sharing("recipe:harbor", false).unwrap();
        again.add("recipe:harbor", &magnet).unwrap();
        let back = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            again.progress("recipe:harbor").is_some_and(|progress| progress.finished)
        });
        assert!(back, "{:?}", again.progress("recipe:harbor"));
        assert!(std::fs::read(&image).unwrap() == contents, "the real one");
        let taker = again;
        let hash = "recipe:harbor".to_string();
        // Let go, it is no longer known, and what arrived stays.
        taker.forget(&hash);
        assert_eq!(taker.progress(&hash), None);
        assert!(std::path::Path::new(&progress.path).is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A client set up for IPv4 alone starts, its search for other clients on IPv4 too;
    /// and it is set up so only where IPv4 is all there is. Nobody is asked for anything:
    /// the search is given no one to begin with.
    #[test]
    fn a_client_starts_where_there_is_no_ipv6() {
        assert!(only_ipv4(false, || true));
        assert!(!only_ipv4(true, || unreachable!("IPv6 is there: IPv4 is not tried")));
        assert!(!only_ipv4(false, || false));

        let root = std::env::temp_dir().join(format!("crumpet-torrent-ipv4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let own = Own::new(&root.join("fetched"), &root);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        for ipv4_only in [true, no_ipv6()] {
            let mut options = own.options(false, &root, ipv4_only);
            options.dht.as_mut().unwrap().bootstrap_addrs = Some(Vec::new());
            let session = runtime.block_on(Session::new_with_opts(root.join("fetched"), options)).unwrap();
            let at = session.get_dht().expect("it looks for others").listen_addr();
            assert_eq!(at.is_ipv4(), ipv4_only, "{at}");
            runtime.block_on(session.stop());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
