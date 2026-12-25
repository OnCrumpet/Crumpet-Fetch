//! Links that name a repository to add, as F-Droid's clients read them.
//!
//! * `fdroidrepos://host/path?fingerprint=<64 hex>`: the same address over https.
//! * `fdroidrepo://…`: the same over plain http (which Crumpet only fetches from the
//!   person's own network, or once they have said so: see `crate::http`).
//! * `https://fdroid.link/#https://host/path?fingerprint=…`: the address after `#`.
//! * `https://host/fdroid/repo?fingerprint=…`: the address itself.
//!
//! The fingerprint is the SHA-256 of the certificate the repository signs with. A
//! link that carries one pins the repository to it; one that does not leaves the
//! key the repository shows the first time to be trusted, which the person is told.
//!
//! The rules are those of `RepoUriGetter` in F-Droid's client
//! (<https://gitlab.com/fdroid/fdroidclient/-/blob/master/libs/database/src/main/java/org/fdroid/repo/RepoUriGetter.kt>):
//! the scheme in any case; the parameter as `fingerprint` or `FINGERPRINT`; a user
//! name and password in the address left out; the query and what follows `#`
//! dropped; and a path that does not already end in `repo` or `archive` completed
//! (`/fdroid` gets `/repo`, anything else `/fdroid/repo`).
//!
//! Two things are stricter here. A fingerprint that is not 64 hex digits makes the
//! link no link, where the client would carry it along. And a plain `https://`
//! address counts only if it carries a fingerprint or ends in `/fdroid/repo` or
//! `/fdroid/archive`: this is read from what people paste into a search, and most
//! addresses pasted there are not repositories. A repository protected by a
//! password is not supported: the name and password in a link are not used.

/// A repository a link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Where it is, without a trailing `/`.
    pub address: String,
    /// The fingerprint the link gives, as 64 lower-case hex digits.
    pub fingerprint: Option<String>,
}

/// Understand a pasted or opened link. `None` for anything that is not one.
pub fn parse(input: &str) -> Option<Link> {
    let input = input.trim();
    if input.is_empty() || input.len() > 1000 || input.contains(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = input.split_once("://")?;
    let (address, sure) = match scheme.to_ascii_lowercase().as_str() {
        "fdroidrepos" => (format!("https://{rest}"), true),
        "fdroidrepo" => (format!("http://{rest}"), true),
        "https" | "http" => {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            match rest.split_once('#') {
                // Everything after the `#` is the repository's own address.
                Some((_, inner)) if host == "fdroid.link" => {
                    let inner = inner.to_string();
                    let has_scheme = inner.starts_with("https://") || inner.starts_with("http://");
                    (if has_scheme { inner } else { return None }, true)
                }
                _ => (format!("{}://{rest}", scheme.to_ascii_lowercase()), false),
            }
        }
        _ => return None,
    };
    let (scheme, rest) = address.split_once("://")?;
    let rest = rest.split('#').next().unwrap_or("");
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let said = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
    let fingerprint = match said("fingerprint").or_else(|| said("FINGERPRINT")) {
        Some(said) => Some(super::jar::fingerprint(said.trim())?),
        None => None,
    };
    let (authority, path) = place.split_once('/').unwrap_or((place, ""));
    // A name and password in the address are not carried along.
    let host = authority.rsplit('@').next().unwrap_or("");
    let host_ok = host.contains('.') || host.starts_with("localhost") || host.starts_with('[');
    if !host_ok || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']')) {
        return None;
    }
    let path = path.trim_end_matches('/');
    if !path.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\')) || path.contains("..") {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    if !sure && fingerprint.is_none() && !(lower.ends_with("fdroid/repo") || lower.ends_with("fdroid/archive")) {
        return None;
    }
    let path = if lower.ends_with("repo") || lower.ends_with("archive") {
        path.to_string()
    } else if lower.ends_with("fdroid") {
        format!("{path}/repo")
    } else if path.is_empty() {
        "fdroid/repo".to_string()
    } else {
        format!("{path}/fdroid/repo")
    };
    let address = format!("{scheme}://{}/{path}", host.to_ascii_lowercase());
    crate::source::own::valid_address(&address).then_some(Link { address, fingerprint })
}

/// A short name for a repository the person adds, for app ids and its folder: from
/// its host, with the start of its fingerprint so that two on one host differ.
pub fn id_for(address: &str, fingerprint: &str) -> String {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest).split('/').next().unwrap_or("");
    let host = host.trim_start_matches("www.").trim_start_matches("fdroid.");
    let name: String = crate::source::own::slug(host).chars().take(24).collect();
    format!("{}-{}", name.trim_end_matches('-'), fingerprint.get(..6).unwrap_or("000000"))
}

/// The same with the whole of its address in it, for one whose short name another
/// repository of the person's has.
pub fn longer_id_for(address: &str, fingerprint: &str) -> String {
    use sha2::{Digest, Sha256};
    let whole = Sha256::digest(address.trim_end_matches('/').as_bytes());
    format!("{}-{}", id_for(address, fingerprint), &crate::http::hex(&whole)[..8])
}
