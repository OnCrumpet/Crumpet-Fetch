//! Crumpet's server, and where it is.
//!
//! Some of what a client shows is only given out to somebody with a key that has to stay
//! secret, which one in an app does not. A small server (`server/` in this repository) has
//! those keys and passes the questions on. Everything else works without it: where there is
//! none, or the person switched it off, what needs it is not offered.

use crate::http::is_local;

/// Crumpet's own server. Empty until there is one: then nobody is asked, unless the
/// person gives the address of their own. (Whoever fills it in also changes what a client
/// says of servers: Crumpet Market tells people that it has none.)
pub const ADDRESS: &str = "";

/// The address to ask: the person's own if they gave one that can be used, else
/// Crumpet's. None where there is neither.
pub fn chosen(own: &str) -> Option<String> {
    let own = own.trim();
    if own.is_empty() {
        return (!ADDRESS.is_empty()).then(|| ADDRESS.to_string());
    }
    address(own)
}

/// A server's address as typed, made whole: https, or http on the person's own network.
/// None where it is no such address.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let whole = match typed.split_once("://") {
        Some(_) => typed.to_string(),
        None if is_local(typed) => format!("http://{typed}"),
        None => format!("https://{typed}"),
    };
    let bare = whole.trim_end_matches('/');
    let whole = if bare.ends_with(':') { whole } else { bare.to_string() };
    let (scheme, rest) = whole.split_once("://")?;
    let fits = match scheme {
        "https" => true,
        "http" => is_local(&whole),
        _ => false,
    };
    let plain = !rest.is_empty()
        && !rest.starts_with(['/', ':'])
        && !rest.contains(['?', '#', '@', '\\'])
        && !rest.chars().any(|c| c.is_whitespace() || c.is_control());
    (fits && plain).then_some(whole)
}

#[cfg(test)]
mod tests;
