//! From an address to the sound behind it.
//!
//! What a station gives as its address is one of three things: the sound itself, which
//! never ends; a playlist of a few lines (M3U or PLS) that names where the sound is; or an
//! HLS playlist, which names the last few pieces of it and is asked for again and again. An
//! episode's address leads, over a few redirects, to a file. [`open`] follows any of them
//! and gives back one thing to read, with what a decoder has to know of it ([`Sound`]).
//!
//! The pieces of an HLS stream are put together here: what comes out is the AAC or MP3 that
//! was in them, as if it had come in one. [Not read: pieces in the MP4 format, and those
//! that are encrypted. `Err(Unsupported)`, and another player may still play them.]
//!
//! Many stations also say what they are playing, in between the sound. It is taken out, and
//! kept in [`Sound::playing`].

use super::{may_ask, over_https};
use crate::error::{Error, Result};
use crate::http::Http;
use std::collections::VecDeque;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How the sound is written, as far as that is known before it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Mp3,
    /// AAC as stations send it, each frame with its own heading (ADTS).
    Aac,
    /// AAC in an MP4 file: `.m4a`.
    M4a,
    /// Vorbis, Opus or FLAC in Ogg.
    Ogg,
    Flac,
    /// It did not say, or said something else. A decoder may still tell by looking.
    Unknown,
}

/// An answer that is read as it comes (see [`Http::listen`]).
pub struct Heard {
    /// Where it came from, after any redirects.
    pub landed: String,
    /// In small letters, without what follows a `;`.
    pub content_type: String,
    /// How many bytes there are from here to the end. `None` for what has no end.
    pub length: Option<u64>,
    /// Where in the whole it starts: what was asked for, or 0 where the server has no parts.
    pub from: u64,
    /// After how many bytes of sound the name of what is playing is put in.
    pub names_every: Option<usize>,
    pub body: Box<dyn Read + Send>,
}

/// Something to play.
pub struct Sound {
    pub codec: Codec,
    /// Where it came from in the end: for a file, what to ask for a later part of.
    pub address: String,
    /// It is a list of pieces, some of them named with addresses that are not encrypted. They
    /// are asked for over https here; another player takes them as they are written.
    pub plain_within: bool,
    /// The bytes there are in the whole file. `None` for a station.
    pub whole: Option<u64>,
    /// Where in the file this starts.
    pub from: u64,
    /// What the station says is on just now, empty until it does.
    pub playing: Arc<Mutex<String>>,
    pub body: Box<dyn Read + Send>,
}

impl std::fmt::Debug for Sound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({:?}, {}/{:?}, {:?})", self.codec, self.from, self.whole, self.address)
    }
}

/// How many playlists may lead to one another.
const LED_ON: usize = 5;
/// The most a playlist may be, and a piece of a stream.
const PLAYLIST: u64 = 1 << 20;
const PIECE: u64 = 16 << 20;

/// Open what is at `address`, from byte `from` of it on, where it is a file.
///
/// Over https where the server has it, whatever the address says. Where it only has plain
/// http the answer is [`Error::PlainHttp`], unless `plain` says that the person has agreed:
/// whoever is on the way sees what is listened to then, and could change it.
pub fn open(http: &Arc<dyn Http>, address: &str, from: u64, plain: bool) -> Result<Sound> {
    let mut at = address.trim().to_string();
    for _ in 0..LED_ON {
        let mut heard = reach(http.as_ref(), &at, from, plain)?;
        // (By what it says it is, and where it says nothing of use, by its name.)
        let path = heard.landed.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        let named = |ends: &[&str]| ends.iter().any(|end| path.ends_with(end));
        let says = heard.content_type.as_str();
        let list = ["mpegurl", "scpls", "pls+xml"].iter().any(|kind| says.contains(kind)) // (not shown)
            || (!says.starts_with("audio/") && named(&[".m3u", ".m3u8", ".pls"])); // (not shown)
        if !list {
            return Ok(sound(heard, &path));
        }
        let mut text = Vec::new();
        heard.body.by_ref().take(PLAYLIST).read_to_end(&mut text).map_err(broke_off)?;
        let text = String::from_utf8_lossy(&text);
        if text.contains("#EXT-X-") {
            // (not shown)
            return pieces(http, &heard.landed, &text, plain);
        }
        at = first_in(&text, &heard.landed).ok_or_else(|| nothing_there(&heard.landed))?;
    }
    Err(nothing_there(address))
}

fn nothing_there(address: &str) -> Error {
    crate::told::Told::new("Nothing to play was found.").detail(format!("Asked: {address}")).into()
    // (not shown)
}

fn broke_off(e: std::io::Error) -> Error {
    Error::Network(format!("The connection was lost: {e}")) // (not shown)
}

/// Ask for an address: over https first, then as it is written, if the person agreed.
fn reach(http: &dyn Http, address: &str, from: u64, plain: bool) -> Result<Heard> {
    if !may_ask(address) {
        return Err(nothing_there(address));
    }
    let secure = |url: &str| may_ask(url) && url.starts_with("https://"); // (not shown)
    let safe = over_https(address);
    let mut first = http.listen(&safe, &secure, from, false);
    // The person is asked about a plain connection only where there is no other: neither for
    // want of any, nor for a server that is out of order for a moment.
    let in_doubt = match &first {
        Err(Error::Network(_) | Error::PlainHttp { .. }) => true,
        Err(Error::Status { code, .. }) => *code >= 500,
        _ => false,
    };
    if in_doubt && !plain {
        if !http.is_there(address) {
            return first;
        }
        if http.is_there(&safe) {
            first = http.listen(&safe, &secure, from, false);
        }
    }
    if first.is_ok() || safe == address {
        return match first {
            // (It answers over https, but leads on to where there is none.)
            Err(_) if plain => http.listen(address, &may_ask, from, true),
            other => other,
        };
    }
    if !plain {
        let host = address.split("://").nth(1).unwrap_or(address).split(['/', '?', '#']).next().unwrap_or_default();
        return Err(Error::PlainHttp { url: address.to_string(), host: host.to_string() });
    }
    http.listen(address, &may_ask, from, true)
}

fn codec(says: &str, path: &str) -> Codec {
    match says {
        "audio/mpeg" | "audio/mp3" | "audio/x-mpeg" | "audio/mpeg3" => Codec::Mp3, // (not shown)
        "audio/aac" | "audio/aacp" | "audio/x-aac" => Codec::Aac,                  // (not shown)
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" | "video/mp4" => Codec::M4a,     // (not shown)
        "audio/ogg" | "application/ogg" | "audio/opus" | "audio/vorbis" => Codec::Ogg, // (not shown)
        "audio/flac" | "audio/x-flac" => Codec::Flac,                              // (not shown)
        _ => match path.rsplit('.').next().unwrap_or_default() {
            "mp3" => Codec::Mp3,                  // (not shown)
            "aac" => Codec::Aac,                  // (not shown)
            "m4a" | "mp4" | "m4b" => Codec::M4a,  // (not shown)
            "ogg" | "opus" | "oga" => Codec::Ogg, // (not shown)
            "flac" => Codec::Flac,                // (not shown)
            _ => Codec::Unknown,
        },
    }
}

fn sound(heard: Heard, path: &str) -> Sound {
    let playing = Arc::new(Mutex::new(String::new()));
    let codec = codec(&heard.content_type, path);
    let body: Box<dyn Read + Send> = match heard.names_every {
        Some(every) if every > 0 => {
            Box::new(Unnamed { body: heard.body, every, left: every, playing: playing.clone() })
        }
        _ => heard.body,
    };
    let whole = heard.length.map(|length| length.saturating_add(heard.from));
    Sound { codec, address: heard.landed, plain_within: false, whole, from: heard.from, playing, body }
}

/// The first address a playlist names: M3U, a line that is no remark, or PLS, `File1=`.
fn first_in(text: &str, list: &str) -> Option<String> {
    let lines = || text.lines().map(str::trim).filter(|line| !line.is_empty());
    let pls = lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim().to_ascii_lowercase().starts_with("file").then(|| value.trim().to_string())
        // (not shown)
    });
    let named = match lines().any(|line| line.eq_ignore_ascii_case("[playlist]")) {
        // (not shown)
        true => pls?,
        false => lines().find(|line| !line.starts_with('#'))?.to_string(),
    };
    beside(list, &named).filter(|url| may_ask(url))
}

/// An address in a list, which may be written beside the list's own.
fn beside(list: &str, address: &str) -> Option<String> {
    crate::http::address_from(list, address)
}

// ---- What is playing ----

/// A station's sound without the names it puts in between: after every so many bytes there
/// is one that says how many sixteens of bytes of text follow, often none.
struct Unnamed {
    body: Box<dyn Read + Send>,
    every: usize,
    left: usize,
    playing: Arc<Mutex<String>>,
}

impl Read for Unnamed {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if into.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut length = [0];
            self.body.read_exact(&mut length)?;
            let mut text = vec![0; usize::from(length[0]) * 16];
            self.body.read_exact(&mut text)?;
            if let Some(name) = name_in(&text) {
                *self.playing.lock().unwrap_or_else(|e| e.into_inner()) = name;
            }
            self.left = self.every;
        }
        let most = into.len().min(self.left);
        let read = self.body.read(&mut into[..most])?;
        self.left -= read;
        Ok(read)
    }
}

/// `StreamTitle='Artist - Song';StreamUrl='...';`. `None` where it says nothing of it.
fn name_in(text: &[u8]) -> Option<String> {
    // (Not always UTF-8: older senders write as Western Europe did.)
    let text = match std::str::from_utf8(text) {
        Ok(text) => text.to_string(),
        Err(_) => text.iter().map(|byte| char::from(*byte)).collect(),
    };
    let rest = text.split_once("StreamTitle='")?.1; // (not shown)
                                                    // (A name may have an apostrophe in it: it ends where the next field begins.)
    let name = rest.split_once("';").map_or_else(|| rest.trim_end_matches(['\0', '\'']), |(name, _)| name);
    let name = super::line(name, 200);
    // (Some send only the dash that would stand between the two.)
    Some(if name.trim_matches(['-', ' ']).is_empty() { String::new() } else { name })
}

// ---- HLS ----

/// What an HLS list of pieces says.
#[derive(Debug, Clone, Default, PartialEq)]
struct Pieces {
    /// The number of the first one in it.
    first: u64,
    addresses: Vec<String>,
    /// How long one lasts, at most.
    each: f32,
    /// No more will come.
    over: bool,
    /// They cannot be read here: what is said of it.
    not_read: Option<&'static str>,
}

/// The versions a master list offers: the best that is sound alone, or else the smallest.
fn version_in(text: &str, list: &str) -> Option<String> {
    let mut best: Option<((bool, u64), String)> = None;
    let mut lines = text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(says) = line.strip_prefix("#EXT-X-STREAM-INF:") else { continue }; // (not shown)
        let Some(address) = lines.by_ref().find(|line| !line.is_empty() && !line.starts_with('#')) else { break };
        let rate = says
            .split(',')
            .find_map(|part| part.trim().strip_prefix("BANDWIDTH="))
            .and_then(|rate| rate.parse::<u64>().ok())
            .unwrap_or(0); // (not shown)
        let film = says.contains("RESOLUTION=") || says.contains("avc1"); // (not shown)
                                                                          // (Of those with pictures, which are not shown, the least there is to fetch.)
        let rank = if film { (false, u64::MAX - rate) } else { (true, rate) };
        if best.as_ref().is_none_or(|(had, _)| rank > *had) {
            best = beside(list, address).map(|address| (rank, address)).or(best);
        }
    }
    best.map(|(_, address)| address)
}

fn pieces_in(text: &str, list: &str) -> Pieces {
    let mut found = Pieces { each: 6.0, ..Pieces::default() };
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(number) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            // (not shown)
            found.first = number.trim().parse().unwrap_or(0);
        } else if let Some(each) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            // (not shown)
            found.each = each.trim().parse().unwrap_or(6.0f32).clamp(1.0, 60.0);
        } else if line.starts_with("#EXT-X-ENDLIST") {
            // (not shown)
            found.over = true;
        } else if line.starts_with("#EXT-X-KEY") && !line.contains("METHOD=NONE") {
            // (not shown)
            found.not_read = Some("This station cannot be played here: its sound is encrypted.");
        } else if line.starts_with("#EXT-X-MAP") {
            // (not shown)
            found.not_read = Some("This station cannot be played here: its sound comes in MP4 pieces.");
        } else if !line.starts_with('#') {
            found.addresses.extend(beside(list, line));
        }
    }
    found
}

/// All of a list or a piece, and where it was.
fn whole(http: &dyn Http, address: &str, plain: bool, most: u64) -> Result<(Vec<u8>, String)> {
    let mut heard = reach(http, address, 0, plain)?;
    let mut bytes = Vec::new();
    heard.body.by_ref().take(most).read_to_end(&mut bytes).map_err(broke_off)?;
    Ok((bytes, heard.landed))
}

fn pieces(http: &Arc<dyn Http>, list: &str, text: &str, plain: bool) -> Result<Sound> {
    let (mut list, mut text) = (list.to_string(), text.to_string());
    if let Some(version) = version_in(&text, &list) {
        let (said, landed) = whole(http.as_ref(), &version, plain, PLAYLIST)?;
        (list, text) = (landed, String::from_utf8_lossy(&said).into_owned());
    }
    let now = pieces_in(&text, &list);
    if let Some(why) = now.not_read {
        return Err(Error::Unsupported(why.to_string()));
    }
    // A station is begun near its end, which is what is on now: three pieces back, as the
    // standard asks, so that there is something in hand.
    let skipped = if now.over { 0 } else { now.addresses.len().saturating_sub(3) };
    let mut joined = Joined {
        http: http.clone(),
        plain,
        next: now.first + skipped as u64,
        waiting: now.addresses.iter().skip(skipped).cloned().collect(),
        list: list.clone(),
        each: now.each,
        over: now.over,
        asked: Instant::now(),
        ready: VecDeque::new(),
        demux: Demux::default(),
        silent: None,
        lost: 0,
    };
    // (What is in them is only known once there is one.)
    while joined.ready.is_empty() && joined.more().map_err(broke_off)? {}
    let codec = joined.demux.codec;
    let playing = Arc::default();
    let plain_within = now.addresses.iter().any(|piece| over_https(piece) != *piece);
    Ok(Sound { codec, address: list, plain_within, whole: None, from: 0, playing, body: Box::new(joined) })
}

/// The pieces of a stream as one, fetched as they are read.
struct Joined {
    http: Arc<dyn Http>,
    plain: bool,
    list: String,
    /// The number of the first of `waiting`.
    next: u64,
    waiting: VecDeque<String>,
    each: f32,
    over: bool,
    asked: Instant,
    ready: VecDeque<u8>,
    demux: Demux,
    /// Since when no sound came, and how many pieces could not be had since.
    silent: Option<Instant>,
    lost: u32,
}

/// How long nothing new may come before the stream counts as gone.
const SILENT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 45 });

impl Joined {
    /// Fetch the next piece, or look whether there is one. False at the end.
    fn more(&mut self) -> std::io::Result<bool> {
        // (Counted from when it is waited for: whoever reads may pause for an hour.)
        if self.silent.get_or_insert_with(Instant::now).elapsed() > SILENT {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        let Some(piece) = self.waiting.pop_front() else {
            if !self.over {
                self.look_again()?;
            }
            return Ok(!self.over || !self.waiting.is_empty());
        };
        self.next += 1;
        match whole(self.http.as_ref(), &piece, self.plain, PIECE) {
            Ok((bytes, _)) => self.ready.extend(self.demux.sound_of(&bytes)),
            // A piece that is gone is gone: the next may be there.
            Err(e) => {
                self.lost += 1;
                if self.lost > 3 {
                    return Err(std::io::Error::other(e.to_string()));
                }
            }
        }
        if !self.ready.is_empty() {
            (self.silent, self.lost) = (None, 0);
        }
        Ok(true)
    }

    /// Ask for the list again, once it is time to: half as long as a piece lasts.
    fn look_again(&mut self) -> std::io::Result<()> {
        let wait = Duration::from_secs_f32(self.each / 2.0).saturating_sub(self.asked.elapsed());
        std::thread::sleep(wait);
        self.asked = Instant::now();
        let said = whole(self.http.as_ref(), &self.list, self.plain, PLAYLIST);
        let Ok((said, _)) = said else { return Ok(()) };
        let now = pieces_in(&String::from_utf8_lossy(&said), &self.list);
        self.over = now.over;
        // Those it had already are passed over. Where it began to count anew, all are new.
        let had = self.next.saturating_sub(now.first);
        let anew = now.first + (now.addresses.len() as u64) < self.next.saturating_sub(1);
        let had = if anew { 0 } else { had };
        self.next = if anew { now.first } else { self.next.max(now.first) };
        self.waiting = now.addresses.into_iter().skip(usize::try_from(had).unwrap_or(usize::MAX)).collect();
        Ok(())
    }
}

impl Read for Joined {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.ready.is_empty() && self.more()? && self.ready.is_empty() {
            // Whoever reads may have been told to stop meanwhile, and is to look.
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        self.ready.read(into)
    }
}

/// Takes the sound out of a stream's pieces: each is the sound itself, with a note in front
/// of it, or an MPEG transport stream, 188 bytes at a time, with the sound in some of them.
struct Demux {
    codec: Codec,
    /// The number its packets have.
    sound: Option<u16>,
}

impl Default for Demux {
    fn default() -> Demux {
        Demux { codec: Codec::Unknown, sound: None }
    }
}

const PACKET: usize = 188;

impl Demux {
    fn sound_of(&mut self, piece: &[u8]) -> Vec<u8> {
        let a_transport = piece.len() >= PACKET && piece[0] == 0x47 && piece.get(PACKET).is_none_or(|b| *b == 0x47);
        if !a_transport {
            let sound = without_note(piece);
            if self.codec == Codec::Unknown {
                self.codec = by_frame(sound);
            }
            return sound.to_vec();
        }
        let mut out = Vec::with_capacity(piece.len());
        // The table that says which packets have the sound, by the number of its own.
        let mut table = None;
        for packet in piece.as_chunks::<PACKET>().0.iter().filter(|packet| packet[0] == 0x47) {
            let begins = packet[1] & 0x40 != 0;
            let number = u16::from(packet[1] & 0x1f) << 8 | u16::from(packet[2]);
            let filler = match packet[3] >> 4 & 3 {
                1 => 0,
                3 => 1 + usize::from(packet[4]),
                _ => continue,
            };
            let Some(body) = packet.get(4 + filler..) else { continue };
            if number == 0 && begins {
                table = first_table(body).or(table);
            } else if Some(number) == table && begins {
                if let Some((codec, sound)) = sound_in(body) {
                    (self.codec, self.sound) = (codec, Some(sound));
                }
            } else if Some(number) == self.sound {
                // (A packet of sound begins with a heading: 9 bytes and as many as it says.)
                let headed = begins && body.starts_with(&[0, 0, 1]) && body.len() > 8;
                let skipped = if headed { 9 + usize::from(body[8]) } else { 0 };
                out.extend_from_slice(body.get(skipped..).unwrap_or_default());
            }
        }
        out
    }
}

/// A table in a transport stream, from where it starts: past the pointer to it.
fn section(body: &[u8], kind: u8) -> Option<&[u8]> {
    let table = body.get(1 + usize::from(*body.first()?)..)?;
    if *table.first()? != kind {
        return None;
    }
    let length = usize::from(table.get(1)? & 0x0f) << 8 | usize::from(*table.get(2)?);
    // (Without the four bytes that check it.)
    table.get(..(3 + length).min(table.len()))?.get(..(3 + length).checked_sub(4)?.min(table.len()))
}

/// The number of the packets that have the table of the first programme.
fn first_table(body: &[u8]) -> Option<u16> {
    let programmes = section(body, 0)?.get(8..)?;
    programmes
        .as_chunks::<4>()
        .0
        .iter()
        .find(|one| one[0] != 0 || one[1] != 0)
        .map(|one| u16::from(one[2] & 0x1f) << 8 | u16::from(one[3]))
}

/// The first sound in a programme that can be read: how it is written, and its number.
fn sound_in(body: &[u8]) -> Option<(Codec, u16)> {
    let table = section(body, 2)?;
    let notes = usize::from(table.get(10)? & 0x0f) << 8 | usize::from(*table.get(11)?);
    let mut rest = table.get(12 + notes..)?;
    while rest.len() >= 5 {
        let number = u16::from(rest[1] & 0x1f) << 8 | u16::from(rest[2]);
        match rest[0] {
            0x0f => return Some((Codec::Aac, number)),
            0x03 | 0x04 => return Some((Codec::Mp3, number)),
            _ => {}
        }
        rest = rest.get(5 + (usize::from(rest[3] & 0x0f) << 8 | usize::from(rest[4]))..)?;
    }
    None
}

/// Sound without the ID3 note in front of it, which in a stream says only when it is.
fn without_note(piece: &[u8]) -> &[u8] {
    if piece.len() < 10 || !piece.starts_with(b"ID3") {
        // (not shown)
        return piece;
    }
    let length = piece[6..10].iter().fold(0usize, |all, byte| all << 7 | usize::from(byte & 0x7f));
    piece.get(10 + length..).unwrap_or_default()
}

/// AAC or MP3, by how its first frame begins: they differ in two bits.
fn by_frame(sound: &[u8]) -> Codec {
    match sound {
        [0xff, second, ..] if second & 0xf6 == 0xf0 => Codec::Aac,
        [0xff, second, ..] if second & 0xe0 == 0xe0 => Codec::Mp3,
        _ => Codec::Unknown,
    }
}
