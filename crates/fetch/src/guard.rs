//! Noticing when an app someone already trusts changes hands.
//!
//! The attacks that have worked against app stores did not come as new apps. They
//! came as updates to apps people already had: an abandoned AUR package adopted by
//! a stranger who added an install script, a lapsed publisher's name taken over.
//! So the store remembers, for each app it installs, who published it and (for a
//! package built on this computer) what its build script did; and before it
//! installs that app again, it says what is no longer the same. It judges nothing:
//! a new maintainer is usually just a new maintainer. It only makes sure the
//! change is seen by the person, who would otherwise never be told.
//!
//! [The reading of a build script is tried on scripts written for the tests and
//! on a few real ones from the AUR; a script that builds its list of sources in
//! an unusual way is read as having none, which says nothing rather than
//! something wrong.]

use crate::model::{AppSummary, SourceKind};
use serde::{Deserialize, Serialize};

/// What was true of an app when the person last installed it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// Who published it, as its source named them ("" where it named nobody).
    #[serde(default)]
    pub publisher: String,
    /// The number its code host knows the project by, which stays its own wherever it
    /// moves. Another one at the same address is another project: the old owner gave the
    /// name up, and somebody else took it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<u64>,
    /// The build script was read: the two fields below mean something.
    #[serde(default)]
    pub build_read: bool,
    /// The hosts its build script downloads from.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Its build script names a script to run as it is installed.
    #[serde(default)]
    pub install_script: bool,
}

/// What a build script (a PKGBUILD) downloads from and whether it runs a script
/// of its own on install.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Build {
    pub hosts: Vec<String>,
    pub install_script: bool,
}

/// Read a PKGBUILD for the two things worth watching: every host named in an
/// address it fetches, and whether it sets `install=`.
pub fn of_pkgbuild(text: &str) -> Build {
    let mut build = Build::default();
    for line in text.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        if line.starts_with("install=") && line.len() > "install=".len() {
            build.install_script = true;
        }
        // Addresses wherever they stand: in `source=(...)`, in the lists for one
        // processor, after a "name::" or a "git+".
        let mut rest = line;
        while let Some(at) = rest.find("://") {
            let after = &rest[at + 3..];
            let host: String =
                after.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
            let host = host.trim_matches('.').to_lowercase();
            if host.contains('.') && !build.hosts.contains(&host) {
                build.hosts.push(host);
            }
            rest = after;
        }
    }
    build.hosts.sort();
    build
}

/// The sources that name a publisher who could change without the app's own
/// address changing. (A project on a code host has its owner in its address, which
/// changes with it: see [`now`].)
fn names_a_publisher(kind: SourceKind) -> bool {
    use SourceKind as S;
    matches!(
        kind,
        S::Aur
            | S::Flathub
            | S::Snap
            | S::Winget
            | S::Homebrew
            | S::FDroid
            | S::OpenStore
            | S::MicrosoftStore
            | S::GooglePlay
            | S::AddOns
            | S::Extensions
    )
}

/// Who owns the project an address leads to. Empty where it leads to none.
fn owner_at(url: &str) -> String {
    let project = crate::source::hosts::project_at(url);
    project.and_then(|id| Some(id.key.rsplit_once('/')?.0.to_string())).unwrap_or_default()
}

/// What is true of the app now, to keep or to set against what was seen before.
pub fn now(app: &AppSummary, build: Option<Build>) -> Seen {
    let publisher = match app.id.source {
        // The owner's own name in the address, not what they call themselves: that is
        // what a project that moves away is followed by.
        kind if kind.is_forge() => app.id.key.rsplit_once('/').map(|(owner, _)| owner.to_string()).unwrap_or_default(),
        kind if names_a_publisher(kind) => app.author.trim().to_string(),
        // A list whose files come from a project: whoever's that is, by the same name.
        // (Scoop's name a home page, which can move while the files come from where they did.)
        SourceKind::AppImageHub | SourceKind::Obtainium => owner_at(&app.homepage),
        SourceKind::DebGet => {
            let code = app.links.iter().find(|(kind, _)| *kind == "source"); // (not shown)
            code.map(|(_, url)| owner_at(url)).unwrap_or_default()
        }
        _ => String::new(),
    };
    let project = app.project;
    match build {
        Some(build) => {
            Seen { publisher, project, build_read: true, hosts: build.hosts, install_script: build.install_script }
        }
        None => Seen { publisher, project, ..Seen::default() },
    }
}

/// How the AUR's listing names a package nobody maintains (see `source::aur`).
const NOBODY: &str = "orphaned"; // (not shown)

/// What is different now from when the person last installed the app, a sentence
/// each. Empty when nothing worth a look has changed, and when nothing was kept
/// to compare with.
pub fn changes(kind: SourceKind, before: &Seen, now: &Seen) -> Vec<String> {
    let mut said = Vec::new();
    let (was, is) = (before.publisher.as_str(), now.publisher.as_str());
    if !was.is_empty() && !is.is_empty() && !was.eq_ignore_ascii_case(is) {
        said.push(match (kind, was == NOBODY, is == NOBODY) {
            (SourceKind::Aur, _, true) => {
                format!("Its package has no maintainer now. It was {was} when you installed it.")
            }
            (SourceKind::Aur, true, _) => {
                format!("Its package has a new maintainer, {is}. It had none when you installed it.")
            }
            (SourceKind::Aur, _, _) => {
                format!("Its package has a new maintainer, {is}. It was {was} when you installed it.")
            }
            _ => format!("Its publisher is now listed as {is}. It was {was} when you installed it."),
        });
    }
    // (What was installed before the number was kept has none, and nothing is said.)
    if let (Some(was), Some(is)) = (before.project, now.project) {
        if was != is && kind.is_forge() {
            said.push("Another project is at this address now than the one you installed it from.".to_string());
        }
    }
    if before.build_read && now.build_read {
        if now.install_script && !before.install_script {
            said.push("Its build now runs a script of its own while it installs, which it did not before.".to_string());
        }
        let new: Vec<&str> =
            now.hosts.iter().filter(|host| !before.hosts.contains(host)).map(String::as_str).take(3).collect();
        if !new.is_empty() {
            said.push(format!("Its build now downloads from somewhere it did not before: {}.", new.join(", ")));
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;

    const BEFORE: &str = "pkgname=harbor\npkgver=2.1\nsource=(\"https://harbor.example/dl/harbor-$pkgver.tar.gz\"\n        'icon.png')\n# install=old.install\nsha256sums=('abc' 'SKIP')\n";
    const AFTER: &str = "pkgname=harbor\npkgver=2.2\ninstall=harbor.install\nsource=(\"https://harbor.example/dl/harbor-$pkgver.tar.gz\")\nsource_x86_64=(\"helper::git+https://Files.Elsewhere.example/helper.git\")\n";

    #[test]
    fn a_build_script_is_read_for_where_it_downloads_from_and_what_it_runs() {
        assert_eq!(of_pkgbuild(BEFORE), Build { hosts: vec!["harbor.example".to_string()], install_script: false });
        let after = of_pkgbuild(AFTER);
        assert_eq!(after.hosts, ["files.elsewhere.example", "harbor.example"]);
        assert!(after.install_script);
    }

    #[test]
    fn a_project_on_a_code_host_changes_hands_with_its_address_or_its_number() {
        let project = |id: &str, number: Option<u64>| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), "Harbor");
            (app.author, app.project) = ("The Harbor People".to_string(), number);
            now(&app, None)
        };
        let kept = project("github:ann/harbor", Some(7));
        assert_eq!((kept.publisher.as_str(), kept.project), ("ann", Some(7)));
        let said = |before: &Seen, now: &Seen| changes(SourceKind::GitHub, before, now);
        assert!(said(&kept, &project("github:Ann/harbor", Some(7))).is_empty());
        assert_eq!(said(&kept, &project("github:bea/harbor", Some(7))).len(), 1, "given to another");
        assert_eq!(
            said(&kept, &project("github:ann/harbor", Some(8))),
            ["Another project is at this address now than the one you installed it from."]
        );
        // What was installed before either was kept says nothing by itself.
        assert!(said(&Seen::default(), &kept).is_empty());
        let old: Seen = serde_json::from_str(r#"{"publisher":""}"#).unwrap();
        assert!(said(&old, &kept).is_empty());
        assert_eq!(project("gitlab:group/part/harbor", None).publisher, "group/part");
    }

    /// A list goes on pointing at a project, and that project becomes somebody else's.
    #[test]
    fn a_lists_entry_changes_hands_with_the_project_it_points_at() {
        for id in ["appimage:Harbor", "obtainium:org.example.harbor", "debget:harbor"] {
            let id = AppId::parse(id).unwrap();
            let of = |owner: &str| {
                let mut app = AppSummary::new(id.clone(), "Harbor");
                let project = format!("https://github.com/{owner}/harbor");
                match id.source {
                    SourceKind::DebGet => app.links.push(("source", project)),
                    _ => app.homepage = project,
                }
                now(&app, None)
            };
            assert_eq!(of("ann").publisher, "ann", "{id}");
            assert!(changes(id.source, &of("ann"), &of("Ann")).is_empty());
            let said = changes(id.source, &of("ann"), &of("bea"));
            assert_eq!(said, ["Its publisher is now listed as bea. It was ann when you installed it."], "{id}");
        }
        // (A file on its maker's own site has nobody's name to it.)
        let mut site = AppSummary::new(AppId::parse("appimage:Harbor").unwrap(), "Harbor");
        site.homepage = "https://harbor.example/".into();
        assert_eq!(now(&site, None).publisher, "");
    }

    fn package(maintainer: &str) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse("aur:harbor").unwrap(), "harbor");
        app.author = maintainer.to_string();
        app
    }

    #[test]
    fn what_changed_since_the_last_install_is_said_and_nothing_else() {
        let before = now(&package("anna"), Some(of_pkgbuild(BEFORE)));
        // The same hands and the same build: nothing to say, whatever the version.
        assert!(changes(SourceKind::Aur, &before, &before).is_empty());
        // Adopted by someone else, with an install script and a new place to download from.
        let after = now(&package("stranger"), Some(of_pkgbuild(AFTER)));
        assert_eq!(
            changes(SourceKind::Aur, &before, &after),
            [
                "Its package has a new maintainer, stranger. It was anna when you installed it.",
                "Its build now runs a script of its own while it installs, which it did not before.",
                "Its build now downloads from somewhere it did not before: files.elsewhere.example.",
            ]
        );
        // Given up, and taken up from nobody.
        let orphaned = now(&package("orphaned"), None);
        assert_eq!(
            changes(SourceKind::Aur, &before, &orphaned),
            ["Its package has no maintainer now. It was anna when you installed it."]
        );
        assert!(
            changes(SourceKind::Aur, &orphaned, &after)[0].starts_with("Its package has a new maintainer, stranger.")
        );
        // Nothing kept from before (an app installed by an older Crumpet Market): nothing to compare.
        assert!(changes(SourceKind::Aur, &Seen::default(), &after).is_empty());
    }
}
