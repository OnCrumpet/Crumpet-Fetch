//! Other apps that do the same job as the one on a page.
//!
//! The same app from another source is a choice of source, made beside the button.
//! These are different apps: what someone weighing this one might pick instead.
//! They come from three places, the surest first:
//!
//! 1. the hand-kept groups of apps of a kind (see `alike`), and the apps that two lists
//!    of free ones would have in its place (see `alternatives`), which are a person's
//!    judgement;
//! 2. what the app's own source files under the same tags: Flathub's categories
//!    and keywords, a GitHub project's topics, the AUR's keywords, the Snap
//!    Store's categories, GOG's genres, Steam's own "more like this". An app from
//!    a system repository is looked up on Flathub by the name desktops know it by;
//! 3. failing both, a search for what the app and its tags say, kept only where
//!    the other app says much the same. That last is a guess and is labelled as one.
//!
//! What the sources file an app under also orders the list: the more of its tags
//! another app's own words share, the higher it stands.
//!
//! A code host is asked sparingly: one search, and a look at each of a few
//! projects to see that it has a file for this device, and none of that once the
//! requests GitHub allows are running low.

use crate::catalog::Catalog;
use crate::model::{AppId, AppSummary, SourceKind};

/// What was found, and how sure it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Similar {
    /// What they have in common, where that is known: "Video players".
    pub group: String,
    /// Found by what the app says of itself, not by anyone's filing: a guess.
    pub guessed: bool,
    pub apps: Vec<AppSummary>,
    /// The lists some of them are from, which are to be credited where they are shown.
    pub credits: Vec<crate::meta::Credit>,
}

/// Words that say nothing about what an app is for.
const PLAIN: [&str; 50] = [
    "the",
    "and",
    "for",
    "with",
    "your",
    "you",
    "that",
    "this",
    "from",
    "any",
    "all",
    "are",
    "can",
    "app",
    "apps", // (not shown)
    "application",
    "tool",
    "tools",
    "simple",
    "easy",
    "fast",
    "free",
    "open",
    "source",
    "written",
    "based",
    "using", // (not shown)
    "use",
    "into",
    "over",
    "more",
    "most",
    "best",
    "new",
    "other",
    "its",
    "one",
    "linux",
    "windows",
    "android", // (not shown)
    "desktop",
    "client",
    "made",
    "modern",
    "cli",
    "command",
    "line",
    "gui",
    "library",
    "utility", // (not shown)
];

/// The words of a text that say what a thing is for, lower-cased, each once.
pub fn telling_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase) {
        if word.chars().count() >= 3 && !PLAIN.contains(&word.as_str()) && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

fn games(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Steam
            | SourceKind::Gog
            | SourceKind::Epic
            | SourceKind::Amazon
            | SourceKind::Launchers
            | SourceKind::XboxCloud
            | SourceKind::Itch
            | SourceKind::FreeToGame
    )
}

impl Catalog {
    /// Apps to weigh against `app`, best first. `also` are the same app's ids at
    /// its other sources, so that it is recognised by any of them and never listed
    /// against itself.
    pub fn similar(&self, app: &AppSummary, also: &[AppId], limit: usize) -> Similar {
        let mut found = Similar::default();
        // A torrent is whatever its maker named it: nothing is known of what it is. And
        // what is like an add-on for a game is not among the apps.
        if matches!(app.id.source, SourceKind::Torrent | SourceKind::AddOns | SourceKind::Extensions) {
            return found;
        }
        // The name desktops know it by, where a catalog on the device says: a system
        // package is then also what Flathub files under that name.
        let by_desktop_name = self
            .rated_id(&app.id)
            .map(|name| AppId::new(SourceKind::Flathub, name))
            .filter(|id| crate::model::valid_key(id.source, &id.key) && id.source != app.id.source);
        let ids: Vec<&AppId> = std::iter::once(&app.id).chain(also).chain(by_desktop_name.iter()).collect();
        // (Lists put forward what is made for this system: no Android app on a Linux.)
        let active = self.to_pick_from();
        // The same app under a packager's name for it ("kestrel-git", "kestrel-bin")
        // is a choice of source too, not another app.
        let bare = |name: &str| -> String {
            let small = name.trim().to_lowercase();
            let ends = ["-git", "-bin", "-appimage", "-nightly", "-beta", "-stable", "-dev", "-qt", "-gtk"]; // (not shown)
                                                                                                             // And whatever it puts between words: "heroic-games-launcher" is
                                                                                                             // "HeroicGamesLauncher".
            ends.iter()
                .find_map(|end| small.strip_suffix(end))
                .unwrap_or(&small)
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let is_it = |other: &AppSummary| {
            ids.contains(&&other.id)
                || bare(&other.name) == bare(&app.name)
                || crate::merge::same_app(app, other)
                || crate::merge::same_project(app, other)
        };
        let add = |list: &mut Vec<AppSummary>, other: AppSummary| {
            // (One app from several sources is one entry: the one of them that does
            // most to keep the person safe, else the first.)
            let seen = list.iter().position(|kept| {
                kept.id == other.id
                    || kept.name.eq_ignore_ascii_case(&other.name)
                    || crate::merge::same_app(kept, &other)
            });
            if is_it(&other) {
                return;
            }
            match seen {
                None => list.push(other),
                Some(at)
                    if list[at].id != other.id
                        && crate::safety::merit(other.id.source) > crate::safety::merit(list[at].id.source) =>
                {
                    list[at] = other;
                }
                Some(_) => {}
            }
        };

        // 1. A person's judgement: the group it is kept in.
        let group = crate::alike::groups().iter().find(|group| {
            group.members.iter().any(|member| {
                ids.iter().any(|id| member.is(id))
                    // By name, from a catalog the list has no id of this app for. Never
                    // a code host's project: anyone can name a repository anything.
                    || (!app.id.source.is_forge()
                        && member.name.eq_ignore_ascii_case(&app.name)
                        && !member.ids.iter().filter_map(|id| AppId::parse(id)).any(|id| id.source == app.id.source))
            })
        });
        // What each one's source says of it (its rating, price, licence), asked
        // all at once. A code host is not asked; what the list says stands.
        let told = |listed: Vec<AppSummary>| -> Vec<AppSummary> {
            std::thread::scope(|scope| {
                let asked: Vec<_> = listed
                    .into_iter()
                    .map(|known| {
                        scope.spawn(move || {
                            if known.id.source.is_forge() {
                                return known;
                            }
                            match self.source_summary(&known.id) {
                                Ok(mut said) => {
                                    // The list's own name and words read better than a package's.
                                    said.name = known.name.clone();
                                    if !known.summary.is_empty() {
                                        said.summary = known.summary.clone();
                                    }
                                    said
                                }
                                Err(_) => known,
                            }
                        })
                    })
                    .collect();
                asked.into_iter().filter_map(|answer| answer.join().ok()).collect()
            })
        };
        if let Some(group) = group {
            found.group = group.name.clone();
            let listed = group.members.iter().filter_map(|member| member.here(&active, &self.platform)).collect();
            for other in told(listed) {
                add(&mut found.apps, other);
            }
        }
        // And the lists of apps that can stand in for it. (Where the group fills the row by
        // itself, a third of it is theirs: Chrome's was all browsers built on Chromium.)
        let instead = crate::alternatives::to(app, &ids);
        let mut lent: Vec<AppId> = Vec::new();
        if let Some(instead) = &instead {
            let listed = instead.apps.iter().filter_map(|member| member.here(&active, &self.platform));
            let new = |other: &AppSummary| !found.apps.iter().any(|kept| kept.name == other.name);
            let mut listed: Vec<AppSummary> = listed.filter(new).collect();
            found.apps.truncate(limit.saturating_sub(listed.len().min(limit / 3)));
            listed.truncate(limit.saturating_sub(found.apps.len()));
            for other in told(listed) {
                lent.push(other.id.clone());
                add(&mut found.apps, other);
            }
        }

        // What its sources file it under, in their own words, asked all at once.
        let in_use = self.sources_in_use();
        let filed: Vec<(Vec<String>, Vec<AppSummary>)> = std::thread::scope(|scope| {
            let asked: Vec<_> = ids
                .iter()
                .filter_map(|id| Some((*id, *in_use.iter().find(|source| source.kind() == id.source)?)))
                .map(|(id, source)| {
                    let wanted = found.apps.len() < limit;
                    scope.spawn(move || {
                        let alike = if wanted { source.similar(&id.key, limit) } else { Vec::new() };
                        (source.tags(&id.key), alike)
                    })
                })
                .collect();
            asked.into_iter().filter_map(|answer| answer.join().ok()).collect()
        });
        let tags: Vec<String> = filed.iter().flat_map(|(tags, _)| tags.clone()).collect();
        let words = {
            let kinds: Vec<&str> =
                app.categories.iter().filter_map(|key| crate::categories::by_key(key)).map(|c| c.title).collect();
            telling_words(&format!("{} {} {}", kinds.join(" "), tags.join(" "), app.summary))
        };
        let shared = |other: &AppSummary| {
            let theirs = telling_words(&format!("{} {}", other.name, other.summary));
            words.iter().filter(|word| theirs.contains(word)).count()
        };

        // 2. What its sources file under the same tags: those whose own words share
        // the most with this app's first, otherwise in the source's order.
        let mut alike: Vec<AppSummary> = filed.into_iter().flat_map(|(_, alike)| alike).collect();
        alike.sort_by_key(|other| std::cmp::Reverse(shared(other)));
        // A code host's project is only offered once it is known to have a file
        // for this device: a few are looked at, while requests are not running low.
        // (The allowance last heard of may be the small one for searches or the
        // larger one for everything else: half of either left is plenty.)
        let quota = self.quota();
        let plenty = quota.is_none_or(|quota| quota.remaining * 2 >= quota.limit);
        // Someone signed in has requests to spare for looking at more of them.
        let look_at = if quota.is_some_and(|quota| quota.limit >= 1000) { 8 } else { 4 };
        // Where enough of them say something this app says too, the ones that share
        // nothing with it are left out: a broad category holds a lot besides.
        if alike.iter().filter(|other| shared(other) > 0).count() >= 3 {
            alike.retain(|other| shared(other) > 0);
        }
        let mut looked_at = 0;
        for other in alike {
            if found.apps.len() >= limit {
                break;
            }
            if !other.id.source.is_forge() {
                add(&mut found.apps, other);
                continue;
            }
            if !plenty || looked_at >= look_at || is_it(&other) {
                continue;
            }
            looked_at += 1;
            let Some(source) = in_use.iter().find(|source| source.kind() == other.id.source) else { continue };
            if let Ok(Some(runs)) = self.check_here(source.as_ref(), other) {
                if runs.install_label.as_deref() != Some(crate::catalog::NOT_HERE) {
                    add(&mut found.apps, runs);
                }
            }
        }

        // 3. A guess from what it and its tags say, where nothing surer was found.
        if found.apps.is_empty() && words.len() >= 2 && app.id.source != SourceKind::Web {
            // Asked by its tags first, which are what sources file things under,
            // then by its own first words.
            let mut queries: Vec<String> = Vec::new();
            let tagged = telling_words(&tags.join(" "));
            if tagged.len() >= 2 {
                queries.push(tagged[..2].join(" "));
            }
            queries.push(telling_words(&app.summary).iter().take(2).cloned().collect::<Vec<_>>().join(" "));
            queries.retain(|query| query.contains(' '));
            queries.dedup();
            let asked: Vec<_> = in_use
                .iter()
                .filter(|source| {
                    let kind = source.kind();
                    source.available_on(&self.platform)
                        && !kind.is_forge()
                        && !matches!(
                            kind,
                            SourceKind::Torrent
                                | SourceKind::Web
                                | SourceKind::Own
                                | SourceKind::FlatpakStore
                                | SourceKind::AddOns
                                | SourceKind::Extensions
                                | SourceKind::HuggingFace
                        )
                        && games(kind) == games(app.id.source)
                })
                .collect();
            let hits: Vec<AppSummary> = std::thread::scope(|scope| {
                let mut answers = Vec::new();
                for source in &asked {
                    for query in &queries {
                        answers.push(scope.spawn(move || source.search(query, limit * 2).unwrap_or_default()));
                    }
                }
                answers.into_iter().flat_map(|answer| answer.join().unwrap_or_default()).collect()
            });
            // Kept only where the other app says much the same of itself.
            let mut close: Vec<(usize, AppSummary)> =
                hits.into_iter().map(|other| (shared(&other), other)).filter(|(shared, _)| *shared >= 2).collect();
            close.sort_by_key(|(shared, other)| (std::cmp::Reverse(*shared), std::cmp::Reverse(other.popularity)));
            for (_, other) in close {
                add(&mut found.apps, other);
            }
            found.guessed = !found.apps.is_empty();
        }

        self.look_up_ages(&mut found.apps);
        // As on the home page: adult things only where asked for, and never what is
        // not recommended at all.
        if self.parental.family_mode || !self.parental.adult_on_home {
            found.apps.retain(|other| !other.adult);
        }
        found.apps.retain(|other| !other.restricted && !self.not_for_this_age(other));
        found.apps.truncate(limit);
        if let Some(instead) = instead.filter(|_| found.apps.iter().any(|other| lent.contains(&other.id))) {
            found.credits = instead.credits;
            // (Firefox is no "browser built on Chromium".)
            found.group.clear();
        }
        for other in &mut found.apps {
            other.rating = other.rating.or_else(|| self.rating_for(&other.id));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Platform;

    #[test]
    fn the_words_that_say_what_an_app_is_for() {
        assert_eq!(
            telling_words("A friendly prompt for any shell, written in Rust."),
            ["friendly", "prompt", "shell", "rust"]
        );
        assert!(telling_words("The app for you").is_empty());
    }

    #[test]
    fn an_apps_source_says_what_else_is_of_its_kind() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        let quillpad = catalog.source_summary(&AppId::parse("flathub:io.quillpad.Quillpad").unwrap()).unwrap();
        let found = catalog.similar(&quillpad, &[], 6);
        let names: Vec<&str> = found.apps.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Sundial"], "the other made-up app Flathub files as an office tool");
        assert!(!found.guessed);
    }

    #[test]
    fn free_apps_stand_in_for_a_well_known_one_and_the_lists_are_credited() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        let names = |found: &Similar| found.apps.iter().map(|app| app.name.clone()).collect::<Vec<_>>();
        let instead = |id: &str, name: &str, limit: usize| {
            catalog.similar(&AppSummary::new(AppId::parse(id).unwrap(), name), &[], limit)
        };
        // No group has it: all of them are the lists'.
        let indesign = instead("winget:Adobe.InDesign", "Adobe InDesign", 6);
        assert_eq!(names(&indesign), ["Scribus"]);
        assert!(!indesign.guessed);
        assert_eq!(indesign.credits.iter().map(|c| c.source.as_str()).collect::<Vec<_>>(), ["switching.software"]);
        // Beside a group's: the group's first, each app once, and its name for them is
        // no longer true of all.
        let chrome = instead("flathub:com.google.Chrome", "Google Chrome", 20);
        let all = names(&chrome);
        assert!(all.iter().position(|name| name == "Brave") < all.iter().position(|name| name == "Firefox"), "{all:?}");
        assert_eq!(all.iter().filter(|name| *name == "Brave").count(), 1);
        assert_eq!((chrome.group.as_str(), chrome.credits.is_empty()), ("", false));
        // In the row as the app asks for it, which the group alone would fill.
        let row = instead("flathub:com.google.Chrome", "Google Chrome", 6);
        let all = names(&row);
        assert!(all.len() == 6 && all[0] == "Chromium" && all.contains(&"Firefox".to_string()), "{all:?}");
        assert!(!row.credits.is_empty());
        // Known by an id of another of its sources, where its name here says nothing.
        let package = AppSummary::new(AppId::parse("pacman:some-name").unwrap(), "some-name");
        let also = [AppId::parse("play:com.whatsapp").unwrap()];
        let found = catalog.similar(&package, &also, 6);
        assert!(!found.credits.is_empty() && names(&found).contains(&"Jami".to_string()), "{:?}", names(&found));
        // No room for any of theirs: nobody is credited for what is not there.
        let few = instead("flathub:com.google.Chrome", "Google Chrome", 2);
        assert_eq!((few.group.as_str(), few.credits.is_empty()), ("Browsers built on Chromium", true));
    }

    #[test]
    fn a_guess_is_made_from_what_an_app_says_and_is_called_one() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        // A project on a code host that no list and no category knows: a made-up
        // one whose words are those of a Flathub app.
        let mut app = AppSummary::new(AppId::parse("github:someone/jotter").unwrap(), "Jotter");
        app.summary = "Notes and lists for your computer.".to_string();
        let found = catalog.similar(&app, &[], 6);
        assert_eq!(found.apps.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Quillpad"]);
        assert!(found.guessed);
        // Its own package under a packager's name is the same app, not a similar one.
        let mut kestrel = AppSummary::new(AppId::parse("github:kestrel-sh/kestrel").unwrap(), "Kestrel");
        kestrel.summary = "A friendly prompt for any shell, written in Rust.".to_string();
        let names: Vec<String> = catalog.similar(&kestrel, &[], 6).apps.into_iter().map(|app| app.name).collect();
        assert!(!names.iter().any(|name| name.starts_with("kestrel")), "{names:?}");
        // Nothing alike: nothing is shown, not the nearest thing there happens to be.
        app.summary = "Tunes violins by ear.".to_string();
        assert!(catalog.similar(&app, &[], 6).apps.is_empty());
        // And nothing is ever said of a torrent.
        let torrent = AppSummary::new(AppId::parse(&format!("torrent:{}", "a".repeat(40))).unwrap(), "Quillpad");
        assert!(catalog.similar(&torrent, &[], 6).apps.is_empty());
        // Nor of an add-on, though it says what Quillpad does.
        for add_on in ["addon:github/world-of-warcraft/someone/jotter", "ext:open-vsx/someone/jotter"] {
            let mut add_on = AppSummary::new(AppId::parse(add_on).unwrap(), "Jotter");
            add_on.summary = "Notes and lists for your computer.".to_string();
            assert_eq!(catalog.similar(&add_on, &[], 6), Similar::default());
        }
    }

    #[test]
    fn a_guess_is_not_made_among_add_ons() {
        use crate::error::{Error, Result};
        struct Everything(SourceKind);
        impl crate::source::Source for Everything {
            fn kind(&self) -> SourceKind {
                self.0
            }
            fn available_on(&self, _: &Platform) -> bool {
                true
            }
            fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
                let mut app = AppSummary::new(AppId::new(self.0, "a/b/c/d"), self.0.label());
                app.summary = "Notes and lists for your computer.".to_string();
                Ok(vec![app])
            }
            fn summary(&self, key: &str) -> Result<AppSummary> {
                Err(Error::NotFound(key.to_string()))
            }
            fn releases(&self, key: &str) -> Result<Vec<crate::model::Release>> {
                Err(Error::NotFound(key.to_string()))
            }
        }
        use SourceKind::{AddOns, Extensions, Flathub};
        let sources = [AddOns, Extensions, Flathub].map(|kind| std::sync::Arc::new(Everything(kind)) as _).to_vec();
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let http = std::sync::Arc::new(crate::demo::DemoHttp);
        let catalog = Catalog::with_sources(linux, http, sources, Default::default());
        let mut app = AppSummary::new(AppId::parse("github:someone/jotter").unwrap(), "Jotter");
        app.summary = "Notes and lists for your computer.".to_string();
        let found: Vec<SourceKind> = catalog.similar(&app, &[], 6).apps.into_iter().map(|app| app.id.source).collect();
        assert_eq!(found, [Flathub]);
    }
}
