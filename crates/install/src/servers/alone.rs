//! One change at a time, also between two devices that look after the same apps, or two
//! programs on this one.
//!
//! Who changes an app writes its name and a number beside it, and counts on every few
//! seconds. Another that finds a name there looks again a little later: where the number has
//! changed someone is at it, and where it has not, whoever it was is gone (the power went, the
//! store was closed). No clock is compared, since two devices seldom agree on the time.

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// Where the name is written, for one app at one place.
pub(super) trait Mark: Sync {
    /// What is written there, or nothing.
    fn read(&self) -> Result<String>;
    /// Write that in its place. Nothing: take it away.
    fn write(&self, words: &str) -> Result<()>;
}

/// This program, as long as it runs.
fn me() -> &'static str {
    static ME: OnceLock<String> = OnceLock::new();
    ME.get_or_init(|| {
        let mut eight = [0u8; 8];
        // (Without chance the number of the program has to do.)
        if getrandom::fill(&mut eight).is_err() {
            eight = u64::from(std::process::id()).to_le_bytes();
        }
        crumpet_fetch::http::hex(&eight)
    })
}

fn busy() -> Error {
    Told::new("Another device is changing this app right now.")
        .detail("Try again when that is finished.")
        .action(Action::TryAgain)
        .into()
}

/// Is it still this program's to change? (A device that slept meanwhile has lost it.)
pub(super) fn still(mark: &dyn Mark) -> Result<()> {
    match mark.read()?.starts_with(me()) {
        true => Ok(()),
        false => Err(busy()),
    }
}

/// What this program itself does to one app is done one after the other.
fn turn_at(app: &str) -> Arc<Mutex<()>> {
    static TURNS: Mutex<BTreeMap<String, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    TURNS.lock().unwrap_or_else(PoisonError::into_inner).entry(app.into()).or_default().clone()
}

/// Do `work` while nobody else does anything to the app of `mark`. `app` tells it from every
/// other this program looks after, and `beat` is how often it counts on.
pub(super) fn alone<T>(app: &str, mark: &dyn Mark, beat: Duration, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let turn = turn_at(app);
    let _one_at_a_time = turn.lock().unwrap_or_else(PoisonError::into_inner);
    let there = mark.read()?;
    if !there.is_empty() && !there.starts_with(me()) {
        std::thread::sleep(beat * 5 / 2);
        let now = mark.read()?;
        if !now.is_empty() && now != there {
            return Err(busy());
        }
    }
    mark.write(&format!("{} 0", me()))?;
    // (Two that came at the same moment: the last to write has it.)
    still(mark)?;
    let (over, rung) = (Mutex::new(false), Condvar::new());
    let done = std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut count = 0u64;
            let mut over = over.lock().unwrap_or_else(PoisonError::into_inner);
            while !*over {
                let waited = rung.wait_timeout(over, beat).unwrap_or_else(PoisonError::into_inner);
                over = waited.0;
                if waited.1.timed_out() && !*over {
                    count += 1;
                    // (Someone else's by now: not taken back.)
                    if still(mark).is_ok() {
                        let _ = mark.write(&format!("{} {count}", me()));
                    }
                }
            }
        });
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        *over.lock().unwrap_or_else(PoisonError::into_inner) = true;
        rung.notify_all();
        done
    });
    if still(mark).is_ok() {
        let _ = mark.write("");
    }
    done.unwrap_or_else(|panicked| std::panic::resume_unwind(panicked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct Paper(Mutex<String>);

    impl Mark for Paper {
        fn read(&self) -> Result<String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, words: &str) -> Result<()> {
            *self.0.lock().unwrap() = words.into();
            Ok(())
        }
    }

    const BEAT: Duration = Duration::from_millis(40);

    #[test]
    fn it_counts_on_while_it_works_and_leaves_nothing() {
        let paper = Paper::default();
        let seen = alone("counts", &paper, BEAT, || {
            let first = paper.read()?;
            // (Waits for the thing itself, with a limit.)
            for _ in 0..200 {
                if paper.read()? != first {
                    return Ok(true);
                }
                std::thread::sleep(BEAT / 4);
            }
            Ok(false)
        });
        assert!(seen.unwrap(), "the number goes up");
        assert_eq!(paper.read().unwrap(), "");
    }

    #[test]
    fn someone_who_is_at_it_is_left_to_it_and_one_who_is_gone_is_not() {
        let (paper, over) = (Paper::default(), AtomicBool::new(false));
        std::thread::scope(|scope| {
            paper.write("another 0").unwrap();
            scope.spawn(|| {
                let mut count = 0;
                while !over.load(Ordering::Relaxed) {
                    count += 1;
                    paper.write(&format!("another {count}")).unwrap();
                    std::thread::sleep(BEAT / 4);
                }
            });
            let said = alone("at it", &paper, BEAT, || -> Result<()> { panic!("it is not this one's turn") });
            over.store(true, Ordering::Relaxed);
            assert!(said.unwrap_err().to_string().contains("Another device"));
        });
        assert!(paper.read().unwrap().starts_with("another"), "nothing of the other's is touched");
        assert_eq!(alone("at it", &paper, BEAT, || Ok(7)).unwrap(), 7, "nobody counts on any more");
    }

    #[test]
    fn what_was_taken_over_meanwhile_is_not_taken_back() {
        let paper = Paper::default();
        let said = alone("taken", &paper, BEAT, || {
            paper.write("another 1")?;
            std::thread::sleep(BEAT * 3);
            still(&paper)
        });
        assert!(said.is_err() && paper.read().unwrap() == "another 1");
    }
}
