//! Adding other people's stores: one place to paste an address, whatever kind of store
//! is behind it.
//!
//! The person need not know what kind of store they were given the address of. What
//! can be added is told apart by what the address answers with:
//!
//! * a **Flatpak store**: its `.flatpakrepo` file (`source::flatpaks`), on Linux;
//! * an **Android app repository** in F-Droid's format, by its link (`fdroid`), on
//!   Android;
//! * a **Crumpet store**, signed by whoever runs it: its `crumpet-store.json`, or just
//!   the name of its site (`source::signed`);
//! * a **list of apps**, unsigned (`source::own`), or of recipes, which say how to find
//!   an app on its maker's website (`recipe::from_outside`).
//!
//! # For a client
//!
//! 1. `Catalog::look_at_store(text, &have)` fetches and checks it and answers with an
//!    [`Offer`]: who it is, its key, how many apps, and [`Offer::warning`], the line to
//!    show before the person decides. Nothing is added yet. A refusal is told
//!    (`error.told(..)`). `Error::PlainHttp` is as for any other address: ask first.
//! 2. If the person agrees, [`Offer::accepted`] says what to keep, and how it is used
//!    from then on.
//!
//! [Not told apart yet, and refused with the list of what can be added: Homebrew taps,
//! Scoop buckets, AppStream catalogs, and GitLab and Forgejo servers.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::platform::{Os, Platform};
use crate::source::own::{self, slug, valid_address};
use crate::source::{flatpaks, signed};
use crate::told::{Action, Helper, Told};
use std::sync::Arc;

/// The stores the person added before, so that none is added twice.
#[derive(Debug, Clone, Default)]
pub struct Have {
    pub lists: Vec<own::Added>,
    pub flatpaks: Vec<flatpaks::Added>,
}

/// What to keep of a store once the person has agreed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accepted {
    /// Flatpak has to be told first (`install::add_store`), which gives what to keep
    /// for `Catalog::use_flatpak_stores`.
    Flatpak(flatpaks::Described),
    /// `fdroid::Offer::accept` gives what to keep for `Catalog::use_repositories`.
    Repository(crate::fdroid::Offer),
    /// For `Catalog::use_own_sources`.
    List(own::Added),
}

/// What is shown before a store is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// What kind of store it is, in a few words.
    pub kind: &'static str,
    pub name: String,
    /// Its own word on itself, where it has one.
    pub about: String,
    /// Who says they run it: a name, or the site it is at.
    pub by: String,
    pub address: String,
    /// The fingerprint of the key it signs with. `None`: it signs nothing.
    pub fingerprint: Option<String>,
    /// How many apps it has, where that is known before it is added.
    pub apps: Option<u64>,
    pub warning: String,
    /// What "More info" opens.
    pub detail: String,
    pub accepted: Accepted,
}

/// What is said of every store the person adds.
pub const WARNING: &str = "Crumpet Market doesn't check this store or its apps.";

pub const FLATPAK: &str = "Flatpak store";
pub const REPOSITORY: &str = "Android app repository";
pub const SIGNED: &str = "Crumpet store";
pub const LIST: &str = "List of apps";
pub const RECIPES: &str = "List of recipes";

/// Why an F-Droid repository is not added on this device.
pub fn for_android() -> Told {
    Told::new("This store has Android apps, so it can't be added here.")
        .detail("Add it in Crumpet Market on an Android phone, tablet or TV.")
}

fn host(address: &str) -> &str {
    address.split_once("://").map_or(address, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or("")
}

fn have_already(name: &str) -> Error {
    Told::new(format!("You already have {name}.")).into()
}

fn nothing_there(host: &str) -> Told {
    Told::new(format!("No store was found at {host}.")).detail(
        "Crumpet Market can add a Flatpak store (its .flatpakrepo file), a Crumpet store \
         (crumpet-store.json), an Android app repository in F-Droid's format, and a list of apps. \
         A store's own site usually gives the address to use.",
    )
}

/// An address as people type it: with `https://` where they left it out, and the key a
/// link names after `#key=` apart.
fn typed(text: &str) -> Option<(String, Option<String>)> {
    let text = text.trim();
    let text = text.strip_prefix("flatpak+").unwrap_or(text);
    let (address, fragment) = text.split_once('#').unwrap_or((text, ""));
    let address = match address.contains("://") {
        true => address.to_string(),
        false if address.contains('.') => format!("https://{address}"),
        false => return None,
    };
    let key = match fragment.strip_prefix("key=") {
        // One that is no key is no link: it was meant to say something.
        Some(key) => {
            let key = key.to_lowercase();
            Some((key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit())).then_some(key)?)
        }
        None => None,
    };
    valid_address(&address).then_some((address, key))
}

impl Offer {
    pub fn of_repository(offer: crate::fdroid::Offer) -> Offer {
        Offer {
            kind: REPOSITORY,
            name: offer.name.clone(),
            about: offer.description.clone(),
            by: host(&offer.address).to_string(),
            address: offer.address.clone(),
            fingerprint: Some(offer.fingerprint.clone()),
            apps: Some(offer.apps),
            warning: offer.warning.clone(),
            detail: offer.detail.clone(),
            accepted: Accepted::Repository(offer),
        }
    }
}

/// What a `.flatpakrepo` file, pasted by address or opened from disk, would add.
pub fn of_flatpak(text: &str, platform: &Platform, have: &Have) -> Result<Offer> {
    let store = flatpaks::read(text)?;
    if platform.os != Os::Linux {
        return Err(Told::new("This store has Linux apps, so it can't be added here.")
            .detail("Its apps are Flatpaks, which run on Linux only.")
            .into());
    }
    if !platform.linux.as_ref().is_some_and(|linux| linux.flatpak) {
        return Err(Told::new("Install Flatpak before adding this store.")
            .detail("Its apps are Flatpaks, and Flatpak isn't on this device.")
            .action(Action::Install(Helper::Flatpak))
            .into());
    }
    if have.flatpaks.iter().any(|known| known.address == store.address) {
        return Err(have_already(&store.name));
    }
    let by = Some(host(&store.homepage)).filter(|site| !site.is_empty()).unwrap_or(host(&store.address));
    Ok(Offer {
        kind: FLATPAK,
        name: store.name.clone(),
        about: store.about.clone(),
        by: by.to_string(),
        address: store.address.clone(),
        fingerprint: Some(store.fingerprint.clone()),
        apps: None,
        warning: WARNING.to_string(),
        detail: format!(
            "Whoever runs {} decides what is in it. Flatpak checks that each download is signed with the store's \
             key, and keeps each app in a sandbox with its own permissions. If an app needs something the store \
             doesn't have, it is fetched from Flathub. The store is added for you alone, not for others who use \
             this computer.",
            store.name
        ),
        accepted: Accepted::Flatpak(store),
    })
}

/// A store's name, told apart from those there are: app ids are made from it.
pub(crate) fn own_name(name: &str, address: &str, have: &Have) -> String {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    let name = if name.is_empty() { host(address).to_string() } else { name };
    let taken: Vec<&str> = have.lists.iter().map(|known| known.name.as_str()).collect();
    match taken.iter().any(|known| slug(known) == slug(&name)) {
        // (The site first: a name in app ids is cut short. One site can have two.)
        true => own::free_name(&format!("{} {name}", host(address)), &taken),
        false => name,
    }
}

fn of_signed(http: &Arc<dyn Http>, address: &str, key: Option<&str>, have: &Have) -> Result<Offer> {
    let found = signed::look(http.as_ref(), address, key)?;
    let name = own_name(&found.manifest.name, address, have);
    let added = own::Added { name: name.clone(), url: address.to_string(), key: found.key, off: false };
    let apps = own::OwnSources::new(http.clone(), vec![added.clone()]).count()?;
    let detail = match key {
        Some(_) => format!(
            "Whoever runs {name} decides what is in it. Crumpet Market checks that its list is signed with its key, \
             and that each download is the file the list names. It checks nothing about the apps themselves."
        ),
        None => format!(
            "Whoever runs {name} decides what is in it. Crumpet Market checks that its list is signed with its key, \
             and that each download is the file the list names. It checks nothing about the apps themselves. The \
             key is the one the store showed just now. Compare it with the one on the store's own page before you \
             add it."
        ),
    };
    let detail = match found.manifest.live.as_ref().is_some_and(|live| !live.search.is_empty()) {
        true => format!("{detail} It has a search of its own: what you search for is sent to it."),
        false => detail,
    };
    let operator = found.manifest.operator.name.trim().chars().take(80).collect::<String>();
    Ok(Offer {
        kind: SIGNED,
        about: found.manifest.summary.trim().chars().take(300).collect(),
        by: if operator.is_empty() { host(address).to_string() } else { operator },
        address: address.to_string(),
        fingerprint: Some(found.fingerprint),
        apps: Some(apps),
        warning: WARNING.to_string(),
        detail,
        accepted: Accepted::List(added),
        name,
    })
}

fn of_list(http: &Arc<dyn Http>, address: &str, have: &Have) -> Result<Offer> {
    let (name, apps) = own::look(http.as_ref(), address)?;
    let name = own_name(&name, address, have);
    Ok(Offer {
        kind: LIST,
        about: String::new(),
        by: host(address).to_string(),
        address: address.to_string(),
        fingerprint: None,
        apps: Some(apps as u64),
        warning: WARNING.to_string(),
        detail: format!(
            "Whoever runs {name} decides what is in it. The list isn't signed, so nobody can tell whether it was \
             changed by someone who got into its server. Crumpet Market checks a download only where the list gives \
             a checksum for it."
        ),
        accepted: Accepted::List(own::Added { name: name.clone(), url: address.to_string(), ..Default::default() }),
        name,
    })
}

/// Work out what is behind an address. Android repositories go by their links alone,
/// and are looked at by the catalog, which has the place they are kept.
pub(crate) fn look_at(text: &str, http: &Arc<dyn Http>, platform: &Platform, have: &Have) -> Result<Offer> {
    let (address, key) = typed(text).ok_or_else(|| {
        Told::new("That isn't an address.").detail("A store's address looks like https://apps.example.org.")
    })?;
    let host = host(&address).to_string();
    if ["flathub.org", "dl.flathub.org"].contains(&host.as_str()) && !address.contains("beta") {
        return Err(Told::new("Crumpet Market already has Flathub.")
            .detail("Its apps are in every search. It can be switched on and off under Plugins.")
            .into());
    }
    let site = address.split_once("://").map_or("https", |(scheme, _)| scheme);
    let well_known = format!("{site}://{host}{}", signed::WELL_KNOWN);
    let named_alone = address.split_once("://").is_some_and(|(_, rest)| rest.trim_end_matches('/') == host);
    // Only a site's name: a store there says so in the place agreed for it.
    let first = if named_alone { &well_known } else { &address };
    let known = |url: &str| have.lists.iter().find(|known| known.url.eq_ignore_ascii_case(url));
    let mut trouble = None;
    for url in [first, &address, &well_known] {
        if let Some(known) = known(url) {
            return Err(have_already(&known.name));
        }
        let text = match http.get(url) {
            Ok(text) => text,
            // Asked of the person first, by whoever shows this.
            Err(e @ (Error::PlainHttp { .. } | Error::Network(_))) => return Err(e),
            Err(e) => {
                trouble.get_or_insert(e);
                continue;
            }
        };
        if flatpaks::is_description(&text) {
            return of_flatpak(&text, platform, have);
        }
        if signed::is_manifest(&text) {
            return of_signed(http, url, key.as_deref(), have);
        }
        let json = serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|file| file["apps"].is_array() || file["recipes"].is_array());
        if json && key.is_none() {
            let mut offer = of_list(http, url, have)?;
            if crate::recipe::is_shelf(&text) {
                offer.kind = RECIPES;
                offer.detail = format!(
                    "Whoever runs {} decides what is in it. A recipe says which website an app is fetched from, and \
                     how to find its newest version there. Crumpet Market doesn't check that the website is the \
                     maker's. The list isn't signed, so nobody can tell whether it was changed by someone who got \
                     into its server.",
                    offer.name
                );
            }
            return Ok(offer);
        }
        if json {
            return Err(Told::new("This store isn't signed.")
                .detail("The link names a key, and what is there is a plain list of apps, which anyone could have put there.")
                .into());
        }
    }
    match trouble {
        // It may well be there: the server had trouble answering.
        Some(e @ (Error::RateLimited { .. } | Error::Status { code: 500.., .. })) => Err(e),
        _ => Err(nothing_there(&host).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Web(HashMap<String, String>);
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url).cloned().ok_or_else(|| Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            unreachable!()
        }
    }

    const LIST_TEXT: &str = r#"{"name":"Workshop apps","apps":[{"id":"a","name":"A","releases":[{"version":"1","files":[{"url":"a.zip"}]}]}]}"#;
    const REPO: &str = "[Flatpak Repo]\nTitle=Teapot\nUrl=https://apps.example.org/repo\nHomepage=https://teapot.example\nGPGKey=mDMEay0BmBYJKwYBBAHaRw8BAQdAH5kH2dnZgAjF2tNPkyTQkUOv9K2daVaIE0x/XoelZPc=\n";

    fn web(files: &[(&str, &str)]) -> Arc<dyn Http> {
        Arc::new(Web(files.iter().map(|(url, text)| (url.to_string(), text.to_string())).collect()))
    }

    fn arch() -> Platform {
        Platform::preset("linux-x64-arch").unwrap()
    }

    fn said(result: Result<Offer>) -> String {
        result.unwrap_err().told("").summary
    }

    #[test]
    fn a_plain_list_and_a_flatpak_store_are_told_apart() {
        let web = web(&[
            ("https://example.org/apps.json", LIST_TEXT),
            ("https://example.org/teapot.flatpakrepo", REPO),
            ("https://example.org/page", "<html>hello</html>"),
        ]);
        let mut have = Have::default();
        let list = look_at("example.org/apps.json", &web, &arch(), &have).unwrap();
        assert_eq!((list.kind, list.apps, list.fingerprint.is_none()), (LIST, Some(1), true));
        assert_eq!((list.name.as_str(), list.by.as_str()), ("Workshop apps", "example.org"));
        let Accepted::List(added) = list.accepted else { panic!() };
        have.lists.push(added);
        assert_eq!(
            said(look_at("https://example.org/apps.json", &web, &arch(), &have)),
            "You already have Workshop apps."
        );

        let store = look_at(" https://example.org/teapot.flatpakrepo ", &web, &arch(), &have).unwrap();
        assert_eq!((store.kind, store.name.as_str(), store.by.as_str()), (FLATPAK, "Teapot", "teapot.example"));
        let windows = Platform::preset("windows-x64").unwrap();
        assert!(said(look_at("example.org/teapot.flatpakrepo", &web, &windows, &have)).contains("has Linux apps"));
        let mut bare = arch();
        bare.linux.as_mut().unwrap().flatpak = false;
        let refused = look_at("example.org/teapot.flatpakrepo", &web, &bare, &have).unwrap_err().told("");
        assert_eq!(refused.action, Action::Install(Helper::Flatpak));

        assert!(said(look_at("https://example.org/page", &web, &arch(), &have)).contains("No store was found"));
        assert!(said(look_at("https://flathub.org", &web, &arch(), &have)).contains("already has Flathub"));
        for odd in ["hello", "", "file:///etc/passwd", "https://example.org/apps.json#key=12"] {
            assert_eq!(said(look_at(odd, &web, &arch(), &have)), "That isn't an address.", "{odd}");
        }
        let unsigned = format!("https://example.org/apps.json#key={}", "a".repeat(64));
        assert_eq!(said(look_at(&unsigned, &web, &arch(), &Have::default())), "This store isn't signed.");
    }

    #[cfg(feature = "net")]
    #[test]
    fn the_demo_has_a_store_of_each_kind() {
        use crate::demo;
        let catalog = crate::Catalog::demo(arch());
        let look = |address: &str| catalog.look_at_store(address, &Have::default()).unwrap();
        // Found by its name alone, since it is in the place agreed for that.
        let signed = look("meadow.example");
        assert_eq!((signed.name.as_str(), signed.apps), ("Meadow", Some(2)));
        assert!(signed.fingerprint.is_some());
        let Accepted::List(added) = signed.accepted else { panic!("a list") };
        let problems = |file: &str| own::problems(&catalog.http().get(file).unwrap(), file, true);
        assert_eq!(problems("https://meadow.example/.well-known/apps.json"), [""; 0]);
        let mut with = crate::Catalog::demo(arch());
        with.use_own_sources(vec![added]);
        let almanac = crate::model::AppId::parse("own:meadow/almanac").unwrap();
        let price =
            |with: &crate::Catalog| with.details(&almanac).unwrap().release.unwrap().options[0].plan.verb.clone();
        assert_eq!(price(&with), "See it at its store");
        assert!(with.added_store_of(&almanac).unwrap().live.sells());
        with.set_stores_owned([("meadow".to_string(), ["almanac".to_string()].into())].into());
        assert_eq!(price(&with), "Install");
        assert!(look(demo::FLATPAK_STORE).fingerprint.is_some());
        assert!(look(demo::OWN_SOURCE).fingerprint.is_none());
    }

    #[test]
    fn two_lists_of_one_name_are_kept_apart() {
        let web = web(&[("https://b.example/apps.json", LIST_TEXT)]);
        let first = own::Added {
            name: "Workshop Apps".into(),
            url: "https://a.example/apps.json".into(),
            ..Default::default()
        };
        let have = Have { lists: vec![first], ..Default::default() };
        let offer = look_at("b.example/apps.json", &web, &arch(), &have).unwrap();
        assert_eq!(offer.name, "b.example Workshop apps");
    }

    #[cfg(feature = "net")]
    #[test]
    fn a_signed_store_is_found_by_the_name_of_its_site() {
        let (secret, public) = signed::new_key().unwrap();
        let sum = "ab".repeat(32);
        let list = LIST_TEXT.replace("\"a.zip\"", &format!("\"a.zip\",\"sha256\":\"{sum}\""));
        let listed = crate::http::hex(&<sha2::Sha256 as sha2::Digest>::digest(list.as_bytes()));
        let manifest = format!(
            r#"{{"format":1,"name":"Workshop","summary":"Our apps","operator":{{"name":"Ada"}},"keys":["{public}"],"serial":1,"apps":[{{"url":"/apps.json","sha256":"{listed}"}}]}}"#
        );
        let signature = signed::sign(&secret, manifest.as_bytes()).unwrap();
        let at = "https://apps.example.org/.well-known/crumpet-store.json";
        let web = web(&[
            (at, manifest.as_str()),
            (&format!("{at}.sig"), signature.as_str()),
            ("https://apps.example.org/apps.json", list.as_str()),
        ]);
        let offer = look_at("apps.example.org", &web, &arch(), &Have::default()).unwrap();
        assert_eq!((offer.kind, offer.apps, offer.by.as_str()), (SIGNED, Some(1), "Ada"));
        let fingerprint = signed::fingerprint(&public).unwrap();
        assert_eq!(offer.fingerprint.as_deref(), Some(fingerprint.as_str()));
        assert!(offer.detail.contains("Compare it"));
        let pinned = look_at(&format!("apps.example.org#key={fingerprint}"), &web, &arch(), &Have::default()).unwrap();
        assert!(!pinned.detail.contains("Compare it"));
    }
}
