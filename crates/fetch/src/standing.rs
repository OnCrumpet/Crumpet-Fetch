//! What helps someone decide on a game beside its rating: how it is liked lately, how
//! many are playing, who can play, when it came out, how long its price lasts, and
//! whether it speaks their language.
//!
//! All of it is a store's own word, asked for one game when its page is opened (see
//! `Source::standing`). What a store does not say is left empty: that is "not known",
//! never "no".

use crate::model::Rating;
use crate::steam_titles::Players;

/// How a game stands with those who play it, as far as its store says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Standing {
    /// What those who reviewed it in the last thirty days make of it. Not for a game
    /// too new for that to differ from its rating, nor from fewer than ten reviews.
    pub lately: Option<Rating>,
    /// How many are playing it now. (As old as a kept answer may be: up to an hour.)
    pub playing: Option<u64>,
    pub players: Players,
    /// The day it came out, `YYYY-MM-DD`, or empty.
    pub released: String,
    /// When its lower price ends, in seconds since 1970.
    pub sale_ends: Option<u64>,
    pub language: Option<Translated>,
    /// What it asks for once it is there, where its store says so (Google Play does).
    pub inside: Inside,
}

/// What a game that may cost nothing to install earns its money with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inside {
    pub ads: bool,
    /// It sells things in the game.
    pub purchases: bool,
}

/// How much of a game is in the person's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Translated {
    /// Its texts and its voices.
    Spoken,
    /// Its texts alone.
    Written,
    /// Its store lists its languages, and theirs is not one of them.
    No,
}

/// Fewer reviews than this in a month say nothing.
const ENOUGH: u32 = 10;
/// A game out for fewer days than this has hardly any older reviews to differ from.
const SETTLED: i64 = 45;

impl Standing {
    /// Take in a month's reviews, for and against.
    pub(crate) fn hear(&mut self, yes: u32, no: u32, now: u64) {
        let new = crate::model::days_since(&self.released, now).is_some_and(|days| days < SETTLED);
        let all = yes.saturating_add(no);
        self.lately = (!new && all >= ENOUGH).then_some(Rating {
            stars: 5.0 * yes as f32 / all as f32,
            count: all,
            spread: [0; 5],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_of_reviews_is_said_only_where_it_says_something() {
        let now = 1_800_000_000; // 2027-01-15
        let of = |released: &str, yes, no| {
            let mut standing = Standing { released: released.into(), ..Standing::default() };
            standing.hear(yes, no, now);
            standing.lately.map(|rating| ((rating.stars * 20.0).round() as u32, rating.count))
        };
        assert_eq!(of("2020-01-01", 60, 40), Some((60, 100)));
        assert_eq!(of("", 60, 40), Some((60, 100)), "not known when it came out");
        assert_eq!(of("2020-01-01", 5, 4), None, "too few");
        assert_eq!(of("2027-01-01", 60, 40), None, "out for two weeks: its rating is as new");
    }
}
