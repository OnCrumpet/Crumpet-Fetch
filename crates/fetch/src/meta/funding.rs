//! Where a project takes money: the pages its makers name in its `FUNDING.yml`, the file
//! GitHub shows a "Sponsor" button for.
//!
//! * `GET https://raw.githubusercontent.com/{owner}/{repo}/HEAD/.github/FUNDING.yml`, and
//!   where the project has none, the same file in its owner's `.github` project, which
//!   stands for all of theirs. 404 where there is neither.
//!
//! The names of the places are GitHub's:
//! <https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/displaying-a-sponsor-button-in-your-repository>.
//! Only places that take money by a web page are read, and only `https` addresses.
//!
//! [Run against raw.githubusercontent.com on 2026-12-29 for Godot (its owner's file),
//! RetroArch, Heroic Games Launcher, Ventoy and NewPipe.]

use super::{Credit, Ids, Licence};
use crate::appstream::yaml::{self, Node};
use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};

const RAW: &str = "https://raw.githubusercontent.com";

/// More than this many buttons would be a page of its own.
const AT_MOST: usize = 6;

/// GitHub's own example is 700 letters long. A file far beyond that is no list of links,
/// and is not worth the time it takes to read.
const LONGEST: usize = 16 * 1024;

/// It is the project's own file: nothing is lent by anybody else.
const THEIR_OWN: Licence = Licence { name: "", link: "" };

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Funding {
    /// In the order its makers wrote them.
    pub ways: Vec<Way>,
    pub credit: Credit,
}

/// One page that takes money for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    /// The place, by its own name ("GitHub Sponsors", "Patreon"), or the address's host
    /// for a page of the makers' own.
    pub place: String,
    pub link: String,
}

/// GitHub's word for each place, what the place calls itself, and what its pages'
/// addresses begin with.
const PLACES: [(&str, &str, &str); 13] = [
    ("github", "GitHub Sponsors", "https://github.com/sponsors/"), // (not shown)
    ("open_collective", "Open Collective", "https://opencollective.com/"), // (not shown)
    ("liberapay", "Liberapay", "https://liberapay.com/"),
    ("patreon", "Patreon", "https://www.patreon.com/"),
    ("ko_fi", "Ko-fi", "https://ko-fi.com/"),
    ("buy_me_a_coffee", "Buy Me a Coffee", "https://buymeacoffee.com/"), // (not shown)
    ("polar", "Polar", "https://polar.sh/"),
    ("thanks_dev", "thanks.dev", "https://thanks.dev/"),
    ("tidelift", "Tidelift", "https://tidelift.com/funding/github/"),
    ("issuehunt", "IssueHunt", "https://issuehunt.io/r/"),
    ("community_bridge", "LFX Crowdfunding", "https://funding.communitybridge.org/projects/"), // (not shown)
    ("lfx_crowdfunding", "LFX Crowdfunding", "https://crowdfunding.lfx.linuxfoundation.org/projects/"), // (not shown)
    ("custom", "", ""),
];

/// What the project takes money by, or `None` where it is not on GitHub or names nothing.
pub fn fetch(http: &dyn Http, ids: &Ids) -> Result<Option<Funding>> {
    let Some((code, matched)) = &ids.repository else { return Ok(None) };
    let Some(project) = code.strip_prefix("https://github.com/") else { return Ok(None) };
    let Some((owner, _)) = project.split_once('/') else { return Ok(None) };
    // (`HEAD`: whatever the project calls its main branch.)
    let places = [
        (project.to_string(), ".github/FUNDING.yml"),
        (format!("{owner}/.github"), ".github/FUNDING.yml"),
        (format!("{owner}/.github"), "FUNDING.yml"),
    ];
    for (project, file) in places {
        let text = match super::get(http, &format!("{RAW}/{project}/HEAD/{file}")) {
            Ok(text) => text,
            Err(Error::NotFound(_)) => continue,
            Err(e) => return Err(e),
        };
        // (A file that names nothing says so: its owner's does not stand in for it.)
        let ways = read(&text);
        let page = format!("https://github.com/{project}/blob/HEAD/{file}");
        let credit = Credit::new("GitHub", page, THEIR_OWN, *matched);
        return Ok((!ways.is_empty()).then_some(Funding { ways, credit }));
    }
    Ok(None)
}

/// The pages a `FUNDING.yml` names.
pub fn read(text: &str) -> Vec<Way> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    let text: String = text.lines().map(|line| format!("{}\n", without_comment(line))).collect();
    let mut ways: Vec<Way> = Vec::new();
    for (name, value) in yaml::read(&text).entries() {
        let Some((_, place, pages)) = PLACES.iter().find(|(known, _, _)| known == name) else { continue };
        for account in listed(value) {
            let way = match pages.is_empty() {
                true => own_page(&account),
                false => {
                    is_account(&account).then(|| Way { place: place.to_string(), link: format!("{pages}{account}") })
                }
            };
            ways.extend(way.filter(|way| !ways.iter().any(|known| known.link == way.link)));
            if ways.len() == AT_MOST {
                return ways;
            }
        }
    }
    ways
}

/// A line without the `# note` at its end, which GitHub's own example has on every line.
fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') if before == ' ' || before == '\t' => return line[..at].trim_end(),
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
        before = c;
    }
    line.trim_end()
}

/// One account or several: `name`, a list, or `[one, 'two']`.
fn listed(value: &Node) -> Vec<String> {
    let of_text = |text: &str| -> Vec<String> {
        let inside = text.trim().trim_start_matches('[').trim_end_matches(']');
        let each = inside.split(',').map(|one| one.trim().trim_matches(['\'', '"']).trim().to_string());
        each.filter(|one| !one.is_empty()).collect()
    };
    match value {
        Node::Text(text) => of_text(text),
        Node::List(items) => items.iter().filter_map(Node::text).flat_map(of_text).collect(),
        Node::Map(_) => Vec::new(),
    }
}

/// Is it the name of an account, and nothing that leads elsewhere? (Tidelift's has a
/// slash in it, `npm/babel`, and so has thanks.dev's.)
fn is_account(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || ['-', '_', '.', '@'].contains(&c))
    };
    name.len() <= 100 && name.split('/').count() <= 4 && name.split('/').all(part)
}

/// A page of the makers' own, called by its host.
fn own_page(url: &str) -> Option<Way> {
    // (GitHub takes `www.paypal.me/name` as well.)
    let link = if url.contains(':') { url.to_string() } else { format!("https://{url}") };
    // (Plain letters only in the host: `раураl.com` in Cyrillic ones is not PayPal.)
    let host_is_plain = link.split('/').nth(2).is_some_and(|host| host.is_ascii() && !host.contains("xn--"));
    let sound = link.starts_with("https://")
        && link.len() < 300
        && !link.contains(|c: char| c.is_whitespace() || c.is_control())
        && host_is_plain;
    let host = super::domain(&link).filter(|_| sound)?;
    // An address with a name before its host (`https://paypal.com@elsewhere.example`) is
    // made to be misread.
    let whole = link["https://".len()..].split(['/', '?', '#']).next().unwrap_or("");
    let place = match host.as_str() {
        "paypal.me" | "paypal.com" => "PayPal".to_string(),
        "ko-fi.com" => "Ko-fi".to_string(),
        "patreon.com" => "Patreon".to_string(),
        "opencollective.com" => "Open Collective".to_string(), // (not shown)
        "liberapay.com" => "Liberapay".to_string(),
        "buymeacoffee.com" => "Buy Me a Coffee".to_string(), // (not shown)
        _ => host,
    };
    (!whole.contains('@')).then_some(Way { place, link })
}
