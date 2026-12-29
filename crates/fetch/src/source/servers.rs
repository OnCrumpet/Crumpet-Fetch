//! Apps for a home server, from the list kept by hand (see [`crate::servers`]).
//!
//! What is said of one is all in the list, so nobody is asked anything but for the list
//! itself.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use crate::servers::{self, Server};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Servers {
    http: Arc<dyn Http>,
    /// What came with this version is added to the published list.
    bundled: bool,
    /// Where the list that last worked is kept, for a start without a network.
    kept: Option<PathBuf>,
    processor: &'static str,
    os: Os,
    arch: Arch,
    /// The list as last put together, and when.
    last: Mutex<Option<(Instant, Vec<Server>)>>,
}

/// For how long the list is not asked for again.
const FRESH: Duration = Duration::from_secs(600);

/// The processor as the list calls it; nothing for one no server is made for.
pub fn processor(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
        _ => "",
    }
}

impl Servers {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Servers {
        // (Before the published list is in, what came with this version says which app
        // goes with which server.)
        servers::note_together(&servers::bundled());
        let (os, arch) = (platform.os, platform.arch);
        Servers { http, bundled: true, kept: None, processor: processor(arch), os, arch, last: Mutex::new(None) }
    }

    pub fn kept_in(mut self, file: PathBuf) -> Servers {
        self.kept = Some(file);
        self
    }

    /// The published list alone: for the demo, whose apps are all made up.
    pub fn without_bundled(mut self) -> Servers {
        self.bundled = false;
        self
    }

    /// Every server on the list: as published, else as it last was, else as it came with
    /// this version, each by itself.
    pub fn all(&self) -> Vec<Server> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, all)) = last.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
            return all.clone();
        }
        let all = self.read();
        servers::note_together(&all);
        *last = Some((Instant::now(), all.clone()));
        all
    }

    fn read(&self) -> Vec<Server> {
        let version = crate::published::VERSION;
        let kept: Vec<Server> = self
            .kept
            .as_deref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| servers::listed(&text, version))
            .map(|list| list.chosen)
            .unwrap_or_default();
        let listed = self.http.get(servers::SHARED).ok().and_then(|text| servers::listed(&text, version));
        let mut all = crate::published::with_last_good(listed.as_ref(), &kept, |one| &one.id);
        if let Some(file) = self.kept.as_deref().filter(|_| listed.is_some() && all != kept) {
            let _ = crate::published::keep(file, &servers::as_text(&all));
        }
        let left_out = listed.map(|list| list.left_out).unwrap_or_default();
        for one in servers::bundled() {
            if self.bundled && !all.iter().any(|had| had.id == one.id) && !left_out.contains(&one.id) {
                all.push(one);
            }
        }
        all
    }

    fn find(&self, key: &str) -> Result<Server> {
        self.all()
            .into_iter()
            .find(|server| server.id == key)
            .ok_or_else(|| Error::NotFound("This app is no longer on the list of apps for a home server.".to_string()))
    }

    fn summary_of(&self, server: &Server) -> AppSummary {
        let mut app = AppSummary::new(server.app_id(), server.name.clone());
        app.author = server.maker.clone();
        app.summary = server.summary.clone();
        app.homepage = server.homepage.clone();
        app.license = Some(server.licence.clone()).filter(|licence| !licence.is_empty());
        app.icon_url = Some(server.icon.clone()).filter(|icon| !icon.is_empty());
        app.categories = crate::categories::ALL.iter().map(|kind| kind.key).filter(|key| *key == server.kind).collect();
        app.version = Some(server.version.clone());
        app.space = Some(server.room()).filter(|room| *room > 0);
        if !server.code.is_empty() {
            app.links.push(("source", server.code.clone()));
        }
        app
    }
}

impl Source for Servers {
    fn kind(&self) -> SourceKind {
        SourceKind::Server
    }

    /// Everywhere: where this device cannot run one itself, another computer at home does.
    fn available_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = super::searched(query).split_whitespace().map(str::to_string).collect();
        if words.concat().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let all_in = |text: &str| words.iter().all(|word| text.contains(word.as_str()));
        let mut hits: Vec<(bool, AppSummary)> = Vec::new();
        for server in self.all() {
            let text = super::searched(&format!("{} {} {}", server.name, server.maker, server.words.join(" ")));
            if all_in(&text) {
                hits.push((!all_in(&super::searched(&server.name)), self.summary_of(&server)));
            }
        }
        // (What goes by that name before what only has to do with it.)
        hits.sort_by_key(|(by_words, _)| *by_words);
        Ok(hits.into_iter().take(limit.max(1)).map(|(_, app)| app).collect())
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::ServerApp.label())
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.find(key).map(|server| vec![server.kind]).unwrap_or_default()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        self.find(key).map(|server| self.summary_of(&server))
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(Some(self.find(key)?.about).filter(|about| !about.is_empty()))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let server = self.find(key)?;
        // (Where it is not made for this processor, one it is made for is said, for the page
        // to give the reason.)
        // (Windows, a Mac and a phone have another computer run it, whose processor that
        // computer says itself.)
        let arch = if self.os != Os::Linux {
            self.arch
        } else if server.runs_on(self.processor) && self.processor == processor(Arch::Aarch64) {
            Arch::Aarch64
        } else {
            Arch::X86_64
        };
        Ok(vec![Release {
            version: server.version.clone(),
            published: server.published.clone(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: server.name.clone(),
                size: server.download(if self.os == Os::Linux { processor(arch) } else { processor(Arch::X86_64) }),
                url: servers::address(&server.id),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::ServerApp,
                    os: TargetOs::Known(self.os),
                    arch: TargetArch::One(arch),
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

    struct Web(Option<String>);
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            self.0.clone().filter(|_| url == servers::SHARED).ok_or_else(|| Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            _: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::Cancelled)
        }
    }

    fn on(preset: &str, list: Option<String>) -> Servers {
        Servers::new(Arc::new(Web(list)), &Platform::preset(preset).unwrap())
    }

    #[test]
    fn a_server_is_found_by_its_name_and_by_what_it_is_for() {
        let source = on("linux-x64-arch", None);
        let hits = source.search("jellyfin", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].id.to_string().as_str(), hits[0].name.as_str()), ("server:jellyfin", "Jellyfin Server"));
        assert_eq!(hits[0].categories, ["video"]);
        assert_eq!(source.search("media server", 5).unwrap()[0].id.key, "jellyfin");
        assert!(source.search("j", 5).unwrap().is_empty());
        assert!(source.about("jellyfin").unwrap().is_some());
        assert!(matches!(source.summary("nothing"), Err(Error::NotFound(_))));
        let release = source.releases("jellyfin").unwrap().remove(0);
        assert_eq!(servers::asked_in(&release.assets[0].url), Some("jellyfin"));
        assert!(release.assets[0].size > 100_000_000);
    }

    /// Set up from there on another computer at home.
    #[test]
    fn a_device_that_cannot_run_one_itself_has_them_too() {
        for preset in ["windows-x64", "macos-arm64", "android-arm64", "android-arm32"] {
            let platform = Platform::preset(preset).unwrap();
            let source = on(preset, None);
            assert!(source.available_on(&platform), "{preset}");
            let asset = source.releases("jellyfin").unwrap().remove(0).assets.remove(0);
            assert!(asset.size > 100_000_000, "{preset}");
            let fits = crate::compat::evaluate(asset.info.as_ref().unwrap(), &platform);
            assert!(fits.level != crate::compat::Level::Incompatible, "{preset}: {:?}", fits.note);
        }
    }

    #[test]
    fn the_published_list_brings_a_new_version_and_stays_for_when_there_is_no_network() {
        let mut newer = servers::bundled().remove(0);
        newer.version = "99.1".into();
        let folder = std::env::temp_dir().join(format!("crumpet-servers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let kept = folder.join("servers-kept.json");
        let source = on("linux-x64-arch", Some(servers::as_text(&[newer.clone()]))).kept_in(kept.clone());
        assert_eq!(source.releases(&newer.id).unwrap()[0].version, "99.1");
        assert_eq!(source.all().len(), servers::bundled().len(), "one the list leaves out comes with this version");
        let offline = on("linux-x64-arch", None).kept_in(kept);
        assert_eq!(offline.releases(&newer.id).unwrap()[0].version, "99.1");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
