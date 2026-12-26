//! Teacake (github.com/AndrewGBest/teacake, GPL-3.0-or-later): the program that runs
//! Android apps on Linux. It is fetched from its makers and run as a program of its own;
//! none of its code is here. What it is fetched for, and how it is told what to do, is in
//! Crumpet Fetch's installer.

use crate::platform::Arch;

/// A version of Teacake that Crumpet goes with, for one kind of processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub version: &'static str,
    /// Its archive (`teacake-<version>-<processor>.tar.gz`).
    pub url: &'static str,
    pub sha256: &'static str,
}

/// The one to fetch on a computer that has none. Always one that was tried with Crumpet,
/// never "the newest".
///
/// [None yet: on 2026-12-26 Teacake had published no version. Until one is written here,
/// only a computer that has Teacake already is offered Android apps.]
pub fn release(_arch: Arch) -> Option<Release> {
    None
}
