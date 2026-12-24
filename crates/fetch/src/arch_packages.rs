//! Arch Linux's own packages, looked up on its website, for a system that adds some of
//! them to its own (Crumpet OS). Only what Arch's makers build and sign, from `core`
//! and `extra`: nothing of the AUR, where anyone may publish.
//!
//! <https://wiki.archlinux.org/title/Official_repositories_web_interface>
//! [The answer's form is read from the website's own code (archweb, `packages/views/search.py`
//! and `packages/utils.py`); run only against made-up answers.]

use crate::error::Result;
use crate::http::{url_encode, Http};
use serde::Deserialize;

const SEARCH: &str =
    "https://archlinux.org/packages/search/json/?repo=Core&repo=Extra&arch=any&arch=x86_64&flagged=&maintainer=";

/// How many an answer holds at most (archweb's `paginate_by`): the first of them, by the
/// alphabet.
const PAGE: usize = 100;

/// How many are worth reading through.
const MOST: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchPackage {
    pub name: String,
    /// What Arch has today ("3.4.1-1"). A system made from an earlier day gets that day's.
    pub version: String,
    pub summary: String,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    results: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    pkgname: String,
    pkgver: String,
    pkgrel: String,
    #[serde(default)]
    epoch: u32,
    #[serde(default)]
    pkgdesc: Option<String>,
}

/// Is this how a package is called? The same rule as pacman's own: letters, digits and
/// `@._+-`, never beginning with a dash or a dot, which could be taken for an option
/// or a file.
pub fn is_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "@_".contains(c);
    name.len() <= 100 && name.starts_with(plain) && name.chars().all(|c| plain(c) || ".+-".contains(c))
}

/// A kernel: a system that is one image has one, and no second can be added.
fn is_kernel(name: &str) -> bool {
    matches!(name, "linux" | "linux-lts" | "linux-zen" | "linux-hardened" | "linux-rt" | "linux-rt-lts")
}

/// The packages whose name or description has these words, those called so first.
pub fn search(http: &dyn Http, words: &str) -> Result<Vec<ArchPackage>> {
    let words = words.trim().to_lowercase();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let ask = |what: &str| -> Result<Answer> {
        Ok(serde_json::from_str(&http.get(&format!("{SEARCH}&{what}={}", url_encode(&words)))?)?)
    };
    let mut answer = ask("q")?;
    // There may be more: "git" itself comes after a hundred others.
    if answer.results.len() >= PAGE && is_name(&words) && !answer.results.iter().any(|row| row.pkgname == words) {
        answer.results.extend(ask("name")?.results);
    }
    let mut found: Vec<ArchPackage> = answer
        .results
        .into_iter()
        .filter(|row| is_name(&row.pkgname) && !is_kernel(&row.pkgname))
        .map(|row| ArchPackage {
            version: match row.epoch {
                0 => format!("{}-{}", row.pkgver, row.pkgrel),
                epoch => format!("{epoch}:{}-{}", row.pkgver, row.pkgrel),
            },
            name: row.pkgname,
            summary: row.pkgdesc.unwrap_or_default(),
        })
        .collect();
    let place = |package: &ArchPackage| match package.name.as_str() {
        name if name == words => 0,
        name if name.starts_with(&words) => 1,
        name if name.contains(&words) => 2,
        _ => 3,
    };
    found.sort_by(|a, b| (place(a), a.name.len(), &a.name).cmp(&(place(b), b.name.len(), &b.name)));
    found.dedup_by(|a, b| a.name == b.name);
    found.truncate(MOST);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    /// Answers by whether the question asks for a name or for words.
    struct Site(String, &'static str);
    impl Http for Site {
        fn get(&self, url: &str) -> Result<String> {
            assert!(url.contains("repo=Core&repo=Extra"), "{url}");
            Ok(if url.contains("&name=") { self.1.to_string() } else { self.0.clone() })
        }
        fn download(
            &self,
            url: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
    }

    #[test]
    fn what_is_called_so_comes_first_and_kernels_not_at_all() {
        // A full page, all but four of them about something else.
        let others: String = (0..PAGE - 4)
            .map(|n| format!(r#"{{"pkgname":"a{n}","pkgver":"1","pkgrel":"1","pkgdesc":"Works with git"}},"#))
            .collect();
        let few = r#"
            {"pkgname":"linux","pkgver":"6.18","pkgrel":"1","epoch":0,"pkgdesc":"The kernel, kept in git"},
            {"pkgname":"cgit","pkgver":"1.2.3","pkgrel":"6","epoch":0,"pkgdesc":"A web interface"},
            {"pkgname":"antigen","pkgver":"2.2.3","pkgrel":"2","epoch":0,"pkgdesc":null},
            {"pkgname":"git-lfs","pkgver":"3.7","pkgrel":"1","epoch":2,"pkgdesc":"Large files"}]}"#;
        let named = r#"{"results":[{"pkgname":"git","pkgver":"2.52.0","pkgrel":"1","pkgdesc":"Version control"}]}"#;
        let answer = |others: &str| format!(r#"{{"version":2,"valid":true,"results":[{others}{few}"#);
        let site = Site(answer(&others), named);
        let found = search(&site, " Git ").unwrap();
        let names: Vec<&str> = found.iter().map(|package| package.name.as_str()).collect();
        assert_eq!((&names[..3], names.len()), (&["git", "git-lfs", "cgit"][..], MOST));
        assert!(!names.contains(&"linux"));
        // Fewer than a page are all there are: nothing more is asked.
        let found_few = search(&Site(answer(""), named), "git").unwrap();
        assert_eq!(found_few.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["git-lfs", "cgit", "antigen"]);
        assert_eq!((found[0].version.as_str(), found[1].version.as_str()), ("2.52.0-1", "2:3.7-1"));
        assert!(search(&site, "  ").unwrap().is_empty());
        assert!(search(&Site("<html>".to_string(), ""), "git").is_err());
    }

    #[test]
    fn a_name_is_never_an_option_a_file_or_two() {
        for name in ["htop", "gtk4", "libc++", "lib32-glibc", "7zip", "r8168-dkms", "qt6-5compat"] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "-Syu", ".hidden", "../htop", "a b", "a;b", "Htop", "a\nb"] {
            assert!(!is_name(name), "{name:?}");
        }
    }
}
