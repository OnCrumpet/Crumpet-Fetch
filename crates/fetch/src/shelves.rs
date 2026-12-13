//! The end of the home page, which goes on for as long as there is something to add:
//! each source's many lists (its kinds of game, its categories, what is new, what is
//! on sale), taken in turn one helping at a time, each followed page by page until it
//! ends. The person's own kinds of app come first; then every list in its order.
//!
//! A source names its lists ([`crate::source::Source::shelves`]) and fetches one page
//! of one ([`crate::source::Source::shelf`]); which list is next, and which page of
//! it, is kept here, by the catalog, once for every source.

/// One of a source's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shelf {
    /// What it is about, as the store names kinds of app ([`crate::categories`]'s
    /// keys, a kind of game's) or what kind of list it is ("new", "sale", "top"):
    /// a list of the kind the person has comes first. Unique among a source's
    /// lists: a kind with several has them as "kind/list".
    pub key: &'static str,
    /// What the home page calls it.
    pub title: &'static str,
    /// How many are on a page of it.
    pub per: usize,
    /// The page the rotation starts at: 1, or later where the home page's own row
    /// already shows the start of the same list.
    pub first: usize,
}

/// What separates a row's title from which part of its list it is ("51–100"), for
/// the pages after a list's first. (The store shows it as "  ·  ".)
pub const PART: char = '\u{1f}';

/// What a page of a list is called on the home page: its title, and from its second
/// page on, which of the list it is.
pub fn titled(shelf: &Shelf, page: usize) -> String {
    if page <= 1 {
        return shelf.title.to_string();
    }
    let from = (page - 1) * shelf.per + 1;
    format!("{}{PART}{from}–{}", shelf.title, page * shelf.per) // (not shown)
}

/// Where a source's rotation has got to: the next page of each list, and which have
/// ended. Made afresh when the home page starts over (a source's first helping).
#[derive(Debug, Clone, Default)]
pub struct Turns {
    /// The lists in the order they take turns.
    order: Vec<usize>,
    /// Where in `order` the next turn is.
    at: usize,
    next_page: Vec<usize>,
    spent: Vec<bool>,
}

impl Turns {
    /// The lists of the kinds in `interests` first, the rest in their own order.
    pub fn new(shelves: &[Shelf], interests: &[String]) -> Turns {
        // ("utilities/password-manager" is one of the utilities' lists.)
        let kind_of = |shelf: &Shelf| shelf.key.split('/').next().unwrap_or(shelf.key);
        let wanted = |shelf: &Shelf| interests.iter().any(|kind| kind == kind_of(shelf));
        let mut order: Vec<usize> = (0..shelves.len()).filter(|n| wanted(&shelves[*n])).collect();
        order.extend((0..shelves.len()).filter(|n| !wanted(&shelves[*n])));
        Turns {
            order,
            at: 0,
            next_page: shelves.iter().map(|shelf| shelf.first.max(1)).collect(),
            spent: vec![false; shelves.len()],
        }
    }

    /// The list whose turn it is, and its page: none once every list has ended.
    pub fn next(&self) -> Option<(usize, usize)> {
        let count = self.order.len();
        (0..count)
            .map(|n| self.order[(self.at + n) % count])
            .find(|shelf| !self.spent[*shelf])
            .map(|shelf| (shelf, self.next_page[shelf]))
    }

    /// That page was had: the list's next page next time, after the other lists'
    /// turns. A list that had nothing on that page, or said it was its last, has ended.
    pub fn took(&mut self, shelf: usize, ended: bool) {
        self.next_page[shelf] += 1;
        self.spent[shelf] |= ended;
        if let Some(place) = self.order.iter().position(|n| *n == shelf) {
            self.at = (place + 1) % self.order.len().max(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELVES: [Shelf; 3] = [
        Shelf { key: "top", title: "Selling well", per: 50, first: 3 },
        Shelf { key: "rpg", title: "RPGs selling well", per: 50, first: 1 },
        Shelf { key: "new", title: "New", per: 50, first: 1 },
    ];

    #[test]
    fn lists_take_turns_the_persons_kinds_first_until_every_one_has_ended() {
        let mut turns = Turns::new(&SHELVES, &["rpg".to_string()]);
        let mut said = Vec::new();
        // RPGs have two pages, the others one more each.
        let ends = |shelf: usize, page: usize| match shelf {
            1 => page >= 2,
            0 => page >= 3,
            _ => page >= 1,
        };
        while let Some((shelf, page)) = turns.next() {
            said.push(titled(&SHELVES[shelf], page));
            turns.took(shelf, ends(shelf, page));
            assert!(said.len() < 10, "{said:?}");
        }
        assert_eq!(
            said,
            ["RPGs selling well", "Selling well\u{1f}101–150", "New", "RPGs selling well\u{1f}51–100"],
            "the person's kind first; the home page's own row continued, not repeated"
        );
    }

    #[test]
    fn a_page_that_could_not_be_had_is_asked_for_again() {
        let turns = Turns::new(&SHELVES, &[]);
        // Nothing taken: the same list and page.
        assert_eq!(turns.next(), Some((0, 3)));
        assert_eq!(turns.next(), Some((0, 3)));
        assert_eq!(Turns::new(&[], &[]).next(), None);
    }
}
