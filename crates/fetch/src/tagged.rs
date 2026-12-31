//! The games a tag stands for: pressed on a game's page, "Roguelite" lists the
//! roguelites worth playing, not whatever has the word in its name.
//!
//! A search is the wrong question for it. Steam's looks through names, so "Roguelite"
//! found small games called something Roguelite and neither Hades nor Dead Cells, and
//! "Komplexe Handlung" (what a German reads for "Story Rich") found nothing. Each
//! store is asked what it files under the tag instead (`Source::filed_under`), and
//! puts it in order by `worth`: how much of a roguelite it is, how well those who
//! played it like it, and how many they are. The stores' lists are then taken in turn,
//! as a category's are.
//!
//! By sales alone (the order Steam gives) half of the first twenty were only a little of
//! the kind, since a tag far down a game's own list counts there as much as its
//! first. [Measured on Steam with 20 tags on 2026-12-26.]

use crate::catalog::Catalog;
use crate::model::{AppId, AppSummary, SourceKind};

/// Fewer than this and the tag is no kind of game the stores know: a search does better.
const ENOUGH: usize = 4;

/// Different words for one tag: Steam's first, then what other stores write.
const SAME: [&[&str]; 7] = [
    &["rpg", "role playing", "role playing game"], // (not shown)
    &["2d", "two dimensional"],                    // (not shown)
    &["sci fi", "science fiction"],                // (not shown)
    &["souls like", "soulslike"],                  // (not shown)
    &["deckbuilding", "deckbuilder"],              // (not shown)
    &["roguelike", "rogue like"],                  // (not shown)
    &["roguelite", "rogue lite"],                  // (not shown)
];

/// A tag as every store may write it, in `tags::plain` form: itself first.
pub(crate) fn words_for(tag: &str) -> Vec<String> {
    let tag = crate::tags::plain(tag);
    let mut words = vec![tag.clone()];
    for same in SAME.iter().filter(|same| same.contains(&tag.as_str())) {
        words.extend(same.iter().filter(|word| **word != tag).map(|word| word.to_string()));
    }
    // A desktop's category as Flathub gives it, "Strategy Game": "Strategy" to the others.
    if let Some(kind) = tag.strip_suffix(" game").filter(|kind| !words.iter().any(|word| word == kind)) {
        words.push(kind.to_string());
    }
    words
}

/// How good an answer to a tag a game is, between 0 and 1.
///
/// `place` is where the tag stands among the game's own, the first being 0; `None`
/// where the store does not say. `liked` is the share of players who like it, and
/// `count` how many said so: a few are not taken at their word (three out of three is no
/// better than an ordinary game), and `many` is how many is a great many at that store.
pub(crate) fn worth(place: Option<usize>, liked: f32, count: u32, many: u32) -> f32 {
    /// So many players' worth of doubt, as if they had said "so so".
    const DOUBT: f32 = 0.004;
    let fit = place.map_or(0.7, |place| 1.0 - 0.08 * place.min(10) as f32);
    let (said, doubt) = (count as f32, (many as f32 * DOUBT).max(5.0));
    let liked = (liked.clamp(0.0, 1.0) * said + 0.6 * doubt) / (said + doubt);
    // (Half of the players liking it is a poor game: the scale starts there.)
    let liked = ((liked - 0.5) / 0.5).clamp(0.0, 1.0);
    let known = ((said + 1.0).ln() / (many as f32 + 1.0).ln()).clamp(0.0, 1.0);
    0.45 * fit + 0.35 * liked + 0.20 * known
}

/// Best first, by a `worth` each; those worth the same stay in the store's order.
pub(crate) fn best_first<T>(mut all: Vec<(f32, T)>) -> Vec<T> {
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|(_, one)| one).collect()
}

impl Catalog {
    /// The games filed under a tag of the app `of`, best first, or `None` where the tag is
    /// to be searched for as any word is: `of` is no game (a video player's "Video" is
    /// no kind of game), or no store here knows the tag. `of` is the app at one source or
    /// more: not each knows that it is a game (a torrent, a project without topics).
    pub fn tagged(&self, tag: &str, of: &[AppId], limit: usize) -> Option<Vec<AppSummary>> {
        if tag.trim().is_empty() || !of.iter().any(|of| self.is_a_game(of)) {
            return None;
        }
        let sources = self.sources_in_use();
        // A tag is shown in the person's language; the stores but one know the English.
        let english = sources.iter().find_map(|source| source.tag_in_english(tag)).unwrap_or_else(|| tag.to_string());
        let mut lists: Vec<(SourceKind, Vec<AppSummary>)> = std::thread::scope(|scope| {
            let english = &english;
            let asked: Vec<_> = sources
                .iter()
                .map(|source| (source.kind(), scope.spawn(move || source.filed_under(english, limit))))
                .collect();
            asked.into_iter().map(|(kind, asked)| (kind, asked.join().unwrap_or_default())).collect()
        });
        // Flathub's follow the others' in each turn: nobody has said how good those are.
        lists.sort_by_key(|(kind, _)| *kind == SourceKind::Flathub);
        let lists: Vec<_> = lists.into_iter().map(|(_, list)| list.into_iter()).collect();
        let mut apps: Vec<AppSummary> = crate::source::in_turn(lists).collect();
        // As in a category: adult things only where asked for, and never what is not
        // recommended at all.
        self.for_this_family_only(&mut apps);
        apps.retain(|app| !app.restricted && !(app.adult && !self.parental.adult_on_home));
        // (Counted once Family mode has had its say: a search leaves out the same.)
        if apps.len() < ENOUGH {
            return None;
        }
        apps.truncate(limit);
        for app in &mut apps {
            app.rating = app.rating.or_else(|| self.rating_for(&app.id));
        }
        Some(apps)
    }

    fn is_a_game(&self, id: &AppId) -> bool {
        // (What is made for a game is filed under games too.)
        if matches!(id.source, SourceKind::AddOns | SourceKind::Extensions) {
            return false;
        }
        use SourceKind::{Amazon, Epic, FreeToGame, Gog, Launchers, Steam, XboxCloud};
        matches!(id.source, Steam | Gog | Epic | Amazon | Launchers | XboxCloud | FreeToGame)
            || self
                .source_summary(id)
                .is_ok_and(|app| app.categories.contains(&"games") && !crate::categories::is_no_game(app.game_kind))
    }
}

#[cfg(test)]
mod tests;
