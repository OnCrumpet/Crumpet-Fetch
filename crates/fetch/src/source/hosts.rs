//! Projects on the code hosts, for the lists that only point at them (AppImageHub's,
//! deb-get's, Obtainium's): where an address leads, and what that project has released,
//! asked of the source that reads that host for everything else.

use super::Source;
use crate::error::{Error, Result};
use crate::model::{valid_key, AppId, Release, SourceKind};
use std::sync::Arc;

/// The project an address leads to, on a code host that is a source here:
/// `https://github.com/ann/lamps/releases/latest` is Ann's Lamps. Only over https.
pub(crate) fn project_at(url: &str) -> Option<AppId> {
    let rest = url.trim().strip_prefix("https://")?;
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let path = rest.split(['?', '#']).next()?;
    let (host, path) = path.split_once('/')?;
    let source = match host {
        "github.com" => SourceKind::GitHub,
        "codeberg.org" => SourceKind::Codeberg,
        "gitlab.com" => SourceKind::GitLab,
        _ => return None,
    };
    let key = match source {
        // A project can be in groups within groups; "/-/" begins a page inside it.
        SourceKind::GitLab => path.split("/-/").next()?.trim_matches('/').to_string(),
        _ => path.split('/').filter(|part| !part.is_empty()).take(2).collect::<Vec<_>>().join("/"),
    };
    let key = key.trim_end_matches(".git");
    (key.contains('/') && valid_key(source, key)).then(|| AppId::new(source, key))
}

/// The sources that read the code hosts.
#[derive(Clone, Default)]
pub struct Hosts(Vec<Arc<dyn Source>>);

impl Hosts {
    /// Those among `sources`.
    pub fn among(sources: &[Arc<dyn Source>]) -> Hosts {
        Hosts(sources.iter().filter(|source| source.kind().is_forge()).cloned().collect())
    }

    fn of(&self, project: &AppId) -> Result<&Arc<dyn Source>> {
        self.0
            .iter()
            .find(|source| source.kind() == project.source)
            .ok_or_else(|| Error::Unsupported(format!("{} cannot be asked here.", project.source.label())))
    }

    pub(crate) fn releases(&self, project: &AppId) -> Result<Vec<Release>> {
        self.of(project)?.releases(&project.key)
    }

    /// What the project calls each of `releases`, in their order. Its tag for one that has
    /// no name.
    pub(crate) fn titles(&self, project: &AppId, releases: &[Release]) -> Result<Vec<String>> {
        let named = self.of(project)?.release_titles(&project.key, releases.len())?;
        let title = |release: &Release| {
            let found = named.iter().find(|(version, _)| *version == release.version).map(|(_, title)| title.trim());
            found.filter(|title| !title.is_empty()).unwrap_or(&release.version).to_string()
        };
        Ok(releases.iter().map(title).collect())
    }

    pub(crate) fn about(&self, project: &AppId) -> Result<Option<String>> {
        self.of(project)?.about(&project.key)
    }

    pub(crate) fn file_address(&self, project: &AppId, path: &str) -> Option<String> {
        self.of(project).ok()?.file_address(&project.key, path)
    }
}

/// The project's releases with only the files that `fits` says are this app's, and
/// without the releases that have none.
pub(crate) fn only(releases: Vec<Release>, fits: impl Fn(&str) -> bool) -> Vec<Release> {
    releases
        .into_iter()
        .filter_map(|mut release| {
            release.assets.retain(|asset| fits(&asset.name));
            (!release.assets.is_empty()).then_some(release)
        })
        .collect()
}

/// The version an update check compares with: the newest that is not a test build.
pub(crate) fn newest(releases: &[Release]) -> Option<String> {
    releases.iter().find(|release| !release.prerelease).or(releases.first()).map(|release| release.version.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{AppSummary, Asset};
    use crate::platform::Platform;

    /// A code host with one project, "ann/lamps": what it calls its releases, and their files.
    pub(crate) struct Lamps(pub &'static [(&'static str, &'static str, &'static [&'static str])]);
    impl Lamps {
        pub(crate) fn host(releases: &'static [(&'static str, &'static str, &'static [&'static str])]) -> Hosts {
            Hosts::among(&[Arc::new(Lamps(releases)) as Arc<dyn Source>])
        }
    }
    impl Source for Lamps {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            assert_eq!(key, "ann/lamps");
            let asset = |name: &&str| Asset {
                name: name.to_string(),
                size: 1,
                url: format!("https://github.com/ann/lamps/releases/download/v/{name}"),
                digest: None,
                info: None,
                adds_source: None,
                classic: false,
            };
            let release = |(version, _, files): &(&str, &str, &[&str])| Release {
                version: version.to_string(),
                published: String::new(),
                prerelease: version.contains("beta"),
                downloads: None,
                notes: String::new(),
                assets: files.iter().map(asset).collect(),
            };
            Ok(self.0.iter().map(release).collect())
        }
        fn release_titles(&self, _: &str, among: usize) -> Result<Vec<(String, String)>> {
            assert_eq!(among, self.0.len(), "the names of all of them are asked for");
            Ok(self.0.iter().map(|(version, title, _)| (version.to_string(), title.to_string())).collect())
        }
    }

    /// Each host tells the names its releases have, and a release without one goes by its tag.
    #[test]
    fn a_release_is_known_by_the_name_its_project_gave_it() {
        struct Answers;
        impl crate::http::Http for Answers {
            fn get(&self, _: &str) -> Result<String> {
                Ok(r#"[{"tag_name": "v2", "name": " Lamps 2 ", "published_at": "2026-12-02T00:00:00Z"},
                       {"tag_name": "v1", "name": "", "published_at": "2026-12-01T00:00:00Z"},
                       {"tag_name": "v0", "name": null, "published_at": "2026-11-01T00:00:00Z"}]"#
                    .to_string())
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
        let http: Arc<dyn crate::http::Http> = Arc::new(Answers);
        let sources: [Arc<dyn Source>; 3] = [
            Arc::new(crate::source::github::GitHub::new(http.clone())),
            Arc::new(crate::source::gitlab::GitLab::new(http.clone())),
            Arc::new(crate::source::forgejo::Forgejo::codeberg(http)),
        ];
        let hosts = Hosts::among(&sources);
        for url in ["https://github.com/ann/lamps", "https://gitlab.com/ann/lamps", "https://codeberg.org/ann/lamps"] {
            let project = project_at(url).unwrap();
            let releases = hosts.releases(&project).unwrap();
            assert_eq!(hosts.titles(&project, &releases).unwrap(), ["Lamps 2", "v1", "v0"], "{url}");
        }
    }

    #[test]
    fn an_address_leads_to_the_project_it_is_in() {
        let at = |url: &str| project_at(url).map(|id| id.to_string());
        assert_eq!(at("https://github.com/ann/lamps/releases/download/v1/lamps.zip").unwrap(), "github:ann/lamps");
        assert_eq!(at("https://codeberg.org/ann/lamps.git").unwrap(), "codeberg:ann/lamps");
        assert_eq!(at("https://gitlab.com/group/part/lamps/-/releases").unwrap(), "gitlab:group/part/lamps");
        for not in ["http://github.com/ann/lamps", "https://github.com/ann", "https://example.org/ann/lamps", ""] {
            assert_eq!(at(not), None, "{not}");
        }
    }
}
