//! A tiny repository in two states, signed with a key made for these tests alone
//! (`tests/fixtures/fdroid/make.sh` makes all of it), and a stand-in for its server
//! that counts what it is asked.

use super::cache::{Refreshed, Repo};
use super::*;
use crate::error::Result;
use crate::http::{Changed, Http};
use crate::platform::{AndroidDevice, Platform};
use crate::told::{Action, Section};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

const ENTRY_1: &[u8] = include_bytes!("../../tests/fixtures/fdroid/entry-1.jar");
const ENTRY_2: &[u8] = include_bytes!("../../tests/fixtures/fdroid/entry-2.jar");
const OTHER: &[u8] = include_bytes!("../../tests/fixtures/fdroid/other.jar");
const INDEX_1: &[u8] = include_bytes!("../../tests/fixtures/fdroid/index-1.json");
const INDEX_2: &[u8] = include_bytes!("../../tests/fixtures/fdroid/index-2.json");
const DIFF: &[u8] = include_bytes!("../../tests/fixtures/fdroid/diff-1000.json");
const ADDRESS: &str = "https://repo.example/fdroid/repo";

fn key() -> String {
    include_str!("../../tests/fixtures/fdroid/fingerprint.txt").trim().to_string()
}

/// A repository's server: its files by address, and every request made of it.
#[derive(Default)]
struct Server {
    files: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<String>>,
    /// The start of the addresses that answer 502.
    down: Mutex<Option<String>>,
}

impl Server {
    /// The repository as it was at first (`1`) or a day later (`2`).
    fn at(state: u8) -> Arc<Server> {
        let server = Arc::new(Server::default());
        server.becomes(state);
        server
    }

    fn becomes(&self, state: u8) {
        let mut files = self.files.lock().unwrap();
        let (entry, index) = if state == 1 { (ENTRY_1, INDEX_1) } else { (ENTRY_2, INDEX_2) };
        files.insert(format!("{ADDRESS}/entry.jar"), entry.to_vec());
        files.insert(format!("{ADDRESS}/index-v2.json"), index.to_vec());
        files.insert(format!("{ADDRESS}/diff/1000.json"), DIFF.to_vec());
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        self.files.lock().unwrap().insert(format!("{ADDRESS}/{name}"), bytes.to_vec());
    }

    /// What was asked for since the last time this was read, without the address.
    fn asked(&self) -> Vec<String> {
        let asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.into_iter().map(|url| url.replace(ADDRESS, "")).collect()
    }

    fn file(&self, url: &str) -> Result<Vec<u8>> {
        self.files.lock().unwrap().get(url).cloned().ok_or_else(|| Error::NotFound(url.to_string()))
    }
}

fn tag(bytes: &[u8]) -> String {
    crate::http::hex(&Sha256::digest(bytes))[..16].to_string()
}

impl Http for Server {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if self.down.lock().unwrap().as_ref().is_some_and(|down| url.starts_with(down)) {
            return Err(Error::Status { code: 502, url: url.to_string() });
        }
        Ok(String::from_utf8_lossy(&self.file(url)?).into_owned())
    }

    fn get_if_changed(&self, url: &str, etag: Option<&str>, _: Option<&str>, _: u64) -> Result<Option<Changed>> {
        let bytes = self.file(url)?;
        let now = tag(&bytes);
        if etag == Some(now.as_str()) {
            self.asked.lock().unwrap().push(format!("{url} (not modified)"));
            return Ok(None);
        }
        self.asked.lock().unwrap().push(url.to_string());
        Ok(Some(Changed { bytes, etag: Some(now), modified: None }))
    }

    fn get_only_now(&self, url: &str, _: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
        self.file(url)
    }

    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        _: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        let bytes = self.file(url)?;
        std::fs::write(dest, &bytes)?;
        Ok(crate::http::hex(&Sha256::digest(&bytes)))
    }
}

/// A folder of this test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-fdroid-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn speaking(language: &str) -> Arc<RwLock<String>> {
    Arc::new(RwLock::new(language.to_string()))
}

fn repo(server: &Arc<Server>, cache: &std::path::Path, language: &str) -> Repo {
    Repo::new("example", "Example", ADDRESS, &key(), cache, server.clone(), speaking(language))
}

#[test]
fn a_signed_entry_is_believed_under_its_own_key_only() {
    // As F-Droid's server signs: the signature is over the signature file itself.
    let signed = jar::verify(ENTRY_1, Some(&key())).unwrap();
    assert_eq!(signed.fingerprint, key());
    let entry = index::Entry::read(&signed.entry).unwrap();
    assert_eq!((entry.timestamp, entry.index.name.as_str()), (1000, "/index-v2.json"));
    assert_eq!(entry.index.sha256, crate::http::hex(&Sha256::digest(INDEX_1)));
    // As Java's jarsigner signs: signed attributes, SHA-384, and deflated.
    let signed = jar::verify(ENTRY_2, Some(&key())).unwrap();
    let entry = index::Entry::read(&signed.entry).unwrap();
    assert_eq!(entry.timestamp, 2000);
    assert_eq!(entry.diffs["1000"].name, "/diff/1000.json");
    // The key as people write it.
    let spelled: Vec<String> =
        key().to_uppercase().as_bytes().chunks(2).map(|p| String::from_utf8_lossy(p).into()).collect();
    assert!(jar::verify(ENTRY_1, Some(&spelled.join(":"))).is_ok());
    // With no key expected, the one found is handed back to be shown.
    assert_eq!(jar::verify(OTHER, None).unwrap().fingerprint.len(), 64);
    assert_ne!(jar::verify(OTHER, None).unwrap().fingerprint, key());
}

#[test]
fn another_key_is_refused_and_said_in_one_short_line() {
    let refused = jar::verify(OTHER, Some(&key())).unwrap_err();
    let jar::Refused::WrongSigner { expected, found } = &refused else { panic!("{refused:?}") };
    assert_eq!(*expected, key());
    assert_eq!(*found, jar::verify(OTHER, None).unwrap().fingerprint);
    let told = super::refused("Example", &refused);
    assert_eq!(told.summary, "Example's key doesn't match.");
    assert!(told.detail.contains(&key()) && told.detail.contains(found.as_str()), "{}", told.detail);
    assert!(!told.summary.contains('\n') && told.summary.len() < 60);
    assert_eq!(told.action, Action::Settings(Section::Sources));
}

/// The same bytes with the first `from` turned into `to`.
fn changed(jar: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let at = jar.windows(from.len()).position(|window| window == from.as_bytes()).expect("the text is in the jar");
    let mut out = jar.to_vec();
    out[at..at + to.len()].copy_from_slice(to.as_bytes());
    out
}

#[test]
fn anything_changed_after_signing_is_refused() {
    // (entry-1.jar is stored without compression, so that its texts can be found.)
    let entry = changed(ENTRY_1, "\"timestamp\": 1000", "\"timestamp\": 9000");
    assert_eq!(
        jar::verify(&entry, Some(&key())),
        Err(jar::Refused::BadSignature("entry.json is not the one that was signed"))
    );
    // A changed signature file is not what was signed.
    let signature_file = changed(ENTRY_1, "Created-By: 1.0 (Android)", "Created-By: 1.0 (Whoever)");
    assert_eq!(
        jar::verify(&signature_file, Some(&key())),
        Err(jar::Refused::BadSignature("its signature is not its signer's"))
    );
    // Not a signed file at all.
    assert!(matches!(jar::verify(b"<html>Not found</html>", None), Err(jar::Refused::NotSigned(_))));
    assert!(matches!(jar::verify(&[], None), Err(jar::Refused::NotSigned(_))));
    let told = super::refused("Example", &jar::verify(&entry, Some(&key())).unwrap_err());
    assert_eq!(told.summary, "Example's list of apps failed its signature check.");
    assert_eq!(told.action, Action::TryAgain);
}

#[test]
fn a_fingerprint_is_read_however_it_is_written() {
    let plain = "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab";
    assert_eq!(jar::fingerprint(&plain.to_uppercase()).as_deref(), Some(plain));
    assert_eq!(
        jar::fingerprint(
            "43:23:8D:51:2C:1E:5E:B2:D6:56:9F:4A:3A:FB:F5:52:34:18:B8:2E:0A:3E:D1:55:27:70:AB:B9:A9:C9:CC:AB"
        )
        .as_deref(),
        Some(plain)
    );
    assert_eq!(jar::fingerprint("4323 8d51"), None);
    assert_eq!(jar::fingerprint(&plain.replace('4', "g")), None);
}

#[test]
fn an_index_is_read_into_a_list_that_keeps_only_what_is_used() {
    let (server, cache) = (Server::at(1), folder("read"));
    let repo = repo(&server, &cache, "de-DE");
    assert_eq!(repo.refresh(false).unwrap(), Refreshed::ReadWhole);
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
    assert_eq!(repo.state().apps, 3, "what is not a package name is not kept");
    assert_eq!(repo.own_name().as_deref(), Some("Beispiel-Repo"));

    let listing = repo.listing();
    let names: Vec<(&str, &str)> = listing.rows.iter().map(|row| (row.id.as_str(), row.name.as_str())).collect();
    assert!(names.contains(&("org.example.notes", "Example Notes")), "English where there is no German: {names:?}");
    assert!(names.contains(&("org.example.radio", "Beispielradio")), "the person's language first: {names:?}");
    assert!(names.contains(&("org.example.old", "Vieux")), "whatever there is, where it is in neither: {names:?}");
    let radio = listing.get("org.example.radio").unwrap();
    assert_eq!(radio.summary, "Sender hören");
    assert_eq!(listing.get("org.example.notes").unwrap().icon.as_deref(), Some("/org.example.notes/en-US/icon.png"));

    // On disk: two languages at most, and none of what Crumpet does not use.
    let kept = std::fs::read_to_string(cache.join("repos/example/apps.jsonl")).unwrap();
    assert_eq!(kept.lines().count(), 3);
    for gone in
        ["Radio Exemple", "Rádio Exemplo", "usesPermission", "bitcoin", "authorEmail", "sevenInch", "Photographie"]
    {
        assert!(!kept.contains(gone), "{gone} should not be kept");
    }
    assert!(kept.contains("Example Radio") && kept.contains("Beispielradio"));
    assert!(!cache.join("repos/example/index.download").exists(), "the download is not left behind");

    // One app, whole, from its line.
    let notes = repo.app("org.example.notes").unwrap();
    assert_eq!(notes.metadata.license.as_deref(), Some("GPL-3.0-only"));
    assert_eq!(notes.versions.len(), 2);
    assert_eq!(description_of(&notes, "de").as_deref(), Some("Keeps notes.\n\nNothing else."));
    assert!(repo.app("org.example.nothing").is_none());
    // A field in another shape than expected costs that field only.
    assert!(repo.app("org.example.old").unwrap().metadata.categories.is_empty());
}

#[test]
fn the_persons_language_is_looked_for_then_english_then_anything() {
    let texts: index::Texts = [("en-US", "English"), ("de", "Deutsch"), ("pt-BR", "Brasileiro"), ("zh-CN", "中文")]
        .into_iter()
        .map(|(code, text)| (code.to_string(), text.to_string()))
        .collect();
    let said = |language: &str| index::said(&texts, language).cloned().unwrap();
    assert_eq!(said("de"), "Deutsch");
    assert_eq!(said("de-AT"), "Deutsch", "another country's form of the language");
    assert_eq!(said("pt"), "Brasileiro");
    assert_eq!(said("pt_PT"), "Brasileiro");
    assert_eq!(said("zh-cn"), "中文");
    assert_eq!(said("fr"), "English");
    assert_eq!(said(""), "English");
    let only: index::Texts = [("nb-NO".to_string(), "Norsk".to_string())].into_iter().collect();
    assert_eq!(index::said(&only, "de").map(String::as_str), Some("Norsk"));
    assert_eq!(index::said(&index::Texts::new(), "de"), None);
}

#[test]
fn only_files_the_signed_list_names_with_a_checksum_are_offered() {
    let (server, cache) = (Server::at(1), folder("versions"));
    let repo = repo(&server, &cache, "en");
    repo.refresh(false).unwrap();
    let radio = repo.app("org.example.radio").unwrap();
    let codes: Vec<u64> = radio.offered().iter().map(|version| version.manifest.code).collect();
    assert_eq!(
        codes,
        [31, 30],
        "not the file outside the repository, the one without a checksum, or the one signed with another key \
         than the app's"
    );
    let releases = releases_of(&repo, &radio, "en");
    assert_eq!(releases.len(), 2);
    assert!(releases[0].prerelease && releases[0].version == "3.1-beta", "a version in a channel is a test build");
    let file = &releases[1].assets[0];
    assert_eq!(file.url, "https://repo.example/fdroid/repo/org.example.radio_30.apk");
    assert_eq!(file.name, "org.example.radio_30.apk");
    assert_eq!(file.size, 3000);
    assert_eq!(file.digest.as_deref(), Some(format!("sha256:{}", "3".repeat(64)).as_str()));
    assert!(crate::plan::checkable_digest(file).is_some());
    let needs = file.info.as_ref().unwrap().android.as_ref().unwrap();
    assert_eq!((needs.min_sdk, needs.target_sdk, needs.version_code), (23, Some(34), 30));
    assert_eq!(needs.signers, ["d".repeat(64)]);

    let notes = repo.app("org.example.notes").unwrap();
    let releases = releases_of(&repo, &notes, "de");
    assert_eq!(releases[0].version, "2.0");
    assert_eq!(releases[0].notes, "Takes pictures of notes.", "kept for an English reader: no German");
    assert_eq!(releases[0].published, "2026-11-30");
    let info = releases[0].assets[0].info.as_ref().unwrap();
    assert_eq!(info.arch, TargetArch::One(crate::platform::Arch::Aarch64));
    assert_eq!(info.android.as_ref().unwrap().features, ["android.hardware.camera"]);
    assert_eq!(releases[1].assets[0].info.as_ref().unwrap().arch, TargetArch::Universal);
}

fn device(preset: &str, sdk: Option<u32>, features: Option<&[&str]>) -> Platform {
    let mut platform = Platform::preset(preset).unwrap();
    platform.android = Some(AndroidDevice {
        sdk,
        features: features.map(|all| all.iter().map(|f| f.to_string()).collect()),
        play: None,
    });
    platform
}

#[test]
fn what_the_device_cannot_run_is_not_offered() {
    let (server, cache) = (Server::at(1), folder("compat"));
    let repo = repo(&server, &cache, "en");
    repo.refresh(false).unwrap();
    let notes = releases_of(&repo, &repo.app("org.example.notes").unwrap(), "en");
    let old = releases_of(&repo, &repo.app("org.example.old").unwrap(), "en");
    let verdict = |release: &Release, platform: &Platform| {
        let info = release.assets[0].info.as_ref().unwrap();
        let verdict = crate::compat::evaluate(info, platform);
        (verdict.usable(), verdict.note.unwrap_or_default())
    };
    let (new, first) = (&notes[0], &notes[1]);

    // Android 7.0 (24): version 2.0 wants 8.0 (26).
    let nougat = device("android-arm64", Some(24), None);
    assert_eq!(verdict(new, &nougat), (false, "Needs Android 8.0 or newer".to_string()));
    assert!(verdict(first, &nougat).0);
    // Android 14, features not known: nothing is held against it on their account.
    let phone = device("android-arm64", Some(34), None);
    assert!(verdict(new, &phone).0);
    // Features known, and no camera among them.
    let no_camera = device("android-arm64", Some(34), Some(&["android.hardware.touchscreen"]));
    assert_eq!(verdict(new, &no_camera), (false, "Needs a camera, which this device doesn't have".to_string()));
    let camera = device("android-arm64", Some(34), Some(&["android.hardware.touchscreen", "android.hardware.camera"]));
    assert!(verdict(new, &camera).0);
    // Another processor: version 2.0 has code for arm64 only.
    let arm32 = device("android-arm32", Some(34), None);
    assert!(!verdict(new, &arm32).0 && verdict(first, &arm32).0);
    // Made for Android 4.4, and for nothing newer than Android 9.
    assert_eq!(verdict(&old[0], &phone), (false, "Only for Android 9 or older".to_string()));
    assert!(verdict(&old[0], &device("android-arm64", Some(28), None)).0);
    let mut needs = needs_of(repo.app("org.example.old").unwrap().offered()[0]);
    needs.max_sdk = None;
    let refused = crate::compat::android_refuses(&needs, phone.android.as_ref().unwrap());
    assert_eq!(refused.as_deref(), Some("Made for an Android too old for Android 14 to install"));
    // A device of which nothing is known is refused nothing; and none of this is
    // asked on another system.
    assert!(verdict(new, &device("android-arm64", None, None)).0);

    // And through the catalog: the version offered is the newest that runs here.
    let catalog = crate::Catalog::with_sources(nougat, server.clone(), Vec::new(), crate::index::Index::bundled());
    let (picked, why) = catalog.pick_release(&notes);
    let picked = picked.unwrap();
    assert_eq!((picked.version.as_str(), why), ("1.0", None));
    let resolved = catalog.resolve_release(new);
    assert!(resolved.options.is_empty());
    assert_eq!(resolved.hidden[0].reason, "Needs Android 8.0 or newer");
}

#[test]
fn a_repository_is_asked_seldom_and_caught_up_by_its_list_of_changes() {
    let (server, cache) = (Server::at(1), folder("refresh"));
    let repo = repo(&server, &cache, "en");
    assert!(repo.due() && !repo.kept());
    assert_eq!(repo.refresh(false).unwrap(), Refreshed::ReadWhole);
    server.asked();

    // Asked a moment ago: no request at all.
    assert!(!repo.due());
    assert_eq!(repo.refresh(false).unwrap(), Refreshed::NotDue);
    assert!(server.asked().is_empty());

    // Asked on purpose, and nothing changed: one request, answered "not modified".
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::Unchanged);
    assert_eq!(server.asked(), ["/entry.jar (not modified)"]);

    // A day later: the list of changes is fetched, not the index.
    server.becomes(2);
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::CaughtUp);
    assert_eq!(server.asked(), ["/entry.jar", "/diff/1000.json"]);
    assert_eq!(repo.state().timestamp, 2000);
    assert_eq!(repo.state().apps, 3);
    let listing = repo.listing();
    assert!(listing.get("org.example.old").is_none(), "taken away");
    assert_eq!(listing.get("org.example.fresh").unwrap().name, "Fresh");
    assert_eq!(listing.get("org.example.radio").unwrap().summary, "Listen to more stations");
    let radio = repo.app("org.example.radio").unwrap();
    assert_eq!(radio.offered().iter().map(|v| v.manifest.code).collect::<Vec<_>>(), [40, 30]);
    assert_eq!(index::said(&repo.info().description, "en").unwrap(), "Apps for the tests, a day later.");

    // The same as reading the newer index whole.
    let whole =
        Repo::new("whole", "Example", ADDRESS, &key(), &folder("refresh-whole"), server.clone(), speaking("en"));
    assert_eq!(whole.refresh(false).unwrap(), Refreshed::ReadWhole);
    let mut ids: Vec<String> = whole.listing().rows.iter().map(|row| row.id.clone()).collect();
    ids.sort();
    assert_eq!(ids, ["org.example.fresh", "org.example.notes", "org.example.radio"]);
    for id in &ids {
        assert_eq!(repo.app(id), whole.app(id), "{id}");
        assert_eq!(repo.listing().get(id).map(|row| &row.name), whole.listing().get(id).map(|row| &row.name));
    }
    assert_eq!(repo.info(), whole.info());

    // An older signed entry shown again (a mirror that lags, or a replay): what is
    // here stays.
    server.asked();
    server.becomes(1);
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::Unchanged);
    assert_eq!(server.asked(), ["/entry.jar"]);
    assert_eq!(repo.state().timestamp, 2000);
    assert!(repo.listing().get("org.example.fresh").is_some());
}

#[test]
fn another_language_or_a_state_with_no_list_of_changes_reads_the_index_whole() {
    let (server, cache) = (Server::at(1), folder("language"));
    let language = speaking("en");
    let repo = Repo::new("example", "Example", ADDRESS, &key(), &cache, server.clone(), language.clone());
    repo.refresh(false).unwrap();
    assert_eq!(repo.listing().get("org.example.radio").unwrap().name, "Example Radio");
    server.asked();
    // The person switches to French: the texts kept were chosen for English.
    *language.write().unwrap() = "fr".to_string();
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::ReadWhole);
    assert_eq!(server.asked(), ["/entry.jar (not modified)", "/entry.jar", "/index-v2.json"]);
    assert_eq!(repo.listing().get("org.example.radio").unwrap().name, "Radio Exemple");
    // The same language from another country is no reason to.
    *language.write().unwrap() = "fr-CA".to_string();
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::Unchanged);

    // Kept from a state the repository lists no changes from: whole again.
    let mut state = repo.state();
    state.timestamp = 500;
    std::fs::write(cache.join("repos/example/state.json"), serde_json::to_vec(&state).unwrap()).unwrap();
    server.becomes(2);
    server.asked();
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::ReadWhole);
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
}

#[test]
fn a_refused_or_damaged_answer_changes_nothing_that_is_kept() {
    let (server, cache) = (Server::at(1), folder("refused"));
    let repo = repo(&server, &cache, "en");
    repo.refresh(false).unwrap();
    assert!(repo.problem().is_none());

    // Someone else's signature where the repository's should be.
    server.put("entry.jar", OTHER);
    let told = repo.refresh(true).unwrap_err().told("Example");
    assert_eq!(told.summary, "Example's key doesn't match.");
    assert!(told.detail.contains(&key()), "{}", told.detail);
    assert_eq!(repo.problem(), Some(told));
    assert_eq!(repo.state().timestamp, 1000);
    assert_eq!(repo.listing().rows.len(), 3);
    assert!(repo.app("org.example.notes").is_some());

    // The right signature, and an index that is not the one it names.
    server.becomes(2);
    server.put("diff/1000.json", b"{\"packages\": {\"org.example.notes\": null}}");
    let told = repo.refresh(true).unwrap_err().told("Example");
    assert_eq!(told.summary, "Example's list of apps arrived damaged.");
    assert!(told.detail.contains("SHA-256"), "{}", told.detail);
    assert_eq!(told.action, Action::TryAgain);
    assert_eq!(repo.state().timestamp, 1000);
    assert!(repo.app("org.example.notes").is_some());

    // Put right, it is read, and the problem is gone.
    server.becomes(2);
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::CaughtUp);
    assert!(repo.problem().is_none());

    // A first read that is refused keeps nothing at all.
    let never = Repo::new("never", "Never", ADDRESS, &"0".repeat(64), &cache, server.clone(), speaking("en"));
    assert!(never.refresh(false).is_err());
    assert!(!never.kept() && never.listing().rows.is_empty());
}

#[test]
fn a_search_reads_what_is_kept() {
    let (server, cache) = (Server::at(1), folder("search"));
    let repo = repo(&server, &cache, "en");
    repo.refresh(false).unwrap();
    server.asked();
    let found = |query: &str| repo.search(query, 10).into_iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(found("radio"), ["org.example.radio"]);
    assert_eq!(
        found("EXAMPLE"),
        ["org.example.notes", "org.example.radio", "org.example.old"],
        "in the name before in the id only, and the newest change first among equals"
    );
    assert_eq!(found("write down"), ["org.example.notes"], "every word, in the name or the summary");
    assert_eq!(found("example stations"), ["org.example.radio"]);
    assert_eq!(found("org.example.old"), ["org.example.old"], "by its id");
    assert!(found("nothing-like-it").is_empty() && found("  ").is_empty());
    assert_eq!(repo.search("example", 1).len(), 1);
    assert!(server.asked().is_empty(), "no request for any of it");
}

#[test]
fn links_to_repositories_are_read_as_f_droids_clients_read_them() {
    let fp = "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab";
    let upper = fp.to_uppercase();
    let read = |text: &str| link::parse(text).map(|link| (link.address, link.fingerprint));
    let pinned = |address: &str| Some((address.to_string(), Some(fp.to_string())));
    let unpinned = |address: &str| Some((address.to_string(), None));
    assert_eq!(
        read(&format!("fdroidrepos://example.org/fdroid/repo?fingerprint={upper}")),
        pinned("https://example.org/fdroid/repo")
    );
    assert_eq!(
        read(&format!("FDROIDREPOS://example.org/fdroid/repo?FINGERPRINT={upper}")),
        pinned("https://example.org/fdroid/repo")
    );
    assert_eq!(
        read(&format!("fdroidrepo://192.168.1.5:8888/fdroid/repo?fingerprint={fp}")),
        pinned("http://192.168.1.5:8888/fdroid/repo")
    );
    assert_eq!(
        read(&format!("https://fdroid.link/#https://molly.im/fdroid/foss/fdroid/repo?fingerprint={upper}")),
        pinned("https://molly.im/fdroid/foss/fdroid/repo")
    );
    assert_eq!(
        read(&format!("https://fdroid.link/index.html#https://example.org/repo?fingerprint={fp}")),
        pinned("https://example.org/repo")
    );
    assert_eq!(
        read(&format!("https://example.org/fdroid/repo/?fingerprint={fp}&other=1#top")),
        pinned("https://example.org/fdroid/repo")
    );
    assert_eq!(
        read(&format!("https://Example.ORG/apps?fingerprint={fp}")),
        pinned("https://example.org/apps/fdroid/repo")
    );
    assert_eq!(
        read(&format!("https://example.org/fdroid?fingerprint={fp}")),
        pinned("https://example.org/fdroid/repo")
    );
    assert_eq!(read(&format!("https://example.org?fingerprint={fp}")), pinned("https://example.org/fdroid/repo"));
    assert_eq!(read(&format!("https://f-droid.org/archive?fingerprint={fp}")), pinned("https://f-droid.org/archive"));
    assert_eq!(
        read(&format!("https://user:secret@example.org/fdroid/repo?fingerprint={fp}")),
        pinned("https://example.org/fdroid/repo")
    );
    // Without a fingerprint: a link of F-Droid's own kind, or an address that ends
    // as a repository's does.
    assert_eq!(read("fdroidrepos://example.org"), unpinned("https://example.org/fdroid/repo"));
    assert_eq!(read("https://example.org/fdroid/repo"), unpinned("https://example.org/fdroid/repo"));
    assert_eq!(
        read("https://fdroid.link/#https://example.org/fdroid/repo"),
        unpinned("https://example.org/fdroid/repo")
    );
    // Not links to repositories.
    for not in [
        "newpipe",
        "example.org/fdroid/repo",
        "https://example.org/",
        "https://github.com/owner/repo",
        "https://f-droid.org/packages/org.schabi.newpipe",
        "fdroidrepos://example.org/fdroid/repo?fingerprint=abc123",
        "https://example.org/fdroid/repo?fingerprint=not-hex-at-all",
        "https://fdroid.link/#ftp://example.org/fdroid/repo",
        "https://fdroid.link/",
        "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
        "fdroidrepos://exa mple.org/fdroid/repo",
        "fdroidrepos://example.org/../fdroid/repo",
        "",
    ] {
        assert_eq!(read(not), None, "{not}");
    }
    assert_eq!(link::id_for("https://fdroid.example.org/fdroid/repo", fp), "example-org-43238d");
    assert!(crate::model::valid_key(
        SourceKind::Repo,
        &key_in(&link::id_for("https://a.b/repo", fp), "org.example.app")
    ));
}

/// One that somebody shared is read the careful way, all of it, and is the same.
#[test]
fn a_shared_repository_is_read_from_websites_only() {
    let (server, cache) = (Server::at(1), folder("offer-shared"));
    let careful: Arc<dyn Http> = Arc::new(crate::recipe::Websites(server.clone()));
    let offer = look_at("https://repo.example/fdroid/repo", None, &cache, careful, speaking("en")).unwrap();
    assert_eq!((offer.apps, offer.fingerprint), (3, key()));
    assert!(server.asked.lock().unwrap().is_empty(), "nothing by the other road");
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_repository_is_looked_at_before_it_is_added() {
    let (server, cache) = (Server::at(1), folder("offer"));
    let http: Arc<dyn Http> = server.clone();
    // A link with the key: pinned to it.
    let link = format!("fdroidrepos://repo.example/fdroid/repo?fingerprint={}", key().to_uppercase());
    let offer = look_at(&link, None, &cache, http.clone(), speaking("de")).unwrap();
    assert_eq!(offer.name, "Beispiel-Repo", "the repository's own name, in the person's language");
    assert_eq!(offer.description, "Apps for the tests.");
    assert_eq!((offer.address.as_str(), offer.fingerprint.as_str()), (ADDRESS, key().as_str()));
    assert!(offer.pinned_by_link && offer.built_in.is_none());
    assert_eq!(offer.apps, 3);
    assert_eq!(offer.warning, "Apps from this repository aren't checked by Crumpet Market.");
    assert!(offer.detail.contains(&key()) && !offer.detail.contains("named no key"));
    // Agreed to: what the client keeps, and what its Settings page then lists.
    let settings = Settings { added: vec![offer.accept()], ..Default::default() };
    let all = listed(&settings);
    let added = all.last().unwrap();
    assert_eq!(
        (added.name.as_str(), added.on, added.built_in, added.built),
        ("Beispiel-Repo", true, false, Built::NotKnown)
    );
    assert_eq!(added.id, offer.id);
    // Turned down: nothing of it is left.
    assert!(cache.join("repos").join(&offer.id).is_dir());
    forget(&offer, None, &cache, http.clone());
    assert!(!cache.join("repos").join(&offer.id).exists());

    // A link without the key: the one the repository shows is shown, and said to be so.
    let offer = look_at("https://repo.example/fdroid/repo", None, &cache, http.clone(), speaking("en")).unwrap();
    assert!(!offer.pinned_by_link);
    assert_eq!(offer.fingerprint, key());
    assert!(offer.detail.contains("The link named no key"), "{}", offer.detail);

    // A link with another key than the repository signs with.
    let wrong = format!("https://repo.example/fdroid/repo?fingerprint={}", "ab".repeat(32));
    let told = look_at(&wrong, None, &folder("offer-wrong"), http.clone(), speaking("en")).unwrap_err().told("");
    assert_eq!(told.summary, "repo.example's key doesn't match.");
    assert!(told.detail.contains(&"ab".repeat(32)) && told.detail.contains(&key()), "{}", told.detail);
    // Not a link; and a built-in repository under a key that is not its own.
    assert_eq!(
        look_at("newpipe", None, &cache, http.clone(), speaking("en")).unwrap_err().to_string(),
        "That isn't a link to a repository."
    );
    let forged = format!("https://apt.izzysoft.de/fdroid/repo?fingerprint={}", "ab".repeat(32));
    let told = look_at(&forged, None, &cache, http, speaking("en")).unwrap_err().told("");
    assert_eq!(told.summary, "This link's key doesn't match IzzyOnDroid's.");
    assert!(told.detail.contains(&"ab".repeat(32)), "{}", told.detail);
    assert!(server.asked().iter().all(|asked| !asked.contains("izzysoft")), "refused before anything is fetched");
}

#[test]
fn a_repositorys_own_words_are_one_line_each() {
    let info: RepoInfo = serde_json::from_value(serde_json::json!({
        "name": {"en-US": "Workshop\n\napps"},
        "description": {"en-US": format!("Tools.\n\nMore\u{2029}tools.{}", " and more".repeat(100))},
    }))
    .unwrap();
    let (name, description) = of_itself(&info, "en");
    assert_eq!(name, "Workshop apps");
    assert!(description.starts_with("Tools. More tools. and more") && description.chars().count() <= 300);
}

#[test]
fn every_repository_is_listed_by_its_own_name() {
    let all = listed(&Settings::default());
    let on: Vec<&str> = all.iter().filter(|listed| listed.on).map(|listed| listed.name.as_str()).collect();
    assert_eq!(on, ["IzzyOnDroid"], "the others wait for the person to switch them on");
    assert!(all.iter().any(|listed| listed.name == "Guardian Project" && !listed.on));
    for listed in &all {
        assert!(listed.name != "F-Droid" && listed.built_in, "{}", listed.name);
        assert!(
            !listed.about.is_empty() && listed.about.len() < 80 && !listed.about.ends_with('.'),
            "{}",
            listed.about
        );
        assert_eq!(jar::fingerprint(&listed.fingerprint).as_deref(), Some(listed.fingerprint.as_str()));
        assert!(listed.address.starts_with("https://") && !listed.address.ends_with('/'));
        assert!(crate::model::valid_key(SourceKind::Repo, &key_in(&listed.id, "org.example.app")), "{}", listed.id);
        assert_eq!(known::at(&listed.address).map(|known| known.id), Some(listed.id.as_str()));
        assert!(known::by_id(&listed.id).unwrap().confirmed.starts_with("https://"));
    }
    let mut ids: Vec<&str> = all.iter().map(|listed| listed.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "no two share an id");

    // Switched by the person; one added twice, or that is built in, is listed once.
    let added =
        |address: &str| Added { name: "Mine".into(), address: address.into(), fingerprint: "ab".repeat(32), on: true };
    let settings = Settings {
        switched: vec![("izzyondroid".into(), false), ("briar".into(), true)],
        added: vec![
            added("https://mine.example/fdroid/repo"),
            added("https://mine.example/fdroid/repo/"),
            added("https://guardianproject.info/fdroid/repo"),
            Added { fingerprint: "nonsense".into(), ..added("https://other.example/fdroid/repo") },
        ],
    };
    let all = listed(&settings);
    let on: Vec<&str> = all.iter().filter(|listed| listed.on).map(|listed| listed.name.as_str()).collect();
    assert_eq!(on, ["Briar", "Mine"]);
    assert_eq!(all.len(), known::KNOWN.len() + 1);
    assert_eq!(all.last().unwrap().about, ADDED_ABOUT);
}

#[test]
fn an_apps_page_says_who_built_it_and_what_its_repository_holds_against_it() {
    let (server, cache) = (Server::at(1), folder("facts"));
    let repo = repo(&server, &cache, "de");
    repo.refresh(false).unwrap();
    let said = |id: &str| {
        let app = repo.app(id).unwrap();
        anti_features(&app, &repo.info(), "de").into_iter().map(|fact| (fact.mark, fact.text)).collect::<Vec<_>>()
    };
    // Of the version that would be installed: F-Droid's meaning for its own, the
    // repository's own name for one of its own, in the person's language.
    assert_eq!(
        said("org.example.radio"),
        [
            (Mark::Note, "Einhändig schwer zu bedienen.".to_string()),
            (Mark::Note, "Tracks or reports your activity, even if that can be turned off.".to_string()),
        ]
    );
    assert_eq!(said("org.example.old"), [(Mark::Risk, "Has a known security vulnerability.".to_string())]);
    assert!(said("org.example.notes").is_empty());

    // Who built it differs from one repository to the next.
    let all = listed(&Settings::default());
    let lines = |id: &str| who_built(all.iter().find(|listed| listed.id == id).unwrap()).map(|fact| fact.text);
    assert_eq!(lines("izzyondroid")[1], "Its developer builds and signs it. IzzyOnDroid passes the file on unchanged.");
    assert_eq!(lines("f-droid-archive")[1], "F-Droid builds it from source code.");
    assert_eq!(
        lines("bitwarden"),
        ["Bitwarden publishes its own apps here. Nobody else reviews them.", "Bitwarden builds it."]
    );

    // On the page: those two take the places of what is said of repositories in
    // general, and the rest follows the five.
    let listed = all.iter().find(|listed| listed.id == "izzyondroid").unwrap();
    let row = repo.listing().get("org.example.radio").unwrap().clone();
    let app = repo.app("org.example.radio").unwrap();
    let summary = summary_of(&repo, id_in("izzyondroid", "org.example.radio"), &row, &app, Some(&listed.name));
    let mut own = who_built(listed).to_vec();
    own.extend(anti_features(&app, &repo.info(), "en"));
    let facts = crate::safety::of_app(&summary, None, own, "");
    let texts: Vec<&str> = facts.iter().map(|fact| fact.text.as_str()).collect();
    assert!(texts[0].starts_with("IzzyOnDroid scans every file"), "{texts:?}");
    assert!(texts[1].starts_with("Its developer builds and signs it."), "{texts:?}");
    assert_eq!(texts[2], "Crumpet Market checks that the download matches the repository's signed list.");
    assert_eq!(facts[0].about, About::Review);
    assert!(texts.iter().any(|text| text.starts_with("Tracks or reports")), "{texts:?}");
    assert_eq!(crate::merge::source_label(&summary), "IzzyOnDroid", "named for itself, never as F-Droid");
    assert_eq!(summary.id.to_string(), "repo:izzyondroid/org.example.radio");
    assert_eq!(AppId::parse("repo:izzyondroid/org.example.radio"), Some(summary.id.clone()));

    // What counts against an app wherever it is listed.
    let old = repo.app("org.example.old").unwrap();
    let row = repo.listing().get("org.example.old").unwrap().clone();
    let summary = summary_of(&repo, id_in("example", "org.example.old"), &row, &old, None);
    assert_eq!(summary.warning.as_deref(), Some("Has a known security problem"));
    let notes = repo.app("org.example.notes").unwrap();
    let row = repo.listing().get("org.example.notes").unwrap().clone();
    let summary = summary_of(&repo, id_in("example", "org.example.notes"), &row, &notes, None);
    assert_eq!((summary.author.as_str(), summary.version.as_deref()), ("Example Makers", Some("2.0")));
    assert!(!summary.restricted && summary.min_age.is_none(), "nothing is said of who it is for");
    // One its repository marks as not for every eye is not for a family.
    let mut marked = notes.clone();
    for version in marked.versions.values_mut() {
        version.anti_features.insert("NSFW".to_string(), Default::default());
    }
    let summary = summary_of(&repo, id_in("example", "org.example.notes"), &row, &marked, None);
    assert!(summary.restricted && !summary.adult);
    assert_eq!(summary.homepage, "https://notes.example/");
    assert_eq!(summary.icon_url.as_deref(), Some("https://repo.example/fdroid/repo/org.example.notes/en-US/icon.png"));
    assert!(summary.links.contains(&("source", "https://code.example/notes".to_string())));
    assert_eq!(
        pictures_of(&repo, &notes, "de", true),
        ["https://repo.example/fdroid/repo/org.example.notes/en-US/phoneScreenshots/1.png"]
    );
}

#[test]
fn a_file_is_held_against_the_installed_copys_certificate() {
    let (server, cache) = (Server::at(1), folder("signer"));
    let repo = repo(&server, &cache, "en");
    repo.refresh(false).unwrap();
    let notes = repo.app("org.example.notes").unwrap();
    let needs = needs_of(notes.offered()[0]);
    assert_eq!(signer_matches(&"c".repeat(64), &needs), SignerMatch::Same);
    assert_eq!(signer_matches(&"CC:".repeat(32), &needs), SignerMatch::Same, "as Android's settings print it");
    assert_eq!(signer_matches(&"e".repeat(64), &needs), SignerMatch::Different);
    assert_eq!(signer_matches("not known", &needs), SignerMatch::NotKnown);
    let unsigned = AndroidNeeds::default();
    assert_eq!(signer_matches(&"c".repeat(64), &unsigned), SignerMatch::NotKnown);
}

#[test]
fn the_persons_repositories_are_one_source_with_many_names() {
    use crate::source::Source;
    let (server, cache) = (Server::at(1), folder("source"));
    let settings = Settings {
        switched: vec![("izzyondroid".into(), false)],
        added: vec![Added { name: "Example Repo".into(), address: ADDRESS.into(), fingerprint: key(), on: true }],
    };
    let language = speaking("en");
    let set = Arc::new(Set::new(&settings, &cache, server.clone(), language.clone()));
    let phone = Platform::preset("android-arm64").unwrap();
    let source = crate::source::repos::Repositories::new(set.clone(), language, &phone);
    assert!(source.available_on(&phone));
    let mut linux = Platform::preset("linux-x64-debian").unwrap();
    assert!(!source.available_on(&linux));
    linux.linux.as_mut().unwrap().android = true;
    assert!(source.available_on(&linux), "it runs Android apps");
    assert_eq!(source.origins(), ["Example Repo"]);

    let (found, in_full) = source.search_in_full("radio", 10).unwrap();
    assert!(in_full);
    assert_eq!(found.len(), 1);
    let id = link::id_for(ADDRESS, &key());
    assert_eq!(found[0].id.to_string(), format!("repo:{id}/org.example.radio"));
    assert_eq!(found[0].origin.as_deref(), Some("Example Repo"));
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
    source.search("notes", 10).unwrap();
    assert!(server.asked().is_empty(), "a second search asks nothing");

    // On a Linux, what stands in for a phone's home screen is left out here too.
    let on_linux = crate::source::repos::Repositories::new(set.clone(), speaking("en"), &linux);
    assert_eq!(on_linux.search("radio", 10).unwrap().len(), 1);
    let apps = walk(&cache).into_iter().find(|file| file.ends_with("apps.jsonl")).unwrap();
    let as_it_was = std::fs::read_to_string(&apps).unwrap();
    let launcher = as_it_was.replace("\"Multimedia\"", "\"Launcher\"");
    assert_ne!(as_it_was, launcher);
    for (is, there) in [(&launcher, 0), (&as_it_was, 1)] {
        std::fs::write(&apps, is).unwrap();
        let _ = std::fs::remove_file(apps.with_file_name("list.json"));
        let set = Arc::new(Set::new(&settings, &cache, server.clone(), speaking("en")));
        let on = |here: &Platform| crate::source::repos::Repositories::new(set.clone(), speaking("en"), here);
        assert_eq!(on(&linux).search("radio", 10).unwrap().len(), there);
        assert_eq!(on(&phone).search("radio", 10).unwrap().len(), 1);
    }

    let key_of_notes = key_in(&id, "org.example.notes");
    let summary = source.summary(&key_of_notes).unwrap();
    assert_eq!((summary.name.as_str(), summary.license.as_deref()), ("Example Notes", Some("GPL-3.0-only")));
    let releases = source.releases(&key_of_notes).unwrap();
    assert!(releases.iter().all(|release| release.assets.iter().all(|file| file.digest.is_some())));
    assert_eq!(source.about(&key_of_notes).unwrap().as_deref(), Some("Keeps notes.\n\nNothing else."));
    assert_eq!(
        source.safety(&key_of_notes)[0].text,
        "You added this repository. Whoever runs it decides what is in it."
    );
    // Not there, or not a key at all.
    assert!(matches!(source.summary(&key_in(&id, "org.example.none")), Err(Error::NotFound(_))));
    assert!(matches!(source.summary("nowhere/org.example.notes"), Err(Error::NotFound(_))));
    assert!(matches!(source.releases("../etc/passwd"), Err(Error::NotFound(_))));
}

#[test]
fn f_droid_installs_from_its_signed_index_and_searches_its_search_service() {
    use crate::source::fdroid::FDroid;
    use crate::source::Source;
    let (server, cache) = (Server::at(1), folder("fdroid"));
    let search = r#"{"apps": [{"name": "Example Radio", "summary": "Listen to stations",
        "icon": "https://repo.example/fdroid/repo/org.example.radio/en-US/icon.png",
        "url": "https://f-droid.org/en/packages/org.example.radio"}]}"#;
    server
        .files
        .lock()
        .unwrap()
        .insert("https://search.example/search_apps?q=radio".into(), search.as_bytes().to_vec());
    let source = FDroid::with_api(server.clone(), "https://search.example", "https://f-droid.example").with_index_at(
        ADDRESS,
        &key(),
        &cache,
        speaking("en"),
    );
    // A search is the search service's, and fetches nothing of the index.
    let found = source.search("radio", 5).unwrap();
    assert_eq!(found[0].id.to_string(), "fdroid:org.example.radio");
    assert_eq!(server.asked(), ["https://search.example/search_apps?q=radio"]);
    // What would be installed comes from the signed index, with its checksum.
    let releases = source.releases("org.example.radio").unwrap();
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
    let stable = releases.iter().find(|release| !release.prerelease).unwrap();
    assert_eq!(stable.version, "3.0");
    assert_eq!(stable.assets[0].digest.as_deref(), Some(format!("sha256:{}", "3".repeat(64)).as_str()));
    assert_eq!(stable.assets[0].info.as_ref().unwrap().android.as_ref().unwrap().min_sdk, 23);
    // Once the index is here, an app's summary and its anti-features cost no request.
    let summary = source.summary("org.example.radio").unwrap();
    assert_eq!((summary.name.as_str(), summary.version.as_deref()), ("Example Radio", Some("3.0")));
    assert_eq!(summary.homepage, "https://f-droid.org/packages/org.example.radio");
    assert_eq!(source.safety("org.example.radio").len(), 2);
    assert!(server.asked().is_empty());
    // What the index does not have is not offered from anywhere else.
    assert!(matches!(source.releases("org.example.elsewhere"), Err(Error::NotFound(_))));
}

/// Its website and its repository are two things: a category is still filled where only
/// the website does not answer.
#[test]
fn f_droids_categories_come_from_its_index_while_its_website_is_down() {
    use crate::source::fdroid::FDroid;
    use crate::source::Source;
    let (server, cache) = (Server::at(2), folder("website-down"));
    let source = FDroid::with_api(server.clone(), "https://search.example", "https://f-droid.example").with_index_at(
        ADDRESS,
        &key(),
        &cache,
        speaking("en"),
    );
    let pages = "https://f-droid.example/en/categories/";
    let lists = |url: &str, id: &str| {
        let page =
            format!(r#"<a class="package-header" href="/en/packages/{id}/"><h4 class="package-name">App</h4></a>"#);
        server.files.lock().unwrap().insert(format!("{pages}{url}/"), page.into_bytes());
    };
    let names = |key: &str| -> Option<(String, Vec<String>)> {
        let browsed = source.browse(key, None, 9)?;
        Some((browsed.order, browsed.apps.into_iter().map(|app| app.id.key).collect()))
    };
    let from = |order: &str, id: &str| Some((order.to_string(), vec![id.to_string()]));
    lists("cast", "org.example.cast");
    *server.down.lock().unwrap() = Some(format!("{pages}multimedia"));
    let website = "As F-Droid's website lists them";
    assert_eq!(names("video"), from(website, "org.example.cast"), "what answers is all there is before the index is");
    assert!(server.asked().iter().all(|asked| asked.starts_with(pages)), "which a category does not wait for");
    source.index().unwrap().refresh(false).unwrap();
    // One page that fails is enough: the rest of the list would be missing without a word.
    let index = "Recently updated on F-Droid";
    assert_eq!(names("video"), from(index, "org.example.radio"));
    *server.down.lock().unwrap() = Some(pages.to_string());
    server.asked();
    assert_eq!(names("video"), from(index, "org.example.radio"));
    assert_eq!(names("finance"), None);
    // Games are more lists than are read at once: those left are not asked for.
    server.asked();
    assert_eq!(names("games"), None);
    let asked = server.asked().len();
    assert!(asked <= crate::source::LISTS_AT_ONCE, "{asked} pages of a website that is down");
    // The one that changed last comes first, wherever it stands in the index.
    let kept: Vec<String> = source.kept_under(&["Writing", "multimedia"]).into_iter().map(|app| app.id.key).collect();
    assert_eq!(kept, ["org.example.radio", "org.example.notes"]);
    // The website's own list, once it answers again.
    *server.down.lock().unwrap() = None;
    assert_eq!(names("video"), from(website, "org.example.cast"));
}

/// A repository that does not answer is asked once, not by every hit and every page.
#[test]
fn one_that_does_not_answer_is_left_alone_for_a_while() {
    let (server, cache) = (Server::at(1), folder("down"));
    let repo = repo(&server, &cache, "en");
    // Nothing kept: the list that fails its check is not downloaded again by the next page.
    server.put("index-v2.json", b"{}");
    assert!(repo.refresh(false).is_err());
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
    assert!(!repo.due() && !repo.kept());
    assert_eq!(repo.refresh(false).unwrap(), Refreshed::NotDue);
    assert!(repo.not_here_yet().to_string().contains("damaged"), "{}", repo.not_here_yet());
    assert!(server.asked().is_empty());
    // A minute later it is.
    let file = cache.join("repos/example/state.json");
    let set = |change: &dyn Fn(&mut cache::State)| {
        let mut state = repo.state();
        change(&mut state);
        std::fs::write(&file, serde_json::to_vec(&state).unwrap()).unwrap();
    };
    set(&|state| state.tried -= 61);
    server.becomes(1);
    assert_eq!(repo.refresh(false).unwrap(), Refreshed::ReadWhole);
    assert_eq!(repo.state().tried, 0);
    // Kept, due again, and down.
    set(&|state| state.asked -= 5 * 60 * 60);
    server.files.lock().unwrap().clear();
    assert!(repo.due());
    assert!(repo.refresh(false).is_err());
    assert!(!repo.due() && repo.kept() && repo.app("org.example.notes").is_some());
    set(&|state| state.tried -= 11 * 60);
    assert!(repo.due());
    // A clock that was ahead does not keep it from being asked for ever.
    set(&|state| (state.asked, state.tried) = (state.asked + (1 << 32), 0));
    assert!(repo.due());
}

/// A client makes a new catalog when a setting changes, while the old one still reads.
#[test]
fn two_at_once_on_one_folder_read_it_once() {
    let (server, cache) = (Server::at(1), folder("twice"));
    let repos: Vec<Repo> = (0..4).map(|_| repo(&server, &cache, "en")).collect();
    std::thread::scope(|scope| {
        for repo in &repos {
            scope.spawn(|| repo.refresh(false).unwrap());
        }
    });
    assert_eq!(server.asked(), ["/entry.jar", "/index-v2.json"]);
    assert!(repos.iter().all(|repo| repo.listing().rows.len() == 3));
    // One of them brings it up to date: the others read the new list.
    server.becomes(2);
    repos[0].refresh(true).unwrap();
    assert!(repos[1].listing().get("org.example.fresh").is_some());
    assert!(repos[1].app("org.example.fresh").is_some());
}

/// The texts of a new language come apart from what the person is doing, and an old
/// signed list is not taken for them.
#[test]
fn a_new_language_is_read_aside() {
    let (server, cache) = (Server::at(2), folder("aside"));
    let language = speaking("en");
    let repo = Arc::new(Repo::new("example", "Example", ADDRESS, &key(), &cache, server.clone(), language.clone()));
    repo.refresh(false).unwrap();
    server.asked();
    *language.write().unwrap() = "fr".to_string();
    let settle = || {
        for _ in 0..500 {
            if repo.state().language == "fr" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    // An older entry shown again: refused in every language.
    server.becomes(1);
    assert_eq!(repo.refresh(true).unwrap(), Refreshed::Unchanged);
    assert_eq!((repo.state().timestamp, repo.state().language.as_str()), (2000, "en"));
    server.becomes(2);
    server.asked();
    repo.follow_language();
    repo.follow_language();
    settle();
    assert_eq!(repo.state().language, "fr");
    assert_eq!(repo.listing().get("org.example.radio").unwrap().name, "Radio Exemple");
    assert_eq!(server.asked().iter().filter(|asked| asked.contains("index-v2")).count(), 1);
    repo.follow_language();
    assert!(server.asked().is_empty(), "it speaks French already");
}

/// A repository and its archive: one host, one key, two repositories.
#[test]
fn a_repository_and_its_archive_are_two() {
    let (server, cache) = (Server::at(1), folder("archive"));
    let http: Arc<dyn Http> = server.clone();
    let archive = "https://repo.example/fdroid/archive";
    {
        let mut files = server.files.lock().unwrap();
        files.insert(format!("{archive}/entry.jar"), ENTRY_2.to_vec());
        files.insert(format!("{archive}/index-v2.json"), INDEX_2.to_vec());
    }
    let one = look_at(ADDRESS, None, &cache, http.clone(), speaking("en")).unwrap();
    let mut settings = Settings { added: vec![one.accept()], ..Default::default() };
    let set = Set::new(&settings, &cache, http.clone(), speaking("en"));
    let two = look_at(archive, Some(&set), &cache, http.clone(), speaking("en")).unwrap();
    assert_eq!(one.id, link::id_for(ADDRESS, &key()), "one that is there keeps its id");
    assert_ne!(one.id, two.id);
    assert_eq!(set.get(&one.id).unwrap().1.state().timestamp, 1000, "the first one's list is its own");
    // Turned down: the second goes. Looked at again, though it is there: it stays.
    let again = look_at(ADDRESS, Some(&set), &cache, http.clone(), speaking("en")).unwrap();
    forget(&two, Some(&set), &cache, http.clone());
    forget(&again, Some(&set), &cache, http.clone());
    assert!(cache.join("repos").join(&one.id).exists() && !cache.join("repos").join(&two.id).exists());
    // Both added: each under its own id, which is a good one, also once the first is gone.
    settings.added.push(two.accept());
    let set = Set::new(&settings, &cache, http.clone(), speaking("en"));
    assert_eq!(set.get(&one.id).unwrap().0.address, ADDRESS);
    assert_eq!(set.get(&two.id).unwrap().0.address, archive);
    assert!(crate::model::valid_key(SourceKind::Repo, &key_in(&two.id, "org.example.app")));
    settings.added.remove(0);
    let set = Set::new(&settings, &cache, http, speaking("en"));
    assert_eq!(set.get(&two.id).unwrap().0.address, archive);
}

#[test]
fn a_repository_that_was_never_reached_is_told() {
    use crate::source::Source;
    let (server, cache) = (Server::at(1), folder("unreached"));
    let away =
        Added { name: "Away".into(), address: "https://away.example/fdroid/repo".into(), fingerprint: key(), on: true };
    let one = Added { name: "Example Repo".into(), address: ADDRESS.into(), ..away.clone() };
    let settings = Settings { switched: vec![("izzyondroid".into(), false)], added: vec![one, away] };
    let set = Arc::new(Set::new(&settings, &cache, server, speaking("en")));
    let phone = Platform::preset("android-arm64").unwrap();
    let source = crate::source::repos::Repositories::new(set, speaking("en"), &phone);
    let (found, in_full) = source.search_in_full("radio", 10).unwrap();
    assert_eq!((found.len(), in_full), (1, false));
}

#[test]
fn an_added_repository_is_not_shown_under_a_known_ones_name() {
    let named = |name: &str| {
        let added = Added {
            name: name.into(),
            address: "https://apps.example/fdroid/repo".into(),
            fingerprint: key(),
            on: true,
        };
        listed(&Settings { added: vec![added], ..Default::default() }).pop().unwrap().name
    };
    assert_eq!(named("F-Droid"), "F-Droid (apps.example)");
    assert_eq!(named("f droid"), "f droid (apps.example)");
    assert_eq!(named("IzzyOnDroid Repo"), "IzzyOnDroid Repo (apps.example)");
    assert_eq!(named("F-Droid (apps.example)"), "F-Droid (apps.example)", "said once");
    assert_eq!(named("Our apps"), "Our apps");
}

/// What a Linux that runs Android apps through Teacake lists of them: those with a file for
/// it that do something there. On a TV, those made for a controller or for Android TV.
#[test]
fn a_linux_lists_only_the_apps_it_has_a_file_for() {
    use crate::source::fdroid::FDroid;
    let (server, cache) = (Server::at(1), folder("teacake"));
    let from = |here: &Platform| {
        FDroid::with_api(server.clone(), "https://search.example", "https://f-droid.example")
            .with_index_at(ADDRESS, &key(), &cache, speaking("en"))
            .through_teacake(here)
    };
    let pc = Platform::preset("linux-x64-arch").unwrap();
    let source = from(&pc);
    source.index().unwrap().refresh(true).unwrap();
    // The two apps with a file, one of them for a controller. (Its list of what a search
    // needs is made again from this.)
    let dir = walk(&cache).into_iter().find(|file| file.ends_with("apps.jsonl")).unwrap();
    let apps = std::fs::read_to_string(&dir).unwrap();
    let write = |apps: &str| {
        std::fs::write(&dir, apps).unwrap();
        let _ = std::fs::remove_file(dir.with_file_name("list.json"));
    };
    let made_for = |feature: &str| {
        let changed = apps.replace("android.hardware.camera", feature);
        assert_ne!(apps, changed);
        changed
    };
    write(&made_for("android.hardware.gamepad"));
    let hits = ["org.example.notes", "org.example.radio", "org.example.old", "org.example.unknown"];
    let listed = |here: &Platform| {
        let hits = hits.map(|key| AppSummary::new(AppId::new(SourceKind::FDroid, key), key)).to_vec();
        from(here).listed(hits).into_iter().map(|app| app.id.key).collect::<Vec<_>>()
    };
    assert_eq!(listed(&pc), ["org.example.notes", "org.example.radio", "org.example.old"]);
    let tv = Platform { form_factor: crate::platform::FormFactor::Tv, ..pc.clone() };
    assert_eq!(listed(&tv), ["org.example.notes"]);
    // Without Flatpak too.
    let mut without = pc.clone();
    without.linux.as_mut().unwrap().flatpak = false;
    assert_eq!(listed(&without).len(), 3, "Flatpak can be had: the page says so");
    // What stands in for a phone's home screen does nothing here.
    write(&apps.replace("\"Multimedia\"", "\"Launcher\""));
    assert_eq!(listed(&pc), ["org.example.notes", "org.example.old"]);
    let _ = std::fs::remove_dir_all(&cache);
}

/// Every file below a folder.
fn walk(folder: &std::path::Path) -> Vec<PathBuf> {
    let inside = std::fs::read_dir(folder).unwrap().flatten().map(|entry| entry.path());
    inside.flat_map(|path| if path.is_dir() { walk(&path) } else { vec![path] }).collect()
}

/// IzzyOnDroid's own names for its categories file an app as well as F-Droid's do.
#[test]
fn an_app_is_filed_by_the_names_of_either_repository() {
    let filed = |said: &str| {
        let mut app = AppSummary::new(AppId::parse("repo:izzyondroid/org.example.app").unwrap(), "App");
        super::file_under(&mut app, &[said.to_string()]);
        app.categories
    };
    for name in crate::categories::map::IZZY {
        assert!(!filed(name).is_empty(), "{name}");
    }
    assert_eq!((filed("Money"), filed("money"), filed("Games")), (vec!["finance"], vec!["finance"], vec!["games"]));
    assert!(filed("Something of its own").is_empty());
}
