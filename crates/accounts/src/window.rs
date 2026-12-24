//! A store's own sign-in page, in a small window beside the app that asked for it.
//!
//! The window is a program of its own (`crumpet-fetch-signin`), started here: it shows
//! the store's page, and writes one line when the person has signed in. What that line
//! holds is for `steam_account` and `gog_account` to read; the person's password is
//! typed into the store's page and never comes here.

use crumpet_fetch::error::{Error, Result};
use std::io::Read;
use std::path::Path;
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
pub struct SignInWindow(Mutex<Option<Child>>);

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
        SignInWindow(Mutex::new(None))
    }

    /// Close it, if it is open.
    pub fn close(&self) {
        if let Some(mut window) = self.0.lock().unwrap().take() {
            let _ = window.kill();
            let _ = window.wait();
        }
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
}
