//! Just enough version understanding to answer "is this release newer than what I have?"
//!
//! Release tags are free text (`v1.2.3`, `1.2`, `2024.05.1`, `release-3.4`, `0.19.2-1`,
//! `v2.0.0-beta.1`). The numeric components are compared left to right; a pre-release
//! sorts before the plain version, and pre-releases of one version by their label
//! (alpha < beta < pre < rc), then their counters. When nothing numeric can be found the
//! answer is "don't know", and callers fall back to "different means newer". So it is for
//! a tag named after a commit (`build-10714e5f6158…`): its digits count nothing.
//!
//! A system's own packages follow their package manager's rules instead, which differ
//! in the details (`~`, `+`, epochs): [`compare_deb`] as dpkg orders them, [`compare_rpm`]
//! as rpm does.

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Parsed {
    /// "2:1.0": a packager's way of saying a version outranks every one without it.
    epoch: u64,
    numbers: Vec<u64>,
    /// The letter of a later fix, where one stands right after the numbers: `3.5a` comes
    /// after `3.5`. 0 for none.
    letter: u32,
    /// How far along a pre-release is: `None` for a release; dev, nightly and snapshot
    /// builds first, then alpha, beta, pre (or preview) and rc.
    pre: Option<u8>,
    /// Numbers after the core version: `rc.2` -> `[2]`, an Arch `-3` package release -> `[3]`.
    suffix: Vec<u64>,
    /// The commit it was built from, where it names one. Two builds of one version by
    /// different commits differ, and nothing says which is the newer.
    commit: Option<String>,
}

/// The words, digits and other marks a version is made of: "rc1" is "rc" then "1".
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let kind = |c: char| {
        if c.is_ascii_digit() {
            0
        } else if c.is_alphabetic() {
            1
        } else {
            2
        }
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (n, &(at, c)) in chars.iter().enumerate() {
        let next = chars.get(n + 1).map(|&(_, c)| kind(c));
        if next != Some(kind(c)) || kind(c) == 2 {
            out.push(&text[start..at + c.len_utf8()]);
            start = at + c.len_utf8();
        }
    }
    out
}

/// The rank of a pre-release word, matched as a whole word: "src" and "devuan" are no
/// pre-releases, though they hold "rc" and "dev".
fn pre_rank(word: &str) -> Option<u8> {
    match word.to_ascii_lowercase().as_str() {
        "dev" | "nightly" | "snapshot" => Some(0),
        "alpha" => Some(1),
        "beta" => Some(2),
        "pre" | "preview" => Some(3),
        "rc" => Some(4),
        _ => None,
    }
}

/// Is this tag a test build (a beta, a release candidate, a nightly)? Its words are
/// matched whole, so "1.2.3-source" is not. A source that marks test builds itself
/// says so too; this is for the tag alone.
pub fn is_prerelease(tag: &str) -> bool {
    pieces(tag).iter().any(|word| pre_rank(word).is_some()) || parse(tag).is_some_and(|parsed| parsed.pre.is_some())
}

/// Is this word the name of a commit: seven or more hexadecimal digits, figures and
/// letters mixed? Not a number with a letter at its end ("20261201a").
fn is_commit(word: &str) -> bool {
    let has_letter = |text: &str| text.contains(|c: char| c.is_ascii_alphabetic());
    word.len() >= 7
        && word.bytes().all(|b| b.is_ascii_hexdigit())
        && word.contains(|c: char| c.is_ascii_digit())
        && has_letter(&word[..word.len() - 1])
}

/// Where in a version its numbers begin, after any label ("v", "release-", "app-").
/// None where there are none, or the first ones are part of a commit's name.
fn numbers_at(version: &str) -> Option<usize> {
    let start = version.find(|c: char| c.is_ascii_digit())?;
    let word = version[..start]
        .rfind(|c: char| !c.is_ascii_alphanumeric())
        .map_or(0, |at| at + version[at..].chars().next().map_or(1, char::len_utf8));
    let whole = version[word..].split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
    (!is_commit(whole)).then_some(start)
}

/// The words before a tag's numbers, as far as they name something: "desktop" of
/// `desktop-v2025.11.2`, nothing of `v2.0`, `release-3.4` or `nightly`.
pub(crate) fn label(tag: &str) -> String {
    let before = match numbers_at(tag) {
        Some(at) => &tag[..at],
        None => tag,
    };
    let usual = ["v", "ver", "version", "release", "releases", "rel", "r", "build", "tag", "stable", "latest", "final"]; // (not shown)
    before
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty() && !usual.contains(word) && pre_rank(word).is_none() && !is_commit(word))
        .collect::<Vec<_>>()
        .join("-")
}

/// A tag's number, without the words before it: "0.4" of `cli-v0.4`.
pub(crate) fn number(tag: &str) -> Option<&str> {
    numbers_at(tag).map(|at| &tag[at..])
}

fn parse(version: &str) -> Option<Parsed> {
    // An epoch, as packages have them: "1:2.0-1".
    let (epoch, version) = match version.split_once(':') {
        Some((epoch, rest)) if !epoch.is_empty() && epoch.chars().all(|c| c.is_ascii_digit()) => {
            (epoch.parse().ok()?, rest)
        }
        _ => (0, version),
    };
    let start = numbers_at(version)?;
    let rest = &version[start..];
    // The core version ends at the first character that is neither a digit nor a dot.
    let core_end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    let numbers: Vec<u64> =
        rest[..core_end].split('.').filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    let after = &rest[core_end..];
    // The commit it was built from is no counter, whatever figures it has.
    let commit = after.split(|c: char| !c.is_ascii_alphanumeric()).find(|word| is_commit(word.trim_start_matches('g')));
    let without = commit.map(|commit| after.replacen(commit, "", 1));
    let after = without.as_deref().unwrap_or(after);
    // A tilde sorts before the release it is attached to (Debian's "1.0~rc1").
    let words = pieces(after);
    let mut pre = words.iter().filter_map(|word| pre_rank(word)).max();
    if pre.is_none() && after.starts_with('~') {
        pre = Some(0);
    }
    // One letter right after the numbers: `2.0b3` is a beta and `2.0a1` an alpha, as
    // Python's projects write them; a letter alone is a later fix, as tmux has them.
    let mut letter = 0;
    let mut next = after.chars();
    if let Some(c) = next.next().filter(|c| c.is_ascii_alphabetic() && !rest[..core_end].ends_with('.')) {
        let c = c.to_ascii_lowercase();
        match next.next() {
            Some(digit) if digit.is_ascii_digit() => {
                if let ('a' | 'b', None) = (c, pre) {
                    pre = pre_rank(if c == 'a' { "alpha" } else { "beta" }); // (not shown)
                }
            }
            Some(more) if more.is_alphabetic() => {}
            _ => letter = c as u32,
        }
    }
    // Absurdly long digit runs (hashes) are not counters; they do not parse, and are left out.
    let suffix = words.iter().filter_map(|word| word.parse::<u64>().ok()).collect();
    (!numbers.is_empty()).then(|| Parsed { epoch, numbers, letter, pre, suffix, commit: commit.map(str::to_string) })
}

/// `Some(Ordering)` when both versions could be understood.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (pa, pb) = (parse(a)?, parse(b)?);
    if pa.epoch != pb.epoch {
        return Some(pa.epoch.cmp(&pb.epoch));
    }
    let len = pa.numbers.len().max(pb.numbers.len());
    for i in 0..len {
        let (x, y) = (pa.numbers.get(i).copied().unwrap_or(0), pb.numbers.get(i).copied().unwrap_or(0));
        match x.cmp(&y) {
            Ordering::Equal => continue,
            other => return Some(other),
        }
    }
    if pa.letter != pb.letter {
        return Some(pa.letter.cmp(&pb.letter));
    }
    // Same numbers: 1.0-beta < 1.0, and alpha < beta < pre < rc. Between two of a kind,
    // the counters in the suffix decide: rc.1 < rc.2, and an Arch package release -1 < -2.
    let counters = || {
        let len = pa.suffix.len().max(pb.suffix.len());
        (0..len)
            .map(|i| pa.suffix.get(i).copied().unwrap_or(0).cmp(&pb.suffix.get(i).copied().unwrap_or(0)))
            .find(|o| *o != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    };
    let order = match (pa.pre, pb.pre) {
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(x), Some(y)) if x != y => x.cmp(&y),
        _ => counters(),
    };
    let other_build = pa.commit.is_some() && pb.commit.is_some() && pa.commit != pb.commit;
    (order != Ordering::Equal || !other_build).then_some(order)
}

/// Is `candidate` an update over `installed`? Unknown formats count as an update when
/// the strings differ, because the source lists newest first.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    match compare(candidate, installed) {
        Some(ordering) => ordering == Ordering::Greater,
        None => candidate.trim() != installed.trim(),
    }
}

/// Is going from `installed` to `offered` a new major version: its first number larger
/// (2.8 to 3.0), as a project marks a release with much in it? Not for a version that
/// is a date (2025.12 to 2026.1), whose first number grows every year whatever is new;
/// nor for a test build, which is not offered as the update.
pub fn is_major_step(installed: &str, offered: &str) -> bool {
    let (Some(from), Some(to)) = (parse(installed), parse(offered)) else { return false };
    let (Some(&a), Some(&b)) = (from.numbers.first(), to.numbers.first()) else { return false };
    from.epoch == to.epoch && to.pre.is_none() && b > a && b < 1000
}

/// Is `offered` newer than `installed` for an app from this source? A system's own
/// packages are ordered by its package manager's rules (dpkg's, rpm's); the rest as
/// release tags are. Decided here, once, so that the update check and the app's page
/// never disagree about whether something is an update or a step back.
pub fn offers_newer(source: crate::model::SourceKind, offered: &str, installed: &str) -> bool {
    use crate::model::SourceKind;
    match source {
        SourceKind::Apt => compare_deb(offered, installed) == Ordering::Greater,
        SourceKind::Dnf | SourceKind::Zypper => compare_rpm(offered, installed) == Ordering::Greater,
        SourceKind::Apk => compare_apk(offered, installed) == Ordering::Greater,
        SourceKind::Itch => newer_upload(offered, installed),
        // (A model is trained once. The same name with a later day is another model that was
        // put in its place.)
        SourceKind::HuggingFace => false,
        // Which is newer was settled by a count people do not see (see `source::sparkle`):
        // what is offered is newer, however the two read.
        SourceKind::Sparkle => offered.trim() != installed.trim(),
        _ => is_newer(offered, installed),
    }
}

/// A file on itch.io as its version is written here: what its maker calls it, where they call
/// it anything, or the number itch.io gave it, and the day it was put up: "1.2 (2026-02-02)",
/// "build 12 (2026-02-02)", "2026-02-02".
pub fn of_upload(called: &str, day: &str) -> String {
    match (called.is_empty(), day.is_empty()) {
        (true, _) => day.to_string(),
        (_, true) => called.to_string(),
        _ => format!("{called} ({day})"),
    }
}

/// What [`of_upload`] put together: what the file is called, and the day.
fn parts_of_upload(version: &str) -> (&str, Option<&str>) {
    let version = version.trim();
    let is_day = |text: &str| {
        text.len() == 10
            && text.bytes().enumerate().all(|(at, b)| if matches!(at, 4 | 7) { b == b'-' } else { b.is_ascii_digit() })
    };
    match version.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")) {
        Some((called, day)) if is_day(day) => (called, Some(day)),
        _ if is_day(version) => ("", Some(version)),
        _ => (version, None),
    }
}

/// The number its maker gave a file on itch.io, to compare with another store's: a day, or the
/// number itch.io itself counts by, says nothing beside "1.4". Nor does a year the maker calls
/// it by.
pub fn makers_number(version: &str) -> Option<&str> {
    let (called, _) = parts_of_upload(version);
    let number = called.strip_prefix(['v', 'V']).unwrap_or(called);
    let first: String = number.chars().take_while(char::is_ascii_digit).collect();
    first.parse().is_ok_and(|first: u32| first < 1000).then_some(called)
}

/// Is this file of itch.io's newer than that one? By the day each was put up: what makers call
/// them changes from one kind of name to another ("build 12", then "1.0"), and says no order
/// then. The same words are the same file.
fn newer_upload(offered: &str, installed: &str) -> bool {
    let ((new, new_day), (old, old_day)) = (parts_of_upload(offered), parts_of_upload(installed));
    match (new_day, old_day) {
        (Some(new_day), Some(old_day)) if new_day != old_day => return new_day > old_day,
        _ if new == old => return false,
        _ => {}
    }
    // Put up on one day, or on a day nobody says. (Names of two kinds are two files, and the
    // one that is offered is the newest there is.)
    let numbered = |name: &str| name.starts_with("build "); // (not shown)
    numbered(new) != numbered(old) || new.is_empty() != old.is_empty() || is_newer(new, old)
}

/// Two Debian package versions (`[epoch:]upstream[-revision]`) as dpkg orders them: the
/// epoch, then the upstream part, then the revision, each by dpkg's own rule.
pub fn compare_deb(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> (u64, String, String) {
        let (epoch, rest) = match v.split_once(':') {
            Some((e, rest)) if e.chars().all(|c| c.is_ascii_digit()) && !e.is_empty() => (e.parse().unwrap_or(0), rest),
            _ => (0, v),
        };
        match rest.rsplit_once('-') {
            Some((upstream, revision)) => (epoch, upstream.to_string(), revision.to_string()),
            None => (epoch, rest.to_string(), String::new()),
        }
    };
    let (ea, ua, ra) = split(a.trim());
    let (eb, ub, rb) = split(b.trim());
    ea.cmp(&eb).then_with(|| dpkg_part(&ua, &ub)).then_with(|| dpkg_part(&ra, &rb))
}

/// dpkg's comparison of one part: runs of non-digits by a character order in which
/// `~` comes before everything, even the end, and letters before other marks; then
/// runs of digits by value.
fn dpkg_part(a: &str, b: &str) -> Ordering {
    let order = |c: Option<char>| -> i64 {
        match c {
            None => 0,
            Some('~') => -1,
            Some(c) if c.is_ascii_digit() => 0,
            Some(c) if c.is_ascii_alphabetic() => c as i64,
            Some(c) => c as i64 + 256,
        }
    };
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        while (i < a.len() && !a[i].is_ascii_digit()) || (j < b.len() && !b[j].is_ascii_digit()) {
            let (x, y) = (order(a.get(i).copied()), order(b.get(j).copied()));
            if x != y {
                return x.cmp(&y);
            }
            i += 1;
            j += 1;
        }
        while a.get(i) == Some(&'0') {
            i += 1;
        }
        while b.get(j) == Some(&'0') {
            j += 1;
        }
        let mut first = Ordering::Equal;
        while i < a.len() && j < b.len() && a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            if first == Ordering::Equal {
                first = a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
        if i < a.len() && a[i].is_ascii_digit() {
            return Ordering::Greater;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            return Ordering::Less;
        }
        if first != Ordering::Equal {
            return first;
        }
    }
    Ordering::Equal
}

/// Compare two apk versions ("1.2.3-r4", "1.2.3_rc1-r0", "1.2.3_p2-r1"), as Alpine
/// orders them: `_alpha`, `_beta`, `_pre` and `_rc` come before the release itself,
/// `_p` (a patch) after it. Through dpkg's ordering, where `~` sorts before anything.
/// [The suffixes as Alpine's packaging guide lists them; checked only with examples.]
pub fn compare_apk(a: &str, b: &str) -> Ordering {
    let plain = |version: &str| {
        ["_alpha", "_beta", "_pre", "_rc"]
            .iter()
            .fold(version.to_string(), |v, early| v.replace(early, &early.replace('_', "~")))
    };
    compare_deb(&plain(a), &plain(b))
}

/// Two rpm package versions (`[epoch:]version[-release]`) as rpm orders them: the
/// epoch, then the version, then the release, each by rpm's own rule.
pub fn compare_rpm(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> (u64, String, String) {
        let (epoch, rest) = match v.split_once(':') {
            Some((e, rest)) if e.chars().all(|c| c.is_ascii_digit()) && !e.is_empty() => (e.parse().unwrap_or(0), rest),
            _ => (0, v),
        };
        match rest.rsplit_once('-') {
            Some((version, release)) => (epoch, version.to_string(), release.to_string()),
            None => (epoch, rest.to_string(), String::new()),
        }
    };
    let (ea, va, ra) = split(a.trim());
    let (eb, vb, rb) = split(b.trim());
    ea.cmp(&eb).then_with(|| rpmvercmp(&va, &vb)).then_with(|| {
        // A version without a release says nothing about it: equal on that score.
        if ra.is_empty() || rb.is_empty() {
            Ordering::Equal
        } else {
            rpmvercmp(&ra, &rb)
        }
    })
}

/// rpm's comparison of one part: runs of digits or of letters in turn, digits by value
/// and newer than letters, `~` older than anything and `^` older than anything but
/// the end; and whichever has something left at the end is the newer.
fn rpmvercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (mut i, mut j) = (0, 0);
    let separator = |c: char| !c.is_ascii_alphanumeric() && c != '~' && c != '^';
    loop {
        while i < a.len() && separator(a[i]) {
            i += 1;
        }
        while j < b.len() && separator(b[j]) {
            j += 1;
        }
        // A tilde sorts before everything, the end included.
        match (a.get(i) == Some(&'~'), b.get(j) == Some(&'~')) {
            (true, true) => {
                i += 1;
                j += 1;
                continue;
            }
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        // A caret sorts after the end, and before anything else.
        match (a.get(i) == Some(&'^'), b.get(j) == Some(&'^')) {
            (true, true) => {
                i += 1;
                j += 1;
                continue;
            }
            (true, false) => return if j >= b.len() { Ordering::Greater } else { Ordering::Less },
            (false, true) => return if i >= a.len() { Ordering::Less } else { Ordering::Greater },
            _ => {}
        }
        if i >= a.len() || j >= b.len() {
            break;
        }
        let numeric = a[i].is_ascii_digit();
        let run = |s: &[char], mut k: usize| {
            let start = k;
            while k < s.len() && (if numeric { s[k].is_ascii_digit() } else { s[k].is_ascii_alphabetic() }) {
                k += 1;
            }
            (s[start..k].iter().collect::<String>(), k)
        };
        let (x, ni) = run(&a, i);
        let (y, nj) = run(&b, j);
        i = ni;
        j = nj;
        // Of a run of digits and one of letters, the digits are newer.
        if y.is_empty() {
            return if numeric { Ordering::Greater } else { Ordering::Less };
        }
        let order = if numeric {
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            x.cmp(&y)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    match (i >= a.len(), j >= b.len()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        _ => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apk_versions_are_ordered_as_alpine_orders_them() {
        assert_eq!(compare_apk("1.2.3-r10", "1.2.3-r4"), Ordering::Greater);
        assert_eq!(compare_apk("1.2.3_rc1-r0", "1.2.3-r0"), Ordering::Less, "a release candidate comes first");
        assert_eq!(compare_apk("1.2.3_p2-r0", "1.2.3-r0"), Ordering::Greater, "a patch after");
        assert_eq!(compare_apk("2.0_alpha1-r0", "2.0_beta1-r0"), Ordering::Less);
        assert!(offers_newer(crate::model::SourceKind::Apk, "3.4.1-r1", "3.4.0-r0"));
    }

    #[test]
    fn a_major_step_is_a_larger_first_number_and_not_a_date() {
        assert!(is_major_step("v2.8.1", "v3.0.0"));
        assert!(is_major_step("1.20", "2"));
        assert!(!is_major_step("v1.20.0", "v1.21.0"), "a smaller step");
        assert!(!is_major_step("3.0", "2.9"), "a step back");
        assert!(!is_major_step("2025.12", "2026.1"), "a date");
        assert!(!is_major_step("2.9", "3.0-beta.1"), "a test build");
        assert!(!is_major_step("", "3.0"));
    }

    #[test]
    fn ordering() {
        let newer = [
            ("v1.2.4", "v1.2.3"),
            ("1.10.0", "1.9.9"),
            ("v2", "1.99.99"),
            ("1.2.1", "1.2"),
            ("2024.05.1", "2023.12.9"),
            ("release-3.4", "release-3.3"),
            ("v2.0.0", "v2.0.0-beta.1"),
            ("v2.0.0-rc.1", "v1.9.0"),
            ("0.19.2-1", "0.19.1-3"),
            ("21.1", "21.0"),
            ("v2.0.0-rc.2", "v2.0.0-rc.1"),
            ("1.0-beta.10", "1.0-beta.9"),
            ("0.19.2-2", "0.19.2-1"),
            ("2.0.4-10", "2.0.4-9"),
            ("1.2.3", "1.2.3-rc.5"),
        ];
        for (a, b) in newer {
            assert!(is_newer(a, b), "{a} should be newer than {b}");
            assert!(!is_newer(b, a), "{b} should not be newer than {a}");
        }
    }

    #[test]
    fn pre_releases_are_ranked_by_their_label_matched_as_a_whole_word() {
        let newer = [
            ("2.0.0-rc.1", "2.0.0-beta.3"),
            ("1.0.0-rc", "1.0.0-beta"),
            ("1.0-beta", "1.0-alpha.2"),
            ("1.0-pre", "1.0-beta.9"),
            ("1.0-alpha", "1.0-nightly"),
            ("1.0rc1", "1.0beta2"),
            // Not pre-releases at all: "source" and "src" only hold "rc".
            ("1.2.3-source", "1.2.2"),
            ("1:2.0-1", "2.1-1"),
        ];
        for (a, b) in newer {
            assert!(is_newer(a, b), "{a} should be newer than {b}");
            assert!(!is_newer(b, a), "{b} should not be newer than {a}");
        }
        assert_eq!(compare("1.2.3-source", "1.2.3"), Some(Ordering::Equal));
        assert_eq!(compare("1.2.3.src", "1.2.3"), Some(Ordering::Equal));
        assert!(is_prerelease("v2.0.0-rc.1") && is_prerelease("1.0RC1") && is_prerelease("3.0-preview"));
        assert!(!is_prerelease("1.2.3-source") && !is_prerelease("1.0-1+devuan1") && !is_prerelease("v2.0.0"));
    }

    #[test]
    fn a_commits_name_is_no_version() {
        // As RPCS3 names its Linux builds, the first the newer of the two.
        let (new, old) =
            ("build-10714e5f6158ae72c1cd444dda3d524ce29b156b", "build-63128b42f1cf3d6b2ac2e5a7b2a12abf029a32e4");
        assert_eq!(compare(new, old), None);
        assert!(is_newer(new, old) && !is_newer(old, old));
        assert!(is_newer("5f918ef", "9ab12cd"));
        // A version with its commit behind it is ordered by the version, then its counters.
        assert_eq!(compare("1.2.3-9f3c2a1", "1.2.4-1a2b3c4"), Some(Ordering::Less));
        assert_eq!(compare("0.9-14-g9f3c2a1", "0.9-15-g1a2b3c4"), Some(Ordering::Less));
        assert_eq!(compare("nightly-20261201-9f3c2a1", "nightly-20261201-1a2b3c4"), None, "either may be the newer");
        assert_eq!(compare("1.2.3-9f3c2a1", "1.2.3"), Some(Ordering::Equal));
        // Numbers that only look a little like one are numbers.
        assert!(is_newer("20261201", "20261130") && is_newer("20261201a", "20261201"));
        assert!(is_newer("v1234567", "v1234566"));
    }

    #[test]
    fn a_letter_after_the_numbers_is_a_beta_before_a_figure_and_a_fix_alone() {
        for (a, b) in [
            ("2.0", "2.0b3"),
            ("2.0b3", "2.0b2"),
            ("2.0b1", "2.0a4"),
            ("2.0a1", "1.9"),
            ("3.5a", "3.5"),
            ("3.5b", "3.5a"),
            ("3.6", "3.5b"),
            ("3.5a", "3.5a-rc1"),
            ("3.5a-2", "3.5a-1"),
        ] {
            assert!(is_newer(a, b), "{a} should be newer than {b}");
            assert!(!is_newer(b, a), "{b} should not be newer than {a}");
        }
        assert!(is_prerelease("v2.0b3") && is_prerelease("2.0a1") && !is_prerelease("3.5a") && !is_prerelease("1.0p1"));
    }

    #[test]
    fn a_label_is_what_names_something() {
        for (tag, says) in [
            ("desktop-v2025.11.2", "desktop"),
            ("@scope/cli@1.2.0", "scope-cli"),
            ("v2.0", ""),
            ("release-3.4", ""),
            ("nightly-2026-12-01", ""),
            ("nightly", ""),
            ("build-10714e5f6158ae72c1cd444dda3d524ce29b156b", ""),
        ] {
            assert_eq!(label(tag), says, "{tag}");
        }
    }

    #[test]
    fn debian_packages_are_ordered_as_dpkg_orders_them() {
        use Ordering::*;
        let cases = [
            ("1.0+dfsg-1", "1.0-1", Greater),
            ("1.0-1+devuan1", "1.0-1", Greater),
            ("1.0~rc1-1", "1.0-1", Less),
            ("1.0~precise1", "1.0", Less),
            ("1:2.0-1", "2.1-1", Greater),
            ("2.0-1", "1:2.1-1", Less),
            ("1.10-1", "1.9-1", Greater),
            ("1.0a-1", "1.0-1", Greater),
            ("1.0-1ubuntu1", "1.0-1", Greater),
            ("1.0-10", "1.0-9", Greater),
            ("1.0", "1.0", Equal),
            ("1.01-1", "1.1-1", Equal),
        ];
        for (a, b, want) in cases {
            assert_eq!(compare_deb(a, b), want, "{a} against {b}");
            assert_eq!(compare_deb(b, a), want.reverse(), "{b} against {a}");
        }
    }

    #[test]
    fn rpm_packages_are_ordered_as_rpm_orders_them() {
        use Ordering::*;
        let cases = [
            ("1:3.0.24-3.fc45", "3.0.24-3.fc45", Greater),
            ("1:3.0.24-3.fc45", "1:3.0.24-3.fc45", Equal),
            ("1.0~rc1-1", "1.0-1", Less),
            ("1.0^git1-1", "1.0-1", Greater),
            ("1.0^git1-1", "1.0.1-1", Less),
            ("1.10-1", "1.9-1", Greater),
            ("1.0a-1", "1.0-1", Greater),
            ("1.0-2.fc45", "1.0-1.fc45", Greater),
            ("2.0", "2.0-5", Equal),
            ("1.001", "1.1", Equal),
            ("1.0.1", "1.0a", Greater),
        ];
        for (a, b, want) in cases {
            assert_eq!(compare_rpm(a, b), want, "{a} against {b}");
            assert_eq!(compare_rpm(b, a), want.reverse(), "{b} against {a}");
        }
    }

    #[test]
    fn equal_versions_are_not_updates() {
        assert!(!is_newer("v1.2.3", "1.2.3"));
        assert!(!is_newer("1.2", "1.2.0"));
        assert!(!is_newer("0.19.2-1", "0.19.2-1"));
        assert!(!is_newer("v2.0.0-rc.1", "v2.0.0-rc.1"));
        assert!(!is_newer("nightly", "nightly"));
    }

    #[test]
    fn unparseable_versions_fall_back_to_inequality() {
        assert_eq!(compare("nightly", "1.0"), None);
        assert!(is_newer("build-b", "build-a") || compare("build-b", "build-a").is_none());
        assert!(is_newer("continuous", "stable"));
    }

    #[test]
    fn a_file_of_itchs_is_newer_by_the_day_it_was_put_up() {
        let newer = |new: &str, old: &str| offers_newer(crate::model::SourceKind::Itch, new, old);
        let (at_first, later) = ("2026-02-02", "2026-03-03");
        for (new, old) in
            [("1.0", "build 12"), ("build 13", "1.4"), ("", "1.4"), ("1.0", ""), ("1.0", "1.4"), ("1.4", "1.4")]
        {
            let (new, old) = (of_upload(new, later), of_upload(old, at_first));
            assert!(newer(&new, &old), "{new} over {old}");
            assert!(!newer(&old, &new), "{old} over {new}");
            assert!(!newer(&new, &new), "{new} is not offered again");
        }
        // Of one day: by the number, or the maker's own order.
        assert!(newer("build 13 (2026-02-02)", "build 12 (2026-02-02)"));
        assert!(!newer("build 12 (2026-02-02)", "build 13 (2026-02-02)"));
        assert!(newer("1.10 (2026-02-02)", "1.9 (2026-02-02)") && !newer("1.9 (2026-02-02)", "1.10 (2026-02-02)"));
        // With no day said there is only the name.
        assert!(newer("1.3", "1.2") && !newer("1.2", "1.2 (2026-02-02)"));
    }
}
