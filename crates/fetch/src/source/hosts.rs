//! Projects on the code hosts, for the lists that only point at them (AppImageHub's,
//! deb-get's, Obtainium's): where an address leads, and what that project has released,
//! asked of the source that reads that host for everything else.

use super::Source;
use crate::error::{Error, Result};
use crate::model::{valid_key, AppId, Release, SourceKind};
use std::sync::Arc;

/// The project an address leads to, on a code host that is a source here:
/// "https://github.com/ann/lamps/releases/latest" is Ann's Lamps. Only over https.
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
mod tests {
    use super::*;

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
