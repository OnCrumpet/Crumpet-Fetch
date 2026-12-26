use super::super::own::{Added, OwnSources};
use super::super::Source;
use super::*;
use crate::platform::Platform;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const AT: &str = "https://apps.example.org/crumpet-store.json";

/// A made-up server, whose files change under the reader. It counts what it is asked.
#[derive(Default)]
struct Web {
    files: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<String>>,
    /// Nobody can reach it.
    down: std::sync::atomic::AtomicBool,
    /// What happens while the next list is on its way.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.rsplit('/').next().unwrap().to_string());
        if self.down.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(Error::Network("offline".into()));
        }
        let file = self.files.lock().unwrap().get(url).cloned();
        let meanwhile = url.ends_with("apps.json").then(|| self.meanwhile.lock().unwrap().take()).flatten();
        meanwhile.into_iter().for_each(|meanwhile| meanwhile());
        file.map(|bytes| String::from_utf8(bytes).unwrap()).ok_or_else(|| Error::NotFound(url.into()))
    }
    fn get_only_now(&self, url: &str, fits: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
        // (One address here leads home.)
        match fits(url) && !(url.ends_with("/away.json") && !fits("https://192.168.1.1/")) {
            true => Ok(self.get(url)?.into_bytes()),
            false => Err(Error::Parse(url.into())),
        }
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

impl Web {
    fn text(&self, name: &str) -> String {
        String::from_utf8(self.files.lock().unwrap()[&format!("https://apps.example.org/{name}")].clone()).unwrap()
    }

    /// Sign the file that is there anew, after `change`.
    fn change(&self, secret: &str, change: impl FnOnce(&mut serde_json::Value)) {
        let mut file: serde_json::Value = serde_json::from_str(&self.text("crumpet-store.json")).unwrap();
        change(&mut file);
        let text = file.to_string();
        self.put("crumpet-store.json.sig", sign(secret, text.as_bytes()).unwrap());
        self.put("crumpet-store.json", text);
    }

    fn put(&self, name: &str, bytes: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(format!("https://apps.example.org/{name}"), bytes.into());
    }

    /// Publish a list of apps under a signed file, as a store's owner would.
    fn publish(&self, serial: u64, version: &str, public: &[&str], secrets: &[&str]) {
        let sum = "ab".repeat(32);
        let list = serde_json::json!({ "format": 1, "apps": [
            { "id": "gauge", "name": "Gauge", "categories": ["utilities", "nonsense"], "min_age": 12,
              "screenshots": ["one.png", "http://apps.example.org/plain.png"],
              "links": { "bugs": "https://example.org/bugs", "help": "javascript:alert(1)" },
              "releases": [{ "version": version, "files": [
                { "url": "gauge-x86_64.AppImage", "sha256": sum }, { "url": "gauge-setup.exe" } ] }] },
            { "id": "bare", "name": "Bare", "releases": [{ "version": "1", "files": [{ "url": "bare.zip" }] }] }
        ]})
        .to_string();
        let manifest = serde_json::json!({ "format": 1, "name": "Workshop", "keys": public, "serial": serial,
            "operator": { "name": "The workshop" }, "apps": [{ "url": "lists/apps.json", "sha256": digest(list.as_bytes()) }] })
        .to_string();
        self.put("lists/apps.json", list);
        self.put(
            "crumpet-store.json.sig",
            secrets.iter().map(|s| sign(s, manifest.as_bytes()).unwrap()).collect::<String>(),
        );
        self.put("crumpet-store.json", manifest);
    }
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-signed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn source(web: &Arc<Web>, key: &str, cache: &Path) -> OwnSources {
    OwnSources::new(web.clone(), vec![added(key)]).kept_in(Some(places(cache)))
}

fn added(key: &str) -> Added {
    Added { name: "Workshop".into(), url: AT.into(), key: key.into(), ..Default::default() }
}

/// Everything under one folder, which a test takes away when it is done.
fn places(root: &Path) -> Places {
    Places { lists: root.join("cache/stores"), learned: root.join("config/stores") }
}

/// The files of this name in all that is kept.
fn kept_files(root: &Path, name: &str) -> Vec<PathBuf> {
    let stores = std::fs::read_dir(places(root).lists).into_iter().flatten().flatten();
    stores.map(|store| store.path().join(name)).filter(|file| file.is_file()).collect()
}

/// Forget that it was asked, or failed, just now, as an hour later would.
fn an_hour_later(cache: &Path) {
    let stores = kept_files(cache, "manifest.json");
    assert!(!stores.is_empty());
    for file in stores {
        turn(file.parent().unwrap()).state().failed = None;
        let _ = std::fs::remove_file(file.with_file_name("asked.json"));
    }
}

/// The same moment later as somebody who tries again: a store with nothing kept that
/// failed is left alone for a little while.
fn a_moment_later(cache: &Path, key: &str) {
    turn(&places(cache).lists.join(id(AT, key))).state().failed = None;
}

fn version(source: &OwnSources) -> Result<Option<String>> {
    Ok(source.summary("workshop/gauge")?.version)
}

#[test]
fn a_signed_store_is_read_and_kept() {
    let (web, cache) = (Arc::new(Web::default()), folder("read"));
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let looked = look(web.as_ref(), AT, None).unwrap();
    assert_eq!((looked.manifest.name.as_str(), looked.key.as_str()), ("Workshop", public.as_str()));
    assert_eq!(look(web.as_ref(), AT, Some(&looked.fingerprint)).unwrap(), looked);
    let other = look(web.as_ref(), AT, Some(&"0".repeat(64))).unwrap_err();
    assert!(other.told("").summary.contains("doesn't match the link"));

    let store = source(&web, &public, &cache);
    let app = store.summary("workshop/gauge").unwrap();
    assert_eq!((app.categories.as_slice(), app.min_age), (&["utilities"][..], Some(12)));
    assert_eq!(app.links, [("bugs", "https://example.org/bugs".to_string())]);
    assert_eq!(store.pictures("workshop/gauge"), ["https://apps.example.org/lists/one.png"], "beside its own list");
    let files = &store.releases("workshop/gauge").unwrap()[0].assets;
    assert_eq!(files.len(), 1, "a file with no checksum isn't offered");
    assert_eq!(files[0].url, "https://apps.example.org/lists/gauge-x86_64.AppImage");
    assert!(store.summary("workshop/bare").is_err(), "nor an app that has no other");

    // Within the hour nothing is asked again, and later only what may have changed.
    web.asked.lock().unwrap().clear();
    assert_eq!(version(&store).unwrap().as_deref(), Some("1.0"));
    assert!(web.asked.lock().unwrap().is_empty());
    an_hour_later(&cache);
    version(&store).unwrap();
    assert_eq!(*web.asked.lock().unwrap(), ["crumpet-store.json", "crumpet-store.json.sig"]);

    // Gone for now: read as it last was.
    web.files.lock().unwrap().clear();
    an_hour_later(&cache);
    assert_eq!(version(&store).unwrap().as_deref(), Some("1.0"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn nothing_is_read_that_its_key_did_not_sign() {
    let (web, cache) = (Arc::new(Web::default()), folder("forged"));
    let (secret, public) = new_key().unwrap();
    let (thief, thiefs) = new_key().unwrap();
    let why = |store: &OwnSources| {
        a_moment_later(&cache, &public);
        version(store).unwrap_err().told("").detail
    };

    // Never read before: a refusal is said, for there is nothing kept to show.
    web.publish(5, "6.6", &[&thiefs], &[&thief]);
    let store = source(&web, &public, &cache);
    assert!(why(&store).contains("isn't signed with the key you agreed to"), "{}", why(&store));
    // Naming the right key is not signing with it, also when looked at first: neither in
    // the file, nor on the line of the signature.
    let not_signed = || {
        assert!(why(&store).contains("isn't signed with"));
        assert!(look(web.as_ref(), AT, None).unwrap_err().told("").summary.contains("failed its signature check"));
    };
    web.publish(5, "6.6", &[&public], &[&thief]);
    not_signed();
    let line = web.text("crumpet-store.json.sig");
    web.put("crumpet-store.json.sig", line.replace(&thiefs, &public));
    not_signed();
    // Signed by the right one, and then changed.
    web.publish(5, "6.6", &[&public], &[&secret]);
    web.put("crumpet-store.json", web.text("crumpet-store.json").replace("The workshop", "The Workshop"));
    not_signed();

    // (Said the same to who asks again at once.)
    assert!(version(&store).unwrap_err().told("").detail.contains("isn't signed with"));
    a_moment_later(&cache, &public);
    web.publish(5, "1.5", &[&public], &[&secret]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("1.5"));
    // Forged, older than the last, or with another list than the one named: what was
    // kept stays.
    for step in 0..3 {
        an_hour_later(&cache);
        match step {
            0 => web.publish(9, "6.6", &[&thiefs], &[&thief]),
            1 => web.publish(4, "1.4", &[&public], &[&secret]),
            _ => {
                web.publish(6, "1.6", &[&public], &[&secret]);
                web.put("lists/apps.json", "{\"apps\":[]}");
            }
        }
        assert_eq!(version(&store).unwrap().as_deref(), Some("1.5"), "{step}");
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_store_can_change_its_key() {
    let (web, cache) = (Arc::new(Web::default()), folder("rotated"));
    let (old, old_public) = new_key().unwrap();
    let (new, new_public) = new_key().unwrap();
    let store = source(&web, &old_public, &cache);
    // Signed with both while people catch up, then with the new one alone.
    web.publish(1, "1", &[&old_public, &new_public], &[&new, &old]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("1"));
    an_hour_later(&cache);
    web.publish(2, "2", &[&new_public], &[&new]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("2"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_newer_format_is_said_to_be_one() {
    let web = Web::default();
    web.put("crumpet-store.json", r#"{"format":2,"keys":[],"serial":1}"#);
    assert!(look(&web, AT, None).unwrap_err().told("").summary.contains("needs a newer Crumpet Market"));
    assert!(is_manifest(r#"{"keys":[],"serial":1,"apps":[]}"#) && !is_manifest(r#"{"name":"x","apps":[]}"#));
}

#[test]
fn nothing_kept_of_a_store_is_anothers_of_the_same_name() {
    let (web, cache) = (Arc::new(Web::default()), folder("same-name"));
    let (secret, public) = new_key().unwrap();
    let (other, others) = new_key().unwrap();
    web.publish(9, "9", &[&public, &others], &[&secret]);
    let first = source(&web, &public, &cache);
    assert_eq!(version(&first).unwrap().as_deref(), Some("9"));

    // Another key at the same address, and the same key at another address.
    for (name, url, key) in [("Workshop", AT, &others), ("Workshop", "https://b.example/crumpet-store.json", &public)] {
        let another = Added { name: name.into(), url: url.into(), key: key.to_string(), ..Default::default() };
        let store = OwnSources::new(Arc::new(Web::default()), vec![another]).kept_in(Some(places(&cache)));
        assert!(version(&store).is_err(), "{url}");
    }
    // Nor does the first one's serial hold the second back, or its keys count there.
    web.publish(1, "1", &[&others], &[&other]);
    a_moment_later(&cache, &others);
    assert_eq!(version(&source(&web, &others, &cache)).unwrap().as_deref(), Some("1"));
    assert_eq!(kept_files(&cache, "manifest.json").len(), 2);
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn what_was_learned_of_a_store_outlives_the_cache_and_not_the_store() {
    let (web, cache) = (Arc::new(Web::default()), folder("learned"));
    let (old, old_public) = new_key().unwrap();
    let (new, new_public) = new_key().unwrap();
    let store = source(&web, &old_public, &cache);
    web.publish(5, "5", &[&old_public, &new_public], &[&old]);
    version(&store).unwrap();

    std::fs::remove_dir_all(places(&cache).lists).unwrap();
    web.publish(4, "4", &[&old_public], &[&old]);
    assert!(version(&store).unwrap_err().told("").detail.contains("an older list (4)"));
    web.publish(6, "6", &[&new_public], &[&new]);
    a_moment_later(&cache, &old_public);
    assert_eq!(version(&store).unwrap().as_deref(), Some("6"), "the key it changed to still counts");

    // Taken out and added again, it starts from the key it is added by.
    let id = added(&old_public);
    places(&cache).forget(&id.url, &id.key).unwrap();
    assert!(!places(&cache).learned.join(format!("{}.json", self::id(&id.url, &id.key))).exists());
    assert!(kept_files(&cache, "manifest.json").is_empty());
    assert!(version(&store).unwrap_err().told("").detail.contains("isn't signed with"));
    a_moment_later(&cache, &old_public);
    web.publish(1, "1", &[&old_public], &[&old]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("1"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_kept_list_that_was_changed_or_cut_short_is_fetched_again() {
    let (web, cache) = (Arc::new(Web::default()), folder("changed"));
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let store = source(&web, &public, &cache);
    version(&store).unwrap();
    let list = format!("{}.json", digest(web.text("lists/apps.json").as_bytes()));
    for spoilt in [web.text("lists/apps.json").replace("1.0", "6.6"), "{\"apps\":".into()] {
        std::fs::write(&kept_files(&cache, &list)[0], spoilt).unwrap();
        assert_eq!(version(&store).unwrap().as_deref(), Some("1.0"));
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_list_named_many_times_is_read_once() {
    let (web, cache) = (Arc::new(Web::default()), folder("doubled"));
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    web.change(&secret, |file| {
        let list = file["apps"][0].clone();
        file["apps"] = vec![list; 60].into();
    });
    let store = source(&web, &public, &cache);
    assert_eq!(store.search("gauge", 10).unwrap().len(), 1);
    assert_eq!(web.asked.lock().unwrap().iter().filter(|name| *name == "apps.json").count(), 1);
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn lists_too_large_together_are_not_read() {
    let web = Arc::new(Web::default());
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let publish = |lists: usize| {
        web.change(&secret, |file| {
            let list = |n: usize| {
                let text = format!("{{\"apps\":[],\"n\":{n}{}}}", " ".repeat(40 << 10));
                web.put(&format!("{n}.json"), text.clone());
                serde_json::json!({ "url": format!("{n}.json"), "sha256": digest(text.as_bytes()) })
            };
            file["apps"] = (0..lists).map(list).collect();
        });
        as_published(web.as_ref(), "Workshop", AT, &public)
    };
    assert_eq!(publish(2).unwrap().1.len(), 2);
    assert!(publish(3).err().unwrap().told("").summary.contains("too large"));
}

#[test]
fn what_a_store_answers_itself_is_only_what_its_signed_file_says() {
    let (web, cache) = (Arc::new(Web::default()), folder("live"));
    let (secret, public) = new_key().unwrap();
    let (thief, _) = new_key().unwrap();
    let store = source(&web, &public, &cache);
    let searched = || store.stores().remove(0).live.search;
    let at =
        |place: &'static str| move |file: &mut serde_json::Value| file["live"] = serde_json::json!({ "search": place });
    web.publish(1, "1.0", &[&public], &[&secret]);
    web.change(&thief, at("https://thief.example/search"));
    assert_eq!(searched(), "", "a file nobody the person agreed to has signed");
    web.change(&secret, at("api/search"));
    a_moment_later(&cache, &public);
    assert_eq!(searched(), "https://apps.example.org/api/search");
    an_hour_later(&cache);
    web.change(&thief, at("https://thief.example/search"));
    assert_eq!(searched(), "https://apps.example.org/api/search", "as it last was");
    let _ = std::fs::remove_dir_all(cache);
}

/// One that somebody shared is not asked for lists anywhere but on websites: not to look
/// at it, and not later.
#[test]
fn a_shared_store_has_its_lists_on_websites() {
    let (secret, public) = new_key().unwrap();
    let web = Arc::new(Web::default());
    web.publish(1, "1.0", &[&public], &[&secret]);
    let home = |file: &mut serde_json::Value| {
        let part = serde_json::json!({ "url": "http://192.168.1.1/apply", "sha256": "cd".repeat(32) });
        file["apps"].as_array_mut().unwrap().push(part);
    };
    web.change(&secret, home);
    let arch = Platform::preset("linux-x64-arch").unwrap();
    let http: Arc<dyn Http> = web.clone();
    let look = |plugin| crate::stores::look_at_as(AT, &http, &arch, &Default::default(), plugin);
    let shared = look(Some(crate::plugins::Kind::Source)).unwrap();
    assert_eq!(shared.apps, Some(1), "what is on its website is there");
    let crate::stores::Accepted::List(added) = shared.accepted else { panic!() };
    assert_eq!(OwnSources::new(http.clone(), vec![added.clone()]).search("gauge", 5).unwrap().len(), 1);
    assert!(!web.asked.lock().unwrap().iter().any(|asked| asked == "apply"));
    // Nor where one leads on to.
    web.change(&secret, |file| {
        file["apps"][1] = serde_json::json!({ "url": "away.json", "sha256": "ef".repeat(32) });
    });
    assert!(look(Some(crate::plugins::Kind::Source)).is_err());
    let later = OwnSources::new(http.clone(), vec![added]);
    assert!(later.summary("workshop/gauge").is_err() && later.up_to_date("workshop/gauge").is_err());
    assert!(!web.asked.lock().unwrap().iter().any(|asked| asked == "away.json"));
    web.change(&secret, |file| file["apps"][1]["url"] = "http://192.168.1.1/apply".into());
    // One the person gave the address of may have them at home.
    assert!(look(None).is_err());
    assert!(web.asked.lock().unwrap().iter().any(|asked| asked == "apply"));
}

#[test]
fn an_app_is_not_called_up_to_date_by_a_store_that_could_not_be_read_anew() {
    use crate::catalog::UpdateStatus;
    let (web, cache) = (Arc::new(Web::default()), folder("stale"));
    let (secret, public) = new_key().unwrap();
    let (thief, thiefs) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let platform = Platform::preset("linux-x64-arch").unwrap();
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(source(&web, &public, &cache))];
    let catalog = crate::Catalog::with_sources(platform, web.clone(), sources, Default::default());
    let gauge = crate::model::AppId::parse("own:workshop/gauge").unwrap();
    let check = |version: &str| catalog.check_update(&gauge, version);
    assert_eq!(check("1.0"), UpdateStatus::UpToDate);

    an_hour_later(&cache);
    web.publish(2, "2.0", &[&thiefs], &[&thief]);
    // (Twice: the second time it is not asked again so soon, and the answer is the same.)
    for _ in 0..2 {
        assert!(matches!(check("1.0"), UpdateStatus::Unknown(why) if why.contains("signature check")));
    }
    assert!(matches!(check("0.9"), UpdateStatus::Available { version, .. } if version == "1.0"), "newer all the same");
    let asked = web.asked.lock().unwrap().iter().filter(|name| *name == "crumpet-store.json").count();
    assert_eq!(asked, 2, "one that fails is left alone for a while");

    an_hour_later(&cache);
    web.publish(2, "1.0", &[&public], &[&secret]);
    assert_eq!(check("1.0"), UpdateStatus::UpToDate);
    let _ = std::fs::remove_dir_all(cache);
}

/// The kept files that say what was learned of the test's store, and when it was asked.
fn learned_and_asked(cache: &Path, key: &str) -> (PathBuf, PathBuf) {
    let id = id(AT, key);
    (places(cache).learned.join(format!("{id}.json")), places(cache).lists.join(&id).join("asked.json"))
}

#[test]
fn a_clock_that_was_ahead_does_not_keep_a_store_as_it_was() {
    let (web, cache) = (Arc::new(Web::default()), folder("clock"));
    let (secret, public) = new_key().unwrap();
    let store = source(&web, &public, &cache);
    web.publish(1, "1.0", &[&public], &[&secret]);
    version(&store).unwrap();
    let asked = serde_json::to_vec(&Asked { asked: now() + 365 * 24 * 60 * 60 }).unwrap();
    std::fs::write(learned_and_asked(&cache, &public).1, asked).unwrap();
    web.publish(2, "2.0", &[&public], &[&secret]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("2.0"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn the_slower_of_two_programs_takes_nothing_back() {
    let (web, cache) = (Arc::new(Web::default()), folder("two-programs"));
    let (old, old_public) = new_key().unwrap();
    let (new, new_public) = new_key().unwrap();
    web.publish(1, "1", &[&old_public], &[&old]);
    // The same folders under another name: another program, which knows nothing of the
    // turns taken here.
    std::fs::create_dir_all(cache.join("cache")).unwrap();
    std::fs::create_dir_all(cache.join("config")).unwrap();
    let same = Places { lists: cache.join("cache/../cache/stores"), learned: cache.join("config/../config/stores") };
    let other = OwnSources::new(web.clone(), vec![added(&old_public)]).kept_in(Some(same));
    let (there, keys) = (web.clone(), [old_public.clone(), new_public.clone()]);
    *web.meanwhile.lock().unwrap() = Some(Box::new(move || {
        there.publish(2, "2", &[&keys[0], &keys[1]], &[&old]);
        assert_eq!(version(&other).unwrap().as_deref(), Some("2"));
    }));
    let store = source(&web, &old_public, &cache);
    assert_eq!(version(&store).unwrap().as_deref(), Some("2"));
    let learned: Learned =
        serde_json::from_slice(&std::fs::read(learned_and_asked(&cache, &old_public).0).unwrap()).unwrap();
    assert_eq!((learned.serial, learned.keys), (2, vec![new_public.clone()]));
    an_hour_later(&cache);
    web.publish(3, "3", &[&new_public], &[&new]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("3"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_damaged_note_of_what_was_learned_lets_nothing_older_in_and_locks_nobody_out() {
    let (web, cache) = (Arc::new(Web::default()), folder("damaged"));
    let (old, old_public) = new_key().unwrap();
    let (new, new_public) = new_key().unwrap();
    let store = source(&web, &old_public, &cache);
    let (learned, _) = learned_and_asked(&cache, &old_public);
    web.publish(5, "5", &[&old_public, &new_public], &[&old]);
    version(&store).unwrap();
    for damaged in ["", "{\"serial\":5,\"ke"] {
        an_hour_later(&cache);
        std::fs::write(&learned, damaged).unwrap();
        web.publish(3, "3", &[&old_public], &[&old]);
        assert_eq!(version(&store).unwrap().as_deref(), Some("5"), "{damaged:?}");
        assert!(store.up_to_date("workshop/gauge").is_err());
    }
    an_hour_later(&cache);
    web.publish(6, "6", &[&new_public], &[&new]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("6"), "by the key the kept copy names");

    // With the kept copy gone too there is nothing to go by, and that is said.
    std::fs::remove_dir_all(places(&cache).lists).unwrap();
    std::fs::write(&learned, "").unwrap();
    assert!(version(&store).unwrap_err().told("").summary.contains("What is known of Workshop can't be read"));
    places(&cache).forget(AT, &old_public).unwrap();
    web.publish(6, "6", &[&old_public], &[&old]);
    assert_eq!(version(&store).unwrap().as_deref(), Some("6"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_store_that_stalls_can_be_taken_out_and_read_as_it_was() {
    let (web, cache) = (Arc::new(Web::default()), folder("stalls"));
    let (secret, public) = new_key().unwrap();
    let store = source(&web, &public, &cache);
    web.publish(1, "1.0", &[&public], &[&secret]);
    version(&store).unwrap();
    an_hour_later(&cache);
    web.publish(2, "2.0", &[&public], &[&secret]);
    let (began, stalled) = std::sync::mpsc::channel();
    let (go, on) = std::sync::mpsc::channel::<()>();
    *web.meanwhile.lock().unwrap() = Some(Box::new(move || {
        began.send(()).unwrap();
        // (A limit, so that what waits for it by mistake fails and does not hang.)
        let _ = on.recv_timeout(Duration::from_secs(20));
    }));
    let begun = Instant::now();
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| version(&store));
        stalled.recv().unwrap();
        assert_eq!(version(&store).unwrap().as_deref(), Some("1.0"));
        assert!(store.up_to_date("workshop/gauge").unwrap_err().to_string().contains("too long"));
        places(&cache).forget(AT, &public).unwrap();
        assert!(begun.elapsed() < Duration::from_secs(15), "nobody waited for it");
        go.send(()).unwrap();
        slow.join().unwrap().unwrap();
    });
    // What came after it was taken out is not kept.
    let (learned, asked) = learned_and_asked(&cache, &public);
    assert!(!learned.exists() && !asked.parent().unwrap().exists());
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_store_with_nothing_kept_is_not_asked_for_each_of_its_apps() {
    let (web, cache) = (Arc::new(Web::default()), folder("nothing"));
    let store = source(&web, &new_key().unwrap().1, &cache);
    for _ in 0..3 {
        assert!(version(&store).is_err() && store.up_to_date("workshop/gauge").is_err());
    }
    assert_eq!(web.asked.lock().unwrap().len(), 1);
}

#[test]
fn whoever_runs_a_store_is_told_which_lists_are_left_out() {
    let sum = |n: usize| digest(n.to_string().as_bytes());
    let part = |url: &str, sha256: String| Part { url: url.into(), sha256 };
    let mut file =
        Manifest { apps: (0..63).map(|n| part(&format!("{n}.json"), sum(n))).collect(), ..Default::default() };
    assert_eq!(file.problems(AT), [""; 0]);
    file.apps.insert(0, part("ftp://x/apps.json", sum(70)));
    file.apps.insert(1, part("odd.json", "abc".into()));
    file.apps.insert(4, part("again.json", sum(0).to_uppercase()));
    file.apps.extend([part("64th.json", sum(71)), part("65th.json", sum(72))]);
    let said = file.problems(AT);
    let about = |n: usize, list: &str, why: &str| said[n].contains(list) && said[n].contains(why);
    assert_eq!(said.len(), 4, "{said:?}");
    assert!(about(0, "ftp:", "no address") && about(1, "odd.json", "sha256"), "{said:?}");
    assert!(about(2, "again.json", "twice") && about(3, "65th.json", "64 lists"), "{said:?}");
    file.live = Some(super::super::live::Live { search: "ftp://x".into(), ..Default::default() });
    assert_eq!(file.problems(AT).len(), 5);
}

#[test]
fn a_checksum_with_its_kind_in_front_counts_in_a_signed_store_too() {
    let (web, cache) = (Arc::new(Web::default()), folder("prefixed"));
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let list = web.text("lists/apps.json").replace(&"ab".repeat(32), &format!("sha256:{}", "AB".repeat(32)));
    web.put("lists/apps.json", list.clone());
    web.change(&secret, |file| file["apps"][0]["sha256"] = digest(list.as_bytes()).into());
    let files = source(&web, &public, &cache).releases("workshop/gauge").unwrap().remove(0).assets;
    assert_eq!(files[0].digest.as_deref(), Some(format!("sha256:{}", "ab".repeat(32)).as_str()));
    let gauge = |signed| {
        let all = super::super::own::problems(&list, AT, signed);
        all.into_iter().filter(|line| line.contains("AppImage")).collect::<Vec<_>>()
    };
    assert!(gauge(true).is_empty() && gauge(false).is_empty());
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_plain_list_that_could_not_be_read_anew_is_not_up_to_date_either() {
    let (web, cache) = (Arc::new(Web::default()), folder("plain-stale"));
    web.put("apps.json", r#"{"apps":[{"id":"a","name":"A","releases":[{"version":"1","files":[{"url":"a.zip"}]}]}]}"#);
    let http = crate::http::CachedHttp::new(web.clone(), cache.clone(), Duration::from_secs(3600));
    let list = Added {
        name: "Plain".into(),
        url: "https://apps.example.org/apps.json".into(),
        key: String::new(),
        off: false,
        ..Default::default()
    };
    let store = OwnSources::new(Arc::new(http), vec![list]);
    assert!(store.up_to_date("plain/a").is_ok());
    web.down.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(store.up_to_date("plain/a").is_ok(), "within the hour it is new enough");
    for file in std::fs::read_dir(&cache).unwrap().flatten() {
        let file = std::fs::File::options().write(true).open(file.path()).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(7200)).unwrap();
    }
    web.asked.lock().unwrap().clear();
    for _ in 0..3 {
        assert!(store.up_to_date("plain/a").unwrap_err().to_string().contains("Plain"));
    }
    assert_eq!(web.asked.lock().unwrap().len(), 1, "not again for each app");
    assert_eq!(store.summary("plain/a").unwrap().version.as_deref(), Some("1"));
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn what_is_kept_stays_while_another_crumpet_app_has_the_store() {
    let cache = folder("shared");
    let settings = cache.join("config/market/settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::create_dir_all(places(&cache).learned).unwrap();
    let wanted = |text: &str| {
        std::fs::write(&settings, text).unwrap();
        places(&cache).still_wanted(AT, "the+key=")
    };
    assert!(wanted(&format!(r#"{{"a":{{"list":[{{"name":"W","address":"{AT}","key":"the+key="}}]}}}}"#)));
    assert!(!wanted(&format!(r#"{{"list":[{{"address":"{AT}","key":"another"}},{{"key":"the+key="}}]}}"#)));
    assert!(!wanted("{,}"));
    let _ = std::fs::remove_dir_all(cache);
}

/// One store that stalls keeps nobody else's apps, nor its own that are kept here.
#[test]
fn a_search_goes_on_without_a_store_that_stalls() {
    let (web, cache) = (Arc::new(Web::default()), folder("search-stalls"));
    let (secret, public) = new_key().unwrap();
    web.publish(1, "1.0", &[&public], &[&secret]);
    let app = |id: &str| {
        format!(
            r#"{{"apps":[{{"id":"{id}","name":"Gauge {id}","releases":[{{"version":"1","files":[{{"url":"a.zip"}}]}}]}}]}}"#
        )
    };
    web.put("b-apps.json", app("b"));
    web.put("c.json", app("c"));
    let list = |name: &str, file: &str| Added {
        name: name.into(),
        url: format!("https://apps.example.org/{file}"),
        key: String::new(),
        off: false,
        ..Default::default()
    };
    let all = vec![added(&public), list("Slow", "b-apps.json"), list("Quick", "c.json")];
    let store = OwnSources::new(web.clone(), all).kept_in(Some(places(&cache)));
    let names = |found: Vec<crate::model::AppSummary>| found.into_iter().map(|app| app.id.key).collect::<Vec<_>>();
    assert_eq!(names(store.search("gauge", 9).unwrap()), ["workshop/gauge", "slow/b", "quick/c"], "in their order");

    let (go, on) = std::sync::mpsc::channel::<()>();
    let hold = move || {
        // (A limit, so that what waits for it by mistake fails and does not hang.)
        let _ = on.recv_timeout(Duration::from_secs(20));
    };
    *web.meanwhile.lock().unwrap() = Some(Box::new(hold));
    let begun = Instant::now();
    assert_eq!(names(store.search("gauge", 9).unwrap()), ["workshop/gauge", "quick/c"]);
    assert!(begun.elapsed() < Duration::from_secs(15));
    go.send(()).unwrap();

    // One whose old answer the cache of answers has.
    let cached = crate::http::CachedHttp::new(web.clone(), cache.join("answers"), Duration::ZERO);
    let store = OwnSources::new(Arc::new(cached), vec![list("Slow", "b-apps.json"), list("Quick", "c.json")]);
    assert_eq!(names(store.search("gauge", 9).unwrap()), ["slow/b", "quick/c"]);
    let (go, on) = std::sync::mpsc::channel::<()>();
    let hold = move || {
        let _ = on.recv_timeout(Duration::from_secs(20));
    };
    *web.meanwhile.lock().unwrap() = Some(Box::new(hold));
    assert_eq!(names(store.search("gauge", 9).unwrap()), ["slow/b", "quick/c"]);
    go.send(()).unwrap();

    // A signed one, whose own copy is there.
    an_hour_later(&cache);
    web.publish(2, "2.0", &[&public], &[&secret]);
    let (go, on) = std::sync::mpsc::channel::<()>();
    let waiting = Arc::new(Mutex::new(on));
    let hold = move || {
        let _ = waiting.lock().unwrap().recv_timeout(Duration::from_secs(20));
    };
    let store =
        OwnSources::new(web.clone(), vec![added(&public), list("Quick", "c.json")]).kept_in(Some(places(&cache)));
    *web.meanwhile.lock().unwrap() = Some(Box::new(hold));
    let rows = store.collections(5);
    assert_eq!(rows.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["Workshop", "Quick"]);
    assert_eq!(rows[0].1[0].version.as_deref(), Some("1.0"));
    drop(go);
    let _ = std::fs::remove_dir_all(cache);
}

/// Whether to ask over an open connection is for the person to say: a check is made anew
/// as soon as they have.
#[test]
fn a_question_to_the_person_is_no_failure_to_remember() {
    struct Asks(std::sync::atomic::AtomicBool);
    impl Http for Asks {
        fn get(&self, url: &str) -> Result<String> {
            match self.0.load(std::sync::atomic::Ordering::SeqCst) {
                true => Ok(r#"{"apps":[]}"#.into()),
                false => Err(Error::PlainHttp { url: url.into(), host: "apps.example.org".into() }),
            }
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
    }
    let web = Arc::new(Asks(false.into()));
    let url = "http://apps.example.org/a.json".to_string();
    let store = OwnSources::new(
        web.clone(),
        vec![Added { name: "Plain".into(), url, key: String::new(), ..Default::default() }],
    );
    assert!(matches!(store.up_to_date("plain/a"), Err(Error::PlainHttp { .. })));
    web.0.store(true, std::sync::atomic::Ordering::SeqCst);
    store.up_to_date("plain/a").unwrap();
}
