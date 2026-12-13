//! Which websites Crumpet Browser switches to their own TV interface, as its site
//! profiles say (the public repository OnCrumpet/Crumpet-Browser-Profiles): a
//! profile with `"view": {"device": "tv", …}` is a site made to be used from the
//! sofa there (YouTube's /tv). Such a site is TV ready; any other is TV workable,
//! driven with a remote by the browser.
//!
//! Read from GitHub's raw host (no GitHub allowance), its index and the profiles
//! it lists, at most once a day, and kept on disk for when there is no network.

use crate::http::Http;
use std::path::Path;
use std::sync::RwLock;

/// Where the profiles are published.
pub const PROFILES: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Browser-Profiles/main/";

/// The hosts (and `*.host` patterns) of sites with a TV interface, as last read.
static TV_HOSTS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// How long what was read is believed before it is read again.
const FRESH_FOR: u64 = 24 * 3600;

/// The file in `dir` that keeps what was read, one host to a line.
fn kept(dir: &Path) -> std::path::PathBuf {
    dir.join("browser-tv-hosts.txt")
}

/// Read which sites have a TV interface: from the kept file while it is less than
/// a day old, else from the profiles (`base`, normally [`PROFILES`]); where they
/// cannot be had, the kept file however old. Says how many hosts are known.
pub fn load(http: &dyn Http, dir: &Path, base: &str) -> usize {
    let file = kept(dir);
    let young = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() < FRESH_FOR);
    let hosts = match young {
        true => None,
        false => read(http, base),
    };
    let hosts = match hosts {
        Some(hosts) => {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&file, hosts.join("\n"));
            hosts
        }
        None => std::fs::read_to_string(&file)
            .map(|text| text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect())
            .unwrap_or_default(),
    };
    let count = hosts.len();
    *TV_HOSTS.write().unwrap() = hosts;
    count
}

/// The hosts of every profile whose view is a TV's, read from the profiles.
/// `None` where the index cannot be had.
fn read(http: &dyn Http, base: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Index {
        #[serde(default)]
        profiles: Vec<Listed>,
    }
    #[derive(serde::Deserialize)]
    struct Listed {
        #[serde(default)]
        hosts: Vec<String>,
        #[serde(default)]
        path: String,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Profile {
        view: Option<View>,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct View {
        device: String,
    }
    let index: Index = serde_json::from_str(&http.get(&format!("{base}index.json")).ok()?).ok()?; // (not shown)
    let mut hosts = Vec::new();
    for listed in index.profiles {
        // Only a profile's own file, under profiles/: nothing the index could point
        // anywhere else.
        let plain = listed.path.starts_with("profiles/")
            && !listed.path.contains("..")
            && listed.path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        if !plain {
            continue;
        }
        let Ok(text) = http.get(&format!("{base}{}", listed.path)) else { continue };
        let profile: Profile = serde_json::from_str(&text).unwrap_or_default();
        if profile.view.is_some_and(|view| view.device == "tv") {
            hosts.extend(listed.hosts.into_iter().map(|host| host.to_lowercase()));
        }
    }
    Some(hosts)
}

/// Does Crumpet Browser show this site (by its host, `www.` or not) in its own TV
/// interface?
pub fn tv_interface(host: &str) -> bool {
    let host = host.to_lowercase();
    let host = host.split('/').next().unwrap_or(&host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    TV_HOSTS.read().unwrap().iter().any(|known| match known.strip_prefix("*.") {
        Some(parent) => host == parent || host.ends_with(&format!(".{parent}")),
        None => host == known,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{Error, Result};

    /// A stand-in for the profiles' repository: YouTube has a TV view, Prime Video
    /// only a canvas, Apple TV none; and a path that tries to leave the repository.
    struct Profiles;
    impl Http for Profiles {
        fn get(&self, url: &str) -> Result<String> {
            let path = url.strip_prefix("https://stand.in/").unwrap_or(url);
            Ok(match path {
                "index.json" => r#"{"longboard-index":1,"profiles":[
                    {"id":"youtube","hosts":["youtube.com","*.youtube.com"],"path":"profiles/youtube.com/profile.json"},
                    {"id":"primevideo","hosts":["primevideo.com"],"path":"profiles/primevideo.com/profile.json"},
                    {"id":"apple-tv","hosts":["tv.apple.com"],"path":"profiles/tv.apple.com/profile.json"},
                    {"id":"sneaky","hosts":["evil.example"],"path":"../../elsewhere.json"}]}"#
                    .to_string(),
                "profiles/youtube.com/profile.json" => {
                    r#"{"view":{"device":"tv","entry":"/tv","carry":["v"]}}"#.to_string()
                }
                "profiles/primevideo.com/profile.json" => r#"{"view":{"canvas":"960x540"}}"#.to_string(),
                "profiles/tv.apple.com/profile.json" => r#"{"name":"Apple TV"}"#.to_string(),
                _ => return Err(Error::NotFound(url.to_string())),
            })
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
    }

    struct Offline;
    impl Http for Offline {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::Network(url.to_string()))
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::Network(url.to_string()))
        }
    }

    #[test]
    fn a_site_with_a_tv_view_in_its_profile_has_a_tv_interface() {
        let dir = std::env::temp_dir().join(format!("crumpet-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&Profiles, &dir, "https://stand.in/"), 2);
        assert!(tv_interface("youtube.com") && tv_interface("www.youtube.com") && tv_interface("m.youtube.com"));
        assert!(!tv_interface("primevideo.com") && !tv_interface("tv.apple.com") && !tv_interface("notyoutube.com"));
        assert!(!tv_interface("evil.example"), "a path out of the repository is not read");
        // Offline later: what was kept stands, however old.
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 3600);
        std::fs::File::options().write(true).open(kept(&dir)).unwrap().set_modified(then).unwrap();
        assert_eq!(load(&Offline, &dir, "https://stand.in/"), 2);
        assert!(tv_interface("youtube.com"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
