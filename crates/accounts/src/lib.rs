//! Crumpet Fetch's accounts: signing in to the stores a person has accounts at, keeping
//! those sign-ins in the system's keyring, and what follows from being signed in
//! (what is owned, wishlists, how long something was played, the same library on
//! every device). Built on finding (`crumpet-fetch`); installing builds on this.

pub mod amazon_account;
pub mod bundle;
pub mod epic_account;
pub mod github_login;
pub mod gog_account;
pub mod gog_keys;
pub mod gog_played;
pub mod handoff;
pub mod my_games;
pub mod price_watch;
pub mod sealed;
pub mod secrets;
pub mod steam_account;
pub mod steam_played;
pub mod steam_qr;
pub mod sync;
pub mod window;
pub mod wishlist;
