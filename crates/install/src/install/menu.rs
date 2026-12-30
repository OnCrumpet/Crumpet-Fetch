//! Entries in the app menu and icons on the desktop: for an AppImage, for a web app,
//! and for the store itself.

use super::appimage::unpacked_folder;
use super::browser::web_opener;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Where an app's icon on the desktop is kept.
pub(super) fn desktop_icon_path(dirs: &Dirs, id: &str) -> Option<PathBuf> {
    let name = menu_entry_path(dirs, id).file_name()?.to_os_string();
    Some(dirs.desktop.as_ref()?.join(name))
}

/// Put a copy of an app's menu entry on the desktop, where the desktop shows it as
/// an icon to start the app from. Desktops only start such a file when it may be run,
/// and GNOME's when it has also been marked as trusted.
pub(super) fn put_on_desktop(dirs: &Dirs, id: &str, entry: &Path) {
    let Some(icon) = desktop_icon_path(dirs, id) else { return };
    if std::fs::copy(entry, &icon).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&icon, std::fs::Permissions::from_mode(0o755));
        if let Some(gio) = dirs.programs.iter().map(|dir| dir.join("gio")).find(|p| p.is_file()) {
            let _ = std::process::Command::new(gio)
                .args(["set"])
                .arg(&icon)
                .args(["metadata::trusted", "true"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

/// Where an app's entry in the app menu is: named after its id. Two ids can come out as
/// one name (`foo-bar/baz` and `foo/bar-baz`): the entry that is there is then the
/// other's, and this one has a name with the sum of its id in it. Entries that are there
/// already keep their names.
pub fn menu_entry_path(dirs: &Dirs, id: &str) -> PathBuf {
    let plain = dirs.menu.join(format!("crumpet-{}.desktop", slug_of(id)));
    let sum: String = Sha256::digest(id.to_ascii_lowercase()).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let own = dirs.menu.join(format!("crumpet-{}-{sum}.desktop", slug_of(id)));
    match own.is_file() || of_another(&plain, id) {
        true => own,
        false => plain,
    }
}

/// Is this a menu entry the store wrote for another app than `id`?
fn of_another(path: &Path, id: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else { return false };
    let whose =
        text.lines().find_map(|line| line.strip_prefix("X-Crumpet-App=").or_else(|| line.strip_prefix("X-Bilby-App=")));
    whose.is_some_and(|whose| !crumpet_fetch::model::same_app(whose, id))
}

/// The name an app's own files beside the entry have (its picture): the entry's.
fn name_of_entry(dirs: &Dirs, id: &str) -> String {
    let entry = menu_entry_path(dirs, id);
    let stem = entry.file_stem().unwrap_or_default().to_string_lossy();
    stem.strip_prefix("crumpet-").unwrap_or(&stem).to_string()
}

/// Where Bilby put it, before it became Crumpet Store: an entry it made is still
/// found there, and replaced or removed with the app.
fn bilbys_menu_entry_path(dirs: &Dirs, id: &str) -> PathBuf {
    dirs.menu.join(format!("bilby-{}.desktop", slug_of(id)))
}

fn slug_of(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}

/// Whether a menu entry is one the store wrote (under either of its names).
fn ours(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.contains("X-Crumpet-App=") || text.contains("X-Bilby-App="))
}

/// Whether an AppImage says of itself that it runs in a terminal (a text editor, a
/// command): its own entry, at its root, has `Terminal=true`. Without that the menu
/// would start it with nowhere to show itself, and nothing would seem to happen.
fn wants_terminal(dirs: &Dirs, id: &str, appimage: &Path) -> bool {
    let says = |folder: &Path| {
        std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path()).any(|file| {
            file.extension().is_some_and(|e| e == "desktop")
                && std::fs::read_to_string(&file)
                    .is_ok_and(|text| text.lines().any(|line| line.trim().eq_ignore_ascii_case("Terminal=true")))
        })
    };
    if !cfg!(target_os = "linux") {
        return false;
    }
    if let Some(folder) = unpacked_folder(appimage) {
        return says(&folder);
    }
    // Only a file that is an AppImage by its own first bytes is asked: anything else
    // that starts a program (a game's script, a Windows program's) would simply run.
    let mut start = [0u8; 11];
    let is_appimage = std::fs::File::open(appimage)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start))
        .is_ok_and(|()| start.starts_with(b"\x7fELF") && &start[8..11] == b"AI\x02");
    if !is_appimage
        || crate::winrun::folder_of(dirs, appimage).is_some()
        || super::gog::folder_of(dirs, appimage).is_some()
        || super::itch::folder_of(dirs, appimage).is_some()
        || super::unpacked::folder_of(dirs, appimage).is_some()
    {
        return false;
    }
    let work = dirs.cache.join(format!("entry-of-{}", slug_of(id)));
    let _ = std::fs::remove_dir_all(&work);
    if std::fs::create_dir_all(&work).is_err() {
        return false;
    }
    // (Asked of the file itself, as its icon is: see `appimage_icon`.)
    let _ = std::process::Command::new(appimage)
        .arg("--appimage-extract")
        .arg("*.desktop")
        .current_dir(&work)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let said = says(&work.join("squashfs-root"));
    let _ = std::fs::remove_dir_all(&work);
    said
}

/// Put an AppImage the store placed into the desktop's app menu, so it starts like any
/// other installed app. One entry per app: a new version replaces the entry.
///
/// The format is the freedesktop.org Desktop Entry Specification; values are escaped as
/// it requires, because names and paths come from release authors.
pub fn add_menu_entry(dirs: &Dirs, id: &str, name: &str, appimage: &Path) -> Result<PathBuf> {
    let brought = super::unpacked::menu_of(dirs, appimage);
    let categories = brought.as_ref().map(|menu| menu.categories.as_str()).filter(|said| !said.is_empty());
    let path = write_menu_entry(dirs, id, name, appimage, &[], categories.unwrap_or("Utility;"))?;
    // An unpacked program says what its window is called, and may have no picture of its
    // own: the one the store shows for it, then.
    if let Some(menu) = &brought {
        if let (false, Ok(entry)) = (menu.window.is_empty(), std::fs::read_to_string(&path)) {
            let _ = std::fs::write(&path, format!("{entry}StartupWMClass={}\n", menu.window.replace('\\', "\\\\")));
        }
        if super::unpacked::icon_of(dirs, appimage).is_none() {
            give_entry_its_picture(dirs, id, &path);
        }
    }
    // The app's own picture, so the entry is not a blank tile. Without one the entry
    // still works.
    if let Some(icon) = appimage_icon(dirs, id, appimage) {
        if let Ok(entry) = std::fs::read_to_string(&path) {
            let line = format!("Icon={}\n", icon.display().to_string().replace('\\', "\\\\"));
            let _ = std::fs::write(&path, entry.replacen("Terminal=false\n", &format!("{line}Terminal=false\n"), 1));
        }
    }
    if wants_terminal(dirs, id, appimage) {
        if let Ok(entry) = std::fs::read_to_string(&path) {
            let _ = std::fs::write(&path, entry.replacen("Terminal=false\n", "Terminal=true\n", 1));
        }
    }
    Ok(path)
}

/// Take an AppImage's own icon out of it and keep it beside the app. An AppImage
/// carries its icon at its root as `.DirIcon`; asking the file to extract that does
/// not start the app inside it. Anything unexpected means no icon, never an error.
pub(super) fn appimage_icon(dirs: &Dirs, id: &str, appimage: &Path) -> Option<PathBuf> {
    // What starts a Windows program is a script, not an AppImage: asking it for its
    // icon would start the program.
    // (So is what starts an Android app.)
    if crate::winrun::folder_of(dirs, appimage).is_some() || crate::teacake::folder_of(dirs, appimage).is_some() {
        return None;
    }
    // Nor is what starts a program unpacked from an archive: its picture is among its files.
    if super::unpacked::folder_of(dirs, appimage).is_some() {
        let icon = super::unpacked::icon_of(dirs, appimage)?;
        let ending = icon.extension()?.to_string_lossy().to_ascii_lowercase();
        let kept = dirs.applications.join(".icons");
        std::fs::create_dir_all(&kept).ok()?;
        let to = kept.join(format!("{}.{ending}", name_of_entry(dirs, id)));
        std::fs::copy(&icon, &to).ok()?;
        return Some(to);
    }
    // Nor is what starts a game unpacked from one of GOG's installers: asked for its
    // icon, it starts the game, and the install waits for the game to be closed.
    // [It did, with the first real game that could start.] Its picture lies in its
    // folder, where every such game has one.
    if let Some(folder) = super::gog::folder_of(dirs, appimage) {
        let icon = std::fs::canonicalize(folder.join("support").join("icon.png")).ok()?;
        let whole = std::fs::canonicalize(&folder).ok()?;
        if !icon.starts_with(&whole) || !icon.is_file() {
            return None;
        }
        let slug = name_of_entry(dirs, id);
        let kept = dirs.applications.join(".icons");
        std::fs::create_dir_all(&kept).ok()?;
        let to = kept.join(format!("{slug}.png"));
        std::fs::copy(&icon, &to).ok()?;
        return Some(to);
    }
    // Nor is what starts a game from itch.io, which names no picture of its own.
    if super::itch::folder_of(dirs, appimage).is_some() {
        return None;
    }
    use std::process::{Command, Stdio};
    if !cfg!(target_os = "linux") {
        return None;
    }
    // An app that was unpacked has its icon lying in its folder.
    if let Some(folder) = unpacked_folder(appimage) {
        let icon = std::fs::canonicalize(folder.join(".DirIcon"))
            .ok()
            .filter(|icon| icon.starts_with(&folder) && icon.is_file())?;
        let svg = std::fs::read(&icon).is_ok_and(|bytes| !bytes.starts_with(b"\x89PNG"));
        let slug = name_of_entry(dirs, id);
        let kept = dirs.applications.join(".icons");
        std::fs::create_dir_all(&kept).ok()?;
        let to = kept.join(format!("{slug}.{}", if svg { "svg" } else { "png" }));
        std::fs::copy(&icon, &to).ok()?;
        return Some(to);
    }
    let slug = name_of_entry(dirs, id);
    let work = dirs.cache.join(format!("icon-of-{slug}"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).ok()?;
    // The file is asked to write its own icon out, which runs the small program at
    // its front: an AppImage is run a first time here, at install, not only when the
    // person opens it. It was chosen and its source's warning accepted by then; it
    // is not shut in. [Reading the icon out of the file without running it was not
    // built.]
    let extract = |what: &str| -> bool {
        Command::new(appimage)
            .arg("--appimage-extract")
            .arg(what)
            .current_dir(&work)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let root = work.join("squashfs-root");
    let mut found = None;
    if extract(".DirIcon") {
        let mut at = root.join(".DirIcon");
        // Usually a link to the real picture, sometimes through a second link.
        for _ in 0..3 {
            let Ok(target) = std::fs::read_link(&at) else { break };
            let inside = target.to_string_lossy().trim_start_matches("./").to_string();
            if inside.starts_with('/') || inside.split('/').any(|part| part == "..") || !extract(&inside) {
                break;
            }
            at = root.join(&inside);
        }
        let is_picture = std::fs::read(&at).is_ok_and(|bytes| {
            bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml")
        });
        if at.is_file() && !at.is_symlink() && is_picture {
            found = Some(at);
        }
    }
    let kept = found.and_then(|from| {
        let svg = std::fs::read(&from).is_ok_and(|bytes| !bytes.starts_with(b"\x89PNG"));
        let folder = dirs.applications.join(".icons");
        std::fs::create_dir_all(&folder).ok()?;
        let to = folder.join(format!("{slug}.{}", if svg { "svg" } else { "png" }));
        std::fs::copy(&from, &to).ok()?;
        Some(to)
    });
    let _ = std::fs::remove_dir_all(&work);
    kept
}

/// An app-menu entry that starts `program` with `args`.
pub(super) fn write_menu_entry(
    dirs: &Dirs,
    id: &str,
    name: &str,
    appimage: &Path,
    args: &[String],
    categories: &str,
) -> Result<PathBuf> {
    // In a string value, a newline would start a new key.
    let value =
        |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect::<String>().replace('\\', "\\\\") };
    // Exec: quote the path; inside quotes `"`, `` ` ``, `$` and `\` take a backslash,
    // and the whole value is then escaped once more as a string (hence four).
    let mut exec = String::from("\"");
    for c in appimage.display().to_string().chars().filter(|c| !c.is_control()) {
        match c {
            '"' | '`' | '$' => exec.push_str(&format!("\\\\{c}")),
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            c => exec.push(c),
        }
    }
    exec.push('"');
    for arg in args {
        // Arguments here are addresses the store built; quoted the same way regardless.
        exec.push_str(" \"");
        for c in arg.chars().filter(|c| !c.is_control()) {
            match c {
                '"' | '`' | '$' => exec.push_str(&format!("\\\\{c}")),
                '\\' => exec.push_str("\\\\\\\\"),
                '%' => exec.push_str("%%"),
                c => exec.push(c),
            }
        }
        exec.push('"');
    }
    let name = value(name);
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={exec}{}\nTerminal=false\nCategories={categories}\nX-Crumpet-App={}\n",
        if name.is_empty() { "App".to_string() } else { name },
        // A program takes files to open; a website launcher takes nothing.
        if args.is_empty() { " %U" } else { "" },
        value(id),
    );
    std::fs::create_dir_all(&dirs.menu)?;
    let path = menu_entry_path(dirs, id);
    std::fs::write(&path, entry)?;
    // One entry per app: the one Bilby wrote for it makes way.
    let old = bilbys_menu_entry_path(dirs, id);
    if ours(&old) && !of_another(&old, id) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// Crumpet Browser's id on the desktop: what its window is called, whichever site it
/// shows.
use super::browser::{find_tv_browser, TvBrowser};

const BROWSER_WINDOW: &str = "io.github.oncrumpet.browser"; // (not shown)

/// A website in a TV's list of apps: an entry that opens it in Crumpet Browser. It
/// says whose window will come up, so the launcher that started it knows when it has.
pub(super) fn tv_web_entry(dirs: &Dirs, id: &str, name: &str, url: &str, browser: &TvBrowser) -> Result<PathBuf> {
    let args = browser.args(&[format!("--url={url}")]);
    let path = write_menu_entry(dirs, id, name, &browser.program, &args, "Network;")?;
    if let Ok(entry) = std::fs::read_to_string(&path) {
        let _ = std::fs::write(&path, format!("{entry}StartupWMClass={BROWSER_WINDOW}\n"));
    }
    // The site's own picture, not Crumpet Browser's, in the TV's list of apps.
    give_entry_its_picture(dirs, id, &path);
    Ok(path)
}

/// One quoted piece of an entry's `Exec`, as it was before `write_menu_entry` quoted
/// it, and what follows it on the line.
fn unquoted(rest: &str) -> Option<(String, &str)> {
    let rest = rest.trim_start().strip_prefix('"')?;
    let (mut out, mut chars) = (String::new(), rest.char_indices());
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, &rest[at + 1..])),
            // Escaped twice over when written: `\\\\` is one backslash, `\\x` is x.
            '\\' => {
                let mut next = chars.next()?.1;
                if next == '\\' {
                    next = chars.next()?.1;
                    if next == '\\' {
                        chars.next()?;
                    }
                }
                out.push(next);
            }
            '%' => {
                chars.next();
                out.push('%');
            }
            c => out.push(c),
        }
    }
    None
}

/// Websites in a TV's list of apps start Crumpet Browser by where its file was when
/// each was added. The file's name has its version in it and it was called Longboard
/// once, so an update leaves every such entry starting a file that is gone: the
/// launcher then waits for a window that never comes. Each entry the store wrote that
/// no longer starts the Crumpet Browser on this device is written again for the one
/// that is. Says how many were. [The entries a real Longboard-era install left were
/// not at hand: made up from what that version wrote.]
pub fn mend_tv_web_entries(dirs: &Dirs) -> usize {
    let Some(browser) = find_tv_browser(dirs) else { return 0 };
    let mut mended = 0;
    for path in std::fs::read_dir(&dirs.menu).into_iter().flatten().flatten().map(|file| file.path()) {
        let file = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let ours = ["crumpet-web-", "bilby-web-", "crumpet-xcloud-"]; // (not shown)
        if !ours.iter().any(|start| file.starts_with(start)) || !file.ends_with(".desktop") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let key = |name: &str| text.lines().find_map(|line| line.strip_prefix(name));
        let Some(id) = key("X-Crumpet-App=")
            .or(key("X-Bilby-App="))
            .filter(|id| ["web:", "xcloud:"].iter().any(|kind| id.starts_with(kind)))
        else {
            continue;
        };
        let Some((program, mut rest)) = key("Exec=").and_then(unquoted) else { continue };
        let mut url = None;
        while let Some((piece, after)) = unquoted(rest) {
            url = url.or(piece.strip_prefix("--url=").map(str::to_string));
            rest = after;
        }
        // Only those that open in Crumpet Browser: one in the person's own browser
        // has no such address, and is theirs to start as it does.
        let Some(url) = url.filter(|url| url.starts_with("https://")) else { continue };
        let named_right = file.starts_with("crumpet-") && text.contains(&format!("StartupWMClass={BROWSER_WINDOW}"));
        if Path::new(&program) == browser.program && named_right {
            continue;
        }
        let name = key("Name=").unwrap_or("App").to_string();
        if tv_web_entry(dirs, id, &name, &url, &browser).is_ok() {
            mended += 1;
        }
    }
    mended
}

/// Put a website among the device's apps as a shortcut that opens it in the person's
/// own browser: a menu entry on Linux, an Internet shortcut in the Start menu on
/// Windows, a web-location file in Applications on macOS. The site's own icon is used
/// where the store already has it. [Run for real on Linux. The Windows and macOS
/// forms are written from their file formats and have not been tried there.]
pub fn write_web_shortcut(dirs: &Dirs, id: &str, name: &str, url: &str) -> Result<PathBuf> {
    if !(url.starts_with("https://") && url.len() < 500 && url.chars().all(|c| c.is_ascii_graphic())) {
        return Err(Error::Unsupported("That is not an address this can open.".into()));
    }
    let label: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let label = if label.trim().is_empty() { "Web app".to_string() } else { label.trim().to_string() };
    if cfg!(target_os = "windows") {
        let programs = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| Error::Unsupported("The Start menu could not be found.".into()))?
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        std::fs::create_dir_all(&programs)?;
        let path = programs.join(format!("{label}.url"));
        std::fs::write(&path, format!("[InternetShortcut]\r\nURL={url}\r\n"))?;
        return Ok(path);
    }
    if cfg!(target_os = "macos") {
        std::fs::create_dir_all(&dirs.applications)?;
        let path = dirs.applications.join(format!("{label}.webloc"));
        let escaped = url.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>URL</key>\n\t<string>{escaped}</string>\n</dict>\n</plist>\n"
        );
        std::fs::write(&path, plist)?;
        return Ok(path);
    }
    // Linux and the like: in the browser chosen for web apps, else the system's own
    // (see `web_opener`). One that can give the site a window of its own does, and the
    // entry says what that window is called, so it wears the site's icon.
    if let Some(browser) = web_opener(dirs) {
        let path = write_menu_entry(dirs, id, &label, &browser.program, &browser.args(url), "Network;")?;
        if let Some(class) = browser.window_class(url) {
            if let Ok(entry) = std::fs::read_to_string(&path) {
                let _ = std::fs::write(&path, format!("{entry}StartupWMClass={class}\n"));
            }
        }
        give_entry_its_picture(dirs, id, &path);
        put_on_desktop(dirs, id, &path);
        return Ok(path);
    }
    // Without one: the desktop's own opener, started on the address.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let opener = link_opener(&path).unwrap_or_else(|| PathBuf::from("/usr/bin/xdg-open"));
    let path = write_menu_entry(dirs, id, &label, &opener, &[url.to_string()], "Network;")?;
    give_entry_its_picture(dirs, id, &path);
    put_on_desktop(dirs, id, &path);
    Ok(path)
}

/// The program that hands a link to whatever opens it here: the desktop's own, or the
/// one Ubuntu Touch has instead, which knows links and no files.
pub(super) fn link_opener(path: &std::ffi::OsStr) -> Option<PathBuf> {
    let named = |name: &str| std::env::split_paths(path).map(|dir| dir.join(name)).find(|p| p.is_file());
    named("xdg-open").or_else(|| named(LOMIRI_OPENER))
}

pub(super) const LOMIRI_OPENER: &str = "lomiri-url-dispatcher"; // (not shown)

/// Give a menu entry the picture the store shows for the app (a website's own icon),
/// when one has been fetched. Without this the entry gets the picture of the program
/// that opens it, or none: every website on a TV would look like the browser.
pub(super) fn give_entry_its_picture(dirs: &Dirs, id: &str, entry: &Path) {
    let key = crumpet_fetch::model::AppId::parse(id).map(|id| crumpet_fetch::icons::app_key(&id)).unwrap_or_default();
    let Some(Some(icon)) = crumpet_fetch::icons::cached(&dirs.cache.join("icons"), &key) else { return };
    // Kept beside the apps, so clearing the cache does not blank the entry.
    let folder = dirs.applications.join(".icons");
    let kept = folder.join(icon.file_name().unwrap_or_default());
    if std::fs::create_dir_all(&folder).is_err() || std::fs::copy(&icon, &kept).is_err() {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(entry) {
        let line = format!("Icon={}\n", kept.display().to_string().replace('\\', "\\\\"));
        let _ = std::fs::write(entry, text.replacen("Terminal=false\n", &format!("{line}Terminal=false\n"), 1));
    }
}

/// Where the store's own app-menu entry goes.
pub fn self_entry_path(dirs: &Dirs) -> PathBuf {
    dirs.menu.join(format!("{SELF_ID}.desktop"))
}

/// The store's own id on the desktop: its menu entry, its icon, its windows.
pub const SELF_ID: &str = "io.github.oncrumpet.market"; // (not shown)

/// Its id up to 0.9, as Crumpet Store: its entry and icons are taken away once there
/// is Crumpet Market's.
pub const SELF_ID_AS_STORE: &str = "io.github.oncrumpet.store"; // (not shown)

/// Bilby's own entry, from before it became Crumpet Store: taken away, once there is
/// Crumpet Market's.
fn bilbys_entry(dirs: &Dirs) {
    let old = dirs.menu.join("bilby.desktop");
    if std::fs::read_to_string(&old).is_ok_and(|text| text.contains("X-Bilby-Self=true")) {
        let _ = std::fs::remove_file(old);
    }
    // And Crumpet Store's, from before it became Crumpet Market (0.9): its entry, and
    // its pictures beside the menu folder.
    let store = dirs.menu.join(format!("{SELF_ID_AS_STORE}.desktop"));
    if std::fs::read_to_string(&store).is_ok_and(|text| text.contains("X-Crumpet-Self=true")) {
        let _ = std::fs::remove_file(store);
        let icons = dirs.menu.parent().unwrap_or(&dirs.menu).join("icons").join("hicolor").join("512x512").join("apps");
        for old in std::fs::read_dir(&icons).into_iter().flatten().flatten().map(|file| file.path()) {
            let name = old.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if name == format!("{SELF_ID_AS_STORE}.png") || name.starts_with(&format!("{SELF_ID_AS_STORE}-")) {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    // And the entry an app gets, written for the store when `crumpet-fetch` updated
    // it as it would any app (up to 0.8.1), or when Crumpet Store (0.9) updated itself
    // after its repository was renamed and took the answer for another app: a second
    // Crumpet Market in the list.
    use crumpet_fetch::model::{ITSELF, ITSELF_AS_BILBY, ITSELF_AS_MARKET};
    for id in [ITSELF, ITSELF_AS_BILBY, ITSELF_AS_MARKET] {
        remove_menu_entry(dirs, id);
    }
}

/// The store's own entry starts `program` from now on: for whoever put a newer copy
/// of the store on the device and is not the store (the `crumpet-fetch` command),
/// so has no picture to write an entry with. Nothing happens where the store has
/// not written its entry yet: it does at its next start.
pub fn repoint_self(dirs: &Dirs, program: &Path) -> bool {
    let path = self_entry_path(dirs);
    let Ok(text) = std::fs::read_to_string(&path) else { return false };
    if !text.contains("X-Crumpet-Self=true") {
        return false;
    }
    let mut exec = String::from("\"");
    for c in program.display().to_string().chars().filter(|c| !c.is_control()) {
        match c {
            '"' | '`' | '$' => exec.push_str(&format!("\\\\{c}")),
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            c => exec.push(c),
        }
    }
    exec.push_str("\" %u");
    let lines: Vec<String> = text
        .lines()
        .map(|line| if line.starts_with("Exec=") { format!("Exec={exec}") } else { line.to_string() })
        .collect();
    bilbys_entry(dirs);
    std::fs::write(&path, lines.join("\n") + "\n").is_ok()
}

/// What the store offers to open, beside whatever program the person already has
/// for it: torrent files and magnet links, each of which gets its page. It is
/// offered, in "Open with", and never made the one that opens them unasked.
pub const OPENS: &str = "application/x-bittorrent;x-scheme-handler/magnet;application/vnd.flatpak.ref;x-scheme-handler/appstream;x-scheme-handler/flatpak+https;"; // (not shown)

/// Put the store itself in the app menu, so a downloaded AppImage shows up among the
/// system's apps (and on a TV launcher such as Plasma Bigscreen) after its first run.
/// `program` is the file to start and `icon` its picture as a PNG. Safe to call on every
/// start: nothing is written unless something changed, such as the file having moved.
/// Returns whether anything was written.
pub fn register_self(dirs: &Dirs, program: &Path, icon: &[u8]) -> Result<bool> {
    let quoted = |text: &str| -> String {
        let mut out = String::from("\"");
        for c in text.chars().filter(|c| !c.is_control()) {
            match c {
                '"' | '`' | '$' => out.push_str(&format!("\\\\{c}")),
                '\\' => out.push_str("\\\\\\\\"),
                '%' => out.push_str("%%"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    };
    // Beside the menu folder, where desktops look for icons; named in full in the entry
    // so no icon cache has to notice it first.
    let icons = dirs.menu.parent().unwrap_or(&dirs.menu).join("icons").join("hicolor").join("512x512").join("apps");
    // The file is named after the picture in it. A launcher remembers a picture by its
    // file's name, so a new logo written over the old file kept showing the old logo
    // (seen on Plasma Bigscreen). A new name also changes the entry, which the desktop
    // does notice. [Not tried on a Bigscreen itself.]
    let mark: String = Sha256::digest(icon).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let icon_path = icons.join(format!("{SELF_ID}-{mark}.png"));
    // The plain name stays as well: notifications ask for the icon by the store's id.
    let named = icons.join(format!("{SELF_ID}.png"));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Crumpet Market\nGenericName=App Store\n\
         Comment=The app store for every app store\n\
         Exec={} %u\nIcon={}\nTerminal=false\nCategories=System;PackageManager;\n\
         Keywords=store;app store;appstore;market;shop;software center;apps;games;install;update;flathub;flatpak;steam;gog;github;appimage;\nMimeType={OPENS}\n\
         StartupWMClass={SELF_ID}\nStartupNotify=true\nX-Crumpet-Self=true\n",
        quoted(&program.display().to_string()),
        icon_path.display().to_string().chars().filter(|c| !c.is_control()).collect::<String>(),
    );
    let path = self_entry_path(dirs);
    bilbys_entry(dirs);
    let mut changed = false;
    for file in [&icon_path, &named] {
        if std::fs::read(file).ok().as_deref() != Some(icon) {
            std::fs::create_dir_all(&icons)?;
            std::fs::write(file, icon)?;
            changed = true;
        }
    }
    // Earlier logos are not left behind.
    for old in std::fs::read_dir(&icons).into_iter().flatten().flatten().map(|file| file.path()) {
        let name = old.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        // (Bilby's too, from before it became Crumpet Store: its two names, no other
        // file that happens to begin the same way.)
        let bilbys = name == "bilby.png"
            || name
                .strip_prefix("bilby-")
                .and_then(|rest| rest.strip_suffix(".png"))
                .is_some_and(|mark| !mark.is_empty() && mark.bytes().all(|b| b.is_ascii_hexdigit()));
        let ours = name.starts_with(&format!("{SELF_ID}-")) || bilbys;
        if ours && name.ends_with(".png") && old != icon_path && old != named {
            let _ = std::fs::remove_file(old);
        }
    }
    if std::fs::read_to_string(&path).ok().as_deref() != Some(entry.as_str()) {
        std::fs::create_dir_all(&dirs.menu)?;
        std::fs::write(&path, entry)?;
        changed = true;
        // Desktops read which programs open what from a list made of the entries,
        // not from the entries themselves: have it made again, where the tool that
        // does it is there. Without it Crumpet Market is only missing from "Open with".
        let _ = std::process::Command::new("update-desktop-database") // (not shown)
            .arg(&dirs.menu)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    Ok(changed)
}

/// Take the store's own entry out of the app menu again, if it wrote one.
pub fn unregister_self(dirs: &Dirs) {
    let path = self_entry_path(dirs);
    if std::fs::read_to_string(&path).is_ok_and(|text| text.contains("X-Crumpet-Self=true")) {
        let _ = std::fs::remove_file(path);
    }
    bilbys_entry(dirs);
}

/// Take an app's entry out of the app menu, if the store put one there.
pub fn remove_menu_entry(dirs: &Dirs, id: &str) {
    // (Named before the entry goes: which name it has is seen from the entry.)
    let on_desktop = desktop_icon_path(dirs, id);
    // Only files this store wrote: the name is ours, and so is the marker inside.
    for path in [menu_entry_path(dirs, id), bilbys_menu_entry_path(dirs, id)] {
        if ours(&path) && !of_another(&path, id) {
            let _ = std::fs::remove_file(path);
        }
    }
    // And its icon on the desktop, by the same test.
    if let Some(icon) = on_desktop.filter(|icon| ours(icon) && !of_another(icon, id)) {
        let _ = std::fs::remove_file(icon);
    }
}

/// An app's project was renamed, and its entry in the library follows it
/// (`Library::follow_rename`): so does the entry in the app menu, which is found by
/// the app's id. Where the new id has one already, the old one goes.
pub fn rename_menu_entry(dirs: &Dirs, from: &str, to: &str) {
    let (old, new) = (menu_entry_path(dirs, from), menu_entry_path(dirs, to));
    if old == new || !ours(&old) {
        return;
    }
    let on_desktop = desktop_icon_path(dirs, from).is_some_and(|icon| ours(&icon));
    if !new.exists() {
        let Ok(text) = std::fs::read_to_string(&old) else { return };
        let marker = |line: &str| match line.starts_with("X-Crumpet-App=") || line.starts_with("X-Bilby-App=") {
            true => format!("X-Crumpet-App={}", to.chars().filter(|c| !c.is_control()).collect::<String>()),
            false => line.to_string(),
        };
        let lines: Vec<String> = text.lines().map(marker).collect();
        if std::fs::write(&new, lines.join("\n") + "\n").is_err() {
            return;
        }
        if on_desktop {
            put_on_desktop(dirs, to, &new);
        }
    }
    remove_menu_entry(dirs, from);
}

/// Take away the files the library says were left behind when two entries turned out
/// to be one app (`InstalledApp::left_behind`), and say which are dealt with, for the
/// library to forget. Only what the store placed, in its own Applications folder;
/// only once the file the entry now names is there and whole, so that the last copy
/// of an app is never the one taken; and never the program that is `running`, or a
/// file some other entry names. Those are looked at again another time.
pub fn clear_left_behind(
    dirs: &Dirs,
    library: &crumpet_fetch::library::Library,
    running: Option<&Path>,
) -> Vec<String> {
    // (Also where that entry has another path to the same file, and where Jan has its model
    // now: a model left behind may have the same folder's name there.)
    let named = |left: &Path| {
        let paths = library.library.iter().flat_map(|app| [app.path.as_deref(), Some(app.found_at.as_str())]);
        paths.flatten().map(Path::new).any(|path| {
            use crate::ai_models::{places, same_file};
            same_file(path, left) || places(dirs, path).iter().any(|place| same_file(place, left))
        })
    };
    let mut done = Vec::new();
    for app in library.library.iter().filter(|app| !app.left_behind.is_empty()) {
        let there = app.path.as_deref().is_some_and(|path| Path::new(path).is_file()) && app.file_is_whole();
        for left in &app.left_behind {
            let file = Path::new(left);
            // An AI model may be in more than one place, and is dealt with once it is in none.
            if crate::ai_models::is_model(file) {
                let mut places = crate::ai_models::places(dirs, file);
                places.retain(|place| !(there && !named(place) && super::remove_placed(dirs, place)));
                if places.is_empty() {
                    done.push(left.clone());
                }
                continue;
            }
            let not_ours = !file.exists() || !file.starts_with(&dirs.applications);
            // (A Windows program's own Windows holds what the person saved in it: it
            // goes only when they remove the app, see `remove_app`.)
            let spare = there && running != Some(file) && !named(file) && !crate::winrun::is_launcher(file);
            // (Nor is an Android app's, for the same reason.)
            let spare = spare && !crate::teacake::is_launcher(file) && !super::unpacked::is_launcher(file);
            if not_ours || (spare && super::remove_placed(dirs, file)) {
                done.push(left.clone());
            }
        }
    }
    done
}
