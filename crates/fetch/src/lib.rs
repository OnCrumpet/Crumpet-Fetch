//! Crumpet Fetch, finding: everything about software on this device that needs no
//! interface and installs nothing. Accounts (`crumpet-fetch-accounts`) and installing
//! (`crumpet-fetch-install`) build on it.
//!
//! * [`platform`] – what machine are we running on?
//! * [`asset`]    – what is a release file (`foo-x86_64.AppImage`) built for?
//! * [`compat`]   – does that file work on this machine, and how well?
//! * [`source`]   – where apps come from (GitHub Releases, the AUR, ...)
//! * [`index`]    – the starter list bundled for the Discover page
//! * [`fdroid`]   – F-Droid-format repositories: the signed list, read and kept
//! * [`stores`]   – adding other people's stores: what a pasted address leads to
//! * [`catalog`]  – glue: browse / search / details, filtered to this machine
//! * [`addons`]   – what is added to a game, and where a list shows it
//! * [`categories`] – the kinds of app there are: video, music, games, office, ...
//! * [`icons`]    – app pictures, fetched from the source and cached
//! * [`memory`]   – how much memory there is, and whether an AI model fits in it
//! * [`plan`]     – what installing a given file would mean on this machine
//! * [`retro`]    – the person's own files of games for older consoles, and RetroArch
//! * [`reviewing`] – writing a review, and the places that take one
//! * [`elsewhere`] – games that other programs on this device installed, and starting them
//! * [`region`]   – which country's prices to ask a store for
//! * [`library`]  – what the person has and has marked, shared by every client
//! * [`listings`] – physical copies for sale: games, films and records, from shops
//! * [`live`]     – who is streaming a game right now, on Twitch and Kick
//! * [`videos`]   – an app's newest videos on YouTube, from its own or its maker's channel
//! * [`server`]   – Crumpet's server, which has the keys an app cannot keep, and where it is
//! * [`makers`]   – `crumpet.json`, what an app's makers say of it in their project
//! * [`marks`]    – what a store ticks off on a game's page: accessibility, sound, controllers
//! * [`needs`]    – what a game asks of a computer, held against [`computer`], this one
//! * [`meta`]     – what other places know of an app (Wikidata, Wikipedia, OSV.dev, ...)
//! * [`listen`]   – radio stations and podcasts
//! * [`openpgp`]  – is a maker's list of checksums signed by that maker?
//! * [`trackers`] – trackers in Android apps, by Exodus Privacy's list
//! * [`version`]  – is this release newer than the installed one?
//! * [`demo`]     – fictional offline catalog for demos and tests

pub mod absent;
pub mod account;
pub mod achievements;
pub mod addons;
pub mod advice;
pub mod agreements;
pub mod alike;
pub mod alternatives;
pub mod anticheat;
pub mod apk;
pub mod appstream;
pub mod arch_packages;
pub mod archive;
pub mod asset;
pub mod b64;
pub mod bbcode;
pub mod browser_profiles;
mod built_in;
pub mod catalog;
pub mod categories;
pub mod cautions;
pub mod charts;
pub mod compare;
pub mod compat;
pub mod computer;
pub mod declined;
pub mod demo;
pub mod dirs;
pub mod elsewhere;
pub mod error;
pub mod essentials;
pub mod fdroid;
pub mod found;
pub mod games;
pub mod giveaways;
pub mod gog_titles;
pub mod guard;
pub mod handheld;
pub mod http;
pub mod icons;
pub mod index;
pub mod indexers;
pub mod jan;
pub mod launchers;
pub mod library;
pub mod listen;
pub mod listings;
pub mod live;
pub mod looked;
pub mod made;
pub mod makers;
pub mod marks;
pub mod memory;
pub mod merge;
pub mod meta;
pub mod model;
pub mod moved;
pub mod needs;
pub mod news;
pub mod official;
pub mod open_engines;
pub mod openpgp;
pub(crate) mod owned_names;
pub mod parental;
pub mod phoneapps;
pub mod picks;
pub mod plan;
pub mod platform;
pub mod plugins;
pub mod published;
pub mod rank;
pub mod ratings;
pub mod recipe;
pub mod refine;
pub mod region;
pub mod related;
pub mod report;
pub mod retro;
pub mod reviewing;
pub mod runrecipe;
pub mod safety;
pub mod screenshots;
pub mod server;
pub mod servers;
pub(crate) mod several;
pub mod shelves;
pub mod similar;
pub mod source;
pub mod spelling;
pub(crate) mod sqlite;
pub mod standing;
pub mod steam_titles;
pub mod stores;
pub mod switches;
pub mod tagged;
pub mod tags;
pub mod taste;
pub mod teacake;
pub mod tested;
pub mod themes;
pub mod told;
pub mod torrent;
pub mod torrent_match;
pub mod torrent_search;
pub mod trackers;
pub mod troubles;
pub mod turn;
pub mod version;
pub mod videos;
pub mod windows_arm;
#[cfg(any(feature = "net", test))]
mod withdrawn;

pub use catalog::Catalog;
pub use error::{Error, Result};
pub use platform::Platform;
