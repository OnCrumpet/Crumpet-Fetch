//! What people say of an app: whether it can be used with just a TV's remote, and with
//! a game controller.
//!
//! Whoever uses a Crumpet client is asked about the apps on their device, one short
//! question at a time ([`asked_on`]). What they answer is a comment under their own
//! GitHub name in a public repository ([`send`]), where a job counts everyone's latest
//! word soon after and publishes the counts as one list ([`LIST`]). A client fetches the
//! whole list once a day ([`load`]): nobody learns which app's page a person opens.
//!
//! It is people's word, and stays apart from its makers' (`model::Controls`) and from
//! what Crumpet's own testers found (`tested`):
//!
//! * nothing is said of an app before enough people agree ([`ENOUGH`]);
//! * an answer counts for the listing it was given about, and for the same system: what
//!   works on an Android TV need not on one with Linux. A remote is a TV's own; a
//!   controller is the same one on a desk as on a sofa;
//! * an answer about an older version still counts, and says which version it was
//!   ([`Said::version`], [`Age`]), until enough people have answered about a newer one;
//! * no answer hides an app. A missing one means "not known", never "no".

use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

/// Where the counts are published.
pub const LIST: &str = "https://raw.githubusercontent.com/OnCrumpet/Crumpet-Works-With/published/works-with.json";
/// Where answers go: the issues of that repository, one for each app.
pub const ISSUES: &str = "https://api.github.com/repos/OnCrumpet/Crumpet-Works-With/issues";
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// More than any such list will be: what is longer is something else.
const LONGEST_LIST: usize = 10 * 1024 * 1024;
/// How many people must say a thing before it is said to anyone, and how many times those
/// who say otherwise: the rule run recipes go by.
pub const ENOUGH: u32 = crate::runrecipe::ENOUGH;

/// What an app is driven with, by AppStream's own names for them, so that an answer can be
/// passed on to an app's makers as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Control {
    #[serde(rename = "tv-remote")]
    Remote,
    #[serde(rename = "gamepad")]
    Gamepad,
}

impl Control {
    pub fn named(key: &str) -> Option<Control> {
        [Control::Remote, Control::Gamepad].into_iter().find(|one| one.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            Control::Remote => "tv-remote",
            Control::Gamepad => "gamepad",
        }
    }
}

/// A person's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Word {
    Yes,
    Partly,
    No,
}

impl Word {
    pub fn named(key: &str) -> Option<Word> {
        [Word::Yes, Word::Partly, Word::No].into_iter().find(|one| one.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            Word::Yes => "yes",
            Word::Partly => "partly",
            Word::No => "no",
        }
    }
}

/// The kind of device an answer is about, as answers name it: the system and how it is
/// used (`android-tv`, `linux-handheld`). `None` for one nothing is asked on.
pub fn device_of(platform: &Platform) -> Option<String> {
    let used = match platform.form_factor {
        _ if platform.os == Os::Ios => return None,
        _ if platform.handheld => "handheld",
        FormFactor::Tv => "tv",
        FormFactor::Desktop => "desk",
        FormFactor::Mobile => "phone",
    };
    Some(format!("{}-{used}", platform.os.key()))
}

/// What is asked on this kind of device: both ways a TV is used, and a controller
/// elsewhere, which is what somebody on a sofa or with a handheld wants to know.
pub fn asked_on(platform: &Platform) -> &'static [Control] {
    match (device_of(platform), platform.form_factor) {
        (None, _) => &[],
        (_, FormFactor::Tv) if !platform.handheld => &[Control::Remote, Control::Gamepad],
        _ => &[Control::Gamepad],
    }
}

/// Does what was said on a `said` device hold on a `here` one?
fn holds_on(control: Control, said: &str, here: &str) -> bool {
    let system = |device: &str| device.split_once('-').map(|(system, _)| system.to_string());
    match control {
        Control::Remote => said == here && here.ends_with("-tv"),
        Control::Gamepad => system(said).is_some() && system(said) == system(here),
    }
}

/// Is this a listing anyone else can have, so that there is a use in asking about it? One
/// of the person's own (a list on their server, a store they added, a file of theirs) is
/// nobody else's business: its very id could say where they keep it. Nor is a package of
/// the system's package manager asked about, or a recipe: the repository may be their
/// employer's, the package built at home and the recipe their own, and nothing in the id
/// says which.
pub fn may_ask(id: &AppId) -> bool {
    use SourceKind::*;
    let theirs = matches!(id.source, Own | Repo | FlatpakStore | Retro | Torrent | Web | Recipe);
    let packages = matches!(id.source, Aur | Pacman | Apt | Dnf | Zypper | Apk);
    !theirs && !packages && fits_a_line(&id.to_string())
}

/// Can this id stand in an answer as it is? A comment is read line by line.
fn fits_a_line(id: &str) -> bool {
    id.len() <= 200 && id.chars().all(|c| c.is_ascii_graphic() && !"`<>[]|*\\@".contains(c))
}

/// The counts of one version of an app, on one kind of device, for one question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub device: String,
    pub control: Control,
    /// The version they had. Empty where their client could not say.
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub yes: u32,
    #[serde(default)]
    pub partly: u32,
    #[serde(default)]
    pub no: u32,
    /// The day of the newest of them: `2026-12-30`.
    #[serde(default)]
    pub last: String,
}

/// One app's place in the list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Entry {
    app: String,
    /// The issue answers about it go to. 0 where there is none yet.
    #[serde(default)]
    issue: u64,
    /// (Each by itself: one this copy cannot read is left out alone.)
    #[serde(default)]
    said: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Kept {
    issue: u64,
    id: String,
    said: Vec<Row>,
}

/// What most people say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Works,
    Partly,
    Fails,
}

/// Whether what people say is about the version that is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Current,
    /// About an older one: its first or its second number was smaller. (A change in the
    /// third is a small one: an app with an update every week would never be current.)
    Older,
    /// Nobody can say which is newer.
    Unknown,
}

/// What people say of an app, for one question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub control: Control,
    pub verdict: Verdict,
    /// How many say so, of how many who tried it.
    pub so: u32,
    pub of: u32,
    /// The oldest version among what was counted; empty where it was not said.
    pub version: String,
    pub age: Age,
    /// The day of the newest answer.
    pub last: String,
    /// With an older answer: what the few say who have answered about the version offered,
    /// as (it works, all of them). They are not enough yet to go by.
    pub newer: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Count {
    yes: u32,
    partly: u32,
    no: u32,
}

impl Count {
    fn add(&mut self, row: &Row) {
        self.yes = self.yes.saturating_add(row.yes);
        self.partly = self.partly.saturating_add(row.partly);
        self.no = self.no.saturating_add(row.no);
    }

    fn all(&self) -> u32 {
        self.yes.saturating_add(self.partly).saturating_add(self.no)
    }

    /// What enough of them agree on; `None` where too few answered, or they do not agree.
    fn verdict(&self) -> Option<(Verdict, u32)> {
        let usable = self.yes.saturating_add(self.partly);
        let outweighs = |many: u32, few: u32| many >= ENOUGH && many >= few.saturating_mul(ENOUGH);
        if outweighs(self.no, usable) {
            Some((Verdict::Fails, self.no))
        } else if !outweighs(usable, self.no) {
            None
        } else if self.yes >= ENOUGH && self.yes > self.partly && outweighs(self.yes, self.no) {
            Some((Verdict::Works, self.yes))
        } else {
            Some((Verdict::Partly, usable))
        }
    }
}

/// The epoch and the numbers of a version, to put versions in order by. (Whole and total,
/// where `version::compare` may not know.)
type Numbers = Option<(u64, Vec<u64>)>;

/// Whether what was said of version `said` still stands for the one that is `offered`.
pub fn age(said: &str, offered: Option<&str>) -> Age {
    let offered = offered.map(str::trim).filter(|offered| !offered.is_empty());
    let Some(offered) = offered else { return Age::Unknown };
    if said == offered {
        return Age::Current;
    }
    let first_two = |version: &str| {
        crate::version::numbers(version).map(|(epoch, numbers)| {
            let at = |n: usize| numbers.get(n).copied().unwrap_or(0);
            (epoch, at(0), at(1))
        })
    };
    match (first_two(said), first_two(offered)) {
        (Some(said), Some(offered)) if said < offered => Age::Older,
        (Some(_), Some(_)) => Age::Current,
        _ => Age::Unknown,
    }
}

/// The counts in use.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// By the app's id in small letters.
    apps: HashMap<String, Kept>,
}

impl Known {
    /// The published list, whatever this copy cannot use left out alone. `None` for what
    /// is not such a list.
    pub fn parse(text: &str) -> Option<Known> {
        if text.len() > LONGEST_LIST {
            return None;
        }
        let entries = crate::published::entries(text, "apps")?; // (not shown)
        let mut apps = HashMap::new();
        for entry in entries {
            let Ok(entry) = serde_json::from_value::<Entry>(entry) else { continue };
            if !AppId::parse(&entry.app).is_some_and(|id| may_ask(&id)) {
                continue;
            }
            let plain = |row: &Row| {
                let fits = |text: &str| text.len() <= LONGEST_VERSION && !text.chars().any(|c| c.is_control());
                fits(&row.version) && fits(&row.last) && fits(&row.device)
            };
            let said =
                entry.said.into_iter().filter_map(|row| serde_json::from_value(row).ok()).filter(plain).collect();
            apps.insert(entry.app.to_lowercase(), Kept { issue: entry.issue, id: entry.app, said });
        }
        Some(Known { apps })
    }

    fn rows(&self, id: &AppId, control: Control, here: &str) -> Vec<&Row> {
        let kept = self.apps.get(&id.to_string().to_lowercase());
        let rows = kept.map(|kept| kept.said.as_slice()).unwrap_or_default();
        rows.iter().filter(|row| row.control == control && holds_on(control, &row.device, here)).collect()
    }

    /// What people say of the app for one question, on a device like this one. Counted
    /// from the newest version back, until enough agree. (Two that say different things
    /// of different versions: what is said of the newer one goes first.) What is said of
    /// the one `offered` and of any newer one is judged together: three who try a beta, or
    /// make up a version, do not overrule everyone who has the one there is.
    pub fn said(&self, id: &AppId, control: Control, offered: Option<&str>, platform: &Platform) -> Option<Said> {
        let here = device_of(platform)?;
        let mut rows = self.rows(id, control, &here);
        // The newest version first, by its numbers, and one without any by when somebody last
        // answered about it. The rows of one version stay together.
        let newest: HashMap<&str, &str> = rows.iter().fold(HashMap::new(), |mut newest, row| {
            let last = newest.entry(row.version.as_str()).or_insert("");
            *last = (*last).max(row.last.as_str());
            newest
        });
        rows.sort_by_cached_key(|row| -> Reverse<(Numbers, String, String)> {
            let last = newest.get(row.version.as_str()).copied().unwrap_or_default();
            Reverse((crate::version::numbers(&row.version), last.to_string(), row.version.clone()))
        });
        // (Moved to the front as they are: one without numbers can be the one offered.)
        let is_offered = |row: &Row| age(&row.version, offered) == Age::Current;
        rows.sort_by_key(|row| !is_offered(row));
        let mut count = Count::default();
        let mut now = Count::default();
        let mut last = "";
        let mut rows = rows.into_iter().peekable();
        while let Some(row) = rows.next() {
            count.add(row);
            last = last.max(row.last.as_str());
            if is_offered(row) {
                now.add(row);
            }
            // (Every row of one version before it is judged: a TV's and a desk's.)
            if rows.peek().is_some_and(|next| next.version == row.version || (is_offered(row) && is_offered(next))) {
                continue;
            }
            let Some((verdict, so)) = count.verdict() else { continue };
            let age = age(&row.version, offered);
            return Some(Said {
                control,
                verdict,
                so,
                of: count.all(),
                version: row.version.clone(),
                age,
                last: last.to_string(),
                newer: (age == Age::Older && now.all() > 0).then(|| (now.yes, now.all())),
            });
        }
        None
    }

    /// How many answered this at all, on a device like this one: what a question can say
    /// where too few have for more.
    pub fn answered(&self, id: &AppId, control: Control, platform: &Platform) -> u32 {
        let Some(here) = device_of(platform) else { return 0 };
        let mut count = Count::default();
        self.rows(id, control, &here).into_iter().for_each(|row| count.add(row));
        count.all()
    }

    /// Do people say it can be used here from a sofa: on a TV with its remote or a
    /// controller, on a handheld with the controller it has? (An answer about an older
    /// version counts: it most likely still can.)
    pub fn suits(&self, id: &AppId, platform: &Platform) -> bool {
        asked_on(platform).iter().any(|control| self.works(id, *control, platform).is_some())
    }

    /// How many say it works, where enough do. Which version is offered is not known here, so
    /// three who name one that nobody else has do not speak for everyone: neither for an app
    /// that most say does not work, nor against one that all of them together say does.
    /// (Unless they are a tenth of everyone: then a new version most likely broke it.)
    fn works(&self, id: &AppId, control: Control, platform: &Platform) -> Option<u32> {
        let mut all = Count::default();
        self.rows(id, control, &device_of(platform)?).into_iter().for_each(|row| all.add(row));
        let said = self.said(id, control, None, platform)?;
        if said.verdict == Verdict::Works {
            return (all.no <= all.yes.saturating_add(all.partly)).then_some(said.so);
        }
        let broke = said.verdict == Verdict::Fails && said.of.saturating_mul(10) >= all.all();
        match all.verdict() {
            Some((Verdict::Works, so)) if !broke => Some(so),
            _ => None,
        }
    }

    /// The apps people say can be used on this device, those most say it of first.
    pub fn suited(&self, platform: &Platform) -> Vec<AppId> {
        let mut found: Vec<(u32, AppId)> = Vec::new();
        for id in self.apps.values().filter_map(|kept| AppId::parse(&kept.id)) {
            let works = asked_on(platform).iter().filter_map(|control| self.works(&id, *control, platform));
            if let Some(most) = works.max() {
                found.push((most, id));
            }
        }
        found.sort_by_cached_key(|(most, id)| (Reverse(*most), id.to_string()));
        found.into_iter().map(|(_, id)| id).collect()
    }

    /// The issue answers about this app go to, where it has one.
    fn issue(&self, id: &AppId) -> Option<u64> {
        self.apps.get(&id.to_string().to_lowercase()).map(|kept| kept.issue).filter(|issue| *issue != 0)
    }
}

/// The longest version an answer carries: what is longer is no version.
const LONGEST_VERSION: usize = 60;

/// What a person says of one app, ready to be sent: everything they answered of it. It
/// stands in place of whatever they said of it before, on the same kind of device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub app: AppId,
    /// The kind of device it is about (see [`device_of`]).
    pub device: String,
    /// The version they have. Empty where nobody can say.
    pub version: String,
    pub said: Vec<(Control, Word)>,
}

impl Answer {
    /// The comment, in the lines the repository counts by. The app is named in each, so
    /// that an answer counts for what it was given about, whatever becomes of the issue's
    /// title. Nothing of the device goes with it beyond its kind.
    pub fn body(&self) -> String {
        // (What does not fit is a dash, and not left out: "7.1 (2023)" is no 7.12023.)
        let word = |text: &str, longest: usize| -> String {
            let fits = |c: char| c.is_ascii_alphanumeric() || ".-_+~:".contains(c);
            text.trim().chars().map(|c| if fits(c) { c } else { '-' }).take(longest).collect()
        };
        let mut lines = vec![format!("app: {}", self.app)]; // (not shown)
        for (control, said) in &self.said {
            lines.push(format!("{}: {}", control.key(), said.key())); // (not shown)
        }
        lines.push(format!("device: {}", word(&self.device, 20))); // (not shown)
        let version = word(&self.version, LONGEST_VERSION);
        if !version.is_empty() {
            lines.push(format!("version: {version}")); // (not shown)
        }
        // (As a block of code: GitHub makes no link or mention of anything in it.)
        format!("```\n{}\n```\nSent by Crumpet Fetch {}.\n", lines.join("\n"), env!("CARGO_PKG_VERSION"))
    }
}

/// Post an answer under the person's own GitHub account: as a comment on the app's issue,
/// or, for an app that has none yet, as a new one that others' answers then go to. (The list
/// can be a day old, so GitHub is asked for the newest issues first: only two people at the
/// same moment open one each. Both are counted, and the older is the one the list names from
/// then on.)
///
/// `known` is the list as [`listed`] reads it, which says which issue is the app's. `opened`
/// is the one an answer of this device's own opened, which the list may not have yet.
/// Returns the issue it went to.
pub fn send(http: &dyn Http, token: &str, known: &Known, answer: &Answer, opened: Option<u64>) -> Result<u64> {
    #[derive(Deserialize)]
    struct Made {
        #[serde(default)]
        id: u64,
        #[serde(default)]
        number: u64,
    }
    // (One that says nothing takes back what was said before. With nothing before it, there
    // is nothing to send.)
    if !may_ask(&answer.app) || (answer.said.is_empty() && opened.is_none()) {
        return Err(Error::Unsupported("There is nothing to send.".to_string()));
    }
    let post = |url: &str, body: serde_json::Value| -> Result<Made> {
        let said = http.post_signed(url, &format!("Bearer {}", token.trim()), &body.to_string())?; // (not shown)
        let made: Made = serde_json::from_str(&said)?;
        match made.id {
            0 => Err(Error::Parse("GitHub's answer was not in the expected form".to_string())),
            _ => Ok(made),
        }
    };
    // (Where the listed one was refused before, the one this device opened then comes next,
    // and not another new one for every answer.)
    let opened = opened.filter(|issue| *issue != 0);
    let listed = known.issue(&answer.app);
    let mut tried = Vec::new();
    loop {
        let known = [listed, opened].into_iter().flatten().find(|issue| !tried.contains(issue));
        let next = match known {
            // (Whoever opened several and wants this person on none: not each is tried.)
            None if tried.len() >= 3 => None,
            None => newest(http, token, &answer.app, &tried)?,
            issue => issue,
        };
        let Some(issue) = next else { break };
        tried.push(issue);
        let url = format!("{ISSUES}/{issue}/comments");
        match post(&url, serde_json::json!({ "body": answer.body() })) {
            Ok(_) => return Ok(issue),
            // Nobody can write there, or this person cannot: it is deleted, moved away,
            // locked or full, or whoever opened it has blocked them. Without another, a new
            // one is opened.
            // (GitHub also says 403 to who posts too fast. Then it says so again.)
            Err(Error::NotFound(_) | Error::Status { code: 403 | 404 | 410 | 422, .. }) => {}
            Err(e) => return Err(e),
        }
    }
    let made = post(ISSUES, serde_json::json!({ "title": answer.app.to_string(), "body": answer.body() }))?;
    match made.number {
        0 => Err(Error::Parse("GitHub's answer was not in the expected form".to_string())),
        number => Ok(number),
    }
}

/// The app's issue among those opened last, which the list may not have yet: the oldest one
/// that is not among those `tried`.
fn newest(http: &dyn Http, token: &str, app: &AppId, tried: &[u64]) -> Result<Option<u64>> {
    #[derive(Deserialize)]
    struct Issue {
        number: u64,
        #[serde(default)]
        title: String,
        #[serde(default)]
        locked: bool,
        /// GitHub lists pull requests among them.
        pull_request: Option<serde_json::Value>,
    }
    // (Not as many as it gives at once: each comes with its whole text.)
    let url = format!("{ISSUES}?state=all&sort=created&direction=desc&per_page=30");
    let said = http.get_signed(&url, &format!("Bearer {}", token.trim()))?; // (not shown)
    let issues: Vec<Issue> = serde_json::from_str(&said)?;
    let named = |issue: &Issue| issue.title.trim().eq_ignore_ascii_case(&app.to_string());
    let is_free = |issue: &Issue| !issue.locked && issue.pull_request.is_none() && !tried.contains(&issue.number);
    let free = issues.iter().filter(|issue| named(issue) && is_free(issue));
    Ok(free.map(|issue| issue.number).min())
}

/// What to do about an answer that was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The sign-in is no longer good: ask the person to sign in again.
    SignIn,
    /// GitHub asks for a rest, or cannot be reached: it stays in the queue.
    Later,
}

/// GitHub does not say in so many words when an account posts too fast: it answers 403 or
/// 429, and asks to be left alone for a minute at least.
/// <https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api>
pub fn refused(error: &Error) -> Refused {
    match error {
        Error::Status { code: 401, .. } => Refused::SignIn,
        _ => Refused::Later,
    }
}

fn now_in_use() -> &'static RwLock<Option<Arc<Known>>> {
    static NOW: RwLock<Option<Arc<Known>>> = RwLock::new(None);
    &NOW
}

/// Fetch the counts again where the copy kept in `dir` is more than a day old, and use
/// them. Whether that changed what is known. A client whose person switched this off does
/// not call it, and nothing is fetched.
pub fn load(http: &dyn Http, dir: &Path) -> bool {
    let Some(read) = read_list(http, dir) else { return false };
    // (An empty one is put in use too: that nobody answered is known then.)
    let new = read != *known();
    *now_in_use().write().unwrap() = Some(Arc::new(read));
    new
}

/// The list, for sending by, whether or not it is in use. An error where it cannot be had:
/// without it, every answer would open an issue of its own beside the one there is.
pub fn listed(http: &dyn Http, dir: &Path) -> Result<Known> {
    read_list(http, dir).ok_or_else(|| Error::Network("the list of answers could not be read".to_string()))
}

/// Is there a list in use? Without one, that nobody answered is not known either.
pub fn is_read() -> bool {
    #[cfg(test)]
    if tests::FOR_THIS_TEST.with_borrow(Option::is_some) {
        return true;
    }
    now_in_use().read().unwrap().is_some()
}

/// The person does not want to see what others say: nothing is said or counted from here on.
pub fn stop_using() {
    *now_in_use().write().unwrap() = None;
}

fn read_list(http: &dyn Http, dir: &Path) -> Option<Known> {
    let path = dir.join("works-with.json"); // (not shown)
    let fresh = std::fs::metadata(&path)
        .and_then(|about| about.modified())
        .ok()
        .and_then(|then| SystemTime::now().duration_since(then).ok())
        .is_some_and(|age| age < MAX_AGE);
    let kept = || std::fs::read_to_string(&path).ok().and_then(|text| Known::parse(&text));
    if fresh {
        if let Some(known) = kept() {
            return Some(known);
        }
    }
    match http.get(LIST).ok().and_then(|text| Some((Known::parse(&text)?, text))) {
        Some((known, text)) => {
            let _ = crate::published::keep(&path, &text);
            Some(known)
        }
        None => kept(),
    }
}

/// The counts in use: those fetched last, or none. (None come with a client: a count from
/// the day it was built would be out of date for as long as it is used.)
/// (Last in the file: the script that gathers the texts stops at the first `cfg(test)`.)
pub fn known() -> Arc<Known> {
    #[cfg(test)]
    if let Some(known) = tests::FOR_THIS_TEST.with_borrow(Clone::clone) {
        return known;
    }
    now_in_use().read().unwrap().clone().unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests;
