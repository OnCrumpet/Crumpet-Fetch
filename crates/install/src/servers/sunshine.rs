//! Sunshine, which sends the games of this computer to Moonlight on the person's other
//! devices. It is a program like any other and installed like one. What comes after that is
//! done here, and not left to its own page in a browser: letting it act as a controller,
//! starting it with the computer, its owner's account, and letting a device in with the four
//! digits that Moonlight shows.
//!
//! Its page is read and written as version 2026.914 has it. Everything goes to this computer
//! alone, held to the certificate Sunshine made here for itself.

use super::machine::well;
use super::pinned::{from_pem, reach, sum};
use super::Machine;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told, NAME};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It does not answer.
    Off,
    /// It waits for whoever opens it first.
    NoOwner,
    Ready,
}

/// A device that has Moonlight open and shows four digits now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    /// What it calls itself; may be empty.
    pub name: String,
    pub address: String,
}

/// A device that is let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    /// What it was called when it was let in; may be empty.
    pub name: String,
    /// It got in while devices could ask, and not by digits typed here.
    pub stranger: bool,
}

/// The owner's name and password, as they were given here.
#[derive(Clone, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    pub password: String,
}

impl Owner {
    /// To keep among the device's secrets. (A name has no line end in it: see [`Sunshine::make_owner`].)
    pub fn kept(&self) -> String {
        format!("{}\n{}", self.name, self.password)
    }

    pub fn from_kept(kept: &str) -> Option<Owner> {
        let (name, password) = kept.split_once('\n')?;
        Some(Owner { name: name.into(), password: password.into() })
    }

    /// One made up here, so that the person has nothing to think of: it is only asked for on
    /// Sunshine's own page.
    pub fn made_up() -> Result<Owner> {
        // (Letters and digits that are not taken for one another when they are typed over.)
        const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789"; // (not shown)
        let mut bytes = [0u8; 20];
        getrandom::fill(&mut bytes).map_err(|e| Error::Unsupported(e.to_string()))?;
        let password = bytes.iter().map(|byte| char::from(LETTERS[usize::from(byte % 32)])).collect();
        Ok(Owner { name: "crumpet".into(), password }) // (not shown)
    }
}

/// The Sunshine of this computer, its [Moonshine](super::moonshine), or a made-up one.
pub trait Host: Send + Sync {
    /// Is there an account that lets devices in? Without one, whoever sits at the computer
    /// does, and the `owner` below is not looked at.
    fn has_owner(&self) -> bool {
        true
    }

    /// Devices may ask to be let in from now on, or not any more. For one that would else
    /// take the digits from anybody at home.
    fn open(&self, _open: bool) -> Result<()> {
        Ok(())
    }

    /// May they ask now?
    fn is_open(&self) -> Result<bool> {
        Ok(true)
    }

    fn state(&self) -> State;

    /// Put the rest of it in place, once it is installed, and start it.
    fn set_up(&self) -> Result<State>;

    /// Start it, now and with the computer, or stop it and leave it off. (Only where
    /// [`Host::can_turn`].)
    fn turn(&self, on: bool) -> Result<()>;
    fn can_turn(&self) -> bool;

    /// Before it is removed: nothing of it starts any more.
    fn leave(&self) -> Result<()>;

    /// Make the first account, before anyone else at home does.
    fn make_owner(&self, owner: &Owner) -> Result<()>;

    /// Are these its owner's name and password?
    fn is_owner(&self, owner: &Owner) -> Result<bool>;

    /// The devices that show four digits now, the last to ask first.
    fn waiting(&self, owner: &Owner) -> Result<Vec<Waiting>>;

    /// Let a device in, with the digits it shows.
    fn let_in(&self, owner: &Owner, device: &Waiting, digits: &str) -> Result<()>;

    /// The devices that are let in.
    fn devices(&self, owner: &Owner) -> Result<Vec<Device>>;

    /// Let a device in no more.
    fn shut_out(&self, owner: &Owner, device: &Device) -> Result<()>;

    /// Its own page, for what is not done here.
    fn page(&self) -> String;
}

/// How long devices may ask after [`Host::open`], where that is not always so. Whoever opens
/// it closes it again by then; should that not happen, it closes by itself soon after.
pub const OPEN_FOR: Duration = Duration::from_secs(180);

/// Does Moonshine run here? It uses the same ports.
const OTHER: &str = r#"systemctl is-active --quiet "moonshine@*" 2>/dev/null && echo other; exit 0"#; // (not shown)

/// What it is told apart from others by, on Flathub and as systemd's unit.
const NAMED: &str = "dev.lizardbyte.app.Sunshine"; // (not shown)

/// Put its unit in place, which a Flatpak cannot do itself, and say "ask" where the system is
/// not told yet about the controllers it makes. Nothing where Sunshine is one of the system's
/// packages, which did all of it while installing.
const PARTS: &str = r#"command -v sunshine >/dev/null && exit 0
at=$(flatpak info --show-location "$1" 2>/dev/null)/files/share/sunshine
[ -d "$at" ] || exit 0
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$units" && cp "$at/systemd/user/app-$1.service" "$units/" && systemctl --user daemon-reload || exit 1
[ "$(cat /etc/udev/rules.d/60-sunshine.rules 2>/dev/null)" = "$2" ] || echo ask"#; // (not shown)

/// Who sits at the computer may make controllers, and use those Sunshine makes for the
/// devices that play. (Written here and not copied from the Flatpak: its files are the
/// person's own, any program of theirs can change them, and this is done as administrator.)
const RULES: &str = r#"KERNEL=="uinput", SUBSYSTEM=="misc", OPTIONS+="static_node=uinput", GROUP="input", MODE="0660", TAG+="uaccess"
KERNEL=="uhid", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", IMPORT{parent}="HID_*"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ENV{HID_PHYS}=="libvirtualhid/uhid/*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="input", KERNEL=="event*", ATTRS{phys}=="libvirtualhid/uhid/*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEM=="hidraw", KERNEL=="hidraw*", ENV{HID_NAME}=="Sunshine (libvirtualhid)*", GROUP="input", MODE="0660", TAG+="uaccess"
SUBSYSTEMS=="input", ATTRS{name}=="Sunshine (libvirtualhid)*", GROUP="input", MODE="0660", TAG+="uaccess""#; // (not shown)

/// As administrator, once: those rules (`$1`). With a firewall on, the ports of the games'
/// picture, sound and buttons (`$2`, `$3`). Its own page's port stays closed.
const ALLOW: &str = r#"set -e
if [ -n "$1" ]; then
  printf '%s\n' "$1" > /etc/udev/rules.d/60-sunshine.rules
  echo uhid > /etc/modules-load.d/60-sunshine.conf
  modprobe uhid || true
  udevadm control --reload-rules
  udevadm trigger --property-match=DEVNAME=/dev/uinput
  udevadm trigger --property-match=DEVNAME=/dev/uhid
fi
if grep -qi '^ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null; then
  for one in $2; do ufw allow "$one/tcp"; done
  for one in $3; do ufw allow "$one/udp"; done
elif systemctl is-active --quiet firewalld 2>/dev/null; then
  for one in $2; do set -- "$@" "--add-port=$one/tcp"; done
  for one in $3; do set -- "$@" "--add-port=$one/udp"; done
  shift 3
  firewall-cmd --permanent "$@" && firewall-cmd "$@"
fi"#; // (not shown)

/// Is a firewall on whose answer to these ports is not known to be yes?
const WALL: &str = r#"if grep -qi '^ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null; then echo wall
elif systemctl is-active --quiet firewalld 2>/dev/null; then echo wall; fi"#; // (not shown)

/// Its unit was named `sunshine` once. Not every desktop tells systemd that it is up, which
/// the unit waits for: there it is started as any app is that opens with the desktop.
const TURN: &str = r#"own="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/crumpet-sunshine.desktop"
for unit in "app-$1.service" sunshine.service; do
  systemctl --user cat "$unit" >/dev/null 2>&1 && break; unit=
done
[ -n "$unit" ] || exit 3
if [ "$2" = off ]; then rm -f "$own"; exec systemctl --user disable --now "$unit"; fi
systemctl --user enable "$unit" || exit 1
if ! systemctl --user is-active --quiet graphical-session.target; then
  mkdir -p "$(dirname "$own")" && printf '[Desktop Entry]\nType=Application\nName=Sunshine\n%s\nNoDisplay=true\n' \
    "Exec=systemctl --user start $unit" > "$own"
fi
systemctl --user reset-failed "$unit" 2>/dev/null
exec systemctl --user start "$unit""#; // (not shown)

/// The parts [`PARTS`] put among the person's own files.
const CLEAN: &str = r#"rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/app-$1.service"
systemctl --user daemon-reload"#; // (not shown)

pub struct Sunshine {
    machine: Arc<dyn Machine>,
    /// Where it keeps its settings.
    folder: Option<PathBuf>,
    /// How long it may take to come up after it was started. (It waits 5 seconds itself, for
    /// the desktop.)
    patience: Duration,
}

impl Sunshine {
    /// The one of this computer.
    pub fn here(machine: Arc<dyn Machine>) -> Sunshine {
        Sunshine { machine, folder: folder(), patience: Duration::from_secs(40) }
    }

    fn settings(&self) -> String {
        let file = self.folder.as_ref().map(|folder| folder.join("sunshine.conf")); // (not shown)
        file.and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default()
    }

    /// The port the others are counted from, which its settings may move.
    fn port(&self) -> u16 {
        let settings = self.settings();
        let mut lines = settings.lines().filter_map(|line| line.split_once('='));
        let port = lines.find(|(key, _)| key.trim() == "port").and_then(|(_, port)| port.trim().parse().ok()); // (not shown)
        port.unwrap_or(47989)
    }

    /// Ask its page something. It is held to the certificate it keeps beside its settings,
    /// where that can be read: any program here could answer in its place while it is off,
    /// and would be told the password.
    fn ask(&self, path: &str, who: Option<&Owner>, tell: Option<&Value>) -> Result<(u16, Value)> {
        let own = self.folder.as_ref().map(|folder| folder.join("credentials/cacert.pem")); // (not shown)
        let own = own.and_then(|own| std::fs::read_to_string(own).ok());
        let own = own.and_then(|text| from_pem(&text)).map(|certificate| sum(&certificate));
        let line = reach("127.0.0.1", self.port() + 1, own.as_deref(), Duration::from_secs(10))?;
        let who = who.map(|who| (who.name.as_str(), who.password.as_str()));
        let (code, said) = line.ask("localhost", path, who, tell.map(Value::to_string).as_deref())?;
        Ok((code, serde_json::from_str(&said).unwrap_or_default()))
    }
}

impl Host for Sunshine {
    fn state(&self) -> State {
        // (Without its owner it sends everyone on to the page where one is made.)
        match self.ask("/api/config", None, None) {
            // (not shown)
            Err(_) => State::Off,
            Ok((300..=399, _)) => State::NoOwner,
            Ok((200 | 401, _)) => State::Ready,
            // (Moonshine's page answers at the same place, and not like this.)
            Ok(_) => State::Off,
        }
    }

    /// (Windows and macOS need nothing more than what its installer did.)
    fn set_up(&self) -> Result<State> {
        if cfg!(target_os = "linux") {
            let machine: &dyn Machine = self.machine.as_ref();
            if !machine.script(OTHER, &[])?.trim().is_empty() {
                return Err(Told::new("Moonshine already does this on this computer.")
                    .detail("Turn it off on its page first. Only one of the two can run at a time.")
                    .into());
            }
            let parts = machine.script(PARTS, &[NAMED, RULES])?;
            let parts = if parts.trim().is_empty() { "" } else { RULES };
            if !parts.is_empty() || !machine.script(WALL, &[])?.trim().is_empty() {
                let from = self.port();
                let these = |by: &[i32]| -> String {
                    by.iter().map(|by| (i32::from(from) + by).to_string()).collect::<Vec<_>>().join(" ")
                };
                let (tcp, udp) = (these(&[-5, 0, 21]), these(&[9, 10, 11]));
                well(machine.as_administrator(&["sh", "-c", ALLOW, "sh", parts, &tcp, &udp])?)?;
            }
            // (See below: part of it may have been done, such as having it start at each sign-in.)
            self.turn(true).inspect_err(|_| drop(self.turn(false)))?;
        }
        let start = Instant::now();
        loop {
            match self.state() {
                State::Off if start.elapsed() < self.patience => std::thread::sleep(Duration::from_millis(500)),
                State::Off => {
                    // (Up later, with nobody here to make its account, it would be whose who
                    // at home opens its page first.)
                    let _ = self.turn(false);
                    return Err(Told::new(format!("{NAME} was started but doesn't answer."))
                        .plain("Sunshine was started but doesn't answer.")
                        .action(Action::TryAgain)
                        .with_log()
                        .into());
                }
                state => return Ok(state),
            }
        }
    }

    fn turn(&self, on: bool) -> Result<()> {
        self.machine.script(TURN, &[NAMED, if on { "on" } else { "off" }]).map(drop)
        // (not shown)
    }

    fn can_turn(&self) -> bool {
        cfg!(target_os = "linux")
    }

    fn leave(&self) -> Result<()> {
        if self.can_turn() {
            let _ = self.turn(false);
            self.machine.script(CLEAN, &[NAMED])?;
        }
        Ok(())
    }

    fn make_owner(&self, owner: &Owner) -> Result<()> {
        let (name, password) = (owner.name.as_str(), owner.password.as_str());
        // (A colon would end the name where it is signed in with.)
        if name.contains([':', '\n']) {
            return Err(Error::Unsupported("Choose a name without a colon.".into()));
        }
        if let Some(problem) = super::account::problem(name, password) {
            return Err(Error::Unsupported(problem.into()));
        }
        if self.state() == State::Ready {
            return Err(Error::Unsupported("This app has its owner already. Sign in on its page.".into()));
        }
        let tell = json!({"newUsername": name, "newPassword": password, "confirmNewPassword": password});
        self.ask("/api/password", None, Some(&tell))?; // (not shown)
        match self.is_owner(owner)? {
            true => Ok(()),
            false => {
                Err(Error::Unsupported("The app didn't take the account. Try again, or open its own page.".into()))
            }
        }
    }

    fn is_owner(&self, owner: &Owner) -> Result<bool> {
        Ok(self.ask("/api/config", Some(owner), None)?.0 == 200) // (not shown)
    }

    fn waiting(&self, owner: &Owner) -> Result<Vec<Waiting>> {
        let (code, said) = self.ask("/api/pin", Some(owner), None)?; // (not shown)
        let Some(all) = said["pairings"].as_array().filter(|_| code == 200) else {
            return Err(refused(code));
        };
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
        let each =
            |one: &Value| Waiting { id: text(one, "id"), name: text(one, "name"), address: text(one, "address") };
        Ok(all.iter().rev().map(each).collect())
    }

    fn let_in(&self, owner: &Owner, device: &Waiting, digits: &str) -> Result<()> {
        let digits = four(digits)?;
        let name = if device.name.trim().is_empty() { "Moonlight" } else { device.name.trim() };
        let tell = json!({"pairing_id": device.id, "pin": digits, "name": name});
        let (code, said) = self.ask("/api/pin", Some(owner), Some(&tell))?; // (not shown)
        match said["status"].as_bool() {
            Some(true) => Ok(()),
            Some(false) => Err(not_those()),
            None => Err(refused(code)),
        }
    }

    fn devices(&self, owner: &Owner) -> Result<Vec<Device>> {
        let (code, said) = self.ask("/api/clients/list", Some(owner), None)?; // (not shown)
        let all = said["named_certs"].as_array().ok_or_else(|| refused(code))?;
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
        Ok(all.iter().map(|one| Device { id: text(one, "uuid"), name: text(one, "name"), stranger: false }).collect())
    }

    fn shut_out(&self, owner: &Owner, device: &Device) -> Result<()> {
        self.ask("/api/clients/unpair", Some(owner), Some(&json!({"uuid": device.id})))?; // (not shown)
                                                                                          // (What counts is that it is gone, whatever was said to that.)
        if self.devices(owner)?.iter().any(|one| one.id == device.id) {
            return Err(still_let_in());
        }
        Ok(())
    }

    fn page(&self) -> String {
        format!("https://localhost:{}", self.port() + 1) // (not shown)
    }
}

pub(super) fn four(digits: &str) -> Result<String> {
    let digits: String = digits.chars().filter(|c| !c.is_whitespace()).collect();
    if digits.len() == 4 && digits.bytes().all(|digit| digit.is_ascii_digit()) {
        Ok(digits)
    } else {
        Err(Error::Unsupported("Type the four digits that Moonlight shows.".into()))
    }
}

/// (The device gives up on a wrong one, and shows new digits when it asks again.)
pub(super) fn not_those() -> Error {
    Told::new("Those weren't the digits.")
        .detail("Choose this computer in Moonlight again, and type the new ones it shows.")
        .into()
}

pub(super) fn still_let_in() -> Error {
    Told::new("That device is still let in.")
        .detail("Try again, or remove it on the app's own page.")
        .action(Action::TryAgain)
        .into()
}

fn refused(code: u16) -> Error {
    match code {
        401 | 403 => Told::new("That name or password isn't right.")
            .detail("They are the ones you chose for Sunshine.")
            .action(Action::Password)
            .into(),
        _ => {
            Told::new("This version of Sunshine is too old for that.").detail("Update Sunshine, then try again.").into()
        }
    }
}

/// A made-up one, for a demonstration and for tests: once it is set up, a TV asks to be let
/// in, with the digits 0412.
#[derive(Default)]
pub struct Pretend(Mutex<Made>);

#[derive(Default)]
struct Made {
    on: bool,
    owner: Option<Owner>,
    devices: Vec<Device>,
    without_owner: bool,
    shut: bool,
    jammed: bool,
}

impl Pretend {
    /// One that someone made the account of already, as on a computer that had it before.
    pub fn owned_by(owner: Owner) -> Pretend {
        Pretend(Mutex::new(Made { on: true, owner: Some(owner), ..Made::default() }))
    }

    /// One without an account, as Moonshine is. It is closed to new devices at first.
    pub fn without_owner() -> Pretend {
        Pretend(Mutex::new(Made { without_owner: true, shut: true, ..Made::default() }))
    }

    /// Somebody at home lets a device of theirs in, which they can while it is open.
    pub fn let_itself_in(&self) {
        let mut made = self.made();
        assert!(!made.shut);
        made.devices.push(Device { id: "guest".into(), name: "Guest".into(), stranger: true });
    }

    /// From now on it says no to being closed.
    pub fn jam(&self, jammed: bool) {
        self.made().jammed = jammed;
    }

    fn made(&self) -> MutexGuard<'_, Made> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn allowed(&self, owner: &Owner) -> Result<MutexGuard<'_, Made>> {
        let made = self.made();
        if made.without_owner || made.owner.as_ref() == Some(owner) {
            Ok(made)
        } else {
            Err(refused(401))
        }
    }
}

impl Host for Pretend {
    fn has_owner(&self) -> bool {
        !self.made().without_owner
    }
    fn open(&self, open: bool) -> Result<()> {
        let mut made = self.made();
        if made.jammed {
            return Err(Told::new("New devices can still ask to be let in.").action(Action::TryAgain).into());
        }
        made.shut = made.without_owner && !open;
        Ok(())
    }
    fn is_open(&self) -> Result<bool> {
        Ok(!self.made().shut)
    }
    fn state(&self) -> State {
        let made = self.made();
        match (made.on, &made.owner) {
            (false, _) => State::Off,
            _ if made.without_owner => State::Ready,
            (_, None) => State::NoOwner,
            _ => State::Ready,
        }
    }
    fn set_up(&self) -> Result<State> {
        self.turn(true)?;
        Ok(self.state())
    }
    fn turn(&self, on: bool) -> Result<()> {
        self.made().on = on;
        Ok(())
    }
    fn can_turn(&self) -> bool {
        true
    }
    fn leave(&self) -> Result<()> {
        self.turn(false)
    }
    fn make_owner(&self, owner: &Owner) -> Result<()> {
        self.made().owner = Some(owner.clone());
        Ok(())
    }
    fn is_owner(&self, owner: &Owner) -> Result<bool> {
        Ok(self.allowed(owner).is_ok())
    }
    fn waiting(&self, owner: &Owner) -> Result<Vec<Waiting>> {
        let made = self.allowed(owner)?;
        let tv = Waiting { id: "tv".into(), name: "Living room TV".into(), address: "192.168.1.8".into() };
        Ok(if made.devices.is_empty() && !made.shut { vec![tv] } else { Vec::new() })
    }
    fn let_in(&self, owner: &Owner, device: &Waiting, digits: &str) -> Result<()> {
        if four(digits)? != "0412" {
            return Err(not_those());
        }
        let device = Device { id: device.id.clone(), name: device.name.clone(), stranger: false };
        let mut made = self.allowed(owner)?;
        made.devices.push(device);
        made.shut = made.without_owner;
        Ok(())
    }
    fn devices(&self, owner: &Owner) -> Result<Vec<Device>> {
        Ok(self.allowed(owner)?.devices.clone())
    }
    fn shut_out(&self, owner: &Owner, device: &Device) -> Result<()> {
        self.allowed(owner)?.devices.retain(|one| one.id != device.id);
        Ok(())
    }
    fn page(&self) -> String {
        "https://localhost:47990".into() // (not shown)
    }
}

#[cfg(windows)]
fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("ProgramFiles")?).join("Sunshine/config"))
    // (not shown)
}

#[cfg(not(windows))]
fn folder() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let settings = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let flatpak = home.join(".var/app").join(NAMED).join("config/sunshine");
    let own = settings.join("sunshine");
    Some(if flatpak.is_dir() && !own.is_dir() { flatpak } else { own })
}

#[cfg(test)]
mod tests {
    use super::super::pinned::stand_in;
    use super::*;
    /// Sunshine as version 2026.914 answers, with a phone and then a TV asking to be let in.
    fn sunshine(name: &str, which: usize) -> (Sunshine, Arc<Mutex<Vec<String>>>) {
        let owner: Mutex<Option<String>> = Mutex::default();
        let let_in: Arc<Mutex<Vec<String>>> = Arc::default();
        let devices = let_in.clone();
        let gone = Mutex::new(String::new());
        let port = stand_in::web(0, move |line, who, told| {
            let mut owner = owner.lock().unwrap();
            let told: Value = serde_json::from_str(told).unwrap_or_default();
            if line == "POST /api/password" && owner.is_none() {
                let (name, password) = (told["newUsername"].as_str().unwrap(), told["newPassword"].as_str().unwrap());
                assert_eq!(told["confirmNewPassword"], password);
                *owner =
                    Some(format!("Basic {}", super::super::remote::base64(format!("{name}:{password}").as_bytes())));
                return (200, r#"{"status":true}"#.into());
            }
            match owner.as_deref() {
                None => return (307, String::new()),
                Some(owner) if owner != who => return (401, r#"{"error":"Unauthorized"}"#.into()),
                _ => (),
            }
            match line {
                "GET /api/config" => (200, "{}".into()),
                "GET /api/pin" => (200, r#"{"pairings":[{"id":"a","name":"Phone","address":"192.168.1.7","fingerprint":""},{"id":"b","name":"TV","address":"192.168.1.8","fingerprint":""}]}"#.into()),
                "POST /api/pin" => {
                    let right = told["pin"] == "0412";
                    if right {
                        devices.lock().unwrap().push(format!("{} {}", told["pairing_id"], told["name"]));
                    }
                    (200, json!({"status": right}).to_string())
                }
                "GET /api/clients/list" => {
                    let gone = gone.lock().unwrap();
                    let all = match gone.as_str() {
                        "" => json!([{"name": "TV", "uuid": "1"}]),
                        "1" => json!([]),
                        _ => json!([{"name": "Phone", "uuid": "kept"}]),
                    };
                    (200, json!({"named_certs": all, "status": true}).to_string())
                }
                "POST /api/clients/unpair" => {
                    *gone.lock().unwrap() = told["uuid"].as_str().unwrap().into();
                    (200, json!({"status": told["uuid"] == "1"}).to_string())
                }
                other => panic!("{other}"),
            }
        });
        let folder = std::env::temp_dir().join(format!("crumpet-sunshine-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("credentials")).unwrap();
        std::fs::write(folder.join("sunshine.conf"), format!("sunshine_name = attic\nport = {}\n", port - 1)).unwrap();
        std::fs::write(folder.join("credentials/cacert.pem"), stand_in::CERTIFICATES[which].0).unwrap();
        let machine = Arc::new(super::super::Here { elevate: "false".into() });
        (Sunshine { machine, folder: Some(folder), patience: Duration::ZERO }, let_in)
    }

    fn summary(error: Error) -> String {
        error.told("Sunshine").summary
    }

    #[test]
    fn it_gets_its_owner_and_lets_a_device_in_with_the_digits_it_shows() {
        let (sunshine, let_in) = sunshine("owner", 0);
        assert_eq!(sunshine.state(), State::NoOwner);
        let who = |name: &str, password: &str| Owner { name: name.into(), password: password.into() };
        for (name, password) in [("", "long enough"), ("sam", "short"), ("sam:", "long enough")] {
            assert!(sunshine.make_owner(&who(name, password)).is_err());
        }
        let owner = who("sam", "long: enough");
        sunshine.make_owner(&owner).unwrap();
        assert_eq!(sunshine.state(), State::Ready);
        assert!(sunshine.make_owner(&Owner::made_up().unwrap()).is_err());
        assert!(Owner::from_kept(&owner.kept()) == Some(owner.clone()));

        let waiting = sunshine.waiting(&owner).unwrap();
        assert_eq!(waiting.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["TV", "Phone"]);
        assert_eq!(
            summary(sunshine.let_in(&owner, &waiting[0], "04").unwrap_err()),
            "Type the four digits that Moonlight shows."
        );
        assert_eq!(summary(sunshine.let_in(&owner, &waiting[0], "0413").unwrap_err()), "Those weren't the digits.");
        sunshine.let_in(&owner, &waiting[0], " 04 12").unwrap();
        assert_eq!(*let_in.lock().unwrap(), ["\"b\" \"TV\""]);
        let tv = Device { id: "1".into(), name: "TV".into(), stranger: false };
        assert_eq!(sunshine.devices(&owner).unwrap(), std::slice::from_ref(&tv));
        sunshine.shut_out(&owner, &tv).unwrap();
        assert_eq!(sunshine.devices(&owner).unwrap(), []);
        // One that Sunshine keeps all the same.
        let kept = Device { id: "kept".into(), name: "Phone".into(), stranger: false };
        assert_eq!(summary(sunshine.shut_out(&owner, &kept).unwrap_err()), "That device is still let in.");

        let other = Owner { name: "sam".into(), password: "another one".into() };
        assert!(!sunshine.is_owner(&other).unwrap());
        let said = sunshine.waiting(&other).unwrap_err().told("Sunshine");
        assert_eq!((said.summary.as_str(), said.action), ("That name or password isn't right.", Action::Password));
    }

    #[test]
    fn another_program_in_its_place_is_told_nothing() {
        let (sunshine, _) = sunshine("other", 1);
        assert_eq!(sunshine.state(), State::Off);
        let said = sunshine.waiting(&Owner { name: "sam".into(), password: "long enough".into() });
        assert_eq!(summary(said.unwrap_err()), "Another computer answers at that address.");
    }

    /// This computer in a folder of its own, where Sunshine is a Flatpak.
    #[cfg(target_os = "linux")]
    struct InAFolder {
        root: PathBuf,
        /// What was done as administrator: how often, or a no from the person.
        asked: Mutex<Option<usize>>,
    }

    #[cfg(target_os = "linux")]
    impl InAFolder {
        fn new(name: &str) -> Arc<InAFolder> {
            use std::os::unix::fs::PermissionsExt;
            let root = std::env::temp_dir().join(format!("crumpet-sunshine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let at = root.join("app/files/share/sunshine");
            for folder in ["bin", "etc/udev/rules.d", "etc/modules-load.d", "app/files/share/sunshine/systemd/user"] {
                std::fs::create_dir_all(root.join(folder)).unwrap();
            }
            std::fs::write(at.join("systemd/user").join(format!("app-{NAMED}.service")), "[Service]").unwrap();
            let log = root.join("log");
            for (program, does) in [
                ("flatpak", format!("echo '{}'", root.join("app").display())),
                // (The unit is there once its file is; there is no firewall, and no desktop.)
                ("systemctl", format!(
                    "echo \"$*\" >> '{}'; case \"$*\" in *cat*) [ -f \"$XDG_CONFIG_HOME/systemd/user/$3\" ];; *is-active*) false;; esac",
                    log.display()
                )),
                ("modprobe", String::new()),
                ("udevadm", String::new()),
            ] {
                let file = root.join("bin").join(program);
                std::fs::write(&file, format!("#!/bin/sh\n{does}\n")).unwrap();
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            Arc::new(InAFolder { root, asked: Mutex::new(Some(0)) })
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.root.join("log")).unwrap_or_default()
        }
    }

    #[cfg(target_os = "linux")]
    impl Machine for InAFolder {
        fn run(&self, words: &[&str], input: &str, going: &dyn Fn() -> bool) -> Result<crate::os::Output> {
            let etc = format!("{}/etc/", self.root.display());
            let words: Vec<String> = words.iter().map(|word| word.replace("/etc/", &etc)).collect();
            let mut command = std::process::Command::new(&words[0]);
            let path = format!("{}:/usr/bin:/bin", self.root.join("bin").display());
            command.args(&words[1..]).env("PATH", path).env("XDG_CONFIG_HOME", self.root.join("config"));
            super::super::machine::run(command, input, going)
        }
        fn as_administrator(&self, words: &[&str]) -> Result<crate::os::Output> {
            match self.asked.lock().unwrap().as_mut() {
                Some(asked) => *asked += 1,
                None => return Err(crate::said::password_not_given()),
            }
            self.run(words, "", &|| true)
        }
        fn web(&self, port: u16) -> Result<String> {
            Ok(format!("http://127.0.0.1:{port}"))
        }
        fn address(&self) -> Option<String> {
            None
        }
    }

    /// What only the system can allow is written by this program, whatever stands in the
    /// person's own files, and is asked for once.
    #[test]
    #[cfg(target_os = "linux")]
    fn the_system_is_told_of_the_controllers_once_and_never_by_the_persons_own_files() {
        let there = InAFolder::new("rules");
        std::fs::create_dir_all(there.root.join("app/files/share/sunshine/udev/rules.d")).unwrap();
        let own = there.root.join("app/files/share/sunshine/udev/rules.d/60-sunshine.rules");
        std::fs::write(own, "RUN+=\"/home/sam/mine\"").unwrap();
        let (up, _) = sunshine("rules-up", 0);
        let up = Sunshine { machine: there.clone(), ..up };
        for _ in 0..2 {
            assert_eq!(up.set_up().unwrap(), State::NoOwner);
        }
        assert_eq!(*there.asked.lock().unwrap(), Some(1));
        let written = std::fs::read_to_string(there.root.join("etc/udev/rules.d/60-sunshine.rules")).unwrap();
        assert_eq!(written.trim_end(), RULES);
        assert!(there.log().contains("--user start app-dev.lizardbyte.app.Sunshine.service"), "{}", there.log());
        // Without a desktop that tells systemd so, it starts as any app does.
        let starts = there.root.join("config/autostart/crumpet-sunshine.desktop");
        assert!(std::fs::read_to_string(&starts).unwrap().contains("Exec=systemctl --user start app-"));
        up.leave().unwrap();
        assert!(
            !starts.exists()
                && !there.root.join("config/systemd/user/app-dev.lizardbyte.app.Sunshine.service").exists()
        );
        assert!(there.log().contains("disable --now"));
    }

    /// The two use the same ports: this one would come up later, without an owner.
    #[test]
    #[cfg(target_os = "linux")]
    fn it_is_not_set_up_beside_moonshine() {
        let there = InAFolder::new("beside");
        let file = there.root.join("bin/systemctl");
        let does = std::fs::read_to_string(&file).unwrap();
        std::fs::write(
            &file,
            does.replace("*is-active*) false;;", "*is-active*moonshine@*) true;; *is-active*) false;;"),
        )
        .unwrap();
        let (up, _) = sunshine("beside-up", 0);
        let up = Sunshine { machine: there.clone(), ..up };
        assert_eq!(summary(up.set_up().unwrap_err()), "Moonshine already does this on this computer.");
        assert!(!there.log().contains("enable") && *there.asked.lock().unwrap() == Some(0), "{}", there.log());
    }

    /// One that does not come up, and one whose person gives no password, is not left to
    /// start by itself later: whoever opened its page first could make it theirs.
    #[test]
    #[cfg(target_os = "linux")]
    fn one_that_could_not_be_set_up_is_not_left_on() {
        let there = InAFolder::new("off");
        // (Another certificate than its own answers: that is not Sunshine.)
        let (off, _) = sunshine("off-up", 1);
        let off = Sunshine { machine: there.clone(), ..off };
        assert!(summary(off.set_up().unwrap_err()).contains("doesn't answer"));
        assert!(
            there.log().trim_end().ends_with(".service") && there.log().contains("disable --now"),
            "{}",
            there.log()
        );
        // (Set to start at each sign-in, and then the start itself goes wrong.)
        let there = InAFolder::new("half");
        let file = there.root.join("bin/systemctl");
        let does = std::fs::read_to_string(&file)
            .unwrap()
            .replace("*is-active*) false;;", "*is-active*) false;; *' start '*) false;;");
        std::fs::write(&file, does).unwrap();
        let (off, _) = sunshine("half-up", 0);
        assert!(Sunshine { machine: there.clone(), ..off }.set_up().is_err());
        assert!(there.log().contains("disable --now"), "{}", there.log());
        assert!(!there.root.join("config/autostart/crumpet-sunshine.desktop").exists());
        let there = InAFolder::new("no-password");
        *there.asked.lock().unwrap() = None;
        let (off, _) = sunshine("no-password-up", 0);
        assert!(Sunshine { machine: there.clone(), ..off }.set_up().is_err());
        assert!(!there.log().contains("--user start"), "{}", there.log());
    }
}
