//! The few words a person uses for what kind of thing an app is ("Roguelite",
//! "Hack and Slash", "Action"), from what its sources file it under: Steam's players'
//! tags, GOG's genres and tags, Flathub's categories and keywords, a project's
//! topics. Shown at a glance on its page and on the home page's banner, so that a
//! roguelike can be told for one before anything is read.
//!
//! Sources say a great deal that is not that: how it is played ("Singleplayer"),
//! what it has ("Steam Achievements", "Great Soundtrack"), how it feels
//! ("Atmospheric"). Those are left out; the words for its kind come first, and at
//! most six are kept.

/// Words that say nothing of what kind of thing it is: how many play, what the store
/// gives with it, how it looks or feels. In `plain` form.
const SAYS_NOTHING: &[&str] = &[
    "singleplayer",               // (not shown)
    "single player",              // (not shown)
    "multiplayer",                // (not shown)
    "online multiplayer",         // (not shown)
    "local multiplayer",          // (not shown)
    "great soundtrack",           // (not shown)
    "soundtrack",                 // (not shown)
    "steam achievements",         // (not shown)
    "steam cloud",                // (not shown)
    "steam trading cards",        // (not shown)
    "steam workshop",             // (not shown)
    "full controller support",    // (not shown)
    "controller",                 // (not shown)
    "controller support",         // (not shown)
    "partial controller support", // (not shown)
    "achievements",               // (not shown)
    "cloud saves",                // (not shown)
    "atmospheric",                // (not shown)
    "beautiful",                  // (not shown)
    "colorful",                   // (not shown)
    "colourful",                  // (not shown)
    "cute",                       // (not shown)
    "funny",                      // (not shown)
    "difficult",                  // (not shown)
    "replay value",               // (not shown)
    "addictive",                  // (not shown)
    "masterpiece",                // (not shown)
    "classic",                    // (not shown)
    "free to play",               // (not shown)
    "early access",               // (not shown)
    "family friendly",            // (not shown)
    "great for beginners",        // (not shown)
    "relaxing",                   // (not shown)
    "violent",                    // (not shown)
    "gore",                       // (not shown)
    "blood",                      // (not shown)
    "nudity",                     // (not shown)
    "mature",                     // (not shown)
    "sexual content",             // (not shown)
    "indie game dev",             // (not shown)
    "featured",                   // (not shown)
    "linux",                      // (not shown)
    "windows",                    // (not shown)
    "macos",                      // (not shown)
    "games",                      // (not shown)
    "game",                       // (not shown)
    "utility",                    // (not shown)
    "application",                // (not shown)
    "gtk",                        // (not shown)
    "qt",                         // (not shown)
    "kde",                        // (not shown)
    "gnome",                      // (not shown)
    "system",                     // (not shown)
    "settings",                   // (not shown)
    "network",                    // (not shown)
];

/// Words for a kind of thing, the ones that tell most: these come first, in this
/// order where several are there. In `plain` form.
const KINDS: &[&str] = &[
    "roguelike",            // (not shown)
    "roguelite",            // (not shown)
    "action roguelike",     // (not shown)
    "metroidvania",         // (not shown)
    "souls like",           // (not shown)
    "soulslike",            // (not shown)
    "deckbuilding",         // (not shown)
    "deckbuilder",          // (not shown)
    "card game",            // (not shown)
    "visual novel",         // (not shown)
    "dating sim",           // (not shown)
    "tower defense",        // (not shown)
    "city builder",         // (not shown)
    "colony sim",           // (not shown)
    "survival",             // (not shown)
    "survival horror",      // (not shown)
    "horror",               // (not shown)
    "hack and slash",       // (not shown)
    "beat em up",           // (not shown)
    "fighting",             // (not shown)
    "platformer",           // (not shown)
    "puzzle platformer",    // (not shown)
    "puzzle",               // (not shown)
    "shooter",              // (not shown)
    "fps",                  // (not shown)
    "first person shooter", // (not shown)
    "third person shooter", // (not shown)
    "rpg",                  // (not shown)
    "role playing",         // (not shown)
    "action rpg",           // (not shown)
    "jrpg",                 // (not shown)
    "crpg",                 // (not shown)
    "strategy",             // (not shown)
    "turn based strategy",  // (not shown)
    "real time strategy",   // (not shown)
    "grand strategy",       // (not shown)
    "4x",                   // (not shown)
    "simulation",           // (not shown)
    "farming sim",          // (not shown)
    "racing",               // (not shown)
    "sports",               // (not shown)
    "sandbox",              // (not shown)
    "open world",           // (not shown)
    "adventure",            // (not shown)
    "point and click",      // (not shown)
    "action",               // (not shown)
    "arcade",               // (not shown)
    "rhythm",               // (not shown)
    "music",                // (not shown)
    "video",                // (not shown)
    "audio",                // (not shown)
    "photography",          // (not shown)
    "graphics",             // (not shown)
    "office",               // (not shown)
    "development",          // (not shown)
    "education",            // (not shown)
    "game launcher",        // (not shown)
    "emulator",             // (not shown)
    "web browser",          // (not shown)
    "media player",         // (not shown)
    "browser",              // (not shown)
    "audio and video",      // (not shown)
    "player",               // (not shown)
    "recorder",             // (not shown)
    "text editor",          // (not shown)
    "file manager",         // (not shown)
];

/// Who made it, not what it is: kept, after the words for its kind.
const AFTER: &[&str] = &["indie", "casual"]; // (not shown)

/// Lower case, with "-", "_", "&" and "'" read alike, for telling two words apart
/// (the same as `categories::map`'s).
pub(crate) fn plain(name: &str) -> String {
    let lower = name.trim().to_lowercase().replace(['-', '_'], " ").replace('\'', ""); // (not shown)
    lower.replace(" & ", " and ").replace(" + ", " and ").split_whitespace().collect::<Vec<_>>().join(" ")
    // (not shown)
}

/// A word as it is shown: as the source writes it, unless the source wrote a slug
/// ("story-rich", "hack_and_slash"), which is made into words.
fn shown_as(name: &str) -> String {
    let name = name.trim();
    // A desktop's category as Flathub gives it ("AudioVideo", "TextEditor"): its words.
    if let Some(words) = camel_words(name) {
        return match words.as_str() {
            "Audio Video" => "Audio and Video".to_string(), // (not shown)
            _ => words,
        };
    }
    let slug = !name.contains(' ') && name.contains(['-', '_']) && name == name.to_lowercase();
    if !slug && name.chars().any(char::is_uppercase) {
        return name.to_string();
    }
    let words: Vec<String> = name
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut letters = w.chars();
            match (w, letters.next()) {
                // (Short words written in capitals: "TV", not "Tv".)
                (
                    "rpg" | "fps" | "jrpg" | "crpg" | "4x" | "tv" | "dvd" | "vr" | "ai" | "gpu" | "kde" | "cli" | "2d"
                    | "3d",
                    _,
                ) => w.to_uppercase(), // (not shown)
                ("gnome", _) => "GNOME".to_string(),               // (not shown)
                ("and" | "or" | "of" | "the", _) => w.to_string(), // (not shown)
                (_, Some(first)) => first.to_uppercase().chain(letters).collect(),
                _ => String::new(),
            }
        })
        .collect();
    let mut words = words;
    if let Some(first) = words.first_mut() {
        let mut letters = first.chars();
        if let Some(c) = letters.next() {
            *first = c.to_uppercase().chain(letters).collect();
        }
    }
    words.join(" ") // (not shown)
}

/// "TextEditor" as "Text Editor": a word of capitalised parts and nothing else, as the
/// desktop's categories are written. `None` for anything else ("JRPG", "PvP", "2D").
fn camel_words(name: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for c in name.chars() {
        match c {
            'A'..='Z' => parts.push(c.to_string()),
            'a'..='z' => parts.last_mut()?.push(c),
            _ => return None,
        }
    }
    (parts.len() >= 2 && parts.iter().all(|part| part.chars().count() >= 2)).then(|| parts.join(" "))
    // (not shown)
}

/// The few tags to show, from all a source (or several) gave, most voted first:
/// one of each word, none that says nothing of its kind, the words for its kind
/// first, then the rest in their order, then who made it ("Indie"); at most six.
/// "Action Roguelike" beside "Roguelike" or "Roguelite" says nothing more, and goes.
pub fn shown(given: &[String]) -> Vec<String> {
    shown_except(given, &[])
}

/// The same, leaving out what is only the app's own name: its project's owner, its
/// name, or a word of either ("Crumpet" among Crumpet Browser's topics, by
/// OnCrumpet/Crumpet-Browser), unless that word says what kind of thing it is
/// ("Browser").
pub fn shown_except(given: &[String], own: &[String]) -> Vec<String> {
    let mut own_words: Vec<String> = Vec::new();
    for name in own {
        let whole = plain(name);
        own_words.push(whole.replace(' ', ""));
        own_words.push(whole.clone());
        // "Crumpet-Browser" is "crumpet" and "browser"; "OnCrumpet" is "on" and "crumpet".
        let mut words: Vec<String> = whole.split(' ').map(str::to_string).collect();
        for part in name.split(|c: char| !c.is_alphanumeric()) {
            if let Some(camel) = camel_words(part) {
                words.extend(plain(&camel).split(' ').map(str::to_string));
            }
        }
        own_words.extend(words.into_iter().filter(|word| word.chars().count() >= 3));
    }
    let given: Vec<String> = given
        .iter()
        .filter(|name| {
            let key = plain(&shown_as(name));
            let only_own = own_words.contains(&key) || own_words.contains(&key.replace(' ', ""));
            !only_own || KINDS.contains(&key.as_str())
        })
        .cloned()
        .collect();
    shown_of(&given)
}

fn shown_of(given: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut kept: Vec<(String, String)> = Vec::new();
    for name in given {
        let shown = shown_as(name);
        let key = plain(&shown);
        if key.is_empty() || key.chars().count() > 28 || SAYS_NOTHING.contains(&key.as_str()) || seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        kept.push((key, shown));
    }
    let has = |word: &str| kept.iter().any(|(key, _)| key == word);
    let rogue = has("roguelike") || has("roguelite"); // (not shown)
    kept.retain(|(key, _)| !(rogue && key == "action roguelike")); // (not shown)
    let rank = |key: &str| -> (u8, usize) {
        match (KINDS.iter().position(|kind| *kind == key), AFTER.contains(&key)) {
            (Some(at), _) => (0, at),
            (None, true) => (2, 0),
            (None, false) => (1, 0),
        }
    };
    // (Stable: the rest keep their order, the most voted first.)
    let mut ordered: Vec<(usize, (String, String))> = kept.into_iter().enumerate().collect();
    ordered.sort_by_key(|(at, (key, _))| {
        let (group, place) = rank(key);
        (group, if group == 0 { place } else { *at })
    });
    ordered.into_iter().map(|(_, (_, name))| name).take(6).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| w.to_string()).collect()
    }

    /// Hades, as its players tag it on Steam (most voted first, read on 2026-12-14).
    #[test]
    fn hades_is_a_roguelite_before_anything_else() {
        let steam = words(&[
            "Action Roguelike",
            "Roguelite",
            "Hack and Slash",
            "Mythology",
            "Indie",
            "Action",
            "Roguelike",
            "Singleplayer",
            "Great Soundtrack",
            "Story Rich",
            "Isometric",
            "RPG",
        ]);
        let shown = shown(&steam);
        assert_eq!(shown, ["Roguelike", "Roguelite", "Hack and Slash", "RPG", "Action", "Mythology"]);
    }

    #[test]
    fn noise_and_doubles_go_and_slugs_read_as_words() {
        let gog = words(&["rpg", "story-rich", "singleplayer", "open-world", "RPG", "fantasy"]);
        assert_eq!(shown(&gog), ["RPG", "Open World", "Story Rich", "Fantasy"]);
        // A project's topics, and nothing at all.
        assert_eq!(shown(&words(&["media-player", "video", "linux", "qt"])), ["Video", "Media Player"]);
        assert!(shown(&[]).is_empty());
        // A project's own name among its topics says nothing; a short word is written
        // as people write it.
        let topics = words(&["browser", "crumpet", "crumpet-browser", "gamepad", "longboard", "remote-control", "tv"]);
        let own = words(&["OnCrumpet", "Crumpet-Browser", "Crumpet Browser"]);
        assert_eq!(shown_except(&topics, &own), ["Browser", "Gamepad", "Longboard", "Remote Control", "TV"]);
        // A desktop's categories (VLC's on Flathub), as words.
        let vlc = words(&["AudioVideo", "Player", "Recorder", "Video", "Capture", "DVD"]);
        assert_eq!(shown(&vlc), ["Video", "Audio and Video", "Player", "Recorder", "Capture", "DVD"]);
    }

    #[test]
    fn who_made_it_comes_after_what_it_is_and_six_at_most() {
        let all =
            words(&["Indie", "Puzzle", "Cozy", "Platformer", "Pixel Graphics", "2D", "Cute", "Exploration", "Short"]);
        let shown = shown(&all);
        assert_eq!(shown.len(), 6);
        assert_eq!(&shown[..2], ["Platformer", "Puzzle"]);
        assert!(!shown.contains(&"Cute".to_string()));
    }
}
