//! Setting apps up with a stand-in for Podman and one for systemd: scripts that keep what
//! they are told in files, and an "app" that is up or not by what its image's name says.
//! Everything else (`sh`, copying, renaming) is the real thing. `sync` does nothing: no
//! power is really cut here, and waiting for the disk hundreds of times takes minutes.

use super::machine::Machine;
use super::podman::Patience;
use super::*;
use crate::os::Output;
use crate::test_program::a_program;
use crumpet_fetch::error::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

/// Podman. Images are lines of a file. A running app writes its version into its data,
/// as a real one converts its database, and refuses data of a newer one.
const PODMAN: &str = r#"#!/bin/sh
echo "podman $*" >> "$STATE/log"
case "$1 $2" in
  "--version "*) echo "podman version 5.4.2" ;;
  "unshare "*) shift; exec "$@" ;;
  "info "*) echo "$STATE" ;;
  "pull -q") case "$3" in *"@sha256:0"*) echo "manifest unknown" >&2; exit 125 ;; esac
     echo "$3" >> "$STATE/images"; echo pulled ;;
  "image exists") grep -qxF "$3" "$STATE/images" 2>/dev/null ;;
  "image rm") grep -vxF "$4" "$STATE/images" > "$STATE/images.new"; mv "$STATE/images.new" "$STATE/images" ;;
  "container inspect") [ "$(cat "$STATE/$5.service" 2>/dev/null)" = active ] && cat "$STATE/$5.image" ;;
  # 8 stands for a version that runs and never answers.
  "exec "*) [ "$(cat "$STATE/$2.service" 2>/dev/null)" = active ] && ! grep -q "@sha256:8" "$STATE/$2.image" && echo up ;;
esac
"#;

const SYSTEMCTL: &str = r#"#!/bin/sh
echo "systemctl $*" >> "$STATE/log"
# The computer's own firewall, which every test has.
[ "$1" = is-active ] && { [ "$3" = firewalld ]; exit; }
shift
last() { for last; do :; done; echo "$last"; }
unit=$(last "$@")
case "$1" in
  show) case "$*" in
      *Version*) echo Version=257 ;;
      *) echo "ActiveState=$(cat "$STATE/$unit" 2>/dev/null || echo inactive)"
         count=$(cat "$STATE/$unit.count" 2>/dev/null || echo 0); echo "NRestarts=$count"
         if [ "$count" != 0 ]; then echo $((count + 1)) > "$STATE/$unit.count"; fi ;;
    esac ;;
  stop) echo inactive > "$STATE/$unit" ;;
  restart)
    file="$XDG_CONFIG_HOME/containers/systemd/${unit%.service}.container"
    data="$XDG_DATA_HOME/crumpet/servers/${unit#crumpet-}"; data="${data%.service}/data/main/config"
    [ -f "$file" ] || { echo "no such unit" >&2; exit 5; }
    sed -n 's/^Image=//p' "$file" > "$STATE/${unit%.service}.image"
    new=$(sed -n 's/^Image=.*@sha256:\(.\).*/\1/p' "$file")
    old=$(cat "$data/version" 2>/dev/null || echo 0)
    if [ ! -d "$data" ] || [ "$old" -gt "$new" ]; then echo failed > "$STATE/$unit"; exit 0; fi
    # 6 stands for one that starts with no data and cannot read an older one's.
    if [ "$new" = 6 ] && [ "$old" != 0 ] && [ "$old" != 6 ]; then echo failed > "$STATE/$unit"; exit 0; fi
    # Something else has its port on the home's own address.
    if [ -f "$STATE/taken" ] && ! grep -q 'PublishPort=127' "$file"; then echo failed > "$STATE/$unit"; exit 0; fi
    echo "$new" > "$data/version"
    rm -f "$STATE/$unit.count"
    # 7 stands for one that falls over again and again, and is started again each time.
    if [ "$new" = 7 ]; then echo activating > "$STATE/$unit"; echo 1 > "$STATE/$unit.count"; exit 0; fi
    # 9 stands for a version that spoils the data and then does not start.
    if [ "$new" = 9 ]; then echo spoiled > "$data/library"; echo failed > "$STATE/$unit"; else echo active > "$STATE/$unit"; fi ;;
esac
"#;

const OTHERS: &str = "#!/bin/sh\necho \"$0 $*\" >> \"$STATE/log\"\n";

/// `mv`, `rm` and `cp`, in the middle of which the power can go too: the script they are in
/// stops there, before this one does anything, or with only part of a folder taken away.
const CUT: &str = r#"#!/bin/sh
if [ -f "$STATE/left" ]; then
  read -r left < "$STATE/left"
  if [ "$left" -le 0 ]; then
    # (`rm` got as far as the files, and the folders are left.)
    if [ "${0##*/}" = rm ]; then
      for one; do for at in "$one"/main/config "$one"/data/main/config; do
        if [ -d "$at" ]; then PATH="${PATH#*:}" rm -f "$at/library" "$at/version"; fi
      done; done
    fi
    : > "$STATE/cut"
    # (Some `sh`, such as bash, run a script's last command in their own place. It is over then
    # when this is, and what started this one is the tests.)
    [ "$PPID" = "$TESTS" ] || kill -9 "$PPID"
    exit 1
  fi
  echo $((left - 1)) > "$STATE/left"
fi
PATH="${PATH#*:}"; exec "${0##*/}" "$@"
"#;

/// A computer in a folder of its own, whose power goes after so many commands.
struct Box_ {
    root: PathBuf,
    left: Mutex<Option<usize>>,
    /// Only this one is not answered, and then all goes on.
    drops: Mutex<Option<usize>>,
    /// The person closes the question for their password.
    no_password: std::sync::atomic::AtomicBool,
    /// There is no room to write anything with this in it, once.
    no_room: Mutex<Option<&'static str>>,
    /// The disk is full but for what was set aside.
    full: std::sync::atomic::AtomicBool,
}

impl Box_ {
    fn new(name: &str) -> Box_ {
        let root = std::env::temp_dir().join(format!("crumpet-home-server-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in ["bin", "state", "films"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        a_program(&root.join("bin/podman"), PODMAN);
        a_program(&root.join("bin/systemctl"), SYSTEMCTL);
        for name in ["loginctl", "ufw", "firewall-cmd"] {
            a_program(&root.join("bin").join(name), OTHERS);
        }
        a_program(&root.join("bin/sync"), "#!/bin/sh\n");
        for name in ["mv", "rm", "cp"] {
            a_program(&root.join("bin").join(name), CUT);
        }
        a_program(&root.join("bin/journalctl"), "#!/bin/sh\necho '[ERR] Error: the library could not be opened'\n");
        let (left, drops, no_room) = (Mutex::new(None), Mutex::new(None), Mutex::new(None));
        Box_ { root, left, drops, no_password: Default::default(), no_room, full: Default::default() }
    }

    /// The power goes in the middle of a script, after so many times that something was moved,
    /// copied or taken away.
    fn cut_inside(&self, after: usize) {
        std::fs::write(self.root.join("state/left"), format!("{after}\n")).unwrap();
    }

    fn power_back(&self) {
        self.cut_after(None);
        for file in ["state/left", "state/cut"] {
            let _ = std::fs::remove_file(self.root.join(file));
        }
    }

    /// The computer is started again, and with it what systemd finds to start; the person uses
    /// what is running then. What their library is after that.
    fn starts_again(&self) -> &'static str {
        let state = self.root.join("state/crumpet-jellyfin.service");
        std::fs::write(&state, "inactive").unwrap();
        if self.unit().contains("WantedBy") {
            let start = ["systemctl", "--user", "restart", "crumpet-jellyfin.service"];
            assert!(self.command(&start).status().unwrap().success());
        }
        if std::fs::read_to_string(&state).unwrap().trim() == "active" {
            std::fs::write(self.home().join("data/main/config/library"), "more").unwrap();
            return "more";
        }
        "mine"
    }

    /// Nothing answers any more after `commands` of them; with none given, all goes well.
    fn cut_after(&self, commands: Option<usize>) {
        *self.left.lock().unwrap() = commands;
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(words[0]);
        let path = format!("{}:{}", self.root.join("bin").display(), std::env::var("PATH").unwrap());
        command.args(&words[1..]).env("PATH", path).env("STATE", self.root.join("state"));
        command.env("TESTS", std::process::id().to_string());
        command.env("XDG_DATA_HOME", self.root.join("data")).env("XDG_CONFIG_HOME", self.root.join("config"));
        command
    }

    fn home(&self) -> PathBuf {
        self.root.join("data/crumpet/servers/jellyfin")
    }

    fn unit(&self) -> String {
        std::fs::read_to_string(self.root.join("config/containers/systemd/crumpet-jellyfin.container"))
            .unwrap_or_default()
    }

    fn images(&self) -> usize {
        std::fs::read_to_string(self.root.join("state/images")).unwrap_or_default().lines().count()
    }

    /// What the app kept: the version that wrote it last, and the person's library.
    fn kept(&self) -> (String, String) {
        let read = |name: &str| {
            std::fs::read_to_string(self.home().join("data/main/config").join(name))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        (read("version"), read("library"))
    }

    fn podman(&self) -> Podman<'_> {
        let soon = Duration::from_secs(2);
        Podman::on(self).unwrap().waiting(Patience {
            first: soon,
            update: soon,
            pause: Duration::from_millis(1),
            beat: soon * 1000,
        })
    }

    /// Version `number` set up, with a library in it.
    fn with(name: &str, number: char) -> Box_ {
        let here = Box_::new(name);
        here.podman().install(&jellyfin(number), &Default::default(), &mut |_| true).unwrap();
        std::fs::write(here.home().join("data/main/config/library"), "mine").unwrap();
        here
    }
}

impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Machine for Box_ {
    fn run(&self, words: &[&str], input: &str, going: &dyn Fn() -> bool) -> Result<Output> {
        match self.left.lock().unwrap().as_mut() {
            Some(0) => return Err(Error::Network("The power went.".into())),
            Some(left) => *left -= 1,
            None => {}
        }
        let mut drops = self.drops.lock().unwrap();
        // (As a computer is that is asked again, and not reached.)
        if *drops == Some(0) {
            *drops = None;
            return Err(crumpet_fetch::told::Told::new("That computer doesn't answer.").into());
        }
        *drops = drops.map(|left| left - 1);
        std::mem::drop(drops);
        let mut no_room = self.no_room.lock().unwrap();
        let writes = !input.is_empty() || words.iter().any(|word| word.contains("printf %s"));
        let full = self.full.load(std::sync::atomic::Ordering::Relaxed);
        let full = full && writes && self.root.join("data/crumpet/servers/.aside").exists();
        if full || no_room.is_some_and(|with| input.contains(with)) {
            *no_room = None;
            // (In the words of `cat`, and of the shell of Debian for what it writes itself.)
            let stderr = match input.is_empty() {
                true => "sh: 1: printf: I/O error",
                false => "cat: write error: No space left on device",
            };
            let stderr = stderr.into();
            return Ok(Output { code: 2, stdout: String::new(), stderr });
        }
        std::mem::drop(no_room);
        let said = super::machine::run(self.command(words), input, going);
        if self.root.join("state/cut").exists() {
            self.cut_after(Some(0));
            return Err(Error::Network("The power went.".into()));
        }
        said
    }
    fn as_administrator(&self, words: &[&str]) -> Result<Output> {
        if self.no_password.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(crate::said::password_not_given());
        }
        self.run(words, "", &|| true)
    }
    fn web(&self, port: u16) -> Result<String> {
        Ok(format!("http://127.0.0.1:{port}"))
    }
    fn address(&self) -> Option<String> {
        Some("192.168.1.5".into())
    }
}

/// Jellyfin at a version of one figure: 0 (10.0) cannot be downloaded, 7 falls over again and
/// again, 8 never answers and 9 does not start.
fn jellyfin(number: char) -> crumpet_fetch::servers::Server {
    let mut app = crumpet_fetch::servers::bundled().remove(0);
    app.version = if number == '0' { "10.0".into() } else { format!("{number}.0") };
    app.parts[0].digest = format!("sha256:{}", number.to_string().repeat(64));
    app.parts[0].room = 1;
    app.parts[0].sizes.values_mut().for_each(|size| *size = 1000);
    app
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

#[test]
fn an_app_is_set_up_with_the_folders_it_may_see() {
    let here = Box_::new("set-up");
    let podman = here.podman();
    assert_eq!(podman.ready().unwrap(), Ready::Yes);
    let films = here.root.join("films").display().to_string();
    let folders = BTreeMap::from([("video".to_string(), films.clone()), ("other".to_string(), "/etc".to_string())]);
    let mut steps = Vec::new();
    let installed = podman
        .install(&jellyfin('1'), &folders, &mut |step| {
            steps.push(step);
            true
        })
        .unwrap();
    assert_eq!(installed.folders.len(), 1, "only what the app asks for");
    assert_eq!(std::fs::read_link(here.home().join("folders/video")).unwrap(), std::fs::canonicalize(&films).unwrap());
    assert!(steps.contains(&Step::Starting));
    let found = podman.list().unwrap();
    assert_eq!((found.len(), found[0].state, found[0].unfinished), (1, State::Running, false));
    assert!(here.unit().contains("PublishPort=127.0.0.1:"), "{}", here.unit());
    // Once more changes nothing.
    assert_eq!(podman.install(&jellyfin('2'), &folders, &mut |_| true).unwrap(), installed);
    // Another folder in its place, and none.
    std::fs::create_dir_all(here.root.join("more films")).unwrap();
    let more = here.root.join("more films").canonicalize().unwrap();
    let folders = BTreeMap::from([("video".to_string(), more.display().to_string())]);
    podman.give_folders("jellyfin", &folders, &mut |_| true).unwrap();
    assert_eq!(std::fs::read_link(here.home().join("folders/video")).unwrap(), more);
    assert_eq!(podman.find("jellyfin").unwrap().unwrap().installed.folders, folders);
    podman.give_folders("jellyfin", &Default::default(), &mut |_| true).unwrap();
    assert!(!exists(&here.home().join("folders/video")));
}

/// A list that says an app now writes to a folder it only read before does not get to.
#[test]
fn an_update_may_not_write_where_the_person_let_it_read() {
    let here = Box_::new("writes");
    let podman = here.podman();
    let films = here.root.join("films").display().to_string();
    let folders = BTreeMap::from([("video".to_string(), films.clone()), ("music".to_string(), films)]);
    podman.install(&jellyfin('1'), &folders, &mut |_| true).unwrap();
    let mut new = jellyfin('2');
    new.folders.iter_mut().find(|folder| folder.key == "video").unwrap().writes = true;
    assert_eq!(podman.update(&new, &mut |_| true).unwrap(), Updated::Yes);
    let left = podman.find("jellyfin").unwrap().unwrap().installed.folders;
    assert_eq!(left.keys().collect::<Vec<_>>(), ["music"]);
    assert!(!exists(&here.home().join("folders/video")));
}

#[test]
fn a_folder_that_is_not_there_is_said_before_anything_is_downloaded() {
    let here = Box_::new("no-folder");
    let folders = BTreeMap::from([("video".to_string(), "/not/there".to_string())]);
    assert!(here.podman().install(&jellyfin('1'), &folders, &mut |_| true).is_err());
    assert_eq!(here.images(), 0);
}

#[test]
fn an_app_that_does_not_start_leaves_nothing_behind() {
    let here = Box_::new("not-started");
    let wrong = here.podman().install(&jellyfin('9'), &Default::default(), &mut |_| true).unwrap_err();
    let Error::Told(told) = wrong else { panic!("{wrong}") };
    assert!(told.detail.contains("could not be opened"), "in its own words: {}", told.detail);
    assert!(!exists(&here.home()) && here.unit().is_empty() && here.images() == 0);
    assert!(here.podman().list().unwrap().is_empty());
}

#[test]
fn an_update_keeps_the_data_and_the_way_back() {
    let here = Box_::with("update", '1');
    let podman = here.podman();
    assert_eq!(podman.update(&jellyfin('2'), &mut |_| true).unwrap(), Updated::Yes);
    assert_eq!(here.kept(), ("2".into(), "mine".into()));
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.before.as_deref()), ("2.0", Some("1.0")));
    assert_eq!(podman.update(&jellyfin('2'), &mut |_| true).unwrap(), Updated::Same);
    assert_eq!(podman.update(&jellyfin('1'), &mut |_| true).unwrap(), Updated::Same, "an older list");
    // The version before the one before is let go, its image with it.
    podman.update(&jellyfin('3'), &mut |_| true).unwrap();
    assert_eq!(here.images(), 2);
    podman.go_back("jellyfin", "2.0", &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("2".into(), "mine".into()));
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.before, found.state), ("2.0", None, State::Running));
    assert_eq!(here.images(), 1);
}

#[test]
fn an_update_that_does_not_start_or_cannot_be_had_leaves_it_as_it_was() {
    let here = Box_::with("bad-update", '1');
    let podman = here.podman();
    let Updated::WentBack(why) = podman.update(&jellyfin('9'), &mut |_| true).unwrap() else { panic!() };
    assert!(why.contains("could not be opened"), "{why}");
    assert_eq!(here.kept(), ("1".into(), "mine".into()), "what the new version spoiled is as it was");
    assert!(podman.update(&jellyfin('0'), &mut |_| true).is_err());
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.state, found.unfinished), ("1.0", State::Running, false));
    assert!(!exists(&here.home().join("data.failed")) && here.images() == 1);
    // One that falls over again and again, though systemd starts it each time.
    let Updated::WentBack(why) = podman.update(&jellyfin('7'), &mut |_| true).unwrap() else { panic!() };
    assert!(why.contains("stopped again"), "{why}");
}

/// The way back that was there before an update that failed is still there after it.
#[test]
fn an_update_that_fails_leaves_the_older_way_back() {
    let here = Box_::with("older", '1');
    let podman = here.podman();
    podman.update(&jellyfin('2'), &mut |_| true).unwrap();
    std::fs::write(here.home().join("data/main/config/library"), "more").unwrap();
    assert!(matches!(podman.update(&jellyfin('9'), &mut |_| true).unwrap(), Updated::WentBack(_)));
    assert_eq!(here.kept(), ("2".into(), "more".into()));
    assert_eq!(podman.find("jellyfin").unwrap().unwrap().before.as_deref(), Some("1.0"));
    assert_eq!(here.images(), 2, "what it goes back to is still there");
    podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    assert!(!exists(&here.home().join("before")) && !exists(&here.home().join("before.old")));
    assert!(!exists(&here.root.join("data/crumpet/servers/.held/jellyfin")), "nobody is at it any more");
}

/// One question that is not answered says nothing of the app: an update that runs well is not
/// undone for it, and nothing that was put into it since is lost.
#[test]
fn a_connection_that_drops_once_throws_nothing_away() {
    for after in 0.. {
        let here = Box_::with("drops", '1');
        let podman = here.podman();
        *here.drops.lock().unwrap() = Some(after);
        let said = podman.update(&jellyfin('2'), &mut |_| true);
        assert!(!matches!(said, Ok(Updated::WentBack(_))), "after {after}: {said:?}");
        let whole = here.drops.lock().unwrap().take().is_some();
        // In use for a while, and only then is it looked at again, over a bad connection.
        let running = podman.find("jellyfin").unwrap().unwrap();
        if after % 3 == 0 && running.unfinished && running.state == State::Running && here.kept().0 == "2" {
            std::fs::write(here.home().join("data/main/config/library"), "more").unwrap();
            for drops in 0..40 {
                *here.drops.lock().unwrap() = Some(drops);
                let _ = podman.mend("jellyfin", &mut |_| true);
                assert_eq!(here.kept(), ("2".into(), "more".into()), "after {after} and {drops}");
                if here.drops.lock().unwrap().is_some() {
                    break;
                }
            }
            *here.drops.lock().unwrap() = None;
        }
        podman.mend("jellyfin", &mut |_| true).unwrap();
        let found = podman.find("jellyfin").unwrap().unwrap();
        assert_eq!((found.state, found.unfinished), (State::Running, false), "after {after}");
        assert!(!here.kept().1.is_empty() && found.installed.app.version.starts_with(&here.kept().0), "after {after}");
        if whole {
            assert!(after > 15, "{after}");
            break;
        }
    }
}

/// An update nobody saw the end of, that runs for days and then falls over for a reason of its
/// own: whether to go back is the person's to say, who may have put a lot into it.
#[test]
fn what_may_have_been_in_use_since_is_never_undone_by_itself() {
    let here = Box_::with("since", '1');
    let podman = here.podman();
    let file = here.home().join("doing.json");
    let read = || std::fs::read_to_string(&file).unwrap_or_default();
    let cut = (1..200).find(|cuts| {
        here.cut_after(Some(*cuts));
        let _ = podman.update(&jellyfin('9'), &mut |_| true);
        here.cut_after(None);
        let there = read().contains("Switching");
        if !there {
            podman.mend("jellyfin", &mut |_| true).unwrap();
        }
        there
    });
    assert!(cut.is_some());
    let mut doing: serde_json::Value = serde_json::from_str(&read()).unwrap();
    doing["since"] = 1_700_000_000.into();
    std::fs::write(&file, doing.to_string()).unwrap();
    let Mended::Stuck(why) = podman.mend("jellyfin", &mut |_| true).unwrap() else { panic!() };
    assert!(why.contains("could not be opened"), "{why}");
    assert_eq!(here.kept().0, "9", "all of it is there");
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.state, found.unfinished, found.before.as_deref()), (State::Failed, true, Some("1.0")));
    let wrong = podman.turn("jellyfin", true, &mut |_| true).unwrap_err();
    assert!(wrong.to_string().contains("isn't running"), "{wrong}");
    podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
}

/// Not reached is not the same as not there.
#[test]
fn a_list_that_is_cut_off_is_not_an_empty_one() {
    let here = Box_::with("list", '1');
    let podman = here.podman();
    here.cut_after(Some(1));
    assert!(podman.list().is_err());
    here.cut_after(None);
    assert_eq!(podman.list().unwrap().len(), 1);
}

/// A version that runs and never answers: called off, it is as it was. Cut off, it is left to
/// what it may be doing, nothing else is done to it, and the person can still go back at once.
#[test]
fn a_version_that_never_answers_can_be_left() {
    let here = Box_::with("silent", '1');
    let podman = here.podman();
    assert!(matches!(podman.update(&jellyfin('8'), &mut |_| true).unwrap(), Updated::WentBack(_)), "in the end");
    let mut asked = 0;
    let called_off = podman.update(&jellyfin('8'), &mut |step| {
        asked += usize::from(step == Step::Starting);
        asked < 3
    });
    assert!(matches!(called_off, Err(Error::Cancelled)));
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.state, found.unfinished), (State::Running, false));
    let cut_off = (1..200).find(|cuts| {
        here.cut_after(Some(*cuts));
        let _ = podman.update(&jellyfin('8'), &mut |_| true);
        here.cut_after(None);
        let found = podman.find("jellyfin").unwrap().unwrap();
        found.state == State::Starting && found.unfinished
    });
    assert!(cut_off.is_some());
    let started = |here: &Box_| {
        let log = std::fs::read_to_string(here.root.join("state/log")).unwrap();
        log.lines().filter(|line| line.contains(" restart ")).count()
    };
    let before = started(&here);
    podman.mend("jellyfin", &mut |_| true).unwrap();
    assert_eq!(started(&here), before, "it is not disturbed");
    assert!(podman.find("jellyfin").unwrap().unwrap().unfinished);
    let wrong = podman.share("jellyfin", true, &mut |_| true).unwrap_err();
    assert!(wrong.to_string().contains("still starting"), "{wrong}");
    podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.state, found.unfinished), ("1.0", State::Running, false));
}

/// How far apart the moments are at which the power goes. All of them take five minutes: with
/// `CRUMPET_EVERY_CUT=1`, after a change to how an app is set up, updated or put back.
fn step() -> usize {
    if std::env::var_os("CRUMPET_EVERY_CUT").is_some() {
        1
    } else {
        3
    }
}

/// Each on a computer of its own, so side by side.
fn all_at_once<T: Send>(all: impl IntoIterator<Item = T>, each: impl Fn(T) + Sync) {
    std::thread::scope(|scope| {
        for one in all {
            scope.spawn(|| each(one));
        }
    });
}

/// The power goes after the first command, after the second, and so on through the whole
/// of it, and in the same way in the middle of the scripts. Whenever that is, the app is there
/// afterwards, running, with a version that can read its data and the person's library in it.
#[test]
fn an_update_can_be_cut_off_anywhere() {
    all_at_once(
        [("good", '3', false), ("spoils", '9', false), ("good-inside", '3', true), ("spoils-inside", '9', true)],
        |(name, to, inside)| {
            let mut cuts = 0;
            loop {
                let here = Box_::with(&format!("cut-{name}"), '1');
                let podman = here.podman();
                // (There is a way back already, which an update that fails must not take along.)
                podman.update(&jellyfin('2'), &mut |_| true).unwrap();
                if inside {
                    here.cut_inside(cuts);
                } else {
                    here.cut_after(Some(cuts));
                }
                let whole = podman.update(&jellyfin(to), &mut |_| true).is_ok();
                here.power_back();
                let at = format!("{name}, cut after {cuts}");
                podman.mend("jellyfin", &mut |_| true).unwrap();
                let found = podman.find("jellyfin").unwrap().unwrap();
                let version = found.installed.app.version[..1].to_string();
                assert_eq!(here.kept(), (version.clone(), "mine".into()), "{at}");
                assert!(here.unit().contains(&format!("@sha256:{version}{version}")), "{at}");
                assert_eq!((found.state, found.unfinished), (State::Running, false), "{at}");
                assert!(to != '9' || version == "2", "{at}");
                if version == "3" {
                    assert_eq!(found.before.as_deref(), Some("2.0"), "{at}");
                }
                // And the next one goes as if nothing had been: back, or on.
                if cuts % 2 == 0 {
                    let shown = found.before.unwrap();
                    assert_eq!(shown, if version == "3" { "2.0" } else { "1.0" }, "{at}");
                    podman.go_back("jellyfin", &shown, &mut |_| true).unwrap();
                    assert_eq!(here.kept(), (shown[..1].into(), "mine".into()), "{at}");
                } else {
                    assert_eq!(podman.update(&jellyfin('4'), &mut |_| true).unwrap(), Updated::Yes, "{at}");
                    assert_eq!(here.kept(), ("4".into(), "mine".into()), "{at}");
                }
                if whole {
                    break;
                }
                cuts += step();
                assert!(cuts < 200, "it never ends");
            }
            assert!(cuts > if inside { 8 } else { 15 }, "{name}: {cuts}");
        },
    );
}

#[test]
fn everything_else_can_be_cut_off_anywhere_too() {
    type Change = fn(&Podman) -> Result<()>;
    let install: Change = |p| p.install(&jellyfin('2'), &Default::default(), &mut |_| true).map(drop);
    let changes: [(&str, Change); 8] = [
        ("install", install),
        ("again", install),
        ("again-bad", |p| p.install(&jellyfin('9'), &Default::default(), &mut |_| true).map(drop)),
        ("again-picky", |p| p.install(&jellyfin('6'), &Default::default(), &mut |_| true).map(drop)),
        ("go-back", |p| p.go_back("jellyfin", "1.0", &mut |_| true).map(drop)),
        ("share", |p| p.share("jellyfin", true, &mut |_| true).map(drop)),
        ("off", |p| p.turn("jellyfin", false, &mut |_| true).map(drop)),
        ("remove", |p| p.remove("jellyfin", false)),
    ];
    let all = changes.into_iter().flat_map(|(name, change)| [(name, change, false), (name, change, true)]);
    all_at_once(all, |(name, change, inside)| {
        let at_name = format!("cut-{name}-{inside}");
        let mut cuts = 0;
        loop {
            let here = if name == "install" { Box_::new(&at_name) } else { Box_::with(&at_name, '1') };
            let podman = here.podman();
            if name == "go-back" {
                podman.update(&jellyfin('2'), &mut |_| true).unwrap();
            }
            // (Removed before, and its data stayed.)
            if name.starts_with("again") {
                podman.remove("jellyfin", false).unwrap();
            }
            if inside {
                here.cut_inside(cuts);
            } else {
                here.cut_after(Some(cuts));
            }
            let said = change(&podman);
            let whole = said.is_ok() || matches!(&said, Err(e) if e.to_string().contains("taken off again"));
            here.power_back();
            let mut library = "mine";
            // (Going back lets go of what was put in since, so what counts is what the old one
            // is given.)
            if !whole && !(name == "go-back" && here.unit().contains("@sha256:2")) {
                library = here.starts_again();
            }
            podman.mend("jellyfin", &mut |_| true).unwrap();
            let at = format!("{name}, cut after {cuts}, inside: {inside}");
            match podman.find("jellyfin").unwrap() {
                Some(found) => {
                    let version = &found.installed.app.version[..1];
                    assert!(!found.unfinished, "{at}");
                    assert_eq!(here.kept().0, version, "{at}");
                    assert!(here.unit().contains(&format!("@sha256:{version}{version}")), "{at}");
                    assert_eq!(here.unit().contains("127.0.0.1"), !found.installed.shared, "{at}");
                    assert_eq!(found.state, if found.installed.off { State::Off } else { State::Running }, "{at}");
                    assert!(name == "install" || here.kept().1 == library, "{at}");
                }
                None => {
                    assert!(name == "install" || name == "remove" || name.starts_with("again"), "{at}");
                    assert!(here.unit().is_empty(), "{at}");
                    assert!(name == "install" || here.kept().1 == library, "the data stays: {at}");
                    let rests = ["data.kept", "data.failed", "before"].map(|rest| exists(&here.home().join(rest)));
                    assert_eq!(rests, [false; 3], "{at}");
                }
            }
            if whole {
                break;
            }
            cuts += step();
            assert!(cuts < 200, "it never ends");
        }
        assert!(cuts > if inside { 2 } else { 5 }, "{name}: {cuts}");
    });
}

/// The same for an update, and then the computer is started again and the app is used for a
/// while before anybody looks, or the person goes back or removes it at once.
#[test]
fn what_a_cut_off_update_leaves_is_never_lost() {
    let ways = ["used", "back", "removed"].into_iter().flat_map(|way| [(way, '3'), (way, '9')]);
    let all = ways.flat_map(|(way, to)| [(way, to, false), (way, to, true)]);
    all_at_once(all, |(way, to, inside)| {
        for cuts in (0..).step_by(step()) {
            let here = Box_::with(&format!("cut-{way}-{to}-{inside}"), '1');
            let podman = here.podman();
            podman.update(&jellyfin('2'), &mut |_| true).unwrap();
            std::fs::write(here.home().join("data/main/config/library"), "second").unwrap();
            if inside {
                here.cut_inside(cuts);
            } else {
                here.cut_after(Some(cuts));
            }
            let whole = podman.update(&jellyfin(to), &mut |_| true).is_ok();
            here.power_back();
            let at = format!("{way}, to {to}, cut after {cuts}, inside: {inside}");
            let found = podman.find("jellyfin").unwrap().unwrap();
            match way {
                "used" => {
                    // (Where nothing is started, the way back is the copy.)
                    let library = here.starts_again();
                    podman.mend("jellyfin", &mut |_| true).unwrap();
                    let wanted = if library == "more" { "more" } else { "second" };
                    assert_eq!(here.kept().1, wanted, "{at}");
                    assert_eq!(podman.find("jellyfin").unwrap().unwrap().state, State::Running, "{at}");
                }
                "back" => {
                    let Some(shown) = found.before else { continue };
                    // (Another device may have finished it between the look and the press.)
                    if cuts % 2 == 0 {
                        podman.mend("jellyfin", &mut |_| true).unwrap();
                    }
                    let went = podman.go_back("jellyfin", &shown, &mut |_| true).unwrap();
                    assert_eq!(went.app.version, shown, "{at}");
                    let library = if shown == "1.0" { "mine" } else { "second" };
                    assert_eq!(here.kept(), (shown[..1].into(), library.into()), "{at}");
                }
                _ => {
                    podman.remove("jellyfin", false).unwrap();
                    assert!(podman.find("jellyfin").unwrap().is_none() && here.unit().is_empty(), "{at}");
                    assert!(here.kept().0 != "9" && here.kept().1 == "second", "{at}: {:?}", here.kept());
                }
            }
            if whole {
                break;
            }
            assert!(cuts < 200, "it never ends");
        }
    });
}

/// What was kept once is not put back over what came after it.
#[test]
fn an_old_copy_never_takes_the_place_of_newer_data() {
    let here = Box_::with("stale", '1');
    let podman = here.podman();
    // (As the power leaves it that goes right after an app was set up again.)
    std::fs::write(here.home().join("kept"), "").unwrap();
    let old = here.home().join("data.kept/main/config");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("library"), "long ago").unwrap();
    podman.remove("jellyfin", false).unwrap();
    assert!(podman.install(&jellyfin('9'), &Default::default(), &mut |_| true).is_err());
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
}

/// Its data can't stay as it is while nobody knows whether the new version works.
#[test]
fn an_app_in_the_middle_of_an_update_is_not_removed_with_spoiled_data() {
    let here = Box_::with("middle", '1');
    let podman = here.podman();
    let cut_off = (1..200).find(|cuts| {
        here.cut_after(Some(*cuts));
        let _ = podman.update(&jellyfin('8'), &mut |_| true);
        here.cut_after(None);
        podman.find("jellyfin").unwrap().unwrap().state == State::Starting
    });
    assert!(cut_off.is_some());
    let wrong = podman.remove("jellyfin", false).unwrap_err();
    assert!(wrong.to_string().contains("in the middle of an update"), "{wrong}");
    podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap();
    podman.remove("jellyfin", false).unwrap();
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    podman.install(&jellyfin('1'), &Default::default(), &mut |_| true).unwrap();
    assert!(podman.go_back("jellyfin", "0.9", &mut |_| true).unwrap_err().to_string().contains("no earlier"));
}

#[test]
fn with_the_disk_full_it_goes_on_as_it_was_and_can_be_removed() {
    let here = Box_::with("full", '1');
    let podman = here.podman();
    *here.no_room.lock().unwrap() = Some("Switching");
    let wrong = podman.update(&jellyfin('2'), &mut |_| true).unwrap_err();
    assert!(wrong.to_string().contains("wasn't updated"), "{wrong}");
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.state, found.unfinished, found.before), (State::Running, false, None));
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    for data_too in [false, true] {
        podman.install(&jellyfin('1'), &Default::default(), &mut |_| true).unwrap();
        here.full.store(true, std::sync::atomic::Ordering::Relaxed);
        podman.remove("jellyfin", data_too).unwrap();
        assert!(podman.find("jellyfin").unwrap().is_none() && podman.kept("jellyfin").unwrap() != data_too);
        here.full.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

#[test]
fn removed_it_is_gone_and_its_data_only_when_asked() {
    let here = Box_::with("remove", '2');
    let podman = here.podman();
    podman.remove("jellyfin", false).unwrap();
    assert!(podman.list().unwrap().is_empty() && here.unit().is_empty() && here.images() == 0);
    assert!(here.kept().1 == "mine" && podman.kept("jellyfin").unwrap());
    // A version that cannot be used takes nothing of what was kept along with it…
    assert!(podman.install(&jellyfin('9'), &Default::default(), &mut |_| true).is_err());
    assert_eq!(here.kept(), ("2".into(), "mine".into()));
    // …and the next one finds it all.
    podman.install(&jellyfin('3'), &Default::default(), &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("3".into(), "mine".into()));
    assert!(!exists(&here.home().join("kept")) && !exists(&here.home().join("data.kept")));
    assert!(!podman.kept("jellyfin").unwrap());
    podman.remove("jellyfin", true).unwrap();
    assert!(!exists(&here.home()));
    // Kept at first, and let go of later.
    podman.install(&jellyfin('3'), &Default::default(), &mut |_| true).unwrap();
    podman.remove("jellyfin", false).unwrap();
    podman.remove("jellyfin", true).unwrap();
    assert!(!exists(&here.home()) && !podman.kept("jellyfin").unwrap());
}

/// Without the password for the firewall nothing is shared, and where the app does not start
/// that way the firewall is closed again.
#[test]
fn what_is_not_shared_is_not_let_through() {
    let here = Box_::with("not-shared", '1');
    let podman = here.podman();
    here.no_password.store(true, std::sync::atomic::Ordering::Relaxed);
    // (With no firewall on, as where some of these tests run, there is nothing to ask.)
    let wall = |does: &str| std::fs::read_to_string(here.root.join("state/log")).unwrap().contains(does);
    assert!(podman.share("jellyfin", true, &mut |_| true).is_err());
    assert!(!podman.find("jellyfin").unwrap().unwrap().installed.shared && here.unit().contains("127.0.0.1"));
    here.no_password.store(false, std::sync::atomic::Ordering::Relaxed);
    // Something else has that port at the home's address: the app runs on as before, and that
    // is not let through in its place.
    std::fs::write(here.root.join("state/taken"), "").unwrap();
    let wrong = podman.share("jellyfin", true, &mut |_| true).unwrap_err();
    assert!(wrong.to_string().contains("nothing was changed"), "{wrong}");
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert!(found.state == State::Running && !found.installed.shared);
    assert!(wall("delete allow") || wall("--remove-port"));
}

/// What it goes back to may be from before it had an owner: not open to the home then.
#[test]
fn going_back_to_before_it_was_shared_shares_nothing() {
    let here = Box_::with("back-unshared", '1');
    let podman = here.podman();
    podman.update(&jellyfin('2'), &mut |_| true).unwrap();
    podman.share("jellyfin", true, &mut |_| true).unwrap();
    assert!(!podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap().shared && here.unit().contains("127.0.0.1"));
    podman.share("jellyfin", true, &mut |_| true).unwrap();
    podman.update(&jellyfin('2'), &mut |_| true).unwrap();
    assert!(podman.go_back("jellyfin", "1.0", &mut |_| true).unwrap().shared, "it was then, too");
}

#[test]
fn sharing_opens_it_to_the_home_and_stopping_keeps_it_off() {
    let here = Box_::with("share", '1');
    let podman = here.podman();
    let mut one = podman.share("jellyfin", true, &mut |_| true).unwrap();
    assert!(!here.unit().contains("127.0.0.1"));
    assert_eq!(podman.address_at_home(&one).unwrap(), format!("http://192.168.1.5:{}", one.port));
    // (Another number where the computer the tests run on has a Jellyfin of its own.)
    let port = one.port;
    let wall = |does: &str| {
        let log = std::fs::read_to_string(here.root.join("state/log")).unwrap();
        log.contains(&does.replace("8096", &port.to_string()))
    };
    assert!(wall("allow 8096/tcp") || (wall("--add-port=8096/tcp") && wall("--permanent --add-port=8096/tcp")));
    one = podman.share("jellyfin", false, &mut |_| true).unwrap();
    assert!(here.unit().contains("PublishPort=127.0.0.1:") && podman.address_at_home(&one).is_none());
    assert!(wall("delete allow 8096/tcp") || wall("--permanent --remove-port=8096/tcp"));
    podman.turn("jellyfin", false, &mut |_| true).unwrap();
    assert!(!here.unit().contains("WantedBy") && podman.list().unwrap()[0].state == State::Off);
    // An update leaves it off.
    podman.update(&jellyfin('2'), &mut |_| true).unwrap();
    assert_eq!(podman.list().unwrap()[0].state, State::Off);
    podman.turn("jellyfin", true, &mut |_| true).unwrap();
    assert_eq!(podman.list().unwrap()[0].state, State::Running);
}

#[test]
fn a_download_can_be_called_off() {
    let here = Box_::new("called-off");
    a_program(&here.root.join("bin/podman"), &PODMAN.replace("echo \"$3\" >> \"$STATE/images\"", "sleep 20"));
    let called_off = here.podman().install(&jellyfin('1'), &Default::default(), &mut |_| false);
    assert!(matches!(called_off, Err(Error::Cancelled)));
    assert!(here.podman().list().unwrap().is_empty() && here.unit().is_empty());
}

/// To choose a folder from: by name, hidden ones and files left out.
#[test]
fn a_folder_is_chosen_from_those_that_are_there() {
    let here = std::sync::Arc::new(Box_::new("folders"));
    for name in ["films/Series", "films/art house", "films/.hidden", "films/.. odd"] {
        std::fs::create_dir_all(here.root.join(name)).unwrap();
    }
    std::fs::write(here.root.join("films/list.txt"), "").unwrap();
    let computer = Computer(here.clone());
    let films = here.root.join("films").canonicalize().unwrap().display().to_string();
    let (at, names) = computer.folders_in(&films).unwrap();
    assert!(at == films && names == ["art house", "Series"]);
    assert!(computer.folders_in("/no/such/place").is_err());
}

/// Set up again on its data from before, cut off, and found long after not to come up: removed
/// then, what stays is the data as it was, also for a version that would start on the other.
#[test]
fn removed_when_it_never_came_up_it_leaves_the_data_from_before() {
    let here = Box_::with("never-up", '1');
    let podman = here.podman();
    let file = here.home().join("doing.json");
    let cut = (1..200).find(|cuts| {
        podman.remove("jellyfin", false).unwrap();
        here.cut_after(Some(*cuts));
        let _ = podman.install(&jellyfin('9'), &Default::default(), &mut |_| true);
        here.cut_after(None);
        file.exists() && here.kept().1 == "spoiled"
    });
    assert!(cut.is_some());
    let mut doing: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    doing["since"] = 1_700_000_000.into();
    std::fs::write(&file, doing.to_string()).unwrap();
    assert!(matches!(podman.mend("jellyfin", &mut |_| true).unwrap(), Mended::Stuck(_)));
    podman.remove("jellyfin", false).unwrap();
    assert!(podman.find("jellyfin").unwrap().is_none() && podman.kept("jellyfin").unwrap());
    assert_eq!(here.kept().1, "mine");
    podman.install(&jellyfin('9'), &Default::default(), &mut |_| true).unwrap_err();
    podman.install(&jellyfin('2'), &Default::default(), &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("2".into(), "mine".into()));
}
