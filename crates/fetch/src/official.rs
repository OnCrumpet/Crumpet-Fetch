//! Official torrents: the ones a system's own makers publish beside their downloads.
//!
//! Debian, Ubuntu, Fedora, Arch Linux and Kali hand out their disc images by
//! torrent as well as from their servers. A torrent they publish is their download
//! by another road: it comes from them, and every piece that arrives is checked
//! against it. So it is trusted as their own download is, and not as a torrent from
//! a search site is, which anyone can make and name anything.
//!
//! Only these makers, each read where it lists its torrents itself, over https, and
//! only what that listing vouches for: where a maker's checksum list names the
//! `.torrent` file (Debian, Kali), the file is checked against it; where the list
//! names the image instead (Ubuntu), a torrent of an image it does not name is left
//! out (a withdrawn release's torrent stays listed); Arch's list gives the torrent's
//! own hash, which the file must have. Which images then match their makers'
//! checksums once downloaded is `crate::torrent`'s affair.
//!
//! [Run against the five makers' real pages on 2026-12-15: the tests here read
//! copies of them. The makers' signatures over their checksum lists are not
//! checked here.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::platform::Arch;
use crate::torrent::Torrent;
use serde::Deserialize;
use std::path::Path;

/// A maker whose own torrents are listed, and how to read its list.
#[derive(Clone, Copy, Debug)]
pub struct Publisher {
    /// What it is called: "Debian".
    pub name: &'static str,
    /// What a search names it by, as whole words: "debian", "arch linux".
    pub words: &'static [&'static str],
    /// Its own page about its torrents, for the person to see where they came from.
    pub page: &'static str,
    pub how: How,
    /// What names the images most people want, in that order, to list them first
    /// ("Workstation" of Fedora's two dozen): the rest follow as the maker lists them.
    pub first: &'static [&'static str],
}

/// The ways the makers list their torrents.
#[derive(Clone, Copy, Debug)]
pub enum How {
    /// Folders, each with an index of its `.torrent` files and a `SHA256SUMS` that
    /// names each of them (Debian, Kali). The folders for a processor.
    Summed(fn(Arch) -> Vec<String>),
    /// An index of release folders ("26.04/"), each with the torrents of that
    /// release and a `SHA256SUMS` of its images (Ubuntu): the index, and the folder of
    /// a release for a processor.
    Releases { index: &'static str, folder: fn(&str, Arch) -> Option<String> },
    /// One index of every torrent of every release, each named
    /// `<Name>-<processor>-<release>.torrent` (Fedora).
    Index(&'static str),
    /// A list of releases as JSON, each with its torrent's address and hash (Arch):
    /// the list, and the site its addresses are on.
    Json { list: &'static str, site: &'static str },
}

fn debian_folders(arch: Arch) -> Vec<String> {
    let Some(arch) = debian_arch(arch) else { return Vec::new() };
    let mut folders = vec![
        format!("https://cdimage.debian.org/debian-cd/current/{arch}/bt-cd/"),
        format!("https://cdimage.debian.org/debian-cd/current/{arch}/bt-dvd/"),
    ];
    // (Its live systems, to try before installing, are made for amd64 only.)
    if arch == "amd64" {
        folders.push("https://cdimage.debian.org/debian-cd/current-live/amd64/bt-hybrid/".to_string());
    }
    folders
}

fn kali_folders(arch: Arch) -> Vec<String> {
    match debian_arch(arch) {
        Some("amd64" | "arm64") => vec!["https://cdimage.kali.org/current/".to_string()],
        _ => Vec::new(),
    }
}

fn ubuntu_folder(release: &str, arch: Arch) -> Option<String> {
    match arch {
        Arch::X86_64 => Some(format!("https://releases.ubuntu.com/{release}/")),
        Arch::Aarch64 => Some(format!("https://cdimage.ubuntu.com/releases/{release}/release/")),
        _ => None,
    }
}

/// A processor as Debian and those built on it name it in file names.
fn debian_arch(arch: Arch) -> Option<&'static str> {
    match arch {
        Arch::X86_64 => Some("amd64"),
        Arch::Aarch64 => Some("arm64"),
        Arch::Arm32 => Some("armhf"),
        Arch::Riscv64 => Some("riscv64"),
        Arch::X86 => None,
    }
}

/// The same as Fedora and Arch name it.
fn fedora_arch(arch: Arch) -> Option<&'static str> {
    match arch {
        Arch::X86_64 => Some("x86_64"),
        Arch::Aarch64 => Some("aarch64"),
        _ => None,
    }
}

/// The makers whose torrents are listed. [Others publish torrents too (the
/// catalogue in the maintainer's notes): these five first, as the maintainer chose,
/// 2026-12-14.]
pub const PUBLISHERS: &[Publisher] = &[
    Publisher {
        name: "Debian", // (not shown)
        words: &["debian"],
        page: "https://www.debian.org/CD/torrent-cd/",
        how: How::Summed(debian_folders),
        first: &["debian-1", "-netinst", "-DVD-1", "-gnome", "-kde"], // (not shown)
    },
    Publisher {
        name: "Ubuntu", // (not shown)
        words: &["ubuntu"],
        page: "https://ubuntu.com/download/alternative-downloads",
        how: How::Releases { index: "https://releases.ubuntu.com/", folder: ubuntu_folder },
        first: &["-desktop-"], // (not shown)
    },
    Publisher {
        name: "Fedora", // (not shown)
        words: &["fedora"],
        page: "https://fedoraproject.org/torrents/",
        how: How::Index("https://torrent.fedoraproject.org/torrents/"),
        first: &["-Workstation-", "-KDE-Desktop-", "-Server-", "-Silverblue-", "-Kinoite-"], // (not shown)
    },
    Publisher {
        name: "Arch Linux",                  // (not shown)
        words: &["arch linux", "archlinux"], // (not shown)
        page: "https://archlinux.org/download/",
        how: How::Json { list: "https://archlinux.org/releng/releases/json/", site: "https://archlinux.org" },
        first: &[],
    },
    Publisher {
        name: "Kali Linux",             // (not shown)
        words: &["kali", "kali linux"], // (not shown)
        page: "https://www.kali.org/get-kali/",
        how: How::Summed(kali_folders),
        first: &["-installer-amd64", "-installer-arm64", "-live-amd64", "-live-arm64"], // (not shown)
    },
];

/// The makers a search names, among `publishers`: "debian netinst" names Debian,
/// "arch" alone nobody (it is a word for many other things).
pub fn named_in<'a>(query: &str, publishers: &'a [Publisher]) -> Vec<&'a Publisher> {
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect();
    let said = format!(" {} ", words.join(" "));
    publishers
        .iter()
        .filter(|publisher| publisher.words.iter().any(|word| said.contains(&format!(" {word} "))))
        .collect()
}

/// One torrent a maker lists, before its file is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The address of its `.torrent` file.
    pub file: String,
    /// The name it is listed under, without ".torrent".
    pub name: String,
    /// The SHA-256 the maker's list gives for the `.torrent` file itself.
    pub sha256: Option<String>,
    /// The torrent's own hash, where the maker's list gives it.
    pub hash: Option<String>,
    /// Its whole size, where the list gives it, and when it was published (seconds
    /// since 1970).
    pub size: Option<u64>,
    pub published: Option<i64>,
    /// The SHA-256 its maker published for the image itself, where its list gives
    /// one, by the image's name: what the download is checked against once it is
    /// here (see `check`).
    pub image_sums: Vec<(String, String)>,
}

/// The files a web server's index of a folder links to that end in `ending`: the
/// ones in that folder itself, in their order, each once.
pub fn links(index: &str, ending: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for piece in index.split("href=\"").skip(1) {
        let Some(link) = piece.split('"').next() else { continue };
        let plain = !link.contains(['/', '?', '#', ':', '\\']) && !link.starts_with('.');
        if plain && link.ends_with(ending) && link.len() > ending.len() && !found.iter().any(|f| f == link) {
            found.push(link.to_string());
        }
    }
    found
}

/// A checksum list, as its file name and SHA-256 pairs, in any of the three
/// shapes makers write one in: `<hex>  <name>` (GNU), `<hex> *<name>` (GNU, read
/// as bytes) and `SHA256 (<name>) = <hex>` (BSD). Lines of anything else (a
/// signature's, a comment) are passed over.
pub fn sums(list: &str) -> Vec<(String, String)> {
    let hex = |text: &str| text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit());
    let mut found = Vec::new();
    for line in list.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("SHA256 (") {
            if let Some((name, sum)) = rest.rsplit_once(") = ") {
                if hex(sum.trim()) {
                    found.push((name.to_string(), sum.trim().to_ascii_lowercase()));
                }
            }
            continue;
        }
        let Some((sum, name)) = line.split_once(' ') else { continue };
        let name = name.trim_start().trim_start_matches('*');
        if hex(sum) && !name.is_empty() {
            found.push((name.to_string(), sum.to_ascii_lowercase()));
        }
    }
    found
}

/// What a folder of summed torrents lists (see `How::Summed`): each torrent its
/// checksum list names, with the checksum of its file. One the list does not name
/// is not vouched for and is left out.
pub fn summed(folder: &str, index: &str, list: &str, arch: Option<&str>) -> Vec<Listed> {
    let sums = sums(list);
    links(index, ".torrent")
        .into_iter()
        // (Kali's one folder holds every processor's: "-amd64." and "-arm64.";
        // Debian's are by processor, "-amd64-netinst".)
        .filter(|name| {
            arch.is_none_or(|arch| name.contains(&format!("-{arch}.")) || name.contains(&format!("-{arch}-")))
        })
        .filter_map(|name| {
            let sum = sums.iter().find(|(listed, _)| *listed == name)?.1.clone();
            let image = name.trim_end_matches(".torrent").to_string();
            Some(Listed {
                file: format!("{folder}{name}"),
                sha256: Some(sum),
                hash: None,
                size: None,
                published: None,
                image_sums: sums.iter().filter(|(listed, _)| *listed == image).cloned().collect(),
                name: image,
            })
        })
        .collect()
}

/// The newest release folders of a release index (see `How::Releases`): the newest
/// release, and the newest that is supported for long ("26.04" of "26.10", by
/// Ubuntu's rule that those are the April releases of even years).
pub fn newest_releases(index: &str) -> Vec<String> {
    let mut releases: Vec<(u32, u32)> = links_to_folders(index)
        .iter()
        .filter_map(|name| {
            let (year, month) = name.split_once('.')?;
            Some((year.parse().ok()?, month.parse().ok()?))
        })
        .filter(|(year, month)| *year < 100 && *month <= 12)
        .collect();
    releases.sort_unstable();
    releases.dedup();
    let mut chosen: Vec<(u32, u32)> = releases.last().copied().into_iter().collect();
    if let Some(long) = releases.iter().rev().find(|(year, month)| year % 2 == 0 && *month == 4) {
        if !chosen.contains(long) {
            chosen.push(*long);
        }
    }
    chosen.into_iter().map(|(year, month)| format!("{year}.{month:02}")).collect()
}

/// The folders an index links to by a plain name: "26.04" for `href="26.04/"`.
fn links_to_folders(index: &str) -> Vec<String> {
    index
        .split("href=\"")
        .skip(1)
        .filter_map(|piece| piece.split('"').next())
        .filter_map(|link| link.strip_suffix('/'))
        .filter(|name| !name.is_empty() && !name.contains(['/', '?', ':']))
        .map(String::from)
        .collect()
}

/// What one release folder lists (see `How::Releases`): each torrent of an image
/// its checksum list names, but for one of a test release ("-beta-").
pub fn of_release(folder: &str, index: &str, list: &str) -> Vec<Listed> {
    let sums = sums(list);
    links(index, ".torrent")
        .into_iter()
        .filter(|name| {
            let image = name.trim_end_matches(".torrent");
            let test = ["-beta", "-rc", "-snapshot"].iter().any(|word| image.contains(word));
            !test && sums.iter().any(|(listed, _)| listed == image)
        })
        .map(|name| {
            let image = name.trim_end_matches(".torrent").to_string();
            Listed {
                file: format!("{folder}{name}"),
                sha256: None,
                hash: None,
                size: None,
                published: None,
                image_sums: sums.iter().filter(|(listed, _)| *listed == image).cloned().collect(),
                name: image,
            }
        })
        .collect()
}

/// What an index of every torrent lists for a processor (see `How::Index`): those
/// of the newest release that has any for it.
pub fn of_index(base: &str, index: &str, arch: &str) -> Vec<Listed> {
    let mut found: Vec<(u32, String)> = links(index, ".torrent")
        .into_iter()
        .filter_map(|name| {
            let stem = name.strip_suffix(".torrent")?;
            let (rest, release) = stem.rsplit_once('-')?;
            let release: u32 = release.parse().ok()?;
            rest.ends_with(&format!("-{arch}")).then_some((release, name))
        })
        .collect();
    let newest = found.iter().map(|(release, _)| *release).max();
    found.retain(|(release, _)| Some(*release) == newest);
    found
        .into_iter()
        .map(|(_, name)| Listed {
            file: format!("{base}{name}"),
            name: name.trim_end_matches(".torrent").to_string(),
            sha256: None,
            hash: None,
            size: None,
            published: None,
            // (Fedora's checksum list comes inside each torrent: see `check`.)
            image_sums: Vec::new(),
        })
        .collect()
}

#[derive(Deserialize)]
struct Releases {
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    available: bool,
    #[serde(default)]
    release_date: String,
    #[serde(default)]
    torrent_url: Option<String>,
    #[serde(default)]
    sha256_sum: Option<String>,
    #[serde(default)]
    torrent: Option<ReleaseTorrent>,
}

#[derive(Deserialize)]
struct ReleaseTorrent {
    #[serde(default)]
    file_name: String,
    #[serde(default)]
    file_length: Option<u64>,
    #[serde(default)]
    info_hash: Option<String>,
}

/// The newest release a JSON list says is available (see `How::Json`), with the
/// torrent's own hash, which the file must have.
pub fn of_json(site: &str, list: &str) -> Result<Vec<Listed>> {
    let releases: Releases = serde_json::from_str(list).map_err(|e| Error::Parse(e.to_string()))?;
    let newest = releases.releases.into_iter().find(|release| release.available && release.torrent_url.is_some());
    Ok(newest
        .and_then(|release| {
            let address = release.torrent_url?;
            let torrent = release.torrent?;
            let hash = torrent.info_hash.filter(|hash| crate::torrent::valid_hash(hash))?;
            Some(Listed {
                file: format!("{site}{address}"),
                sha256: None,
                hash: Some(hash.to_ascii_lowercase()),
                size: torrent.file_length,
                published: crate::indexers::unix_of_date(&release.release_date),
                image_sums: release
                    .sha256_sum
                    .filter(|sum| sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()))
                    .map(|sum| (torrent.file_name.clone(), sum.to_ascii_lowercase()))
                    .into_iter()
                    .collect(),
                name: torrent.file_name,
            })
        })
        .into_iter()
        .collect())
}

/// What a maker lists for this processor, read from its own pages.
pub fn list(http: &dyn Http, publisher: &Publisher, arch: Arch) -> Result<Vec<Listed>> {
    let mut found = Vec::new();
    match publisher.how {
        How::Summed(folders) => {
            for folder in folders(arch) {
                let sums = format!("{folder}SHA256SUMS"); // (not shown)
                let (Ok(index), Ok(list)) = (http.get(&folder), http.get(&sums)) else { continue };
                found.extend(summed(&folder, &index, &list, debian_arch(arch)));
            }
        }
        How::Releases { index, folder } => {
            let releases = newest_releases(&http.get(index)?);
            for release in releases {
                let Some(folder) = folder(&release, arch) else { continue };
                let sums = format!("{folder}SHA256SUMS"); // (not shown)
                let (Ok(index), Ok(list)) = (http.get(&folder), http.get(&sums)) else { continue };
                found.extend(of_release(&folder, &index, &list));
            }
        }
        How::Index(base) => {
            if let Some(arch) = fedora_arch(arch) {
                found.extend(of_index(base, &http.get(base)?, arch));
            }
        }
        How::Json { list, site } => {
            if arch == Arch::X86_64 {
                found.extend(of_json(site, &http.get(list)?)?);
            }
        }
    }
    // Those most people want first, the rest as the maker lists them.
    let rank =
        |listed: &Listed| publisher.first.iter().position(|word| listed.name.contains(word)).unwrap_or(usize::MAX);
    found.sort_by_key(rank);
    Ok(found)
}

/// A listed torrent's file, fetched and read, if it is what the maker's list
/// vouches for: its checksum, or its hash, where the list gives one. `folder` is
/// where it is kept while it is read.
pub fn read(http: &dyn Http, publisher: &Publisher, listed: &Listed, folder: &Path) -> Result<Torrent> {
    if !listed.file.starts_with("https://") {
        return Err(Error::Unsupported("An official torrent is fetched over https only.".to_string()));
    }
    std::fs::create_dir_all(folder)?;
    let file = folder.join(crate::plan::safe_file_name(&format!("{}.torrent", listed.name)));
    let sum = http.download(&listed.file, &file, &mut |_, _| true)?;
    let bytes = std::fs::read(&file);
    let _ = std::fs::remove_file(&file);
    if let Some(expected) = &listed.sha256 {
        if !expected.eq_ignore_ascii_case(&sum) {
            return Err(Error::DigestMismatch { expected: expected.clone(), actual: sum });
        }
    }
    let mut torrent = crate::torrent::from_file(&bytes?)?;
    if let Some(hash) = &listed.hash {
        if !hash.eq_ignore_ascii_case(&torrent.hash) {
            return Err(Error::DigestMismatch { expected: hash.clone(), actual: torrent.hash });
        }
    }
    torrent.file = listed.file.clone();
    torrent.file_sha256 = sum;
    torrent.official = publisher.name.to_string();
    torrent.site = publisher.name.to_string();
    torrent.page = publisher.page.to_string();
    if torrent.name.is_empty() {
        torrent.name = listed.name.clone();
    }
    if torrent.size == 0 {
        torrent.size = listed.size.unwrap_or(0);
    }
    torrent.published = listed.published;
    torrent.sums = listed.image_sums.clone();
    Ok(torrent)
}

/// What a maker's own torrent brought, against the checksums its maker published,
/// once all of it is here at `place` (the file itself for a torrent of one file,
/// else the folder its files are in): `Some(MATCHES)`, `Some(DIFFERS)`, or `None`
/// where there is nothing to check against or a file is not there to check. Each
/// sum is the maker's list's (`Torrent::sums`), else the checksum list the torrent
/// brought beside its image (Fedora's `-CHECKSUM`), which its maker made with it.
/// [The makers' signatures over those lists are not checked.]
pub fn check(torrent: &Torrent, place: &Path) -> Option<&'static str> {
    use crate::torrent::{DIFFERS, MATCHES};
    let single = place.is_file();
    let base = |path: &str| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    let on_disk = |path: &str| -> std::path::PathBuf {
        if single {
            return place.to_path_buf();
        }
        let direct = place.join(path);
        // (A client may count the torrent's own folder in a file's path, or not.)
        match (direct.exists(), path.split_once(['/', '\\'])) {
            (false, Some((_, rest))) => place.join(rest),
            _ => direct,
        }
    };
    let mut expected = torrent.sums.clone();
    if expected.is_empty() {
        for (path, size) in torrent.files.iter().filter(|(_, size)| *size < 1 << 20) {
            let name = base(path);
            let list = name.ends_with("-CHECKSUM") || name == "SHA256SUMS" || name.ends_with(".sha256"); // (not shown)
            if let (true, Ok(text)) = (list && *size > 0, std::fs::read_to_string(on_disk(path))) {
                expected.extend(sums(&text));
            }
        }
    }
    let wanted: Vec<(&String, &String)> = torrent
        .files
        .iter()
        .filter_map(|(path, _)| expected.iter().find(|(name, _)| *name == base(path)).map(|(_, sum)| (path, sum)))
        .collect();
    if wanted.is_empty() {
        return None;
    }
    for (path, sum) in wanted {
        let actual = sha256_of(&on_disk(path))?;
        if !actual.eq_ignore_ascii_case(sum) {
            return Some(DIFFERS);
        }
    }
    Some(MATCHES)
}

/// A file's SHA-256, read a little at a time (an image is gigabytes).
fn sha256_of(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(crate::http::hex(&hasher.finalize()))
}

/// Every official torrent of the makers a search names, for this processor, read:
/// at most `limit` of each maker's. One that cannot be read, or is not what its
/// maker's list says, is left out.
pub fn found(
    http: &dyn Http,
    query: &str,
    publishers: &[Publisher],
    arch: Arch,
    folder: &Path,
    limit: usize,
) -> Vec<Torrent> {
    let mut torrents = Vec::new();
    for publisher in named_in(query, publishers) {
        let listed = list(http, publisher, arch).unwrap_or_default();
        // All at once: each is a small file, but Fedora has two dozen.
        let read: Vec<Torrent> = std::thread::scope(|scope| {
            let jobs: Vec<_> = listed
                .iter()
                .take(limit.max(1))
                .map(|listed| scope.spawn(move || read(http, publisher, listed, folder).ok()))
                .collect();
            jobs.into_iter().filter_map(|job| job.join().ok().flatten()).collect()
        });
        torrents.extend(read);
    }
    torrents
}

#[cfg(test)]
mod tests;
