//! Playing sound: what `crumpet_fetch::listen` finds, radio stations and podcasts, and as
//! well a file or whatever else a client can open ([`From`]).
//!
//! A client makes a [`Player`], tells it what to do ([`Do`]) and is told what goes on
//! ([`Now`]). It draws that as it likes: there is no interface code here.
//!
//! ```no_run
//! use crumpet_fetch_listen::{Do, From, Item, Player};
//! # fn it(http: std::sync::Arc<dyn crumpet_fetch::http::Http>) {
//! let player = Player::start(|now| println!("{:?} at {} seconds", now.is, now.at));
//! let from = From::address(http, "https://radio.example/live", false);
//! player.ask(Do::Play(Item { from, live: true, at: 0.0 }));
//! # }
//! ```
//!
//! - `decode.rs` turns what comes over the network into samples.
//! - `player.rs` keeps some in hand, and pauses, skips and begins again.
//! - `speakers.rs` is the sound device, on a computer and on Android.

mod decode;
mod player;
mod speakers;

pub use decode::{Found, From, Reading, RATE};
pub use player::{Do, Is, Item, Now, Player};
#[cfg(target_os = "android")]
pub use speakers::on_java;
pub use speakers::{Listens, Speakers, Took, AHEAD, BLOCK};
