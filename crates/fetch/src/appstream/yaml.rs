//! The YAML that Debian's and Ubuntu's AppStream catalogs ("DEP-11") are written in: as
//! much of it as the program that writes them uses, and no more. Maps, lists, and texts
//! written plain, in quotes or as a block (`>-`), any of them over several lines.
//!
//! [Compared with PyYAML's reading of every entry of Debian 13's and Ubuntu 24.04's main
//! catalogs, 2,600 of them, 2026-12-29: the same, but for two of Ubuntu's whose names
//! are written the wrong way round there. A YAML crate reads far more than this and would
//! be a large thing to add for one file format.]

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    /// What a map has under this name.
    pub fn get(&self, name: &str) -> Option<&Node> {
        match self {
            Node::Map(entries) => entries.iter().find(|(key, _)| key == name).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Node::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Node] {
        match self {
            Node::List(items) => items,
            _ => &[],
        }
    }

    pub fn entries(&self) -> &[(String, Node)] {
        match self {
            Node::Map(entries) => entries,
            _ => &[],
        }
    }
}

/// Deeper than any catalog goes, and no deeper than the stack does.
const DEEPEST: usize = 32;

struct Reader<'a> {
    /// Each line's indent and what follows it.
    lines: Vec<(usize, &'a str)>,
    at: usize,
}

/// One document. What cannot be understood is left out, and never the rest with it.
pub fn read(document: &str) -> Node {
    let lines = document
        .lines()
        .filter(|line| !line.starts_with("---") && !line.starts_with('#'))
        .map(|line| {
            let inside = line.trim_start_matches(' ');
            (line.len() - inside.len(), inside)
        })
        .collect();
    let mut reader = Reader { lines, at: 0 };
    let mut entries = Vec::new();
    loop {
        reader.skip_empty();
        if reader.at >= reader.lines.len() {
            break;
        }
        let before = reader.at;
        match reader.node(0) {
            Node::Map(found) if entries.is_empty() => entries = found,
            Node::Map(found) => entries.extend(found),
            _ => {}
        }
        // (A line that is nothing known.)
        reader.at = reader.at.max(before + 1);
    }
    Node::Map(entries)
}

/// The one part of a document that a name at its outermost has, name and all, for where
/// the rest is of no use: `Url:` and the lines that belong to it.
pub fn part<'a>(document: &'a str, name: &str) -> Option<&'a str> {
    let from = document.match_indices(name).map(|(at, _)| at).find(|at| {
        let first = *at == 0 || document[..*at].ends_with('\n');
        first && document[at + name.len()..].starts_with(':')
    })?;
    let rest = &document[from..];
    let end = rest.match_indices('\n').map(|(at, _)| at).find(|at| {
        let next = &rest[at + 1..];
        !next.is_empty() && !next.starts_with([' ', '\n']) && !Reader::is_item(next.lines().next().unwrap_or(""))
    });
    Some(&rest[..end.unwrap_or(rest.len())])
}

/// The text in quotes at the start of this one: where it ends, its quotes with it.
fn closed(text: &str) -> Option<usize> {
    let quote = text.chars().next().filter(|c| ['\'', '"'].contains(c))?;
    let bytes = text.as_bytes();
    let mut at = 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if quote == '"' => at += 1,
            // Two of them within single quotes are one written.
            b'\'' if quote == '\'' && bytes.get(at + 1) == Some(&b'\'') => at += 1,
            byte if byte == quote as u8 => return Some(at + 1),
            _ => {}
        }
        at += 1;
    }
    None
}

/// `key: value`, the key as it is meant. `None` for a line that is no entry of a map.
fn entry(line: &str) -> Option<(String, &str)> {
    if let Some(end) = closed(line) {
        let rest = line[end..].strip_prefix(':').filter(|rest| rest.is_empty() || rest.starts_with(' '))?;
        return Some((quoted(&line[..end]), rest.trim_matches(' ')));
    }
    if line.starts_with(['\'', '"']) {
        return None;
    }
    if let Some((key, value)) = line.split_once(": ") {
        return Some((key.trim_matches(' ').to_string(), value.trim_matches(' ')));
    }
    line.trim_end_matches(' ').strip_suffix(':').map(|key| (key.to_string(), ""))
}

/// A text in quotes, whole, as it is meant.
fn quoted(text: &str) -> String {
    let inside = text.get(1..text.len().saturating_sub(1)).unwrap_or("");
    if text.starts_with('\'') {
        return inside.replace("''", "'");
    }
    let mut out = String::with_capacity(inside.len());
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let after = chars.next();
        let digits = match after {
            Some('x') => 2,
            Some('u') => 4,
            Some('U') => 8,
            _ => 0,
        };
        let digits: String = chars.by_ref().take(digits).collect();
        match after {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('N') => out.push('\u{85}'),
            Some('_') => out.push('\u{a0}'),
            Some('L') => out.push('\u{2028}'),
            Some('P') => out.push('\u{2029}'),
            Some('x' | 'u' | 'U') => {
                out.push(u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'))
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Lines of one text written over several: a line break is a space, an empty line a
/// line break.
fn folded(text: &mut String, line: &str, empty: &mut usize) {
    match *empty {
        0 => text.push(' '),
        breaks => text.extend(std::iter::repeat_n('\n', breaks)),
    }
    *empty = 0;
    text.push_str(line);
}

impl<'a> Reader<'a> {
    fn skip_empty(&mut self) {
        while self.lines.get(self.at).is_some_and(|(_, line)| line.trim_matches(' ').is_empty()) {
            self.at += 1;
        }
    }

    fn is_item(line: &str) -> bool {
        line == "-" || line.starts_with("- ")
    }

    /// The list, map or text that starts at this line.
    fn node(&mut self, depth: usize) -> Node {
        self.skip_empty();
        let Some(&(indent, line)) = self.lines.get(self.at).filter(|_| depth < DEEPEST) else {
            self.at += 1;
            return Node::Text(String::new());
        };
        if Reader::is_item(line) {
            return self.items(indent, depth);
        }
        match entry(line) {
            Some(_) => self.map(indent, depth),
            None => {
                self.at += 1;
                self.value(line.trim_end_matches(' '), indent.saturating_sub(1))
            }
        }
    }

    fn items(&mut self, indent: usize, depth: usize) -> Node {
        let mut items = Vec::new();
        loop {
            self.skip_empty();
            let Some(&(here, line)) = self.lines.get(self.at) else { break };
            if here != indent || !Reader::is_item(line) {
                break;
            }
            let inside = line[1..].trim_start_matches(' ');
            if inside.is_empty() {
                self.at += 1;
                self.skip_empty();
                let deeper = self.lines.get(self.at).is_some_and(|(next, _)| *next > indent);
                items.push(if deeper { self.node(depth + 1) } else { Node::Text(String::new()) });
            } else if entry(inside).is_some() || Reader::is_item(inside) {
                // What follows the dash is the first line of a map, or of a list, of its own.
                self.lines[self.at] = (indent + line.len() - inside.len(), inside);
                items.push(self.node(depth + 1));
            } else {
                self.at += 1;
                items.push(self.value(inside.trim_end_matches(' '), indent));
            }
        }
        Node::List(items)
    }

    fn map(&mut self, indent: usize, depth: usize) -> Node {
        let mut entries = Vec::new();
        loop {
            self.skip_empty();
            let Some(&(here, line)) = self.lines.get(self.at) else { break };
            if here != indent || Reader::is_item(line) {
                break;
            }
            let Some((key, value)) = entry(line) else { break };
            self.at += 1;
            let value = match value {
                "" => {
                    self.skip_empty();
                    // A list may stand as far in as the name it belongs to.
                    let inside = self
                        .lines
                        .get(self.at)
                        .is_some_and(|(next, line)| *next > indent || *next == indent && Reader::is_item(line));
                    if inside {
                        self.node(depth + 1)
                    } else {
                        Node::Text(String::new())
                    }
                }
                value => self.value(value, indent),
            };
            entries.push((key, value));
        }
        Node::Map(entries)
    }

    /// A text that starts here and goes on over the lines further in than `indent`.
    fn value(&mut self, start: &str, indent: usize) -> Node {
        match start {
            "{}" => return Node::Map(Vec::new()),
            "[]" => return Node::List(Vec::new()),
            _ => {}
        }
        let block =
            start.starts_with(['>', '|']) && start[1..].chars().all(|c| c == '-' || c == '+' || c.is_ascii_digit());
        if block {
            return Node::Text(self.block(start, indent));
        }
        let mut text = start.to_string();
        let mut empty = 0;
        if start.starts_with(['\'', '"']) {
            let quote = &start[..1];
            let mut open = closed(&text).is_none();
            while open {
                let Some(&(_, line)) = self.lines.get(self.at) else { break };
                self.at += 1;
                let line = line.trim_end_matches(' ');
                if line.is_empty() {
                    empty += 1;
                } else if text.ends_with('\\') && text.starts_with('"') && empty == 0 {
                    // Broken in mid-word: the break is not part of it.
                    text.pop();
                    text.push_str(line);
                } else {
                    folded(&mut text, line, &mut empty);
                }
                // (Looked at again only where it could have ended: a long text is not
                // read anew for each of its lines.)
                open = !line.contains(quote) || closed(&text).is_none();
            }
            let end = closed(&text).unwrap_or(text.len());
            return Node::Text(quoted(&text[..end]));
        }
        loop {
            let after = self.lines[self.at.min(self.lines.len())..]
                .iter()
                .position(|(_, line)| !line.trim_matches(' ').is_empty());
            let Some(skipped) = after else { break };
            let (further, line) = self.lines[self.at + skipped];
            if further <= indent {
                break;
            }
            empty = skipped;
            folded(&mut text, line.trim_end_matches(' '), &mut empty);
            self.at += skipped + 1;
        }
        Node::Text(text)
    }

    /// `>-` and `|`: the lines below, further in than what they belong to.
    fn block(&mut self, how: &str, indent: usize) -> String {
        let mut lines: Vec<Option<(usize, &'a str)>> = Vec::new();
        while let Some(&(here, line)) = self.lines.get(self.at) {
            if line.is_empty() {
                lines.push(None);
            } else if here > indent {
                lines.push(Some((here, line)));
            } else {
                break;
            }
            self.at += 1;
        }
        let told = how.chars().find_map(|c| c.to_digit(10)).map(|digit| indent + digit as usize);
        let first = lines.iter().flatten().next().map_or(0, |(here, _)| *here);
        let base = told.unwrap_or(first);
        let mut out = String::new();
        // Was the line before one that stands further in (or begins with a tab)? Breaks
        // beside such a line stay breaks.
        let mut apart = true;
        let mut empty = 0;
        for line in &lines {
            let Some((here, line)) = line else {
                empty += 1;
                continue;
            };
            let further = here.saturating_sub(base);
            let own = how.starts_with('|') || further > 0 || line.starts_with('\t');
            match empty {
                _ if out.is_empty() => out.extend(std::iter::repeat_n('\n', empty)),
                0 if own || apart => out.push('\n'),
                0 => out.push(' '),
                breaks if own || apart => out.extend(std::iter::repeat_n('\n', breaks + 1)),
                breaks => out.extend(std::iter::repeat_n('\n', breaks)),
            }
            out.extend(std::iter::repeat_n(' ', further));
            out.push_str(line);
            (apart, empty) = (own, 0);
        }
        if !how.contains('-') && !out.is_empty() {
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalogs_entry_is_read_as_it_is_written() {
        let read = read(
            "---\nType: desktop-application\nName:\n  C: Kettle\n  pt-BR: 'Chaleira: d''água'\n  tr: \"\\\"\\u00c7ay\\\" \\\n    yap\"\nDescription:\n  C: >-\n    <p>Boils water,\n    and steeps.</p>\n\n    <ul>\n      <li>Tea</li>\n    </ul>\n  de: Lange Worte, die\n    weitergehen\nCategories:\n- Utility\n- 'Yes'\nScreenshots:\n- default: true\n  caption: {}\n  thumbnails:\n  - url: a/1.png\n    width: 10\n  - url: a/2.png\nLanguages:\n- locale: de\n  percentage: 9\nEmpty:\nUrl:\n  homepage: https://example.org/#top\n",
        );
        let at = |path: &[&str]| path.iter().try_fold(&read, |node, name| node.get(name)).and_then(Node::text);
        assert_eq!(at(&["Name", "C"]), Some("Kettle"));
        assert_eq!(at(&["Name", "pt-BR"]), Some("Chaleira: d'água"));
        assert_eq!(at(&["Name", "tr"]), Some("\"Çay\" yap"));
        assert_eq!(
            at(&["Description", "C"]),
            Some("<p>Boils water, and steeps.</p>\n<ul>\n  <li>Tea</li>\n</ul>"),
            "one line where it is one, and as written where it stands further in"
        );
        assert_eq!(at(&["Description", "de"]), Some("Lange Worte, die weitergehen"));
        assert_eq!(at(&["Url", "homepage"]), Some("https://example.org/#top"));
        assert_eq!(at(&["Empty"]), Some(""));
        let texts = |name: &str| -> Vec<_> { read.get(name).unwrap().list().iter().filter_map(Node::text).collect() };
        assert_eq!(texts("Categories"), ["Utility", "Yes"]);
        let shot = &read.get("Screenshots").unwrap().list()[0];
        let urls: Vec<_> = shot.get("thumbnails").unwrap().list().iter().filter_map(|t| t.get("url")?.text()).collect();
        assert_eq!(urls, ["a/1.png", "a/2.png"]);
        assert!(shot.get("caption").unwrap().entries().is_empty());
        assert_eq!(read.get("Languages").unwrap().list().len(), 1);
    }

    #[test]
    fn one_part_of_a_document_is_found_with_all_that_belongs_to_it() {
        let text =
            "ID: a\nDescription:\n  C: >-\n    Url: no\n\n    more\nCategories:\n- One\n- Two\nUrl:\n  help: b\n";
        assert_eq!(part(text, "Url"), Some("Url:\n  help: b\n"));
        assert_eq!(part(text, "Categories"), Some("Categories:\n- One\n- Two"));
        assert_eq!(part(text, "Description").map(|part| part.contains("more")), Some(true));
        assert_eq!((part(text, "ID"), part(text, "Name")), (Some("ID: a"), None));
    }

    #[test]
    fn a_file_that_is_no_catalog_is_read_without_harm() {
        for text in ["", "-", "- - - -", ":", "a:\n  >", "x: \"never closed\n\n", "a: >9\n b", "'", "é: \\\n  ü", "- '"]
        {
            let _ = read(text);
        }
        let deep: String = (0..5000).map(|depth| format!("{}a:\n", " ".repeat(depth))).collect();
        let _ = read(&deep);
        let _ = read(&"- ".repeat(5000));
    }
}
