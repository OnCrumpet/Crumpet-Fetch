//! The first account of a server app, made by Crumpet Market right after it is set up.
//!
//! These apps wait for whoever opens them first and make that person their owner. On a
//! home network that need not be the one who installed it. So an app is shared with the
//! home only once it has its owner, and the person is asked for the name and the password
//! here, not sent to fill in the app's own first page.
//!
//! Each app has its own way in, read in its source and tried with the real one. The
//! password goes to the app alone: nothing of it is kept.
//!
//! The folders the app was given become its libraries at the same time, so that what is in
//! them is there when the person opens it.

use super::place::Owner;
use super::Installed;
use crate::install::journal;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::servers::{folder_name, Server};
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
    let said = asked(http, &format!("{base}{at}"), None)?;
    let said: Value = serde_json::from_str(&said).map_err(|e| Error::Parse(format!("{at}: {e}")))?; // (not shown)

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

/// What a folder holds, by its key: in Jellyfin's words, then in Audiobookshelf's.
const KINDS: &[(&str, &str, &str)] = &[
    ("video", "mixed", ""),          // (not shown)
    ("music", "music", ""),          // (not shown)
    ("photos", "homevideos", ""),    // (not shown)
    ("books", "books", "book"),      // (not shown)
    ("audiobooks", "books", "book"), // (not shown)
    ("podcasts", "", "podcast"),     // (not shown)
];

/// The folders the app was given: what to call each, where the app sees it, and what it
/// holds in the words `of` picks.
fn libraries<'a>(
    installed: &'a Installed,
    who: &'a Owner,
    of: fn(&(&str, &'static str, &'static str)) -> &'static str,
) -> impl Iterator<Item = (&'a str, &'a str, &'static str)> {
    let given = installed.app.folders.iter().filter(|folder| installed.folders.contains_key(&folder.key));
    given.filter_map(move |folder| {
        let kind = KINDS.iter().find(|(key, ..)| *key == folder.key).map(of).filter(|kind| !kind.is_empty())?;
        let name = who.folders.get(&folder.key).map_or(folder_name(&folder.key), String::as_str);
        Some((name, folder.at.as_str(), kind))
    })
}

/// Make the owner's account of the app at `base`.
pub fn make(http: &dyn Http, installed: &Installed, base: &str, who: &Owner) -> Result<()> {
    let (app, name, password) = (&installed.app, who.name.as_str(), who.password.as_str());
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
            let language = who.language.as_str();
            let (tongue, country) = language.split_once('-').unwrap_or((language, "US"));
            tell(
                "/Startup/Configuration", // (not shown)
                json!({"ServerName": app.name, "UICulture": language, "MetadataCountryCode": country, "PreferredMetadataLanguage": tongue}),
            )?;
            // (Reading it is what makes the account that the next call names.)
            asked(http, &format!("{base}/Startup/User"), None)?; // (not shown)
            tell("/Startup/User", json!({"Name": name, "Password": password}))?; // (not shown)

            // Reached from the home network once it is shared, never opened to the internet
            // by asking the router to.
            tell("/Startup/RemoteAccess", json!({"EnableRemoteAccess": true, "EnableAutomaticPortMapping": false}))?; // (not shown)

            // (After the last of these only its owner may do this. A library that is not made
            // is no reason to stop: it can be made on its own page.)
            for (name, at, kind) in libraries(installed, who, |kinds| kinds.1) {
                let name = crumpet_fetch::http::url_encode(name);
                let at = json!({"LibraryOptions": {"EnableRealtimeMonitor": true, "PathInfos": [{"Path": at}]}});
                let made = tell(&format!("/Library/VirtualFolders?collectionType={kind}&name={name}"), at); // (not shown)
                note(made);
            }
            tell("/Startup/Complete", json!({}))?; // (not shown)
        }
        "audiobookshelf" => {
            tell("/init", json!({"newRoot": {"username": name, "password": password}}))?; // (not shown)
            let mut to_make = libraries(installed, who, |kinds| kinds.2).peekable();
            if to_make.peek().is_some() {
                note(shelves(http, base, who, to_make));
            }
        }
        _ => return Err(Error::Unsupported("Make the account on the app's own page.".into())),
    }
    match is_made(http, app, base)? {
        true => Ok(()),
        false => Err(Error::Unsupported("The app didn't take the account. Try again, or open its own page.".into())),
    }
}

fn note(made: Result<()>) {
    if let Err(e) = made {
        journal::note(format!("A library wasn't made: {e}")); // (not shown)
    }
}

/// Audiobookshelf's libraries, which it makes for its owner alone.
fn shelves<'a>(
    http: &dyn Http,
    base: &str,
    who: &Owner,
    libraries: impl Iterator<Item = (&'a str, &'a str, &'static str)>,
) -> Result<()> {
    let sign_in = json!({"username": who.name.trim(), "password": who.password}).to_string();
    let read = |said: String| serde_json::from_str::<Value>(&said).map_err(|e| Error::Parse(e.to_string()));
    let said = read(asked(http, &format!("{base}/login"), Some(&sign_in))?)?; // (not shown)
    let token = ["accessToken", "token"].iter().find_map(|key| said["user"][key].as_str()); // (not shown)
    let key = format!("Bearer {}", token.ok_or_else(|| Error::Parse("no token".into()))?); // (not shown)
    let all = format!("{base}/api/libraries"); // (not shown)
    for (name, at, kind) in libraries {
        let podcast = kind == "podcast";
        let what = json!({
            "name": name, "mediaType": kind, "folders": [{"fullPath": at}],
            "icon": if podcast { "podcast" } else { "audiobookshelf" },
            "provider": if podcast { "itunes" } else { "google" },
        });
        let made = read(http.post_signed(&all, &key, &what.to_string())?)?;
        // It watches the folder from now on, but looks at what is in it only when told to.
        if let Some(id) = made["id"].as_str() {
            http.post_signed(&format!("{all}/{id}/scan"), &key, "{}")?; // (not shown)
        }
    }
    Ok(())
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
        fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
            assert_eq!(authorization, "Bearer mine");
            self.told.lock().unwrap().push(format!("{} {body}", url.strip_prefix("http://here").unwrap()));
            Ok(json!({"id": "new"}).to_string())
        }
        fn speak(&self, url: &str, tell: Option<&str>) -> Result<(u16, String)> {
            if url.ends_with("/login") {
                return Ok((200, json!({"user": {"token": "mine"}}).to_string()));
            }
            let mut told = self.told.lock().unwrap();
            let made = told.iter().any(|line| line.starts_with(self.last));
            if let Some(tell) = tell {
                told.push(format!("{} {tell}", url.strip_prefix("http://here").unwrap()));
            }
            Ok((200, json!({"StartupWizardCompleted": made, "isInit": made}).to_string()))
        }
    }

    fn app(id: &str) -> Installed {
        Installed::of(bundled().into_iter().find(|app| app.id == id).unwrap(), 1)
    }

    fn who(name: &str, password: &str) -> Owner {
        Owner { name: name.into(), password: password.into(), language: "de-DE".into(), folders: Default::default() }
    }

    #[test]
    fn each_app_gets_its_owner_in_its_own_way_and_only_once() {
        for (id, last) in [("jellyfin", "/Startup/Complete"), ("audiobookshelf", "/init")] {
            let (http, app) = (App { last, told: Default::default() }, app(id));
            assert!(!is_made(&http, &app.app, "http://here").unwrap());
            make(&http, &app, "http://here", &who(" Ada ", "correct horse")).unwrap();
            assert!(is_made(&http, &app.app, "http://here").unwrap());
            let told = http.told.lock().unwrap().join("\n");
            assert!(told.contains("\"Ada\"") && told.contains("correct horse"), "{told}");
            assert!(!told.contains("ibraries") && !told.contains("VirtualFolders"), "no folder, no library: {told}");
            assert!(id != "jellyfin" || told.contains("\"EnableAutomaticPortMapping\":false"), "{told}");
            assert!(make(&http, &app, "http://here", &who("Eve", "another word")).is_err());
        }
    }

    /// Under the name the person's language has for it, and before the app is closed to all
    /// but its owner.
    #[test]
    fn the_folders_it_was_given_become_its_libraries() {
        let ada = |key: &str, name: &str| Owner {
            folders: [(key.to_string(), name.to_string())].into(),
            ..who("Ada", "correct horse")
        };
        let mut one = app("jellyfin");
        one.folders.insert("video".into(), "/home/ada/Filme".into());
        let http = App { last: "/Startup/Complete", told: Default::default() };
        make(&http, &one, "http://here", &ada("video", "Filme & Serien")).unwrap();
        let told = http.told.lock().unwrap().clone();
        let made: Vec<&String> = told.iter().filter(|line| line.contains("VirtualFolders")).collect();
        let [made] = made[..] else { panic!("{told:?}") };
        assert!(made.contains("?collectionType=mixed&name=Filme%20%26%20Serien "), "{made}");
        assert!(made.contains("\"/media/video\"") && !made.contains("/home/ada"), "where the app sees it: {made}");
        assert!(told.last().unwrap().starts_with("/Startup/Complete"), "{told:?}");

        let mut one = app("audiobookshelf");
        one.folders.insert("podcasts".into(), "/home/ada/Podcasts".into());
        let http = App { last: "/init", told: Default::default() };
        make(&http, &one, "http://here", &ada("audiobooks", "Hörbücher")).unwrap();
        let told = http.told.lock().unwrap().join("\n");
        assert!(
            told.contains("/api/libraries") && told.contains("\"podcast\"") && told.contains("\"/podcasts\""),
            "{told}"
        );
        assert!(told.contains("\"Podcasts\"") && !told.contains("/audiobooks"), "{told}");
        assert!(told.ends_with("/api/libraries/new/scan {}"), "what is in it is looked at: {told}");
    }

    #[test]
    fn a_short_password_is_not_sent() {
        let http = App { last: "/init", told: Default::default() };
        assert!(make(&http, &app("audiobookshelf"), "http://here", &who("Ada", "short")).is_err());
        assert!(make(&http, &app("audiobookshelf"), "http://here", &who(" ", "correct horse")).is_err());
        assert!(http.told.lock().unwrap().is_empty());
    }
}
