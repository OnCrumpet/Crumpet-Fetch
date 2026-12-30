//! Setting apps up in Podman, on a computer with systemd (see the module above for where
//! everything is and why an update goes the way it does).

use super::alone::{alone, still, Mark};
use super::quadlet;
use super::{away, long_ago, now, Found, Installed, Machine, Mended, Ready, State, Step, Tell, Updated};
use crate::install::journal;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::model::human_size;
use crumpet_fetch::platform::{parse_os_release, LinuxFamily};
use crumpet_fetch::servers::{key_ok, Server};
use crumpet_fetch::told::{Action, Told, NAME};
use crumpet_fetch::version::is_newer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What stays free on the disk whatever is installed.
const SPARE: u64 = 1_000_000_000;

/// How long an app has to come up, as long as it is running at all: the first time, and
/// after an update, when it may have a large library to convert.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    pub first: Duration,
    pub update: Duration,
    /// Between two questions.
    pub pause: Duration,
    /// How often who changes an app says that it is still at it (see `alone`).
    pub beat: Duration,
}

pub(super) const PATIENCE: Patience = Patience {
    first: Duration::from_secs(5 * 60),
    update: Duration::from_secs(45 * 60),
    pause: Duration::from_secs(1),
    beat: Duration::from_secs(15),
};

/// How often an app may be started again by systemd before it is said not to work. (Some
/// stop by themselves once, after setting themselves up.)
const RESTARTS: u32 = 3;

/// How far a change got (`doing.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
enum Stage {
    /// It is set up for the first time. `target` is what is set up.
    Installing,
    /// The data is copied. Nothing of the app has changed.
    Copying,
    /// The copy is whole and on the disk. `target` is put in place and started.
    Switching,
    /// `target` is the version before, on its way back.
    GoingBack,
    /// It is set up another way (shared, other folders). Its data is not touched.
    Changing,
    /// It is taken away.
    Removing,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
struct Doing {
    stage: Stage,
    target: Installed,
    /// What was there before, whose files may not all be wanted any more.
    #[serde(default)]
    from: Option<Installed>,
    /// Images nobody needs once this is done.
    #[serde(default)]
    images: Vec<String>,
    /// Removing: its data goes too.
    #[serde(default)]
    data_too: bool,
    /// When this began, in seconds, by the clock of whoever began it.
    #[serde(default)]
    since: u64,
}

impl Doing {
    fn new(stage: Stage, target: &Installed, from: Option<&Installed>) -> Doing {
        Doing { stage, target: target.clone(), from: from.cloned(), images: Vec::new(), data_too: false, since: now() }
    }

    /// The images of `gone` go once this is done, but for those `kept` has as well.
    fn letting_go(mut self, gone: Option<&Installed>, kept: &[&Installed]) -> Doing {
        let kept: Vec<String> = kept.iter().flat_map(|one| images(one)).collect();
        self.images = gone.map(images).unwrap_or_default().into_iter().filter(|one| !kept.contains(one)).collect();
        self
    }
}

/// Is this line of an app's log the one that says why it stopped?
pub(super) fn sounds_wrong(line: &str) -> bool {
    let low = line.to_lowercase();
    let words = ["error", "fatal", "fail", "exception", "denied", "not allowed", "invalid", "cannot"]; // (not shown)
    words.iter().any(|word| low.contains(word)) && !low.contains(".service") // (not shown)
}

fn images(installed: &Installed) -> Vec<String> {
    installed.app.parts.iter().map(|part| part.pinned()).collect()
}

pub struct Podman<'a> {
    machine: &'a dyn Machine,
    /// Where the apps are kept, and where systemd's files are.
    apps: String,
    units: String,
    patience: Patience,
}

/// Write what is read to `$1`, whole or not at all, and see it onto the disk.
const WRITE: &str = r#"set -e
umask 077
mkdir -p "$(dirname "$1")"
cat > "$1.new"
sync "$1.new"
mv -f "$1.new" "$1"
sync "$(dirname "$1")""#; // (not shown)

/// Copy `data` in `$1` to `before`, taking the place of an older copy only once the new
/// one is whole and on the disk. The older one waits in `before.old` until the update is
/// through: if that fails, it is the way back again. (`cp` shares what does not change where
/// the disk can.)
const COPY: &str = r#"set -e
cd "$1"
if [ ! -d before ] && [ -d before.old ]; then mv before.old before; fi
rm -rf before.new before.old
mkdir before.new
cp -a --reflink=auto data before.new/data
cp app.json before.new/app.json
sync -f before.new
if [ -d before ]; then mv before before.old; fi
mv before.new before
sync -f before"#; // (not shown)

/// The older copy in `$1` is the way back again.
const OLDER: &str = r#"cd "$1" || exit 1
if [ -d before.old ]; then rm -rf before; mv before.old before; fi
rm -rf before.new"#; // (not shown)

/// Copy the data kept in `$1` from before the app was removed, where there is some and that
/// is not done yet.
const KEEP: &str = r#"set -e
cd "$1"
if [ -e kept ]; then
  if [ -d data.kept ] && [ ! -d data ]; then mv data.kept data; fi
  if [ ! -d data.kept ]; then
    rm -rf data.kept.new
    cp -a --reflink=auto data data.kept.new
    sync -f data.kept.new
    mv data.kept.new data.kept
  fi
fi"#; // (not shown)

/// Put the data of `before` in `$1` back in its place. Each step is one that can be cut off
/// before or after, and the whole can be run again from wherever it stopped.
const PUT_BACK: &str = r#"set -e
cd "$1"
if [ -d before/data ]; then
  if [ -d data ]; then rm -rf data.failed; mv data data.failed; fi
  mv before/data data
elif [ ! -d data ]; then
  mv data.failed data
fi
rm -rf again
sync -f data"#; // (not shown)

/// An app in `$1` runs: let go of what was kept from before it was installed.
const LET_GO: &str = r#"cd "$1" && rm -rf data.kept data.kept.new data.failed && rm -f kept"#; // (not shown)

/// Take away what an app in `$1` had, all but `doing.json`. Its data is `$2`: gone, kept for
/// another time, or as it was before an install that failed. (Data that goes is out of its
/// place first, whole: an app must never start on half of it, or on none while there is some.)
const TAKE_AWAY: &str = r#"set -e
cd "$1"
if [ ! -d data ]; then
  for one in before/data data.failed; do if [ -d "$one" ]; then mv "$one" data; break; fi; done
fi
rm -rf again before before.new before.old data.failed data.kept.new folders app.json
if [ "$2" = kept ]; then : > kept; exit 0; fi
if [ "$2" = restore ] && [ -e kept ] && [ ! -d data.kept ]; then exit 0; fi
if [ -d data ]; then mv data data.failed; fi
if [ "$2" = restore ] && [ -e kept ]; then mv data.kept data; else rm -rf data.kept secrets kept; fi
rm -rf data.failed"#; // (not shown)

/// Where it is written who changes an app.
struct Held<'a> {
    machine: &'a dyn Machine,
    file: String,
}

impl Mark for Held<'_> {
    fn read(&self) -> Result<String> {
        self.machine.script(r#"cat "$1" 2>/dev/null || true"#, &[&self.file]) // (not shown)
    }
    fn write(&self, words: &str) -> Result<()> {
        if words.is_empty() {
            return self.machine.script(r#"rm -f "$1""#, &[&self.file]).map(drop);
            // (not shown)
        }
        // (Read by `cat`, which says of a full disk that it is full. The shell of Debian and
        // Ubuntu speaks of an "I/O error" there: see `no_room`.)
        let script = r#"mkdir -p "$(dirname "$1")" && cat > "$1.$2" && mv -f "$1.$2" "$1""#; // (not shown)
        let who = words.split(' ').next().unwrap_or_default();
        self.machine.script_reading(script, &[&self.file, who], words).map(drop)
    }
}

/// Did this fail because the disk is full?
fn no_room(e: &Error) -> bool {
    let said = e.to_string();
    let full = ["No space left", "quota exceeded"]; // (not shown)
    full.iter().any(|words| said.contains(words))
}

/// An app whose data is to stay cannot go in the middle of an update: what the new version
/// made of its data may be of use to no version, or may have a lot of the person's in it.
pub(super) fn not_in_the_middle(mended: Mended) -> Result<()> {
    if !matches!(mended, Mended::Starting | Mended::Stuck(_)) {
        return Ok(());
    }
    Err(Told::new(format!("{NAME} is in the middle of an update."))
        .plain("The app is in the middle of an update.")
        .detail("Go back to the version before first. Then it can be removed, and its data stays.")
        .into())
}

fn not_there() -> Error {
    Error::NotFound("This app is not installed there.".into())
}

pub(super) fn no_earlier() -> Error {
    Error::NotFound("There is no earlier version to go back to.".into())
}

pub(super) fn not_running(why: String) -> Error {
    Told::new(format!("{NAME} isn't running."))
        .plain("The app isn't running.")
        .detail(why)
        .action(Action::TryAgain)
        .with_log()
        .into()
}

impl<'a> Podman<'a> {
    pub fn on(machine: &'a dyn Machine) -> Result<Podman<'a>> {
        let places = machine.script(
            r#"echo "${XDG_DATA_HOME:-$HOME/.local/share}"; echo "${XDG_CONFIG_HOME:-$HOME/.config}""#, // (not shown)
            &[],
        )?;
        let mut lines = places.lines();
        let (Some(data), Some(config)) = (lines.next(), lines.next()) else {
            let why = "the computer did not say where its folders are"; // (not shown)
            return Err(Error::Parse(why.into()));
        };
        Ok(Podman {
            machine,
            apps: format!("{data}/crumpet/servers"),       // (not shown)
            units: format!("{config}/containers/systemd"), // (not shown)
            patience: PATIENCE,
        })
    }

    /// The same with other waiting times.
    pub fn waiting(mut self, patience: Patience) -> Podman<'a> {
        self.patience = patience;
        self
    }

    fn home(&self, id: &str) -> String {
        format!("{}/{id}", self.apps)
    }

    fn mark(&self, id: &str) -> Held<'_> {
        Held { machine: self.machine, file: format!("{}/.held/{id}", self.apps) }
        // (not shown)
    }

    /// Do `work` while nobody else changes this app, from here or from another device.
    fn alone<T>(&self, id: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
        if !key_ok(id) {
            return Err(not_there());
        }
        alone(&self.home(id), &self.mark(id), self.patience.beat, work)
    }

    /// Run a script as the apps themselves see their files: some of a database's belong to
    /// a user that only exists inside its container.
    fn inside(&self, script: &str, words: &[&str]) -> Result<String> {
        let all: Vec<&str> =
            ["podman", "unshare", "sh", "-c", script, "sh"].into_iter().chain(words.iter().copied()).collect();
        super::machine::well(self.machine.ask(&all)?)
    }

    /// Can apps be set up here?
    pub fn ready(&self) -> Result<Ready> {
        let version = match self.machine.ask(&["podman", "--version"]) {
            Ok(said) if said.code == 0 => said.stdout,
            Ok(_) => return Ok(Ready::NeedsPodman),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Ready::NeedsPodman),
            Err(e) => return Err(e),
        };
        if !quadlets(&version) {
            return Err(Told::new("This system is too old for home server apps.")
                .detail(format!("They need Podman 4.4 or later. This system has {}.", version.trim()))
                .into());
        }
        let systemd = self.machine.ask(&["systemctl", "--user", "show", "-p", "Version"]);
        if !systemd.is_ok_and(|said| said.code == 0) {
            return Err(Told::new("Home server apps can't run on this system.")
                .detail("They are started by systemd, which this system does not use or does not run for you.")
                .into());
        }
        // (Needs a range of user numbers of the person's own, which not every system hands
        // out. Podman's own words say how to get one.)
        self.inside("true", &[]).map_err(|e| {
            Error::from(
                Told::new("Podman can't run apps for your account.").detail(format!("Podman said: {e}")).with_log(),
            )
        })?;
        Ok(Ready::Yes)
    }

    /// Install Podman from the system's own packages.
    pub fn get_podman(&self) -> Result<()> {
        let system = self.machine.script("cat /etc/os-release /usr/lib/os-release 2>/dev/null || true", &[])?; // (not shown)
        let (name, family) = parse_os_release(&system);
        let how = match family {
            LinuxFamily::Debian => {
                "export DEBIAN_FRONTEND=noninteractive; apt-get update && apt-get install -y podman dbus-user-session"
                // (not shown)
            }
            LinuxFamily::Fedora => "dnf install -y podman",
            LinuxFamily::Suse => "zypper --non-interactive install podman",
            LinuxFamily::Arch => "pacman -S --needed --noconfirm podman",
            LinuxFamily::Alpine | LinuxFamily::CrumpetOs | LinuxFamily::Other => {
                return Err(Told::new("Home server apps can't run on this system.")
                    .detail(format!("They need Podman, which can't be installed from here on {name}."))
                    .into())
            }
        };
        let said = self.machine.as_administrator(&["sh", "-c", how])?;
        super::machine::well(said).map(drop).map_err(|e| {
            let why = e.to_string();
            let why = why.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default().to_string();
            Told::new("Podman couldn't be installed there.").detail(why).action(Action::TryAgain).with_log().into()
        })
    }

    /// The apps that are set up here.
    pub fn list(&self) -> Result<Vec<Found>> {
        let ids = self.machine.script(
            r#"cd "$1" 2>/dev/null || exit 0
for one in *; do if [ -f "$one/app.json" ] || [ -f "$one/doing.json" ]; then echo "$one"; fi; done"#, // (not shown)
            &[&self.apps],
        )?;
        let mut all = Vec::new();
        for id in ids.lines().filter(|id| key_ok(id)) {
            match self.find(id) {
                Ok(found) => all.extend(found),
                // (What is written there makes no sense. The others are there all the same.)
                Err(Error::Parse(why)) => journal::note(format!("{id} can't be read: {why}")), // (not shown)
                Err(e) => return Err(e),
            }
        }
        Ok(all)
    }

    /// One app, where it is set up here.
    pub fn find(&self, id: &str) -> Result<Option<Found>> {
        if !key_ok(id) {
            return Ok(None);
        }
        let doing = self.doing(id)?;
        let installed = match (self.read_installed(&format!("{}/app.json", self.home(id)))?, &doing) {
            (Some(installed), _) => installed,
            (None, Some(doing)) => doing.target.clone(),
            (None, None) => return Ok(None),
        };
        let mut before = self.read_installed(&format!("{}/before/app.json", self.home(id)))?;
        // (Where the power went right after it went back: see `go_back_now`.)
        if before.is_none() && doing.is_none() {
            before = self.read_installed(&format!("{}/before.old/app.json", self.home(id)))?;
        }
        let before = before.filter(|before| !before.app.same_images(&installed.app)).map(|before| before.app.version);
        let state = self.state(&installed)?;
        Ok(Some(Found { installed, state, before, unfinished: doing.is_some() }))
    }

    fn state(&self, installed: &Installed) -> Result<State> {
        if installed.off {
            return Ok(State::Off);
        }
        let mut all = State::Running;
        for name in quadlet::names(installed) {
            match self.unit(&name)? {
                Unit { active: Active::Failed | Active::Down, .. } => return Ok(State::Failed),
                Unit { restarts, active: Active::Coming } if restarts >= RESTARTS => return Ok(State::Failed),
                Unit { active: Active::Coming, .. } => all = State::Starting,
                Unit { active: Active::Up, .. } => {}
            }
        }
        if all == State::Running && !self.answers(installed)? {
            all = State::Starting;
        }
        Ok(all)
    }

    /// Set an app up, with the person's own folders it may see, by their keys.
    pub fn install(&self, app: &Server, folders: &BTreeMap<String, String>, tell: Tell) -> Result<Installed> {
        if let Some(problem) = app.problem() {
            return Err(Error::Unsupported(problem));
        }
        self.alone(&app.id, || self.install_now(app, folders, tell))
    }

    fn install_now(&self, app: &Server, folders: &BTreeMap<String, String>, tell: Tell) -> Result<Installed> {
        self.mended(&app.id, tell)?;
        if let Some(there) = self.find(&app.id)? {
            return Ok(there.installed);
        }
        let mut installed = Installed::of(app.clone(), self.free_port(app.port)?);
        installed.folders = self.allowed(app, folders)?;
        // (Asked before anything is downloaded: it turns down a home folder it can't use.)
        quadlet::files(&installed, &self.home(&app.id))?;
        self.room_for(app, None)?;
        self.fetch(app, tell)?;
        journal::note(format!("Setting up {} {}", app.name, app.version)); // (not shown)
        let doing = Doing::new(Stage::Installing, &installed, None);
        self.set_doing(&doing)?;
        if let Err(why) = self.set_up(&installed, tell) {
            // (Out of reach: finished, or taken off, by `mend`.)
            if away(&why) {
                return Err(why);
            }
            let called_off = matches!(why, Error::Cancelled);
            let why = self.in_its_words(&installed, why);
            self.take_away(&doing)?;
            if called_off {
                return Err(Error::Cancelled);
            }
            return Err(Told::new(format!("{NAME} didn't start, so it was taken off again."))
                .plain("The app didn't start, so it was taken off again.")
                .detail(why)
                .action(Action::TryAgain)
                .with_log()
                .into());
        }
        self.set_up_well(&doing)?;
        Ok(installed)
    }

    /// It runs. What was kept from an earlier time is let go, and only after nothing is left
    /// that would put it back.
    fn set_up_well(&self, doing: &Doing) -> Result<()> {
        self.done(doing)?;
        let home = self.home(&doing.target.app.id);
        self.inside(LET_GO, &[&home]).map(drop)
    }

    /// The first start. Data kept from an earlier time is copied before this version may
    /// change it.
    fn set_up(&self, installed: &Installed, tell: Tell) -> Result<()> {
        let home = self.home(&installed.app.id);
        self.inside(KEEP, &[&home])?;
        self.put(installed, None)?;
        self.start(installed, self.patience.first, tell)
    }

    /// Bring an app to the version of `app`, or leave it as it was.
    pub fn update(&self, app: &Server, tell: Tell) -> Result<Updated> {
        if let Some(problem) = app.problem() {
            return Err(Error::Unsupported(problem));
        }
        self.alone(&app.id, || self.update_now(app, tell))
    }

    fn update_now(&self, app: &Server, tell: Tell) -> Result<Updated> {
        self.mended(&app.id, tell)?;
        let now = self.installed(&app.id)?;
        if now.app.same_images(app) || is_newer(&now.app.version, &app.version) {
            return Ok(Updated::Same);
        }
        let target = now.updated(app);
        self.room_for(app, Some(&now))?;
        self.fetch(app, tell)?;
        journal::note(format!("Updating {} from {} to {}", app.name, now.app.version, app.version)); // (not shown)
        let home = self.home(&app.id);
        let oldest = self.read_installed(&format!("{home}/before/app.json")).ok().flatten();
        self.set_doing(&Doing::new(Stage::Copying, &target, None))?;
        tell(Step::Copying);
        let copied = self.stop(&now).and_then(|()| self.inside(COPY, &[&home])).and_then(|_| {
            // (With the power gone from here on, the old version must not start with the
            // computer: what is put into it then is not in the copy.)
            self.never_starts(&now)?;
            let doing = Doing::new(Stage::Switching, &target, Some(&now));
            let doing = doing.letting_go(oldest.as_ref(), &[&target, &now]);
            self.set_doing(&doing).map(|()| doing)
        });
        match copied {
            Ok(doing) => self.switch(&doing, tell),
            Err(e) if away(&e) => Err(e),
            Err(e) => {
                // Nothing of it has changed: as it was, and running again.
                self.undo_copying(&now, tell)?;
                Err(Told::new(format!("{NAME} wasn't updated: its data couldn't be copied first."))
                    .plain("The app wasn't updated: its data couldn't be copied first.")
                    .detail(format!("It runs as before. The computer said: {e}"))
                    .action(Action::TryAgain)
                    .into())
            }
        }
    }

    /// Put the new version in place of the one before, whose data is safe in `before`.
    fn switch(&self, doing: &Doing, tell: Tell) -> Result<Updated> {
        let target = &doing.target;
        let tried = self.put(target, doing.from.as_ref()).and_then(|()| {
            if target.off {
                Ok(())
            } else {
                self.start(target, self.patience.update, tell)
            }
        });
        match tried {
            Ok(()) => {
                self.switched(doing)?;
                Ok(Updated::Yes)
            }
            // (Not the app's doing: finished, or undone, by `mend`.)
            Err(why) if away(&why) => Err(why),
            Err(why) => {
                let called_off = matches!(why, Error::Cancelled);
                let why = self.in_its_words(target, why);
                journal::note(format!("It did not start: {why}")); // (not shown)
                self.put_before_back(target, tell)?;
                if called_off {
                    Err(Error::Cancelled)
                } else {
                    Ok(Updated::WentBack(why))
                }
            }
        }
    }

    /// The new version runs, and the older way back is let go.
    fn switched(&self, doing: &Doing) -> Result<()> {
        self.inside(r#"rm -rf "$1/before.old""#, &[&self.home(&doing.target.app.id)])?; // (not shown)
        self.done(doing)
    }

    /// An update that was cut off after the new version was put in place. That one may be
    /// converting a large library since, which must not be disturbed: where it runs it is left
    /// to it, and asked again another time.
    fn switch_again(&self, doing: &Doing, tell: Tell) -> Result<Mended> {
        let target = &doing.target;
        self.put(target, doing.from.as_ref())?;
        let up = if target.off {
            Ok(true)
        } else if self.runs(target)? {
            self.answers(target)
        } else {
            self.comes_up(target, self.patience.first, tell)
        };
        match up {
            Ok(true) => self.switched(doing).map(|()| Mended::Finished),
            Ok(false) => Ok(Mended::Starting),
            Err(why) if away(&why) => Err(why),
            Err(why) => {
                let why = self.in_its_words(target, why);
                journal::note(format!("It did not start: {why}")); // (not shown)
                                                                   // (It may have been in use since, with nobody here to see that it had come up.
                                                                   // What was put into it then is not for anyone but the person to throw away.)
                if long_ago(doing.since) {
                    return Ok(Mended::Stuck(why));
                }
                self.put_before_back(target, tell).map(|_| Mended::WentBack(why))
            }
        }
    }

    /// Is every part of it running, from the very image it should be?
    fn runs(&self, installed: &Installed) -> Result<bool> {
        for (name, part) in quadlet::names(installed).iter().zip(&installed.app.parts) {
            let image = self.machine.ask(&["podman", "container", "inspect", "--format", "{{.ImageName}}", name])?; // (not shown)
            let unit = self.unit(name)?;
            let coming = matches!(unit.active, Active::Up | Active::Coming) && unit.restarts < RESTARTS;
            if !coming || image.stdout.trim() != part.pinned() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Go back to the version before the last update, and its data as it was then. `to` is the
    /// version the person was shown: never further back, whatever happened meanwhile.
    pub fn go_back(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        self.alone(id, || self.go_back_now(id, to, tell))
    }

    fn go_back_now(&self, id: &str, to: &str, tell: Tell) -> Result<Installed> {
        // (Straight from an update that is not finished: it is what the person has enough of.)
        if let Some(doing) = self.doing(id)?.filter(|doing| doing.stage == Stage::Switching) {
            if self.before(id)?.app.version == to {
                return self.put_before_back(&doing.target, tell);
            }
        }
        let mended = self.mend_now(id, tell)?;
        // (Where the power went right after the last time it went back.)
        self.inside(
            r#"cd "$1" && { [ -d before ] || [ ! -d before.old ] || mv before.old before; }"#,
            &[&self.home(id)],
        )?; // (not shown)
        let now = self.installed(id)?;
        let old = match self.before(id) {
            Err(Error::NotFound(_)) => None,
            old => Some(old?).filter(|old| old.app.version == to),
        };
        // (It was on its way there already, or another device was quicker.)
        if now.app.version == to && (old.is_none() || mended != Mended::Nothing) {
            return Ok(now);
        }
        self.fetch(&old.ok_or_else(no_earlier)?.app, tell)?;
        self.put_before_back(&now, tell)
    }

    fn put_before_back(&self, now: &Installed, tell: Tell) -> Result<Installed> {
        let old = self.before(&now.app.id)?;
        // (What the person chose since stays: only the version and the data go back. But its
        // data may be from before it had an owner, whom anyone at home could become then: only
        // what was shared at that time is again.)
        let target = Installed { app: old.app, shared: now.shared && old.shared, ..now.clone() };
        let doing = Doing::new(Stage::GoingBack, &target, Some(now)).letting_go(Some(now), &[&target]);
        self.set_doing(&doing)?;
        self.finish_going_back(&doing, tell)?;
        if now.shared && !target.shared {
            // (What stays open leads to nothing.)
            let _ = self.open_wall(&target, false);
        }
        Ok(target)
    }

    fn finish_going_back(&self, doing: &Doing, tell: Tell) -> Result<()> {
        let (target, from) = (&doing.target, doing.from.as_ref());
        tell(Step::GoingBack);
        // (The way back is not called off: there would be nothing to go to.)
        let tell: Tell = &mut |step| {
            tell(step);
            true
        };
        let home = self.home(&target.app.id);
        self.data_goes_back(doing)?;
        self.put(target, from)?;
        if !target.off {
            self.start(target, self.patience.update, tell).map_err(|why| match away(&why) {
                true => why,
                false => not_running(self.in_its_words(target, why)),
            })?;
        }
        // Only now that it runs is what the newer version left let go.
        self.inside(r#"cd "$1" && rm -rf data.failed before"#, &[&home])?; // (not shown)
        self.done(doing)?;
        // (After that: done again with the older copy in its place, it would be put back too.)
        self.inside(OLDER, &[&home]).map(drop)
    }

    /// The data of the version before is in its place again. (That may be cut off: until the
    /// files of that version are there, none may start with the computer, or a newer one would
    /// write into it.)
    fn data_goes_back(&self, doing: &Doing) -> Result<()> {
        let from = doing.from.as_ref().unwrap_or(&doing.target);
        self.stop(from)?;
        self.never_starts(from)?;
        self.inside(PUT_BACK, &[&self.home(&doing.target.app.id)]).map(drop)
    }

    /// Finish, or take back, what was cut off: the power went, the store was closed, the
    /// other computer went out of reach. To be asked whenever the store starts.
    pub fn mend(&self, id: &str, tell: Tell) -> Result<Mended> {
        match key_ok(id) && self.doing(id)?.is_some() {
            true => self.alone(id, || self.mend_now(id, tell)),
            false => Ok(Mended::Nothing),
        }
    }

    /// Before something else is done with it.
    fn mended(&self, id: &str, tell: Tell) -> Result<()> {
        self.mend_now(id, tell)?.or_why()
    }

    fn mend_now(&self, id: &str, tell: Tell) -> Result<Mended> {
        let Some(doing) = self.doing(id)? else { return Ok(Mended::Nothing) };
        journal::note(format!("Finishing what was cut off: {:?}", doing.stage)); // (not shown)
        let target = &doing.target;
        let done = match doing.stage {
            Stage::Installing => match self.set_up(target, tell) {
                Ok(()) => self.set_up_well(&doing),
                Err(why) if away(&why) => return Err(why),
                Err(why) => {
                    let why = self.in_its_words(target, why);
                    // (As after an update: it may have been in use since.)
                    if long_ago(doing.since) {
                        return Ok(Mended::Stuck(why));
                    }
                    return self.take_away(&doing).map(|()| Mended::TakenOff(why));
                }
            },
            Stage::Copying => {
                let now = self.installed(id)?;
                self.undo_copying(&now, tell)
            }
            Stage::Changing => self.finish_changing(&doing, tell).inspect_err(|_| {
                // (The firewall was only opened where it was to be shared.)
                if target.shared && doing.from.as_ref().is_some_and(|from| !from.shared) {
                    self.wall_as_it_is(target);
                }
            }),
            // (The new version may have been running for days, with nobody to say it had
            // come up: it is asked again, and kept if it does.)
            Stage::Switching => return self.switch_again(&doing, tell),
            Stage::GoingBack => self.finish_going_back(&doing, tell),
            Stage::Removing => self.take_away(&doing),
        };
        done.map(|()| Mended::Finished)
    }

    fn undo_copying(&self, now: &Installed, tell: Tell) -> Result<()> {
        self.inside(OLDER, &[&self.home(&now.app.id)])?;
        self.put(now, None)?;
        if !now.off {
            self.start(now, self.patience.first, &mut |step| {
                tell(step);
                true
            })?;
        }
        self.done(&Doing::new(Stage::Copying, now, None))
    }

    /// Let the other devices at home reach it, or this computer alone. That the app has an
    /// account first is the caller's to see to ([`super::account::is_made`]): without one,
    /// whoever comes first makes it theirs.
    pub fn share(&self, id: &str, shared: bool, tell: Tell) -> Result<Installed> {
        // (The firewall first where it is to be opened: with no password given for that,
        // nothing is shared.)
        let was = self.installed(id)?;
        if shared {
            self.open_wall(&was, true)?;
        }
        let changed = self.change(id, &|one| one.shared = shared, tell).inspect_err(|_| {
            if shared && !was.shared {
                self.wall_as_it_is(&was);
            }
        })?;
        if !shared {
            self.open_wall(&changed, false)?;
        }
        Ok(changed)
    }

    /// The firewall was opened for it and something went wrong: closed again, unless the app is
    /// shared all the same, or still may be, or cannot be asked.
    fn wall_as_it_is(&self, one: &Installed) {
        let id = &one.app.id;
        let shared = self.doing(id).and_then(|doing| match doing {
            Some(doing) => Ok(doing.target.shared || doing.from.is_some_and(|from| from.shared)),
            None => self.installed(id).map(|now| now.shared),
        });
        if matches!(shared, Ok(false)) {
            let _ = self.open_wall(one, false);
        }
    }

    /// Give it other folders of the person's.
    pub fn give_folders(&self, id: &str, folders: &BTreeMap<String, String>, tell: Tell) -> Result<Installed> {
        let folders = self.allowed(&self.installed(id)?.app, folders)?;
        self.change(id, &|one| one.folders = folders.clone(), tell)
    }

    /// Stop it, until the person starts it again, or start it.
    pub fn turn(&self, id: &str, on: bool, tell: Tell) -> Result<Installed> {
        self.change(id, &|one| one.off = !on, tell)
    }

    fn change(&self, id: &str, change: &dyn Fn(&mut Installed), tell: Tell) -> Result<Installed> {
        self.alone(id, || self.change_now(id, change, tell))
    }

    fn change_now(&self, id: &str, change: &dyn Fn(&mut Installed), tell: Tell) -> Result<Installed> {
        self.mended(id, tell)?;
        let old = self.installed(id)?;
        let mut new = old.clone();
        change(&mut new);
        if new == old && new.off {
            return Ok(new);
        }
        let doing = Doing::new(Stage::Changing, &new, Some(&old));
        self.set_doing(&doing)?;
        self.finish_changing(&doing, tell)?;
        Ok(new)
    }

    fn finish_changing(&self, doing: &Doing, tell: Tell) -> Result<()> {
        let (new, from) = (&doing.target, doing.from.as_ref());
        let mut set = |one: &Installed, was: Option<&Installed>, back: bool| {
            self.stop(was.unwrap_or(one))?;
            self.put(one, was)?;
            if one.off {
                Ok(())
            } else {
                self.start(one, self.patience.first, &mut |step| tell(step) || back)
            }
        };
        let (Err(why), Some(old)) = (set(new, from, false), from) else { return self.done(doing) };
        if away(&why) {
            return Err(why);
        }
        let why = self.in_its_words(new, why);
        set(old, Some(new), true)?;
        self.done(doing)?;
        Err(Told::new(format!("{NAME} didn't start that way, so nothing was changed."))
            .plain("The app didn't start that way, so nothing was changed.")
            .detail(why)
            .with_log()
            .into())
    }

    /// Is there data left of an app that was removed?
    pub fn kept(&self, id: &str) -> Result<bool> {
        Ok(key_ok(id) && self.find(id)?.is_none() && !self.kept_at(id)?.is_empty())
    }

    /// Where that is, or nothing.
    fn kept_at(&self, id: &str) -> Result<String> {
        let home = self.home(id);
        let there = self.machine.script(r#"[ ! -f "$1/kept" ] || echo yes"#, &[&home])?; // (not shown)
        Ok(if there.trim().is_empty() { String::new() } else { home })
    }

    /// Take an app away. Its data stays for when it is installed again, unless it is to go;
    /// what stayed of one removed earlier can still be made to go.
    pub fn remove(&self, id: &str, data_too: bool) -> Result<()> {
        let done = self.alone(id, || self.remove_now(id, data_too));
        if !done.as_ref().is_err_and(no_room) {
            return done;
        }
        // (Often the very reason to remove something. What was set aside is enough to note it.)
        self.machine.script(r#"rm -f "$1/.aside""#, &[&self.apps])?; // (not shown)
        self.alone(id, || self.remove_now(id, data_too))
    }

    /// Before the app goes and its data stays: where something was cut off, that is to be the
    /// data of a version that ran, and not what one that does not run made of it.
    fn data_to_keep(&self, id: &str) -> Result<()> {
        let home = self.home(id);
        // (What a power cut left of an earlier time is not to be put back any more.)
        let Some(doing) = self.doing(id)? else { return self.inside(LET_GO, &[&home]).map(drop) };
        let copied = || self.machine.script(r#"[ ! -d "$1/data.kept" ] || echo yes"#, &[&home]); // (not shown)
        match doing.stage {
            Stage::GoingBack => self.data_goes_back(&doing)?,
            Stage::Switching => not_in_the_middle(self.mend_now(id, &mut |_| true)?)?,
            Stage::Copying | Stage::Changing => {}
            Stage::Installing if !copied()?.trim().is_empty() => {
                // (Set up on data from an earlier time, and it does not come up: what stays is
                // that data as it was, and not what this version made of it.)
                if let Mended::Stuck(_) = self.mend_now(id, &mut |_| true)? {
                    journal::note("It never came up. Its data is as it was before it was set up again, without what was added since."); // (not shown)
                    self.take_away(&doing)?;
                }
                return Ok(());
            }
            Stage::Installing | Stage::Removing => return Ok(()),
        }
        self.inside(LET_GO, &[&home]).map(drop)
    }

    fn remove_now(&self, id: &str, data_too: bool) -> Result<()> {
        if !data_too && self.find(id)?.is_some() {
            self.data_to_keep(id)?;
        }
        let Some(found) = self.find(id)? else {
            let home = if data_too && key_ok(id) { self.kept_at(id)? } else { String::new() };
            if !home.is_empty() {
                self.inside(r#"rm -rf "$1""#, &[&home])?; // (not shown)
            }
            return Ok(());
        };
        let target = found.installed;
        if target.shared {
            // (What stays open leads to nothing. Not a reason to keep the app.)
            let _ = self.open_wall(&target, false);
        }
        let before = self.read_installed(&format!("{}/before/app.json", self.home(id))).ok().flatten();
        let cut_off = self.doing(id)?;
        let mut doing = Doing::new(Stage::Removing, &target, cut_off.map(|doing| doing.target).as_ref());
        doing.images =
            [Some(&target), before.as_ref(), doing.from.as_ref()].into_iter().flatten().flat_map(images).collect();
        doing.data_too = data_too;
        self.set_doing(&doing)?;
        self.take_away(&doing)
    }

    /// Take away what `doing` set up or is removing. An install that failed takes its data
    /// along, but for what was there from an earlier time, which is put back as it was.
    fn take_away(&self, doing: &Doing) -> Result<()> {
        let home = self.home(&doing.target.app.id);
        for one in [Some(&doing.target), doing.from.as_ref()].into_iter().flatten() {
            self.stop(one)?;
            self.never_starts(one)?;
        }
        let data = match (doing.stage, doing.data_too) {
            (Stage::Installing, _) => "restore", // (not shown)
            (_, true) => "gone",
            (_, false) => "kept",
        };
        self.inside(TAKE_AWAY, &[&home, data])?;
        let mut last = doing.clone();
        if doing.stage == Stage::Installing {
            last.images = images(&doing.target);
        }
        self.done(&last)?;
        // (Only empty where everything went.)
        self.machine.script(r#"rmdir "$1" 2>/dev/null || true"#, &[&home]).map(drop)
        // (not shown)
    }

    /// Where the app is opened from here.
    pub fn address(&self, installed: &Installed) -> Result<String> {
        self.machine.web(installed.port)
    }

    /// Where the other devices at home open it, once it is shared.
    pub fn address_at_home(&self, installed: &Installed) -> Option<String> {
        let at = self.machine.address().filter(|_| installed.shared)?;
        Some(format!("http://{at}:{}", installed.port)) // (not shown)
    }

    // ---- The steps these are made of.

    fn installed(&self, id: &str) -> Result<Installed> {
        let there = if key_ok(id) { self.read_installed(&format!("{}/app.json", self.home(id)))? } else { None };
        there.ok_or_else(not_there)
    }

    fn before(&self, id: &str) -> Result<Installed> {
        self.read_installed(&format!("{}/before/app.json", self.home(id)))?.ok_or_else(no_earlier)
    }

    fn read(&self, file: &str) -> Result<Option<String>> {
        let text = self.machine.script(r#"[ ! -f "$1" ] || cat "$1""#, &[file])?; // (not shown)
        Ok(Some(text).filter(|text| !text.trim().is_empty()))
    }

    fn read_installed(&self, file: &str) -> Result<Option<Installed>> {
        let Some(text) = self.read(file)? else { return Ok(None) };
        let installed: Installed = serde_json::from_str(&text).map_err(|e| Error::Parse(format!("{file}: {e}")))?; // (not shown)

        // (Checked as the list's are: this is what the files for systemd are written from.)
        match installed.app.problem() {
            Some(problem) => Err(Error::Parse(format!("{file}: {problem}"))), // (not shown)
            None => Ok(Some(installed)),
        }
    }

    fn doing(&self, id: &str) -> Result<Option<Doing>> {
        let file = format!("{}/doing.json", self.home(id));
        let Some(text) = self.read(&file)? else { return Ok(None) };
        serde_json::from_str(&text).map(Some).map_err(|e| Error::Parse(format!("{file}: {e}")))
        // (not shown)
    }

    fn set_doing(&self, doing: &Doing) -> Result<()> {
        still(&self.mark(&doing.target.app.id))?;
        let text = serde_json::to_string(doing).map_err(|e| Error::Parse(e.to_string()))?;
        self.write(&format!("{}/doing.json", self.home(&doing.target.app.id)), &text)
    }

    fn done(&self, doing: &Doing) -> Result<()> {
        still(&self.mark(&doing.target.app.id))?;
        let home = self.home(&doing.target.app.id);
        self.machine.script(r#"rm -f "$1/doing.json" && sync "$1""#, &[&home])?; // (not shown)

        // (Only images this set up itself, and only where nothing else runs them: Podman
        // turns that down.)
        for image in &doing.images {
            let _ = self.machine.ask(&["podman", "image", "rm", "--ignore", image]);
        }
        Ok(())
    }

    fn write(&self, file: &str, text: &str) -> Result<()> {
        self.machine.script_reading(WRITE, &[file], text).map(drop)
    }

    /// The folders of the person's that this app may be given: those it asks for, that are
    /// there.
    fn allowed(&self, app: &Server, folders: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>> {
        let mut allowed = BTreeMap::new();
        for folder in &app.folders {
            let Some(path) = folders.get(&folder.key).filter(|path| !path.is_empty()) else { continue };
            let there = self.machine.script(r#"cd "$1" 2>/dev/null && pwd -P || true"#, &[path])?; // (not shown)
            let there = there.trim_end_matches('\n');
            if !there.starts_with('/') || there == "/" {
                return Err(Told::new("That folder can't be opened.")
                    .detail(format!("{path} is not there, or your account may not look into it."))
                    .into());
            }
            allowed.insert(folder.key.clone(), there.to_string());
        }
        Ok(allowed)
    }

    /// Write everything that says how an app runs. `old` is what was there, some of whose
    /// files the new one may not have any more.
    fn put(&self, installed: &Installed, old: Option<&Installed>) -> Result<()> {
        let home = self.home(&installed.app.id);
        let files = quadlet::files(installed, &home)?;
        let mut folders: Vec<String> = Vec::new();
        for part in &installed.app.parts {
            for keeps in &part.keeps {
                folders.push(format!("{}/{}/{}", if keeps.again { "again" } else { "data" }, part.name, keeps.name));
            }
        }
        let mut words = vec![home.as_str()];
        words.extend(folders.iter().map(String::as_str));
        self.inside(
            r#"set -e
cd "$1"; shift
chmod 700 .
mkdir -p data folders secrets
for one; do mkdir -p "$one"; done"#, // (not shown)
            &words,
        )?;
        self.secrets(installed, &home)?;
        for folder in &installed.app.folders {
            let link = format!("{home}/folders/{}", folder.key);
            let to = installed.folders.get(&folder.key).map(String::as_str).unwrap_or("");
            self.machine.script(
                r#"set -e
rm -f "$1"
if [ -n "$2" ]; then ln -s "$2" "$1"; fi"#, // (not shown)
                &[&link, to],
            )?;
        }
        for (name, text) in &files {
            self.write(&format!("{}/{name}", self.units), text)?;
        }
        if let Some(old) = old {
            let gone = quadlet::files(old, &home)?.into_iter().map(|(name, _)| name);
            let gone: Vec<String> = gone.filter(|name| !files.iter().any(|(new, _)| new == name)).collect();
            self.take_files(&gone)?;
        }
        let text = serde_json::to_string(installed).map_err(|e| Error::Parse(e.to_string()))?;
        self.write(&format!("{home}/app.json"), &text)?;
        self.said_well(&["systemctl", "--user", "daemon-reload"])
    }

    /// It is not started any more, with the computer or otherwise, until it is `put` again.
    fn never_starts(&self, installed: &Installed) -> Result<()> {
        let files = quadlet::files(installed, &self.home(&installed.app.id))?;
        self.take_files(&files.into_iter().map(|(name, _)| name).collect::<Vec<_>>())?;
        self.said_well(&["systemctl", "--user", "daemon-reload"])
    }

    fn take_files(&self, names: &[String]) -> Result<()> {
        let mut words = vec![self.units.as_str()];
        words.extend(names.iter().map(String::as_str));
        self.machine
            .script(
                r#"cd "$1" 2>/dev/null || exit 0; shift
for one; do rm -f "$one"; done
sync ."#, // (not shown)
                &words,
            )
            .map(drop)
    }

    /// The passwords the parts of an app have among themselves: made up once, and kept.
    fn secrets(&self, installed: &Installed, home: &str) -> Result<()> {
        let mut made: BTreeMap<&str, String> = BTreeMap::new();
        for part in installed.app.parts.iter().filter(|part| !part.secrets.is_empty()) {
            let mut text = String::new();
            for (name, word) in &part.secrets {
                if !made.contains_key(word.as_str()) {
                    let file = format!("{home}/secrets/{word}.word");
                    let secret = match self.read(&file)? {
                        Some(secret) => secret.trim().to_string(),
                        None => {
                            let mut bytes = [0u8; 24];
                            getrandom::fill(&mut bytes).map_err(|e| Error::Unsupported(e.to_string()))?;
                            let secret = crumpet_fetch::http::hex(&bytes);
                            self.write(&file, &secret)?;
                            secret
                        }
                    };
                    made.insert(word, secret);
                }
                text += &format!("{name}={}\n", made[word.as_str()]);
            }
            self.write(&format!("{home}/secrets/{}.env", part.name), &text)?;
        }
        Ok(())
    }

    /// Start it with the computer from now on, and now, and wait until it answers.
    fn start(&self, installed: &Installed, patience: Duration, tell: Tell) -> Result<()> {
        match self.comes_up(installed, patience, tell)? {
            true => Ok(()),
            false => Err(Error::Unsupported("It was started, but did not answer in time.".into())),
        }
    }

    /// The same, saying whether it answered in that time: if not, it is running and may yet.
    fn comes_up(&self, installed: &Installed, patience: Duration, tell: Tell) -> Result<bool> {
        tell(Step::Starting);
        // Without this it would run only while the person is signed in. (Asks for nothing
        // where they are signed in at the computer; elsewhere it may be refused, and the app
        // then starts when they sign in.)
        let linger = self.machine.ask(&["loginctl", "enable-linger"]); // (not shown)
        if !linger.is_ok_and(|said| said.code == 0) {
            journal::note("It starts when you sign in: the system did not let it start before that.");
        }
        let names: Vec<String> = quadlet::names(installed).iter().map(|name| format!("{name}.service")).collect();
        // (Whatever it failed at before is not counted.)
        for name in &names {
            let _ = self.machine.ask(&["systemctl", "--user", "reset-failed", name]);
        }
        self.said_well(&["systemctl", "--user", "restart", "--no-block", &names[0]])?;
        let started = Instant::now();
        loop {
            std::thread::sleep(self.patience.pause);
            let mut failed = None;
            for name in quadlet::names(installed) {
                let unit = self.unit(&name)?;
                // (Down for a moment only, before systemd gets to it.)
                let down = unit.active == Active::Down && started.elapsed() > self.patience.pause * 15;
                if unit.active == Active::Failed || down || unit.restarts >= RESTARTS {
                    failed = Some("It stopped again right after it was started.");
                }
            }
            if let Some(failed) = failed {
                return Err(Error::Unsupported(failed.into()));
            }
            if self.answers(installed)? {
                return Ok(true);
            }
            if started.elapsed() >= patience {
                return Ok(false);
            }
            if !tell(Step::Starting) {
                return Err(Error::Cancelled);
            }
        }
    }

    /// Does every part say it is up?
    fn answers(&self, installed: &Installed) -> Result<bool> {
        for (name, part) in quadlet::names(installed).iter().zip(&installed.app.parts) {
            for asked in &part.ready {
                let mut words = vec!["podman", "exec", name];
                words.extend(asked.iter().map(String::as_str));
                let said = self.machine.ask(&words)?;
                if said.code != 0 || said.stdout.trim().is_empty() {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn unit(&self, name: &str) -> Result<Unit> {
        let service = format!("{name}.service"); // (not shown)
        let said = self.machine.ask(&["systemctl", "--user", "show", "-p", "ActiveState,NRestarts", &service])?;
        let told = |key: &str| said.stdout.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        Ok(Unit {
            active: match told("ActiveState") {
                Some("active") => Active::Up,
                Some("activating" | "reloading" | "deactivating") => Active::Coming,
                Some("failed") => Active::Failed,
                _ => Active::Down,
            },
            restarts: told("NRestarts").and_then(|count| count.parse().ok()).unwrap_or(0),
        })
    }

    fn stop(&self, installed: &Installed) -> Result<()> {
        for name in quadlet::names(installed) {
            let service = format!("{name}.service"); // (not shown)
            let said = self.machine.ask(&["systemctl", "--user", "stop", &service])?;
            // (5: there is no such service, which is as good as stopped.)
            if said.code != 0 && said.code != 5 {
                return Err(super::machine::well(said).err().unwrap_or(Error::Cancelled));
            }
        }
        Ok(())
    }

    fn said_well(&self, words: &[&str]) -> Result<()> {
        super::machine::well(self.machine.ask(words)?).map(drop)
    }

    /// Why it did not come up, with the last it said itself.
    fn in_its_words(&self, installed: &Installed, why: Error) -> String {
        let mut said = why.to_string();
        for name in quadlet::names(installed) {
            let service = format!("{name}.service"); // (not shown)
            let log = ["journalctl", "--user", "-u", &service, "-n", "40", "--no-pager", "-o", "cat"]; // (not shown)
            let Ok(log) = self.machine.ask(&log) else { continue };
            for line in log.stdout.lines() {
                journal::note(format!("{name}: {line}")); // (not shown)
            }
            if let Some(line) = log.stdout.lines().rev().find(|line| sounds_wrong(line)) {
                said += &format!(" It said: {}", line.trim().chars().take(200).collect::<String>());
                break;
            }
        }
        said
    }

    /// The first port from the app's own on that nothing listens at and no other app of
    /// ours has.
    fn free_port(&self, wanted: u16) -> Result<u16> {
        let listening = self.machine.script("cat /proc/net/tcp /proc/net/tcp6 2>/dev/null || true", &[])?; // (not shown)
        let mut taken = listening_at(&listening);
        taken.extend(self.list()?.into_iter().map(|found| found.installed.port));
        (wanted..=wanted.saturating_add(200))
            .find(|port| !taken.contains(port))
            .ok_or_else(|| Error::Unsupported("Every port this app could use is taken by something else.".into()))
    }

    /// Is there room for the images, and for a copy of the data where there is some?
    fn room_for(&self, app: &Server, now: Option<&Installed>) -> Result<()> {
        let home = self.home(&app.id);
        let said = self.inside(
            // (A little is set aside, so that an app can still be removed once the disk is full.)
            r#"mkdir -p "$1"
aside="${1%/*}/.aside"
[ -s "$aside" ] || head -c 65536 /dev/urandom > "$aside" || true
df -Pk "$1" | tail -n 1 | awk '{print $6, $4}'
store=$(podman info --format '{{.Store.GraphRoot}}' 2>/dev/null)
df -Pk "${store:-$1}" | tail -n 1 | awk '{print $6, $4}'
if [ -d "$1/data" ]; then du -sk "$1/data" | awk '{print "data", $1}'; else echo data 0; fi"#, // (not shown)
            &[&home],
        )?;
        let read = |line: Option<&str>| -> Option<(String, u64)> {
            let (at, kb) = line?.rsplit_once(' ')?;
            Some((at.to_string(), kb.parse::<u64>().ok()?.saturating_mul(1024)))
        };
        let mut lines = said.lines();
        // (Where a computer does not say, it is tried: what then fails is undone.)
        let (Some(ours), Some(store), Some((_, data))) = (read(lines.next()), read(lines.next()), read(lines.next()))
        else {
            return Ok(());
        };
        let processor = self.machine.script("uname -m", &[])?; // (not shown)
        let download = app.download(processor.trim());
        let new = app
            .parts
            .iter()
            .filter(|part| !now.is_some_and(|now| now.app.parts.iter().any(|had| had.digest == part.digest)));
        let images: u64 = new.map(|part| part.room.saturating_mul(1_000_000)).sum();
        let mut wants = BTreeMap::from([(ours.0.clone(), (ours.1, SPARE + download + data))]);
        let at = wants.entry(store.0).or_insert((store.1, SPARE));
        at.1 += images;
        match wants.values().find(|(free, wanted)| free < wanted) {
            Some((free, wanted)) => Err(Told::new(format!("Free up {} first.", human_size(wanted - free)))
                .detail(format!(
                    "It takes {} while it is set up, and {} is free.",
                    human_size(*wanted),
                    human_size(*free)
                ))
                .action(Action::FreeRoom)
                .into()),
            None => Ok(()),
        }
    }

    /// Download the images, each by its checksum, which Podman holds it to.
    fn fetch(&self, app: &Server, tell: Tell) -> Result<()> {
        let processor = self.machine.script("uname -m", &[])?; // (not shown)
        let of: u64 = app.download(processor.trim());
        let work = format!("{}/.fetching/{}", self.apps, app.id); // (not shown)
        let mut before = 0;
        for part in &app.parts {
            let image = part.pinned();
            if self.machine.ask(&["podman", "image", "exists", &image])?.code == 0 {
                before += part.sizes.get(processor.trim()).copied().unwrap_or(0);
                continue;
            }
            journal::note(format!("Downloading {image}")); // (not shown)

            // Podman says nothing of how far it is. What it has fetched is first put in a
            // folder, which is one of ours here, and its size is the answer.
            let pull = r#"rm -rf "$1" && mkdir -p "$1" && TMPDIR="$1" exec podman pull -q "$2""#; // (not shown)
            let on = AtomicBool::new(true);
            let pulled = std::thread::scope(|scope| {
                let pulling = scope.spawn(|| {
                    self.machine
                        .run(&["sh", "-c", pull, "sh", &work, &image], "", &|| on.load(Ordering::Relaxed))
                        .and_then(super::machine::well)
                });
                let mut most = 0;
                while !pulling.is_finished() {
                    let here = self.machine.script(r#"du -sk "$1" 2>/dev/null | cut -f1"#, &[&work]); // (not shown)
                    let here = here.ok().and_then(|kb| kb.trim().parse::<u64>().ok()).unwrap_or(0) * 1024;
                    most = here.max(most).min(part.sizes.get(processor.trim()).copied().unwrap_or(0));
                    if !tell(Step::Downloading(before + most, of)) {
                        on.store(false, Ordering::Relaxed);
                    }
                    std::thread::sleep(self.patience.pause.min(Duration::from_millis(500)));
                }
                pulling.join().unwrap_or(Err(Error::Cancelled))
            });
            let _ = self.machine.script(r#"rm -rf "$1""#, &[&work]); // (not shown)
            pulled.map_err(|e| match e {
                Error::Cancelled => Error::Cancelled,
                e if crumpet_fetch::told::sounds_offline(&e.to_string()) => {
                    Told::new(crumpet_fetch::told::NO_INTERNET).detail(e.to_string()).action(Action::TryAgain).into()
                }
                e => Told::new(format!("{NAME} couldn't be downloaded."))
                    .plain("The app couldn't be downloaded.")
                    .detail(format!("Podman said: {e}"))
                    .action(Action::TryAgain)
                    .with_log()
                    .into(),
            })?;
            before += part.sizes.get(processor.trim()).copied().unwrap_or(0);
        }
        // Podman leaves its last files to the computer to write down when it pleases: with the
        // power cut soon after, the app was there and could not be started.
        let written = r#"sync -f "$(podman info --format '{{.Store.GraphRoot}}')" || true"#; // (not shown)
        self.machine.script(written, &[])?;
        tell(Step::Downloading(of, of));
        Ok(())
    }

    /// Let it through the computer's own firewall, where one is on, or stop letting it.
    fn open_wall(&self, installed: &Installed, open: bool) -> Result<()> {
        let wall = self.machine.script(
            r#"if grep -qi '^ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null; then echo ufw
elif systemctl is-active --quiet firewalld 2>/dev/null; then echo firewalld; fi"#, // (not shown)
            &[],
        )?;
        let port = format!("{}/tcp", installed.port); // (not shown)
        let words: &[&str] = match (wall.trim(), open) {
            ("ufw", true) => &["ufw", "allow", &port],
            ("ufw", false) => &["ufw", "delete", "allow", &port],
            ("firewalld", true) => &["sh", "-c", FIREWALLD, "sh", "--add-port", &port],
            ("firewalld", false) => &["sh", "-c", FIREWALLD, "sh", "--remove-port", &port],
            _ => return Ok(()),
        };
        super::machine::well(self.machine.as_administrator(words)?).map(drop)
    }
}

const FIREWALLD: &str = r#"firewall-cmd "$1=$2" && firewall-cmd --permanent "$1=$2""#; // (not shown)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Active {
    Up,
    Coming,
    Down,
    Failed,
}

struct Unit {
    active: Active,
    /// How often systemd has started it again since it was last started by hand.
    restarts: u32,
}

/// Does this Podman ("podman version 5.4.2") read files that say how an app is run?
fn quadlets(version: &str) -> bool {
    let numbers = version.split_whitespace().last().unwrap_or("");
    let mut numbers = numbers.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)) >= (4, 4)
}

/// The ports something listens at, from `/proc/net/tcp`.
fn listening_at(tables: &str) -> Vec<u16> {
    tables
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace().skip(1);
            let (local, _, state) = (words.next()?, words.next()?, words.next()?);
            // (0A: listening.)
            (state == "0A").then(|| u16::from_str_radix(local.rsplit_once(':')?.1, 16).ok())?
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn podman_is_new_enough_from_4_4_on() {
        for (version, new_enough) in [
            ("podman version 4.3.1", false),
            ("podman version 4.4.0", true),
            ("podman version 4.10.0", true),
            ("podman version 5.4.2\n", true),
            ("podman version 6.0.0-dev", true),
            ("", false),
        ] {
            assert_eq!(quadlets(version), new_enough, "{version}");
        }
    }

    #[test]
    fn ports_that_are_listened_at_are_read_from_the_system() {
        let tables = "  sl  local_address rem_address   st tx_queue\n   0: 0100007F:1FA0 00000000:0000 0A 00000000\n   1: 0100007F:1FA1 0100007F:9999 01 00000000\n   0: 00000000000000000000000000000000:3442 00000000000000000000000000000000:0000 0A 0\n";
        assert_eq!(listening_at(tables), [8096, 13378]);
    }
}
