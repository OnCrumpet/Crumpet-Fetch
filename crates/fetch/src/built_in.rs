//! Apps that are part of the system itself. Crumpet OS is one image with Crumpet
//! Browser in it: no package manager knows of it, so it was offered for installing on a
//! device it came with, and a second copy would have stood beside the first. The entry
//! the image puts in the app menu says that it is there, and how it is started.

use crate::model::{AppId, SourceKind};
use crate::platform::{LinuxFamily, Platform};
use std::path::{Path, PathBuf};

/// The entries Crumpet OS's image has for apps that also have a page here. (Crumpet
/// Market itself knows that it is part of the image.)
const IN_CRUMPET_OS: [(&str, &str); 1] = [("io.github.oncrumpet.browser.desktop", crate::source::web::BROWSER)]; // (not shown)

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuiltIn {
    pub id: AppId,
    /// The name the app menu shows it under.
    pub name: String,
    pub entry: PathBuf,
}

impl BuiltIn {
    pub fn is(&self, id: &AppId) -> bool {
        self.id.source == id.source && self.id.key.eq_ignore_ascii_case(&id.key)
    }
}

/// Those that are here, by the system's app menu (`menu`). None on any other system:
/// there, the same entry would be a package's, and its package manager answers for it.
pub(crate) fn found(platform: &Platform, menu: &Path) -> Vec<BuiltIn> {
    if platform.linux.as_ref().map(|linux| &linux.family) != Some(&LinuxFamily::CrumpetOs) {
        return Vec::new();
    }
    IN_CRUMPET_OS
        .iter()
        .filter_map(|(file, repository)| {
            let entry = menu.join(file);
            let name = crate::source::system::menu_entry_name(&std::fs::read_to_string(&entry).ok()?)?;
            Some(BuiltIn { id: AppId::new(SourceKind::GitHub, *repository), name, entry })
        })
        .collect()
}

#[cfg(test)]
mod tests;
