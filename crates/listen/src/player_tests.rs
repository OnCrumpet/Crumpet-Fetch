use super::*;
use crate::decode::tests::{from, second, Serves};
use std::sync::atomic::{AtomicBool, Ordering};

/// What is heard, with no speakers: it takes a block whenever there is one, as a clock
/// that runs much faster than ours.
#[derive(Clone, Default)]
struct Ear {
    heard: Arc<Mutex<Vec<f32>>>,
    /// It takes nothing for now.
    full: Arc<AtomicBool>,
    gone: Arc<AtomicBool>,
}

impl Listens for Ear {
    fn put(&mut self, block: &[f32]) -> Took {
        if self.gone.swap(false, Ordering::SeqCst) {
            return Took::Gone;
        }
        if self.full.load(Ordering::SeqCst) {
            return Took::Full;
        }
        self.heard.lock().unwrap().extend_from_slice(block);
        std::thread::sleep(Duration::from_millis(1));
        Took::It
    }
}

struct Room {
    ask: Sender<Do>,
    told: Receiver<Now>,
    ear: Ear,
}

impl Room {
    fn new() -> Room {
        let ear = Ear::default();
        let (ask, asked) = channel();
        let (tell, told) = channel();
        let gives = ear.clone();
        std::thread::spawn(move || {
            let tell = move |now| {
                let _ = tell.send(now);
            };
            Playing::new(tell, move || Some(gives.clone())).run(&asked)
        });
        Room { ask, told, ear }
    }

    fn play(&self, server: &Arc<Serves>, name: &str, at: f64) {
        let live = server.live;
        self.ask.send(Do::Play(Item { from: from(server, name), live, at })).unwrap();
    }

    /// What is told until this is so.
    fn until(&self, so: impl Fn(&Now) -> bool) -> Now {
        let begun = Instant::now();
        loop {
            let now = self.told.recv_timeout(Duration::from_secs(20).saturating_sub(begun.elapsed()));
            let now = now.expect("it was not told in 20 seconds");
            if so(&now) {
                return now;
            }
        }
    }

    /// Which seconds of the test's sound were heard, in turn.
    fn seconds(&self) -> Vec<usize> {
        let heard = self.ear.heard.lock().unwrap();
        let mut all: Vec<usize> = heard.chunks(RATE as usize / 4).filter_map(second).collect();
        all.dedup();
        all
    }
}

#[test]
fn an_episode_is_heard_from_its_beginning_to_its_end() {
    let (room, server) = (Room::new(), Arc::new(Serves::new("audio/mpeg")));
    room.play(&server, "tones.mp3", 0.0);
    assert_eq!(room.until(|now| now.is != Is::Nothing).is, Is::Coming);
    let now = room.until(|now| now.is == Is::Playing);
    assert!((now.seconds.unwrap() - 8.0).abs() < 0.2);
    let now = room.until(|now| now.is == Is::Ended);
    assert!(now.at > 7.5 && now.why.is_none(), "{now:?}");
    assert_eq!(room.seconds(), (0..8).collect::<Vec<_>>());
    // And once more, from the beginning.
    room.ask.send(Do::GoOn).unwrap();
    room.until(|now| now.is == Is::Playing && now.at < 2.0);
    room.until(|now| now.is == Is::Ended);
    assert_eq!(room.seconds().len(), 16);
}

#[test]
fn it_goes_on_where_it_was_left_and_skips() {
    let (room, server) = (Room::new(), Arc::new(Serves::new("audio/mpeg")));
    room.play(&server, "tones.m4a", 5.3);
    room.until(|now| now.is == Is::Ended);
    assert_eq!(room.seconds(), [5, 6, 7]);
    // From the end back into it.
    room.ask.send(Do::Seek(2.3)).unwrap();
    room.until(|now| now.is == Is::Ended);
    assert_eq!(room.seconds(), [5, 6, 7, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn an_episode_whose_length_nobody_says_ends_and_is_gone_back_in() {
    let room = Room::new();
    let server = Arc::new(Serves { live: true, ..Serves::new("audio/mpeg") });
    for name in ["tones.mp3", "tones.aac"] {
        room.ear.heard.lock().unwrap().clear();
        room.ask.send(Do::Play(Item { from: from(&server, name), live: false, at: 0.0 })).unwrap();
        room.until(|now| now.is == Is::Playing && now.at >= 4.0);
        room.ask.send(Do::Seek(1.3)).unwrap();
        let now = room.until(|now| matches!(now.is, Is::Ended | Is::Failed));
        assert!(now.is == Is::Ended && now.at > 7.0, "{name}: {now:?}");
        assert!(room.seconds().ends_with(&[1, 2, 3, 4, 5, 6, 7]), "{name}: {:?}", room.seconds());
    }
}

#[test]
fn past_its_end_is_its_end() {
    let room = Room::new();
    let server = Arc::new(Serves { live: true, ..Serves::new("audio/mpeg") });
    for name in ["tones.mp3", "tones.aac", "tones.ogg"] {
        room.ask.send(Do::Play(Item { from: from(&server, name), live: false, at: 0.0 })).unwrap();
        room.until(|now| now.is == Is::Playing && now.at >= 1.0);
        room.ask.send(Do::Seek(30.0)).unwrap();
        let now = room.until(|now| matches!(now.is, Is::Ended | Is::Failed));
        assert!(now.is == Is::Ended, "{name}: {now:?}");
    }
}

/// Whatever is wrong with a file, it is said, and not waited for for ever.
#[test]
fn a_decoder_that_falls_over_is_said_to_have() {
    let room = Room::new();
    let from = crate::decode::From::new(|_| panic!("(a file made to do this)"));
    room.ask.send(Do::Play(Item { from, live: false, at: 0.0 })).unwrap();
    assert!(room.until(|now| now.is == Is::Failed).why.is_some());
}

#[test]
fn a_pause_keeps_the_place_and_lets_go_of_the_speakers() {
    let (room, server) = (Room::new(), Arc::new(Serves::new("audio/mpeg")));
    room.play(&server, "tones.mp3", 0.0);
    room.until(|now| now.is == Is::Playing && now.at >= 1.0);
    room.ear.full.store(true, Ordering::SeqCst);
    room.ask.send(Do::Pause).unwrap();
    let paused = room.until(|now| now.is == Is::Paused);
    let heard = room.ear.heard.lock().unwrap().len();
    room.ear.full.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(room.ear.heard.lock().unwrap().len(), heard, "it goes on in a pause");
    // Going to another place in a pause does not end it.
    room.ask.send(Do::Seek(6.3)).unwrap();
    assert_eq!(room.until(|now| now.at > paused.at + 1.0).is, Is::Paused);
    room.ask.send(Do::GoOn).unwrap();
    room.until(|now| now.is == Is::Ended);
    let seconds = room.seconds();
    assert_eq!(seconds[seconds.len() - 2..], [6, 7]);
    assert!(!seconds.contains(&5), "{seconds:?}");
}

/// Whoever is called away while it is still being fetched pauses it, and does not lose it.
#[test]
fn what_has_not_begun_yet_can_be_paused_too() {
    for live in [false, true] {
        let server = Arc::new(Serves { live, ..Serves::new("audio/mpeg") });
        let room = Room::new();
        room.play(&server, "tones.mp3", if live { 0.0 } else { 5.0 });
        room.ask.send(Do::Pause).unwrap();
        let paused = room.until(|now| now.is == Is::Paused);
        assert_eq!(paused.at, if live { 0.0 } else { 5.0 });
        std::thread::sleep(Duration::from_millis(100));
        assert!(room.ear.heard.lock().unwrap().is_empty(), "nothing is heard in a pause");
        room.ask.send(Do::GoOn).unwrap();
        room.until(|now| now.is == Is::Playing);
    }
}

#[test]
fn a_station_is_asked_for_again_when_it_breaks_off_and_after_a_pause() {
    let (room, server) = (Room::new(), Arc::new(Serves { live: true, ..Serves::new("audio/aac") }));
    room.play(&server, "tones.aac", 0.0);
    room.until(|now| now.is == Is::Playing);
    // (It ends after eight seconds, which a station does not: so it is asked for again.)
    room.until(|now| now.is == Is::Coming);
    room.until(|now| now.is == Is::Playing);
    assert!(server.asked.lock().unwrap().len() >= 2);
    room.ask.send(Do::Pause).unwrap();
    room.until(|now| now.is == Is::Paused);
    let asked = server.asked.lock().unwrap().len();
    room.ask.send(Do::GoOn).unwrap();
    room.until(|now| now.is == Is::Playing);
    assert_eq!(server.asked.lock().unwrap().len(), asked + 1);
    room.ask.send(Do::Stop).unwrap();
    room.until(|now| now.is == Is::Nothing);
}

#[test]
fn what_cannot_be_played_is_said_at_once() {
    let (room, server) = (Room::new(), Arc::new(Serves::new("audio/mpeg")));
    room.play(&server, "README.md", 0.0);
    assert!(room.until(|now| now.is == Is::Failed).why.is_some());
    room.play(&server, "missing.mp3", 0.0);
    let now = room.until(|now| now.is == Is::Failed);
    assert!(matches!(*now.why.unwrap(), Error::NotFound(_)));
    // And the next one plays, and says that it is the third.
    room.play(&server, "tones.ogg", 6.0);
    assert_eq!((now.of, room.until(|now| now.is == Is::Ended).of), (2, 3));
}

#[test]
fn speakers_that_go_away_are_looked_for_again() {
    let (room, server) = (Room::new(), Arc::new(Serves::new("audio/mpeg")));
    room.play(&server, "tones.mp3", 0.0);
    room.until(|now| now.is == Is::Playing && now.at >= 1.0);
    room.ear.gone.store(true, Ordering::SeqCst);
    room.until(|now| now.is == Is::Coming);
    room.until(|now| now.is == Is::Playing);
    room.until(|now| now.is == Is::Ended);
    assert_eq!(room.seconds(), (0..8).collect::<Vec<_>>());
}
