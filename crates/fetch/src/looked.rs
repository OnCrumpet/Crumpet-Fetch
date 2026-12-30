//! What was seen in an app's file when it was last fetched to this device: who signed it
//! and which trackers are in it. Installing looks (`crumpet-fetch-install`), the app's
//! page shows it (see [`crate::meta`]), and nobody is asked or told.

use crate::trackers::Trackers;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looked {
    /// The file's name and address, and the SHA-256 of what came.
    pub file: String,
    pub url: String,
    pub sha256: String,
    /// How long it is.
    pub size: u64,
    /// The day it was looked at: `2026-12-29`.
    pub date: String,
    /// Who signed it, where this system can tell: a Windows program, on Windows.
    pub signature: Option<Signature>,
    /// The trackers in it, for an Android app.
    pub trackers: Option<Trackers>,
}

/// What Windows says of the signature in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Signature {
    /// Signed by this maker, whom an authority Windows trusts has checked, and not
    /// changed since.
    By(String),
    /// Signed, by a name nobody Windows trusts stands for (or that did once).
    Unproven(String),
    None,
    /// Changed after it was signed.
    Broken(String),
}

/// The file an app's record is in. `meta` is the folder what is borrowed is kept in.
fn file_of(meta: &Path, app: &str) -> PathBuf {
    crate::meta::record_file(&meta.join("looked"), app)
}

/// Keep what was seen of `app`'s file. `cache` is Crumpet's cache folder ([`crate::dirs`]).
pub fn keep(cache: &Path, app: &str, looked: &Looked) {
    crate::meta::write_whole(&file_of(&crate::meta::folder(cache), app), looked);
}

/// What was seen of `app`'s last file is not true of the one that came now.
pub fn forget(cache: &Path, app: &str) {
    let _ = std::fs::remove_file(file_of(&crate::meta::folder(cache), app));
}

/// What was seen of `app`'s file, if it was ever fetched here.
pub(crate) fn kept(meta: &Path, app: &str) -> Option<Looked> {
    serde_json::from_slice(&std::fs::read(file_of(meta, app)).ok()?).ok()
}
