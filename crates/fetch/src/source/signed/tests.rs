use super::super::own::{Added, OwnSources};
use super::super::Source;
use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const AT: &str = "https://apps.example.org/crumpet-store.json";

/// A made-up server, whose files change under the reader. It counts what it is asked.
#[derive(Default)]
struct Web {
    files: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<String>>,
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.rsplit('/').next().unwrap().to_string());
        let file = self.files.lock().unwrap().get(url).cloned();
        file.map(|bytes| String::from_utf8(bytes).unwrap()).ok_or_else(|| Error::NotFound(url.into()))
    }
    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

impl Web {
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
    let added = Added { name: "Workshop".into(), url: AT.into(), key: key.into(), off: false };
    OwnSources::new(web.clone(), vec![added]).kept_in(Some(cache.to_path_buf()))
}

/// Forget that it was asked just now, as an hour later would.
fn an_hour_later(cache: &Path) {
    let path = cache.join("stores/workshop/state.json");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    state["asked"] = 0.into();
    std::fs::write(path, state.to_string()).unwrap();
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
    let why = |store: &OwnSources| version(store).unwrap_err().told("").detail;

    // Never read before: a refusal is said, for there is nothing kept to show.
    web.publish(5, "6.6", &[&thiefs], &[&thief]);
    let store = source(&web, &public, &cache);
    assert!(why(&store).contains("isn't signed with the key you agreed to"), "{}", why(&store));
    // Naming the right key is not signing with it, also when looked at first.
    web.publish(5, "6.6", &[&public], &[&thief]);
    assert!(why(&store).contains("isn't signed with"));
    assert!(look(web.as_ref(), AT, None).unwrap_err().told("").summary.contains("failed its signature check"));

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
