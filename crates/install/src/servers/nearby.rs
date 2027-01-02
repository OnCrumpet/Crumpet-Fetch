//! The person's other computers that send their apps here: the ones on the home network that
//! offer it, and the ones the person chose to keep. Sunshine and Moonshine both answer to
//! Moonlight's questions, which are asked here too: who is there (a call to the whole
//! network, as printers are found) and what a computer is called.
//!
//! What answers may be anything on the network. So it is only believed what its name is, the
//! address is the one the answer came from, and nothing is fetched from elsewhere because
//! of it.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::library::{read, write_private, Opened};
use crumpet_fetch::told::{Action, Told};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where such a computer is asked, unless it says otherwise.
pub const PORT: u16 = 47989;

/// A computer that sends its apps to this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    /// What it goes by, wherever it is and whatever it is called.
    pub id: String,
    pub name: String,
    /// Where it was last, with a port where that is not the usual one.
    pub address: String,
}

/// The computers the person keeps (`play-from.json`), shared by every Crumpet app here.
#[derive(Debug, Clone)]
pub struct Kept(PathBuf);

impl Kept {
    pub fn at(config: &Path) -> Kept {
        Kept(config.join("play-from.json")) // (not shown)
    }

    /// A list that is there and cannot be read is an error, and never an empty one. It is
    /// left where it is until the person adds a computer again.
    pub fn all(&self) -> Result<Vec<Computer>> {
        let wrong = || {
            Told::new("The list of your other computers can't be read.")
                .detail("Add them again. The old list is kept beside the new one.")
                .into()
        };
        match std::fs::read(&self.0) {
            Ok(said) => serde_json::from_slice(&said).map_err(|_| wrong()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(_) => Err(wrong()),
        }
    }

    /// Keep one, in the place of what was known of it before.
    pub fn keep(&self, computer: &Computer) -> Result<()> {
        // (This puts a list that makes no sense aside, and says so once.)
        let mut all = match read::<Vec<Computer>>(&self.0) {
            Err(Opened::SetAside(_)) => Vec::new(),
            _ => self.all()?,
        };
        match all.iter_mut().find(|one| one.id == computer.id) {
            Some(one) => *one = computer.clone(),
            None => all.push(computer.clone()),
        }
        self.save(&all)
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        let mut all = self.all()?;
        all.retain(|one| one.id != id);
        self.save(&all)
    }

    /// The router may give a computer another number. One that was `found` at a new one is
    /// kept there, unless it still answers at the old one (`who`: the id of who does).
    /// An address the person typed by name stays.
    pub fn follow(&self, found: &[Computer], who: impl Fn(&str) -> Option<String>) -> Result<()> {
        let number = |one: &str| one.parse::<IpAddr>().is_ok() || one.parse::<SocketAddr>().is_ok();
        let moved = |one: &Computer| {
            let now = found.iter().find(|now| now.id == one.id && now.address != one.address)?;
            (number(&one.address) && who(&one.address).as_ref() != Some(&one.id)).then(|| now.clone())
        };
        let moved: Vec<Computer> = self.all()?.iter().filter_map(moved).collect();
        if moved.is_empty() {
            return Ok(());
        }
        // (Read again: asking took a while, and one may have been taken off the list.)
        let mut all = self.all()?;
        for one in &mut all {
            if let Some(now) = moved.iter().find(|now| now.id == one.id) {
                *one = now.clone();
            }
        }
        self.save(&all)
    }

    fn save(&self, all: &[Computer]) -> Result<()> {
        write_private(&self.0, &serde_json::to_vec_pretty(all).map_err(|e| Error::Parse(e.to_string()))?)
    }
}

/// Is this name in another computer's list the app called `name` here? Spaces, signs and
/// large letters aside they have to be the same: "Portal" is not "Portal 2".
pub fn same_app(listed: &str, name: &str) -> bool {
    let key =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    // (A name of signs alone has nothing to compare.)
    !key(name).is_empty() && key(listed) == key(name)
}

/// The computers on this network that send their apps, asked for as long as `patience`.
/// Asked on the network this device uses by itself: with a VPN on, that may be another one,
/// and the person types the address.
pub fn look(patience: Duration) -> Result<Vec<Computer>> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.send_to(&question(), ("224.0.0.251", 5353))?;
    let until = Instant::now() + patience;
    let mut found: Vec<SocketAddr> = Vec::new();
    let mut said = [0u8; 9000];
    while let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
        socket.set_read_timeout(Some(left))?;
        let Ok((long, from)) = socket.recv_from(&mut said) else { continue };
        let Some(place) = offered(from.ip(), &said[..long]) else { continue };
        // (Nobody has this many, and each is asked below.)
        if !found.contains(&place) && found.len() < 32 {
            found.push(place);
        }
    }
    let asked: Vec<_> = found.into_iter().map(|place| std::thread::spawn(move || ask(place))).collect();
    let mut all: Vec<Computer> = Vec::new();
    for computer in asked.into_iter().filter_map(|one| one.join().ok()?.ok()) {
        if !all.iter().any(|one| one.id == computer.id) {
            all.push(computer);
        }
    }
    all.sort_by_key(|one| one.name.to_lowercase());
    Ok(all)
}

/// The computer at an address that the person typed: `192.168.1.5`, `study-pc`, with or
/// without a port.
pub fn at(address: &str) -> Result<Computer> {
    let address = address.trim();
    let typed = super::moonlight::reachable(address)?;
    // (More than one colon and no bracket is an address of the newer kind, without a port.)
    let has_port = typed.contains("]:") || (typed.matches(':').count() == 1 && !typed.ends_with(':'));
    let bare = typed.trim_start_matches('[').trim_end_matches(']');
    let mut places = if has_port { typed.to_socket_addrs() } else { (bare, PORT).to_socket_addrs() }
        .map_err(|_| nobody())?
        .collect::<Vec<_>>();
    // (Sunshine and Moonshine listen on the older kind unless they are told otherwise.)
    places.sort_by_key(SocketAddr::is_ipv6);
    let mut said = Err(nobody());
    for place in places {
        said = ask(place);
        if said.is_ok() {
            break;
        }
    }
    // Its name is kept rather than the number behind it, which the router may change.
    said.map(|computer| Computer { address: address.to_string(), ..computer })
}

fn nobody() -> Error {
    Told::new("No computer there sends its apps.")
        .detail("On that computer, switch on “Let my other devices use this computer” in Crumpet, or start Sunshine.")
        .action(Action::TryAgain)
        .into()
}

fn ask(place: SocketAddr) -> Result<Computer> {
    let soon = Duration::from_secs(3);
    let mut line = TcpStream::connect_timeout(&place, soon).map_err(|_| nobody())?;
    line.set_read_timeout(Some(soon))?;
    line.set_write_timeout(Some(soon))?;
    line.write_all(format!("GET /serverinfo HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n").as_bytes())?; // (not shown)
    let (mut said, until) = (Vec::new(), Instant::now() + soon * 2);
    let mut part = [0u8; 4096];
    while let Ok(long @ 1..) = line.read(&mut part) {
        said.extend_from_slice(&part[..long]);
        if said.len() > 64 * 1024 || Instant::now() > until {
            break;
        }
    }
    let address = if place.port() == PORT { place.ip().to_string() } else { place.to_string() };
    about(&String::from_utf8_lossy(&said), address).ok_or_else(nobody)
}

/// What a computer says of itself. Its id goes into words that start Moonlight later, so it
/// has to look like one.
fn about(said: &str, address: String) -> Option<Computer> {
    let between = |tag: &str| {
        let (_, rest) = said.split_once(&format!("<{tag}>"))?;
        Some(rest.split_once(&format!("</{tag}>"))?.0.trim())
    };
    let id = between("uniqueid")?; // (not shown)
    let like_one = (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !like_one || id.starts_with('-') {
        return None;
    }
    let plain = between("hostname").unwrap_or_default(); // (not shown)
    let plain = plain.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    let name: String = plain.replace("&amp;", "&").chars().filter(|c| !c.is_control()).take(60).collect();
    let name = if name.trim().is_empty() { address.clone() } else { name.trim().to_string() };
    Some(Computer { id: id.to_string(), name, address })
}

/// Where to ask the computer that sent this answer.
fn offered(from: IpAddr, said: &[u8]) -> Option<SocketAddr> {
    at_home(from).then(|| offers(said))?.map(|port| SocketAddr::new(from, port))
}

/// Only what is at home is asked, whatever an answer claims to be.
fn at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

const SERVICE: [&str; 3] = ["_nvstream", "_tcp", "local"]; // (not shown)

/// "Who sends apps?", as a question of DNS-SD (RFC 6763) that asks to be answered directly.
fn question() -> Vec<u8> {
    let mut asked = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in SERVICE {
        asked.push(part.len() as u8);
        asked.extend_from_slice(part.as_bytes());
    }
    // (The end of the name; a pointer to a service; and the top bit for "directly".)
    asked.extend_from_slice(&[0, 0, 12, 0x80, 1]);
    asked
}

/// The port of the service that an answer offers, or the usual one where it names the
/// service alone. Nothing where the answer is about something else or makes no sense.
fn offers(said: &[u8]) -> Option<u16> {
    let number = |at: usize| Some(u16::from_be_bytes([*said.get(at)?, *said.get(at + 1)?]));
    // (An answer, and no failed one.)
    if number(2)? & 0x800f != 0x8000 {
        return None;
    }
    let mut at = 12;
    for _ in 0..number(4)? {
        at = name(said, at)?.1 + 4;
    }
    let all = [number(6)?, number(8)?, number(10)?].map(usize::from).iter().sum::<usize>();
    let (mut named, mut port) = (false, None);
    for _ in 0..all {
        // (What came whole is used, where the rest was cut off.)
        let Some((of, next)) = name(said, at) else { break };
        let (Some(kind), Some(long)) = (number(next), number(next + 8)) else { break };
        let inside = next + 10;
        if inside + usize::from(long) > said.len() {
            break;
        }
        let ours = |of: &[String]| {
            of.len() >= 3 && of[of.len() - 3..].iter().zip(SERVICE).all(|(one, part)| one.eq_ignore_ascii_case(part))
        };
        match kind {
            12 if of.len() == 3 && ours(&of) => named = true,
            33 if long >= 7 && ours(&of) => port = port.or(number(inside + 4).filter(|port| *port != 0)),
            _ => {}
        }
        at = inside + usize::from(long);
    }
    port.or(named.then_some(PORT))
}

/// A name at `at`, and where what follows it begins. A name may end in a reference to an
/// earlier one, and a hostile one in a reference to itself.
fn name(said: &[u8], mut at: usize) -> Option<(Vec<String>, usize)> {
    let (mut parts, mut after) = (Vec::new(), None);
    loop {
        let long = usize::from(*said.get(at)?);
        match long {
            0 => return Some((parts, after.unwrap_or(at + 1))),
            0xc0.. => {
                let to = (long & 0x3f) << 8 | usize::from(*said.get(at + 1)?);
                // (Backwards only, so it comes to an end.)
                if to >= at {
                    return None;
                }
                after = after.or(Some(at + 2));
                at = to;
            }
            1..=63 if parts.len() < 32 => {
                parts.push(String::from_utf8_lossy(said.get(at + 1..at + 1 + long)?).into_owned());
                at += 1 + long;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that says this of itself.
    fn saying(said: &'static str) -> u16 {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut from in door.incoming().flatten() {
                let _ = from.read(&mut [0u8; 1024]);
                let _ = write!(from, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{said}", said.len());
            }
        });
        port
    }

    #[test]
    fn a_computer_says_what_it_is_called() {
        let port = saying("<?xml version=\"1.0\"?><root status_code=\"200\"><hostname>Mia &amp; Sam's PC</hostname><uniqueid>6c8b2f1e-aa</uniqueid></root>");
        let computer = at(&format!("127.0.0.1:{port}")).unwrap();
        assert_eq!((computer.id.as_str(), computer.name.as_str()), ("6c8b2f1e-aa", "Mia & Sam's PC"));
        assert_eq!(computer.address, format!("127.0.0.1:{port}"));

        // Something else that answers there, and an id that would read as an option.
        for other in ["<html>My router</html>", "<uniqueid>--quit-after</uniqueid>", "<uniqueid>a b c d e f</uniqueid>"]
        {
            let said = at(&format!("127.0.0.1:{}", saying(other))).unwrap_err();
            assert_eq!(said.told("").summary, "No computer there sends its apps.", "{other}");
        }
    }

    /// An answer as Moonshine's own responder builds it: the service, its port and a name in
    /// pieces that refer to one another.
    fn answer(port: u16) -> Vec<u8> {
        let mut said = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 1];
        said.extend_from_slice(b"\x09_nvstream\x04_tcp\x05local\x00");
        said.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0, 120, 0, 8]);
        let instance = said.len() as u8;
        said.extend_from_slice(b"\x05study\xc0\x0c");
        said.extend_from_slice(&[0xc0, instance, 0, 33, 0x80, 1, 0, 0, 0, 120, 0, 8, 0, 0, 0, 0]);
        said.extend_from_slice(&port.to_be_bytes());
        said.extend_from_slice(&[0xc0, 0x0c]);
        said
    }

    #[test]
    fn an_answer_from_the_network_is_read_and_a_broken_one_does_no_harm() {
        assert_eq!(offers(&answer(48000)), Some(48000));
        // The service alone, without its port.
        let mut short = answer(48000);
        short.truncate(short.len() - 20);
        assert_eq!(offers(&short), Some(PORT));
        // Ours repeated in front of it, as it is where the asking port is not the usual one
        // (RFC 6762, 6.7; mdns-sd does so).
        let (asked, whole) = (question(), answer(48000));
        assert_eq!(asked, b"\0\0\0\0\0\x01\0\0\0\0\0\0\x09_nvstream\x04_tcp\x05local\0\0\x0c\x80\x01");
        let mut repeated = whole[..12].to_vec();
        repeated[5] = 1;
        repeated.extend_from_slice(&asked[12..]);
        // (The names in the answer then refer to where the question has them.)
        repeated.extend_from_slice(b"\xc0\x0c\0\x0c\0\x01\0\0\0\x78\0\x08");
        let instance = repeated.len() as u8;
        repeated.extend_from_slice(b"\x05study\xc0\x0c");
        repeated
            .extend_from_slice(&[0xc0, instance, 0, 33, 0, 1, 0, 0, 0, 10, 0, 8, 0, 0, 0, 0, 0xbb, 0x80, 0xc0, 0x0c]);
        assert_eq!(offers(&repeated), Some(48000));
        // Only who is at home is asked, and at the address the answer came from.
        for (from, asked) in [
            ("192.168.1.5", true),
            ("10.0.0.5", true),
            ("172.20.1.1", true),
            ("169.254.3.4", true),
            ("8.8.8.8", false),
            ("172.32.0.1", false),
            ("2001:db8::1", false),
        ] {
            let place = offered(from.parse().unwrap(), &whole);
            assert_eq!(place, asked.then(|| format!("{from}:48000").parse().unwrap()), "{from}");
        }
        // A question, a printer, and names that refer to themselves or beyond the end.
        assert_eq!(offers(&question()), None);
        let mut printer = answer(1);
        printer[13..22].copy_from_slice(b"_printers");
        assert_eq!(offers(&printer), None);
        let mut round = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        round.extend_from_slice(&[0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(offers(&round), None);
        let whole = answer(48000);
        for end in 0..whole.len() {
            let _ = offers(&whole[..end]);
            for other in [0u8, 0x3f, 0xc0, 0xff] {
                let mut changed = whole.clone();
                changed[end] = other;
                let _ = offers(&changed);
            }
        }
    }

    #[test]
    fn a_computer_is_kept_once_and_a_list_that_cannot_be_read_is_not_written_over() {
        let config = std::env::temp_dir().join(format!("crumpet-play-from-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let kept = Kept::at(&config);
        let one = |id: &str, name: &str| Computer { id: id.into(), name: name.into(), address: "192.168.1.5".into() };
        assert_eq!(kept.all().unwrap(), []);
        kept.keep(&one("11111111", "Study")).unwrap();
        kept.keep(&one("22222222", "Attic")).unwrap();
        kept.keep(&one("11111111", "Study PC")).unwrap();
        assert_eq!(kept.all().unwrap(), [one("11111111", "Study PC"), one("22222222", "Attic")]);
        kept.forget("22222222").unwrap();
        assert_eq!(kept.all().unwrap().len(), 1);

        std::fs::write(config.join("play-from.json"), "cut off [").unwrap();
        for _ in 0..2 {
            assert!(kept.all().is_err() && kept.forget("11111111").is_err());
            assert_eq!(std::fs::read_to_string(config.join("play-from.json")).unwrap(), "cut off [");
        }
        // Added again: the old one stays beside it.
        kept.keep(&one("33333333", "New")).unwrap();
        assert_eq!(kept.all().unwrap(), [one("33333333", "New")]);
        let files = std::fs::read_dir(&config).unwrap().flatten();
        let mut texts = files.map(|file| std::fs::read_to_string(file.path()).unwrap());
        assert!(texts.any(|text| text == "cut off ["));
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn a_computer_is_followed_to_the_number_the_router_gives_it() {
        let config = std::env::temp_dir().join(format!("crumpet-play-from-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let kept = Kept::at(&config);
        let one = |id: &str, address: &str| Computer { id: id.into(), name: id.into(), address: address.into() };
        for (id, address) in [("moved", "192.168.1.5"), ("both", "192.168.1.6"), ("typed", "study-pc")] {
            kept.keep(&one(id, address)).unwrap();
        }
        let found = ["moved", "both", "typed", "other"].map(|id| one(id, "192.168.1.9"));
        // (Somebody else has the old number of the first now.)
        let who = |address: &str| Some(if address == "192.168.1.6" { "both" } else { "other" }.to_string());
        kept.follow(&found, who).unwrap();
        let at: Vec<String> = kept.all().unwrap().into_iter().map(|one| one.address).collect();
        assert_eq!(at, ["192.168.1.9", "192.168.1.6", "study-pc"]);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn the_same_app_goes_by_the_same_name() {
        assert!(same_app("SuperTuxKart", "Super Tux Kart") && same_app("龍が如く", "龍が如く"));
        assert!(!same_app("Portal 2", "Portal") && !same_app("???", "!!!") && !same_app("", ""));
    }
}
