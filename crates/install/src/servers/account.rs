//! The first account of a server app, made by Crumpet Market right after it is set up.
//!
//! These apps wait for whoever opens them first and make that person their owner. On a
//! home network that need not be the one who installed it. So an app is shared with the
//! home only once it has its owner, and the person is asked for the name and the password
//! here, not sent to fill in the app's own first page.
//!
//! Each app has its own way in, read in its source and tried with the real one. The
//! password goes to the app alone: nothing of it is kept.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::servers::Server;
use serde_json::{json, Value};

/// Can its first account be made from here?
pub fn known(app: &Server) -> bool {
    !app.account.is_empty()
}

/// Does the app at `base` have its owner?
pub fn is_made(http: &dyn Http, app: &Server, base: &str) -> Result<bool> {
    let (at, says) = match app.account.as_str() {
        "jellyfin" => ("/System/Info/Public", "StartupWizardCompleted"), // (not shown)
        "audiobookshelf" => ("/status", "isInit"),                       // (not shown)
        // (Not known: the person sees to it on the app's own page.)
        _ => return Ok(true),
    };
    let said: Value = serde_json::from_str(&asked(http, &format!("{base}{at}"), None)?)
        .map_err(|e| Error::Parse(format!("{at}: {e}")))?; // (not shown)
                                                           // (Not said at all is not a yes.)
    Ok(said[says].as_bool().unwrap_or(false))
}

/// What is wrong with a name and a password, before anything is asked of the app.
pub fn problem(name: &str, password: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Choose a name.")
    } else if password.chars().count() < 8 {
        Some("Choose a password of 8 characters or more.")
    } else {
        None
    }
}

/// Make the owner's account of the app at `base`. `language` is the person's, as `de-DE`.
pub fn make(http: &dyn Http, app: &Server, base: &str, name: &str, password: &str, language: &str) -> Result<()> {
    if let Some(problem) = problem(name, password) {
        return Err(Error::Unsupported(problem.into()));
    }
    if is_made(http, app, base)? {
        return Err(Error::Unsupported("This app has its owner already. Sign in on its page.".into()));
    }
    let name = name.trim();
    let tell = |at: &str, what: Value| asked(http, &format!("{base}{at}"), Some(&what.to_string())).map(drop);
    match app.account.as_str() {
        "jellyfin" => {
            let (tongue, country) = language.split_once('-').unwrap_or((language, "US"));
            tell(
                "/Startup/Configuration", // (not shown)
                json!({"UICulture": language, "MetadataCountryCode": country, "PreferredMetadataLanguage": tongue}),
            )?;
            // (Reading it is what makes the account that the next call names.)
            asked(http, &format!("{base}/Startup/User"), None)?; // (not shown)
            tell("/Startup/User", json!({"Name": name, "Password": password}))?; // (not shown)

            // Reached from the home network once it is shared, never opened to the internet
            // by asking the router to.
            tell("/Startup/RemoteAccess", json!({"EnableRemoteAccess": true, "EnableAutomaticPortMapping": false}))?; // (not shown)
            tell("/Startup/Complete", json!({}))?; // (not shown)
        }
        "audiobookshelf" => tell("/init", json!({"newRoot": {"username": name, "password": password}}))?, // (not shown)
        _ => return Err(Error::Unsupported("Make the account on the app's own page.".into())),
    }
    match is_made(http, app, base)? {
        true => Ok(()),
        false => Err(Error::Unsupported("The app didn't take the account. Try again, or open its own page.".into())),
    }
}

/// Ask the app something, or tell it something. It answers this computer alone.
fn asked(http: &dyn Http, url: &str, tell: Option<&str>) -> Result<String> {
    let (code, said) = http.speak(url, tell)?;
    match code {
        200..=299 => Ok(said),
        code => Err(Error::Status { code, url: url.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crumpet_fetch::servers::bundled;
    use std::sync::Mutex;

    /// An app that has no owner until it was told all it wants to know.
    struct App {
        last: &'static str,
        told: Mutex<Vec<String>>,
    }
    impl Http for App {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.into()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
        fn speak(&self, url: &str, tell: Option<&str>) -> Result<(u16, String)> {
            let mut told = self.told.lock().unwrap();
            let made = told.iter().any(|line| line.starts_with(self.last));
            if let Some(tell) = tell {
                told.push(format!("{} {tell}", url.strip_prefix("http://here").unwrap()));
            }
            Ok((200, json!({"StartupWizardCompleted": made, "isInit": made}).to_string()))
        }
    }

    fn app(id: &str) -> Server {
        bundled().into_iter().find(|app| app.id == id).unwrap()
    }

    #[test]
    fn each_app_gets_its_owner_in_its_own_way_and_only_once() {
        for (id, last) in [("jellyfin", "/Startup/Complete"), ("audiobookshelf", "/init")] {
            let (http, app) = (App { last, told: Default::default() }, app(id));
            assert!(!is_made(&http, &app, "http://here").unwrap());
            make(&http, &app, "http://here", " Ada ", "correct horse", "de-DE").unwrap();
            assert!(is_made(&http, &app, "http://here").unwrap());
            let told = http.told.lock().unwrap().join("\n");
            assert!(told.contains("\"Ada\"") && told.contains("correct horse"), "{told}");
            assert!(id != "jellyfin" || told.contains("\"EnableAutomaticPortMapping\":false"), "{told}");
            assert!(make(&http, &app, "http://here", "Eve", "another word", "en-US").is_err());
        }
    }

    #[test]
    fn a_short_password_is_not_sent() {
        let http = App { last: "/init", told: Default::default() };
        assert!(make(&http, &app("audiobookshelf"), "http://here", "Ada", "short", "en-US").is_err());
        assert!(make(&http, &app("audiobookshelf"), "http://here", " ", "correct horse", "en-US").is_err());
        assert!(http.told.lock().unwrap().is_empty());
    }
}
