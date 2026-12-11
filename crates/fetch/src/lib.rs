//! Crumpet Fetch, finding: everything about software on this device that needs no
//! interface and installs nothing. Accounts (`crumpet-fetch-accounts`) and installing
//! (`crumpet-fetch-install`) build on it.
//!
//! * [`platform`] – what machine are we running on?
//! * [`asset`]    – what is a release file (`foo-x86_64.AppImage`) built for?
//! * [`compat`]   – does that file work on this machine, and how well?
//! * [`source`]   – where apps come from (GitHub Releases, the AUR, ...)
//! * [`index`]    – the starter list bundled for the Discover page
//! * [`catalog`]  – glue: browse / search / details, filtered to this machine
//! * [`categories`] – the kinds of app there are: video, music, games, office, ...
//! * [`icons`]    – app pictures, fetched from the source and cached
//! * [`plan`]     – what installing a given file would mean on this machine
//! * [`reviewing`] – writing a review, and the places that take one
//! * [`region`]   – which country's prices to ask a store for
//! * [`library`]  – what the person has and has marked, shared by every client
//! * [`state`]    – a store's settings beside that library, stored locally
//! * [`version`]  – is this release newer than the installed one?
//! * [`demo`]     – fictional offline catalog for demos and tests

pub mod account;
pub mod achievements;
pub mod advice;
pub mod agreements;
pub mod alike;
pub mod anticheat;
pub mod appstream;
pub mod archive;
pub mod asset;
pub mod bbcode;
pub mod catalog;
pub mod categories;
pub mod compat;
pub mod demo;
pub mod dirs;
pub mod error;
pub mod essentials;
pub mod found;
pub mod gog_titles;
pub mod guard;
pub mod handoff;
pub mod http;
pub mod icons;
pub mod index;
pub mod indexers;
pub mod library;
pub mod merge;
pub mod model;
pub mod moved;
pub mod parental;
pub mod plan;
pub mod platform;
#[cfg(all(feature = "net", target_os = "linux"))]
pub mod provenance;
pub mod rank;
pub mod ratings;
pub mod recipe;
pub mod refine;
pub mod region;
pub mod related;
pub mod report;
pub mod reviewing;
pub mod room;
pub mod runrecipe;
pub mod safety;
pub mod screenshots;
pub mod similar;
pub mod source;
pub mod spelling;
pub mod state;
pub mod torrent;
pub mod torrent_search;
pub mod translate;
pub mod version;
pub mod video;

pub use catalog::Catalog;
pub use error::{Error, Result};
pub use platform::Platform;
