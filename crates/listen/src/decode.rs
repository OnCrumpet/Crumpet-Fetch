//! From what comes over the network to samples: 48,000 a second, left and right in turn.
//!
//! MP3, AAC (as stations send it, and in `.m4a` files) and Vorbis are read, by Symphonia.
//! [Not Opus and not FLAC, which few stations send. Of HE-AAC, which stations with little
//! room send, only the lower half of the tones is there: Symphonia does not read the rest,
//! and it sounds a little dull.]

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::listen::stream::{self, Codec, Sound};
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use symphonia_bundle_mp3::{MpaDecoder, MpaReader};
use symphonia_codec_aac::{AacDecoder, AdtsReader};
use symphonia_codec_vorbis::VorbisDecoder;
use symphonia_core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3, CODEC_ID_VORBIS,
};
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::errors::Error as Broken;
use symphonia_core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia_core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia_core::units::{Time, TimeBase};
use symphonia_format_isomp4::IsoMp4Reader;
use symphonia_format_ogg::OggReader;

/// Samples a second, on each side, of what comes out.
pub const RATE: u32 = 48_000;

type Opens = dyn Fn(u64) -> Result<Sound> + Send + Sync;

/// Where the sound comes from. Asked for it from some byte on, it opens it there, as often
/// as that is needed: to go to a place, and after a connection broke off.
#[derive(Clone)]
pub struct From {
    opens: Arc<Opens>,
    /// Where the sound itself was found the last time.
    found: Arc<Mutex<Option<Found>>>,
    plain: bool,
}

/// Where the sound itself is, behind playlists and redirects: what another player can be
/// handed. (It may lead there for a short while only.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub address: String,
    /// Another player may fetch some of it over a connection that is not encrypted.
    pub plain_within: bool,
}

impl From {
    /// From wherever a client knows to get it, such as a person's own server that has to be
    /// told who asks. `open` is told from which byte on, and says in [`Sound::from`] from
    /// where it really is: a server without parts begins at the front again.
    pub fn new(open: impl Fn(u64) -> Result<Sound> + Send + Sync + 'static) -> From {
        From { opens: Arc::new(open), found: Arc::default(), plain: false }
    }

    fn open(&self, from: u64) -> Result<Sound> {
        let sound = (self.opens)(from)?;
        *self.found.lock().unwrap() = Some(Found { address: sound.address.clone(), plain_within: sound.plain_within });
        Ok(sound)
    }

    /// Where it was found the last time. `None` until it was.
    pub fn found(&self) -> Option<Found> {
        self.found.lock().unwrap().clone()
    }

    /// May it come over a connection that is not encrypted?
    pub fn may_be_plain(&self) -> bool {
        self.plain
    }

    /// From an address on the internet, a playlist's too. `plain`: the person has agreed to
    /// hear it over a connection that is not encrypted.
    pub fn address(http: Arc<dyn Http>, address: impl Into<String>, plain: bool) -> From {
        let address = address.into();
        // Where a file was in the end, which is asked for the parts of it: the same address
        // may lead to another copy the next time, with other advertisements.
        let landed: Mutex<Option<String>> = Mutex::default();
        let heard = AtomicBool::new(false);
        let opens = From::new(move |from| {
            let known = landed.lock().unwrap().clone();
            let again = known.and_then(|landed| stream::open(&http, &landed, from, plain).ok());
            let sound = again.map_or_else(|| stream::open(&http, &address, from, plain), Ok).map_err(|e| match e {
                // (It was heard before: this is an outage, and no reason to ask for anything.)
                Error::PlainHttp { url, .. } if heard.load(Ordering::Relaxed) => Error::Network(url),
                Error::Status { code: code @ 500.., url } if heard.load(Ordering::Relaxed) => {
                    Error::Network(format!("{url} answered {code}")) // (not shown)
                }
                e => e,
            })?;
            heard.store(true, Ordering::Relaxed);
            *landed.lock().unwrap() = sound.whole.map(|_| sound.address.clone());
            Ok(sound)
        });
        From { plain, ..opens }
    }

    /// From a file on this device.
    pub fn file(path: impl Into<std::path::PathBuf>) -> From {
        let path = path.into();
        From::new(move |from| {
            let mut file = std::fs::File::open(&path)?;
            let whole = Some(file.metadata()?.len());
            file.seek(SeekFrom::Start(from))?;
            let address = path.display().to_string();
            Ok(Sound {
                codec: Codec::Unknown,
                address,
                plain_within: false,
                whole,
                from,
                playing: Arc::default(),
                body: Box::new(file),
            })
        })
    }
}

/// So many packets that cannot be read may follow one another before it is given up: a
/// station begins in the middle of one, and a lost piece damages a few.
const DAMAGED: usize = 100;

/// How many samples a second a recording may have.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=400_000;

/// So much may be read with no sound in it before it is said to be none. (What is not
/// recognised is taken for MP3, whose reader looks for a beginning for ever.)
const NO_SOUND: u64 = if cfg!(test) { 2 << 20 } else { 16 << 20 };

/// What the reading and what fetches for it tell each other.
#[derive(Default)]
struct Watch {
    /// Nobody wants it any more.
    gone: Arc<AtomicBool>,
    /// How much was read since there last was sound in it.
    silent: AtomicU64,
    /// A place is looked for: all that is read on the way there has sound in it, unheard.
    finding: AtomicBool,
    /// Its end was come to.
    over: AtomicBool,
}

impl Watch {
    fn may_go_on(&self) -> Result<()> {
        if self.gone.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if self.silent.load(Ordering::Relaxed) > NO_SOUND {
            return Err(not_read("nothing that is sound")); // (not shown)
        }
        Ok(())
    }

    fn has_read(&self, bytes: u64) {
        if !self.finding.load(Ordering::Relaxed) {
            self.silent.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    /// Read so much and throw it away, for as long as somebody waits for what is after it.
    /// `counts`: it is not known to have sound in it.
    fn past(&self, body: &mut dyn Read, length: u64, counts: bool) -> Result<u64> {
        let (mut some, mut past) = ([0; 16 << 10], 0);
        while past < length {
            self.may_go_on()?;
            let most = (length - past).min(some.len() as u64) as usize;
            match body.read(&mut some[..most]) {
                Ok(0) => break,
                Ok(read) => {
                    past += read as u64;
                    if counts {
                        self.has_read(read as u64);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(network(e)),
            }
        }
        Ok(past)
    }
}

pub struct Reading {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    base: Option<TimeBase>,
    /// How long it is, as far as the file says. `None` for a station.
    pub seconds: Option<f64>,
    /// It is a file, whose parts can be gone to.
    pub is_file: bool,
    /// What the station says is on.
    pub playing: Arc<Mutex<String>>,
    /// Why the network gave no more, where it did not.
    lost: Arc<Mutex<Option<Error>>>,
    watch: Arc<Watch>,
    even: Even,
    samples: Vec<f32>,
}

fn not_read(what: &str) -> Error {
    let known = crumpet_fetch::told::Told::new("This kind of sound cannot be played here.");
    known.detail(format!("Found: {what}")).into() // (not shown)
}

impl Reading {
    /// Open it, and find out how it is written. (Waits for the network.)
    ///
    /// `live`: it is a station, which has no end and no place to go to, whatever its server
    /// says of a length.
    pub fn open(from: &From, live: bool) -> Result<Reading> {
        Reading::open_while(from, live, Arc::default())
    }

    /// The same, until nobody `gone` wants it any more: then the next read ends it.
    pub(crate) fn open_while(from: &From, live: bool, gone: Arc<AtomicBool>) -> Result<Reading> {
        let mut sound = from.open(0)?;
        sound.whole = sound.whole.filter(|_| !live);
        let playing = sound.playing.clone();
        let (is_file, declared) = (sound.whole.is_some(), sound.codec);
        let lost = Arc::new(Mutex::new(None));
        let watch = Arc::new(Watch { gone, ..Watch::default() });
        let mut source = Source::new(from.clone(), sound, lost.clone());
        (source.ends, source.watch) = (!live, watch.clone());
        let kind = source.kind().map_err(|e| lost.lock().unwrap().take().unwrap_or_else(|| network(e)))?;
        let bytes = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());
        let options = FormatOptions::default();
        let opened: std::result::Result<Box<dyn FormatReader>, Broken> = match kind {
            Codec::Mp3 => MpaReader::try_new(bytes, options).map(|reader| Box::new(reader) as _),
            Codec::Aac => AdtsReader::try_new(bytes, options).map(|reader| Box::new(reader) as _),
            Codec::M4a => IsoMp4Reader::try_new(bytes, options).map(|reader| Box::new(reader) as _),
            Codec::Ogg => OggReader::try_new(bytes, options).map(|reader| Box::new(reader) as _),
            Codec::Flac | Codec::Unknown => return Err(not_read(&format!("{declared:?}"))), // (not shown)
        };
        let reader = opened.map_err(|e| said(&lost, &e))?;
        let (decoder, track, base, seconds) = decoder_for(reader.as_ref())?;
        let even = Even::new(RATE);
        let samples = Vec::new();
        Ok(Reading { reader, decoder, track, base, seconds, is_file, playing, lost, watch, even, samples })
    }

    /// Add the next stretch to `out`, and say how many seconds in it begins. `None` at the
    /// end. (Waits for the network.)
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<Option<f64>> {
        for _ in 0..DAMAGED {
            let packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    // (Told as an end, but the network broke off.)
                    if let Some(why) = self.lost.lock().unwrap().take() {
                        return Err(why);
                    }
                    self.even.end(out);
                    return Ok(None);
                }
                // Another one follows in the same stream, as each song of a Vorbis station.
                Err(Broken::ResetRequired) => {
                    (self.decoder, self.track, self.base, _) = decoder_for(self.reader.as_ref())?;
                    continue;
                }
                Err(Broken::DecodeError(_)) => continue,
                Err(e) => return Err(said(&self.lost, &e)),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(Broken::DecodeError(_) | Broken::IoError(_)) => continue,
                Err(Broken::ResetRequired) => {
                    (self.decoder, self.track, self.base, _) = decoder_for(self.reader.as_ref())?;
                    continue;
                }
                Err(e) => return Err(said(&self.lost, &e)),
            };
            let (rate, sides) = (decoded.spec().rate(), decoded.spec().channels().count());
            // (Nothing is recorded so. A file that says it is would become hours of sound
            // from a few bytes, all at once.)
            if !RATES.contains(&rate) {
                return Err(not_read(&format!("{rate} samples a second"))); // (not shown)
            }
            decoded.copy_to_vec_interleaved(&mut self.samples);
            if self.samples.is_empty() || sides == 0 {
                continue;
            }
            self.watch.silent.store(0, Ordering::Relaxed);
            self.even.put(&self.samples, sides, rate, out);
            let at = self.base.and_then(|base| base.calc_time(packet.pts)).map_or(0.0, |time| time.as_secs_f64());
            return Ok(Some(at.max(0.0)));
        }
        Err(not_read("too much of it is damaged")) // (not shown)
    }

    /// Go to a place, as near as the file lets it be found. False where it ends before that,
    /// which is only found out on the way where nothing says how long it is.
    pub fn seek(&mut self, seconds: f64) -> Result<bool> {
        // (Its very end cannot be gone to, and has nothing to hear.)
        let most = self.seconds.map_or(f64::MAX, |whole| (whole - 1.0).max(0.0));
        let time = Time::try_from_secs_f64(seconds.clamp(0.0, most)).unwrap_or(Time::ZERO);
        let to = || SeekTo::Time { time, track_id: Some(self.track) };
        // Coarse: by the share of the file. To the exact place would be to read all before it,
        // which is the only way where the server does not say how long the file is.
        self.watch.over.store(false, Ordering::Relaxed);
        self.watch.finding.store(true, Ordering::Relaxed);
        let gone = self.reader.seek(SeekMode::Coarse, to()).or_else(|e| match e {
            Broken::SeekError(_) => self.reader.seek(SeekMode::Accurate, to()),
            e => Err(e),
        });
        self.watch.finding.store(false, Ordering::Relaxed);
        self.watch.silent.store(0, Ordering::Relaxed);
        if let Err(e) = gone {
            if self.watch.over.load(Ordering::Relaxed) && self.lost.lock().unwrap().is_none() {
                return Ok(false);
            }
            return Err(said(&self.lost, &e));
        }
        self.decoder.reset();
        self.even = Even::new(RATE);
        Ok(true)
    }
}

/// What reads the sound in it: its decoder, the number of its track, how its time is
/// counted, and how long it is.
type Decoder = (Box<dyn AudioDecoder>, u32, Option<TimeBase>, Option<f64>);

fn decoder_for(reader: &dyn FormatReader) -> Result<Decoder> {
    let track = reader.first_track(TrackType::Audio).ok_or_else(|| not_read("no sound"))?; // (not shown)
    let params: &AudioCodecParameters =
        track.codec_params.as_ref().and_then(|params| params.audio()).ok_or_else(|| not_read("no known sound"))?; // (not shown)
    let options = AudioDecoderOptions::default();
    let decoder: Box<dyn AudioDecoder> = match params.codec {
        CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3 => {
            Box::new(MpaDecoder::try_new(params, &options).map_err(|e| not_read(&e.to_string()))?)
        }
        CODEC_ID_AAC => Box::new(AacDecoder::try_new(params, &options).map_err(|e| not_read(&e.to_string()))?),
        CODEC_ID_VORBIS => Box::new(VorbisDecoder::try_new(params, &options).map_err(|e| not_read(&e.to_string()))?),
        other => return Err(not_read(&format!("{other:?}"))), // (not shown)
    };
    let seconds = track.time_base.zip(track.duration).and_then(|(base, whole)| base.calc_duration(whole));
    Ok((decoder, track.id, track.time_base, seconds.map(|time| time.as_secs_f64())))
}

fn network(e: std::io::Error) -> Error {
    Error::Network(format!("The connection was lost: {e}")) // (not shown)
}

/// What went wrong: the network, where it did, or else what was read.
fn said(lost: &Mutex<Option<Error>>, e: &Broken) -> Error {
    if let Some(why) = lost.lock().unwrap().take() {
        return why;
    }
    match e {
        Broken::IoError(e) => Error::Network(format!("The connection was lost: {e}")), // (not shown)
        e => not_read(&e.to_string()),
    }
}

// ---- Bytes ----

/// How often a file whose connection breaks off is asked for again from there on.
const AGAIN: usize = 4;

/// Symphonia asks that what it reads can be shared between threads, which a connection
/// cannot: under a lock, that nobody else takes, it can.
struct Body(Mutex<Box<dyn Read + Send>>);

impl Body {
    fn new(body: Box<dyn Read + Send>) -> Option<Body> {
        Some(Body(Mutex::new(body)))
    }
}

impl Read for Body {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.0.get_mut().unwrap_or_else(|e| e.into_inner()).read(into)
    }
}

/// What is read, as Symphonia wants it: a file whose parts can be gone to, each asked for
/// when it is first read, or a station, which only goes on.
struct Source {
    from: From,
    /// The bytes of the whole file. `None` for a station, and where the server does not say.
    whole: Option<u64>,
    /// How much at the front is no sound (titles and a picture), and counts as not there.
    skipped: u64,
    /// The place in the file, after what is skipped.
    at: u64,
    /// The place `body` is at. Where it is not `at`, the file is asked for from there.
    body_at: u64,
    body: Option<Body>,
    /// Read already to look at it, and still to be given out.
    ahead: Vec<u8>,
    /// How often it broke off since something last came.
    broke: usize,
    lost: Arc<Mutex<Option<Error>>>,
    /// It has an end: an episode whose server does not say how long it is ends where no more
    /// comes, where a station has broken off.
    ends: bool,
    watch: Arc<Watch>,
}

impl Source {
    fn new(from: From, sound: Sound, lost: Arc<Mutex<Option<Error>>>) -> Source {
        Source {
            from,
            whole: sound.whole,
            skipped: 0,
            at: 0,
            body_at: 0,
            body: Body::new(sound.body),
            ahead: Vec::new(),
            broke: 0,
            lost,
            ends: true,
            watch: Arc::default(),
        }
    }

    /// Give up, for this reason. (It is kept: Symphonia has room for little of it.)
    fn give_up(&self, why: Error) -> std::io::Error {
        *self.lost.lock().unwrap() = Some(why);
        std::io::Error::other("lost")
    }

    /// Look at the next `most` bytes without using them up.
    fn look(&mut self, most: usize) -> std::io::Result<&[u8]> {
        if self.ahead.len() < most {
            let mut some = vec![0; most];
            let mut seen = 0;
            while seen < most {
                match self.read(&mut some[seen..])? {
                    0 => break,
                    read => seen += read,
                }
            }
            some.truncate(seen);
            self.at -= seen as u64;
            self.ahead = some;
        }
        Ok(&self.ahead)
    }

    /// How it is written, by looking: what a server says of it is not always so.
    fn kind(&mut self) -> std::io::Result<Codec> {
        // Titles, with a picture that may be larger than a song, go first in many MP3 files.
        for _ in 0..4 {
            let Some(length) = tag(self.look(LOOKED)?) else { break };
            self.go_past(length)?;
        }
        let seen = self.look(LOOKED)?;
        Ok(match seen {
            [b'O', b'g', b'g', b'S', ..] => Codec::Ogg,
            [b'f', b'L', b'a', b'C', ..] => Codec::Flac,
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => Codec::M4a,
            seen if aac_in(seen) => Codec::Aac,
            // (Whatever else it says it is: MP3 has no sure sign, and is what most of them are.)
            _ => Codec::Mp3,
        })
    }

    /// Leave out what is at the front.
    fn go_past(&mut self, length: u64) -> std::io::Result<()> {
        let seen = self.ahead.len() as u64;
        if length <= seen {
            self.ahead.drain(..length as usize);
        } else if length - seen > FAR && self.whole.is_some_and(|whole| whole > self.skipped + length) {
            // (Asked for from after it, rather than fetched and thrown away.)
            self.ahead.clear();
            self.body = None;
        } else {
            self.ahead.clear();
            let body = self.body.as_mut().ok_or(std::io::ErrorKind::NotConnected)?;
            let past = self.watch.past(body, length - seen, true);
            past.map_err(|why| self.give_up(why))?;
        }
        self.skipped += length;
        self.body_at = self.ahead.len() as u64;
        Ok(())
    }

    fn open(&mut self) -> Result<()> {
        let place = self.skipped + self.at;
        let mut sound = self.from.open(place)?;
        // (A server without parts begins at the front again.)
        if sound.from < place {
            self.watch.past(&mut sound.body, place - sound.from, false)?;
        }
        (self.body, self.body_at) = (Body::new(sound.body), self.at);
        Ok(())
    }
}

/// How much is looked at to tell how it is written. (Two of the largest AAC frames.)
const LOOKED: usize = 16 << 10;
/// Further on than this, a file is asked for again from there.
const FAR: u64 = 256 << 10;

/// How long the titles are that it begins with (ID3), themselves included.
fn tag(seen: &[u8]) -> Option<u64> {
    let [b'I', b'D', b'3', _, _, flags, sizes @ ..] = seen else { return None };
    let sizes = sizes.get(..4)?;
    let size = sizes.iter().fold(0u64, |size, byte| size << 7 | u64::from(byte & 0x7f));
    // (A foot, as long as the head, where that is marked.)
    Some(10 + size + if flags & 0x10 != 0 { 10 } else { 0 })
}

/// Three AAC frames one after another, each saying where the next begins.
fn aac_in(seen: &[u8]) -> bool {
    let next = |at: usize| match seen.get(at..at + 7)? {
        [0xff, second, _, a, b, c, _] if second & 0xf6 == 0xf0 => {
            let length = usize::from(a & 3) << 11 | usize::from(*b) << 3 | usize::from(c >> 5);
            (length > 7).then_some(at + length)
        }
        _ => None,
    };
    (0..seen.len().min(LOOKED / 2)).any(|at| next(at).and_then(next).and_then(next).is_some())
}

impl Read for Source {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if !self.ahead.is_empty() && !into.is_empty() {
            let some = into.len().min(self.ahead.len());
            into[..some].copy_from_slice(&self.ahead[..some]);
            self.ahead.drain(..some);
            self.at += some as u64;
            return Ok(some);
        }
        let end = self.whole.map(|whole| whole.saturating_sub(self.skipped));
        if into.is_empty() {
            return Ok(0);
        }
        if end.is_some_and(|end| self.at >= end) {
            self.watch.over.store(true, Ordering::Relaxed);
            return Ok(0);
        }
        loop {
            self.watch.may_go_on().map_err(|why| self.give_up(why))?;
            if self.body.is_none() || self.body_at != self.at {
                if let Err(why) = self.open() {
                    return Err(self.give_up(why));
                }
            }
            let Some(body) = &mut self.body else { return Ok(0) };
            match body.read(into) {
                Ok(read) if read > 0 => {
                    self.at += read as u64;
                    self.body_at = self.at;
                    self.broke = 0;
                    self.watch.has_read(read as u64);
                    return Ok(read);
                }
                Ok(_) if end.is_none() && self.ends => {
                    self.whole = Some(self.skipped + self.at);
                    self.watch.over.store(true, Ordering::Relaxed);
                    return Ok(0);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                // A station that ends has broken off as well: it is the player that begins again.
                ended => {
                    if !self.ends || self.broke >= AGAIN {
                        let why = ended.err().map_or_else(|| "it ended".to_string(), |e| e.to_string()); // (not shown)
                        let why = format!("The connection was lost: {why}"); // (not shown)
                        *self.lost.lock().unwrap() = Some(Error::Network(why));
                        return Ok(0);
                    }
                    self.broke += 1;
                    self.body = None;
                    std::thread::sleep(std::time::Duration::from_millis(250 << self.broke));
                }
            }
        }
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let end = self.whole.map(|whole| whole.saturating_sub(self.skipped));
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => end.and_then(|end| end.checked_add_signed(by)),
        };
        let place = place.filter(|_| end.is_some()).ok_or(std::io::ErrorKind::InvalidInput)?;
        if place != self.at {
            self.ahead.clear();
            // (A little further on in what is coming already: read up to there.)
            if let Some(body) = self.body.as_mut().filter(|_| place > self.body_at && place - self.body_at < FAR) {
                let read = std::io::copy(&mut body.take(place - self.body_at), &mut std::io::sink());
                self.body_at = match read {
                    Ok(read) => self.body_at + read,
                    Err(_) => u64::MAX,
                };
            }
            self.at = place;
        }
        Ok(place)
    }
}

impl MediaSource for Source {
    fn is_seekable(&self) -> bool {
        self.whole.is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.whole.map(|whole| whole.saturating_sub(self.skipped))
    }
}

// ---- One rate, two sides ----

/// How many samples before and after a place are weighed for the one there, and how many
/// places between two samples there are weights for.
const REACH: usize = 16;
const BETWEEN: usize = 256;

/// Turns any number of sides at any rate into left and right at the player's.
struct Even {
    to: u32,
    rate: u32,
    weights: Vec<f32>,
    /// What came and is still weighed: left and right in turn.
    kept: Vec<f32>,
    /// The next place to give out, in samples of `kept`.
    place: f64,
}

impl Even {
    fn new(to: u32) -> Even {
        Even { to, rate: 0, weights: Vec::new(), kept: Vec::new(), place: 0.0 }
    }

    fn put(&mut self, samples: &[f32], sides: usize, rate: u32, out: &mut Vec<f32>) {
        if rate != self.rate {
            self.end(out);
            self.rate = rate;
            self.weights = if rate == self.to { Vec::new() } else { weights(rate, self.to) };
            // (Silence before it, for the first sample to be weighed with.)
            self.kept = vec![0.0; if rate == self.to { 0 } else { (REACH - 1) * 2 }];
            self.place = (REACH - 1) as f64;
        }
        let two = samples.chunks_exact(sides).map(|one| match one {
            [one] => [*one; 2],
            [left, right] => [*left, *right],
            // (The one in the middle, where the voices are, goes to both sides.)
            [left, right, middle, ..] => [(left + middle * 0.7) * 0.6, (right + middle * 0.7) * 0.6],
            [] => [0.0; 2],
        });
        if rate == self.to {
            out.extend(two.flatten());
            return;
        }
        self.kept.extend(two.flatten());
        self.give(out);
    }

    fn give(&mut self, out: &mut Vec<f32>) {
        let step = f64::from(self.rate) / f64::from(self.to);
        let there = self.kept.len() / 2;
        while self.place as usize + REACH < there {
            let whole = self.place as usize;
            let part = (self.place - whole as f64) * BETWEEN as f64;
            let (row, part) = (part as usize, part.fract() as f32);
            let (first, second) = (&self.weights[row * REACH * 2..], &self.weights[(row + 1) * REACH * 2..]);
            let near = &self.kept[(whole + 1 - REACH) * 2..(whole + 1 + REACH) * 2];
            let (mut left, mut right) = (0.0, 0.0);
            let (near, _) = near.as_chunks::<2>();
            for (sample, (a, b)) in near.iter().zip(first.iter().zip(second)) {
                let weight = a + (b - a) * part;
                left += sample[0] * weight;
                right += sample[1] * weight;
            }
            out.extend([left, right]);
            self.place += step;
        }
        let used = (self.place as usize + 1 - REACH).min(there);
        self.kept.drain(..used * 2);
        self.place -= used as f64;
    }

    /// Give out what waits for more to come, as it is the end.
    fn end(&mut self, out: &mut Vec<f32>) {
        if self.rate != 0 && self.rate != self.to {
            self.kept.extend([0.0; REACH * 2]);
            self.give(out);
        }
        self.rate = 0;
    }
}

/// For each place between two samples, how much each of those around it counts: a sinc, cut
/// off softly (a Blackman window), and lower where the rate goes down.
fn weights(from: u32, to: u32) -> Vec<f32> {
    use std::f64::consts::PI;
    let through = (f64::from(to) / f64::from(from)).min(1.0) * 0.97;
    let mut all = Vec::with_capacity((BETWEEN + 1) * REACH * 2);
    for row in 0..=BETWEEN {
        let part = row as f64 / BETWEEN as f64;
        let of = |tap: usize| {
            let away = tap as f64 - (REACH - 1) as f64 - part;
            let sinc = if away.abs() < 1e-9 { through } else { (PI * away * through).sin() / (PI * away) };
            let along = (away / REACH as f64).clamp(-1.0, 1.0);
            sinc * (0.42 + 0.5 * (PI * along).cos() + 0.08 * (2.0 * PI * along).cos())
        };
        let sum: f64 = (0..REACH * 2).map(of).sum();
        all.extend((0..REACH * 2).map(|tap| (of(tap) / sum) as f32));
    }
    all
}

#[cfg(test)]
#[path = "decode_tests.rs"]
pub mod tests;
