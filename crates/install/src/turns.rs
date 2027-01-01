//! Whose turn it is: one install at a time, the others in the order they were asked for,
//! and those the person paused, until they are gone on with or let go of.
//!
//! `T` is what a client needs to begin one (a [`crate::carry::Wanted`], with whatever it
//! keeps beside that). Ids are compared without regard to capitals, as everywhere.

use crumpet_fetch::model::same_app;
use std::collections::VecDeque;

#[derive(Debug)]
pub struct Turns<T> {
    going: Option<String>,
    waiting: VecDeque<(String, T)>,
    paused: Vec<(String, T)>,
}

/// What became of asking for one.
#[derive(Debug, PartialEq, Eq)]
pub enum Turn<T> {
    /// It is this one's: begin it, and say so when it is [`over`](Turns::over).
    Now(T),
    /// After the ones before it.
    Later,
    /// It is going, or waits already.
    Asked,
}

impl<T> Default for Turns<T> {
    fn default() -> Turns<T> {
        Turns { going: None, waiting: VecDeque::new(), paused: Vec::new() }
    }
}

impl<T> Turns<T> {
    /// Asked for: now, where nothing else is going. One that was paused is begun anew.
    pub fn ask(&mut self, id: &str, what: T) -> Turn<T> {
        if self.is_going(id) || self.is_waiting(id) {
            return Turn::Asked;
        }
        self.paused.retain(|(known, _)| !same_app(known, id));
        if self.going.is_some() {
            self.waiting.push_back((id.to_string(), what));
            return Turn::Later;
        }
        self.going = Some(id.to_string());
        Turn::Now(what)
    }

    /// The one that was going has ended, however it did: the next one, which is to be
    /// begun.
    pub fn over(&mut self) -> Option<(String, T)> {
        let next = self.waiting.pop_front();
        self.going = next.as_ref().map(|(id, _)| id.clone());
        next
    }

    /// The person paused the one that was going, which has stopped: the next one, as after
    /// [`over`](Turns::over). `what` is to go on with.
    pub fn pause(&mut self, what: T) -> Option<(String, T)> {
        self.paused.extend(self.going.take().map(|id| (id, what)));
        self.over()
    }

    /// Go on with a paused one, in its turn. None where it is not paused.
    pub fn resume(&mut self, id: &str) -> Option<Turn<T>> {
        let at = self.paused.iter().position(|(known, _)| same_app(known, id))?;
        let (id, what) = self.paused.remove(at);
        Some(self.ask(&id, what))
    }

    /// One that waits or is paused is not wanted any more. (The one that is going stops by
    /// itself where it is told to, and is then [`over`](Turns::over).)
    pub fn let_go(&mut self, id: &str) -> Option<T> {
        if let Some(at) = self.waiting.iter().position(|(known, _)| same_app(known, id)) {
            return self.waiting.remove(at).map(|(_, what)| what);
        }
        let at = self.paused.iter().position(|(known, _)| same_app(known, id))?;
        Some(self.paused.remove(at).1)
    }

    pub fn going(&self) -> Option<&str> {
        self.going.as_deref()
    }

    pub fn is_going(&self, id: &str) -> bool {
        self.going.as_deref().is_some_and(|going| same_app(going, id))
    }

    pub fn is_waiting(&self, id: &str) -> bool {
        self.waiting.iter().any(|(known, _)| same_app(known, id))
    }

    pub fn is_paused(&self, id: &str) -> bool {
        self.paused.iter().any(|(known, _)| same_app(known, id))
    }

    /// What waits, in its order.
    pub fn waiting(&self) -> impl Iterator<Item = (&str, &T)> {
        self.waiting.iter().map(|(id, what)| (id.as_str(), what))
    }

    pub fn paused(&self) -> impl Iterator<Item = (&str, &T)> {
        self.paused.iter().map(|(id, what)| (id.as_str(), what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_goes_at_a_time_and_the_others_in_the_order_they_were_asked_for() {
        let mut turns = Turns::default();
        assert_eq!(turns.ask("gog:1", 1), Turn::Now(1));
        assert_eq!(turns.ask("epic:B", 2), Turn::Later);
        assert_eq!(turns.ask("gog:3", 3), Turn::Later);
        assert_eq!([turns.ask("GOG:1", 9), turns.ask("epic:b", 9)], [Turn::Asked, Turn::Asked]);
        assert_eq!(turns.waiting().collect::<Vec<_>>(), [("epic:B", &2), ("gog:3", &3)]);
        assert_eq!(turns.let_go("EPIC:b"), Some(2));
        assert_eq!(turns.let_go("gog:1"), None, "that one is going");
        assert_eq!(turns.over(), Some(("gog:3".to_string(), 3)));
        assert!(turns.is_going("gog:3") && !turns.is_waiting("gog:3"));
        assert_eq!(turns.over(), None);
        assert_eq!(turns.going(), None);
        assert_eq!(turns.ask("gog:1", 1), Turn::Now(1));
    }

    #[test]
    fn a_paused_one_lets_the_next_go_and_takes_its_turn_again() {
        let mut turns = Turns::default();
        turns.ask("gog:1", 1);
        turns.ask("gog:2", 2);
        assert_eq!(turns.pause(1), Some(("gog:2".to_string(), 2)));
        assert!(turns.is_paused("gog:1") && turns.is_going("gog:2"));
        assert_eq!(turns.resume("gog:1"), Some(Turn::Later));
        assert!(!turns.is_paused("gog:1") && turns.is_waiting("gog:1"));
        assert_eq!(turns.resume("gog:1"), None);
        turns.over();
        assert_eq!(turns.pause(1), None);
        assert_eq!(turns.going(), None);
        assert_eq!(turns.resume("GOG:1"), Some(Turn::Now(1)));
        // Asked for from its page instead, it is not left paused as well.
        turns.pause(1);
        assert_eq!(turns.ask("gog:1", 5), Turn::Now(5));
        assert!(!turns.is_paused("gog:1"));
        turns.pause(5);
        assert_eq!(turns.let_go("gog:1"), Some(5));
        assert_eq!(turns.paused().count(), 0);
    }
}
