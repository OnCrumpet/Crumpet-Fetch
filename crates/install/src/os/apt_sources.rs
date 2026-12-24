//! apt's software sources: which of them apt could not read, the file that declares
//! each, and that one entry switched off.
//!
//! apt 2.8 to 3.2 (Debian 13, Ubuntu 24.04 to 26.04, Mint 22) name only the address and
//! suite of a source that failed (`E: The repository 'http://archive.ubuntu.com/ubuntu
//! zena Release' does not have a Release file.`), never the file it is in, so the
//! files are read to find it: `/etc/apt/sources.list`, and in `sources.list.d` the
//! one-line `*.list` and the deb822 `*.sources`.

use super::Host;

/// The system's main list, and the folder of the others.
const MAIN_LIST: &str = "/etc/apt/sources.list"; // (not shown)
const LIST_FOLDER: &str = "/etc/apt/sources.list.d"; // (not shown)

/// One source apt could not read, as it named it: its address (without a slash at
/// the end) and suite ("zena", "./" for a flat one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    pub address: String,
    pub suite: String,
}

/// Where a failed source is declared, to be switched off: its file, and that entry.
/// `whole` where apt named the file itself as unreadable ("Malformed entry"), so the
/// file as a whole is set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declared {
    pub file: String,
    pub failed: Option<Failed>,
}

impl Declared {
    /// As one word for `told::Action::SwitchOffSource`: the file, then the address and
    /// suite, or `*` for the whole file. (None of the three has a space: see `plain`.)
    pub fn word(&self) -> String {
        match &self.failed {
            Some(failed) => format!("{} {} {}", self.file, failed.address, failed.suite),
            None => format!("{} *", self.file),
        }
    }

    /// Back from `word`, one per line. None for anything that is not one of the
    /// system's source files, or is not as `word` writes it.
    pub fn from_words(words: &str) -> Option<Vec<Declared>> {
        let mut all = Vec::new();
        for line in words.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let parts: Vec<&str> = line.split(' ').collect();
            let declared = match parts.as_slice() {
                [file, "*"] => Declared { file: file.to_string(), failed: None },
                [file, address, suite] => Declared {
                    file: file.to_string(),
                    failed: Some(Failed { address: address.to_string(), suite: suite.to_string() }),
                },
                _ => return None,
            };
            if !source_file(&declared.file) || (declared.failed.is_none() && declared.file == MAIN_LIST) {
                return None;
            }
            all.push(declared);
        }
        (!all.is_empty()).then_some(all)
    }
}

/// Is this one of the files apt reads its sources from? (Nothing else is ever
/// written.)
pub(crate) fn source_file(file: &str) -> bool {
    let in_folder = file
        .strip_prefix(LIST_FOLDER)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| !name.contains('/') && (name.ends_with(".list") || name.ends_with(".sources")));
    (file == MAIN_LIST || in_folder) && plain(file) && !file.contains("..")
}

/// No spaces or anything a shell or the word above could misread.
fn plain(word: &str) -> bool {
    !word.is_empty() && !word.starts_with('-') && !word.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn trimmed(address: &str) -> String {
    address.trim_end_matches('/').to_string()
}

/// The sources apt said it could not read, each once, in the order said. From its
/// error lines (`E: The repository '<address> <suite> Release' does not have a
/// Release file.`, `… is not signed.`, `E: Failed to fetch <address>/dists/<suite>/…
/// 404  Not Found`), its `Err:` lines followed by a 404, and a missing key
/// (`W: GPG error: <address> <suite> InRelease: … NO_PUBKEY …`).
/// [The first two and the 404s as apt printed them on Debian 13, Ubuntu 26.04 and Mint
/// 22.3; the key and "Failed to fetch" lines as apt's own source writes them.]
pub(crate) fn failed(said: &str) -> Vec<Failed> {
    const REPOSITORY: &str = "E: The repository '"; // (not shown)
    const FETCH_FAILED: &str = "E: Failed to fetch "; // (not shown)
    const KEY_FAILED: &str = "W: GPG error: "; // (not shown)
    let mut found: Vec<Failed> = Vec::new();
    let mut add = |address: &str, suite: &str| {
        let failed = Failed { address: trimmed(address), suite: suite.to_string() };
        if plain(&failed.address) && plain(&failed.suite) && failed.address.contains(':') && !found.contains(&failed) {
            found.push(failed);
        }
    };
    let lines: Vec<&str> = said.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim();
        // "E: The repository 'http://… zena Release' does not have a Release file."
        if let Some(rest) = line.strip_prefix(REPOSITORY) {
            if let Some((named, why)) = rest.split_once('\'') {
                let why = why.to_lowercase();
                let unreadable = ["release file", "is not signed"].iter().any(|mark| why.contains(mark)); // (not shown)
                let words: Vec<&str> = named.split_whitespace().collect();
                if let (true, [address, suite, ..]) = (unreadable, words.as_slice()) {
                    add(address, suite);
                }
            }
            continue;
        }
        // "E: Failed to fetch http://…/dists/zena/InRelease  404  Not Found [IP: …]"
        if let Some(rest) = line.strip_prefix(FETCH_FAILED) {
            let lost = ["404", "403", "410"].iter().any(|code| rest.contains(&format!(" {code} "))); // (not shown)
            let url = rest.split_whitespace().next().unwrap_or_default();
            if let (true, Some((address, path))) = (lost, url.split_once("/dists/")) {
                add(address, path.split('/').next().unwrap_or_default());
            }
            continue;
        }
        // "W: GPG error: http://… zena InRelease: … NO_PUBKEY 0123ABCD"
        if let Some(rest) = line.strip_prefix(KEY_FAILED).filter(|rest| rest.contains("NO_PUBKEY")) {
            let words: Vec<&str> = rest.split_whitespace().collect();
            if let [address, suite, ..] = words.as_slice() {
                add(address, suite);
            }
            continue;
        }
        // "Err:8 https://… zena Release" and, under it, "  404  Not Found [IP: …]"
        if line.starts_with("Err:") {
            let next = lines.get(at + 1).map(|next| next.trim()).unwrap_or_default();
            let lost = ["404", "403", "410"].iter().any(|code| next.starts_with(code)) || next.contains("NO_PUBKEY");
            let words: Vec<&str> = line.split_whitespace().collect();
            if let (true, [_, address, suite, ..]) = (lost, words.as_slice()) {
                add(address, suite);
            }
        }
    }
    found
}

/// A file apt named as one it could not read at all ("E: Malformed entry 3 in list
/// file /etc/apt/sources.list.d/extra.list (Component)", "E: Malformed stanza 1 in
/// source list /etc/apt/sources.list.d/extra.sources (URI)").
pub(crate) fn malformed(said: &str) -> Option<String> {
    said.lines()
        .map(str::trim)
        .filter(|line| line.to_lowercase().contains("malformed"))
        .flat_map(str::split_whitespace)
        .find(|word| word.starts_with(LIST_FOLDER) || word.starts_with(MAIN_LIST))
        .map(|word| word.trim_end_matches(|c: char| "'\",.:;)".contains(c)).to_string())
        .filter(|file| source_file(file))
}

/// Did apt say that some lists could not be fetched, where it ended well all the same?
/// ("W: Failed to fetch http://… Could not resolve …", "W: Some index files failed to
/// download. They have been ignored, or old ones used instead.")
pub(crate) fn some_not_fetched(said: &str) -> bool {
    const MARKS: [&str; 2] = ["W: Failed to fetch ", "W: Some index files failed"]; // (not shown)
    said.lines().any(|line| MARKS.iter().any(|mark| line.trim_start().starts_with(mark)))
}

/// Is this source the archive the system itself comes from, for the release it is?
/// By its server and its suite both: Mint's own suite asked of Ubuntu's server (as a
/// template of Mint's had it) never comes good, and may be switched off. A mirror of the
/// archive counts where the main list, or the file the system's installer wrote, has it.
pub(crate) fn is_the_system_s(host: &dyn Host, failed: &Failed) -> bool {
    let about = host.read("/etc/os-release").unwrap_or_default();
    let value = |key: &str| super::os_release_value(&about, key).unwrap_or_default().to_lowercase();
    let (id, own) = (value("ID"), value("VERSION_CODENAME"));
    let of = |family: &str, key: &str| match value(key) {
        name if name.is_empty() && id == family => own.clone(),
        name => name,
    };
    let (ubuntu, debian) = (of("ubuntu", "UBUNTU_CODENAME"), of("debian", "DEBIAN_CODENAME"));
    let release = |codename: &str| {
        let rest = failed.suite.strip_prefix(codename).filter(|_| !codename.is_empty());
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '/']))
    };
    let rolling = ["stable", "testing", "unstable", "sid", "oldstable"].iter().any(|name| release(name)); // (not shown)
    let web = failed.address.split_once("://").map_or("", |(_, rest)| rest);
    let server = web.split(['/', ':']).next().unwrap_or_default().to_lowercase();
    let at = |domain: &str| server == domain || server.ends_with(&format!(".{domain}"));
    if at("ubuntu.com") || at("debian.org") {
        return match at("ubuntu.com") {
            true => release(&ubuntu),
            false => release(&debian) || (rolling && !debian.is_empty()) || (rolling && id == "debian"),
        };
    }
    // The makers of systems built on those two, by their own server.
    const MAKERS: [&str; 8] = [
        "linuxmint.com",   // (not shown)
        "pop-os.org",      // (not shown)
        "elementary.io",   // (not shown)
        "neon.kde.org",    // (not shown)
        "zorinos.com",     // (not shown)
        "kali.org",        // (not shown)
        "raspberrypi.com", // (not shown)
        "raspbian.org",    // (not shown)
    ];
    if MAKERS.iter().any(|maker| at(maker)) {
        return true;
    }
    // A mirror: ".../ubuntu", ".../debian", in a file that holds the system's own.
    let archive = ["/ubuntu", "/ubuntu-ports", "/debian", "/debian-security"]; // (not shown)
    if !archive.iter().any(|end| web.ends_with(end)) || !(release(&ubuntu) || release(&debian)) {
        return false;
    }
    const SYSTEM_FILES: [&str; 4] = [
        MAIN_LIST,
        "/etc/apt/sources.list.d/ubuntu.sources",
        "/etc/apt/sources.list.d/debian.sources",
        "/etc/apt/sources.list.d/official-package-repositories.list",
    ]; // (not shown)
    SYSTEM_FILES.iter().filter_map(|file| Some((file, host.read(file)?))).any(|(file, text)| {
        // (Its main part: others put their own "…/debian" in the main list too.)
        declares(file, &text, failed, false) && has_main(file, &text, failed)
    })
}

/// Does the entry that declares this source take the archive's `main`?
fn has_main(file: &str, text: &str, failed: &Failed) -> bool {
    match file.ends_with(".sources") {
        true => stanzas(text)
            .iter()
            .any(|stanza| declares(file, stanza, failed, false) && values(stanza, "Components").contains(&"main")),
        false => text
            .lines()
            .any(|line| declares(file, line, failed, false) && line.split_whitespace().any(|word| word == "main")),
    }
}

/// The files apt reads its sources from, here: the main list, then the folder's.
fn files(host: &dyn Host) -> Vec<String> {
    let mut names: Vec<String> = host
        .list(LIST_FOLDER)
        .into_iter()
        .map(|name| format!("{LIST_FOLDER}/{name}"))
        .filter(|f| source_file(f))
        .collect();
    names.sort();
    std::iter::once(MAIN_LIST.to_string()).chain(names).collect()
}

/// A one-line entry ("deb [signed-by=/x arch=amd64] http://… zena main"): its address
/// and suite. None for a comment, a `deb-src` (only `deb` lines are fetched for
/// updates, and a broken `deb-src` is said the same way) included.
fn one_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let rest = line.strip_prefix("deb-src").or_else(|| line.strip_prefix("deb"))?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    // (Options in brackets may hold spaces.)
    let rest = match rest.strip_prefix('[') {
        Some(options) => options.split_once(']')?.1,
        None => rest,
    };
    let mut words = rest.split_whitespace();
    Some((trimmed(words.next()?), words.next()?.to_string()))
}

/// The lines of a deb822 stanza that hold a field, from its name to the last line that
/// goes on with it (one that begins with a space), as numbers.
fn field_lines(stanza: &str, field: &str) -> Option<std::ops::Range<usize>> {
    let lines: Vec<&str> = stanza.lines().collect();
    let named = |line: &&str| {
        !line.starts_with([' ', '\t', '#'])
            && line.split_once(':').is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(field))
    };
    let first = lines.iter().position(named)?;
    // (Comments between them are passed over; one after the last belongs to what follows.)
    let more = lines[first + 1..].iter().take_while(|line| line.starts_with([' ', '\t', '#']));
    let more = more.enumerate().filter(|(_, line)| !line.starts_with('#')).last().map_or(0, |(n, _)| n + 1);
    Some(first..first + 1 + more)
}

/// A deb822 stanza's value for a field ("URIs", "Suites"), its words.
fn values<'a>(stanza: &'a str, field: &str) -> Vec<&'a str> {
    let Some(at) = field_lines(stanza, field) else { return Vec::new() };
    stanza
        .lines()
        .enumerate()
        .filter(|(n, line)| at.contains(n) && !line.starts_with('#'))
        .flat_map(|(n, line)| {
            if n == at.start { line.split_once(':').map_or("", |(_, value)| value) } else { line }.split_whitespace()
        })
        .collect()
}

/// A deb822 stanza switched off, by its own `Enabled:` line or one added last.
fn disabled(stanza: &str) -> String {
    let mut lines: Vec<String> = stanza.lines().map(str::to_string).collect();
    let new = "Enabled: no".to_string(); // (not shown)
    match field_lines(stanza, "Enabled") {
        Some(at) => drop(lines.splice(at, [new])),
        None => lines.push(new),
    }
    let mut out = lines.join("\n");
    if stanza.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// A stanza without the sources in it that failed: each of its addresses keeps the
/// suites that did not. One stanza as a rule; two or more where its addresses are left
/// with different suites. `Enabled: no` where nothing is left. What was taken out is
/// noted above the line it was in, for the person to put back.
fn without(stanza: &str, gone: &dyn Fn(&str, &str) -> bool) -> String {
    let (addresses, suites) = (values(stanza, "URIs"), values(stanza, "Suites"));
    let mut left: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
    for uri in addresses.iter().copied() {
        let kept: Vec<&str> = suites.iter().copied().filter(|suite| !gone(uri, suite)).collect();
        match left.iter_mut().find(|(_, same)| *same == kept) {
            _ if kept.is_empty() => {}
            Some((uris, _)) => uris.push(uri),
            None => left.push((vec![uri], kept)),
        }
    }
    if left.is_empty() {
        return disabled(stanza);
    }
    let parts: Vec<String> = left
        .iter()
        .map(|(uris, kept)| {
            // (A field left as it was keeps its own lines.)
            let mut part = stanza.to_string();
            for (field, all, kept) in [("URIs", &addresses, uris), ("Suites", &suites, kept)] {
                let out: Vec<&str> = all.iter().copied().filter(|word| !kept.contains(word)).collect();
                if let (false, Some(at)) = (out.is_empty(), field_lines(&part, field)) {
                    let mut lines: Vec<String> = part.lines().map(str::to_string).collect();
                    let note = format!("# Switched off by Crumpet Market: {}", out.join(" ")); // (not shown)
                    lines.splice(at, [note, format!("{field}: {}", kept.join(" "))]);
                    part = lines.join("\n") + if part.ends_with('\n') { "\n" } else { "" };
                }
            }
            part
        })
        .collect();
    let last = parts.len() - 1;
    let ended =
        |(n, part): (usize, &String)| if n < last { part.trim_end_matches('\n').to_string() } else { part.clone() };
    parts.iter().enumerate().map(ended).collect::<Vec<_>>().join("\n\n")
}

fn switched_off(stanza: &str) -> bool {
    values(stanza, "Enabled").first().is_some_and(|value| value.eq_ignore_ascii_case("no"))
}

/// The stanzas of a deb822 file, as the text between blank lines, kept exactly.
fn stanzas(text: &str) -> Vec<&str> {
    text.split("\n\n").collect()
}

/// Does a file's text declare this source, where it is still switched on? `loose`:
/// by its suite alone, for a stanza whose address is a list of mirrors
/// (`mirror+file:/etc/apt/mirrors/debian.list`, as Debian's own images have it),
/// which apt names by the mirror it used.
fn declares(file: &str, text: &str, failed: &Failed, loose: bool) -> bool {
    let address = |uri: &str| match loose {
        true => uri.starts_with("mirror"),
        false => trimmed(uri) == failed.address,
    };
    match file.ends_with(".sources") {
        true => stanzas(text).iter().any(|stanza| {
            !switched_off(stanza)
                && values(stanza, "URIs").iter().any(|uri| address(uri))
                && values(stanza, "Suites").contains(&failed.suite.as_str())
        }),
        false => text.lines().filter_map(one_line).any(|(uri, suite)| address(&uri) && suite == failed.suite),
    }
}

/// Where each failed source is declared. Those found in no file are left out.
pub(crate) fn declared(host: &dyn Host, failed: &[Failed]) -> Vec<Declared> {
    let texts: Vec<(String, String)> =
        files(host).into_iter().filter_map(|file| Some((file.clone(), host.read(&file)?))).collect();
    failed
        .iter()
        .filter_map(|failed| {
            let find = |loose| texts.iter().find(|(file, text)| declares(file, text, failed, loose));
            let (file, _) = find(false).or_else(|| find(true))?;
            Some(Declared { file: file.clone(), failed: Some(failed.clone()) })
        })
        .collect()
}

/// A file's text with these failed sources switched off, and nothing else changed:
/// in a deb822 file, taken out of the stanza that declares it, which keeps its other
/// suites (one `Suites:` line has a system's whole archive, its security updates among
/// them), or `Enabled: no` there where it has no other (written over an `Enabled:` line
/// already there, else added as its last line); in a one-line file, the entry's line
/// made a comment. None where none of them is in it.
pub(crate) fn switch_off(file: &str, text: &str, failed: &[Failed]) -> Option<String> {
    // (By its address where an entry has it; by its suite under a list of mirrors
    // only where none has.)
    let wanted: Vec<(&Failed, bool)> = failed.iter().map(|f| (f, !declares(file, text, f, false))).collect();
    let mut changed = false;
    let new = match file.ends_with(".sources") {
        true => {
            let out: Vec<String> = stanzas(text)
                .into_iter()
                .map(|stanza| {
                    if !wanted.iter().any(|(f, loose)| declares(file, stanza, f, *loose)) {
                        return stanza.to_string();
                    }
                    changed = true;
                    without(stanza, &|uri, suite| {
                        wanted.iter().any(|(f, loose)| {
                            suite == f.suite
                                && if *loose { uri.starts_with("mirror") } else { trimmed(uri) == f.address }
                        })
                    })
                })
                .collect();
            out.join("\n\n")
        }
        false => {
            let out: Vec<String> = text
                .lines()
                .map(|line| {
                    let hit = one_line(line).is_some_and(|(uri, suite)| {
                        wanted.iter().any(|(f, loose)| {
                            suite == f.suite && if *loose { uri.starts_with("mirror") } else { uri == f.address }
                        })
                    });
                    changed |= hit;
                    match hit {
                        true => format!("# {line}"),
                        false => line.to_string(),
                    }
                })
                .collect();
            let mut new = out.join("\n");
            if text.ends_with('\n') {
                new.push('\n');
            }
            new
        }
    };
    changed.then_some(new)
}

/// The sources here that updates are fetched from (`deb`, switched on), as address
/// and suite, from every file apt reads.
fn switched_on(host: &dyn Host) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for file in files(host) {
        let Some(text) = host.read(&file) else { continue };
        if file.ends_with(".sources") {
            for stanza in stanzas(&text) {
                if switched_off(stanza) || !values(stanza, "Types").contains(&"deb") {
                    continue;
                }
                for uri in values(stanza, "URIs") {
                    for suite in values(stanza, "Suites") {
                        all.push((trimmed(uri), suite.to_string()));
                    }
                }
            }
        } else {
            let fetched = text.lines().filter(|line| !line.trim_start().starts_with("deb-src"));
            all.extend(fetched.filter_map(one_line));
        }
    }
    all
}

/// The name apt gives what it fetched for a source in `/var/lib/apt/lists`, without
/// its last part ("archive.ubuntu.com_ubuntu_dists_zena_"): the address without its
/// scheme, a few characters written as `%xx`, and every `/` as `_` (apt's
/// `URItoFileName`). None for what is not a plain web address with a suite.
fn list_name(address: &str, suite: &str) -> Option<String> {
    let rest = address.strip_prefix("http://").or_else(|| address.strip_prefix("https://"))?;
    if suite.ends_with('/') || rest.contains('@') {
        return None;
    }
    let quote = |text: &str| -> String {
        text.chars()
            .map(|c| match "\\|{}[]<>\"^~_=!@#$%^&*".contains(c) {
                true => format!("%{:02x}", c as u32),
                false => c.to_string(),
            })
            .collect()
    };
    Some(format!("{}_dists_{}_", quote(rest), quote(suite)).replace('/', "_"))
}

/// Is a source switched on here whose list apt has never fetched (no `InRelease` or
/// `Release` of it in `/var/lib/apt/lists`)? Then apt knows of nothing newer from it,
/// which is not "up to date". (Mint's template came with its Ubuntu sources never
/// fetched, beside its own that were; the folder's time said "within the last
/// hour".) Only plain web addresses are looked at: a list of mirrors or a flat
/// source is named another way.
pub(crate) fn unfetched(host: &dyn Host) -> bool {
    const LISTS: &str = "/var/lib/apt/lists"; // (not shown)
    const IN_RELEASE: &str = "InRelease"; // (not shown)
    const RELEASE: &str = "Release"; // (not shown)
    let have = host.list(LISTS);
    switched_on(host)
        .iter()
        .filter_map(|(address, suite)| list_name(address, suite))
        .any(|name| !have.iter().any(|file| [IN_RELEASE, RELEASE].iter().any(|last| *file == format!("{name}{last}"))))
}

#[cfg(test)]
mod tests;
