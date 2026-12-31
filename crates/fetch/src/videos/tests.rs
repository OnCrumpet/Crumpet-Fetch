use super::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// The server, with one answer for each channel, which notes what it was asked.
#[derive(Default)]
struct Server(HashMap<&'static str, &'static str>, Mutex<Vec<String>>);

impl Http for Server {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url} was asked in a way that keeps the answer")
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.1.lock().unwrap().push(url.to_string());
        let channel = url.rsplit('=').next().unwrap();
        self.0.get(channel).map(|text| text.to_string()).ok_or_else(|| Error::Network("offline".into()))
    }
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, max: u64) -> Result<Vec<u8>> {
        assert!(fits(url) && !fits("https://i.ytimg.com.evil.example/a.jpg") && max < 5_000_000);
        Ok(b"a picture".to_vec())
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("{url} was put on the disk")
    }
}

const OWN: &str = "UCown-example_00000000001";
const MAKER: &str = "UCmaker_example_000000001";

fn own() -> Channel {
    Channel { id: OWN[..24].into(), makers: false }
}
fn maker() -> Channel {
    Channel { id: MAKER[..24].into(), makers: true }
}
fn server(pages: &[(&'static str, &'static str)]) -> Server {
    Server(pages.iter().map(|(channel, text)| (&channel[..24], *text)).collect(), Mutex::default())
}

// The videos here are made up.
const THREE: &str = r#"{"videos":[
    {"id":"aaaaaaaaaa1","title":"Lantern Quest: the winter update","channel":"Example Games","published":"2026-12-20T10:00:00Z",
     "picture":"https://i.ytimg.com/vi/aaaaaaaaaa1/mqdefault.jpg","live":false,"seconds":125},
    {"id":"aaaaaaaaaa2","title":"Making of Shaded Lanterns","channel":"Example Games","published":"2026-12-01T10:00:00Z","live":false,"seconds":60},
    {"id":"aaaaaaaaaa3","title":"We play LANTERN QUEST!","channel":"Example Games","published":"2026-11-01T10:00:00Z","live":true,"seconds":5,"viewers":1204}]}"#;

#[test]
fn a_channels_newest_videos_are_read_and_what_is_live_comes_first() {
    let web = server(&[(OWN, THREE)]);
    let found = newest(&web, "https://server.example/", &[own()], &["Something else"]).unwrap();
    assert_eq!(*web.1.lock().unwrap(), [format!("https://server.example/v1/videos?channel={}", own().id)]);
    assert_eq!(found.channel, "Example Games");
    let titles: Vec<&str> = found.videos.iter().map(|video| video.title.as_str()).collect();
    assert_eq!(titles, ["We play LANTERN QUEST!", "Lantern Quest: the winter update", "Making of Shaded Lanterns"]);
    assert_eq!((found.videos[0].viewers, found.videos[0].seconds), (Some(1204), None), "it has no end yet");
    assert_eq!(
        found.videos[1],
        Video {
            title: "Lantern Quest: the winter update".into(),
            published: "2026-12-20".into(),
            seconds: Some(125),
            live: false,
            viewers: None,
            picture: "https://i.ytimg.com/vi/aaaaaaaaaa1/mqdefault.jpg".into(),
            link: "https://www.youtube.com/watch?v=aaaaaaaaaa1".into(),
        }
    );
    // Its picture is fetched without being kept, and from nowhere else.
    assert_eq!(picture_of(&web, &found.videos[1]).as_deref(), Some(b"a picture".as_slice()));
    assert_eq!(picture_of(&web, &found.videos[0]), None);
}

#[test]
fn a_makers_videos_are_given_only_where_they_name_the_game() {
    let web = server(&[(MAKER, THREE)]);
    let titles = |names: &[&str]| -> Vec<String> {
        let found = newest(&web, "https://server.example", &[maker()], names).unwrap();
        found.videos.into_iter().map(|video| video.title).collect()
    };
    assert_eq!(titles(&["Lantern Quest"]), ["We play LANTERN QUEST!", "Lantern Quest: the winter update"]);
    assert_eq!(titles(&["Lanterns"]), ["Making of Shaded Lanterns"]);
    assert_eq!(titles(&["Quest für Laternen", "Lantern Quest™"]).len(), 2, "by either of its names");
    assert!(titles(&["Shade", "Quest Lantern", "", "!"]).is_empty());
    assert!(names_it("Baldur’s Gate 3 is out", "Baldur's Gate 3") && !names_it("Baldur's Gate", "Baldur's Gate 3"));
    assert!(names_it("Brutal Legend turns ten", "Brütal Legend"));
    assert!(names_it("『ランタンの旅』最新映像を公開", "ランタンの旅") && !names_it("最新映像を公開", "ランタンの旅"));
    assert!(!names_it("旅の映像", "旅") && !names_it("旅の映像", "旅!"), "one letter is in too much");
}

#[test]
fn the_next_channel_is_asked_where_one_has_none_or_does_not_answer() {
    let empty = r#"{"videos":[]}"#;
    let web = server(&[(OWN, empty), (MAKER, THREE)]);
    assert_eq!(newest(&web, "https://s.example", &[own(), maker()], &["Lantern Quest"]).unwrap().videos.len(), 2);
    let web = server(&[(MAKER, THREE)]);
    assert_eq!(newest(&web, "https://s.example", &[own(), maker()], &["Lantern Quest"]).unwrap().videos.len(), 2);
    // Nothing found where one did not answer is no "there are none".
    assert!(newest(&web, "https://s.example", &[own(), maker()], &["Another"]).is_err());
    let web = server(&[(OWN, empty)]);
    assert_eq!(newest(&web, "https://s.example", &[own()], &[]).unwrap(), Found::default());
    let web = server(&[(OWN, r#"{"error":"busy"}"#)]);
    assert!(newest(&web, "https://s.example", &[own()], &[]).is_err());
}

#[test]
fn nothing_is_asked_without_a_server_or_a_channel() {
    let web = server(&[(OWN, THREE)]);
    assert_eq!(newest(&web, "", &[own()], &[]).unwrap(), Found::default());
    let not = ["", "UC", "@example", "UUown-example_0000000000", "UCown-example&id=1_00000"];
    let channels: Vec<Channel> = not.iter().map(|id| Channel { id: id.to_string(), makers: false }).collect();
    assert_eq!(newest(&web, "https://server.example", &channels, &[]).unwrap(), Found::default());
    assert!(web.1.lock().unwrap().is_empty());
    assert!(!allowed(true) && allowed(false), "Family mode asks for none");
}

#[test]
fn an_answer_can_lead_only_to_youtube_and_a_bad_one_does_not_lose_the_rest() {
    let found = read(
        r#"{"videos":[
        {"id":"../../evil1","title":"a"},
        {"id":"short","title":"a"},
        {"id":"aaaaaaaaaa1","title":" \u202e "},
        {"id":"aaaaaaaaaa1"},
        "not a video",
        {"id":"aaaaaaaaaa1","title":"a\u202e\u061cb\n\u0007 c","published":"soon, soon","picture":"https://i.ytimg.com.evil.example/a.jpg","viewers":7},
        {"id":"aaaaaaaaaa1","title":"again"}]}"#,
        None,
    )
    .unwrap();
    assert_eq!(found.videos.len(), 1, "{found:?}");
    let one = &found.videos[0];
    assert_eq!((one.title.as_str(), one.published.as_str(), one.picture.as_str()), ("ab c", "", ""));
    assert_eq!(one.viewers, None, "nobody watches now what is not live");
    let all: Vec<String> =
        (10..60).map(|n| format!(r#"{{"id":"aaaaaaaaa{n}","title":"{}"}}"#, "ü".repeat(300))).collect();
    let found = read(&format!(r#"{{"videos":[{}]}}"#, all.join(",")), None).unwrap();
    assert_eq!((found.videos.len(), found.videos[0].title.chars().count()), (MOST, LONGEST_TITLE));
}

#[test]
fn an_agreement_is_needed_and_can_be_taken_back() {
    let accept = |agreement: Agreement| Accepted { agreement, on: "2026-12-29".into() };
    let font = accept(Agreement { key: "winetricks:arial".into(), ..Default::default() });
    let mut accepted = vec![font.clone()];
    assert!(!agreed(&accepted));
    accepted.push(accept(also_to_read()));
    assert!(!agreed(&accepted), "that is nothing to agree to");
    accepted.pop();
    accepted.extend(agreements().into_iter().map(accept));
    assert!(agreed(&accepted));
    no_longer_agreed(&mut accepted);
    assert_eq!(accepted, [font], "and what else they accepted stays");
}

#[test]
fn the_demo_has_a_channel_of_its_own_a_makers_and_one_not_answered_for() {
    let ask = |steam: &str| {
        let known = crate::meta::Known { steam: Some(steam.into()), ..Default::default() };
        let found = crate::meta::wikidata::identify(&crate::demo::DemoHttp, &known, "de", None, true).unwrap();
        let mut identity = found.identity.unwrap();
        let sure = channels(&identity).to_vec();
        let name = identity.name.clone();
        identity.credit.matched = Matched::NameAndYear;
        assert!(channels(&identity).is_empty(), "a name and a year are not enough");
        newest(&crate::demo::DemoHttp, "https://demo.example", &sure, &[&name])
    };
    let own = ask("4100010").unwrap();
    assert!(own.videos[0].live && own.videos.len() > 3);
    assert!(picture_of(&crate::demo::DemoHttp, &own.videos[0]).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(ask("4100020").unwrap().videos.len(), 1, "its maker's, and only what names it");
    assert!(ask("4100030").is_err());
}

/// Trying again helps where nobody answered, and not where the server has no key.
#[test]
fn a_server_without_a_key_is_said_to_have_none() {
    struct Refusing(u16);
    impl Http for Refusing {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url} was asked in a way that keeps the answer")
        }
        fn get_private(&self, url: &str) -> Result<String> {
            Err(Error::Status { code: self.0, url: url.into() })
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.get(url)
        }
    }
    let said = |code| newest(&Refusing(code), "https://s.example", &[own()], &[]).unwrap_err().told("");
    let told = said(501);
    assert_eq!(told.summary, "This server has no key that works, so it cannot ask YouTube.");
    assert_eq!(told.action, crate::told::Action::None);
    assert_eq!(said(404).summary, "This server gives no videos.");
    assert_eq!(said(404).action, crate::told::Action::None);
    assert_eq!(said(503).action, crate::told::Action::TryAgain);
}
