//! Kodi installs its add-ons itself, from its own list. While it is open it listens to
//! programs on the same device, unless the person has switched that off (Settings,
//! Services, Control). It is told `InstallAddon(<name>)`, as a remote control would tell
//! it; it then asks the person on its own screen, and fetches the add-on if they say yes.
//! Then it is asked whether the add-on is there.
//!
//! There is no such call for taking one out or for bringing one up to date. Kodi does the
//! second by itself.
//!
//! \[Tried on 2026-12-29 with Kodi 20.5 as it is when new, and a made-up list of add-ons on
//! the same machine. Not with Kodi's own list. Kodi 21 has the same settings and calls in
//! its source.\]

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

/// The Kodi that is open on this device.
pub(super) struct Running {
    /// Where it answers questions (JSON-RPC).
    pub answers: SocketAddr,
    /// Where it is told what to do (its event server).
    pub listens: SocketAddr,
    /// With nothing to be seen of an install for this long, there will be none.
    pub patience: Duration,
}

impl Running {
    pub fn usual() -> Running {
        let here = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        Running { answers: here(9090), listens: here(9777), patience: Duration::from_secs(20) }
    }

    /// The version of an add-on that it has.
    pub fn version(&self, word: &str) -> Result<Option<String>> {
        let answer = self.ask("Addons.GetAddonDetails", json!({ "addonid": word, "properties": ["version"] }))?; // (not shown)
        Ok(answer["result"]["addon"]["version"].as_str().map(str::to_string))
    }

    /// Have it install one. The person answers Kodi's question in Kodi.
    pub fn install(&self, word: &str, going: &mut dyn FnMut() -> bool) -> Result<String> {
        if self.ask("Application.GetProperties", json!({ "properties": ["name"] }))?["result"]["name"].is_null() {
            return Err(not_heard()); // (not shown)
        }
        // (One that is there it keeps up to date itself, and would not ask again.)
        if let Some(version) = self.version(word)? {
            return Ok(version);
        }
        self.tell(&format!("InstallAddon({word})"))?; // (not shown)
        let (mut asked, mut quiet) = (false, Instant::now());
        loop {
            std::thread::sleep(self.patience.min(Duration::from_secs(1)));
            if !going() {
                return Err(Error::Cancelled);
            }
            if let Some(version) = self.version(word)? {
                return Ok(version);
            }
            if self.is_busy()? {
                (asked, quiet) = (true, Instant::now());
            } else if quiet.elapsed() > self.patience {
                return Err(match asked {
                    true => Told::new("Kodi did not install the add-on.")
                        .detail("Kodi asks on its own screen before it installs one. Try again, and choose Yes there.")
                        .action(Action::TryAgain)
                        .into(),
                    false => Told::new("Kodi didn't offer to install the add-on.")
                        .detail("It may not have this add-on for its version, or it may not have read its list of add-ons yet.")
                        .action(Action::TryAgain)
                        .into(),
                });
            }
        }
    }

    /// Is it asking the person something, or fetching an add-on?
    fn is_busy(&self) -> Result<bool> {
        let windows = ["yesnodialog", "extendedprogressdialog", "progressdialog"] // (not shown)
            .map(|name| format!("Window.IsActive({name})")); // (not shown)
        let answer = self.ask("XBMC.GetInfoBooleans", json!({ "booleans": windows }))?; // (not shown)
        Ok(answer["result"].as_object().is_some_and(|all| all.values().any(|open| *open == true)))
    }

    fn ask(&self, method: &str, params: Value) -> Result<Value> {
        let ask = || -> std::io::Result<Value> {
            let mut line = TcpStream::connect_timeout(&self.answers, Duration::from_secs(3))?;
            line.set_read_timeout(Some(Duration::from_secs(10)))?;
            let question = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
            line.write_all(question.to_string().as_bytes())?;
            // Between its answers it tells of what else goes on in it.
            for said in serde_json::Deserializer::from_reader(line.take(1024 * 1024)).into_iter::<Value>() {
                let said = said?;
                if said["id"] == 1 {
                    return Ok(said);
                }
            }
            Err(std::io::ErrorKind::UnexpectedEof.into())
        };
        ask().map_err(|e| {
            crate::install::journal::note(format!("Kodi: {e}")); // (not shown)
            not_heard()
        })
    }

    /// Kodi's event server, as `docs` in its source has it: a greeting, the thing to do, and
    /// a goodbye, each in one packet.
    fn tell(&self, what: &str) -> Result<()> {
        let line = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut who = [0u8; 4];
        let _ = getrandom::fill(&mut who);
        let hello = [b"Crumpet Market\0".as_slice(), &[0; 11]].concat(); // (Shown in Kodi. No picture.)
        let action = [&[1], what.as_bytes(), &[0]].concat();
        for (kind, body) in [(0x01, hello), (0x0A, action), (0x02, Vec::new())] {
            line.send_to(&packet(kind, who, &body), self.listens)?;
        }
        Ok(())
    }
}

fn packet(kind: u16, who: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut all = b"XBMC\x02\x00".to_vec();
    all.extend(kind.to_be_bytes());
    all.extend(1u32.to_be_bytes()); // the first
    all.extend(1u32.to_be_bytes()); // of one
    all.extend((body.len() as u16).to_be_bytes());
    all.extend(who);
    all.extend([0; 10]);
    all.extend(body);
    all
}

fn not_heard() -> Error {
    Told::new("Open Kodi, then try again.")
        .detail("Kodi installs its add-ons itself, so it has to be open. You can also do it in Kodi: go to Add-ons, then Install from repository.")
        .action(Action::TryAgain)
        .into()
}

pub(super) fn removes_its_own() -> Error {
    Told::new("Kodi removes its add-ons itself.")
        .detail("In Kodi, go to Add-ons, then My add-ons. Choose the add-on, then Uninstall.")
        .into()
}
