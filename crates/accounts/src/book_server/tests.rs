use super::*;
use crate::secrets::FileVault;
use crumpet_fetch::books::Kind;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// What a made-up network says at an address.
#[derive(Clone)]
enum Says {
    This(String),
    /// And hands out this cookie.
    Handing(String, &'static str),
    Code(u16),
    /// Plain http on the internet, which is not asked.
    Plain,
}

fn says(answer: Value) -> Says {
    Says::This(answer.to_string())
}

/// What was asked: how, where, with what key and with what words.
#[derive(Clone, Debug)]
struct Asked {
    how: &'static str,
    url: String,
    signed: String,
    body: String,
}

type Work = Box<dyn FnOnce() + Send>;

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

    /// Errors as the real connection makes them: with the whole address.
    fn answer(&self, how: &'static str, url: &str, signed: &str, body: &str) -> Result<(String, Option<String>)> {
        self.asked.lock().unwrap().push(Asked { how, url: url.into(), signed: signed.into(), body: body.into() });
        let now = self.meanwhile.lock().unwrap().take_if(|(part, _)| url.contains(*part));
        if let Some((_, work)) = now {
            work();
        }
        let says = self.says.lock().unwrap();
        match says.iter().find(|(start, _)| url.starts_with(start)).map(|(_, answer)| answer.clone()) {
            Some(Says::This(text)) => Ok((text, None)),
            Some(Says::Handing(text, cookie)) => Ok((text, Some(cookie.to_string()))),
            Some(Says::Code(404)) => Err(Error::NotFound(format!("Nothing was found at {url}"))),
            Some(Says::Code(code)) => Err(Error::Status { code, url: url.into() }),
            Some(Says::Plain) => Err(Error::PlainHttp { url: url.into(), host: "books.example.org".into() }),
            None => Err(Error::Network(format!("{url} {signed} {body}: no connection"))),
        }
    }
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url} is one person's, and would be kept in the cache")
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.answer("GET", url, "", "").map(|(text, _)| text)
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.answer("GET", url, authorization, "").map(|(text, _)| text)
    }
    fn get_with_key(&self, url: &str, header: &str, key: &str) -> Result<String> {
        self.answer("GET", url, &format!("{header}: {key}"), "").map(|(text, _)| text)
    }
    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        _: &[&str],
        _: u64,
    ) -> Result<crumpet_fetch::http::Fetched> {
        self.answer("GET", url, authorization, "").map(|(text, _)| (text.into_bytes(), Default::default()))
    }
    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        self.answer("POST", url, authorization, body).map(|(text, _)| text)
    }
    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        self.answer("POST", url, "", body).map(|(text, _)| text)
    }
    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        self.answer("POST", url, cookie, form)
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

/// A folder of its own for each test, gone after it.
struct Home(PathBuf);

impl Home {
    fn new() -> Home {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("crumpet-book-server-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("shelves")).unwrap();
        Home(folder)
    }
    fn shelves(&self) -> PathBuf {
        self.0.join("shelves")
    }
    fn keeper(&self) -> Keeper {
        Keeper::new(Arc::new(FileVault::new(self.0.join("secrets.json"))))
    }
    /// Everything that is written on this device.
    fn written(&self) -> String {
        let mut files = vec![self.0.join("secrets.json")];
        files.extend(std::fs::read_dir(self.shelves()).unwrap().flatten().map(|entry| entry.path()));
        files.iter().filter_map(|file| std::fs::read_to_string(file).ok()).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NAS: &str = "http://nas:13378";
const PASSWORD: &str = "hunter2&=+ ü";

fn found(software: Software) -> Found {
    Found { software, name: software.name().into(), address: NAS.into(), signed: true, key: String::new() }
}

fn refused<T>(made: Result<T>) -> Error {
    made.err().expect("this is to be refused")
}

/// All that a client could show, or write in a log, of an error.
fn told(e: &Error) -> String {
    format!("{e} {e:?} {:?}", e.told("Keller"))
}

// ---- Addresses

#[test]
fn a_typed_address_becomes_the_ones_that_are_asked() {
    let ports = |host: &str| {
        let mut all: Vec<String> = PORTS.iter().map(|port| format!("http://{host}:{port}")).collect();
        all.extend([format!("http://{host}"), format!("https://{host}")]);
        all
    };
    assert_eq!(addresses("192.168.1.10"), ports("192.168.1.10"));
    assert_eq!(addresses(" nas/ "), ports("nas"));
    for (typed, asked) in [
        ("nas:5000/", &["http://nas:5000", "https://nas:5000"][..]),
        ("nas/kavita", &["http://nas/kavita", "https://nas/kavita"]),
        ("http://nas:8083/opds", &["http://nas:8083/opds"]),
        ("https://books.example.org/kavita?next=/", &["https://books.example.org/kavita"]),
        // On the internet never without encryption: a password goes there.
        ("books.example.org", &["https://books.example.org"]),
        ("books.example.org:8083", &["https://books.example.org:8083"]),
    ] {
        assert_eq!(addresses(typed), asked, "{typed}");
    }
}

#[test]
fn what_is_no_address_is_not_asked() {
    let web = Web::default();
    for typed in ["", " ", "my server", "ada:hunter2@nas", "file:///etc/passwd", "nas\"x", &"a".repeat(301)] {
        let e = refused(look(&web, typed));
        assert!(told(&e).contains("192.168.1.10:13378") && !told(&e).contains("hunter2"), "{e}");
    }
    assert!(web.asked().is_empty());
}

const FEED: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Ada's books</title></feed>"#;

#[test]
fn each_program_at_an_address_is_known_by_what_it_answers() {
    let web = Web::with(vec![
        // [Audiobookshelf 3.0.1, Komga and Kavita 0.9.2, 2026-12-29.]
        ("http://nas:13378/", Says::Code(404)),
        ("http://nas:13378/status", says(json!({ "app": "audiobookshelf", "isInit": true }))),
        ("http://nas:25600/", Says::Code(401)),
        ("http://nas:25600/api/v1/claim", says(json!({ "isClaimed": true }))),
        // (Kavita gives its first page for whatever is not there.)
        ("http://nas:5000/", Says::This("<!doctype html><title>Kavita</title>".into())),
        ("http://nas:5000/api/health", Says::This("Ok".into())),
        ("http://nas:5000/api/Admin/exists", Says::This("true".into())),
        // Calibre-Web, which wants a name.
        ("http://nas:8083/", Says::Code(404)),
        ("http://nas:8083/opds", Says::Code(401)),
        // A catalogue for everyone.
        ("http://nas:8080/", Says::Code(404)),
        ("http://nas:8080/opds", Says::This(FEED.into())),
    ]);
    let found = look(&web, "nas").unwrap();
    let one = |one: &Found| (one.software, one.address.clone(), one.name.clone(), one.signed);
    assert_eq!(
        found.iter().map(one).collect::<Vec<_>>(),
        [
            (Software::Audiobookshelf, "http://nas:13378".into(), "Audiobookshelf".into(), true),
            (Software::Kavita, "http://nas:5000".into(), "Kavita".into(), true),
            (Software::Komga, "http://nas:25600".into(), "Komga".into(), true),
            (Software::Catalogue, "http://nas:8083/opds".into(), "nas:8083".into(), true),
            (Software::Catalogue, "http://nas:8080/opds".into(), "Ada's books".into(), false),
        ]
    );
    // Only a catalogue has no key to give in place of the password.
    let keeps: Vec<bool> = found.iter().map(Found::keeps_password).collect();
    assert_eq!(keeps, [false, false, false, true, false]);
    assert!(web.asked().iter().all(|asked| asked.how == "GET" && asked.signed.is_empty()));
}

#[test]
fn a_page_that_asks_for_a_sign_in_is_not_a_catalogue_by_itself() {
    // (Any website may answer so.)
    let web = Web::with(vec![("https://example.org", Says::Code(401)), ("https://example.org/opds", Says::Code(404))]);
    assert!(refused(look(&web, "example.org")).to_string().contains("No book server answered"));
}

#[test]
fn plain_http_on_the_internet_is_told_as_that() {
    let web = Web::with(vec![("http://books.example.org", Says::Plain)]);
    assert!(matches!(refused(look(&web, "http://books.example.org")), Error::PlainHttp { .. }));
}

/// Kavita's own page shows the address of its catalogue, for other apps.
#[test]
fn kavitas_address_with_the_key_in_it_is_enough() {
    let home = Home::new();
    let keeper = home.keeper();
    let web = Web::with(vec![("http://nas:5000/api/opds/k3yk3yk3y", Says::This(FEED.into()))]);
    let found = look(&web, "http://nas:5000/api/opds/k3yk3yk3y").unwrap();
    assert_eq!((found[0].software, found[0].signed), (Software::Kavita, false));
    assert_eq!(found[0].address, "http://nas:5000", "the key is not part of the address");
    assert!(!format!("{found:?}").contains("k3yk3y"));
    let server = sign_in(&web, &keeper, &found[0], "", "").unwrap();
    assert_eq!(server.token, "k3yk3yk3y");
    // A key that is not good is not kept.
    let other = look(&web, "http://nas:5000/api/opds/wr0ngwr0ng").unwrap();
    web.now("http://nas:5000/api/opds/wr0ngwr0ng", Says::Code(401));
    let e = refused(sign_in(&web, &keeper, &other[0], "", ""));
    assert!(!told(&e).contains("wr0ng"), "{}", told(&e));
    assert_eq!(servers(&keeper), [server]);
}

// ---- Signing in

#[test]
fn audiobookshelf_gives_a_sign_in_of_this_devices_own() {
    let home = Home::new();
    let keeper = home.keeper();
    let answer = json!({ "user": { "id": "1", "username": "ada", "accessToken": "acc3ssacc3ss" } }).to_string();
    let web = Web::with(vec![(&format!("{NAS}/login"), Says::Handing(answer, "refresh_token=r3n3w1r3n3w1"))]);
    let server = sign_in(&web, &keeper, &found(Software::Audiobookshelf), " ada ", PASSWORD).unwrap();
    assert_eq!((server.who.as_str(), server.token.as_str()), ("ada", "refresh_token=r3n3w1r3n3w1"));
    assert_eq!(web.asked()[0].body, "username=ada&password=hunter2%26%3D%2B%20%C3%BC");
    assert_eq!(servers(&keeper), std::slice::from_ref(&server));
    assert!(!home.written().contains("hunter2"));
    assert!(!format!("{server:?}").contains("r3n3w"));
    // An older version, which has one key for good.
    let old = json!({ "user": { "id": "1", "token": "0ld0ld0ld.0ld" } });
    web.now(&format!("{NAS}/login"), says(old));
    let server = sign_in(&web, &keeper, &found(Software::Audiobookshelf), "ada", PASSWORD).unwrap();
    assert_eq!(server.token, "0ld0ld0ld.0ld");
    assert_eq!(servers(&keeper), [server], "one sign-in to each server");
}

#[test]
fn komga_makes_a_key_for_this_device() {
    let home = Home::new();
    let keeper = home.keeper();
    let made = says(json!({ "id": "1", "key": "abcdef123456" }));
    let web = Web::with(vec![(&format!("{NAS}/api/v2/users/me/api-keys"), made)]);
    let server = sign_in(&web, &keeper, &found(Software::Komga), "ada", PASSWORD).unwrap();
    assert_eq!(server.token, "abcdef123456");
    let asked = web.asked();
    assert_eq!(asked[0].signed, "Basic YWRhOmh1bnRlcjImPSsgw7w=");
    assert!(asked[0].body.contains("Crumpet "), "the person sees whose key it is");
    assert!(!home.written().contains("hunter2") && !home.written().contains("YWRh"));
}

#[test]
fn kavita_gives_the_accounts_key() {
    let home = Home::new();
    let keeper = home.keeper();
    let at = format!("{NAS}/api/Account/login");
    let web = Web::with(vec![(&at, says(json!({ "username": "ada", "token": "eyJ", "apiKey": "abcdef123456" })))]);
    assert_eq!(sign_in(&web, &keeper, &found(Software::Kavita), "ada", PASSWORD).unwrap().token, "abcdef123456");
    assert!(!home.written().contains("hunter2"));
    // A refusal that is JSON too.
    web.now(&at, says(json!({ "status": 401, "title": "Unauthorized" })));
    assert!(refused(sign_in(&web, &keeper, &found(Software::Kavita), "ada", "x")).to_string().contains("doesn't know"));
}

#[test]
fn a_catalogues_password_is_kept_only_once_it_is_good() {
    let home = Home::new();
    let keeper = home.keeper();
    let web = Web::with(vec![(NAS, Says::Code(401))]);
    let e = refused(sign_in(&web, &keeper, &found(Software::Catalogue), "ada", PASSWORD));
    assert!(e.to_string().contains("doesn't know this name and password"), "{e}");
    assert!(servers(&keeper).is_empty());
    web.now(NAS, Says::This(FEED.into()));
    let server = sign_in(&web, &keeper, &found(Software::Catalogue), "ada", PASSWORD).unwrap();
    assert_eq!(server.token, "Basic YWRhOmh1bnRlcjImPSsgw7w=");
}

#[test]
fn what_goes_wrong_is_told_without_the_password() {
    for software in Software::ALL {
        for (answer, words) in [
            (Some(Says::Code(401)), "doesn't know this name and password"),
            (Some(Says::Code(429)), "asked too often"),
            (Some(Says::This("<html>".into())), "did not answer as it should"),
            (None, "could not be reached"),
        ] {
            let home = Home::new();
            let keeper = home.keeper();
            let web = Web::default();
            answer.into_iter().for_each(|answer| web.now(NAS, answer));
            let e = refused(sign_in(&web, &keeper, &found(software), "ada", PASSWORD));
            assert!(e.to_string().contains(words), "{software:?}: {e}");
            assert!(!told(&e).contains("hunter2") && !told(&e).contains("YWRh"), "{}", told(&e));
            assert!(servers(&keeper).is_empty());
        }
    }
}

// ---- Reading and signing out

const RENEW: &str = "http://nas:13378/auth/refresh";

/// An Audiobookshelf with one audiobook, whose renewal hands out `next`.
fn with_a_book(next: &'static str) -> Web {
    let user = json!({ "user": { "accessToken": "acc3ssacc3ss" } }).to_string();
    let about = json!({ "title": "Emma", "authorName": "Jane Austen" });
    let book = json!({ "id": "b1", "media": { "metadata": about, "numTracks": 3 } });
    Web::with(vec![
        (RENEW, Says::Handing(user, next)),
        (&format!("{NAS}/logout"), Says::This("{}".into())),
        (&format!("{NAS}/api/libraries"), says(json!({ "libraries": [{ "id": "l1", "mediaType": "book" }] }))),
        (&format!("{NAS}/api/libraries/l1/items"), says(json!({ "results": [book] }))),
    ])
}

fn audiobookshelf_server(token: &str) -> Server {
    Server {
        software: Software::Audiobookshelf,
        name: "Audiobookshelf".into(),
        address: NAS.into(),
        who: "ada".into(),
        token: token.into(),
    }
}

#[test]
fn a_refresh_renews_the_key_and_keeps_the_next_one() {
    let home = Home::new();
    let keeper = home.keeper();
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = with_a_book("refresh_token=n0000002");
    let shelf = refresh(&web, &keeper, &home.shelves(), &first).unwrap();
    assert_eq!((shelf.items[0].name.as_str(), shelf.items[0].kind), ("Emma", Kind::Audiobook));
    let asked = web.asked();
    assert_eq!((asked[0].url.as_str(), asked[0].signed.as_str()), (RENEW, "refresh_token=n0000001"));
    assert!(asked[1..].iter().all(|asked| asked.signed == "Bearer acc3ssacc3ss"));
    assert_eq!(servers(&keeper)[0].token, "refresh_token=n0000002");
    assert_eq!(shelves(&keeper, &home.shelves()), [shelf]);
    // A client that still holds the first one asks with the newest all the same.
    refresh(&web, &keeper, &home.shelves(), &first).unwrap();
    assert_eq!(web.asked()[0].signed, "refresh_token=n0000002");
}

/// The key before is good no longer, whatever becomes of the list.
#[test]
fn the_next_key_is_kept_even_when_the_list_cannot_be_read() {
    let home = Home::new();
    let keeper = home.keeper();
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = with_a_book("refresh_token=n0000002");
    web.now(&format!("{NAS}/api/libraries"), Says::Code(500));
    refused(refresh(&web, &keeper, &home.shelves(), &first));
    assert_eq!(servers(&keeper)[0].token, "refresh_token=n0000002");
}

#[test]
fn a_sign_in_that_has_ended_is_told_as_that() {
    let home = Home::new();
    let keeper = home.keeper();
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = Web::with(vec![(RENEW, Says::Code(401))]);
    let e = refused(refresh(&web, &keeper, &home.shelves(), &first));
    assert!(e.to_string().contains("no longer accepts your sign-in"), "{e}");
    assert_eq!(servers(&keeper), [first], "the person is asked, not signed out");
}

#[test]
fn signing_out_leaves_nothing_and_ends_it_at_the_server() {
    let home = Home::new();
    let keeper = home.keeper();
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = with_a_book("refresh_token=n0000002");
    refresh(&web, &keeper, &home.shelves(), &first).unwrap();
    web.asked();
    assert!(sign_out(&web, &keeper, &home.shelves(), &first).unwrap());
    let asked = web.asked();
    assert!(asked[0].url.ends_with("/logout"));
    assert_eq!(asked[0].signed, "refresh_token=n0000002", "the one that is good now");
    assert!(servers(&keeper).is_empty() && shelves(&keeper, &home.shelves()).is_empty());
    assert!(!home.written().contains("Emma") && !home.written().contains("n000000"));
    // Signed out, it is not read again.
    refused(refresh(&web, &keeper, &home.shelves(), &first));
    assert!(web.asked().is_empty());
    // One that is off is forgotten here all the same.
    keep(&keeper, &first).unwrap();
    assert!(!sign_out(&Web::default(), &keeper, &home.shelves(), &first).unwrap());
    assert!(servers(&keeper).is_empty());
}

#[test]
fn a_list_that_cannot_be_deleted_leaves_the_person_signed_in() {
    let home = Home::new();
    let keeper = home.keeper();
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = with_a_book("refresh_token=n0000002");
    refresh(&web, &keeper, &home.shelves(), &first).unwrap();
    // (A folder of its name is not a file that can be deleted.)
    let file = std::fs::read_dir(home.shelves()).unwrap().next().unwrap().unwrap().path();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    refused(sign_out(&web, &keeper, &home.shelves(), &first));
    assert_eq!(servers(&keeper).len(), 1);
}

#[test]
fn signing_out_while_the_list_is_read_leaves_no_list_behind() {
    let home = Arc::new(Home::new());
    let keeper = Arc::new(home.keeper());
    let first = audiobookshelf_server("refresh_token=n0000001");
    keep(&keeper, &first).unwrap();
    let web = with_a_book("refresh_token=n0000002");
    let (there, kept, gone) = (home.clone(), keeper.clone(), first.clone());
    let out = move || {
        sign_out(&Web::default(), &kept, &there.shelves(), &gone).unwrap();
    };
    *web.meanwhile.lock().unwrap() = Some(("/l1/items", Box::new(out)));
    refused(refresh(&web, &keeper, &home.shelves(), &first));
    assert!(servers(&keeper).is_empty());
    assert!(!home.written().contains("Emma"));
}

#[test]
fn a_new_sign_in_while_the_list_is_read_is_not_given_the_old_ones_key_or_list() {
    let home = Home::new();
    let keeper = Arc::new(home.keeper());
    let first = audiobookshelf_server("refresh_token=n0000001");
    let bob = Server { who: "bob".into(), ..audiobookshelf_server("refresh_token=b0000001") };
    for when in ["/auth/refresh", "/l1/items"] {
        keep(&keeper, &first).unwrap();
        let web = with_a_book("refresh_token=n0000002");
        let (kept, other) = (keeper.clone(), bob.clone());
        *web.meanwhile.lock().unwrap() = Some((when, Box::new(move || keep(&kept, &other).unwrap())));
        refused(refresh(&web, &keeper, &home.shelves(), &first));
        assert_eq!(servers(&keeper), std::slice::from_ref(&bob), "{when}");
        assert!(!home.written().contains("Emma"), "{when}");
    }
}

/// A newer Crumpet app may know a program that this one does not.
#[test]
fn a_sign_in_this_app_does_not_understand_is_left_alone() {
    let home = Home::new();
    let keeper = home.keeper();
    let newer = json!({ "software": "Tomorrows", "address": "http://nas:1", "token": "t0morrow" });
    let first = audiobookshelf_server("refresh_token=n0000001");
    keeper.put(BOOK_SERVERS, &json!([newer, first]).to_string()).unwrap();
    assert_eq!(servers(&keeper), std::slice::from_ref(&first));
    let second = Server { address: "http://other".into(), ..first.clone() };
    keep(&keeper, &second).unwrap();
    assert_eq!(servers(&keeper).len(), 2);
    for gone in [&first, &second] {
        sign_out(&Web::default(), &keeper, &home.shelves(), gone).unwrap();
    }
    assert!(servers(&keeper).is_empty() && home.written().contains("t0morrow"));
}

#[test]
fn a_server_that_answers_both_ways_is_signed_in_to_over_https() {
    let status = says(json!({ "app": "audiobookshelf" }));
    let web = Web::with(vec![("http://nas/status", status.clone()), ("https://nas/status", status)]);
    let addresses: Vec<String> = look(&web, "nas").unwrap().into_iter().map(|one| one.address).collect();
    assert_eq!(addresses, ["https://nas"]);
}
