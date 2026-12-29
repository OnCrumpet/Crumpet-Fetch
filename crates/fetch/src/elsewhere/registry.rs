//! What Windows' registry says under a key.
//!
//! `reg query` prints for people, in the code page of a console: a letter that is not in
//! that page comes out as `?`, and a game's folder is then not found. `reg export` writes a
//! file (in UTF-16, the same in every language of Windows), so that is asked for, read
//! and removed.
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
    Windows { scratch: PathBuf },
    Read(Vec<Section>),
}

impl Registry {
    /// This device's. `scratch` is a folder of Crumpet's own, for the file that is written.
    pub fn here(scratch: &Path) -> Registry {
        match cfg!(windows) {
            true => Registry(Kept::Windows { scratch: scratch.to_path_buf() }),
            false => Registry(Kept::Read(Vec::new())),
        }
    }

    /// One that says what a `.reg` file does.
    pub fn of(text: &str) -> Registry {
        Registry(Kept::Read(sections(text)))
    }

    /// The key itself and everything under it.
    pub fn under(&self, key: &str) -> Vec<Section> {
        match &self.0 {
            Kept::Windows { scratch } => exported(key, scratch).map(|text| sections(&text)).unwrap_or_default(),
            Kept::Read(all) => all.iter().filter(|section| within(&section.key, key)).cloned().collect(),
        }
    }

    pub fn has(&self, key: &str) -> bool {
        match &self.0 {
            Kept::Windows { .. } => {
                let mut asked = std::process::Command::new("reg");
                crate::platform::no_window(asked.args(["query", key]))
                    .stdin(std::process::Stdio::null())
                    .output()
                    .is_ok_and(|said| said.status.success())
            }
            Kept::Read(all) => all.iter().any(|section| within(&section.key, key)),
        }
    }
}

fn within(section: &str, key: &str) -> bool {
    let (section, key) = (section.to_lowercase(), key.to_lowercase());
    section.strip_prefix(&key).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn exported(key: &str, scratch: &Path) -> Option<String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::fs::create_dir_all(scratch).ok()?;
    let file = scratch.join(format!("registry-{}-{next}.reg", std::process::id()));
    let mut asked = std::process::Command::new("reg");
    crate::platform::no_window(asked.args(["export", key]).arg(&file).arg("/y"))
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let bytes = super::read_file(&file).ok().flatten();
    let _ = std::fs::remove_file(&file);
    Some(utf16(&bytes?))
}

/// Text in UTF-16 with its mark in front, or as it is.
fn utf16(bytes: &[u8]) -> String {
    match bytes.strip_prefix(b"\xFF\xFE") {
        Some(rest) => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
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
    let units: Vec<u16> = bytes.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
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
        let found = registry.under("HKEY_LOCAL_MACHINE\\SOFTWARE\\Games");
        assert_eq!(found.len(), 1, "a key that only begins the same is another");
        let game = &found[0];
        assert_eq!((game.name(), game.get("name"), game.get("Size")), ("Tidewater", "Tide \"water\"", "30"));
        assert_eq!((game.get("Where"), game.get("Run")), ("C:\\Spiele\\Gärten 庭", "%A%"));
        assert_eq!(game.get("Remark"), "one\r\ntwo");
        assert!(registry.has("HKEY_LOCAL_MACHINE\\software\\games") && !registry.has("HKEY_CLASSES_ROOT\\itch"));
    }

    #[test]
    fn a_broken_one_is_read_as_far_as_it_goes() {
        for end in (0..SAID.len()).filter(|end| SAID.is_char_boundary(*end)) {
            let _ = sections(&SAID[..end]);
        }
        assert!(sections("\"a\"=\"b\"\r\n[x\r\n\"").is_empty());
    }

    /// Of a real Windows: a key every one has, with its values.
    #[cfg(windows)]
    #[test]
    fn windows_own_registry_is_read() {
        let scratch = std::env::temp_dir().join(format!("crumpet-registry-{}", std::process::id()));
        let registry = Registry::here(&scratch);
        let key = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        let found = registry.under(key);
        let itself = found.iter().find(|section| section.key.eq_ignore_ascii_case(key)).expect("the key itself");
        assert!(itself.get("ProductName").contains("Windows"), "{itself:?}");
        assert!(registry.has("HKEY_CLASSES_ROOT\\http") && !registry.has("HKEY_CLASSES_ROOT\\crumpet-no-such-thing"));
        assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0, "the file is removed again");
        let _ = std::fs::remove_dir_all(scratch);
    }
}
