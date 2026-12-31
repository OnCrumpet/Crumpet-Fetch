//! Which apps work well on a phone, by the word of LinuxPhoneApps.org's testers.
//!
//! LinuxPhoneApps.org (<https://linuxphoneapps.org>) lists apps for Linux phones, each
//! tried on one and rated for how well it works there. The apps it rates 4 or 5 of 5 come
//! with Crumpet Fetch (`data/linuxphoneapps.json`, made by `scripts/linuxphoneapps.py`),
//! by AppStream id and by the names their packages have at each family of distributions.
//! Its content is under CC BY-SA 4.0; `data/NOTICES.md` credits it. Its maintainer said in
//! 2026 that work on it would stop, but apps were still being added in November: run the
//! script again now and then. (Compared on 2026-12-29: nothing new.) Someone else trying an
//! app on a phone is a "works on phones", never a "made for phones".

use crate::model::{AppSummary, SourceKind};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Default)]
struct List {
    /// AppStream ids, lower-cased.
    ids: HashSet<String>,
    /// The apps' packages, as Repology gathers them, each with the package manager it is
    /// for: `apk:chatty`. (Debian's `epiphany-browser` is Fedora's `epiphany`, and a name
    /// that is this app's at one may be another program's elsewhere.)
    packages: HashSet<String>,
}

fn parse(text: &str) -> List {
    let mut list = List::default();
    let Ok(file) = serde_json::from_str::<serde_json::Value>(text) else { return list };
    for app in file["apps"].as_array().into_iter().flatten() {
        let rated = app[1].as_u64().unwrap_or(0);
        if rated < 4 {
            continue;
        }
        if let Some(id) = app[0].as_str() {
            list.ids.insert(id.to_lowercase());
        }
        for (manager, names) in app[2].as_object().into_iter().flatten() {
            for name in names.as_array().into_iter().flatten().filter_map(|name| name.as_str()) {
                list.packages.insert(format!("{manager}:{name}"));
            }
        }
    }
    list
}

fn list() -> &'static List {
    static LIST: OnceLock<List> = OnceLock::new();
    LIST.get_or_init(|| parse(include_str!("../data/linuxphoneapps.json")))
}

/// LinuxPhoneApps.org rates the app as working well on a phone: by its AppStream id on
/// Flathub, by its package's name at a distribution.
pub fn tested(app: &AppSummary) -> bool {
    match app.id.source {
        SourceKind::Flathub => list().ids.contains(&app.id.key.to_lowercase()),
        SourceKind::Pacman
        | SourceKind::Apt
        | SourceKind::Dnf
        | SourceKind::Zypper
        | SourceKind::Apk
        | SourceKind::Aur => list().packages.contains(&app.id.to_string()),
        _ => false,
    }
}

/// The same, by AppStream id, where a catalog gave one.
pub fn tested_id(appstream_id: &str) -> bool {
    list().ids.contains(&appstream_id.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;

    #[test]
    fn the_bundled_list_is_read() {
        let list = list();
        assert!(list.ids.len() > 500, "{} apps", list.ids.len());
        assert!(tested_id("org.gnome.Calls") && tested_id("org.kde.kontrast"));
        assert!(!tested_id("org.gimp.GIMP"));
    }

    #[test]
    fn an_app_is_found_by_its_id_on_flathub_and_by_its_package_elsewhere() {
        let app = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "x");
        assert!(tested(&app("flathub:org.gnome.Calls")));
        assert!(tested(&app("flathub:org.kde.Kontrast")), "ids are matched whatever their case");
        assert!(tested(&app("pacman:gnome-calls")) && tested(&app("pacman:kontrast")));
        // By the name it has there, which is not the one the list files it under.
        assert!(tested(&app("apk:chatty")) && tested(&app("apt:epiphany-browser")) && tested(&app("dnf:epiphany")));
        assert!(!tested(&app("apt:epiphany")), "a game, at Debian");
        assert!(!tested(&app("aur:pix")) && !tested(&app("aur:echo")), "others' programs of the same name");
        assert!(!tested(&app("flathub:org.gimp.GIMP")) && !tested(&app("apk:gimp")));
        assert!(!tested(&app("winget:GNOME.Calls")), "a Windows program is not on its list");
    }

    #[test]
    fn only_what_it_rates_well_counts() {
        let list = parse(r#"{"apps":[["a.Good",5,{"apk":["good"]}],["b.Fair",3,{"apk":["fair"]}],["c.Fine",4,{}]]}"#);
        assert!(list.ids.contains("a.good") && list.ids.contains("c.fine") && !list.ids.contains("b.fair"));
        assert!(list.packages.contains("apk:good") && !list.packages.contains("apk:fair"));
        assert!(parse("not json").ids.is_empty());
    }
}
