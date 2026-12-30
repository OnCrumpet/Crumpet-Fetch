use super::*;
use crumpet_fetch::listen::stream::Heard;
use std::io::Cursor;

/// A server with the test's sounds, which may break off, or have no parts.
pub struct Serves {
    /// What it says each of them is.
    pub kind: &'static str,
    /// It is a station: it says nothing of an end.
    pub live: bool,
    /// The connection breaks after so many bytes.
    pub breaks: Option<usize>,
    /// It gives the whole every time, whatever part is asked for.
    pub no_parts: bool,
    /// A picture this large goes before the sound.
    pub picture: u32,
    /// The first requests are answered so, one after another: with this code, or as usual.
    pub codes: Mutex<Vec<Option<u16>>>,
    /// Where each request began.
    pub asked: Mutex<Vec<u64>>,
    /// Where it leads to in the end.
    pub lands: Option<&'static str>,
}

impl Serves {
    pub fn new(kind: &'static str) -> Serves {
        Serves {
            kind,
            live: false,
            breaks: None,
            no_parts: false,
            picture: 0,
            codes: Mutex::default(),
            asked: Mutex::default(),
            lands: None,
        }
    }
}

struct Breaks(Cursor<Vec<u8>>);

impl Read for Breaks {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        match self.0.read(into)? {
            0 if !into.is_empty() => Err(std::io::ErrorKind::ConnectionReset.into()),
            read => Ok(read),
        }
    }
}

impl Http for Serves {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url} was fetched whole")
    }

    fn download(&self, url: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("{url} was downloaded")
    }

    fn listen(&self, url: &str, _: &dyn Fn(&str) -> bool, from: u64, _: bool) -> Result<Heard> {
        self.asked.lock().unwrap().push(from);
        let mut codes = self.codes.lock().unwrap();
        if let Some(code) = (!codes.is_empty()).then(|| codes.remove(0)).flatten() {
            return Err(Error::Status { code, url: url.into() });
        }
        let name = url.rsplit('/').next().unwrap();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sounds").join(name);
        let mut bytes = std::fs::read(file).map_err(|_| Error::NotFound(url.to_string()))?;
        if self.picture > 0 {
            let size = [21, 14, 7, 0].map(|by| (self.picture >> by & 0x7f) as u8);
            let mut front = [b"ID3\x03\x00\x00".as_slice(), &size].concat();
            front.resize(10 + self.picture as usize, 0xff);
            bytes.splice(..0, front);
        }
        let from = if self.no_parts { 0 } else { from };
        bytes.drain(..from as usize);
        let length = (!self.live).then_some(bytes.len() as u64);
        let body: Box<dyn Read + Send> = match self.breaks {
            Some(after) if after < bytes.len() => {
                bytes.truncate(after);
                Box::new(Breaks(Cursor::new(bytes)))
            }
            _ => Box::new(Cursor::new(bytes)),
        };
        let landed = self.lands.unwrap_or(url).to_string();
        Ok(Heard { landed, content_type: self.kind.into(), length, from, names_every: None, body })
    }
}

pub fn from(server: &Arc<Serves>, name: &str) -> From {
    From::address(server.clone(), format!("https://sound.example/{name}"), false)
}

/// How much of one tone there is in a stretch of one side, from 0 to 1.
pub fn tone(sound: &[f32], side: usize, tone: f32) -> f32 {
    let (mut sin, mut cos, mut all) = (0.0, 0.0, 0.0);
    for (n, sample) in sound.iter().skip(side).step_by(2).enumerate() {
        let turn = std::f32::consts::TAU * tone * n as f32 / RATE as f32;
        sin += sample * turn.sin();
        cos += sample * turn.cos();
        all += sample * sample;
    }
    let n = (sound.len() / 2) as f32;
    2.0 * (sin * sin + cos * cos) / (n * all).max(1e-9)
}

/// Which second of the test's sound a stretch is from, by its tone.
pub fn second(sound: &[f32]) -> Option<usize> {
    (0..8).find(|second| tone(sound, 0, 400.0 + 100.0 * *second as f32) > 0.8)
}

const HALF: usize = RATE as usize;

/// From here on, as far as half a second.
fn some(reading: &mut Reading) -> (f64, Vec<f32>) {
    let (mut out, mut at) = (Vec::new(), None);
    while out.len() < HALF {
        let Some(begins) = reading.next(&mut out).unwrap() else { break };
        at = at.or(Some(begins));
    }
    (at.unwrap(), out)
}

fn all(reading: &mut Reading) -> Vec<f32> {
    let mut out = Vec::new();
    while reading.next(&mut out).unwrap().is_some() {}
    out
}

#[test]
fn every_kind_is_read_whatever_it_is_said_to_be() {
    for (name, says) in [
        ("tones.mp3", "audio/mpeg"),
        ("tones.mp3", "audio/aac"),
        ("mono.mp3", "application/octet-stream"),
        ("tones.aac", "audio/mpeg"),
        ("tones.m4a", "audio/mpeg"),
        ("tones.m4a", "audio/x-m4a"),
        ("tones.ogg", "application/ogg"),
    ] {
        let server = Arc::new(Serves::new(says));
        let mut reading = Reading::open(&from(&server, name), false).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let long = reading.seconds.unwrap_or_else(|| panic!("{name} does not say how long it is"));
        assert!((long - 8.0).abs() < 0.8, "{name} is {long} seconds long");
        let sound = all(&mut reading);
        let lasts = sound.len() as f32 / 2.0 / RATE as f32;
        assert!((lasts - 8.0).abs() < 0.15, "{name} lasts {lasts}");
        for nth in 0..8 {
            // (The middle of each second.)
            let from = (nth * RATE as usize + RATE as usize / 3) * 2;
            let part = &sound[from..from + RATE as usize / 2];
            assert_eq!(second(part), Some(nth), "{name}");
            match name {
                "mono.mp3" => assert_eq!(part[0], part[1]),
                _ => assert!(tone(part, 1, 800.0 + 200.0 * nth as f32) > 0.8, "{name}: the right side of second {nth}"),
            }
        }
    }
}

#[test]
fn a_file_is_gone_on_with_in_the_middle_without_fetching_what_is_before() {
    for name in ["tones.mp3", "mono.mp3", "tones.aac", "tones.m4a", "tones.ogg"] {
        let server = Arc::new(Serves::new("audio/mpeg"));
        let mut reading = Reading::open(&from(&server, name), false).unwrap();
        for place in [5.35, 2.35, 6.35] {
            reading.seek(place).unwrap();
            let (at, sound) = some(&mut reading);
            // (An MP3 without a list of its places is gone to by its share of the file.)
            assert!((at - place).abs() < 0.4, "{name}: asked for {place}, came to {at}");
            let heard = second(&sound[HALF / 4..HALF / 4 + HALF / 2]);
            assert!(
                heard.is_some_and(|heard| (heard as f64 - place.floor()).abs() < 1.1),
                "{name}: {place} has {heard:?}"
            );
        }
    }
}

#[test]
fn a_connection_that_breaks_off_is_taken_up_where_it_was() {
    let server = Arc::new(Serves { breaks: Some(20_000), ..Serves::new("audio/mpeg") });
    let mut reading = Reading::open(&from(&server, "mono.mp3"), false).unwrap();
    let sound = all(&mut reading);
    assert!((sound.len() as f32 / 2.0 / RATE as f32 - 8.0).abs() < 0.15);
    assert_eq!(*server.asked.lock().unwrap(), [0, 20_000]);
    // A server without parts, asked for one, is read up to it.
    let server = Arc::new(Serves { no_parts: true, ..Serves::new("audio/mpeg") });
    let mut reading = Reading::open(&from(&server, "mono.mp3"), false).unwrap();
    reading.seek(6.3).unwrap();
    assert_eq!(second(&some(&mut reading).1[HALF / 4..][..HALF / 2]), Some(6));
}

#[test]
fn a_station_that_breaks_off_is_said_to_and_cannot_be_gone_to_a_place_in() {
    let server = Arc::new(Serves { live: true, ..Serves::new("audio/aac") });
    let mut reading = Reading::open(&from(&server, "tones.aac"), true).unwrap();
    assert!(!reading.is_file && reading.seconds.is_none());
    let mut out = Vec::new();
    let why = loop {
        match reading.next(&mut out) {
            Ok(Some(_)) => {}
            Ok(None) => panic!("it is said to have ended"),
            Err(why) => break why,
        }
    };
    assert!(matches!(why, Error::Network(_)), "{why:?}");
    assert!((out.len() as f32 / 2.0 / RATE as f32 - 8.0).abs() < 0.15);
    assert_eq!(server.asked.lock().unwrap().len(), 1);
}

/// The same file, saying that it has one sample a second.
fn one_a_second() -> Vec<u8> {
    let mut bytes = std::fs::read("tests/sounds/tones.ogg").unwrap();
    let at = bytes.windows(7).position(|seen| seen == b"\x01vorbis").unwrap() + 12;
    bytes[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
    // (Each page has a sum over it, here the first one's.)
    let page = 27 + bytes[26] as usize + bytes[27..27 + bytes[26] as usize].iter().map(|n| *n as usize).sum::<usize>();
    bytes[22..26].fill(0);
    let sum = bytes[..page].iter().fold(0u32, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte) << 24, |sum, _| sum << 1 ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 })
    });
    bytes[22..26].copy_from_slice(&sum.to_le_bytes());
    bytes
}

#[test]
fn a_recording_that_says_something_absurd_of_itself_is_not_played() {
    let bytes = one_a_second();
    let from = From::new(move |_| {
        let (whole, body) = (Some(bytes.len() as u64), Box::new(Cursor::new(bytes.clone())));
        Ok(Sound {
            codec: Codec::Ogg,
            address: String::new(),
            plain_within: false,
            whole,
            from: 0,
            playing: Arc::default(),
            body,
        })
    });
    let mut out = Vec::new();
    let mut reading = Reading::open(&from, false).unwrap();
    let why = (0..100).find_map(|_| reading.next(&mut out).err()).expect("it was played");
    assert!(format!("{why:?}").contains("1 samples a second") && out.is_empty(), "{why:?}, {}", out.len());
}

/// A station that sends for ever, and nothing that is sound.
fn noise() -> From {
    From::new(|_| {
        let body = Box::new(std::io::repeat(0));
        Ok(Sound {
            codec: Codec::Mp3,
            address: String::new(),
            plain_within: false,
            whole: None,
            from: 0,
            playing: Arc::default(),
            body,
        })
    })
}

#[test]
fn what_never_becomes_sound_is_given_up_and_at_once_when_nobody_waits() {
    let why = Reading::open(&noise(), true).err().unwrap_or_else(|| panic!("it was opened"));
    assert!(format!("{why:?}").contains("nothing that is sound"), "{why:?}");
    let why = Reading::open_while(&noise(), true, Arc::new(AtomicBool::new(true))).err();
    assert!(matches!(why, Some(Error::Cancelled)), "{why:?}");
}

/// A server that is out of order for a moment is no reason to ask whether a connection
/// anybody can listen in to will do: less so once it was heard over another.
#[test]
fn a_station_that_was_heard_over_https_is_not_asked_about() {
    let server = Arc::new(Serves { live: true, ..Serves::new("audio/mpeg") });
    let from = From::address(server.clone(), "http://sound.example/tones.mp3", false);
    *server.codes.lock().unwrap() = vec![Some(503), None, Some(503), Some(502)];
    assert!(Reading::open(&from, true).is_ok(), "it is asked once more");
    let why = Reading::open(&from, true).err();
    assert!(matches!(why, Some(Error::Network(_))), "{why:?}");
}

/// Another player is handed the sound, not a list or an address that only leads to it.
#[test]
fn where_the_sound_was_found_can_be_told() {
    let lands = Some("https://cdn.example/7/tones.mp3");
    let server = Arc::new(Serves { live: true, lands, ..Serves::new("audio/mpeg") });
    let from = From::address(server.clone(), "https://sound.example/tones.mp3", false);
    assert_eq!((from.found(), from.may_be_plain()), (None, false));
    let same = from.clone();
    assert!(Reading::open(&from, true).is_ok());
    assert_eq!(same.found().map(|found| (found.address, found.plain_within)), lands.map(|at| (at.to_string(), false)));
    assert!(From::address(server, "http://sound.example/tones.mp3", true).may_be_plain());
}

/// An episode of an hour of which nobody says how long it is, `tones.aac` again and again.
fn hour() -> From {
    let bytes = std::fs::read("tests/sounds/tones.aac").unwrap().repeat(80);
    From::new(move |_| {
        let body = Box::new(Cursor::new(bytes.clone()));
        Ok(Sound {
            codec: Codec::Aac,
            address: String::new(),
            plain_within: false,
            whole: None,
            from: 0,
            playing: Arc::default(),
            body,
        })
    })
}

#[test]
fn a_place_far_into_a_file_that_cannot_be_jumped_in_is_come_to() {
    let mut reading = Reading::open(&hour(), false).unwrap();
    assert!(reading.seek(600.0).unwrap());
    let mut out = Vec::new();
    let at = reading.next(&mut out).unwrap().unwrap();
    assert!((at - 600.0).abs() < 1.0, "{at}");
}

/// Titles of 256 MB at the front, as many as a file can say it has.
#[test]
fn titles_without_an_end_are_not_waited_for() {
    struct Counts(Arc<AtomicU64>);
    impl Read for Counts {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            into.fill(0);
            if self.0.fetch_add(into.len() as u64, Ordering::Relaxed) == 0 {
                into[..10].copy_from_slice(b"ID3\x03\x00\x00\x7f\x7f\x7f\x7f");
            }
            Ok(into.len())
        }
    }
    let read = Arc::new(AtomicU64::new(0));
    let gives = read.clone();
    let from = From::new(move |_| {
        let body = Box::new(Counts(gives.clone()));
        Ok(Sound {
            codec: Codec::Mp3,
            address: String::new(),
            plain_within: false,
            whole: None,
            from: 0,
            playing: Arc::default(),
            body,
        })
    });
    assert!(Reading::open(&from, true).is_err());
    assert!(read.load(Ordering::Relaxed) < 2 * NO_SOUND, "{read:?}");
}

/// Some servers do not say how long an episode is, and some say it of a station.
#[test]
fn what_has_an_end_is_not_told_by_its_length() {
    let unsaid = Arc::new(Serves { live: true, ..Serves::new("audio/mpeg") });
    let mut reading = Reading::open(&from(&unsaid, "tones.mp3"), false).unwrap();
    assert!((all(&mut reading).len() as f32 / 2.0 / RATE as f32 - 8.0).abs() < 0.2);
    let said = Arc::new(Serves::new("audio/aac"));
    let mut reading = Reading::open(&from(&said, "tones.aac"), true).unwrap();
    assert!(!reading.is_file);
    let mut out = Vec::new();
    while let Ok(Some(_)) = reading.next(&mut out) {}
    assert_eq!(*said.asked.lock().unwrap(), [0], "it is the player that asks again");
}

#[test]
fn what_is_no_sound_is_said_not_to_be() {
    let server = Arc::new(Serves::new("audio/mpeg"));
    assert!(Reading::open(&from(&server, "README.md"), false).is_err());
}

#[test]
fn one_rate_becomes_another_with_its_tones_and_without_others() {
    for rate in [8_000u32, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000] {
        let wave = |tone: f32, n: usize| (std::f32::consts::TAU * tone * n as f32 / rate as f32).sin() * 0.5;
        let samples: Vec<f32> = (0..rate as usize).flat_map(|n| [wave(1000.0, n), wave(3000.0, n)]).collect();
        let (mut even, mut out) = (Even::new(RATE), Vec::new());
        // (In stretches that do not fit the other's.)
        for some in samples.chunks(1154) {
            even.put(some, 2, rate, &mut out);
        }
        even.end(&mut out);
        let frames = out.len() / 2;
        assert!(frames.abs_diff(RATE as usize) < 40, "{rate}: {frames}");
        let middle = &out[RATE as usize / 2..RATE as usize * 3 / 2];
        assert!(tone(middle, 0, 1000.0) > 0.9999 && tone(middle, 1, 3000.0) > 0.9999, "{rate}");
        let loud = middle.iter().step_by(2).fold(0.0f32, |most, sample| most.max(sample.abs()));
        assert!((loud - 0.5).abs() < 0.01, "{rate}: {loud}");
    }
    // What the lower rate has no room for is gone, not turned into another tone.
    let high = (0..96_000).map(|n| (std::f64::consts::TAU * 40_000.0 * f64::from(n) / 96_000.0).sin() as f32);
    let high: Vec<f32> = high.collect();
    let (mut even, mut out) = (Even::new(RATE), Vec::new());
    even.put(&high, 1, 96_000, &mut out);
    let left = out[1000..].iter().fold(0.0f32, |most, sample| most.max(sample.abs()));
    assert!(left < 0.001, "{left}");
}

#[test]
fn a_picture_before_the_sound_is_passed_over() {
    for (picture, asked) in [(100, 1), (20_000, 1), (2_000_000, 2)] {
        let server = Arc::new(Serves { picture, ..Serves::new("audio/mpeg") });
        let mut reading = Reading::open(&from(&server, "mono.mp3"), false).unwrap();
        // (By its share of the file, of which the picture is none.)
        assert!((reading.seconds.unwrap() - 8.0).abs() < 0.1);
        assert_eq!(second(&some(&mut reading).1[HALF / 4..][..HALF / 2]), Some(0));
        assert_eq!(server.asked.lock().unwrap().len(), asked, "{picture}");
        reading.seek(5.4).unwrap();
        assert_eq!(second(&some(&mut reading).1[HALF / 4..][..HALF / 2]), Some(5));
    }
}

#[test]
fn a_file_on_the_device_is_read_as_well() {
    let mut reading = Reading::open(&From::file("tests/sounds/tones.m4a"), false).unwrap();
    reading.seek(4.4).unwrap();
    assert_eq!(second(&some(&mut reading).1[HALF / 4..][..HALF / 2]), Some(4));
    // (Back, for which it is opened once more.)
    reading.seek(1.4).unwrap();
    assert_eq!(second(&some(&mut reading).1[HALF / 4..][..HALF / 2]), Some(1));
    assert!(Reading::open(&From::file("tests/sounds/missing.m4a"), false).is_err());
}

#[test]
fn titles_at_the_front_are_measured() {
    assert_eq!(tag(b"ID3\x03\x00\x00\x00\x00\x02\x01rest"), Some(10 + 257));
    assert_eq!(tag(b"ID3\x04\x00\x10\x00\x00\x00\x01rest"), Some(21));
    assert_eq!((tag(b"ID3\x03"), tag(b"\xff\xfb\x90\x00aaaaaaaa")), (None, None));
}
