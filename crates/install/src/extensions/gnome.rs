//! GNOME Shell installs its extensions itself. It is asked to over the session's own bus,
//! as GNOME's site asks it through the browser: it shows the person its question, fetches
//! the version that is made for it, and answers once that is done. Without a GNOME session
//! nobody is there to be asked.
//!
//! \[Seen on 2026-12-29 with GNOME Shell 46 without its site: every call here and its answer,
//! but not the question, nor an install that went well. Those are as its source has them
//! (`js/ui/extensionDownloader.js`).\]

use crate::install::journal;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use std::collections::HashMap;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use zbus::blocking::connection::Builder;
use zbus::message::Body;
use zbus::zvariant::OwnedValue;

/// An answer that is not waited for by a person comes at once.
const AT_ONCE: Duration = Duration::from_secs(20);

fn call(method: &str, word: &str, within: Option<Duration>) -> zbus::Result<Body> {
    let line = Builder::session()?;
    let line = match within {
        Some(within) => line.method_timeout(within),
        None => line,
    };
    let (name, path) = ("org.gnome.Shell", "/org/gnome/Shell"); // (not shown)
    let answer = line.build()?.call_method(Some(name), path, Some("org.gnome.Shell.Extensions"), method, &(word,))?; // (not shown)
    Ok(answer.body())
}

fn not_heard(e: zbus::Error) -> Error {
    journal::note(format!("GNOME Shell: {e}")); // (not shown)
    Told::new("GNOME did not answer.")
        .detail("Its extensions can only be changed while you are signed in to a GNOME desktop.")
        .action(Action::TryAgain)
        .into()
}

pub(super) fn version(word: &str) -> Result<Option<String>> {
    let about = call("GetExtensionInfo", word, Some(AT_ONCE)); // (not shown)
    let about: HashMap<String, OwnedValue> = about.and_then(|body| body.deserialize()).map_err(not_heard)?;
    Ok(read_version(&about))
}

/// A number, 71.0 for the version 71. One that says none is still there.
fn read_version(about: &HashMap<String, OwnedValue>) -> Option<String> {
    about.get("uuid")?; // (not shown)
    let version = about.get("version").and_then(|version| f64::try_from(version).ok()); // (not shown)
    Some(version.map_or(String::new(), |version| version.to_string()))
}

pub(super) fn install(word: &str, going: &mut dyn FnMut() -> bool) -> Result<String> {
    let (tell, told) = std::sync::mpsc::channel();
    let asked = word.to_string();
    // (Not ended by `going`: the question is then still on the screen, for the person to
    // answer there.)
    std::thread::spawn(move || {
        let answer = call("InstallRemoteExtension", &asked, None); // (not shown)
        let _ = tell.send(answer.and_then(|body| body.deserialize::<String>()));
    });
    let answer = loop {
        match told.recv_timeout(Duration::from_millis(500)) {
            Ok(answer) => break answer,
            Err(RecvTimeoutError::Timeout) if going() => {}
            Err(_) => return Err(Error::Cancelled),
        }
    };
    match answer.as_deref() {
        Ok("successful") => version(word)?.ok_or_else(|| did_not("GNOME says it did, but the add-on isn't there.")), // (not shown)
        Ok("cancelled") => Err(Error::Cancelled), // (not shown)
        Ok(other) => Err(did_not(other)),
        // Its own errors: it could not reach its site, or there is no version for it.
        Err(zbus::Error::MethodError(name, said, _)) if name.starts_with("org.gnome.Shell.") => {
            journal::note(format!("GNOME Shell: {name}")); // (not shown)
            Err(did_not(said.as_deref().unwrap_or(name)))
        }
        Err(_) => Err(answer.map_err(not_heard).err().unwrap_or(Error::Cancelled)),
    }
}

fn did_not(said: &str) -> Error {
    Told::new("GNOME did not install the add-on.").detail(format!("GNOME said: {said}")).action(Action::TryAgain).into()
}

pub(super) fn remove(word: &str) -> Result<()> {
    let gone = call("UninstallExtension", word, Some(AT_ONCE)); // (not shown)
    let gone: bool = gone.and_then(|body| body.deserialize()).map_err(not_heard)?;
    if gone || version(word)?.is_none() {
        return Ok(());
    }
    Err(Told::new("GNOME did not remove the add-on.")
        .detail("An add-on that came with the system can only be switched off, in the Extensions app.")
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_says_a_version_as_a_number_and_nothing_for_what_it_has_not() {
        let about = |all: &[(&str, OwnedValue)]| {
            read_version(&all.iter().map(|(name, value)| (name.to_string(), value.clone())).collect())
        };
        let uuid = || OwnedValue::try_from(zbus::zvariant::Value::from("a@b")).unwrap();
        assert_eq!(about(&[]), None);
        assert_eq!(about(&[("uuid", uuid()), ("version", OwnedValue::from(71.0))]).as_deref(), Some("71"));
        assert_eq!(about(&[("uuid", uuid())]).as_deref(), Some(""));
    }
}
