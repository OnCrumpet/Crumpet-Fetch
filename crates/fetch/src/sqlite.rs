//! The rows of a table in an SQLite file, read without SQLite.
//!
//! winget's index of packages is such a file, and so is Lutris's list of games. Only
//! what those need is read: ordinary tables, with their columns' names. A file may come
//! from anywhere and be broken anywhere, so every page is gone to once at most, and no
//! more is unpacked than the file is long.
//!
//! Changes that a program still running has written beside the file (`-wal`) are not
//! seen: what is read is the file as it was last put in order.

use std::collections::HashSet;

/// The most columns a row is read with: what SQLite itself takes, as it comes.
const MOST_COLUMNS: usize = 2_000;
/// The most values read of one table. In a file one may take a single byte, and in memory
/// each takes thirty times as much.
const MOST_VALUES: usize = 4_000_000;

/// A value in a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    /// Bytes, which nothing here asks for.
    Other,
}

impl Value {
    pub fn text(&self) -> &str {
        match self {
            Value::Text(text) => text,
            _ => "",
        }
    }
    /// A number, however it was kept (SQLite keeps `2.0` in a column of decimals as 2).
    pub fn number(&self) -> f64 {
        match self {
            Value::Int(number) => *number as f64,
            Value::Real(number) => *number,
            _ => 0.0,
        }
    }
}

/// A table: what its columns are called, and its rows.
pub struct Table {
    columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    /// The value in this column of one of its rows. A row from before the column was
    /// added is shorter; there, and where there is no such column, it is `Null`.
    pub fn get<'a>(&self, row: &'a [Value], column: &str) -> &'a Value {
        let at = self.columns.iter().position(|name| name.eq_ignore_ascii_case(column));
        at.and_then(|at| row.get(at)).unwrap_or(&Value::Null)
    }
}

/// SQLite's variable-length number: seven bits a byte, most significant first, and
/// all eight of a ninth byte.
fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for n in 0..9 {
        let byte = *bytes.get(*at)? as u64;
        *at += 1;
        if n == 8 {
            return Some((value << 8) | byte);
        }
        value = (value << 7) | (byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn be(bytes: &[u8], at: usize, len: usize) -> Option<u64> {
    Some(bytes.get(at..at.checked_add(len)?)?.iter().fold(0u64, |value, byte| (value << 8) | *byte as u64))
}

/// One row: a header saying what kind each value is, then the values.
fn record(payload: &[u8]) -> Option<Vec<Value>> {
    let mut at = 0;
    let header_end = usize::try_from(varint(payload, &mut at)?).ok()?;
    let mut kinds = Vec::new();
    while at < header_end {
        if kinds.len() == MOST_COLUMNS {
            return None;
        }
        kinds.push(varint(payload, &mut at)?);
    }
    let mut at = header_end;
    let mut values = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let (len, value) = match kind {
            0 => (0, Value::Null),
            1..=6 => {
                let len = [1, 2, 3, 4, 6, 8][kind as usize - 1];
                let raw = be(payload, at, len)?;
                // Sign-extend from however many bytes it was kept in.
                let shift = 64 - 8 * len as u32;
                (len, Value::Int(((raw << shift) as i64) >> shift))
            }
            7 => (8, Value::Real(f64::from_bits(be(payload, at, 8)?))),
            8 => (0, Value::Int(0)),
            9 => (0, Value::Int(1)),
            kind if kind >= 13 && kind % 2 == 1 => {
                let len = usize::try_from((kind - 13) / 2).ok()?;
                let text = payload.get(at..at.checked_add(len)?)?;
                (len, Value::Text(String::from_utf8_lossy(text).into_owned()))
            }
            kind if kind >= 12 => (usize::try_from((kind - 12) / 2).ok()?, Value::Other),
            _ => return None,
        };
        at = at.checked_add(len)?;
        values.push(value);
    }
    Some(values)
}

struct Reader<'a> {
    db: &'a [u8],
    page_size: usize,
    /// What of a page is used: the end of each may be kept free.
    usable: usize,
    /// The pages gone to: a tree has each once.
    seen: HashSet<usize>,
    /// How many bytes of rows may still be read. A sound file has no more than its length.
    left: usize,
    /// How many values may still be read.
    values: usize,
}

impl<'a> Reader<'a> {
    fn new(db: &'a [u8]) -> Option<Reader<'a>> {
        if db.get(..16)? != b"SQLite format 3\0" {
            return None;
        }
        let page_size = match be(db, 16, 2)? as usize {
            1 => 65536,
            size => size,
        };
        // (The number at 56 says how texts are kept: 1 is UTF-8, the others are not read.)
        if page_size < 512 || !page_size.is_power_of_two() || be(db, 56, 4)? != 1 {
            return None;
        }
        // (SQLite itself takes no file that keeps more than this free.)
        let usable = page_size.checked_sub(db[20] as usize).filter(|usable| *usable >= 480)?;
        Some(Reader { db, page_size, usable, seen: HashSet::new(), left: db.len(), values: MOST_VALUES })
    }

    fn page(&mut self, number: usize) -> Option<&'a [u8]> {
        if number == 0 || !self.seen.insert(number) {
            return None;
        }
        self.db.get((number - 1).checked_mul(self.page_size)?..number.checked_mul(self.page_size)?)
    }

    /// A row's bytes, `len` of them, from `at` in its page on. What does not fit there
    /// goes on in a chain of pages of its own.
    fn payload(&mut self, page: &'a [u8], at: usize, len: usize) -> Option<Vec<u8>> {
        self.left = self.left.checked_sub(len)?;
        let most = self.usable - 35;
        if len <= most {
            return page.get(at..at + len).map(<[u8]>::to_vec);
        }
        let least = (self.usable - 12) * 32 / 255 - 23;
        let here = least + (len - least) % (self.usable - 4);
        let here = if here <= most { here } else { least };
        let mut whole = page.get(at..at + here)?.to_vec();
        let mut next = be(page, at + here, 4)?;
        while whole.len() < len {
            let page = self.page(usize::try_from(next).ok()?)?;
            next = be(page, 0, 4)?;
            let more = (len - whole.len()).min(self.usable - 4);
            whole.extend_from_slice(&page[4..4 + more]);
        }
        Some(whole)
    }

    /// Every row of the table whose tree starts at page `root`, with its number. A row
    /// that cannot be read is left out, and the rest is read.
    fn rows(&mut self, root: usize, depth: u8, out: &mut Vec<(i64, Vec<Value>)>) {
        if depth > 20 {
            return;
        }
        let Some(page) = self.page(root) else { return };
        // The first page begins with the file's own header.
        let head = if root == 1 { 100 } else { 0 };
        let (Some(&kind), Some(cells)) = (page.get(head), be(page, head + 3, 2)) else { return };
        let pointers = head + if kind == 5 { 12 } else { 8 };
        for n in 0..cells as usize {
            let Some(mut at) = be(page, pointers + 2 * n, 2).map(|at| at as usize) else { return };
            match kind {
                // A page of pointers to pages lower in the tree.
                5 => {
                    if let Some(child) = be(page, at, 4) {
                        self.rows(child as usize, depth + 1, out);
                    }
                }
                // A page of rows.
                13 => {
                    let (Some(len), Some(number)) = (varint(page, &mut at), varint(page, &mut at)) else { continue };
                    let Ok(len) = usize::try_from(len) else { continue };
                    if let Some(row) = self.payload(page, at, len).as_deref().and_then(record) {
                        let Some(values) = self.values.checked_sub(row.len()) else { return };
                        self.values = values;
                        out.push((number as i64, row));
                    }
                }
                _ => return,
            }
        }
        if kind == 5 {
            if let Some(last) = be(page, head + 8, 4) {
                self.rows(last as usize, depth + 1, out);
            }
        }
    }
}

/// The columns a table's definition names, and which of them is the row's number (one
/// that is `INTEGER PRIMARY KEY`: the rows themselves hold nothing there).
fn columns_in(definition: &str) -> (Vec<String>, Option<usize>) {
    let inside = definition.split_once('(').map_or("", |(_, rest)| rest);
    let (mut parts, mut depth, mut quote) = (vec![String::new()], 0, None);
    for c in inside.chars() {
        match (quote, c) {
            (Some(end), _) if c == end => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(c),
            (None, '[') => quote = Some(']'),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => break,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut().expect("it has one from the start").push(c); // (not shown)
    }
    let quotes = ['"', '\'', '`', '[', ']'];
    let mut columns: Vec<(String, String)> = Vec::new();
    let mut key = String::new();
    for part in &parts {
        let part = part.trim();
        let (name, rest) = match part.chars().next() {
            None => continue,
            Some(open) if quotes.contains(&open) => {
                let close = if open == '[' { ']' } else { open };
                part[1..].split_once(close).unwrap_or((&part[1..], ""))
            }
            Some(_) => {
                part.split_at(part.find(|c: char| c.is_whitespace() || c == '(').unwrap_or(part.len()))
                // (not shown)
            }
        };
        let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
        match name.to_uppercase().as_str() {
            "CONSTRAINT" | "UNIQUE" | "CHECK" | "FOREIGN" => {}
            // (`PRIMARY KEY ("id")` on a line of its own.)
            "PRIMARY" => key = part.split_once('(').map_or("", |(_, key)| key).trim_end_matches(')').to_string(),
            _ => columns.push((name.to_string(), rest)),
        }
    }
    let key = key.trim().trim_matches(quotes);
    let number = columns.iter().position(|(name, rest)| {
        let integer = rest.split(' ').next() == Some("INTEGER");
        integer && (rest.contains("PRIMARY KEY") || name.eq_ignore_ascii_case(key))
    });
    (columns.into_iter().map(|(name, _)| name).collect(), number)
}

/// An ordinary table in an SQLite file.
pub fn table(db: &[u8], name: &str) -> Option<Table> {
    // The first page lists the tables: kind, name, table, first page, definition.
    let mut tables = Vec::new();
    Reader::new(db)?.rows(1, 0, &mut tables);
    let (root, definition) = tables.iter().find_map(|(_, row)| match row.as_slice() {
        [Value::Text(kind), Value::Text(called), _, Value::Int(root), Value::Text(definition), ..]
            if kind == "table" && called == name =>
        {
            Some((*root, definition))
        }
        _ => None,
    })?;
    let (columns, number_at) = columns_in(definition);
    let mut found = Vec::new();
    Reader::new(db)?.rows(usize::try_from(root).ok()?, 0, &mut found);
    let rows = found.into_iter().map(|(number, mut row)| {
        if let Some(value @ Value::Null) = number_at.and_then(|at| row.get_mut(at)) {
            *value = Value::Int(number);
        }
        row
    });
    Some(Table { rows: rows.collect(), columns })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by Lutris's own code (`lutris/database/schema.py` and `games.py` at
    /// 142256c8), with games made up for it, the last put in afterwards with SQLite itself. The
    /// first has a note too long for its page.
    fn of_lutris() -> Vec<u8> {
        let packed = include_bytes!("../tests/fixtures/elsewhere/lutris-pga.db.gz");
        let mut db = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&packed[..]), &mut db).unwrap();
        db
    }

    #[test]
    fn a_table_is_read_by_the_names_of_its_columns() {
        let db = of_lutris();
        let games = table(&db, "games").unwrap();
        let said = |row: &[Value]| {
            let of = |column: &str| games.get(row, column).clone();
            (of("id"), of("name").text().to_string(), of("playtime").number())
        };
        let found: Vec<_> = games.rows.iter().map(|row| said(row)).collect();
        assert_eq!(found.len(), 9, "the one that goes on in other pages is there too");
        assert_eq!(found[0], (Value::Int(1), "Tidewater".into(), 1.5));
        assert_eq!(found[1].2, 2.0);
        assert_eq!(*games.get(&games.rows[0], "no such column"), Value::Null);
        assert!(table(&db, "no such table").is_none());
    }

    #[test]
    fn columns_are_told_from_what_else_a_definition_says() {
        let (columns, number) = columns_in(
            "CREATE TABLE \"caves\" (\"id\" INTEGER NOT NULL, [a, b] TEXT DEFAULT ',', size DECIMAL(10,2), UNIQUE(size), PRIMARY KEY (\"id\"))",
        );
        assert_eq!((columns, number), (vec!["id".into(), "a, b".into(), "size".into()], Some(0)));
        assert_eq!(columns_in("CREATE TABLE t (id TEXT PRIMARY KEY, n INTEGER)").1, None);
        assert_eq!(columns_in("CREATE TABLE t (n INT, id INTEGER PRIMARY KEY)").1, Some(1));
    }

    #[test]
    fn a_broken_file_is_read_as_far_as_it_goes_and_never_in_circles() {
        assert!(table(b"not a database", "games").is_none());
        let whole = of_lutris();
        // Cut short anywhere, and with every byte of its first pages wrong in turn.
        for cut in (0..whole.len()).step_by(997) {
            let _ = table(&whole[..cut], "games");
        }
        for at in (0..whole.len().min(20_000)).step_by(7) {
            let mut broken = whole.clone();
            broken[at] = broken[at].wrapping_add(0x55);
            let _ = table(&broken, "games");
        }
        // A page that names itself, and one other page three times.
        let rows_from = |db: &[u8], page: usize| {
            let mut rows = Vec::new();
            Reader::new(db).unwrap().rows(page, 0, &mut rows);
            rows.len()
        };
        let size = 4096;
        let (leaf, there) = (2..whole.len() / size).map(|n| (n, rows_from(&whole, n))).find(|(_, n)| *n > 0).unwrap();
        let mut circle = whole.clone();
        let top = whole.len() / size + 1;
        let mut page = vec![0; size];
        page[..12].copy_from_slice(&[5, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, top as u8]);
        page[12..18].copy_from_slice(&[1, 0, 1, 0, 1, 0]);
        page[256..260].copy_from_slice(&(leaf as u32).to_be_bytes());
        circle.extend(page);
        assert_eq!(rows_from(&circle, top), there);
    }

    /// A page that names one long row many times is unpacked no further than the file is long,
    /// and one of rows with nothing in them no further than there is memory for.
    #[test]
    fn a_small_file_does_not_become_a_large_one() {
        let page_of = |payload: &[u8]| {
            let size = 4096;
            let mut db = of_lutris();
            let top = db.len() / size + 1;
            let mut cell = vec![0x80 | (payload.len() >> 7) as u8, payload.len() as u8 & 0x7f, 1];
            cell.extend(payload);
            let (at, times) = (size - cell.len(), 400usize);
            let mut page = vec![0; size];
            page[0] = 13;
            page[3..5].copy_from_slice(&(times as u16).to_be_bytes());
            for n in 0..times {
                page[8 + 2 * n..10 + 2 * n].copy_from_slice(&(at as u16).to_be_bytes());
            }
            page[at..].copy_from_slice(&cell);
            db.extend(page);
            (db, top)
        };
        // A header of three bytes, and one text of 3000 letters.
        let kind = 3000 * 2 + 13;
        let long = [&[3u8, 0x80 | (kind >> 7) as u8, (kind & 0x7f) as u8][..], &[b'x'; 3000]].concat();
        let (db, top) = page_of(&long);
        let mut rows = Vec::new();
        Reader::new(&db).unwrap().rows(top, 0, &mut rows);
        assert_eq!(rows.len(), db.len() / long.len());

        // More columns than SQLite makes, and as many as it does with no room left for them.
        let nothing = |columns: usize| {
            let header = columns + 2;
            [&[0x80 | (header >> 7) as u8, header as u8 & 0x7f][..], &vec![0; columns]].concat()
        };
        assert_eq!(record(&nothing(MOST_COLUMNS)).map(|row| row.len()), Some(MOST_COLUMNS));
        assert_eq!(record(&nothing(MOST_COLUMNS + 1)), None);
        let (db, top) = page_of(&nothing(1000));
        let (mut reader, mut rows) = (Reader::new(&db).unwrap(), Vec::new());
        reader.values = 2_500;
        reader.rows(top, 0, &mut rows);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_row_is_read_as_sqlite_writes_it() {
        // A header of four bytes, then -2 in one byte, "x", nothing and 0.5.
        let row = record(&[&[5u8, 1, 15, 0, 7, 0xFE, b'x'][..], &0.5f64.to_be_bytes()].concat()).unwrap();
        assert_eq!(row, [Value::Int(-2), Value::Text("x".into()), Value::Null, Value::Real(0.5)]);
    }
}
