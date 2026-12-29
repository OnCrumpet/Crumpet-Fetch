//! AI models, put where the app that runs them keeps its own, so that they are there when
//! it opens. On a computer that app is Jan (github.com/janhq/jan, Apache-2.0).
//!
//! ```text
//! <Jan's data>/llamacpp/models/<owner>/<file's name>/model.gguf   the model
//! <Jan's data>/llamacpp/models/<owner>/<file's name>/model.yml    what Jan reads of it
//! <Jan's data>/llamacpp/models/<owner>/<file's name>/.crumpet     Crumpet Market put it there
//! ```
//!
//! Jan looks through that folder as it starts, and takes each folder with a `model.yml` for
//! a model. Where it is and what is in it is as Jan's own download makes it, so Jan's list
//! of models shows it as there. What the library keeps of a model is its `model.yml`.
//!
//! A model the person got in Jan themselves is theirs: it is never written over nor removed
//! (it has no `.crumpet`).
//!
//! [Read from Jan 0.8.8's source, 2026-12-29: `src-tauri/src/core/app/commands.rs` and
//! `extensions/llamacpp-extension/src/index.ts`.]

use crate::install::{journal, Dirs};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::model::Asset;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Jan's name to Flatpak.
pub const JAN: &str = "ai.jan.Jan"; // (not shown)

const LISTED: &str = "model.yml"; // (not shown)
const FILE: &str = "model.gguf"; // (not shown)
const OURS: &str = ".crumpet"; // (not shown)
/// Where Jan keeps models, in its data folder.
const MODELS: [&str; 2] = ["llamacpp", "models"]; // (not shown)

/// Jan on this device: where it keeps its things, and what starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jan {
    /// The folder with its settings and, unless they say another, its data: `…/Jan`.
    own: PathBuf,
    start: (PathBuf, Vec<OsString>),
}

impl Jan {
    /// Where it is, if it is here.
    pub fn here(dirs: &Dirs) -> Option<Jan> {
        let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home = set("HOME").or_else(|| set("USERPROFILE"))?;
        match std::env::consts::OS {
            "macos" => {
                let app = [PathBuf::from("/Applications/Jan.app"), home.join("Applications/Jan.app")];
                let app = app.into_iter().find(|app| app.is_dir())?;
                let start = (PathBuf::from("open"), vec!["-a".into(), app.into()]); // (not shown)
                let own = home.join("Library/Application Support/Jan"); // (not shown)
                Some(Jan { own, start })
            }
            // [Where its two installers put it, as the tool that builds them does by
            // itself; not seen on a Windows.]
            "windows" => {
                let folders = [
                    set("LOCALAPPDATA").map(|folder| folder.join("Jan")),
                    set("LOCALAPPDATA").map(|folder| folder.join("Programs").join("Jan")),
                    set("ProgramFiles").map(|folder| folder.join("Jan")),
                ];
                let program = folders.into_iter().flatten().map(|folder| folder.join("Jan-Desktop.exe")); // (not shown)
                let program = program.into_iter().find(|program| program.is_file())?;
                Some(Jan { own: set("APPDATA")?.join("Jan"), start: (program, Vec::new()) })
            }
            _ => Jan::on_linux(dirs, &home),
        }
    }

    /// From Flathub, or its own package.
    fn on_linux(dirs: &Dirs, home: &Path) -> Option<Jan> {
        if crumpet_fetch::source::flathub::is_installed(&dirs.flatpak_roots, JAN) {
            let own = home.join(".var/app").join(JAN).join("data/Jan"); // (not shown)
            let start = (dirs.flatpak.clone(), vec!["run".into(), JAN.into()]); // (not shown)
            return Some(Jan { own, start });
        }
        let program = dirs.programs.iter().map(|folder| folder.join("Jan-Desktop")).find(|file| file.is_file())?; // (not shown)
                                                                                                                  // (Beside the menu's entries: the person's own folder for what programs keep.)
        let own = dirs.menu.parent()?.join("Jan");
        Some(Jan { own, start: (program, Vec::new()) })
    }

    /// Where it keeps models: the person may have moved its data elsewhere in its settings.
    fn models(&self) -> PathBuf {
        #[derive(serde::Deserialize)]
        struct Settings {
            data_folder: PathBuf,
        }
        let said = std::fs::read_to_string(self.own.join("settings.json")).ok(); // (not shown)
        let moved = said.and_then(|text| serde_json::from_str::<Settings>(&text).ok()).map(|said| said.data_folder);
        let data = moved.filter(|folder| folder.is_absolute()).unwrap_or_else(|| self.own.join("data"));
        MODELS.iter().fold(data, |folder, part| folder.join(part))
    }
}

/// What Jan calls the model in this file, which is also where it is among Jan's: whose it
/// is, and the file's name with nothing in it but what Jan keeps of one.
fn name_in_jan(asset: &Asset) -> Option<(String, String)> {
    let path = asset.url.strip_prefix(crumpet_fetch::source::huggingface::SITE)?;
    let owner = path.trim_start_matches('/').split('/').next()?;
    let stem = asset.name.strip_suffix(".gguf").or_else(|| asset.name.strip_suffix(".GGUF"))?;
    let kept = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let stem: String = stem.chars().filter(kept).map(|c| if c == '.' { '_' } else { c }).collect();
    // (A name that would lead out of the folder, or be no name.)
    let plain = |name: &str| !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| kept(&c));
    (plain(owner) && plain(&stem)).then(|| (owner.to_string(), stem))
}

fn in_jan(asset: &Asset) -> Result<(String, String)> {
    name_in_jan(asset)
        .ok_or_else(|| Error::Unsupported("This model's file has a name that cannot be kept.".to_string()))
}

/// Where this model is, or will be, among Jan's.
fn folder_for(jan: &Jan, asset: &Asset) -> Result<PathBuf> {
    in_jan(asset).map(|(owner, name)| jan.models().join(owner).join(name))
}

/// Did the person get this very model in Jan already? Its `model.yml`, where they did.
pub fn already_theirs(jan: &Jan, asset: &Asset) -> Option<PathBuf> {
    let folder = folder_for(jan, asset).ok()?;
    let listed = folder.join(LISTED);
    (listed.is_file() && !folder.join(OURS).exists()).then_some(listed)
}

/// Put a model that was fetched and checked among Jan's. Gives its `model.yml`, which is
/// written last: until then Jan sees nothing of it.
pub fn put(jan: &Jan, asset: &Asset, sum: &str, file: &Path) -> Result<PathBuf> {
    let (owner, name) = in_jan(asset)?;
    let folder = jan.models().join(&owner).join(&name);
    let (listed, own) = (folder.join(LISTED), folder.join(FILE));
    if already_theirs(jan, asset).is_some() {
        return Err(Error::Unsupported("Jan has this model already.".to_string()));
    }
    std::fs::create_dir_all(&folder)?;
    let _ = std::fs::remove_file(&listed);
    std::fs::write(folder.join(OURS), "")?;
    // (Between two disks a file cannot be renamed.)
    if std::fs::rename(file, &own).is_err() {
        crate::install::appimage::copy_into_place(file, &own)?;
        let _ = std::fs::remove_file(file);
    }
    crumpet_fetch::library::on_disk(&own);
    let size = std::fs::metadata(&own)?.len();
    // (A text in quotes as JSON writes it is one in YAML too.)
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    // (From Jan's data folder, as Jan writes it: it stays true where that folder is moved. With
    // the whole path Jan would take the file for one of the person's that lies elsewhere.)
    let place = format!("{}/{}/{owner}/{name}/{FILE}", MODELS[0], MODELS[1]);
    let known_as = crumpet_fetch::source::huggingface::name_at(&asset.url).unwrap_or(name);
    let text = format!(
        "model_path: {}\nname: {}\nsize_bytes: {size}\nmodel_sha256: {}\nmodel_size_bytes: {size}\n",
        quoted(&place),
        quoted(&known_as),
        quoted(sum),
    ); // (not shown)
    let beside = folder.join(".model.yml.coming"); // (not shown)
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, &listed)?;
    crumpet_fetch::library::on_disk(&listed);
    Ok(listed)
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

/// Remove a model Crumpet Market put there. Whether it went: one the person got themselves
/// stays.
pub fn remove(path: &Path) -> bool {
    let Some(folder) = path.parent().filter(|folder| is_model(path) && folder.join(OURS).is_file()) else {
        return false;
    };
    // (First what Jan knows it by, so that half a model is never offered there.)
    let _ = std::fs::remove_file(path);
    let gone = std::fs::remove_dir_all(folder);
    if let Err(e) = &gone {
        journal::note(format!("Not removed: {e}")); // (not shown)
    }
    // The owner's folder, where nothing else is in it.
    let _ = folder.parent().map(std::fs::remove_dir);
    gone.is_ok()
}

/// What opens a model: the app that runs it.
pub(crate) fn opener() -> Result<(PathBuf, Vec<OsString>)> {
    Jan::here(&Dirs::for_current_user()).map(|jan| jan.start).ok_or_else(|| {
        Error::NotFound("Jan is not on this device any more. Install the model again to get it back.".to_string())
    })
}

#[cfg(test)]
mod tests;
