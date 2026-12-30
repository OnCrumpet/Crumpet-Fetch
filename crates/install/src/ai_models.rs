//! AI models, put where the app that runs them keeps its own, so that they are there when
//! it opens. On a computer that app is Jan (github.com/janhq/jan, Apache-2.0).
//!
//! ```text
//! <Jan's data>/llamacpp/models/<owner>/<model>_<file's name>/model.gguf   the model
//! <Jan's data>/llamacpp/models/<owner>/<model>_<file's name>/model.yml    what Jan reads of it
//! <Jan's data>/llamacpp/models/<owner>/<model>_<file's name>/.crumpet     Crumpet Market put it there
//! <Jan's data>/llamacpp/models/<owner>/<file's name>/                     one Jan fetched itself
//! ```
//!
//! The model's name is part of the folder's because its publisher may have two whose files
//! are called the same.
//!
//! Jan looks through that folder as it starts, and takes each folder with a `model.yml` for
//! a model. What the library keeps of a model is its `model.yml`.
//!
//! A model the person got in Jan themselves is theirs: it is never written over nor removed
//! (it has no `.crumpet`).
//!
//! [Read from Jan 0.8.8's source, 2026-12-29: `src-tauri/src/core/app/commands.rs` and
//! `extensions/llamacpp-extension/src/index.ts`.]

use crate::install::{journal, Dirs};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::library::InstalledApp;
use crumpet_fetch::model::Asset;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use crumpet_fetch::jan::Jan;

const LISTED: &str = "model.yml"; // (not shown)
const FILE: &str = "model.gguf"; // (not shown)
const OURS: &str = ".crumpet"; // (not shown)
/// Where Jan keeps models, in its data folder.
const MODELS: [&str; 2] = ["llamacpp", "models"]; // (not shown)

/// Where Jan keeps models: the person may have moved its data elsewhere in its settings.
fn models(jan: &Jan) -> PathBuf {
    #[derive(serde::Deserialize)]
    struct Settings {
        data_folder: PathBuf,
    }
    let said = std::fs::read_to_string(jan.own.join("settings.json")).ok(); // (not shown)
    let moved = said.and_then(|text| serde_json::from_str::<Settings>(&text).ok()).map(|said| said.data_folder);
    let data = moved.filter(|folder| folder.is_absolute()).unwrap_or_else(|| jan.own.join("data"));
    MODELS.iter().fold(data, |folder, part| folder.join(part))
}

/// The names this model's file goes by.
struct Names {
    /// Who published it.
    owner: String,
    /// The folder Jan's own download of it makes.
    jans: String,
    /// The one made here.
    ours: String,
}

/// What Jan calls the model in this file, which is also where it is among Jan's: the names
/// with nothing in them but what Jan keeps of one.
fn names(asset: &Asset) -> Option<Names> {
    let path = asset.url.strip_prefix(crumpet_fetch::source::huggingface::SITE)?;
    let mut path = path.trim_start_matches('/').split('/');
    let (owner, model) = (path.next()?, path.next()?);
    let stem = asset.name.strip_suffix(".gguf").or_else(|| asset.name.strip_suffix(".GGUF"))?;
    let kept = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let as_kept =
        |name: &str| -> String { name.chars().filter(kept).map(|c| if c == '.' { '_' } else { c }).collect() };
    let (jans, model) = (as_kept(stem), as_kept(model));
    // (A name that would lead out of the folder, or be no name.)
    let plain = |name: &str| !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| kept(&c));
    let ours = format!("{model}_{jans}");
    // (A folder's name has 255 letters at most, and Windows' whole path hardly more.)
    let fits = owner.len() <= 100 && ours.len() <= 200;
    (fits && plain(owner) && plain(&jans) && plain(&model)).then(|| Names { owner: owner.to_string(), jans, ours })
}

/// Did the person get this very model in Jan already? Its `model.yml`, where they did.
pub fn already_theirs(jan: &Jan, asset: &Asset) -> Option<PathBuf> {
    let names = names(asset)?;
    let folder = models(jan).join(&names.owner).join(&names.jans);
    let listed = folder.join(LISTED);
    let sum = asset.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    let text = std::fs::read_to_string(&listed).ok()?.to_ascii_lowercase();
    // (Another of the same name is another model: only its sum tells. Without the file it is
    // one Jan could not open.)
    (text.contains(&sum) && folder.join(FILE).is_file() && !folder.join(OURS).exists()).then_some(listed)
}

/// Can this file be kept among Jan's? Asked before it is fetched: it may be of many gigabytes.
pub(crate) fn can_be_kept(asset: &Asset) -> Result<()> {
    names(asset).map(drop).ok_or_else(cannot_be_kept)
}

fn cannot_be_kept() -> Error {
    Error::Unsupported("This model's file has a name that cannot be kept.".to_string())
}

/// Put a model that was fetched and checked among Jan's. Gives its `model.yml`, which is
/// written last: until then Jan sees nothing of it. One that was there before stays
/// as it was until the new one is whole.
pub fn put(jan: &Jan, asset: &Asset, sum: &str, file: &Path) -> Result<PathBuf> {
    let Names { owner, ours, .. } = names(asset).ok_or_else(cannot_be_kept)?;
    let owners = models(jan).join(&owner);
    // (A model in a folder of this very name that is not from here is the person's.)
    let theirs = |name: &String| {
        let folder = owners.join(name);
        !folder.join(OURS).exists() && (folder.join(LISTED).exists() || folder.join(FILE).exists())
    };
    let mut others = (2..).map(|nth| format!("{ours}_{nth}"));
    let name = Some(ours.clone()).filter(|name| !theirs(name)).or_else(|| others.find(|name| !theirs(name)));
    let name = name.expect("there is always one more"); // (not shown)
    let folder = owners.join(&name);
    let had = folder.join(LISTED).is_file();
    let placed = put_in(&folder, &format!("{}/{}/{owner}/{name}/{FILE}", MODELS[0], MODELS[1]), asset, sum, file);
    if placed.is_err() && !had {
        // (Nothing half done is left: it may be of many gigabytes.)
        clear(&folder);
    }
    placed
}

fn put_in(folder: &Path, place: &str, asset: &Asset, sum: &str, file: &Path) -> Result<PathBuf> {
    let (listed, own) = (folder.join(LISTED), folder.join(FILE));
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(OURS), "")?;
    sweep(folder);
    let size = std::fs::metadata(file)?.len();
    // (A text in quotes as JSON writes it is one in YAML too.)
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    // The same model again: what the person set for it in Jan, which is kept there, stays.
    // (Jan writes the file anew in its own way, with no quotes round the sum.)
    let same = std::fs::read_to_string(&listed).is_ok_and(|text| text.contains(sum));
    let beside = folder.join(".model.yml.coming"); // (not shown)
    if !same {
        // (`place` is from Jan's data folder, as Jan writes it: it stays true where that folder
        // is moved. With the whole path Jan would take the file for one of the person's that
        // lies elsewhere.)
        let known_as = crumpet_fetch::source::huggingface::name_at(&asset.url).unwrap_or_else(|| asset.name.clone());
        let text = format!(
            "model_path: {}\nname: {}\nsize_bytes: {size}\nmodel_sha256: {}\nmodel_size_bytes: {size}\n",
            quoted(place),
            quoted(&known_as),
            quoted(sum),
        ); // (not shown)
        std::fs::write(&beside, text)?;
    }
    // (Between two disks a file cannot be renamed.)
    if std::fs::rename(file, &own).is_err() {
        crate::install::appimage::copy_into_place(file, &own)?;
        let _ = std::fs::remove_file(file);
    }
    crumpet_fetch::library::on_disk(&own);
    if !same {
        std::fs::rename(&beside, &listed)?;
        crumpet_fetch::library::on_disk(&listed);
    }
    Ok(listed)
}

/// What a copy that was cut off left (the computer went off in the middle of it).
fn sweep(folder: &Path) {
    for left in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if left.file_name().to_string_lossy().ends_with(".coming") {
            let _ = std::fs::remove_file(left.path());
        }
    }
}

/// Take away what was put in this folder from here, and the folder where nothing else is in
/// it: what the person added to the model themselves stays.
fn clear(folder: &Path) {
    sweep(folder);
    let _ = std::fs::remove_file(folder.join(FILE));
    if folder.join(FILE).exists() {
        return; // (It is still known to be from here.)
    }
    for file in [LISTED, OURS] {
        let _ = std::fs::remove_file(folder.join(file));
    }
    // (The owner's too.)
    if std::fs::remove_dir(folder).is_ok() {
        let _ = folder.parent().map(std::fs::remove_dir);
    }
}

/// Is this what the library keeps of an AI model? (Whether it is there still or not.)
pub fn is_model(path: &Path) -> bool {
    let above = |up: usize| path.ancestors().nth(up).and_then(|folder| folder.file_name());
    path.file_name().is_some_and(|name| name == LISTED)
        && above(3).is_some_and(|name| name == MODELS[1])
        && above(4).is_some_and(|name| name == MODELS[0])
}

/// How much room a model takes, by its `model.yml`.
pub fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path.with_file_name(FILE)).map_or(0, |file| file.len())
}

/// Is this a model Crumpet Market put there, and is it there still?
pub fn is_ours(path: &Path) -> bool {
    is_model(path) && path.with_file_name(OURS).is_file() && path.with_file_name(FILE).exists()
}

/// Where the same model is in the Jan that is here now, where that is another place: Jan
/// copies all it has when the person moves its data to another folder.
fn moved_to(dirs: &Dirs, path: &Path) -> Option<PathBuf> {
    let folder = path.parent().filter(|_| is_model(path))?;
    let place = Path::new(folder.parent()?.file_name()?).join(folder.file_name()?).join(LISTED);
    Some(models(&Jan::here(dirs)?).join(place)).filter(|now| !same_file(now, path))
}

/// The model the library has at `path`, where it is now. `None`: it is not here any more.
pub fn find(dirs: &Dirs, path: &Path) -> Option<PathBuf> {
    let there = |path: &PathBuf| is_model(path) && path.is_file();
    Some(path.to_path_buf()).filter(there).or_else(|| moved_to(dirs, path).filter(there))
}

/// Do both lead to one file? The same one can be reached under two names: through a link,
/// or in capital letters on a Windows or a Mac. Where a disk does not say (some of memory or
/// on a network do not) two that are there count as one: nothing is deleted on a guess.
pub(crate) fn same_file(one: &Path, other: &Path) -> bool {
    one == other
        || match (std::fs::canonicalize(one), std::fs::canonicalize(other)) {
            (Ok(one), Ok(other)) => one == other,
            _ => one.exists() && other.exists(),
        }
}

/// Where a model that was put at `path` from here is now: there, where Jan has it since the
/// person moved its data, or in both.
pub(crate) fn places(dirs: &Dirs, path: &Path) -> Vec<PathBuf> {
    [moved_to(dirs, path), Some(path.to_path_buf())].into_iter().flatten().filter(|path| is_ours(path)).collect()
}

/// All the places where Crumpet Market has a model for this entry of the library: where it
/// put it, where Jan has it since, and one before it that would not go.
pub fn placed_for(dirs: &Dirs, entry: &InstalledApp) -> Vec<PathBuf> {
    let own = entry.path.as_deref().filter(|_| entry.store_managed).map(PathBuf::from);
    let all = own.into_iter().chain(entry.left_behind.iter().map(PathBuf::from));
    all.flat_map(|path| places(dirs, &path)).collect()
}

/// Is any model that Crumpet Market put on this device for this entry still here?
pub fn still_here(dirs: &Dirs, entry: &InstalledApp) -> bool {
    !placed_for(dirs, entry).is_empty()
}

/// Remove a model Crumpet Market put there. Whether it went: one the person got themselves
/// stays. One that cannot be removed (Windows keeps a file that is open) stays whole, and
/// [`is_ours`] still.
pub fn remove(path: &Path) -> bool {
    let Some(folder) = path.parent().filter(|folder| is_model(path) && folder.join(OURS).is_file()) else {
        return false;
    };
    // (First the model itself, which is all of its size: whether that goes decides.)
    let own = folder.join(FILE);
    if let Err(e) = std::fs::remove_file(&own) {
        if own.exists() {
            journal::note(format!("Not removed: {e}")); // (not shown)
            return false;
        }
    }
    clear(folder);
    true
}

/// What opens a model: the app that runs it.
pub(crate) fn opener(dirs: &Dirs) -> Result<(PathBuf, Vec<OsString>)> {
    Jan::here(dirs).map(|jan| jan.start).ok_or_else(|| {
        Error::NotFound("Jan is not on this device any more. Install the model again to get it back.".to_string())
    })
}

#[cfg(test)]
mod tests;
