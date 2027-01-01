//! Games in Xbox Cloud Gaming that the person already has among their apps: where each
//! opens, and which game such an address is of.
//!
//! No list of these games is read: Microsoft's own are not for others to use. All that is
//! known of one is what the library kept (see [`super::theirs`]). Whoever looks for more
//! is sent to Xbox's own page (`xbox.com` among the websites, see [`super::web`]).

use crate::model::{AppId, SourceKind};

/// Where a game is played. The name in it is for people: the number says which game.
/// [The form as Microsoft's own pages are listed in a search engine (2026-12-24); not
/// opened from here.]
pub fn address(id: &str, name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .map(|word| word.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let slug = if words.is_empty() { "game".to_string() } else { words.join("-") };
    format!("https://www.xbox.com/play/games/{}/{id}", slug.chars().take(80).collect::<String>())
}

/// The game an address made by [`address`] is of.
pub fn game_at(url: &str) -> Option<AppId> {
    let id = url.strip_prefix("https://www.xbox.com/play/games/")?.split('/').nth(1)?;
    crate::model::valid_key(SourceKind::XboxCloud, id).then(|| AppId::new(SourceKind::XboxCloud, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_says_which_game_it_is_of() {
        let url = address("9AAAAAAAAAA1", "Copper Tides™: It's Back / 2");
        assert_eq!(url, "https://www.xbox.com/play/games/copper-tides-it-s-back-2/9AAAAAAAAAA1");
        assert_eq!(game_at(&url).unwrap().to_string(), "xcloud:9AAAAAAAAAA1");
        assert_eq!(game_at(&address("9AAAAAAAAAA1", "霧の庭")).unwrap().key, "9AAAAAAAAAA1");
        assert_eq!(crate::source::in_a_browser("xcloud:9AAAAAAAAAA1", "Copper Tides™: It's Back / 2"), Some(url));
        assert_eq!(crate::source::in_a_browser("web:tsn.ca", "TSN").as_deref(), Some("https://tsn.ca/live"));
        assert_eq!(crate::source::in_a_browser("steam:400", "Portal"), None);
        assert_eq!(game_at("https://www.xbox.com/play"), None);
        assert_eq!(game_at("https://www.xbox.com.example/play/games/a/9AAAAAAAAAA1"), None);
    }
}
