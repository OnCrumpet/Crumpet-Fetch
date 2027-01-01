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
//! Debian, Ubuntu and Kali sign their checksum lists, and that is checked against the
//! keys kept here (`openpgp`). A list that carries such a signature and is not what was
//! signed is not used. One whose signature cannot be had is, as before, and said to match
//! the maker's checksum without "signed".
//!
//! [Run against the five makers' real pages on 2026-12-15, and the three signatures on
//! 2027-01-01: the tests here read copies of them. Fedora's and Arch's are not checked.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::openpgp::{self, Key, Said};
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
    /// Where its checksum list's signature is (what its address ends in beside the list's
    /// own), and the key that made it. None where the list is not signed, or is not checked.
    pub signed: Option<(&'static str, &'static Key)>,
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

/// The keys these makers sign their checksum lists with, each taken from a key server and
/// held against the fingerprint on the maker's own page, 2027-01-01. Fedora's changes with
/// every release and Arch signs its image and not its list: neither is checked.
///
/// <https://www.debian.org/CD/verify>
pub const DEBIAN_KEY: Key = Key {
    fingerprint: "DF9B9C49EAA9298432589D76DA87E80D6294BE9B", // (not shown)
    // (not shown)
    body: "BE0kXpEBEADotFhQLHYo3KgoGE+Rr9wVEms+iQMIrUiYy0H66iGz8L8nw7D5X4wuvpx9OFG2rhEK1wQQYWpPeG26eYDXKJsGpWh1\
           +GbQGp7xVb+kPQYZEUf0tCwi4nBE8gfufMaJF9u+p0oaVq0UohaZ5O7/Qj8NfWa+1v7xEq/p+LeO0OVB68SLlr4hrUCeHAYRiE70\
           7mocjZA7CGCRiY3hFGUVVGfkWYXd7d9J1vnfOJTXgEXbmtR/08NR1sUq+oq45dYea29VcS0Jq8tu8SF4eZvdYfp9Mf5/pB1yyjPc\
           1M2xraoIWx9lmbrgm7+Ws4bUhf8wQHFzb5MzL45ta59PGtercUmdMgYlouZMSU0DxJ/ochA4/XU2dDYwh7TX1zhkJonBoRW0Jkdu\
           3SyGoYnsSiEYzYpjzDLwt5HVo4w/RmC9ustZYajRulacvcRLkpOe/QJAlJsjHjtDAcZBkWc9eNiHnqMX8z5YB3VSYB6LSHh8RCb/\
           NQq2gnIlRZAjPZ5ZeQAADexBKpaMqxVP3YLKR2bQX1uoNa1kfWwXEQzMhHy9gWfTAWzmCWw/UjS80eObjrTZ+mR02yRMqoy1lPcv\
           iE1gd4qHUQTydESmKNeY/z7DRrJX/Oh6oxeL7rLk+/eCftDDUwI07FIas1FXM43JquRVri7hKStpm5o52pSrvr2IKJqLBwARAQAB",
};
/// <https://ubuntu.com/tutorials/how-to-verify-ubuntu>
pub const UBUNTU_KEY: Key = Key {
    fingerprint: "843938DF228D22F7B3742BC0D94AA3F0EFE21092", // (not shown)
    // (not shown)
    body: "BE+tjmgBEAC7pKK78t89DW7mvMoSgiScLfPNF8/TSF380is0hFRL3dOmcXEfNsX26jtv8bdvvtkElB1fPwOntmqSAsrLOuURVQ6G\
           SxH7IDU5QFfaTIsudtLR5YTlC3ZuOTOb1HWEK26fDRXuIWjhFDXJH3KLv+rSrq0+x7ZtH++CHq5XJWk7VUh/wWcGxZefs7+1HTiv\
           ymhjXCOwQvqblzZ5MAec9i4QIXxkqX1HY7ryxGVdjj9lApOnoU5EcSYr08cm7xQEgrdDLAZFQxDYBLDuV6E6jKEfAfwZINSEe4Oc\
           m82vtCF5K0HiwhFU09ky2yogbMuTTi2f8ibN8SbbhZDJlDPd2ZkkpsKNfIALmOiPhHGvXGmtg6FdzRUOSGirSm8tcakpS+d0/IEl\
           bD453sksxg6s3cTs7Q+PudaccyQ0BqatMnzmfxCVOotT65kVnmz2P+4Q0gRSQ/Zi9Inz+OrzWxtn6/Tdw+FMUwvBccxW1r88k6uV\
           Lz23jW/8jOuwnUp4JKmZta/U2UZKTyPyrvTYhp/zK332BEnxiRY4ZfQjA4Iwlw00l4pYBDLLc6TFJtLbDv859UCisXa8MtWYWrlM\
           3YfGFs9k1WemML8u79g2DK8g3VPkD94Q5anqufEGm74K/keOmss8cQoBX9VPFMpS1mFCT+2UdGP0UvMlADct0aFnAwtb9QARAQAB",
};
/// <https://www.kali.org/blog/new-kali-archive-signing-key/>
pub const KALI_KEY: Key = Key {
    fingerprint: "827C8569F2518CC677FECA1AED65462EC8D5E4C5", // (not shown)
    // (not shown)
    body: "BGgBJJUBEADlMTZVDCjrSXIAuYfL3VZt8OoplUdw3mSPlhIjZQmIo2sdzvAFEMSCQ+vWeD4VqV9tBtiVx6j8VSfyW18YHHAkvajW\
           DRg5hPLf80wGxrtXYu+vj3Ri5dOMhrl9fHKIifPOoV3pFTtOk0dB9lkcmtNzjWgwOJduLbjjraE1BBKqc0uaXDCaRJnPYkQuJQcZ\
           xmZVFAo9NP7KSAL1zMvutAd0R3WeMaWpT22nGa3rJj4kj25zV6KnqGnv5kQaY2cTlQHnp6EbiLe5sCE7zIOp5CjwIJhyCyn4zT8K\
           qGB8Sw8PEi9mYlSYwbGzzfAAbBk7Y8xbmvRrkrHzU74jH0iMK566QVu2yl3Dz0hrlliV6vGn2ZWu7qmhlwXSb+q4u46tDbFjdUjY\
           JG2upx5vOm5SewD9snLB4YN2e2qDeQgY16AfpkJa51+uPwTeDCbfuQu3irLWcGRZgpOBgsxqCtpZBmF6ED7L8tntoyjZ9WeB8FnT\
           cv7hx5J1IPCO4K5TvW0SX6ZKp1Jusbkn5hrrFTjOJHhIDVdioM/wYDKkqJ9e25oGAqPkJYRYeuonU1teK+EOLM7ZIbalhukrw0bg\
           Yl9UJRxQMLEhZzoiiCLLiv3oWHAQGFclP+1EzXgbLBviFAU4+DMXfhA6vy8BmS9oTpleS1p3/EOwf2rX/yt4qF7IW9ZXuQARAQAB",
};

/// The makers whose torrents are listed. [Others publish torrents too (the
/// catalogue in the maintainer's notes): these five first, as the maintainer chose,
/// 2026-12-14.]
pub const PUBLISHERS: &[Publisher] = &[
    Publisher {
        name: "Debian", // (not shown)
        words: &["debian"],
        page: "https://www.debian.org/CD/torrent-cd/",
        how: How::Summed(debian_folders),
        signed: Some((".sign", &DEBIAN_KEY)),                         // (not shown)
        first: &["debian-1", "-netinst", "-DVD-1", "-gnome", "-kde"], // (not shown)
    },
    Publisher {
        name: "Ubuntu", // (not shown)
        words: &["ubuntu"],
        page: "https://ubuntu.com/download/alternative-downloads",
        how: How::Releases { index: "https://releases.ubuntu.com/", folder: ubuntu_folder },
        signed: Some((".gpg", &UBUNTU_KEY)), // (not shown)
        first: &["-desktop-"],               // (not shown)
    },
    Publisher {
        name: "Fedora", // (not shown)
        words: &["fedora"],
        page: "https://fedoraproject.org/torrents/",
        how: How::Index("https://torrent.fedoraproject.org/torrents/"),
        signed: None,
        first: &["-Workstation-", "-KDE-Desktop-", "-Server-", "-Silverblue-", "-Kinoite-"], // (not shown)
    },
    Publisher {
        name: "Arch Linux",                  // (not shown)
        words: &["arch linux", "archlinux"], // (not shown)
        page: "https://archlinux.org/download/",
        how: How::Json { list: "https://archlinux.org/releng/releases/json/", site: "https://archlinux.org" },
        signed: None,
        first: &[],
    },
    Publisher {
        name: "Kali Linux",             // (not shown)
        words: &["kali", "kali linux"], // (not shown)
        page: "https://www.kali.org/get-kali/",
        how: How::Summed(kali_folders),
        signed: Some((".gpg", &KALI_KEY)), // (not shown)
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
    /// The list that gives them is signed by its maker (see `Publisher::signed`).
    pub signed: bool,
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
                signed: false,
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
                signed: false,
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
            signed: false,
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
                signed: false,
                name: torrent.file_name,
            })
        })
        .into_iter()
        .collect())
}

/// What a checksum list beside its signature turned out to be (see `Publisher::signed`).
enum Vouched {
    /// The list, and whether its maker's key signed it. Where that is not known, the list is
    /// as good as the server it came from.
    List(String, bool),
    /// It carries that maker's signature and is not what was signed: nothing of it is used.
    Altered,
    /// It did not come.
    Nothing,
}

fn vouched(http: &dyn Http, publisher: &Publisher, address: &str) -> Vouched {
    let Ok(list) = http.get(address) else { return Vouched::Nothing };
    let Some((ending, key)) = publisher.signed else { return Vouched::List(list, false) };
    let sign = format!("{address}{ending}");
    let Ok(signature) = http.get(&sign) else { return Vouched::List(list, false) };
    match openpgp::check(key, list.as_bytes(), &signature) {
        Said::Signed => Vouched::List(list, true),
        Said::Nothing => Vouched::List(list, false),
        // (Perhaps one was kept from before a new release and the other is its own: both are
        // asked for once more, past what is kept.)
        Said::Wrong => {
            let now = |address: &str| {
                let bytes = http.get_only_now(address, &|_| true, 1 << 20).ok()?;
                String::from_utf8(bytes).ok()
            };
            match (now(address), now(&sign)) {
                (Some(list), Some(signature)) if openpgp::check(key, list.as_bytes(), &signature) == Said::Signed => {
                    Vouched::List(list, true)
                }
                _ => Vouched::Altered,
            }
        }
    }
}

/// What a maker lists for this processor, read from its own pages.
pub fn list(http: &dyn Http, publisher: &Publisher, arch: Arch) -> Result<Vec<Listed>> {
    list_and_altered(http, publisher, arch).map(|(found, _)| found)
}

/// The same, and whether a list was left out for not being what its maker signed.
fn list_and_altered(http: &dyn Http, publisher: &Publisher, arch: Arch) -> Result<(Vec<Listed>, bool)> {
    let mut found = Vec::new();
    let mut altered = false;
    match publisher.how {
        How::Summed(folders) => {
            for folder in folders(arch) {
                let sums = format!("{folder}SHA256SUMS"); // (not shown)
                let Ok(index) = http.get(&folder) else { continue };
                let (list, signed) = match vouched(http, publisher, &sums) {
                    Vouched::List(list, signed) => (list, signed),
                    Vouched::Nothing => continue,
                    Vouched::Altered => {
                        altered = true;
                        continue;
                    }
                };
                let listed = summed(&folder, &index, &list, debian_arch(arch));
                found.extend(listed.into_iter().map(|one| Listed { signed, ..one }));
            }
        }
        How::Releases { index, folder } => {
            let releases = newest_releases(&http.get(index)?);
            for release in releases {
                let Some(folder) = folder(&release, arch) else { continue };
                let sums = format!("{folder}SHA256SUMS"); // (not shown)
                let Ok(index) = http.get(&folder) else { continue };
                let (list, signed) = match vouched(http, publisher, &sums) {
                    Vouched::List(list, signed) => (list, signed),
                    Vouched::Nothing => continue,
                    Vouched::Altered => {
                        altered = true;
                        continue;
                    }
                };
                found.extend(of_release(&folder, &index, &list).into_iter().map(|one| Listed { signed, ..one }));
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
    Ok((found, altered))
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
    torrent.signed = listed.signed;
    Ok(torrent)
}

/// What a maker's own list says of a torrent that was fetched from elsewhere.
#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    /// It is the maker's own: here it is, with what it is to be checked against.
    Listed(Box<Torrent>),
    /// None of these makers lists it now, or its list could not be had: there is nothing to
    /// check it against.
    NotListed,
    /// The maker's list is not what its maker signed: somebody changed it, or it is broken.
    Altered,
}

/// Is this torrent of a system called `name` ("Fedora Workstation"), fetched from a page that
/// is not the maker's list (a recipe's), the maker's own one?
pub fn known(
    http: &dyn Http,
    name: &str,
    torrent: &Torrent,
    publishers: &[Publisher],
    arch: Arch,
    folder: &Path,
) -> Known {
    let mut altered = false;
    let base = |path: &str| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    for publisher in named_in(name, publishers) {
        let (all, left_out) = list_and_altered(http, publisher, arch).unwrap_or_default();
        altered |= left_out;
        for listed in all {
            // (Its file is only read where it can be the one: Fedora lists two dozen.)
            let named = listed.name == torrent.name
                || torrent.files.iter().any(|(path, _)| {
                    let file = base(path);
                    file == listed.name || listed.image_sums.iter().any(|(image, _)| *image == file)
                });
            if !named {
                continue;
            }
            if let Ok(found) = read(http, publisher, &listed, folder) {
                if found.hash.eq_ignore_ascii_case(&torrent.hash) {
                    return Known::Listed(Box::new(found));
                }
            }
        }
    }
    match altered {
        true => Known::Altered,
        false => Known::NotListed,
    }
}

/// What a maker's own torrent brought, against the checksums its maker published,
/// once all of it is here at `place` (the file itself for a torrent of one file,
/// else the folder its files are in): `Some(MATCHES)`, `Some(DIFFERS)`, or `None`
/// where there is nothing to check against or a file is not there to check. Each
/// sum is the maker's list's (`Torrent::sums`), else the checksum list the torrent
/// brought beside its image (Fedora's `-CHECKSUM`), which its maker made with it.
/// Whether the list itself was signed by its maker is `Torrent::signed`. [Not for the one
/// a torrent brought.]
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
