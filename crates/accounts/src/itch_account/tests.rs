use super::*;
use crumpet_fetch::platform::Os;
use std::io::Write;
use std::path::Path;

const KEY: &str = "made-up-key-of-ada";

/// itch.io, as its documentation says it answers, about an account that is made up. Keeps
/// what it was asked.
#[derive(Default)]
struct Itch {
    asked: Mutex<Vec<String>>,
}

impl Itch {
    fn note(&self, asked: String) {
        self.asked.lock().unwrap().push(asked);
    }
}

impl Http for Itch {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url} was asked for without the key")
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        panic!("{url} was fetched")
    }
    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        self.note(format!("{url} {body}"));
        Ok(match body.contains("code=right-code&") {
            true => format!(r#"{{"access_token":"{KEY}","token_type":"bearer","scope":"profile:me"}}"#),
            false => r#"{"error":"invalid_grant"}"#.into(),
        })
    }
    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        self.note(format!("{url} {body}"));
        if body.contains("token=offline") {
            return Err(Error::Network("no network".into()));
        }
        Ok("{}".into())
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.note(url.to_string());
        if authorization != format!("Bearer {KEY}") {
            return Err(Error::Status { code: 401, url: url.into() });
        }
        let path = url.strip_prefix("https://api.itch.io").expect("only itch.io is shown the key");
        Ok(match path {
            "/profile" => r#"{"user":{"id":5,"username":"ada","display_name":"Ada\nL."}}"#.into(),
            "/profile/owned-keys?page=1&per_page=200" => include_str!("../../tests/fixtures/itch-owned-1.json").into(),
            "/profile/owned-keys?page=2&per_page=200" => {
                r#"{"page":2,"owned_keys":[{"id":93,"game_id":7,"game":{"id":7,"title":"Glasswing","url":"https://tarn.itch.io/glasswing"}}]}"#.into()
            }
            "/profile/owned-keys?page=3&per_page=200" => r#"{"page":3,"owned_keys":{}}"#.into(),
            "/games/7/uploads?download_key_id=91" => include_str!("../../tests/fixtures/itch-uploads.json").into(),
            "/games/8/uploads" => r#"{"uploads":{}}"#.into(),
            "/games/9/uploads" => r#"{"errors":["invalid game"]}"#.into(),
            "/games/10/uploads" => r#"{"errors":["invalid key"]}"#.into(),
            _ => return Err(Error::Status { code: 404, url: url.into() }),
        })
    }
    fn signed_leads_to(&self, url: &str, authorization: &str) -> Result<String> {
        self.note(url.to_string());
        assert_eq!(authorization, format!("Bearer {KEY}"));
        match url {
            "https://api.itch.io/uploads/81/download?download_key_id=91" => {
                Ok("https://files.example.net/glasswing.zip?good=1".into())
            }
            "https://api.itch.io/uploads/82/download" => Ok("http://files.example.net/glasswing.zip".into()),
            _ => Err(Error::Status { code: 403, url: url.into() }),
        }
    }
}

fn part(address: &str, name: &str) -> String {
    handoff::field(address.split_once('?').unwrap().1, name).unwrap()
}

/// What a browser does with an address: its whole answer.
fn open(address: &str) -> String {
    let (host, path) = address.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let mut stream = TcpStream::connect(host).unwrap();
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

fn soon<T>(what: impl Fn() -> Option<T>) -> Option<T> {
    (0..250).find_map(|_| {
        what().or_else(|| {
            std::thread::sleep(Duration::from_millis(20));
            None
        })
    })
}

#[test]
fn signing_in_is_not_offered_without_a_number_for_the_app() {
    assert_eq!(client_of("", None), None);
    assert_eq!(client_of("", Some(String::new())), None);
    assert_eq!(client_of("0a1b", None).as_deref(), Some("0a1b"));
    assert_eq!(client_of("", Some("trial-1".into())).as_deref(), Some("trial-1"));
    // It goes into an address.
    assert_eq!(client_of("", Some("a&scope=b".into())), None);
}

#[test]
fn a_browser_comes_back_with_the_code_and_only_the_answer_to_this_sign_in_is_taken() {
    let waiting = InBrowser::start("app-1", "Signed <in>.", "Not signed in.").unwrap();
    let address = waiting.address();
    assert!(address.starts_with("https://itch.io/user/oauth?"), "{address}");
    // (Written out: more than this is asked for only on purpose.)
    let allowed = "profile:me profile:owned game:view:uploads";
    assert_eq!((part(&address, "client_id"), part(&address, "scope")), ("app-1".into(), allowed.to_string()));
    assert_eq!(
        (part(&address, "response_type"), part(&address, "code_challenge_method")),
        ("code".into(), "S256".into())
    );
    let (back, state) = (part(&address, "redirect_uri"), part(&address, "state"));
    assert!(back.starts_with("http://127.0.0.1:") && back.ends_with("/itch"), "{back}");
    // Somebody else's page sends the browser here, and the browser asks for its picture.
    for not in [
        format!("{back}?code=theirs&state=made-up"),
        format!("{back}?code=theirs"),
        format!("{back}?error=access_denied&state=made-up"),
        format!("{back}x?code=theirs&state={state}"),
        back.replace("/itch", "/favicon.ico"),
    ] {
        assert!(open(&not).starts_with("HTTP/1.1 404"), "{not}");
    }
    assert_eq!(waiting.take(), None);
    let answer = open(&format!("{back}?code=right-code&state={state}"));
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("Signed &lt;in&gt;."), "{answer}");
    let Some(Came::Code(code)) = soon(|| waiting.take()) else { panic!("no code came") };
    let http = Itch::default();
    assert_eq!(waiting.key(&http, &code).unwrap(), KEY);
    // What is handed in with the code is what the address was made of (RFC 7636, 4.2).
    let asked = http.asked.lock().unwrap()[0].clone();
    let (to, form) = asked.split_once(' ').unwrap();
    let form = format!("?{form}");
    assert_eq!(to, "https://api.itch.io/oauth/token");
    assert_eq!((part(&form, "grant_type"), part(&form, "redirect_uri")), ("authorization_code".into(), back));
    let challenge = crumpet_fetch::b64::decode(
        &format!("{}=", part(&address, "code_challenge")).replace('-', "+").replace('_', "/"),
    );
    let verifier = part(&form, "code_verifier");
    assert!((43..=128).contains(&verifier.len()));
    assert_eq!(challenge.unwrap(), Sha256::digest(verifier.as_bytes()).to_vec());
    assert!(waiting.key(&http, "wrong").unwrap_err().to_string().contains("didn't take that code"));
}

#[test]
fn saying_no_on_itchs_page_ends_the_waiting() {
    let waiting = InBrowser::start("app-1", "Signed in.", "Not signed in.").unwrap();
    let address = waiting.address();
    let back = part(&address, "redirect_uri");
    let answer = open(&format!("{back}?error=access_denied&state={}", part(&address, "state")));
    assert!(answer.contains("Not signed in."), "{answer}");
    assert_eq!(soon(|| waiting.take()), Some(Came::Refused));
}

#[test]
fn a_tv_is_signed_in_from_a_phone_that_pastes_the_code() {
    let words = PhoneWords {
        what: "Paste the code".into(),
        link: "Open itch.io".into(),
        send: "Send".into(),
        done: "Sent.".into(),
        not_it: "That is not it.".into(),
    };
    let here = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let tv = OnPhone::start_on(here, "app-1", words.clone()).unwrap();
    let page = open(tv.address());
    assert_eq!(part(&tv.sign_in_address(), "redirect_uri"), "urn:ietf:wg:oauth:2.0:oob");
    assert!(page.contains(&tv.sign_in_address().replace('&', "&amp;")), "{page}");
    assert!(page.contains(r#"<label for="text">Paste the code</label>"#), "{page}");
    assert!(page.contains(">Open itch.io</a>") && !page.contains(&tv.asking.verifier), "{page}");
    let (host, path) = tv.address().strip_prefix("http://").unwrap().split_once('/').unwrap();
    let send = |typed: &str| {
        let body = format!("text={}", url_encode(typed));
        let mut stream = TcpStream::connect(host).unwrap();
        write!(stream, "POST /{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    // A wrong one is not said to be sent, and has the box again for the right one.
    let wrong = send("I pasted the wrong thing");
    assert!(
        wrong.contains("That is not it.") && wrong.contains(r#"name="text""#) && !wrong.contains("Sent."),
        "{wrong}"
    );
    assert!(send(" right-code \n").contains("Sent."));
    let code = soon(|| tv.take()).unwrap();
    assert!(!tv.ran_out());
    // Out of time, it says so, as the sign-in in a browser does.
    let late = OnPhone::start_for(Duration::ZERO, here, "app-1", words).unwrap();
    assert!(soon(|| late.ran_out().then_some(())).is_some());
    let late = InBrowser::start_for(Duration::ZERO, "app-1", "", "").unwrap();
    assert!(soon(|| late.ran_out().then_some(())).is_some());
    assert_eq!((code.as_str(), tv.key(&Itch::default(), &code).unwrap().as_str()), ("right-code", KEY));
}

#[test]
fn what_is_owned_is_read_page_after_page() {
    let http = Itch::default();
    let account = account(&http, KEY, &|| true).unwrap();
    assert_eq!(account.name, "AdaL.");
    let owned: Vec<_> = account.owned.iter().map(|game| (game.key.as_str(), game.download_key)).collect();
    assert_eq!(owned, [("ada-l/brushes", 92), ("tarn/glasswing", 91)]);
    let game = &account.owned[1];
    assert_eq!((game.id, game.title.as_str(), game.maker.as_str()), (7, "Glasswing", "Tarn"));
    assert_eq!((game.released.as_str(), game.cover.as_str()), ("2019-03-04", "https://img.example.net/g.png"));
    assert_eq!(game.systems, ItchSystems { windows: true, linux: true, ..Default::default() });
    assert!(game.is_game() && !account.owned[0].is_game());
    assert_eq!(account.owned[0].cover, "", "a picture is fetched over https or not at all");
    // Half a list is none.
    assert!(matches!(super::account(&http, KEY, &|| false), Err(Error::Cancelled)));
    let told = super::account(&http, "a-key-taken-back", &|| true).unwrap_err().to_string();
    assert!(told.contains("Sign in to itch.io first"), "{told}");
    // A key that would write a header of its own is shown to nobody.
    let before = http.asked.lock().unwrap().len();
    assert!(super::name(&http, "made-up\r\nHost: x").is_err());
    assert_eq!(http.asked.lock().unwrap().len(), before);
}

#[test]
fn a_games_files_are_what_can_be_installed_with_their_versions() {
    let files = Files::new(Arc::new(Itch::default()), KEY.into());
    let found = files.files(7, Some(91)).unwrap();
    let said: Vec<_> = found.iter().map(|f| (f.id, f.file.as_str(), f.version.as_str(), f.demo)).collect();
    assert_eq!(
        said,
        [
            (81, "glasswing-win.zip", "1.4.2 (2021-05-06)", false),
            (82, "glasswing-linux.zip", "build 12", false),
            (83, "glasswing-demo.apk", "2020-01-02", true),
        ]
    );
    let systems: Vec<Vec<Os>> = found.iter().map(|file| file.systems.list()).collect();
    assert_eq!(systems, [vec![Os::Windows], vec![Os::Linux], vec![Os::Android]]);
    assert_eq!((found[0].size, found[0].published.as_str()), (5_000_000, "2021-05-06"));
    // A game that costs nothing needs no proof of buying, and an empty list is written `{}`.
    assert!(files.files(8, None).unwrap().is_empty());
    assert!(format!("{:?}", files.files(9, None).unwrap_err()).contains("invalid game"));
    assert!(files.files(10, None).unwrap_err().to_string().contains("Sign in to itch.io first"));
}

#[test]
fn a_files_address_is_asked_of_itch_alone_and_is_https() {
    let http = Itch::default();
    let file = |upload, download_key| ItchDownload { game: 7, upload, download_key, os: Os::Linux };
    let address = file_address(&http, KEY, &file(81, 91)).unwrap();
    assert_eq!(address, "https://files.example.net/glasswing.zip?good=1");
    assert!(file_address(&http, KEY, &file(82, 0)).is_err(), "plain http is not taken");
    let told = file_address(&http, KEY, &file(83, 0)).unwrap_err().to_string();
    assert!(told.contains("doesn't give this file"), "{told}");
}

#[test]
fn signing_out_has_itch_forget_the_key() {
    let http = Itch::default();
    sign_out(&http, "app-1", KEY).unwrap();
    let asked = http.asked.lock().unwrap().clone();
    assert_eq!(asked, [format!("https://api.itch.io/oauth/revoke token={KEY}&client_id=app-1")]);
    assert!(sign_out(&http, "app-1", "offline-key").is_err(), "itch.io was not told, which is not said to be done");
}

#[test]
fn a_later_page_that_fails_is_not_the_end_of_what_is_owned() {
    struct Half(Itch);
    impl Http for Half {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url)
        }
        fn download(&self, u: &str, d: &Path, p: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.0.download(u, d, p)
        }
        fn get_signed(&self, url: &str, by: &str) -> Result<String> {
            match url.contains("page=2&") {
                true => Err(Error::Network(url.into())),
                false => self.0.get_signed(url, by),
            }
        }
    }
    assert!(super::account(&Half(Itch::default()), KEY, &|| true).is_err());
}

#[test]
fn the_way_back_from_the_browser_is_this_devices_alone_and_ends_with_the_sign_in() {
    let waiting = InBrowser::start("app-1", "a", "b").unwrap();
    let back = part(&waiting.address(), "redirect_uri");
    let port: u16 = back.rsplit_once(':').unwrap().1.split('/').next().unwrap().parse().unwrap();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    // Another of this machine's own addresses (all of 127.0.0.0/8 are, on Linux).
    #[cfg(target_os = "linux")]
    assert!(TcpStream::connect(("127.0.0.2", port)).is_err());
    drop(waiting);
    assert!(soon(|| TcpStream::connect(("127.0.0.1", port)).is_err().then_some(())).is_some(), "still open");
}

#[test]
fn an_error_does_not_say_what_was_bought() {
    struct Down;
    impl Http for Down {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url}")
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            panic!("{url}")
        }
        fn get_signed(&self, url: &str, _: &str) -> Result<String> {
            Err(Error::Status { code: 503, url: url.into() })
        }
        fn signed_leads_to(&self, url: &str, _: &str) -> Result<String> {
            Err(Error::Parse(format!("{url} leads nowhere")))
        }
    }
    let file = ItchDownload { game: 7, upload: 81, download_key: 9127, os: Os::Linux };
    let asked = Files::new(Arc::new(Down), KEY.into()).files(7, Some(9127)).unwrap_err();
    for error in [asked, file_address(&Down, KEY, &file).unwrap_err()] {
        let said = format!("{error:?} {:?}", error.told("Glasswing"));
        assert!(said.contains("api.itch.io") && !said.contains("9127"), "{said}");
    }
}
