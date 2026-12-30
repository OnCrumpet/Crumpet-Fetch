//! Crumpet Fetch's accounts: signing in to the stores a person has accounts at, keeping
//! those sign-ins in the system's keyring, and what follows from being signed in
//! (what is owned, wishlists, how long something was played, the same library on
//! every device). Built on finding (`crumpet-fetch`); installing builds on this.

pub mod amazon_account;
pub mod book_server;
pub mod bundle;
pub mod epic_account;
pub mod github_login;
pub mod gog_account;
pub mod gog_keys;
pub mod gog_played;
pub mod handoff;
pub mod media_server;
pub mod my_games;
pub mod phone;
pub mod price_watch;
pub mod sealed;
pub mod secrets;
pub mod steam_account;
pub mod steam_key;
pub mod steam_played;
pub mod steam_qr;
pub mod store_account;
pub mod sync;
pub mod window;
pub mod wishlist;

/// Will this pass by itself: no network for a moment, or a server with a problem of its
/// own? Somebody approving a sign-in on their phone meanwhile is waited for all the same.
fn passing(error: &crumpet_fetch::Error) -> bool {
    use crumpet_fetch::Error;
    matches!(error, Error::Network(_) | Error::Status { code: 429 | 500..=599, .. })
}
