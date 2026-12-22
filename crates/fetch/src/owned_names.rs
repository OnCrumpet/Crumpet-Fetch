//! The names of what an account owns, where a store says only the numbers: asked for
//! many at a time, and kept in the cache folder so that each is asked about once.
//! (`gog_titles` for GOG, `steam_titles` for Steam.)

use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// What is kept of one thing owned.
pub(crate) trait Named: Clone + Serialize + DeserializeOwned {
    /// A number the store had nothing to say of.
    fn unknown(id: u64) -> Self;
    fn id(&self) -> u64;
    fn name(&self) -> &str;
}

/// What is known of each number, in the order of their names: read from `kept`, and the
/// store asked about the rest, `at_a_time`, for as long as `going` says to. What it
/// answered is kept, also that it had nothing to say of a number; where it did not
/// answer (`ask` says `None`: no network), that is asked for again next time.
pub(crate) fn of<T: Named>(
    kept: &Path,
    owned: &[u64],
    at_a_time: usize,
    going: &dyn Fn() -> bool,
    ask: &dyn Fn(&[u64]) -> Option<Vec<T>>,
) -> Vec<T> {
    let mut known: HashMap<u64, T> = std::fs::read_to_string(kept)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<T>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|one| (one.id(), one))
        .collect();
    let missing: Vec<u64> = owned.iter().copied().filter(|id| !known.contains_key(id)).collect();
    let mut learnt = false;
    for some in missing.chunks(at_a_time) {
        if !going() {
            break;
        }
        let Some(said) = ask(some) else { break };
        for id in some {
            let one = said.iter().find(|one| one.id() == *id).cloned();
            known.insert(*id, one.unwrap_or_else(|| T::unknown(*id)));
        }
        learnt = true;
    }
    // Not written once told to stop: signed out meanwhile, nothing of the account is
    // to be kept.
    if learnt && going() {
        // Only what the account owns now is kept. Written beside and moved into
        // place, so that a half-written file is never read.
        let mut keep: Vec<&T> = owned.iter().filter_map(|id| known.get(id)).collect();
        keep.sort_by_key(|one| one.id());
        if let (Some(folder), Ok(text)) = (kept.parent(), serde_json::to_string(&keep)) {
            let beside = kept.with_extension("writing");
            if std::fs::create_dir_all(folder).is_ok() && std::fs::write(&beside, text).is_ok() {
                let _ = std::fs::rename(&beside, kept);
            }
        }
    }
    let mut all: Vec<T> = owned.iter().filter_map(|id| known.get(id).cloned()).collect();
    all.sort_by(|a, b| a.name().to_lowercase().cmp(&b.name().to_lowercase()).then(a.id().cmp(&b.id())));
    all.dedup_by_key(|one| one.id());
    all
}
