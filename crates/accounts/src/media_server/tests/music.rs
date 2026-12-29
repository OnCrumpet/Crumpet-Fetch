use super::super::*;
use crate::secrets::{FileVault, Keeper};
use std::path::PathBuf;
use std::sync::Arc;

/// An OpenSubsonic server that knows Me with the password "sing sang sung", and one key.
/// It answers as Navidrome does, and notes what it was asked.
struct Music {
    asked: Mutex<Vec<String>>,
    /// What stands in every answer beside the status.
    is: &'static str,
    /// What it answers instead where it is asked with a sign-in.
    fails: Option<fn(&str) -> Error>,
}

const PASSWORD: &str = "sing sang sung"; // (not shown)
const KEY: &str = "k3y-from-the-page"; // (not shown)

fn music(is: &'static str) -> Music {
    Music { asked: Mutex::default(), is, fails: None }
}

fn part<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    let all = url.split_once('?')?.1;
    all.split('&').find_map(|one| one.strip_prefix(name)?.strip_prefix('='))
}

impl Music {
    fn answer(&self, url: &str) -> String {
        let is = self.is;
        let ok = |more: &str| format!(r#"{{"subsonic-response":{{"status":"ok",{is}{more}}}}}"#);
        let no = |code: u32| {
            format!(r#"{{"subsonic-response":{{"status":"failed",{is},"error":{{"code":{code},"message":"no"}}}}}}"#)
        };
        if url.contains("/getOpenSubsonicExtensions") {
            return ok(
                r#","openSubsonicExtensions":[{"name":"formPost","versions":[1]},{"name":"apiKeyAuthentication","versions":[1]}]"#,
            );
        }
        // (A server without music.)
        let empty = r#","artists":{},"albumList2":{}"#;
        match (part(url, "u"), part(url, "t"), part(url, "s"), part(url, "apiKey")) {
            (_, _, _, Some(KEY)) => ok(r#","tokenInfo":{"username":"me"}"#),
            (_, _, _, Some(_)) => no(44),
            (Some("me"), Some(sum), Some(salt), _)
                if sum == crumpet_fetch::gog_titles::md5_hex(format!("{PASSWORD}{salt}").as_bytes()) =>
            {
                ok(empty)
            }
            (Some(_), ..) => no(40),
            _ => no(10),
        }
    }
}

impl Http for Music {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    /// "nas" is the server itself, "attic" another, and "gate" sends everybody on to "nas".
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        let landed = url.replace("http://gate:4533/", "http://nas:4533/");
        Ok((self.get_private(&landed)?, landed))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        let signed = part(url, "u").is_some() || part(url, "apiKey").is_some();
        match self.fails.filter(|_| signed) {
            Some(fails) => Err(fails(url)),
            None if url.starts_with("http://nas:4533/rest/") || url.starts_with("http://attic:4533/rest/") => {
                Ok(self.answer(url))
            }
            None => Err(Error::Network("nobody there".into())),
        }
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

const NAVIDROME: &str = r#""version":"1.16.1","type":"navidrome","serverVersion":"0.60.0","openSubsonic":true"#;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-media-server-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn keeper(folder: &Path) -> Keeper {
    Keeper::new(Arc::new(FileVault::new(folder.join("sign-ins.json"))))
}

/// Everything that is written in a folder.
fn written(folder: &Path) -> String {
    let files = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).filter(|path| path.is_file());
    files.map(|path| String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()).collect()
}

#[test]
fn a_music_server_is_found_as_it_is_typed_and_named_after_what_it_is() {
    for typed in ["nas", " nas:4533 ", "http://nas:4533/app/#/album/3", "nas:4533/rest/"] {
        let found = look_subsonic(&music(NAVIDROME), typed).unwrap();
        assert_eq!((found.address.as_str(), found.name.as_str()), ("http://nas:4533", "Navidrome"), "{typed}");
        assert_eq!((found.software, found.by_key), (Software::Subsonic, true));
        // (Its own page of an album is only known of this kind.)
        assert!(found.id.starts_with(songs::NAVIDROME), "{}", found.id);
    }
    // One of the first servers: it says nothing of itself, and is not asked what more it can do.
    let old = music(r#""version":"1.16.1""#);
    let found = look_subsonic(&old, "nas").unwrap();
    assert_eq!((found.name.as_str(), found.by_key), ("Subsonic", false));
    assert_eq!(old.asked.lock().unwrap().len(), 1);
    // What it says it is becomes part of a file's name.
    let odd = look_subsonic(&music(r#""type":"../../é\"""#), "nas").unwrap();
    assert!(odd.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && odd.name == "Subsonic", "{odd:?}");
    // One that sends us on is asked where it sent us: the first may be without https.
    assert_eq!(look_subsonic(&music(NAVIDROME), "gate:4533").unwrap().address, "http://nas:4533");
    let nobody = look_subsonic(&music(NAVIDROME), "other").unwrap_err();
    assert!(nobody.to_string().starts_with("No music server answered there."), "{nobody}");
}

#[test]
fn the_password_is_neither_sent_nor_kept() {
    let folder = folder("password");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let found = look_subsonic(&http, "nas").unwrap();
    let server = with_password(&http, &keeper, &found, " me ", PASSWORD).unwrap();
    assert_eq!((server.user.as_str(), server.who.as_str()), ("me", "me"));
    assert_eq!(servers(&keeper), std::slice::from_ref(&server));
    let kept = written(&folder);
    assert!(kept.contains("Navidrome"), "{kept}");
    let asked = http.asked.lock().unwrap().join("\n");
    for text in [&kept, &asked, &format!("{server:?}")] {
        assert!(!text.contains("sing") && !text.contains("sung"), "{text}");
    }
    // Made anew each time: two devices are not asked with the same.
    let again = with_password(&http, &keeper, &found, "me", PASSWORD).unwrap();
    assert_ne!(part(&format!("?{}", again.token), "s"), part(&format!("?{}", server.token), "s"));
    assert_eq!(servers(&keeper), [again]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_wrong_password_or_key_is_told_and_nothing_is_kept() {
    let folder = folder("wrong");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let found = look_subsonic(&http, "nas").unwrap();
    let wrong = with_password(&http, &keeper, &found, "me", "sang").unwrap_err().to_string();
    assert!(wrong.starts_with("Navidrome doesn't know this name and password."), "{wrong}");
    let wrong = with_key(&http, &keeper, &found, "another").unwrap_err().to_string();
    assert!(wrong.starts_with("Navidrome doesn't know this key."), "{wrong}");
    assert_eq!(servers(&keeper), []);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_key_signs_in_alone_and_says_whose_it_is() {
    let folder = folder("key");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let found = look_subsonic(&http, "nas").unwrap();
    let server = with_key(&http, &keeper, &found, KEY).unwrap();
    assert_eq!(server.who, "me");
    // (With a name beside the key the server refuses.)
    let asked = http.asked.lock().unwrap().last().cloned().unwrap();
    assert!(part(&asked, "apiKey") == Some(KEY) && part(&asked, "u").is_none(), "{asked}");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_goes_wrong_with_a_sign_in_is_told_without_it() {
    let folder = folder("told");
    let keeper = keeper(&folder);
    let found = look_subsonic(&music(NAVIDROME), "nas").unwrap();
    let fails: [fn(&str) -> Error; 4] = [
        |url| Error::Network(format!("{url} timed out")),
        |url| Error::Status { code: 500, url: url.into() },
        |url| Error::NotFound(format!("nothing at {url}")),
        |url| Error::PlainHttp { url: url.into(), host: "nas".into() },
    ];
    for fails in fails {
        let http = Music { fails: Some(fails), ..music(NAVIDROME) };
        for e in [
            with_password(&http, &keeper, &found, "me", PASSWORD).unwrap_err(),
            with_key(&http, &keeper, &found, KEY).unwrap_err(),
        ] {
            let told = format!("{e} {e:?} {:?}", e.told("Navidrome"));
            assert!(!["t=", "s=", "apiKey", KEY].iter().any(|secret| told.contains(secret)), "{told}");
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn signing_out_forgets_the_music_as_well_as_the_movies() {
    let folder = folder("out");
    let shelves = folder.join("shelves");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let found = look_subsonic(&http, "nas").unwrap();
    let server = with_password(&http, &keeper, &found, "me", PASSWORD).unwrap();
    refresh(&http, &keeper, &shelves, &server).unwrap();
    refresh_music(&http, &keeper, &shelves, &server).unwrap();
    assert_eq!((super::shelves(&keeper, &shelves).len(), music_shelves(&keeper, &shelves).len()), (1, 1));
    // (It has nothing that could be ended there.)
    assert!(!sign_out(&http, &keeper, &shelves, &server).unwrap());
    assert_eq!((servers(&keeper), std::fs::read_dir(&shelves).unwrap().count()), (vec![], 0));
    // Read again by somebody who had it open: it is not kept behind the person's back.
    refresh_music(&http, &keeper, &shelves, &server).unwrap();
    assert_eq!(std::fs::read_dir(&shelves).unwrap().count(), 0);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_server_of_another_kind_at_the_same_address_is_not_shown_the_sign_in() {
    let folder = folder("another");
    let shelves = folder.join("shelves");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let server = with_password(&http, &keeper, &look_subsonic(&http, "nas").unwrap(), "me", PASSWORD).unwrap();
    let another = music(r#""version":"1.15.0","type":"gonic","openSubsonic":true"#);
    let gone = refresh_music(&another, &keeper, &shelves, &server).unwrap_err().to_string();
    assert!(gone.starts_with("Navidrome could not be reached."), "{gone}");
    let asked = another.asked.lock().unwrap().join("\n");
    assert!(!asked.contains("t=") && !asked.contains("u=me"), "{asked}");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn music_of_a_server_nobody_is_signed_in_to_goes_and_other_files_stay() {
    let folder = folder("left");
    let shelves = folder.join("shelves");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let server = with_password(&http, &keeper, &look_subsonic(&http, "nas").unwrap(), "me", PASSWORD).unwrap();
    refresh_music(&http, &keeper, &shelves, &server).unwrap();
    for name in ["music-plex-1234.json", "watch.json", "music-notes.txt"] {
        std::fs::write(shelves.join(name), "{}").unwrap();
    }
    assert_eq!(music_shelves(&keeper, &shelves).len(), 1);
    let there = |name: &str| shelves.join(name).exists();
    assert!(!there("music-plex-1234.json") && there("watch.json") && there("music-notes.txt"));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_server_that_says_what_it_is_since_an_update_is_still_the_same() {
    let folder = folder("updated");
    let shelves = folder.join("shelves");
    let (old, keeper) = (music(r#""version":"1.16.1""#), keeper(&folder));
    let server = with_password(&old, &keeper, &look_subsonic(&old, "nas").unwrap(), "me", PASSWORD).unwrap();
    assert!(server.id.starts_with("subsonic-"), "{}", server.id);
    refresh_music(&music(NAVIDROME), &keeper, &shelves, &server).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn two_servers_of_one_kind_are_two() {
    let folder = folder("two");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    for typed in ["nas", "attic"] {
        with_password(&http, &keeper, &look_subsonic(&http, typed).unwrap(), "me", PASSWORD).unwrap();
    }
    assert_eq!(servers(&keeper).len(), 2);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A keyring that does not answer is not one with nothing in it.
#[test]
fn the_music_stays_while_the_sign_ins_cannot_be_read() {
    let folder = folder("unread");
    let shelves = folder.join("shelves");
    let (http, keeper) = (music(NAVIDROME), keeper(&folder));
    let server = with_password(&http, &keeper, &look_subsonic(&http, "nas").unwrap(), "me", PASSWORD).unwrap();
    refresh_music(&http, &keeper, &shelves, &server).unwrap();
    std::fs::write(folder.join("sign-ins.json"), "{ broken").unwrap();
    music_shelves(&self::keeper(&folder), &shelves);
    assert_eq!(std::fs::read_dir(&shelves).unwrap().count(), 1);
    std::fs::remove_dir_all(&folder).unwrap();
}
