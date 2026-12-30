//! Hugging Face: AI models that run on the person's own device, through its public API.
//! <https://huggingface.co/docs/hub/en/api>
//!
//! Each model repository there is shown as an app, and the files in it as what can be
//! installed: the same model published several times over, each made smaller to a different
//! degree. Only one kind of file is offered, GGUF, which holds numbers and a description
//! and no program: some of the others run code of their maker's choosing as they are opened.
//!
//! A model does nothing by itself. It is opened in an app that runs it: Jan on a computer,
//! PocketPal AI on an Android phone, both open source and free (see [`runner`]).
//!
//! Anyone may publish there, and what is asked for most is seldom what a person would want
//! first (models with their manners taken out). So a list is made of the makers of models
//! and of those known for preparing them (`MAKERS`, `PREPARERS`), and the rest comes
//! after them in a search.
//!
//! [Written to the API's answers of 2026-12-29. Its terms say nothing against an app like
//! this one, and its documentation invites apps that run models to use it. Each model has
//! its own licence, which is shown and is the person's to keep to.]

use super::Source;
use crate::agreements::Agreement;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::memory;
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, FormFactor, Os, Platform};
use crate::safety::{Fact, Mark};
use serde::Deserialize;
use std::sync::Arc;

pub const SITE: &str = "https://huggingface.co";

/// The app that runs a model on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    /// Jan, on Linux, Windows and the Mac.
    Jan,
    /// PocketPal AI, on Android.
    PocketPal,
}

impl Runner {
    pub fn name(self) -> &'static str {
        match self {
            Runner::Jan => "Jan",
            Runner::PocketPal => "PocketPal AI",
        }
    }
}

/// What runs models on this device. `None`: nothing that Crumpet Market can set up does.
pub fn runner(platform: &Platform) -> Option<Runner> {
    match (platform.os, platform.arch) {
        // [Flathub has Jan for this processor only, 2026-12-29.]
        (Os::Linux, Arch::X86_64) => platform.linux.as_ref().filter(|linux| !linux.ubuntu_touch).map(|_| Runner::Jan),
        (Os::Windows, Arch::X86_64 | Arch::Aarch64) | (Os::MacOs, _) => Some(Runner::Jan),
        // (Made for touch: nothing on a TV could work it.)
        (Os::Android, Arch::Aarch64) if platform.form_factor != FormFactor::Tv => Some(Runner::PocketPal),
        _ => None,
    }
}

/// When the last version of each that was looked at came out: what is gone by where the
/// newest cannot be asked for.
const JAN_OUT: &str = "2026-10-28"; // (not shown)
const POCKETPAL_OUT: &str = "2026-12-02"; // (not shown)
/// How many days before a version comes out what runs the models in it is settled, about.
const SETTLED: i64 = 21;

/// The address that opens a model in PocketPal AI, which fetches it itself.
/// [Read from its source, `src/services/hubRunLink.ts`, 2026-12-29.]
pub const POCKETPAL: &str = "pocketpal://hub/run?"; // (not shown)

/// Is this one of the addresses written here for PocketPal AI: a model by its id and one of
/// its files, and nothing more?
pub fn pocketpal_link_ok(url: &str) -> bool {
    let parts = || {
        let (repo, file) = url.strip_prefix(POCKETPAL)?.strip_prefix("repo_id=")?.split_once("&filename=")?;
        Some((repo.replace("%2F", "/"), file.strip_suffix("&source=hf")?))
    };
    // (Anything else in a file's name is written as "%" and two digits.)
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._~%".contains(c);
    parts().is_some_and(|(repo, file)| {
        crate::model::valid_key(SourceKind::HuggingFace, &repo) && !file.is_empty() && file.chars().all(plain)
    })
}

/// Those who make models, by their name there and the one people know.
const MAKERS: [(&str, &str); 24] = [
    ("Qwen", "Alibaba's Qwen team"),
    ("google", "Google"),
    ("meta-llama", "Meta"),
    ("openai", "OpenAI"),
    ("mistralai", "Mistral AI"),
    ("microsoft", "Microsoft"),
    ("nvidia", "NVIDIA"),
    ("ibm-granite", "IBM"),
    ("deepseek-ai", "DeepSeek"),
    ("HuggingFaceTB", "Hugging Face"),
    ("LiquidAI", "Liquid AI"),
    ("allenai", "Ai2"),
    ("CohereLabs", "Cohere"),
    ("tiiuae", "the Technology Innovation Institute"),
    ("zai-org", "Z.ai"),
    ("moonshotai", "Moonshot AI"),
    ("MiniMaxAI", "MiniMax"),
    ("baidu", "Baidu"),
    ("tencent", "Tencent"),
    ("LGAI-EXAONE", "LG AI Research"),
    ("swiss-ai", "the Swiss AI Initiative"),
    ("utter-project", "the EuroLLM project"),
    ("arcee-ai", "Arcee AI"),
    ("NousResearch", "Nous Research"),
]; // (not shown)

/// Those known for preparing other people's models for a person's own device, the one put
/// first where several did the same model first.
const PREPARERS: [&str; 5] = ["ggml-org", "unsloth", "bartowski", "lmstudio-community", "janhq"]; // (not shown)

/// Whose lists make the one to browse.
const BROWSED: [&str; 3] = ["ggml-org", "unsloth", "bartowski"]; // (not shown)

/// What is asked of each model in a list.
const ASKED: [&str; 8] = ["createdAt", "downloads", "gated", "gguf", "lastModified", "likes", "pipeline_tag", "tags"];

pub struct HuggingFace {
    http: Arc<dyn Http>,
    site: String,
    platform: Platform,
}

impl HuggingFace {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> HuggingFace {
        HuggingFace::with_site(http, SITE, platform)
    }

    pub fn with_site(http: Arc<dyn Http>, site: &str, platform: &Platform) -> HuggingFace {
        HuggingFace { http, site: site.trim_end_matches('/').to_string(), platform: platform.clone() }
    }

    /// A list of its models, most downloaded first: those that can be talked with, that
    /// anyone may fetch without an account.
    fn list(&self, what: &str, limit: usize) -> Result<Vec<Model>> {
        let asked: String = ASKED.iter().map(|field| format!("&expand[]={field}")).collect(); // (not shown)
        let url = format!("{}/api/models?{what}&filter=gguf&sort=downloads&limit={limit}{asked}", self.site);
        let listed: Listed = serde_json::from_str(&self.http.get(&url)?)?;
        Ok(listed.0.into_iter().filter(|model| model.is_for_talking() && model.is_open()).collect())
    }

    fn model(&self, key: &str) -> Result<Model> {
        let unknown = || Error::NotFound(format!("Hugging Face has no model called \"{key}\""));
        if !valid_key(SourceKind::HuggingFace, key) {
            return Err(unknown());
        }
        let url = format!("{}/api/models/{key}?securityStatus=true", self.site);
        let model: Model = serde_json::from_str(&self.http.get(&url)?)?;
        // (A model that was renamed answers under its new name.)
        if valid_key(SourceKind::HuggingFace, &model.id) {
            Ok(model)
        } else {
            Err(unknown())
        }
    }

    /// The files of a model as it is now, all from the one state of it. Those that may have
    /// been made after `until` say when they were.
    fn files(&self, model: &Model, until: &str) -> Result<Vec<File>> {
        let state = model.state()?;
        // (With each file's day it gives fifty at a time, without it a thousand. Seen on
        // 2026-12-29: a model in 131 files.)
        let url = format!("{}/api/models/{}/tree/{state}?recursive=true", self.site, model.id);
        let files: Files = serde_json::from_str(&self.http.get(&url)?)?;
        let mut files = files.0;
        // Nothing there has changed since: no file of it is newer.
        if !model.may_be_after(until) {
            return Ok(files);
        }
        let url = format!("{}/api/models/{}/paths-info/{state}", self.site, model.id);
        let models: Vec<&str> = files.iter().map(|file| file.path.as_str()).filter(|path| is_a_model(path)).collect();
        let mut dated: Vec<File> = Vec::new();
        for some in models.chunks(100) {
            let asked = serde_json::json!({ "paths": some, "expand": true }).to_string();
            let said: Files = serde_json::from_str(&self.http.post_json(&url, &asked)?)?;
            dated.extend(said.0);
        }
        for file in &mut files {
            file.put = dated.iter().find(|said| said.path == file.path).and_then(|said| said.put.clone());
        }
        Ok(files)
    }

    /// The day up to which a model's file must have been made for the app here to open it.
    /// The format changes: Jan 0.8.8 (28 October 2026) lists a file of 26 November and
    /// then cannot start it, "tensor not found". An older file is always read. So this goes
    /// by when the Jan that is here was made, or where none is, the newest, which is what
    /// is put here.
    /// [Of PocketPal AI the newest: which one is on the phone is not known.]
    fn read_until(&self) -> String {
        let out = match runner(&self.platform) {
            Some(Runner::PocketPal) => self.pocketpal_out().unwrap_or_else(|| POCKETPAL_OUT.to_string()),
            _ => {
                let newest = self.jan_out().unwrap_or_else(|| JAN_OUT.to_string());
                match self.platform.jan.as_ref().and_then(|jan| jan.made.clone()) {
                    Some(made) => made.min(newest),
                    None => newest,
                }
            }
        };
        let day = crate::model::days_from_date(&out).unwrap_or(0);
        crate::model::date_from_unix((day - SETTLED) * 86_400)
    }

    fn jan_out(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Page {
            releases: Vec<serde_json::Value>,
        }
        let page = self.http.get("https://flathub.org/api/v2/appstream/ai.jan.Jan").ok()?;
        let page: Page = serde_json::from_str(&page).ok()?;
        let when = |release: &serde_json::Value| match release.get("timestamp")? {
            serde_json::Value::String(text) => text.parse::<i64>().ok(),
            number => number.as_i64(),
        };
        page.releases.iter().filter_map(when).max().map(crate::model::date_from_unix)
    }

    fn pocketpal_out(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Release {
            published_at: String,
        }
        let latest = self.http.get("https://api.github.com/repos/a-ghorbani/pocketpal-ai/releases/latest").ok()?;
        let latest: Release = serde_json::from_str(&latest).ok()?;
        latest.published_at.get(..10).filter(|day| crate::model::days_from_date(day).is_some()).map(str::to_string)
    }

    /// Would the smallest version of it worth having run here?
    fn fits(&self, model: &Model) -> bool {
        // (What cannot be told is not held against it: its page looks at the files.)
        model.numbers().is_none_or(|numbers| {
            memory::verdict(at_four_bits(numbers), "", &self.platform).usable() // (not shown)
        })
    }

    fn summary_of(&self, model: &Model) -> AppSummary {
        let mut app = AppSummary::new(AppId::new(SourceKind::HuggingFace, &model.id), model.called());
        let maker = model.maker();
        app.author = maker.clone();
        app.summary = match (known_maker(&maker), model.numbers()) {
            (_, None) => "An AI model to talk with, on your own device".to_string(),
            (true, Some(numbers)) => format!(
                "An AI model by {maker} to talk with, on your own device. About {} to download.",
                crate::model::human_size(usual_size(numbers))
            ),
            (false, Some(numbers)) => format!(
                "An AI model to talk with, on your own device. About {} to download.",
                crate::model::human_size(usual_size(numbers))
            ),
        };
        app.license = model.licence();
        app.homepage = format!("{}/{}", self.site, model.id);
        app.popularity = model.downloads.filter(|count| *count > 0);
        app.downloads = app.popularity;
        app.space = model.numbers().map(usual_size);
        app.version = model.day();
        app.adult = model.is_for_adults();
        app.restricted = model.has_no_manners();
        // What has terms of its own is agreed to before it is fetched.
        if model.allows() != Allows::Anything {
            app.agreements = vec![Agreement {
                key: format!("hf:{}", model.id), // (not shown)
                name: match &app.license {
                    Some(licence) => format!("The terms {} comes with: {licence}", app.name),
                    None => format!("The terms {} comes with", app.name),
                },
                url: model.terms_at().unwrap_or_else(|| app.homepage.clone()),
            }];
        }
        // It is typed to, in an app made for a desk.
        app.controls.needs_mouse = runner(&self.platform) == Some(Runner::Jan);
        app
    }

    /// Each model once, from whoever is best known for preparing it, the known makers'
    /// before the rest and what has had its manners taken out last. A copy that may be too
    /// new to be read here comes after the others.
    fn sorted(&self, mut models: Vec<Model>, until: &str) -> Vec<AppSummary> {
        let new = |model: &Model| model.may_be_after(until);
        models.sort_by_key(|model| {
            (model.has_no_manners(), !model.is_known(), new(model), std::cmp::Reverse(model.downloads.unwrap_or(0)))
        });
        let mut chosen: Vec<Model> = Vec::new();
        for model in models {
            let name = model.called().to_lowercase();
            match chosen.iter_mut().find(|had| had.called().to_lowercase() == name) {
                Some(had) if (new(&model), model.standing()) < (new(had), had.standing()) => *had = model,
                Some(_) => {}
                None => chosen.push(model),
            }
        }
        chosen.iter().map(|model| self.summary_of(model)).collect()
    }

    /// The well-known models that fit this device.
    fn well_known(&self, limit: usize) -> Result<Vec<AppSummary>> {
        let mut found = Vec::new();
        let mut failed = None;
        for who in BROWSED {
            match self.list(&format!("author={who}"), 60) {
                Ok(models) => found.extend(models),
                Err(e) => failed = Some(e),
            }
        }
        if let (true, Some(e)) = (found.is_empty(), failed) {
            return Err(e);
        }
        let until = self.read_until();
        found.retain(|model| {
            !model.has_no_manners() && !model.is_for_adults() && !model.is_after(&until) && self.fits(model)
        });
        // (These prepare models by others too: those of the makers people know.)
        found.retain(|model| known_maker(&model.maker()));
        // The ones that answer quickly here first: a larger one is cleverer, and no use to
        // somebody who waits a minute for each sentence.
        let slow = |app: &AppSummary| {
            app.space.is_some_and(|size| {
                let here = memory::verdict(size, "", &self.platform); // (not shown)
                size >= memory::SMALL && here.level != crate::compat::Level::Native
            })
        };
        let mut apps = self.sorted(found, &until);
        apps.sort_by_key(slow);
        apps.truncate(limit);
        Ok(apps)
    }
}

/// A model as the API gives it, in a list (with what [`ASKED`] names) or by itself.
#[derive(Debug, Clone, Deserialize)]
struct Model {
    id: String,
    #[serde(default)]
    sha: Option<String>,
    #[serde(default, rename = "createdAt")]
    created: Option<String>,
    /// When anything in it last changed, its description too.
    #[serde(default, rename = "lastModified")]
    changed: Option<String>,
    #[serde(default)]
    downloads: Option<u64>,
    /// `false`, or how the maker lets people in ("auto", "manual"): only with an account.
    #[serde(default)]
    gated: serde_json::Value,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    pipeline_tag: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    gguf: Option<About>,
    #[serde(default, rename = "cardData")]
    card: Option<Card>,
    #[serde(default, rename = "securityRepoStatus")]
    looked_at: Option<LookedAt>,
}

/// What its file says of itself.
#[derive(Debug, Clone, Deserialize)]
struct About {
    /// How many numbers it is made of.
    #[serde(default)]
    total: Option<u64>,
}

/// What its maker wrote at the head of its description.
#[derive(Debug, Clone, Deserialize)]
struct Card {
    #[serde(default)]
    license_name: Option<serde_json::Value>,
    #[serde(default)]
    license_link: Option<serde_json::Value>,
}

/// What the scanners Hugging Face runs found in its files.
#[derive(Debug, Clone, Deserialize)]
struct LookedAt {
    #[serde(default, rename = "filesWithIssues", deserialize_with = "super::each")]
    found: Vec<Found>,
}

#[derive(Debug, Clone, Deserialize)]
struct Found {
    path: String,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct Listed(#[serde(deserialize_with = "super::each")] Vec<Model>);

#[derive(Deserialize)]
#[serde(transparent)]
struct Files(#[serde(deserialize_with = "super::each")] Vec<File>);

#[derive(Debug, Clone, Deserialize)]
struct File {
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<Lfs>,
    /// When it was put there as it is now.
    #[serde(default, rename = "lastCommit")]
    put: Option<Put>,
}

#[derive(Debug, Clone, Deserialize)]
struct Put {
    date: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Lfs {
    /// Its SHA-256.
    oid: String,
}

/// Words in a model's name that say it had its manners taken out: made to answer what its
/// maker taught it to turn down. Not put forward, and gone in Family mode.
const NO_MANNERS: [&str; 9] = [
    "uncensored",
    "abliterat",
    "heretic",
    "jailbreak",
    "jailbroken",
    "unfiltered",
    "derestricted",
    "decensored",
    "crack",
]; // (not shown)

/// Words in a name that say it is not one to talk with, whatever it is filed under.
const NOT_FOR_TALKING: [&str; 13] = [
    "embed",
    "rerank",
    "guard",
    "tts",
    "whisper",
    "asr",
    "ocr",
    "moved",
    "mmproj",
    "vocab",
    "draft",
    "translate",
    "mtp",
]; // (not shown)

impl Model {
    fn owner(&self) -> &str {
        self.id.split('/').next().unwrap_or_default()
    }

    /// Its name without who published it.
    fn own_name(&self) -> &str {
        self.id.split_once('/').map_or(self.id.as_str(), |(_, name)| name)
    }

    /// What it is called here (see [`readable`]).
    fn called(&self) -> String {
        // ("Qwen_Qwen3.5-9B-GGUF" is Qwen's: some put whose it is before the name.)
        let maker = self.base().and_then(|base| base.split('/').next()).unwrap_or_default();
        let name = self.own_name();
        let short = name.strip_prefix(maker).and_then(|rest| rest.strip_prefix('_')).filter(|_| !maker.is_empty());
        readable(short.unwrap_or(name))
    }

    /// The model this is another's copy of, made smaller: `Qwen/Qwen3-8B`.
    fn base(&self) -> Option<&str> {
        self.tags.iter().find_map(|tag| tag.strip_prefix("base_model:quantized:")).filter(|base| base.contains('/'))
    }

    /// Who made it, as far as somebody known says so. What it is a copy of is the word of
    /// whoever published it: from a stranger, "Google" would be a name anyone can take.
    fn maker(&self) -> String {
        maker_of(self.base().filter(|_| self.is_known()).unwrap_or(&self.id))
    }

    fn state(&self) -> Result<&str> {
        let state = self.sha.as_deref().unwrap_or_default();
        match state.len() == 40 && state.chars().all(|c| c.is_ascii_hexdigit()) {
            true => Ok(state),
            false => Err(Error::Parse(format!("Hugging Face does not say which state of {} this is", self.id))),
        }
    }

    /// Can anyone fetch it, without an account and without being let in?
    fn is_open(&self) -> bool {
        matches!(self.gated, serde_json::Value::Bool(false) | serde_json::Value::Null)
            && !self.private
            && !self.disabled
            && valid_key(SourceKind::HuggingFace, &self.id)
    }

    /// Is it one a person writes to and gets answers from? (One that also takes pictures
    /// is; one that only turns words into numbers for a search is not.)
    fn is_for_talking(&self) -> bool {
        let name = self.own_name().to_lowercase();
        let tagged = self.tags.iter().any(|tag| tag == "conversational"); // (not shown)
        let filed =
            matches!(self.pipeline_tag.as_deref(), Some("text-generation" | "image-text-to-text" | "any-to-any"));
        let part = |word: &&str| name.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part.starts_with(*word));
        (tagged || filed) && !NOT_FOR_TALKING.iter().any(part)
    }

    fn has_no_manners(&self) -> bool {
        let name = self.own_name().to_lowercase();
        let said = |word: &&str| name.contains(*word) || self.tags.iter().any(|tag| tag.to_lowercase().contains(*word));
        NO_MANNERS.iter().any(said)
    }

    /// By Hugging Face's own tag for it, or its name.
    fn is_for_adults(&self) -> bool {
        let name = self.own_name().to_lowercase();
        self.tags.iter().any(|tag| tag == "not-for-all-audiences" || tag.eq_ignore_ascii_case("nsfw")) // (not shown)
            || ["nsfw", "erotic", "porn"].iter().any(|word| name.contains(word))
        // (not shown)
    }

    fn is_known(&self) -> bool {
        self.standing() < usize::MAX
    }

    /// Whose copy of a model is taken where several have it: its maker's own, then those
    /// known for preparing them. The lower, the sooner.
    fn standing(&self) -> usize {
        let owner = self.owner();
        if MAKERS.iter().any(|(id, _)| *id == owner) {
            return 0;
        }
        PREPARERS.iter().position(|who| *who == owner).map_or(usize::MAX, |at| at + 1)
    }

    /// How many numbers it is made of: what its file says, or its name where that says
    /// more. (A repository with a small helper beside the model gives the helper's.)
    fn numbers(&self) -> Option<u64> {
        let said = self.gguf.as_ref().and_then(|gguf| gguf.total).unwrap_or(0);
        let named = self
            .own_name()
            .split(['-', '_'])
            .filter_map(|part| {
                let part = part.trim_start_matches(['E', 'e']);
                let (count, unit) = part.split_at_checked(part.len().checked_sub(1)?)?;
                let unit = match unit {
                    "B" | "b" => 1e9,
                    "M" | "m" => 1e6,
                    _ => return None,
                };
                count
                    .parse::<f64>()
                    .ok()
                    .filter(|count| (0.1..5000.0).contains(count))
                    .map(|count| (count * unit) as u64)
            })
            .max()
            .unwrap_or(0);
        Some(said.max(named)).filter(|numbers| *numbers > 0)
    }

    /// The day it was published. Not when anything in it last changed: a word put right in
    /// its description would be offered as an update of many gigabytes.
    fn day(&self) -> Option<String> {
        self.created.as_ref().and_then(|when| when.get(..10)).map(str::to_string)
    }

    /// Was it published after this day, or may its files have been made anew since?
    fn is_after(&self, day: &str) -> bool {
        self.created.as_deref().is_some_and(|when| later(when, day))
    }

    fn may_be_after(&self, day: &str) -> bool {
        self.is_after(day) || self.changed.as_deref().is_some_and(|when| later(when, day))
    }

    /// The last day anything in it can have changed, as far as it says.
    fn last_change(&self) -> Option<&String> {
        self.changed.as_ref().max(self.created.as_ref())
    }

    /// Its licence, by the name people know. `None` where it does not say.
    fn licence(&self) -> Option<String> {
        let id = self.tags.iter().find_map(|tag| tag.strip_prefix("license:"))?;
        if id == "other" {
            let own = self.card.as_ref().and_then(|card| card.license_name.as_ref()).and_then(|name| name.as_str());
            return Some(own.map_or("its maker's own".to_string(), str::to_string));
        }
        Some(licence_name(id))
    }

    /// What its licence allows. Terms of its maker's own stay that whatever they are called:
    /// the name is anything the publisher typed, "mit" as well.
    fn allows(&self) -> Allows {
        let own = self.tags.iter().any(|tag| tag == "license:other"); // (not shown)
        match allows(self.licence().as_deref().unwrap_or_default()) {
            Allows::Anything if own => Allows::ItsOwn,
            allows => allows,
        }
    }

    /// The same in words, for the page.
    fn terms(&self) -> (Mark, String) {
        let licence = self.licence();
        let named = licence.as_deref().unwrap_or_default();
        match (self.allows(), &licence) {
            (_, None) => (
                Mark::Note,
                "It does not say under which licence it is given. Read its page before you use it for work."
                    .to_string(),
            ),
            (Allows::Anything, _) => (Mark::Good, format!("Its licence ({named}) allows any use, at work too.")),
            (Allows::NotForMoney, _) => {
                (Mark::Note, format!("Its licence ({named}) is for private use: not for anything that earns money."))
            }
            (Allows::ItsOwn, _) => (
                Mark::Note,
                format!("It comes with terms of its maker's own ({named}). Read them before you use it for work."),
            ),
        }
    }

    /// Where its terms can be read, where it says.
    fn terms_at(&self) -> Option<String> {
        let said = self.card.as_ref()?.license_link.as_ref()?.as_str()?;
        said.starts_with("https://").then(|| said.to_string())
    }
}

/// How large a model of so many numbers is once made smaller the usual way: a little over
/// four bits for each.
fn at_four_bits(numbers: u64) -> u64 {
    numbers / 100 * 62
}

/// How large the file is that a device with room for it is offered (see `memory::liked`): of
/// a small model the fuller one, a little over eight bits for each.
fn usual_size(numbers: u64) -> u64 {
    let full = numbers / 100 * 107;
    match full < memory::SMALL {
        true => full,
        false => at_four_bits(numbers),
    }
}

/// Who made a model, by the name people know where it is one of [`MAKERS`].
fn maker_of(id: &str) -> String {
    let owner = id.split('/').next().unwrap_or_default();
    MAKERS.iter().find(|(id, _)| *id == owner).map_or(owner, |(_, name)| name).to_string()
}

fn known_maker(name: &str) -> bool {
    MAKERS.iter().any(|(_, known)| *known == name)
}

/// A model's name as a person would say it: "Llama-3.2-1B-Instruct-GGUF" is "Llama 3.2 1B
/// Instruct", "gemma-3-1b-it-GGUF" is "Gemma 3 1B Instruct".
fn readable(name: &str) -> String {
    // How much smaller it was made is said of its files, not of the model: "-Q4_K_M".
    let made_smaller = |at: &usize| {
        let mut rest = name[at + 1..].chars();
        matches!(rest.next(), Some('Q' | 'q'))
            && rest.next().is_some_and(|c| c.is_ascii_digit())
            && rest.next() == Some('_')
    };
    let end = name.match_indices(['-', '_']).map(|(at, _)| at).filter(|at| *at > 0).find(made_smaller);
    let name = &name[..end.unwrap_or(name.len())];
    let words: Vec<&str> = name.split(['-', '_', ' ']).filter(|word| !word.is_empty()).collect();
    let mut said: Vec<String> = Vec::new();
    for word in words {
        let small = word.to_ascii_lowercase();
        let size = small.len() > 1
            && small.ends_with(['b', 'm'])
            && small[..small.len() - 1].chars().all(|c| c.is_ascii_digit() || c == '.');
        said.push(match small.as_str() {
            "gguf" | "i1" => continue,
            "it" => "Instruct".to_string(),
            "gpt" => "GPT".to_string(),
            _ if size => small.to_ascii_uppercase(),
            _ if said.is_empty() && word == small => {
                let mut letters = word.chars();
                letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
            }
            _ => word.to_string(),
        });
    }
    match said.is_empty() {
        true => name.to_string(),
        false => said.join(" "),
    }
}

/// The name of the model that a file's address is of, as a person would say it.
pub fn name_at(address: &str) -> Option<String> {
    let mut path = address.strip_prefix(SITE)?.trim_start_matches('/').split('/');
    path.nth(1).filter(|name| !name.is_empty()).map(readable)
}

/// A licence by the name people know, from Hugging Face's word for it.
fn licence_name(id: &str) -> String {
    const NAMES: [(&str, &str); 13] = [
        ("apache-2.0", "Apache-2.0"),
        ("mit", "MIT"),
        ("bsd-3-clause", "BSD-3-Clause"),
        ("bsd-2-clause", "BSD-2-Clause"),
        ("gpl-3.0", "GPL-3.0"),
        ("agpl-3.0", "AGPL-3.0"),
        ("llama2", "Llama 2 Community License"),
        ("llama3", "Llama 3 Community License"),
        ("llama3.1", "Llama 3.1 Community License"),
        ("llama3.2", "Llama 3.2 Community License"),
        ("llama3.3", "Llama 3.3 Community License"),
        ("llama4", "Llama 4 Community License"),
        ("gemma", "Gemma Terms of Use"),
    ]; // (not shown)
    match NAMES.iter().find(|(known, _)| *known == id) {
        Some((_, name)) => name.to_string(),
        None if id.starts_with("cc") => id.to_ascii_uppercase(),
        None => id.to_string(),
    }
}

/// What a licence lets a person do with a model, as far as its name says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allows {
    /// Any use, at work too: the licences open-source software has.
    Anything,
    /// Nothing that earns money.
    NotForMoney,
    /// Terms of its maker's own, to be read.
    ItsOwn,
}

fn allows(licence: &str) -> Allows {
    let small = licence.to_ascii_lowercase();
    if small.contains("-nc") || small.contains("noncommercial") || small.contains("non-commercial") {
        return Allows::NotForMoney;
    }
    // (By the whole name: "apache-2.0-modified" is somebody's own.)
    const OPEN: [&str; 22] = [
        "apache-2.0",
        "mit",
        "bsd",
        "bsd-2-clause",
        "bsd-3-clause",
        "bsd-3-clause-clear",
        "gpl",
        "gpl-2.0",
        "gpl-3.0",
        "agpl-3.0",
        "lgpl",
        "lgpl-2.1",
        "lgpl-3.0",
        "cc-by-2.0",
        "cc-by-3.0",
        "cc-by-4.0",
        "cc-by-sa-3.0",
        "cc-by-sa-4.0",
        "cc0-1.0",
        "unlicense",
        "isc",
        "mpl-2.0",
    ]; // (not shown)
    match OPEN.contains(&small.as_str()) {
        true => Allows::Anything,
        false => Allows::ItsOwn,
    }
}

/// The description itself, without the lines for machines at its head.
fn described(readme: &str) -> &str {
    let Some(rest) = readme.strip_prefix("---") else { return readme.trim() };
    match rest.split_once("\n---") {
        Some((_, text)) => text.trim_start_matches('-').trim(),
        None => readme.trim(),
    }
}

/// Is this file a model that can be run, and not a part that goes with one: what lets it
/// see pictures, what helps it along, what it was made with? Nor made for the older
/// programs that alone still read it ("Q4_0_4_4").
fn is_a_model(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.ends_with(".gguf")
        && !["mmproj", "mtp-", "imatrix", "-vocab", "q4_0_4_4", "q4_0_4_8", "q4_0_8_8"]
            .iter()
            .any(|part| name.contains(part)) // (not shown)
}

/// Is this time ("2026-11-26T09:22:37.000Z") on a later day than that one?
fn later(when: &str, day: &str) -> bool {
    when.get(..10).is_some_and(|when| when > day)
}

/// Which part of how many, for a model too large for one file:
/// "gpt-oss-120b-Q4_K_M-00001-of-00002.gguf".
pub(crate) fn part_of(name: &str) -> Option<(u32, u32)> {
    let (front, of) = name.strip_suffix(".gguf")?.rsplit_once("-of-")?;
    Some((front.rsplit('-').next()?.parse().ok()?, of.parse().ok()?))
}

impl Source for HuggingFace {
    fn kind(&self) -> SourceKind {
        SourceKind::HuggingFace
    }

    fn available_on(&self, platform: &Platform) -> bool {
        runner(platform).is_some()
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let typed = query.trim().to_lowercase();
        // What kind of thing it is, not the name of one.
        const KIND: [&str; 12] = [
            "ai",              // (not shown)
            "ai model",        // (not shown)
            "ai models",       // (not shown)
            "ai chat",         // (not shown)
            "chatbot",         // (not shown)
            "llm",             // (not shown)
            "llms",            // (not shown)
            "local ai",        // (not shown)
            "local llm",       // (not shown)
            "gguf",            // (not shown)
            "language model",  // (not shown)
            "language models", // (not shown)
        ];
        if KIND.contains(&typed.as_str()) {
            return self.well_known(limit);
        }
        let words: Vec<&str> =
            typed.split(|c: char| !c.is_alphanumeric() && c != '.').filter(|w| !w.is_empty()).collect();
        if typed.len() < 3 || words.is_empty() {
            return Ok(Vec::new());
        }
        let mut found = self.list(&format!("search={}", url_encode(&words.join(" "))), 60)?;
        // It answers with what holds the letters anywhere. A word typed is the start of one
        // in the name, or ("llama3") of several run together.
        let holds = |model: &Model| {
            let name = model.id.to_lowercase();
            let parts: Vec<&str> = name.split(|c: char| !c.is_alphanumeric() && c != '.').collect();
            let together: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
            let typed: String = words.concat().chars().filter(|c| c.is_alphanumeric()).collect();
            words.iter().all(|word| parts.iter().any(|part| part.starts_with(word))) || together.contains(&typed)
        };
        found.retain(|model| holds(model));
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let until = self.read_until();
        let runs = |model: &Model| self.fits(model) && !model.is_after(&until);
        let (mut fit, not): (Vec<Model>, Vec<Model>) = found.into_iter().partition(runs);
        // One too large or too new for this device is found where nothing else is: its page
        // says why.
        if fit.is_empty() {
            fit = not.into_iter().take(2).collect();
        }
        // Of those nobody is known to vouch for, only what many people fetch.
        fit.retain(|model| model.is_known() || model.downloads.unwrap_or(0) >= 10_000);
        let mut apps = self.sorted(fit, &until);
        apps.truncate(limit);
        Ok(apps)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::AiModel.label())
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "ai" // (not shown)
    }

    fn browse(&self, key: &str, _game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if !self.lists_kind(key) {
            return None;
        }
        let apps = self.well_known(limit).ok().filter(|apps| !apps.is_empty())?;
        Some(super::Browsed { order: "Most downloaded AI models that fit this device".to_string(), apps })
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        Ok(self.summary_of(&self.model(key)?))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let model = self.model(key)?;
        if !model.is_open() {
            return Ok(Vec::new());
        }
        let state = model.state()?.to_string();
        let until = self.read_until();
        let files = self.files(&model, &until)?;
        let flagged: Vec<&str> =
            model.looked_at.iter().flat_map(|looked| &looked.found).map(|found| found.path.as_str()).collect();
        let mut assets: Vec<Asset> = Vec::new();
        for file in files.iter().filter(|file| is_a_model(&file.path)) {
            // Nothing Hugging Face's own scanners warn of, and nothing it gives no checksum for.
            let Some(sum) = file.lfs.as_ref().map(|lfs| &lfs.oid).filter(|_| !flagged.contains(&file.path.as_str()))
            else {
                continue;
            };
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            // One in several files is one thing to install, of their size together.
            let size = match part_of(name) {
                Some((1, _)) => {
                    let front = file.path.rsplit_once("-00001-of-").map_or("", |(front, _)| front); // (not shown)
                    let its = |other: &&File| other.path.starts_with(front) && part_of(&other.path).is_some();
                    files.iter().filter(its).map(|other| other.size).sum()
                }
                Some(_) => continue,
                None => file.size,
            };
            assets.push(Asset {
                name: name.to_string(),
                size,
                url: match runner(&self.platform) {
                    // PocketPal AI fetches it itself, and is told which.
                    Some(Runner::PocketPal) => format!(
                        "{POCKETPAL}repo_id={}&filename={}&source=hf",
                        url_encode(&model.id),
                        url_encode(&file.path)
                    ), // (not shown)
                    _ => format!("{}/{}/resolve/{state}/{}", self.site, model.id, super::path_encode(&file.path)),
                },
                // (Nothing is checked here of what PocketPal AI fetches.)
                digest: (runner(&self.platform) != Some(Runner::PocketPal)).then(|| format!("sha256:{sum}")), // (not shown)
                info: Some(AssetInfo {
                    // (One that may have changed since, and does not say when, is taken to be new.)
                    format: match file.put.as_ref().map(|put| &put.date).or(model.last_change()) {
                        Some(when) if later(when, &until) => Format::NewerAiModel,
                        _ => Format::AiModel,
                    },
                    os: TargetOs::Unknown,
                    arch: TargetArch::Any,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            });
        }
        if assets.is_empty() {
            return Ok(Vec::new());
        }
        let day = model.day().unwrap_or_default();
        Ok(vec![Release {
            version: day.clone(),
            published: day,
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }

    /// The model's own description where somebody known made this copy of it: that of a copy
    /// is often only how it was made. (A stranger's is shown with their own words.)
    fn about(&self, key: &str) -> Result<Option<String>> {
        let model = self.model(key)?;
        let read = |id: &str| {
            let text = self.http.get(&format!("{}/{id}/raw/main/README.md", self.site)).ok()?;
            Some(described(&text).to_string()).filter(|text| !text.is_empty())
        };
        let base = model.base().filter(|base| model.is_known() && valid_key(SourceKind::HuggingFace, base));
        let base = base.and_then(read);
        Ok(base.or_else(|| read(&model.id)))
    }

    fn safety(&self, key: &str) -> Vec<Fact> {
        let Ok(model) = self.model(key) else { return Vec::new() };
        let (mark, text) = model.terms();
        let mut said = vec![crate::safety::fact(mark, &text)];
        said.push(crate::safety::fact(
            Mark::Note,
            "Its answers can be wrong, however sure they sound. Check what matters elsewhere.",
        ));
        if model.has_no_manners() {
            said.push(crate::safety::fact(
                Mark::Risk,
                "Somebody changed it to answer what its maker taught it to turn down.",
            ));
        }
        said
    }
}

#[cfg(test)]
mod tests;
