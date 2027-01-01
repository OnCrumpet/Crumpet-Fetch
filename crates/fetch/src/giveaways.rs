//! Games their own store gives away for a while: their usual price is taken off whole, and
//! whoever gets one while it lasts keeps it. (Not a game that never costs anything, nor one
//! that may be played for a weekend.)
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

/// The longest until the stores are asked again: Epic changes its free games at an hour of
/// its own, and an app may show them for days.
const AGAIN: u64 = 60 * 60;

/// In how many seconds what is said of these is no longer so: an hour at most, and sooner
/// where one of them (`ends`) ends or has a whole hour less. ("Ends in 1 hour" is not said of
/// minutes.) Never sooner than in a minute: with several of them, the page would be drawn
/// again and again.
pub fn next_look(now: u64, ends: impl Iterator<Item = u64>) -> u64 {
    ends.filter(|until| *until > now).map(|until| (until - now) % 3600 + 2).min().unwrap_or(AGAIN).clamp(60, AGAIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppId, SourceKind};

    #[test]
    fn they_are_looked_at_again_before_too_much_is_said_of_them() {
        let now = 1_800_000_000;
        // With an hour and a minute left it says one hour: true for a minute more.
        for (left, wait) in [(3_660, 62), (90, 92), (5 * 86_400 + 600, 602), (3_599, AGAIN), (3_600, 60)] {
            assert_eq!(next_look(now, [now + left].into_iter()), wait, "{left}");
        }
        // The first of them counts, one that is over does not, and some have no end.
        assert_eq!(next_look(now, [now + 7_300, now + 3_660, now - 5].into_iter()), 62);
        assert_eq!(next_look(now, std::iter::empty()), AGAIN);
    }

    #[test]
    fn what_is_left_is_never_said_to_be_more_than_it_is() {
        let given = |until| Giveaway { app: AppSummary::new(AppId::new(SourceKind::Epic, "a"), "A"), until };
        let now = 1_000_000;
        let left = |seconds: u64| given(Some(now + seconds)).left(now);
        assert_eq!(left(59 * 60), Left::Soon);
        assert_eq!((left(3600), left(48 * 3600 - 1)), (Left::Hours(1), Left::Hours(47)));
        assert_eq!((left(48 * 3600), left(72 * 3600 - 1)), (Left::Days(2), Left::Days(2)));
        assert_eq!((given(None).left(now), left(70 * 365 * 86_400)), (Left::Unsaid, Left::Unsaid));
        assert!(given(None).lasts(now) && given(Some(now + 1)).lasts(now) && !given(Some(now)).lasts(now));
    }
}
