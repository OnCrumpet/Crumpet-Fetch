//! The Windows Package Manager's community repository, through the `winget` command
//! that ships with Windows 10 and 11.
//!
//! winget has no public search service to ask: its catalog is a signed database the
//! command downloads for itself. So the store asks the command, and reads the table
//! it prints. Installing is left to winget as well: the store shows the command.
//!
//! On a Linux system that can run Windows programs there is no such command, so the
//! catalog is read directly ([`super::winget_index`]) and the installer it names is
//! downloaded, checked against the catalog's checksum and set up to run through
//! Proton like any other Windows installer.
//!
//! What it prints is in the language of Windows, so the table is read by where its
//! columns stand and "nothing found" by the code winget ends with; only the fields of
//! `winget show` are known by their names, in each language winget has.
//! [Tried on Windows 11 with winget 1.30 in Korean, French, German, Japanese, Russian and
//! traditional Chinese; its other languages only from its own published translations.]

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use std::sync::Arc;

/// Runs `winget` with these arguments and returns what it printed.
pub type Run = Arc<dyn Fn(&[String]) -> Result<String> + Send + Sync>;

pub struct Winget {
    run: Run,
    /// Where there is no `winget` command: the catalog itself, read over the network.
    web: Option<Web>,
    /// Whether the command is here and new enough, asked once (see [`ready`]).
    ready: std::sync::OnceLock<bool>,
}

/// The oldest winget that does what Crumpet Market asks of it (`--accept-source-agreements`,
/// `--disable-interactivity`). Windows 10 comes with App Installer 1.0 from 2020.
/// [Taken from winget's release notes; not tried against each version.]
const OLDEST: (u32, u32) = (1, 6);

/// Is `winget --version`'s answer ("v1.9.25200") one new enough?
pub fn new_enough(said: &str) -> bool {
    let version = said.trim().trim_start_matches('v');
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) >= OLDEST,
        _ => false,
    }
}

/// What was found when winget was last looked for.
static READY: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Is a winget that is new enough on this computer? Asked once for the run, and again
/// after [`set_up`]. (Off Windows this is only asked of a device being played, a demo's
/// or a test's Windows, which is taken to have one.)
pub fn ready() -> bool {
    let mut known = READY.lock().unwrap_or_else(|broken| broken.into_inner());
    *known.get_or_insert_with(works)
}

fn works() -> bool {
    !cfg!(windows) || run_winget(&["--version".to_string()]).is_ok_and(|said| new_enough(&said))
}

/// Has Windows set up the winget it comes with, for this account. A new account has it
/// only once Windows gets round to it. [Microsoft's own words for it, read 2026-12-29:
/// <https://learn.microsoft.com/en-us/windows/package-manager/winget/>]
const REGISTER: &str = "Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe";

/// Puts in the newest winget with Microsoft's own module for it, for this account only,
/// so that nobody has to be an administrator. [From the same page and the module's help:
/// `Repair-WinGetPackageManager` "can also install the WinGet client if it is not already
/// installed"; `-Force` closes one that is running.]
const PUT_IN: &str = "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'; \
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
    Install-PackageProvider -Name NuGet -Force -Scope CurrentUser | Out-Null; \
    Install-Module -Name Microsoft.WinGet.Client -Force -Scope CurrentUser -Repository PSGallery | Out-Null; \
    Import-Module Microsoft.WinGet.Client; \
    Repair-WinGetPackageManager -Latest -Force";

/// Set up winget where it is missing or too old: the one Windows comes with, and where
/// that does not do it the newest from Microsoft. Takes a minute or more.
pub fn set_up() -> Result<()> {
    set_up_with(&mut works, &mut |script| {
        let mut command = std::process::Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
        command.stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_WINDOW);
        }
        let output = command.output().map_err(|e| format!("PowerShell could not be started: {e}"))?;
        match output.status.success() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        }
    })?;
    *READY.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(true);
    Ok(())
}

fn set_up_with(
    works: &mut dyn FnMut() -> bool,
    run: &mut dyn FnMut(&str) -> std::result::Result<(), String>,
) -> Result<()> {
    let mut said = String::new();
    for script in [REGISTER, PUT_IN] {
        if let Err(e) = run(script) {
            said = e;
        }
        if works() {
            return Ok(());
        }
    }
    let detail = match said.is_empty() {
        true => "It was put in, and it still does not answer.".to_string(),
        false => format!("Windows said: {}", said.lines().next().unwrap_or_default()),
    };
    Err(crate::told::Told::new("winget couldn't be set up.").detail(detail).into())
}

/// Where App Installer, which brings winget, is set up: its page in the Microsoft Store.
pub const APP_INSTALLER: &str = "ms-windows-store://pdp/?productid=9NBLGGH4NNS1"; // (not shown)

struct Web {
    http: Arc<dyn crate::http::Http>,
    /// Where the downloaded index is kept.
    dir: std::path::PathBuf,
    packages: Arc<std::sync::Mutex<Option<Arc<Vec<super::winget_index::Package>>>>>,
    /// A newer index is being fetched apart from any search.
    fetching: Arc<std::sync::atomic::AtomicBool>,
    /// When a newer one was last asked for, so that a server that does not answer is
    /// not asked again by every search.
    asked: Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    /// The person's language, for a program with an installer for each.
    language: Arc<std::sync::RwLock<String>>,
}

/// How long to wait after asking for a newer index before asking again.
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(30 * 60);

impl Web {
    fn packages(&self) -> Result<Arc<Vec<super::winget_index::Package>>> {
        let mut kept = self.packages.lock().unwrap();
        if let Some(packages) = kept.as_ref() {
            self.fetch_when_old();
            return Ok(packages.clone());
        }
        let packages = Arc::new(super::winget_index::load(self.http.as_ref(), &self.dir)?);
        *kept = Some(packages.clone());
        Ok(packages)
    }

    /// The index for a search, which never waits for it to be downloaded (four
    /// megabytes, slow on a slow line): the copy kept from before, however old,
    /// while a newer one is fetched apart; where there is none yet, nothing, and it
    /// is fetched for the next search.
    fn packages_for_search(&self) -> Option<Arc<Vec<super::winget_index::Package>>> {
        if let Some(packages) = self.packages.lock().unwrap().clone() {
            self.fetch_when_old();
            return Some(packages);
        }
        match super::winget_index::kept(&self.dir) {
            Some((packages, fresh)) => {
                if !fresh {
                    self.fetch_aside();
                }
                let packages = Arc::new(packages);
                *self.packages.lock().unwrap() = Some(packages.clone());
                Some(packages)
            }
            None => {
                self.fetch_aside();
                None
            }
        }
    }

    /// Crumpet may stay open for weeks: a day after the index in use was fetched, a newer
    /// one is, and takes its place once it is here.
    fn fetch_when_old(&self) {
        if !super::winget_index::is_fresh(&self.dir)
            && self.asked.lock().unwrap().is_none_or(|at| at.elapsed() > ASK_AGAIN)
        {
            self.fetch_aside();
        }
    }

    /// Fetch the index apart from whatever is waiting, once at a time; the next
    /// search uses it.
    fn fetch_aside(&self) {
        *self.asked.lock().unwrap() = Some(std::time::Instant::now());
        if self.fetching.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let (http, dir, packages, fetching) =
            (self.http.clone(), self.dir.clone(), self.packages.clone(), self.fetching.clone());
        std::thread::spawn(move || {
            if let Ok(found) = super::winget_index::load(http.as_ref(), &dir) {
                *packages.lock().unwrap() = Some(Arc::new(found));
            }
            fetching.store(false, std::sync::atomic::Ordering::SeqCst);
        });
    }

    fn package(&self, key: &str) -> Result<super::winget_index::Package> {
        self.packages()?
            .iter()
            .find(|package| package.id.eq_ignore_ascii_case(key))
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("winget has no package called “{key}”.")))
    }
}

/// How well a package answers what was searched for; lower is better, `None` not at all.
fn fits(package: &super::winget_index::Package, words: &str) -> Option<u8> {
    let (name, id, moniker) = (package.name.to_lowercase(), package.id.to_lowercase(), package.moniker.to_lowercase());
    Some(if name == words || moniker == words {
        0
    } else if name.starts_with(words) {
        1
    } else if name.split([' ', '-']).any(|word| word == words) || name.contains(words) {
        2
    } else if id.contains(&words.replace(' ', "")) || id.contains(&words.replace(' ', ".")) {
        // (With a dot for the space too: "Cloudflare WARP" is `Cloudflare.Warp`, which
        // winget calls "Cloudflare One Client".)
        3
    } else {
        return None;
    })
}

/// The file name at the end of an installer's address, when it has a usable one.
fn installer_name(url: &str, id: &str, version: &str, msi: bool) -> String {
    let last = url.split(['?', '#']).next().unwrap_or(url).rsplit('/').next().unwrap_or_default();
    let plain =
        !last.is_empty() && last.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    // Its ending says how it is run (an .msi by Windows' own installer).
    let ending = if msi { ".msi" } else { ".exe" };
    match plain && last.to_lowercase().ends_with(ending) {
        true => last.to_string(),
        false => format!("{id}-{version}-setup{ending}"), // (not shown)
    }
}

impl Default for Winget {
    fn default() -> Self {
        Winget::new()
    }
}

impl Winget {
    pub fn new() -> Winget {
        Winget { run: Arc::new(run_winget), web: None, ready: Default::default() }
    }

    /// With a stand-in for the command, for tests: taken to be new enough.
    pub fn with_runner(run: Run) -> Winget {
        Winget { run, web: None, ready: std::sync::OnceLock::from(true) }
    }

    /// Without the command: the catalog read over the network, its index kept in `dir`.
    /// For a Linux system that runs Windows programs through Proton.
    pub fn from_the_catalog(http: Arc<dyn crate::http::Http>, dir: std::path::PathBuf) -> Winget {
        let web = Web {
            http,
            dir,
            packages: Default::default(),
            fetching: Default::default(),
            asked: Default::default(),
            language: Default::default(),
        };
        Winget { run: Arc::new(run_winget), web: Some(web), ready: Default::default() }
    }

    /// With the person's language, as the catalog keeps it: which installer is used where
    /// a program has one for each.
    pub fn speaking(mut self, language: Arc<std::sync::RwLock<String>>) -> Winget {
        if let Some(web) = &mut self.web {
            web.language = language;
        }
        self
    }

    fn show(&self, key: &str) -> Result<Shown> {
        if !crate::model::valid_key(SourceKind::Winget, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a winget package id")));
        }
        let args = ["show", "--id", key, "--exact", "--source", "winget", "--accept-source-agreements"];
        let text = (self.run)(&args.map(String::from))?;
        // winget that could not reach its source says so, and then nothing of the
        // package: that is no internet, not a package it does not have. (Looked for only
        // then: "works with no internet" may be what the package says of itself.)
        match parse_show(&text, key) {
            Some(shown) => Ok(shown),
            None if offline(&text) => Err(Error::Network(crate::told::NO_INTERNET.to_string())),
            None => Err(Error::NotFound(format!("winget has no package called “{key}”."))),
        }
    }
}

/// Did winget fail to reach its source, by what it printed? ("Failed when searching
/// source", or Windows' 0x80072ee7, "The server name or address could not be
/// resolved": of the two only the number is there in every language.)
/// [The messages of winget 1.9 on Windows 11 as reported; not run offline here.]
pub fn offline(said: &str) -> bool {
    let said = said.to_lowercase();
    ["failed when searching source", "0x80072ee7", "0x80072efd", "could not be resolved", "no internet"] // (not shown)
        .iter()
        .any(|mark| said.contains(mark))
}

/// What winget prints, in English, where nothing matched.
const NOTHING_FOUND: &str = "No package found"; // (not shown)

/// The code winget ends with where nothing matched (its
/// APPINSTALLER_CLI_ERROR_NO_APPLICATIONS_FOUND), whatever language it says it in.
const NOTHING_FOUND_CODE: &str = "0x8a150014"; // (not shown)

/// What winget printed, with the code it ended with on a line after it where that says
/// something went otherwise: it prints in the language of Windows, and the code is the
/// same in all of them.
fn with_code(said: &str, code: Option<i32>) -> String {
    match code {
        // (Windows' codes are written as they are looked up, without a sign.)
        Some(code) if code != 0 => format!("{said}\n{:#010x}\n", code as u32),
        _ => said.to_string(),
    }
}

fn run_winget(args: &[String]) -> Result<String> {
    let mut command = std::process::Command::new("winget");
    command.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without this a console window flashes up behind the store.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|e| Error::NotFound(format!("winget could not be started: {e}")))?;
    Ok(with_code(&String::from_utf8_lossy(&output.stdout), output.status.code()))
}

/// A row of the table `winget search` prints.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: String,
    id: String,
    version: String,
}

/// A line as the places it takes on the screen, by which winget lines its table up: a
/// Chinese, Japanese or Korean letter takes two (the second is a `\0` here).
fn on_screen(line: &str) -> Vec<char> {
    let mut places = Vec::with_capacity(line.len());
    for c in line.chars() {
        // (What is drawn over the letter before it takes no place.)
        if matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}')
        {
            continue;
        }
        places.push(c);
        // Unicode's "wide" and "fullwidth" (UAX 11), in whole blocks.
        if matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{303e}' | '\u{3041}'..='\u{33ff}'
            | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{a4cf}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7a3}'
            | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}' | '\u{ff00}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}'
            | '\u{1f300}'..='\u{1f64f}' | '\u{1f900}'..='\u{1f9ff}' | '\u{20000}'..='\u{3fffd}')
        {
            places.push('\0');
        }
    }
    places
}

/// Read the table by where its headings stand:
///
/// ```text
/// Name              Id            Version  Match        Source
/// -------------------------------------------------------------
/// VLC media player  VideoLAN.VLC  3.0.21   Moniker: vlc winget
/// ```
///
/// Not by what they say, which is in the language of Windows ("Nom", "ID", "名前"): the
/// headings are the line above the dashes, and the columns always come in this order.
fn parse_search(text: &str) -> Vec<Row> {
    // A progress spinner is drawn with carriage returns; only what follows the last counts.
    let lines: Vec<&str> = text.lines().map(|line| line.rsplit('\r').next().unwrap_or(line)).collect();
    let dashes = |line: &str| line.trim().len() >= 10 && line.trim().chars().all(|c| c == '-');
    let Some(at) = lines.iter().position(|line| dashes(line)).filter(|at| *at > 0) else { return Vec::new() };
    // (Korean's heading of the ids is the only one of two words.)
    let heading = on_screen(&lines[at - 1].replace("장치 ID", "장치_ID"));
    let rows: Vec<Vec<char>> = lines[at + 1..]
        .iter()
        // (Under a list cut short: "<additional entries truncated due to result limit>".)
        .filter(|line| !line.trim().is_empty() && !dashes(line) && !line.starts_with('<'))
        .map(|line| on_screen(line))
        .collect();
    let mut columns = (0..heading.len()).filter(|&i| heading[i] != ' ' && (i == 0 || heading[i - 1] == ' '));
    let (Some(0), Some(id_at), Some(version_at)) = (columns.next(), columns.next(), columns.next()) else {
        return Vec::new();
    };
    // (What matched, or the source: there may be neither.)
    let version_end = columns.next();
    let cut = |chars: &[char], from: usize, to: Option<usize>| -> String {
        let to = to.unwrap_or(chars.len()).min(chars.len());
        if from >= to {
            return String::new();
        }
        chars[from..to].iter().filter(|c| **c != '\0').collect::<String>().trim().to_string()
    };
    rows.iter()
        .filter_map(|chars| {
            let row = Row {
                name: cut(chars, 0, Some(id_at)),
                id: cut(chars, id_at, Some(version_at)),
                version: cut(chars, version_at, version_end),
            };
            // An id cut short with "…" cannot be installed by; leave such rows out.
            (crate::model::valid_key(SourceKind::Winget, &row.id) && !row.name.is_empty()).then_some(row)
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Shown {
    name: String,
    version: String,
    publisher: String,
    description: String,
    homepage: String,
    license: String,
    license_url: String,
    /// Each of its agreements, as `winget show` lists them: what it is called and
    /// its address, or its text.
    agreements: Vec<(String, String)>,
    /// Every address among its own fields: its home page, its licence's, its makers'.
    addresses: Vec<String>,
}

/// The fields of `winget show` that are read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Publisher,
    Description,
    Homepage,
    License,
    LicenseUrl,
    Agreements,
}

/// What winget calls each field, in small letters: in English, and in the ten languages
/// it is translated into, German, Spanish, French, Italian, Japanese, Korean,
/// Portuguese, Russian and Chinese, simplified and traditional. (The version is not
/// among them: it is always the first.)
/// [Taken from winget-cli's `Localization/Resources` on 2026-12-26.]
const LABELS: &[(Field, &str)] = &[
    (Field::Publisher, "publisher|herausgeber|editor|editore|公開元|게시자|fornecedor|издатель|发布者|發行者"), // (not shown)
    (Field::Description, "description|beschreibung|descripción|descrizione|説明|설명|descrição|описание|描述"), // (not shown)
    (Field::Homepage, "homepage|startseite|página principal|page d’accueil|home page|ホーム ページ|홈페이지"), // (not shown)
    (Field::Homepage, "página inicial|домашняя страница|主页|首頁"), // (not shown)
    (Field::License, "license|lizenz|licencia|licence|licenza|ライセンス|라이선스|licença|лицензия|许可证|授權"), // (not shown)
    (Field::LicenseUrl, "license url|lizenz-url|dirección url de la licencia|url de la licence|url licenza"), // (not shown)
    (Field::LicenseUrl, "ライセンス url|라이선스 url|url da licença|url-адрес лицензии|许可证 url|授權 url"), // (not shown)
    (Field::Agreements, "agreements|vereinbarungen|acuerdos|contrats|contratti|契約|계약|acordos|соглашения|协议|合約"), // (not shown)
];

/// A line of `winget show` as what the field is called and what it says. Chinese has a
/// wide colon in places, French a space before it, and Korean's home page and the French
/// address of the publisher none at all.
fn labelled(line: &str) -> Option<(&str, &str)> {
    for label in ["홈페이지", "ID de l’Editeur"] {
        // (not shown)
        if let Some(value) = line.strip_prefix(label).filter(|rest| rest.starts_with(' ')) {
            return Some((label, value.trim()));
        }
    }
    line.split_once([':', '：']).map(|(label, value)| (label.trim(), value.trim()))
}

fn field(label: &str) -> Option<Field> {
    let label = label.to_lowercase();
    LABELS.iter().find(|(_, called)| called.split('|').any(|called| called == label)).map(|(field, _)| *field)
}

/// Read `winget show`: a `Found Name [Id]` line, then `Field: value` lines, the version
/// first. "Found" is one word in every language winget speaks.
fn parse_show(text: &str, key: &str) -> Option<Shown> {
    let mut shown = Shown::default();
    let mut found = false;
    let mut in_agreements = false;
    // The text of an agreement goes on in lines of its own, which may look like fields
    // ("LICENSE: You may …"): from the agreements on, nothing is the package's.
    let mut own = true;
    let mut in_description = false;
    for line in text.lines().map(|line| line.rsplit('\r').next().unwrap_or(line)) {
        if !found {
            let named = line.trim_end().strip_suffix(']').and_then(|line| line.rsplit_once('['));
            if let Some((before, _)) = named.filter(|(_, id)| id.trim().eq_ignore_ascii_case(key)) {
                shown.name = before.split_once(' ').map_or(before, |(_, name)| name).trim().to_string();
                found = true;
            }
            continue;
        }
        // "Agreements:", then one indented "Name: address" line for each.
        if in_agreements && line.starts_with(' ') {
            if let Some((label, value)) = line.trim().split_once(": ") {
                shown.agreements.push((label.trim().to_string(), value.trim().to_string()));
            }
            continue;
        }
        in_agreements = false;
        // A description of several lines stands indented under its label: its first
        // paragraph is taken.
        if in_description && line.starts_with(' ') && !line.trim().is_empty() {
            if !shown.description.is_empty() {
                shown.description.push(' ');
            }
            shown.description.push_str(line.trim());
            continue;
        }
        in_description = false;
        // Only top-level fields: the installer's details are indented.
        if line.starts_with(' ') {
            continue;
        }
        let Some((label, value)) = labelled(line) else { continue };
        let value = value.to_string();
        if own && value.starts_with("https://") {
            shown.addresses.push(value.clone());
        }
        let field = field(label);
        if shown.version.is_empty() && field.is_none() {
            shown.version = value;
            continue;
        }
        match field.filter(|_| own) {
            Some(Field::Publisher) => shown.publisher = value,
            Some(Field::Description) => {
                in_description = value.is_empty();
                shown.description = value;
            }
            Some(Field::Homepage) => shown.homepage = value,
            Some(Field::License) => shown.license = value,
            Some(Field::LicenseUrl) => shown.license_url = value,
            Some(Field::Agreements) => {
                in_agreements = value.is_empty();
                own = false;
            }
            None => {}
        }
    }
    found.then_some(shown)
}

/// What `winget show` names as the package's licence and agreements, as what
/// installing it accepts: each agreement with its address (or, given only as text,
/// where the licence is), then the licence.
fn agreements_shown(shown: &Shown, app: &AppSummary) -> Vec<crate::agreements::Agreement> {
    use crate::agreements::Agreement;
    let https = |url: &str| url.starts_with("https://").then(|| url.to_string());
    let licence = https(&shown.license_url);
    let mut found: Vec<Agreement> = shown
        .agreements
        .iter()
        .map(|(label, value)| Agreement {
            key: format!("app:{}:{label}", app.id),
            name: format!("{}: {label}", app.name),
            url: https(value).or_else(|| licence.clone()).or_else(|| https(&app.homepage)).unwrap_or_default(),
        })
        .collect();
    if let Some(licence) = licence {
        found.push(Agreement {
            key: format!("app:{}", app.id),
            name: format!("The licence of {}", app.name),
            url: licence,
        });
    }
    found
}

/// Packages whose own name is another program's, or not one a person would know them
/// by. [Seen among 501 well-known apps looked up on 2026-12-24.]
const CALLED: &[(&str, &str)] = &[
    // (not shown)
    ("Microsoft.Git", "Microsoft Git"), // (not shown) Microsoft's own variant, for very large projects.
    ("Threema.Threema", "Threema"),     // "threema-web"
    ("Threema.Threema.Work", "Threema Work"), // (not shown)
    ("Sonos.S1Controller", "Sonos S1 Controller"), // (not shown) For old speakers only.
    ("DominikReichl.KeePass.Classic", "KeePass Classic"), // (not shown)
    ("Kingsoft.WPSOffice.CN", "WPS Office (China)"), // (not shown)
];

/// What a package is called, not what its file is: some makers name the package
/// after the installer it fetches ("Battle.net Setup"), which is not what anyone
/// searches for or calls the app. Where the package's own id has the word too
/// (`JRSoftware.InnoSetup`), it is the app's name and stays.
fn app_name<'a>(id: &str, name: &'a str) -> &'a str {
    if let Some((_, called)) = CALLED.iter().find(|(known, _)| known.eq_ignore_ascii_case(id)) {
        return called;
    }
    let trimmed = name.trim();
    let package = id.rsplit('.').next().unwrap_or(id).to_lowercase();
    if package.contains("setup") || package.contains("installer") {
        return trimmed;
    }
    for tail in [" Setup", " Installer", " setup", " installer"] {
        if let Some(rest) = trimmed.strip_suffix(tail).map(str::trim_end).filter(|rest| rest.chars().count() >= 2) {
            return rest;
        }
    }
    trimmed
}

fn summary_of(id: &str, name: &str, version: &str) -> AppSummary {
    let mut app = AppSummary::new(AppId::new(SourceKind::Winget, id), app_name(id, name));
    // Publisher.Package: the first part is the nearest thing to an author a search gives.
    app.author = id.split('.').next().unwrap_or("").to_string();
    app.version = (!version.is_empty() && version != "Unknown").then(|| version.to_string());
    app.homepage = format!("https://winget.run/pkg/{}", id.replacen('.', "/", 1));
    app
}

/// winget has Firefox and Thunderbird once more in each of a hundred languages, and
/// the plain one can be set to any: another is meant only where its language was typed
/// ("firefox fr").
fn in_a_language_asked_for(id: &str, query: &str) -> bool {
    crate::merge::only_language(id)
        .is_none_or(|language| query.split_whitespace().any(|word| word.eq_ignore_ascii_case(language)))
}

impl Source for Winget {
    fn warm_up(&self) {
        if let Some(web) = &self.web {
            let _ = web.packages_for_search();
        }
    }

    fn kind(&self) -> SourceKind {
        SourceKind::Winget
    }

    fn available_on(&self, platform: &Platform) -> bool {
        match self.web {
            // Read from the catalog: only where its Windows programs can be run.
            Some(_) => platform.os == Os::Linux && platform.runs_windows(),
            // Not where winget is missing or too old to answer (Windows 10's own):
            // its packages are not offered, and Settings offers to set it up.
            None => platform.os == Os::Windows && *self.ready.get_or_init(ready),
        }
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        self.search_in_full(query, limit).map(|(hits, _)| hits)
    }

    fn search_in_full(&self, query: &str, limit: usize) -> Result<(Vec<AppSummary>, bool)> {
        if let Some(web) = &self.web {
            let words = query.trim().to_lowercase();
            if words.chars().count() < 2 {
                return Ok((Vec::new(), true));
            }
            // No index yet, no such source for now: nothing found, no error.
            let Some(packages) = web.packages_for_search() else { return Ok((Vec::new(), false)) };
            let mut hits: Vec<(u8, &super::winget_index::Package)> =
                packages.iter().filter_map(|package| fits(package, &words).map(|rank| (rank, package))).collect();
            hits.retain(|(_, package)| in_a_language_asked_for(&package.id, &words));
            hits.sort_by_key(|(rank, package)| (*rank, package.name.len(), package.id.len()));
            let hits = hits
                .into_iter()
                .take(limit.clamp(1, 20))
                .map(|(_, package)| summary_of(&package.id, &package.name, &package.version))
                .collect();
            return Ok((hits, true));
        }
        // One argument, never a command line; a leading dash would read as an option.
        let query = query.trim().trim_start_matches(['-', '/']).to_string();
        if query.chars().count() < 2 {
            return Ok((Vec::new(), true));
        }
        // (Room for Firefox in every language, which are then left out.)
        let count = (limit.clamp(1, 20) * 3).to_string();
        let args =
            ["search", query.as_str(), "--source", "winget", "--count", count.as_str(), "--accept-source-agreements"];
        // A Windows without winget simply has no such source: nothing found, no error.
        let Ok(text) = (self.run)(&args.map(String::from)) else { return Ok((Vec::new(), true)) };
        let mut rows = parse_search(&text);
        // Nothing by that name: "Cloudflare WARP" is `Cloudflare.Warp`, which winget
        // calls "Cloudflare One Client" and finds only by the whole of its id.
        let id = query.split_whitespace().collect::<Vec<_>>().join(".");
        if rows.is_empty() && id != query && crate::model::valid_key(SourceKind::Winget, &id) {
            let mut again = args.map(String::from);
            again[1] = id;
            rows = (self.run)(&again).map(|text| parse_search(&text)).unwrap_or_default();
        }
        // Neither a table nor word that there is nothing: it did not get to look.
        let nothing = text.contains(NOTHING_FOUND) || text.contains(NOTHING_FOUND_CODE);
        let heard = !rows.is_empty() || (nothing && !offline(&text));
        rows.retain(|row| in_a_language_asked_for(&row.id, &query));
        let hits = rows.into_iter().take(limit).map(|row| summary_of(&row.id, &row.name, &row.version)).collect();
        Ok((hits, heard))
    }

    fn addresses(&self, key: &str) -> Vec<String> {
        if let Some(web) = &self.web {
            let package = web.package(key).ok();
            let url = package.and_then(|package| super::winget_index::description_url(&package.id, &package.version));
            let text = url.and_then(|url| web.http.get(&url).ok()).unwrap_or_default();
            return super::winget_index::addresses_in(&text);
        }
        self.show(key).map(|shown| shown.addresses).unwrap_or_default()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        if let Some(web) = &self.web {
            let package = web.package(key)?;
            let mut app = summary_of(&package.id, &package.name, &package.version);
            // Its description is a file of its own; without it the name and version do.
            let text = super::winget_index::description_url(&package.id, &package.version)
                .and_then(|url| web.http.get(&url).ok())
                .unwrap_or_default();
            let said = (!text.is_empty()).then(|| super::winget_index::description_in(&text));
            if let Some((publisher, summary, homepage, license)) = said {
                if !publisher.is_empty() {
                    app.author = publisher;
                }
                app.summary = summary;
                app.license = (!license.is_empty()).then_some(license);
                if !homepage.is_empty() {
                    app.homepage = homepage;
                }
                app.agreements = super::winget_index::agreements_in(&text, &app);
                let tags = super::winget_index::tags_in(&text);
                crate::categories::map::file(&mut app, tags.iter().map(|tag| crate::categories::map::word(tag)));
            }
            return Ok(app);
        }
        let shown = self.show(key)?;
        let mut app = summary_of(key, &shown.name, &shown.version);
        if !shown.publisher.is_empty() {
            app.author = shown.publisher.clone();
        }
        app.summary = shown.description.clone();
        app.license = (!shown.license.is_empty()).then_some(shown.license.clone());
        if shown.homepage.starts_with("https://") {
            app.homepage = shown.homepage.clone();
        }
        app.agreements = agreements_shown(&shown, &app);
        Ok(app)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        match self.web {
            // Read from the catalog for Proton: whether there is an installer it can run
            // (an .exe for this processor, not an .msi, a zip or an arm64 build alone) is
            // known only from each package's manifest, so each hit is checked like any
            // other source's, and one with none is not offered.
            Some(_) => None,
            None => Some(Format::WingetPackage.label()),
        }
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        if let Some(web) = &self.web {
            use super::winget_index::{for_proton_in, installer_manifest_url, installers_in};
            let package = web.package(key)?;
            // No such file is a package without an installer; no answer is no answer, and
            // is not told as "nothing here works on this device".
            let listed = match installer_manifest_url(&package.id, &package.version).map(|url| web.http.get(&url)) {
                Some(Ok(text)) => installers_in(&text),
                None | Some(Err(Error::NotFound(_))) => Vec::new(),
                Some(Err(e)) => return Err(e),
            };
            let language = web.language.read().unwrap().clone();
            let asset = match for_proton_in(&listed, &language) {
                // An installer that runs under Proton: fetched and checked like any file.
                Some(installer) => Asset {
                    name: installer_name(&installer.url, &package.id, &package.version, installer.is_msi()),
                    size: 0,
                    url: installer.url.clone(),
                    digest: Some(format!("sha256:{}", installer.sha256)),
                    info: Some(AssetInfo {
                        format: if installer.is_msi() { Format::Msi } else { Format::Exe },
                        os: TargetOs::Known(Os::Windows),
                        arch: match installer.arch.as_str() {
                            "x64" => TargetArch::One(crate::platform::Arch::X86_64),
                            "x86" => TargetArch::One(crate::platform::Arch::X86),
                            _ => TargetArch::Unknown,
                        },
                        libc: None,
                        tv: false,
                        debug: false,
                        android: None,
                    }),
                    adds_source: None,
                    classic: false,
                },
                // Only in Windows' own app package format, or in none Proton runs:
                // shown as what it is, which this device cannot install.
                None => Asset {
                    name: key.to_string(),
                    size: 0,
                    url: format!("https://winget.run/pkg/{}", key.replacen('.', "/", 1)),
                    digest: None,
                    info: Some(AssetInfo {
                        format: match listed.iter().any(|i| matches!(i.kind.as_str(), "msix" | "appx")) {
                            true => Format::Msix,
                            false => Format::WingetPackage,
                        },
                        os: TargetOs::Known(Os::Windows),
                        arch: TargetArch::Unknown,
                        libc: None,
                        tv: false,
                        debug: false,
                        android: None,
                    }),
                    adds_source: None,
                    classic: false,
                },
            };
            return Ok(vec![Release {
                version: package.version,
                published: String::new(),
                prerelease: false,
                downloads: None,
                notes: String::new(),
                assets: vec![asset],
            }]);
        }
        let shown = self.show(key)?;
        Ok(vec![Release {
            version: if shown.version.is_empty() { "latest".to_string() } else { shown.version },
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: key.to_string(),
                size: 0,
                url: format!("https://winget.run/pkg/{}", key.replacen('.', "/", 1)),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::WingetPackage,
                    os: TargetOs::Known(Os::Windows),
                    // winget picks the installer for this machine.
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_winget_too_old_to_answer_is_not_used() {
        assert!(super::new_enough("v1.9.25200\n"));
        assert!(super::new_enough("v1.6.2771"));
        assert!(!super::new_enough("v1.0.11692"), "Windows 10's own, from 2020");
        assert!(!super::new_enough("'winget' is not recognized"));
    }

    #[test]
    fn winget_is_set_up_from_windows_own_and_only_then_fetched() {
        let tries = |works_after: usize| {
            let ran = std::cell::RefCell::new(Vec::new());
            let done = set_up_with(&mut || ran.borrow().len() >= works_after, &mut |script| {
                ran.borrow_mut().push(script.to_string());
                Err("no such package".to_string())
            });
            (done, ran.into_inner())
        };
        assert_eq!(tries(1).1, [REGISTER]);
        let (done, ran) = tries(2);
        assert!(done.is_ok() && ran == [REGISTER, PUT_IN]);
        let failed = tries(3).0.unwrap_err().told("winget");
        assert_eq!(failed.summary, "winget couldn't be set up.");
        assert!(failed.detail.contains("no such package"), "{failed:?}");
    }

    use super::*;

    const SEARCH: &str = "   -\r   \\\r                                                             \rName                                  Id                           Version   Match          Source\n--------------------------------------------------------------------------------------------------\nVLC media player                      VideoLAN.VLC                 3.0.21    Moniker: vlc   winget\nVLC media player nightly              VideoLAN.VLC.Nightly         4.0.0     Tag: vlc       winget\nA very long name that gets cut sho…   SomePublisher.AVeryLongIde…  1.0                      winget\nPart of the footer, not a row\n";

    const SHOW: &str = "Found VLC media player [VideoLAN.VLC]\nVersion: 3.0.21\nPublisher: VideoLAN\nPublisher Url: https://www.videolan.org/\nDescription: VLC is a free and open source cross-platform multimedia player.\nHomepage: https://www.videolan.org/vlc/\nLicense: GPL-2.0\nInstaller:\n  Installer Type: nullsoft\n  Installer Url: https://example.invalid/vlc.exe\n";

    #[test]
    fn a_package_named_after_its_installer_goes_by_the_apps_name() {
        assert_eq!(app_name("Blizzard.BattleNet", "Battle.net Setup"), "Battle.net");
        assert_eq!(app_name("Some.Foo", "Foo Installer"), "Foo");
        assert_eq!(app_name("JRSoftware.InnoSetup", "Inno Setup"), "Inno Setup", "an installer-maker keeps its name");
        assert_eq!(app_name("Some.Setup", "Setup"), "Setup");
        assert_eq!(app_name("Valve.Steam", "  Steam "), "Steam");
    }

    #[test]
    fn read_from_the_catalog_it_is_for_linux_that_runs_windows_programs_and_ranks_by_name() {
        use crate::source::winget_index::Package;
        let package = |id: &str, name: &str, moniker: &str| Package {
            id: id.into(),
            name: name.into(),
            moniker: moniker.into(),
            version: "1.0".into(),
        };
        let vlc = package("VideoLAN.VLC", "VLC media player", "vlc");
        assert_eq!(fits(&vlc, "vlc"), Some(0), "the word people type for it");
        assert_eq!(fits(&vlc, "vlc media"), Some(1));
        assert_eq!(fits(&vlc, "media"), Some(2));
        assert_eq!(fits(&vlc, "videolan"), Some(3));
        assert_eq!(fits(&vlc, "paint"), None);

        assert_eq!(
            installer_name("https://example.invalid/a/WinMerge-2.16-Setup.exe?x=1", "A.B", "1", false),
            "WinMerge-2.16-Setup.exe"
        );
        assert_eq!(
            installer_name("https://example.invalid/download?product=thing", "A.B", "1.2", false),
            "A.B-1.2-setup.exe"
        );
        assert_eq!(installer_name("https://example.invalid/a/setup%20x.exe", "A.B", "1.2", false), "A.B-1.2-setup.exe");
        assert_eq!(
            installer_name("https://c.1password.com/dist/1P/win8/1PasswordSetup-8.12.8.msi", "A.B", "1", true),
            "1PasswordSetup-8.12.8.msi"
        );
        assert_eq!(installer_name("https://example.invalid/a.exe", "A.B", "1.2", true), "A.B-1.2-setup.msi");

        struct NoWeb;
        impl crate::http::Http for NoWeb {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let dir = std::env::temp_dir().join(format!("bilby-winget-none-{}", std::process::id()));
        let winget = Winget::from_the_catalog(Arc::new(NoWeb), dir.clone());
        let mut linux = Platform::preset("linux-x64-arch").unwrap();
        assert!(!winget.available_on(&Platform::preset("windows-x64").unwrap()), "Windows asks its own winget");
        linux.linux.as_mut().unwrap().windows = false;
        assert!(!winget.available_on(&linux), "nothing to run them with");
        linux.linux.as_mut().unwrap().windows = true;
        assert!(winget.available_on(&linux));
        // Without the index there is simply nothing found.
        assert!(winget.search("vlc", 5).unwrap().is_empty());
        // Read for Proton, a hit is not taken for an installable .exe on its name: each
        // is checked for an installer Proton runs (see `for_proton`), as other sources' are.
        assert_eq!(winget.search_hits_are_final(), None);
        assert_eq!(Winget::new().search_hits_are_final(), Some(Format::WingetPackage.label()));
        assert!(Winget::new().available_on(&Platform::preset("windows-x64").unwrap()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn firefox_is_found_once_and_not_in_every_language() {
        let shown = |id: &str, typed: &str| in_a_language_asked_for(id, typed);
        assert!(shown("Mozilla.Firefox", "firefox") && shown("Mozilla.Firefox.ESR", "firefox"));
        assert!(!shown("Mozilla.Firefox.ach", "firefox") && !shown("Mozilla.Thunderbird.en-GB", "thunderbird"));
        assert!(shown("Mozilla.Firefox.fr", "firefox FR") && shown("Discord.Discord.ptb", "discord"));
    }

    #[test]
    fn the_search_table_is_read_by_where_its_headings_stand() {
        let rows = parse_search(SEARCH);
        assert_eq!(rows.len(), 2, "a row whose id was cut short is left out, and so is the footer: {rows:?}");
        assert_eq!(
            rows[0],
            Row { name: "VLC media player".into(), id: "VideoLAN.VLC".into(), version: "3.0.21".into() }
        );
        assert_eq!(rows[1].id, "VideoLAN.VLC.Nightly");
        // Narrower columns and no Match or Source column.
        let narrow = "Name   Id         Version\n-------------------------\nfd     sharkdp.fd 10.2.0\n";
        assert_eq!(
            parse_search(narrow),
            [Row { name: "fd".into(), id: "sharkdp.fd".into(), version: "10.2.0".into() }]
        );
        // A row whose name is wider or narrower than thought does not take the others along.
        let shifted = "Name     Id         Version\n----------------------------\n⚡ Fast  Maker.Tool 3.0.21\nGood App Some.Good  1.2.3\n";
        let good = Row { name: "Good App".into(), id: "Some.Good".into(), version: "1.2.3".into() };
        assert!(parse_search(shifted).contains(&good), "{:?}", parse_search(shifted));
        let alone =
            "Name    Id         Version Source\n---------------------------------\n🖥 Desk  Maker.Tool 3.0.21  winget\n";
        assert_eq!(parse_search(alone)[0].id, "Maker.Tool");
        assert!(parse_search("No package found matching input criteria.\n").is_empty());
        assert!(parse_search("").is_empty());
    }

    /// winget lines its table up by what is seen, where a Chinese letter is as wide as two.
    #[test]
    fn a_name_in_wide_letters_does_not_move_the_columns() {
        let table =
            "Name             Id               Version  Source\n--------------------------------------------------\n\
                     微信             Tencent.WeChat   4.0.1    winget\n\
                     Pokémon 日本語版 Some.Pokemon     1.2      winget\n\
                     카카오톡         Kakao.KakaoTalk  3.4      winget\n\
                     WeChat           Tencent.WeType   1.0      winget\n";
        let rows = parse_search(table);
        let read: Vec<(&str, &str, &str)> =
            rows.iter().map(|r| (r.name.as_str(), r.id.as_str(), r.version.as_str())).collect();
        assert_eq!(
            read,
            [
                ("微信", "Tencent.WeChat", "4.0.1"),
                ("Pokémon 日本語版", "Some.Pokemon", "1.2"),
                ("카카오톡", "Kakao.KakaoTalk", "3.4"),
                ("WeChat", "Tencent.WeType", "1.0"),
            ]
        );
    }

    /// The headings as winget has them in each language it speaks, lined up as it does.
    #[test]
    fn the_search_table_is_read_in_every_language_winget_speaks() {
        for [name, id, version, matched, source] in [
            ["Name", "ID", "Version", "Übereinstimmung", "Quelle"],
            ["Nombre", "Id", "Versión", "Coincidencia", "Origen"],
            ["Nom", "ID", "Version", "Correspondance", "Source"],
            ["Nome", "Id", "Versione", "Corrispondenza", "Origine"],
            ["名前", "ID", "バージョン", "一致", "ソース"],
            ["이름", "장치 ID", "버전", "일치", "원본"],
            ["Nome", "ID", "Versão", "Correspondência", "Origem"],
            ["Имя", "ИД", "Версия", "Совпадение", "Источник"],
            ["名称", "ID", "版本", "匹配", "源"],
            ["名稱", "識別碼", "版本", "相符", "來源"],
        ] {
            let rows = [
                [name, id, version, matched, source],
                ["Git", "Git.Git", "2.51", "Moniker: git", "winget"],
                ["微信 Git", "Some.Git", "1.0", "", "winget"],
            ];
            // Each column as wide as what is widest in it, and one space (its `TableOutput`).
            let wide = |column: usize| rows.iter().map(|row| on_screen(row[column]).len()).max().unwrap();
            let line = |row: &[&str; 5]| -> String {
                (0..5).map(|i| format!("{}{}", row[i], " ".repeat(wide(i) + 1 - on_screen(row[i]).len()))).collect()
            };
            let dashes = "-".repeat((0..5).map(|i| wide(i) + 1).sum());
            let table = format!(
                "   - \r   \\ \r{}\n{dashes}\n{}\n{}\n<zusätzliche Einträge abgeschnitten>\n",
                line(&rows[0]),
                line(&rows[1]),
                line(&rows[2])
            );
            let read = parse_search(&table);
            let read: Vec<[&str; 3]> = read.iter().map(|r| [&r.name, &r.id, &r.version].map(|s| s.as_str())).collect();
            assert_eq!(read, [["Git", "Git.Git", "2.51"], ["微信 Git", "Some.Git", "1.0"]], "{table}");
        }
    }

    /// `winget show` with the labels it has in each language, spaces and colons as there.
    #[test]
    fn a_package_is_described_in_every_language_winget_speaks() {
        // Found, version, publisher, description, home page, licence, its address, agreements.
        for labels in [
            "Found|Version:|Publisher:|Description:|Homepage:|License:|License Url:|Agreements:",
            "Gefunden|Version:|Herausgeber:|Beschreibung:|Startseite:|Lizenz:|Lizenz-URL:|Vereinbarungen:",
            "Encontrado|Versión:|Editor:|Descripción:|Página principal:|Licencia:|Dirección URL de la licencia:|Acuerdos:",
            "Trouvé|Version\u{a0}:|Publisher\u{a0}:|Description\u{a0}:|Page d’accueil :|Licence\u{a0}:|URL de la licence :|Contrats\u{a0}:",
            "Trovato|Versione:|Editore:|Descrizione:|Home page:|Licenza:|URL licenza:|Contratti:",
            "見つかりました|バージョン:|公開元:|説明:|ホーム ページ:|ライセンス:|ライセンス URL:|契約:",
            "찾음|버전:|게시자:|설명:|홈페이지|라이선스:|라이선스 URL:|계약:",
            "Encontrado|Versão:|Fornecedor:|Descrição:|Página inicial:|Licença:|URL da licença:|Acordos:",
            "Найдено|Версия:|Издатель:|Описание:|Домашняя страница:|Лицензия:|URL-адрес лицензии:|Соглашения:",
            "已找到|版本:|发布者:|描述:|主页:|许可证:|许可证 URL:|协议：",
            "找到|版本:|發行者:|描述：|首頁：|授權:|授權 URL:|合約：",
        ] {
            let l: Vec<&str> = labels.split('|').collect();
            let text = format!(
                "{} My Tool [Example.Tool]\n{} 1.0\n{} Example\n{} Does a thing: well.\n{} https://tool.example/\n{} MIT\n{} https://tool.example/licence\n{}\n  EULA: https://tool.example/eula\nInstaller:\n  Installer Type: exe\n",
                l[0], l[1], l[2], l[3], l[4], l[5], l[6], l[7]
            );
            let shown = parse_show(&text, "Example.Tool").unwrap_or_else(|| panic!("nothing read: {text}"));
            assert_eq!(
                shown,
                Shown {
                    name: "My Tool".into(),
                    version: "1.0".into(),
                    publisher: "Example".into(),
                    description: "Does a thing: well.".into(),
                    homepage: "https://tool.example/".into(),
                    license: "MIT".into(),
                    license_url: "https://tool.example/licence".into(),
                    agreements: vec![("EULA".into(), "https://tool.example/eula".into())],
                    addresses: vec!["https://tool.example/".into(), "https://tool.example/licence".into()],
                },
                "{text}"
            );
        }
    }

    #[test]
    fn an_agreements_own_text_is_not_taken_for_the_packages_licence() {
        let shown = parse_show(
            "Found Tool [Example.Tool]\nVersion: 1.0\nPublisher: Maker\nLicense: MIT\nAgreements:\n  Terms: Read this.\nEDITOR: John Doe\nLICENSE: You may not copy this.\nLicense URL: https://elsewhere.example/\nInstaller:\n",
            "Example.Tool",
        )
        .unwrap();
        assert_eq!((shown.publisher.as_str(), shown.license.as_str()), ("Maker", "MIT"));
        assert_eq!((shown.license_url.as_str(), shown.addresses.len()), ("", 0));
        // One without a label has no line of its own before its text.
        let unnamed = "Found Tool [Example.Tool]\nVersion: 1.0\nLicense: MIT\nAgreements:\nLICENSE: You may not copy.\nLICENSE URL: https://elsewhere.example/\n";
        let shown = parse_show(unnamed, "Example.Tool").unwrap();
        assert_eq!((shown.license.as_str(), shown.license_url.as_str()), ("MIT", ""));
        // French has the maker's address with no colon after its label.
        let french = "Trouvé Tool [Example.Tool]\nVersion : 1.0\nID de l’Editeur https://github.com/maker\n";
        assert_eq!(parse_show(french, "Example.Tool").unwrap().addresses, ["https://github.com/maker"]);
    }

    /// As winget 1.30 shows VLC on Windows 11.
    #[test]
    fn a_description_of_several_lines_is_read_to_the_end_of_its_first_paragraph() {
        let text = "Found VLC media player [VideoLAN.VLC]\nVersion: 3.0.24\nDescription:\n  VLC is a free and open source multimedia player\n  that plays most multimedia files.\n  \n  Simple, fast and powerful\nHomepage: https://www.videolan.org/vlc/\n";
        let shown = parse_show(text, "VideoLAN.VLC").unwrap();
        assert_eq!(
            shown.description,
            "VLC is a free and open source multimedia player that plays most multimedia files."
        );
        assert_eq!(shown.homepage, "https://www.videolan.org/vlc/");
    }

    #[test]
    fn a_package_that_needs_no_internet_is_not_taken_for_being_offline() {
        let said = "Found Notes [Some.Notes]\nVersion: 1.0\nDescription: Take notes with no internet connection.\n";
        let source = Winget::with_runner(Arc::new(move |_: &[String]| Ok(said.to_string())));
        assert_eq!(source.summary("Some.Notes").unwrap().name, "Notes");
        let source =
            Winget::with_runner(Arc::new(|_: &[String]| Ok("Failed when searching source: winget\n".to_string())));
        assert!(matches!(source.summary("Some.Notes"), Err(Error::Network(_))));
    }

    /// Read for Proton: no answer about a program is not "nothing here works", and a list
    /// a day old is fetched again while the store stays open.
    #[test]
    fn the_catalogs_silence_is_told_and_its_list_kept_up_to_date() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Silent(Arc<AtomicUsize>);
        impl crate::http::Http for Silent {
            fn get(&self, url: &str) -> Result<String> {
                match url.contains("Gone") {
                    true => Err(Error::NotFound(url.to_string())),
                    false => Err(Error::Network("No connection".to_string())),
                }
            }
            fn download(
                &self,
                _: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(Error::Network("No connection".to_string()))
            }
        }
        let asked = Arc::new(AtomicUsize::new(0));
        let dir = std::env::temp_dir().join(format!("crumpet-winget-old-{}", std::process::id()));
        let winget = Winget::from_the_catalog(Arc::new(Silent(asked.clone())), dir.clone());
        let package = |id: &str| super::super::winget_index::Package {
            id: id.into(),
            name: "Tool".into(),
            moniker: String::new(),
            version: "1.0".into(),
        };
        let web = winget.web.as_ref().unwrap();
        *web.packages.lock().unwrap() = Some(Arc::new(vec![package("Some.Tool"), package("Some.Gone")]));
        assert!(matches!(winget.releases("Some.Tool"), Err(Error::Network(_))));
        let gone = winget.releases("Some.Gone").unwrap();
        assert_eq!(gone[0].assets[0].info.as_ref().unwrap().format, Format::WingetPackage);
        // The list in memory has no fresh file behind it: a newer one is asked for, once.
        assert_eq!(winget.search("tool", 5).unwrap().len(), 2);
        for _ in 0..200 {
            if !web.fetching.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        winget.search("tool", 5).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_package_is_described_and_offered_as_a_winget_install() {
        let asked: Arc<std::sync::Mutex<Vec<Vec<String>>>> = Arc::default();
        let log = asked.clone();
        let source = Winget::with_runner(Arc::new(move |args: &[String]| {
            log.lock().unwrap().push(args.to_vec());
            Ok(if args[0] == "search" { SEARCH } else { SHOW }.to_string())
        }));
        let hits = source.search("-vlc", 5).unwrap();
        assert_eq!(hits[0].id, AppId::new(SourceKind::Winget, "VideoLAN.VLC"));
        assert_eq!((hits[0].name.as_str(), hits[0].version.as_deref()), ("VLC media player", Some("3.0.21")));
        assert_eq!(
            asked.lock().unwrap()[0][..2],
            ["search", "vlc"],
            "the query is one argument and never starts with a dash"
        );

        let app = source.summary("VideoLAN.VLC").unwrap();
        assert_eq!((app.author.as_str(), app.license.as_deref()), ("VideoLAN", Some("GPL-2.0")));
        assert_eq!(app.homepage, "https://www.videolan.org/vlc/");
        assert!(source.addresses("VideoLAN.VLC").contains(&app.homepage));
        assert!(app.agreements.is_empty(), "no licence address, no agreements: nothing named");
        // A package that names its licence and an agreement: both, with their addresses.
        let shown = parse_show(
            "Found Tool [Example.Tool]\nVersion: 1.0\nLicense: Proprietary\nLicense Url: https://tool.example/licence\nAgreements:\n  End User License Agreement (EULA): https://tool.example/eula\nInstaller:\n  Installer Type: exe\n",
            "Example.Tool",
        )
        .unwrap();
        // (Its own fields only, not an agreement's or its installer's.)
        assert_eq!(shown.addresses, ["https://tool.example/licence"]);
        let mut tool = AppSummary::new(AppId::new(SourceKind::Winget, "Example.Tool"), "Tool");
        tool.homepage = "https://tool.example/".into();
        let named: Vec<(String, String)> =
            agreements_shown(&shown, &tool).into_iter().map(|a| (a.name, a.url)).collect();
        assert_eq!(
            named,
            [
                ("Tool: End User License Agreement (EULA)".to_string(), "https://tool.example/eula".to_string()),
                ("The licence of Tool".to_string(), "https://tool.example/licence".to_string()),
            ]
        );
        let release = &source.releases("VideoLAN.VLC").unwrap()[0];
        assert_eq!(release.version, "3.0.21");
        assert_eq!(release.assets[0].info.as_ref().unwrap().format, Format::WingetPackage);

        assert!(
            matches!(source.summary("../x"), Err(Error::NotFound(_))),
            "ids are checked before they reach the command"
        );
        assert!(
            matches!(source.summary("Other.App"), Err(Error::NotFound(_))),
            "an answer about another package is not used"
        );
        assert!(source.available_on(&Platform::preset("windows-x64").unwrap()));
        assert!(!source.available_on(&Platform::preset("linux-x64-debian").unwrap()));
    }

    /// Offline, winget says it could not search its source: that is no internet,
    /// never "winget has no package called …".
    #[test]
    fn winget_that_could_not_reach_its_source_is_offline() {
        let source = Winget::with_runner(Arc::new(|_: &[String]| {
            Ok("Failed when searching source: winget\nAn unexpected error occurred while executing the command:\n0x80072ee7 : The server name or address could not be resolved\n".into())
        }));
        let error = source.summary("VideoLAN.VLC").unwrap_err();
        assert_eq!(error.to_string(), crate::told::NO_INTERNET);
        assert!(!offline(SHOW));
    }

    /// What it did not get to look for is not told as missing.
    #[test]
    fn winget_says_whether_it_had_its_say() {
        let heard = |said: &'static str| {
            let source = Winget::with_runner(Arc::new(move |_: &[String]| Ok(said.into())));
            source.search_in_full("ardour", 5).unwrap().1
        };
        assert!(heard("No package found matching input criteria.\n"));
        assert!(heard(
            "Name    Id             Version Source\n-----------------\nArdour  Someone.Ardour 1.0    winget\n"
        ));
        assert!(!heard("Failed when searching source: winget\n0x80072ee7 : no name\n\nNo package found matching\n"));
        // In another language it is the code it ended with that says there is nothing.
        const GERMAN: &str = "Es wurde kein Paket gefunden, das den Eingabekriterien entspricht.\n";
        let ended = |said: &str, code: u32| -> &'static str { with_code(said, Some(code as i32)).leak() };
        assert!(heard(ended(GERMAN, 0x8A15_0014)));
        assert!(!heard(ended("Fehler beim Durchsuchen der Quelle: winget\n", 0x8007_2EE7)));
        assert!(offline(ended("Fehler beim Durchsuchen der Quelle: winget\n", 0x8007_2EE7)));
        assert!(!heard(GERMAN));
        assert_eq!(with_code("Name\n", Some(0)), "Name\n");
        assert!(!heard(""));
    }

    #[test]
    fn a_windows_without_winget_finds_nothing_and_says_nothing() {
        let source = Winget::with_runner(Arc::new(|_: &[String]| Err(Error::NotFound("no winget".into()))));
        assert!(source.search("vlc", 5).unwrap().is_empty());
    }
}
