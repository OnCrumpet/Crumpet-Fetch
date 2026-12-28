//! App icons, fetched from the source and kept on disk.
//!
//! GitHub projects have no icon as such; the owner's avatar is what GitHub itself shows
//! next to a repository, and for organisations it is normally the project's logo. It is
//! served from `github.com/<owner>.png`, which is an ordinary web request and does not
//! count against the API allowance. AUR packages have no picture at all.
//!
//! Results are cached in both directions: a picture is stored under the owner's name,
//! and "this owner has none" is remembered too, so a missing icon is not asked for again
//! on every start.

use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, SourceKind};
use std::path::{Path, PathBuf};

/// Edge length asked of GitHub, in pixels: the most it gives. It never gives more than
/// the owner uploaded (an avatar uploaded at 200 comes back at 200), and Codeberg
/// ignores the size asked and sends what was uploaded. [Measured December 2026.]
const AVATAR_SIZE: u32 = 460;

/// Flathub's icons at an address made from the id alone come at 128 only; a larger one
/// is found through the address the source gives (see `larger`).
const FLATHUB_SIZE: u32 = 128;

/// What identifies an app's picture: the lower-cased owner. Apps of one owner share it.
pub fn icon_key(id: &AppId) -> Option<String> {
    match id.source {
        SourceKind::GitHub => id.key.split('/').next().filter(|o| !o.is_empty()).map(str::to_lowercase),
        SourceKind::Codeberg => {
            id.key.split('/').next().filter(|o| !o.is_empty()).map(|o| format!("codeberg-{}", o.to_lowercase()))
        }
        // The rest give each app its own picture, or none.
        SourceKind::Aur
        | SourceKind::Pacman
        | SourceKind::Apt
        | SourceKind::Dnf
        | SourceKind::Zypper
        | SourceKind::Apk
        | SourceKind::Web
        | SourceKind::Flathub
        | SourceKind::GitLab
        | SourceKind::Homebrew
        | SourceKind::Winget
        | SourceKind::Snap
        | SourceKind::OpenStore
        | SourceKind::FDroid
        | SourceKind::Torrent
        | SourceKind::Steam
        | SourceKind::MacAppStore
        | SourceKind::MicrosoftStore
        | SourceKind::Gog
        | SourceKind::Epic
        | SourceKind::Amazon
        | SourceKind::Launchers
        | SourceKind::XboxCloud
        | SourceKind::GooglePlay
        | SourceKind::Own
        | SourceKind::Repo
        | SourceKind::Retro
        | SourceKind::FlatpakStore
        | SourceKind::Recipe => None,
    }
}

/// What identifies a picture that belongs to one app (its own logo), as a file name.
pub fn app_key(id: &AppId) -> String {
    let safe: String =
        id.to_string().chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    // (Where a file of the person's own is may be longer than a file's name can be.)
    match safe.len() {
        0..=150 => format!("app-{safe}"),
        _ => format!("app-{}-{}", &safe[..40], {
            use sha2::Digest;
            crate::http::hex(&sha2::Sha256::digest(id.to_string()))
        }),
    }
}

pub fn icon_url(id: &AppId) -> Option<String> {
    let owner = id.key.split('/').next()?;
    if owner.is_empty() {
        return None;
    }
    match id.source {
        SourceKind::GitHub => Some(format!("https://github.com/{owner}.png?size={AVATAR_SIZE}")),
        SourceKind::Codeberg => Some(format!("https://codeberg.org/{owner}.png?size={AVATAR_SIZE}")),
        _ => None,
    }
}

/// Where an app's own logo is, when that follows from its name alone: nothing has to
/// be asked of the source first, so a list can show it before the app's page was ever
/// opened. Flathub publishes every app's icon at an address made from its id. Google
/// Play's have addresses of their own: those of well-known apps are kept with this
/// library, and for any other the address is its page's, which says where its picture is
/// (see `from_play`). Ask [`fetch_picture`] for what this gives, not the address itself.
pub fn own_logo_url(id: &AppId) -> Option<String> {
    match id.source {
        SourceKind::Flathub if crate::model::valid_key(SourceKind::Flathub, &id.key) => Some(format!(
            "https://dl.flathub.org/repo/appstream/x86_64/icons/{FLATHUB_SIZE}x{FLATHUB_SIZE}/{}.png",
            id.key
        )),
        SourceKind::GooglePlay if crate::model::valid_key(SourceKind::GooglePlay, &id.key) => {
            Some(crate::source::play::picture_of(&id.key))
        }
        _ => None,
    }
}

/// A project's own logo, for a project on GitHub: the picture its README leads with,
/// else one of the usual files. Read as ordinary files from the project, which does
/// not count against GitHub's hourly allowance. Kept under `key`; "it has none" is
/// remembered too.
pub fn fetch_project_logo(http: &dyn Http, dir: &Path, key: &str, id: &AppId) -> Result<Option<PathBuf>> {
    match cached(dir, key) {
        // Kept from where it was found: asked for there again, now and then.
        Some(Some(kept)) if from_note(dir, key).is_file() => {
            return Ok(Some(asked_again(http, dir, key, kept, "", 2 * 1024 * 1024)));
        }
        // Kept before where it was found was noted: looked for afresh once a week,
        // the one kept staying unless another is found.
        Some(Some(kept)) if fresh_note(&kept, RECHECK_AFTER) => return Ok(Some(kept)),
        Some(Some(kept)) => {
            let found = find_project_logo(http, dir, key, id).ok().flatten();
            let _ = std::fs::remove_file(dir.join(format!("{key}.none")));
            return Ok(found.or(Some(kept)));
        }
        Some(None) => return Ok(None),
        None => {}
    }
    find_project_logo(http, dir, key, id)
}

/// Under which name a project's wide picture (see `fetch_wide_picture`) is kept
/// beside its logo, kept as `key`. (No app's own name has a dot in it.)
pub fn wide_key(key: &str) -> String {
    format!("{key}.wide")
}

/// A GitHub project's wide picture: its own social preview, where its makers set one
/// (see `social_preview`), for where a picture is shown wide (a TV's tiles, its
/// preview of the app in focus, an app page's header), as a game's capsule is. Its
/// logo stays its icon wherever an icon is square. Kept as `wide_key(key)`, and
/// looked for again once a week: its makers may set one, change it or take it away.
/// Trouble asking leaves what is kept as it is.
pub fn fetch_wide_picture(http: &dyn Http, dir: &Path, key: &str, id: &AppId) -> Option<PathBuf> {
    if id.source != SourceKind::GitHub {
        return None;
    }
    let wide = wide_key(key);
    let none = dir.join(format!("{wide}.none"));
    let kept = cached(dir, &wide);
    let looked = match &kept {
        Some(Some(_)) => from_note(dir, &wide),
        _ => none.clone(),
    };
    if kept.is_some() && fresh_note(&looked, RECHECK_AFTER) {
        return kept.flatten();
    }
    let Ok(url) = social_preview(http, id.project()) else { return kept.flatten() };
    let noted = std::fs::read_to_string(from_note(dir, &wide)).unwrap_or_default();
    // Another picture than the one kept (or none now): the one kept goes.
    if url.as_deref() != noted.lines().next().filter(|from| !from.is_empty()) {
        for end in ["png", "jpg", "from", "none", "tried"] {
            let _ = std::fs::remove_file(dir.join(format!("{wide}.{end}")));
        }
    }
    match url {
        Some(url) => fetch_picture(http, dir, &wide, &url, 4 * 1024 * 1024).ok().flatten(),
        None => {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&none, b"");
            None
        }
    }
}

/// Where a project's logo is, looked for: the README's picture, else the usual files.
fn find_project_logo(http: &dyn Http, dir: &Path, key: &str, id: &AppId) -> Result<Option<PathBuf>> {
    if id.source != SourceKind::GitHub {
        return Ok(None);
    }
    let readme = match http.get(&format!("https://raw.githubusercontent.com/{}/HEAD/README.md", id.project())) {
        Ok(text) => text,
        Err(e) if says_missing(&e) => String::new(),
        // Offline, turned away or the like: not remembered, so it is tried again
        // another time.
        Err(e) => return Err(e),
    };
    let places =
        crate::screenshots::logo_from_readme(&readme, id).into_iter().chain(crate::screenshots::usual_logo_places(id));
    for (n, url) in places.enumerate() {
        // Each place is remembered separately, so a miss is not asked again.
        let place = format!("{key}-try{n}");
        if let Some(path) = fetch_picture(http, dir, &place, &url, 2 * 1024 * 1024)? {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_string();
            let kept = dir.join(format!("{key}.{ext}"));
            for other in ["png", "jpg"].iter().filter(|other| **other != ext) {
                let _ = std::fs::remove_file(dir.join(format!("{key}.{other}")));
            }
            std::fs::copy(&path, &kept)?;
            // Where it was found, so that is where it is asked for again.
            let noted = std::fs::read_to_string(from_note(dir, &place)).unwrap_or_default();
            let mut lines = noted.lines().skip(1);
            write_from(dir, key, &url, lines.next().filter(|t| !t.is_empty()), lines.next().filter(|t| !t.is_empty()));
            return Ok(Some(kept));
        }
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(format!("{key}.none")), b"")?;
    Ok(None)
}

/// A project's own social preview, where its makers set one: one of GitHub's stored
/// repository images, never the card GitHub draws for a project without one
/// (`opengraph.githubassets.com`, its name and counts on white). Asked of GitHub's
/// GraphQL interface with a sign-in (a few hundred bytes); without one, read from
/// the `og:image` of its page on github.com (some 340 KB, but outside the API's 60
/// an hour). Either way once a week at most (see `fetch_project_logo`).
/// [Both read on 2026-12-13: LocalSend's and Obsidian's are their own, Helix's is
/// GitHub's card.] `Err` where GitHub could not be asked (offline, turned away),
/// which says nothing about the picture.
pub fn social_preview(http: &dyn Http, key: &str) -> Result<Option<String>> {
    let own = |url: &str| {
        url.starts_with("https://repository-images.githubusercontent.com/")
            && !url.contains("..")
            && url.chars().all(|c| c.is_ascii_alphanumeric() || "/:.-_".contains(c))
    };
    let Some((owner, name)) = key.split_once('/') else { return Ok(None) };
    if http.github_signed_in() {
        let query = "query($owner:String!,$name:String!){repository(owner:$owner,name:$name){openGraphImageUrl usesCustomOpenGraphImage}}";
        let body = serde_json::json!({ "query": query, "variables": { "owner": owner, "name": name } }); // (not shown)
        let answer = http.post_json(&format!("{}/graphql", crate::http::github_api()), &body.to_string())?;
        let said: serde_json::Value = serde_json::from_str(&answer).unwrap_or_default();
        let repository = &said["data"]["repository"]; // (not shown)
        let url = repository["openGraphImageUrl"].as_str().unwrap_or_default(); // (not shown)
        let custom = repository["usesCustomOpenGraphImage"].as_bool() == Some(true); // (not shown)
        return Ok((custom && own(url)).then(|| url.to_string()));
    }
    let page = match http.get(&format!("https://github.com/{key}")) {
        Ok(page) => page,
        Err(e) if says_missing(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(at) = page.find(r#"<meta property="og:image" content=""#) else { return Ok(None) };
    let rest = &page[at + r#"<meta property="og:image" content=""#.len()..];
    let url = rest.find('"').map_or("", |end| &rest[..end]);
    Ok(own(url).then(|| url.to_string()))
}

/// The kind of image, from its first bytes. The URL's `.png` is not to be trusted:
/// avatars are frequently JPEGs.
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

/// Draws an SVG as a PNG, or gives nothing where it cannot.
pub type DrawSvg = fn(&[u8]) -> Option<Vec<u8>>;
static DRAW_SVG: std::sync::OnceLock<DrawSvg> = std::sync::OnceLock::new();

/// Have pictures published as SVG drawn by `draw`, for the whole program. Without it
/// they count as none: this library draws nothing itself. (Most of OpenStore's icons
/// are SVGs, and it has no others.)
pub fn draw_svg_with(draw: DrawSvg) {
    let _ = DRAW_SVG.set(draw);
}

/// The PNG of a file that turns out to be an SVG.
fn drawn(file: &Path) -> Option<Vec<u8>> {
    drawn_from(&std::fs::read(file).ok()?)
}

fn drawn_from(bytes: &[u8]) -> Option<Vec<u8>> {
    let draw = DRAW_SVG.get()?;
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_string();
    let svg = start.trim_start_matches('\u{feff}').trim_start().starts_with('<') && start.contains("<svg"); // (not shown)
    svg.then(|| draw(bytes)).flatten().filter(|png| sniff(png) == Some("png"))
}

/// How long "it has no picture" is believed. Sources add pictures and change where
/// they keep them, and versions up to 0.8.1 wrote that note for any refusal at all
/// (a busy server's, say): believed for good, one bad minute left a game blank on
/// that device for ever.
const NONE_FOR: u64 = 7 * 24 * 3600;

/// How long a kept picture that can change (a project's logo, an owner's avatar, a
/// Flathub icon) is shown before it is asked for again. Projects change their logos
/// (Crumpet Browser's skateboard became a crumpet): kept for ever, the old one stayed.
const RECHECK_AFTER: u64 = 7 * 24 * 3600;

/// Pictures that are changed in place at the same address, and whose servers say
/// whether they have changed (`ETag`, `Last-Modified`): GitHub's files and avatars,
/// Flathub's icons. (Files read from raw.githubusercontent.com do not count against
/// GitHub's hourly allowance.)
fn may_change(url: &str) -> bool {
    [
        "https://raw.githubusercontent.com/",
        "https://avatars.githubusercontent.com/",
        "https://github.com/",
        "https://dl.flathub.org/",
        "https://repository-images.githubusercontent.com/",
    ]
    .iter()
    .any(|start| url.starts_with(start))
        // (And a picture on the person's own network, which is theirs to change.)
        || crate::http::is_local(url)
}

/// Where a kept picture came from and which version of it is kept: its address,
/// `ETag` and `Last-Modified`, one to a line. Written again at each asking, so its
/// age says when it was last asked.
fn from_note(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.from"))
}

fn write_from(dir: &Path, key: &str, url: &str, etag: Option<&str>, modified: Option<&str>) {
    let said = format!("{url}\n{}\n{}\n", etag.unwrap_or_default(), modified.unwrap_or_default());
    let _ = std::fs::write(from_note(dir, key), said);
}

/// A kept picture asked for again, where it can change and was last asked more than
/// a week ago (or, kept before that was noted, was kept more than a week ago): only
/// if it changed, where the server can say. The one kept stays until a new one has
/// arrived whole, and is replaced only if it differs. Trouble asking leaves it as
/// it is, to be asked another time. Says where the picture now is.
fn asked_again(http: &dyn Http, dir: &Path, key: &str, kept: PathBuf, given: &str, max_bytes: u64) -> PathBuf {
    let note = from_note(dir, key);
    let noted = std::fs::read_to_string(&note).ok();
    let mut lines = noted.as_deref().unwrap_or_default().lines();
    let (from, etag, modified) = (lines.next(), lines.next(), lines.next());
    // Where it was found, if that was noted; else the address asked for.
    let url = from.filter(|from| !from.is_empty()).unwrap_or(given).to_string();
    if !may_change(&url) {
        return kept;
    }
    let due = match noted {
        Some(_) => !fresh_note(&note, RECHECK_AFTER),
        None => !fresh_note(&kept, RECHECK_AFTER),
    };
    if !due {
        return kept;
    }
    // Flathub keeps an app's larger icon in a folder named anew whenever the app's
    // details change: the address noted would go on giving the old one, or nothing.
    // Where it is now is asked first; where that is not answered, the noted one stands.
    let now = flathub_listed(given).and_then(|_| candidates(http, given).into_iter().find(|url| better_kind(url)));
    let url = now.unwrap_or(url);
    let same_url = from == Some(url.as_str());
    let some = |text: Option<&str>| text.filter(|t| same_url && !t.is_empty()).map(str::to_string);
    let (etag, modified) = (some(etag), some(modified));
    match http.get_if_changed(&url, etag.as_deref(), modified.as_deref(), max_bytes) {
        Ok(None) => {
            write_from(dir, key, &url, etag.as_deref(), modified.as_deref());
            kept
        }
        Ok(Some(changed)) => {
            let picture = match sniff(&changed.bytes) {
                Some(ext) => Some((ext, changed.bytes)),
                None => drawn_from(&changed.bytes).map(|png| ("png", png)),
            };
            let Some((ext, bytes)) = picture else {
                // Not a picture any more (an error page): the one kept stays.
                write_from(dir, key, &url, etag.as_deref(), modified.as_deref());
                return kept;
            };
            let (etag, modified) = (changed.etag.as_deref(), changed.modified.as_deref());
            if std::fs::read(&kept).is_ok_and(|old| old == bytes) {
                write_from(dir, key, &url, etag, modified);
                return kept;
            }
            let arriving = dir.join(format!("{key}.download"));
            let to = dir.join(format!("{key}.{ext}"));
            if std::fs::write(&arriving, &bytes).is_err() || std::fs::rename(&arriving, &to).is_err() {
                let _ = std::fs::remove_file(&arriving);
                return kept;
            }
            if to != kept {
                let _ = std::fs::remove_file(&kept);
            }
            write_from(dir, key, &url, etag, modified);
            to
        }
        Err(_) => kept,
    }
}

/// `Some(Some(path))`: cached picture. `Some(None)`: known to have none. `None`: never
/// asked, or told "none" too long ago to go by (a week: `NONE_FOR`).
pub fn cached(dir: &Path, key: &str) -> Option<Option<PathBuf>> {
    for ext in ["png", "jpg"] {
        let path = dir.join(format!("{key}.{ext}"));
        // (An empty one is what losing power while it was written leaves: asked again.)
        if std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() > 0) {
            return Some(Some(path));
        }
    }
    let none = dir.join(format!("{key}.none"));
    if !none.is_file() {
        return None;
    }
    if fresh_note(&none, NONE_FOR) {
        return Some(None);
    }
    let _ = std::fs::remove_file(none);
    None
}

/// Does this failure say the picture is not there (and will not be, asked again),
/// as against the server or the network having a bad moment? Only the first is
/// remembered as "has none".
fn says_missing(error: &Error) -> bool {
    match error {
        // Too large to be a picture: stopped by this code itself.
        Error::NotFound(_) | Error::Cancelled => true,
        // Turned away (403), told to wait (429, 408) or broken at their end (5xx):
        // none of that is about the picture.
        Error::Status { code, .. } => !matches!(code, 401 | 403 | 408 | 425 | 429 | 500..=599),
        _ => false,
    }
}

/// How good a picture of a Steam game an address is: its 616×353 capsule, its
/// 460×215 header, or the 231×87 strip a search gives. 0 for anything else, which
/// is never thought better or worse than what is kept.
fn steam_rank(url: &str) -> u8 {
    let Some(path) = url.strip_prefix("https://").and_then(|rest| rest.split_once('/')).map(|(_, path)| path) else {
        return 0;
    };
    if !path.starts_with("store_item_assets/steam/") {
        return 0;
    }
    let file = path.split('?').next().unwrap_or(path).rsplit('/').next().unwrap_or_default();
    if file.starts_with("capsule_616x353") {
        3
    } else if file.starts_with("header") {
        2
    } else {
        1
    }
}

/// Is this address GOG's wide picture of a game, at the 639×361 a tile shows?
fn gog_wide(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or_default();
    (host.ends_with(".gog-statics.com") || host == "images.gog.com") && url.ends_with(GOG_WIDE)
}

/// How the address of GOG's wide picture of a game ends.
const GOG_WIDE: &str = "_product_card_v2_mobile_slider_639.jpg"; // (not shown)

/// How wide a kept PNG or JPEG is.
fn width_of(path: &Path) -> Option<u32> {
    size_of(path).map(|(width, _)| width)
}

/// How wide and how high a kept PNG or JPEG is, read from its first few kilobytes.
fn size_of(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(256 * 1024).read_to_end(&mut head).ok()?;
    if head.starts_with(&[0x89, b'P', b'N', b'G']) {
        let number = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
        return Some((number(16)?, number(20)?));
    }
    // A JPEG: pieces, each with its length, until the one that says the size.
    let mut at = 2;
    while at + 9 < head.len() {
        if head[at] != 0xFF {
            return None;
        }
        let kind = head[at + 1];
        if matches!(kind, 0xC0..=0xCF) && !matches!(kind, 0xC4 | 0xC8 | 0xCC) {
            let number = |at: usize| u32::from(u16::from_be_bytes([head[at], head[at + 1]]));
            return Some((number(at + 7), number(at + 5)));
        }
        at += 2 + usize::from(u16::from_be_bytes([head[at + 2], head[at + 3]]));
    }
    None
}

/// A kept picture that the address now offered would better: a Steam game's, one
/// first met in a search was kept at 231×87, and stayed so however often a larger
/// one was offered since. How good the kept one is, is told from how wide it is.
/// Asked again no more than once a day.
fn worth_bettering(dir: &Path, key: &str, kept: &Path, url: &str) -> bool {
    // A Flathub icon kept at 128 across, where one of 256 can be had: drawn large (a
    // TV's preview of the app in focus) the small one was a blur.
    if flathub_listed(url).is_some() || url.starts_with("https://dl.flathub.org/media/") {
        return width_of(kept).is_some_and(|width| width < 200)
            && !fresh_note(&dir.join(format!("{key}.tried")), 24 * 3600);
    }
    // A GOG game kept as its upright cover or its small logo, from before its wide
    // picture was asked for: its tile was an icon beside the name for good, in a row of
    // wide ones.
    if gog_wide(url) || larger(url).is_some_and(|larger| gog_wide(&larger)) {
        return size_of(kept).is_some_and(|(width, height)| width < 600 || height >= width)
            && !fresh_note(&dir.join(format!("{key}.tried")), 24 * 3600);
    }
    let offered = larger(url).map_or(steam_rank(url), |larger| steam_rank(&larger).max(steam_rank(url)));
    if offered < 2 || fresh_note(&dir.join(format!("{key}.tried")), 24 * 3600) {
        return false;
    }
    let have = match width_of(kept) {
        Some(width) if width >= 600 => 3,
        Some(width) if width >= 400 => 2,
        Some(_) => 1,
        None => return false,
    };
    offered > have
}

/// Make sure the app's picture is on disk and say where; `Ok(None)` when it has none.
/// Network trouble is an `Err` and is not remembered, so it is tried again next time.
pub fn fetch(http: &dyn Http, dir: &Path, id: &AppId) -> Result<Option<PathBuf>> {
    let (Some(key), Some(url)) = (icon_key(id), icon_url(id)) else { return Ok(None) };
    fetch_picture(http, dir, &key, &url, 2 * 1024 * 1024)
}

/// A larger picture of the same thing, where a source's address can be changed to ask
/// for one. Tried first; where it is not there, the address given is used.
///
/// * Flathub lists most apps' icons at 128 and, beside them, at twice that
///   (`128x128@2`, 256 across) for screens that draw at twice the size.
/// * Steam's pictures of a game are 460×215 (the header) or 231×87 (what a search
///   gives). Its 616×353 capsule is at an address made from the game's number alone
///   for older games only: of the 25 newest popular games on 2026-12-11, two had one
///   there. The rest keep it in a folder named after the file, which only Steam can
///   say (`Source::art`; a list from Steam carries that address already).
/// * GOG's logo of a game, 200×120 as listed, is kept at 639×361 beside it.
///
/// [All measured against the live sources, December 2026.]
pub fn larger(url: &str) -> Option<String> {
    if let Some(rest) = url.strip_prefix("https://dl.flathub.org/media/") {
        return rest.contains("/icons/128x128/").then(|| {
            format!("https://dl.flathub.org/media/{}", rest.replacen("/icons/128x128/", "/icons/128x128@2/", 1))
        });
    }
    if let Some(large) = crate::source::epic::larger(url) {
        return Some(large);
    }
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    // GOG names a game's pictures after one number, with the size at the end: the
    // logo it lists with a game is 200×120, and the same picture is there at 639×361.
    if host.ends_with(".gog-statics.com") || host == "images.gog.com" {
        let name = path.strip_suffix("_glx_logo_2x.jpg").or_else(|| path.strip_suffix("_glx_logo.jpg"))?;
        let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
        return plain.then(|| format!("https://{host}/{name}{GOG_WIDE}"));
    }
    if !host.ends_with(".steamstatic.com") {
        return None;
    }
    let game = path.strip_prefix("store_item_assets/steam/apps/")?.split('/').next()?;
    let capsule = format!("https://{host}/store_item_assets/steam/apps/{game}/capsule_616x353.jpg");
    // (Already the capsule, at the address Steam itself gave for it: newer games
    // keep theirs under a folder of the file's own, and have none at the plain one.)
    (!game.is_empty() && game.chars().all(|c| c.is_ascii_digit()) && steam_rank(url) < 3).then_some(capsule)
}

/// The app a Flathub icon address made from its id alone is of (see `own_logo_url`).
fn flathub_listed(url: &str) -> Option<&str> {
    let id = url
        .strip_prefix("https://dl.flathub.org/repo/appstream/x86_64/icons/")?
        .split_once('/')?
        .1
        .strip_suffix(".png")?;
    crate::model::valid_key(SourceKind::Flathub, id).then_some(id)
}

/// The addresses to try for a picture, best first, the one given last. Flathub keeps
/// an app's icon at 256 across only in a folder named after the icon itself, which
/// the address made from the app's id cannot name: Flathub is asked where it is
/// (one small request, once, since the picture is then kept). \[Asked of the live
/// Flathub 2026-12-12: `icon` in `/api/v2/appstream/<id>` is that folder's 128 icon,
/// and `128x128@2` beside it is 256 across.\]
fn candidates(http: &dyn Http, url: &str) -> Vec<String> {
    let mut all = Vec::new();
    if let Some(id) = flathub_listed(url) {
        let said = http.get(&format!("https://flathub.org/api/v2/appstream/{id}")).ok();
        let icon = said
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|about| about["icon"].as_str().map(str::to_string)) // (not shown)
            .filter(|icon| icon.starts_with("https://dl.flathub.org/media/"));
        all.extend(icon.as_deref().and_then(larger));
    }
    all.extend(larger(url));
    all.push(url.to_string());
    all
}

/// Is this address one of a picture better than the plain one of its kind?
fn better_kind(url: &str) -> bool {
    steam_rank(url) >= 2
        || gog_wide(url)
        || (url.starts_with("https://dl.flathub.org/media/") && url.contains("/icons/128x128@2/"))
}

/// Fetch any PNG or JPEG into `dir` under `key`, giving up past `max_bytes`. A larger
/// picture of it is asked for first, where there is one (see `larger`).
///
/// "It has none" is remembered only where every address said the picture is not
/// there. A server that turned the request away, or was busy, says nothing about the
/// picture: that is an `Err`, like network trouble, and is asked again another time.
pub fn fetch_picture(http: &dyn Http, dir: &Path, key: &str, url: &str, max_bytes: u64) -> Result<Option<PathBuf>> {
    if crate::source::play::gives(url) {
        return from_play(http, dir, key, url, max_bytes);
    }
    let kept = match cached(dir, key) {
        Some(Some(kept)) if worth_bettering(dir, key, &kept, url) => Some(kept),
        // One that can change, asked for again now and then.
        Some(Some(kept)) => return Ok(Some(asked_again(http, dir, key, kept, url, max_bytes))),
        Some(known) => return Ok(known),
        None => None,
    };
    std::fs::create_dir_all(dir)?;
    if let Some(kept) = kept {
        // Only what is better than the one kept, and the one kept stays unless it
        // arrives. Under a name of its own first, so nothing is lost on the way.
        let _ = std::fs::write(dir.join(format!("{key}.tried")), b"");
        let better = format!("{key}-better");
        for url in candidates(http, url).into_iter().filter(|url| better_kind(url)) {
            if let Ok(Some(path)) = download_picture(http, dir, &better, &url, max_bytes) {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_string();
                let to = dir.join(format!("{key}.{ext}"));
                let _ = std::fs::remove_file(&kept);
                std::fs::rename(&path, &to)?;
                return Ok(Some(to));
            }
        }
        return Ok(Some(kept));
    }
    let mut trouble = None;
    for (n, url) in candidates(http, url).into_iter().enumerate() {
        match download_picture(http, dir, key, &url, max_bytes) {
            Ok(Some(path)) => {
                // The larger one was just asked for and did not come: not again today.
                if n > 0 || !better_kind(&url) && flathub_listed(&url).is_some() {
                    let _ = std::fs::write(dir.join(format!("{key}.tried")), b"");
                }
                return Ok(Some(path));
            }
            Ok(None) => {}
            Err(e) => trouble = trouble.or(Some(e)),
        }
    }
    if let Some(trouble) = trouble {
        return Err(trouble);
    }
    // No such picture, or something far too large to be one: remembered, for a while.
    std::fs::write(dir.join(format!("{key}.none")), b"")?;
    Ok(None)
}

/// The picture of an app on Google Play. Its address is one `own_logo_url` gave (the
/// picture's own, kept with this library, or that of the app's page), or one Google Play
/// has just said. Where a kept address no longer answers, or only the page is known, the
/// page is asked: it is 1.3 MB, some 215 KB as sent [measured December 2026], so it is
/// read only where it has to be.
///
/// An app that changes its picture gets another address for it, and the old one may go on
/// answering. So one kept from an older address gives way to one from a newer (see
/// `newer_on_play`), and stays until that has arrived.
fn from_play(http: &dyn Http, dir: &Path, key: &str, url: &str, max_bytes: u64) -> Result<Option<PathBuf>> {
    let none = dir.join(format!("{key}.none"));
    match cached(dir, key) {
        Some(Some(kept)) if !newer_on_play(dir, key, &kept, url) => return Ok(Some(kept)),
        Some(Some(kept)) => {
            let arriving = format!("{key}-better");
            let Ok(Some(path)) = download_picture(http, dir, &arriving, url, max_bytes) else {
                return Ok(Some(kept));
            };
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_string();
            let to = dir.join(format!("{key}.{ext}"));
            std::fs::rename(&path, &to)?;
            // One of the other format would be found before it, or after.
            if to != kept {
                let _ = std::fs::remove_file(&kept);
            }
            let _ = std::fs::remove_file(from_note(dir, &arriving));
            write_from(dir, key, url, None, None);
            return Ok(Some(to));
        }
        // That there was none by one address says nothing of another. (The page may be
        // missing where this device seems to be, and be there for the person's country.)
        Some(None) if std::fs::read_to_string(&none).is_ok_and(|asked| asked == url) => {
            return Ok(None);
        }
        _ => {}
    }
    std::fs::create_dir_all(dir)?;
    let mut found = None;
    if !crate::source::play::is_page(url) {
        found = download_picture(http, dir, key, url, max_bytes)?;
    }
    if let (None, Some(package)) = (&found, crate::source::play::pictured(url)) {
        let now = match crate::source::play::picture_on_page(http, &package) {
            Ok(now) => now.filter(|now| now != url),
            Err(e) if says_missing(&e) => None,
            // Offline, turned away, or a page that is not the app's: asked again another time.
            Err(e) => return Err(e),
        };
        if let Some(now) = now {
            found = download_picture(http, dir, key, &now, max_bytes)?;
        }
    }
    match found {
        Some(_) => drop(std::fs::remove_file(none)),
        None => std::fs::write(none, url)?,
    }
    Ok(found)
}

/// Is this a newer address of an app's picture than the one it was kept from? One that
/// Google Play has just said is, where it is another. One of this library's list is only
/// where it was found after the picture was fetched: else what Google Play said since
/// would give way to the older one again.
fn newer_on_play(dir: &Path, key: &str, kept: &Path, url: &str) -> bool {
    let note = from_note(dir, key);
    let from = std::fs::read_to_string(&note).unwrap_or_default();
    if crate::source::play::is_page(url) || from.lines().next() == Some(url) {
        return false;
    }
    let Some(package) = crate::source::play::pictured(url) else { return true };
    let fetched = std::fs::metadata(&note).or_else(|_| std::fs::metadata(kept)).and_then(|file| file.modified());
    let fetched = fetched.ok().and_then(|then| then.duration_since(std::time::UNIX_EPOCH).ok());
    fetched.is_some_and(|then| crate::source::play::listed_after(&package, then.as_secs()))
}

/// The picture at this address and no other, kept under `key` (a screenshot, a
/// video's still): none of an icon's swapping for a larger or better one.
/// `Ok(None)` where it cannot be shown, which is remembered for a while.
///
/// A picture kept from another address is replaced by the one at this address, and
/// stays until that has arrived. That there was none at another address says nothing
/// of this one.
pub fn fetch_exactly(http: &dyn Http, dir: &Path, key: &str, url: &str, max_bytes: u64) -> Result<Option<PathBuf>> {
    // (What follows a "?" is when it was last changed, or a size: the same picture.)
    let plain = |url: &str| url.split('?').next().unwrap_or_default().to_string();
    let first_line = |path: PathBuf| std::fs::read_to_string(path).ok()?.lines().next().map(plain);
    let none = dir.join(format!("{key}.none"));
    let kept = match cached(dir, key) {
        Some(Some(path)) => match first_line(from_note(dir, key)) {
            Some(from) if from != plain(url) => Some(path),
            _ => return Ok(Some(path)),
        },
        Some(None) if first_line(none.clone()) == Some(plain(url)) => return Ok(None),
        _ => None,
    };
    std::fs::create_dir_all(dir)?;
    match (download_picture(http, dir, key, url, max_bytes), kept) {
        (Ok(Some(path)), kept) => {
            // One of the other format would be found before it, or after.
            if let Some(old) = kept.filter(|old| *old != path) {
                let _ = std::fs::remove_file(old);
            }
            let _ = std::fs::remove_file(none);
            Ok(Some(path))
        }
        (_, Some(old)) => Ok(Some(old)),
        (Ok(None), None) => {
            std::fs::write(none, url)?;
            Ok(None)
        }
        (Err(e), None) => Err(e),
    }
}

/// One address's picture, kept under `key`: `Ok(None)` where it is missing, too large or
/// not a picture. Network trouble, and a server that would not say, is an `Err`.
fn download_picture(http: &dyn Http, dir: &Path, key: &str, url: &str, max_bytes: u64) -> Result<Option<PathBuf>> {
    let download = dir.join(format!("{key}.download"));
    // A Flatpak store's icons are often only in the catalog Flatpak keeps here (see
    // `source::flatpaks`): copied, as if they had been fetched.
    if let Some(file) = url.strip_prefix("file://") {
        // (Only from there: an address in a list has no business with other files here.)
        let kept_by_flatpak = Path::new(file).components().any(|part| part.as_os_str() == "appstream")
            && !Path::new(file).components().any(|part| part == std::path::Component::ParentDir);
        if !kept_by_flatpak {
            return Ok(None);
        }
        let small = std::fs::metadata(file).is_ok_and(|file| file.is_file() && file.len() < max_bytes);
        if !small || std::fs::copy(file, &download).is_err() {
            return Ok(None);
        }
        return keep_picture(dir, key, url, &download);
    }
    match http.download_for_cache(url, &download, &mut |done, _| done < max_bytes) {
        Ok(_) => {}
        Err(e) => {
            let _ = std::fs::remove_file(&download);
            return if says_missing(&e) { Ok(None) } else { Err(e) };
        }
    }
    keep_picture(dir, key, url, &download)
}

/// Keep what was fetched under `key`, if it is a picture that can be shown.
fn keep_picture(dir: &Path, key: &str, url: &str, download: &Path) -> Result<Option<PathBuf>> {
    let mut head = [0u8; 8];
    let read = std::fs::File::open(download).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    match sniff(&head[..read]) {
        Some(ext) => {
            let path = dir.join(format!("{key}.{ext}"));
            std::fs::rename(download, &path)?;
            // Where it came from, to be asked again there (see `asked_again`). [Its
            // ETag is not known from a plain download: the first asking again sends
            // none, and is answered with the whole picture once.]
            write_from(dir, key, url, None, None);
            Ok(Some(path))
        }
        None => {
            // An SVG, an error page or an unsupported format.
            let drawn = drawn(download);
            let Some(png) = drawn else {
                let _ = std::fs::remove_file(download);
                return Ok(None);
            };
            // Put in its place only once it is whole: one cut short would be shown for good.
            let path = dir.join(format!("{key}.png"));
            std::fs::write(download, png).and_then(|()| std::fs::rename(download, &path)).inspect_err(|_| {
                let _ = std::fs::remove_file(download);
            })?;
            write_from(dir, key, url, None, None);
            Ok(Some(path))
        }
    }
}

/// Pictures kept from before Crumpet Market asked for larger ones (GitHub's avatars at 128,
/// Flathub's icons at 128, Steam's at 231×87 or 460×215, Google Play's at 256, a
/// website's where its manifest was not looked for) are
/// dropped, once, so the larger ones are fetched in their place. A note in the folder
/// says it was done. "Has none" is kept: a larger address does not make one appear.
pub fn forget_small(dir: &Path) {
    let note = dir.join("larger-pictures");
    if note.is_file() {
        return;
    }
    // Where there is nothing yet, everything fetched from now on is the larger kind: the
    // note is left all the same, so none of it is dropped at the next start.
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".png").or_else(|| name.strip_suffix(".jpg")) else { continue };
        // A GitHub owner's picture is kept under the owner's name alone.
        let avatar = !stem.starts_with("app-") && !stem.starts_with("codeberg-");
        // A website's, from before its manifest was looked for where its page names none.
        let enlarged =
            ["app-flathub-", "app-steam-", "app-play-", "app-web-"].iter().any(|from| stem.starts_with(from));
        if avatar || enlarged {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&note, b""));
}

/// Pictures kept from before a site was given another address to ask for its picture
/// (see `Site::icon_from`) may be some other service's: they are dropped, once, so the
/// right one is fetched. A note beside them says which address they now come from.
pub fn forget_moved(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    for site in crate::source::web::sites() {
        let from = site.icon.as_ref().or(site.icon_from.as_ref());
        let (Some(from), Some(id)) = (from, AppId::parse(&format!("web:{}", site.host))) else { continue };
        let key = app_key(&id);
        let note = dir.join(format!("{key}.from"));
        if std::fs::read_to_string(&note).is_ok_and(|was| was == *from) {
            continue;
        }
        for name in [key.clone(), format!("{key}-large")] {
            for ext in ["png", "jpg", "none"] {
                let _ = std::fs::remove_file(dir.join(format!("{name}.{ext}")));
            }
        }
        let _ = std::fs::write(&note, from);
    }
}

/// A website's own picture, from the site itself: the icon its front page names (the
/// large one made for phones' home screens where there is one), else the usual
/// addresses for one. Nothing is asked of anyone but the site. Cached like the rest,
/// and "this site has none we can show" is remembered too.
pub fn fetch_site(http: &dyn Http, dir: &Path, key: &str, host: &str) -> Result<Option<PathBuf>> {
    match cached(dir, key) {
        // "It has none" is believed for a week, and only as this version writes it:
        // sites change, and earlier versions gave up on some that do have a picture.
        Some(None) if !site_has_none(&dir.join(format!("{key}.none"))) => {}
        Some(known) => return Ok(known),
        None => {}
    }
    // Not a device on the person's own network: asking it would say what Crumpet Market is
    // looking at to whatever answers there.
    if !crate::model::valid_key(SourceKind::Web, host) || crate::http::is_local(&format!("https://{host}/")) {
        return Ok(None);
    }
    // A site that turned Crumpet Market away is left alone for a day, not asked at every start.
    if fresh_note(&dir.join(format!("{key}.refused")), 24 * 3600) {
        return Ok(None);
    }
    std::fs::create_dir_all(dir)?;
    // A site that sends some visitors to another service's page is asked for its
    // picture at an address of its own that does not.
    let listed = crate::source::web::listed(host);
    let known = listed.and_then(|site| site.icon.clone());
    let host = listed.and_then(|site| site.icon_from.as_deref()).unwrap_or(host);
    let asked = format!("https://{host}/");
    // What the page itself says, best first; then where such pictures usually live.
    // A site often answers from another address (plex.tv from watch.plex.tv): what
    // the page names is relative to where it came from, not to what was asked for.
    let mut refused = None;
    let (mut candidates, base) = match http.get_landed(&asked) {
        Ok((html, landed)) => {
            let base = origin_of(&landed).unwrap_or_else(|| asked.clone());
            let mut icons = ranked_site_icons(&html, &base);
            // And what its manifest lists, for a site that can be installed: large
            // and square, so ahead of a page's small icons, after its home-screen ones.
            // Many sites have one without naming it on the page (Paramount+, whose
            // page names only a small favicon, lists a 512-pixel icon in its own
            // /manifest.json): where the page names none, the usual addresses.
            let manifests = match site_manifest(&html, &base) {
                Some(named) => vec![named],
                None => USUAL_MANIFESTS.iter().map(|name| format!("{base}{name}")).collect(),
            };
            let listed = manifests
                .iter()
                .map(|manifest| http.get(manifest).map(|json| manifest_icons(&json, &base)).unwrap_or_default())
                .find(|icons| !icons.is_empty());
            if let Some(listed) = listed {
                for (n, icon) in listed.into_iter().take(2).enumerate() {
                    if !icons.iter().any(|(_, seen)| *seen == icon) {
                        icons.push((5_000 - n as u32, icon));
                    }
                }
                icons.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
            }
            let icons: Vec<String> = icons.into_iter().map(|(_, url)| url).collect();
            (icons, base)
        }
        // Turned away rather than told there is nothing (a site's guard against
        // robots refuses some visitors some of the time): not an answer to remember.
        Err(e) => {
            if !matches!(e, Error::NotFound(_)) {
                refused = Some(e);
            }
            (Vec::new(), asked.clone())
        }
    };
    let named = candidates.len().min(6);
    candidates.truncate(named);
    // Where the store knows the address of a picture large enough to show, that first.
    if let Some(known) = known {
        candidates.insert(0, known);
    }
    for usual in ["apple-touch-icon.png", "apple-touch-icon-precomposed.png", "favicon.ico"] {
        for base in [&base, &asked] {
            let url = format!("{base}{usual}");
            if !candidates.contains(&url) {
                candidates.push(url);
            }
        }
    }
    let download = dir.join(format!("{key}.download"));
    let mut unreachable = refused;
    for url in candidates.iter().take(12) {
        match http.download_for_cache(url, &download, &mut |done, _| done < 2 * 1024 * 1024) {
            Ok(_) => {}
            // "Not allowed", "too many requests", "try later": the same as no answer.
            Err(e @ Error::Status { code: 401 | 403 | 429 | 500..=599, .. }) => {
                unreachable = Some(e);
                continue;
            }
            Err(Error::NotFound(_)) | Err(Error::Cancelled) | Err(Error::Status { .. }) => continue,
            Err(e) => {
                unreachable = Some(e);
                continue;
            }
        }
        let bytes = std::fs::read(&download).unwrap_or_default();
        let _ = std::fs::remove_file(&download);
        // A PNG or JPEG as it is; from the older icon format, the PNG inside it.
        let picture = match sniff(&bytes) {
            Some(ext) => Some((bytes, ext)),
            None => png_in_ico(&bytes).or_else(|| bitmap_in_ico(&bytes)).map(|png| (png, "png")),
        };
        if let Some((bytes, ext)) = picture {
            let path = dir.join(format!("{key}.{ext}"));
            std::fs::write(&path, bytes)?;
            return Ok(Some(path));
        }
    }
    let _ = std::fs::remove_file(&download);
    // Something could not be reached: ask again another time, since the picture may
    // be the one that did not answer. Everything answered, with nothing usable: remember.
    match unreachable {
        Some(e) => {
            let _ = std::fs::write(dir.join(format!("{key}.refused")), b"");
            Err(e)
        }
        _ => {
            std::fs::write(dir.join(format!("{key}.none")), SITE_NONE)?;
            Ok(None)
        }
    }
}

/// Where a site's manifest usually is, when its page does not say.
const USUAL_MANIFESTS: [&str; 3] = ["manifest.json", "site.webmanifest", "manifest.webmanifest"];

/// What "this site has no picture" is written as. Earlier versions wrote nothing.
const SITE_NONE: &[u8] = b"3";

/// Is this note that a site has no picture one to believe: written by this version,
/// within the last week?
fn site_has_none(note: &Path) -> bool {
    fresh_note(note, 7 * 24 * 3600) && std::fs::read(note).is_ok_and(|said| said == SITE_NONE)
}

/// Was this note written less than `seconds` ago?
fn fresh_note(note: &Path, seconds: u64) -> bool {
    std::fs::metadata(note)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|then| then.elapsed().ok())
        .is_some_and(|age| age < std::time::Duration::from_secs(seconds))
}

/// `https://host/` of an https address.
fn origin_of(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    (!host.is_empty()).then(|| format!("https://{host}/"))
}

/// How much of a page is looked through for its icons. Most name them in the first
/// few thousand bytes; some that are built as they are sent (Plex) only after a
/// megabyte of other things.
const PAGE_READ: usize = 4_000_000;

/// An address from a page, made whole against `base` (`https://host/`). Only https.
fn whole(href: &str, base: &str) -> Option<String> {
    if href.starts_with("https://") {
        Some(href.to_string())
    } else if let Some(rest) = href.strip_prefix("//") {
        Some(format!("https://{rest}"))
    } else if href.starts_with('/') {
        Some(format!("{}{}", base.trim_end_matches('/'), href))
    } else if href.contains("://") || href.starts_with("data:") {
        None
    } else {
        Some(format!("{base}{href}"))
    }
}

/// The value of one attribute of a tag, quoted or not.
fn attribute_of(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[at..];
    let value = match rest.chars().next()? {
        quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
        // Unquoted: up to the next space. A lone "/" closing the tag is not part of it.
        _ => rest.split(|c: char| c.is_whitespace()).next()?.trim_end_matches('/'),
    };
    Some(value.trim().replace("&amp;", "&"))
}

/// The web app manifest a page names, if it names one: where sites that can be
/// installed keep their large icons (Crunchyroll names no icon anywhere else).
pub fn site_manifest(html: &str, base: &str) -> Option<String> {
    let mut end = html.len().min(PAGE_READ);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    html[..end]
        .split('<')
        .filter(|tag| tag.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("link ")))
        .map(|tag| tag.split('>').next().unwrap_or(""))
        .find(|tag| {
            attribute_of(tag, "rel")
                .is_some_and(|rel| rel.to_ascii_lowercase().split_whitespace().any(|w| w == "manifest"))
        })
        .and_then(|tag| attribute_of(tag, "href"))
        .filter(|href| !href.is_empty())
        .and_then(|href| whole(&href, base))
}

/// The PNG icons a web app manifest lists, largest first; ones drawn to be cropped
/// to a shape ("maskable") after the plain ones.
pub fn manifest_icons(json: &str, base: &str) -> Vec<String> {
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let mut found: Vec<(bool, u32, String)> = Vec::new();
    for icon in manifest["icons"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(src) = icon["src"].as_str().filter(|s| !s.is_empty()) else { continue };
        let kind = icon["type"].as_str().unwrap_or("").to_ascii_lowercase();
        let path = src.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        if !(path.ends_with(".png") || kind == "image/png") {
            continue;
        }
        let size: u32 = icon["sizes"]
            .as_str()
            .and_then(|sizes| sizes.split_whitespace().filter_map(|s| s.split(['x', 'X']).next()?.parse().ok()).max())
            .unwrap_or(0);
        let maskable = icon["purpose"]
            .as_str()
            .is_some_and(|p| !p.split_whitespace().any(|w| w == "any") && p.contains("maskable"));
        if let Some(url) = whole(src, base) {
            if !found.iter().any(|(_, _, seen)| *seen == url) {
                found.push((maskable, size, url));
            }
        }
    }
    found.sort_by_key(|(maskable, size, _)| (*maskable, std::cmp::Reverse(*size)));
    found.into_iter().map(|(_, _, url)| url).collect()
}

/// The icons a page names in its `<link>` tags, best first: the ones made for home
/// screens (large, square, opaque), then other PNG icons, larger before smaller.
/// Addresses are made whole against `base`; only https ones are kept.
pub fn site_icons(html: &str, base: &str) -> Vec<String> {
    ranked_site_icons(html, base).into_iter().map(|(_, url)| url).collect()
}

/// The same, each with what it was ranked by (higher is better).
fn ranked_site_icons(html: &str, base: &str) -> Vec<(u32, String)> {
    // Cut at a character, not in the middle of one: pages are in every language.
    let mut end = html.len().min(PAGE_READ);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    let head = &html[..end];
    let mut found: Vec<(u32, String)> = Vec::new();
    let is_link = |tag: &&str| tag.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("link "));
    for tag in head.split('<').filter(is_link) {
        let tag = tag.split('>').next().unwrap_or("");
        let attribute = |name: &str| attribute_of(tag, name);
        let rel = attribute("rel").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = attribute("href").filter(|h| !h.is_empty()) else { continue };
        let touch = rel.contains("apple-touch-icon");
        if !touch && !rel.split_whitespace().any(|word| word == "icon") {
            continue;
        }
        let kind = attribute("type").unwrap_or_default().to_ascii_lowercase();
        let path = href.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        let png = path.ends_with(".png") || kind == "image/png";
        let ico = path.ends_with(".ico") || kind.contains("icon");
        let unshowable = [".webp", ".svg", ".avif", ".gif"].iter().any(|ext| path.ends_with(ext));
        if unshowable || (!touch && !png && !ico) {
            // SVG, WebP and the like: not something this can show.
            continue;
        }
        let size: u32 = attribute("sizes").and_then(|s| s.split(['x', 'X']).next()?.parse().ok()).unwrap_or(if touch {
            180
        } else {
            32
        });
        let Some(url) = whole(&href, base) else { continue };
        // Home-screen icons first, then by size; the older format last.
        let rank = if touch {
            10_000
        } else if ico {
            0
        } else {
            1_000
        } + size.min(999);
        if !found.iter().any(|(_, seen)| *seen == url) {
            found.push((rank, url));
        }
    }
    found.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    found
}

/// The largest PNG picture inside a `.ico` file, when it holds one. Modern icon files
/// do; the older ones hold bitmaps, which are left alone.
pub fn png_in_ico(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 6 || bytes[..4] != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut best: Option<&[u8]> = None;
    for entry in 0..count.min(64) {
        let at = 6 + entry * 16;
        let field = |offset: usize| -> Option<usize> {
            let b = bytes.get(at + offset..at + offset + 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        let (size, start) = (field(8)?, field(12)?);
        let Some(data) = bytes.get(start..start.checked_add(size)?) else { continue };
        if sniff(data) == Some("png") && best.is_none_or(|b| data.len() > b.len()) {
            best = Some(data);
        }
    }
    best.map(<[u8]>::to_vec)
}

/// The largest plain bitmap inside an `.ico` file, as a PNG. Most sites' `favicon.ico`
/// is of this older kind (Google, Amazon), and nothing here can show one as it is.
/// Handles 32-, 24- and 8-bit entries; anything else, or anything odd, is `None`.
pub fn bitmap_in_ico(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 6 || bytes[..4] != [0, 0, 1, 0] {
        return None;
    }
    let u16_at = |data: &[u8], at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at =
        |data: &[u8], at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = u16_at(bytes, 4)?;
    let mut best: Option<(usize, usize, Vec<u8>)> = None;
    for entry in 0..count.min(64) {
        let at = 6 + entry * 16;
        let (Some(size), Some(start)) = (u32_at(bytes, at + 8), u32_at(bytes, at + 12)) else { continue };
        let Some(data) = start.checked_add(size).and_then(|end| bytes.get(start..end)) else { continue };
        let Some((width, height, pixels)) = bitmap_pixels(data) else { continue };
        // The larger, and of two the same size the one with more colours.
        let depth = u16_at(data, 14).unwrap_or(0);
        if best.as_ref().is_none_or(|(w, d, _)| (width, depth) > (*w, *d)) {
            let _ = height;
            best = Some((width, depth, pixels));
        }
    }
    let (width, _, pixels) = best?;
    Some(png_of(width, pixels.len() / 4 / width, &pixels))
}

/// One bitmap of an `.ico` as RGBA, top row first: its width, height and pixels.
fn bitmap_pixels(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let u16_at = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let header = u32_at(0)?;
    // The height counts the picture and the mask under it; no compression.
    let (width, height, depth) = (u32_at(4)?, u32_at(8)? / 2, u16_at(14)?);
    if header < 40 || u32_at(16)? != 0 || !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let colours = match depth {
        8 => match u32_at(32)? {
            0 => 256,
            n if n <= 256 => n,
            _ => return None,
        },
        24 | 32 => 0,
        _ => return None,
    };
    let palette = data.get(header..header + colours * 4)?;
    let row = (width * depth).div_ceil(32) * 4;
    let picture = data.get(header + colours * 4..header + colours * 4 + row * height)?;
    let mask_row = width.div_ceil(32) * 4;
    let mask = data.get(header + colours * 4 + row * height..).filter(|m| m.len() >= mask_row * height);
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in (0..height).rev() {
        for x in 0..width {
            let at = y * row + x * depth / 8;
            let (b, g, r, a) = match depth {
                32 => (picture[at], picture[at + 1], picture[at + 2], picture[at + 3]),
                24 => (picture[at], picture[at + 1], picture[at + 2], 255),
                _ => {
                    let colour = palette.get(picture[at] as usize * 4..picture[at] as usize * 4 + 3)?;
                    (colour[0], colour[1], colour[2], 255)
                }
            };
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }
    // Where the picture carries no transparency of its own, the mask says what shows.
    let opaque_nowhere = depth == 32 && pixels.chunks(4).all(|p| p[3] == 0);
    if depth != 32 || opaque_nowhere {
        for y in 0..height {
            for x in 0..width {
                let hidden = mask.is_some_and(|m| m[(height - 1 - y) * mask_row + x / 8] & (0x80 >> (x % 8)) != 0);
                pixels[(y * width + x) * 4 + 3] = if hidden { 0 } else { 255 };
            }
        }
    }
    Some((width, height, pixels))
}

/// RGBA pixels as a PNG file.
fn png_of(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut rows = Vec::with_capacity((width * 4 + 1) * height);
    for row in pixels.chunks(width * 4) {
        rows.push(0);
        rows.extend_from_slice(row);
    }
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = packer.write_all(&rows);
    let packed = packer.finish().unwrap_or_default();
    let mut header = Vec::new();
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    for (name, body) in [(b"IHDR", header.as_slice()), (b"IDAT", packed.as_slice()), (b"IEND", &[][..])] {
        png.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut sum = flate2::Crc::new();
        sum.update(name);
        sum.update(body);
        png.extend_from_slice(name);
        png.extend_from_slice(body);
        png.extend_from_slice(&sum.sum().to_be_bytes());
    }
    png
}

#[cfg(test)]
mod site_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A device on the person's own network is never asked for a picture, nor is a
    /// site that turned Crumpet Market away within the last day.
    #[test]
    fn a_local_device_and_a_site_that_refused_are_not_asked() {
        let dir = std::env::temp_dir().join(format!("bilby-site-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let web = Web(HashMap::new(), Mutex::new(Vec::new()));
        for host in ["nas.local", "192.168.1.20", "router"] {
            assert!(fetch_site(&web, &dir, &format!("web-{host}"), host).unwrap().is_none(), "{host}");
        }
        std::fs::write(dir.join("web-busy.example.refused"), b"").unwrap();
        assert!(fetch_site(&web, &dir, "web-busy.example", "busy.example").unwrap().is_none());
        assert!(web.1.lock().unwrap().is_empty(), "nothing was asked: {:?}", web.1.lock().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A made-up web: each address answers with what the test gave it.
    struct Web(HashMap<&'static str, Vec<u8>>, Mutex<Vec<String>>);
    impl Http for Web {
        fn get(&self, url: &str) -> Result<String> {
            self.1.lock().unwrap().push(url.to_string());
            self.0
                .get(url)
                .map(|b| String::from_utf8_lossy(b).to_string())
                .ok_or_else(|| Error::NotFound(url.to_string()))
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.1.lock().unwrap().push(url.to_string());
            let body = self.0.get(url).ok_or_else(|| Error::NotFound(url.to_string()))?;
            std::fs::write(dest, body)?;
            Ok(String::new())
        }
    }
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 1, 2, 3];

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bilby-site-icons-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// An SVG is a picture only where something draws it, and only what is one is drawn.
    #[test]
    fn an_svg_is_drawn_by_whoever_can() {
        let dir = folder("svg");
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            dir.join(name)
        };
        let svg = file("a.svg", "\u{feff}<?xml version=\"1.0\"?>\n<!-- made by hand --><svg xmlns=\"x\"/>");
        assert_eq!(drawn(&svg), None, "nobody draws yet");
        draw_svg_with(|_| Some(PNG.to_vec()));
        assert_eq!(drawn(&svg).as_deref(), Some(PNG));
        assert_eq!(drawn(&file("b.html", "<html>not found</html>")), None);
        assert_eq!(drawn(&file("c.txt", "about <svg")), None);
        // One that is kept is drawn anew when its maker changes it, a week on.
        struct Redrawn;
        impl Http for Redrawn {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn get_if_changed(
                &self,
                _: &str,
                _: Option<&str>,
                _: Option<&str>,
                _: u64,
            ) -> Result<Option<crate::http::Changed>> {
                Ok(Some(crate::http::Changed { bytes: b"<svg/>".to_vec(), etag: None, modified: None }))
            }
        }
        let url = "https://raw.githubusercontent.com/o/r/main/logo.svg";
        let kept = file("logo.png", "the one before");
        write_from(&dir, "logo", url, None, None);
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 3600);
        std::fs::File::options().write(true).open(from_note(&dir, "logo")).unwrap().set_modified(then).unwrap();
        assert_eq!(asked_again(&Redrawn, &dir, "logo", kept.clone(), url, 1024), kept);
        assert_eq!(std::fs::read(&kept).unwrap(), PNG);
    }

    #[test]
    fn a_pages_own_icons_are_read_best_first() {
        let html = r#"<html><head>
            <link rel="icon" href="/favicon.ico">
            <LINK REL="icon" type="image/png" sizes="32x32" href="/img/fav-32.png?v=2&amp;x=1">
            <link rel='icon' sizes='192x192' href='https://cdn.example.net/fav-192.png'>
            <link rel="apple-touch-icon" href="touch.png">
            <link rel="icon" type="image/svg+xml" href="/logo.svg">
            <link rel="stylesheet" href="/site.css">
            <link rel="icon" href="http://insecure.example/x.png">
            <link rel="icon" href="//static.example.org/i.png" sizes="64x64">
        </head></html>"#;
        assert_eq!(
            site_icons(html, "https://example.org/"),
            [
                "https://example.org/touch.png",
                "https://cdn.example.net/fav-192.png",
                "https://static.example.org/i.png",
                "https://example.org/img/fav-32.png?v=2&x=1",
                "https://example.org/favicon.ico",
            ]
        );
        assert!(site_icons("<p>no head</p>", "https://example.org/").is_empty());
    }

    /// A site that answers from another address than the one asked for.
    struct Moved(Web);
    impl Http for Moved {
        fn get(&self, url: &str) -> Result<String> {
            self.0.get(url)
        }
        fn get_landed(&self, url: &str) -> Result<(String, String)> {
            let landed = url.replace("https://example.org/", "https://watch.example.org/");
            Ok((self.0.get(&landed)?, landed))
        }
        fn download(&self, url: &str, dest: &Path, p: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.0.download(url, dest, p)
        }
    }

    #[test]
    fn a_page_that_answers_from_another_address_has_its_icons_looked_for_there() {
        let dir = folder("moved");
        let mut pages = HashMap::new();
        pages.insert(
            "https://watch.example.org/",
            br#"<link rel="icon" href="/icons/big.png" sizes="512x512">"#.to_vec(),
        );
        pages.insert("https://watch.example.org/icons/big.png", PNG.to_vec());
        let web = Moved(Web(pages, Mutex::new(Vec::new())));
        let path = fetch_site(&web, &dir, "site", "example.org").unwrap().expect("the picture is found");
        assert_eq!(std::fs::read(path).unwrap(), PNG);

        // "None" from an earlier version (an empty note) is not taken as the answer.
        let dir = folder("moved-again");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("site.none"), b"").unwrap();
        assert!(fetch_site(&web, &dir, "site", "example.org").unwrap().is_some());
        // One this version wrote is, for a while.
        let nothing = Web(HashMap::new(), Mutex::new(Vec::new()));
        let dir = folder("moved-none");
        assert_eq!(fetch_site(&nothing, &dir, "bare", "example.org").unwrap(), None);
        assert!(site_has_none(&dir.join("bare.none")), "and it is not asked again straight away");
    }

    #[test]
    fn a_site_that_only_lists_icons_in_its_manifest_still_gets_its_picture() {
        let manifest = r#"{"icons":[
            {"src":"/pwa/192.png","sizes":"192x192","type":"image/png"},
            {"src":"https://cdn.example.org/512-maskable.png","sizes":"512x512","type":"image/png","purpose":"maskable"},
            {"src":"https://cdn.example.org/512.png","sizes":"512x512","type":"image/png","purpose":"any"},
            {"src":"/logo.svg","sizes":"any","type":"image/svg+xml"}]}"#;
        assert_eq!(
            manifest_icons(manifest, "https://example.org/"),
            [
                "https://cdn.example.org/512.png",
                "https://example.org/pwa/192.png",
                "https://cdn.example.org/512-maskable.png"
            ]
        );
        assert!(manifest_icons("not json", "https://example.org/").is_empty());
        let page =
            r#"<head><link rel="manifest" href="/manifest.json" /><link rel="preload" href="/font.woff2"></head>"#;
        assert_eq!(site_manifest(page, "https://example.org/").as_deref(), Some("https://example.org/manifest.json"));

        let dir = folder("manifest");
        let mut pages = HashMap::new();
        pages.insert("https://example.org/", page.as_bytes().to_vec());
        pages.insert("https://example.org/manifest.json", manifest.as_bytes().to_vec());
        pages.insert("https://cdn.example.org/512.png", PNG.to_vec());
        let web = Web(pages, Mutex::new(Vec::new()));
        let path = fetch_site(&web, &dir, "site", "example.org").unwrap().expect("the manifest's icon is used");
        assert_eq!(std::fs::read(path).unwrap(), PNG);
    }

    #[test]
    fn a_manifest_the_page_does_not_name_is_looked_for_where_they_usually_are() {
        // Paramount+'s page names only its favicon; its manifest lists a large icon.
        let dir = folder("unnamed-manifest");
        let mut pages = HashMap::new();
        pages.insert("https://example.org/", br#"<head><link rel="icon" href="/favicon.ico"/></head>"#.to_vec());
        pages.insert(
            "https://example.org/site.webmanifest",
            br#"{"icons":[{"src":"/512.png","sizes":"512x512","type":"image/png"}]}"#.to_vec(),
        );
        pages.insert("https://example.org/512.png", PNG.to_vec());
        let web = Web(pages, Mutex::new(Vec::new()));
        let path = fetch_site(&web, &dir, "site", "example.org").unwrap().expect("the manifest's icon is used");
        assert_eq!(std::fs::read(path).unwrap(), PNG);
    }

    /// Over the network, by hand: which of the listed sites still get no picture.
    /// `CRUMPET_SITES_DIR=/some/empty/folder cargo test -p crumpet-fetch listed_sites -- --ignored --nocapture`
    #[test]
    #[ignore]
    #[cfg(feature = "net")]
    fn listed_sites_and_their_pictures() {
        let Ok(dir) = std::env::var("CRUMPET_SITES_DIR") else { return };
        let http = crate::http::NetHttp::new(None);
        if let Ok(one) = std::env::var("CRUMPET_SITE") {
            let landed = http.get_landed(&format!("https://{one}/")).map(|(html, at)| (html.len(), at));
            println!("{one}: page {landed:?}");
            println!("{one}: {:?}", fetch_site(&http, Path::new(&dir), "one", &one));
            return;
        }
        let hosts: Vec<String> = serde_json::from_str::<serde_json::Value>(include_str!("../data/web.json")).unwrap()
            ["sites"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|site| site["host"].as_str().map(str::to_string))
            .collect();
        let results: Vec<(String, String)> = hosts
            .chunks(6)
            .flat_map(|hosts| {
                std::thread::scope(|scope| {
                    let handles: Vec<_> = hosts
                        .iter()
                        .map(|host| {
                            let (http, dir) = (&http, &dir);
                            scope.spawn(move || {
                                let key = host.replace('.', "-");
                                let said = match fetch_site(http, Path::new(dir), &key, host) {
                                    Ok(Some(_)) => "ok".to_string(),
                                    Ok(None) => "NONE".to_string(),
                                    Err(e) => format!("ERR {e}"),
                                };
                                (host.clone(), said)
                            })
                        })
                        .collect();
                    handles.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
                })
            })
            .collect();
        for (host, said) in results.iter().filter(|(_, said)| said != "ok") {
            println!("{host}: {said}");
        }
        println!("{} of {} have a picture", results.iter().filter(|(_, said)| said == "ok").count(), results.len());
    }

    #[test]
    fn an_old_style_icon_file_becomes_a_png() {
        // One 2x2, 32-bit bitmap: red and green on the bottom row, blue and clear on top.
        let mut ico = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 32, 0];
        let mut bitmap = Vec::new();
        bitmap.extend_from_slice(&40u32.to_le_bytes());
        bitmap.extend_from_slice(&2u32.to_le_bytes());
        bitmap.extend_from_slice(&4u32.to_le_bytes());
        bitmap.extend_from_slice(&[1, 0, 32, 0]);
        bitmap.extend_from_slice(&[0; 24]);
        bitmap.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 255]);
        bitmap.extend_from_slice(&[255, 0, 0, 255, 0, 0, 0, 0]);
        bitmap.extend_from_slice(&[0; 8]);
        ico.extend_from_slice(&(bitmap.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&bitmap);
        assert!(png_in_ico(&ico).is_none());
        let (width, height, pixels) = bitmap_pixels(&bitmap).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(pixels, [0, 0, 255, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 255, 0, 255], "top row first, as RGBA");
        let png = bitmap_in_ico(&ico).unwrap();
        assert_eq!(sniff(&png), Some("png"));
        assert!(bitmap_in_ico(&ico[..30]).is_none() && bitmap_in_ico(b"nonsense").is_none());
        // An address written without quotes keeps its slashes.
        let page = "<link rel=icon type=image/png sizes=192x192 href=https://cdn.example.org/a/b.png>";
        assert_eq!(site_icons(page, "https://example.org/"), ["https://cdn.example.org/a/b.png"]);
    }

    #[test]
    fn a_sites_picture_comes_from_the_site_and_is_remembered() {
        let dir = folder("named");
        let mut pages = HashMap::new();
        pages.insert("https://example.org/", br#"<link rel="apple-touch-icon" href="/touch.png">"#.to_vec());
        pages.insert("https://example.org/touch.png", PNG.to_vec());
        let web = Web(pages, Mutex::new(Vec::new()));
        let path = fetch_site(&web, &dir, "app-web-example-org", "example.org").unwrap().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), PNG);
        assert!(
            web.1.lock().unwrap().iter().all(|url| url.starts_with("https://example.org/")),
            "only the site itself is asked"
        );
        // The second time nothing is asked at all.
        let asked = web.1.lock().unwrap().len();
        assert!(fetch_site(&web, &dir, "app-web-example-org", "example.org").unwrap().is_some());
        assert_eq!(web.1.lock().unwrap().len(), asked);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_usual_places_are_tried_and_an_old_style_icon_gives_up_its_png() {
        // No page to read (it refuses), no touch icon, but a favicon.ico holding a PNG.
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend([0u8; 8]);
        ico.extend((PNG.len() as u32).to_le_bytes());
        ico.extend(22u32.to_le_bytes());
        ico.extend(PNG);
        assert_eq!(png_in_ico(&ico).as_deref(), Some(PNG));
        assert!(png_in_ico(b"not an icon").is_none() && png_in_ico(&[0, 0, 1, 0, 1, 0, 9, 9]).is_none());

        let dir = folder("usual");
        let mut pages = HashMap::new();
        pages.insert("https://old.example/favicon.ico", ico);
        let web = Web(pages, Mutex::new(Vec::new()));
        let path = fetch_site(&web, &dir, "app-web-old-example", "old.example").unwrap().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), PNG);

        // A site with nothing usable is remembered as such, and not asked again.
        let none = Web(HashMap::new(), Mutex::new(Vec::new()));
        assert!(fetch_site(&none, &dir, "app-web-bare-example", "bare.example").unwrap().is_none());
        let asked = none.1.lock().unwrap().len();
        assert!(fetch_site(&none, &dir, "app-web-bare-example", "bare.example").unwrap().is_none());
        assert_eq!(none.1.lock().unwrap().len(), asked);
        assert!(fetch_site(&none, &dir, "k", "not a host").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {

    /// A kept picture is asked for again after a week: unchanged, it costs a 304 and
    /// stays; changed at the server, the new one replaces it.
    #[test]
    #[cfg(feature = "net")]
    fn a_kept_picture_is_asked_again_after_a_week_and_replaced_if_it_changed() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let version = Arc::new(AtomicUsize::new(1));
        let (served, whole) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (v, n, w) = (version.clone(), served.clone(), whole.clone());
        std::thread::spawn(move || {
            for talk in listener.incoming() {
                let mut talk = talk.unwrap();
                let mut asked = [0u8; 4096];
                let read = talk.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..read]).to_lowercase();
                n.fetch_add(1, Ordering::SeqCst);
                let now = v.load(Ordering::SeqCst);
                let tag = format!("\"v{now}\"");
                let answer = if asked.contains(&format!("if-none-match: {tag}")) {
                    format!("HTTP/1.1 304 Not Modified\r\netag: {tag}\r\nconnection: close\r\n\r\n").into_bytes()
                } else {
                    w.fetch_add(1, Ordering::SeqCst);
                    let mut body = b"\x89PNG\r\n\x1a\n".to_vec();
                    body.push(now as u8);
                    let mut head = format!(
                        "HTTP/1.1 200 OK\r\netag: {tag}\r\ncontent-type: image/png\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    head.extend(body);
                    head
                };
                let _ = talk.write_all(&answer);
            }
        });
        let dir = std::env::temp_dir().join(format!("crumpet-icons-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let http = crate::http::NetHttp::with_options(None, "http://127.0.0.1:9", false);
        let url = format!("http://127.0.0.1:{port}/assets/icon.png");
        let a_week_ago = |path: &Path| {
            let then = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 3600);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(then).unwrap();
        };
        let kept = fetch_picture(&http, &dir, "logo", &url, 1024).unwrap().unwrap();
        assert_eq!(std::fs::read(&kept).unwrap().last(), Some(&1));
        // Within the week: not asked.
        let before = served.load(Ordering::SeqCst);
        assert_eq!(fetch_picture(&http, &dir, "logo", &url, 1024).unwrap().unwrap(), kept);
        assert_eq!(served.load(Ordering::SeqCst), before);
        // A week on: asked, and the same picture comes (no ETag was known yet).
        a_week_ago(&from_note(&dir, "logo"));
        assert_eq!(fetch_picture(&http, &dir, "logo", &url, 1024).unwrap().unwrap(), kept);
        assert!(std::fs::read_to_string(from_note(&dir, "logo")).unwrap().contains("\"v1\""));
        // Another week on: unchanged costs a 304, not the picture.
        let whole_before = whole.load(Ordering::SeqCst);
        a_week_ago(&from_note(&dir, "logo"));
        assert_eq!(fetch_picture(&http, &dir, "logo", &url, 1024).unwrap().unwrap(), kept);
        assert_eq!(whole.load(Ordering::SeqCst), whole_before, "a 304");
        // The project changes its logo: the next asking brings it.
        version.store(2, Ordering::SeqCst);
        a_week_ago(&from_note(&dir, "logo"));
        let now = fetch_picture(&http, &dir, "logo", &url, 1024).unwrap().unwrap();
        assert_eq!(std::fs::read(&now).unwrap().last(), Some(&2), "the new logo");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_page_in_any_language_is_read_without_falling_over() {
        // A tag of a few bytes that starts with a character several bytes long, and a
        // long page whose cut would land inside one.
        assert!(site_icons("<星星 x><link rel=\"icon\" href=\"/a.png\">", "https://example.org/").len() <= 1);
        let long = format!("<head>{}</head>", "星".repeat(120_000));
        assert!(site_icons(&long, "https://example.org/").is_empty());
    }

    use super::*;

    /// A project's own social preview is taken, GitHub's made-up card is not.
    #[test]
    fn a_projects_own_social_preview_is_its_picture_and_githubs_card_is_not() {
        struct Pages;
        impl Http for Pages {
            fn get(&self, url: &str) -> Result<String> {
                Ok(match url {
                    "https://github.com/localsend/localsend" => r#"<head><meta property="og:image" content="https://repository-images.githubusercontent.com/578822531/6c3c4f46-0ab9-4737-9afe-7fa7f2f929d7" /></head>"#.to_string(),
                    "https://github.com/helix-editor/helix" => r#"<meta property="og:image" content="https://opengraph.githubassets.com/b7d7cbd1/helix-editor/helix" />"#.to_string(),
                    _ => return Err(Error::NotFound(url.to_string())),
                })
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        assert_eq!(
            social_preview(&Pages, "localsend/localsend").unwrap().as_deref(),
            Some("https://repository-images.githubusercontent.com/578822531/6c3c4f46-0ab9-4737-9afe-7fa7f2f929d7")
        );
        assert_eq!(social_preview(&Pages, "helix-editor/helix").unwrap(), None);
        assert_eq!(social_preview(&Pages, "some/where").unwrap(), None);
    }

    /// A project without a preview of its own has no wide picture, and is not asked
    /// about again within the week; one GitHub could not be asked about is.
    #[test]
    fn an_icon_flathub_moved_is_looked_for_where_it_is_now() {
        use std::sync::Mutex;
        /// Flathub as it stands: the folder the app's icon is in, and what was asked.
        struct Flathub(Mutex<(&'static str, Vec<String>)>);
        impl Flathub {
            fn picture(&self, url: &str) -> Result<Vec<u8>> {
                let mut now = self.0.lock().unwrap();
                now.1.push(url.to_string());
                match url.contains(now.0) {
                    true => Ok([b"\x89PNG\r\n\x1a\n", now.0.as_bytes()].concat()),
                    false => Err(Error::NotFound(url.to_string())),
                }
            }
        }
        impl Http for Flathub {
            fn get(&self, url: &str) -> Result<String> {
                assert!(url.ends_with("/appstream/org.example.Harbor"), "{url}");
                let folder = self.0.lock().unwrap().0;
                Ok(format!(
                    r#"{{"icon":"https://dl.flathub.org/media/org/example/Harbor/{folder}/icons/128x128/org.example.Harbor.png"}}"#
                ))
            }
            fn download(&self, url: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                std::fs::write(to, self.picture(url)?)?;
                Ok(String::new())
            }
            fn get_if_changed(
                &self,
                url: &str,
                _: Option<&str>,
                _: Option<&str>,
                _: u64,
            ) -> Result<Option<crate::http::Changed>> {
                Ok(Some(crate::http::Changed { bytes: self.picture(url)?, etag: None, modified: None }))
            }
        }
        let dir = std::env::temp_dir().join(format!("crumpet-icons-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let http = Flathub(Mutex::new(("before", Vec::new())));
        let url = "https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/org.example.Harbor.png";
        let kept = fetch_picture(&http, &dir, "harbor", url, 1024).unwrap().unwrap();
        assert!(std::fs::read(&kept).unwrap().ends_with(b"before"));
        http.0.lock().unwrap().0 = "after";
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 3600);
        std::fs::File::options().write(true).open(from_note(&dir, "harbor")).unwrap().set_modified(then).unwrap();
        let kept = fetch_picture(&http, &dir, "harbor", url, 1024).unwrap().unwrap();
        assert!(std::fs::read(&kept).unwrap().ends_with(b"after"), "{:?}", http.0.lock().unwrap().1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Google Play as it stands: which pictures it has, what an app's page says, and what
    /// was asked of it.
    struct Play {
        has: &'static str,
        page: Result<String>,
        asked: std::sync::Mutex<Vec<String>>,
    }
    impl Play {
        fn new(has: &'static str, page: Result<String>) -> Play {
            Play { has, page, asked: Default::default() }
        }
        fn names(picture: &str) -> Result<String> {
            Ok(format!(
                r#"<script type="application/ld+json">{{"@type":"SoftwareApplication","name":"Moss","image":"https://play-lh.googleusercontent.com/{picture}"}}</script>"#
            ))
        }
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.asked.lock().unwrap())
        }
    }
    impl Http for Play {
        fn get(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            match &self.page {
                Ok(page) => Ok(page.clone()),
                Err(Error::NotFound(url)) => Err(Error::NotFound(url.clone())),
                Err(_) => Err(Error::Network("offline".into())),
            }
        }
        fn download(&self, url: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            if url != format!("https://play-lh.googleusercontent.com/{}=s512", self.has) {
                // (What it answers for an address that leads nowhere.)
                return Err(Error::Status { code: 400, url: url.to_string() });
            }
            std::fs::write(to, b"\x89PNG\r\n\x1a\n")?;
            Ok(String::new())
        }
    }

    #[test]
    fn a_well_known_app_on_google_play_has_its_picture_without_its_page() {
        let firefox = own_logo_url(&AppId::new(SourceKind::GooglePlay, "org.mozilla.firefox")).unwrap();
        let has =
            firefox.strip_prefix("https://play-lh.googleusercontent.com/").unwrap().strip_suffix("=s512").unwrap();
        let play = Play::new(has.to_string().leak(), Err(Error::Network("offline".into())));
        let d = dir("play-known");
        assert!(fetch_picture(&play, &d, "firefox", &firefox, 1024).unwrap().is_some());
        assert_eq!(play.asked(), std::slice::from_ref(&firefox), "its page is not read");
        // Kept: nothing is asked the next time.
        assert!(fetch_picture(&play, &d, "firefox", &firefox, 1024).unwrap().is_some());
        assert!(play.asked().is_empty());
    }

    #[test]
    fn an_app_google_play_has_moved_the_picture_of_is_asked_of_its_page() {
        let firefox = own_logo_url(&AppId::new(SourceKind::GooglePlay, "org.mozilla.firefox")).unwrap();
        let play = Play::new("new", Play::names("new"));
        assert!(fetch_picture(&play, &dir("play-moved"), "firefox", &firefox, 1024).unwrap().is_some());
        let asked = play.asked();
        assert_eq!(asked.len(), 3, "{asked:?}");
        assert!(asked[1].starts_with("https://play.google.com/store/apps/details?id=org.mozilla.firefox"));
    }

    #[test]
    fn an_app_on_no_list_has_its_picture_from_its_page() {
        let moss = own_logo_url(&AppId::new(SourceKind::GooglePlay, "org.example.moss")).unwrap();
        let play = Play::new("moss", Play::names("moss"));
        assert!(fetch_picture(&play, &dir("play-page"), "moss", &moss, 1024).unwrap().is_some());
        let asked = play.asked();
        assert_eq!(asked.len(), 2, "the page is read, not fetched as a picture too: {asked:?}");
        let d = std::env::temp_dir().join(format!("bilby-icons-play-page-{}", std::process::id()));
        assert!(fetch_picture(&play, &d, "moss", &moss, 1024).unwrap().is_some());
        assert!(play.asked().is_empty(), "nor is it read again");
        assert!(own_logo_url(&AppId::new(SourceKind::GooglePlay, "org/../x")).is_none());
    }

    /// The old picture goes on answering at its old address. What Google Play says now is
    /// taken, and the older one of the list does not come back.
    #[test]
    fn an_app_that_changed_its_picture_shows_the_new_one_once_google_play_says_so() {
        let firefox = own_logo_url(&AppId::new(SourceKind::GooglePlay, "org.mozilla.firefox")).unwrap();
        let new = "https://play-lh.googleusercontent.com/new=s512";
        let d = dir("play-changed");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("firefox.png"), b"old").unwrap();
        write_from(&d, "firefox", &firefox, None, None);
        let read = |url: &str, play: &Play| {
            std::fs::read(fetch_picture(play, &d, "firefox", url, 1024).unwrap().unwrap()).unwrap()
        };
        let offline = Play::new("nothing", Err(Error::Network("offline".into())));
        assert_eq!(read(new, &offline), b"old", "the old one stays until the new one is here");
        let play = Play::new("new", Err(Error::Network("offline".into())));
        assert_ne!(read(new, &play), b"old");
        assert_eq!(play.asked(), [new]);
        read(&firefox, &play);
        read(new, &play);
        assert!(play.asked().is_empty(), "neither address is asked again");
        // One a list has found since is the newer.
        let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(from_note(&d, "firefox")).unwrap().set_modified(long_ago).unwrap();
        read(&firefox, &play);
        assert_eq!(play.asked(), [firefox]);
    }

    /// Only Google Play saying so is "it has no picture". A page of another kind (the one
    /// asking whether a robot is there) and being offline say nothing of it.
    #[test]
    fn only_google_play_says_that_an_app_there_has_no_picture() {
        let moss = own_logo_url(&AppId::new(SourceKind::GooglePlay, "org.example.moss")).unwrap();
        for (tag, page) in [
            ("play-offline", Err(Error::Network("offline".into()))),
            ("play-robot", Ok("<html>Are you a robot?</html>".to_string())),
        ] {
            let d = dir(tag);
            assert!(fetch_picture(&Play::new("x", page), &d, "moss", &moss, 1024).is_err(), "{tag}");
            assert_eq!(cached(&d, "moss"), None, "{tag}: asked again");
        }
        let d = dir("play-gone");
        let gone = Play::new("x", Err(Error::NotFound(moss.clone())));
        assert_eq!(fetch_picture(&gone, &d, "moss", &moss, 1024).unwrap(), None);
        assert_eq!(cached(&d, "moss"), Some(None), "remembered for a week");
        gone.asked();
        assert_eq!(fetch_picture(&gone, &d, "moss", &moss, 1024).unwrap(), None);
        assert!(gone.asked().is_empty());
        // The page asked for the person's own country had it after all.
        let play = Play::new("moss", Err(Error::NotFound(moss.clone())));
        let said = "https://play-lh.googleusercontent.com/moss=s512";
        assert!(fetch_picture(&play, &d, "moss", said, 1024).unwrap().is_some());
    }

    #[test]
    fn a_project_without_its_own_preview_is_asked_about_once_a_week() {
        struct Card(std::sync::atomic::AtomicUsize, bool);
        impl Http for Card {
            fn get(&self, url: &str) -> Result<String> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if self.1 {
                    return Err(Error::Network(url.to_string()));
                }
                Ok(r#"<meta property="og:image" content="https://opengraph.githubassets.com/b7d7cbd1/helix-editor/helix" />"#.to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let dir = std::env::temp_dir().join(format!("crumpet-wide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = AppId::new(SourceKind::GitHub, "helix-editor/helix");
        let key = app_key(&id);
        let offline = Card(Default::default(), true);
        assert_eq!(fetch_wide_picture(&offline, &dir, &key, &id), None);
        assert_eq!(fetch_wide_picture(&offline, &dir, &key, &id), None);
        assert_eq!(offline.0.load(std::sync::atomic::Ordering::SeqCst), 2);
        let card = Card(Default::default(), false);
        assert_eq!(fetch_wide_picture(&card, &dir, &key, &id), None);
        assert_eq!(fetch_wide_picture(&card, &dir, &key, &id), None);
        assert_eq!(card.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With a sign-in, GitHub's GraphQL interface is asked, and its word that the
    /// picture is the project's own is needed.
    #[test]
    fn with_a_sign_in_the_preview_is_asked_of_graphql() {
        struct Signed;
        impl Http for Signed {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn github_signed_in(&self) -> bool {
                true
            }
            fn post_json(&self, url: &str, body: &str) -> Result<String> {
                assert!(url.ends_with("/graphql"));
                let custom = body.contains(r#""owner":"localsend""#);
                Ok(format!(
                    r#"{{"data":{{"repository":{{"openGraphImageUrl":"https://repository-images.githubusercontent.com/1/abc","usesCustomOpenGraphImage":{custom}}}}}}}"#
                ))
            }
        }
        assert_eq!(
            social_preview(&Signed, "localsend/localsend").unwrap().as_deref(),
            Some("https://repository-images.githubusercontent.com/1/abc")
        );
        assert_eq!(social_preview(&Signed, "helix-editor/helix").unwrap(), None);
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Serves {
        body: &'static [u8],
        status: Option<Error>,
        calls: AtomicUsize,
    }
    impl Serves {
        fn new(body: &'static [u8]) -> Serves {
            Serves { body, status: None, calls: AtomicUsize::new(0) }
        }
    }
    impl Http for Serves {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn download(
            &self,
            url: &str,
            dest: &Path,
            progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(url, "https://github.com/Octo-Org.png?size=460");
            match &self.status {
                Some(Error::NotFound(u)) => return Err(Error::NotFound(u.clone())),
                Some(_) => return Err(Error::Network("offline".into())),
                None => {}
            }
            std::fs::write(dest, self.body)?;
            if !progress(self.body.len() as u64, None) {
                std::fs::remove_file(dest)?;
                return Err(Error::Cancelled);
            }
            Ok(String::new())
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bilby-icons-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn id() -> AppId {
        AppId::new(SourceKind::GitHub, "Octo-Org/thing")
    }

    #[test]
    fn keys_and_urls() {
        assert_eq!(icon_key(&id()).as_deref(), Some("octo-org"));
        assert_eq!(icon_url(&id()).as_deref(), Some("https://github.com/Octo-Org.png?size=460"));
        let aur = AppId::new(SourceKind::Aur, "paru");
        assert_eq!((icon_key(&aur), icon_url(&aur)), (None, None));
    }

    #[test]
    fn a_picture_is_fetched_once_and_named_for_what_it_is() {
        let d = dir("jpeg");
        // Served from a ".png" URL, but actually a JPEG.
        let http = Serves::new(&[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]);
        let path = fetch(&http, &d, &id()).unwrap().unwrap();
        assert_eq!(path, d.join("octo-org.jpg"));
        assert_eq!(fetch(&http, &d, &id()).unwrap(), Some(path.clone()));
        // Another app of the same owner reuses it.
        assert_eq!(fetch(&http, &d, &AppId::new(SourceKind::GitHub, "octo-org/other")).unwrap(), Some(path));
        assert_eq!(http.calls.load(Ordering::SeqCst), 1);
        assert!(!d.join("octo-org.download").exists());
    }

    #[test]
    fn of_the_files_here_only_what_flatpak_keeps_of_a_stores_icons_is_read() {
        let d = dir("files");
        let http = Serves::new(b"");
        let png = b"\x89PNG\r\n\x1a\n";
        let read = |file: &Path| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, png).unwrap();
            download_picture(&http, &d, "key", &format!("file://{}", file.display()), 1000).unwrap()
        };
        assert!(read(&d.join("flatpak/appstream/teapot/x86_64/active/icons/64x64/a.png")).is_some());
        assert_eq!(read(&d.join("Pictures/me.png")), None);
        assert_eq!(read(&d.join("flatpak/appstream/../../Pictures/me.png")), None);
        assert_eq!(http.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn things_that_are_not_pictures_are_remembered_as_missing() {
        for (tag, body) in [("html", &b"<html>Not Found</html>"[..]), ("empty", &b""[..])] {
            let d = dir(tag);
            let http = Serves::new(body);
            assert_eq!(fetch(&http, &d, &id()).unwrap(), None);
            assert_eq!(fetch(&http, &d, &id()).unwrap(), None);
            assert_eq!(http.calls.load(Ordering::SeqCst), 1, "{tag}: not asked twice");
            assert_eq!(cached(&d, "octo-org"), Some(None));
        }
        let d = dir("404");
        let mut http = Serves::new(b"");
        http.status = Some(Error::NotFound("x".into()));
        assert_eq!(fetch(&http, &d, &id()).unwrap(), None);
        assert_eq!(cached(&d, "octo-org"), Some(None));
    }

    #[test]
    fn network_trouble_is_not_remembered() {
        let d = dir("offline");
        let mut http = Serves::new(b"");
        http.status = Some(Error::Network("offline".into()));
        assert!(fetch(&http, &d, &id()).is_err());
        assert_eq!(cached(&d, "octo-org"), None, "it will be tried again");
    }

    #[test]
    fn oversized_downloads_are_abandoned() {
        static BIG: [u8; 3 * 1024 * 1024] = [0x89; 3 * 1024 * 1024];
        let d = dir("big");
        assert_eq!(fetch(&Serves::new(&BIG), &d, &id()).unwrap(), None);
        assert!(!d.join("octo-org.download").exists());
    }

    #[test]
    fn aur_packages_have_no_picture_and_cost_nothing() {
        let http = Serves::new(b"");
        assert_eq!(fetch(&http, &dir("aur"), &AppId::new(SourceKind::Aur, "paru")).unwrap(), None);
        assert_eq!(http.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_larger_picture_is_asked_for_where_a_source_has_one() {
        let flathub = "https://dl.flathub.org/media/org/gimp/GIMP/8009/icons/128x128/org.gimp.GIMP.png";
        assert_eq!(
            larger(flathub).as_deref(),
            Some("https://dl.flathub.org/media/org/gimp/GIMP/8009/icons/128x128@2/org.gimp.GIMP.png")
        );
        let searched =
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1145350/10c9/capsule_231x87.jpg?t=17";
        let header = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/570/header.jpg?t=17";
        assert_eq!(
            larger(searched).as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1145350/capsule_616x353.jpg")
        );
        assert_eq!(
            larger(header).as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/570/capsule_616x353.jpg")
        );
        // Already the largest, someone else's address, or not a game's.
        assert_eq!(
            larger("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/570/capsule_616x353.jpg"),
            None
        );
        assert_eq!(larger("https://evil.example/store_item_assets/steam/apps/570/header.jpg"), None);
        assert_eq!(larger("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/x/../header.jpg"), None);
        assert_eq!(larger("https://dl.flathub.org/media/org/gimp/GIMP/8009/icons/64x64/org.gimp.GIMP.png"), None);
        assert_eq!(larger("https://github.com/octo.png?size=460"), None);
    }

    /// Serves only the addresses listed, and says which were asked for.
    struct Only {
        has: Vec<&'static str>,
        asked: std::sync::Mutex<Vec<String>>,
    }
    impl Http for Only {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            if !self.has.contains(&url) {
                return Err(Error::NotFound(url.to_string()));
            }
            std::fs::write(dest, [0x89, b'P', b'N', b'G', 0, 0])?;
            Ok(String::new())
        }
    }

    #[test]
    fn the_larger_picture_is_kept_and_the_given_one_is_the_fallback() {
        let small = "https://dl.flathub.org/media/a/b/1/icons/128x128/a.b.png";
        let large = "https://dl.flathub.org/media/a/b/1/icons/128x128@2/a.b.png";
        let d = dir("larger");
        let both = Only { has: vec![small, large], asked: Default::default() };
        assert!(fetch_picture(&both, &d, "app-flathub-a-b", small, 1024).unwrap().is_some());
        assert_eq!(*both.asked.lock().unwrap(), vec![large.to_string()]);

        // An app with only the one size still gets it, and one with neither is remembered.
        let d = dir("fallback");
        let one = Only { has: vec![small], asked: Default::default() };
        assert!(fetch_picture(&one, &d, "app-flathub-a-b", small, 1024).unwrap().is_some());
        assert_eq!(*one.asked.lock().unwrap(), vec![large.to_string(), small.to_string()]);
        let none = Only { has: vec![], asked: Default::default() };
        assert_eq!(fetch_picture(&none, &d, "app-flathub-c-d", small, 1024).unwrap(), None);
        assert_eq!(cached(&d, "app-flathub-c-d"), Some(None));
    }

    /// Answers each address as told: a picture, "not there", or a refusal.
    struct Answers(std::sync::Mutex<Vec<(&'static str, u16)>>, std::sync::Mutex<Vec<String>>);
    impl Answers {
        fn new(answers: &[(&'static str, u16)]) -> Answers {
            Answers(std::sync::Mutex::new(answers.to_vec()), Default::default())
        }
        fn set(&self, answers: &[(&'static str, u16)]) {
            *self.0.lock().unwrap() = answers.to_vec();
            self.1.lock().unwrap().clear();
        }
        fn asked(&self) -> Vec<String> {
            self.1.lock().unwrap().clone()
        }
    }
    impl Http for Answers {
        fn get(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.1.lock().unwrap().push(url.to_string());
            let code = self.0.lock().unwrap().iter().find(|(known, _)| *known == url).map_or(404, |(_, code)| *code);
            match code {
                // A PNG, as wide as the code is over 200 times a hundred.
                200..=299 => {
                    let width = (u32::from(code) - 199) * 100;
                    let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
                    png.extend(width.to_be_bytes());
                    png.extend([0, 0, 0, 1]);
                    std::fs::write(dest, png)?;
                    Ok(String::new())
                }
                404 => Err(Error::NotFound(url.to_string())),
                code => Err(Error::Status { code, url: url.to_string() }),
            }
        }
    }

    /// A picture kept from another address gives way to the one asked for, and stays
    /// where that cannot be had; "none" is believed only of the address it was said of.
    #[test]
    fn a_picture_kept_from_another_address_is_replaced() {
        struct Gives(&'static [u8]);
        impl Http for Gives {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.into()))
            }
            fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                std::fs::write(dest, self.0)?;
                Ok(String::new())
            }
        }
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\nclean";
        let dir = dir("moved-picture");
        std::fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("game.hero.jpg");
        let old = b"\xff\xd8\xff\xe0faded!!";
        std::fs::write(&kept, old).unwrap();
        write_from(&dir, "game.hero", "https://example.invalid/faded.jpg", None, None);
        let ask = |http: &Gives, url: &str| fetch_exactly(http, &dir, "game.hero", url, 1000).unwrap();
        // Not to be had: the old one stays, and nothing is noted against the new.
        assert_eq!(ask(&Gives(b"<html>"), "https://example.invalid/clean.png"), Some(kept.clone()));
        assert_eq!(std::fs::read(&kept).unwrap(), old);
        let new = ask(&Gives(PNG), "https://example.invalid/clean.png?t=1").unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), PNG);
        assert!(!kept.exists(), "the old one, of another format, is gone");
        // The same picture with another time on its address is not fetched again.
        assert_eq!(ask(&Gives(b"<html>"), "https://example.invalid/clean.png?t=2"), Some(new.clone()));
        // None at one address, then another is given.
        std::fs::remove_file(&new).unwrap();
        assert_eq!(ask(&Gives(b"<html>"), "https://example.invalid/guess.jpg"), None);
        assert_eq!(ask(&Gives(PNG), "https://example.invalid/guess.jpg"), None, "remembered");
        assert_eq!(ask(&Gives(PNG), "https://example.invalid/named.png"), Some(new));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_having_a_bad_moment_is_not_a_game_without_a_picture() {
        let small = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/ab/capsule_231x87.jpg";
        let large = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/capsule_616x353.jpg";
        let d = dir("refused");
        // Told to wait, turned away, broken at their end: an error, and nothing is
        // written down about the picture.
        for code in [429, 403, 503] {
            let http = Answers::new(&[(large, code), (small, code)]);
            assert!(fetch_picture(&http, &d, "app-steam-9", small, 1024).is_err(), "{code}");
            assert_eq!(cached(&d, "app-steam-9"), None, "{code}");
        }
        // Even where the smaller one would have come: the larger was not said to be
        // missing, so the smaller is taken for now and bettered another time.
        let http = Answers::new(&[(large, 429), (small, 200)]);
        assert!(fetch_picture(&http, &d, "app-steam-9", small, 1024).unwrap().is_some());
        // Not there at either address: that is remembered...
        let http = Answers::new(&[]);
        assert_eq!(fetch_picture(&http, &d, "app-steam-8", small, 1024).unwrap(), None);
        assert_eq!(cached(&d, "app-steam-8"), Some(None));
        // ...for a week. A note from longer ago (or from a version that wrote one for
        // any refusal at all) is not gone by, and the picture is asked for again.
        let note = d.join("app-steam-8.none");
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 3600);
        std::fs::File::options().write(true).open(&note).unwrap().set_modified(long_ago).unwrap();
        assert_eq!(cached(&d, "app-steam-8"), None);
        assert!(!note.exists());
    }

    #[test]
    fn a_better_picture_of_a_game_takes_the_place_of_the_one_kept() {
        let small = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/ab/capsule_231x87.jpg";
        let header = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/cd/header.jpg";
        let plain = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/capsule_616x353.jpg";
        let capsule = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/9/ef/capsule_616x353.jpg?t=1";
        let d = dir("better");
        let width = |d: &Path| width_of(&cached(d, "app-steam-9").unwrap().unwrap()).unwrap();
        // First met in a search: a new game has nothing at the plain address, so the
        // strip the search gave is what is kept (200 wide here).
        let http = Answers::new(&[(small, 201)]);
        fetch_picture(&http, &d, "app-steam-9", small, 1024).unwrap().unwrap();
        assert_eq!(width(&d), 200);
        // Offered the strip again, nothing is asked: there is nothing better to hope for
        // but the plain address, tried once a day.
        fetch_picture(&http, &d, "app-steam-9", small, 1024).unwrap().unwrap();
        assert_eq!(http.asked(), [plain.to_string(), small.to_string()]);
        // Its page gives the header, then Steam the capsule's real address: each
        // replaces what was kept. (The once-a-day note is out of the way for the test.)
        for (offered, code, wide) in [(header, 203, 400), (capsule, 205, 600)] {
            let _ = std::fs::remove_file(d.join("app-steam-9.tried"));
            http.set(&[(offered, code)]);
            fetch_picture(&http, &d, "app-steam-9", offered, 1024).unwrap().unwrap();
            assert_eq!(width(&d), wide, "{offered}");
        }
        assert_eq!(http.asked(), [capsule.to_string()], "the real address is not second-guessed");
        // The best there is: nothing more is asked, whatever is offered.
        let _ = std::fs::remove_file(d.join("app-steam-9.tried"));
        http.set(&[]);
        for offered in [small, header, capsule] {
            fetch_picture(&http, &d, "app-steam-9", offered, 1024).unwrap().unwrap();
        }
        assert!(http.asked().is_empty());
        // A better one that does not arrive leaves the one kept.
        let d = dir("better-not");
        http.set(&[(small, 201)]);
        fetch_picture(&http, &d, "app-steam-9", small, 1024).unwrap().unwrap();
        let _ = std::fs::remove_file(d.join("app-steam-9.tried"));
        http.set(&[(capsule, 503)]);
        fetch_picture(&http, &d, "app-steam-9", capsule, 1024).unwrap().unwrap();
        assert_eq!(width(&d), 200);
    }

    #[test]
    fn gogs_logo_of_a_game_is_asked_for_at_its_larger_size() {
        assert_eq!(
            larger("https://images-4.gog-statics.com/5a51d9484a39_glx_logo_2x.jpg").as_deref(),
            Some("https://images-4.gog-statics.com/5a51d9484a39_product_card_v2_mobile_slider_639.jpg")
        );
        assert_eq!(larger("https://images-4.gog-statics.com/5a51d9484a39.png"), None);
        assert_eq!(larger("https://images-4.gog-statics.com/a/../b_glx_logo_2x.jpg"), None);
    }

    /// A GOG game kept as its upright cover (what was asked for before its wide picture
    /// was) or as its small logo gets the wide one, and keeps what it has until then.
    #[test]
    fn a_gog_game_kept_as_its_cover_gets_its_wide_picture() {
        let wide = "https://images-4.gog-statics.com/a18a7017bdca_product_card_v2_mobile_slider_639.jpg";
        let logo = "https://images-4.gog-statics.com/a18a7017bdca_glx_logo_2x.jpg";
        let png = |width: u32, height: u32| {
            let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
            png.extend(width.to_be_bytes());
            png.extend(height.to_be_bytes());
            png
        };
        let d = dir("gog-cover");
        std::fs::create_dir_all(&d).unwrap();
        let shown = |d: &Path| size_of(&cached(d, "app-gog-1").unwrap().unwrap()).unwrap();
        // (Its page gives the logo's address, which leads to the wide one.)
        for (kept, offered) in [((684, 912), wide), ((200, 120), wide), ((684, 912), logo)] {
            std::fs::write(d.join("app-gog-1.png"), png(kept.0, kept.1)).unwrap();
            let _ = std::fs::remove_file(d.join("app-gog-1.tried"));
            // Not to be had now: the one kept stays, and it is not asked for again today.
            let http = Answers::new(&[(wide, 503)]);
            for _ in 0..2 {
                fetch_picture(&http, &d, "app-gog-1", offered, 1024).unwrap().unwrap();
            }
            assert_eq!((shown(&d), http.asked().len()), (kept, 1));
            let _ = std::fs::remove_file(d.join("app-gog-1.tried"));
            http.set(&[(wide, 206)]);
            fetch_picture(&http, &d, "app-gog-1", offered, 1024).unwrap().unwrap();
            assert_eq!(shown(&d), (700, 1), "{kept:?}");
            // The wide one is kept for good.
            let _ = std::fs::remove_file(d.join("app-gog-1.tried"));
            http.set(&[]);
            fetch_picture(&http, &d, "app-gog-1", offered, 1024).unwrap().unwrap();
            fetch_picture(&http, &d, "app-gog-1", logo, 1024).unwrap().unwrap();
            assert!(http.asked().is_empty());
        }
        // The address of the logo leads to the wide one too.
        assert!(gog_wide(&larger(logo).unwrap()) && !gog_wide(logo));
    }

    #[test]
    fn pictures_kept_from_when_smaller_ones_were_asked_for_are_fetched_again_once() {
        let d = dir("small");
        std::fs::create_dir_all(&d).unwrap();
        let kept = [
            "octo-org.png",
            "app-flathub-org-gimp-gimp.png",
            "app-steam-570.jpg",
            "app-play-org-x.png",
            "app-web-example-com.png",
        ];
        let staying = ["codeberg-forgejo.png", "app-fdroid-org-x.png", "lumen.none", "app-web-x-com.none"];
        for name in kept.iter().chain(&staying) {
            std::fs::write(d.join(name), b"x").unwrap();
        }
        forget_small(&d);
        for name in kept {
            assert!(!d.join(name).exists(), "{name} is fetched again");
        }
        for name in staying {
            assert!(d.join(name).exists(), "{name} stays");
        }
        // Only once: what is fetched after that stays.
        std::fs::write(d.join("octo-org.png"), b"x").unwrap();
        forget_small(&d);
        assert!(d.join("octo-org.png").exists());

        // A first start, with nothing kept yet, drops nothing fetched after it.
        let d = dir("fresh");
        forget_small(&d);
        std::fs::write(d.join("octo-org.png"), b"x").unwrap();
        forget_small(&d);
        assert!(d.join("octo-org.png").exists());
    }

    /// Pictures are not waited for to be on the disk: one the power went on is empty, and
    /// is fetched again, not shown as a picture or taken for "it has none".
    #[test]
    fn an_empty_picture_is_none_that_is_kept() {
        let d = dir("power");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("app-x.png"), b"").unwrap();
        assert_eq!(cached(&d, "app-x"), None);
        std::fs::write(d.join("app-x.jpg"), b"x").unwrap();
        assert_eq!(cached(&d, "app-x"), Some(Some(d.join("app-x.jpg"))));
        std::fs::write(d.join("app-x.png"), b"x").unwrap();
        assert_eq!(cached(&d, "app-x"), Some(Some(d.join("app-x.png"))));
    }
}
