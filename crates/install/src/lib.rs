//! Crumpet Fetch's installing: carrying out what finding (`crumpet-fetch`) planned.
//! Fetching a file and placing it, handing it to the system's package manager,
//! updating and removing, Windows programs on Linux, the system's own updates, and
//! the torrent client. Uses the person's sign-ins (`crumpet-fetch-accounts`) where
//! a store asks for one.

pub mod addons;
pub mod ai_models;
pub mod carry;
pub mod community;
pub mod cores;
pub mod extensions;
pub mod first;
pub mod galaxy;
pub mod gog_play;
pub mod gog_saves;
pub mod install;
pub mod legendary;
pub mod needs;
pub mod new_system;
pub mod nile;
pub mod openh264;
pub mod os;
pub mod protons;
pub mod qbittorrent;
pub mod running;
pub mod said;
pub mod servers;
mod side_program;
pub mod sign_in;
pub mod storage;
pub mod take_away;
pub mod teacake;
#[cfg(all(test, unix))]
mod test_program;
#[cfg(feature = "torrents")]
pub mod torrent_client;
pub mod try_system;
pub mod turns;
pub mod umu;
pub mod winrun;
