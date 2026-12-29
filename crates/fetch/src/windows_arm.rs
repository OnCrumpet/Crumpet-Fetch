//! How a program runs on a Windows computer with an Arm processor, by the word of Works
//! on Windows on Arm (<https://www.worksonwoa.com>), a list kept by Linaro and whoever
//! tries one there: made for such a computer, through Windows' own translation of what is
//! made for other processors (slower, and harder on the battery), or not at all.
//!
//! The list comes with Crumpet Fetch (`data/windows-arm.txt.gz`, made by
//! `scripts/windowsarm.py`). A program is found on it by its id at the Microsoft Store, or
//! by its name together with whoever makes it: a name alone can be anybody's.
//!
//! [Not tried on a Windows computer with an Arm processor: none was at hand. How such a
//! computer is recognised (`platform::windows_on_arm`) is from Microsoft's documentation.]

use crate::merge::squashed;
use crate::meta::{plain_name, Credit, Licence, Matched};
use crate::model::{AppSummary, SourceKind};
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

const SITE: &str = "https://www.worksonwoa.com";
const MIT: Licence = Licence { name: "MIT", link: "https://github.com/Linaro/works-on-woa/blob/HEAD/LICENSE" }; // (not shown)

/// How a program runs there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    /// Made for Arm processors.
    Made,
    /// Through Windows' translation.
    Translated,
    /// It does not.
    Not,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub runs: Runs,
    pub credit: Credit,
}

struct Entry {
    runs: Runs,
    /// Its page there: `apps/firefox`.
    page: String,
    /// Whoever makes it, and the host of its website: at least one of them.
    maker: String,
    site: String,
}

#[derive(Default)]
struct List {
    entries: Vec<Entry>,
    /// `None` for an id its entries say different things of.
    by_store: HashMap<String, Option<usize>>,
    by_name: HashMap<String, Vec<usize>>,
}

fn parse(text: &str) -> List {
    let mut list = List::default();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let mut next = || fields.next().unwrap_or("");
        let runs = match next() {
            "n" => Runs::Made,
            "t" => Runs::Translated,
            "x" => Runs::Not,
            _ => continue,
        };
        let (page, store, name, maker, site) = (next(), next(), next(), next(), next());
        let own: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let page = if page.ends_with('/') { format!("{page}{}", own.to_ascii_lowercase()) } else { page.to_string() };
        let at = list.entries.len();
        list.entries.push(Entry { runs, page, maker: squash_maker(maker), site: site.to_string() });
        if !store.is_empty() {
            let entries = &list.entries;
            let before = list.by_store.entry(store.to_string()).or_insert(Some(at));
            *before = before.filter(|first| entries[*first].runs == runs);
        }
        list.by_name.entry(plain_name(name)).or_default().push(at);
    }
    list
}

fn list() -> &'static List {
    static LIST: OnceLock<List> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut text = String::new();
        let packed = include_bytes!("../data/windows-arm.txt.gz");
        let _ = flate2::read::GzDecoder::new(&packed[..]).read_to_string(&mut text);
        parse(&text)
    })
}

/// A maker's name without what kind of company it is: "Valve Corporation" is "Valve".
fn squash_maker(name: &str) -> String {
    let company = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        ["inc", "llc", "ltd", "limited", "corporation", "corp", "co", "gmbh", "ag", "bv", "sa", "srl", "foundation"]
            .contains(&word.as_str()) // (not shown)
    };
    squashed(&name.split_whitespace().filter(|word| !company(word)).collect::<Vec<_>>().join(" "))
}

/// What the list says of this program or game, wherever this is asked: whether the answer
/// matters here is for `platform::windows_on_arm`.
pub fn said_of(app: &AppSummary) -> Option<Said> {
    list().said_of(app)
}

impl List {
    fn said_of(&self, app: &AppSummary) -> Option<Said> {
        let store = (app.id.source == SourceKind::MicrosoftStore).then(|| app.id.key.to_uppercase());
        let (entry, matched) = match store.and_then(|id| self.by_store.get(&id)) {
            Some(at) => (&self.entries[(*at)?], Matched::Itself),
            None => {
                let maker = squash_maker(&app.author);
                let site = crate::meta::domain(&app.homepage);
                let same = |entry: &&Entry| {
                    // (Three letters inside a longer name are chance.)
                    let makers = maker.chars().count() >= 3
                        && entry.maker.chars().count() >= 3
                        && (maker == entry.maker
                            || maker.chars().count() >= 4 && entry.maker.starts_with(&maker)
                            || entry.maker.chars().count() >= 4 && maker.starts_with(&entry.maker));
                    makers || (!entry.site.is_empty() && site.as_deref() == Some(entry.site.as_str()))
                };
                let named = self.by_name.get(&plain_name(&app.name))?;
                let theirs: Vec<&Entry> = named.iter().map(|at| &self.entries[*at]).filter(same).collect();
                // Two entries of one name and maker that say different things say nothing.
                let first = *theirs.first()?;
                if theirs.iter().any(|entry| entry.runs != first.runs) {
                    return None;
                }
                (first, Matched::NameAndDeveloper)
            }
        };
        let list = "Works on Windows on Arm"; // (not shown)
        let credit = Credit::of_list(list, &format!("{SITE}/{}", entry.page), MIT, matched);
        Some(Said { runs: entry.runs, credit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;

    fn app(id: &str, name: &str, author: &str, homepage: &str) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
        (app.author, app.homepage) = (author.to_string(), homepage.to_string());
        app
    }

    fn runs(app: &AppSummary) -> Option<Runs> {
        said_of(app).map(|said| said.runs)
    }

    #[test]
    fn a_program_is_found_by_its_store_id_or_by_its_name_and_maker() {
        assert!(list().entries.len() > 8000, "{}", list().entries.len());
        let firefox = said_of(&app("msstore:9NZVDKPMR9RD", "Whatever it is called", "", "")).unwrap();
        assert_eq!((firefox.runs, firefox.credit.matched), (Runs::Made, Matched::Itself));
        assert_eq!(firefox.credit.link, "https://www.worksonwoa.com/apps/firefox");
        assert_eq!(runs(&app("winget:Discord.Discord", "Discord", "Discord Inc.", "")), Some(Runs::Translated));
        assert_eq!(runs(&app("winget:Valve.Steam", "Steam", "Valve", "")), Some(Runs::Translated));
        // By its website, where the list names no maker.
        let blender = app("winget:BlenderFoundation.Blender", "Blender", "", "https://www.blender.org/");
        assert_eq!(runs(&blender), Some(Runs::Made));
        let bluestacks = app("winget:BlueStack.BlueStacks", "BlueStacks 10", "", "https://www.bluestacks.com/");
        assert_eq!(runs(&bluestacks), Some(Runs::Not));
    }

    #[test]
    fn a_name_alone_is_not_enough_and_a_list_at_odds_with_itself_says_nothing() {
        assert_eq!(runs(&app("github:somebody/discord", "Discord", "somebody", "")), None);
        assert_eq!(runs(&app("winget:Any.Discord", "Discord", "", "")), None);
        let list =
            parse("n\tapps/a\t\tLamp\tBright Inc.\t\nt\tapps/b\t\tLamp\tBright\t\nz\tapps/c\t\tOther\tBright\t\n");
        assert!(list.said_of(&app("winget:Bright.Lamp", "Lamp", "Bright", "")).is_none());
        let twice = parse("n\tapps/a\t9ABC\tLamp\t\t\nt\tapps/b\t9ABC\tGenerator\t\t\nn\tapps/c\t9DEF\tTorch\t\t\nn\tapps/d\t9DEF\tTorch Two\t\t\n");
        assert!(twice.said_of(&app("msstore:9ABC", "Lamp", "", "")).is_none(), "one id, said to be two things");
        assert!(twice.said_of(&app("msstore:9DEF", "Torch", "", "")).is_some(), "and twice the same");
        assert_eq!(list.entries.len(), 2, "a line that says something unknown is left out");
    }
}
