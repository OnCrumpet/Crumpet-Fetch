use super::*;
use std::sync::Mutex;

/// Hands out the installer, and nothing else.
struct Net;
impl Http for Net {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, to: &Path, _: &mut Progress) -> Result<String> {
        assert_eq!(url, INSTALLER);
        std::fs::write(to, "installer")?;
        Ok(String::new())
    }
}

/// A folder in which this puts what Scoop would, as its scripts do on a real Windows:
/// they end well whether or not they did what was asked.
struct Windows {
    dir: PathBuf,
    said: Mutex<Vec<String>>,
    /// What a program's own version is in its list, once the list is here.
    newest: &'static str,
    /// The program is open: it is neither updated nor taken off.
    open: bool,
    /// Its installer does nothing.
    broken: bool,
    /// The person presses Stop while it is asked for this.
    stopped: &'static str,
}

impl Windows {
    fn new(test: &str) -> Windows {
        let dir = std::env::temp_dir().join(format!("crumpet-scoop-install-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Windows { dir, said: Mutex::default(), newest: "2.0", open: false, broken: false, stopped: "none" }
    }

    fn root(&self) -> PathBuf {
        self.dir.join("scoop")
    }

    fn put(&self, name: &str, list: &str, version: &str) {
        let here = self.root().join("apps").join(name).join("current");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(here.join("scoop-manifest.json"), format!("{{\"version\": \"{version}\"}}")).unwrap();
        std::fs::write(here.join("scoop-install.json"), format!("{{\"bucket\": \"{list}\"}}")).unwrap();
    }

    fn list(&self, list: &str) {
        let folder = self.root().join("buckets").join(list).join("bucket");
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["harbor", "quay"] {
            std::fs::write(folder.join(format!("{name}.json")), format!("{{\"version\": \"{}\"}}", self.newest))
                .unwrap();
        }
    }

    fn run(&self, script: &Path, words: &[&str]) -> Result<()> {
        let script = script.file_name().unwrap().to_string_lossy().into_owned();
        let own = script.starts_with("scoop-install-");
        self.said.lock().unwrap().push(format!("{} {}", if own { "installer" } else { "scoop" }, words.join(" ")));
        match words {
            [first, ..] if *first == self.stopped => return Err(Error::Cancelled),
            _ if self.broken => {}
            ["bucket", "rm", list] => std::fs::remove_dir_all(self.root().join("buckets").join(list)).unwrap(),
            ["-RunAsAdmin"] => {
                self.put("scoop", "", "0.5");
                let bin = self.root().join("apps/scoop/current/bin");
                std::fs::create_dir_all(&bin).unwrap();
                std::fs::write(bin.join("scoop.ps1"), "").unwrap();
                self.list("main");
            }
            ["install", "--no-update-scoop", "main/git"] => self.put("git", "main", "2.60"),
            ["bucket", "add", list] => self.list(list),
            ["install", key] => {
                let (list, name) = key.split_once('/').unwrap();
                self.put(name, list, self.newest);
            }
            ["update", name] if !self.open => {
                let (_, list) = installed_at(&self.root(), name).unwrap();
                self.put(name, &list.unwrap(), self.newest);
            }
            ["uninstall", name] if !self.open => {
                std::fs::remove_dir_all(self.root().join("apps").join(name)).unwrap();
            }
            _ => {}
        }
        Ok(())
    }

    fn install(&self, key: &str) -> Result<()> {
        let run = |script: &Path, words: &[&str], _: &mut Progress| self.run(script, words);
        Scoop { root: self.root(), run: &run, git: false }.install(&Net, &self.dir.join("cache"), key, &mut |_, _| true)
    }

    fn uninstall(&self, name: &str) -> Result<()> {
        let run = |script: &Path, words: &[&str], _: &mut Progress| self.run(script, words);
        Scoop { root: self.root(), run: &run, git: false }.uninstall(name, &mut |_, _| true)
    }

    fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.said.lock().unwrap())
    }
}

#[test]
fn on_a_computer_without_scoop_it_is_set_up_with_what_it_needs() {
    let windows = Windows::new("first");
    windows.install("extras/harbor").unwrap();
    let first = [
        "installer -RunAsAdmin",
        "scoop install --no-update-scoop main/git",
        "scoop bucket add extras",
        "scoop install extras/harbor",
    ];
    assert_eq!(windows.said(), first);
    assert_eq!(installed_at(&windows.root(), "harbor"), Some(("2.0".into(), Some("extras".into()))));
    assert_eq!(std::fs::read_dir(windows.dir.join("cache")).unwrap().count(), 0, "the installer is not kept");

    // The next is asked for from its list as it is now, and nothing is set up again.
    windows.install("extras/quay").unwrap();
    assert_eq!(windows.said(), ["scoop update", "scoop install extras/quay"]);
}

#[test]
fn a_program_scoop_has_is_brought_up_to_date() {
    let mut windows = Windows::new("update");
    windows.install("extras/harbor").unwrap();
    windows.put("harbor", "extras", "1.0");
    windows.said();
    windows.install("extras/harbor").unwrap();
    assert_eq!(windows.said(), ["scoop update", "scoop update harbor"]);

    // One that is open stays as it was, and Scoop ends well: not called updated.
    windows.put("harbor", "extras", "1.0");
    windows.open = true;
    let why = windows.install("extras/harbor").unwrap_err().told("Harbor");
    assert!(why.detail.contains("kept version 1.0"), "{why:?}");
}

/// The power went while a list was being fetched: its folder is there, and nothing in it.
#[test]
fn a_list_that_is_only_half_there_is_fetched_again() {
    let windows = Windows::new("half");
    windows.install("extras/harbor").unwrap();
    std::fs::remove_dir_all(windows.root().join("buckets/extras/bucket")).unwrap();
    windows.said();
    windows.install("extras/quay").unwrap();
    assert_eq!(
        windows.said(),
        ["scoop update", "scoop bucket rm extras", "scoop bucket add extras", "scoop install extras/quay"]
    );
}

/// A list that only lacks the program is as good as it was: Scoop has the rest from it.
#[test]
fn a_list_that_lacks_a_program_is_left_as_it_is() {
    let windows = Windows::new("lacks");
    windows.install("extras/harbor").unwrap();
    std::fs::remove_file(windows.root().join("buckets/extras/bucket/quay.json")).unwrap();
    windows.said();
    let why = windows.install("extras/quay").unwrap_err().told("Quay");
    assert!(why.detail.contains("does not have it"), "{why:?}");
    assert_eq!(windows.said(), ["scoop update"]);
    assert!(windows.root().join("buckets/extras/bucket/harbor.json").is_file());
}

#[test]
fn stop_stops_it_and_a_git_that_did_not_come_is_said() {
    let mut windows = Windows::new("stop");
    windows.install("extras/harbor").unwrap();
    windows.said();
    windows.stopped = "update";
    assert!(matches!(windows.install("extras/quay"), Err(Error::Cancelled)));
    assert_eq!(windows.said(), ["scoop update"], "and nothing is installed after it");

    // Scoop itself is there, and its git did not arrive.
    windows.stopped = "none";
    std::fs::remove_dir_all(windows.root().join("apps/git")).unwrap();
    windows.broken = true;
    let why = windows.install("extras/quay").unwrap_err().told("Quay");
    assert!(why.detail.contains("could not set up git"), "{why:?}");
}

#[test]
fn a_program_of_the_same_name_from_another_list_is_not_taken_for_it() {
    let windows = Windows::new("same-name");
    windows.install("extras/harbor").unwrap();
    let why = windows.install("versions/harbor").unwrap_err().told("Harbor");
    assert!(why.summary.starts_with("Uninstall the harbor you have from Scoop"), "{why:?}");
}

#[test]
fn what_scoop_did_not_do_is_not_called_done() {
    let mut windows = Windows::new("broken");
    windows.broken = true;
    let why = windows.install("extras/harbor").unwrap_err().told("Harbor");
    assert_eq!(why.summary, "Scoop could not be set up, so nothing was installed.");

    windows.broken = false;
    windows.install("extras/harbor").unwrap();
    windows.open = true;
    assert_eq!(windows.uninstall("harbor").unwrap_err().told("Harbor").summary, "Harbor is still on this device");
    windows.open = false;
    windows.uninstall("harbor").unwrap();
    windows.said();
    windows.uninstall("harbor").unwrap();
    assert!(windows.said().is_empty(), "it is gone already");

    windows.broken = true;
    assert!(windows.install("extras/harbor").is_err());
    assert!(windows.install("extras/harbor;calc").is_err() && windows.install("harbor").is_err());
}
