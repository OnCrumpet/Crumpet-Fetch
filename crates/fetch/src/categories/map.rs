//! What each source calls a kind of app, as Crumpet Market's categories (and, for games, their
//! kinds). Every store files apps under a list of its own; Crumpet Market regroups them, as
//! GNOME Software regroups freedesktop's, and asks no one to file again.
//!
//! The lists were read from each store's published list on 2026-12-03: freedesktop's
//! menu specification, Snap's `/v2/snaps/categories`, F-Droid's `categories.yml`,
//! Microsoft's category and genre tables, Google Play's and Apple's lists, GOG's
//! catalogue genres, Steam's genres. A name not here files nothing: it stays a tag,
//! for "similar apps".

/// Where a source's own word for a kind of app puts it: a category's key, and for a
/// game, its kind (a key of `GAME_KINDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filed {
    pub category: Option<&'static str>,
    pub game: Option<&'static str>,
}

const fn category(key: &'static str) -> Filed {
    Filed { category: Some(key), game: None }
}

const fn game(kind: &'static str) -> Filed {
    Filed { category: Some("games"), game: Some(kind) }
}

const NOTHING: Filed = Filed { category: None, game: None };

/// Lower case, and "&", "+" and "and" all the same, so that "Photo & Video",
/// "Photo + video" and "photo-and-video" read alike.
fn plain(name: &str) -> String {
    let lower = name.trim().to_lowercase().replace(['-', '_'], " ");
    lower.replace(" & ", " and ").replace(" + ", " and ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The kind of a game, from any store's word for it: genres and game tags read much
/// the same everywhere ("Role Playing", "Role-playing", "RPG", "GAME_ROLE_PLAYING").
pub fn game_kind(name: &str) -> Option<&'static str> {
    let word = plain(name);
    let word = word.strip_prefix("game ").unwrap_or(&word);
    let word = word.strip_suffix(" game").unwrap_or(word);
    Some(match word {
        "action" | "action and adventure" | "action adventure" | "hack and slash" => "action",
        "fighting" | "beat em up" => "fighting",
        "survival" => "survival",
        "horror" | "survival horror" | "psychological horror" => "horror",
        "adventure" | "point and click" => "adventure",
        "visual novel" | "interactive fiction" => "novel",
        "casual" | "hidden object" | "idler" => "casual",
        "arcade" | "platformer" | "classics" | "music" | "rhythm" => "arcade",
        "puzzle" | "logic" | "blocks" | "word" | "trivia" | "puzzle and trivia" => "puzzle",
        "board" | "card" | "dice" | "party" | "card and board" | "board game" | "card game" => "board",
        "role playing" | "role playing game" | "rpg" | "roleplaying" | "jrpg" => "rpg",
        "shooter" | "fps" | "first person shooter" | "shoot em up" => "shooter",
        "strategy"
        | "tactical"
        | "turn based"
        | "real time"
        | "rts"
        | "turn based strategy"
        | "real time strategy"
        | "tower defense"
        | "multi player online battle arena"
        | "moba" => "strategy",
        "simulation" | "building" | "managerial" | "city builder" => "simulation",
        "racing" | "racing and flying" | "driving" => "racing",
        "sports" | "sport" => "sports",
        "kids" | "family" | "educational" | "family and kids" | "kidsgame" => "kids",
        "tools" | "helper" | "launcherstore" | "gametool" => "launchers",
        "emulator" | "emulators" | "emulation" => "emulators",
        _ => return None,
    })
}

/// freedesktop's categories (`.desktop` files, AppStream: Flathub and the system's
/// packages) as up to two of Crumpet Market's, the most telling first: a narrow category
/// ("WebBrowser") says more than a main one ("Network"). A game also gets its kind.
pub fn freedesktop<S: AsRef<str>>(names: &[S]) -> (Vec<&'static str>, Option<&'static str>) {
    let narrow = |name: &str| -> Option<&'static str> {
        Some(match name {
            "webbrowser" => "browsers",
            "chat" | "instantmessaging" | "email" | "videoconference" | "ircclient" | "telephony" => "chat",
            "artificialintelligence" => "ai",
            "news" | "feed" => "news",
            "literature" | "spirituality" => "reading",
            "maps" => "travel",
            "sports" => "health",
            "music" | "tuner" | "audio" => "music",
            "video" | "tv" => "video",
            "midi" | "mixer" | "sequencer" => "studio",
            "photography" => "photos",
            "2dgraphics" | "vectorgraphics" | "rastergraphics" | "3dgraphics" | "publishing" => "graphics",
            "wordprocessor" | "spreadsheet" | "presentation" | "flowchart" | "chart" | "scanning" | "ocr" => "office",
            "calendar" | "contactmanagement" | "projectmanagement" => "planning",
            "finance" => "finance",
            "geography" | "languages" | "dictionary" => "learning",
            "math" | "astronomy" | "biology" | "chemistry" | "geology" | "physics" | "engineering" | "electronics"
            | "hamradio" | "robotics" | "datavisualization" | "numericalanalysis" | "medicalsoftware" => "science",
            "ide" | "debugger" | "guidesigner" | "profiling" | "revisioncontrol" | "translation" | "building"
            | "webdevelopment" => "develop",
            "filemanager" | "filetools" | "filetransfer" | "p2p" | "archiving" | "compression" | "discburning" => {
                "files"
            }
            "security" => "privacy",
            "accessibility" => "access",
            "desktopsettings" | "screensaver" => "themes",
            "terminalemulator" | "monitor" | "calculator" | "clock" | "packagemanager" | "remoteaccess" => "utilities",
            "exercise" | "medication" | "mindfulness" | "nutrition" | "sleep" | "careprovider" => "health",
            _ => return None,
        })
    };
    let main = |name: &str| -> Option<&'static str> {
        Some(match name {
            "audiovideo" => "video",
            "development" => "develop",
            "education" => "learning",
            "science" => "science",
            "game" => "games",
            "graphics" => "graphics",
            "network" | "utility" | "system" | "settings" => "utilities",
            "office" => "office",
            "healthfitness" => "health",
            _ => return None,
        })
    };
    // Flathub's search writes them in lower case ("audiovideo"), the rest as the
    // specification does ("AudioVideo").
    let names: Vec<String> = names.iter().map(|name| name.as_ref().to_lowercase()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let is_game = names.contains(&"game");
    let mut found: Vec<&'static str> = Vec::new();
    // A game is a game first, whatever else it is filed under.
    if is_game {
        found.push("games");
    }
    let says = |name: &str| names.contains(&name);
    let mut said: Vec<&'static str> = names.iter().filter_map(|name| narrow(name)).collect();
    // What edits or records is no player, whatever else it is filed under: Kdenlive with
    // the video editors and not with Netflix, Audacity with the studios. (VLC records too,
    // and a mixing desk for DJs is a "Player": what plays stays where it was.)
    let edits = says("audiovideoediting") || (says("recorder") && !says("player"));
    if edits || said.contains(&"studio") {
        let sound = said.contains(&"studio") || (says("audio") && !says("video"));
        said.retain(|key| !matches!(*key, "music" | "video"));
        said.insert(0, if sound { "studio" } else { "photos" });
    }
    // A viewer of pictures; Okular, one of documents, is filed under Office as well.
    if says("graphics") && says("viewer") && !says("office") {
        said.push("photos");
    }
    // A subject taught (geometry, the planets) is for school as well as for the lab.
    if says("education") && (is_game || !said.is_empty()) {
        said.push("learning");
    }
    for key in said {
        if !found.contains(&key) {
            found.push(key);
        }
    }
    if found.is_empty() {
        for name in &names {
            if let Some(key) = main(name).filter(|key| !found.contains(key)) {
                found.push(key);
            }
        }
    }
    found.truncate(2);
    // What starts, sells or runs other games comes before any kind: Prism Launcher is
    // filed under ActionGame, AdventureGame and Simulation too, and Supermodel, an
    // emulator, under ArcadeGame. [Seen on Flathub on 2026-12-24. Some say it nowhere:
    // ScummVM and the Modrinth App are filed as adventure and action games.]
    // [RetroDECK, a set of emulators, is a PackageManager too: an emulator first.]
    const TOOLS: [&str; 3] = ["launcherstore", "gametool", "packagemanager"]; // (not shown)
    let kind = if is_game && says("emulator") {
        Some("emulators")
    } else if is_game && names.iter().any(|name| TOOLS.contains(name)) {
        Some("launchers")
    } else if is_game {
        names.iter().find_map(|name| match *name {
            "actiongame" => Some("action"),
            "adventuregame" => Some("adventure"),
            "arcadegame" => Some("arcade"),
            "boardgame" | "cardgame" => Some("board"),
            "blocksgame" | "logicgame" => Some("puzzle"),
            "kidsgame" => Some("kids"),
            "roleplaying" => Some("rpg"),
            "shooter" => Some("shooter"),
            "simulation" => Some("simulation"),
            "sportsgame" => Some("sports"),
            "strategygame" => Some("strategy"),
            _ => None,
        })
    } else {
        None
    };
    (found, kind)
}

/// The Snap Store's 20 categories.
pub fn snap(name: &str) -> Filed {
    match name {
        "art-and-design" => category("graphics"),
        "photo-and-video" => category("photos"),
        "books-and-reference" => category("reading"),
        "news-and-weather" => category("news"),
        "development" | "server-and-cloud" => category("develop"),
        "education" => category("learning"),
        "science" => category("science"),
        "entertainment" => category("video"),
        "finance" => category("finance"),
        "productivity" => category("office"),
        "games" => category("games"),
        "health-and-fitness" => category("health"),
        "music-and-audio" => category("music"),
        "personalisation" => category("themes"),
        "security" => category("privacy"),
        "social" => category("chat"),
        "devices-and-iot" | "utilities" => category("utilities"),
        // "featured" is the store's own pick, not a kind of app.
        _ => NOTHING,
    }
}

/// OpenStore's 22 categories.
pub fn openstore(name: &str) -> Filed {
    match name {
        "Accessibility" => category("access"),
        "Books & Comics" => category("reading"),
        "Business & Finance" => category("finance"),
        "Communication & Social" => category("chat"),
        "Developer Tools" => category("develop"),
        "Education & Reference" => category("learning"),
        "Entertainment" | "Media & Video" => category("video"),
        "Food & Drink" => category("food"),
        "Games" => category("games"),
        "Graphics" => category("graphics"),
        "Health & Fitness" => category("health"),
        "Music & Audio" => category("music"),
        "News & Magazines" => category("news"),
        "Personalisation" => category("themes"),
        "Productivity" => category("office"),
        "Science & Engineering" => category("science"),
        "Shopping" => category("shopping"),
        "Sports" => category("scores"),
        "Travel & Weather" => category("travel"),
        "Utilities" => category("utilities"),
        // ("Lifestyle" is whatever its makers thought it was.)
        _ => NOTHING,
    }
}

/// F-Droid's categories (118 on 2026-12-28, `config/categories.yml` in fdroiddata), and
/// those of IzzyOnDroid, which keeps the shorter list F-Droid had before.
pub fn fdroid(name: &str) -> Filed {
    if let Some(kind) = game_kind(name) {
        // Its game kinds are named "Action Game", "Puzzle Game" and so on.
        if plain(name).ends_with(" game") || ["Dice", "Visual Novel"].contains(&name) {
            return game(kind);
        }
    }
    match name {
        "Games" => category("games"),
        "Emulator" => game("emulators"),
        "Game Helper" => game("launchers"),
        "Browser" => category("browsers"),
        "Email" | "Forum" | "Messaging" | "Phone & SMS" | "Social Network" | "Voice & Video Chat" => category("chat"),
        "AI Chat" => category("ai"),
        "News" | "Weather" => category("news"),
        "Audiobook" | "Ebook Reader" | "Reading" | "Religion" => category("reading"),
        "Location Tracker & Sharer" | "Navigation" | "Public Transport" => category("travel"),
        "Food" | "Recipe Manager" => category("food"),
        "Finance Manager" | "Money" | "Wallet" => category("finance"),
        "Ambient Sound" | "Lyrics" | "Podcast" | "Radio" => category("music"),
        "Music Practice Tool" | "Recorder" => category("studio"),
        "Cast" | "Local Media Player" | "Multimedia" | "Online Media Player" => category("video"),
        "Camera" | "Gallery" => category("photos"),
        "Draw" | "Graphics" => category("graphics"),
        "OCR" | "Office" | "Text Editor" | "Writing" => category("office"),
        "Calendar & Agenda" | "Contact" | "Inventory" | "Note" | "Schedule" | "Task" | "Time Tracker" => {
            category("planning")
        }
        "Science & Education" | "Translation & Dictionary" => category("learning"),
        "Code & Forge" | "Development" => category("develop"),
        "Covid" | "Diet" | "Digital Wellbeing" | "Habit Tracker" | "Health Manager" | "Medication" | "Meditation"
        | "Mental Health" | "Sports & Health" | "Workout" => category("health"),
        "Market & Price" | "Shopping List" => category("shopping"),
        "Cloud Storage & File Sync" | "Download" | "File Manager" | "File Transfer" => category("files"),
        "DNS & Hosts"
        | "File Encryption & Vault"
        | "Firewall"
        | "Password & 2FA"
        | "Security"
        | "Text Encryption"
        | "VPN & Proxy" => category("privacy"),
        "Icon Pack" | "Launcher" | "Theming" | "Wallpaper" => category("themes"),
        "Accessibility" | "Speech Recognizer" | "Text to Speech" => category("access"),
        "Alarm Clock"
        | "App Manager"
        | "App Store & Updater"
        | "Automation"
        | "Battery"
        | "Bookmark"
        | "Calculator"
        | "Clipboard"
        | "Clock"
        | "Connectivity"
        | "Emergency Action"
        | "Flashlight"
        | "Internet"
        | "Keyboard & IME"
        | "Network Analyzer"
        | "Notification"
        | "Pass Wallet"
        | "Push"
        | "Remote Access"
        | "Remote Controller"
        | "Stopwatch"
        | "System"
        | "Time"
        | "Timer"
        | "Unit Convertor"
        | "Volume"
        | "Xposed" => category("utilities"),
        _ => NOTHING,
    }
}

/// Google Play's 32 app and 17 game categories, by the ids in its addresses
/// (`/store/apps/category/VIDEO_PLAYERS`).
pub fn play(id: &str) -> Filed {
    if let Some(genre) = id.strip_prefix("GAME_") {
        // Casino games are gambling, which Crumpet Market never recommends.
        return match genre {
            "CASINO" => NOTHING,
            other => game_kind(other).map(game).unwrap_or(category("games")),
        };
    }
    match id {
        "GAME" => category("games"),
        "ART_AND_DESIGN" => category("graphics"),
        "AUTO_AND_VEHICLES" | "MAPS_AND_NAVIGATION" | "TRAVEL_AND_LOCAL" => category("travel"),
        "BOOKS_AND_REFERENCE" | "COMICS" => category("reading"),
        "BUSINESS" | "PRODUCTIVITY" => category("office"),
        "COMMUNICATION" | "DATING" | "SOCIAL" => category("chat"),
        "EDUCATION" => category("learning"),
        "ENTERTAINMENT" | "VIDEO_PLAYERS" => category("video"),
        "FINANCE" => category("finance"),
        "FOOD_AND_DRINK" => category("food"),
        "HEALTH_AND_FITNESS" | "MEDICAL" => category("health"),
        "LIBRARIES_AND_DEMO" => category("develop"),
        "MUSIC_AND_AUDIO" => category("music"),
        "NEWS_AND_MAGAZINES" | "WEATHER" => category("news"),
        "PERSONALIZATION" => category("themes"),
        "PHOTOGRAPHY" => category("photos"),
        "SHOPPING" => category("shopping"),
        "SPORTS" => category("scores"),
        "TOOLS" => category("utilities"),
        // Beauty, events, home, lifestyle and parenting: Google's alone.
        _ => NOTHING,
    }
}

/// Apple's categories and game subcategories, by name, as its lookup gives them
/// ("Graphics & Design").
pub fn apple(name: &str) -> Filed {
    match plain(name).as_str() {
        "games" => category("games"),
        "books" | "reference" => category("reading"),
        "magazines and newspapers" | "news" | "weather" => category("news"),
        "business" | "productivity" => category("office"),
        "finance" => category("finance"),
        "developer tools" => category("develop"),
        "education" => category("learning"),
        "entertainment" => category("video"),
        "food and drink" => category("food"),
        "graphics and design" => category("graphics"),
        "photo and video" => category("photos"),
        "health and fitness" | "medical" => category("health"),
        "music" => category("music"),
        "navigation" | "travel" => category("travel"),
        "utilities" => category("utilities"),
        "safari extensions" => category("browsers"),
        "shopping" => category("shopping"),
        "social networking" => category("chat"),
        // (Also the name of a kind of game, which "Games" beside it tells.)
        "sports" => category("scores"),
        "casino" => NOTHING,
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// The Microsoft Store's categories and game genres, by name ("Photo + video").
pub fn msstore(name: &str) -> Filed {
    match plain(name).as_str() {
        "games" | "gaming" => category("games"),
        "books and reference" => category("reading"),
        "news and weather" => category("news"),
        "business" | "productivity" => category("office"),
        "personal finance" => category("finance"),
        "developer tools" => category("develop"),
        "education" => category("learning"),
        "entertainment" => category("video"),
        "food and dining" => category("food"),
        "health and fitness" | "medical" => category("health"),
        "multimedia design" => category("graphics"),
        "photo and video" => category("photos"),
        "music" => category("music"),
        "navigation and maps" | "travel" => category("travel"),
        "personalization" => category("themes"),
        "security" => category("privacy"),
        "utilities and tools" => category("utilities"),
        "shopping" => category("shopping"),
        "social" => category("chat"),
        "casino" | "other" => NOTHING,
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// Steam's genres: games by kind, and the software Steam sells by category.
pub fn steam(genre: &str) -> Filed {
    match plain(genre).as_str() {
        "animation and modeling" | "design and illustration" => category("graphics"),
        "photo editing" | "video production" => category("photos"),
        "audio production" => category("studio"),
        "education" | "software training" => category("learning"),
        "game development" | "web publishing" => category("develop"),
        "utilities" => category("utilities"),
        "accounting" => category("finance"),
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// GOG's genres (all games): their kind.
pub fn gog(genre: &str) -> Filed {
    game_kind(genre).map(game).unwrap_or(category("games"))
}

/// A tag or topic someone typed for their own app (winget's tags, GitHub's topics, the
/// AUR's keywords): only the few that plainly name a kind. Anything else is noise for
/// filing, however useful for "similar apps".
pub fn word(tag: &str) -> Filed {
    match plain(tag).as_str() {
        "browser" | "web browser" => category("browsers"),
        "video player" | "media player" | "video" | "streaming" => category("video"),
        "music player" | "audio player" | "music" | "podcast" | "podcasts" => category("music"),
        "game" | "games" | "gaming" => category("games"),
        "messenger" | "chat" | "email client" | "irc" | "matrix client" | "xmpp" => category("chat"),
        "llm" | "chatgpt" | "ai assistant" | "ai chat" | "local llm" | "ollama" => category("ai"),
        "rss reader" | "feed reader" | "news" | "weather" | "weather app" => category("news"),
        "ebook reader" | "ebooks" | "manga" | "manga reader" | "comics" | "comic reader" | "audiobook" => {
            category("reading")
        }
        "maps" | "navigation" | "travel" | "openstreetmap" => category("travel"),
        "recipes" | "recipe manager" | "cooking" => category("food"),
        "personal finance" | "budget" | "budgeting" | "accounting" => category("finance"),
        "sports" | "football" => category("scores"),
        "office" | "spreadsheet" | "word processor" | "pdf viewer" => category("office"),
        "notes" | "note taking" | "todo" | "todo app" | "calendar" | "task manager" => category("planning"),
        "photo editor" | "photos" | "photo gallery" | "video editor" | "video editing" | "screen recorder" => {
            category("photos")
        }
        "image editor" | "graphics" | "drawing" | "painting" | "pixel art" => category("graphics"),
        "daw" | "audio editor" | "music production" | "synthesizer" => category("studio"),
        "ide" | "code editor" | "development" | "devtools" | "developer tools" => category("develop"),
        "file manager" | "backup" | "file sync" | "file sharing" | "file transfer" | "bittorrent"
        | "torrent client" => category("files"),
        "password manager" | "vpn" | "vpn client" | "encryption" | "2fa" | "firewall" => category("privacy"),
        "wallpaper" | "wallpapers" | "icon pack" | "theme" | "themes" => category("themes"),
        "accessibility" | "screen reader" => category("access"),
        "system monitor" | "utility" | "utilities" => category("utilities"),
        "education" | "learning" | "dictionary" => category("learning"),
        "cad" | "3d printing" | "astronomy" | "science" => category("science"),
        "fitness" | "health" => category("health"),
        _ => NOTHING,
    }
}

/// Does what a source said put an app under this category, and, when `game` is
/// named, under this kind of game?
pub fn holds(filed: Filed, key: &str, game: Option<&str>) -> bool {
    filed.category == Some(key) && game.is_none_or(|kind| filed.game == Some(kind))
}

/// Of a store's own names for kinds of app, those that `file` puts under this
/// category (and kind of game): what to ask that store for to fill a category page.
pub fn names_under<'a>(names: &[&'a str], file: impl Fn(&str) -> Filed, key: &str, game: Option<&str>) -> Vec<&'a str> {
    names.iter().copied().filter(|name| holds(file(name), key, game)).collect()
}

/// Do these freedesktop categories put an app under this category (and kind of game)?
pub fn freedesktop_holds<S: AsRef<str>>(names: &[S], key: &str, game: Option<&str>) -> bool {
    let (keys, kind) = freedesktop(names);
    keys.contains(&key) && game.is_none_or(|wanted| kind == Some(wanted))
}

/// The Snap Store's 20 categories, as `/v2/snaps/categories` listed them on 2026-12-03.
pub const SNAP: [&str; 20] = [
    "art-and-design",
    "books-and-reference",
    "development",
    "devices-and-iot",
    "education",
    "entertainment",
    "featured",
    "finance",
    "games",
    "health-and-fitness",
    "music-and-audio",
    "news-and-weather",
    "personalisation",
    "photo-and-video",
    "productivity",
    "science",
    "security",
    "server-and-cloud",
    "social",
    "utilities",
];

/// OpenStore's 22 categories, as `/api/v4/categories` listed them on 2026-12-22.
pub const OPENSTORE: [&str; 22] = [
    "Accessibility",
    "Books & Comics",
    "Business & Finance",
    "Communication & Social",
    "Developer Tools",
    "Education & Reference",
    "Entertainment",
    "Food & Drink",
    "Games",
    "Graphics",
    "Health & Fitness",
    "Lifestyle",
    "Media & Video",
    "Music & Audio",
    "News & Magazines",
    "Personalisation",
    "Productivity",
    "Science & Engineering",
    "Shopping",
    "Sports",
    "Travel & Weather",
    "Utilities",
];

/// F-Droid's 118 categories, as `config/categories.yml` in fdroiddata names them.
pub fn fdroid_names() -> Vec<&'static str> {
    include_str!("map/fdroid-categories.txt").lines().filter(|name| !name.is_empty()).collect()
}

/// The 25 of IzzyOnDroid, as its index had them on 2026-12-28.
pub const IZZY: [&str; 25] = [
    "Automation",
    "Connectivity",
    "Development",
    "Food",
    "Games",
    "Graphics",
    "Internet",
    "Messaging",
    "Money",
    "Multimedia",
    "Navigation",
    "Office",
    "Phone & SMS",
    "Reading",
    "Religion",
    "Science & Education",
    "Security",
    "Social Network",
    "Sports & Health",
    "System",
    "Theming",
    "Time",
    "Weather",
    "Writing",
    "Xposed",
];

/// Google Play's 32 app and 17 game categories and "GAME", as the ids in its addresses.
pub const PLAY: [&str; 50] = [
    "ART_AND_DESIGN",
    "AUTO_AND_VEHICLES",
    "BEAUTY",
    "BOOKS_AND_REFERENCE",
    "BUSINESS",
    "COMICS",
    "COMMUNICATION",
    "DATING",
    "EDUCATION",
    "ENTERTAINMENT",
    "EVENTS",
    "FINANCE",
    "FOOD_AND_DRINK",
    "HEALTH_AND_FITNESS",
    "HOUSE_AND_HOME",
    "LIBRARIES_AND_DEMO",
    "LIFESTYLE",
    "MAPS_AND_NAVIGATION",
    "MEDICAL",
    "MUSIC_AND_AUDIO",
    "NEWS_AND_MAGAZINES",
    "PARENTING",
    "PERSONALIZATION",
    "PHOTOGRAPHY",
    "PRODUCTIVITY",
    "SHOPPING",
    "SOCIAL",
    "SPORTS",
    "TOOLS",
    "TRAVEL_AND_LOCAL",
    "VIDEO_PLAYERS",
    "WEATHER",
    "GAME",
    "GAME_ACTION",
    "GAME_ADVENTURE",
    "GAME_ARCADE",
    "GAME_BOARD",
    "GAME_CARD",
    "GAME_CASINO",
    "GAME_CASUAL",
    "GAME_EDUCATIONAL",
    "GAME_MUSIC",
    "GAME_PUZZLE",
    "GAME_RACING",
    "GAME_ROLE_PLAYING",
    "GAME_SIMULATION",
    "GAME_SPORTS",
    "GAME_STRATEGY",
    "GAME_TRIVIA",
    "GAME_WORD",
];

/// File `app` from what its source says of it: its kinds (the first two, without
/// repeats) and, for a game, its kind.
pub fn file(app: &mut crate::model::AppSummary, said: impl IntoIterator<Item = Filed>) {
    for filed in said {
        if let Some(key) = filed.category.filter(|key| !app.categories.contains(key)) {
            if app.categories.len() < 2 {
                app.categories.push(key);
            }
        }
        if app.game_kind.is_none() {
            app.game_kind = filed.game;
        }
    }
}

/// The same, from freedesktop's categories.
pub fn file_freedesktop<S: AsRef<str>>(app: &mut crate::model::AppSummary, names: &[S]) {
    let (keys, kind) = freedesktop(names);
    file(app, keys.into_iter().map(|key| Filed { category: Some(key), game: None }));
    if app.game_kind.is_none() {
        app.game_kind = kind;
    }
}

#[cfg(test)]
mod tests;
