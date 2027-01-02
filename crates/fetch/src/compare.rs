//! One app at each of its sources, side by side: what each asks for it, whether it runs
//! here, how new its version is, who published it and checked it, how it is kept up to date
//! and what it takes. For whoever wants to choose where to get it, in every Crumpet app.
//!
//! An app asks its sources (when the comparison is opened, not before: every source of every
//! page asked for would use up what GitHub allows in an hour), and says of each what is known
//! so far in a [`Side`]. Here is which rows there are, what stands in them and which is the
//! better one. The texts are in English, for the app to translate.

use crate::anticheat::Blocked;
use crate::compat::Level;
use crate::model::{age_label, human_size, AppDetails, AppId, AppSummary, InstallOption, SourceKind};
use crate::plan::Action;
use crate::safety::{self, About, Fact, Mark};
use crate::{advice, refine};

/// How a cell reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reads {
    /// As nothing in particular.
    #[default]
    Plain,
    /// As the better of them.
    Better,
    /// As something to mind.
    Mind,
}
use Reads::{Better, Mind, Plain};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub note: String,
    pub reads: Reads,
    /// Of a price: what it was before the sale, and how much is off.
    pub was: String,
    pub off: String,
    /// Its source has not answered yet.
    pub asking: bool,
    /// Its text is somebody's name for something (a publisher, a licence, a version), and is
    /// not to be translated. Its note is.
    pub name: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: &'static str,
    /// It is what each asks for the app: always beside each.
    pub price: bool,
    /// One for each source, in their order.
    pub cells: Vec<Cell>,
}

/// What is known of the app at one of its sources.
#[derive(Debug, Clone, Copy)]
pub enum Answer<'a> {
    Waiting,
    /// What it has of the app, and what it says itself of how safe this one app is (what a
    /// Flatpak asks to reach, whether a snap is confined).
    Has(&'a AppDetails, &'a [Fact]),
    /// It could not be asked (offline, taken down, asked too often).
    Silent,
}

/// One source, with what only the app knows of it.
#[derive(Debug, Clone)]
pub struct Side<'a> {
    pub answer: Answer<'a>,
    /// What is known of it without an answer: whose it is, the repository it is in.
    pub listed: AppSummary,
    /// The version a search said it has.
    pub version: String,
    /// What it asks for the app, as the app shows prices (see [`price_said`]).
    pub price: Cell,
    /// It has nothing of the app that installs on this device, nor is any of it here.
    pub nothing_here: bool,
    /// Made for Android and run here by an engine of its own, as F-Droid's are on a Linux.
    pub from_android: bool,
    /// What keeps a game's anti-cheat from running here.
    pub blocked: Option<Blocked>,
    /// As the app shows them beside a source.
    pub rating: String,
    pub used: String,
    pub licence: String,
}

impl<'a> Side<'a> {
    pub fn new(listed: AppSummary, answer: Answer<'a>) -> Side<'a> {
        Side {
            answer,
            listed,
            version: String::new(),
            price: Cell::default(),
            nothing_here: false,
            from_android: false,
            blocked: None,
            rating: String::new(),
            used: String::new(),
            licence: String::new(),
        }
    }

    fn details(&self) -> Option<&'a AppDetails> {
        match self.answer {
            Answer::Has(details, _) => Some(details),
            Answer::Waiting | Answer::Silent => None,
        }
    }

    fn summary(&self) -> &AppSummary {
        self.details().map_or(&self.listed, |details| &details.summary)
    }

    fn own(&self) -> &'a [Fact] {
        match self.answer {
            Answer::Has(_, own) => own,
            Answer::Waiting | Answer::Silent => &[],
        }
    }

    fn option(&self) -> Option<&'a InstallOption> {
        self.details()?.release.as_ref()?.options.first()
    }
}

fn cell(reads: Reads, text: &str) -> Cell {
    Cell { text: text.to_string(), reads, ..Cell::default() }
}

fn cell_with(reads: Reads, text: &str, note: &str) -> Cell {
    Cell { note: note.to_string(), ..cell(reads, text) }
}

/// Every row there is to say something in. `by_us` is what is said where the app that asks
/// brings the new versions itself ("By Crumpet Market": whole, for a gap after one word is
/// no text a translation is found by), `system` the name of this device's.
pub fn rows(sides: &[Side], by_us: &str, system: &str, now: u64) -> Vec<Row> {
    let row = |name: &'static str, cells: Vec<Cell>| Row { name, price: false, cells };
    // Known of a source without asking it.
    let of_each = |fill: &dyn Fn(&Side) -> Cell| sides.iter().map(fill).collect::<Vec<Cell>>();
    // What only its source can say: until it has answered, that is said.
    let answered = |fill: &dyn Fn(&Side, &AppDetails) -> Cell| {
        of_each(&|side| match side.answer {
            Answer::Has(details, _) => fill(side, details),
            Answer::Silent => Cell::default(),
            Answer::Waiting => Cell { asking: true, ..Cell::default() },
        })
    };
    let mut prices = of_each(&|side| side.price.clone());
    mark_prices(&mut prices);
    let ids: Vec<Option<AppId>> = sides.iter().map(|side| Some(side.summary().id.clone())).collect();
    let mut versions = of_each(&|side| match (side.answer, side.version.as_str()) {
        (Answer::Has(details, _), _) => version(details),
        // (What a search said of one that has not answered, or could not.)
        (_, said) if !said.is_empty() => cell(Plain, said),
        (Answer::Silent, _) => Cell::default(),
        (Answer::Waiting, _) => Cell { asking: true, ..Cell::default() },
    });
    mark_versions(&ids, &mut versions);
    let named = |mut cells: Vec<Cell>| {
        cells.iter_mut().for_each(|cell| cell.name = !cell.text.is_empty());
        cells
    };
    let size = |bytes: Option<u64>| cell(Plain, &human_size(bytes.unwrap_or(0)));
    vec![
        Row { price: true, ..row("Price", prices) },
        row("Runs here", answered(&|side, details| runs_here(details, side.nothing_here, side.blocked.as_ref()))),
        row("Version", named(versions)),
        row("Last update", answered(&|_, details| last_update(details, now))),
        row("Checked", of_each(&|side| reviewed(side.summary(), side.option(), side.own(), system))),
        row(
            "Sandbox",
            of_each(&|side| match side.option().is_none() && side.from_android {
                // (Android would keep it apart, and is not here: what does instead is known
                // once there is a file.)
                true => Cell { asking: matches!(side.answer, Answer::Waiting), ..Cell::default() },
                false => sandbox(side.summary(), side.option(), side.own(), system),
            }),
        ),
        row("Published by", named(answered(&|side, _| publisher(side.summary(), system)))),
        row("Updates", of_each(&|side| updates(side.summary().id.source, side.option(), by_us))),
        row("Copy protection", of_each(&|side| copy_protection(side.summary().id.source))),
        row(
            "Also needs",
            answered(&|_, details| match &details.summary.also_needs {
                // (A launcher's or a company's own name.)
                Some(needs) => Cell { name: true, ..cell(Mind, needs.launcher.as_deref().unwrap_or(&needs.account)) },
                None => Cell::default(),
            }),
        ),
        row(
            "Cloud saves",
            answered(&|_, details| match details.summary.cloud_saves {
                true => cell(Better, "Yes"),
                false => Cell::default(),
            }),
        ),
        row("Download size", answered(&|side, _| size(side.option().map(|option| option.asset.size)))),
        row("Takes up", answered(&|_, details| size(details.summary.installed_size.or(details.summary.space)))),
        row("Rating", answered(&|side, _| cell(Plain, &side.rating))),
        row("Used by", answered(&|side, _| cell(Plain, &side.used))),
        row("Licence", named(answered(&|side, _| cell(Plain, &side.licence)))),
    ]
}

fn version(details: &AppDetails) -> Cell {
    match details.summary.id.source {
        // (A website's and a shop's stand-in for a version is no version.)
        SourceKind::Web | SourceKind::XboxCloud | SourceKind::Steam | SourceKind::Epic => Cell::default(),
        _ => {
            let known = details.release.as_ref().map(|release| &release.version);
            cell(Plain, known.or(details.summary.version.as_ref()).map(String::as_str).unwrap_or_default())
        }
    }
}

fn last_update(details: &AppDetails, now: u64) -> Cell {
    // (A shop says when a game came out, not when it last changed.)
    if is_shop(details.summary.id.source) {
        return Cell::default();
    }
    let date = details.release.as_ref().map(|release| release.published.as_str()).unwrap_or_default();
    cell(Plain, &age_label(date, now))
}

/// The rows worth showing: a row nobody has an answer for is left out, and one where all say
/// the same is taken out (the second of what is returned, each with its one cell), so that
/// what is left is what they differ in. While some are still being asked, every row stays
/// where it is.
pub fn worth_showing(rows: Vec<Row>, asking: bool) -> (Vec<Row>, Vec<(&'static str, Cell)>) {
    if asking {
        return (rows, Vec::new());
    }
    let (mut shown, mut same) = (Vec::new(), Vec::new());
    for row in rows {
        let Some(first) = row.cells.first().cloned() else { continue };
        if row.cells.iter().all(|cell| cell.text.is_empty() && cell.note.is_empty()) {
            continue;
        }
        let alike = |cell: &Cell| {
            (&cell.text, &cell.note, &cell.was) == (&first.text, &first.note, &first.was) && !cell.text.is_empty()
        };
        // (What it costs is always beside each: it is what people look for first.)
        if row.cells.len() > 1 && !row.price && row.cells.iter().all(alike) {
            same.push((row.name, first));
        } else {
            shown.push(row);
        }
    }
    (shown, same)
}

/// Is what this source gives away often a program that somebody else sells: a script or
/// a listing that fetches a file its buyers have, or a trial? Such a source is not said
/// to have it "Free" beside a store that asks money for it.
fn may_need_a_purchase(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Aur
            | SourceKind::Own
            | SourceKind::Repo
            | SourceKind::FlatpakStore
            | SourceKind::Recipe
            | SourceKind::Homebrew
            | SourceKind::Winget
            | SourceKind::Snap
            | SourceKind::Scoop
            | SourceKind::AppImageHub
            | SourceKind::DebGet
            | SourceKind::Obtainium
    )
}

/// Does this source ask money for the app, by the price it gave, if it gave one? A place
/// that sells things and has not said is taken to: what it asks may come later.
/// `free` is the word the app shows for no price.
pub fn asks_money(kind: Option<SourceKind>, price: Option<&str>, free: &str) -> bool {
    match price.and_then(|price| if price == free { Some(0) } else { cents(price) }) {
        Some(cents) => cents > 0,
        None => {
            kind.is_some_and(|kind| !matches!(kind, SourceKind::Torrent | SourceKind::Web))
                && price_said(kind, "", false).is_empty()
        }
    }
}

/// What a source asks for the app, in words: what it said itself (`said`), else "Free"
/// where it sells nothing. Empty for a torrent and a website, which have no price; for a
/// store that has not said; and for a source whose copy may need one bought elsewhere,
/// where another does ask money (`sold`).
pub fn price_said(kind: Option<SourceKind>, said: &str, sold: bool) -> String {
    let Some(kind) = kind.filter(|kind| !matches!(kind, SourceKind::Torrent | SourceKind::Web)) else {
        return String::new();
    };
    // (Nothing said of it: does this place sell anything at all?)
    let free = refine::cost(&AppSummary::new(AppId::new(kind, "any"), "")) == Some(0);
    if sold && free && may_need_a_purchase(kind) {
        return String::new();
    }
    match said.is_empty() && free {
        true => "Free".to_string(),
        false => said.to_string(),
    }
}

/// Who checks what is published there, in a few words.
fn reviewed(summary: &AppSummary, option: Option<&InstallOption>, own: &[Fact], system: &str) -> Cell {
    let kind = summary.id.source;
    let facts = safety::of_app(summary, option, own.to_vec(), system);
    let said = advice::verdict(&facts, kind, &safety::reviewer(summary, system));
    let review = facts.iter().find(|fact| fact.about == About::Review).map(|fact| fact.mark);
    // (Its first words are about the review, where it has any to say of one.)
    let brief = said.first().filter(|brief| brief.text.contains("eviewed") || brief.text.starts_with("Made by"));
    match (review, brief) {
        (Some(Mark::Good), Some(brief)) => cell(Better, &brief.text),
        (Some(Mark::Risk), Some(brief)) => cell(Mind, &brief.text),
        (_, Some(brief)) => cell(Plain, &brief.text),
        _ => match kind {
            SourceKind::Snap | SourceKind::Winget | SourceKind::OpenStore => cell(Plain, "Automatic checks"),
            SourceKind::Epic | SourceKind::Launchers | SourceKind::Recipe => cell(Plain, "Its maker publishes it"),
            SourceKind::Repo | SourceKind::FlatpakStore => cell(Plain, "Up to whoever runs it"),
            _ => Cell::default(),
        },
    }
}

/// Is this an Android app on a Linux, whoever brings it?
fn through_teacake(action: &Action) -> bool {
    matches!(action, Action::AndroidApp | Action::GooglePlay | Action::SetUpGooglePlay)
}

/// Whether it is kept apart from the person's files and other programs. Where each app
/// asks for what it may reach, it is the better one only once that is known (`own`) and
/// is nothing much: a Flatpak that reads all the person's files is held by very little.
fn sandbox(summary: &AppSummary, option: Option<&InstallOption>, own: &[Fact], system: &str) -> Cell {
    // (By an engine of its own, which is no sandbox of the system's: what it does is said
    // among the page's security details.)
    if option.is_some_and(|option| through_teacake(&option.plan.action)) {
        return cell(Plain, "Through Teacake");
    }
    let facts = safety::of_app(summary, option, own.to_vec(), system);
    let Some(fact) = facts.iter().find(|fact| fact.about == About::Access) else { return Cell::default() };
    // (A Flatpak file on its maker's page asks for as much, and nobody there says what.)
    let says_itself = matches!(
        summary.id.source,
        SourceKind::Flathub | SourceKind::FlatpakStore | SourceKind::Snap | SourceKind::OpenStore
    ) || option.is_some_and(|option| option.plan.action == Action::FlatpakBundle);
    match advice::sandboxed(fact) {
        Some(true) if fact.mark == Mark::Good && !(says_itself && own.is_empty()) => cell(Better, "Sandboxed"),
        Some(true) => {
            let wide = fact.permissions.iter().find(|permission| permission.mark == Mark::Risk);
            cell_with(Plain, "Sandboxed", wide.map(|permission| permission.text.as_str()).unwrap_or_default())
        }
        Some(false) if fact.mark == Mark::Risk => cell(Mind, "Not sandboxed"),
        Some(false) => cell(Plain, "Not sandboxed"),
        None => match summary.id.source {
            SourceKind::Snap | SourceKind::OpenStore => cell(Plain, "Usually sandboxed"),
            SourceKind::Web | SourceKind::XboxCloud => cell(Better, "Kept in the browser"),
            _ => Cell::default(),
        },
    }
}

/// Who brings its new versions: of the file it would install, where that is known.
fn updates(kind: SourceKind, option: Option<&InstallOption>, by_us: &str) -> Cell {
    use SourceKind as S;
    match option.map(|option| (&option.plan.action, option.asset.adds_source.is_some())) {
        // (Only fetched: the next one is fetched and unpacked the same way.)
        Some((Action::Reveal, _)) => return cell(Mind, "You do it yourself"),
        Some((Action::SystemPackage, true)) => return cell(Plain, "With your system"),
        _ => {}
    }
    match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk | S::OpenStore => cell(Plain, "With your system"),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay | S::Snap => cell(Plain, "By its store"),
        S::Launchers => cell(Plain, "By its launcher"),
        S::Web | S::XboxCloud => cell(Plain, "Always current"),
        S::Gog => cell(Mind, "You do it yourself"),
        // (A game from Amazon gets none any more, which its page says. What the free-to-play
        // list leads to brings its own new versions, each in its way.)
        S::Torrent | S::Retro | S::Amazon | S::FreeToGame => Cell::default(),
        // (Bought there and fetched by hand, where only its page can be opened.)
        S::Itch if option.is_none_or(|option| option.plan.action == Action::OpenStore) => Cell::default(),
        S::Itch => cell_with(Plain, by_us, "While you are signed in to itch.io"),
        // (Another model is another one to install.)
        S::HuggingFace => Cell::default(),
        _ => cell(Plain, by_us),
    }
}

/// Whether a bought copy is tied to its store.
fn copy_protection(kind: SourceKind) -> Cell {
    match kind {
        SourceKind::Gog => cell(Better, "None"),
        SourceKind::Steam | SourceKind::Epic => cell(Plain, "Up to its maker"),
        _ => Cell::default(),
    }
}

/// Who put it there: its maker, a volunteer, the system's packagers; and whether its
/// source has made sure of it, where it does that.
fn publisher(summary: &AppSummary, system: &str) -> Cell {
    use SourceKind as S;
    let author = summary.author.trim();
    let said = |text: &str, note: &str, reads: Reads| cell_with(reads, text, note);
    match summary.id.source {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Apk => said(&safety::reviewer(summary, system), "", Plain),
        _ if author.is_empty() => Cell::default(),
        S::Aur => said(author, "By a volunteer", Plain),
        _ if summary.verified => said(author, "Confirmed", Better),
        S::Flathub | S::Snap => said(author, "Not confirmed", Plain),
        _ => said(author, "", Plain),
    }
}

/// Does it run on this device, and as what?
fn runs_here(details: &AppDetails, nothing: bool, blocked: Option<&crate::anticheat::Blocked>) -> Cell {
    let summary = &details.summary;
    if nothing {
        return cell(Mind, "Not for this device");
    }
    let option = details.release.as_ref().and_then(|release| release.options.first());
    let action = option.map(|option| &option.plan.action);
    // (A shop says so of its game in words, whatever fetches it.)
    let warning = summary.warning.as_deref().unwrap_or_default();
    let for_windows = warning.starts_with("Made for Windows"); // (not shown)
    let for_android = warning.starts_with("Made for Android"); // (not shown)
    let through = match summary.id.source {
        SourceKind::Web | SourceKind::XboxCloud => "In a browser",
        _ if summary.through_proton || action == Some(&Action::WindowsApp) || for_windows => "Through Proton",
        _ if action.is_some_and(through_teacake) || for_android => "Through Teacake",
        _ => "",
    };
    let runs = advice::runs_line(warning, blocked).map(|(runs, _, _)| runs);
    let (mark, note) = match runs {
        Some(advice::Runs::Badly) => (Mind, "Something stops it here"),
        Some(advice::Runs::Partly) => (Plain, "It may need some care"),
        Some(advice::Runs::Well) if !through.is_empty() => (Plain, "Runs well here"),
        _ => (Plain, ""),
    };
    if !through.is_empty() {
        return cell_with(mark, through, note);
    }
    // Made for exactly this device, or it runs with something to know about it: another
    // processor's, run through the system's emulation.
    let caveat = option.filter(|option| option.verdict.level != Level::Native).map(|option| &option.verdict.note);
    match caveat {
        Some(Some(caveat)) => cell_with(mark, caveat, note),
        Some(None) => cell_with(mark, "Made for this system", note),
        None => cell_with(if mark == Plain { Better } else { mark }, "Made for this system", note),
    }
}

/// Which of these versions are the newest, and which are older than another of them:
/// marked so, where they differ. (A system's packaging of a version is that version, and one
/// without a number, such as "latest", is neither newer nor older.)
fn mark_versions(ids: &[Option<AppId>], cells: &mut [Cell]) {
    let apps: Vec<Option<AppSummary>> = ids
        .iter()
        .zip(cells.iter())
        .map(|(id, cell)| {
            let mut app = AppSummary::new(id.clone()?, "");
            let version = match app.id.source {
                SourceKind::Itch => crate::version::makers_number(&cell.text).unwrap_or_default(),
                _ => &cell.text,
            };
            app.version = Some(version.to_string()).filter(|version| !version.is_empty());
            app.version.is_some().then_some(app)
        })
        .collect();
    let newer = |than: &AppSummary, other: &AppSummary| advice::newer_of(other, than).is_some_and(|o| o.is_gt());
    let marks: Vec<Reads> = apps
        .iter()
        .map(|app| {
            let Some(app) = app else { return Plain };
            let others = || apps.iter().flatten().filter(|other| other.id != app.id);
            if others().any(|other| newer(app, other)) {
                Mind
            } else if others().any(|other| newer(other, app)) {
                Better
            } else {
                Plain
            }
        })
        .collect();
    for (cell, mark) in cells.iter_mut().zip(marks) {
        cell.reads = mark;
        if mark == Mind {
            cell.note = "Older".into();
        }
    }
}

/// The lowest of these prices, where they differ and are in the same money. None is where
/// one of them has it for nothing, or the person has it already: a tick on what is sold
/// would send them past that.
fn mark_prices(cells: &mut [Cell]) {
    let said: Vec<&Cell> = cells.iter().filter(|cell| !cell.text.is_empty()).collect();
    let money = |cell: &Cell| money_of(&cell.text);
    let Some(first) = said.first().map(|cell| money(cell)) else { return };
    if said.iter().any(|cell| cents(&cell.text).is_none_or(|sum| sum == 0) || money(cell) != first) {
        return;
    }
    let sums: Vec<Option<u64>> = cells.iter().map(|cell| cents(&cell.text)).collect();
    let Some(least) = sums.iter().flatten().min().copied() else { return };
    if sums.iter().flatten().all(|sum| *sum == least) {
        return;
    }
    for (cell, sum) in cells.iter_mut().zip(sums) {
        if sum == Some(least) {
            cell.reads = Better;
        }
    }
}

/// Which money a price is in: all of it that is no number ("$", "CDN$", "PLN").
fn money_of(price: &str) -> String {
    price.chars().filter(|c| !c.is_ascii_digit() && !c.is_whitespace() && !matches!(c, '.' | ',')).collect()
}

/// A price as a sum.
fn cents(price: &str) -> Option<u64> {
    match price {
        "Free" => Some(0),
        price => safety::price_cents(price),
    }
}

/// Does this place sell games, and give the day one came out, not when it last changed?
pub fn is_shop(kind: SourceKind) -> bool {
    matches!(
        kind,
        SourceKind::Gog
            | SourceKind::Steam
            | SourceKind::Epic
            | SourceKind::Amazon
            | SourceKind::Launchers
            | SourceKind::XboxCloud
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &'static str, cells: &[&str]) -> Row {
        Row { name, price: name == "Price", cells: cells.iter().map(|text| cell(Plain, text)).collect() }
    }

    /// What nobody answers is left out, and what is the same everywhere is one line;
    /// the price is always beside each.
    #[test]
    fn only_what_differs_is_a_row() {
        let rows = || {
            vec![
                row("Price", &["Free", "Free"]),
                row("Version", &["1.0", "2.0"]),
                row("Licence", &["GPL", "GPL"]),
                row("Rating", &["", ""]),
                row("Download", &["5 MB", ""]),
            ]
        };
        let names = |rows: &[Row]| rows.iter().map(|row| row.name).collect::<Vec<_>>();
        let (shown, same) = worth_showing(rows(), false);
        assert_eq!(names(&shown), ["Price", "Version", "Download"]);
        assert_eq!(same, [("Licence", cell(Plain, "GPL"))]);
        // While one is still being asked nothing moves.
        let (shown, same) = worth_showing(rows(), true);
        assert_eq!(shown.len(), 5);
        assert_eq!(same, []);
    }

    #[test]
    fn the_newest_version_and_the_lowest_price_are_marked() {
        let ids: Vec<Option<AppId>> =
            ["github:openfern/fern", "pacman:fern", "aur:fern", "flathub:org.fern.Fern"].map(AppId::parse).to_vec();
        let mut cells: Vec<Cell> = row("Version", &["2.1.0", "2.1.0-3", "1.9-1", ""]).cells;
        mark_versions(&ids, &mut cells);
        assert_eq!(cells.iter().map(|cell| cell.reads).collect::<Vec<_>>(), [Better, Better, Mind, Plain]);
        // itch.io's is often a day, or a number of its own, which is newer than nothing.
        let ids = ["itch:https://fern.itch.io/fern", "github:openfern/fern"].map(AppId::parse).to_vec();
        for (itch, reads) in [
            ("2026-02-02", [Plain, Plain]),
            ("build 12 (2026-02-02)", [Plain, Plain]),
            ("latest", [Plain, Plain]),
            ("2026.02.02 (2026-02-03)", [Plain, Plain]),
            ("v1.2 (2026-02-02)", [Mind, Better]),
        ] {
            let mut cells: Vec<Cell> = row("Version", &[itch, "1.4"]).cells;
            mark_versions(&ids, &mut cells);
            assert_eq!(cells.iter().map(|cell| cell.reads).collect::<Vec<_>>(), reads, "{itch}");
        }
        // One of theirs that is only a page to open is not kept up to date from here.
        assert_eq!(updates(SourceKind::Itch, None, "By us"), Cell::default());
        // A word is no number, and what is built or packed anew is no newer app.
        let ids = ["github:openfern/fern", "flathub:org.fern.Fern"].map(AppId::parse).to_vec();
        for (versions, reads) in [
            (["nightly", "2.1.0"], [Plain, Plain]),
            (["2.1.0", "latest"], [Plain, Plain]),
            (["v2.1.0", "2.1.0+git5"], [Plain, Plain]),
            (["2.1.0-1", "2.1.0"], [Plain, Plain]),
            (["2.1.0-rc1", "2.1.0"], [Mind, Better]),
            (["2026-02-02", "2026-02-05"], [Mind, Better]),
        ] {
            let mut cells: Vec<Cell> = row("Version", &versions).cells;
            mark_versions(&ids, &mut cells);
            assert_eq!(cells.iter().map(|cell| cell.reads).collect::<Vec<_>>(), reads, "{versions:?}");
        }
        let mut cells: Vec<Cell> = row("Price", &["$59.99", "$17.99", ""]).cells;
        mark_prices(&mut cells);
        assert_eq!(cells.iter().map(|cell| cell.reads).collect::<Vec<_>>(), [Plain, Better, Plain]);
        // In two kinds of money, or beside one that has it for nothing or that they have it
        // at, none is said to be the lowest.
        for prices in [["$59.99", "17,99€", ""], ["$59.99", "$17.99", "Free"], ["$59.99", "$17.99", "Yours"]] {
            let mut cells: Vec<Cell> = row("Price", &prices).cells;
            mark_prices(&mut cells);
            assert!(cells.iter().all(|cell| cell.reads == Plain), "{prices:?}");
        }
        // The same everywhere: none is the lowest.
        let mut cells: Vec<Cell> = row("Price", &["$5", "$5"]).cells;
        mark_prices(&mut cells);
        assert!(cells.iter().all(|cell| cell.reads == Plain));
    }

    /// A sandbox is the better thing only where it is known to hold; and what is made for
    /// Windows is not said to be made for this system, whichever shop it is from.
    #[test]
    fn nothing_is_said_kinder_than_it_is() {
        let app = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "Fern");
        let flatpak = app("flathub:org.fern.Fern");
        let said = |own: &[Fact]| {
            let cell = sandbox(&flatpak, None, own, "Arch Linux");
            (cell.text.to_string(), cell.reads, !cell.note.is_empty())
        };
        let asks = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(|one| one.to_string()).collect();
            safety::of_flatpak("org.fern.Fern", &files, &[], &[], &[], &[])
        };
        assert_eq!(said(&[]), ("Sandboxed".to_string(), Plain, false), "not known yet what it asks for");
        assert_eq!(said(&asks(&[])), ("Sandboxed".to_string(), Better, false));
        assert_eq!(said(&asks(&["host"])), ("Sandboxed".to_string(), Plain, true), "it holds very little");
        // A Flatpak file beside a project's other downloads: what it asks for is not known.
        let platform = crate::Platform::preset("linux-x64-arch").unwrap();
        let catalog = crate::Catalog::new(platform, std::sync::Arc::new(crate::demo::DemoHttp), crate::demo::index());
        let mut project = catalog.details(&AppId::parse("github:relay-app/relay").unwrap()).unwrap();
        let mut file = project.release.take().unwrap().options.remove(0);
        file.plan.action = Action::FlatpakBundle;
        let cell = sandbox(&project.summary, Some(&file), &[], "Arch Linux");
        assert_eq!((cell.text.as_str(), cell.reads), ("Sandboxed", Plain));
        // An Android app on a Linux: Android is not there to keep it apart.
        file.plan.action = Action::AndroidApp;
        let cell = sandbox(&app("fdroid:org.fern"), Some(&file), &[], "Arch Linux");
        assert_eq!((cell.text.as_str(), cell.reads), ("Through Teacake", Plain));
        let snap = sandbox(&app("snap:fern"), None, &safety::of_snap("classic"), "Ubuntu");
        assert_eq!((snap.text.as_str(), snap.reads), ("Not sandboxed", Mind));
        for (id, warning) in [
            ("gog:1", crate::source::gog::ON_LINUX),
            ("epic:1", crate::source::epic::ON_LINUX),
            (
                "steam:1",
                "Made for Windows. On Linux, Steam runs it through Proton, which works for most games but not all.",
            ),
        ] {
            let Some(mut summary) = AppId::parse(id).map(|id| AppSummary::new(id, "Fern")) else { panic!("{id}") };
            summary.warning = Some(warning.to_string());
            let details = AppDetails {
                summary,
                release: None,
                unavailable_reason: None,
                versions: vec![],
                history: vec![],
                marks: vec![],
            };
            let cell = runs_here(&details, false, None);
            assert_eq!((cell.text.as_str(), cell.reads), ("Through Proton", Plain), "{id}");
        }
    }

    /// A torrent never has a price, and a script for something sold elsewhere is not a
    /// way to have it free.
    #[test]
    fn free_is_said_only_where_it_is_so() {
        assert_eq!(price_said(Some(SourceKind::Flathub), "", false), "Free");
        assert_eq!(price_said(Some(SourceKind::Aur), "", false), "Free");
        assert_eq!(price_said(Some(SourceKind::Aur), "", true), "");
        assert_eq!(price_said(Some(SourceKind::Aur), "Free", true), "");
        // A list of files that makers publish, some of them of a program they sell.
        for list in [SourceKind::Scoop, SourceKind::AppImageHub, SourceKind::DebGet, SourceKind::Obtainium] {
            assert_eq!(
                (price_said(Some(list), "", false), price_said(Some(list), "", true)),
                ("Free".into(), "".into())
            );
        }
        assert_eq!(price_said(Some(SourceKind::Torrent), "Free", false), "");
        assert_eq!(price_said(Some(SourceKind::Web), "", false), "");
        assert_eq!(price_said(Some(SourceKind::Steam), "", false), "");
        assert_eq!(price_said(Some(SourceKind::Steam), "$9.99", true), "$9.99");
        // A shop that has not said its price may well ask one.
        assert!(asks_money(Some(SourceKind::Steam), None, "Free"));
        assert!(asks_money(Some(SourceKind::Steam), Some("$9.99"), "Free"));
        assert!(!asks_money(Some(SourceKind::Steam), Some("Free"), "Free"));
        assert!(!asks_money(Some(SourceKind::Aur), None, "Free"));
        assert!(
            !asks_money(Some(SourceKind::Torrent), None, "Free") && !asks_money(Some(SourceKind::Web), None, "Free")
        );
    }

    /// Each row says what its name says of each source, in the sources' order, and the better
    /// price and version are marked.
    #[test]
    fn what_each_source_answered_stands_in_its_own_row() {
        let platform = crate::Platform::preset("linux-x64-arch").unwrap();
        let catalog = crate::Catalog::new(platform, std::sync::Arc::new(crate::demo::DemoHttp), crate::demo::index());
        let known = catalog.details(&AppId::parse("github:relay-app/relay").unwrap()).unwrap();
        let of = |id: &str, version: &str, bytes: u64| {
            let mut details = known.clone();
            details.summary.id = AppId::parse(id).unwrap();
            details.summary.installed_size = Some(bytes * 3);
            let release = details.release.as_mut().unwrap();
            release.version = version.to_string();
            release.options[0].asset.size = bytes;
            details
        };
        let (mut new, old) = (of("github:openfern/fern", "2.1.0", 5_000_000), of("aur:fern", "1.9-1", 7_000_000));
        new.summary.also_needs = Some(crate::model::AlsoNeeds {
            account: "Fern".into(),
            launcher: Some("Fern Launcher".into()),
            page: None,
        });
        let side = |details, price: &str, says: [&str; 3]| Side {
            price: cell(Plain, price),
            rating: says[0].into(),
            used: says[1].into(),
            licence: says[2].into(),
            ..Side::new(known.summary.clone(), Answer::Has(details, &[]))
        };
        let sides =
            [side(&new, "$59.99", ["4.5", "900 people", "MIT"]), side(&old, "$17.99", ["3.0", "20 people", "GPL"])];
        let rows = rows(&sides, "By Crumpet Test", "Arch Linux", 0);
        let said = |name: &str| {
            let cells = &rows.iter().find(|row| row.name == name).unwrap().cells;
            [0, 1].map(|at| (cells[at].text.clone(), cells[at].reads))
        };
        let plain = |one: &str, other: &str| [(one.to_string(), Plain), (other.to_string(), Plain)];
        assert_eq!(said("Price"), [("$59.99".into(), Plain), ("$17.99".into(), Better)]);
        assert_eq!(said("Version"), [("2.1.0".into(), Better), ("1.9-1".into(), Mind)]);
        assert_eq!(said("Download size"), plain(&human_size(5_000_000), &human_size(7_000_000)));
        assert_eq!(said("Takes up"), plain(&human_size(15_000_000), &human_size(21_000_000)));
        assert_eq!(said("Rating"), plain("4.5", "3.0"));
        assert_eq!(said("Used by"), plain("900 people", "20 people"));
        assert_eq!(said("Licence"), plain("MIT", "GPL"));
        assert_eq!(said("Updates")[0].0, "By Crumpet Test");
        assert_eq!(said("Also needs")[0], ("Fern Launcher".into(), Mind));
        assert!(rows.iter().filter(|row| row.price).map(|row| row.name).eq(["Price"]));
        // What somebody gave it as a name is not to be translated.
        let names = rows.iter().filter(|row| row.cells.iter().any(|cell| cell.name)).map(|row| row.name);
        assert!(names.eq(["Version", "Published by", "Also needs", "Licence"]));
        // Nothing but a note is something to show.
        let noted = Row { name: "Price", price: true, cells: vec![cell_with(Plain, "", "Not now"), Cell::default()] };
        assert_eq!(worth_showing(vec![noted], false).0.len(), 1);
    }

    /// Android keeps what F-Droid has apart, and is not there on a Linux: nothing is said of a
    /// sandbox until there is a file, and what runs it.
    #[test]
    fn an_android_app_on_a_linux_is_not_said_to_be_sandboxed() {
        let listed = AppSummary::new(AppId::parse("fdroid:org.fern").unwrap(), "Fern");
        let said = |from_android: bool, answer: Answer| {
            let side = Side { from_android, ..Side::new(listed.clone(), answer) };
            let rows = rows(&[side], "By Crumpet Test", "Arch Linux", 0);
            let cell = rows.iter().find(|row| row.name == "Sandbox").unwrap().cells[0].clone();
            (cell.text, cell.asking)
        };
        assert_eq!(said(false, Answer::Waiting), ("Sandboxed".into(), false), "on an Android");
        assert_eq!(said(true, Answer::Waiting), ("".into(), true));
        assert_eq!(said(true, Answer::Silent), ("".into(), false));
        assert_eq!(updates(SourceKind::Amazon, None, "By Crumpet Test"), Cell::default());
    }

    /// What is to be minded is never ticked, nor the other way round: whether it runs here, who
    /// published it, and whether anybody reviewed it.
    #[test]
    fn a_tick_is_given_only_for_what_was_made_sure_of() {
        let platform = crate::Platform::preset("linux-x64-arch").unwrap();
        let catalog = crate::Catalog::new(platform, std::sync::Arc::new(crate::demo::DemoHttp), crate::demo::index());
        let mut app = catalog.details(&AppId::parse("github:relay-app/relay").unwrap()).unwrap();
        let said = |cell: Cell| (cell.text.to_string(), cell.reads);
        app.summary.warning = None;
        assert_eq!(said(runs_here(&app, false, None)), ("Made for this system".into(), Better));
        assert_eq!(said(runs_here(&app, true, None)), ("Not for this device".into(), Mind));
        // (What Google Play brings to a Linux is no more made for it than any Android file.)
        for action in [Action::AndroidApp, Action::GooglePlay, Action::SetUpGooglePlay] {
            let mut android = app.clone();
            let file = &mut android.release.as_mut().unwrap().options[0];
            file.plan.action = action;
            assert_eq!(sandbox(&android.summary, Some(file), &[], "Arch Linux"), cell(Plain, "Through Teacake"));
            assert_eq!(said(runs_here(&android, false, None)), ("Through Teacake".into(), Plain));
        }
        let blocked = crate::anticheat::Blocked {
            game: "Fern".into(),
            block: crate::anticheat::Block::Denied,
            anticheats: vec![],
            page: None,
        };
        let cell = runs_here(&app, false, Some(&blocked));
        assert_eq!((cell.reads, cell.note.as_str()), (Mind, "Something stops it here"));
        let mut listed = AppSummary::new(AppId::parse("flathub:org.fern.Fern").unwrap(), "Fern");
        listed.author = "Fern Makers".into();
        for (verified, note, reads) in [(false, "Not confirmed", Plain), (true, "Confirmed", Better)] {
            listed.verified = verified;
            let cell = publisher(&listed, "Arch Linux");
            assert_eq!((cell.note.as_str(), cell.reads), (note, reads));
        }
        let review = |id: &str| {
            let app = AppSummary::new(AppId::parse(id).unwrap(), "Fern");
            reviewed(&app, None, &[], "Arch Linux").reads
        };
        assert_eq!((review("flathub:org.fern.Fern"), review("aur:fern")), (Better, Mind));
    }

    /// A source that has not answered is said to be asked still, and one that could not be
    /// has nothing said of it that only it knows; what kind of place it is stands there at
    /// once.
    #[test]
    fn what_is_not_known_yet_is_not_made_up() {
        let listed = |id: &str| AppSummary::new(AppId::parse(id).unwrap(), "Fern");
        let waits = Side { version: "2.0".into(), ..Side::new(listed("github:openfern/fern"), Answer::Waiting) };
        let silent = Side::new(listed("gog:7"), Answer::Silent);
        let rows = rows(&[waits, silent], "By Crumpet Test", "Arch Linux", 0);
        let of = |name: &str| rows.iter().find(|row| row.name == name).unwrap().cells.clone();
        // (A model never changes: another is another one to install.)
        assert_eq!(updates(SourceKind::HuggingFace, None, "By Crumpet Test"), Cell::default());
        assert!(of("Runs here")[0].asking && of("Runs here")[1] == Cell::default());
        assert_eq!((of("Version")[0].text.as_str(), of("Version")[0].asking), ("2.0", false));
        assert_eq!(of("Updates")[0].text, "By Crumpet Test");
        assert_eq!((of("Updates")[1].reads, of("Copy protection")[1].reads), (Mind, Better));
        let list = Side::new(listed("freetogame:5"), Answer::Waiting);
        assert_eq!(updates(list.summary().id.source, None, "By Crumpet Test"), Cell::default());
    }
}
