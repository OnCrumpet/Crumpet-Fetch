//! The kinds of app there are, as a store's list of categories has them.
//!
//! The home page's rows are recommendations: what was made for this device, the names
//! everyone knows, what is popular at a source this week. A list of categories is a
//! different thing. It answers "what is there to watch" or "show me the games", so
//! each entry is a plain kind of app under the name other stores give it (Flathub's
//! Games and Audio & Video, the Video, Music, Games and Shopping of a TV's own store),
//! and choosing one shows everything of that kind: the hand-kept names first, then
//! all that the sources file under it.

use crate::essentials;
use crate::model::{AppSummary, SourceKind};
use crate::platform::{FormFactor, Platform};
use crate::source::web;

pub struct Category {
    /// Its name, as shown.
    pub title: &'static str,
    /// What the hand-kept lists call it (see [`essentials::Essential::shelf`]).
    pub key: &'static str,
    /// What is in it, in a line, as shown.
    pub about: &'static str,
    /// Flathub's lists of it, as paths under its `collection/`.
    pub flathub: &'static [&'static str],
    /// What apps of the kind say of themselves on Flathub (their name, line or
    /// keywords), for a kind it has no list of, or a short one.
    pub words: &'static [&'static str],
    /// Offered on a TV: what is used from the sofa.
    tv: bool,
}

/// Every category, in the order they are shown: what people watch, hear and play
/// first, then what they do, then what they work with.
///
/// Drawn from what the sources themselves file apps under, counted on 2026-12-28:
/// Flathub's 3,493 apps, Debian's 2,062, F-Droid's 5,184 and IzzyOnDroid's 1,406,
/// OpenStore's, and the lists of the Snap Store and Google Play. Each is a kind that
/// at least two of them have a name for. (Google's Beauty, Events, Home, Lifestyle and
/// Parenting are Google's alone, or nobody's idea of one thing.)
pub const ALL: [Category; 28] = [
    Category {
        title: "Video",
        key: "video",
        about: "Films, series, live TV and players for what you have.",
        flathub: &[
            "category/AudioVideo/subcategories?subcategory=Video&",
            "category/AudioVideo/subcategories?subcategory=TV&",
        ],
        words: &[],
        tv: true,
    },
    Category {
        title: "Music",
        key: "music",
        about: "Music, radio and podcasts to listen to.",
        flathub: &[
            "category/AudioVideo/subcategories?subcategory=Audio&",
            "category/AudioVideo/subcategories?subcategory=Music&",
        ],
        words: &[],
        tv: true,
    },
    Category {
        title: "Games",
        key: "games",
        about: "Games of every kind, and what starts them.",
        flathub: &["category/Game?"],
        words: &[],
        tv: true,
    },
    Category {
        title: "Chat and social",
        key: "chat",
        about: "Messages, calls, email and social networks.",
        flathub: &[
            "category/Network/subcategories?subcategory=Chat&",
            "category/Network/subcategories?subcategory=InstantMessaging&",
            "category/Network/subcategories?subcategory=Email&",
            "category/Network/subcategories?subcategory=VideoConference&",
        ],
        words: &[],
        tv: true,
    },
    // Asked for by what the apps say of themselves: freedesktop's ArtificialIntelligence
    // holds one app on Flathub, and its search 28.
    Category {
        title: "AI tools",
        key: "ai",
        about: "Assistants to ask, and models that run on your own device.",
        flathub: &["category/Utility/subcategories?subcategory=ArtificialIntelligence&"],
        words: &["ai", "llm", "ai assistant"], // (not shown)
        tv: true,
    },
    Category {
        title: "News and weather",
        key: "news",
        about: "Newspapers, feeds and the forecast.",
        flathub: &[
            "category/Network/subcategories?subcategory=News&",
            "category/Network/subcategories?subcategory=Feed&",
        ],
        words: &["weather"],
        tv: true,
    },
    Category {
        title: "Books and comics",
        key: "reading",
        about: "Books, comics and audiobooks, and apps to read them in.",
        flathub: &["category/Office/subcategories?subcategory=Literature&"],
        words: &["ebook", "comics", "manga"],
        tv: true,
    },
    Category {
        title: "Shopping",
        key: "shopping",
        about: "Shops, prices and shopping lists.",
        flathub: &[],
        words: &[],
        tv: true,
    },
    Category {
        title: "Maps and travel",
        key: "travel",
        about: "Maps, public transport and trips.",
        flathub: &[
            "category/Education/subcategories?subcategory=Maps&",
            "category/Utility/subcategories?subcategory=Maps&",
            "category/Science/subcategories?subcategory=Maps&",
        ],
        words: &["maps", "travel"],
        tv: true,
    },
    Category {
        title: "Food and drink",
        key: "food",
        about: "Recipes, restaurants and delivery.",
        flathub: &[],
        words: &["recipes", "cooking"],
        tv: true,
    },
    Category {
        title: "Money",
        key: "finance",
        about: "Budgets, banking and investments.",
        flathub: &[
            "category/Office/subcategories?subcategory=Finance&",
            "category/Utility/subcategories?subcategory=Finance&",
        ],
        words: &[],
        tv: false,
    },
    // Exercise, sleep, medication and the like: freedesktop's HealthFitness, and a
    // category at Snap, F-Droid, Google Play, Apple and Microsoft. Mostly filled on a
    // phone; hidden where nothing fills it.
    Category {
        title: "Health and fitness",
        key: "health",
        about: "Exercise, sleep, food diaries and medicine.",
        // (What freedesktop calls Sports is, on Flathub, training: wger, Workouts, Feeel.)
        flathub: &["category/Education/subcategories?subcategory=Sports&"],
        words: &["fitness", "health"],
        tv: false,
    },
    // (Not "Sports": that is a kind of game, and a page is found by its title.)
    Category {
        title: "Sports and scores",
        key: "scores",
        about: "Live sport, scores and news of your teams.",
        flathub: &[],
        words: &[],
        tv: true,
    },
    Category {
        title: "Web browsers",
        key: "browsers",
        about: "Ways to see the web.",
        flathub: &["category/Network/subcategories?subcategory=WebBrowser&"],
        words: &[],
        tv: true,
    },
    Category {
        title: "Office",
        key: "office",
        about: "Documents, spreadsheets, slides and PDFs.",
        flathub: &["category/Office?"],
        words: &[],
        tv: false,
    },
    Category {
        title: "Notes and planning",
        key: "planning",
        about: "Notes, to-do lists, calendars and contacts.",
        flathub: &[
            "category/Office/subcategories?subcategory=Calendar&",
            "category/Office/subcategories?subcategory=ProjectManagement&",
            "category/Office/subcategories?subcategory=ContactManagement&",
            "category/Utility/subcategories?subcategory=Calendar&",
        ],
        words: &["notes", "todo"],
        tv: false,
    },
    Category {
        title: "Photo and video editing",
        key: "photos",
        about: "Look at pictures, and edit photos and video.",
        flathub: &[
            "category/Graphics/subcategories?subcategory=Photography&",
            "category/Graphics/subcategories?subcategory=Viewer&",
            "category/AudioVideo/subcategories?subcategory=AudioVideoEditing&",
            "category/AudioVideo/subcategories?subcategory=Recorder&",
        ],
        words: &[],
        tv: true,
    },
    Category {
        title: "Art and design",
        key: "graphics",
        about: "Drawing, painting, 3D and design.",
        flathub: &["category/Graphics?"],
        words: &[],
        tv: true,
    },
    Category {
        title: "Audio and music making",
        key: "studio",
        about: "Record, edit and compose.",
        flathub: &[
            "category/AudioVideo/subcategories?subcategory=Midi&",
            "category/AudioVideo/subcategories?subcategory=Sequencer&",
            "category/AudioVideo/subcategories?subcategory=AudioVideoEditing&",
            "category/AudioVideo/subcategories?subcategory=Mixer&",
            "category/AudioVideo/subcategories?subcategory=Recorder&",
        ],
        words: &[],
        tv: false,
    },
    Category {
        title: "Education and reference",
        key: "learning",
        about: "Courses, languages, dictionaries and encyclopedias.",
        flathub: &["category/Education?"],
        words: &[],
        tv: true,
    },
    Category {
        title: "Science and engineering",
        key: "science",
        about: "Astronomy, maths, electronics, CAD and 3D printing.",
        flathub: &[
            "category/Science?",
            "category/Education/subcategories?subcategory=Science&",
            "category/Education/subcategories?subcategory=Math&",
        ],
        words: &["cad"],
        tv: false,
    },
    Category {
        title: "Files and sharing",
        key: "files",
        about: "Move, sync, back up and unpack files.",
        flathub: &[
            "category/Network/subcategories?subcategory=FileTransfer&",
            "category/Network/subcategories?subcategory=P2P&",
            "category/Utility/subcategories?subcategory=FileTools&",
            "category/Utility/subcategories?subcategory=Archiving&",
            "category/System/subcategories?subcategory=FileManager&",
        ],
        words: &["backup"],
        tv: true,
    },
    Category {
        title: "Privacy and security",
        key: "privacy",
        about: "Passwords, VPNs and encryption.",
        flathub: &[
            "category/Utility/subcategories?subcategory=Security&",
            "category/Network/subcategories?subcategory=Security&",
            "category/System/subcategories?subcategory=Security&",
        ],
        words: &["vpn", "encryption"],
        tv: true,
    },
    Category {
        title: "Themes and wallpapers",
        key: "themes",
        about: "Wallpapers, icons, launchers and other looks.",
        flathub: &[],
        words: &["wallpaper", "theme"],
        tv: false,
    },
    Category {
        title: "Accessibility",
        key: "access",
        about: "Screen readers, speech, captions and easier controls.",
        flathub: &["category/Utility/subcategories?subcategory=Accessibility&"],
        words: &["text to speech"], // (not shown)
        tv: false,
    },
    // Nobody writes code from the sofa.
    Category {
        title: "Developer tools",
        key: "develop",
        about: "Editors, terminals and tools for writing software.",
        flathub: &["category/Development?"],
        words: &[],
        tv: false,
    },
    Category {
        title: "Utilities",
        key: "utilities",
        about: "Small tools, and care for the device itself.",
        flathub: &["category/Utility?", "category/System?"],
        words: &[],
        tv: true,
    },
    // Whole systems to put on a computer, which their makers give away as images:
    // filled by recipes, and fetched by torrent from the makers' own sites.
    Category {
        title: "Operating systems",
        key: "systems",
        about: "Whole systems to put on a computer, from their makers.",
        flathub: &[],
        words: &[],
        tv: false,
    },
];

/// Names that categories went by before some were divided, which recipes, plugins and a
/// client that remembers where it was may still use.
const FORMER: [(&str, &str); 3] =
    [("News and reading", "news"), ("Photos and graphics", "graphics"), ("Education and science", "learning")];

pub mod map;

/// A kind of game: the one category with a second level, because every store has one
/// for games and they agree closely (freedesktop's game categories, Apple's 16,
/// Google's 17, Microsoft's 20 genres, F-Droid's game kinds, GOG's genres, Steam's
/// genre tags). Emulators and launchers stand apart from the games they start (see
/// [`is_no_game`]).
pub struct GameKind {
    pub title: &'static str,
    pub key: &'static str,
    /// What is in it, in a line, as shown.
    pub about: &'static str,
}

/// Every kind of game, in the order they are shown.
///
/// [Steam's tags, counted on 2026-12-28: 24,654 games of horror, 16,575 of survival,
/// 13,179 visual novels, 87,818 casual; Epic and GOG have fighting beside them.]
pub const GAME_KINDS: [GameKind; 19] = [
    GameKind { title: "Action", key: "action", about: "Fast fingers and quick fights." },
    GameKind { title: "Adventure", key: "adventure", about: "Worlds to explore and mysteries to solve." },
    GameKind { title: "Arcade and platform", key: "arcade", about: "Jump, dodge and beat the high score." },
    GameKind { title: "Puzzle and word", key: "puzzle", about: "Something for the brain, a level at a time." },
    GameKind { title: "Board and card", key: "board", about: "Chess, solitaire and the rest of the games shelf." },
    GameKind { title: "Role-playing", key: "rpg", about: "Become someone else, and grow stronger." },
    GameKind { title: "Shooter", key: "shooter", about: "Aim well, alone or against others." },
    GameKind { title: "Strategy", key: "strategy", about: "Think ahead, build up and outwit." },
    GameKind { title: "Simulation", key: "simulation", about: "Run a farm, a city or an aeroplane." },
    GameKind { title: "Racing", key: "racing", about: "Cars, bikes and karts against the clock." },
    GameKind { title: "Sports", key: "sports", about: "Football, golf, tennis and more to play." },
    GameKind { title: "Fighting", key: "fighting", about: "One against one, blow for blow." },
    GameKind { title: "Horror", key: "horror", about: "For playing with the lights on." },
    GameKind { title: "Survival", key: "survival", about: "Gather, build and make it through the night." },
    GameKind { title: "Story and visual novels", key: "novel", about: "Stories to read, and to steer." },
    GameKind { title: "Casual", key: "casual", about: "Easy to start, and easy to put down." },
    GameKind { title: "Kids and family", key: "kids", about: "Games for children, and to play together." },
    GameKind { title: "Emulators", key: "emulators", about: "Play games made for older consoles and computers." },
    GameKind {
        title: "Launchers and game tools",
        key: "launchers",
        about: "What starts, sorts and improves your games.",
    },
];

/// Is what is filed under this kind of game no game itself, but something that starts
/// others: an emulator, or a launcher?
pub fn is_no_game(kind: Option<&str>) -> bool {
    matches!(kind, Some("emulators" | "launchers"))
}

/// The home page's rows of kinds, each a named group of categories: "Music and video"
/// is two of them. A row and a category that mean the same have the same name.
pub const ROWS: [(&str, &[&str]); 7] = [
    ("Web browsers", &["browsers"]),
    ("Music and video", &["video", "music"]),
    ("Chat and social", &["chat"]),
    ("Games", &["games"]),
    ("Work and create", &["office", "graphics"]),
    ("Utilities", &["utilities"]),
    ("Developer tools", &["develop"]),
];

/// The categories a home row (or the bundled index, which files apps by row) holds.
pub fn row_keys(row: &str) -> &'static [&'static str] {
    ROWS.iter().find(|(title, _)| *title == row).map(|(_, keys)| *keys).unwrap_or(&[])
}

/// The category with this key.
pub fn by_key(key: &str) -> Option<&'static Category> {
    ALL.iter().find(|category| category.key == key)
}

/// Every key a hand-kept list may file an app under.
pub fn keys() -> Vec<&'static str> {
    ALL.iter().map(|category| category.key).collect()
}

/// The category of this name, or of a name it had before.
pub fn find(title: &str) -> Option<&'static Category> {
    ALL.iter().find(|category| category.title == title).or_else(|| {
        let (_, key) = FORMER.iter().find(|(former, _)| *former == title)?;
        by_key(key)
    })
}

/// The category a listed website belongs in: the one it names, or the usual one for what
/// the site is for.
pub(crate) fn key_of_site(site: &web::Site) -> &'static str {
    if let Some(named) = by_key(&site.category) {
        return named.key;
    }
    match site.kind.as_str() {
        "watch" => "video",
        "listen" => "music",
        "play" => "games",
        "social" => "chat",
        "read" => "news",
        "shop" => "shopping",
        _ => "utilities",
    }
}

impl Category {
    /// Is it offered on this kind of device at all?
    pub fn suits(&self, platform: &Platform) -> bool {
        self.tv || platform.form_factor != FormFactor::Tv
    }

    /// The apps and websites of this kind that the lists know by name, in the version
    /// this device can use: the most used first, by what the stores count, and then those
    /// nobody has a number for, by name. Costs no network requests.
    pub fn known(
        &self,
        sources: &[SourceKind],
        platform: &Platform,
        charts: &crate::charts::Charts,
    ) -> Vec<AppSummary> {
        let list = essentials::all();
        let mut apps: Vec<(f32, AppSummary)> = list
            .iter()
            .filter(|app| app.suits_device(platform) && app.shelf() == self.key)
            .filter_map(|app| Some((charts.of_known(app).score, app.here(sources, platform)?)))
            .collect();
        if sources.contains(&SourceKind::Web) {
            // A site the list names is already there, as whatever suits this device best.
            let named: std::collections::HashSet<&str> =
                list.iter().flat_map(|app| &app.ids).filter_map(|id| id.strip_prefix("web:")).collect();
            apps.extend(
                web::sites()
                    .iter()
                    .filter(|site| !site.adult && !named.contains(site.host.as_str()) && key_of_site(site) == self.key)
                    .map(|site| (charts.of_site(&site.host).score, web::summary_of(&site.host))),
            );
        }
        apps.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
        let mut seen = std::collections::HashSet::new();
        apps.into_iter().map(|(_, app)| app).filter(|app| seen.insert(app.id.to_string())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::Charts;

    #[test]
    fn health_and_the_kinds_of_game_are_kept_apart_from_the_rest() {
        assert!(find("Health and fitness").is_some_and(|c| c.key == "health" && by_key("health").is_some()));
        let keys: Vec<&str> = GAME_KINDS.iter().map(|k| k.key).collect();
        let mut once = keys.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), keys.len());
        assert!(keys.iter().all(|key| by_key(key).is_none()), "a kind of game is not a category");
        // A page is found by its title, so no two may share one.
        assert!(GAME_KINDS.iter().all(|kind| find(kind.title).is_none()));
        assert!(is_no_game(Some("emulators")) && is_no_game(Some("launchers")));
        assert!(!is_no_game(Some("horror")) && !is_no_game(None));
    }

    #[test]
    fn every_category_is_one_plain_kind_of_app() {
        let titles: Vec<&str> = ALL.iter().map(|c| c.title).collect();
        let mut once = titles.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), titles.len());
        // Not the home page's recommendations, and not where an app comes from.
        for not_a_kind in ["Most popular", "Made for TV", "Web apps", "Popular on Flathub", "Arch User Repository"] {
            assert!(find(not_a_kind).is_none(), "{not_a_kind}");
        }
        for wanted in ["Video", "Music", "Games", "Office"] {
            assert!(find(wanted).is_some(), "{wanted}");
        }
    }

    /// Recipes and plugins name a category by its title, as it was when they were made.
    #[test]
    fn a_category_is_still_found_by_a_name_it_had_before() {
        for (former, key) in FORMER {
            assert!(ALL.iter().all(|category| category.title != former), "{former} is in use");
            assert_eq!(find(former).map(|category| category.key), Some(key));
        }
        assert!(find("Something else").is_none());
    }

    #[test]
    fn every_category_and_kind_of_game_says_what_is_in_it() {
        let said = ALL.iter().map(|c| c.about).chain(GAME_KINDS.iter().map(|k| k.about));
        assert!(said.clone().all(|line| line.ends_with('.') && line.len() <= 60));
        let mut once: Vec<&str> = said.collect();
        let count = once.len();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), count);
    }

    #[test]
    fn the_known_names_are_each_in_the_category_people_would_look_in() {
        let desktop = Platform::preset("linux-x64-debian").unwrap();
        let sources = [SourceKind::Flathub, SourceKind::Web];
        let names = |title: &str| -> Vec<String> {
            find(title).unwrap().known(&sources, &desktop, &Charts::bundled()).into_iter().map(|app| app.name).collect()
        };
        let has = |title: &str, name: &str| names(title).iter().any(|n| n == name);
        assert!(has("Video", "Netflix") && has("Video", "VLC") && has("Video", "IMDb"));
        assert!(has("Sports and scores", "Sportsnet") && !has("Video", "Sportsnet"));
        assert!(has("Music", "Spotify") && has("Music", "Bandcamp") && !has("Video", "Spotify"));
        assert!(has("Games", "Steam") && has("Games", "Lichess"));
        assert!(has("Chat and social", "Discord") && has("Chat and social", "Mastodon"));
        assert!(has("News and weather", "Reuters") && has("News and weather", "AccuWeather"));
        assert!(has("Education and reference", "Wikipedia") && has("Books and comics", "Calibre"));
        assert!(has("AI tools", "ChatGPT") && !has("Office", "ChatGPT"));
        assert!(has("Maps and travel", "Google Maps") && has("Food and drink", "Uber Eats") && has("Money", "PayPal"));
        assert!(has("Notes and planning", "Obsidian") && has("Files and sharing", "LocalSend"));
        assert!(has("Privacy and security", "KeePassXC") && has("Audio and music making", "Audacity"));
        assert!(has("Photo and video editing", "Kdenlive") && !has("Video", "Kdenlive"));
        assert!(has("Shopping", "Amazon") && has("Shopping", "eBay"));
        assert!(has("Web browsers", "Firefox"));
        assert!(has("Office", "LibreOffice") && !has("Office", "GIMP"));
        assert!(has("Art and design", "GIMP"));
        assert!(has("Developer tools", "Visual Studio Code"));
        assert!(has("Utilities", "Flatseal") && !has("Utilities", "Amazon"));
        // Nothing is in two categories.
        let mut all: Vec<String> = ALL.iter().flat_map(|c| names(c.title)).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);

        // A TV is offered what suits a TV: no office suite among its names, no code.
        let mut tv = desktop.clone();
        tv.form_factor = FormFactor::Tv;
        assert!(!find("Developer tools").unwrap().suits(&tv) && find("Developer tools").unwrap().suits(&desktop));
        assert!(!find("Office").unwrap().suits(&tv) && find("Sports and scores").unwrap().suits(&tv));
        assert!(find("Video").unwrap().known(&sources, &tv, &Charts::bundled()).len() > 10);
    }
}
