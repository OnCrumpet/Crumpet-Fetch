//! Google Play, without asking it anything.
//!
//! Google publishes no catalog for other programs to ask, and its terms do not let an app
//! that earns money read its pages. So nothing is fetched from it: no descriptions, no
//! pictures, no ratings, prices or ages. What is known of an app here is its package and
//! its name, by the lists this library carries (`data/play.txt`, `essentials`, `alike`,
//! `related`), or its package alone where somebody pasted its link. Its picture comes from
//! its makers (`icons::pictured_by`).
//!
//! Only Google Play can install from Google Play, so a client hands over to it, by the
//! app's page there. That page is also where everything else about the app is.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};

pub struct GooglePlay;

/// An app's page on Google Play, which Android opens in Google Play itself.
pub fn store_page(package: &str) -> String {
    format!("https://play.google.com/store/apps/details?id={package}")
}

/// The words of a name or of what was typed, without what stands between them: the
/// plus of "Disney+" and the dot of "Chess.com" kept both from being found. Without
/// accents, as they are typed ("pokemon go").
fn said(text: &str) -> Vec<String> {
    crate::absent::words(text)
}

/// The apps on Google Play that are known without asking it: package, name, and what
/// is said of it. The ones everyone expects (`essentials`), then the longer list.
fn known() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let expected = crate::essentials::all().iter().filter_map(|app| {
        let package = app.ids.iter().find_map(|id| id.strip_prefix("play:"))?;
        Some((package, app.name.as_str(), app.summary.as_str()))
    });
    let listed = include_str!("../../data/play.txt").lines().filter(|line| !line.starts_with('#'));
    expected.chain(listed.filter_map(|line| line.split_once(' ')).map(|(package, name)| (package, name.trim(), "")))
}

/// The names of the apps known to be on Google Play.
pub fn known_names() -> Vec<&'static str> {
    known().map(|(_, name, _)| name).collect()
}

/// The package of the app called exactly this, where it is a known one. Android's
/// other stores have an app under the same package.
pub fn package_of(name: &str) -> Option<&'static str> {
    named(name).map(|(package, _)| package)
}

/// The same, with the name as Crumpet Market's list writes it.
pub(crate) fn named(name: &str) -> Option<(&'static str, &'static str)> {
    let wanted = said(name).concat();
    known()
        .find(|(_, name, _)| !wanted.is_empty() && said(name).concat() == wanted)
        .map(|(package, name, _)| (package, name))
}

/// The name and a few words of what an app is for, by whichever of the lists has it.
fn listed(package: &str) -> Option<(&'static str, &'static str)> {
    let is_it = |id: &str| id.strip_prefix("play:") == Some(package);
    let of_a_kind = || {
        let mut members = crate::alike::groups().iter().flat_map(|group| &group.members);
        let member = members.find(|member| member.ids.iter().any(|id| is_it(id)))?;
        Some((member.name.as_str(), member.summary.as_str()))
    };
    let of_a_service = || {
        let mut members = crate::related::families().iter().flat_map(|family| &family.members);
        members.find(|member| is_it(&member.id)).map(|member| (member.label.as_str(), member.note.as_str()))
    };
    let known = known().find(|(known, _, _)| *known == package).map(|(_, name, summary)| (name, summary));
    known.or_else(of_a_kind).or_else(of_a_service)
}

fn entry(package: &str, name: &str, summary: &str) -> AppSummary {
    let mut app = AppSummary::new(AppId::new(SourceKind::GooglePlay, package), name);
    app.summary = summary.to_string();
    app.homepage = store_page(package);
    if let Some(known) = crate::essentials::all().iter().find(|known| known.goes_by(&app.id)) {
        app.categories.extend(crate::categories::by_key(known.shelf()).map(|category| category.key));
    }
    app
}

impl Source for GooglePlay {
    fn kind(&self) -> SourceKind {
        SourceKind::GooglePlay
    }

    /// On Android, unless it is known to have no Google Play (or one switched off). On a
    /// Linux, where it is in the Android there, or can be put there.
    fn available_on(&self, platform: &Platform) -> bool {
        if platform.os == Os::Linux {
            return platform.offers_google_play();
        }
        platform.os == Os::Android && platform.android.as_ref().and_then(|device| device.play) != Some(false)
    }

    /// The names everyone knows that are on Google Play are found in the list Crumpet
    /// Market carries.
    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let wanted = said(query);
        // A letter or two is a whole word: "x" is X, not Xbox.
        let fits = |name: &str| {
            let theirs = said(name);
            let has = |word: &String| match word.chars().count() {
                0..=2 => theirs.contains(word),
                _ => theirs.iter().any(|part| part.starts_with(word.as_str())),
            };
            !wanted.is_empty() && (wanted.iter().all(has) || theirs.concat() == wanted.concat())
        };
        let found = known().filter(|(_, name, _)| fits(name));
        Ok(found.map(|(package, name, summary)| entry(package, name, summary)).take(limit.max(1)).collect())
    }

    /// One that is on no list goes by its package, which is all its link says.
    fn summary(&self, key: &str) -> Result<AppSummary> {
        if !crate::model::valid_key(SourceKind::GooglePlay, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not an Android app's name")));
        }
        let (name, summary) = listed(key).unwrap_or((key, ""));
        Ok(entry(key, name, summary))
    }

    fn about(&self, _: &str) -> Result<Option<String>> {
        Ok(Some("Google Play has the details of this app.".to_string()))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Google Play")
    }

    /// Whether Google Play has it is for Google Play to say.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        Ok(vec![Release {
            version: "latest".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "Google Play".to_string(),
                size: 0,
                url: store_page(key),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::StoreApp,
                    os: TargetOs::Known(Os::Android),
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client that offers the source's own page as well offers the same button twice.
    #[test]
    fn what_gets_an_app_is_its_page_on_google_play() {
        let releases = GooglePlay.releases("com.duolingo").unwrap();
        let page = crate::model::source_page(&AppId::new(SourceKind::GooglePlay, "com.duolingo"), "");
        assert_eq!(page.as_deref(), Some(releases[0].assets[0].url.as_str()));
    }

    #[test]
    fn a_known_app_is_found_whatever_marks_its_name_has() {
        let source = GooglePlay;
        let ids = |query: &str| -> Vec<String> {
            source.search(query, 8).unwrap().into_iter().map(|app| app.id.key).collect()
        };
        assert_eq!(ids("Disney+"), ["com.disney.disneyplus"]);
        assert_eq!(ids("chess.com"), ["com.chess"]);
        assert_eq!(ids("X"), ["com.twitter.android"]);
        assert_eq!(ids("duolingo"), ["com.duolingo"]);
        assert_eq!(package_of("termux"), Some("com.termux"));
        assert_eq!(package_of(""), None);
        // Every line of the list is an app, and none is on it twice.
        let mut packages: Vec<&str> = known().map(|(package, _, _)| package).collect();
        assert!(packages.iter().all(|key| crate::model::valid_key(SourceKind::GooglePlay, key)));
        let all = packages.len();
        packages.sort_unstable();
        packages.dedup();
        assert_eq!(packages.len(), all);
    }

    /// Nobody can ask Google Play for the name of one that no list has.
    #[test]
    fn what_goes_with_a_server_has_a_name() {
        let servers = include_str!("../../data/servers.json");
        let of_servers = servers.split('"').filter_map(|text| text.strip_prefix("play:"));
        for package in of_servers.chain(["com.pocketpalai"]) {
            assert!(listed(package).is_some_and(|(name, _)| name != package), "{package}");
        }
    }

    #[test]
    fn a_device_without_google_play_is_offered_none_of_its_apps() {
        let play = GooglePlay;
        let mut phone = Platform::preset("android-arm64").unwrap();
        assert!(play.available_on(&phone), "where it was not asked, as before");
        phone.android = Some(crate::platform::AndroidDevice { play: Some(false), ..Default::default() });
        assert!(!play.available_on(&phone), "a plain Android, with no Google Play");
        phone.android = Some(crate::platform::AndroidDevice { play: Some(true), ..Default::default() });
        assert!(play.available_on(&phone));
    }

    /// A Linux whose Android has Google Play, or can have it. Everywhere else its apps are not
    /// shown, and the page of one that was asked for says why.
    #[test]
    fn a_linux_is_offered_its_apps_where_it_can_have_them() {
        use crate::catalog::Catalog;
        use crate::plan::Action;
        use crate::teacake::PlayHere;
        let id = AppId::new(SourceKind::GooglePlay, "com.duolingo");
        let linux = |is: PlayHere, preset: &str| {
            let mut platform = Platform::preset(preset).unwrap();
            platform.linux.as_mut().unwrap().android = true;
            platform.know_google_play(is);
            platform
        };
        let page = |platform: Platform| {
            let mut catalog = Catalog::demo(platform);
            catalog.sources.push(std::sync::Arc::new(GooglePlay));
            catalog.details(&id)
        };
        let sets_up = Action::SetUpGooglePlay;
        for (is, action) in [
            (PlayHere::Ready, Action::GooglePlay),
            (PlayHere::CanBeSetUp, sets_up.clone()),
            (PlayHere::StartsOver, sets_up),
        ] {
            let platform = linux(is, "linux-x64-arch");
            assert!(GooglePlay.available_on(&platform));
            let plan = page(platform).unwrap().release.unwrap().options.remove(0).plan;
            assert_eq!((plan.action, plan.verb.as_str()), (action, "Install"), "as at every other source");
        }
        use PlayHere::*;
        for is in [WrongProcessor, NoGraphics, NoWayland] {
            let platform = linux(is, "linux-x64-arch");
            assert!(!GooglePlay.available_on(&platform));
            let page = page(platform).unwrap();
            assert!(page.release.is_none());
            assert!(page.unavailable_reason.unwrap().starts_with("This app is only on Google Play"), "{is:?}");
        }
        // Nothing known, or Android apps switched off: it is not spoken of.
        assert!(!GooglePlay.available_on(&linux(Unknown, "linux-x64-arch")));
        let mut off = linux(Ready, "linux-x64-arch");
        off.linux.as_mut().unwrap().android = false;
        assert!(!GooglePlay.available_on(&off) && off.why_no_google_play().is_none());
        // No remote reaches the window that asks for the password.
        assert!(GooglePlay.available_on(&linux(Ready, "linux-tv")));
        assert!(!GooglePlay.available_on(&linux(CanBeSetUp, "linux-tv")));
    }

    /// What is made for Linux, and the service's website, come first there.
    #[test]
    fn on_a_linux_google_play_is_the_last_resort() {
        let mut linux = Platform::preset("linux-x64-arch").unwrap();
        linux.linux.as_mut().unwrap().android = true;
        linux.know_google_play(crate::teacake::PlayHere::Ready);
        let sources = [SourceKind::GooglePlay, SourceKind::Web, SourceKind::Flathub];
        let mut only_there = 0;
        for app in crate::essentials::all() {
            let others = app.ids.iter().filter_map(|id| AppId::parse(id));
            let others =
                others.filter(|id| id.source != SourceKind::GooglePlay && sources.contains(&id.source)).count();
            let Some(here) = app.here(&sources, &linux) else { continue };
            assert!(others == 0 || here.id.source != SourceKind::GooglePlay, "{}", app.name);
            only_there += usize::from(others == 0);
        }
        assert!(only_there > 0);
    }

    #[test]
    fn an_app_has_the_name_a_list_gives_it_and_nothing_nobody_said() {
        let named = |key: &str| GooglePlay.summary(key).unwrap();
        let chess = named("com.chess");
        assert_eq!((chess.name.as_str(), chess.min_age, chess.price.as_deref()), ("Chess.com", None, None));
        assert!(chess.rating.is_none() && chess.icon_url.is_none() && chess.downloads.is_none());
        // By the lists of apps of a kind and of one service too, and where none has it, by its
        // package.
        let ids = crate::alike::groups().iter().flat_map(|group| &group.members).flat_map(|member| &member.ids);
        let more = crate::related::families().iter().flat_map(|family| &family.members).map(|member| &member.id);
        let mut looked = 0;
        for package in ids.chain(more).filter_map(|id| id.strip_prefix("play:")) {
            assert_ne!(named(package).name, package);
            looked += 1;
        }
        assert!(looked > 5, "{looked}");
        assert_eq!(named("org.example.tern").name, "org.example.tern");
        assert!(GooglePlay.summary("../x").is_err());
        // What the home page files it under, it is on its own page too.
        assert_eq!(named("com.netflix.mediaclient").categories, ["video"]);
        let release = GooglePlay.releases("org.example.tern").unwrap().remove(0);
        assert_eq!(release.assets[0].url, "https://play.google.com/store/apps/details?id=org.example.tern");
    }
}
