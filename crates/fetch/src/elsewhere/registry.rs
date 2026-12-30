//! What Windows' registry says under a key.
//!
//! `reg query` prints for people, in the code page of a console: a letter that is not in
//! that page comes out as `?`, and a game's folder is then not found. `reg export` writes a
//! file (in UTF-16, the same in every language of Windows), so that is asked for, read
//! and removed.
//!
//! `reg` ends the same way for a key that is not there and for one it may not read, or where
//! an administrator forbade it altogether, and says which only in the language of Windows.
//! So the key above is asked for the names of those in it: there it is listed or is not.
//!
//! \[The file's form is Microsoft's own ("Registration Entries (.reg) files"). What a
//! real Windows writes was not read here.\]

use std::path::{Path, PathBuf};

/// One key, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// In full: `HKEY_LOCAL_MACHINE\SOFTWARE\…`.
    pub key: String,
    values: Vec<(String, String)>,
}

impl Section {
    /// The text by this name, or "". A number is given as people write it.
    pub fn get(&self, name: &str) -> &str {
        self.values.iter().find(|(said, _)| said.eq_ignore_ascii_case(name)).map_or("", |(_, value)| value)
    }

    /// The last part of its key.
    pub fn name(&self) -> &str {
        self.key.rsplit('\\').next().unwrap_or("")
    }
}

/// The registry: Windows' own, or for a test (and where there is none) what was read of one.
#[derive(Debug, Clone)]
pub struct Registry(Kept);

#[derive(Debug, Clone)]
enum Kept {
    /// Windows' own, by its program `reg`.
    Windows {
        reg: PathBuf,
        scratch: PathBuf,
    },
    Read(Vec<Section>),
}

/// The registry could not be asked, or would not say. That is not the same as a key that is
/// not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl Registry {
    /// This device's. `scratch` is a folder of Crumpet's own, for the file that is written.
    pub fn here(scratch: &Path) -> Registry {
        match cfg!(windows) {
            true => Registry::by(Path::new("reg"), scratch),
            false => Registry(Kept::Read(Vec::new())),
        }
    }

    /// One that is asked with this program, which is Windows' `reg` or stands in for it.
    pub(super) fn by(reg: &Path, scratch: &Path) -> Registry {
        Registry(Kept::Windows { reg: reg.to_path_buf(), scratch: scratch.to_path_buf() })
    }

    /// One that says what a `.reg` file does.
    pub fn of(text: &str) -> Registry {
        Registry(Kept::Read(sections(text)))
    }

    /// The key itself and everything under it: nothing where there is no such key.
    pub fn under(&self, key: &str) -> Result<Vec<Section>, Refused> {
        match &self.0 {
            Kept::Windows { reg, scratch } => match exported(reg, key, scratch) {
                Some(text) => Ok(sections(&text)),
                None if is_there(reg, key)? => Err(Refused),
                None => Ok(Vec::new()),
            },
            Kept::Read(all) => Ok(all.iter().filter(|section| within(&section.key, key)).cloned().collect()),
        }
    }

    pub fn has(&self, key: &str) -> Result<bool, Refused> {
        match &self.0 {
            Kept::Windows { reg, .. } => is_there(reg, key),
            Kept::Read(all) => Ok(all.iter().any(|section| within(&section.key, key))),
        }
    }
}

/// What `reg` prints of a key: its values, and the keys in it by their full names. `None`
/// where it ended with an error.
fn queried(reg: &Path, key: &str) -> Result<Option<String>, Refused> {
    let mut asked = std::process::Command::new(reg);
    let said = crate::platform::no_window(asked.args(["query", key])).stdin(std::process::Stdio::null()).output();
    let said = said.map_err(|_| Refused)?;
    Ok(said.status.success().then(|| String::from_utf8_lossy(&said.stdout).into_owned()))
}

/// Is there such a key? One that cannot be read itself is looked for in the one above it,
/// and that one in the one above, up to the top, which every Windows has.
fn is_there(reg: &Path, key: &str) -> Result<bool, Refused> {
    if queried(reg, key)?.is_some() {
        return Ok(true);
    }
    let (above, _) = key.rsplit_once('\\').ok_or(Refused)?;
    match queried(reg, above)? {
        Some(said) => Ok(said.lines().any(|line| line.trim().eq_ignore_ascii_case(key))),
        None if is_there(reg, above)? => Err(Refused),
        None => Ok(false),
    }
}

fn within(section: &str, key: &str) -> bool {
    let (section, key) = (section.to_lowercase(), key.to_lowercase());
    section.strip_prefix(&key).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn exported(reg: &Path, key: &str, scratch: &Path) -> Option<String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::fs::create_dir_all(scratch).ok()?;
    let file = scratch.join(format!("registry-{}-{next}.reg", std::process::id()));
    let mut asked = std::process::Command::new(reg);
    let ended = crate::platform::no_window(asked.args(["export", key]).arg(&file).arg("/y"))
        .stdin(std::process::Stdio::null())
        .output();
    let bytes = super::read_file(&file, super::MOST_OF_A_LIBRARY).ok().flatten();
    let _ = std::fs::remove_file(&file);
    // (One that stopped in the middle may have written a part, which is not all there is.)
    ended.ok().filter(|ended| ended.status.success())?;
    Some(utf16(&bytes?))
}

/// Text in UTF-16 with its mark in front, or as it is.
fn utf16(bytes: &[u8]) -> String {
    match bytes.strip_prefix(b"\xFF\xFE") {
        Some(rest) => {
            let units: Vec<u16> = rest.as_chunks().0.iter().map(|two| u16::from_le_bytes(*two)).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Text in quotes at the start of `rest`, with `\"` and `\\` read as the sign itself, and
/// what comes after it. (A text may go over several lines.)
fn quoted(rest: &str) -> Option<(String, &str)> {
    let mut text = String::new();
    let mut letters = rest.strip_prefix('"')?.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return Some((text, &rest[at + 2..])),
            '\\' => text.push(letters.next()?.1),
            _ => text.push(letter),
        }
    }
    None
}

fn sections(text: &str) -> Vec<Section> {
    let mut found: Vec<Section> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let line_end = rest.find('\n').map_or(rest.len(), |at| at + 1);
        let line = rest[..line_end].trim();
        if let Some(key) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            found.push(Section { key: key.to_string(), values: Vec::new() });
            rest = &rest[line_end..];
            continue;
        }
        let Some((name, after)) = quoted(rest) else {
            rest = &rest[line_end..];
            continue;
        };
        let Some(after) = after.strip_prefix('=') else {
            rest = after;
            continue;
        };
        let (value, after) = match quoted(after) {
            Some((value, after)) => (Some(value), after),
            None => {
                // Bytes go on over lines that end in a backslash.
                let mut end = 0;
                loop {
                    let line = after[end..].find('\n').map_or(after.len(), |at| end + at + 1);
                    let goes_on = after[end..line].trim_end().ends_with('\\');
                    end = line;
                    if !goes_on || end == after.len() {
                        break;
                    }
                }
                (number_or_bytes(&after[..end]), &after[end..])
            }
        };
        if let (Some(section), Some(value)) = (found.last_mut(), value) {
            section.values.push((name, value));
        }
        rest = after;
    }
    found
}

/// `dword:0000001e`, or a text kept as bytes because Windows fills in `%…%` in it.
fn number_or_bytes(said: &str) -> Option<String> {
    let said = said.trim();
    if let Some(number) = said.strip_prefix("dword:") {
        return u32::from_str_radix(number, 16).ok().map(|number| number.to_string());
    }
    let bytes: Vec<u8> = said
        .strip_prefix("hex(2):")?
        .split(',')
        .map(|byte| byte.trim_matches(|c: char| c == '\\' || c.is_whitespace())) // (not shown)
        .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
        .collect();
    let units: Vec<u16> = bytes.as_chunks().0.iter().map(|two| u16::from_le_bytes(*two)).collect();
    Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Games\\Tidewater]\r\n\"Name\"=\"Tide \\\"water\\\"\"\r\n\"Where\"=\"C:\\\\Spiele\\\\Gärten 庭\"\r\n\"Size\"=dword:0000001e\r\n\"Remark\"=\"one\r\ntwo\"\r\n\"Run\"=hex(2):25,00,41,00,\\\r\n  25,00,00,00\r\n@=\"default\"\r\n\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\Gamesroom]\r\n\"Name\"=\"Other\"\r\n";

    #[test]
    fn a_registry_file_is_read_with_every_letter_in_it() {
        let units: Vec<u8> = SAID.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let registry = Registry::of(&utf16(&[&b"\xFF\xFE"[..], &units].concat()));
        let found = registry.under("HKEY_LOCAL_MACHINE\\SOFTWARE\\Games").unwrap();
        assert_eq!(found.len(), 1, "a key that only begins the same is another");
        let game = &found[0];
        assert_eq!((game.name(), game.get("name"), game.get("Size")), ("Tidewater", "Tide \"water\"", "30"));
        assert_eq!((game.get("Where"), game.get("Run")), ("C:\\Spiele\\Gärten 庭", "%A%"));
        assert_eq!(game.get("Remark"), "one\r\ntwo");
        assert_eq!(registry.has("HKEY_LOCAL_MACHINE\\software\\games"), Ok(true));
        assert_eq!(registry.has("HKEY_CLASSES_ROOT\\itch"), Ok(false));
    }

    #[test]
    fn a_broken_one_is_read_as_far_as_it_goes() {
        for end in (0..SAID.len()).filter(|end| SAID.is_char_boundary(*end)) {
            let _ = sections(&SAID[..end]);
        }
        assert!(sections("\"a\"=\"b\"\r\n[x\r\n\"").is_empty());
    }

    /// A stand-in for `reg` that knows some keys, stops in the middle of one, and refuses
    /// another. It ends the same way for that as for a key that is not there, as Windows' own
    /// does.
    #[cfg(unix)]
    fn stand_in(root: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let reg = root.join("reg");
        let said = r#"#!/bin/sh
case "$1 $2" in
"query HKEY_LOCAL_MACHINE") printf 'HKEY_LOCAL_MACHINE\\Software\r\n' ;;
"query HKEY_LOCAL_MACHINE\SOFTWARE")
  printf '\r\nHKEY_LOCAL_MACHINE\\Software\r\n    Reef    REG_SZ    HKEY\r\n\r\n'
  printf 'HKEY_LOCAL_MACHINE\\Software\\Tidewater\r\nHKEY_LOCAL_MACHINE\\Software\\Closed\r\n' ;;
"query HKEY_LOCAL_MACHINE\SOFTWARE\Tidewater") ;;
"export HKEY_LOCAL_MACHINE\SOFTWARE\Tidewater")
  printf '[HKEY_LOCAL_MACHINE\\SOFTWARE\\Tidewater]\r\n"Name"="Tidewater"\r\n' > "$3" ;;
"export HKEY_LOCAL_MACHINE\SOFTWARE\Half")
  printf '[HKEY_LOCAL_MACHINE\\SOFTWARE\\Half]\r\n' > "$3"; exit 1 ;;
"query HKEY_LOCAL_MACHINE\SOFTWARE\Half") ;;
*) echo 'FEHLER' >&2; exit 1 ;;
esac
"#;
        std::fs::write(&reg, said).unwrap();
        std::fs::set_permissions(&reg, std::fs::Permissions::from_mode(0o755)).unwrap();
        // (A program another test starts just now may hold the file open for a moment.)
        let busy = |e: std::io::Error| e.kind() == std::io::ErrorKind::ExecutableFileBusy;
        while std::process::Command::new(&reg).output().is_err_and(busy) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        reg
    }

    #[cfg(unix)]
    #[test]
    fn a_registry_that_would_not_say_is_not_one_without_the_key() {
        let scratch = std::env::temp_dir().join(format!("crumpet-registry-refused-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        let key = |end: &str| format!("HKEY_LOCAL_MACHINE\\SOFTWARE\\{end}");
        let registry = Registry::by(&stand_in(&scratch), &scratch);
        assert_eq!(registry.under(&key("Tidewater")).unwrap()[0].get("Name"), "Tidewater");
        assert_eq!(registry.under(&key("Closed")), Err(Refused), "it is there and may not be read");
        assert_eq!(registry.under(&key("Half")), Err(Refused), "it stopped before the end");
        assert_eq!(registry.under(&key("Orchard")), Ok(Vec::new()));
        assert_eq!(registry.under(&key("Orchard\\Trees\\Old")), Ok(Vec::new()));
        assert_eq!(registry.under(&key("Closed\\Within")), Err(Refused));
        assert_eq!((registry.has(&key("Closed")), registry.has(&key("Orchard"))), (Ok(true), Ok(false)));
        // Forbidden altogether, and no `reg` at all.
        assert_eq!(registry.under("HKEY_CURRENT_USER\\Software"), Err(Refused));
        let none = Registry::by(&scratch.join("none"), &scratch);
        assert_eq!((none.under(&key("Orchard")), none.has(&key("Orchard"))), (Err(Refused), Err(Refused)));
        let _ = std::fs::remove_dir_all(scratch);
    }

    /// Of a real Windows: a key every one has, with its values.
    #[cfg(windows)]
    #[test]
    fn windows_own_registry_is_read() {
        let scratch = std::env::temp_dir().join(format!("crumpet-registry-{}", std::process::id()));
        let registry = Registry::here(&scratch);
        let key = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        let found = registry.under(key).unwrap();
        let itself = found.iter().find(|section| section.key.eq_ignore_ascii_case(key)).expect("the key itself");
        assert!(itself.get("ProductName").contains("Windows"), "{itself:?}");
        assert_eq!(registry.has("HKEY_CLASSES_ROOT\\http"), Ok(true));
        assert_eq!(registry.has("HKEY_CLASSES_ROOT\\crumpet-no-such-thing"), Ok(false));
        assert_eq!(registry.under("HKEY_CURRENT_USER\\Software\\crumpet-no-such-thing\\at-all"), Ok(Vec::new()));
        assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0, "the file is removed again");
        let _ = std::fs::remove_dir_all(scratch);
    }
}
