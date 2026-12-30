//! F-Droid-format repositories other than F-Droid's own: IzzyOnDroid, the Guardian
//! Project's, makers' own, and any the person added (see `crate::fdroid`).
//!
//! One source to the catalog, many places to the person: every app says which
//! repository it is from by that repository's own name (its `origin`), and its id
//! is `repo:<repository>/<package>`.
//!
//! Each repository's list is kept on the device and asked for again every few
//! hours at most (`fdroid::cache`). A search reads what is kept. Whatever is due is
//! asked first, all at once, each with one small conditional request.

use super::Source;
use crate::error::{Error, Result};
use crate::fdroid::cache::Repo;
use crate::fdroid::{self, Listed, Set};
use crate::model::{AppId, AppSummary, Release, SourceKind};
use crate::platform::{Os, Platform};
use std::sync::{Arc, RwLock};

pub struct Repositories {
    set: Arc<Set>,
    language: Arc<RwLock<String>>,
    tv: bool,
    /// The Linux its apps are to run on, through Teacake.
    linux: Option<Platform>,
}

impl Repositories {
    pub fn new(set: Arc<Set>, language: Arc<RwLock<String>>, platform: &Platform) -> Repositories {
        let linux = platform.runs_android().then(|| platform.clone());
        Repositories { set, language, tv: platform.form_factor == crate::platform::FormFactor::Tv, linux }
    }

    fn language(&self) -> String {
        self.language.read().map(|language| language.clone()).unwrap_or_default()
    }

    /// Ask every repository that is due, all at once, and wait for them. One that
    /// cannot be reached, or is refused, is read as it was last kept.
    fn bring_up_to_date(set: &Set) {
        let due: Vec<&Arc<Repo>> = set.on().map(|(_, repo)| repo).filter(|repo| repo.due()).collect();
        std::thread::scope(|scope| {
            for repo in due {
                scope.spawn(move || {
                    let _ = repo.refresh(false);
                });
            }
        });
        set.on().for_each(|(_, repo)| repo.follow_language());
    }

    /// The repository and package a key names. A repository that is switched off
    /// still opens an app of its own by link.
    fn named(&self, key: &str) -> Result<(&Listed, &Arc<Repo>, String)> {
        let not_found = || Error::NotFound(format!("No repository has an app called “{key}”."));
        if !crate::model::valid_key(SourceKind::Repo, key) {
            return Err(not_found());
        }
        let (repo, package) = key.split_once('/').ok_or_else(not_found)?;
        let (listed, repo) = self.set.get(repo).ok_or_else(not_found)?;
        Ok((listed, repo, package.to_string()))
    }

    /// One app, whole. Asks the repository first where nothing of it is kept or it
    /// is due; a refusal is said only where there is nothing kept to fall back on.
    fn app(&self, key: &str) -> Result<(&Listed, &Arc<Repo>, fdroid::cache::Row, fdroid::index::Package)> {
        let (listed, repo, package) = self.named(key)?;
        if repo.due() {
            if let Err(refusal) = repo.refresh(false) {
                if !repo.kept() {
                    return Err(refusal);
                }
            }
        }
        if !repo.kept() {
            return Err(repo.not_here_yet());
        }
        repo.follow_language();
        let row = repo.listing().get(&package).cloned();
        let found = row.and_then(|row| Some((row, repo.app(&package)?)));
        let (row, app) =
            found.ok_or_else(|| Error::NotFound(format!("{} has no app called “{package}”.", listed.name)))?;
        Ok((listed, repo, row, app))
    }
}

impl Source for Repositories {
    fn kind(&self) -> SourceKind {
        SourceKind::Repo
    }

    fn available_on(&self, platform: &Platform) -> bool {
        (platform.os == Os::Android || platform.runs_android()) && self.set.on().next().is_some()
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    /// (Not in full where nothing is kept of one of them, and it could not be reached, or
    /// where there are more of them than apps were asked for: each puts the app of that
    /// very name first.)
    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        if query.trim().is_empty() {
            return Ok((Vec::new(), true));
        }
        Repositories::bring_up_to_date(&self.set);
        let looked_at_all = std::cell::Cell::new(true);
        let lists: Vec<_> = self
            .set
            .on()
            .map(|(listed, repo)| {
                // (On a Linux not all of them do anything: enough are looked at to have as many.)
                let most = if self.linux.is_some() { limit.saturating_mul(3) } else { limit };
                let rows = repo.search(query, most);
                let found: Vec<AppSummary> = rows
                    .iter()
                    .filter(|row| self.linux.as_ref().is_none_or(|here| fdroid::suits_linux(repo, row, here)))
                    .take(limit)
                    .map(|row| {
                        fdroid::summary_of_row(repo, fdroid::id_in(&listed.id, &row.id), row, Some(&listed.name))
                    })
                    .collect();
                // (Fewer than there may be, with some that were not looked at.)
                if self.linux.is_some() && found.len() < limit && rows.len() >= most {
                    looked_at_all.set(false);
                }
                found.into_iter()
            })
            .collect();
        let in_full =
            looked_at_all.get() && self.set.on().all(|(_, repo)| repo.kept()) && self.set.on().count() <= limit;
        Ok((super::in_turn(lists).take(limit).collect(), in_full))
    }

    /// The lists are fetched apart from any search, so that the first search does
    /// not wait for them.
    fn warm_up(&self) {
        let set = self.set.clone();
        std::thread::spawn(move || Repositories::bring_up_to_date(&set));
    }

    fn addresses(&self, key: &str) -> Vec<String> {
        self.app(key).map(|(_, _, _, app)| fdroid::addresses_of(&app)).unwrap_or_default()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let (listed, repo, row, app) = self.app(key)?;
        Ok(fdroid::summary_of(repo, AppId::new(SourceKind::Repo, key), &row, &app, Some(&listed.name)))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let (_, repo, _, app) = self.app(key)?;
        Ok(fdroid::releases_of(repo, &app, &self.language()))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        let (_, _, _, app) = self.app(key)?;
        Ok(fdroid::description_of(&app, &self.language()))
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.app(key).map(|(_, _, row, _)| row.categories).unwrap_or_default()
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok((_, repo, _, app)) = self.app(key) else { return Vec::new() };
        fdroid::pictures_of(repo, &app, &self.language(), self.tv)
    }

    /// Who looked at the app and who built it, for this repository, then its
    /// anti-features.
    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let Ok((listed, repo, _, app)) = self.app(key) else { return Vec::new() };
        let mut facts = fdroid::who_built(listed).to_vec();
        facts.extend(fdroid::anti_features(&app, &repo.info(), &self.language()));
        facts
    }

    fn origins(&self) -> Vec<String> {
        self.set.on().map(|(listed, _)| listed.name.clone()).collect()
    }
}
