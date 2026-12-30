//! Crumpet's server, and where it is.
//!
//! Some of what a client shows is only given out to somebody with a key that has to stay
//! secret, which one in an app does not. A small server (`server/` in this repository) has
//! those keys and passes the questions on. Everything else works without it: where there is
//! none, or the person switched it off, what needs it is not offered.

use crate::error::Result;
use crate::http::is_local;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Crumpet's own server. Empty until there is one: then nobody is asked, unless the
/// person gives the address of their own. (Whoever fills it in also changes what a client
/// says of servers: Crumpet Market tells people that it has none.)
pub const ADDRESS: &str = "";

/// The server to ask on this device, for a library kept at `library`: None where the person
/// switched it off, or there is none. Asked each time one is needed, so that switching it
/// off holds at once, in whichever Crumpet app that was done.
pub fn to_ask(library: &Path) -> Option<String> {
    let choice = Choice::read(library);
    choice.address().filter(|_| !choice.off)
}

/// What the person chose about the server, kept in one file every Crumpet app on the device
/// goes by (`server.json`, beside the shared library), as Family mode is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// Ask it nothing.
    pub off: bool,
    /// The address of a server of the person's own, asked instead of Crumpet's; empty for
    /// Crumpet's.
    pub own: String,
    /// What a newer app wrote here, kept for it.
    #[serde(flatten)]
    more: serde_json::Map<String, serde_json::Value>,
}

impl Choice {
    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "server.json")
    }

    /// What is chosen now. A file that is there and cannot be read may have said "off", so
    /// it counts as that until the person chooses again.
    pub fn read(library: &Path) -> Choice {
        match std::fs::read(Choice::file(library)) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|_| Choice { off: true, ..Choice::default() }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Choice::default(),
            Err(_) => Choice { off: true, ..Choice::default() },
        }
    }

    /// Change it, with what another app wrote a moment ago kept. A damaged file is kept beside
    /// it under another name; one that cannot be read just now is left alone, and nothing is
    /// changed.
    pub fn change(library: &Path, change: impl FnOnce(&mut Choice)) -> Result<()> {
        let file = Choice::file(library);
        let _turn = crate::turn::Turn::wait(&file);
        match std::fs::read(&file) {
            Ok(text) if serde_json::from_slice::<Choice>(&text).is_err() => {
                // (Copied, not moved: until the new one is written, this one says "off".)
                std::fs::copy(&file, crate::library::corrupt_path(&file, crate::library::now_unix()))?;
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let mut choice = Choice::read(library);
        change(&mut choice);
        crate::library::write_private(&file, serde_json::to_string_pretty(&choice)?.as_bytes())
    }

    /// The person's own server if they gave one that can be used, else Crumpet's; None where
    /// there is neither. (Whether it may be asked is [`to_ask`]'s to say.)
    pub fn address(&self) -> Option<String> {
        self.address_or(ADDRESS)
    }

    fn address_or(&self, crumpets: &str) -> Option<String> {
        if self.own.trim().is_empty() {
            return (!crumpets.is_empty()).then(|| crumpets.to_string());
        }
        address(&self.own)
    }
}

/// A server's address as typed, made whole: https, or http on the person's own network.
/// None where it is no such address.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let whole = match typed.split_once("://") {
        Some(_) => typed.to_string(),
        None if is_local(typed) => format!("http://{typed}"),
        None => format!("https://{typed}"),
    };
    let bare = whole.trim_end_matches('/');
    let whole = if bare.ends_with(':') { whole } else { bare.to_string() };
    let (scheme, rest) = whole.split_once("://")?;
    let fits = match scheme {
        "https" => true,
        "http" => is_local(&whole),
        _ => false,
    };
    let plain = !rest.is_empty()
        && !rest.starts_with(['/', ':'])
        && !rest.contains(['?', '#', '@', '\\'])
        && !rest.chars().any(|c| c.is_whitespace() || c.is_control());
    (fits && plain).then_some(whole)
}

#[cfg(test)]
mod tests;
