//! Games their own store gives away for a while: their usual price is taken off whole. (Not a
//! game that never costs anything, nor one that may be played for a weekend.)
//!
//! At most stores whoever gets one while it lasts keeps it. At itch.io its maker may also let
//! people download it only for as long as it costs nothing, and what itch.io tells programs
//! does not say which: see [`Keeps`], and promise nobody more than that.
//!
//! It is each store's own word (see `Source::giveaways`), with when it ends where the store
//! says so. A game is got at its store, with the person's account there.

use crate::model::AppSummary;

/// A game given away right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Giveaway {
    /// The game, its price said as "Free" and its usual one in `discount`.
    pub app: AppSummary,
    /// When it costs its usual price again, in seconds since 1970, where the store says.
    pub until: Option<u64>,
    /// Whether it stays theirs who get it now.
    pub keeps: Keeps,
}

/// Does whoever gets a game while it is given away keep it?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Keeps {
    /// The store does not say: to be seen on the game's page there.
    #[default]
    Unsaid,
    /// It is in their account from then on, as if they had bought it.
    ForGood,
    /// It can be downloaded only while it is given away.
    WhileItLasts,
}

/// How long a giveaway still lasts, in the largest measure that says something, and never
/// more than there is: 47 hours are "47 hours", 71 are "2 days".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// The store does not say, or it is years.
    Unsaid,
    Days(u32),
    Hours(u32),
    /// Less than an hour.
    Soon,
}

impl Giveaway {
    /// Is it still given away? (An answer may have been kept for a while.)
    pub fn lasts(&self, now: u64) -> bool {
        self.until.is_none_or(|until| until > now)
    }

    pub fn left(&self, now: u64) -> Left {
        let Some(until) = self.until else { return Left::Unsaid };
        match until.saturating_sub(now) / 3600 {
            0 => Left::Soon,
            hours @ 1..=47 => Left::Hours(hours as u32),
            // (A price taken off until 2099 has no end worth telling.)
            hours if hours > 24 * 365 => Left::Unsaid,
            hours => Left::Days((hours / 24) as u32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppId, SourceKind};

    #[test]
    fn what_is_left_is_never_said_to_be_more_than_it_is() {
        let given = |until| Giveaway {
            app: AppSummary::new(AppId::new(SourceKind::Epic, "a"), "A"),
            until,
            keeps: Keeps::ForGood,
        };
        let now = 1_000_000;
        let left = |seconds: u64| given(Some(now + seconds)).left(now);
        assert_eq!(left(59 * 60), Left::Soon);
        assert_eq!((left(3600), left(48 * 3600 - 1)), (Left::Hours(1), Left::Hours(47)));
        assert_eq!((left(48 * 3600), left(72 * 3600 - 1)), (Left::Days(2), Left::Days(2)));
        assert_eq!((given(None).left(now), left(70 * 365 * 86_400)), (Left::Unsaid, Left::Unsaid));
        assert!(given(None).lasts(now) && given(Some(now + 1)).lasts(now) && !given(Some(now)).lasts(now));
    }
}
