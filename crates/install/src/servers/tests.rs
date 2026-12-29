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
      *) echo "ActiveState=$(cat "$STATE/$unit" 2>/dev/null || echo inactive)"; echo NRestarts=0 ;;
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
    echo "$new" > "$data/version"
    # 9 stands for a version that spoils the data and then does not start.
    if [ "$new" = 9 ]; then echo spoiled > "$data/library"; echo failed > "$STATE/$unit"; else echo active > "$STATE/$unit"; fi ;;
esac
"#;

const OTHERS: &str = "#!/bin/sh\necho \"$0 $*\" >> \"$STATE/log\"\n";

/// A computer in a folder of its own, whose power goes after so many commands.
struct Box_ {
    root: PathBuf,
    left: Mutex<Option<usize>>,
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
        a_program(&root.join("bin/journalctl"), "#!/bin/sh\necho '[ERR] Error: the library could not be opened'\n");
        Box_ { root, left: Mutex::new(None) }
    }

    /// Nothing answers any more after `commands` of them; with none given, all goes well.
    fn cut_after(&self, commands: Option<usize>) {
        *self.left.lock().unwrap() = commands;
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(words[0]);
        let path = format!("{}:{}", self.root.join("bin").display(), std::env::var("PATH").unwrap());
        command.args(&words[1..]).env("PATH", path).env("STATE", self.root.join("state"));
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
        Podman::on(self).unwrap().waiting(Patience { first: soon, update: soon, pause: Duration::from_millis(1) })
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
        super::machine::run(self.command(words), input, going)
    }
    fn as_administrator(&self, words: &[&str]) -> Result<Output> {
        self.run(words, "", &|| true)
    }
    fn web(&self, port: u16) -> Result<String> {
        Ok(format!("http://127.0.0.1:{port}"))
    }
    fn address(&self) -> Option<String> {
        Some("192.168.1.5".into())
    }
}

/// Jellyfin at a version of one figure: 0 cannot be downloaded, 9 does not start.
fn jellyfin(number: char) -> crumpet_fetch::servers::Server {
    let mut app = crumpet_fetch::servers::bundled().remove(0);
    app.version = format!("{number}.0");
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
    // The version before the one before is let go, its image with it.
    podman.update(&jellyfin('3'), &mut |_| true).unwrap();
    assert_eq!(here.images(), 2);
    podman.go_back("jellyfin", &mut |_| true).unwrap();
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
    podman.go_back("jellyfin", &mut |_| true).unwrap();
    assert_eq!(here.kept(), ("1".into(), "mine".into()));
    let found = podman.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.state, found.unfinished), ("1.0", State::Running, false));
}

/// The power goes after the first command, after the second, and so on through the whole
/// of it. Whenever that is, the app is there afterwards, running, with a version that can
/// read its data and the person's library in it.
#[test]
fn an_update_can_be_cut_off_anywhere() {
    for (name, to) in [("good", '2'), ("spoils", '9')] {
        let mut cuts = 0;
        loop {
            let here = Box_::with(&format!("cut-{name}"), '1');
            let podman = here.podman();
            here.cut_after(Some(cuts));
            let whole = podman.update(&jellyfin(to), &mut |_| true).is_ok();
            here.cut_after(None);
            podman.mend("jellyfin", &mut |_| true).unwrap();
            let found = podman.find("jellyfin").unwrap().unwrap();
            let version = found.installed.app.version[..1].to_string();
            assert_eq!(here.kept(), (version.clone(), "mine".into()), "{name}, cut after {cuts}");
            assert!(here.unit().contains(&format!("@sha256:{version}{version}")), "{name}, cut after {cuts}");
            assert_eq!((found.state, found.unfinished), (State::Running, false), "{name}, cut after {cuts}");
            assert!(to != '9' || version == "1", "{name}, cut after {cuts}");
            // And the next update goes as if nothing had been.
            assert_eq!(podman.update(&jellyfin('3'), &mut |_| true).unwrap(), Updated::Yes, "{name}, cut after {cuts}");
            assert_eq!(here.kept(), ("3".into(), "mine".into()), "{name}, cut after {cuts}");
            if whole {
                break;
            }
            cuts += 1;
            assert!(cuts < 200, "it never ends");
        }
        assert!(cuts > 15, "{name}: {cuts}");
    }
}

#[test]
fn everything_else_can_be_cut_off_anywhere_too() {
    type Change = fn(&Podman) -> Result<()>;
    let changes: [(&str, Change); 5] = [
        ("install", |p| p.install(&jellyfin('2'), &Default::default(), &mut |_| true).map(drop)),
        ("go-back", |p| p.go_back("jellyfin", &mut |_| true).map(drop)),
        ("share", |p| p.share("jellyfin", true, &mut |_| true).map(drop)),
        ("off", |p| p.turn("jellyfin", false, &mut |_| true).map(drop)),
        ("remove", |p| p.remove("jellyfin", false)),
    ];
    for (name, change) in changes {
        let mut cuts = 0;
        loop {
            let here =
                if name == "install" { Box_::new("cut-install") } else { Box_::with(&format!("cut-{name}"), '1') };
            let podman = here.podman();
            if name == "go-back" {
                podman.update(&jellyfin('2'), &mut |_| true).unwrap();
            }
            here.cut_after(Some(cuts));
            let whole = change(&podman).is_ok();
            here.cut_after(None);
            podman.mend("jellyfin", &mut |_| true).unwrap();
            let at = format!("{name}, cut after {cuts}");
            match podman.find("jellyfin").unwrap() {
                Some(found) => {
                    let version = &found.installed.app.version[..1];
                    assert!(!found.unfinished, "{at}");
                    assert_eq!(here.kept().0, version, "{at}");
                    assert!(here.unit().contains(&format!("@sha256:{version}{version}")), "{at}");
                    assert_eq!(here.unit().contains("127.0.0.1"), !found.installed.shared, "{at}");
                    assert_eq!(found.state, if found.installed.off { State::Off } else { State::Running }, "{at}");
                    assert!(name == "install" || here.kept().1 == "mine", "{at}");
                }
                None => {
                    assert!(name == "install" || name == "remove", "{at}");
                    assert!(here.unit().is_empty(), "{at}");
                    assert!(name == "install" || here.kept().1 == "mine", "the data stays: {at}");
                }
            }
            if whole {
                break;
            }
            cuts += 1;
            assert!(cuts < 200, "it never ends");
        }
        assert!(cuts > 5, "{name}: {cuts}");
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
