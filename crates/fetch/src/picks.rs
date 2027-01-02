//! Today's picks: a handful of apps a day, chosen on the device by rule and never by hand.
//!
//! Each place has a rule of its own, and says which it was, so that the person can tell
//! why something is put in front of them:
//!
//! 1. one of the most used there is (`charts`), the more used the more often;
//! 2. one that more people install than did;
//! 3. one that does the job of something the person has (worked out here: what is on the
//!    device is sent to nobody);
//! 4. one brought up to date lately that people rate well;
//! 5. one that people rate very well and few have.
//!
//! Where the person said that suggestions may go by what they like (`taste`), up to three
//! places come before those, each for one thing they liked, play, want, looked at or have:
//! something that does its job, or is of its kind. The rest are as above, so that there is
//! always something else too.
//!
//! A place its rule has nothing for goes to the first rule. Never what is on the device
//! already, nor what does not suit this kind of device or whoever uses it; and, while there
//! is enough to choose from, not what the last fourteen days showed, nor more than two of a
//! kind. The day's picks are kept in a file, so that they stay the same all day, whatever
//! arrives later. Where the person has switched off that what is most used is recommended,
//! the first rule gives way to what the stores' own lists hold.

use crate::catalog::Catalog;
use crate::index::Section;
use crate::model::{AppId, AppSummary, SourceKind};
use crate::platform::FormFactor;
use crate::taste::{kind_of, Sign, Signs, Told};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// Why an app is one of the day's picks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// Much used, over all the stores that count.
    Popular,
    /// Installed more than it was, by the count of the store named.
    Rising(String),
    /// It does the job of this app, which is on the device.
    Because(String),
    /// Like this one, which the person pressed Like on.
    Liked(String),
    /// Like this game, which they play.
    Played(String),
    /// Like this one, which is among their favourites.
    Wanted(String),
    /// Like this one, whose page they came back to.
    Looked(String),
    /// Brought up to date lately, and rated well.
    Updated,
    /// Rated very well by the few who have it.
    Gem,
    /// Nothing there is to choose from is counted anywhere: only that it is here.
    Any,
}

impl Why {
    fn of(told: &Told) -> Why {
        let name = told.name.clone();
        match told.why {
            Sign::Liked => Why::Liked(name),
            Sign::Played => Why::Played(name),
            Sign::Wanted => Why::Wanted(name),
            Sign::Looked => Why::Looked(name),
            Sign::Has => Why::Because(name),
        }
    }

    /// Does it say something of the person? Such a reason is not kept longer than it holds.
    pub fn is_personal(&self) -> bool {
        matches!(self, Why::Because(_) | Why::Liked(_) | Why::Played(_) | Why::Wanted(_) | Why::Looked(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub app: AppSummary,
    pub why: Why,
    /// The person likely wants it, by a strong sign: fit for a big banner.
    pub strong: bool,
}

/// What the picks are made from.
#[derive(Debug, Clone, Copy)]
pub struct From<'a> {
    /// The home page's own rows ([`Catalog::featured`]).
    pub rows: &'a [Section],
    /// The lists the sources keep, as far as they have come.
    pub lists: &'a [Section],
    /// They have all come: until then the picks are not settled for the day.
    pub all_in: bool,
    /// What is on the device: its id, and its name.
    pub have: &'a [(AppId, String)],
    /// What the person likes ([`crate::taste::Taste::signs`]). `None` from a client that
    /// keeps nothing of that, or has not asked the person yet: the picks are then as they
    /// were before there was any. With it switched off, nothing personal is picked.
    pub taste: Option<&'a Signs>,
    /// That is all there is: the device has been looked through. Until then a pick made
    /// because of an app that is not among them stands.
    pub all_here: bool,
    /// Days since 1970.
    pub day: u64,
    pub how_many: usize,
}

/// How long a pick is not shown again, in days.
const REST: u64 = 14;
/// How many of the most used the first rule goes round.
const MOST_USED: usize = 40;
/// How many more install it than did, by Homebrew's count, for it to be rising.
const RISING: f32 = 1.3;
/// No more of one kind than this in a day.
const OF_A_KIND: usize = 2;
/// How many places go by what the person likes, at most; and at least two never do.
const PERSONAL: usize = 3;
/// Fewer installs a month on Flathub than this is few.
const FEW: u64 = 20_000;
/// The kinds of website worth a pick. A mailbox or a search engine is much used too, and
/// nobody discovers one.
const SITES: [&str; 4] = ["video", "music", "games", "scores"];

/// A pick as kept on the device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptPick {
    id: String,
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    game_kind: Option<String>,
    #[serde(default)]
    remote: bool,
    #[serde(default)]
    gamepad: bool,
    #[serde(default)]
    touch: bool,
    #[serde(default)]
    min_age: Option<u8>,
    why: Why,
    #[serde(default)]
    strong: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct KeptDay {
    day: u64,
    picks: Vec<KeptPick>,
    /// Chosen while what is most used was to be recommended (`Catalog::essentials`).
    #[serde(default)]
    by_use: bool,
    /// Chosen without a single list of a store's: there was no network, most likely.
    #[serde(default)]
    bare: bool,
    /// Whom they were chosen for: whether Family mode was on, and up to which age. (Steam
    /// is asked for a game's age only where that is needed, so a pick may lack one.)
    #[serde(default)]
    family: (bool, Option<u8>),
    /// Whether they went by what the person likes; `None` where nobody had asked them.
    #[serde(default)]
    personal: Option<bool>,
}

/// The days' picks as kept, the last day last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Kept {
    #[serde(default)]
    days: Vec<KeptDay>,
}

const KEPT_AS: &str = "picks.json";

impl Kept {
    fn read(dir: &Path) -> Kept {
        let text = std::fs::read_to_string(dir.join(KEPT_AS)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// (Readable by the person alone: a reason may name what they like.)
    fn write(&self, dir: &Path) -> crate::error::Result<()> {
        crate::library::write_private(&dir.join(KEPT_AS), serde_json::to_string(self)?.as_bytes())
    }
}

impl KeptPick {
    fn of(pick: &Pick) -> KeptPick {
        KeptPick {
            id: pick.app.id.to_string(),
            name: pick.app.name.clone(),
            author: pick.app.author.clone(),
            summary: pick.app.summary.clone(),
            icon: pick.app.icon_url.clone(),
            kinds: pick.app.categories.iter().map(|kind| kind.to_string()).collect(),
            game_kind: pick.app.game_kind.map(str::to_string),
            remote: pick.app.controls.remote,
            gamepad: pick.app.controls.gamepad,
            touch: pick.app.controls.touch,
            min_age: pick.app.min_age,
            why: pick.why.clone(),
            strong: pick.strong,
        }
    }

    fn pick(&self) -> Option<Pick> {
        let id = AppId::parse(&self.id).filter(|id| crate::model::valid_key(id.source, &id.key))?;
        let mut app = AppSummary::new(id, self.name.clone());
        app.author = self.author.clone();
        app.summary = self.summary.clone();
        app.icon_url = self.icon.clone();
        app.categories = self.kinds.iter().filter_map(|key| Some(crate::categories::by_key(key)?.key)).collect();
        let kinds = &crate::categories::GAME_KINDS;
        app.game_kind = kinds.iter().find(|kind| Some(kind.key) == self.game_kind.as_deref()).map(|kind| kind.key);
        app.controls.remote = self.remote;
        app.controls.gamepad = self.gamepad;
        app.controls.touch = self.touch;
        app.min_age = self.min_age;
        Some(Pick { app, why: self.why.clone(), strong: self.strong })
    }
}

/// The day each app was last shown, by its id and by its name.
type Shown = std::collections::HashMap<String, u64>;

/// What is on the device, by every id and name it is known by.
struct Here {
    ids: HashSet<String>,
    names: HashSet<String>,
}

impl Here {
    fn new(have: &[(AppId, String)]) -> Here {
        // (By a distribution's name for it, too: Debian's firefox-esr is Firefox.)
        let known = |id: &AppId| crate::essentials::all().iter().find(|app| app.goes_by(id)).map(|app| app.ids.clone());
        let all = |id: &AppId| -> Vec<String> { known(id).into_iter().flatten().chain([id.to_string()]).collect() };
        let whole = |id: &AppId| crate::charts::whole_app(all(id).iter().map(String::as_str)).0;
        let ids = have.iter().flat_map(|(id, _)| whole(id)).collect();
        Here { ids, names: have.iter().map(|(_, name)| name.to_lowercase()).collect() }
    }

    fn has(&self, app: &AppSummary) -> bool {
        app.installed_version.is_some()
            || self.names.contains(&app.name.to_lowercase())
            || crate::charts::whole_app([app.id.to_string().as_str()]).0.iter().any(|id| self.ids.contains(id))
    }
}

/// A number from 0 to 1 that is always the same for one app on one day, and tells nothing
/// of another's.
fn chance(day: u64, id: &str) -> f64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in day.to_le_bytes().iter().chain(id.as_bytes()) {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    // (Mixed once more: neighbouring days would come out near each other.)
    hash = (hash ^ (hash >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    (hash >> 11) as f64 / (1_u64 << 53) as f64
}

/// Drawn by lot for the day, one with twice the weight twice as likely to come first.
fn drawn(day: u64, mut from: Vec<(f64, AppSummary)>) -> Vec<AppSummary> {
    let lot = |(weight, app): &(f64, AppSummary)| chance(day, &app.id.to_string()).powf(1.0 / weight.max(0.000_001));
    from.sort_by(|a, b| lot(b).total_cmp(&lot(a)));
    from.into_iter().map(|(_, app)| app).collect()
}

/// What speaks for something, in the day's order: one that counts twice as much is twice as
/// likely to come first. Each has its kind, by the lists where it did not know it, and none
/// is for adults by what those say.
fn by_lot(day: u64, taste: &Signs, from: &From) -> Vec<Told> {
    let sections = || from.rows.iter().chain(from.lists).flat_map(|section| &section.apps);
    let mut all: Vec<(f64, Told)> = Vec::new();
    for told in &taste.all {
        let mut told = told.clone();
        if let Some(listed) = sections().find(|app| app.id == told.id) {
            if listed.adult || listed.restricted {
                continue;
            }
            if told.kind.is_empty() {
                told.kind = kind_of(listed);
            }
        }
        let weight = taste.weight(&told, &told.kind);
        if weight > 0.0 {
            all.push((chance(day, &told.id.to_string()).powf(1.0 / weight), told));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|(_, told)| told).collect()
}

/// What saves videos and music from sites that mostly do not allow that, on Flathub.
/// [Found there on 2026-12-28 by searching for what downloads videos, and read one by one.]
const SAVERS: [&str; 20] = [
    "cn.toside.lxmusic.lx-music-desktop",
    "com.github.unrud.VideoDownloader",
    "com.ktechpit.ultimate-media-downloader",
    "com.markopejic.downloader",
    "com.neosubhamoy.neodlp",
    "com.warlordsoftwares.media-downloader",
    "com.warlordsoftwares.youtube-downloader-4ktube",
    "io.github.aandrew_me.ytdn",
    "io.github.hakuneko.HakuNeko",
    "io.github.helpseeker.Gyre",
    "io.github.khaled_0.TubeSync",
    "io.github.luandevcodes.Crimson",
    "io.github.mhogomchungu.media-downloader",
    "io.github.onionware_github.onionmedia",
    "io.github.prateekmedia.pstube",
    "net.fhannenheim.musicfetch",
    "net.krafting.Playlifin",
    "org.mediaharbor.MediaHarbor",
    "org.nickvision.tubeconverter",
    "page.codeberg.impromptux.ytdl-gui",
];

/// Is it for that? There to be found, as at its own store, and not put forward here. By id,
/// as a store may tell what an app does in the person's language; and by the words of the
/// app and its id, for one that came later.
fn fetches_videos(app: &AppSummary) -> bool {
    if app.id.source == SourceKind::Flathub && SAVERS.iter().any(|saver| saver.eq_ignore_ascii_case(&app.id.key)) {
        return true;
    }
    let said = format!("{} {} {}", app.name, app.summary, app.id.key).to_lowercase();
    let saves = ["download", "yt-dlp", "youtube-dl", "ytdl"].iter().any(|word| said.contains(word)); // (not shown)
    saves && ["video", "youtube", "media", "tube", "yt"].iter().any(|word| said.contains(word))
    // (not shown)
}

/// Is it worth the top of a TV's screen? Flathub files a ripper of CDs and the settings of a
/// racing wheel under "audio and video" and "game", as it does what is watched and played.
/// So there: what is told to work with a remote, things to play, watch or hear with a
/// controller (a launcher of menus on a desk takes one too), what the lists know, and games
/// of some kind.
fn good_on_tv(app: &AppSummary) -> bool {
    let id = app.id.to_string();
    app.id.source != SourceKind::Flathub
        || app.controls.remote
        || app.controls.gamepad && app.categories.iter().any(|kind| ["games", "video", "music"].contains(kind))
        || app.game_kind.is_some_and(|kind| kind != "launchers")
        || crate::essentials::all().iter().any(|known| known.goes_by(&app.id))
        || crate::related::family_of(crate::related::families(), &id).is_some()
}

/// The kind of app it is, for keeping the picks different.
fn kind(app: &AppSummary) -> &'static str {
    app.categories.first().copied().unwrap_or("")
}

impl Catalog {
    /// The day's picks (see the module), kept in `dir`, or only for now where there is none
    /// (a made-up device). Costs no network requests. Until everything they are chosen from
    /// has come (`From::all_in`), those of the day before stand where there are any, and on
    /// a first start those that can be chosen so far.
    ///
    /// A reason that says something of the person goes from the file with what it speaks of:
    /// what they no longer like, or had forgotten, is not left standing there.
    pub fn picks_of_the_day(&self, dir: Option<&Path>, from: From) -> Vec<Pick> {
        let mut held = self.picks_kept.lock().unwrap_or_else(|held| held.into_inner());
        let kept = held.get_or_insert_with(|| dir.map(Kept::read).unwrap_or_default());
        let personal = |kept: &Kept| -> Vec<(String, Why)> {
            let picks = kept.days.iter().flat_map(|day| &day.picks).filter(|pick| pick.why.is_personal());
            picks.map(|pick| (pick.id.clone(), pick.why.clone())).collect()
        };
        let before = personal(kept);
        let picks = self.todays(kept, dir, from);
        for old in kept.days.iter_mut().flat_map(|day| &mut day.picks).filter(|old| old.why.is_personal()) {
            if !picks.iter().any(|pick| pick.app.id.to_string() == old.id && pick.why == old.why) {
                old.why = Why::Any;
                old.strong = false;
            }
        }
        let after = personal(kept);
        if let (true, Some(dir)) = (before.iter().any(|reason| !after.contains(reason)), dir) {
            let _ = kept.write(dir);
        }
        picks
    }

    /// Nothing that a pick says of the person is kept any longer, in the file either: they
    /// had what suggestions go by deleted. The picks themselves stay for the day.
    pub fn forget_why_picked(&self, dir: Option<&Path>) -> crate::error::Result<()> {
        let mut held = self.picks_kept.lock().unwrap_or_else(|held| held.into_inner());
        let kept = held.get_or_insert_with(|| dir.map(Kept::read).unwrap_or_default());
        let mut any = false;
        for pick in kept.days.iter_mut().flat_map(|day| &mut day.picks).filter(|pick| pick.why.is_personal()) {
            pick.why = Why::Any;
            pick.strong = false;
            any = true;
        }
        // (What a write that was cut short left names them just as well.)
        for entry in dir.and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_str().unwrap_or_default();
            if name.strip_prefix(KEPT_AS).is_some_and(|rest| rest.starts_with('.') && rest.ends_with(".tmp")) {
                std::fs::remove_file(entry.path())?;
            }
        }
        match dir {
            // (One that an earlier change could not write may still be in the file.)
            Some(dir) if any || dir.join(KEPT_AS).exists() => kept.write(dir),
            _ => Ok(()),
        }
    }

    fn todays(&self, kept: &mut Kept, dir: Option<&Path>, from: From) -> Vec<Pick> {
        // (After a clock put back, what was kept for days to come is forgotten.)
        kept.days.retain(|kept| kept.day <= from.day && from.day - kept.day <= REST);
        let here = Here::new(from.have);
        let fits = |app: &AppSummary| {
            self.may_be_picked(app) && !here.has(app) && from.taste.is_none_or(|taste| taste.allow(app))
        };
        // For whom it is, as the lists have it now, too: they may have learned that since.
        // (Not whether it suits the device: a list that knows less of it than the one it was
        // picked from would take it out again.)
        let for_them = |app: &AppSummary| {
            let sections = from.lists.iter().chain(from.rows);
            let mut listed = sections.flat_map(|section| &section.apps).filter(|listed| listed.id == app.id);
            listed.all(|listed| !listed.adult && !listed.restricted && !self.left_out(listed))
        };
        // Is what was said of it still so? The app may have been removed since, or the store
        // that counts switched off.
        let holds = |why: &Why| match why {
            why if why.is_personal() && from.taste.is_some_and(|taste| !taste.on) => false,
            Why::Because(name) => !from.all_here || from.have.iter().any(|(_, here)| here == name),
            Why::Liked(_) | Why::Played(_) | Why::Wanted(_) | Why::Looked(_) => {
                from.taste.is_some_and(|taste| taste.all.iter().any(|told| Why::of(told) == *why))
            }
            Why::Rising(store) => !self.disabled.iter().any(|off| off.label() == store),
            _ => true,
        };
        let family = (self.parental.family_mode, self.parental.up_to_age);
        let personal = from.taste.map(|taste| taste.on);
        let otherwise =
            |last: &KeptDay| last.by_use != self.essentials || last.family != family || last.personal != personal;
        let still_good = |day: &KeptDay| -> Vec<Pick> {
            let picks = day.picks.iter().filter(|_| !otherwise(day)).filter_map(KeptPick::pick);
            // (No more than there are places: one that had gone may be fit again.)
            picks
                .filter(|pick| fits(&pick.app) && for_them(&pick.app) && holds(&pick.why))
                .take(from.how_many)
                .collect()
        };
        // Today's are chosen anew where the person has since changed what they go by or whom
        // they are for, and where the stores' lists have come that there were none of.
        let anew = |last: &KeptDay| otherwise(last) || (last.bare && !from.lists.is_empty());
        if kept.days.last().is_some_and(|last| last.day == from.day && anew(last)) {
            kept.days.pop();
        }
        let settled = kept.days.last().is_some_and(|last| last.day == from.day);
        let mut picks = kept.days.last().map(still_good).unwrap_or_default();
        if !settled {
            if !from.all_in && !picks.is_empty() {
                return picks;
            }
            picks.clear();
        }
        if picks.len() >= from.how_many {
            return picks;
        }
        // (Today's own too: one installed a moment ago is not filled in for by itself. And by
        // name as well as id: Spotify may be its website one day and its app the next.)
        let mut shown = Shown::new();
        for day in &kept.days {
            for pick in &day.picks {
                shown.insert(pick.id.to_ascii_lowercase(), day.day);
                shown.insert(pick.name.to_lowercase(), day.day);
            }
        }
        let had = picks.len();
        self.choose(&from, &fits, &shown, dir.is_none(), &mut picks);
        if from.all_in && picks.len() > had {
            let picked = picks.iter().map(KeptPick::of);
            match kept.days.last_mut().filter(|_| settled) {
                // (What has gone since stays on the list, so that it does not come back.)
                Some(today) => {
                    let gone = |old: &KeptPick| !picks.iter().any(|pick| pick.app.id.to_string() == old.id);
                    today.picks = today.picks.iter().filter(|old| gone(old)).cloned().chain(picked).collect();
                }
                None => {
                    // (Of the days before only what was shown is of use, and not what the
                    // person had: that is not kept on record here.)
                    for pick in kept.days.iter_mut().flat_map(|day| &mut day.picks) {
                        if pick.why.is_personal() {
                            pick.why = Why::Any;
                        }
                    }
                    let (by_use, bare) = (self.essentials, from.lists.is_empty());
                    kept.days.push(KeptDay { day: from.day, picks: picked.collect(), by_use, bare, family, personal });
                }
            }
            if let Some(dir) = dir {
                let _ = kept.write(dir);
            }
        }
        picks
    }

    /// Is this fit to be put in front of whoever uses the device?
    fn may_be_picked(&self, app: &AppSummary) -> bool {
        // (In Family mode, only what is known to be for its age, or for all.)
        let Some(app) = self.with_its_age(app) else { return false };
        let app = &app;
        let suits = match self.platform.form_factor {
            FormFactor::Tv => app.suits_tv() && good_on_tv(app),
            FormFactor::Mobile => app.id.source != SourceKind::Flathub || app.controls.touch,
            FormFactor::Desktop => true,
        };
        suits
            && !app.adult
            && !app.restricted
            && !self.left_out(app)
            && !crate::model::is_itself(&app.id)
            && self.to_pick_from().contains(&app.id.source)
            && (app.id.source != SourceKind::Web || SITES.contains(&kind(app)))
            && !fetches_videos(app)
    }

    /// Fill `picks` up by the rules.
    fn choose(
        &self,
        from: &From,
        fits: &dyn Fn(&AppSummary) -> bool,
        shown: &Shown,
        made_up: bool,
        picks: &mut Vec<Pick>,
    ) {
        let charts = self.charts();
        let last_shown = |app: &AppSummary| {
            let by = [app.id.to_string().to_ascii_lowercase(), app.name.to_lowercase()];
            by.iter().filter_map(|by| shown.get(by)).max().copied()
        };
        let new = |app: &AppSummary| fits(app) && last_shown(app).is_none();
        let all = |sections: &[Section]| -> Vec<AppSummary> {
            let mut seen = HashSet::new();
            let apps = sections.iter().flat_map(|section| &section.apps);
            apps.filter(|app| new(app)).filter(|app| seen.insert(app.id.clone())).cloned().collect()
        };
        let of_list = |title: &str| -> Vec<AppSummary> {
            from.lists
                .iter()
                .find(|list| list.title == title)
                .map(|list| all(std::slice::from_ref(list)))
                .unwrap_or_default()
        };
        let rated = |app: &AppSummary, stars: f32, count: u32| {
            let rating = app.rating.or_else(|| self.rating_for(&app.id));
            rating.is_some_and(|rating| rating.stars >= stars && rating.count >= count)
        };
        let evenly = |apps: Vec<AppSummary>| drawn(from.day, apps.into_iter().map(|app| (1.0, app)).collect());

        let own = all(from.rows);
        let mut most_used: Vec<(f64, AppSummary)> = own
            .iter()
            .map(|app| (f64::from(charts.of(&app.id).score), app.clone()))
            .filter(|(score, _)| *score > 0.0)
            .collect();
        most_used.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        most_used.truncate(MOST_USED);
        // (Nor are there numbers of a made-up device's apps: the first few of each row.)
        // (And where the person wants no recommending by use, it is what the stores list.)
        let by_use = self.essentials;
        let counted = by_use && !made_up && !most_used.is_empty();
        let any_from: Vec<&Section> = match by_use {
            true => from.rows.iter().collect(),
            false => from.lists.iter().chain(from.rows).collect(),
        };
        let mostly = || if counted { Why::Popular } else { Why::Any };
        if !counted {
            let few = if made_up || !by_use { 4 } else { usize::MAX };
            let first = any_from.iter().flat_map(|row| row.apps.iter().filter(|app| new(app)).take(few));
            most_used = first.map(|app| (1.0, app.clone())).collect();
        }
        // (The scores lie close together: what is used most is to come up most.)
        let popular = drawn(from.day, most_used.into_iter().map(|(score, app)| (score.powi(8), app)).collect());

        let mut rising = of_list(crate::source::flathub::TRENDING);
        rising.retain(|app| app.popularity.is_some_and(|installs| installs >= 1_000));
        rising.truncate(MOST_USED);
        let mut counted_by = SourceKind::Flathub;
        if rising.is_empty() {
            counted_by = SourceKind::Homebrew;
            let rises = |app: &&AppSummary| charts.rise_of(&app.id).is_some_and(|rise| rise >= RISING);
            rising = own.iter().filter(rises).cloned().collect();
        }

        let mut updated = of_list(crate::source::flathub::UPDATED);
        updated.retain(|app| rated(app, 4.2, 20));

        let mut gems = all(from.lists);
        gems.extend(own.iter().cloned());
        // (Only where it is known that few have it: Flathub's word. A game that sells in
        // millions has no number here at all.)
        let few = |app: &AppSummary| app.id.source == SourceKind::Flathub && app.popularity.is_some_and(|n| n < FEW);
        gems.retain(|app| few(app) && rated(app, 4.5, 15) && charts.of(&app.id).score < 0.6);

        let rules: [(Why, Vec<AppSummary>); 5] = [
            (mostly(), popular.clone()),
            (Why::Rising(counted_by.label().to_string()), evenly(rising)),
            (Why::Because(String::new()), Vec::new()),
            (Why::Updated, evenly(updated)),
            (Why::Gem, evenly(gems)),
        ];
        let add = |picks: &mut Vec<Pick>, (why, strong): (Why, bool), apps: Vec<AppSummary>, of_a_kind: usize| {
            let good = |app: &AppSummary| {
                let same = |pick: &Pick| pick.app.id == app.id || pick.app.name.eq_ignore_ascii_case(&app.name);
                let alike = picks.iter().filter(|pick| !kind(app).is_empty() && kind(&pick.app) == kind(app)).count();
                !picks.iter().any(same) && alike < of_a_kind
            };
            let found = apps.into_iter().find(good);
            found.map(|app| picks.push(Pick { app, why, strong })).is_some()
        };
        if let Some(taste) = from.taste.filter(|taste| taste.on) {
            let places = PERSONAL.min(from.how_many.saturating_sub(2));
            let listed = all(from.lists);
            for told in by_lot(from.day, taste, from) {
                if picks.iter().filter(|pick| pick.why.is_personal()).count() >= places {
                    break;
                }
                let why = Why::of(&told);
                if picks.iter().any(|pick| pick.why == why) {
                    continue;
                }
                // What does its job first; then what is of its kind, the better known sooner.
                let this = [(told.id.clone(), told.name.clone())];
                let mut apps: Vec<AppSummary> = self
                    .for_what_is_here(from, &this, &own, &listed, &new)
                    .into_iter()
                    .flat_map(|(_, apps)| apps)
                    .collect();
                let same = |app: &&AppSummary| !told.kind.is_empty() && kind_of(app) == told.kind;
                let same = own.iter().chain(&listed).filter(same).filter(|app| app.id != told.id);
                let quality = |app: &AppSummary| {
                    let stars = app.rating.or_else(|| self.rating_for(&app.id)).filter(|rating| rating.count >= 15);
                    let stars = stars.map_or(0.0, |rating| f64::from((rating.stars - 3.0).max(0.0) / 2.0));
                    0.1 + stars + if by_use { f64::from(charts.of(&app.id).score) } else { 0.0 }
                };
                apps.extend(drawn(from.day, same.map(|app| (quality(app), app.clone())).collect()));
                // (A kind they want less of is less of a sign for what is of that kind.)
                apps.retain(|app| taste.weight(&told, &kind_of(app)) > 0.0);
                let strong = crate::taste::is_strong(taste.weight(&told, &told.kind));
                add(picks, (why, strong), apps, OF_A_KIND);
            }
        }
        for (why, apps) in rules {
            let has = |pick: &Pick| std::mem::discriminant(&pick.why) == std::mem::discriminant(&why);
            if picks.len() >= from.how_many || picks.iter().any(has) {
                continue;
            }
            if matches!(why, Why::Because(_)) {
                // (Where the person was asked, what they have has had its turn above, or is
                // not to be gone by.)
                if from.taste.is_some() {
                    continue;
                }
                let mut have = from.have.to_vec();
                have.sort_by(|a, b| chance(from.day, &a.0.to_string()).total_cmp(&chance(from.day, &b.0.to_string())));
                for (name, apps) in self.for_what_is_here(from, &have, &own, &all(from.lists), &new) {
                    if add(picks, (Why::Because(name), false), apps, OF_A_KIND) {
                        break;
                    }
                }
            } else {
                add(picks, (why, false), apps, OF_A_KIND);
            }
        }
        while picks.len() < from.how_many && add(picks, (mostly(), false), popular.clone(), OF_A_KIND) {}
        if picks.len() == from.how_many {
            return;
        }
        // A device with little to choose from (a TV with few stores) has seen it all before
        // the two weeks are over: then what was shown longest ago, not today's own, and in
        // the end more than two of a kind.
        let mut seen = HashSet::new();
        let every = any_from.iter().flat_map(|section| &section.apps);
        let mut again: Vec<(u64, AppSummary)> = every
            .filter(|app| fits(app) && (!counted || charts.of(&app.id).score > 0.0) && seen.insert(app.id.clone()))
            .map(|app| (last_shown(app).unwrap_or(0), app.clone()))
            .filter(|(day, _)| *day != from.day)
            .collect();
        again.sort_by_key(|(day, _)| *day);
        let again: Vec<AppSummary> = again.into_iter().map(|(_, app)| app).collect();
        for of_a_kind in [OF_A_KIND, from.how_many] {
            while picks.len() < from.how_many && add(picks, (mostly(), false), again.clone(), of_a_kind) {}
        }
    }

    /// For each of these apps, in their order, those that do its job: by the groups
    /// kept for that (`alike`), else those filed under the same kind whose own few words
    /// say the same as its do.
    fn for_what_is_here(
        &self,
        from: &From,
        have: &[(AppId, String)],
        own: &[AppSummary],
        lists: &[AppSummary],
        new: &dyn Fn(&AppSummary) -> bool,
    ) -> Vec<(String, Vec<AppSummary>)> {
        let known = || own.iter().chain(lists);
        // What the rows and lists say of what is on the device: they hold that too.
        let said = |id: &AppId, name: &str| {
            let sections = from.rows.iter().chain(from.lists);
            let mut apps = sections.flat_map(|section| &section.apps);
            apps.find(|app| app.id == *id || app.name.eq_ignore_ascii_case(name))
        };
        let mut found = Vec::new();
        for (id, name) in have {
            // (Something for adults is not named on the home page.)
            if said(id, name).is_some_and(|this| this.adult || this.restricted) {
                continue;
            }
            let is_it = |member: &crate::alike::Member| member.is(id) || member.name.eq_ignore_ascii_case(name);
            let group = crate::alike::groups().iter().find(|group| group.members.iter().any(is_it));
            let mut apps: Vec<AppSummary> = match group {
                Some(group) => {
                    let sources = self.to_pick_from();
                    let others = group.members.iter().filter(|other| !is_it(other));
                    // (As a list has it, which knows more of it; else as the group does.)
                    others
                        .filter_map(|other| {
                            let listed = known().find(|app| other.is(&app.id) || other.name == app.name).cloned();
                            // (Nobody has asked for the age of what is on no list.)
                            let asked = !self.parental.family_mode;
                            listed.or_else(|| other.here(&sources, &self.platform).filter(|app| asked && new(app)))
                        })
                        .collect()
                }
                None => Vec::new(),
            };
            if let Some(this) = said(id, name).filter(|this| apps.is_empty() && !this.categories.is_empty()) {
                let words = crate::similar::telling_words(&this.summary);
                let shared = |app: &AppSummary| {
                    let theirs = crate::similar::telling_words(&app.summary);
                    words.iter().filter(|word| theirs.contains(word)).count()
                };
                let mut near: Vec<(usize, &AppSummary)> = known()
                    .filter(|app| kind(app) == kind(this))
                    .map(|app| (shared(app), app))
                    .filter(|(shared, _)| *shared >= 2)
                    .collect();
                near.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
                apps = near.into_iter().map(|(_, app)| app.clone()).collect();
            }
            if !apps.is_empty() {
                found.push((name.clone(), apps));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests;
