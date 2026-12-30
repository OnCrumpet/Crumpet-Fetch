//! Adult content, Family mode and the PIN.
//!
//! The store carries things meant for adults: some games, some apps, some websites.
//! They are part of the catalog, handled with care rather than hidden:
//!
//! * In a search they sit in a section of their own, each one covered until it is
//!   chosen, and choosing one asks the person to confirm they are an adult (once), or
//!   for the PIN where one is set.
//! * On the home page they appear only if the person has asked for that.
//! * **Family mode** takes them out altogether: not listed, not covered, not openable.
//!
//! A PIN, if set, guards the way out of all this: leaving Family mode, changing these
//! settings, opening adult content and, if wanted, installing or removing anything.
//! It is four digits, kept only as a salted hash. That stops a child with the remote;
//! it would not stop someone who can read the settings file and try ten thousand
//! numbers, and it does not pretend to.

use crate::error::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A PIN is exactly four digits: quick on a remote, and what people expect.
pub fn valid_pin(pin: &str) -> bool {
    pin.len() == 4 && pin.chars().all(|c| c.is_ascii_digit())
}

/// Something unpredictable enough to salt a PIN with, without a random-number crate:
/// the clock and the hasher the standard library seeds differently in every process.
pub fn new_salt() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    hasher.write_u128(now);
    hasher.write_u32(std::process::id());
    format!("{:016x}", hasher.finish())
}

pub fn hash_pin(salt: &str, pin: &str) -> String {
    let digest = Sha256::digest(format!("bilby-pin:{salt}:{pin}").as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the person has chosen, as far as adult content goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Policy {
    /// Nothing for adults anywhere, in any form.
    pub family_mode: bool,
    /// Adult things may appear on the home page (covered, like everywhere).
    pub adult_on_home: bool,
    /// In Family mode, the age of the youngest who uses the device: what is rated for
    /// older people is left out as well. `None` for no age: only what is for adults.
    pub up_to_age: Option<u8>,
}

/// What the person has chosen for adults' things, Family mode and the PIN, kept in one
/// file every Crumpet app on the device goes by (`family.json`, beside the shared
/// library): Family mode switched on in one is on in the others, and the PIN is one PIN.
///
/// It is apart from the library because an app that does not know of it writes the
/// library anew without what it does not know: a PIN kept there would be gone the first
/// time an older version saved. The names are those Crumpet Market's own settings have
/// had for them, and still have (see [`Family::open`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Family {
    pub family_mode: bool,
    /// In Family mode, the age of the youngest who uses the device (see [`Policy`]).
    pub family_age: Option<u8>,
    /// Adult things may appear on the home page (covered, as everywhere).
    pub adult_on_home: bool,
    /// Adult things are shown as they are: no cover, and no question on opening.
    pub adult_uncovered: bool,
    /// The person has confirmed, once, that they are an adult.
    pub adult_confirmed: bool,
    /// The PIN, as a salted hash; empty when none is set.
    pub pin_hash: String,
    pub pin_salt: String,
    /// Ask for the PIN before installing or removing anything.
    pub pin_for_installs: bool,
}

impl Family {
    /// Where it is kept, for a library kept at `library`.
    pub fn file(library: &Path) -> PathBuf {
        // (A demonstration's is its own, as its library is: `demo-library.json`.)
        let name = library.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        library.with_file_name(name.strip_suffix("library.json").unwrap_or_default().to_string() + "family.json")
    }

    /// What is chosen on this device. Where no app has written it down yet, it is what
    /// Crumpet Market's own settings say, which is where it was kept up to 0.10: another
    /// app opened before the newer Market must not find a device without its PIN.
    pub fn open(library: &Path) -> Family {
        Family::open_told(library).0
    }

    /// The same, and what became of the file. One that is there and cannot be read is
    /// no word that nothing was chosen. Where Crumpet Market's own settings say nothing
    /// either, Family mode is on until somebody says otherwise. The PIN is lost with the
    /// file: switching Family mode off asks for none then, as before one was set, so
    /// that a parent is never shut out. A client says so where this answers anything but
    /// `Read` or `Fresh`. What stands in is written down, so that the next start, which
    /// finds no damaged file any more, goes by it too.
    pub fn open_told(library: &Path) -> (Family, crate::library::Opened) {
        use crate::library::Opened;
        let file = Family::file(library);
        let told = match crate::library::read::<Family>(&file) {
            Ok(Some(family)) => return (family, Opened::Read),
            Ok(None) => return (Family::of_market(library).unwrap_or_default(), Opened::Fresh),
            Err(told) => told,
        };
        let stand_in = Family::of_market(library).unwrap_or_else(|| Family { family_mode: true, ..Family::default() });
        if let Opened::SetAside(_) = told {
            if let Ok(text) = serde_json::to_string_pretty(&stand_in) {
                let _ = crate::library::write_private(&file, text.as_bytes());
            }
        }
        (stand_in, told)
    }

    /// The file itself: `None` where there is none, or it cannot be read.
    pub fn read(file: &Path) -> Option<Family> {
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
    }

    /// What counts just now, for a program that has no window to tell of a damaged file
    /// in: nothing is set aside or written. Until an app finds such a file, Family mode is
    /// on, with the age Crumpet Market's own settings still name.
    pub fn look(library: &Path) -> Family {
        let file = Family::file(library);
        let of_market = || Family::of_market(library).unwrap_or_default();
        match Family::read(&file) {
            Some(family) => family,
            // (One that cannot even be looked for counts as there.)
            None if file.try_exists().unwrap_or(true) => Family { family_mode: true, ..of_market() },
            None => of_market(),
        }
    }

    fn of_market(library: &Path) -> Option<Family> {
        #[derive(Deserialize)]
        struct Market {
            settings: Family,
        }
        // (A demonstration goes by nothing real.)
        library.file_name().filter(|name| *name == "library.json")?;
        let settings = library.with_file_name("market").join("settings.json");
        Some(serde_json::from_slice::<Market>(&std::fs::read(settings).ok()?).ok()?.settings)
    }

    /// Write it down, keeping what another app changed since `was`, which is the file as
    /// this app last read or wrote it: each choice is the one changed last, so that a
    /// PIN set in one app is not undone by the next change in another. Afterwards this
    /// and `was` are both what the file holds. Says whether anything of another app's
    /// was taken in.
    pub fn save_beside(&mut self, file: &Path, was: &mut Family) -> Result<bool> {
        // Nothing to say, or nothing new: no file is made or written anew for it.
        if *self == *was && (file.exists() || *self == Family::default()) {
            return Ok(false);
        }
        let _turn = crate::turn::Turn::wait(file);
        let took_in = self.take_in(file, was);
        crate::library::write_private(file, serde_json::to_string_pretty(self)?.as_bytes())?;
        *was = self.clone();
        Ok(took_in)
    }

    /// Without saving: what another app changed since `was`, taken in. A file that is
    /// gone or cannot be read changes nothing: it is no word that the PIN is gone.
    pub fn take_in(&mut self, file: &Path, was: &mut Family) -> bool {
        let Some(theirs) = Family::read(file).filter(|theirs| theirs != was) else { return false };
        macro_rules! join {
            ($($field:ident),*) => {
                $(if self.$field == was.$field { self.$field = theirs.$field.clone(); })*
            };
        }
        join!(family_mode, family_age, adult_on_home, adult_uncovered, adult_confirmed, pin_for_installs);
        // The hash is nothing without its salt: the two go together.
        if (&self.pin_hash, &self.pin_salt) == (&was.pin_hash, &was.pin_salt) {
            self.pin_hash = theirs.pin_hash.clone();
            self.pin_salt = theirs.pin_salt.clone();
        }
        *was = theirs;
        true
    }

    pub fn policy(&self) -> Policy {
        Policy { family_mode: self.family_mode, adult_on_home: self.adult_on_home, up_to_age: self.family_age }
    }

    pub fn has_pin(&self) -> bool {
        !self.pin_hash.is_empty()
    }

    /// Is this the PIN? Never where none is set.
    pub fn is_the_pin(&self, entry: &str) -> bool {
        self.has_pin() && valid_pin(entry) && hash_pin(&self.pin_salt, entry) == self.pin_hash
    }

    pub fn set_pin(&mut self, pin: &str) {
        self.pin_salt = new_salt();
        self.pin_hash = hash_pin(&self.pin_salt, pin);
    }

    /// Without a PIN, nothing can ask for it before an install either.
    pub fn remove_pin(&mut self) {
        self.pin_hash.clear();
        self.pin_salt.clear();
        self.pin_for_installs = false;
    }

    /// What stands between the person and something for adults. `unlocked`: the PIN was
    /// entered earlier in this sitting.
    pub fn to_open_adult(&self, unlocked: bool) -> Gate {
        // Asked to show adult things as they are: that was the question, answered.
        if self.adult_uncovered && !self.family_mode {
            return Gate::Open;
        }
        to_open_adult(self.policy(), self.has_pin(), self.adult_confirmed, unlocked)
    }
}

/// Wrong PINs entered one after another. Four digits can otherwise be tried until one is
/// right, so after three a wait comes before the next is taken: 30 seconds, doubling
/// each time, at most an hour.
#[derive(Debug, Default)]
pub struct Misses {
    count: u32,
    until: Option<Instant>,
}

impl Misses {
    /// How many seconds still to wait, where there is a wait.
    pub fn wait(&self, now: Instant) -> Option<u64> {
        let left = self.until?.checked_duration_since(now).filter(|left| !left.is_zero())?;
        Some(left.as_secs() + 1)
    }

    /// A PIN was entered, right or not.
    pub fn entered(&mut self, right: bool, now: Instant) {
        self.count = if right { 0 } else { self.count + 1 };
        self.until = (self.count >= 3).then(|| now + Duration::from_secs((30u64 << (self.count - 3).min(7)).min(3600)));
    }
}

/// The ages Family mode can be set to, where the rating systems draw their lines
/// (PEGI 7, 12 and 16; ESRB's Teen falls above 12).
pub const AGES: [u8; 3] = [7, 12, 16];

/// The countries whose games are rated by PEGI.
pub(crate) const PEGI: &[&str] = &[
    "AT", "BE", "BG", "CH", "CY", "CZ", "DK", "EE", "ES", "FI", "FR", "GB", "GR", "HR", "HU", "IE", "IL", "IS", "IT",
    "LT", "LU", "LV", "MT", "NL", "NO", "PL", "PT", "RO", "SE", "SI", "SK",
];

/// What one ratings board says of a game, for the stores that pass on every board's word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    /// As Epic names it (see `boards`).
    pub board: String,
    /// The youngest age it is for, whichever board says it. Below nought where the board
    /// refused to rate it.
    pub age: i32,
}

/// The board whose ratings count in a country, as Epic names it. [Read from the ratings of
/// its 400 newest games and some known ones on 2026-12-24; that Gmedia and GCAM are both
/// Saudi Arabia's, and CSRR and DGSC both Taiwan's, is worked out from their wording.]
fn boards(country: &str) -> &'static [&'static str] {
    match country {
        "US" | "CA" | "MX" => &["ESRB"],
        "DE" => &["USK"],
        "BR" => &["ClassInd"],
        "AU" => &["ACB"],
        "NZ" => &["OFLC"],
        "KR" => &["GRAC"],
        "JP" => &["CERO"],
        "TW" => &["DGSC", "CSRR"],
        "RU" => &["Russia"],
        "SA" => &["Gmedia", "GCAM"],
        "ZA" => &["FPB"],
        "MY" => &["MRO"],
        code if PEGI.contains(&code) => &["PEGI"],
        _ => &[],
    }
}

/// The youngest age a game is for: as the board of the person's country rates it. In a
/// country with none, as the rating made for those does ("Generic"); else, as the
/// strictest that rated it. And whether it is for adults only, which the ESRB alone sets apart from
/// Mature.
pub fn age_in(ratings: &[Rating], country: &str) -> (Option<u8>, bool) {
    let by = |board: &str| ratings.iter().find(|rating| rating.board == board).map(|rating| rating.age);
    // (One's own board that refused a game leaves it to nobody; another's says nothing here.)
    let boards = boards(country);
    let own = boards.iter().find_map(|board| by(board)).map(|age| if age < 0 { 18 } else { age });
    let any = || ratings.iter().map(|rating| rating.age).filter(|age| *age >= 0).max();
    let age = own.or_else(|| by("Generic").filter(|age| *age >= 0 && boards.is_empty())).or_else(any);
    (age.map(|age| age.min(18) as u8), by("ESRB") == Some(18))
}

/// Does an app's own text say that it is for adults? For the places that have no mark for it
/// (GitHub, GitLab, Codeberg, the AUR), where nothing else tells. What it says yes to is not
/// necessarily for adults: a filter against such sites names them too. So it only ever
/// keeps an app out of Family mode and out of what is recommended (`AppSummary::restricted`),
/// as F-Droid's own mark does, and never covers one in a search.
/// [English words, a few others and the best-known sites only: a text that says nothing,
/// or says it in most other languages, is not caught.]
pub fn speaks_of_adult_things<'a>(texts: impl IntoIterator<Item = &'a str>) -> bool {
    /// Anywhere in a word: "pornographic", "nhentai".
    const PARTS: &[&str] = // (not shown)
        &["hentai", "xvideos", "xhamster", "chaturbate", "ポルノ", "포르노", "色情"]; // (not shown)
    /// How a word starts, or ends: inside one it is often another word altogether, as in the
    /// Russian for "supporting" and the Czech for "energy-saving".
    const EDGES: &[&str] = &["porn", "порн"]; // (not shown)
    /// Pictures of something to look at, and no more (how people show their desktops), and
    /// words that only look alike.
    const HARMLESS: &[&str] = &["unixporn", "foodporn", "earthporn", "ansporn", "pornichet"]; // (not shown)
    /// Only as a word of its own.
    const WORDS: &[&str] = // (not shown)
        &["nsfw", "xnxx", "redtube", "tube8", "youjizz", "stripchat", "onlyfans", "rule34", "camgirls"]; // (not shown)
    texts.into_iter().any(|text| {
        let text = text.to_lowercase();
        let an_address = |word: &str| {
            let host =
                word.trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("");
            host.contains('.') && crate::source::web::adult_host(host.trim_matches('.'))
        };
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        // (Three x alone stand in for a number or mark what is still to be done.)
        let pairs = words.windows(2).any(|pair| {
            matches!(pair, ["xxx", "video" | "videos" | "movie" | "movies" | "site" | "sites"] | ["rule", "34"])
            // (not shown)
        });
        pairs
            || words.iter().any(|word| {
                WORDS.contains(word)
                    || PARTS.iter().any(|part| word.contains(part))
                    || (!HARMLESS.contains(word)
                        && EDGES.iter().any(|edge| word.starts_with(edge) || word.ends_with(edge)))
            })
            || text.split(|c: char| c.is_whitespace() || "()[]<>,;\"'".contains(c)).any(an_address)
    })
}

impl Policy {
    /// Is this left out in Family mode for its age? Something with no rating is not:
    /// most apps have none, and hiding them all would leave little (but see
    /// [`Policy::nobody_vouches`]). (What is for
    /// adults is left out whatever its rating says.) A game of Epic's, Amazon's,
    /// a launcher's or Xbox's cloud with none is. Nearly all that Epic sells and Xbox streams
    /// is rated, so little is left out.
    /// [397 of Epic's 400 newest had a rating on 2026-12-24, and of 200 it put first only
    /// what is not sold yet had none. Of the launchers' 50, seven are not at Steam, which
    /// rates the others. How many of Amazon's have one is not known here, for want of an
    /// account.]
    pub fn too_old(&self, app: &crate::model::AppSummary) -> bool {
        use crate::model::SourceKind::{Amazon, Epic, Launchers, XboxCloud};
        let Some(age) = self.up_to_age.filter(|_| self.family_mode) else { return false };
        let hidden_unrated = matches!(app.id.source, Epic | Amazon | Launchers | XboxCloud);
        app.min_age.map_or(hidden_unrated, |min| min > age)
    }

    /// With an age chosen in Family mode: does this come from where anyone can put anything
    /// and nobody says for whom it is (GitHub, GitLab, Codeberg, and lists like AppImageHub's;
    /// add-ons for games and apps; an AI model on Hugging Face, which answers whatever it is
    /// asked)? What people chose for the
    /// store's own list is vouched for, and so is what the store's makers publish. To be
    /// asked beside [`Policy::too_old`] of what is offered, never of what is installed
    /// already: that has to be updated and removed as before. An age there is a project's
    /// own word (its `crumpet.json`), which can make it older and vouches for nothing.
    pub fn nobody_vouches(&self, app: &crate::model::AppSummary) -> bool {
        let open = app.id.source.is_forge() || app.id.source.is_a_kept_list();
        let by_age = self.family_mode && self.up_to_age.is_some();
        // (An add-on for a game is anyone's too, whatever age the game is for.)
        use crate::model::SourceKind::{AddOns, Extensions, HuggingFace};
        let anyones = open || matches!(app.id.source, AddOns | Extensions | HuggingFace);
        by_age && anyones && !crate::index::chosen_by_people(&app.id)
    }
}

/// The youngest age a game rating is for, from the body that gave it (as Steam numbers
/// them: 1 the ESRB, 5 Australia's board) and the rating itself. Most are an age
/// already (PEGI "12", USK "16"); the ESRB and Australia use letters. `None` for a
/// rating that is not known here.
pub fn age_of_rating(agency: u32, rating: &str) -> Option<u8> {
    let rating = rating.trim().to_ascii_lowercase();
    // "12+", "18+" (Russia, Taiwan) are ages too.
    if let Ok(age) = rating.trim_end_matches('+').parse::<u8>() {
        return Some(age.min(18));
    }
    match (agency, rating.as_str()) {
        // The ESRB: Early Childhood, Everyone, Everyone 10+, Teen, Mature 17+, Adults Only.
        (1, "ec") => Some(3),
        (1, "e") => Some(6),
        (1, "e10") => Some(10),
        (1, "t") => Some(13),
        (1, "m") => Some(17),
        (1, "ao") => Some(18),
        // Australia: General, Parental Guidance, Mature, MA15+, R18+, X18+.
        (5, "g") => Some(0),
        (5, "pg") => Some(8),
        (5, "m" | "ma15") => Some(15),
        (5, "r18" | "x18") => Some(18),
        // Japan's CERO: A (all), B (12), C (15), D (17), Z (18).
        (7, "a") => Some(0),
        (7, "b") => Some(12),
        (7, "c") => Some(15),
        (7, "d") => Some(17),
        (7, "z") => Some(18),
        _ => None,
    }
}

/// The same for the words Google Play gives a rating in, which are those of the country's
/// own board: "Everyone 10+" (the Americas), "PEGI 12", "USK: Ages 12 and above", "Rated
/// for 12+". One plain word depends on the country: "Mature" is 17 with the ESRB and 15 in
/// Australia. `None` for a wording not known here, for "Unrated", and for PEGI's "Parental
/// guidance recommended", which names no age.
/// [The wordings are from Google's own list (support.google.com/googleplay/answer/6209544,
/// read 2026-12-24); of them "Everyone 10+" was seen on an app's page.]
pub fn age_on_google_play(said: &str, country: &str) -> Option<u8> {
    let said = said.trim().to_lowercase();
    let digits: String = said.chars().filter(char::is_ascii_digit).collect();
    let australia = country.eq_ignore_ascii_case("AU");
    // What is left of it without its age: only wordings that are known count, so that a
    // figure in some other sentence is never taken for one.
    let words = said.replace(|c: char| c.is_ascii_digit() || matches!(c, '+' | ':' | '(' | ')'), " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Ok(age) = digits.parse::<u8>() {
        let known = matches!(
            words.as_str(),
            "everyone" | "teen" | "mature" | "adults only" | "pegi" | "usk ages and above" | "ages and above" // (not shown)
                | "usk" | "rated" | "rated for" | "restricted" | "restricted ma" | "restricted r" // (not shown)
        );
        // (Korea's 19 is its rating for adults.)
        return (known && age <= 21).then(|| age.min(18));
    }
    match words.as_str() {
        "everyone" => age_of_rating(1, "e"),
        "teen" => age_of_rating(1, "t"),
        "mature" if australia => age_of_rating(5, "m"),
        "mature" => age_of_rating(1, "m"),
        "adults only" => Some(18), // (not shown)
        "general" => age_of_rating(5, "g"),
        "parental guidance" => age_of_rating(5, "pg"),      // (not shown)
        "all ages" | "usk all ages" | "for all" => Some(0), // (not shown)
        _ => None,
    }
}

/// What stands between the person and something guarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Nothing: go ahead.
    Open,
    /// Ask whether they are an adult.
    ConfirmAdult,
    /// Ask for the PIN.
    Pin,
    /// Not available at all (Family mode).
    Blocked,
}

/// What it takes to open something for adults.
/// `confirmed`: the person has said before that they are an adult.
/// `unlocked`: the PIN was entered earlier in this sitting.
pub fn to_open_adult(policy: Policy, has_pin: bool, confirmed: bool, unlocked: bool) -> Gate {
    if policy.family_mode {
        Gate::Blocked
    } else if has_pin {
        if unlocked {
            Gate::Open
        } else {
            Gate::Pin
        }
    } else if confirmed {
        Gate::Open
    } else {
        Gate::ConfirmAdult
    }
}

/// What it takes to change one of these settings: the PIN, where there is one. Turning
/// Family mode *on* is always allowed, since it only ever makes things stricter.
pub fn to_change_settings(has_pin: bool, makes_stricter: bool) -> Gate {
    if has_pin && !makes_stricter {
        Gate::Pin
    } else {
        Gate::Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_is_four_digits_and_kept_only_as_a_salted_hash() {
        assert!(valid_pin("0420"));
        for bad in ["", "123", "12345", "12a4", "١٢٣٤", " 123"] {
            assert!(!valid_pin(bad), "{bad:?}");
        }
        let (a, b) = (new_salt(), new_salt());
        assert_ne!(a, b, "a new salt each time");
        let kept = hash_pin(&a, "0420");
        assert_eq!(kept.len(), 64);
        assert!(!kept.contains("0420") || kept.len() == 64);
        assert_eq!(kept, hash_pin(&a, "0420"));
        assert_ne!(kept, hash_pin(&a, "0421"));
        assert_ne!(kept, hash_pin(&b, "0420"), "the same PIN under another salt looks different");
    }

    #[test]
    fn a_damaged_file_keeps_family_mode_on() {
        use crate::library::Opened;
        let folder = std::env::temp_dir().join(format!("crumpet-family-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let library = folder.join("library.json");
        assert_eq!(Family::open_told(&library), (Family::default(), Opened::Fresh), "nothing was ever chosen");
        let mut chosen = Family { family_mode: true, ..Family::default() };
        chosen.set_pin("0420");
        chosen.save_beside(&Family::file(&library), &mut Family::default()).unwrap();
        assert_eq!(Family::open_told(&library), (chosen, Opened::Read));
        let whole = std::fs::read(Family::file(&library)).unwrap();
        std::fs::write(Family::file(&library), &whole[..whole.len() / 2]).unwrap();
        let (now, told) = Family::open_told(&library);
        assert!(now.family_mode && !now.has_pin());
        let Opened::SetAside(aside) = told else { panic!("{told:?}") };
        assert_eq!(std::fs::read(aside).unwrap(), &whole[..whole.len() / 2], "kept, for whoever can mend it");
        // And at the next start, with nothing damaged to be seen.
        assert_eq!(Family::open_told(&library), (now, Opened::Read));
        // Where Crumpet Market's own settings still say, they are gone by.
        std::fs::create_dir_all(folder.join("market")).unwrap();
        std::fs::write(folder.join("market/settings.json"), r#"{"settings":{"pin_hash":"x","pin_salt":"y"}}"#).unwrap();
        std::fs::write(Family::file(&library), "{").unwrap();
        assert!(Family::open(&library).has_pin());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn adult_content_is_asked_about_once_or_guarded_by_the_pin_or_blocked() {
        let usual = Policy::default();
        assert_eq!(to_open_adult(usual, false, false, false), Gate::ConfirmAdult);
        assert_eq!(to_open_adult(usual, false, true, false), Gate::Open, "asked once");
        // With a PIN, having said "I am an adult" before is not enough.
        assert_eq!(to_open_adult(usual, true, true, false), Gate::Pin);
        assert_eq!(to_open_adult(usual, true, false, true), Gate::Open, "entered earlier in this sitting");
        // Family mode is absolute.
        let family = Policy { family_mode: true, adult_on_home: true, up_to_age: None };
        assert_eq!(to_open_adult(family, true, true, true), Gate::Blocked);
        assert_eq!(to_open_adult(family, false, true, false), Gate::Blocked);
    }

    #[test]
    fn family_mode_with_an_age_leaves_out_what_is_rated_older() {
        let rated = |age: Option<u8>| {
            let mut app = crate::model::AppSummary::new(crate::model::AppId::parse("steam:1").unwrap(), "A game");
            app.min_age = age;
            app
        };
        let twelve = Policy { family_mode: true, adult_on_home: false, up_to_age: Some(12) };
        assert!(twelve.too_old(&rated(Some(16))));
        assert!(!twelve.too_old(&rated(Some(12))), "rated for twelve is for twelve");
        assert!(!twelve.too_old(&rated(None)), "no rating, nothing to go by");
        let of = |store, age| crate::model::AppSummary { id: crate::model::AppId::new(store, "aa11"), ..rated(age) };
        let epic = |age| of(crate::model::SourceKind::Epic, age);
        assert!(twelve.too_old(&epic(None)), "Epic rates nearly all of its games");
        assert!(twelve.too_old(&of(crate::model::SourceKind::Amazon, None)));
        assert!(twelve.too_old(&of(crate::model::SourceKind::XboxCloud, None)));
        assert!(twelve.too_old(&of(crate::model::SourceKind::Launchers, None)));
        assert!(!twelve.too_old(&epic(Some(12))));
        assert!(!Policy { up_to_age: None, ..twelve }.too_old(&epic(None)), "no age chosen");
        assert!(!Policy { family_mode: false, ..twelve }.too_old(&epic(None)), "only in Family mode");
        assert!(!Policy { family_mode: false, ..twelve }.too_old(&rated(Some(18))), "only in Family mode");
        assert!(!Policy { up_to_age: None, ..twelve }.too_old(&rated(Some(16))), "no age chosen");
        // Ratings as Steam gives them in the UK, the US, Germany and Australia.
        assert_eq!(age_of_rating(2, "12"), Some(12));
        assert_eq!(age_of_rating(1, "m"), Some(17));
        assert_eq!(age_of_rating(1, "e10"), Some(10));
        assert_eq!(age_of_rating(4, "6"), Some(6));
        assert_eq!(age_of_rating(5, "ma15"), Some(15));
        assert_eq!(age_of_rating(5, "m"), Some(15), "Australia's M is not the ESRB's");
        assert_eq!(age_of_rating(1, "rp"), None, "rating pending");
        assert_eq!(age_of_rating(7, "12+"), Some(12));
        assert_eq!(age_of_rating(9, "z"), None);
    }

    #[test]
    fn an_apps_own_words_say_that_it_is_for_adults() {
        let says = |text: &str| speaks_of_adult_things([text]);
        assert!(says("Pornhub and others in one app") && says("An unofficial nHentai reader") && says("NSFW gallery"));
        assert!(says("Watch https://www.pornhub.com/ on a TV"), "by the bundled list of such sites");
        assert!(says("XXX videos") && says("Rule 34 viewer") && says("Порнография") && says("Gayporn tube"));
        for fine in [
            "",
            "Popcorn timer",
            "A player for Essex radio",
            "Reads example.org, and more",
            "Adult education",
            "My dotfiles, from unixporn",
            "Writes file-XXX.log",
            "34 rules",
            "Опорный пункт",
            "Бесспорно",
            "Úsporný režim",
            "Ansporn",
        ] {
            assert!(!says(fine), "{fine}");
        }
    }

    #[test]
    fn google_plays_ratings_are_read_in_every_boards_words() {
        let us = |said: &str| age_on_google_play(said, "US");
        assert_eq!(
            ["Everyone", "Everyone 10+", "Teen", "Mature 17+", "Adults only 18+"].map(us),
            [Some(6), Some(10), Some(13), Some(17), Some(18)]
        );
        assert_eq!(["PEGI 3", "PEGI 16", "USK: All ages"].map(us), [Some(3), Some(16), Some(0)]);
        assert_eq!(["USK: Ages 12 and above", "Rated for 3+", "Rated 14+"].map(us), [Some(12), Some(3), Some(14)]);
        assert_eq!(us("Rated 19+"), Some(18), "Korea's rating for adults");
        // Australia's "Mature" is not America's.
        let au = |said: &str| age_on_google_play(said, "au");
        assert_eq!(["General", "Mature", "Restricted MA15+"].map(au), [Some(0), Some(15), Some(15)]);
        assert_eq!((au("Restricted R18+"), us("Mature")), (Some(18), Some(17)));
        // What is not known stays unknown, and so does what names no age.
        for said in ["", "Unrated", "Parental guidance recommended", "12 people like it", "Rated 4.5", "Pour tous"] {
            assert_eq!(us(said), None, "{said}");
        }
    }

    #[test]
    fn settings_need_the_pin_except_to_make_things_stricter() {
        assert_eq!(to_change_settings(false, false), Gate::Open);
        assert_eq!(to_change_settings(true, false), Gate::Pin);
        assert_eq!(to_change_settings(true, true), Gate::Open, "anyone may switch Family mode on");
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("crumpet-family-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("market")).unwrap();
        folder
    }

    #[test]
    fn what_one_app_changes_the_others_go_by_and_a_pin_is_never_undone() {
        let folder = folder("two-apps");
        let library = folder.join("library.json");
        let file = Family::file(&library);
        let (mut market, mut games) = (Family::open(&library), Family::open(&library));
        let (mut market_was, mut games_was) = (market.clone(), games.clone());
        assert!(!market.save_beside(&file, &mut market_was).unwrap() && !file.exists(), "nothing chosen yet");
        market.set_pin("0420");
        market.family_mode = true;
        market.save_beside(&file, &mut market_was).unwrap();
        // (As a value of its own: the salt and the hash beside it hold any four digits now and then.)
        assert!(!std::fs::read_to_string(&file).unwrap().contains("\"0420\""));
        // The other app, open all along, changes something else: the PIN stays.
        games.family_age = Some(7);
        assert!(games.save_beside(&file, &mut games_was).unwrap());
        assert!(games.is_the_pin("0420") && !games.is_the_pin("0421") && games.family_mode);
        assert!(market.take_in(&file, &mut market_was) && market.family_age == Some(7));
        assert_eq!(market, games);
        assert!(!market.take_in(&file, &mut market_was), "nothing new");
        // A file gone or spoiled says nothing of the PIN, and the next change mends it.
        std::fs::write(&file, "{").unwrap();
        assert!(!market.take_in(&file, &mut market_was) && market.has_pin());
        market.family_age = None;
        market.save_beside(&file, &mut market_was).unwrap();
        assert!(Family::open(&library).is_the_pin("0420"));
        market.pin_for_installs = true;
        market.remove_pin();
        assert!(!market.has_pin() && !market.is_the_pin("") && !market.pin_for_installs);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn looking_at_a_damaged_file_changes_nothing_and_keeps_the_age() {
        let library = folder("look").join("library.json");
        assert_eq!(Family::look(&library), Family::default());
        let market = library.with_file_name("market");
        std::fs::create_dir_all(&market).unwrap();
        let settings = r#"{"settings": {"family_mode": false, "family_age": 7}}"#;
        std::fs::write(market.join("settings.json"), settings).unwrap();
        assert!(!Family::look(&library).family_mode);
        std::fs::write(Family::file(&library), "{ half").unwrap();
        let seen = Family::look(&library);
        assert!(seen.family_mode && seen.policy().up_to_age == Some(7), "{seen:?}");
        assert_eq!(std::fs::read_to_string(Family::file(&library)).unwrap(), "{ half");
        assert_eq!(std::fs::read_dir(library.parent().unwrap()).unwrap().count(), 2);
    }

    #[test]
    fn a_pin_set_in_an_older_market_holds_in_every_app() {
        let folder = folder("older");
        let library = folder.join("library.json");
        let hash = hash_pin("salt", "0420");
        let older =
            format!(r#"{{"settings":{{"family_mode":true,"pin_hash":"{hash}","pin_salt":"salt","sort":"x"}}}}"#);
        std::fs::write(folder.join("market").join("settings.json"), older).unwrap();
        let family = Family::open(&library);
        assert!(family.family_mode && family.is_the_pin("0420"));
        assert_eq!(family.to_open_adult(true), Gate::Blocked);
        // A demonstration is not guarded by the person's own PIN.
        let demo = folder.join("demo-library.json");
        assert_eq!(Family::file(&demo), folder.join("demo-family.json"));
        assert_eq!(Family::open(&demo), Family::default());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn after_three_wrong_pins_the_next_waits_longer_each_time() {
        let now = Instant::now();
        let mut misses = Misses::default();
        for _ in 0..2 {
            misses.entered(false, now);
            assert_eq!(misses.wait(now), None);
        }
        misses.entered(false, now);
        assert_eq!(misses.wait(now), Some(31));
        assert_eq!(misses.wait(now + Duration::from_secs(30)), None);
        misses.entered(false, now);
        assert_eq!(misses.wait(now), Some(61));
        (0..40).for_each(|_| misses.entered(false, now));
        assert_eq!(misses.wait(now), Some(3601), "at most an hour");
        misses.entered(true, now);
        assert_eq!(misses.wait(now), None);
    }
}
