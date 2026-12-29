//! Who is streaming a game right now, on Twitch and on Kick.
//!
//! * Which game it is goes by its number at IGDB, never by its name: Twitch knows its
//!   games by the same numbers, and "Control" or "Inside" by name would bring anything
//!   up. Wikidata holds the number (see [`crate::meta::wikidata::OtherIds::igdb`]).
//! * Twitch answers nobody without a key, and a key cannot be kept in a program whose
//!   code everybody can read. So the question goes to a small server of Crumpet's that
//!   has the key and hands Twitch's answer on ([`crate::server`]):
//!   `GET {server}/v1/live?igdb=113112&language=de`. Without a server's address nothing is
//!   asked, and everything else works as it did.
//!
//! Kick knows its games by no number of anybody else's. The server looks a game up there by
//! the name Twitch has for it, and takes one of that very name only, so nothing more is
//! told or asked here.
//!
//! What Twitch's terms (read on 2026-12-29,
//! <https://legal.twitch.com/legal/developer-agreement/>) ask, and what is done here:
//! nothing of an answer, nor its pictures, is written to disk, as a stream is over soon; each one leads to
//! its page on Twitch, whose own player is the only one that may play it; and it is said
//! to be Twitch's. Kick's (<https://dev.kick.com/>, read the same day) ask the same.
//!
//! Live pictures are nobody's to check beforehand. A client in Family mode asks for none
//! of this ([`allowed`]), and streams their makers marked for adults are left out for
//! everybody ([`KEPT_LABELS`]).
//!
//! [Written from the published descriptions of both, and never run against Twitch or Kick
//! themselves: that takes a key of each, which only the maintainer can ask for.]

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::meta::{wikidata::Identity, Matched};
use serde::Deserialize;
use serde_json::Value;

/// The most streams given for a game.
pub const MOST: usize = 12;
/// The longest answer read: far more than [`MOST`] streams are.
const MOST_BYTES: usize = 256 * 1024;
/// The largest picture fetched: one of 440 by 248 is about 30 kB.
const MOST_PICTURE: u64 = 1024 * 1024;
/// The most letters of a stream's title and of a channel's name.
const LONGEST_TITLE: usize = 140;
const LONGEST_NAME: usize = 50;
/// Where Twitch keeps the pictures of streams.
const TWITCHS: [&str; 1] = ["https://static-cdn.jtvnw.net/"];
/// And Kick. [Its description gives examples only at `kick.com`; the others are where its
/// website has them, from memory. A picture from anywhere else is not fetched, and the
/// stream shown without one.]
const KICKS: [&str; 3] = ["https://images.kick.com/", "https://files.kick.com/", "https://kick.com/img/"];
/// What a channel may say of its stream and still be listed: that the game itself is for
/// adults (which its page here says already), strong language, and politics. Any other
/// label is of something to be asked about first: sexual themes, gambling, drugs,
/// violence, and whatever Twitch adds after this was written.
const KEPT_LABELS: [&str; 3] = ["MatureGame", "ProfanityVulgarity", "DebatedSocialIssuesAndPolitics"]; // (not shown)

/// Where a stream is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    #[default]
    Twitch,
    Kick,
}

impl Service {
    /// Its name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Service::Twitch => "Twitch", // (not shown)
            Service::Kick => "Kick",     // (not shown)
        }
    }

    fn pictures(self) -> &'static [&'static str] {
        match self {
            Service::Twitch => &TWITCHS,
            Service::Kick => &KICKS,
        }
    }

    /// The page of the channel with this name, or None for what is no such name. The
    /// address is made here, so that an answer can lead nowhere but to a channel there.
    fn page(self, channel: &str) -> Option<String> {
        let (most, also, site) = match self {
            Service::Twitch => (25, "_", "https://www.twitch.tv/"),
            Service::Kick => (50, "_-", "https://kick.com/"),
        };
        let named = (1..=most).contains(&channel.len())
            && channel.bytes().all(|b| b.is_ascii_alphanumeric() || also.as_bytes().contains(&b));
        named.then(|| format!("{site}{channel}"))
    }
}

/// One stream of a game, live when it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    pub service: Service,
    /// The channel's name as it writes it ("Lantern Lena").
    pub name: String,
    /// What the streamer calls the stream. Anybody's words.
    pub title: String,
    pub viewers: u64,
    /// The language spoken, as two letters; empty where nobody says.
    pub language: String,
    /// A picture of the last few minutes, 440 by 248 or in that shape. Empty for none.
    pub picture: String,
    /// The channel's page, where it plays.
    pub link: String,
}

/// Whether streams may be asked for at all.
pub fn allowed(family_mode: bool) -> bool {
    !family_mode
}

/// A number of IGDB's as the server takes it, which refuses the whole question for a wrong
/// one: digits, not beginning with a nought, and no more than such a number has.
pub(crate) fn is_number(text: &str) -> bool {
    (1..=12).contains(&text.len()) && !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit())
}

/// The numbers to ask by, of the item an app was matched to. None where only its name and
/// the year it came out say that it is this game: another program called "Inside" would
/// be given the game's streams.
pub fn numbers(identity: &Identity) -> &[String] {
    match identity.credit.matched {
        Matched::NameAndYear => &[],
        _ => &identity.ids.igdb,
    }
}

/// Who streams the game with these numbers at IGDB now, those in the person's language
/// first and the most watched first among them. Empty where nobody does, where neither
/// has the game, and where there is nothing to ask by.
///
/// `server` is the address of Crumpet's server, without a slash at the end. An error is
/// one of not having been able to ask, never "nobody streams it".
pub fn streams(http: &dyn Http, server: &str, igdb: &[String], language: &str) -> Result<Vec<Stream>> {
    let numbers: Vec<&String> = igdb.iter().filter(|number| is_number(number)).take(5).collect();
    let server = server.trim_end_matches('/');
    if server.is_empty() || numbers.is_empty() {
        return Ok(Vec::new());
    }
    let mut url = format!("{server}/v1/live?");
    for number in numbers {
        url.push_str(&format!("igdb={number}&"));
    }
    url.push_str(&format!("language={}", url_encode(&crate::meta::wikidata::language_code(language))));
    // Never kept on disk: Twitch wants a stream that ended forgotten, and an answer of an
    // hour ago is no use to anybody.
    let text = http.get_private(&url)?;
    if text.len() > MOST_BYTES {
        let what = "The list of live streams was far too long."; // (not shown)
        return Err(Error::Parse(what.into()));
    }
    read(&text)
}

#[derive(Deserialize)]
struct Told {
    #[serde(default)]
    service: Service,
    channel: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
    viewers: u64,
    #[serde(default)]
    language: String,
    #[serde(default)]
    picture: String,
    /// What the channel says is in it. Without them nobody knows, and the stream is left
    /// out: so no default.
    labels: Vec<String>,
}

fn read(text: &str) -> Result<Vec<Stream>> {
    let answer: Value = serde_json::from_str(text)?;
    let all = answer
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("The server did not answer with a list of live streams.".into()))?; // (not shown)
    let mut streams: Vec<Stream> = Vec::new();
    // One that cannot be read is passed over, and the rest are still shown.
    for told in all.iter().filter_map(|one| Told::deserialize(one).ok()) {
        let Some(stream) = stream(told) else { continue };
        if streams.iter().all(|known| known.link != stream.link) {
            streams.push(stream);
        }
        if streams.len() == MOST {
            break;
        }
    }
    Ok(streams)
}

fn stream(told: Told) -> Option<Stream> {
    if !told.labels.iter().all(|label| KEPT_LABELS.contains(&label.as_str())) {
        return None;
    }
    let channel = told.channel.to_ascii_lowercase();
    let link = told.service.page(&channel)?;
    let name = line(&told.name, LONGEST_NAME);
    // ("pt-BR" is "pt".)
    let language = told.language.split('-').next().unwrap_or_default().to_ascii_lowercase();
    Some(Stream {
        service: told.service,
        name: if name.is_empty() { channel.clone() } else { name },
        title: line(&told.title, LONGEST_TITLE),
        viewers: told.viewers,
        language: if language.len() == 2 && language.bytes().all(|b| b.is_ascii_lowercase()) {
            language
        } else {
            String::new()
        },
        picture: picture(told.service, &told.picture),
        link,
    })
}

/// The picture's address in the size wanted, or nothing if it is not the service's own.
fn picture(service: Service, address: &str) -> String {
    let plain = address.len() < 500 && address.bytes().all(|b| b.is_ascii_graphic());
    if !plain || !service.pictures().iter().any(|own| address.starts_with(own)) {
        return String::new();
    }
    address.replace("{width}x{height}", "440x248")
}

/// The picture itself, to be decoded by whoever shows it. Kept nowhere: it is another one
/// in a few minutes, at the same address. None where there is none or it did not come.
pub fn picture_of(http: &dyn Http, stream: &Stream) -> Option<Vec<u8>> {
    if stream.picture.is_empty() {
        return None;
    }
    let own = stream.service.pictures();
    http.get_only_now(&stream.picture, &|url| own.iter().any(|own| url.starts_with(own)), MOST_PICTURE).ok()
}

/// Somebody's words as one line of at most `most` letters, without the marks that turn
/// the writing around or hide in it: they would reach into the text beside it.
pub(crate) fn line(text: &str, most: usize) -> String {
    let hidden = |c: char| matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let plain: String = text.chars().filter(|c| !hidden(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= most {
        return plain;
    }
    let cut: String = plain.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;

    /// The server, which gives one answer and notes what it was asked.
    struct Server(Result<&'static str>, Mutex<Vec<String>>);

    impl Http for Server {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url} was asked in a way that keeps the answer")
        }
        fn get_private(&self, url: &str) -> Result<String> {
            self.1.lock().unwrap().push(url.to_string());
            match &self.0 {
                Ok(text) => Ok(text.to_string()),
                Err(_) => Err(Error::Network("offline".into())),
            }
        }
        fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
            assert!(fits(url) && !fits("https://static-cdn.jtvnw.net.evil.example/a.jpg") && max < 5_000_000);
            Ok(b"a picture".to_vec())
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("{url} was put on the disk")
        }
    }

    fn server(answer: &'static str) -> Server {
        Server(Ok(answer), Mutex::default())
    }

    fn numbers(all: &[&str]) -> Vec<String> {
        all.iter().map(|number| number.to_string()).collect()
    }

    // The channels here are made up.
    const TWO: &str = r#"{"streams":[
        {"channel":"lantern_lena","name":"Lantern_Lena","title":"First time in the mines","viewers":1204,"language":"de",
         "picture":"https://static-cdn.jtvnw.net/previews-ttv/live_user_lantern_lena-{width}x{height}.jpg","labels":[]},
        {"channel":"Trailmix","name":"トレイル","title":"","viewers":3,"language":"other","picture":"","labels":["MatureGame"]}]}"#;

    #[test]
    fn a_games_streams_are_asked_for_by_its_numbers_and_read() {
        let web = server(TWO);
        let found = streams(&web, "https://server.example/", &numbers(&["113112", "7"]), "de-AT").unwrap();
        assert_eq!(*web.1.lock().unwrap(), ["https://server.example/v1/live?igdb=113112&igdb=7&language=de"]);
        assert_eq!(
            found[0],
            Stream {
                service: Service::Twitch,
                name: "Lantern_Lena".into(),
                title: "First time in the mines".into(),
                viewers: 1204,
                language: "de".into(),
                picture: "https://static-cdn.jtvnw.net/previews-ttv/live_user_lantern_lena-440x248.jpg".into(),
                link: "https://www.twitch.tv/lantern_lena".into(),
            }
        );
        assert_eq!((found[1].name.as_str(), found[1].link.as_str()), ("トレイル", "https://www.twitch.tv/trailmix"));
        assert_eq!((found[1].language.as_str(), found[1].picture.as_str()), ("", ""));
        assert_eq!(found.len(), 2);
        // Its picture is fetched without being kept, and from nowhere else.
        assert_eq!(picture_of(&web, &found[0]).as_deref(), Some(b"a picture".as_slice()));
        assert_eq!(picture_of(&web, &found[1]), None);
    }

    #[test]
    fn nothing_is_asked_without_a_server_or_a_number() {
        let web = server(TWO);
        assert!(streams(&web, "", &numbers(&["1"]), "en").unwrap().is_empty());
        assert!(streams(&web, "https://server.example", &[], "en").unwrap().is_empty());
        assert!(streams(&web, "https://server.example", &numbers(&["", "0", "007", "1&x=2", "hades"]), "en")
            .unwrap()
            .is_empty());
        assert!(web.1.lock().unwrap().is_empty());
        assert!(!allowed(true) && allowed(false), "Family mode asks for none");
    }

    #[test]
    fn not_being_answered_is_an_error_and_not_nobody() {
        let ask = |web: Server| streams(&web, "https://server.example", &numbers(&["1"]), "en");
        assert!(ask(Server(Err(Error::Cancelled), Mutex::default())).is_err());
        assert!(ask(server("<html>busy</html>")).is_err());
        assert!(ask(server(r#"{"error":"busy"}"#)).is_err());
        assert!(ask(server(r#"{"streams":[]}"#)).unwrap().is_empty(), "nobody streams it");
    }

    #[test]
    fn an_answer_can_lead_only_to_twitch_and_a_bad_one_does_not_lose_the_rest() {
        let found = read(
            r#"{"streams":[
            {"channel":"../evil","viewers":1,"labels":[]},
            {"channel":"evil.example/x","viewers":1,"labels":[]},
            {"channel":"","viewers":1,"labels":[]},
            {"channel":"no_viewers","labels":[]},
            {"channel":"negative","viewers":-1,"labels":[]},
            "not a stream",
            {"channel":"plain","title":"a\u202e\u061cb\n\u0007 c","viewers":2,"picture":"https://static-cdn.jtvnw.net.evil.example/a.jpg","labels":[]},
            {"channel":"PLAIN","viewers":2,"labels":[]}]}"#,
        )
        .unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].name.as_str(), found[0].title.as_str()), ("plain", "ab c"));
        assert_eq!(found[0].picture, "", "a picture from elsewhere");
    }

    #[test]
    fn a_stream_on_kick_leads_there_and_has_its_picture_from_there() {
        let web = server(
            r#"{"streams":[
            {"service":"kick","channel":"Slow-Sunday_2","name":"Slow Sunday","viewers":4,"language":"pt-BR",
             "picture":"https://images.kick.com/video_thumbnails/a/720.webp","labels":[]},
            {"service":"twitch","channel":"slow-sunday","viewers":4,"labels":[]},
            {"service":"kick","channel":"a/b","viewers":4,"labels":[]},
            {"service":"elsewhere","channel":"plain","viewers":4,"labels":[]},
            {"service":"kick","channel":"adults","viewers":4,"labels":["Mature"]},
            {"service":"kick","channel":"mixed","viewers":4,"picture":"https://static-cdn.jtvnw.net/a.jpg","labels":[]}]}"#,
        );
        let found = streams(&web, "https://server.example", &numbers(&["1"]), "pt").unwrap();
        let links: Vec<&str> = found.iter().map(|stream| stream.link.as_str()).collect();
        assert_eq!(links, ["https://kick.com/slow-sunday_2", "https://kick.com/mixed"]);
        assert_eq!((found[0].service.name(), found[0].language.as_str()), ("Kick", "pt"));
        assert_eq!(found[1].picture, "", "Twitch's picture is not Kick's");
        assert!(picture_of(&web, &found[0]).is_some());
    }

    #[test]
    fn streams_marked_for_adults_or_not_marked_at_all_are_left_out() {
        let found = read(
            r#"{"streams":[
            {"channel":"themes","viewers":9,"labels":["MatureGame","SexualThemes"]},
            {"channel":"gambling","viewers":9,"labels":["Gambling"]},
            {"channel":"new_label","viewers":9,"labels":["SomethingNew"]},
            {"channel":"unknown","viewers":9},
            {"channel":"swears","viewers":1,"labels":["ProfanityVulgarity"]}]}"#,
        )
        .unwrap();
        let names: Vec<&str> = found.iter().map(|stream| stream.name.as_str()).collect();
        assert_eq!(names, ["swears"]);
    }

    #[test]
    fn long_words_are_cut_and_only_so_many_streams_are_given() {
        let long = "ü".repeat(500);
        let all: Vec<String> = (0..40)
            .map(|n| format!(r#"{{"channel":"c{n}","name":"{long}","title":"{long}","viewers":1,"labels":[]}}"#))
            .collect();
        let found = read(&format!(r#"{{"streams":[{}]}}"#, all.join(","))).unwrap();
        assert_eq!(found.len(), MOST);
        assert_eq!((found[0].title.chars().count(), found[0].name.chars().count()), (LONGEST_TITLE, LONGEST_NAME));
        assert!(found[0].title.ends_with('…'));
    }

    #[test]
    fn the_demo_has_a_game_that_is_streamed_one_that_is_not_and_one_not_answered_for() {
        let numbers = |steam: &str| {
            let known = crate::meta::Known { steam: Some(steam.into()), ..Default::default() };
            let found = crate::meta::wikidata::identify(&crate::demo::DemoHttp, &known, "de", None, true).unwrap();
            let mut identity = found.identity.unwrap();
            let sure = super::numbers(&identity).to_vec();
            identity.credit.matched = Matched::NameAndYear;
            assert!(super::numbers(&identity).is_empty(), "a name and a year are not enough");
            sure
        };
        let ask = |steam: &str| streams(&crate::demo::DemoHttp, "https://demo.example", &numbers(steam), "de");
        let names: Vec<String> = ask("4100010").unwrap().into_iter().map(|stream| stream.name).collect();
        assert_eq!(names, ["Lantern Lena", "Trailmix", "Slow Sunday", "Nadia Plays"]);
        assert!(ask("4100020").unwrap().is_empty());
        assert!(ask("4100030").is_err());
        assert!(picture_of(&crate::demo::DemoHttp, &ask("4100010").unwrap()[0]).unwrap().starts_with(b"\x89PNG"));
    }
}
