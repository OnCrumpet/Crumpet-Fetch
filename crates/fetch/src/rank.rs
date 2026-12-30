//! Ordering search results by how likely each one is what the person meant.
//!
//! Every source ranks its own hits, but they cannot be compared across sources, and
//! "what GitHub thinks matches" is not the same as "what someone typing a name wants".
//! So every hit gets one score from three things:
//!
//! * **how close the name is to what was typed**,
//! * **how many people use it** (downloads, ratings, stars), on a scale that suits its
//!   source, weighed almost as heavily: a well-used app that is plainly about what was
//!   typed belongs above an obscure one that merely has the word in its name,
//! * **small nudges** from anything else that is known: on the bundled starter list for the Discover
//!   page, already installed, where the source itself placed it, flagged out of date.
//!
//! A hit whose source publishes no numbers (a distribution's repository) gets a middle
//! value for the missing part rather than zero: no data is not bad data.

use crate::model::{AppSummary, SourceKind};

/// The share of the score each part can contribute. They sum to 1.
const CLOSENESS: f32 = 0.40;
const POPULARITY: f32 = 0.45;
const POSITION: f32 = 0.05;
const NUDGES: f32 = 0.10;

/// Added for the app whose name is exactly what was typed: that one is first.
const EXACT_NAME: f32 = 0.20;

/// Added, beside an exact name, for its maker's own: its entry among the makers'
/// websites, or a torrent its maker publishes (see `official`). "debian" is Debian's
/// own before a project anyone may call "Debian", however many download that.
const MAKERS_OWN: f32 = 0.30;

/// Added, beside an exact name, for a website on the list written by hand: "bbc" is the
/// BBC before a chess program that a hundred people have starred. So little that a project
/// many use keeps its place.
const LISTED_SITE: f32 = 0.10;

/// Added for an app on the hand-kept list of what nearly everyone expects: enough to
/// lift the real Firefox above its look-alikes, not enough to beat an exact name.
const ESSENTIAL: f32 = 0.12;

/// Added for an app that Crumpet's own testers found working on a device like this one
/// (see `tested`). Worth about twice the installs on Flathub: enough to settle a close
/// race, and no more, since few apps have been tested and the lift must not be about
/// which ones happened to be.
const TESTED: f32 = 0.03;

/// Taken off for one whose very version did not work there.
const FAILED_HERE: f32 = 0.10;

/// How close a hit must be for its fame to count in full: every word typed is in its
/// name or its description.
const RESEMBLES: f32 = 0.5;

/// What is left of the fame of a hit that is less close than that. Much-used apps that
/// share nothing with what was typed came first ("raycast" gave GNOME Weather).
const UNLIKE: f32 = 0.5;

/// Taken off a Windows program on a Linux device: what is made for this system comes
/// before what is only run here through Proton. As much as being on the list of what
/// everyone expects adds and a little more, so that a well-known program's Windows
/// build stands below a distribution's package that is as close a match; less than
/// an exact name adds, so that a program made only for Windows is still first when it
/// is named outright.
const FOREIGN: f32 = 0.15;

/// Added on a TV for an app made for one (a TV build), whose name matches what was
/// typed: "jellyfin" on Google TV listed the phone app from Google Play first and
/// Jellyfin for Android TV third (an exact name, a place on the list of what
/// everyone expects and Google Play's numbers all lifted the phone's). As much as
/// everything else together, so that on a TV its own builds lead whenever their name
/// is what was typed; given only where every word typed is in its name, so that a TV
/// app that merely mentions it does not jump ahead of the app named.
const MADE_FOR_TV: f32 = 1.0;

/// Added on a phone for an app made for one, or that works well on one, whose name
/// matches what was typed: enough to lead the desk's app of a like name, not enough to
/// pass one that is a better match. Far less than on a TV: a phone can still use many
/// a desk's app, and most say nothing either way.
const MADE_FOR_PHONE: f32 = 0.3;

/// Taken off something that has to be bought, where what was typed is only the beginning
/// of a longer word in its name, the first or a later one: "disc" listed Disco Elysium
/// before Discord, "recip" three games before any app for recipes, and "solit" a game
/// called something Solitaire before the free ones. Whoever has typed the whole word, or the
/// whole name, may well mean the game. Not so much that a well-known game stands behind
/// something hardly anyone uses ("hollow kn" is Hollow Knight).
const TO_BE_BOUGHT: f32 = 0.2;

/// What a hit with no popularity figure is assumed to have: a little under the middle,
/// so that an app known to be widely used is not outranked by one nothing is known of.
const UNKNOWN_POPULARITY: f32 = 0.4;

/// Things known about a hit beyond the summary itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context {
    /// Where its own source placed it (0 is first) among how many.
    pub position: usize,
    pub of: usize,
    /// It is on the bundled Discover list.
    pub featured: bool,
    /// It is one of the apps kept on record for the service that was searched for
    /// (VacuumTube, for "youtube"): what the person is looking for, whatever its name.
    pub related: bool,
    /// It is one of the apps nearly everyone expects (`essentials`), at this source.
    pub essential: bool,
    /// It is a program for another system, run on this one through a translation: a
    /// Windows build from winget, on Linux. Or one made for another kind of device:
    /// a phone's app, on a TV.
    pub foreign: bool,
    /// The device is a TV, and this is made for one (see `AppSummary::fit_for_tv`).
    pub made_for_tv: bool,
    /// The device is a phone, and this is made for one or works well on one (see
    /// `AppSummary::fit`).
    pub made_for_phone: bool,
    /// Crumpet's own testers found that it works on a device like this one.
    pub tested: bool,
    /// They found that the version offered does not.
    pub failed_here: bool,
}

/// 0.0 (unlikely) to 1.0 (certainly what was meant).
pub fn score(query: &str, app: &AppSummary, context: Context) -> f32 {
    let position = if context.of > 1 { 1.0 - context.position as f32 / (context.of - 1) as f32 } else { 1.0 };
    let close = closeness(query, app);
    // An app for the service that was named counts as a near match on its name.
    let close = if context.related { close.max(0.85) } else { close };
    CLOSENESS * close
        + if close >= 1.0 { EXACT_NAME } else { 0.0 }
        + if close >= 1.0 && makers_own(app) { MAKERS_OWN } else { 0.0 }
        + if close >= 1.0 && listed_site(app) { LISTED_SITE } else { 0.0 }
        // (Not for a word in common with another of its makers' apps: Google Chrome is
        // not what "google authenticator" is for.)
        + if context.essential && close >= RESEMBLES { ESSENTIAL } else { 0.0 }
        - if context.foreign { FOREIGN } else { 0.0 }
        - if to_be_bought(app) && only_begins(query, app) { TO_BE_BOUGHT } else { 0.0 }
        + if context.made_for_tv && close >= 0.6 { MADE_FOR_TV } else { 0.0 }
        + if context.made_for_phone && close >= 0.6 { MADE_FOR_PHONE } else { 0.0 }
        + if context.tested && close >= RESEMBLES { TESTED } else { 0.0 }
        - if context.failed_here { FAILED_HERE } else { 0.0 }
        + POPULARITY * popularity(app) * if close >= RESEMBLES { 1.0 } else { UNLIKE }
        + POSITION * position
        + NUDGES * nudges(app, context.featured)
}

/// Does it cost money, and is it not here already?
fn to_be_bought(app: &AppSummary) -> bool {
    app.installed_version.is_none() && crate::refine::cost(app).is_some_and(|cents| cents > 0)
}

/// Is what was typed the beginning of this app's name, or of a later word in it, and no
/// whole word of it yet?
fn only_begins(query: &str, app: &AppSummary) -> bool {
    let typed = words(query).concat();
    // (Thai, Lao, Burmese, Khmer, Chinese and Japanese are written with no spaces between
    // words, and names in Korean with few: where a word ends cannot be told.)
    let spaced = !typed.chars().any(|c| {
        matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1100}'..='\u{11ff}'
            | '\u{1780}'..='\u{17ff}' | '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ffdc}'
            | '\u{20000}'..='\u{3ffff}')
    });
    spaced
        && !typed.is_empty()
        && {
            let name = words(&app.name);
            (0..name.len()).any(|from| ends_inside(&typed, &name[from..]))
        }
        && !is_named(query, app)
        && !holds(query, app)
}

/// Is what was typed how these words begin, written together, and does it end inside one of
/// them? ("spiderman" is two whole words of Marvel's Spider-Man Remastered.)
fn ends_inside(typed: &str, name: &[String]) -> bool {
    let mut left = typed;
    for word in name {
        match left.strip_prefix(word.as_str()) {
            Some("") => return false,
            Some(rest) => left = rest,
            None => return word.starts_with(left),
        }
    }
    false
}

/// From its maker itself, as Crumpet Market knows: a maker's website it lists, or a
/// maker's own torrent.
fn makers_own(app: &AppSummary) -> bool {
    app.id.source == SourceKind::Recipe || (app.id.source == SourceKind::Torrent && app.verified)
}

/// A website on the list written by hand.
fn listed_site(app: &AppSummary) -> bool {
    app.id.source == SourceKind::Web && crate::source::web::listed(&app.id.key).is_some()
}

/// Sort hits, best first. Ties keep the order they came in.
pub fn sort(query: &str, hits: Vec<(AppSummary, Context)>) -> Vec<AppSummary> {
    let mut scored: Vec<(f32, AppSummary)> = hits.into_iter().map(|(app, c)| (score(query, &app, c), app)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, app)| app).collect()
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Words at the end of a name that say how a program is packaged, not what it is
/// called: "GitHub Desktop" is found by "github", and "brave-bin" by "brave".
const PACKAGED: &[&str] = &["bin", "git", "appimage", "desktop", "app", "stable"]; // (not shown)

/// A name without those words, unless nothing else is left of it.
fn unpackaged(name: &[String]) -> &[String] {
    let mut name = name;
    while name.len() > 1 && name.last().is_some_and(|word| PACKAGED.contains(&word.as_str())) {
        name = &name[..name.len() - 1];
    }
    name
}

/// Is this app called exactly what was typed? The whole name first: "github desktop"
/// is GitHub Desktop, which it was not while only what is left of the name without
/// "desktop" was compared.
pub fn is_named(query: &str, app: &AppSummary) -> bool {
    // A listing may add which language or processor the build is for ("Mozilla
    // Thunderbird (en-US)"). Whatever else stands in brackets tells it apart from the
    // app itself: "(Beta)", "(AVX2)".
    let which_build = |said: &str| {
        let said = said.trim().to_lowercase();
        let processors = ["x64", "x86", "arm64", "64-bit", "32-bit", "64 bit", "32 bit"]; // (not shown)
        let (language, region) = said.split_once('-').unwrap_or((&said, "us"));
        let short = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_lowercase());
        processors.contains(&said.as_str()) || (short(language) && short(region))
    };
    let called = match app.name.trim().strip_suffix(')').and_then(|name| name.rsplit_once('(')) {
        Some((name, said)) if !name.trim().is_empty() && which_build(said) => name,
        _ => &app.name,
    };
    let (wanted, name) = (words(query).concat(), words(called));
    !wanted.is_empty() && (name.concat() == wanted || unpackaged(&name).concat() == wanted)
}

/// Is it built from its makers' newest code, not from a release: the AUR's
/// "alacritty-git"? Never what someone who typed "alacritty" means.
pub(crate) fn from_newest_code(app: &AppSummary) -> bool {
    matches!(app.id.source, SourceKind::Aur | SourceKind::Pacman)
        && [app.name.as_str(), &app.id.key]
            .iter()
            .any(|name| ["-git", "-svn", "-hg"].iter().any(|end| name.to_lowercase().ends_with(end)))
    // (not shown)
}

/// Does the name of this app hold every word that was typed, as whole words?
pub fn holds(query: &str, app: &AppSummary) -> bool {
    let (wanted, name) = (words(query), words(&app.name));
    !wanted.is_empty() && wanted.iter().all(|word| name.contains(word))
}

/// May this hit lead a search for its name on the strength of the name alone? Where
/// anyone may take any name, only when enough people use it.
pub(crate) fn can_be_taken_at_its_name(app: &AppSummary) -> bool {
    let used_by = |many: u64| app.popularity.is_some_and(|count| count >= many);
    let known = match app.id.source {
        source if source.is_forge() => used_by(500),
        SourceKind::Aur => used_by(20),
        SourceKind::Snap => app.verified,
        // [A guess at what enough is: its well-known apps have tens of thousands.]
        SourceKind::OpenStore => app.downloads.is_some_and(|count| count >= 1_000),
        SourceKind::Torrent => app.verified,
        // (Many an add-on is called by an everyday word: Cell, Details, Quartz.)
        SourceKind::Own | SourceKind::Retro | SourceKind::Elsewhere | SourceKind::AddOns | SourceKind::Extensions => {
            false
        }
        SourceKind::HuggingFace => used_by(10_000),
        // Anyone's app of any name, with no word of who uses it; and fonts have the
        // names of everything there is.
        SourceKind::AppImageHub | SourceKind::Fonts => false,
        // A test version is not the app someone typed the name of.
        SourceKind::Winget => crate::cautions::finished_of(&app.id).is_none(),
        _ => true,
    };
    known
        && app.warning.as_deref().is_none_or(crate::cautions::still_the_app)
        && !from_newest_code(app)
        && app.install_label.as_deref() != Some(crate::catalog::NOT_HERE)
}

/// A game few people have played: many are called what a well-known program is.
fn little_known_game(app: &AppSummary) -> bool {
    crate::merge::is_shop_game(app) && app.popularity.unwrap_or(0) < 5_000
}

/// Put the hits that bear the name that was typed before every other, and say how many
/// they are. A website stands after its own makers' program among them; a game hardly
/// anyone has played stands after a program of its name.
/// `foreign` says which are made for another system.
/// Where `holding` is asked for and none bears the name, a few whose name holds every
/// word typed are taken for it ("photoshop" is in "Adobe Photoshop").
pub fn named_first(
    query: &str,
    apps: &mut Vec<AppSummary>,
    holding: bool,
    foreign: &dyn Fn(&AppSummary) -> bool,
) -> usize {
    let (mut named, mut rest): (Vec<AppSummary>, Vec<AppSummary>) =
        apps.drain(..).partition(|app| is_named(query, app) && can_be_taken_at_its_name(app));
    // Where only games that few have played bear it, a program that bears it and few
    // are known to use is the likelier one: "affinity" is not the puzzle game.
    if !named.is_empty() && named.iter().all(little_known_game) {
        let program = rest.iter().position(|app| {
            is_named(query, app) && app.id.source == SourceKind::Aur && app.warning.is_none() && !from_newest_code(app)
        });
        named.extend(program.map(|at| rest.remove(at)));
    }
    let fits =
        |app: &AppSummary| holds(query, app) && can_be_taken_at_its_name(app) && !crate::merge::is_shop_game(app);
    let mut held = Vec::new();
    let mut left = Vec::new();
    for app in rest {
        // (A few: "word" is in the names of many a thing that is not Word.)
        match holding && named.is_empty() && held.len() < 3 && fits(&app) {
            true => held.push(app),
            false => left.push(app),
        }
    }
    let sites_program = |site: &AppSummary, programs: &[AppSummary]| {
        site.id.source == SourceKind::Web
            && programs.iter().any(|app| !foreign(app) && crate::merge::made_by_site(app, site))
    };
    let order: Vec<u8> =
        named.iter().map(|app| if little_known_game(app) { 2 } else { u8::from(sites_program(app, &named)) }).collect();
    let mut placed: Vec<(u8, AppSummary)> = order.into_iter().zip(named).collect();
    placed.sort_by_key(|(place, _)| *place);
    apps.extend(placed.into_iter().map(|(_, app)| app).chain(held));
    let count = apps.len();
    apps.extend(left);
    count
}

/// How well the app's name (and, failing that, its description) matches the query.
fn closeness(query: &str, app: &AppSummary) -> f32 {
    let wanted = words(query);
    if wanted.is_empty() {
        return 0.0;
    }
    if is_named(query, app) {
        // Built from the newest code: as close as can be, but not the app itself.
        return if from_newest_code(app) { 0.97 } else { 1.0 };
    }
    // Packaging words are not part of what people call the app, unless they typed one.
    let whole = words(&app.name);
    let name = match wanted.last().is_some_and(|word| PACKAGED.contains(&word.as_str())) {
        true => whole.as_slice(),
        false => unpackaged(&whole),
    };
    let joined_name = name.join(" ");
    let joined_query = wanted.join(" ");
    let squashed = |text: &str| text.replace(' ', "");

    if joined_name.starts_with(&joined_query) || squashed(&joined_name).starts_with(&squashed(&joined_query)) {
        // Two or three letters that only begin a longer word say little: "go" is not
        // the beginning of "Google" to anyone who typed it as a name.
        let letters = squashed(&joined_query).chars().count();
        if letters <= 3 && !joined_name.starts_with(&format!("{joined_query} ")) {
            return 0.50;
        }
        // "fire" for "firefox": closer the more of the name was typed.
        let typed = letters as f32 / squashed(&joined_name).chars().count().max(1) as f32;
        return 0.80 + 0.15 * typed;
    }
    let in_name = |w: &String| name.iter().any(|n| n.starts_with(w.as_str()));
    let anywhere_in_name = |w: &String| joined_name.contains(w.as_str());
    let described = words(&format!("{} {}", app.summary, app.author));
    let in_description = |w: &String| described.iter().any(|d| d.starts_with(w.as_str()));

    let total = wanted.len() as f32;
    let name_starts = wanted.iter().filter(|w| in_name(w)).count() as f32;
    let name_contains = wanted.iter().filter(|w| anywhere_in_name(w)).count() as f32;
    let covered = wanted.iter().filter(|w| anywhere_in_name(w) || in_description(w)).count() as f32;

    if name_starts == total {
        0.75
    } else if name_contains == total {
        0.60
    } else if covered == total {
        // Every word found, some only in the description: it says it is about this.
        0.55 + 0.04 * (name_contains / total)
    } else {
        // The source matched on something we cannot see (a topic, the README).
        0.10 + 0.15 * (covered / total)
    }
}

/// Stars and votes on a 0..1 scale. Each source has its own sense of "a lot": a
/// thousand stars is modest on GitHub and remarkable on Codeberg.
fn popularity(app: &AppSummary) -> f32 {
    let counted = usage(app);
    match app.rating {
        // What people think of it. A handful of ratings is pulled towards the middle,
        // so three five-star votes do not outrank a well-loved app.
        Some(rating) => {
            let trust = rating.count as f32 / (rating.count as f32 + 30.0);
            let rated = UNKNOWN_POPULARITY * (1.0 - trust) + (rating.stars / 5.0).clamp(0.0, 1.0) * trust;
            // How many people bothered to rate it says how widely it is used, much as
            // stars do on GitHub: the same rating from 2,000 people outranks it from 40.
            let reach = ((rating.count as f32 + 1.0).ln() / 3_001.0_f32.ln()).clamp(0.0, 1.0);
            let rated = rated * (0.7 + 0.3 * reach);
            // With a count of users from the source as well, each tells half the story.
            if has_usage(app) {
                (rated + counted) / 2.0
            } else {
                rated
            }
        }
        None => counted,
    }
}

fn has_usage(app: &AppSummary) -> bool {
    app.popularity.is_some()
        && !matches!(
            app.id.source,
            SourceKind::Pacman
                | SourceKind::Apt
                | SourceKind::Dnf
                | SourceKind::Zypper
                | SourceKind::Apk
                | SourceKind::Web
        )
}

/// How many people use it, on the source's own scale.
fn usage(app: &AppSummary) -> f32 {
    let liked = liked(app);
    // Downloads say more about use than stars do (starring costs nothing), so where the
    // host counts them they carry half of this.
    match app.downloads {
        Some(n) => (liked + ((n as f32 + 1.0).ln() / 500_001.0_f32.ln()).clamp(0.0, 1.0)) / 2.0,
        None => liked,
    }
}

/// Stars, votes or installs, each on a scale that suits where it was counted.
fn liked(app: &AppSummary) -> f32 {
    let a_lot = match app.id.source {
        SourceKind::GitHub => 50_000.0_f32,
        SourceKind::Codeberg | SourceKind::GitLab => 3_000.0,
        // Installs in the last thirty days.
        SourceKind::Homebrew => 30_000.0,
        // Recommendations on Steam; ratings on the App Store.
        SourceKind::Steam => 100_000.0,
        SourceKind::MacAppStore => 5_000.0,
        // Ratings on the Microsoft Store, which has many more people rating.
        SourceKind::MicrosoftStore => 20_000.0,
        // Ratings on GOG.
        SourceKind::Gog => 5_000.0,
        // Installs in the last month.
        SourceKind::Flathub => 100_000.0,
        SourceKind::Aur => 1_500.0,
        // Stars on GitHub, likes on Thunderstore. [The most of either is about 1,500, of
        // 2026-12-29.]
        SourceKind::AddOns => 1_500.0,
        // People who have the whole of a torrent.
        SourceKind::Torrent => 2_000.0,
        // Downloads from Hugging Face in the last month.
        SourceKind::HuggingFace => 1_000_000.0,
        // Epic, itch.io, makers' launchers, FreeToGame and distribution repositories publish no
        // such number, and Google Play's are not read.
        SourceKind::Epic
        | SourceKind::GooglePlay
        | SourceKind::XboxCloud
        | SourceKind::Amazon
        | SourceKind::Launchers
        | SourceKind::Itch
        | SourceKind::FreeToGame
        | SourceKind::Extensions
        | SourceKind::Server
        | SourceKind::Pacman
        | SourceKind::Apt
        | SourceKind::Dnf
        | SourceKind::Zypper
        | SourceKind::Apk
        | SourceKind::Web
        | SourceKind::Winget
        | SourceKind::Snap
        | SourceKind::OpenStore
        | SourceKind::FDroid
        | SourceKind::Own
        | SourceKind::Repo
        | SourceKind::Retro
        | SourceKind::Elsewhere
        | SourceKind::FlatpakStore
        | SourceKind::Scoop
        | SourceKind::AppImageHub
        | SourceKind::DebGet
        | SourceKind::Obtainium
        | SourceKind::Fonts
        | SourceKind::Sparkle
        | SourceKind::Recipe => return UNKNOWN_POPULARITY,
    };
    match app.popularity {
        // Logarithmic: the step from 10 to 100 matters as much as from 1,000 to 10,000.
        Some(n) => ((n as f32 + 1.0).ln() / (a_lot + 1.0).ln()).clamp(0.0, 1.0),
        None => UNKNOWN_POPULARITY,
    }
}

/// Everything else that is known, as one 0..1 value starting from the middle.
fn nudges(app: &AppSummary, featured: bool) -> f32 {
    let mut value: f32 = 0.5;
    if featured {
        value += 0.3;
    }
    if app.installed_version.is_some() {
        value += 0.2;
    }
    // A distribution's own repository: maintained, signed and already trusted here.
    if matches!(
        app.id.source,
        SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper | SourceKind::Apk
    ) {
        value += 0.2;
    }
    // The source itself flags a problem (an AUR package marked out of date).
    if app.warning.is_some() {
        value -= 0.4;
    }
    // Its developer is confirmed by the source.
    if app.verified {
        value += 0.1;
    }
    // People are turning to it right now, where the source measures that.
    if let Some(momentum) = app.momentum {
        value += 0.2 * (momentum - 0.25);
    }
    value.clamp(0.0, 1.0)
}

/// Why a hit is among the results, in the terms a person would use. Shown on its card,
/// so that a result that does not look like what was typed says what it was found by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matched {
    /// Its name has a word that was typed.
    Name,
    /// The name of whoever makes it has one.
    Developer,
    /// It is filed under a kind whose name has one: the kind's name.
    Tag(&'static str),
    /// Its description has one: the word, as typed.
    Description(String),
    /// It is a way to use the service that was named (VacuumTube, for "youtube"): the
    /// service's name.
    Family(String),
    /// Its source found it by something the listing does not show (a README, a topic).
    Source,
}

/// Why this hit matched `query`, checked in the order a person reads a card: its name,
/// its maker, its kinds, its description. `family` is the service it is a way to use
/// when that service was what was searched for. `None` for an empty search.
pub fn why(query: &str, app: &AppSummary, family: Option<&str>) -> Option<Matched> {
    let wanted = words(query);
    if wanted.is_empty() {
        return None;
    }
    let has = |text: &str| {
        let theirs = words(text);
        wanted.iter().find(|w| theirs.iter().any(|t| t.starts_with(w.as_str()))).cloned()
    };
    let joined = words(&app.name).join("");
    if has(&app.name).is_some() || joined.contains(&wanted.join("")) {
        return Some(Matched::Name);
    }
    if let Some(service) = family {
        return Some(Matched::Family(service.to_string()));
    }
    if has(&app.author).is_some() {
        return Some(Matched::Developer);
    }
    let kinds = app.categories.iter().filter_map(|key| crate::categories::by_key(key));
    if let Some(kind) = kinds.into_iter().find(|kind| has(kind.title).is_some() || has(kind.key).is_some()) {
        return Some(Matched::Tag(kind.title));
    }
    if let Some(word) = has(&app.summary) {
        return Some(Matched::Description(word));
    }
    Some(Matched::Source)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "debian": Debian's own website's entry before a project called "Debian" that
    /// many download; and a maker's own torrent before it too, but not one from anyone.
    #[test]
    fn a_makers_own_comes_first_for_its_exact_name() {
        use crate::model::AppId;
        let mut project = AppSummary::new(AppId::new(SourceKind::GitHub, "someone/debian"), "Debian");
        project.downloads = Some(18_000);
        project.popularity = Some(900);
        let site = AppSummary::new(AppId::new(SourceKind::Recipe, "debian"), "Debian");
        let at = |n| Context { position: n, of: 3, ..Context::default() };
        assert!(score("debian", &site, at(1)) > score("debian", &project, at(0)));
        let mut official = AppSummary::new(AppId::new(SourceKind::Torrent, "a".repeat(40)), "Debian");
        official.verified = true;
        let anyones = AppSummary { verified: false, ..official.clone() };
        assert!(score("debian", &official, at(2)) > score("debian", &project, at(0)));
        assert!(score("debian", &anyones, at(2)) < score("debian", &project, at(0)));
        // Not for a name that is only close.
        let other = AppSummary::new(AppId::new(SourceKind::Recipe, "debian-edu"), "Debian Edu Tools");
        assert!(score("debian", &other, at(1)) < score("debian", &project, at(0)));
    }
    use crate::model::AppId;

    #[test]
    fn a_hit_says_why_it_matched() {
        let mut notes = app("github:a/notewell", "Notewell", "Write things down.", None);
        assert_eq!(why("note", &notes, None), Some(Matched::Name));
        assert_eq!(why("note taking", &notes, None), Some(Matched::Name), "one word of it is enough");
        notes.name = "Leaf".into();
        notes.summary = "Plain-text notes that sync.".into();
        assert_eq!(why("notes", &notes, None), Some(Matched::Description("notes".into())));
        notes.author = "Good Notes Co.".into();
        assert_eq!(why("notes", &notes, None), Some(Matched::Developer), "its maker before its description");
        let mut player = app("github:a/b", "Wave", "Listen.", None);
        player.categories = vec!["music"];
        let kind = crate::categories::by_key("music").unwrap().title;
        assert_eq!(why(&kind.to_lowercase(), &player, None), Some(Matched::Tag(kind)));
        assert_eq!(why("youtube", &player, Some("YouTube")), Some(Matched::Family("YouTube".into())));
        assert_eq!(why("zzz", &player, None), Some(Matched::Source));
        assert_eq!(why("  ", &player, None), None);
    }

    fn app(id: &str, name: &str, summary: &str, popularity: Option<u64>) -> AppSummary {
        AppSummary {
            project: None,
            id: AppId::parse(id).unwrap(),
            name: name.into(),
            author: "someone".into(),
            summary: summary.into(),
            popularity,
            homepage: String::new(),
            license: None,
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: None,
            warning: None,
            origin: None,
            installed_version: None,
            installed_size: None,
            links: Vec::new(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
            also_needs: None,
            cloud_saves: false,
            through_proton: false,
            beside: None,
            released: None,
            to_come: false,
            adds_to: None,
            owned: false,
        }
    }

    #[test]
    fn an_add_on_does_not_lead_by_its_name_alone() {
        let add_ons = ["addon:github/world-of-warcraft/enderneko/Cell", "ext:open-vsx/someone/cell"];
        for add_on in add_ons {
            let add_on = app(add_on, "Cell", "Frames.", Some(900_000));
            assert!(!can_be_taken_at_its_name(&add_on), "{}", add_on.id);
            let mut apps = vec![add_on, app("flathub:org.example.Cell", "Cell", "Spreadsheets.", None)];
            assert_eq!(named_first("cell", &mut apps, false, &|_| false), 1);
            assert_eq!(apps[0].id.to_string(), "flathub:org.example.Cell");
        }
    }

    fn order(query: &str, apps: Vec<AppSummary>) -> Vec<String> {
        let of = apps.len();
        let hits =
            apps.into_iter().enumerate().map(|(position, a)| (a, Context { position, of, ..Context::default() }));
        sort(query, hits.collect()).into_iter().map(|a| a.id.to_string()).collect()
    }

    /// Found on a Debian without Flatpak: a search for "firefox" listed seven Windows
    /// builds from winget before the distribution's own Firefox.
    #[test]
    fn a_windows_build_on_linux_stands_below_a_package_made_for_it() {
        let apps = vec![
            app("winget:Mozilla.Firefox", "Mozilla Firefox", "Mozilla Firefox is free software", None),
            app("winget:Mozilla.Firefox.DeveloperEdition", "Firefox Developer Edition", "For developers", None),
            app("apt:firefox-esr", "firefox-esr", "Mozilla Firefox web browser - Extended Support Release", None),
        ];
        let of = apps.len();
        let hits = apps.into_iter().enumerate().map(|(position, a)| {
            // Both of the real Firefox are on the list of what everyone expects.
            let essential = !a.id.key.contains("Developer");
            let foreign = a.id.source == SourceKind::Winget;
            (a, Context { position, of, essential, foreign, ..Context::default() })
        });
        let got: Vec<String> = sort("firefox", hits.collect()).into_iter().map(|a| a.id.to_string()).collect();
        assert_eq!(got[0], "apt:firefox-esr", "{got:?}");

        // A program made only for Windows is still first when it is named outright.
        let apps = vec![
            app("winget:dotPDN.PaintDotNet", "Paint.NET", "Image and photo editing", None),
            app("apt:paintown", "paintown", "2D fighting game", None),
            app("apt:netpbm", "netpbm", "Graphics conversion tools; paint and net formats", None),
        ];
        let hits = apps.into_iter().enumerate().map(|(position, a)| {
            let foreign = a.id.source == SourceKind::Winget;
            (a, Context { position, of: 3, foreign, ..Context::default() })
        });
        let got: Vec<String> = sort("paint.net", hits.collect()).into_iter().map(|a| a.id.to_string()).collect();
        assert_eq!(got[0], "winget:dotPDN.PaintDotNet", "{got:?}");
    }

    /// Found by Crumpet OS's audience on a TV: with half a word typed, games that cost
    /// money came before the free app whose name begins so.
    #[test]
    fn half_a_word_does_not_put_a_game_to_be_bought_before_a_free_app() {
        let game = |id: &str, name: &str, price: &str, people: u64| {
            let mut game = app(id, name, "A game", Some(people));
            game.price = Some(price.to_string());
            game
        };
        let recipes = || app("flathub:org.example.Recipes", "Recipes", "Keep your recipes", Some(600));
        let disaster = |price: &str| game("steam:1", "Recipe for Disaster", price, 4_000);
        let both = |price: &str| order("recip", vec![disaster(price), recipes()]);
        assert_eq!(both("$19.99")[0], "flathub:org.example.Recipes");
        assert_eq!(both("Free")[0], "steam:1", "one that costs nothing keeps its place");
        // Nor where it begins a later word of the game's name.
        let forbidden = |price: &str| game("steam:4", "Forbidden Solitaire", price, 4_000);
        let patience = || app("flathub:org.example.Solitaire", "Solitaire", "Play patience", Some(600));
        assert_eq!(order("solit", vec![forbidden("$11.19"), patience()])[0], "flathub:org.example.Solitaire");
        // Two whole words of a name, typed as one, are no half a word.
        let spider = game("steam:5", "Marvel's Spider-Man Remastered", "$59.99", 60_000);
        assert!(!only_begins("spiderman", &spider) && only_begins("spiderm", &spider));
        // Where words are written together, half of one cannot be told from the whole.
        let climb = |price: &str| game("steam:3", "登山模拟器", price, 4_000);
        let map = || app("flathub:org.example.Map", "登山地图", "Paths", Some(600));
        assert_eq!(order("登山", vec![climb("$19.99"), map()]), order("登山", vec![climb("Free"), map()]));
        // The whole word, or the whole name: the game more people have is first again.
        assert_eq!(order("recipe for", vec![recipes(), disaster("$19.99")])[0], "steam:1");
        // And a game everyone knows is found before it is typed to the end.
        let tool = app("aur:hollow-knight-mods", "hollow-knight-mods", "Mods for a game", Some(12));
        let knight = game("steam:2", "Hollow Knight", "$14.99", 90_000);
        assert_eq!(order("hollow kn", vec![tool, knight])[0], "steam:2");
    }

    /// Found by Crumpet OS's audience: a chess program called "bbc" came before the BBC.
    #[test]
    fn a_well_known_site_comes_before_a_little_used_project_of_its_name() {
        let chess = |stars: u64| app("github:example/bbc", "bbc", "A chess engine", Some(stars));
        let site = || app("web:bbc.co.uk", "BBC", "News and sport", None);
        assert_eq!(order("bbc", vec![chess(113), site()])[0], "web:bbc.co.uk");
        assert_eq!(order("bbc", vec![site(), chess(5_000)])[0], "github:example/bbc", "one that many use");
        let unlisted = app("web:bbc.example", "BBC", "", None);
        assert_eq!(order("bbc", vec![chess(300), unlisted])[0], "github:example/bbc", "not on the list");
    }

    /// Found on Google TV: the phone's Jellyfin from Google Play came first, the TV's
    /// own build third.
    #[test]
    fn on_a_tv_the_tv_build_comes_before_the_phone_app_of_that_name() {
        let apps = vec![
            app("play:org.jellyfin.mobile", "Jellyfin", "Media client", None),
            app("web:app.plex.tv", "Plex", "Stream your media, jellyfin alternative", None),
            app("fdroid:org.jellyfin.androidtv", "Jellyfin for Android TV", "Jellyfin client for TVs", Some(50_000)),
            app("fdroid:org.example.tvremote", "TV Remote", "Works with jellyfin and others", Some(50_000)),
        ];
        let hits = apps.into_iter().enumerate().map(|(position, a)| {
            let made_for_tv = a.name.contains("TV");
            // A phone's app on a TV stands back as a Windows build does on Linux.
            let foreign = a.id.source == SourceKind::GooglePlay;
            // (And the phone's is on the list of what everyone expects, as it is.)
            let essential = foreign;
            (a, Context { position, of: 4, made_for_tv, foreign, essential, ..Context::default() })
        });
        let got: Vec<String> = sort("jellyfin", hits.collect()).into_iter().map(|a| a.id.to_string()).collect();
        assert_eq!(got[0], "fdroid:org.jellyfin.androidtv", "{got:?}");
        assert_eq!(got[1], "play:org.jellyfin.mobile", "a TV app that only mentions it stays behind: {got:?}");
    }

    /// On a phone, of two maps apps that match as well, the one for phones leads; the
    /// one whose makers say it needs a desk stands back.
    #[test]
    fn on_a_phone_its_own_apps_lead_those_of_a_like_name() {
        let apps = vec![
            app("flathub:org.example.DeskMaps", "Maps", "Find your way", Some(1_000)),
            app("flathub:org.gnome.Maps", "Maps", "Find your way", Some(1_000)),
        ];
        let hits = apps.into_iter().enumerate().map(|(position, a)| {
            let made_for_phone = a.id.key == "org.gnome.Maps";
            (a, Context { position, of: 2, made_for_phone, foreign: !made_for_phone, ..Context::default() })
        });
        let got: Vec<String> = sort("maps", hits.collect()).into_iter().map(|a| a.id.to_string()).collect();
        assert_eq!(got[0], "flathub:org.gnome.Maps", "{got:?}");
    }

    /// "github desktop" gave Discord first: "desktop" was taken off the name and not
    /// off what was typed. And "go" gave Google Chrome.
    #[test]
    fn the_whole_name_typed_is_the_whole_name() {
        let c = |query: &str, id: &str, name: &str| closeness(query, &app(id, name, "", None));
        assert_eq!(c("github desktop", "winget:GitHub.GitHubDesktop", "GitHub Desktop"), 1.0);
        assert_eq!(c("github", "winget:GitHub.GitHubDesktop", "GitHub Desktop"), 1.0);
        assert!(c("docker desktop", "pacman:docker", "docker") < 0.8);
        assert_eq!(c("thunderbird", "winget:Mozilla.Thunderbird", "Thunderbird (en-US)"), 1.0);
        assert!(c("stremio", "winget:Stremio.Stremio.Beta", "Stremio (Beta)") < 1.0, "a test version is another");
        assert!(c("0 a.d.", "recipe:0ad-torrent", "0 A.D. (by torrent)") < 1.0);
        assert!(c("go", "pacman:go", "go") > c("go", "flathub:com.google.Chrome", "Google Chrome") + 0.4);
        // Built from the newest code: not what was meant while a release is there.
        assert!(c("alacritty", "aur:alacritty-git", "alacritty-git") < 1.0);
        let mut found = vec![
            app("aur:alacritty-git", "alacritty-git", "A terminal", Some(900)),
            app("pacman:alacritty", "alacritty", "A terminal", None),
        ];
        assert_eq!(named_first("alacritty", &mut found, false, &|_| false), 1);
        assert_eq!(found[0].id.key, "alacritty");
        // Anyone may take a name at OpenStore: one hardly anybody has is not taken at it.
        let mut signal = vec![app("openstore:signal.somebody", "Signal", "", None)];
        signal[0].downloads = Some(12);
        assert_eq!(named_first("signal", &mut signal, false, &|_| false), 0);
        signal[0].downloads = Some(40_000);
        assert_eq!(named_first("signal", &mut signal, false, &|_| false), 1);
    }

    #[test]
    fn what_bears_the_name_typed_stands_before_the_rest() {
        let first = |query: &str, apps: Vec<AppSummary>, holding: bool| {
            let mut apps = apps;
            let count = named_first(query, &mut apps, holding, &|app| app.id.source == SourceKind::Winget);
            (count, apps.into_iter().map(|app| app.id.to_string()).collect::<Vec<_>>())
        };
        // The program before a game of its name that few have played; what anyone may
        // name, and few use, is left where it was.
        let (count, ids) = first(
            "everything",
            vec![
                app("steam:582270", "Everything", "A game", Some(900)),
                app("github:someone/everything", "everything", "Notes", Some(3)),
                app("msstore:9NBLGGH4X0AB", "Everything", "File search", None),
            ],
            false,
        );
        assert_eq!((count, ids[0].as_str(), ids[1].as_str()), (2, "msstore:9NBLGGH4X0AB", "steam:582270"));
        let (_, ids) = first(
            "affinity",
            vec![
                app("steam:1128610", "Affinity", "A game", None),
                app("aur:affinity-bin", "affinity-bin", "", Some(2)),
            ],
            false,
        );
        assert_eq!(ids[0], "aur:affinity-bin");
        // The makers' own program before their website, and a stranger's after it.
        let mut reddit = app("msstore:9WZDNCRFHWHB", "Reddit", "", None);
        reddit.author = "Reddit Inc.".into();
        let (_, ids) = first("reddit", vec![app("web:reddit.com", "Reddit", "", None), reddit.clone()], false);
        assert_eq!(ids, ["msstore:9WZDNCRFHWHB", "web:reddit.com"]);
        reddit.author = "Somebody".into();
        let (_, ids) = first("reddit", vec![app("web:reddit.com", "Reddit", "", None), reddit], false);
        assert_eq!(ids[0], "web:reddit.com");
        // Asked for, those whose name holds the words count where none bears it.
        let apps =
            || vec![app("flathub:org.gimp.GIMP", "GIMP", "", None), app("msstore:1", "Adobe Photoshop", "", None)];
        assert_eq!(first("photoshop", apps(), true).0, 1);
        assert_eq!(first("photoshop", apps(), true).1[0], "msstore:1");
        assert_eq!(first("photoshop", apps(), false).0, 0);
    }

    #[test]
    fn the_app_with_that_name_comes_before_apps_that_mention_it() {
        let got = order(
            "notes",
            vec![
                app("github:big/markdown-suite", "markdown-suite", "Editor with notes, tasks and more", Some(90_000)),
                app("github:plain/notes", "notes", "Plain notes", Some(800)),
                app("github:other/supernotes", "supernotes", "Notes, but super", Some(4_000)),
            ],
        );
        // The exact name is first. After it, the app tens of thousands use and that says
        // it does notes comes before a little-used one with the word inside its name.
        assert_eq!(got, ["github:plain/notes", "github:big/markdown-suite", "github:other/supernotes"]);
    }

    #[test]
    fn among_equally_close_names_the_one_more_people_use_comes_first() {
        let got = order(
            "player",
            vec![
                app("github:a/player", "player", "", Some(12)),
                app("github:b/player", "player", "", Some(40_000)),
                app("github:c/player", "player", "", Some(900)),
            ],
        );
        assert_eq!(got, ["github:b/player", "github:c/player", "github:a/player"]);
    }

    #[test]
    fn having_no_numbers_does_not_sink_a_result() {
        // A distribution package publishes no stars. It must not land below a barely
        // used project of the same name just because that one has a (small) number.
        let got = order(
            "harbor",
            vec![
                app("github:tiny/harbor", "harbor", "", Some(3)),
                app("apt:harbor", "harbor", "", None),
                app("github:huge/harbor", "harbor", "", Some(60_000)),
            ],
        );
        assert_eq!(got, ["github:huge/harbor", "apt:harbor", "github:tiny/harbor"]);
        // And a GitHub project whose count is missing sits mid-table, not last.
        let unknown = popularity(&app("github:x/y", "y", "", None));
        assert!(unknown > popularity(&app("github:x/y", "y", "", Some(50))));
        assert!(unknown < popularity(&app("github:x/y", "y", "", Some(20_000))));
    }

    #[test]
    fn a_good_rating_from_many_people_lifts_an_app_and_a_few_votes_barely_count() {
        use crate::model::Rating;
        let plain = app("apt:calc", "calc", "", None);
        let rated = |stars: f32, count: u32| {
            let mut a = plain.clone();
            a.rating = Some(Rating { stars, count, spread: [0; 5] });
            popularity(&a)
        };
        assert!(rated(4.7, 900) > popularity(&plain), "well loved beats unknown");
        assert!(rated(1.8, 900) < popularity(&plain), "widely disliked sinks below unknown");
        assert!(rated(4.7, 900) > rated(5.0, 5), "five perfect votes are not much evidence");
        assert!((rated(5.0, 5) - popularity(&plain)).abs() < 0.1);
        assert!(rated(4.5, 2_000) > rated(4.5, 40), "more people rating it is itself a sign of use");
        // With stars on GitHub as well, both count.
        let mut both = app("github:a/b", "b", "", Some(40_000));
        let stars_only = popularity(&both);
        both.rating = Some(Rating { stars: 2.0, count: 500, spread: [0; 5] });
        assert!(popularity(&both) < stars_only);
    }

    #[test]
    fn downloads_verification_and_recent_interest_all_count() {
        let base = app("github:a/tool", "tool", "", Some(2_000));
        let score_of = |a: &AppSummary| score("tool", a, Context::default());
        let mut downloaded = base.clone();
        downloaded.downloads = Some(300_000);
        assert!(score_of(&downloaded) > score_of(&base), "widely downloaded beats merely starred");
        let mut barely = base.clone();
        barely.downloads = Some(12);
        assert!(score_of(&barely) < score_of(&base), "starred but hardly ever downloaded is a weaker sign");
        let mut verified = base.clone();
        verified.verified = true;
        assert!(score_of(&verified) > score_of(&base));
        let (mut rising, mut fading) = (app("aur:tool", "tool", "", Some(300)), app("aur:tool", "tool", "", Some(300)));
        rising.momentum = Some(0.9);
        fading.momentum = Some(0.0);
        assert!(score_of(&rising) > score_of(&fading), "the same votes, but one is being voted for now");
    }

    #[test]
    fn each_source_is_measured_on_its_own_scale() {
        let codeberg = popularity(&app("codeberg:a/b", "b", "", Some(1_800)));
        let github = popularity(&app("github:a/b", "b", "", Some(1_800)));
        assert!(codeberg > github, "1,800 stars is a lot on Codeberg and modest on GitHub");
        assert!(popularity(&app("aur:b", "b", "", Some(400))) > 0.7);
        assert_eq!(popularity(&app("github:a/b", "b", "", Some(10_000_000))), 1.0);
    }

    #[test]
    fn closeness_understands_how_people_type_names() {
        let c = |query: &str, name: &str, summary: &str| closeness(query, &app("github:a/b", name, summary, None));
        assert_eq!(c("Lumen", "lumen", ""), 1.0, "case does not matter");
        assert_eq!(c("lumen", "lumen-bin", ""), 1.0, "packaging suffixes are not part of the name");
        assert_eq!(c("vs code", "vscode", ""), 1.0, "nor are spaces");
        assert!(c("fire", "firefox", "") > c("fire", "campfire", ""), "the start of a name beats its middle");
        assert!(c("firef", "firefox", "") > c("fi", "firefox", ""), "more of the name typed is closer");
        assert!(c("text editor", "lumen", "Fast text editor") > c("text editor", "lumen", "Fast"));
        assert!(c("media player", "media-player", "") > c("media player", "player", "for media"));
        assert!(c("zzz", "lumen", "Fast text editor") < 0.2);
        assert_eq!(c("  ", "lumen", ""), 0.0);
    }

    #[test]
    fn what_else_is_known_breaks_ties() {
        let plain = app("github:a/tool", "tool", "", Some(500));
        let base = score("tool", &plain, Context::default());
        assert!(score("tool", &plain, Context { featured: true, ..Default::default() }) > base);
        let mut installed = plain.clone();
        installed.installed_version = Some("1.0".into());
        assert!(score("tool", &installed, Context::default()) > base);
        let mut flagged = plain.clone();
        flagged.warning = Some("out of date".into());
        assert!(score("tool", &flagged, Context::default()) < base);
        // The source's own order decides only when nothing else does.
        let first = score("tool", &plain, Context { position: 0, of: 5, ..Default::default() });
        let last = score("tool", &plain, Context { position: 4, of: 5, ..Default::default() });
        assert!(first > last && first - last < 0.06);
    }
}

#[cfg(test)]
mod weight_tests {
    use super::*;
    use crate::model::{AppId, Rating};

    fn app(id: &str, name: &str, summary: &str) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), name);
        app.summary = summary.to_string();
        app
    }

    #[test]
    fn a_well_used_app_about_the_thing_outranks_obscure_ones_named_for_it() {
        // What Flathub says of VacuumTube (2026-11-21): installs a month, downloads, ratings.
        let mut vacuum = app("flathub:rocks.shy.VacuumTube", "VacuumTube", "YouTube for TV, on your PC");
        vacuum.popularity = Some(15_000);
        vacuum.downloads = Some(216_000);
        vacuum.rating = Some(Rating { stars: 4.2, count: 81, spread: [0; 5] });
        vacuum.verified = true;
        let mut obscure = app("github:someone/youtube-thing", "youtube-thing", "A script");
        obscure.popularity = Some(12);
        let package = app("apt:youtube-helper", "youtube-helper", "helper for video sites");
        let ranked = sort(
            "youtube",
            vec![(obscure, Context::default()), (package, Context::default()), (vacuum.clone(), Context::default())],
        );
        assert_eq!(ranked[0].name, "VacuumTube", "{:?}", ranked.iter().map(|a| a.name.as_str()).collect::<Vec<_>>());

        // The app whose name is exactly what was typed is still first, popular or not.
        let exact = app("github:someone/youtube", "youtube", "Unofficial client");
        let ranked = sort("youtube", vec![(vacuum.clone(), Context::default()), (exact, Context::default())]);
        assert_eq!(ranked[0].name, "youtube");

        // And an app on record for the service counts as a near match even with no
        // word of it in its name or description.
        let listed = app("flathub:io.freetubeapp.FreeTube", "FreeTube", "A private video player");
        let plain = score("youtube", &listed, Context::default());
        let related = score("youtube", &listed, Context { related: true, ..Default::default() });
        assert!(related > plain + 0.25, "{related} vs {plain}");
    }

    #[test]
    fn a_test_settles_a_close_race_and_no_more() {
        let used = |id: &str, name: &str, installs| AppSummary { popularity: Some(installs), ..app(id, name, "") };
        let plain = Context { of: 1, ..Context::default() };
        let tested = Context { tested: true, ..plain };
        let failed = Context { failed_here: true, ..plain };
        let known = used("flathub:org.a.Notes", "Quick Notes", 1_500);
        let near = used("flathub:org.b.Notes", "Quick Notes", 1_000);
        let far = used("flathub:org.c.Notes", "Quick Notes", 100);
        assert!(score("notes", &near, plain) < score("notes", &known, plain));
        assert!(score("notes", &near, tested) > score("notes", &known, plain));
        assert!(score("notes", &far, tested) < score("notes", &known, plain));
        assert!(score("notes", &known, failed) < score("notes", &near, plain));
        // What merely turned up is not lifted for having been tested.
        assert_eq!(score("raycast", &near, tested), score("raycast", &near, plain));
        // Nor does it pass the app that was named.
        let named = used("flathub:org.d.Notes", "Notes", 100);
        assert!(score("notes", &known, tested) < score("notes", &named, plain));
    }

    #[test]
    fn an_app_everyone_expects_is_lifted_above_its_look_alikes() {
        // Two browsers' packages with the word in their names, nothing known of either.
        let real = app("winget:Mozilla.Firefox", "Mozilla Firefox", "Web browser");
        let other = app("winget:Someone.FirefoxTheme", "Firefox Theme Pack", "Themes");
        let ranked = sort(
            "firefox",
            vec![
                (other.clone(), Context::default()),
                (real.clone(), Context { essential: true, ..Default::default() }),
            ],
        );
        assert_eq!(ranked[0].id, real.id);
        // It does not beat the app whose name is exactly what was typed.
        let exact = app("github:someone/firefox", "firefox", "A thing called firefox");
        let ranked = sort(
            "firefox",
            vec![(real, Context { essential: true, ..Default::default() }), (exact.clone(), Context::default())],
        );
        assert_eq!(ranked[0].id, exact.id);
    }
}
