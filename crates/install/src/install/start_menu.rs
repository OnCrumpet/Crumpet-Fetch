//! What Windows' Start menu has for a program somebody else's installer put there.
//!
//! winget runs a program's own installer and never says where the program went, so there
//! is no file to start. Nearly every installer puts a shortcut in the Start menu, which
//! is what the person would press themselves.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The Start menu's shortcut to the program called `name`, which winget has as `key`
/// ("Mozilla.Firefox"), where there is one and no doubt which. Always none on other systems.
pub fn start_menu_entry(key: &str, name: &str) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    // A Library asks for each of its apps in turn: the folders are gone through once for
    // all of them. One that is not found may only just have come, and is looked for anew.
    static LISTED: Mutex<Option<(Instant, Vec<PathBuf>)>> = Mutex::new(None);
    let mut listed = LISTED.lock().unwrap_or_else(|broken| broken.into_inner());
    if let Some((when, entries)) = &*listed {
        let age = when.elapsed();
        let found = entry_of(entries, key, name, takes_off).filter(|entry| entry.is_file());
        if (found.is_some() && age < Duration::from_secs(5)) || age < Duration::from_millis(50) {
            return found;
        }
    }
    let folders = ["APPDATA", "PROGRAMDATA"]; // (not shown)
    let menu = Path::new("Microsoft").join("Windows").join("Start Menu").join("Programs"); // (not shown)
    let mut entries = Vec::new();
    for folder in folders.iter().filter_map(std::env::var_os) {
        shortcuts_in(&PathBuf::from(folder).join(&menu), 3, &mut entries);
    }
    let found = entry_of(&entries, key, name, takes_off);
    *listed = Some((Instant::now(), entries));
    found
}

/// Every shortcut in a folder and those inside it, `deep` folders down.
fn shortcuts_in(folder: &Path, deep: usize, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        // (What starts with Windows is not what starts the program.)
        if path.file_name().is_some_and(|name| name == "Startup") {
            continue;
        }
        // (Told by the listing itself: asking each file anew takes seconds on a busy disk.)
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if deep > 0 {
                shortcuts_in(&path, deep - 1, into);
            }
        } else if path.extension().is_some_and(|end| end.eq_ignore_ascii_case("lnk")) {
            into.push(path);
        }
    }
}

/// Does this shortcut take a program off, whatever language its name is in? The shortcut
/// holds the path it starts, as plain letters or two bytes each. One that cannot be read
/// is not trusted to be anything else. [Known by the names the common installers give what
/// takes a program off (Inno Setup, NSIS, Windows Installer, Qt's, Wise, InstallShield): one
/// with a name of its own is not seen.]
fn takes_off(shortcut: &Path) -> bool {
    /// More than any shortcut holds.
    const AT_MOST: u64 = 64 * 1024;
    let mut held = Vec::new();
    let read = std::fs::File::open(shortcut).and_then(|file| file.take(AT_MOST).read_to_end(&mut held));
    held.retain(|byte| *byte != 0);
    let held = held.to_ascii_lowercase();
    // (Of the shortcut's paths, a file's own name: a folder may be called anything.)
    let program = |part: &[u8]| {
        let end = part.windows(4).position(|at| at == b".exe");
        end.is_some_and(|end| {
            let name = &part[..end];
            [&b"unins"[..], b"msiexec", b"maintenancetool", b"unwise"] // (not shown)
                .iter()
                .any(|word| name.windows(word.len()).any(|at| at == *word))
        })
    };
    read.is_err() || held.split(|byte| *byte == b'\\').any(program) || held.windows(11).any(|at| at == b"-removeonly")
    // (not shown)
}

/// Of those shortcuts, the one that starts the program called `name`: called just that,
/// or that without its maker ("Firefox" for Mozilla Firefox), or with its version
/// ("Audacity 4.0"), or else the only one that begins with it in a folder of that name
/// ("7-Zip File Manager"; "Docker Desktop" is no part of Docker). None where two could be
/// meant: opening another program would be worse than offering nothing. What `takes_off`
/// says takes a program off is none of them, unless that is what the program is for.
fn entry_of(entries: &[PathBuf], key: &str, name: &str, takes_off: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let words = |text: &str| -> Vec<String> {
        let text = text.to_lowercase();
        text.split(|c: char| c.is_whitespace() || "-_()[],:–".contains(c))
            .map(str::to_string)
            .filter(|w| !w.is_empty())
            .collect()
    };
    /// Beside a program, and not it.
    const BESIDE: &[&str] = &[
        "uninstall",
        "remove",
        "help",
        "readme",
        "manual",
        "documentation",
        "license",
        "website",
        "release",
        "reset",
        "safe",
        "skinned",
        "private",
        "settings",
        "update",
        "updater",
        "repair",
    ]; // (not shown)
    let name = words(name);
    if name.is_empty() {
        return None;
    }
    let called: Vec<(Vec<String>, &PathBuf)> = entries
        .iter()
        .filter_map(|path| Some((words(path.file_stem()?.to_str()?), path)))
        .filter(|(called, _)| {
            !called.is_empty() && !called.iter().any(|word| BESIDE.contains(&word.as_str()) && !name.contains(word))
        })
        .collect();
    let for_that = name.iter().any(|word| word.contains("uninst")); // (not shown)
    let starts_it = |path: &Path| for_that || !takes_off(path);
    let maker = words(key.split('.').next().unwrap_or_default());
    let short = name.strip_prefix(maker.as_slice()).filter(|rest| !maker.is_empty() && !rest.is_empty());
    for wanted in [Some(name.as_slice()), short].into_iter().flatten() {
        if let Some((_, path)) = called.iter().find(|(called, path)| called == wanted && starts_it(path)) {
            return Some(path.to_path_buf());
        }
    }
    // ("4.0", "v2", "64-bit", and not the "3D" of another program.)
    let version = |word: &String| {
        let digits = word.trim_start_matches('v');
        matches!(word.as_str(), "x64" | "x86" | "bit" | "64bit" | "32bit") // (not shown)
            || (digits.starts_with(|c: char| c.is_ascii_digit())
                && digits.chars().all(|c| c.is_ascii_digit() || c == '.'))
    };
    let in_its_folder = |path: &Path| {
        let folder = path.parent().and_then(|folder| folder.file_name()).and_then(|folder| folder.to_str());
        folder.is_some_and(|folder| words(folder) == name)
    };
    let mut fitting = called.iter().filter(|(called, path)| {
        called.strip_prefix(name.as_slice()).is_some_and(|rest| rest.iter().all(version) || in_its_folder(path))
            && starts_it(path)
    });
    let first = fitting.next()?;
    // (The same program for this person and for everyone is one program.)
    fitting.all(|(called, _)| *called == first.0).then(|| first.1.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_programs_own_shortcut_is_found_and_never_another_programs() {
        let menu: Vec<PathBuf> = [
            "Firefox.lnk",
            "Firefox Private Browsing.lnk",
            "Google Chrome.lnk",
            "7-Zip/7-Zip File Manager.lnk",
            "7-Zip/7-Zip Help.lnk",
            "VideoLAN/VLC media player.lnk",
            "VideoLAN/VLC media player - reset preferences and cache files.lnk",
            "VideoLAN/VLC media player skinned.lnk",
            "VideoLAN/Uninstall VLC media player.lnk",
            "Notepad++.lnk",
            "Harbor/Harbor Writer.lnk",
            "Harbor/Harbor Draw.lnk",
            "Docker Desktop.lnk",
            "Visual Studio Code/Visual Studio Code.lnk",
            "Audacity 4.0/Audacity 4.0.lnk",
            "Lumen/Lumen (Uninstall).lnk",
            "Tidewave Update.lnk",
            "Paint 3D.lnk",
            "Couchplay/Couchplay Editor.lnk",
            "Couchplay/Couchplay entfernen.lnk",
            "Wren (64-bit).lnk",
            "Barley.lnk",
            "Mine/Barley.lnk",
        ]
        .map(PathBuf::from)
        .to_vec();
        // (Told apart by what they start, whatever they are called.)
        let off = |path: &Path| path.to_str().unwrap().contains("entfernen");
        let by = |key: &str, name: &str| entry_of(&menu, key, name, off).map(|path| path.display().to_string());
        let found = |name: &str| by("Somebody.Something", name);
        assert_eq!(by("Mozilla.Firefox", "Mozilla Firefox").as_deref(), Some("Firefox.lnk"));
        assert_eq!(found("Google Chrome").as_deref(), Some("Google Chrome.lnk"));
        assert_eq!(found("7-Zip").as_deref(), Some("7-Zip/7-Zip File Manager.lnk"));
        assert_eq!(found("VLC media player").as_deref(), Some("VideoLAN/VLC media player.lnk"));
        assert_eq!(found("Notepad++").as_deref(), Some("Notepad++.lnk"));
        assert_eq!(found("Harbor Draw").as_deref(), Some("Harbor/Harbor Draw.lnk"));
        assert_eq!(found("Audacity").as_deref(), Some("Audacity 4.0/Audacity 4.0.lnk"));
        assert_eq!(found("Tidewave Update").as_deref(), Some("Tidewave Update.lnk"), "its own name");
        assert_eq!(found("Barley").as_deref(), Some("Barley.lnk"), "for this person and for everyone");
        assert_eq!(found("Couchplay").as_deref(), Some("Couchplay/Couchplay Editor.lnk"));
        assert_eq!(found("Wren").as_deref(), Some("Wren (64-bit).lnk"));
        assert_eq!(found("Other Firefox"), None, "not by its last word alone");
        for none in [
            "Harbor",
            "Notepad",
            "Kestrel",
            "",
            "Chrome Remote Desktop",
            "Docker",
            "Visual Studio",
            "Lumen",
            "Tidewave",
            "Paint",
        ] {
            assert_eq!(found(none), None, "{none}");
        }
    }

    #[test]
    fn a_shortcut_that_takes_a_program_off_is_known_by_what_it_starts() {
        let folder = std::env::temp_dir().join(format!("crumpet-takes-off-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shortcut = |starts: &str, wide: bool| {
            let path = folder.join("Harbor entfernen.lnk");
            let held: Vec<u8> = match wide {
                true => starts.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                false => starts.into(),
            };
            std::fs::write(&path, held).unwrap();
            takes_off(&path)
        };
        for wide in [true, false] {
            assert!(shortcut(r"C:\Program Files\Harbor\unins000.exe", wide));
            assert!(shortcut(r"C:\Windows\System32\MsiExec.exe", wide));
            assert!(shortcut(r"C:\Program Files\Harbor\maintenancetool.exe", wide));
            assert!(!shortcut(r"C:\Program Files\Harbor\harbor.exe", wide));
            assert!(!shortcut(r"C:\Program Files\Uninstall helpers\harbor.exe", wide), "a folder");
        }
        assert!(takes_off(&folder.join("nothing there.lnk")), "one that cannot be read");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The whole of it, on Windows itself, with a Start menu of its own.
    #[cfg(windows)]
    #[test]
    fn a_program_in_the_start_menu_is_found_by_its_id_and_name() {
        // (One test alone asks this, so nobody else reads the variable meanwhile.)
        let own = std::env::temp_dir().join(format!("crumpet-menu-{}", std::process::id()));
        let menu = own.join("Microsoft/Windows/Start Menu/Programs");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::write(menu.join("Crumpet Trial Harbor.lnk"), "harbor.exe").unwrap();
        let before = std::env::var_os("APPDATA");
        std::env::set_var("APPDATA", &own);
        let found = start_menu_entry("Crumpet.Harbor", "Crumpet Trial Harbor");
        match before {
            Some(before) => std::env::set_var("APPDATA", before),
            None => std::env::remove_var("APPDATA"),
        }
        assert_eq!(found, Some(menu.join("Crumpet Trial Harbor.lnk")));
        let _ = std::fs::remove_dir_all(&own);
    }

    #[test]
    fn shortcuts_are_gathered_from_the_folders_inside_too() {
        let folder = std::env::temp_dir().join(format!("crumpet-start-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for file in ["Kestrel.lnk", "Lumen/Lumen.LNK", "Lumen/read me.txt", "Startup/Harbor.lnk"] {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let mut found = Vec::new();
        shortcuts_in(&folder, 3, &mut found);
        found.sort();
        assert_eq!(found, ["Kestrel.lnk", "Lumen/Lumen.LNK"].map(|file| folder.join(file)));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
