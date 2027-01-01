//! Taking turns at a file that several Crumpet apps use.
//!
//! Crumpet's apps share one settings folder, and two may be open at once. A lock inside
//! one program says nothing to the other, so what must not be done by both at the same
//! time is done while holding a lock on a small file beside what is being changed.

use std::path::{Path, PathBuf};

/// One app's turn: a lock on `<name>.lock` beside the file, held until this is dropped
/// (or the app ends, however it ends: the system lets go of it).
///
/// Where the lock cannot be had (a folder that keeps no locks, or cannot be written),
/// the turn is given all the same: the app then works as it would alone.
#[derive(Debug)]
pub struct Turn(Option<std::fs::File>);

impl Turn {
    /// Wait for the turn, for as long as another holds it.
    pub fn wait(beside: &Path) -> Turn {
        Turn(open(beside).filter(|file| file.lock().is_ok()))
    }

    /// The turn, if nobody else has it now.
    pub fn now(beside: &Path) -> Option<Turn> {
        let Some(file) = open(beside) else { return Some(Turn(None)) };
        match file.try_lock() {
            Ok(()) => Some(Turn(Some(file))),
            Err(std::fs::TryLockError::WouldBlock) => None,
            Err(std::fs::TryLockError::Error(_)) => Some(Turn(None)),
        }
    }

    /// Is there a lock behind it, so that it says that nobody else has the turn?
    pub fn is_held(&self) -> bool {
        self.0.is_some()
    }
}

impl Drop for Turn {
    /// The lock is let go of by name, not only by closing the file. On Linux and macOS, a
    /// program that this app starts at the same moment, on another thread, has the open file
    /// too until it runs its own code, and the system would keep the lock for as long.
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            let _ = file.unlock();
        }
    }
}

/// The file the lock is on, for whoever wants it gone once nothing uses it again.
pub fn lock_of(beside: &Path) -> PathBuf {
    let mut name = beside.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    beside.with_file_name(name)
}

fn open(beside: &Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_of(beside)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_turn_waits_for_the_first_to_end() {
        let dir = std::env::temp_dir().join(format!("crumpet-turn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shared.json");
        let first = Turn::wait(&file);
        let (had, second) = std::sync::mpsc::channel();
        let there = file.clone();
        let waiting = std::thread::spawn(move || {
            let _turn = Turn::wait(&there);
            had.send(()).unwrap();
        });
        assert!(second.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "it is not its turn yet");
        assert!(Turn::now(&file).is_none(), "nor is it anyone else's who asks without waiting");
        drop(first);
        second.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        waiting.join().unwrap();
        assert!(Turn::now(&file).is_some());
        // A program being started at that moment still has the file open.
        let third = Turn::now(&file).unwrap();
        let starting = third.0.as_ref().unwrap().try_clone().unwrap();
        drop(third);
        assert!(Turn::now(&file).is_some(), "the turn is over all the same");
        drop(starting);
        // A folder that is not there: no lock, and no waiting either.
        assert!(!Turn::wait(&dir.join("nowhere").join("shared.json")).is_held());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
