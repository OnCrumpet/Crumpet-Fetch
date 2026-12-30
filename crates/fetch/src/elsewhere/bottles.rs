//! What the person set up in Bottles: the programs added by hand to a bottle made for
//! games, and whatever is in Bottles' own library. (Any other bottle is as likely to hold
//! an office program. What Bottles finds by itself in a bottle's Start menu is not written
//! down anywhere, and not here.)
//!
//! Its form was read in Bottles' source (GPL-3.0) on 2026-12-29; none of its code is here.

use super::*;

const BOTTLES: Launcher = Launcher::Bottles;

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    if places.os == Os::Linux {
        within(finder, &places.data.join("bottles"), false);
        within(finder, &places.sandbox(BOTTLES).join("data/bottles"), true);
    }
}

fn within(finder: &mut Finder, home: &Path, flatpak: bool) {
    let library = finder.read(BOTTLES, &home.join("library.yml")).map(|text| Yaml::read(&text)).unwrap_or_default();
    for folder in folders_in(&home.join("bottles")) {
        let Some(text) = finder.read(BOTTLES, &folder.join("bottle.yml")) else { continue };
        let bottle = Yaml::read(&text);
        let called = bottle.at("Name").text();
        for (_, program) in &bottle.at("External_Programs").entries {
            let (id, name) = (program.at("id").text(), program.at("name").text());
            let on_shelf = library.entries.iter().map(|(_, entry)| entry).find(|entry| {
                let same = entry.at("id").text() == id || entry.at("name").text() == name;
                same && entry.at("bottle").at("name").text() == called
            });
            let removed = program.at("removed").text() == "true";
            // (Each is a word of its own. One that begins with a dash would be an option.)
            let sayable = [called, name].iter().all(|word| !word.is_empty() && !word.starts_with('-'));
            if removed || !sayable || (bottle.at("Environment").text() != "Gaming" && on_shelf.is_none()) {
                continue;
            }
            // (`C:\…` is a place inside the bottle.)
            let program = match program.at("path").text() {
                path if path.to_lowercase().starts_with("c:") => {
                    inside(&folder.join("drive_c"), path[2..].trim_start_matches(['\\', '/']))
                }
                path => whole_path(path),
            };
            if program.as_ref().is_some_and(|program| !program.exists()) {
                continue;
            }
            let words = ["run", "-b", called, "-p", name].map(str::to_string).to_vec();
            let through = Through {
                flatpak,
                own_name: true,
                folder: program.and_then(|program| program.parent().map(Path::to_path_buf)),
                ..Through::new(BOTTLES, Ask::Words(words))
            };
            let bottle_folder = folder.file_name().unwrap_or_default().to_string_lossy();
            let which = if id.is_empty() { name } else { id };
            let cover = on_shelf.and_then(|entry| entry.at("thumbnail").text().strip_prefix("grid:"));
            let cover = picture(cover.and_then(|file| inside(&folder.join("grids"), file)));
            if let Some(copy) = finder.add(id_at(BOTTLES, flatpak, &format!("{bottle_folder}/{which}")), name, through)
            {
                copy.cover = cover;
            }
        }
    }
}

/// The longest value kept, in bytes: the longest path Linux takes.
const LONGEST_VALUE: usize = 4096;

/// More of a value, as far as there is room for it.
fn add_to(value: &mut String, more: &str) {
    let mut room = LONGEST_VALUE.saturating_sub(value.len()).min(more.len());
    while !more.is_char_boundary(room) {
        room -= 1;
    }
    value.push_str(&more[..room]);
}

/// As much of YAML as Bottles writes: names with a value or with more names under them.
/// Lists are passed over.
#[derive(Debug, Default)]
struct Yaml {
    value: String,
    entries: Vec<(String, Yaml)>,
}

impl Yaml {
    fn at(&self, name: &str) -> &Yaml {
        static NONE: Yaml = Yaml { value: String::new(), entries: Vec::new() };
        self.entries.iter().find(|(said, _)| said == name).map_or(&NONE, |(_, value)| value)
    }

    fn text(&self) -> &str {
        &self.value
    }

    fn read(bytes: &[u8]) -> Yaml {
        let text = String::from_utf8_lossy(bytes);
        let mut lines: Vec<(usize, &str, String)> = Vec::new();
        for line in text.lines().take(MOST_ENTRIES * 10) {
            let deep = line.len() - line.trim_start_matches(' ').len();
            let said = line.trim();
            // A long value goes on over the next lines, which stand further in: those of
            // one in `"…"` end in a backslash where there was no space.
            if let Some((_, _, value)) = lines.last_mut().filter(|(above, _, value)| deep > *above && !value.is_empty())
            {
                if value.ends_with('\\') {
                    value.pop();
                } else {
                    add_to(value, " ");
                }
                add_to(value, said);
                continue;
            }
            if said.is_empty() || said.starts_with(['#', '-']) {
                continue;
            }
            match said.strip_suffix(':').map(|name| (name, "")).or_else(|| said.split_once(": ")) {
                Some((name, said)) => {
                    let mut value = String::new();
                    add_to(&mut value, said.trim());
                    lines.push((deep, name, value));
                }
                None => continue,
            }
        }
        let mut lines =
            lines.into_iter().map(|(deep, name, value)| (deep, unquoted(name), unquoted(&value))).peekable();
        Yaml { value: String::new(), entries: Yaml::under(&mut lines, 0, 0) }
    }

    fn under(
        lines: &mut std::iter::Peekable<impl Iterator<Item = (usize, String, String)>>,
        from: usize,
        nested: usize,
    ) -> Vec<(String, Yaml)> {
        let mut found = Vec::new();
        while let Some((deep, name, value)) = lines.next_if(|(deep, ..)| *deep >= from) {
            // (Nothing Bottles writes goes deeper; a file that does is not worth a crash.)
            let entries = if nested < 16 { Yaml::under(lines, deep + 1, nested + 1) } else { Vec::new() };
            found.push((name, Yaml { value, entries }));
        }
        found
    }
}

/// A value as PyYAML writes it: bare, in `'…'` with `''` for a quote, or in `"…"` with
/// everything that is not ASCII written as `\u…`.
fn unquoted(said: &str) -> String {
    if let Some(inner) = said.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    let Some(inner) = said.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else { return said.to_string() };
    let mut text = String::new();
    let mut letters = inner.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            text.push(letter);
            continue;
        }
        let long = match letters.next() {
            Some('x') => 2,
            Some('u') => 4,
            Some('U') => 8,
            Some('n' | 't') => {
                text.push(' ');
                continue;
            }
            Some(other) => {
                text.push(other);
                continue;
            }
            None => break,
        };
        let code: String = letters.by_ref().take(long).collect();
        text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_bottles_writes_is_read() {
        let read = Yaml::read(
            b"Name: 'It''s mine'\nExternal_Programs:\n  1f:\n    name: \"Glasswing \\xC9t\\xE9 \\u5EAD\"\n    \
              path: C:\\Games and more\\a\n      b.exe\n    far: \"one\\\n      \\ two\"\n    list:\n    - one\nEnvironment: Gaming\n",
        );
        assert_eq!(read.at("Name").text(), "It's mine");
        let program = read.at("External_Programs").at("1f");
        assert_eq!(
            (program.at("name").text(), program.at("path").text()),
            ("Glasswing \u{c9}t\u{e9} \u{5ead}", "C:\\Games and more\\a b.exe")
        );
        assert_eq!(program.at("far").text(), "one two");
        assert_eq!(read.at("Environment").text(), "Gaming", "what comes after is not under it");
        // A value that goes on over many lines is kept as far as a path may go.
        let long =
            Yaml::read(format!("a: {}\nb: c\n  {}\nd: e\n", "\u{5ead}".repeat(9000), "x\n  ".repeat(9000)).as_bytes());
        let kept = |name| long.at(name).text().len();
        assert_eq!((kept("a"), kept("b"), kept("d")), (LONGEST_VALUE - LONGEST_VALUE % 3, LONGEST_VALUE, 1));
        // One line under another, far deeper than anything is kept.
        let deep: String = (0..5000).map(|n| format!("{}a:\n", " ".repeat(n))).collect();
        let _ = Yaml::read(deep.as_bytes());
    }
}
