//! A game from Amazon Games that an earlier version of Crumpet downloaded (up to 0.12, see
//! `nile`): it starts as any program does, and here is what is removed with it.
//!
//! On Linux it is in a folder of its own with a Windows of its own beside it, as every
//! Windows program is (`winrun`). On Windows it is in `Applications/Amazon/<key>/`.

use super::Dirs;
use std::path::{Path, PathBuf};

/// The folder of a game Nile put here on Windows, if `program` is inside one: removing the
/// game is removing that folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let games = dirs.applications.join("Amazon");
    let inside = program.strip_prefix(&games).ok()?;
    let first = inside.components().next()?;
    let own = !first.as_os_str().to_string_lossy().starts_with('.');
    (own && inside.components().count() > 1).then(|| games.join(first))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_games_folder_is_told_from_niles_own() {
        let Some(dirs) = crate::legendary::tests::device("amazon-folder") else { return };
        let games = dirs.applications.join("Amazon");
        assert_eq!(folder_of(&dirs, &games.join("0a1b/bin/tide.exe")), Some(games.join("0a1b")));
        assert_eq!(folder_of(&dirs, &games.join(".nile/nile-1")), None);
        assert_eq!(folder_of(&dirs, &games.join("loose.exe")), None);
    }
}
