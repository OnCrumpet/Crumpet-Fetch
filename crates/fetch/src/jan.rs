//! Jan (github.com/janhq/jan, Apache-2.0), the app that runs AI models on a computer: is
//! it on this device, where does it keep its things, and how old is it.

use crate::dirs::Dirs;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Jan's name to Flatpak.
pub const FLATPAK: &str = "ai.jan.Jan"; // (not shown)

/// Jan on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jan {
    /// The folder with its settings and, unless they say another, its data: `…/Jan`.
    pub own: PathBuf,
    /// The program that starts it, and what that is told.
    pub start: (PathBuf, Vec<OsString>),
    /// The day this copy of it was made ("2026-10-28"), about. `None` where nothing says.
    pub made: Option<String>,
}

impl Jan {
    /// The same for a device as it was read: none on one that is only made up to be of
    /// another kind than this.
    pub fn on(platform: &crate::platform::Platform, dirs: &Dirs) -> Option<Jan> {
        use crate::platform::Os;
        let this = match std::env::consts::OS {
            "linux" => Os::Linux,
            "windows" => Os::Windows,
            "macos" => Os::MacOs,
            _ => return None,
        };
        (platform.os == this).then(|| Jan::here(dirs)).flatten()
    }

    /// Where it is, if it is here.
    pub fn here(dirs: &Dirs) -> Option<Jan> {
        let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = set("HOME").or_else(|| set("USERPROFILE"))?;
        match std::env::consts::OS {
            "macos" => {
                let app = [PathBuf::from("/Applications/Jan.app"), home.join("Applications/Jan.app")];
                let app = app.into_iter().find(|app| app.is_dir())?;
                let made = file_made(&app.join("Contents/Info.plist")); // (not shown)
                let start = (PathBuf::from("open"), vec!["-a".into(), app.into()]); // (not shown)
                let own = home.join("Library/Application Support/Jan"); // (not shown)
                Some(Jan { own, start, made })
            }
            // [Where its two installers put it, as the tool that builds them does by
            // itself; not seen on a Windows.]
            "windows" => {
                let folders = [
                    set("LOCALAPPDATA").map(|folder| folder.join("Jan")),
                    set("LOCALAPPDATA").map(|folder| folder.join("Programs").join("Jan")),
                    set("ProgramFiles").map(|folder| folder.join("Jan")),
                ];
                let mut program = folders.into_iter().flatten().map(|folder| folder.join("Jan-Desktop.exe")); // (not shown)
                let program = program.find(|program| program.is_file())?;
                let made = file_made(&program);
                Some(Jan { own: set("APPDATA")?.join("Jan"), start: (program, Vec::new()), made })
            }
            _ => Jan::on_linux(dirs, &home),
        }
    }

    /// From Flathub, or its own package.
    pub fn on_linux(dirs: &Dirs, home: &Path) -> Option<Jan> {
        if crate::source::flathub::is_installed(&dirs.flatpak_roots, FLATPAK) {
            let own = home.join(".var/app").join(FLATPAK).join("data/Jan"); // (not shown)
            let start = (dirs.flatpak.clone(), vec!["run".into(), FLATPAK.into()]); // (not shown)
            return Some(Jan { own, start, made: flatpak_made(&dirs.flatpak_roots) });
        }
        let program = dirs.programs.iter().map(|folder| folder.join("Jan-Desktop")).find(|file| file.is_file())?; // (not shown)

        // Beside the menu's entries: the person's own folder for what programs keep.
        let own = dirs.menu.parent()?.join("Jan");
        let made = file_made(&program);
        Some(Jan { own, start: (program, Vec::new()), made })
    }
}

/// When a program's file was made: what puts it in place leaves the day it was packed on
/// it, or puts the day it came, which is later. (Some systems put every file at the
/// beginning of 1970: that says nothing.)
fn file_made(file: &Path) -> Option<String> {
    let when = std::fs::metadata(file).ok()?.modified().ok()?;
    let when = when.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(crate::model::date_from_unix(when as i64)).filter(|day| day.as_str() > "2024")
}

/// The day of the version Flatpak has, as Jan's own account of itself says: Flatpak puts
/// no days on its files.
fn flatpak_made(roots: &[PathBuf]) -> Option<String> {
    let place = format!("app/{FLATPAK}/current/active/files/share"); // (not shown)
    let texts = roots.iter().flat_map(|root| {
        ["metainfo/ai.jan.Jan.metainfo.xml", "appdata/ai.jan.Jan.appdata.xml"] // (not shown)
            .map(|file| root.join(&place).join(file))
    });
    // (Of two copies the older: it may be the one that opens.)
    texts.filter_map(|file| newest_release(&std::fs::read_to_string(file).ok()?)).min()
}

/// The newest day among the releases an AppStream file lists.
fn newest_release(text: &str) -> Option<String> {
    let tags = text.split("<release ").skip(1).filter_map(|rest| rest.split('>').next()); // (not shown)
    let said = |tag: &str, name: &str| {
        let (_, rest) = tag.split_once(&format!("{name}="))?;
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split(quote).next().map(str::to_string)
    };
    let day = |tag: &str| {
        let date = said(tag, "date").and_then(|date| date.get(..10).map(str::to_string));
        let date = date.filter(|date| crate::model::days_from_date(date).is_some());
        date.or_else(|| Some(crate::model::date_from_unix(said(tag, "timestamp")?.parse().ok()?)))
    };
    tags.filter_map(day).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("crumpet-jan-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
        fn dirs(&self) -> Dirs {
            let mut dirs = Dirs::for_current_user();
            dirs.flatpak_roots = vec![self.0.join("system"), self.0.join("own")];
            dirs.programs = vec![self.0.join("bin")];
            dirs.menu = self.0.join(".local/share/applications");
            dirs
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn jan_from_flathub_comes_before_a_program_of_its_name() {
        let at = Folder::new("here");
        let dirs = at.dirs();
        assert_eq!(Jan::on_linux(&dirs, &at.0), None);

        std::fs::create_dir_all(at.0.join("bin")).unwrap();
        std::fs::write(at.0.join("bin/Jan-Desktop"), "").unwrap();
        let own = Jan::on_linux(&dirs, &at.0).unwrap();
        assert_eq!(own.own, at.0.join(".local/share/Jan"));
        assert_eq!(own.start, (at.0.join("bin/Jan-Desktop"), vec![]));

        std::fs::create_dir_all(at.0.join("own/app").join(FLATPAK)).unwrap();
        let flathubs = Jan::on_linux(&dirs, &at.0).unwrap();
        assert_eq!(flathubs.own, at.0.join(".var/app/ai.jan.Jan/data/Jan"));
        assert_eq!(flathubs.start, (dirs.flatpak.clone(), vec!["run".into(), FLATPAK.into()]));
        assert_eq!(flathubs.made, None, "nothing says how old it is");
    }

    #[test]
    fn how_old_the_jan_here_is_is_read_from_what_came_with_it() {
        let at = Folder::new("old");
        let dirs = at.dirs();
        std::fs::create_dir_all(at.0.join("bin")).unwrap();
        let program = std::fs::File::create(at.0.join("bin/Jan-Desktop")).unwrap();
        let on = |secs| program.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
        on(1_780_000_000);
        assert_eq!(Jan::on_linux(&dirs, &at.0).unwrap().made.as_deref(), Some("2026-05-28"));
        on(1);
        assert_eq!(Jan::on_linux(&dirs, &at.0).unwrap().made, None, "a system that dates nothing");

        let share = at.0.join("system/app/ai.jan.Jan/current/active/files/share/metainfo");
        std::fs::create_dir_all(&share).unwrap();
        let text = "<releases>\n<release version='0.8.7' date='2026-10-20'/>\n\
                    <release version=\"0.8.8\" timestamp=\"1793145600\" type=\"stable\"><p>x</p></release></releases>";
        std::fs::write(share.join("ai.jan.Jan.metainfo.xml"), text).unwrap();
        assert_eq!(Jan::on_linux(&dirs, &at.0).unwrap().made.as_deref(), Some("2026-10-28"));
        assert_eq!(newest_release("<release date='soon'/> <release/>"), None);
    }
}
