//! What plays a station or an episode, while the person looks about.
//!
//! Two threads. One fetches and decodes, a few seconds ahead ([`feed`]), and may wait for
//! the network for as long as it likes. The other ([`Playing`]) hands what is ready to the
//! speakers, does what the person asks at once, and says what is going on ([`Now`]).

use super::decode::{From, Reading, RATE};
use crate::speakers::{Listens, Speakers, Took, AHEAD, BLOCK};
use crumpet_fetch::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Item {
    pub from: From,
    /// A station: it has no beginning and no end, and is asked for anew when it breaks off
    /// or is gone on with.
    pub live: bool,
    /// Where in it to begin, in seconds.
    pub at: f64,
}

#[derive(Clone)]
pub enum Do {
    Play(Item),
    Pause,
    GoOn,
    /// To a place, in seconds.
    Seek(f64),
    Stop,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Is {
    #[default]
    Nothing,
    /// Fetching: nothing is heard yet, or just now.
    Coming,
    Playing,
    Paused,
    /// It was heard to its end.
    Ended,
    Failed,
}

/// What is going on. Told whenever it changes, and each second while something plays.
#[derive(Debug, Clone, Default)]
pub struct Now {
    pub is: Is,
    /// Where in it, in seconds.
    pub at: f64,
    /// How long it is, where that is known.
    pub seconds: Option<f64>,
    /// What a station says is on.
    pub playing: String,
    /// Why it failed.
    pub why: Option<Arc<Error>>,
    /// Which [`Do::Play`] this is of, counted from 1: what was said of the one before may
    /// come when the next has already been asked for.
    pub of: u64,
}

/// How much is decoded ahead, in blocks: about five seconds, which a phone that changes
/// from one network to another needs.
const READY: usize = 5 * RATE as usize / BLOCK;
/// How much of that must be there before it begins, and after it ran dry: about one second.
const ENOUGH: usize = RATE as usize / BLOCK;
/// A station that breaks off is asked for again so often, if it was not heard in between,
/// and after how long.
const AGAIN: u32 = 5;
const LATER: Duration = Duration::from_secs(2);
/// After the sound device is gone it is looked for again this much later.
const DEVICE: Duration = Duration::from_secs(3);
/// And this long after there was one, it is said.
const DEAF: Duration = Duration::from_secs(8);

pub struct Player {
    ask: Sender<Do>,
}

impl Player {
    /// (`tell` hears what goes on, on the player's own thread.)
    pub fn start(tell: impl FnMut(Now) + Send + 'static) -> Player {
        let (ask, asked) = channel();
        let _ = std::thread::Builder::new()
            .name("listen".into()) // (not shown)
            .spawn(move || Playing::new(tell, Speakers::open).run(&asked));
        Player { ask }
    }

    pub fn ask(&self, what: Do) {
        let _ = self.ask.send(what);
    }
}

// ---- Fetching and decoding ----

enum Fed {
    /// How long it is.
    Is(Option<f64>, Arc<Mutex<String>>),
    /// Two sides of sound, and where in it they are. `turn` counts how often it was asked
    /// to go somewhere: what was decoded before that is not to be heard.
    Block {
        turn: u32,
        at: f64,
        sound: Vec<f32>,
    },
    Ended(u32),
    Failed(Error),
}

struct Feed {
    coming: Receiver<Fed>,
    seek: Sender<(u32, f64)>,
    /// Nobody listens to it any more.
    gone: Arc<AtomicBool>,
}

impl Drop for Feed {
    fn drop(&mut self) {
        // (It may be fetching for long before it has something to give, and finds out then.)
        self.gone.store(true, Ordering::Relaxed);
    }
}

/// Begin to fetch and decode. It ends by itself once nobody listens any more.
fn feed(item: &Item) -> Feed {
    let (give, coming) = sync_channel(READY);
    let (seek, sought) = channel();
    let item = item.clone();
    let gone = Arc::new(AtomicBool::new(false));
    let stop = gone.clone();
    let _ = std::thread::Builder::new().name("listen-ahead".into()).spawn(move || {
        // (not shown)
        if let Err(why) = decode(&item, &give, &sought, &stop) {
            let _ = give.send(Fed::Failed(why));
        }
    });
    Feed { coming, seek, gone }
}

fn decode(
    item: &Item,
    give: &SyncSender<Fed>,
    sought: &Receiver<(u32, f64)>,
    gone: &Arc<AtomicBool>,
) -> Result<(), Error> {
    let open = || Reading::open_while(&item.from, item.live, gone.clone());
    let mut reading = open()?;
    if give.send(Fed::Is(reading.seconds, reading.playing.clone())).is_err() {
        return Ok(());
    }
    let (mut turn, mut to) = (0, (item.at > 0.0 && !item.live).then_some(item.at));
    let mut some: Vec<f32> = Vec::new();
    // Where the sound has come to, for the end of what says nowhere how long it is.
    let mut come = 0.0;
    loop {
        // (Only the last of several counts.)
        while let Ok((asked, place)) = sought.try_recv() {
            (turn, to) = (asked, Some(place));
        }
        let mut goes_on = true;
        if let Some(place) = to.take() {
            some.clear();
            goes_on = match reading.seek(place) {
                // (Where the server does not say how long it is, the way back is from its
                // beginning.)
                Err(why) if reading.is_file || matches!(why, Error::Network(_) | Error::Cancelled) => return Err(why),
                Err(_) => {
                    reading = open()?;
                    reading.seek(place)?
                }
                Ok(goes_on) => goes_on,
            };
            come = place;
        }
        // (Past its end is its end.)
        let next = if goes_on { reading.next(&mut some)? } else { None };
        let Some(mut at) = next else {
            some.resize(BLOCK * 2, 0.0);
            let last = Fed::Block { turn, at: reading.seconds.unwrap_or(come), sound: std::mem::take(&mut some) };
            if give.send(last).is_err() || give.send(Fed::Ended(turn)).is_err() {
                return Ok(());
            }
            // It may still be asked to go back.
            match sought.recv() {
                Ok((asked, place)) => (turn, to) = (asked, Some(place)),
                Err(_) => return Ok(()),
            }
            // (From its end Symphonia does not find the way back in every kind of file.)
            reading = open()?;
            continue;
        };
        let (whole, _) = some.as_chunks::<{ BLOCK * 2 }>();
        let given = whole.len() * BLOCK * 2;
        for block in whole {
            if give.send(Fed::Block { turn, at, sound: block.to_vec() }).is_err() {
                return Ok(());
            }
            at += BLOCK as f64 / f64::from(RATE);
        }
        some.drain(..given);
        come = at;
    }
}

// ---- Playing ----

struct Playing<Device, Tell, Open> {
    tell: Tell,
    open: Open,
    device: Option<Device>,
    /// When there last was no sound device to be had, and since when.
    no_device: Option<(Instant, Instant)>,
    item: Option<Item>,
    feed: Option<Feed>,
    turn: u32,
    /// Decoded and not yet handed on, with where in it that is.
    ready: std::collections::VecDeque<(f64, Vec<f32>)>,
    /// All of it has come.
    all: bool,
    /// It has begun, and does not wait for enough to come.
    going: bool,
    /// It was heard since it was begun, and how often it broke off without that. When to
    /// ask again.
    heard: bool,
    broke: u32,
    again: Option<Instant>,
    names: Arc<Mutex<String>>,
    now: Now,
    /// When it was last told, and the second it was at.
    told: (Is, i64, String, Option<i64>),
}

/// How long to wait for a wish while something plays: not longer than the speakers have.
const BRIEFLY: Duration = Duration::from_millis(10);

impl<Device: Listens, Tell: FnMut(Now), Open: FnMut() -> Option<Device>> Playing<Device, Tell, Open> {
    fn new(tell: Tell, open: Open) -> Self {
        Playing {
            tell,
            open,
            device: None,
            no_device: None,
            item: None,
            feed: None,
            turn: 0,
            ready: Default::default(),
            all: false,
            going: false,
            heard: false,
            broke: 0,
            again: None,
            names: Arc::default(),
            now: Now::default(),
            told: Default::default(),
        }
    }

    fn run(mut self, asked: &Receiver<Do>) {
        loop {
            let busy = matches!(self.now.is, Is::Coming | Is::Playing);
            let news = match busy {
                true => asked.recv_timeout(self.wait()),
                false => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match news {
                Ok(what) => self.wanted(what),
                Err(RecvTimeoutError::Timeout) => self.go_on(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.say();
        }
    }

    fn wait(&self) -> Duration {
        match self.now.is {
            Is::Coming => Duration::from_millis(30),
            _ => BRIEFLY,
        }
    }

    fn say(&mut self) {
        self.now.playing.clone_from(&self.names.lock().unwrap_or_else(|e| e.into_inner()));
        let now = (self.now.is, self.now.at as i64, self.now.playing.clone(), self.now.seconds.map(|s| s as i64));
        if now != self.told {
            self.told = now;
            (self.tell)(self.now.clone());
        }
    }

    fn wanted(&mut self, what: Do) {
        match what {
            Do::Play(item) => {
                self.hush(false);
                self.names = Arc::default();
                self.now = Now { is: Is::Coming, at: item.at, of: self.now.of + 1, ..Now::default() };
                // (The same again, after it failed, is told as well.)
                self.told = Default::default();
                (self.broke, self.heard) = (0, false);
                self.item = Some(item);
                self.begin();
            }
            Do::Pause if matches!(self.now.is, Is::Coming | Is::Playing) => {
                self.hush(true);
                self.now.is = Is::Paused;
                // What a station sends meanwhile is not kept: it goes on with what is on then.
                if self.item.as_ref().is_some_and(|item| item.live) {
                    self.feed = None;
                    self.ready.clear();
                }
            }
            Do::GoOn if matches!(self.now.is, Is::Paused | Is::Ended | Is::Failed) => {
                let over = self.now.is == Is::Ended;
                let failed = self.now.is == Is::Failed;
                (self.now.is, self.now.why, self.broke) = (Is::Coming, None, 0);
                if over {
                    self.now.at = 0.0;
                }
                match &self.feed {
                    Some(_) if over => self.seek(0.0),
                    Some(_) if !failed => {}
                    _ => self.begin(),
                }
            }
            Do::Seek(place) => {
                let live = self.item.as_ref().is_none_or(|item| item.live);
                if !live && !matches!(self.now.is, Is::Nothing | Is::Failed) {
                    self.seek(place);
                    if self.now.is != Is::Paused {
                        self.now.is = Is::Coming;
                    }
                }
            }
            Do::Stop => {
                self.hush(true);
                (self.item, self.feed, self.now) = (None, None, Now { of: self.now.of, ..Now::default() });
                self.names = Arc::default();
            }
            Do::Pause | Do::GoOn => {}
        }
    }

    /// Ask for it, from where it is.
    fn begin(&mut self) {
        let Some(item) = &mut self.item else { return };
        item.at = self.now.at;
        self.feed = Some(feed(item));
        self.turn = 0;
        self.ready.clear();
        (self.all, self.going, self.again) = (false, false, None);
    }

    fn seek(&mut self, place: f64) {
        let place = place.clamp(0.0, self.now.seconds.unwrap_or(f64::MAX));
        self.now.at = place;
        self.turn += 1;
        self.ready.clear();
        (self.all, self.going) = (false, false);
        let gone = self.feed.as_ref().is_none_or(|feed| feed.seek.send((self.turn, place)).is_err());
        if gone && self.now.is != Is::Paused {
            self.begin();
        } else if gone {
            self.feed = None;
        }
    }

    /// Take in what has come, and hand some on to the speakers.
    fn go_on(&mut self) {
        if self.again.is_some_and(|at| at <= Instant::now()) {
            self.begin();
        }
        self.take_in();
        if !matches!(self.now.is, Is::Coming | Is::Playing) {
            return;
        }
        if self.ready.is_empty() {
            if self.all {
                self.hush(true);
                self.now.is = Is::Ended;
                self.now.at = self.now.seconds.unwrap_or(self.now.at);
            } else {
                (self.now.is, self.going) = (Is::Coming, false);
            }
            return;
        }
        if !self.going && self.ready.len() < ENOUGH && !self.all {
            return;
        }
        self.going = true;
        if self.device.is_none() {
            if self.no_device.is_some_and(|(last, _)| last.elapsed() < DEVICE) {
                return;
            }
            self.device = (self.open)();
            if self.device.is_none() {
                let since = self.no_device.map_or_else(Instant::now, |(_, since)| since);
                self.no_device = Some((Instant::now(), since));
                if since.elapsed() >= DEAF {
                    self.no_device = None;
                    let why = "There is nothing here to play sound on. Connect speakers or headphones, then try again.";
                    self.stop_for(crumpet_fetch::told::Told::new(why).into());
                }
                return;
            }
            self.no_device = None;
        }
        // As much as there is room for.
        while let (Some(device), Some((at, block))) = (&mut self.device, self.ready.front()) {
            match device.put(block) {
                Took::It => {
                    (self.now.is, self.now.at) = (Is::Playing, *at);
                    // (What is left of before it broke off does not count.)
                    self.heard |= self.feed.is_some();
                    self.ready.pop_front();
                }
                Took::Full => break,
                Took::Gone => {
                    (self.device, self.no_device) = (None, Some((Instant::now(), Instant::now())));
                    self.now.is = Is::Coming;
                }
            }
            // (Android waits in there until there is room: a wish is not to wait for all of it.)
            if cfg!(target_os = "android") {
                break;
            }
        }
    }

    fn take_in(&mut self) {
        while self.ready.len() < ENOUGH * 2 {
            let Some(feed) = &self.feed else { return };
            match feed.coming.try_recv() {
                Ok(Fed::Is(seconds, names)) => (self.now.seconds, self.names) = (seconds, names),
                Ok(Fed::Block { turn, at, sound }) if turn == self.turn => self.ready.push_back((at, sound)),
                Ok(Fed::Ended(turn)) if turn == self.turn => self.all = true,
                Ok(Fed::Block { .. } | Fed::Ended(_)) => {}
                Ok(Fed::Failed(why)) => {
                    self.feed = None;
                    return self.failed(why);
                }
                Err(TryRecvError::Empty) => return,
                // (It says why it ends, always. This one fell over something in the file.)
                Err(TryRecvError::Disconnected) => {
                    let why = crumpet_fetch::told::Told::new("This kind of sound cannot be played here.");
                    return self.stop_for(why.into());
                }
            }
        }
    }

    /// The network gave no more. A lost connection is tried again; what has come is heard
    /// meanwhile. Anything else is said.
    fn failed(&mut self, why: Error) {
        let lost = matches!(why, Error::Network(_));
        if std::mem::take(&mut self.heard) {
            self.broke = 0;
        } else if self.broke == 0 {
            return self.stop_for(why);
        }
        if lost && self.broke < AGAIN {
            self.broke += 1;
            self.again = Some(Instant::now() + LATER * self.broke);
            return;
        }
        self.stop_for(why);
    }

    fn stop_for(&mut self, why: Error) {
        self.hush(true);
        self.feed = None;
        self.ready.clear();
        (self.now.is, self.now.why) = (Is::Failed, Some(Arc::new(why)));
    }

    /// Be silent, softly: a sound that is cut off clicks. (`leave`: let go of the device.)
    fn hush(&mut self, leave: bool) {
        self.again = None;
        let Some(device) = &mut self.device else { return };
        let begun = Instant::now();
        let mut put = |block: &[f32]| {
            while begun.elapsed() < Duration::from_millis(400) {
                match device.put(block) {
                    Took::It => return true,
                    Took::Full => std::thread::sleep(Duration::from_millis(5)),
                    Took::Gone => return false,
                }
            }
            false
        };
        if self.now.is == Is::Playing {
            if let Some((_, mut block)) = self.ready.front().cloned() {
                let all = block.len() as f32;
                block.iter_mut().enumerate().for_each(|(n, sample)| *sample *= 1.0 - n as f32 / all);
                put(&block);
            }
        }
        if leave {
            let silence = vec![0.0; BLOCK * 2];
            let _ = (0..=AHEAD).all(|_| put(&silence));
            self.device = None;
        }
    }
}

#[cfg(test)]
#[path = "player_tests.rs"]
mod tests;
