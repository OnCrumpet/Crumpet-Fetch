//! Moonshine, which does for Linux what [`super::sunshine`] does, in another way: each app
//! runs on a screen of its own that nobody sees, so that the computer stays free for whoever
//! sits at it, and needs no screen at all. It wants a graphics card that makes video through
//! Vulkan, and sends one app at a time.
//!
//! It is the same [`Host`] to the store. What differs: it has no account. Its control panel
//! answers this computer alone, and takes the digits there. New devices may ask only while the
//! person is adding one: that is switched off before it first starts, with each start and
//! after some minutes. A device that was not let in from here is marked as a stranger.
//!
//! Its panel is spoken to as version 0.24.0 has it (`ui/src/protocol.rs`).

use super::machine::well;
use super::pinned::{read_answer, whole, MOST};
use super::sunshine::{four, not_those, still_let_in, Device, Host, Owner, State, Waiting, OPEN_FOR};
use super::Machine;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told, NAME};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Its settings before it first starts, where it has none: no new devices, and the installed
/// apps besides Steam's games. What is not named here is as Moonshine has it. (Flathub's apps
/// are in folders of their own.)
const FIRST: &str = r#"# Made by Crumpet. Change it here or at http://localhost:47990
# Devices that are let in open apps; they don't switch this computer off.
allow_restart_shutdown = false

[webserver]
enable_pairing = false
port = 47989
port_https = 47984
certificate = "$HOME/.config/moonshine/cert.pem"
private_key = "$HOME/.config/moonshine/key.pem"

[[application_scanner]]
type = "steam"
library = "$HOME/.local/share/Steam"
command = ["/usr/bin/steam", "-steamos3", "-bigpicture", "steam://rungameid/{game_id}"]

[[application_scanner]]
type = "desktop"
directories = [
  "$HOME/.local/share/applications",
  "$HOME/.local/share/flatpak/exports/share/applications",
  "/var/lib/flatpak/exports/share/applications",
  "/usr/share/applications",
]
include_terminal = false
resolve_icons = true
"#; // (not shown)

fn first(name: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "-_. ".contains(c);
    let name: String = name.chars().filter(|c| plain(*c)).collect();
    if name.trim().is_empty() {
        return FIRST.into();
    }
    FIRST.replacen("\n", &format!("\nname = \"{name}\"\n"), 1)
}

/// Who is it run as, and can it be: its unit looks for its settings in `/home/<name>`.
const WHO: &str = r#"me=$(id -un) || exit 1
[ "$(readlink -f "/home/$me")" = "$(readlink -f "$HOME")" ] || me=
echo "$me""#; // (not shown)

/// The ports of pairing, picture, sound and buttons. Its panel's stays closed.
const PORTS: &str = "47984/tcp 47989/tcp 48010/tcp 47998/udp 47999/udp 48000/udp"; // (not shown)

/// As administrator, once: it starts with the computer, also where nobody signs in, and with
/// a firewall on, its ports are open. It may use the graphics card and make controllers:
/// whoever sits at the computer may, and a service nobody signed in for may not. (It alone is
/// given that, and not the person, whose other programs could then read every key.)
///
/// Each time it starts, no new device may ask: a computer that was switched off while one was
/// being added would else stay open.
///
/// What was changed for it is written down and taken back when it is switched off (`off`), and at once where this
/// does not get to its end.
const START: &str = r##"me=$1
at="/etc/systemd/system/moonshine@$me.service.d"
added=$(sed -n 's/^# added: //p' "$at/crumpet.conf" 2>/dev/null)
undo() {
  set +e
  # (Its package may be gone already, and its unit with it.)
  systemctl stop "moonshine@$me" 2>/dev/null
  systemctl disable "moonshine@$me" 2>/dev/null
  for one in $added; do
    if [ "$one" = linger ]; then loginctl disable-linger "$me"; continue; fi
    if command -v ufw; then ufw delete allow "$one"; fi
    if command -v firewall-cmd; then
      firewall-cmd --permanent "--remove-port=$one"
      firewall-cmd "--remove-port=$one"
    fi
  done >/dev/null 2>&1
  rm -f "$at/crumpet.conf"
  rmdir "$at" 2>/dev/null
  systemctl daemon-reload
  if systemctl is-active --quiet "moonshine@$me"; then echo "Moonshine still runs." >&2; return 1; fi
  return 0
}
if [ "$2" = off ]; then undo; exit; fi
trap '[ "$?" = 0 ] || { undo >/dev/null 2>&1; exit 1; }' EXIT
trap 'exit 1' HUP INT TERM
set -e
if [ ! -e "/var/lib/systemd/linger/$me" ] && loginctl enable-linger "$me"; then added="$added linger"; fi
if grep -qi '^ENABLED=yes' /etc/ufw/ufw.conf 2>/dev/null; then
  for one in $2; do
    said=$(LC_ALL=C ufw allow "$one")
    case $said in *kipping*) ;; *) added="$added $one" ;; esac
  done
elif systemctl is-active --quiet firewalld 2>/dev/null; then
  for one in $2; do
    if firewall-cmd --permanent "--query-port=$one" >/dev/null; then continue; fi
    added="$added $one"
    firewall-cmd --permanent "--add-port=$one"
    firewall-cmd "--add-port=$one"
  done
fi
groups=
for one in render input; do if getent group "$one" >/dev/null; then groups="$groups $one"; fi; done
closed='s/^ *enable_pairing *= *true/enable_pairing = false/'
mkdir -p "$at"
printf '%s\n' "# added: ${added# }" '[Service]' "SupplementaryGroups=${groups# }" \
  "ExecStartPre=-/usr/bin/sed -i --follow-symlinks \"$closed\" /home/%i/.config/moonshine/config.toml" > "$at/crumpet.conf"
systemctl daemon-reload
systemctl enable "moonshine@$me"
systemctl restart "moonshine@$me""##; // (not shown)

/// Close it after a while (`$2`, in seconds) whatever became of the store meanwhile, unless it
/// was opened anew: the file `$1` says by whom it was opened last. `$3` is its panel's port.
const LATER: &str = r##"echo "$$" > "$1" || exit
setsid bash -c '
sleep "$2"
[ "$(cat "$1")" = "$4" ] || exit
rm -f "$1"
tell="{\"action\":\"set_pairing\",\"enabled\":false}"
for try in 1 2 3; do
  if exec 3<>"/dev/tcp/127.0.0.1/$3"; then
    printf "POST /api/action HTTP/1.1\r\nHost: localhost:%s\r\nContent-Type: application/json\r\nX-Moonshine-Ui: 1\r\nContent-Length: %s\r\nConnection: close\r\n\r\n%s" "$3" "${#tell}" "$tell" >&3
    read -r -t 10 said <&3
    case $said in *" 200 "*) exit ;; esac
  fi
  sleep 5
done' bash "$1" "$2" "$3" "$$" </dev/null >/dev/null 2>&1 &"##; // (not shown)

const SOMEONE_ELSES: &str = "Someone else on this computer already uses Moonshine.";

const PANEL: u16 = 47990;

pub struct Moonshine {
    machine: Arc<dyn Machine>,
    /// Where it keeps its settings.
    settings: Option<PathBuf>,
    panel: u16,
    /// Where it is asked by other devices, as Sunshine is too.
    door: u16,
    /// How long it may take to come up after it was started.
    patience: Duration,
    /// The devices that were let in before anyone could ask, and those let in from here.
    /// (Nothing until it was opened.)
    known: Mutex<Option<Vec<String>>>,
}

impl Moonshine {
    /// The one of this computer.
    pub fn here(machine: Arc<dyn Machine>) -> Moonshine {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let settings = home.map(|home| home.join(".config/moonshine/config.toml")); // (not shown)
        Moonshine {
            machine,
            settings,
            panel: PANEL,
            door: 47989,
            patience: Duration::from_secs(40),
            known: Mutex::default(),
        }
    }

    /// Ask its panel something, or have it do something.
    fn ask(&self, path: &str, tell: Option<&Value>) -> Result<(u16, Value)> {
        let patience = Duration::from_secs(10);
        let place = (Ipv4Addr::LOCALHOST, self.panel).into();
        let mut line = TcpStream::connect_timeout(&place, patience).map_err(|e| Error::Network(e.to_string()))?;
        line.set_read_timeout(Some(patience))?;
        line.set_write_timeout(Some(patience))?;
        let verb = if tell.is_some() { "POST" } else { "GET" }; // (not shown)
        let tell = tell.map(Value::to_string).unwrap_or_default();
        // (Its panel turns away what does not name this computer, and a change that does not
        // say it comes from a panel: a website open in a browser here cannot do that.)
        let asked = [
            format!("{verb} {path} HTTP/1.1"), // (not shown)
            format!("Host: localhost:{}", self.panel),
            format!("Content-Length: {}", tell.len()), // (not shown)
            "Content-Type: application/json".into(),
            "X-Moonshine-Ui: 1".into(),
            "Connection: close".into(),
        ];
        line.write_all(format!("{}\r\n\r\n{tell}", asked.join("\r\n")).as_bytes())?;
        let (mut said, mut part) = (Vec::new(), [0u8; 16 * 1024]);
        while !whole(&said) {
            match line.read(&mut part).map_err(|e| Error::Network(e.to_string()))? {
                0 => break,
                _ if said.len() > MOST => break,
                read => said.extend_from_slice(&part[..read]),
            }
        }
        let (code, said) = read_answer(&said).ok_or_else(|| Error::Parse("no answer that can be read".into()))?; // (not shown)
        Ok((code, serde_json::from_str(&said).unwrap_or_default()))
    }

    /// How it is, as its panel has it.
    fn now(&self) -> Result<Value> {
        match self.ask("/api/snapshot", None)? {
            // (not shown)
            (200, now) if now["server"]["version"].is_string() => match now["server"]["config_path"].as_str() {
                // (It answers every user of this computer.)
                Some(its) if !self.is_own(its) => Err(Told::new(SOMEONE_ELSES).into()),
                _ => Ok(now),
            },
            (code, _) => Err(Error::Parse(format!("Moonshine's panel answered {code}"))), // (not shown)
        }
    }

    fn change(&self, tell: Value) -> Result<()> {
        match self.ask("/api/action", Some(&tell))? {
            // (not shown)
            (200, _) => Ok(()),
            (_, said) => Err(Told::new(format!("{NAME} didn't do that."))
                .detail(said["error"].as_str().unwrap_or_default())
                .action(Action::TryAgain)
                .into()),
        }
    }

    fn not_someone_elses(&self) -> Result<()> {
        match self.now() {
            Err(e) if e.told("").summary == SOMEONE_ELSES => Err(e),
            _ => Ok(()),
        }
    }

    fn is_own(&self, settings: &str) -> bool {
        let real = |path: &std::path::Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.settings.as_ref().is_none_or(|own| real(own) == real(settings.as_ref()))
    }

    /// Write down who is known (see `known`), also for when the store is started again.
    fn know(&self, with: impl FnOnce(&mut Option<Vec<String>>)) -> Result<()> {
        let mut known = self.known();
        with(&mut known);
        match (self.beside("crumpet-known.json"), &*known) {
            // (not shown)
            (Some(file), Some(known)) => {
                crumpet_fetch::library::write_private(&file, json!(known).to_string().as_bytes())
            }
            _ => Ok(()),
        }
    }

    /// A file of ours beside its settings.
    fn beside(&self, name: &str) -> Option<PathBuf> {
        self.settings.as_ref().map(|one| one.with_file_name(name))
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Option<Vec<String>>> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.is_none() {
            let written = self.beside("crumpet-known.json").and_then(|file| std::fs::read(file).ok()); // (not shown)
            *known = written.and_then(|written| serde_json::from_slice(&written).ok());
        }
        known
    }

    /// Who is let in, and since when: a device that is let in again is in the list already.
    fn paired(&self) -> Result<Vec<(String, Option<u64>)>> {
        let now = self.now()?;
        let all = now["devices"].as_array().into_iter().flatten();
        Ok(all.map(|one| (one["fingerprint"].as_str().unwrap_or("").into(), one["paired_at"].as_u64())).collect())
    }

    /// (Where that can't be arranged, the store closes it all the same, as it always does.)
    fn close_later(&self, after: Duration) {
        let Some(mark) = self.beside("crumpet-opened") else { return }; // (not shown)
        let (mark, after) = (mark.to_string_lossy(), after.as_secs().to_string());
        let _ = self.machine.as_ref().script(LATER, &[&mark, &after, &self.panel.to_string()]);
    }

    fn me(&self) -> Result<String> {
        match self.machine.as_ref().script(WHO, &[])?.trim() {
            "" => Err(Told::new("Moonshine can't be started for you here.")
                .detail("It looks for its settings in a folder of your name in /home, and yours is somewhere else.")
                .into()),
            me => Ok(me.to_string()),
        }
    }
}

/// (Closing the password question is "not installed" otherwise, which is not what it was for.)
fn unchanged(error: Error) -> Error {
    match error.told("").summary == crate::said::PASSWORD_NOT_GIVEN {
        true => crate::said::password_not_given_for_system(),
        false => error,
    }
}

impl Host for Moonshine {
    fn has_owner(&self) -> bool {
        false
    }

    fn open(&self, open: bool) -> Result<()> {
        if open {
            let here = self.paired()?.into_iter().map(|(id, _)| id).collect();
            self.know(|known| *known = known.take().or(Some(here)))?;
            self.close_later(OPEN_FOR + Duration::from_secs(5));
        }
        self.change(json!({"action": "set_pairing", "enabled": open}))?;
        // (Believed once it is so: this is what keeps others at home out.)
        if self.is_open()? == open {
            return Ok(());
        }
        Err(Told::new(if open {
            "New devices can't ask to be let in."
        } else {
            "New devices can still ask to be let in."
        })
        .detail("Open Moonshine's own page and look under Clients.")
        .action(Action::TryAgain)
        .into())
    }

    fn is_open(&self) -> Result<bool> {
        Ok(self.now()?["pairing"]["enabled"].as_bool() != Some(false))
    }

    fn state(&self) -> State {
        if self.now().is_ok() {
            State::Ready
        } else {
            State::Off
        }
    }

    fn set_up(&self) -> Result<State> {
        let up = self.state() == State::Ready;
        // (Both use the same ports: the second one would never come up.)
        let door = (Ipv4Addr::LOCALHOST, self.door).into();
        if !up && TcpStream::connect_timeout(&door, Duration::from_secs(1)).is_ok() {
            self.not_someone_elses()?;
            return Err(Told::new("Sunshine already does this on this computer.")
                .detail("Turn it off on its page first. Only one of the two can run at a time.")
                .into());
        }
        let settings = self.settings.as_ref().ok_or_else(|| Error::Unsupported("HOME is not set".into()))?; // (not shown)
        if !settings.exists() {
            // (By the computer's own name: every Moonshine is called "Moonshine" otherwise.)
            let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
            crumpet_fetch::library::write_private(settings, first(name.trim()).as_bytes())?;
        }
        if !up {
            self.turn(true)?;
        }
        let start = Instant::now();
        let open = loop {
            match self.is_open() {
                Ok(open) => break open,
                Err(_) if start.elapsed() < self.patience => std::thread::sleep(Duration::from_millis(500)),
                Err(_) => {
                    let _ = self.turn(false);
                    return Err(Told::new(format!("{NAME} was started but doesn't answer."))
                        .plain("Moonshine was started but doesn't answer.")
                        .detail("It needs a graphics card that makes video through Vulkan. On other computers, use Sunshine.")
                        .action(Action::TryAgain)
                        .with_log()
                        .into());
                }
            }
        };
        // (Settings that were there already may have it on.)
        if open {
            if let Err(e) = self.open(false) {
                let _ = self.turn(false);
                return Err(e);
            }
        }
        Ok(State::Ready)
    }

    fn turn(&self, on: bool) -> Result<()> {
        let me = self.me()?;
        let what = if on { PORTS } else { "off" }; // (not shown)
        well(self.machine.as_administrator(&["sh", "-c", START, "sh", &me, what]).map_err(unchanged)?).map(drop)
    }

    fn can_turn(&self) -> bool {
        true
    }

    fn leave(&self) -> Result<()> {
        // (Its package would be gone from under theirs.)
        self.not_someone_elses()?;
        self.turn(false)
    }

    fn make_owner(&self, _: &Owner) -> Result<()> {
        Ok(())
    }

    fn is_owner(&self, _: &Owner) -> Result<bool> {
        Ok(true)
    }

    fn waiting(&self, _: &Owner) -> Result<Vec<Waiting>> {
        let now = self.now()?;
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
        let mut all: Vec<&Value> = now["pairing"]["requests"].as_array().into_iter().flatten().collect();
        all.sort_by_key(|one| std::cmp::Reverse(one["since"].as_u64()));
        // (Every Moonlight calls itself "roth".)
        let named = |one: &Value| Some(text(one, "name")).filter(|name| name != "roth").unwrap_or_default(); // (not shown)
        let each = |one: &Value| Waiting { id: text(one, "id"), name: named(one), address: text(one, "address") };
        Ok(all.into_iter().map(each).collect())
    }

    /// It does not say whether the digits were right: the device is in the list then, maybe
    /// not for the first time, or it is not. Nobody else can ask any more once it is done.
    fn let_in(&self, owner: &Owner, device: &Waiting, digits: &str) -> Result<()> {
        let digits = four(digits)?;
        let before = self.paired()?;
        // (Many devices ask under the same id. The one that asked last has it.)
        let this = |one: &Waiting| one.id == device.id && one.address == device.address;
        let asked = self.waiting(owner)?;
        if !asked.iter().any(this) {
            return Err(not_those());
        }
        // (Whoever else asks meanwhile may be the one that gets in.)
        let mut alone = asked.len() == 1;
        self.change(json!({"action": "submit_pin", "id": device.id, "pin": digits}))?;
        let new = || -> Result<Vec<String>> {
            Ok(self.paired()?.into_iter().filter(|one| !before.contains(one)).map(|(id, _)| id).collect())
        };
        let start = Instant::now();
        while new()?.is_empty() {
            if start.elapsed() > self.patience.min(Duration::from_secs(10)) {
                return Err(not_those());
            }
            std::thread::sleep(Duration::from_millis(200));
            alone &= self.waiting(owner)?.iter().all(this);
        }
        // (Moonlight asks once more after it is in the list, and is turned away where nobody
        // may ask by then.)
        std::thread::sleep(self.patience / 12);
        let new = new()?;
        self.open(false)?;
        let [new] = new.as_slice() else {
            return Err(Told::new("More than one device was let in just now.")
                .detail("Look at the list, and remove what you don't know.")
                .into());
        };
        let was: Vec<String> = before.iter().map(|(id, _)| id.clone()).collect();
        // (With others asking, it stays marked, and nobody gets the other one's name.)
        self.know(|known| {
            let known = known.get_or_insert(was);
            known.extend(alone.then(|| new.clone()).filter(|new| !known.contains(new)));
        })?;
        if !alone {
            return Ok(());
        }
        let now = self.devices(owner)?.into_iter().find(|one| one.id == *new).map(|one| one.name).unwrap_or_default();
        // (Without a name it is "Device 40BA" there.)
        let name = match (now.strip_prefix("Device ").map_or(now.trim(), |_| ""), device.name.trim()) {
            ("", "") => device.address.trim(),
            ("", name) => name,
            _ => "",
        };
        if !name.is_empty() {
            // (It is let in, whether or not it can be told apart by a name.)
            let _ = self.change(json!({"action": "rename_device", "fingerprint": new, "name": name}));
        }
        Ok(())
    }

    fn devices(&self, _: &Owner) -> Result<Vec<Device>> {
        let now = self.now()?;
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
        let all = now["devices"].as_array().into_iter().flatten();
        let known = self.known();
        let stranger = |id: &String| known.as_ref().is_some_and(|known| !known.contains(id));
        let each = |one: &Value| {
            let id = text(one, "fingerprint"); // (not shown)
            Device { stranger: stranger(&id), id, name: text(one, "name") }
        };
        Ok(all.map(each).collect())
    }

    fn shut_out(&self, owner: &Owner, device: &Device) -> Result<()> {
        self.change(json!({"action": "unpair_device", "fingerprint": device.id}))?;
        // (Its list says so a moment later.)
        let start = Instant::now();
        while self.devices(owner)?.iter().any(|one| one.id == device.id) {
            if start.elapsed() > Duration::from_secs(5) {
                return Err(still_let_in());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }

    fn page(&self) -> String {
        format!("http://localhost:{}", self.panel) // (not shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::Output;

    /// A device in its list.
    #[derive(Clone)]
    struct Paired {
        fingerprint: String,
        name: String,
        at: u64,
        /// It is in the list only after it was asked for this often.
        after: u8,
    }

    /// Moonshine's panel as version 0.24.0 answers. The phone's digits are 0412. What a device
    /// asks under is not what it is known by afterwards, and the list is a moment behind.
    #[derive(Default)]
    struct Panel {
        open: bool,
        devices: Vec<Paired>,
        /// Removed, and still in its list the next time it is asked.
        leaving: Option<Paired>,
        /// It says yes to being closed and stays open.
        stubborn: bool,
        /// Somebody else gets in together with the next one.
        guest: bool,
        /// Another device asks too.
        crowd: bool,
        whose: Option<&'static str>,
        clock: u64,
    }

    impl Panel {
        fn pair(&mut self, fingerprint: &str) {
            self.clock += 1;
            self.devices.retain(|one| one.fingerprint != fingerprint);
            let (at, name) = (self.clock, "Device 40BA".to_string());
            self.devices.push(Paired { fingerprint: fingerprint.into(), name, at, after: 1 });
        }
    }

    fn panel(made: Panel) -> (u16, Arc<Mutex<Panel>>) {
        let made = Arc::new(Mutex::new(made));
        let (door, here) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), made.clone());
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut from in door.incoming().flatten() {
                let (mut said, mut part) = (Vec::new(), [0u8; 4096]);
                while !whole(&said) {
                    match from.read(&mut part) {
                        Ok(long @ 1..) => said.extend_from_slice(&part[..long]),
                        _ => break,
                    }
                }
                let said = String::from_utf8(said).unwrap();
                let Some((top, tell)) = said.split_once("\r\n\r\n") else { continue };
                assert!(top.contains(&format!("\r\nHost: localhost:{port}\r\n")), "{top}");
                let mut made = made.lock().unwrap();
                let (code, words) = if top.starts_with("GET /api/snapshot ") {
                    let phone = json!({"id": "a", "since": 1, "name": "roth", "address": "192.168.1.7"});
                    let tv = json!({"id": "b", "since": 2, "name": "TV", "address": "192.168.1.8"});
                    let asks = if made.crowd { json!([phone, tv]) } else { json!([phone]) };
                    let gone = made.leaving.take();
                    let mut devices = Vec::new();
                    for one in made.devices.iter_mut().chain(gone.clone().as_mut()) {
                        match one.after {
                            0 => devices
                                .push(json!({"fingerprint": one.fingerprint, "name": one.name, "paired_at": one.at})),
                            _ => one.after -= 1,
                        }
                    }
                    let asks = if made.open { asks } else { json!([]) };
                    (
                        200,
                        json!({"server": {"version": "0.24.0", "config_path": made.whose}, "devices": devices,
                                 "pairing": {"enabled": made.open, "requests": asks}}),
                    )
                } else {
                    assert!(top.starts_with("POST /api/action ") && top.contains("X-Moonshine-Ui: 1"), "{top}");
                    assert!(top.contains("Content-Type: application/json"), "{top}");
                    let tell: Value = serde_json::from_str(tell).unwrap();
                    let text = |key: &str| tell[key].as_str().unwrap().to_string();
                    let mut wrong = None;
                    match tell["action"].as_str().unwrap() {
                        "set_pairing" => made.open = tell["enabled"].as_bool().unwrap() || made.stubborn,
                        "submit_pin" if tell["pin"] == "0412" => {
                            made.pair(&format!("sum-of-{}", text("id")));
                            if std::mem::take(&mut made.guest) {
                                made.pair("sum-of-guest");
                            }
                        }
                        "submit_pin" => {}
                        "rename_device" => {
                            match made.devices.iter_mut().find(|one| one.fingerprint == text("fingerprint")) {
                                Some(one) => one.name = text("name"),
                                None => wrong = Some("This device is no longer paired."),
                            }
                        }
                        "unpair_device" => {
                            made.leaving =
                                made.devices.iter().find(|one| one.fingerprint == text("fingerprint")).cloned();
                            made.devices.retain(|one| one.fingerprint != text("fingerprint"));
                        }
                        other => panic!("{other}"),
                    }
                    match wrong {
                        Some(wrong) => (422, json!({"error": wrong})),
                        None => (200, json!({"message": "Saved."})),
                    }
                };
                let words = words.to_string();
                let _ = write!(from, "HTTP/1.1 {code} So\r\nContent-Length: {}\r\n\r\n{words}", words.len());
            }
        });
        (port, here)
    }

    /// A computer that does nothing but remember what its administrator was asked.
    struct Asked(Mutex<Vec<String>>, PathBuf);

    impl Machine for Asked {
        fn run(&self, _: &[&str], _: &str, _: &dyn Fn() -> bool) -> Result<Output> {
            Ok(Output { code: 0, stdout: "sam\n".into(), stderr: String::new() })
        }
        fn as_administrator(&self, words: &[&str]) -> Result<Output> {
            assert!(words[..4] == ["sh", "-c", START, "sh"]);
            self.0.lock().unwrap().push(words[4..].join(" "));
            if words[5] != "off" {
                // (It would begin with settings of its own, where there are none.)
                assert!(std::fs::read_to_string(&self.1).unwrap().contains("\nenable_pairing = false\n"));
            }
            Ok(Output { code: 0, stdout: String::new(), stderr: String::new() })
        }
        fn web(&self, _: u16) -> Result<String> {
            unreachable!()
        }
        fn address(&self) -> Option<String> {
            None
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("crumpet-moonshine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// A port that is taken, and where nobody answers for as long as it is held.
    fn nobody_there() -> (std::net::TcpStream, u16) {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let held = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let port = held.local_addr().unwrap().port();
        (held, port)
    }

    fn moonshine(name: &str, panel: u16, door: u16) -> (Moonshine, Arc<Asked>) {
        let settings = folder(name).join("config.toml");
        let machine = Arc::new(Asked(Mutex::default(), settings.clone()));
        let all = Moonshine {
            machine: machine.clone(),
            settings: Some(settings),
            panel,
            door,
            patience: Duration::ZERO,
            known: Mutex::default(),
        };
        (all, machine)
    }

    fn nobody() -> Owner {
        Owner { name: String::new(), password: String::new() }
    }

    fn summary(done: Result<()>) -> String {
        done.unwrap_err().told("").summary
    }

    #[test]
    fn devices_are_let_in_by_their_digits_and_nobody_can_ask_afterwards() {
        let (port, made) = panel(Panel { crowd: true, ..Panel::default() });
        let (moonshine, _) = moonshine("let-in", port, port);
        let moonshine = Moonshine { patience: Duration::from_millis(600), ..moonshine };
        assert_eq!((moonshine.state(), moonshine.has_owner()), (State::Ready, false));
        assert_eq!(moonshine.waiting(&nobody()).unwrap(), []);
        moonshine.open(true).unwrap();
        assert!(moonshine.is_open().unwrap());
        let waiting = moonshine.waiting(&nobody()).unwrap();
        assert_eq!(waiting.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);

        for digits in ["04", "0413"] {
            assert!(moonshine.let_in(&nobody(), &waiting[0], digits).is_err(), "{digits}");
        }
        // Another device asks under the same id by now.
        let other = Waiting { address: "192.168.1.66".into(), ..waiting[1].clone() };
        assert_eq!(summary(moonshine.let_in(&nobody(), &other, "0412")), "Those weren't the digits.");
        assert!(moonshine.devices(&nobody()).unwrap().is_empty());
        made.lock().unwrap().crowd = false;
        moonshine.let_in(&nobody(), &waiting[1], "0412").unwrap();
        // One without a name goes by where it is.
        let phone = Device { id: "sum-of-a".into(), name: "192.168.1.7".into(), stranger: false };
        assert_eq!(moonshine.devices(&nobody()).unwrap(), std::slice::from_ref(&phone));
        assert!(!made.lock().unwrap().open);

        // It was taken off there and asks again: it is in the list already.
        moonshine.open(true).unwrap();
        moonshine.let_in(&nobody(), &waiting[1], "0412").unwrap();
        assert_eq!(moonshine.devices(&nobody()).unwrap(), std::slice::from_ref(&phone));
        moonshine.shut_out(&nobody(), &phone).unwrap();
        assert!(moonshine.devices(&nobody()).unwrap().is_empty());
    }

    /// One that was not let in from here while it was open is shown as a stranger.
    #[test]
    fn who_got_in_without_digits_typed_here_is_marked() {
        let (port, made) = panel(Panel { open: true, ..Panel::default() });
        made.lock().unwrap().pair("sum-of-old");
        let (moonshine, _) = moonshine("strangers", port, port);
        let moonshine = Moonshine { patience: Duration::from_millis(600), ..moonshine };
        let _ = moonshine.paired();
        moonshine.open(true).unwrap();
        made.lock().unwrap().pair("sum-of-early");
        let _ = moonshine.paired();
        let waiting = moonshine.waiting(&nobody()).unwrap();
        moonshine.let_in(&nobody(), &waiting[0], "0412").unwrap();
        let devices = || moonshine.devices(&nobody()).unwrap().into_iter().map(|one| (one.id, one.name, one.stranger));
        let (all, unnamed) = (devices().collect::<Vec<_>>(), "Device 40BA".to_string());
        let old = ("sum-of-old".to_string(), unnamed.clone(), false);
        assert_eq!(
            all,
            [old, ("sum-of-early".into(), unnamed, true), ("sum-of-a".into(), "192.168.1.7".into(), false)]
        );

        // Two at once: nobody gets the other one's name, and it is closed.
        made.lock().unwrap().guest = true;
        moonshine.open(true).unwrap();
        let said = summary(moonshine.let_in(&nobody(), &waiting[0], "0412"));
        assert_eq!(said, "More than one device was let in just now.");
        let guest = || devices().find(|one| one.0 == "sum-of-guest").unwrap();
        assert!(guest().2 && !made.lock().unwrap().open);
        // Also once the store was started again.
        *moonshine.known.lock().unwrap() = None;
        assert!(guest().2 && devices().filter(|one| one.2).count() == 2);

        // With another one asking, nobody knows which of them it was.
        made.lock().unwrap().crowd = true;
        moonshine.open(true).unwrap();
        let waiting = moonshine.waiting(&nobody()).unwrap();
        moonshine.let_in(&nobody(), &waiting[0], "0412").unwrap();
        let tv = devices().find(|one| one.0 == "sum-of-b").unwrap();
        assert!(tv.2 && tv.1 == "Device 40BA", "{}", tv.1);
    }

    /// Whoever set it up before may have left it on.
    #[test]
    fn it_is_closed_when_it_is_set_up_and_stopped_where_it_does_not_close() {
        let (port, made) = panel(Panel { open: true, ..Panel::default() });
        let (open, asked) = moonshine("open", port, port);
        assert_eq!(open.set_up().unwrap(), State::Ready);
        assert!(!made.lock().unwrap().open && asked.0.lock().unwrap().is_empty());
        let written = std::fs::read_to_string(open.settings.as_ref().unwrap()).unwrap();
        // (Tried with 0.24.0: with a `[webserver]` of its own, it doesn't start without these.)
        for needed in ["port = 47989", "port_https = 47984", "certificate = ", "private_key = "] {
            assert!(written.contains(needed), "{needed}"); // (not shown)
        }
        // Settings that are there are the person's own.
        std::fs::write(open.settings.as_ref().unwrap(), "mine").unwrap();
        open.set_up().unwrap();
        assert_eq!(std::fs::read_to_string(open.settings.as_ref().unwrap()).unwrap(), "mine");

        let (port, _) = panel(Panel { open: true, stubborn: true, ..Panel::default() });
        let (stubborn, asked) = moonshine("stubborn", port, port);
        assert_eq!(stubborn.set_up().unwrap_err().told("").summary, "New devices can still ask to be let in.");
        assert_eq!(*asked.0.lock().unwrap(), ["sam off"]);
    }

    /// It answers every user of the computer, also those whose it is not.
    #[test]
    fn someone_elses_is_left_alone() {
        let (port, made) = panel(Panel { whose: Some("/home/mia/.config/moonshine/config.toml"), ..Panel::default() });
        let (theirs, asked) = moonshine("theirs", port, port);
        assert_eq!(theirs.state(), State::Off);
        for done in [theirs.set_up().map(drop), theirs.open(true), theirs.leave()] {
            assert_eq!(summary(done), SOMEONE_ELSES);
        }
        assert!(asked.0.lock().unwrap().is_empty() && !made.lock().unwrap().open);
    }

    #[test]
    fn other_devices_see_the_computers_own_name() {
        assert!(first("study-pc").contains("\nname = \"study-pc\"\n"));
        assert!(first("a\"\n[x]").contains("\nname = \"ax\"\n"));
        assert_eq!(first("\n"), FIRST);
    }

    #[test]
    fn one_that_does_not_come_up_is_not_left_on_and_sunshine_goes_first() {
        let (_held, port) = nobody_there();
        let (off, asked) = moonshine("off", port, port);
        assert!(off.set_up().unwrap_err().told("Moonshine").summary.contains("doesn't answer"));
        // (Without its panel's port, 47990.)
        let started = "sam 47984/tcp 47989/tcp 48010/tcp 47998/udp 47999/udp 48000/udp";
        assert_eq!(*asked.0.lock().unwrap(), [started, "sam off"]);

        let sunshine = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = Moonshine { door: sunshine.local_addr().unwrap().port(), ..off };
        assert_eq!(taken.set_up().unwrap_err().told("").summary, "Sunshine already does this on this computer.");
        assert_eq!(asked.0.lock().unwrap().len(), 2);
    }

    /// The store may be cut off while devices can ask. Whoever opened it last has its time.
    #[test]
    #[cfg(target_os = "linux")]
    fn it_closes_by_itself_later() {
        let (port, made) = panel(Panel { open: true, ..Panel::default() });
        let here = super::super::Here { elevate: "false".into() };
        let settings = folder("later").join("config.toml");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        let (moonshine, _) = moonshine("later-unused", port, port);
        let moonshine = Moonshine { machine: Arc::new(here), settings: Some(settings.clone()), ..moonshine };
        moonshine.close_later(Duration::from_secs(1));
        // (Opened anew: the first one does nothing any more.)
        moonshine.close_later(Duration::from_secs(600));
        std::thread::sleep(Duration::from_millis(1600));
        assert!(made.lock().unwrap().open);
        moonshine.close_later(Duration::ZERO);
        let start = Instant::now();
        while made.lock().unwrap().open {
            assert!(start.elapsed() < Duration::from_secs(10), "still open");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What the administrator does, in a folder of its own: what was changed for it is taken
    /// back, what was so before stays, and each start begins closed.
    #[test]
    #[cfg(target_os = "linux")]
    fn what_was_changed_for_it_is_taken_back_and_nothing_else() {
        use std::os::unix::fs::PermissionsExt;
        let root = folder("administrator");
        for one in ["bin", "etc/ufw"] {
            std::fs::create_dir_all(root.join(one)).unwrap();
        }
        std::fs::write(root.join("etc/ufw/ufw.conf"), "ENABLED=yes\n").unwrap();
        let log = root.join("log");
        let said = |program: &str, more: &str| {
            let file = root.join("bin").join(program);
            let does = format!("#!/bin/sh\necho \"{program} $*\" >> '{}'\n{more}\n", log.display());
            std::fs::write(&file, does).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        said("loginctl", "");
        said("systemctl", "case \"$1\" in is-active) exit 1;; esac");
        said("getent", "");
        // (47989 is open already, for something else of the person's.)
        said("ufw", "case \"$*\" in *47989*) echo 'Skipping adding existing rule';; *) echo 'Rule added';; esac");
        // (Only these: whether this computer has a firewall is not to matter.)
        for plain in ["sh", "sed", "grep", "mkdir", "rm", "rmdir", "cat"] {
            let real =
                ["/usr/bin", "/bin"].map(|at| PathBuf::from(at).join(plain)).into_iter().find(|one| one.exists());
            std::os::unix::fs::symlink(real.unwrap(), root.join("bin").join(plain)).unwrap();
        }
        let etc = format!("{}/etc/", root.display());
        let run = |what: &str| {
            let _ = std::fs::remove_file(&log);
            let script = START.replace("/etc/", &etc);
            let path = root.join("bin");
            let mut command = std::process::Command::new("sh");
            let done = command.args(["-c", &script, "sh", "crumpet-nobody", what]).env("PATH", path).output().unwrap();
            (done.status.success(), std::fs::read_to_string(&log).unwrap())
        };
        let (done, log) = run(PORTS);
        assert!(done && log.contains("loginctl enable-linger") && log.contains("ufw allow 48000/udp"), "{log}");
        assert!(log.trim_end().ends_with("systemctl restart moonshine@crumpet-nobody"), "{log}");
        let unit = root.join("etc/systemd/system/moonshine@crumpet-nobody.service.d/crumpet.conf");
        let written = std::fs::read_to_string(&unit).unwrap();
        assert!(written.contains("\nSupplementaryGroups=render input\n"), "{written}");

        // What it runs before each start.
        let closes = written.lines().find_map(|line| line.strip_prefix("ExecStartPre=-")).unwrap();
        let settings = root.join("config.toml");
        for (before, after) in
            [("enable_pairing = true", "enable_pairing = false"), ("name = \"true\"", "name = \"true\"")]
        {
            std::fs::write(&settings, format!("[webserver]\n{before}\n")).unwrap();
            let closes = closes.replace("/home/%i/.config/moonshine/config.toml", &settings.to_string_lossy());
            assert!(std::process::Command::new("sh").args(["-c", &closes]).status().unwrap().success(), "{closes}");
            assert_eq!(std::fs::read_to_string(&settings).unwrap(), format!("[webserver]\n{after}\n"));
        }

        // Started a second time, it still knows what it changed.
        std::fs::write(root.join("bin/ufw"), "#!/bin/sh\necho Skipping\n").unwrap();
        assert!(run(PORTS).0);
        said("ufw", "");
        let (done, log) = run("off");
        assert!(
            done && log.contains("systemctl stop")
                && log.contains("systemctl disable")
                && log.contains("loginctl disable-linger"),
            "{log}"
        );
        assert!(log.contains("ufw delete allow 48000/udp") && !log.contains("47989"), "{log}");
        assert!(!unit.exists());

        // One that fails half way leaves nothing behind.
        said("systemctl", "case \"$1\" in restart|is-active) exit 1;; esac");
        said("ufw", "echo 'Rule added'");
        let (done, log) = run(PORTS);
        assert!(!done && log.contains("ufw delete allow 48000/udp") && log.contains("disable-linger"), "{log}");
        assert!(!unit.exists());

        // Its package is gone already, and its unit with it; and one that goes on running.
        said("systemctl", "case \"$1\" in daemon-reload) ;; *) exit 1;; esac");
        assert!(run("off").0);
        said("systemctl", "");
        assert!(!run("off").0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
