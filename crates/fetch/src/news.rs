//! News from the makers of a rolling system that the person should read before
//! updating it. Arch posts a news item when an update needs something done by hand
//! ("manual intervention"), and names the package in it; updating without reading it
//! is how an Arch system gets broken by an update that was not faulty. So before
//! Arch's update, the items published since the last one that name a package being
//! updated are put in front of the person, to read or to update anyway.
//!
//! Feeds: Arch's own on every Arch-family system, and CachyOS's on CachyOS (its blog,
//! which posts its releases). Both are RSS 2.0.

use crate::http::Http;
use crate::platform::{LinuxFamily, Platform};

/// Arch Linux's news, as RSS.
pub const ARCH_NEWS: &str = "https://archlinux.org/feeds/news/";
/// CachyOS's blog, as RSS (linked as `/rss.xml` from cachyos.org/blog).
pub const CACHYOS_NEWS: &str = "https://cachyos.org/rss.xml";

/// One news item worth reading before an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub title: String,
    pub link: String,
    /// Seconds since 1970.
    pub published: i64,
    /// Whose news it is: "Arch Linux", "CachyOS".
    pub from: &'static str,
}

/// The feeds this system's makers publish, with whose they are. None off Arch.
pub fn feeds(platform: &Platform) -> Vec<(&'static str, &'static str)> {
    let Some(linux) = platform.linux.as_ref().filter(|l| l.family == LinuxFamily::Arch) else {
        return Vec::new();
    };
    let mut feeds = vec![(ARCH_NEWS, "Arch Linux")]; // (not shown)
    if linux.distro.to_lowercase().contains("cachyos") {
        feeds.push((CACHYOS_NEWS, "CachyOS")); // (not shown)
    }
    feeds
}

/// What stands in the first `<name>` of a piece of a feed. (Not unescaped.)
pub(crate) fn element(name: &str, inside: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    inside
        .find(&open)
        .and_then(|at| {
            let rest = &inside[at + open.len()..];
            rest.find(&close).map(|end| &rest[..end])
        })
        .map(|text| text.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>").to_string())
        .unwrap_or_default()
}

/// The items of an RSS feed: title, link, description as plain text, published.
pub(crate) fn items(feed: &str) -> Vec<(String, String, String, i64)> {
    feed.split("<item>")
        .skip(1)
        .map(|item| item.split("</item>").next().unwrap_or(item))
        .filter_map(|item| {
            let title = unescape(&element("title", item));
            let link = unescape(&element("link", item));
            // (A description is escaped HTML: unescaped, its tags taken out.)
            let description = without_tags(&unescape(&element("description", item)));
            let published = moment(&element("pubDate", item))?;
            (!title.is_empty() && link.starts_with("https://")).then_some((title, link, description, published))
        })
        .collect()
}

pub(crate) fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn without_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                text.push(' ');
            }
            _ if !inside => text.push(c),
            _ => {}
        }
    }
    unescape(&text)
}

/// A moment as RSS ("Tue, 08 Dec 2026 15:42:33 +0000", "... GMT") and pacman's log
/// ("2026-12-08T15:42:33+0100") write it, in seconds since 1970.
pub fn moment(text: &str) -> Option<i64> {
    let day = crate::indexers::unix_of_date(text)?;
    // The time of day, and the zone straight after it.
    let at = text.find(':').filter(|at| *at >= 2)?;
    let time = text.get(at - 2..at + 6)?;
    let mut parts = time.split(':').map(|part| part.parse::<i64>().ok());
    let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
    let zone = text[at + 6..].trim_start();
    let offset = match zone.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) if zone.len() >= 5 => {
            let hours = zone.get(1..3)?.parse::<i64>().ok()?;
            let minutes = zone.get(3..5)?.parse::<i64>().ok()?;
            let seconds = hours * 3600 + minutes * 60;
            if *sign == b'+' {
                seconds
            } else {
                -seconds
            }
        }
        _ => 0,
    };
    Some(day + h * 3600 + m * 60 + s - offset)
}

/// Does this text name the package, as a word of its own? Package names are words
/// of letters, digits and `-_+.@`: "linux" is not named by "linux-firmware". The
/// title is read without regard to capitals ("Glibc 2.41 corrupting ..."), except
/// for names that are also the system's own name, which every title has.
fn names(title: &str, description: &str, package: &str) -> bool {
    let part_of_name = |c: char| c.is_ascii_alphanumeric() || "-_+.@".contains(c);
    let within = |text: &str, name: &str| {
        text.match_indices(name).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + name.len()..].chars().next();
            // (A full stop after it ends a sentence; it is no part of the name.)
            let after_ok = match after {
                Some('.') => !text[at + name.len() + 1..].starts_with(|c: char| c.is_ascii_alphanumeric()),
                other => !other.is_some_and(part_of_name),
            };
            !before.is_some_and(part_of_name) && after_ok
        })
    };
    if package.is_empty() {
        return false;
    }
    let common = ["linux", "arch", "cachyos"].contains(&package); // (not shown)
    within(title, package)
        || within(description, package)
        || (!common && within(&title.to_lowercase(), &package.to_lowercase()))
}

/// Of these feeds' text, the items published after `since` that name one of the
/// `packages` about to be updated, newest first.
pub fn matching(feeds: &[(&'static str, String)], packages: &[String], since: i64) -> Vec<News> {
    let mut found: Vec<News> = feeds
        .iter()
        .flat_map(|(from, text)| items(text).into_iter().map(move |item| (*from, item)))
        .filter(|(_, (title, _, description, published))| {
            *published > since && packages.iter().any(|package| names(title, description, package))
        })
        .map(|(from, (title, link, _, published))| News { title, link, published, from })
        .collect();
    found.sort_by_key(|news| std::cmp::Reverse(news.published));
    found.dedup_by(|a, b| a.link == b.link);
    found
}

/// The news to read before updating `packages` on this system, published after
/// `since`. A feed that cannot be fetched is passed over: news is worth reading, and
/// is no reason to keep an update from a device that cannot reach it.
pub fn before_update(http: &dyn Http, platform: &Platform, packages: &[String], since: i64) -> Vec<News> {
    let fetched: Vec<(&'static str, String)> =
        feeds(platform).into_iter().filter_map(|(url, from)| http.get(url).ok().map(|text| (from, text))).collect();
    matching(&fetched, packages, since)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Arch Linux: Recent news updates</title>
<item><title>Delays in onboarding</title><link>https://archlinux.org/news/delays-in-onboarding/</link>
<description>&lt;p&gt;Onboarding to our GitLab has been slow. Arch Linux is sorry.&lt;/p&gt;</description>
<pubDate>Tue, 08 Dec 2026 15:42:33 +0000</pubDate></item>
<item><title>linux-firmware &gt;= 20261201 upgrade requires manual intervention</title>
<link>https://archlinux.org/news/linux-firmware-manual/</link>
<description>&lt;p&gt;Remove &lt;code&gt;linux-firmware-nvidia&lt;/code&gt; first.&lt;/p&gt;</description>
<pubDate>Mon, 07 Dec 2026 10:00:00 +0000</pubDate></item>
<item><title>Glibc 2.44 needs a restart of running programs</title>
<link>https://archlinux.org/news/glibc-restart/</link>
<description>&lt;p&gt;After the update, restart.&lt;/p&gt;</description>
<pubDate>Wed, 02 Dec 2026 09:00:00 +0000</pubDate></item>
<item><title>Old news about pacman</title><link>https://archlinux.org/news/old/</link>
<description>pacman 7 changed things.</description><pubDate>Sun, 01 Nov 2026 09:00:00 +0000</pubDate></item>
</channel></rss>"#;

    fn names_of(found: &[News]) -> Vec<&str> {
        found.iter().map(|news| news.title.as_str()).collect()
    }

    #[test]
    fn items_since_the_last_update_that_name_a_package_being_updated_are_found() {
        let since = moment("2026-11-20T08:00:00+0000").unwrap();
        let feeds = [("Arch Linux", FEED.to_string())];
        let packages = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // The firmware's own item; not "linux" from "linux-firmware", nor "Arch Linux".
        let found = matching(&feeds, &packages(&["linux-firmware", "mesa"]), since);
        assert_eq!(names_of(&found), ["linux-firmware >= 20261201 upgrade requires manual intervention"]);
        assert_eq!(found[0].link, "https://archlinux.org/news/linux-firmware-manual/");
        assert!(matching(&feeds, &packages(&["linux"]), since).is_empty());
        // A capital in the title still names it; newest first.
        let found = matching(&feeds, &packages(&["glibc", "linux-firmware-nvidia"]), since);
        assert_eq!(
            names_of(&found)[..],
            [
                "linux-firmware >= 20261201 upgrade requires manual intervention",
                "Glibc 2.44 needs a restart of running programs"
            ]
        );
        // Before the last update: already past.
        assert!(matching(&feeds, &packages(&["pacman"]), since).is_empty());
        assert_eq!(matching(&feeds, &packages(&["pacman"]), 0).len(), 1);
    }

    #[test]
    fn moments_are_read_as_rss_and_pacman_write_them() {
        assert_eq!(moment("Tue, 08 Dec 2026 15:42:33 +0000"), moment("2026-12-08T15:42:33+0000"));
        assert_eq!(moment("Sun, 22 Nov 2026 12:19:15 GMT"), moment("2026-11-22T12:19:15+0000"));
        assert_eq!(moment("2026-12-08T16:42:33+0100"), moment("2026-12-08T15:42:33+0000"));
        assert_eq!(moment("2026-12-08T10:42:33-0500"), moment("2026-12-08T15:42:33+0000"));
        assert_eq!(moment("not a date"), None);
    }

    #[test]
    fn cachyos_reads_its_own_news_beside_arch_s() {
        let mut platform = Platform::preset("linux-x64-arch").unwrap();
        assert_eq!(feeds(&platform), [(ARCH_NEWS, "Arch Linux")]);
        platform.linux.as_mut().unwrap().distro = "CachyOS Linux".to_string();
        assert_eq!(feeds(&platform), [(ARCH_NEWS, "Arch Linux"), (CACHYOS_NEWS, "CachyOS")]);
        assert!(feeds(&Platform::preset("linux-x64-debian").unwrap()).is_empty());
    }
}
