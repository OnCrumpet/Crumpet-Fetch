//! A store's own sign-in page, in a small window beside the app that asked for it.
//!
//! The window is a program of its own (`crumpet-fetch-signin`), started here: it shows
//! the store's page, and writes one line when the person has signed in. What that line
//! holds is for `steam_account` and `gog_account` to read; the person's password is
//! typed into the store's page and never comes here.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::turn::Turn;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// What the program is called where it is a file of its own.
const PROGRAM: &str = "crumpet-fetch-signin";

/// What the window is called, in the words of the app that opens it: the window has only
/// English of its own, and this is all it says itself. The rest is the store's page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Titles {
    /// While it is open.
    pub window: String,
    /// While someone has to sign in before what it was opened for (posting a review) can
    /// go on.
    pub sign_in_first: String,
}

/// The sign-in window while it is open, so that it can be closed from the app. One for
/// each app: a second sign-in closes the first.
#[derive(Debug, Default)]
pub struct SignInWindow(Mutex<Option<Child>>, Mutex<()>);

/// How long a window's folder is tried to be removed: on Windows its web engine goes on
/// using it for a moment after the window is gone, and until then it cannot go.
const GOING: std::time::Duration = std::time::Duration::from_secs(8);

/// Beside a window's folder: whoever was signed in there has signed out, and the folder
/// is still to go.
fn to_forget(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push("-to-forget"); // (not shown)
    folder.with_file_name(name)
}

/// Beside a window's folder: a sign-in was begun on it, and nobody is known to have signed in.
/// What else a store's page is opened for with nobody signed in under Settings (a review is
/// posted there) leaves a session too, which the person goes on using.
fn begun_there(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push("-begun"); // (not shown)
    folder.with_file_name(name)
}

/// A sign-in is about to begin on this folder. (On a session that is there already it leaves
/// nothing that was not there before.)
pub fn begin(folder: &Path) -> Result<()> {
    match session_kept(folder) {
        true => Ok(()),
        false => crumpet_fetch::library::write_private(&begun_there(folder), b""),
    }
}

/// Is what the window holds there left from a sign-in that did not come to its end?
pub fn was_begun(folder: &Path) -> bool {
    begun_there(folder).exists()
}

/// That sign-in is over: somebody signed in, or what it left is gone.
pub fn ended(folder: &Path) {
    let _ = std::fs::remove_file(begun_there(folder));
}

/// The session there is not for whoever comes next: it goes before a window opens on it, and
/// at the next start (see [`SignInWindow::settle`]).
pub fn must_go(folder: &Path) -> Result<()> {
    crumpet_fetch::library::write_private(&to_forget(folder), b"")
}

/// Whoever signs in to a store holds this from before its page opens until the account is
/// kept, or the sign-in came to nothing: so no other Crumpet app takes what is there
/// meanwhile for left over (see [`SignInWindow::came_to_nothing`]). `None` where another
/// attempt has it, which is no reason to wait.
pub fn signing_in(folder: &Path) -> Option<Turn> {
    let _ = folder.parent().map(std::fs::create_dir_all);
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push("-signing-in"); // (not shown)
    Turn::now(&folder.with_file_name(name))
}

/// Does the window still hold a session for this store, as far as can be told without
/// opening it? So whether there is something to sign out of: a review posted with
/// nobody signed in under Settings leaves one too.
pub fn session_kept(folder: &Path) -> bool {
    // (On a Mac the folder is made and stays empty: WebKit keeps the session elsewhere.)
    let used = std::fs::read_dir(folder).is_ok_and(|mut inside| cfg!(target_os = "macos") || inside.next().is_some());
    used && !to_forget(folder).exists()
}

/// The program that shows the window. On Windows and macOS it is the app itself run
/// another way (`--signin`); on Linux it is a separate file beside the app, so that the
/// app starts on systems without the web engine the window needs.
pub fn command() -> Option<Command> {
    let me = std::env::current_exe().ok()?;
    if cfg!(any(windows, target_os = "macos")) {
        let mut command = Command::new(me);
        command.arg("--signin");
        return Some(command);
    }
    // Only the one beside this program, as every package puts it: one found anywhere
    // else on the PATH could be anyone's, and it is shown the person's sign-in.
    let beside = me.parent().map(|dir| dir.join(PROGRAM)).filter(|p| p.is_file());
    beside.map(Command::new)
}

/// A folder for the window's data, private to the person: it holds the store's cookies,
/// which sign in as them, and the files the web engine writes in it take the folder's
/// word for who may look.
pub fn private_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Tell the window what it is called (`crumpet-fetch-signin` reads these).
fn titled(mut command: Command, titles: &Titles) -> Command {
    command.env("CRUMPET_SIGNIN_TITLE", &titles.window);
    command.env("CRUMPET_SIGNIN_TITLE_FIRST", &titles.sign_in_first);
    command
}

fn cannot() -> Error {
    let needs = if cfg!(target_os = "linux") {
        " It needs WebKitGTK (the package libwebkit2gtk-4.1) on this system."
    } else {
        ""
    };
    Error::Unsupported(format!("The sign-in window could not be opened.{needs}"))
}

impl SignInWindow {
    pub const fn new() -> SignInWindow {
        SignInWindow(Mutex::new(None), Mutex::new(()))
    }

    /// Close it, if it is open.
    pub fn close(&self) {
        if let Some(mut window) = self.0.lock().unwrap().take() {
            let _ = window.kill();
            let _ = window.wait();
        }
    }

    /// Signed out of a store (`steam`, `gog`, `epic`), whose window keeps its session in `folder`:
    /// the window is closed and it is noted that the session has to go. Quick, and good
    /// for as long as the note is there; `settle` is what clears it, which can take
    /// a while and is for a job of its own.
    pub fn sign_out(&self, folder: &Path) {
        self.close();
        if folder.exists() {
            let _ = crumpet_fetch::library::write_private(&to_forget(folder), b"");
        }
    }

    /// After a sign-in that failed or was stopped, and at every start, for one the app was
    /// closed in the middle of: with `nobody` signed in to the store, the session its page
    /// left goes, and so does what `forget` clears, or the next person to sign in would come
    /// in as the one before. Not while a sign-in is under way, here or in another Crumpet
    /// app: that one clears up after itself. (A window that is open now is another store's,
    /// and is left alone.)
    pub fn came_to_nothing(
        &self,
        site: &str,
        folder: &Path,
        nobody: impl FnOnce() -> bool,
        forget: impl FnOnce(),
    ) -> Result<()> {
        let Some(_turn) = signing_in(folder) else { return Ok(()) };
        // (Asked now: one that has just ended may have signed somebody in.)
        if !nobody() {
            return Ok(());
        }
        forget();
        if session_kept(folder) {
            crumpet_fetch::library::write_private(&to_forget(folder), b"")?;
        }
        self.settle(site, folder)
    }

    /// Clear a session that was signed out of, if there is one to clear: after
    /// `sign_out`, and at every start, for one that could not go before the app closed.
    /// An error when it is still there; it is tried again before a window opens on it.
    pub fn settle(&self, site: &str, folder: &Path) -> Result<()> {
        if !to_forget(folder).exists() {
            return Ok(());
        }
        // Only a Mac keeps the session anywhere but in the folder.
        let elsewhere = if cfg!(target_os = "macos") { Some(command().ok_or_else(cannot)?) } else { None };
        self.settle_with(elsewhere, site, folder, GOING)
    }

    fn settle_with(
        &self,
        elsewhere: Option<Command>,
        site: &str,
        folder: &Path,
        patience: std::time::Duration,
    ) -> Result<()> {
        let note = to_forget(folder);
        if !note.exists() {
            return Ok(());
        }
        // One at a time, here and in another Crumpet app: a second finds the note gone,
        // and does not remove the folder of someone who has signed in since.
        let _here = self.1.lock().unwrap_or_else(|e| e.into_inner());
        let _other_apps = Turn::wait(&note);
        if !note.exists() {
            return Ok(());
        }
        let still = || {
            Error::Unsupported(
                "The earlier sign-in could not be cleared from this device. Restart the device, then try again.".into(),
            )
        };
        if let Some(mut command) = elsewhere {
            command.arg(format!("{site}-forget")).arg("--data-dir").arg(folder); // (not shown)
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            if !command.status().is_ok_and(|ended| ended.success()) {
                return Err(still());
            }
        }
        let last = std::time::Instant::now() + patience;
        while let Err(e) = std::fs::remove_dir_all(folder) {
            if e.kind() == std::io::ErrorKind::NotFound {
                break;
            }
            if std::time::Instant::now() >= last {
                return Err(still());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Ok(std::fs::remove_file(&note)?)
    }

    /// Show a store's sign-in page (`steam`, `gog`) and wait for the window to hand back
    /// its answer; `None` when it was closed, by the person or from the app.
    pub fn ask(&self, site: &str, data_dir: &Path) -> Result<Option<String>> {
        self.ask_with(command().ok_or_else(cannot)?, site, data_dir)
    }

    /// The same, with the window called as the app says.
    pub fn ask_titled(&self, site: &str, data_dir: &Path, titles: &Titles) -> Result<Option<String>> {
        self.ask_with(titled(command().ok_or_else(cannot)?, titles), site, data_dir)
    }

    fn ask_with(&self, mut command: Command, site: &str, data_dir: &Path) -> Result<Option<String>> {
        // While it is open, no other Crumpet app takes what is there for left over. (A sign-in
        // has this already.)
        let _turn = signing_in(data_dir);
        // Signed out before, and the session could not be cleared then: never shown to
        // whoever signs in next.
        self.settle(store_of(site), data_dir)?;

        // Asking Steam again, unseen: never in place of a window the person is using. That
        // one is left alone, and this waits for another time.
        let unseen = site == "steam-refresh"; // (not shown)

        // The key's window ends with 5 when Steam did not answer in time.
        let quiet = unseen || site.starts_with("steam-key-");
        private_folder(data_dir)?;
        command.arg(site).arg("--data-dir").arg(data_dir);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // Looked at, started and noted under one hold of the lock: no other window can
        // come between, and each knows its own by its number.
        let (mut said, own) = {
            let mut open = self.0.lock().unwrap();
            if unseen && open.is_some() {
                return Err(Error::Cancelled);
            }
            // One sign-in window at a time: starting another closes the first.
            if let Some(mut first) = open.take() {
                let _ = first.kill();
                let _ = first.wait();
            }
            let mut window = command.spawn().map_err(|_| cannot())?;
            let said = window.stdout.take();
            let own = window.id();
            *open = Some(window);
            (said, own)
        };
        let mut line = String::new();
        if let Some(out) = said.as_mut() {
            let _ = out.read_to_string(&mut line);
        }
        // Its own, if it is still the one noted. Gone, or another in its place, means it
        // was closed from the app: the same as the person closing it. (For one nobody
        // sees, that is a sign-in being started: not "nobody signed in".)
        let mine = {
            let mut open = self.0.lock().unwrap();
            match open.as_ref().is_some_and(|window| window.id() == own) {
                true => open.take(),
                false => None,
            }
        };
        let Some(mut window) = mine else {
            return if unseen { Err(Error::Cancelled) } else { Ok(None) };
        };
        match window.wait()?.code() {
            Some(0) if !line.trim().is_empty() => Ok(Some(line)),
            // Closed by the person; or, unseen, Steam said nobody is signed in any more.
            Some(3) | Some(4) => Ok(None),
            // Unseen, and no answer in time (no network, Steam away): nothing is known.
            Some(5) if quiet => Err(Error::Network("Steam did not answer.".into())), // (not shown)
            _ => Err(cannot()),
        }
    }
}

/// Whose session a page of the window is part of: "post-gog" is GOG's.
fn store_of(site: &str) -> &'static str {
    ["gog", "epic", "amazon"].into_iter().find(|store| site.contains(store)).unwrap_or("steam")
    // (not shown)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A stand-in for the window: a shell doing `what`.
    fn window(what: &str) -> Command {
        let mut command = Command::new("sh");
        command.arg("-c").arg(what).arg("sh");
        command
    }
    fn folder(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("crumpet-window-{name}-{}", std::process::id()))
    }

    #[test]
    fn what_the_window_hands_back_is_the_answer_and_closing_it_is_none() {
        let (dir, windows) = (folder("answers"), SignInWindow::new());
        let ask = |what: &str, site: &str| windows.ask_with(window(what), site, &dir);
        assert_eq!(ask("echo \"$1 $2\"", "gog").unwrap().as_deref(), Some("gog --data-dir\n"));
        assert_eq!(ask("exit 3", "gog").unwrap(), None);
        assert!(matches!(ask("exit 1", "gog"), Err(Error::Unsupported(_))), "it could not be shown");
        assert!(matches!(ask("exit 5", "steam-refresh"), Err(Error::Network(_))));
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "nobody else may look at what the page keeps");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_window_is_called_what_the_app_calls_it() {
        let (dir, windows) = (folder("titles"), SignInWindow::new());
        let titles = Titles { window: "Bei GOG anmelden".into(), sign_in_first: "Erst anmelden".into() };
        let said = window("echo \"$CRUMPET_SIGNIN_TITLE, $CRUMPET_SIGNIN_TITLE_FIRST\"");
        let said = windows.ask_with(titled(said, &titles), "gog", &dir).unwrap();
        assert_eq!(said.as_deref(), Some("Bei GOG anmelden, Erst anmelden\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closed_from_the_app_it_is_as_if_the_person_closed_it() {
        let (dir, windows) = (folder("closed"), Arc::new(SignInWindow::new()));
        let asking = {
            let (windows, dir) = (windows.clone(), dir.clone());
            std::thread::spawn(move || windows.ask_with(window("exec sleep 30"), "steam", &dir))
        };
        while windows.0.lock().unwrap().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Asked again unseen, it is not put in the place of the one being used.
        assert!(matches!(windows.ask_with(window("echo no"), "steam-refresh", &dir), Err(Error::Cancelled)));
        windows.close();
        assert_eq!(asking.join().unwrap().unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sign_in_that_came_to_nothing_leaves_no_session_and_touches_nobody_elses() {
        let (dir, windows) = (folder("nothing"), Arc::new(SignInWindow::new()));
        let cookies = dir.join("cookies");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&cookies, "half a sign-in").unwrap();
        // One that goes on, in another app: what is there is that one's.
        let turn = signing_in(&dir);
        assert!(turn.is_some() && signing_in(&dir).is_none());
        windows.came_to_nothing("epic", &dir, || panic!("not asked"), || panic!("not forgotten")).unwrap();
        drop(turn);
        // Somebody is signed in.
        windows.came_to_nothing("epic", &dir, || false, || panic!("not forgotten")).unwrap();
        assert!(cookies.exists());
        // Nobody is; and the window of another store, opened meanwhile, stays.
        let other = folder("nothing-other");
        let asking = {
            let (windows, other) = (windows.clone(), other.clone());
            std::thread::spawn(move || windows.ask_with(window("exec sleep 30"), "gog", &other))
        };
        while windows.0.lock().unwrap().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut forgotten = false;
        if !cfg!(target_os = "macos") {
            windows.came_to_nothing("epic", &dir, || true, || forgotten = true).unwrap();
            assert!(forgotten && !dir.exists());
        }
        assert!(windows.0.lock().unwrap().is_some(), "the other store's window is still open");
        windows.close();
        asking.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_session_signed_out_of_goes_and_is_not_shown_to_the_next_person() {
        let (dir, windows) = (folder("signed-out"), SignInWindow::new());
        let short = std::time::Duration::ZERO;
        let cookies = dir.join("cookies");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(session_kept(&dir), cfg!(target_os = "macos"), "nothing in it: no session, but for a Mac");
        std::fs::write(&cookies, "signed in").unwrap();
        assert!(session_kept(&dir));
        windows.settle_with(None, "steam", &dir, short).unwrap();
        assert!(cookies.exists(), "nobody signed out: left alone");

        windows.sign_out(&dir);
        assert!(!session_kept(&dir), "signed out from this moment on");
        // Where the system keeps it elsewhere, that has to be done first.
        assert!(windows.settle_with(Some(window("exit 6")), "steam", &dir, short).is_err());
        assert!(cookies.exists() && !session_kept(&dir), "still to be done");
        windows.settle_with(Some(window("[ \"$1\" = steam-forget ]")), "steam", &dir, short).unwrap();
        assert!(!dir.exists() && !to_forget(&dir).exists());

        // Signed in again: another look does not take that session away.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&cookies, "someone else").unwrap();
        windows.settle_with(None, "steam", &dir, short).unwrap();
        assert!(session_kept(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_folder_in_use_is_waited_for() {
        use std::os::unix::fs::PermissionsExt;
        // (A folder that cannot be emptied stands in for one a web engine holds.)
        let (dir, windows) = (folder("in-use"), SignInWindow::new());
        let inside = dir.join("engine");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(inside.join("lock"), "").unwrap();
        let allow = |mode| std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        if std::fs::write(inside.join("root"), "").is_ok() {
            // Run by root, who may write anywhere: nothing to hold it with.
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        windows.sign_out(&dir);
        assert!(windows.settle_with(None, "gog", &dir, std::time::Duration::ZERO).is_err());
        assert!(!session_kept(&dir));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(300));
                allow(0o700);
            });
            windows.settle_with(None, "gog", &dir, GOING).unwrap();
        });
        assert!(!dir.exists());
    }

    #[test]
    fn each_page_belongs_to_its_own_store() {
        for (site, store) in
            [("amazon", "amazon"), ("epic", "epic"), ("gog", "gog"), ("post-gog", "gog"), ("steam-refresh", "steam")]
        {
            assert_eq!(store_of(site), store, "{site}");
        }
    }
}
