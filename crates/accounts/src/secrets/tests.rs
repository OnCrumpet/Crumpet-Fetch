use super::*;
use crumpet_fetch::error::Error;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A keyring that is a list in memory, and can be made to refuse.
#[derive(Default)]
struct Pretend {
    kept: Mutex<BTreeMap<String, String>>,
    locked: Mutex<bool>,
    full: Mutex<bool>,
    /// How long each answer takes, and how many were asked for.
    slow: Mutex<std::time::Duration>,
    asked: Mutex<u32>,
    /// Waits for its password: no change is made until this is false again. (Linux's
    /// answers what it holds of a name without its password, if that is nothing.)
    waits: (Mutex<bool>, std::sync::Condvar),
    /// Done once, in the middle of the next look.
    during_a_look: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Pretend {
    fn has(&self, name: &str) -> Option<String> {
        self.kept.lock().unwrap().get(name).cloned()
    }
    fn refused(&self) -> Result<()> {
        *self.asked.lock().unwrap() += 1;
        let wait = *self.slow.lock().unwrap();
        std::thread::sleep(wait);
        match *self.locked.lock().unwrap() {
            true => Err(Error::Unsupported("locked".into())),
            false => Ok(()),
        }
    }
}

impl Vault for Pretend {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.refused()?;
        let has = self.has(name);
        if let Some(meanwhile) = self.during_a_look.lock().unwrap().take() {
            meanwhile();
        }
        Ok(has)
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.refused()?;
        drop(self.waits.1.wait_while(self.waits.0.lock().unwrap(), |waits| *waits).unwrap());
        if *self.full.lock().unwrap() {
            return Err(Error::Unsupported("full".into()));
        }
        self.kept.lock().unwrap().insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn forget(&self, name: &str) -> Result<()> {
        self.refused()?;
        drop(self.waits.1.wait_while(self.waits.0.lock().unwrap(), |waits| *waits).unwrap());
        self.kept.lock().unwrap().remove(name);
        Ok(())
    }
}

fn signed_in() -> SignIns {
    SignIns {
        github_token: "gh-token".into(),
        qbittorrent_password: "torrent-word".into(),
        keys_id: "dark".into(),
        ..Default::default()
    }
}

const SOON: std::time::Duration = std::time::Duration::from_secs(5);

/// A keeper over a pretend keyring, with the settings read as a start would.
fn started(keyring: &Arc<Pretend>, state: &mut SignIns) -> Keeper {
    let keeper = Keeper::new(keyring.clone());
    keeper.fill(state, SOON);
    keeper
}

#[test]
fn with_a_keyring_sign_ins_leave_the_settings_file_and_come_back_from_the_keyring() {
    let keyring = Arc::new(Pretend::default());
    // As read from a settings file written before there was a keyring.
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.github_token, "gh-token", "what the file says stands");
    assert_eq!(keyring.has("github-token"), None, "reading changes nothing");
    assert!(keeper.moving(), "and whoever read it is told to save once, so that it moves");

    let written = keeper.stow(&state);
    // Not in what goes to disk, and nothing else is touched.
    assert_eq!(written.github_token, "");
    assert_eq!(written.qbittorrent_password, "");
    assert_eq!(written.keys_id, "dark");
    let text = serde_json::to_string(&written).unwrap();
    assert!(!text.contains("gh-token") && !text.contains("torrent-word"), "{text}");
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));
    assert_eq!(keyring.has("indexers-key"), None, "one that was never set is not made");
    assert!(keeper.all_in_keyring() && !keeper.moving() && !keeper.in_trouble());
    // The state in memory is as it was: the rest of Crumpet Market still finds the token.
    assert_eq!(state.github_token, "gh-token");

    // The next start: read from disk without them, filled from the keyring.
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(read.github_token, "gh-token");
    assert_eq!(read.qbittorrent_password, "torrent-word");
    assert!(keeper.all_in_keyring() && !keeper.moving());
}

#[test]
fn an_ordinary_save_does_not_ask_the_keyring_anything() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    let asked = *keyring.asked.lock().unwrap();
    // Something else changes, many times over.
    for n in 0..20 {
        state.keys_id = format!("theme {n}");
        let written = keeper.stow(&state);
        assert_eq!(written.github_token, "", "still left out of the file");
    }
    assert_eq!(*keyring.asked.lock().unwrap(), asked, "the keyring is asked only when a sign-in changes");
    // A new token is one such change, and only it is put.
    state.github_token = "newer".into();
    keeper.stow(&state);
    assert_eq!(*keyring.asked.lock().unwrap(), asked + 1);
    assert_eq!(keyring.has("github-token").as_deref(), Some("newer"));
}

#[test]
fn signing_out_removes_it_from_the_keyring_and_a_locked_keyring_loses_nothing() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);

    // The keyring is locked at the next start: nothing can be read.
    *keyring.locked.lock().unwrap() = true;
    let mut state = SignIns::default();
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.github_token, "", "signed out for now");
    assert!(keeper.in_trouble() && !keeper.all_in_keyring());
    // Unlocked later the same run, and something else is saved: empty did not mean
    // signed out, so what the keyring holds stays.
    *keyring.locked.lock().unwrap() = false;
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));

    // Read properly, then the person signs out of GitHub: that one is forgotten.
    let keeper = started(&keyring, &mut state);
    state.github_token.clear();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token"), None);
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));
}

#[test]
fn a_sign_out_the_keyring_could_not_be_told_of_is_finished_at_the_next_start() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    // The keyring locks; the person signs out of GitHub.
    *keyring.locked.lock().unwrap() = true;
    state.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "it could not be told");
    assert_eq!(written.signed_out, ["github-token"], "so the settings remember it is owed");
    assert!(keeper.in_trouble());
    // And every save after still says so, until it is done.
    assert_eq!(keeper.stow(&state).signed_out, ["github-token"]);

    // The next start, unlocked: forgotten there, and the person stays signed out.
    *keyring.locked.lock().unwrap() = false;
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(read.github_token, "", "not signed in again by what the keyring held");
    assert_eq!(keyring.has("github-token"), None);
    assert!(read.signed_out.is_empty() && keeper.stow(&read).signed_out.is_empty());
    assert_eq!(read.qbittorrent_password, "torrent-word", "the others are as they were");
}

#[test]
fn signing_in_and_out_again_after_an_unread_start_is_a_real_sign_out() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    // Locked at the start, so unread; unlocked while Crumpet Market runs.
    *keyring.locked.lock().unwrap() = true;
    let mut state = SignIns::default();
    let keeper = started(&keyring, &mut state);
    *keyring.locked.lock().unwrap() = false;
    // The person signs in afresh, then out.
    state.github_token = "second".into();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("second"));
    state.github_token.clear();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token"), None, "signed out means gone from the keyring");
}

#[test]
fn a_sign_in_the_keyring_will_not_take_stays_in_the_settings_file_and_is_not_asked_about_again() {
    let keyring = Arc::new(Pretend::default());
    *keyring.full.lock().unwrap() = true;
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    let written = keeper.stow(&state);
    assert_eq!(written.github_token, "gh-token", "never lost: the file keeps it");
    assert_eq!(keyring.has("github-token"), None);
    assert!(keeper.in_trouble());
    let asked = *keyring.asked.lock().unwrap();
    assert_eq!(keeper.stow(&state).github_token, "gh-token");
    assert_eq!(*keyring.asked.lock().unwrap(), asked, "not tried again at every save");
}

#[test]
fn a_keyring_that_does_not_answer_is_not_waited_for() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    // It now waits on a password prompt nobody answers.
    *keyring.slow.lock().unwrap() = std::time::Duration::from_secs(4);
    let began = std::time::Instant::now();
    let mut read = SignIns::default();
    let keeper = Keeper::new(keyring.clone());
    keeper.fill(&mut read, std::time::Duration::from_millis(200));
    assert!(began.elapsed() < std::time::Duration::from_secs(2), "{:?}", began.elapsed());
    assert_eq!(read.github_token, "", "signed out for this run");
    assert!(keeper.in_trouble());
    keeper.stow(&read);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "and nothing it holds is touched");
}

#[test]
fn a_keyring_that_hangs_holds_a_save_up_once_and_nothing_lands_out_of_order() {
    let keyring = Arc::new(Pretend::default());
    let mut state = SignIns::default();
    let mut keeper = Keeper::new(keyring.clone());
    keeper.patience = std::time::Duration::from_millis(150);
    keeper.fill(&mut state, SOON);
    // The keyring starts waiting on its prompt; the person signs in to two things.
    *keyring.slow.lock().unwrap() = std::time::Duration::from_millis(900);
    state.github_token = "first".into();
    state.qbittorrent_password = "word".into();
    let began = std::time::Instant::now();
    let written = keeper.stow(&state);
    assert!(
        began.elapsed() < std::time::Duration::from_millis(600),
        "waited for once, not twice: {:?}",
        began.elapsed()
    );
    assert_eq!(written.github_token, "first", "kept in the file meanwhile");
    assert_eq!(written.qbittorrent_password, "word");
    assert!(keeper.in_trouble());
    // They sign out of GitHub while it still hangs: the keyring cannot be told, so
    // that is owed; and the call given up on lands afterwards all the same.
    state.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(written.signed_out, ["github-token"]);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    assert_eq!(keyring.has("github-token").as_deref(), Some("first"), "the late call did land");
    // The next start finishes the sign-out: what landed late does not sign them in.
    *keyring.slow.lock().unwrap() = std::time::Duration::ZERO;
    let mut read = written.clone();
    started(&keyring, &mut read);
    assert_eq!(read.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
    assert_eq!(read.qbittorrent_password, "word", "and the other is still theirs");
}

#[test]
fn signed_in_again_before_an_owed_sign_out_was_carried_out_the_new_sign_in_stands() {
    let keyring = Arc::new(Pretend::default());
    keyring.kept.lock().unwrap().insert("github-token".into(), "old".into());
    // As a settings file says after signing out with the keyring away, then in again.
    let mut state =
        SignIns { signed_out: vec!["github-token".into()], github_token: "new".into(), ..Default::default() };
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.github_token, "new", "the file's own is not dropped");
    assert_eq!(keyring.has("github-token"), None, "the old one is forgotten");
    assert!(keeper.moving() && state.signed_out.is_empty());
    let written = keeper.stow(&state);
    assert_eq!((written.github_token.as_str(), keyring.has("github-token").as_deref()), ("", Some("new")));
    assert!(keeper.all_in_keyring());
}

#[test]
fn a_changed_sign_in_the_keyring_refuses_is_kept_in_the_file_and_signing_out_still_clears_the_old_one() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    // The keyring fills up; the token is replaced by a newer one.
    *keyring.full.lock().unwrap() = true;
    state.github_token = "newer".into();
    let written = keeper.stow(&state);
    assert_eq!(written.github_token, "newer", "in the file, since the keyring would not take it");
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "the old one is still there");
    // Signing out removes the old one too: nothing is left to sign them in again.
    state.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(written.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
    assert!(written.signed_out.is_empty());
}

#[test]
fn signed_out_of_while_the_keyring_was_away_it_does_not_sign_in_again_when_the_keyring_is_back() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));

    // A start with no keyring: a file for a vault. The person signs in, then out.
    let dir = std::env::temp_dir().join(format!("bilby-secrets-away-{}", std::process::id()));
    let file: Arc<dyn Vault> = Arc::new(FileVault::new(dir.join("secrets.json")));
    let mut away = SignIns::default();
    let keeper = Keeper::new(file);
    keeper.fill(&mut away, SOON);
    away.github_token = "typed while away".into();
    assert_eq!(keeper.stow(&away).github_token, "typed while away", "the file is the private file");
    away.github_token.clear();
    let written = keeper.stow(&away);
    assert_eq!(written.signed_out, ["github-token"]);

    // The keyring is back: its older token does not sign the person in again.
    let mut back = written.clone();
    started(&keyring, &mut back);
    assert_eq!(back.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
}

#[test]
fn without_a_keyring_the_settings_file_is_the_private_file_and_nothing_moves() {
    let dir = std::env::temp_dir().join(format!("bilby-secrets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = Arc::new(FileVault::new(dir.join("secrets.json")));
    assert_eq!(file.place(), Place::File);
    let mut state = signed_in();
    let keeper = Keeper::new(file.clone());
    keeper.fill(&mut state, SOON);
    assert_eq!(state, signed_in(), "read as it is");
    let written = keeper.stow(&state);
    assert_eq!(written, state, "and written as it is");
    assert!(!keeper.all_in_keyring() && !keeper.in_trouble() && !keeper.moving());
    assert!(!dir.join("secrets.json").exists(), "and no second file is made for them");

    // What is given to the file itself (a store's sign-in) is kept, privately.
    file.set("gog", "token one").unwrap();
    file.set("epic", "token two").unwrap();
    assert_eq!(file.get("gog").unwrap().as_deref(), Some("token one"));
    assert_eq!(file.get("itch").unwrap(), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("secrets.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    file.forget("gog").unwrap();
    file.forget("gog").unwrap();
    assert_eq!(file.get("gog").unwrap(), None);
    file.forget("epic").unwrap();
    assert!(!dir.join("secrets.json").exists(), "nothing left to keep, no file left behind");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_entry_has_a_name_a_person_would_know_in_their_keyrings_list() {
    // These words are what the keyring finds an entry by: reworded, every sign-in
    // kept under the old words would be left behind. They do not change.
    assert_eq!(label("github-token"), "GitHub sign-in");
    assert_eq!(label("qbittorrent-password"), "qBittorrent password");
    assert_eq!(label("indexers-key"), "Prowlarr or Jackett key");
    assert_eq!(label("gog"), "GOG sign-in");
    assert_eq!(label(ITCH_TO_FORGET), "itch.io sign-out", "in the keyring's own list it is said in words");
    assert_eq!(label("something-else"), "something-else", "a name not listed is shown as it is");
}

#[test]
fn a_system_without_a_keyring_is_offered_the_ones_it_can_install_its_own_desktops_first() {
    use crumpet_fetch::model::SourceKind;
    use crumpet_fetch::platform::Platform;
    let names = |preset: &str, sources: &[SourceKind], plasma: bool| {
        let platform = Platform::preset(preset).unwrap();
        keyring_apps(sources, &platform, plasma).iter().map(|app| app.id.to_string()).collect::<Vec<_>>()
    };
    let arch = [SourceKind::Pacman, SourceKind::Flathub];
    assert_eq!(names("linux-x64-arch", &arch, false), ["pacman:gnome-keyring", "pacman:keepassxc", "pacman:kwallet"]);
    assert_eq!(names("linux-x64-arch", &arch, true), ["pacman:kwallet", "pacman:gnome-keyring", "pacman:keepassxc"]);
    // Debian has no checked name for KWallet: it is not guessed at.
    assert_eq!(names("linux-x64-debian", &[SourceKind::Apt], true), ["apt:gnome-keyring", "apt:keepassxc"]);
    // With Flathub alone, the one that is there.
    assert_eq!(names("linux-x64-fedora", &[SourceKind::Flathub], false), ["flathub:org.keepassxc.KeePassXC"]);
    // Windows, a Mac and a phone bring their own.
    assert!(names("windows-x64", &[SourceKind::Winget], false).is_empty());
    assert!(names("android-arm64", &[SourceKind::FDroid], false).is_empty());
}

#[test]
fn a_stores_key_is_kept_by_name_and_signing_out_forgets_it_now_or_at_the_next_start() {
    let keyring = Arc::new(Pretend::default());
    let mut state = SignIns::default();
    let keeper = started(&keyring, &mut state);
    assert_eq!(keeper.take(GOG), None);
    keeper.put(GOG, "gog-key").unwrap();
    assert_eq!(keyring.has("gog").as_deref(), Some("gog-key"));
    assert_eq!(keeper.take(GOG).as_deref(), Some("gog-key"));
    let text = serde_json::to_string(&keeper.stow(&state)).unwrap();
    assert!(!text.contains("gog-key"), "never in the settings file: {text}");
    assert_eq!(label(GOG), "GOG sign-in");

    // A keyring that will not take it, and no private file beside it: an error, so the person is not half signed in.
    *keyring.full.lock().unwrap() = true;
    assert!(keeper.put(GOG, "other").is_err());
    *keyring.full.lock().unwrap() = false;

    // Signed out while the keyring is locked: owed, and not offered meanwhile.
    *keyring.locked.lock().unwrap() = true;
    keeper.forget(GOG);
    let written = keeper.stow(&state);
    assert_eq!(written.signed_out, ["gog"]);
    assert_eq!(keeper.take(GOG), None);
    *keyring.locked.lock().unwrap() = false;
    assert_eq!(keeper.take(GOG), None, "not even once the keyring answers again");
    // The next start forgets it.
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(keyring.has("gog"), None);
    assert!(keeper.stow(&read).signed_out.is_empty());

    // Without a keyring it is kept in the private file, and forgotten from there.
    let dir = std::env::temp_dir().join(format!("bilby-secrets-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let keeper = Keeper::new(Arc::new(FileVault::new(dir.join("secrets.json"))));
    keeper.put(GOG, "gog-key").unwrap();
    assert!(std::fs::read_to_string(dir.join("secrets.json")).unwrap().contains("gog-key"));
    keeper.forget(GOG);
    assert!(!dir.join("secrets.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A start with the keyring there, or away, over the same private file.
fn start(keyring: Option<&Arc<Pretend>>, dir: &Path, state: &mut SignIns) -> Keeper {
    let file = FileVault::new(dir.join("secrets.json"));
    let keeper = match keyring {
        Some(keyring) => Keeper::new(Arc::new(Together::new(keyring.clone(), file))),
        None => Keeper::new(Arc::new(file)),
    };
    keeper.fill(state, SOON);
    keeper
}

fn empty(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-secrets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_keyring_installed_later_takes_the_stores_keys_out_of_the_private_file() {
    let (dir, keyring) = (empty("later"), Arc::new(Pretend::default()));
    let mut state = SignIns::default();
    let keeper = start(None, &dir, &mut state);
    keeper.put(GOG, "gog-key").unwrap();
    keeper.put(STEAM_KEY, "steam-key").unwrap();

    // It is there and locked: nothing is lost, the person stays signed in, and it is
    // not said that all is in the keyring.
    *keyring.locked.lock().unwrap() = true;
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!(keeper.take(GOG).as_deref(), Some("gog-key"));
    assert!(!keeper.all_in_keyring() && keeper.in_trouble());

    *keyring.locked.lock().unwrap() = false;
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!(keyring.has(STEAM_KEY).as_deref(), Some("steam-key"), "each moves at the start, asked for or not");
    assert!(!dir.join("secrets.json").exists(), "and nothing of them stays in the file");
    assert_eq!(keeper.take(GOG).as_deref(), Some("gog-key"));
    assert!(keeper.all_in_keyring() && !keeper.in_trouble());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signing_out_clears_the_keyring_and_the_private_file_whichever_was_in_use() {
    let (dir, keyring) = (empty("both"), Arc::new(Pretend::default()));
    // Left in the file while the keyring takes nothing: signing out still clears it.
    let mut state = SignIns::default();
    start(None, &dir, &mut state).put(GOG, "in the file").unwrap();
    *keyring.locked.lock().unwrap() = true;
    let keeper = start(Some(&keyring), &dir, &mut state);
    keeper.forget(GOG);
    assert!(!dir.join("secrets.json").exists());
    assert_eq!(keeper.stow(&state).signed_out, ["gog"], "the keyring is still to be told");
    *keyring.locked.lock().unwrap() = false;

    // Kept in the keyring, and signed out of in a session where none answers.
    keyring.set(GOG, "in the keyring").unwrap();
    let mut state = SignIns::default();
    let keeper = start(None, &dir, &mut state);
    keeper.forget(GOG);
    let mut state = keeper.stow(&state);
    assert_eq!(keeper.owed(), state.signed_out);
    // Another start without it changes nothing of that.
    let keeper = start(None, &dir, &mut state);
    let mut state = keeper.stow(&state);
    assert_eq!(keyring.has(GOG).as_deref(), Some("in the keyring"));
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!((keyring.has(GOG), keeper.take(GOG)), (None, None));
    assert!(keeper.stow(&state).signed_out.is_empty() && keeper.all_in_keyring());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signed_in_again_without_the_keyring_the_newer_sign_in_stands() {
    let (dir, keyring) = (empty("again"), Arc::new(Pretend::default()));
    keyring.set(GOG, "old").unwrap();
    let mut state = SignIns::default();
    let keeper = start(None, &dir, &mut state);
    keeper.forget(GOG);
    let mut state = keeper.stow(&state);
    // Signed in by another Crumpet app, which wrote the file and not this list.
    start(None, &dir, &mut SignIns::default()).put(GOG, "new").unwrap();
    let keeper = start(None, &dir, &mut state);
    assert_eq!(keeper.take(GOG).as_deref(), Some("new"), "the file says what is signed in to");
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!(keeper.take(GOG).as_deref(), Some("new"));
    assert_eq!(keyring.has(GOG).as_deref(), Some("new"));

    // A file an earlier version left behind, whose person has signed in again with the
    // keyring since: that sign-in stands, and the old key goes from the file.
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secrets.json"), r#"{"gog":"from long ago","steam-web-api-key":"only here"}"#).unwrap();
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    assert_eq!(keeper.take(GOG).as_deref(), Some("new"));
    assert_eq!(keeper.take(STEAM_KEY).as_deref(), Some("only here"), "what only the file had is brought");
    assert!(!dir.join("secrets.json").exists() && keeper.all_in_keyring());
    let _ = std::fs::remove_dir_all(&dir);
}

impl Pretend {
    fn wait_for_password(&self) {
        *self.waits.0.lock().unwrap() = true;
    }

    /// The person types it, and what was waiting for it is done.
    fn password_typed(&self, keeper: &mut Keeper) {
        *self.waits.0.lock().unwrap() = false;
        self.waits.1.notify_all();
        let until = std::time::Instant::now() + SOON * 2;
        let under_way = || {
            let stuck = keeper.stuck.lock().unwrap();
            stuck.as_ref().is_some_and(|done| !done.load(std::sync::atomic::Ordering::SeqCst))
        };
        while under_way() {
            assert!(std::time::Instant::now() < until, "the keyring's work never ended");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        keeper.patience = SOON;
    }
}

/// How long a keyring is waited for that will not answer.
const BRIEFLY: std::time::Duration = std::time::Duration::from_millis(50);

/// A start on a computer that logs in by itself: its keyring waits for its password.
fn start_waiting(keyring: &Arc<Pretend>, dir: &Path, state: &mut SignIns) -> Keeper {
    keyring.wait_for_password();
    let file = FileVault::new(dir.join("secrets.json"));
    let mut keeper = Keeper::new(Arc::new(Together::new(keyring.clone(), file)));
    keeper.patience = BRIEFLY;
    // (Long enough for what it does answer, on a slow computer too.)
    keeper.fill(state, std::time::Duration::from_secs(1));
    keeper
}

/// The same, with the password asked for only at the first change.
fn asking(name: &str) -> (PathBuf, Arc<Pretend>, Keeper) {
    let (dir, keyring) = (empty(name), Arc::new(Pretend::default()));
    let mut keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    keeper.patience = BRIEFLY;
    keyring.wait_for_password();
    (dir, keyring, keeper)
}

#[test]
fn a_keyring_waiting_for_its_password_does_not_cost_the_person_their_sign_in() {
    let (dir, keyring, mut keeper) = asking("asking");
    keeper.put(EPIC, "session").unwrap();
    assert_eq!(keeper.take(EPIC).as_deref(), Some("session"), "signed in at once");
    assert!(keeper.in_trouble(), "and it is said where it is");
    // The person types the password after all: it moves, without another start.
    keyring.password_typed(&mut keeper);
    assert_eq!(keyring.has(EPIC).as_deref(), Some("session"));
    assert!(!dir.join("secrets.json").exists());
    assert_eq!(keeper.take(EPIC).as_deref(), Some("session"));
    assert!(keeper.all_in_keyring());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_password_typed_late_does_not_bring_an_older_session_back() {
    let (dir, keyring, mut keeper) = asking("late");
    keeper.put(EPIC, "first").unwrap();
    // Epic gives another each time one is used.
    keeper.put(EPIC, "second").unwrap();
    keyring.password_typed(&mut keeper);
    assert_eq!(keyring.has(EPIC).as_deref(), Some("first"), "the late answer did land");
    assert_eq!(keeper.take(EPIC).as_deref(), Some("second"));
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    assert_eq!((keyring.has(EPIC).as_deref(), keeper.take(EPIC).as_deref()), (Some("second"), Some("second")));
    assert!(!dir.join("secrets.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_waiting_in_the_private_file_is_used_at_every_start_until_the_password_is_typed() {
    let (dir, keyring, mut keeper) = asking("starts");
    keeper.put(EPIC, "old").unwrap();
    // (That copy is closed before anybody types it.)
    *keyring.full.lock().unwrap() = true;
    keyring.password_typed(&mut keeper);
    *keyring.full.lock().unwrap() = false;

    let mut keeper = start_waiting(&keyring, &dir, &mut SignIns::default());
    assert_eq!(keeper.take(EPIC).as_deref(), Some("old"), "signed in, though the keyring says nothing");
    // Signed in anew while the old one is on its way into the keyring.
    keeper.put(EPIC, "new").unwrap();
    keyring.password_typed(&mut keeper);
    assert_eq!(keyring.has(EPIC).as_deref(), Some("old"), "the late answer did land");
    assert_eq!(keeper.take(EPIC).as_deref(), Some("new"));
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    assert_eq!((keyring.has(EPIC).as_deref(), keeper.take(EPIC).as_deref()), (Some("new"), Some("new")));
    assert!(keeper.all_in_keyring());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_from_an_earlier_version_leaves_the_file_only_while_it_is_still_that_one() {
    let (dir, keyring) = (empty("unmarked"), Arc::new(Pretend::default()));
    keyring.set(EPIC, "the keyring's").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secrets.json"), r#"{"epic":"from long ago"}"#).unwrap();
    /// A keyring during whose answer the other Crumpet app is signed in to.
    struct Meanwhile(Arc<Pretend>, PathBuf);
    impl Vault for Meanwhile {
        fn place(&self) -> Place {
            Place::Keyring
        }
        fn get(&self, name: &str) -> Result<Option<String>> {
            FileVault::new(self.1.clone()).set(name, "new")?;
            self.0.get(name)
        }
        fn set(&self, name: &str, value: &str) -> Result<()> {
            self.0.set(name, value)
        }
        fn forget(&self, name: &str) -> Result<()> {
            self.0.forget(name)
        }
    }
    let file = || FileVault::new(dir.join("secrets.json"));
    let slow = Meanwhile(keyring.clone(), dir.join("secrets.json"));
    Together::new(Arc::new(slow), file()).take_over().unwrap();
    assert_eq!(Together::new(keyring, file()).get(EPIC).unwrap().as_deref(), Some("new"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signed_out_while_the_keyring_waits_nothing_stays_in_the_private_file_or_comes_back() {
    let (dir, keyring, mut keeper) = asking("out");
    keeper.put(EPIC, "session").unwrap();
    keeper.forget(EPIC);
    assert!(!dir.join("secrets.json").exists(), "gone now, not at the next start");
    assert_eq!(keeper.take(EPIC), None);
    let mut state = keeper.stow(&SignIns::default());
    assert_eq!(state.signed_out, ["epic"]);
    keyring.password_typed(&mut keeper);
    assert!(keyring.has(EPIC).is_some(), "the late answer did land");
    // A start with no keyring at all in between does not settle it.
    let keeper = start(None, &dir, &mut state);
    let mut state = keeper.stow(&state);
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!((keyring.has(EPIC), keeper.take(EPIC)), (None, None));
    assert!(keeper.stow(&state).signed_out.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signed_in_again_after_signing_out_while_the_keyring_waits_the_new_sign_in_stands() {
    let (dir, keyring, mut keeper) = asking("in-again");
    keeper.put(EPIC, "first").unwrap();
    keeper.forget(EPIC);
    keeper.put(EPIC, "second").unwrap();
    assert_eq!(keeper.take(EPIC).as_deref(), Some("second"));
    let mut state = keeper.stow(&SignIns::default());
    assert!(state.signed_out.is_empty());
    keyring.password_typed(&mut keeper);
    let keeper = start(Some(&keyring), &dir, &mut state);
    assert_eq!((keyring.has(EPIC).as_deref(), keeper.take(EPIC).as_deref()), (Some("second"), Some("second")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_on_its_way_to_the_keyring_when_the_person_signs_out_is_not_kept() {
    let (dir, keyring, mut keeper) = asking("on-its-way");
    keeper.patience = std::time::Duration::from_secs(1);
    let renewed = std::thread::scope(|scope| {
        let asked = *keyring.asked.lock().unwrap();
        let renewing = scope.spawn(|| keeper.put(EPIC, "renewed"));
        while *keyring.asked.lock().unwrap() == asked {
            std::thread::yield_now();
        }
        keeper.forget(EPIC);
        renewing.join().unwrap()
    });
    assert!(matches!(renewed, Err(Error::Cancelled)), "{renewed:?}");
    assert!(!dir.join("secrets.json").exists());
    assert_eq!(keeper.owed(), ["epic"]);
    keyring.password_typed(&mut keeper);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn whoever_would_renew_a_key_finds_the_person_signed_out_before_the_keyring_has_answered() {
    let (dir, keyring) = (empty("renewing"), Arc::new(Pretend::default()));
    let mut keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    keeper.put(EPIC, "session").unwrap();
    keeper.patience = std::time::Duration::from_secs(1);
    keyring.wait_for_password();
    std::thread::scope(|scope| {
        let asked = *keyring.asked.lock().unwrap();
        let signing_out = scope.spawn(|| keeper.forget(EPIC));
        while *keyring.asked.lock().unwrap() == asked {
            std::thread::yield_now();
        }
        assert_eq!(keeper.owed(), ["epic"], "written down while the keyring still waits");
        assert_eq!(keeper.look(EPIC), Some(None), "not \"could not be asked\"");
        signing_out.join().unwrap();
    });
    assert_eq!((keeper.look(EPIC), keeper.owed()), (Some(None), vec!["epic".to_string()]));
    keyring.password_typed(&mut keeper);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_looked_for_while_the_person_signs_out_is_not_handed_out() {
    let (dir, keyring) = (empty("looked-for"), Arc::new(Pretend::default()));
    let keeper = Arc::new(start(Some(&keyring), &dir, &mut SignIns::default()));
    keeper.put(EPIC, "session").unwrap();
    let (signing_out, written) = (keeper.clone(), std::sync::mpsc::channel());
    let other = Arc::new(Mutex::new(None));
    let started = other.clone();
    *keyring.during_a_look.lock().unwrap() = Some(Box::new(move || {
        let asked = signing_out.clone();
        *started.lock().unwrap() = Some(std::thread::spawn(move || asked.forget(EPIC)));
        while signing_out.owed().is_empty() {
            std::thread::yield_now();
        }
        written.0.send(()).unwrap();
    }));
    assert_eq!(keeper.look(EPIC), Some(None));
    written.1.try_recv().unwrap();
    let signing_out = other.lock().unwrap().take().unwrap();
    signing_out.join().unwrap();
    assert_eq!((keyring.has(EPIC), keeper.owed()), (None, vec![]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_looked_for_is_not_handed_out_after_a_sign_out_that_is_over_already() {
    let (dir, keyring) = (empty("over-already"), Arc::new(Pretend::default()));
    let keeper = Arc::new(start(Some(&keyring), &dir, &mut SignIns::default()));
    keeper.put(EPIC, "session").unwrap();
    // (Signing out waits its turn with the keyring; what is left of one that is over is
    // that it was counted.)
    let signed_out = keeper.clone();
    *keyring.during_a_look.lock().unwrap() = Some(Box::new(move || {
        *signed_out.forgotten.lock().unwrap().entry(EPIC).or_default() += 1;
    }));
    assert_eq!(keeper.look(EPIC), Some(None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_renewed_from_before_a_sign_out_is_not_kept_and_a_new_sign_in_is() {
    let (dir, keyring) = (empty("renewed"), Arc::new(Pretend::default()));
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    keeper.put(EPIC, "first").unwrap();
    let before = keeper.sign_outs(EPIC);
    keeper.put_since(EPIC, "second", before).unwrap();
    assert_eq!(keeper.take(EPIC).as_deref(), Some("second"));
    keeper.forget(EPIC);
    let renewed = keeper.put_since(EPIC, "third", before);
    assert!(matches!(renewed, Err(Error::Cancelled)), "{renewed:?}");
    assert_eq!((keyring.has(EPIC), keeper.look(EPIC)), (None, Some(None)));
    keeper.put(EPIC, "in again").unwrap();
    assert_eq!(keeper.take(EPIC).as_deref(), Some("in again"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_renewed_key_whose_turn_comes_after_the_sign_out_does_not_reach_the_keyring() {
    /// Does something once, before a key is on its way to the keyring: the private file is
    /// asked for first.
    struct Before(Together, Mutex<Option<Box<dyn FnOnce() + Send>>>);
    impl Vault for Before {
        fn place(&self) -> Place {
            self.0.place()
        }
        fn get(&self, name: &str) -> Result<Option<String>> {
            self.0.get(name)
        }
        fn set(&self, name: &str, value: &str) -> Result<()> {
            self.0.set(name, value)
        }
        fn forget(&self, name: &str) -> Result<()> {
            self.0.forget(name)
        }
        fn aside(&self) -> Option<&FileVault> {
            let first = self.1.lock().unwrap().take();
            if let Some(first) = first {
                first();
            }
            self.0.aside()
        }
    }
    let (dir, keyring) = (empty("its-turn"), Arc::new(Pretend::default()));
    let file = FileVault::new(dir.join("secrets.json"));
    let vault = Arc::new(Before(Together::new(keyring.clone(), file), Mutex::default()));
    let keeper = Arc::new(Keeper::new(vault.clone()));
    keeper.put(EPIC, "session").unwrap();
    let signed_out = keeper.clone();
    *vault.1.lock().unwrap() = Some(Box::new(move || signed_out.forget(EPIC)));
    let renewed = keeper.put_since(EPIC, "renewed", keeper.sign_outs(EPIC));
    assert!(matches!(renewed, Err(Error::Cancelled)), "{renewed:?}");
    assert_eq!((keyring.has(EPIC), keeper.owed()), (None, vec![]));
    assert!(!dir.join("secrets.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_locked_keyring_is_asked_once_for_a_sign_in_and_takes_it_at_the_next_start() {
    let (dir, keyring) = (empty("refuses"), Arc::new(Pretend::default()));
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    *keyring.locked.lock().unwrap() = true;
    keeper.put(EPIC, "first").unwrap();
    let asked = *keyring.asked.lock().unwrap();
    keeper.put(EPIC, "second").unwrap();
    assert_eq!(keeper.take(EPIC).as_deref(), Some("second"));
    assert_eq!(*keyring.asked.lock().unwrap(), asked, "its password box is not shown each time");
    *keyring.locked.lock().unwrap() = false;
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    assert_eq!(keyring.has(EPIC).as_deref(), Some("second"));
    assert!(!dir.join("secrets.json").exists() && keeper.all_in_keyring());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_an_unlocked_keyring_takes_replaces_the_older_key_in_the_private_file() {
    let (dir, keyring) = (empty("replaces"), Arc::new(Pretend::default()));
    start(None, &dir, &mut SignIns::default()).put(EPIC, "old").unwrap();
    let both = Together::new(keyring.clone(), FileVault::new(dir.join("secrets.json")));
    both.set(EPIC, "new").unwrap();
    assert!(both.waiting().is_empty());
    assert_eq!(both.get(EPIC).unwrap().as_deref(), Some("new"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_key_neither_the_keyring_nor_the_private_file_takes_is_an_error() {
    let (dir, keyring) = (empty("neither"), Arc::new(Pretend::default()));
    // (A folder where the file should be.)
    std::fs::create_dir_all(dir.join("secrets.json").join("in the way")).unwrap();
    let keeper = start(Some(&keyring), &dir, &mut SignIns::default());
    *keyring.locked.lock().unwrap() = true;
    assert!(keeper.put(EPIC, "session").is_err());
    assert_eq!(keeper.take(EPIC), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_store_signed_out_of_with_the_keyring_locked_is_forgotten_once_it_opens() {
    for store in [GOG, EPIC, AMAZON, ITCH, ITCH_TO_FORGET, ADDED_STORES] {
        let keyring = Arc::new(Pretend::default());
        let keeper = started(&keyring, &mut SignIns::default());
        keeper.put(store, "a key").unwrap();
        *keyring.locked.lock().unwrap() = true;
        keeper.forget(store);
        let mut read = keeper.stow(&SignIns::default());
        *keyring.locked.lock().unwrap() = false;
        started(&keyring, &mut read);
        assert_eq!(keyring.has(store), None, "{store}");
    }
}
