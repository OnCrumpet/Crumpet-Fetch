//! Apps fetched from their makers' websites, each by following a recipe.
//!
//! The recipes come from three places. The shared list is fetched from the public
//! repository where people send theirs (see [`crate::recipe`]); the copy of each
//! recipe in it that last worked is kept, for when one comes in a form this copy
//! cannot use, or the list cannot be fetched. The list bundled with this version of
//! Crumpet Market stands in for what was never fetched. And the person's own
//! folder holds recipes they are writing or keep to themselves, which win over a
//! shared one of the same id so that a mended recipe can be tried before it is sent.

use super::Source;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::Platform;
use crate::recipe::{self, Recipe};
use std::sync::Arc;

pub struct Recipes {
    http: Arc<dyn Http>,
    /// Where the shared list is fetched from. `None` to use only what is bundled.
    shared: Option<String>,
    own: Vec<Recipe>,
    /// What came with Crumpet Market is added to the shared list (see `all`).
    bundled: bool,
    /// The file that keeps the shared recipes as they last worked, where there is one.
    kept: Option<std::path::PathBuf>,
    /// What that file holds, read once.
    last_good: std::sync::Mutex<Option<Vec<Recipe>>>,
    /// Crumpet OS, which has a page like theirs where it can be installed from here.
    crumpet_os: Option<Arc<crate::crumpet_os::Offer>>,
}

impl Recipes {
    pub fn new(http: Arc<dyn Http>) -> Recipes {
        Recipes {
            http,
            shared: Some(recipe::SHARED.to_string()),
            own: Vec::new(),
            bundled: true,
            kept: None,
            last_good: std::sync::Mutex::new(None),
            crumpet_os: None,
        }
    }

    pub fn with_crumpet_os(mut self, offer: Option<Arc<crate::crumpet_os::Offer>>) -> Recipes {
        self.crumpet_os = offer;
        self
    }

    /// Its offer, where this is its page. (A recipe of the person's own may have that id.)
    fn offers_crumpet_os(&self, key: &str) -> Option<&crate::crumpet_os::Offer> {
        let own = self.own.iter().any(|recipe| recipe.id == key);
        self.crumpet_os.as_deref().filter(|_| key == crate::crumpet_os::ID && !own)
    }

    /// Keep the shared recipes that last worked in this file (in the cache folder).
    pub fn kept_in(mut self, file: std::path::PathBuf) -> Recipes {
        self.kept = Some(file);
        self
    }

    /// The shared list alone, without what came with Crumpet Market: for the demo,
    /// whose made-up web has none of those makers' websites.
    pub fn without_bundled(mut self) -> Recipes {
        self.bundled = false;
        self
    }

    /// Fetch the shared list from another address, or not at all.
    pub fn shared_at(mut self, address: Option<String>) -> Recipes {
        self.shared = address;
        self
    }

    /// Add the person's own recipes.
    pub fn with_own(mut self, own: Vec<Recipe>) -> Recipes {
        self.own = own;
        self
    }

    /// The shared list as this copy reads it. The newer list first, then, where that
    /// cannot be had (a repository that has not published it yet), the one releases
    /// before 0.11 read.
    fn listed(&self) -> Option<crate::published::Chosen<Recipe>> {
        let address = self.shared.as_deref()?;
        let before = (address == recipe::SHARED).then_some(recipe::SHARED_BEFORE);
        [Some(address), before].into_iter().flatten().find_map(|at| {
            let text = crate::moved::get(self.http.as_ref(), at).ok()?;
            recipe::listed(&text, crate::published::VERSION)
        })
    }

    /// Every recipe in use: the person's own, then the shared ones they do not replace.
    pub fn all(&self) -> Vec<Recipe> {
        // A list that cannot be fetched, or that is not a list, must not empty the
        // store, nor must an entry this copy cannot read take away the recipe: the
        // copy that last worked stands in, and where there never was one, what came
        // with Crumpet Market, which is added to the list as well.
        let listed = self.listed();
        let mut last_good = self.last_good.lock().unwrap();
        let kept = last_good.get_or_insert_with(|| {
            self.kept
                .as_deref()
                .and_then(|file| std::fs::read_to_string(file).ok())
                .and_then(|text| recipe::shelf(&text))
                .unwrap_or_default()
        });
        let used = crate::published::with_last_good(listed.as_ref(), kept, |one| &one.id);
        if listed.is_some() && used != *kept {
            if let Some(file) = &self.kept {
                let _ = crate::published::keep(file, &recipe::as_shelf(&used));
            }
            *kept = used.clone();
        }
        drop(last_good);
        let left_out = listed.map(|listed| listed.left_out).unwrap_or_default();
        let shared = if self.bundled { recipe::with_bundled_but(used, &left_out) } else { used };
        let mut all = self.own.clone();
        all.extend(shared.into_iter().filter(|one| !self.own.iter().any(|mine| mine.id == one.id)));
        all
    }

    fn find(&self, key: &str) -> Result<Recipe> {
        self.all()
            .into_iter()
            .find(|recipe| recipe.id == key)
            .ok_or_else(|| Error::NotFound(format!("There is no recipe for “{key}” any more.")))
    }

    fn summary_of(&self, recipe: &Recipe) -> AppSummary {
        summary_of(recipe)
    }
}

/// The connection a recipe is followed over, noting the first time the website
/// could not be reached or was in trouble of its own (as opposed to answering
/// with something the recipe could not read).
struct Watching<'a> {
    inner: &'a dyn Http,
    trouble: std::sync::Mutex<Option<String>>,
}

impl Watching<'_> {
    fn note<T>(&self, answer: Result<T>) -> Result<T> {
        if let Err(e @ (Error::Network(_) | Error::RateLimited { .. } | Error::Status { code: 429 | 500..=599, .. })) =
            &answer
        {
            self.trouble.lock().unwrap().get_or_insert_with(|| e.to_string());
        }
        answer
    }
}

impl Http for Watching<'_> {
    fn get(&self, url: &str) -> Result<String> {
        self.note(self.inner.get(url))
    }
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        self.note(self.inner.get_landed(url))
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        self.note(self.inner.lands_at(url))
    }
    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.note(self.inner.download(url, dest, progress))
    }
}

/// A recipe as a card and a page show it.
pub fn summary_of(recipe: &Recipe) -> AppSummary {
    let mut summary = AppSummary::new(AppId::new(SourceKind::Recipe, recipe.id.clone()), recipe.name.trim());
    summary.summary = recipe.summary.trim().to_string();
    summary.author = recipe.author.trim().to_string();
    summary.homepage = recipe.homepage.clone();
    summary.license = recipe.license.clone();
    summary.categories =
        recipe.category.as_deref().and_then(crate::categories::find).map(|c| vec![c.key]).unwrap_or_default();
    summary.icon_url = recipe.icon.clone();
    // The maker's site, for the app's page and its tile: it is where the files
    // come from, which is what the person is trusting.
    summary.origin = recipe::host_of(&recipe.homepage).map(|host| host.trim_start_matches("www.").to_string());
    // The only addresses its recipe may read or download from (see
    // `Recipe::allows`), for its page to say where the files come from.
    summary.links = recipe.hosts.iter().map(|host| ("host", host.trim().to_string())).collect(); // (not shown)
    summary
}

/// What a recipe finds on its maker's website now: the one release there is.
pub(super) fn followed(recipe: &Recipe, http: &dyn Http) -> Result<Vec<Release>> {
    // Why it failed is for whoever mends the recipe (`crumpet-fetch recipe check`
    // prints it); the person is told what it means for them.
    // Not reaching the website is not the recipe's fault: only what the site
    // answered and the recipe could not read is. What went wrong on the way is
    // noted as the recipe is followed, and said instead where there was such.
    let watching = Watching { inner: http, trouble: std::sync::Mutex::new(None) };
    let found = recipe.run(&watching).map_err(|_| match watching.trouble.lock().unwrap().take() {
        Some(trouble) => Error::Network(trouble),
        None => Error::Parse(format!(
            "{} could not be found on its maker's website, which may have changed. Its recipe needs mending.",
            recipe.name
        )),
    })?;
    Ok(vec![Release {
        version: found.version,
        // A website seldom says when, and nothing here depends on it.
        published: String::new(),
        prerelease: false,
        downloads: None,
        notes: String::new(),
        assets: found
            .files
            .into_iter()
            .map(|file| Asset {
                name: file.name,
                size: 0,
                url: file.url,
                digest: file.sha256.map(|hex| format!("sha256:{hex}")),
                info: None,
                adds_source: file.adds_source,
                classic: false,
            })
            .collect(),
    }])
}

/// The same for a recipe on somebody else's list, asking websites only, and whether that is
/// only what was there before, since the website does not answer now.
pub(super) fn followed_outside(recipe: &Recipe, http: &dyn Http) -> Result<(Vec<Release>, bool)> {
    let outside = recipe::Outside::new(http);
    let mut found = followed(recipe, &outside)?;
    found.iter_mut().for_each(|release| release.assets.retain(|file| recipe::on_a_website(&file.url)));
    Ok((found, outside.gave_an_old_answer()))
}

impl Source for Recipes {
    fn written_at(&self, key: &str) -> Option<String> {
        if self.own.iter().any(|recipe| recipe.id == key) {
            return None;
        }
        // One shared since this version was made is known from the list once it was read.
        let listed =
            self.last_good.lock().unwrap().as_ref().is_some_and(|kept| kept.iter().any(|recipe| recipe.id == key));
        if listed {
            return Some(recipe::shared_page(key));
        }
        recipe::page_of(key)
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Recipe
    }

    fn available_on(&self, _platform: &Platform) -> bool {
        true
    }

    /// The recipes filed under a category, by its name or one it had before: a recipe
    /// written then is still in it.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        let all = self.all();
        let known = |title: &str| crate::categories::find(title).map(|category| category.key);
        let wanted = known(title);
        let filed = all.iter().filter(|recipe| {
            let said = recipe.category.as_deref();
            said == Some(title) || (wanted.is_some() && said.and_then(known) == wanted)
        });
        let mut found: Vec<AppSummary> = filed.map(|recipe| self.summary_of(recipe)).collect();
        if wanted == Some("systems") {
            found.extend(self.offers_crumpet_os(crate::crumpet_os::ID).and_then(|offer| offer.summary()));
        }
        found.truncate(limit.max(1));
        found
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<AppSummary> = self
            .all()
            .iter()
            .filter(|recipe| {
                let text = format!("{} {} {} {}", recipe.name, recipe.id, recipe.summary, recipe.author).to_lowercase();
                !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
            })
            .map(|recipe| self.summary_of(recipe))
            .collect();
        // (Asked only where the name fits, as it means looking for a release.)
        let name = "crumpet os"; // (not shown)
        let fits = !words.is_empty() && words.iter().all(|word| name.contains(word.as_str()) && word.len() > 1);
        if fits {
            hits.extend(self.offers_crumpet_os(crate::crumpet_os::ID).and_then(|offer| offer.summary()));
        }
        hits.truncate(limit.max(1));
        Ok(hits)
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if let Some(offer) = self.offers_crumpet_os(key) {
            return offer.summary().ok_or_else(|| {
                let why = offer.images().err().unwrap_or(crate::crumpet_os::NotYet::NoRelease);
                Error::NotFound(why.why().to_string())
            });
        }
        Ok(self.summary_of(&self.find(key)?))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        if let Some(offer) = self.offers_crumpet_os(key) {
            return offer.releases();
        }
        followed(&self.find(key)?, self.http.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::tests::{tide_web, TIDE};

    const SHARED: &str = "https://lists.example/index.json";

    #[test]
    fn apps_with_a_recipe_are_found_and_their_files_come_from_the_makers_site() {
        let mut web = tide_web();
        let list: &'static str = Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#).into_boxed_str());
        web.pages.insert(SHARED, list);
        let recipes = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into()));
        let hits = recipes.search("sea charts", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.to_string(), "recipe:tide");
        assert_eq!((hits[0].name.as_str(), hits[0].origin.as_deref()), ("Tide", Some("tide.example")));
        assert!(recipes.search("harbour", 10).unwrap().is_empty());

        let releases = recipes.releases("tide").unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].version, "3.2.1");
        assert_eq!(releases[0].assets.len(), 4);
        assert_eq!(
            releases[0].assets[0].digest.as_deref(),
            Some("sha256:abcdefabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123")
        );
        assert!(recipes.releases("gone").is_err());
    }

    #[test]
    fn a_recipe_filed_under_a_name_a_category_had_before_is_in_what_took_its_place() {
        let tide = Recipes::new(Arc::new(tide_web())).shared_at(None);
        let filed = |category: &str| {
            let web = tide_web();
            let recipe: Recipe = serde_json::from_str(TIDE).unwrap();
            let mine = Recipe { id: "mine".into(), category: Some(category.into()), ..recipe };
            Recipes::new(Arc::new(web)).shared_at(None).with_own(vec![mine])
        };
        let there = |recipes: &Recipes, title: &str| {
            recipes.collection(title, 100).iter().any(|app| app.id.to_string() == "recipe:mine")
        };
        assert!(!there(&tide, "News and weather"));
        assert!(there(&filed("News and reading"), "News and weather"));
        assert!(there(&filed("News and weather"), "News and weather"));
        assert!(!there(&filed("News and reading"), "Utilities"));
        // A row that is no category goes by its name alone.
        assert!(there(&filed("For the boat"), "For the boat") && !there(&filed("For the boat"), "For the car"));
    }

    #[test]
    fn a_recipe_can_be_read_where_the_one_in_use_is_written() {
        let mut web = tide_web();
        let list: &'static str = Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#).into_boxed_str());
        web.pages.insert(SHARED, list);
        let web = Arc::new(web);
        let shared = Recipes::new(web.clone()).shared_at(Some(SHARED.into()));
        let tide = shared.find("tide").unwrap();
        // Shared since this version was made: known once the list was read.
        assert!(shared.written_at("tide").unwrap().ends_with("/recipes/tide.json"));
        assert!(shared.written_at("discord").is_some() && shared.written_at("gone").is_none());
        // The person's own is in use, whatever is shared under that id.
        let mine = Recipe { id: "discord".into(), ..tide };
        let own = Recipes::new(web).shared_at(Some(SHARED.into())).with_own(vec![mine]);
        assert_eq!(own.written_at("discord"), None);
    }

    #[test]
    fn with_no_list_to_fetch_the_bundled_one_is_used_and_the_persons_own_recipe_wins() {
        // Nothing answers: the list that came with Crumpet Market stands in.
        let offline = Recipes::new(Arc::new(tide_web())).shared_at(Some(SHARED.into()));
        let bundled = crate::recipe::bundled();
        assert_eq!(offline.all().len(), bundled.len());

        // The person's own recipe replaces the shared one of the same id.
        let mut mine = bundled[0].clone();
        mine.name = "My mended one".into();
        let both = Recipes::new(Arc::new(tide_web())).shared_at(None).with_own(vec![mine.clone()]);
        let all = both.all();
        assert_eq!(all.len(), bundled.len());
        assert_eq!(all.iter().find(|one| one.id == mine.id).map(|one| one.name.as_str()), Some("My mended one"));
    }

    /// A website that cannot be reached is said to be so: the recipe is not blamed.
    /// One that answers with something the recipe cannot read is the recipe's to mend.
    #[test]
    fn an_unreachable_website_is_not_called_a_recipe_that_needs_mending() {
        struct Offline;
        impl Http for Offline {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::Network(format!("No connection to {url}. Check your internet connection.")))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::Network(url.to_string()))
            }
        }
        let list: &'static str = Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#).into_boxed_str());
        let mut web = tide_web();
        web.pages.insert(SHARED, list);
        let recipes = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into()));
        let tide = recipes.all().into_iter().find(|one| one.id == "tide").unwrap();
        let offline = Recipes::new(Arc::new(Offline)).shared_at(None).with_own(vec![tide.clone()]);
        let said = offline.releases("tide").unwrap_err().to_string();
        assert!(said.contains("internet connection") && !said.contains("mending"), "{said}");
        // Reached, with a page that no longer says what the recipe looks for.
        let changed = Recipes::new(Arc::new(crate::recipe::tests::Web::default())).shared_at(None).with_own(vec![tide]);
        assert!(changed.releases("tide").unwrap_err().to_string().contains("needs mending"));
    }

    #[test]
    fn a_recipe_that_came_with_bilby_is_kept_when_the_published_list_lacks_it() {
        // The published list has one new recipe and a newer copy of a bundled one.
        let bundled = crate::recipe::bundled();
        let mut newer = bundled[0].clone();
        newer.name = "Published since".into();
        let newer = serde_json::to_string(&newer).unwrap();
        let list: &'static str =
            Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE}, {newer} ] }}"#).into_boxed_str());
        let mut web = tide_web();
        web.pages.insert(SHARED, list);
        let all = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into())).all();
        assert_eq!(all.len(), bundled.len() + 1);
        assert_eq!(
            all.iter().find(|one| one.id == bundled[0].id).map(|one| one.name.as_str()),
            Some("Published since")
        );
        assert!(bundled[1..].iter().all(|one| all.iter().any(|had| had.id == one.id)));
    }

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    /// A recipe that stops being readable keeps its last good copy; one taken off the
    /// list goes; and with no list at all, every last good copy is used.
    #[test]
    fn the_copy_of_a_recipe_that_last_worked_stands_in() {
        let ebb = TIDE.replacen(r#""id": "tide", "name": "Tide""#, r#""id": "ebb", "name": "Ebb""#, 1);
        let dir = std::env::temp_dir().join(format!("crumpet-kept-recipes-{}", std::process::id()));
        let file = dir.join("recipes-kept.json");
        let _ = std::fs::remove_dir_all(&dir);
        let reading = |list: Option<String>| {
            let mut web = tide_web();
            if let Some(list) = list {
                web.pages.insert(SHARED, leak(list));
            }
            let recipes =
                Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into())).without_bundled().kept_in(file.clone());
            let mut names: Vec<String> = recipes.all().into_iter().map(|one| one.name).collect();
            names.sort();
            names
        };
        assert_eq!(reading(Some(format!(r#"{{ "format": 2, "recipes": [ {TIDE}, {ebb} ] }}"#))), ["Ebb", "Tide"]);
        assert!(file.exists());
        // Ebb comes in a form this copy does not read, and a lookup it does not know.
        let unreadable = ebb.replacen(r#""id": "ebb""#, r#""id": "ebb", "format": 9"#, 1);
        assert_eq!(
            reading(Some(format!(r#"{{ "format": 2, "recipes": [ {TIDE}, {unreadable} ] }}"#))),
            ["Ebb", "Tide"]
        );
        let odd = ebb.replacen(r#""at": "files.1.url""#, r#""at": "files.1.url", "xpath": "//a""#, 1);
        assert_ne!(odd, ebb);
        assert_eq!(reading(Some(format!(r#"{{ "format": 2, "recipes": [ {TIDE}, {odd} ] }}"#))), ["Ebb", "Tide"]);
        // The list cannot be had, or is in a newer form: what last worked.
        assert_eq!(reading(None), ["Ebb", "Tide"]);
        assert_eq!(reading(Some(format!(r#"{{ "format": 3, "recipes": [ {TIDE} ] }}"#))), ["Ebb", "Tide"]);
        // Ebb is taken off the list: it is not brought back.
        assert_eq!(reading(Some(format!(r#"{{ "format": 2, "recipes": [ {TIDE} ] }}"#))), ["Tide"]);
        assert_eq!(reading(None), ["Tide"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Until the repository publishes the newer list, the one older releases read is.
    #[test]
    fn where_the_newer_list_is_not_there_the_older_one_is_read() {
        let mut web = tide_web();
        web.pages.insert(recipe::SHARED_BEFORE, leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#)));
        let recipes = Recipes::new(Arc::new(web)).without_bundled();
        assert_eq!(recipes.all().into_iter().map(|one| one.id).collect::<Vec<_>>(), ["tide"]);
        // And once it is there, it is what counts.
        let mut web = tide_web();
        web.pages.insert(recipe::SHARED_BEFORE, leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#)));
        web.pages.insert(recipe::SHARED, r#"{ "format": 2, "recipes": [] }"#);
        assert!(Recipes::new(Arc::new(web)).without_bundled().all().is_empty());
    }
}
