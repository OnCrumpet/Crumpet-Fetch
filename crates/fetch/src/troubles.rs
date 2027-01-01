//! Reports of what went wrong, that a person chooses to send to the makers of Crumpet:
//! a crash, an install that failed, or a problem told in their own words.
//!
//! Nothing here sends by itself. A report is made on the device, from a fixed list of
//! facts and never from a log. The client shows all of it ([`Report::lines`]) and sends
//! it when the person says so, or without asking once they chose [`Choice::Always`].
//! What is sent is what was shown. Every app works the same where nothing is ever sent,
//! and a copy somebody built themselves has no inbox to send to and never asks.
//!
//! An error's own words can have a name, a search or a folder in them. Of a failed install
//! only the sentence is told, as it stands in the code, without what was filled in
//! (`in_our_words`). A crash can say anything, so everything of that kind is taken out of
//! its words before they are written down (`clean`). Who sent a report is not in it, and nothing tells that two reports came
//! from one person. Each has a random number of its own that only this device knows, by
//! which the person can have that one deleted.
//!
//! The other end is the inbox in the repository `crumpet-reports`, which takes this form
//! and refuses any other.

use crate::error::{Error, Result};
use crate::http::Http;
use crate::library::{now_unix, write_private};
use crate::told::{Action, Told, NAME};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

/// How long the inbox keeps a report, in days, and so how long it is listed here.
pub const KEPT_DAYS: u64 = 90;
/// The most a person can write in a report.
pub const MOST_WORDS: usize = 4000;
/// How many faults are remembered as asked about.
const MOST_ASKED: usize = 200;

/// What the person chose about reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Choice {
    /// Each one is shown and asked about.
    #[default]
    Ask,
    /// Crashes and failed installs are sent without asking.
    Always,
    /// Nothing is sent, and nothing is asked.
    Never,
}

/// Anything that is not one of the three is "ask me", so that a settings file with a word in
/// it that this version does not know is still read, and sends nothing.
impl From<String> for Choice {
    fn from(said: String) -> Choice {
        match said.as_str() {
            "always" => Choice::Always,
            "never" => Choice::Never,
            _ => Choice::Ask,
        }
    }
}

impl From<Choice> for String {
    fn from(choice: Choice) -> String {
        match choice {
            Choice::Ask => "ask",
            Choice::Always => "always",
            Choice::Never => "never",
        }
        .to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Crash,
    Install,
    Problem,
}

/// A report: these facts and no others. One that is empty is left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    form: u8,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    app: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    package: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    system: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    processor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    layout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    page: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    place: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    store: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    step: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    about: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    words: String,
}

/// The program that makes a report and what it runs on.
#[derive(Debug, Clone, Default)]
pub struct Maker {
    /// `market`, `browser` or `games`, as the inbox knows them.
    pub app: &'static str,
    pub version: String,
    /// What it was installed as ("AppImage"), where that is known.
    pub package: String,
    pub system: String,
    pub processor: String,
    /// The layout that is shown ("tv").
    pub layout: String,
}

/// An install that failed, as far as a report says it.
pub struct FailedInstall<'a> {
    /// The source's short name (`flathub`).
    pub store: &'a str,
    /// The way it is installed, by the name the code has for it (`SystemPackage`).
    pub step: &'a str,
    pub error: &'a Error,
    /// Every sentence the client can say, in English, with `{}` where something is filled
    /// in: what its translations go by. What an error says is told by these alone.
    pub sentences: &'a [String],
}

impl Maker {
    fn report(&self, kind: Kind) -> Report {
        Report {
            form: 1,
            kind,
            app: self.app.to_string(),
            version: fact(&self.version, 40),
            package: fact(&self.package, 40),
            system: fact(&self.system, 80),
            processor: fact(&self.processor, 20),
            layout: fact(&self.layout, 20),
            page: String::new(),
            error: String::new(),
            place: String::new(),
            store: String::new(),
            step: String::new(),
            about: String::new(),
            words: String::new(),
        }
    }

    /// The program stopped by itself: what it said, the line of its code (a file's path as
    /// the compiler wrote it), and which of its pages was open.
    pub fn crash(&self, error: &str, file: &str, line: u32, page: &str) -> Report {
        let error = Some(fact(&clean(error), 500)).filter(|said| !said.is_empty());
        Report {
            error: error.unwrap_or_else(|| "It said nothing.".to_string()), // (not shown)
            place: fact(&place(file, line), 200),
            page: fact(page, 40),
            ..self.report(Kind::Crash)
        }
    }

    pub fn failed_install(&self, failed: &FailedInstall) -> Report {
        Report {
            store: fact(failed.store, 60),
            step: fact(failed.step, 40),
            error: fact(&said(failed.error, failed.sentences), 500),
            ..self.report(Kind::Install)
        }
    }

    /// What the person wrote, as they wrote it. `facts`: with the version and the system.
    pub fn problem(&self, words: &str, facts: bool) -> Report {
        let whole = self.report(Kind::Problem).with_words(words);
        if facts {
            return whole;
        }
        let none = String::new;
        Report { version: none(), package: none(), system: none(), processor: none(), layout: none(), ..whole }
    }
}

impl Report {
    /// With what the person wrote beside it.
    pub fn with_words(mut self, words: &str) -> Report {
        let plain: String = words
            .replace("\r\n", "\n")
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .filter(|c| *c == '\n' || !unseen(*c))
            .collect();
        self.words = plain.trim().chars().take(MOST_WORDS).collect::<String>().trim_end().to_string();
        self
    }

    /// What the person wrote in it.
    pub fn words(&self) -> &str {
        &self.words
    }

    /// With the name of the app that did not install, or without it.
    pub fn about(mut self, name: &str) -> Report {
        self.about = fact(name, 120);
        self
    }

    /// Everything that is sent, for the person to read: what each line is, and what it
    /// says. What it is stands in English: the client puts it in the person's language.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let kind = match self.kind {
            Kind::Crash => "crash",     // (not shown)
            Kind::Install => "install", // (not shown)
            Kind::Problem => "problem", // (not shown)
        };
        [
            ("Kind of report", kind),
            ("Program", &self.app),
            ("Program version", &self.version),
            ("Installed as", &self.package),
            ("System", &self.system),
            ("Processor", &self.processor),
            ("Layout", &self.layout),
            ("Page that was open", &self.page),
            ("Store", &self.store),
            ("Way it is installed", &self.step),
            ("App that failed", &self.about),
            ("Error message", &self.error),
            ("Place in our code", &self.place),
            ("What you wrote", &self.words),
        ]
        .into_iter()
        .filter(|(_, said)| !said.is_empty())
        .map(|(what, said)| (what, said.to_string()))
        .collect()
    }

    /// In a few words, for a list of reports.
    pub fn summary(&self) -> String {
        let all = if self.kind == Kind::Problem { &self.words } else { &self.error };
        let line = all.lines().next().unwrap_or_default();
        match line.chars().count() > 90 {
            true => format!("{}…", line.chars().take(90).collect::<String>().trim_end()),
            false => line.to_string(),
        }
    }

    /// The same for the same fault in the same version, which is asked about once.
    fn fault(&self) -> String {
        let error: String = self.error.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        [&self.version, &self.place, &self.store, &self.step, &error].map(String::as_str).join("\n")
    }
}

/// Is this a failure worth telling the makers of? Not one that is the person's own choice,
/// their connection or their disk, nor one the client already says how to put right.
pub fn worth_reporting(error: &Error) -> bool {
    use std::io::ErrorKind;
    match error {
        Error::Cancelled | Error::Network(_) | Error::RateLimited { .. } | Error::PlainHttp { .. } => false,
        Error::Status { code, .. } => !matches!(code, 401 | 403 | 429 | 500..),
        Error::Io(e) => !matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded),
        Error::Told(told) => {
            matches!(told.action, Action::None | Action::TryAgain)
                // (Nor is a sign-in that ended anything to mend.)
                && !told.summary.starts_with("Sign in to ") // (not shown)
                // (Not given, or wrong: the person knows.)
                && !told.summary.contains("password")
                && !crate::told::sounds_unreachable(&told.summary)
                && !crate::told::sounds_unreachable(&told.detail)
                && !told.detail.contains("No space left") // (not shown)
        }
        Error::NotFound(_) | Error::Parse(_) | Error::DigestMismatch { .. } | Error::Unsupported(_) => true,
    }
}

/// An error for its makers: the sentence the person was told, without what was filled in,
/// and which kind of fault it is. Never anything else: what fills a sentence may be the
/// app, another one the person has, a store they added, a file, or whatever a tool said.
fn said(error: &Error, sentences: &[String]) -> String {
    let told = match error {
        Error::Told(told) => told.summary.replace(NAME, "…"),
        other => other.to_string(),
    };
    // (not shown), all of these: names the code has for them.
    let kind = match error {
        Error::Status { code, .. } => format!("Status {code}"), // (not shown)
        Error::Io(e) => format!("Io {:?}", e.kind()),           // (not shown)
        Error::Parse(_) => "Parse".into(),                      // (not shown)
        Error::NotFound(_) => "NotFound".into(),                // (not shown)
        Error::DigestMismatch { .. } => "DigestMismatch".into(), // (not shown)
        Error::Unsupported(_) => "Unsupported".into(),          // (not shown)
        Error::Told(_) => "Told".into(),                        // (not shown)
        _ => "Other".into(),                                    // (not shown)
    };
    match in_our_words(&told, sentences) {
        Some(sentence) => format!("{sentence} ({kind})"),
        None => kind,
    }
}

/// The one of `sentences` that `text` is, with "…" where something was filled in. Where
/// several fit, the one with the most words of its own.
fn in_our_words(text: &str, sentences: &[String]) -> Option<String> {
    static GAP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{[a-z0-9]*\}").expect("a pattern that is tried in the tests"));
    let fits = |sentence: &str| {
        let parts: Vec<&str> = GAP.split(sentence).collect();
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return false };
        if parts.len() == 1 {
            return text == sentence;
        }
        let Some(mut rest) = text.strip_prefix(first).and_then(|rest| rest.strip_suffix(last)) else { return false };
        parts[1..parts.len() - 1].iter().all(|part| match rest.find(part) {
            Some(at) => {
                rest = &rest[at + part.len()..];
                true
            }
            None => false,
        })
    };
    let own = |sentence: &str| GAP.replace_all(sentence, "").chars().filter(|c| c.is_alphabetic()).count();
    let best = sentences.iter().filter(|sentence| fits(sentence)).max_by_key(|sentence| own(sentence))?;
    (own(best) > 0).then(|| GAP.replace_all(best, "…").into_owned())
}

/// A character that is not seen: one that could rewrite a screen or turn a line round.
fn unseen(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// One line of at most `most` characters.
fn fact(text: &str, most: usize) -> String {
    let line: String = text.chars().map(|c| if unseen(c) { ' ' } else { c }).collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() > most {
        true => line.chars().take(most - 1).chain(['…']).collect(),
        false => line,
    }
}

/// What Rust itself puts between backticks: code, never anything of the person's.
const RUSTS_OWN: [&str; 9] = [
    "Option::unwrap()",
    "Option::expect()",
    "Result::unwrap()",
    "Result::expect()",
    "Result::unwrap_err()",
    "None",
    "Err",
    "Ok",
    "left == right",
];

/// Websites whose name says nothing of what somebody was after.
const KNOWN_SITES: [&str; 12] = [
    "github.com",
    "githubusercontent.com",
    "gitlab.com",
    "codeberg.org",
    "flathub.org",
    "f-droid.org",
    "steampowered.com",
    "gog.com",
    "epicgames.com",
    "archlinux.org",
    "snapcraft.io",
    "microsoft.com",
];

/// An error's words without anything of the person's: what stands in quotes (Rust quotes
/// every text it prints, a search or a file's name too), addresses, folders and files,
/// keys and this account's name.
fn clean(text: &str) -> String {
    static ACCOUNT: LazyLock<Vec<String>> = LazyLock::new(|| {
        let var = |name: &str| std::env::var(name).ok();
        let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
        let folder = home.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().to_string();
        [Some(folder), var("USER"), var("USERNAME")].into_iter().flatten().collect()
    });
    clean_of(text, &ACCOUNT.iter().map(String::as_str).collect::<Vec<_>>())
}

fn clean_of(text: &str, names: &[&str]) -> String {
    fn pattern(said: &str) -> Regex {
        Regex::new(said).expect("a pattern that is tried in the tests")
    }
    static ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)\b[a-z][a-z0-9+.-]*://\S+|\bmagnet:\S+|[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+"));
    // To the next ": " or the end of the line: a file's name may have spaces in it.
    static PATH: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?m)(^|[\s(=\[<])(?:~?/|\.{1,2}/|[A-Za-z]:[\\/]|\\\\|%[A-Za-z]+%)(?:[^:\n]|:[^\s])*")
    });
    static SITE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\b(?:[\w-]+\.)+[^\W\d_][\w-]*"));
    static NUMBERS: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b\d{1,3}(?:\.\d{1,3}){3}\b|(?i)\b[0-9a-f]{0,4}(?::[0-9a-f]{0,4}){2,}"));
    static KEY: LazyLock<Regex> = LazyLock::new(|| pattern(r"[A-Za-z0-9_+=-]{20,}"));

    let mut text = without_quoted(text);
    text = ADDRESS.replace_all(&text, "<address>").into_owned();
    text = PATH.replace_all(&text, "$1<file>").into_owned();
    // The longest first, so that no part of one is left.
    let mut names: Vec<&str> = names.iter().map(|name| name.trim()).filter(|name| name.chars().count() > 1).collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    for name in names {
        if let Ok(named) = Regex::new(&format!(r"(?i)(^|[\W_]){}($|[\W_])", regex::escape(name))) {
            // (Twice: two beside each other share the space between them.)
            for _ in 0..2 {
                text = named.replace_all(&text, "$1<name>$2").into_owned();
            }
        }
    }
    text = SITE
        .replace_all(&text, |found: &regex::Captures| {
            let site = found[0].to_lowercase();
            let known = KNOWN_SITES.iter().any(|known| site == *known || site.ends_with(&format!(".{known}")));
            if known || site.ends_with(".rs") {
                found[0].to_string()
            } else {
                "<address>".to_string()
            }
        })
        .into_owned();
    // (With no digit in it, it is code: `std::sync`, a long name.)
    let numbered = |instead: &'static str| {
        move |found: &regex::Captures| match found[0].contains(|c: char| c.is_ascii_digit()) {
            true => instead.to_string(),
            false => found[0].to_string(),
        }
    };
    text = NUMBERS.replace_all(&text, numbered("<address>")).into_owned();
    KEY.replace_all(&text, numbered("<key>")).into_owned()
}

/// Without what stands between quotes. Where one is opened and not closed, nothing after
/// it is kept.
fn without_quoted(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['"', '`', '“', '«']) {
        let open = rest[at..].chars().next().unwrap_or('"');
        let close = match open {
            '“' => '”',
            '«' => '»',
            same => same,
        };
        kept.push_str(&rest[..at]);
        let inside = &rest[at + open.len_utf8()..];
        let mut escaped = false;
        let end = inside.char_indices().find(|(_, c)| {
            let ends = *c == close && !escaped;
            escaped = *c == '\\' && !escaped;
            ends
        });
        let Some((end, _)) = end else {
            kept.push_str("<text>");
            return kept;
        };
        match open == '`' && RUSTS_OWN.contains(&&inside[..end]) {
            true => kept.push_str(&format!("`{}`", &inside[..end])),
            false => kept.push_str("<text>"),
        }
        rest = &inside[end + close.len_utf8()..];
    }
    kept.push_str(rest);
    // One character, as Rust prints it: 'é'.
    static ONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"'(?:\\.[^']*|[^'\\])'").expect("a pattern that is tried in the tests"));
    ONE.replace_all(&kept, "<text>").into_owned()
}

/// Where in the code, without the folders of whoever built it.
fn place(file: &str, line: u32) -> String {
    let file = file.replace('\\', "/");
    let after = |mark: &str, skip: usize| {
        let (_, rest) = file.split_once(mark)?;
        Some(rest.splitn(skip + 1, '/').nth(skip)?.to_string())
    };
    let short = after("/registry/src/", 1)
        .or_else(|| {
            // crumpet-fetch-0123456789abcdef/0123456/crates/…
            let (_, rest) = file.split_once("/git/checkouts/")?;
            let mut parts = rest.splitn(3, '/');
            let (project, _, inside) = (parts.next()?, parts.next()?, parts.next()?);
            Some(format!("{}/{inside}", project.rsplit_once('-').map_or(project, |(name, _)| name)))
        })
        .or_else(|| after("/rustc/", 1));
    let short = short.unwrap_or_else(|| {
        let from_here = !file.starts_with('/') && !file.contains(':') && !file.split('/').any(|part| part == "..");
        // Of a folder of the builder's own, what is inside the project is enough.
        match (from_here, file.rfind("/crates/")) {
            (true, _) => file.clone(),
            (false, Some(at)) => file[at + 1..].to_string(),
            (false, None) => file.rsplit('/').next().unwrap_or_default().to_string(),
        }
    });
    format!("{short}:{line}")
}

/// What is watched for a crash (see [`watch`]).
struct Watch {
    folder: PathBuf,
    maker: Maker,
    /// The thread that ends the program when it stops.
    main: std::thread::ThreadId,
}

static WATCH: OnceLock<Watch> = OnceLock::new();
static NOW: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// From now on, when the thread this is called on stops with a panic, which ends the
/// program, what went wrong is written down in `folder` for the next start. Nothing is
/// sent. (A panic on another thread does not end the program and is not a crash.)
///
/// [A fault inside the system's own libraries, a graphics driver above all, ends the program
/// without a panic: that is not noticed.]
pub fn watch(folder: &Path, maker: Maker) {
    let watch = Watch { folder: folder.to_path_buf(), maker, main: std::thread::current().id() };
    if WATCH.set(watch).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        before(panic);
        let Some(watch) = WATCH.get().filter(|watch| watch.main == std::thread::current().id()) else { return };
        // The first is what went wrong. What a stopping program trips over after it is not.
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| {
            let said = panic.payload();
            let said = said.downcast_ref::<&str>().copied().or(said.downcast_ref::<String>().map(String::as_str));
            let (file, line) = panic.location().map_or(("", 0), |at| (at.file(), at.line()));
            // (Never waited for: whoever holds it may be what stopped.)
            let (page, layout) = NOW.try_lock().map(|now| now.clone()).unwrap_or_default();
            let maker = Maker { layout, ..watch.maker.clone() };
            write_waiting(&watch.folder, &maker.crash(said.unwrap_or_default(), file, line, &page));
        });
    }));
}

/// Which of its pages the program shows now, and in which layout, for [`watch`].
pub fn now_on(page: &str, layout: &str) {
    *NOW.lock().unwrap_or_else(|stopped| stopped.into_inner()) = (page.to_string(), layout.to_string());
}

fn write_waiting(folder: &Path, report: &Report) {
    if let Ok(text) = serde_json::to_vec(report) {
        let _ = write_private(&folder.join(WAITING), &text);
    }
}

const WAITING: &str = "crash.json"; // (not shown)
const SENT: &str = "sent.json"; // (not shown)
const ASKED: &str = "asked.json"; // (not shown)

/// A report the person sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The random number that deletes it. Known to this device alone.
    key: String,
    /// When, in seconds since 1970.
    pub at: u64,
    pub report: Report,
    /// The inbox said that it has it.
    pub arrived: bool,
    /// The person said yes to this one. (Else it was to go because they had chosen
    /// [`Choice::Always`].)
    #[serde(default)]
    agreed: bool,
    /// The person deleted it while the inbox could not be reached: it is never sent again,
    /// and is deleted there as soon as it can be.
    #[serde(default)]
    pub deleted: bool,
}

impl Sent {
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Is it sent at the next start? Not one that nobody said yes to, once the person no
    /// longer lets reports go without asking.
    pub fn goes_again(&self, choice: Choice) -> bool {
        !self.arrived && !self.deleted && (self.agreed || choice == Choice::Always)
    }
}

/// What to do with a report nobody asked for yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Ask(Report),
    /// The person chose that it is sent without asking.
    Send(Report),
}

/// The reports of one program on this device: what waits, what was asked and what was sent.
pub struct Reports {
    folder: PathBuf,
    inbox: String,
}

/// One at a time reads and writes the files.
static FILES: Mutex<()> = Mutex::new(());
/// One at a time talks to the inbox: a report that is on its way while it is deleted would
/// arrive after its deletion, with nobody left who knows its number.
static TALK: Mutex<()> = Mutex::new(());

impl Reports {
    /// `inbox` is the address the program was built with. With none there is nothing to send
    /// to: the client says nothing of reports, and does not make one of these.
    pub fn new(folder: &Path, inbox: &str) -> Option<Reports> {
        let inbox = inbox.trim().trim_end_matches('/').to_string();
        let plain = ["http://127.0.0.1:", "http://localhost:"].iter().any(|here| inbox.starts_with(here));
        (inbox.starts_with("https://") || plain).then(|| Reports { folder: folder.to_path_buf(), inbox })
    }

    fn files(&self) -> MutexGuard<'static, ()> {
        FILES.lock().unwrap_or_else(|stopped| stopped.into_inner())
    }

    fn read<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> T {
        let text = std::fs::read(self.folder.join(name)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    fn write<T: Serialize>(&self, name: &str, what: &T) -> Result<()> {
        write_private(&self.folder.join(name), &serde_json::to_vec(what)?)
    }

    /// The crash the program ended with the last time, if the person is to be asked about it
    /// or has chosen that it is sent.
    pub fn after_a_crash(&self, choice: Choice) -> Option<Next> {
        self.forget_old();
        let crash: Option<Report> = self.read(WAITING);
        let next = self.next(choice, crash?);
        if next.is_none() {
            self.forget_crash();
        }
        next
    }

    /// The same for an install that just failed.
    pub fn after_a_failed_install(&self, choice: Choice, error: &Error, report: Report) -> Option<Next> {
        worth_reporting(error).then(|| self.next(choice, report)).flatten()
    }

    fn next(&self, choice: Choice, report: Report) -> Option<Next> {
        let asked: Vec<String> = self.read(ASKED);
        match choice {
            _ if asked.contains(&report.fault()) => None,
            Choice::Never => None,
            Choice::Ask => Some(Next::Ask(report)),
            Choice::Always => Some(Next::Send(report)),
        }
    }

    fn forget_crash(&self) {
        let _ = std::fs::remove_file(self.folder.join(WAITING));
    }

    /// The person answered about this one, or it is being sent: it is not asked about again
    /// in this version, and a crash that waited is deleted.
    pub fn answered(&self, report: &Report) {
        let _files = self.files();
        if report.kind == Kind::Crash {
            self.forget_crash();
        }
        let mut asked: Vec<String> = self.read(ASKED);
        asked.retain(|fault| *fault != report.fault());
        asked.push(report.fault());
        let over = asked.len().saturating_sub(MOST_ASKED);
        asked.drain(..over);
        let _ = self.write(ASKED, &asked);
    }

    /// What was sent and may still be in the inbox, the newest first.
    pub fn sent(&self) -> Vec<Sent> {
        let mut sent: Vec<Sent> = self.read(SENT);
        // A day more than the inbox keeps it, which goes by whole days.
        let first = now_unix().saturating_sub((KEPT_DAYS + 1) * 24 * 60 * 60);
        sent.retain(|sent| sent.at >= first);
        sent.sort_by_key(|sent| std::cmp::Reverse(sent.at));
        sent
    }

    /// What the inbox has deleted by now is deleted here too.
    fn forget_old(&self) {
        let all: Vec<Sent> = self.read(SENT);
        if all.len() != self.sent().len() {
            let _ = self.change_sent(|_| {});
        }
    }

    fn change_sent(&self, change: impl FnOnce(&mut Vec<Sent>)) -> Result<()> {
        let _files = self.files();
        let mut sent = self.sent();
        change(&mut sent);
        self.write(SENT, &sent)
    }

    /// Send this report. It is written down here first, with its number: an answer that is
    /// lost on the way must not leave a report in the inbox that nobody can delete.
    /// `agreed`: the person said yes to this one, and not only to all of them.
    pub fn send(&self, http: &dyn Http, report: &Report, agreed: bool) -> Result<()> {
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|e| Error::Unsupported(format!("No randomness to be had: {e}")))?;
        let key: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let sent = Sent { key, at: now_unix(), report: report.clone(), arrived: false, agreed, deleted: false };
        self.change_sent(|all| all.push(sent.clone()))?;
        if report.kind != Kind::Problem {
            self.answered(report);
        }
        self.post(http, &sent.key)
    }

    /// Is there anything for [`Reports::finish`] to do?
    pub fn unfinished(&self, choice: Choice) -> bool {
        self.sent().iter().any(|sent| sent.deleted || sent.goes_again(choice))
    }

    /// What could not be done for want of an answer, done now: send what is still to go, and
    /// delete what the person deleted.
    pub fn finish(&self, http: &dyn Http, choice: Choice) {
        let (deleted, others): (Vec<Sent>, Vec<Sent>) = self.sent().into_iter().partition(|sent| sent.deleted);
        // (The deletions first: an inbox that is full for today still takes those.)
        for sent in deleted {
            // (No connection: the rest would each wait as long for nothing.)
            if self.delete(http, &sent.key).is_err() {
                return;
            }
        }
        for sent in others.iter().filter(|sent| sent.goes_again(choice)) {
            // One that was refused is gone from the list, and says nothing of the next.
            if self.post(http, &sent.key).is_err() && self.sent().iter().any(|one| one.key == sent.key) {
                return;
            }
        }
    }

    fn post(&self, http: &dyn Http, key: &str) -> Result<()> {
        let _talk = TALK.lock().unwrap_or_else(|stopped| stopped.into_inner());
        // As it is now: it may have been deleted since.
        let Some(sent) = self.sent().into_iter().find(|sent| sent.key == key && !sent.deleted) else {
            return Ok(());
        };
        let body = serde_json::json!({ "key": sent.key, "report": sent.report }).to_string();
        match self.ask(http, "report", &body) {
            Answer::Done => self.change_sent(|all| {
                all.iter_mut().filter(|one| one.key == sent.key).for_each(|one| one.arrived = true);
            }),
            Answer::Refused => {
                self.change_sent(|all| all.retain(|one| one.key != sent.key))?;
                Err(Told::new("The report was not accepted. Update this app and try again.").into())
            }
            Answer::Later => Err(Told::new("The report could not be sent now.")
                .detail("It is sent the next time this app starts.")
                .into()),
        }
    }

    /// Delete a report from the inbox and from here. Written down first: where the inbox
    /// cannot be reached, it is not sent again, and is deleted at the next start.
    pub fn delete(&self, http: &dyn Http, key: &str) -> Result<()> {
        self.change_sent(|all| all.iter_mut().filter(|one| one.key == key).for_each(|one| one.deleted = true))?;
        let _talk = TALK.lock().unwrap_or_else(|stopped| stopped.into_inner());
        let body = serde_json::json!({ "key": key }).to_string();
        match self.ask(http, "delete", &body) {
            Answer::Done => self.change_sent(|all| all.retain(|one| one.key != key)),
            _ => Err(Told::new(DELETED_LATER).into()),
        }
    }

    fn ask(&self, http: &dyn Http, what: &str, body: &str) -> Answer {
        let Ok(text) = http.submit_json(&format!("{}/v1/{what}", self.inbox), body) else { return Answer::Later };
        let said: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        match (said["ok"].as_bool(), said["later"].as_bool()) {
            (Some(true), _) => Answer::Done,
            (Some(false), None | Some(false)) => Answer::Refused,
            // (Nor is a page some hotel's Wi-Fi put in the way an answer.)
            _ => Answer::Later,
        }
    }
}

/// Of a report that was deleted while the inbox could not be reached.
pub const DELETED_LATER: &str = "The inbox cannot be reached now. The report is deleted the next time this app starts.";

enum Answer {
    Done,
    Refused,
    Later,
}

#[cfg(test)]
mod tests;
