#![cfg(target_os = "linux")]
use super::*;
use std::sync::Mutex;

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

/// A folder in which this puts what Homebrew would.
struct Linux {
    dir: PathBuf,
    said: Mutex<Vec<String>>,
    /// The programs the system has.
    programs: Vec<&'static str>,
    /// What brew is asked for, it does not do.
    broken: bool,
    /// Another package of an Arch waits to be updated.
    ahead: bool,
}

impl Linux {
    fn new(test: &str) -> Linux {
        let dir = std::env::temp_dir().join(format!("crumpet-brew-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Linux { dir, said: Mutex::default(), programs: vec!["git", "curl", "apt-get"], broken: false, ahead: false }
    }

    fn cellar(&self, name: &str) -> PathBuf {
        self.dir.join("home/.linuxbrew/Cellar").join(name)
    }

    fn put(&self, name: &str, version: &str) {
        std::fs::create_dir_all(self.cellar(name).join(version)).unwrap();
        std::fs::write(self.cellar(name).join(version).join("INSTALL_RECEIPT.json"), "{}").unwrap();
    }

    fn run(&self, program: &Path, words: &[&str]) -> Result<()> {
        let words: Vec<&str> = words.iter().copied().filter(|word| *word != MAKE_ROOM).collect();
        let short = |word: &str| word.replace(&self.dir.display().to_string(), "");
        self.said.lock().unwrap().push(short(&format!("{} {}", program.display(), words.join(" "))));
        let program = words.iter().position(|word| !word.contains('=')).unwrap();
        match &words[program + 1..] {
            // (Asked of one that is behind, it ends badly; "2.0" is the newest.)
            ["outdated", "--formula", name] => match installed_at(&self.dir.join("home/.linuxbrew"), name) {
                Some(version) if version == "2.0" => {}
                _ => return Err(Error::Unsupported("it ended with an error".into())),
            },
            _ if self.broken => {}
            _ if words.contains(&"sh") => std::fs::create_dir_all(self.dir.join("home")).unwrap(),
            [script] if script.ends_with(".sh") => {
                let bin = self.dir.join("home/.linuxbrew/bin");
                std::fs::create_dir_all(&bin).unwrap();
                std::fs::write(bin.join("brew"), "").unwrap();
            }
            ["install", "--formula", name] => self.put(name, "1.0"),
            ["upgrade", "--formula", name] => self.put(name, "2.0"),
            ["uninstall", "--formula", name] => std::fs::remove_dir_all(self.cellar(name)).unwrap(),
            other => panic!("{other:?}"),
        }
        Ok(())
    }

    fn with<T>(&self, then: impl FnOnce(Brew) -> T) -> T {
        let run = |program: &Path, words: &[&str], _: &mut Progress| self.run(program, words);
        let has = |name: &str| self.programs.contains(&name);
        let (prefix, ahead) = (self.dir.join("home/.linuxbrew"), || self.ahead);
        let config = self.dir.join("config");
        then(Brew { prefix, config, elevate: "pkexec".into(), has: &has, ahead: &ahead, run: &run })
    }

    fn install(&self, name: &str) -> Result<()> {
        self.with(|brew| brew.install(&Net, &self.dir.join("cache"), name, &mut |_, _| true))
    }

    fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.said.lock().unwrap())
    }
}

#[test]
fn homebrew_is_set_up_the_first_time_and_only_then_asks_for_the_password() {
    let linux = Linux::new("first");
    linux.install("quay").unwrap();
    let said = linux.said();
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(said[0], format!("pkexec sh -c sh {}", who().unwrap()));
    let installer = "env NONINTERACTIVE=1 HOMEBREW_NO_SUDO=1 HOMEBREW_NO_ANALYTICS=1 bash /cache/homebrew-install-";
    assert!(said[1].starts_with(installer), "{said:?}");
    let asked = |words: &str| {
        format!(
            "env HOMEBREW_NO_ANALYTICS=1 HOMEBREW_NO_ENV_HINTS=1 HOMEBREW_NO_ASK=1 /home/.linuxbrew/bin/brew {words}"
        )
    };
    assert_eq!(said[2], asked("install --formula quay"));
    assert_eq!(std::fs::read_dir(linux.dir.join("cache")).unwrap().count(), 0, "the installer is not kept");
    // A terminal finds it, after what the system has.
    let named = std::fs::read_to_string(linux.dir.join("config/environment.d/60-homebrew.conf")).unwrap();
    assert!(named.contains("PATH=\"${PATH}:") && named.contains("/home/.linuxbrew/bin"), "{named}");

    linux.install("quay").unwrap();
    assert_eq!(linux.said(), [asked("upgrade --formula quay")]);
    linux.with(|brew| brew.uninstall("quay", &mut |_, _| true)).unwrap();
    assert_eq!(linux.said(), [asked("uninstall --formula quay")]);
    linux.with(|brew| brew.uninstall("quay", &mut |_, _| true)).unwrap();
    assert!(linux.said().is_empty());
}

#[test]
fn what_homebrew_needs_is_added_with_the_same_password() {
    let mut linux = Linux::new("git");
    linux.programs = vec!["curl", "dnf"];
    linux.install("quay").unwrap();
    assert_eq!(linux.said()[0], format!("pkexec sh -c sh {} dnf install -y git curl", who().unwrap()));

    // And with nothing to add it by, nothing is begun.
    let mut linux = Linux::new("no-git");
    linux.programs = vec!["curl"];
    let why = linux.install("quay").unwrap_err().told("Quay");
    assert!(why.detail.contains("needs git and curl"), "{why:?}");
    assert!(linux.said().is_empty());
}

#[test]
fn what_homebrew_did_not_do_is_not_called_done() {
    let mut linux = Linux::new("broken");
    linux.install("quay").unwrap();
    linux.broken = true;
    assert!(linux.install("harbor").is_err());
    // Told to keep 1.0, it ends well without having brought the newer one.
    let why = linux.install("quay").unwrap_err().told("Quay");
    assert!(why.detail.contains("kept version 1.0"), "{why:?}");
    linux.put("quay", "2.0");
    linux.install("quay").unwrap();
    let why = linux.with(|brew| brew.uninstall("quay", &mut |_, _| true)).unwrap_err();
    assert_eq!(why.told("Quay").summary, "Quay is still on this device");
    assert!(linux.install("quay --HEAD").is_err() && linux.install("ann/tap/quay").is_err());
}

/// On Arch nothing is added to a system whose other updates wait.
#[test]
fn an_arch_that_is_behind_is_updated_first() {
    let mut linux = Linux::new("behind");
    (linux.programs, linux.ahead) = (vec!["curl", "pacman"], true);
    assert!(linux.install("quay").is_err() && linux.said().is_empty());
    linux.ahead = false;
    linux.install("quay").unwrap();
    assert!(linux.said()[0].ends_with("pacman -S --needed --noconfirm git curl"));
}

/// What the person wrote for their session themselves stays as they wrote it.
#[test]
fn the_sessions_own_settings_are_not_written_over() {
    let linux = Linux::new("session");
    let file = linux.dir.join("config/environment.d/60-homebrew.conf");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "mine").unwrap();
    linux.install("quay").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
}

/// The one Homebrew of a computer is another account's: it is never run, whatever is asked.
#[test]
fn a_homebrew_that_others_can_change_is_not_run() {
    use std::os::unix::fs::PermissionsExt;
    let linux = Linux::new("anothers");
    linux.install("quay").unwrap();
    linux.said();
    let may = |place: &str, mode| {
        std::fs::set_permissions(linux.dir.join(place), std::fs::Permissions::from_mode(mode)).unwrap()
    };
    for place in ["home/.linuxbrew", "home/.linuxbrew/bin", "home/.linuxbrew/bin/brew", "home"] {
        may(place, 0o777);
        let why = linux.install("quay").unwrap_err().told("Quay");
        assert!(why.detail.contains("belongs to another account"), "{place}: {why:?}");
        assert!(linux.with(|brew| brew.uninstall("quay", &mut |_, _| true)).is_err(), "{place}");
        assert!(linux.said().is_empty(), "{place}");
        may(place, 0o755);
    }
    linux.install("quay").unwrap();
    assert!(!linux.said().is_empty(), "their own is asked again");
    // Nor is it set up in a folder that others can change.
    std::fs::remove_dir_all(linux.dir.join("home/.linuxbrew")).unwrap();
    linux.said();
    may("home", 0o777);
    assert!(linux.install("quay").unwrap_err().told("Quay").detail.contains("another account"));
    assert!(linux.said().is_empty(), "not even its installer is run");
    may("home", 0o755);
    std::fs::create_dir(linux.dir.join("home/.linuxbrew")).unwrap();
    may("home/.linuxbrew", 0o777);
    assert!(linux.install("quay").unwrap_err().told("Quay").detail.contains("another account"));
    assert!(linux.said().is_empty());
    may("home/.linuxbrew", 0o755);
    linux.install("quay").unwrap();
    linux.said();
    // (Only an administrator can give a file away.)
    if std::os::unix::fs::chown(linux.dir.join("home/.linuxbrew/bin/brew"), Some(4321), None).is_ok() {
        assert!(linux.install("quay").unwrap_err().told("Quay").detail.contains("another account"));
        assert!(linux.said().is_empty());
    }
}

/// The part that is run as administrator, on folders of this test's own.
#[test]
fn the_folder_is_given_to_the_person_only_where_nobody_has_it() {
    let dir = Linux::new("room").dir;
    let room = dir.join("linuxbrew");
    let make = |who: &str, words: &[&str]| {
        let script = MAKE_ROOM.replace("/home/linuxbrew", &room.display().to_string());
        let done = std::process::Command::new("sh").args(["-c", &script, "sh", who]).args(words).status().unwrap();
        done.code()
    };
    let me = who().unwrap();
    assert_eq!(make(&me, &["false"]), Some(1), "without its git, nothing is made");
    assert!(!room.exists());
    assert_eq!(make("", &["true"]), Some(0));
    assert!(!room.exists(), "it is theirs already");
    assert_eq!(make(&me, &["true"]), Some(0));
    assert!(room.is_dir() && is_ours(&room));
    assert_eq!(make(&me, &[]), Some(0), "empty, as after an installer that was stopped");
    std::fs::write(room.join("letter"), "").unwrap();
    assert_eq!(make(&me, &[]), Some(3), "somebody's");
}
