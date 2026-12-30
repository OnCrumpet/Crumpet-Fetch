//! F-Droid-format repositories: anyone's catalog of Android apps, published as a
//! signed list (`entry.jar` and `index-v2.json`) beside the files it names.
//!
//! F-Droid's own repository is one. IzzyOnDroid is another, and many makers run one
//! for their own apps (Bitwarden, Threema, Briar). They differ in who builds what is
//! in them, which each app's page says (see [`who_built`]); they are alike in what
//! the list gives for every file: its sha256, the certificate it is signed with,
//! and what it asks of the device (Android version, processors, features).
//!
//! * [`jar`]   – the signature on `entry.jar`, and the fingerprint it is held to
//! * [`index`] – the format, read as it streams by
//! * [`cache`] – one repository kept on the device, asked seldom
//! * [`known`] – the repositories built in
//! * [`link`]  – links that name a repository to add
//!
//! # For a client: the person's repositories
//!
//! A client keeps one [`Settings`] value (which built-in repositories the person
//! switched, and the ones they added) and hands it to
//! `Catalog::use_repositories`. [`listed`] gives the rows for its Settings page:
//! every repository by its own name, with who runs it in a line, and whether it is
//! on.
//!
//! # For a client: adding a repository by link
//!
//! 1. `AppId::from_user_input` does not know these links. Ask [`link::parse`] first
//!    with whatever was pasted or opened; `Some` means it names a repository.
//! 2. `Catalog::look_at_repository(text)` fetches and checks it and answers with an
//!    [`Offer`]: the repository's own name, address and fingerprint, how many apps
//!    it has, and [`Offer::warning`], one plain line to show before the person
//!    decides (with [`Offer::detail`] for "More info"). Nothing is added yet. A
//!    refusal comes back as an `Error` made with `told::Told`: `error.told(name)`
//!    gives its one short line, the detail apart, and what would put it right.
//! 3. If the person agrees: push [`Offer::accept`]'s value onto
//!    `Settings::added`, save, and call `Catalog::use_repositories` again. If they
//!    do not: `Catalog::forget_repository(&offer)` drops what was fetched to look.
//!
//! # For Android's side
//!
//! * `Platform::android` wants the device's features (see `platform::AndroidDevice`).
//! * [`signer_matches`] says whether a file would update the copy on the device,
//!   given the SHA-256 of that copy's signing certificate.
//!
//! [None of this was run on Android: it was built and run on Linux, where a
//! repository can be read and a file downloaded and checked, and nothing installed.]

pub mod cache;
pub mod index;
pub mod jar;
pub mod known;
pub mod link;

use crate::asset::{AndroidNeeds, AssetInfo, Format, TargetArch, TargetOs};
use crate::error::Error;
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use crate::safety::{About, Fact, Mark};
use crate::stores::{in_a_line, ABOUT, NAME};
use crate::told::{Action, Section, Told};
pub use cache::on_metered_connection;
use cache::{Repo, Row};
use index::{Package, RepoInfo, Version};
pub use known::{Built, Known};
use std::path::Path;
use std::sync::{Arc, RwLock};

/// A refused `entry.jar`, as it is told (see `crate::told`): one short line, with
/// the fingerprints and the rest under it. `name` is the repository's own name.
pub fn refused(name: &str, why: &jar::Refused) -> Told {
    let unchanged = "Nothing from it was read, and what Crumpet Market already had is unchanged.";
    match why {
        jar::Refused::WrongSigner { expected, found } => Told::new(format!("{name}'s key doesn't match."))
            .detail(format!(
                "Crumpet Market expected the key with fingerprint {expected}. What {name} sent is signed with \
                 {found}. Either the repository changed its key, or something between this device and it \
                 answered in its place. {unchanged}"
            ))
            .action(Action::Settings(Section::Sources)),
        jar::Refused::BadSignature(what) => Told::new(format!("{name}'s list of apps failed its signature check."))
            .detail(format!("In its entry.jar, {what}. {unchanged}"))
            .action(Action::TryAgain),
        jar::Refused::NotSigned(what) => Told::new(format!("{name} didn't send a signed list of apps."))
            .detail(format!("What came as its entry.jar could not be used: {what}. {unchanged}"))
            .action(Action::TryAgain),
        jar::Refused::CannotCheck(what) => Told::new(format!("{name} is signed in a way Crumpet Market can't check."))
            .detail(format!("In its entry.jar, {what}. {unchanged}")),
    }
}

/// A repository the person added: what a client keeps of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// The repository's own name, as it gave it when it was added.
    pub name: String,
    pub address: String,
    pub fingerprint: String,
    pub on: bool,
}

/// The person's choices, kept by the client.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    /// Built-in repositories the person switched on or off, by id. One not named
    /// here is as [`Known::on`] has it.
    pub switched: Vec<(String, bool)>,
    pub added: Vec<Added>,
}

/// One repository as a Settings page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// Its own name: "IzzyOnDroid", "Guardian Project". Never "F-Droid" for
    /// anything but F-Droid's.
    pub name: String,
    /// Who runs it and what it is, in a line.
    pub about: String,
    /// Who runs it, as the subject of a sentence.
    pub by: String,
    pub address: String,
    pub fingerprint: String,
    pub built: Built,
    pub on: bool,
    /// One of Crumpet's own list, not one the person added.
    pub built_in: bool,
}

/// The line under a repository the person added themselves.
pub const ADDED_ABOUT: &str = "A repository you added";

/// Every repository there is to list: the built-in ones, then the person's.
pub fn listed(settings: &Settings) -> Vec<Listed> {
    let mut all: Vec<Listed> = known::KNOWN
        .iter()
        .map(|known| Listed {
            id: known.id.to_string(),
            name: known.name.to_string(),
            about: known.about.to_string(),
            by: known.by.to_string(),
            address: known.address.to_string(),
            fingerprint: known.fingerprint.to_string(),
            built: known.built,
            on: settings.switched.iter().rev().find(|(id, _)| id == known.id).map_or(known.on, |(_, on)| *on),
            built_in: true,
        })
        .collect();
    for added in &settings.added {
        let Some(fingerprint) = jar::fingerprint(&added.fingerprint) else { continue };
        let address = added.address.trim_end_matches('/');
        // One that is built in, or added twice, is listed once.
        if known::at(address).is_some() || all.iter().any(|seen| seen.address.eq_ignore_ascii_case(address)) {
            continue;
        }
        let name = not_anothers(&added.name, address);
        all.push(Listed {
            id: id_beside(&all, address, &fingerprint),
            by: name.clone(),
            name,
            about: ADDED_ABOUT.to_string(),
            address: address.to_string(),
            fingerprint,
            built: Built::NotKnown,
            on: added.on,
            built_in: false,
        });
    }
    all
}

/// The id of an added repository beside those listed before it: a short one, or where
/// that is taken a longer one. (A repository and its archive are on one host and signed
/// with one key, and both would have the same short one.)
fn id_beside(before: &[Listed], address: &str, fingerprint: &str) -> String {
    let short = link::id_for(address, fingerprint);
    match before.iter().any(|seen| seen.id == short) {
        true => link::longer_id_for(address, fingerprint),
        false => short,
    }
}

/// The name an added repository gives itself, with where it is where that name is, or
/// has in it, one of Crumpet's own list: only F-Droid's is called "F-Droid".
fn not_anothers(name: &str, address: &str) -> String {
    let plain = |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let host = address.split_once("://").map_or(address, |(_, rest)| rest).split('/').next().unwrap_or("");
    let said = plain(name);
    let taken = std::iter::once(&known::FDROID)
        .chain(known::KNOWN)
        .any(|known| said.contains(&plain(known.name)) || said == plain(known.id));
    match taken && !name.ends_with(&format!("({host})")) {
        true => format!("{} ({host})", name.trim()),
        false => name.to_string(),
    }
}

/// A repository's name for itself and what it says it is, as they are shown to the person.
fn of_itself(info: &RepoInfo, language: &str) -> (String, String) {
    let text =
        |texts: &index::Texts, most| index::said(texts, language).map(|said| in_a_line(said, most)).unwrap_or_default();
    (text(&info.name, NAME), text(&info.description, ABOUT))
}

/// The person's repositories, each with what is kept of it.
pub struct Set {
    pub members: Vec<(Listed, Arc<Repo>)>,
}

impl Set {
    pub fn new(settings: &Settings, cache: &Path, http: Arc<dyn Http>, language: Arc<RwLock<String>>) -> Set {
        let members = listed(settings)
            .into_iter()
            .map(|listed| {
                let repo = Repo::new(
                    &listed.id,
                    &listed.name,
                    &listed.address,
                    &listed.fingerprint,
                    cache,
                    http.clone(),
                    language.clone(),
                );
                (listed, Arc::new(repo))
            })
            .collect();
        Set { members }
    }

    /// Those switched on.
    pub fn on(&self) -> impl Iterator<Item = &(Listed, Arc<Repo>)> {
        self.members.iter().filter(|(listed, _)| listed.on)
    }

    pub fn get(&self, id: &str) -> Option<&(Listed, Arc<Repo>)> {
        // (The long id of one that has the short one since another was removed: apps may
        // be on the device under it.)
        self.members.iter().find(|(listed, _)| listed.id == id).or_else(|| {
            self.members
                .iter()
                .find(|(listed, _)| !listed.built_in && link::longer_id_for(&listed.address, &listed.fingerprint) == id)
        })
    }

    /// The one at this address, if it is among them.
    fn at(&self, address: &str) -> Option<&(Listed, Arc<Repo>)> {
        self.members.iter().find(|(listed, _)| listed.address.eq_ignore_ascii_case(address.trim_end_matches('/')))
    }
}

/// What a client shows before a repository is added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    /// The repository's own name for itself.
    pub name: String,
    /// Its own description of itself, in the person's language where it has one.
    pub description: String,
    pub address: String,
    /// The key its list was signed with just now, as 64 hex digits.
    pub fingerprint: String,
    /// The link named that key. `false`: the link named none, and the key the
    /// repository showed is taken on trust if the person agrees.
    pub pinned_by_link: bool,
    pub apps: u64,
    /// It is one of Crumpet's built-in repositories: there is nothing to add, only
    /// to switch on.
    pub built_in: Option<&'static str>,
    /// The line to show before the person decides.
    pub warning: String,
    /// What "More info" opens.
    pub detail: String,
    /// See `stores::Offer::unchecked`.
    pub unchecked: bool,
}

/// What is said of any repository the person adds.
pub const ADDING_WARNING: &str = "Apps from this repository aren't checked by Crumpet Market.";

impl Offer {
    /// What the client keeps once the person has agreed.
    pub fn accept(&self) -> Added {
        Added {
            name: self.name.clone(),
            address: self.address.clone(),
            fingerprint: self.fingerprint.clone(),
            on: true,
        }
    }
}

/// Fetch and check the repository a link names, and say what adding it would add.
/// What is fetched is kept, so that agreeing costs nothing more; `forget` drops it.
/// `there`: the person's repositories as they are.
pub fn look_at(
    text: &str,
    there: Option<&Set>,
    cache: &Path,
    http: Arc<dyn Http>,
    language: Arc<RwLock<String>>,
) -> Result<Offer, Error> {
    let link = link::parse(text).ok_or_else(|| {
        Told::new("That isn't a link to a repository.").detail(
            "A repository's link looks like https://example.org/fdroid/repo?fingerprint=… or starts with \
             fdroidrepos://.",
        )
    })?;
    let host = link.address.split_once("://").map_or("", |(_, rest)| rest).split('/').next().unwrap_or("").to_string();
    let built_in = known::at(&link.address);
    // A built-in repository is held to the key Crumpet knows for it, whatever a
    // link says.
    let pinned = built_in.map(|known| known.fingerprint.to_string()).or(link.fingerprint.clone());
    if let (Some(known), Some(said)) = (built_in, &link.fingerprint) {
        if known.fingerprint != said {
            return Err(Told::new(format!("This link's key doesn't match {}'s.", known.name))
                .detail(format!(
                    "The link says {said}. Crumpet Market has {} for {}, from {}. Nothing was fetched.",
                    known.fingerprint, known.name, known.confirmed
                ))
                .into());
        }
    }
    let fingerprint = match pinned {
        Some(fingerprint) => fingerprint,
        // No key named: the one it shows now is shown to the person.
        None => {
            let url = format!("{}/entry.jar", link.address);
            let jar = http.get_if_changed(&url, None, None, jar::JAR_AT_MOST)?;
            let jar = jar.ok_or_else(|| Error::Network(format!("The list from {host} did not arrive. Try again.")))?;
            jar::verify(&jar.bytes, None).map_err(|why| refused(&host, &why))?.fingerprint
        }
    };
    let id = match (built_in, there.and_then(|set| set.at(&link.address))) {
        (Some(known), _) => known.id.to_string(),
        (None, Some((listed, _))) => listed.id.clone(),
        (None, None) => {
            let before: Vec<Listed> =
                there.iter().flat_map(|set| &set.members).map(|(listed, _)| listed.clone()).collect();
            id_beside(&before, &link.address, &fingerprint)
        }
    };
    let spoken = language.read().map(|l| l.clone()).unwrap_or_default();
    let repo = Repo::new(&id, &host, &link.address, &fingerprint, cache, http, language);
    repo.refresh(true)?;
    let info = repo.info();
    let (own, description) = of_itself(&info, &spoken);
    let name = match built_in {
        Some(known) => known.name.to_string(),
        None => {
            let own = Some(own).filter(|name| !name.is_empty()).unwrap_or(host);
            not_anothers(&own, &link.address)
        }
    };
    let pinned_by_link = link.fingerprint.is_some();
    // Each a whole text of its own: one sentence glued after another would stay in
    // English after a translated first.
    let detail = match !pinned_by_link && built_in.is_none() {
        false => format!(
            "Whoever runs {name} decides what is in it. Crumpet Market checks that each download is the file the \
             repository's signed list names, and nothing about the apps themselves. Its key's fingerprint is \
             {fingerprint}."
        ),
        true => format!(
            "Whoever runs {name} decides what is in it. Crumpet Market checks that each download is the file the \
             repository's signed list names, and nothing about the apps themselves. Its key's fingerprint is \
             {fingerprint}. The link named no key, so this is the one the repository showed just now. Compare it \
             with the one on the repository's own page before you add it."
        ),
    };
    Ok(Offer {
        id,
        description,
        address: link.address,
        fingerprint,
        pinned_by_link,
        apps: repo.state().apps,
        built_in: built_in.filter(|known| known.id != known::FDROID.id).map(|known| known.id),
        warning: ADDING_WARNING.to_string(),
        detail,
        unchecked: false,
        name,
    })
}

/// Drop what [`look_at`] fetched for an offer the person turned down. (Not of a
/// repository that is among theirs: they looked at one they have.)
pub fn forget(offer: &Offer, there: Option<&Set>, cache: &Path, http: Arc<dyn Http>) {
    if there.is_some_and(|set| set.at(&offer.address).is_some()) {
        return;
    }
    if offer.built_in.is_none() && known::at(&offer.address).is_none() {
        Repo::new(&offer.id, &offer.name, &offer.address, &offer.fingerprint, cache, http, Default::default()).forget();
    }
}

/// Whether a file is signed with the certificate the copy on the device has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerMatch {
    /// The same: Android will take it as an update.
    Same,
    /// Another: Android refuses to install it over the copy that is there.
    Different,
    /// The repository does not say what the file is signed with.
    NotKnown,
}

/// Hold a file's signer, as its repository's list gives it, against the SHA-256 of
/// the certificate the installed copy is signed with (hex, with or without colons).
/// [For Android's side to call with what `PackageManager` says of the installed
/// package (`GET_SIGNING_CERTIFICATES`). Never called on a device yet.]
pub fn signer_matches(installed_certificate_sha256: &str, file: &AndroidNeeds) -> SignerMatch {
    let Some(installed) = jar::fingerprint(installed_certificate_sha256) else { return SignerMatch::NotKnown };
    if file.signers.is_empty() {
        SignerMatch::NotKnown
    } else if file.signers.iter().any(|signer| signer.eq_ignore_ascii_case(&installed)) {
        SignerMatch::Same
    } else {
        SignerMatch::Different
    }
}

/// Android's name for a processor, as Crumpet's.
pub fn arch_of_abi(abi: &str) -> TargetArch {
    use crate::platform::Arch;
    match abi {
        "arm64-v8a" => TargetArch::One(Arch::Aarch64),
        "armeabi-v7a" | "armeabi" => TargetArch::One(Arch::Arm32),
        "x86_64" => TargetArch::One(Arch::X86_64),
        "x86" => TargetArch::One(Arch::X86),
        _ => TargetArch::Foreign(crate::asset::RARE_ON_ANDROID),
    }
}

/// A file's address: its place under the repository's.
fn address_of(repo: &Repo, name: &str) -> String {
    format!("{}{name}", repo.address)
}

fn picture(repo: &Repo, name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    (index::in_repository(name) && [".png", ".jpg", ".jpeg", ".webp"].iter().any(|end| lower.ends_with(end)))
        .then(|| address_of(repo, name))
}

fn https(link: &Option<String>) -> Option<String> {
    link.clone().filter(|link| link.starts_with("https://") && !link.contains(char::is_whitespace))
}

/// An app as a search or a row shows it, from the list of a repository's apps.
pub fn summary_of_row(repo: &Repo, id: AppId, row: &Row, origin: Option<&str>) -> AppSummary {
    let mut app = AppSummary::new(id, row.name.clone());
    app.summary = row.summary.clone();
    app.icon_url = row.icon.as_deref().and_then(|name| picture(repo, name));
    app.origin = origin.map(str::to_string);
    file_under(&mut app, &row.categories);
    app
}

/// Filed under Crumpet's kinds of app by the repository's categories. Most
/// repositories use F-Droid's names for them, or IzzyOnDroid's; one with names of its
/// own is not filed.
pub(crate) fn file_under(app: &mut AppSummary, categories: &[String]) {
    let mut names = crate::categories::map::fdroid_names();
    names.extend(crate::categories::map::IZZY);
    let filed: Vec<_> = categories
        .iter()
        .filter_map(|said| names.iter().find(|name| name.eq_ignore_ascii_case(said)))
        .map(|name| crate::categories::map::fdroid(name))
        .collect();
    crate::categories::map::file(app, filed);
}

/// The addresses an app's entry names: its website, its code, where faults are told.
pub fn addresses_of(package: &Package) -> Vec<String> {
    let metadata = &package.metadata;
    [&metadata.website, &metadata.source_code, &metadata.issues].into_iter().filter_map(https).collect()
}

/// The same with all that the app's own entry adds: who makes it, its licence and
/// pages, and the version it is at.
pub fn summary_of(repo: &Repo, id: AppId, row: &Row, package: &Package, origin: Option<&str>) -> AppSummary {
    let mut app = summary_of_row(repo, id, row, origin);
    let metadata = &package.metadata;
    app.author = metadata.author.clone().unwrap_or_default().trim().to_string();
    app.license = metadata.license.clone().filter(|licence| !licence.trim().is_empty());
    app.homepage = https(&metadata.website).or_else(|| https(&metadata.source_code)).unwrap_or_default();
    for (what, link) in [("source", &metadata.source_code), ("bugs", &metadata.issues)] {
        if let Some(link) = https(link) {
            app.links.push((what, link));
        }
    }
    if let Some(link) = metadata.donate.iter().find(|link| link.starts_with("https://")) {
        app.links.push(("donate", link.clone()));
    }
    let offered = package.offered();
    let newest = offered.iter().find(|version| !version.test_build()).or(offered.first());
    app.version = newest.map(|version| version.manifest.name.clone());
    // What counts against an app wherever it is listed, not only on its page.
    if let Some(version) = newest {
        if version.anti_features.contains_key("KnownVuln") {
            app.warning = Some("Has a known security problem".to_string());
        } else if version.anti_features.contains_key("NoSourceSince") {
            app.warning = Some("Its source code is no longer published".to_string());
        }
        // A repository's own word that an app is not for every eye: it names no age, so
        // it is not "for adults", but Family mode leaves it out. [F-Droid itself no longer
        // has this mark: neither its list of 2026-12-24 (fdroiddata's antiFeatures.yml)
        // nor its page on them. It is read for the other repositories, and has not been
        // seen in one's list yet.]
        app.restricted = version.anti_features.contains_key("NSFW"); // (not shown)
    }
    app
}

/// How many versions of an app are offered.
const VERSIONS: usize = 5;

/// An app's versions, newest first, each with a file for each of its builds: the
/// address, the size, the sha256 the download is held to, and what the file asks
/// of the device. A version built once for each processor (under version codes of
/// their own) is one release with a file each; a file with code for several
/// processors is listed once for each, so that the one for this device is found.
pub fn releases_of(repo: &Repo, package: &Package, language: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for version in package.offered() {
        let manifest = &version.manifest;
        let needs = needs_of(version);
        let builds: Vec<TargetArch> = match manifest.nativecode.as_slice() {
            [] => vec![TargetArch::Universal],
            abis => abis.iter().map(|abi| arch_of_abi(abi)).collect(),
        };
        let assets = builds.into_iter().map(|arch| Asset {
            name: version.file.name.trim_start_matches('/').to_string(),
            size: version.file.size,
            url: address_of(repo, &version.file.name),
            digest: Some(format!("sha256:{}", version.file.sha256)),
            info: Some(AssetInfo {
                format: Format::Apk,
                os: TargetOs::Known(Os::Android),
                arch,
                libc: None,
                tv: false,
                debug: false,
                android: Some(needs.clone()),
            }),
            adds_source: None,
            classic: false,
        });
        let count = releases.len();
        match releases.iter_mut().find(|release| release.version == manifest.name) {
            Some(release) => release.assets.extend(assets),
            None if count < VERSIONS => releases.push(Release {
                version: manifest.name.clone(),
                published: crate::model::date_from_unix((version.added / 1000) as i64),
                prerelease: version.test_build(),
                downloads: None,
                notes: index::said(&version.whats_new, language).cloned().unwrap_or_default(),
                assets: assets.collect(),
            }),
            None => {}
        }
    }
    releases
}

/// F-Droid's names for the kinds of app that do nothing outside a phone's own Android:
/// what stands in for its home screen or its keyboard, and what decorates it. (Other
/// repositories use the same names.)
const FOR_THE_PHONE_ITSELF: [&str; 4] = ["Launcher", "Icon Pack", "Keyboard & IME", "Wallpaper"]; // (not shown)

/// May this app be listed on `here`, a Linux that runs Android apps through Teacake: does it
/// do anything there, and has it a file that runs?
pub fn suits_linux(repo: &Repo, row: &Row, here: &Platform) -> bool {
    if row.categories.iter().any(|name| FOR_THE_PHONE_ITSELF.contains(&name.as_str())) {
        return false;
    }
    let Some(app) = repo.app(&row.id) else { return false };
    let releases = releases_of(repo, &app, "en"); // (not shown)
    let mut files = releases.iter().flat_map(|release| &release.assets).filter_map(|asset| asset.info.as_ref());
    // (Flatpak may be missing: that is said on the app's page, with the way to it.)
    files.any(|info| {
        let verdict = crate::compat::through_teacake(info, here);
        verdict.usable() || verdict.note.as_deref() == Some(crate::compat::NO_FLATPAK)
    })
}

/// What a version's file asks of the device, as its repository's list has it.
pub fn needs_of(version: &Version) -> AndroidNeeds {
    let manifest = &version.manifest;
    AndroidNeeds {
        min_sdk: manifest.sdk.as_ref().map_or(0, |sdk| sdk.min),
        target_sdk: manifest.sdk.as_ref().map(|sdk| sdk.target).filter(|target| *target > 0),
        max_sdk: manifest.max_sdk,
        features: manifest.features.iter().map(|feature| feature.name.clone()).filter(|n| !n.is_empty()).collect(),
        version_code: manifest.code,
        signers: manifest.signer.as_ref().map(|signer| signer.sha256.clone()).unwrap_or_default(),
    }
}

/// Who looked at an app in this repository, and who built the file: the first two
/// of the five things said of every source (see `safety`).
pub fn who_built(listed: &Listed) -> [Fact; 2] {
    let fact = |mark, about, text: String| Fact { mark, about, text, permissions: Vec::new() };
    let (name, by) = (&listed.name, &listed.by);
    match listed.built {
        Built::FromSource => [
            fact(Mark::Good, About::Review, format!("{by}'s volunteers read the source code of every app.")),
            fact(Mark::Good, About::Build, format!("{by} builds it from source code.")),
        ],
        Built::ByDeveloper => [
            fact(
                Mark::Note,
                About::Review,
                format!("{name} scans every file for malware and trackers. Nobody there reads the source code."),
            ),
            fact(
                Mark::Note,
                About::Build,
                format!("Its developer builds and signs it. {name} passes the file on unchanged."),
            ),
        ],
        Built::ByOperator => [
            fact(Mark::Note, About::Review, format!("{by} publishes its own apps here. Nobody else reviews them.")),
            fact(Mark::Note, About::Build, format!("{by} builds it.")),
        ],
        Built::NotKnown => [
            fact(
                Mark::Risk,
                About::Review,
                "You added this repository. Whoever runs it decides what is in it.".to_string(),
            ),
            fact(Mark::Note, About::Build, "The repository does not say who builds its files.".to_string()),
        ],
    }
}

/// The anti-features of the version that would be installed, each in plain words:
/// what F-Droid means by it, or the repository's own name for one of its own.
pub fn anti_features(package: &Package, info: &RepoInfo, language: &str) -> Vec<Fact> {
    let offered = package.offered();
    let Some(version) = offered.iter().find(|version| !version.test_build()).or(offered.first()) else {
        return Vec::new();
    };
    version
        .anti_features
        .keys()
        .filter_map(|id| {
            let known = crate::meta::antifeatures::MEANINGS.iter().find(|(known, _)| known == id);
            let meaning = match known {
                Some((_, meaning)) => meaning.to_string(),
                None => index::said(&info.anti_features.get(id)?.name, language)?.trim().to_string(),
            };
            if meaning.is_empty() {
                return None;
            }
            let mark = match id.as_str() {
                "KnownVuln" | "NoSourceSince" | "DisabledAlgorithm" => Mark::Risk,
                _ => Mark::Note,
            };
            let text = if meaning.ends_with('.') { meaning } else { format!("{meaning}.") };
            Some(Fact { mark, about: About::Other, text, permissions: Vec::new() })
        })
        .collect()
}

/// An app's own description as its repository gives it, which may use a little
/// HTML, as plain paragraphs.
pub fn description_of(package: &Package, language: &str) -> Option<String> {
    let said = index::said(&package.metadata.description, language)?;
    let text = said.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n").replace("</p>", "\n\n");
    let text = crate::source::flathub::strip_html(&text);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The app's screenshots, for a phone or for a TV.
pub fn pictures_of(repo: &Repo, package: &Package, language: &str, tv: bool) -> Vec<String> {
    let shots = &package.metadata.screenshots;
    let of = |by_language| index::said(by_language, language).cloned().unwrap_or_default();
    let (phone, for_tv) = (of(&shots.phone), of(&shots.tv));
    let files = if tv && !for_tv.is_empty() { for_tv } else { phone };
    files.iter().filter_map(|file| picture(repo, &file.name)).take(12).collect()
}

/// The key of an app in a named repository: `izzyondroid/org.example.app`.
pub fn key_in(repo: &str, package: &str) -> String {
    format!("{repo}/{package}")
}

/// The same as an id: `repo:izzyondroid/org.example.app`.
pub fn id_in(repo: &str, package: &str) -> AppId {
    AppId::new(SourceKind::Repo, key_in(repo, package))
}

#[cfg(test)]
mod tests;
