use super::*;
use crate::secrets::{FileVault, Place, Vault};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Something done once, in the middle of something else.
type Work = Box<dyn FnOnce() + Send>;

/// What a made-up network says at an address.
#[derive(Clone)]
enum Says {
    This(String),
    Code(u16),
    /// Plain http on the internet, which is not asked.
    Plain,
    Off,
}

fn says(answer: Value) -> Says {
    Says::This(answer.to_string())
}

/// What was asked: how, where, as whom and with what.
#[derive(Clone, Debug)]
struct Asked {
    how: &'static str,
    url: String,
    signed: String,
    body: String,
}

/// The servers there are, by how each address begins. What is not in it is off.
#[derive(Default)]
struct Web {
    says: Mutex<Vec<(String, Says)>>,
    asked: Mutex<Vec<Asked>>,
    /// Done once, when an address with this in it is asked.
    meanwhile: Mutex<Option<(&'static str, Work)>>,
}

impl Web {
    fn with(all: Vec<(&str, Says)>) -> Web {
        let web = Web::default();
        all.into_iter().for_each(|(url, answer)| web.now(url, answer));
        web
    }

    /// From now on this is the answer there.
    fn now(&self, url: &str, answer: Says) {
        self.says.lock().unwrap().insert(0, (url.to_string(), answer));
    }

    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn urls(&self) -> Vec<String> {
        self.asked().into_iter().map(|asked| asked.url).collect()
    }

    /// Errors as the real connection makes them (`NetHttp`): with the whole address, and a
    /// missing page told in one way by `get_private` and in another by the rest.
    fn answer(&self, how: &'static str, url: &str, signed: &str, body: &str) -> Result<String> {
        let asked = Asked { how, url: url.into(), signed: signed.into(), body: body.into() };
        self.asked.lock().unwrap().push(asked);
        let mut meanwhile = self.meanwhile.lock().unwrap();
        let now = meanwhile.take_if(|(part, _)| url.contains(*part));
        drop(meanwhile);
        if let Some((_, work)) = now {
            work();
        }
        let says = self.says.lock().unwrap();
        match says.iter().find(|(start, _)| url.starts_with(start)).map(|(_, answer)| answer.clone()) {
            Some(Says::This(text)) => Ok(text),
            Some(Says::Code(404)) if how == "GET" => Err(Error::NotFound(format!("Nothing was found at {url}"))),
            Some(Says::Code(code)) => Err(Error::Status { code, url: url.into() }),
            Some(Says::Plain) => Err(Error::PlainHttp { url: url.into(), host: "films.example.org".into() }),
            Some(Says::Off) | None => Err(Error::Network(format!("{url} {signed} {body}: no connection"))),
        }
    }
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url} is one person's, and would be kept in the cache")
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.answer("GET", url, "", "")
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.answer("GET signed", url, authorization, "")
    }
    fn get_with_key(&self, url: &str, header: &str, key: &str) -> Result<String> {
        assert_eq!(header, "X-Plex-Token");
        self.answer("GET with a key", url, key, "")
    }
    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        self.answer("POST signed", url, authorization, body)
    }
    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        self.answer("POST", url, "", body)
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// A folder of its own for each test, gone after it: the sign-ins' private file in it, and
/// the lists.
struct Home(PathBuf);

impl Home {
    fn new() -> Home {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("crumpet-media-server-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("shelves")).unwrap();
        Home(folder)
    }
    fn secrets(&self) -> PathBuf {
        self.0.join("secrets.json")
    }
    fn shelves(&self) -> PathBuf {
        self.0.join("shelves")
    }
    fn keeper(&self) -> Keeper {
        Keeper::new(Arc::new(FileVault::new(self.secrets())))
    }
    /// Everything that is written on this device.
    fn written(&self) -> String {
        let mut files = vec![self.secrets()];
        files.extend(std::fs::read_dir(self.shelves()).unwrap().flatten().map(|entry| entry.path()));
        files.iter().filter_map(|file| std::fs::read_to_string(file).ok()).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A keyring in memory, which can be locked.
#[derive(Default)]
struct Keyring {
    kept: Mutex<Option<String>>,
    locked: Mutex<bool>,
    /// Done once, in the middle of the next look.
    during_a_look: Mutex<Option<Work>>,
}

impl Vault for Keyring {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, _: &str) -> Result<Option<String>> {
        if *self.locked.lock().unwrap() {
            return Err(Error::Unsupported("locked".into()));
        }
        let meanwhile = self.during_a_look.lock().unwrap().take();
        meanwhile.into_iter().for_each(|work| work());
        Ok(self.kept.lock().unwrap().clone())
    }
    fn set(&self, _: &str, value: &str) -> Result<()> {
        *self.kept.lock().unwrap() = Some(value.to_string());
        Ok(())
    }
    fn forget(&self, _: &str) -> Result<()> {
        *self.kept.lock().unwrap() = None;
        Ok(())
    }
}

const NAS: &str = "http://192.168.1.10:8096";

fn found(software: Software) -> Found {
    let by_code = software == Software::Jellyfin;
    Found { software, id: "abc123".into(), name: "Keller".into(), address: NAS.into(), by_code, by_key: false }
}

fn server(software: Software, id: &str, token: &str) -> Server {
    Server {
        software,
        id: id.into(),
        name: "Keller".into(),
        address: NAS.into(),
        user: "u1".into(),
        who: "Ada".into(),
        token: token.into(),
        device: "d1".into(),
    }
}

/// [As Jellyfin 12.4.0 answers a sign-in, shortened.]
fn let_in(token: &str) -> Says {
    says(json!({ "User": { "Name": "Ada", "Id": "u1" }, "AccessToken": token, "ServerId": "abc123" }))
}

/// What a server says of itself to anybody.
fn public(id: &str) -> Says {
    says(json!({ "Id": id, "ServerName": "Keller", "ProductName": "Jellyfin Server" }))
}

fn films(names: &[&str]) -> Says {
    let film = |(n, name): (usize, &&str)| json!({ "Name": name, "Id": format!("a{n}"), "Type": "Movie" });
    says(json!({ "Items": names.iter().enumerate().map(film).collect::<Vec<_>>() }))
}

fn device_of(signed: &str) -> String {
    signed.split("DeviceId=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
}

/// All that a client could show, or write in a log, of an error.
fn told(e: &Error) -> String {
    format!("{e} {e:?} {:?}", e.told("Keller"))
}

/// (A code has no `Debug`, so that it cannot be printed: `unwrap` does not take it.)
fn code(made: Result<Code>) -> Code {
    made.unwrap_or_else(|e| panic!("{e}"))
}

fn refused<T>(made: Result<T>) -> Error {
    made.err().expect("this is to be refused")
}

fn keep_all(keeper: &Keeper, all: &[&Server]) {
    all.iter().for_each(|server| keep(keeper, server).unwrap());
}

// ---- Addresses

#[test]
fn a_typed_address_becomes_the_ones_that_are_asked() {
    for (typed, asked) in [
        ("192.168.1.10", &["http://192.168.1.10:8096", "http://192.168.1.10", "https://192.168.1.10"][..]),
        ("nas", &["http://nas:8096", "http://nas", "https://nas"]),
        ("nas.local", &["http://nas.local:8096", "http://nas.local", "https://nas.local"]),
        ("  nas:8096/ ", &["http://nas:8096", "https://nas:8096"]),
        ("nas/jellyfin/", &["http://nas/jellyfin", "https://nas/jellyfin"]),
        ("[fd12::1]:8096", &["http://[fd12::1]:8096", "https://[fd12::1]:8096"]),
        // As it was typed, where it says how.
        ("http://nas:8096/", &["http://nas:8096"]),
        ("https://films.example.org/jellyfin//", &["https://films.example.org/jellyfin"]),
        // As a browser shows it, with a page of the server's open.
        ("http://nas:8096/web/#/home?tab=1", &["http://nas:8096"]),
        ("http://nas:8096/web/index.html#!/home", &["http://nas:8096"]),
        ("https://films.example.org/jellyfin/web", &["https://films.example.org/jellyfin"]),
    ] {
        assert_eq!(addresses(typed, PORTS), asked, "{typed}");
    }
}

/// A password goes to what is asked: on the internet never without encryption.
#[test]
fn outside_the_home_only_https_is_tried() {
    for (typed, asked) in [
        ("films.example.org", &["https://films.example.org", "https://films.example.org:8920"][..]),
        ("films.example.org:8096", &["https://films.example.org:8096"]),
        ("films.example.org/emby", &["https://films.example.org/emby"]),
        ("8.8.8.8", &["https://8.8.8.8", "https://8.8.8.8:8920"]),
        ("192.168.1.10.example.org:80", &["https://192.168.1.10.example.org:80"]),
    ] {
        assert_eq!(addresses(typed, PORTS), asked, "{typed}");
    }
}

#[test]
fn what_is_no_address_is_not_asked_and_the_person_is_told_what_to_type() {
    let web = Web::default();
    let long = "a".repeat(301);
    for typed in ["", "  ", "/", "my server", "ada:hunter2@nas", "file:///etc/passwd", "ftp://nas", "nas\"x", &long] {
        assert!(addresses(typed, PORTS).is_empty(), "{typed}");
        let e = refused(look(&web, typed));
        assert!(told(&e).contains("192.168.1.10:8096"), "{e}");
        assert!(!told(&e).contains("hunter2"));
    }
    assert!(web.urls().is_empty());
}

#[test]
fn a_server_is_known_by_what_it_answers() {
    let info = |id: &str, product: &str| {
        let mut said = json!({ "ServerName": " Keller ", "Id": id, "Version": "1" });
        if !product.is_empty() {
            said["ProductName"] = product.into();
        }
        says(said)
    };
    let web = Web::with(vec![
        ("http://nas:8096/System/Info/Public", info("abc123", "Jellyfin Server")),
        ("http://nas:8096/QuickConnect/Enabled", Says::This("true\n".into())),
    ]);
    let jellyfin = Found { address: "http://nas:8096".into(), ..found(Software::Jellyfin) };
    assert_eq!(look(&web, "nas").unwrap(), jellyfin);
    assert!(web.asked().iter().all(|asked| asked.how == "GET"), "nobody is signed in yet");
    // One where codes are switched off, or not known.
    for not in [Says::This("false".into()), Says::Code(404), Says::This("<html>true</html>".into())] {
        web.now("http://nas:8096/QuickConnect/Enabled", not);
        assert_eq!(look(&web, "nas").unwrap(), Found { by_code: false, ..jellyfin.clone() });
    }
    web.now("http://nas:8096/QuickConnect/Enabled", Says::This("true".into()));
    // Emby does not say what it is, and has no codes.
    web.now("http://nas:8096/System/Info/Public", info("abc123", ""));
    assert_eq!(look(&web, "nas").unwrap(), Found { address: "http://nas:8096".into(), ..found(Software::Emby) });
    // Something else at the first address does not hide the server at the next.
    web.now("http://nas/System/Info/Public", info("abc123", "Jellyfin Server"));
    for other in [Says::This("<html>".into()), info("", "Jellyfin Server"), info("../x", ""), Says::Code(404)] {
        web.now("http://nas:8096/System/Info/Public", other);
        assert_eq!(look(&web, "nas").unwrap().address, "http://nas");
    }
    // One without a name is called what it is.
    web.now("http://nas/System/Info/Public", says(json!({ "Id": "abc123" })));
    assert_eq!(look(&web, "nas").unwrap().name, "Emby");
    web.now("http://nas/System/Info/Public", Says::Off);
    assert!(refused(look(&web, "nas")).to_string().contains("No Jellyfin or Emby server answered"));
}

#[test]
fn plain_http_on_the_internet_is_told_as_that_and_not_as_nothing_there() {
    let web = Web::with(vec![("http://films.example.org", Says::Plain)]);
    assert!(matches!(refused(look(&web, "http://films.example.org")), Error::PlainHttp { .. }));
}

// ---- Quick Connect

const SECRET: &str = "qc+s3cret/1";

fn with_a_code() -> Web {
    Web::with(vec![
        (&format!("{NAS}/QuickConnect/Initiate"), says(json!({ "Secret": SECRET, "Code": "482913" }))),
        (&format!("{NAS}/QuickConnect/Connect"), says(json!({ "Authenticated": false, "Secret": SECRET }))),
        (&format!("{NAS}/Users/AuthenticateWithQuickConnect"), let_in("t0ken1")),
    ])
}

#[test]
fn quick_connect_waits_for_the_person_and_then_keeps_the_sign_in() {
    let (web, home) = (with_a_code(), Home::new());
    let keeper = home.keeper();
    let code = code(start(&web, &found(Software::Jellyfin)));
    assert_eq!(
        (code.user_code.as_str(), code.page.as_str()),
        ("482913", "http://192.168.1.10:8096/web/#/quickconnect")
    );
    assert!(code.interval > 0 && code.expires_in >= 60);
    let device = device_of(&web.asked()[0].signed);

    assert_eq!(poll(&web, &keeper, &code).unwrap(), Poll::Pending);
    let asked = web.asked();
    assert_eq!(asked.len(), 1, "nothing is asked for before the person said yes: {asked:?}");
    assert!(asked[0].url.ends_with("/QuickConnect/Connect?secret=qc%2Bs3cret%2F1"), "{asked:?}");
    assert!(servers(&keeper).is_empty() && !home.secrets().exists());

    web.now(&format!("{NAS}/QuickConnect/Connect"), says(json!({ "Authenticated": true })));
    let signed_in = Server { device: device.clone(), ..server(Software::Jellyfin, "abc123", "t0ken1") };
    assert_eq!(poll(&web, &keeper, &code).unwrap(), Poll::Done(vec![signed_in.clone()]));
    assert_eq!(servers(&keeper), [signed_in]);
    let last = web.asked().pop().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&last.body).unwrap(), json!({ "Secret": SECRET }));
    assert_eq!(device_of(&last.signed), device, "the key goes with the device the code was made for");
}

/// The server drops a code after ten minutes and answers "not found" from then on. The
/// person is told, rather than left waiting.
#[test]
fn a_code_that_is_no_longer_known_has_expired() {
    let (web, home) = (with_a_code(), Home::new());
    let jellyfins = code(start(&web, &found(Software::Jellyfin)));
    web.now(&format!("{NAS}/QuickConnect/Connect"), Says::Code(404));
    assert_eq!(poll(&web, &home.keeper(), &jellyfins).unwrap(), Poll::Expired);
    let web = at_plex();
    let plexs = code(start_plex(&web));
    web.now("https://plex.tv/api/v2/pins/77?", Says::Code(404));
    assert_eq!(poll(&web, &home.keeper(), &plexs).unwrap(), Poll::Expired);
    assert!(!home.secrets().exists());
}

#[test]
fn what_passes_by_itself_does_not_end_the_waiting_and_a_refusal_does() {
    let (web, home) = (with_a_code(), Home::new());
    let keeper = home.keeper();
    let jellyfins = code(start(&web, &found(Software::Jellyfin)));
    let plex = at_plex();
    let plexs = code(start_plex(&plex));
    for (web, code, at) in [
        (&web, &jellyfins, format!("{NAS}/QuickConnect/Connect")),
        (&plex, &plexs, "https://plex.tv/api/v2/pins/77?".to_string()),
    ] {
        for passing in [Says::Off, Says::Code(429), Says::Code(503)] {
            web.now(&at, passing);
            assert_eq!(poll(web, &keeper, code).unwrap(), Poll::Pending);
        }
        for refusal in [Says::Code(401), Says::Code(403), Says::This("<html>".into())] {
            web.now(&at, refusal);
            refused(poll(web, &keeper, code));
        }
    }
    // Approved, and the connection gone just then: the next time it goes through.
    web.now(&format!("{NAS}/QuickConnect/Connect"), says(json!({ "Authenticated": true })));
    web.now(&format!("{NAS}/Users/AuthenticateWithQuickConnect"), Says::Off);
    assert_eq!(poll(&web, &keeper, &jellyfins).unwrap(), Poll::Pending);
    web.now(&format!("{NAS}/Users/AuthenticateWithQuickConnect"), let_in("t0ken1"));
    assert!(matches!(poll(&web, &keeper, &jellyfins).unwrap(), Poll::Done(_)));
}

/// What the server says is shown to the person, and goes into addresses and headers.
#[test]
fn an_answer_that_is_not_a_sign_in_is_none() {
    let (web, home) = (with_a_code(), Home::new());
    for (secret, code) in
        [("", "482913"), (SECRET, ""), (SECRET, "48 29"), (SECRET, "<b>1</b>"), (SECRET, &"1".repeat(21))]
    {
        web.now(&format!("{NAS}/QuickConnect/Initiate"), says(json!({ "Secret": secret, "Code": code })));
        assert!(start(&web, &found(Software::Jellyfin)).is_err(), "{code}");
    }
    for pin in [json!({ "id": 0, "code": "ABCD" }), json!({ "id": 77, "code": "A&B" }), json!({ "id": 77 })] {
        web.now("https://plex.tv/api/v2/pins", says(pin.clone()));
        assert!(start_plex(&web).is_err(), "{pin}");
    }
    for odd in [
        json!({}),
        json!({ "AccessToken": "", "User": { "Id": "u1" } }),
        json!({ "AccessToken": "a\"b", "User": { "Id": "u1" } }),
        json!({ "AccessToken": "t0ken1", "User": { "Id": "../u" } }),
        json!({ "AccessToken": "t0ken1", "User": { "Id": "" } }),
    ] {
        web.now(&format!("{NAS}/Users/AuthenticateByName"), says(odd.clone()));
        let answer = with_password(&web, &home.keeper(), &found(Software::Emby), "ada", "hunter2");
        assert!(answer.is_err(), "{odd}");
    }
    assert!(!home.secrets().exists());
}

// ---- A name and a password

const PASSWORD: &str = " hunter2 \"ä\\ ";

#[test]
fn a_name_and_a_password_sign_in_to_jellyfin_and_emby() {
    for (software, scheme) in [(Software::Jellyfin, "MediaBrowser "), (Software::Emby, "Emby ")] {
        let web = Web::with(vec![(&format!("{NAS}/Users/AuthenticateByName"), let_in("t0ken1"))]);
        let home = Home::new();
        let keeper = home.keeper();
        let signed_in = with_password(&web, &keeper, &found(software), " ada ", PASSWORD).unwrap();
        let asked = web.asked().remove(0);
        assert!(asked.signed.starts_with(scheme) && !asked.signed.contains("Token"), "{asked:?}");
        // The password as it was typed: a space at its end is part of it.
        assert_eq!(serde_json::from_str::<Value>(&asked.body).unwrap(), json!({ "Username": "ada", "Pw": PASSWORD }));
        let device = device_of(&asked.signed);
        assert_eq!(signed_in, Server { device, ..server(software, "abc123", "t0ken1") });
        assert_eq!(servers(&keeper), [signed_in]);
    }
}

#[test]
fn a_wrong_password_is_told_as_that_and_leaves_the_sign_in_there_was() {
    let (web, home) = (Web::default(), Home::new());
    let keeper = home.keeper();
    let before = server(Software::Jellyfin, "abc123", "t0ken0");
    keep_all(&keeper, &[&before]);
    for code in [400, 401, 403] {
        web.now(&format!("{NAS}/Users/AuthenticateByName"), Says::Code(code));
        let e = refused(with_password(&web, &keeper, &found(Software::Jellyfin), "ada", "wrong"));
        assert_eq!(e.to_string(), "Keller doesn't know this name and password.");
    }
    // A server that is off, or has a problem of its own, says nothing of the password.
    for not_that in [Says::Off, Says::Code(500), Says::Code(404)] {
        web.now(&format!("{NAS}/Users/AuthenticateByName"), not_that);
        let e = refused(with_password(&web, &keeper, &found(Software::Jellyfin), "ada", "right"));
        assert!(!e.to_string().contains("password"), "{e}");
    }
    assert_eq!(servers(&keeper), [before]);
}

#[test]
fn a_password_is_never_kept() {
    let (web, home) = (Web::default(), Home::new());
    let keeper = home.keeper();
    let at = format!("{NAS}/Users/AuthenticateByName");
    let sign_in = || with_password(&web, &keeper, &found(Software::Jellyfin), "ada", "hunter2");
    for refusal in
        [Says::Off, Says::Plain, Says::Code(401), Says::Code(404), Says::Code(500), Says::This("hunter2".into())]
    {
        web.now(&at, refusal);
        let e = told(&refused(sign_in()));
        assert!(!e.contains("hunter2"), "{e}");
    }
    // A server that repeats what it was sent.
    web.now(&at, says(json!({ "AccessToken": "t0ken1", "User": { "Id": "u1", "Name": "Ada", "Pw": "hunter2" } })));
    web.now(&format!("{NAS}/System/Info/Public"), public("abc123"));
    web.now(&format!("{NAS}/Users/u1/Items"), films(&["Laterne"]));
    let server = sign_in().unwrap();
    refresh(&web, &keeper, &home.shelves(), &server).unwrap();
    assert!(home.written().contains("t0ken1") && home.written().contains("Laterne"));
    assert!(!home.written().contains("hunter2") && !format!("{server:?}").contains("hunter2"));
    // It is in what is sent, and in no address, which servers write down.
    let asked = web.asked();
    let with_it: Vec<_> = asked.iter().filter(|asked| asked.body.contains("hunter2")).collect();
    assert!(with_it.len() == 7 && with_it.iter().all(|asked| asked.url == at), "{with_it:?}");
    assert!(!asked.iter().any(|asked| asked.url.contains("hunter2") || asked.signed.contains("hunter2")));
}

/// A server ends the older sign-in of a device when it signs in anew, and by a number that
/// is the same everywhere the servers could tell each other who somebody is.
#[test]
fn each_sign_in_has_a_device_id_of_its_own() {
    let web = with_a_code();
    web.now(&format!("{NAS}/Users/AuthenticateByName"), let_in("t0ken1"));
    web.now("https://plex.tv/api/v2/pins", says(json!({ "id": 77, "code": "WXYZ" })));
    let home = Home::new();
    for _ in 0..2 {
        with_password(&web, &home.keeper(), &found(Software::Jellyfin), "ada", "x").unwrap();
        code(start(&web, &found(Software::Jellyfin)));
        code(start_plex(&web));
    }
    let mut devices: Vec<String> = web
        .asked()
        .iter()
        .map(|asked| match asked.url.split("X-Plex-Client-Identifier=").nth(1) {
            Some(rest) => rest.split('&').next().unwrap().to_string(),
            None => device_of(&asked.signed),
        })
        .collect();
    assert!(devices.iter().all(|device| device.len() >= 8), "{devices:?}");
    devices.sort();
    devices.dedup();
    assert_eq!(devices.len(), 6);
}

// ---- Plex

const AT_HOME: &str = "https://192-168-1-20.x1.plex.direct:32400";
const OUTSIDE: &str = "https://203-0-113-5.x1.plex.direct:32400";
const RELAY: &str = "https://198-51-100-7.x1.plex.direct:8443";

fn at_plex() -> Web {
    Web::with(vec![
        ("https://plex.tv/api/v2/pins/77?", says(json!({ "id": 77, "code": "WXYZ", "authToken": null }))),
        ("https://plex.tv/api/v2/pins?", says(json!({ "id": 77, "code": "WXYZ", "expiresIn": 900 }))),
        ("https://plex.tv/api/v2/user?", says(json!({ "id": 5005, "username": "ada", "title": "Ada" }))),
    ])
}

fn approved(resources: Value) -> Web {
    let web = at_plex();
    web.now("https://plex.tv/api/v2/pins/77?", says(json!({ "id": 77, "code": "WXYZ", "authToken": "acc0unt" })));
    web.now("https://plex.tv/api/v2/resources?", says(resources));
    web
}

fn identity(id: &str) -> Says {
    says(json!({ "MediaContainer": { "size": 0, "machineIdentifier": id } }))
}

fn one_server(connections: Value) -> Value {
    json!([{ "name": "Keller", "clientIdentifier": "m1", "provides": "server", "accessToken": "own1",
             "connections": connections }])
}

/// Signed in at Plex, with this in the account.
fn plex_with(web: &Web, keeper: &Keeper) -> Result<Vec<Server>> {
    let code = code(start_plex(web));
    match poll(web, keeper, &code)? {
        Poll::Done(all) => Ok(all),
        other => panic!("{other:?}"),
    }
}

#[test]
fn plex_hands_out_a_code_for_its_own_page() {
    let web = at_plex();
    let made = code(start_plex(&web));
    assert_eq!((made.user_code.as_str(), made.page.as_str()), ("WXYZ", "https://plex.tv/link"));
    assert_eq!(made.page_with_code, "https://www.plex.tv/link/?pin=WXYZ");
    assert_eq!(made.expires_in, 900);
    // (A code of Plex's other kind is too long to type.)
    assert!(web.urls()[0].contains("strong=false"));
    // However long it says, or if it does not.
    for (says_, taken) in [(0, 60), (u64::MAX, 3600)] {
        web.now("https://plex.tv/api/v2/pins?", says(json!({ "id": 77, "code": "WXYZ", "expiresIn": says_ })));
        assert_eq!(code(start_plex(&web)).expires_in, taken);
    }
}

#[test]
fn a_plex_code_is_waited_for_and_then_every_server_of_the_account_is_kept() {
    let (web, home) = (at_plex(), Home::new());
    let keeper = home.keeper();
    let code = code(start_plex(&web));
    for not_yet in [json!({ "id": 77, "authToken": null }), json!({ "id": 77, "authToken": "" }), json!({ "id": 77 })] {
        web.now("https://plex.tv/api/v2/pins/77?", says(not_yet));
        assert_eq!(poll(&web, &keeper, &code).unwrap(), Poll::Pending);
    }
    assert!(servers(&keeper).is_empty() && !home.secrets().exists());
    web.now("https://plex.tv/api/v2/pins/77?", says(json!({ "id": 77, "authToken": "acc0unt" })));
    let at = |uri: &str| json!([{ "uri": uri, "local": true, "relay": false }]);
    web.now(
        "https://plex.tv/api/v2/resources?",
        says(json!([
            { "name": "TV", "clientIdentifier": "app1", "provides": "client,player", "connections": at("https://tv.example") },
            { "name": "Keller", "clientIdentifier": "m1", "provides": "server", "accessToken": "own1",
              "connections": at(AT_HOME) },
            // Entries that cannot be read, or would not be safe in the name of a file.
            { "name": 7 }, "odd",
            { "name": "x", "clientIdentifier": "../m", "provides": "server", "connections": at("https://x.example") },
            { "name": "Dach", "clientIdentifier": "m2", "provides": "client,server", "owned": true,
              "connections": at(OUTSIDE) },
            // A friend's, without a key of its own: the account's is not for it.
            { "name": "Bea", "clientIdentifier": "m3", "provides": "server", "owned": false, "connections": at(RELAY) },
        ])),
    );
    let Poll::Done(all) = poll(&web, &keeper, &code).unwrap() else { panic!("approved") };
    let said: Vec<_> =
        all.iter().map(|one| [&one.id, &one.name, &one.address, &one.token].map(String::as_str)).collect();
    // The key for that server alone, where Plex gives one: the account's opens them all.
    assert_eq!(said, [["m1", "Keller", AT_HOME, "own1"], ["m2", "Dach", OUTSIDE, "acc0unt"]]);
    assert!(all
        .iter()
        .all(|one| (one.software, one.user.as_str(), one.who.as_str()) == (Software::Plex, "5005", "Ada")));
    assert_eq!(servers(&keeper), all);
    // The same device throughout: the key goes with it.
    assert!(web.urls().iter().all(|url| url.contains("/identity") || url.contains(&all[0].device)));
}

#[test]
fn a_plex_server_is_asked_at_home_first_then_from_outside_and_never_through_a_relay() {
    // (In the order Plex may give them: the best last.)
    let connections = json!([
        { "uri": RELAY, "local": false, "relay": true },
        { "uri": "http://203.0.113.5:32400", "local": false, "relay": false },
        { "uri": OUTSIDE, "local": false, "relay": false },
        { "uri": format!("{AT_HOME}/"), "local": true, "relay": false },
    ]);
    let chosen = |on: &[&str]| {
        let (web, home) = (approved(one_server(connections.clone())), Home::new());
        on.iter().for_each(|address| web.now(&format!("{address}/identity"), identity("m1")));
        let address = plex_with(&web, &home.keeper()).unwrap().remove(0).address;
        let tried: Vec<String> = web.urls().into_iter().filter(|url| url.ends_with("/identity")).collect();
        assert!(!tried.iter().any(|url| url.starts_with(RELAY) || url.starts_with("http://")), "{tried:?}");
        address
    };
    assert_eq!(chosen(&[RELAY, "http://203.0.113.5:32400", OUTSIDE, AT_HOME]), AT_HOME);
    assert_eq!(chosen(&[RELAY, "http://203.0.113.5:32400", OUTSIDE]), OUTSIDE);
    // One that is off now is kept all the same, and looked for again later.
    assert_eq!(chosen(&[RELAY, "http://203.0.113.5:32400"]), AT_HOME);
    // In the home itself, http is what there may be.
    let web = approved(one_server(json!([{ "uri": "http://192.168.1.20:32400", "local": true }])));
    web.now("http://192.168.1.20:32400/identity", identity("m1"));
    assert_eq!(plex_with(&web, &Home::new().keeper()).unwrap()[0].address, "http://192.168.1.20:32400");
}

/// (Plex writes an empty key for a server that has none of its own.)
#[test]
fn an_empty_key_is_none() {
    let with = |owned: bool| {
        let server = json!([{ "name": "Attic", "clientIdentifier": "m1", "provides": "server", "owned": owned,
            "accessToken": "", "connections": [{ "uri": AT_HOME, "local": true }] }]);
        let (web, home) = (approved(server), Home::new());
        web.now(&format!("{AT_HOME}/identity"), identity("m1"));
        plex_with(&web, &home.keeper()).map(|all| all[0].token.clone())
    };
    assert_eq!(with(true).unwrap(), "acc0unt", "the account's own server takes the account's key");
    assert!(with(false).is_err(), "somebody else's is not shown it");
}

/// On another network the server's address at home may be somebody else's.
#[test]
fn another_machine_at_a_plex_servers_address_is_passed_over_and_never_sees_the_key() {
    let connections = json!([{ "uri": AT_HOME, "local": true }, { "uri": OUTSIDE, "local": false }]);
    let (web, home) = (approved(one_server(connections)), Home::new());
    web.now(AT_HOME, identity("m9"));
    web.now(&format!("{OUTSIDE}/identity"), identity("m1"));
    assert_eq!(plex_with(&web, &home.keeper()).unwrap()[0].address, OUTSIDE);
    let asked = web.asked();
    let there: Vec<_> = asked.iter().filter(|asked| !asked.url.starts_with("https://plex.tv/")).collect();
    assert_eq!(there.len(), 2);
    for asked in there {
        assert!(!format!("{asked:?}").contains("own1") && !format!("{asked:?}").contains("acc0unt"), "{asked:?}");
    }
}

/// "Signed in" is only said where something was kept.
#[test]
fn a_plex_account_with_no_server_to_ask_is_not_signed_in_to() {
    let relayed = one_server(json!([{ "uri": RELAY, "local": false, "relay": true }]));
    let player = json!([{ "name": "TV", "clientIdentifier": "app1", "provides": "player" }]);
    for resources in [json!([]), player, one_server(json!([])), relayed] {
        let (web, home) = (approved(resources.clone()), Home::new());
        let answer = plex_with(&web, &home.keeper());
        assert!(matches!(answer, Err(Error::Told(_))), "{resources}: {answer:?}");
        assert!(!home.secrets().exists());
    }
}

// ---- Where the sign-ins are kept

#[test]
fn two_servers_are_kept_side_by_side_and_a_new_sign_in_takes_the_place_of_the_old_one() {
    let home = Home::new();
    let keeper = home.keeper();
    let (cellar, attic) =
        (server(Software::Jellyfin, "abc123", "t0ken1"), server(Software::Jellyfin, "def456", "t0ken2"));
    // (The same number at another kind of server is another server.)
    let emby = server(Software::Emby, "abc123", "t0ken3");
    keep_all(&keeper, &[&cellar, &attic, &emby]);
    assert_eq!(servers(&keeper), [cellar, attic.clone(), emby.clone()]);
    // Signed in again as somebody else, at another address: known by its number.
    let web = Web::with(vec![("https://films.example.org/Users/AuthenticateByName", let_in("t0ken4"))]);
    let moved = Found { address: "https://films.example.org".into(), ..found(Software::Jellyfin) };
    let anew = with_password(&web, &keeper, &moved, "ada", "x").unwrap();
    assert_eq!(servers(&home.keeper()), [attic, emby, anew], "and so after a restart");
    assert!(!home.written().contains("t0ken1"), "nothing of the old one is left");
}

#[cfg(unix)]
#[test]
fn only_the_person_can_read_the_file_the_sign_ins_are_in() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let one = server(Software::Jellyfin, "abc123", "t0ken1");
    keep_all(&home.keeper(), &[&one]);
    let web = Web::with(vec![
        (&format!("{NAS}/System/Info/Public"), public("abc123")),
        (&format!("{NAS}/Users/u1/Items"), films(&["Laterne"])),
    ]);
    refresh(&web, &home.keeper(), &home.shelves(), &one).unwrap();
    let list = std::fs::read_dir(home.shelves()).unwrap().next().unwrap().unwrap().path();
    assert!(!std::fs::read_to_string(&list).unwrap().contains("t0ken1"), "the key is with the sign-ins alone");
    for file in [home.secrets(), list] {
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{}", file.display());
    }
}

/// Taken for an empty one, the next sign-in would be written over all the others.
#[test]
fn a_keyring_that_does_not_answer_loses_no_sign_in() {
    let (keyring, home) = (Arc::new(Keyring::default()), Home::new());
    let keeper = Keeper::new(keyring.clone());
    let (cellar, attic) = (server(Software::Jellyfin, "abc123", "t0ken1"), server(Software::Emby, "def456", "t0ken2"));
    keep_all(&keeper, &[&cellar]);
    *keyring.locked.lock().unwrap() = true;
    assert!(keep(&keeper, &attic).is_err());
    let web = Web::with(vec![(NAS, says(json!({})))]);
    assert!(sign_out(&web, &keeper, &home.shelves(), &cellar).is_err(), "not said to be done");
    assert!(web.urls().is_empty(), "the server does not end what this device still has");
    *keyring.locked.lock().unwrap() = false;
    assert_eq!(servers(&keeper), [cellar]);
}

// ---- Signing out

/// Two servers, signed in to and read.
fn two_read(home: &Home) -> (Web, Server, Server) {
    let (cellar, attic) = (
        server(Software::Jellyfin, "abc123", "t0ken1"),
        Server { address: "http://attic:8096".into(), ..server(Software::Jellyfin, "def456", "t0ken2") },
    );
    let web = Web::with(vec![
        (&format!("{NAS}/System/Info/Public"), public("abc123")),
        ("http://attic:8096/System/Info/Public", public("def456")),
        (&format!("{NAS}/Users/u1/Items"), films(&["Laterne"])),
        (&format!("{NAS}/Sessions/Logout"), Says::This(String::new())),
        ("http://attic:8096/Users/u1/Items", films(&["Kerze"])),
    ]);
    keep_all(&home.keeper(), &[&cellar, &attic]);
    for server in [&cellar, &attic] {
        refresh(&web, &home.keeper(), &home.shelves(), server).unwrap();
    }
    web.asked();
    (web, cellar, attic)
}

#[test]
fn signing_out_tells_the_server_and_forgets_its_key_and_its_list() {
    let home = Home::new();
    let (web, cellar, attic) = two_read(&home);
    assert_eq!(shelves(&home.keeper(), &home.shelves()).len(), 2);
    assert!(sign_out(&web, &home.keeper(), &home.shelves(), &cellar).unwrap());
    let asked = web.asked();
    // (First whether it is that server at all, without the key.)
    assert!(asked.len() == 2 && asked[0].signed.is_empty(), "{asked:?}");
    assert_eq!((asked[1].how, asked[1].url.as_str()), ("POST signed", "http://192.168.1.10:8096/Sessions/Logout"));
    assert!(asked[1].signed.contains("DeviceId=\"d1\"") && asked[1].signed.contains("Token=\"t0ken1\""), "{asked:?}");
    let written = home.written();
    assert!(!written.contains("t0ken1") && !written.contains("Laterne"), "{written}");
    // The other one stays as it was.
    assert_eq!(servers(&home.keeper()), std::slice::from_ref(&attic));
    assert_eq!(shelves(&home.keeper(), &home.shelves())[0].items[0].name, "Kerze");
    // The last one leaves nothing but that there is none.
    web.now("http://attic:8096/Sessions/Logout", Says::This(String::new()));
    assert!(sign_out(&web, &home.keeper(), &home.shelves(), &attic).unwrap());
    assert!(!home.written().contains("t0ken") && !home.written().contains("Kerze"), "{}", home.written());
    assert_eq!(std::fs::read_dir(home.shelves()).unwrap().count(), 0);
}

#[test]
fn signing_out_of_a_server_that_does_not_answer_forgets_it_here_and_says_so() {
    for answer in [Says::Off, Says::Code(401), Says::Code(500)] {
        let home = Home::new();
        let (web, cellar, attic) = two_read(&home);
        web.now(&format!("{NAS}/Sessions"), answer);
        assert!(
            !sign_out(&web, &home.keeper(), &home.shelves(), &cellar).unwrap(),
            "the server still lists this device"
        );
        assert_eq!(web.urls().len(), 2);
        assert_eq!(servers(&home.keeper()), [attic]);
        let written = home.written();
        assert!(!written.contains("t0ken1") && !written.contains("Laterne"), "{written}");
    }
    // Plex has no such question: the person takes the device out there.
    let (web, home) = (Web::default(), Home::new());
    let plex = server(Software::Plex, "m1", "own1");
    keep_all(&home.keeper(), &[&plex]);
    assert!(!sign_out(&web, &home.keeper(), &home.shelves(), &plex).unwrap());
    assert!(web.urls().is_empty() && !home.written().contains("own1"));
}

// ---- Reading the list again

#[test]
fn a_list_that_cannot_be_read_again_is_kept_and_the_person_is_told_why() {
    let home = Home::new();
    let (web, cellar, _) = two_read(&home);
    let again = || refresh(&web, &home.keeper(), &home.shelves(), &cellar);
    let before = home.written();
    // Off, or with a problem of its own: that passes, and the sign-in is as good as before.
    let list = format!("{NAS}/Users/u1/Items");
    for (answer, says) in [(Says::Off, "It may be off"), (Says::Code(503), "a problem of its own")] {
        web.now(&list, answer);
        let e = refused(again());
        assert!(e.to_string().contains(says) && !e.to_string().contains("Sign in again"), "{e}");
        assert_eq!(home.written(), before);
    }
    // The person ended this device's sign-in there: only signing in again helps.
    for code in [401, 403] {
        web.now(&list, Says::Code(code));
        let e = refused(again());
        assert!(matches!(e, Error::Told(_)) && e.to_string().contains("Sign in again"), "{e:?}");
        assert_eq!(home.written(), before);
    }
    assert_eq!(shelves(&home.keeper(), &home.shelves()).len(), 2);
    // Back again, with something new on it.
    web.now(&list, films(&["Laterne", "Urlaub"]));
    assert_eq!(again().unwrap().items.len(), 2);
    assert_eq!(shelves(&home.keeper(), &home.shelves())[0].items.len(), 2);
}

#[test]
fn a_plex_server_that_moved_is_found_again_through_plex() {
    let (home, new) = (Home::new(), "https://192-168-1-99.x1.plex.direct:32400");
    let keeper = home.keeper();
    let plex = Server { address: AT_HOME.into(), ..server(Software::Plex, "m1", "own1") };
    keep_all(&keeper, &[&plex]);
    let web = approved(json!([
        { "name": "Dach", "clientIdentifier": "m2", "provides": "server", "accessToken": "own2",
          "connections": [{ "uri": OUTSIDE }] },
        { "name": "Keller", "clientIdentifier": "m1", "provides": "server",
          "connections": [{ "uri": AT_HOME, "local": true }, { "uri": new, "local": true }] },
    ]));
    web.now(&format!("{OUTSIDE}/identity"), identity("m2"));
    // Off: it stays where it was.
    let e = refused(refresh(&web, &keeper, &home.shelves(), &plex));
    assert!(matches!(e, Error::Network(_)), "{e:?}");
    assert_eq!(servers(&keeper), std::slice::from_ref(&plex));
    let sections = json!({ "MediaContainer": { "Directory": [{ "key": "1", "type": "movie" }] } });
    let all = json!({ "MediaContainer": { "Metadata": [{ "ratingKey": "3", "title": "Laterne" }] } });
    web.now(&format!("{new}/library/sections?"), says(sections));
    web.now(&format!("{new}/library/sections/1/all"), says(all));
    web.now(&format!("{new}/identity"), identity("m1"));
    let shelf = refresh(&web, &keeper, &home.shelves(), &plex).unwrap();
    assert_eq!((shelf.address.as_str(), shelf.items.len()), (new, 1));
    let moved = Server { address: new.into(), ..plex.clone() };
    assert_eq!(servers(&keeper), [moved]);
    // Where it refuses the key, it is where it was: Plex is not asked.
    web.asked();
    web.now(AT_HOME, Says::Code(401));
    web.now(&format!("{AT_HOME}/identity"), identity("m1"));
    assert!(refused(refresh(&web, &keeper, &home.shelves(), &plex)).to_string().contains("Sign in again"));
    assert!(web.urls().iter().all(|url| url.starts_with(AT_HOME)));
    // Another machine answers where it was: it is looked for as if it were off.
    web.now(&format!("{AT_HOME}/identity"), identity("m9"));
    assert_eq!(refresh(&web, &keeper, &home.shelves(), &plex).unwrap().address, new);
    let to_it = |asked: &Asked| asked.url.starts_with(AT_HOME);
    assert!(web.asked().iter().filter(|asked| to_it(asked)).all(|asked| !format!("{asked:?}").contains("own1")));
}

#[test]
fn a_list_that_comes_after_signing_out_is_not_kept() {
    let home = Home::new();
    let (web, cellar, attic) = two_read(&home);
    let (keeper, folder, server) = (home.keeper(), home.shelves(), cellar.clone());
    let out = move || assert!(!sign_out(&Web::default(), &keeper, &folder, &server).unwrap());
    *web.meanwhile.lock().unwrap() = Some(("/Users/u1/Items", Box::new(out)));
    refresh(&web, &home.keeper(), &home.shelves(), &cellar).unwrap();
    assert!(web.meanwhile.lock().unwrap().is_none(), "the person did sign out");
    assert_eq!(servers(&home.keeper()), [attic]);
    assert!(!home.written().contains("Laterne"));
}

/// At home the address was the server's; here, on another network, it is somebody else's.
#[test]
fn another_machine_at_the_servers_address_never_sees_the_key() {
    let home = Home::new();
    let (web, cellar, _) = two_read(&home);
    let before = home.written();
    // It would take anything, or refuse it.
    for answer in [public("somebody"), Says::Code(401), says(json!({ "Items": [] }))] {
        web.now(NAS, answer);
        let e = refused(refresh(&web, &home.keeper(), &home.shelves(), &cellar));
        assert!(e.to_string().contains("could not be reached") && !e.to_string().contains("Sign in again"), "{e}");
        assert_eq!(home.written(), before);
    }
    assert!(!sign_out(&web, &home.keeper(), &home.shelves(), &cellar).unwrap(), "nobody ended it there");
    assert!(web.asked().iter().all(|asked| !format!("{asked:?}").contains("t0ken1")));
}

#[test]
fn a_list_whose_file_stays_does_not_keep_the_sign_in_alive() {
    let home = Home::new();
    let (web, cellar, attic) = two_read(&home);
    // (A folder in its place is what no system lets a file's removal take away.)
    let file = std::fs::read_dir(home.shelves()).unwrap().flatten().map(|entry| entry.path());
    let file = file.into_iter().find(|path| path.to_string_lossy().contains("abc123")).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(sign_out(&web, &home.keeper(), &home.shelves(), &cellar).is_err());
    assert!(web.urls().iter().any(|url| url.ends_with("/Sessions/Logout")), "the server was asked to end it");
    assert_eq!(servers(&home.keeper()), std::slice::from_ref(&attic));
    // What stays behind goes the next time the lists are looked at, and nothing else does.
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, "Laterne").unwrap();
    std::fs::write(home.shelves().join("notes.json"), "Laterne").unwrap();
    assert_eq!(shelves(&home.keeper(), &home.shelves()).len(), 1);
    assert!(!file.exists() && home.shelves().join("notes.json").exists());
}

#[test]
fn a_key_that_could_not_be_kept_is_ended_at_the_server() {
    let (keyring, web) = (Arc::new(Keyring::default()), Web::default());
    web.now(&format!("{NAS}/Users/AuthenticateByName"), let_in("t0ken1"));
    web.now(&format!("{NAS}/System/Info/Public"), public("abc123"));
    web.now(&format!("{NAS}/Sessions/Logout"), Says::This(String::new()));
    *keyring.locked.lock().unwrap() = true;
    let signed = with_password(&web, &Keeper::new(keyring), &found(Software::Jellyfin), "Ada", "s3cret");
    assert!(signed.is_err());
    let last = web.asked().pop().unwrap();
    assert!(last.url.ends_with("/Sessions/Logout") && last.signed.contains("t0ken1"), "{last:?}");
}

#[test]
fn a_sign_in_this_version_cannot_read_stays_for_the_one_that_can() {
    let (home, one) = (Home::new(), server(Software::Jellyfin, "abc123", "t0ken1"));
    let keeper = home.keeper();
    let newer = json!({ "software": "Tomorrow's", "id": "zzz", "token": "t0ken9" });
    keeper.put(MEDIA_SERVERS, &json!([newer, one]).to_string()).unwrap();
    assert_eq!(servers(&keeper), std::slice::from_ref(&one));
    std::fs::write(home.shelves().join("jellyfin-zzz.json"), "{}").unwrap();
    shelves(&keeper, &home.shelves());
    assert!(home.shelves().join("jellyfin-zzz.json").exists(), "whose list it is, is not known here");
    keep(&keeper, &server(Software::Emby, "def456", "t0ken2")).unwrap();
    sign_out(&Web::default(), &keeper, &home.shelves(), &one).unwrap();
    assert_eq!(servers(&keeper).len(), 1);
    assert!(home.written().contains("t0ken9") && !home.written().contains("t0ken1"));
}

#[test]
fn sign_ins_in_a_newer_versions_form_are_not_written_over() {
    let home = Home::new();
    let keeper = home.keeper();
    keeper.put(MEDIA_SERVERS, r#"{"version": 2, "servers": [{"token": "t0ken9"}]}"#).unwrap();
    std::fs::write(home.shelves().join("jellyfin-zzz.json"), "{}").unwrap();
    assert!(servers(&keeper).is_empty() && shelves(&keeper, &home.shelves()).is_empty());
    assert!(home.shelves().join("jellyfin-zzz.json").exists());
    assert!(keep(&keeper, &server(Software::Emby, "def456", "t0ken2")).is_err());
    assert!(home.written().contains("t0ken9"));
    // What nobody can read is in nobody's way.
    keeper.put(MEDIA_SERVERS, "[{").unwrap();
    keep(&keeper, &server(Software::Emby, "def456", "t0ken2")).unwrap();
    assert_eq!(servers(&keeper).len(), 1);
}

/// (Where no keyring answers as the app starts, a file stands in for it, with nothing in it.)
#[test]
fn a_list_is_only_dropped_where_it_is_known_that_its_server_was_signed_out_of() {
    let home = Home::new();
    let (_, cellar, attic) = two_read(&home);
    let there = || std::fs::read_dir(home.shelves()).unwrap().count();
    let empty = Keeper::new(Arc::new(Keyring::default()));
    assert!(shelves(&empty, &home.shelves()).is_empty());
    let locked = Keyring::default();
    *locked.locked.lock().unwrap() = true;
    assert!(shelves(&Keeper::new(Arc::new(locked)), &home.shelves()).is_empty());
    assert_eq!(there(), 2);
    // Signed out of both elsewhere, by another of the Crumpet apps.
    change(&home.keeper(), |all| all.retain(|one| *one != cellar && *one != attic)).unwrap();
    assert!(shelves(&home.keeper(), &home.shelves()).is_empty());
    assert_eq!(there(), 0);
}

#[test]
fn a_key_from_a_code_that_could_not_be_kept_is_ended_too() {
    let (keyring, web) = (Arc::new(Keyring::default()), with_a_code());
    let code = code(start(&web, &found(Software::Jellyfin)));
    web.now(&format!("{NAS}/QuickConnect/Connect"), says(json!({ "Authenticated": true })));
    web.now(&format!("{NAS}/System/Info/Public"), public("abc123"));
    web.now(&format!("{NAS}/Sessions/Logout"), Says::This(String::new()));
    *keyring.locked.lock().unwrap() = true;
    assert!(poll(&web, &Keeper::new(keyring), &code).is_err());
    let last = web.asked().pop().unwrap();
    assert!(last.url.ends_with("/Sessions/Logout") && last.signed.contains("t0ken1"), "{last:?}");
}

/// The narrower case: signed out after the sign-in was seen to be there, and before the
/// list is written. (A long list, which takes a while to write: whoever does not hold the
/// two together loses to the sign-out then. Whoever does passes at any speed.)
#[test]
fn a_list_that_is_being_written_while_the_person_signs_out_does_not_stay() {
    let (keyring, home) = (Arc::new(Keyring::default()), Home::new());
    let keeper = Arc::new(Keeper::new(keyring.clone()));
    let one = server(Software::Jellyfin, "abc123", "t0ken1");
    keep_all(&keeper, &[&one]);
    let names: Vec<String> = (0..499).map(|n| format!("{n} {}", "Laterne ".repeat(4000))).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let web = Web::with(vec![(NAS, films(&names)), (&format!("{NAS}/System/Info/Public"), public("abc123"))]);
    let (started, handle) = std::sync::mpsc::channel();
    let (with, folder, server) = (keeper.clone(), home.shelves(), one.clone());
    *keyring.during_a_look.lock().unwrap() = Some(Box::new(move || {
        let out = std::thread::spawn(move || sign_out(&Web::default(), &with, &folder, &server).unwrap());
        started.send(out).unwrap();
    }));
    refresh(&web, &keeper, &home.shelves(), &one).unwrap();
    handle.recv().unwrap().join().unwrap();
    assert!(servers(&keeper).is_empty());
    assert_eq!(std::fs::read_dir(home.shelves()).unwrap().count(), 0, "what was on the server is still here");
}

// ---- What is told

#[test]
fn no_key_is_in_what_is_printed_or_told() {
    let keys = ["t0ken1", "own1", "acc0unt", "s3cret"];
    let clean = |said: String| assert!(!keys.iter().any(|key| said.contains(key)), "{said}");
    let (jellyfin, plex) = (server(Software::Jellyfin, "abc123", "t0ken1"), server(Software::Plex, "m1", "own1"));
    clean(format!("{jellyfin:?} {:?}", Poll::Done(vec![jellyfin.clone(), plex.clone()])));
    let wrong = || {
        let codes = [400, 401, 403, 404, 429, 500, 503].map(Says::Code);
        codes.into_iter().chain([Says::Off, Says::Plain, Says::This("own1 t0ken1 acc0unt s3cret".into())])
    };
    let mut told_of = 0;
    for answer in wrong() {
        // At every step of each sign-in, and of reading the list.
        for step in ["/QuickConnect/Initiate", "/QuickConnect/Connect", "/Users/AuthenticateWithQuickConnect"] {
            let (web, home) = (with_a_code(), Home::new());
            web.now(&format!("{NAS}/QuickConnect/Connect"), says(json!({ "Authenticated": true })));
            web.now(&format!("{NAS}{step}"), answer.clone());
            let made = start(&web, &found(Software::Jellyfin));
            if let Err(e) = made.and_then(|code| poll(&web, &home.keeper(), &code)) {
                clean(told(&e));
                told_of += 1;
            }
        }
        for step in ["pins?", "pins/77?", "user?", "resources?"] {
            let (web, home) = (approved(one_server(json!([{ "uri": AT_HOME }]))), Home::new());
            web.now(&format!("https://plex.tv/api/v2/{step}"), answer.clone());
            if let Err(e) = start_plex(&web).and_then(|code| poll(&web, &home.keeper(), &code)) {
                clean(told(&e));
                told_of += 1;
            }
        }
        for server in [&jellyfin, &plex] {
            let (web, home) = (Web::with(vec![(NAS, answer.clone())]), Home::new());
            keep_all(&home.keeper(), &[server]);
            clean(told(&refused(refresh(&web, &home.keeper(), &home.shelves(), server))));
            told_of += 1;
        }
    }
    assert!(told_of > 40, "{told_of}");
}

/// Servers for music alone.
mod music;
