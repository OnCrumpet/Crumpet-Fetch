//! The youngest age a rating is for, as the boards of many countries write it: "PG-13",
//! "TV-MA", "FSK 16", "12A". What a letter means is each board's own word for it; where a
//! letter is used by two for different ages, the older one counts.
//!
//! [The letters are from the boards' own published lists as The Movie Database, Jellyfin
//! and Plex pass them on. A letter that is not here is no rating, and Family mode leaves
//! the title out.]

/// `None` for no rating, and for one that is not known here.
pub fn age(rating: &str) -> Option<u8> {
    let said = rating.trim().to_uppercase();
    // Plex puts the country first: "de/12", "gb/15".
    let said = said.rsplit('/').next().unwrap_or_default().trim();
    let letters = match said {
        "G" | "TV-G" | "TV-Y" | "U" | "UC" | "AL" | "ALL" | "TP" | "T" | "TOUS PUBLICS" | "L" | "0" => Some(0),
        "TV-Y7" | "TV-Y7-FV" => Some(7),
        "PG" | "TV-PG" | "GP" | "M/PG" => Some(8),
        // (Fourteen in one Canadian list, fifteen in Australia's.)
        "M" => Some(15),
        "R" | "TV-MA" => Some(17),
        "NC-17" | "X" | "XXX" | "R18" | "RC" => Some(18),
        _ => None,
    };
    if letters.is_some() {
        return letters;
    }
    // The rest have the age in them. (Two numbers are no age: "2 of 5", a year and a half.)
    let mut numbers = said.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty());
    let (number, more) = (numbers.next()?, numbers.next());
    // (A word nobody has rated: "Unrated 2004".)
    let age: u8 = number.parse().ok().filter(|age| (0..=21).contains(age) && more.is_none())?;
    Some(age.min(18))
}

/// The same for the ratings Wikidata has as items of their own: America's (its property
/// P1657) and Germany's (P1981). [Read there on 2026-12-29 with their names.]
const ITEMS: [(&str, &str); 13] = [
    ("Q18665330", "G"),      // (not shown)
    ("Q18665334", "PG"),     // (not shown)
    ("Q29841078", "GP"),     // (not shown)
    ("Q50321114", "M/PG"),   // (not shown)
    ("Q18665339", "PG-13"),  // (not shown)
    ("Q18665344", "R"),      // (not shown)
    ("Q18665349", "NC-17"),  // (not shown)
    ("Q47274658", "X"),      // (not shown)
    ("Q20644794", "FSK 0"),  // (not shown)
    ("Q20644795", "FSK 6"),  // (not shown)
    ("Q20644796", "FSK 12"), // (not shown)
    ("Q20644797", "FSK 16"), // (not shown)
    ("Q20644798", "FSK 18"), // (not shown)
];

/// What a title is rated: the board of the person's country where it is one of these two,
/// else the strictest of what there is. A film with several ratings of one board (cuts,
/// years) has the strictest too.
pub(super) fn of_items(american: &[String], german: &[String], country: &str) -> Option<(&'static str, u8)> {
    let strictest = |items: &[String]| {
        let known = |item: &String| ITEMS.iter().find(|(known, _)| known == item).map(|(_, name)| *name);
        let rated = |name: &'static str| Some((name, age(name)?));
        items.iter().filter_map(known).filter_map(rated).max_by_key(|(_, age)| *age)
    };
    let (american, german) = (strictest(american), strictest(german));
    match country {
        "US" | "CA" => american.or(german),
        "DE" | "AT" => german.or(american),
        _ => american.into_iter().chain(german).max_by_key(|(_, age)| *age),
    }
}
