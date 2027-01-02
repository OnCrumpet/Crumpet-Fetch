use super::*;

// Copies of the makers' own pages, as they were on 2026-12-15.
const DEBIAN_CD: &str = include_str!("../../tests/fixtures/official/debian-bt-cd.html");
const DEBIAN_CD_SUMS: &str = include_str!("../../tests/fixtures/official/debian-bt-cd-SHA256SUMS");
const DEBIAN_LIVE: &str = include_str!("../../tests/fixtures/official/debian-live.html");
const DEBIAN_LIVE_SUMS: &str = include_str!("../../tests/fixtures/official/debian-live-SHA256SUMS");
const UBUNTU: &str = include_str!("../../tests/fixtures/official/ubuntu-releases.html");
const UBUNTU_2610: &str = include_str!("../../tests/fixtures/official/ubuntu-2610.html");
const UBUNTU_2610_SUMS: &str = include_str!("../../tests/fixtures/official/ubuntu-2610-SHA256SUMS");
const FEDORA: &str = include_str!("../../tests/fixtures/official/fedora-torrents.html");
const ARCH: &str = include_str!("../../tests/fixtures/official/arch-releases.json");
const KALI: &str = include_str!("../../tests/fixtures/official/kali-current.html");
const KALI_SUMS: &str = include_str!("../../tests/fixtures/official/kali-SHA256SUMS");

fn names(listed: &[Listed]) -> Vec<&str> {
    listed.iter().map(|one| one.name.as_str()).collect()
}

#[test]
fn a_search_names_a_maker_by_a_whole_word() {
    let named = |query: &str| named_in(query, PUBLISHERS).iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(named("Debian"), ["Debian"]);
    assert_eq!(named("debian netinst"), ["Debian"]);
    assert_eq!(named("Arch Linux"), ["Arch Linux"]);
    assert_eq!(named("archlinux iso"), ["Arch Linux"]);
    assert_eq!(named("kali"), ["Kali Linux"]);
    // "arch" is a word for many things, and a word inside another names nobody.
    assert!(named("arch").is_empty());
    assert!(named("search").is_empty() && named("debianized").is_empty() && named("fedoras").is_empty());
}

#[test]
fn checksum_lists_are_read_in_all_three_shapes() {
    let a = "3770c7a54890f7574a68a8b402e553806a81d6bccfb379554caad3a9a857931e";
    let b = "487F87FAAF547EA30E0ABA4D5B53346292571256B25333A978DB1692BCEE9DD2";
    let list = format!(
        "{a}  debian-13.8.0-amd64-netinst.iso\n{b} *ubuntu-26.04-desktop-amd64.iso\n\
         # Fedora-Workstation-Live-45-1.4.x86_64.iso: 2541748224 bytes\n\
         SHA256 (Fedora-Workstation-Live-45-1.4.x86_64.iso) = {a}\n\
         -----BEGIN PGP SIGNATURE-----\nnot a sum\n"
    );
    assert_eq!(
        sums(&list),
        [
            ("debian-13.8.0-amd64-netinst.iso".to_string(), a.to_string()),
            ("ubuntu-26.04-desktop-amd64.iso".to_string(), b.to_ascii_lowercase()),
            ("Fedora-Workstation-Live-45-1.4.x86_64.iso".to_string(), a.to_string()),
        ]
    );
}

#[test]
fn debian_lists_each_torrent_its_checksum_list_names_with_that_checksum() {
    let folder = "https://cdimage.debian.org/debian-cd/current/amd64/bt-cd/";
    let listed = summed(folder, DEBIAN_CD, DEBIAN_CD_SUMS, Some("amd64"));
    assert_eq!(
        names(&listed),
        [
            "debian-13.8.0-amd64-netinst.iso",
            "debian-edu-13.8.0-amd64-netinst.iso",
            "debian-mac-13.8.0-amd64-netinst.iso"
        ]
    );
    let first = &listed[0];
    assert_eq!(first.file, format!("{folder}debian-13.8.0-amd64-netinst.iso.torrent"));
    assert_eq!(first.sha256.as_deref(), Some("d05f1635c5009507d87b0594b2d97fb1913ae8fd6c9ae8cbebb54476683ec235"));
    // And the image's own, to check the download against.
    let netinst = "3770c7a54890f7574a68a8b402e553806a81d6bccfb379554caad3a9a857931e".to_string();
    assert_eq!(first.image_sums, [("debian-13.8.0-amd64-netinst.iso".to_string(), netinst)]);
    // Its live systems, each with its desktop.
    let live = summed(
        "https://cdimage.debian.org/debian-cd/current-live/amd64/bt-hybrid/",
        DEBIAN_LIVE,
        DEBIAN_LIVE_SUMS,
        Some("amd64"),
    );
    assert_eq!(live.len(), 9);
    assert!(names(&live).contains(&"debian-live-13.8.0-amd64-gnome.iso"));
    // A torrent the list does not name is not vouched for.
    let unnamed = DEBIAN_CD_SUMS.lines().filter(|line| !line.ends_with("debian-edu-13.8.0-amd64-netinst.iso.torrent"));
    let unnamed: String = unnamed.map(|line| format!("{line}\n")).collect();
    assert!(
        !names(&summed(folder, DEBIAN_CD, &unnamed, Some("amd64"))).contains(&"debian-edu-13.8.0-amd64-netinst.iso")
    );
}

#[test]
fn kali_lists_this_processors_torrents_from_its_one_folder() {
    let folder = "https://cdimage.kali.org/current/";
    let amd64 = summed(folder, KALI, KALI_SUMS, Some("amd64"));
    let arm64 = summed(folder, KALI, KALI_SUMS, Some("arm64"));
    assert!(names(&amd64).contains(&"kali-linux-2026.3-live-amd64.iso"));
    assert!(names(&amd64).iter().all(|name| name.contains("-amd64.")));
    assert_eq!(
        names(&arm64),
        [
            "kali-linux-2026.3-installer-arm64.iso",
            "kali-linux-2026.3-installer-netinst-arm64.iso",
            "kali-linux-2026.3-live-arm64.iso"
        ]
    );
    assert!(amd64.iter().chain(&arm64).all(|one| one.sha256.as_ref().is_some_and(|sum| sum.len() == 64)));
}

#[test]
fn ubuntu_lists_the_newest_release_and_the_newest_long_supported_one() {
    assert_eq!(newest_releases(UBUNTU), ["26.10", "26.04"]);
    // A long-supported one is the newest already.
    assert_eq!(newest_releases(r#"<a href="24.04/">x</a><a href="26.04/">x</a><a href="25.10/">x</a>"#), ["26.04"]);
    // Its test release's torrents are left out, and so is a torrent of an image its
    // checksum list does not name (one withdrawn).
    let folder = "https://releases.ubuntu.com/26.10/";
    assert_eq!(
        names(&of_release(folder, UBUNTU_2610, UBUNTU_2610_SUMS)),
        ["ubuntu-26.10-desktop-amd64.iso", "ubuntu-26.10-live-server-amd64.iso"]
    );
    let withdrawn: String =
        UBUNTU_2610_SUMS.lines().filter(|line| !line.contains("live-server")).map(|line| format!("{line}\n")).collect();
    assert_eq!(names(&of_release(folder, UBUNTU_2610, &withdrawn)), ["ubuntu-26.10-desktop-amd64.iso"]);
    assert_eq!(
        of_release(folder, UBUNTU_2610, UBUNTU_2610_SUMS)[0].file,
        format!("{folder}ubuntu-26.10-desktop-amd64.iso.torrent")
    );
}

#[test]
fn fedora_lists_the_newest_release_for_this_processor() {
    let base = "https://torrent.fedoraproject.org/torrents/";
    let x86 = of_index(base, FEDORA, "x86_64");
    assert!(names(&x86).contains(&"Fedora-Workstation-Live-x86_64-45"));
    assert!(names(&x86).iter().all(|name| name.ends_with("-x86_64-45")));
    let arm = of_index(base, FEDORA, "aarch64");
    assert!(names(&arm).contains(&"Fedora-Workstation-Live-aarch64-45"));
    assert!(names(&arm).iter().all(|name| name.ends_with("-aarch64-45")));
    assert_eq!(x86[0].file, format!("{base}{}.torrent", x86[0].name));
}

#[test]
fn arch_lists_its_newest_available_release_with_the_torrents_own_hash() {
    let listed = of_json("https://archlinux.org", ARCH).unwrap();
    assert_eq!(listed.len(), 1);
    let one = &listed[0];
    assert_eq!(one.name, "archlinux-2026.12.01-x86_64.iso");
    assert_eq!(one.file, "https://archlinux.org/releng/releases/2026.12.01/torrent/");
    assert_eq!(one.hash.as_deref(), Some("183b68f910ff6d73eaac7e06d65042324b09c413"));
    assert_eq!(one.size, Some(1_333_084_160));
    let sum = "f8afaefe7db7f33017f6b510526f565867b4482977c68e8b2d3b6471f274f468".to_string();
    assert_eq!(one.image_sums, [("archlinux-2026.12.01-x86_64.iso".to_string(), sum)]);
    assert_eq!(one.published.map(crate::model::date_from_unix).as_deref(), Some("2026-12-01"));
}

/// A maker's pages, as a fake web: each address and what it answers.
struct Pages(Vec<(String, Vec<u8>)>);

impl Http for Pages {
    fn get(&self, url: &str) -> Result<String> {
        let found = self.0.iter().find(|(at, _)| at == url).ok_or_else(|| Error::NotFound(url.to_string()))?;
        Ok(String::from_utf8_lossy(&found.1).into_owned())
    }
    fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        use sha2::{Digest, Sha256};
        let found = self.0.iter().find(|(at, _)| at == url).ok_or_else(|| Error::NotFound(url.to_string()))?;
        std::fs::write(dest, &found.1)?;
        Ok(crate::http::hex(&Sha256::digest(&found.1)))
    }
}

/// A small, real torrent file of one file.
const TORRENT: &[u8] =
    b"d8:announce30:udp://tracker.example.org:13374:infod6:lengthi300e4:name9:Demo file12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";

#[test]
fn a_torrent_is_read_only_where_it_is_what_its_makers_list_says() {
    use sha2::{Digest, Sha256};
    let folder = std::env::temp_dir().join(format!("crumpet-official-{}", std::process::id()));
    let sum = crate::http::hex(&Sha256::digest(TORRENT));
    let address = "https://cd.example.org/current/amd64/bt-cd/one-1.0-amd64.iso.torrent";
    let web = Pages(vec![(address.to_string(), TORRENT.to_vec())]);
    let listed = Listed {
        file: address.to_string(),
        name: "one-1.0-amd64.iso".to_string(),
        sha256: Some(sum.clone()),
        hash: None,
        size: None,
        published: None,
        image_sums: vec![("Demo file".to_string(), "a".repeat(64))],
        signed: true,
    };
    let torrent = read(&web, &PUBLISHERS[0], &listed, &folder).unwrap();
    assert_eq!((torrent.official.as_str(), torrent.site.as_str()), ("Debian", "Debian"));
    assert_eq!((torrent.file.as_str(), torrent.file_sha256.as_str()), (address, sum.as_str()));
    assert_eq!((torrent.name.as_str(), torrent.size), ("Demo file", 300));
    assert_eq!(torrent.sums, [("Demo file".to_string(), "a".repeat(64))]);
    assert!(torrent.signed);
    // Another file at that address than the one listed, or another torrent than the
    // hash the list gives, is refused.
    let wrong = Listed { sha256: Some("0".repeat(64)), ..listed.clone() };
    assert!(matches!(read(&web, &PUBLISHERS[0], &wrong, &folder), Err(Error::DigestMismatch { .. })));
    let other = Listed { sha256: None, hash: Some("1".repeat(40)), ..listed.clone() };
    assert!(matches!(read(&web, &PUBLISHERS[0], &other, &folder), Err(Error::DigestMismatch { .. })));
    // And nothing but https.
    let plain = Listed { file: address.replace("https:", "http:"), ..listed };
    assert!(read(&web, &PUBLISHERS[0], &plain, &folder).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_search_finds_the_torrents_of_the_makers_it_names() {
    let folder = std::env::temp_dir().join(format!("crumpet-official-found-{}", std::process::id()));
    use sha2::{Digest, Sha256};
    let sum = crate::http::hex(&Sha256::digest(TORRENT));
    let base = "https://cdimage.kali.org/current/";
    let web = Pages(vec![
        (base.to_string(), br#"<a href="kali-linux-2026.3-live-amd64.iso.torrent">x</a>"#.to_vec()),
        (format!("{base}SHA256SUMS"), format!("{sum}  kali-linux-2026.3-live-amd64.iso.torrent\n").into_bytes()),
        (format!("{base}kali-linux-2026.3-live-amd64.iso.torrent"), TORRENT.to_vec()),
    ]);
    let found = found(&web, "kali live", PUBLISHERS, Arch::X86_64, &folder, 10);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].official, "Kali Linux");
    assert!(super::found(&web, "kali live", PUBLISHERS, Arch::Riscv64, &folder, 10).is_empty());
    assert!(super::found(&web, "something else", PUBLISHERS, Arch::X86_64, &folder, 10).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_demo_has_a_made_up_maker_of_its_own_and_asks_no_real_one() {
    let catalog = crate::catalog::Catalog::demo(crate::Platform::preset("linux-x64-arch").unwrap());
    let folder = std::env::temp_dir().join(format!("crumpet-official-demo-{}", std::process::id()));
    let found = catalog.search_official("harbor linux", &folder);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|app| app.name == "Harbor Linux" && app.author == "Harbor Linux" && app.verified));
    assert!(found.iter().all(|app| app.summary.starts_with("An official torrent from Harbor Linux, ")));
    assert!(catalog.search_official("debian", &folder).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_images_most_people_want_are_listed_first() {
    let base = "https://torrent.fedoraproject.org/torrents/";
    let web = Pages(vec![(base.to_string(), FEDORA.as_bytes().to_vec())]);
    let listed = list(&web, &PUBLISHERS[2], Arch::X86_64).unwrap();
    assert_eq!(listed[0].name, "Fedora-Workstation-Live-x86_64-45");
    assert!(listed[1].name.contains("-KDE-Desktop-"), "{:?}", names(&listed));
    // The rest as Fedora lists them.
    assert!(listed.len() > 10);
}

#[test]
fn what_arrived_is_checked_against_what_its_maker_published() {
    use crate::torrent::{DIFFERS, MATCHES};
    use sha2::{Digest, Sha256};
    let folder = std::env::temp_dir().join(format!("crumpet-official-check-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("Fedora")).unwrap();
    let image = folder.join("one-1.0-amd64.iso");
    std::fs::write(&image, b"an image").unwrap();
    let sum = crate::http::hex(&Sha256::digest(b"an image"));
    // One file, with the sum its maker's list gave.
    let mut one = Torrent {
        name: "one-1.0-amd64.iso".into(),
        files: vec![("one-1.0-amd64.iso".into(), 8)],
        sums: vec![("one-1.0-amd64.iso".into(), sum.clone())],
        ..Torrent::default()
    };
    assert_eq!(check(&one, &image), Some(MATCHES));
    one.sums[0].1 = "0".repeat(64);
    assert_eq!(check(&one, &image), Some(DIFFERS));
    // Nothing to check against, or nothing there to check: nothing is said.
    assert_eq!(check(&Torrent { sums: Vec::new(), ..one.clone() }, &image), None);
    assert_eq!(check(&one, &folder.join("gone.iso")), None);
    // Fedora's: the checksum list it brought beside its image, in BSD's shape and
    // signed around, whichever way the client counts the torrent's own folder.
    std::fs::write(folder.join("Fedora/Fedora-45.iso"), b"an image").unwrap();
    let list =
        format!("-----BEGIN PGP SIGNED MESSAGE-----\n# Fedora-45.iso: 8 bytes\nSHA256 (Fedora-45.iso) = {sum}\n");
    std::fs::write(folder.join("Fedora/Fedora-45-CHECKSUM"), list).unwrap();
    let fedora = Torrent {
        name: "Fedora".into(),
        files: vec![("Fedora/Fedora-45.iso".into(), 8), ("Fedora/Fedora-45-CHECKSUM".into(), 120)],
        ..Torrent::default()
    };
    assert_eq!(check(&fedora, &folder), Some(MATCHES));
    assert_eq!(check(&fedora, &folder.join("Fedora")), Some(MATCHES));
    std::fs::write(folder.join("Fedora/Fedora-45.iso"), b"another").unwrap();
    assert_eq!(check(&fedora, &folder), Some(DIFFERS));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Debian's list beside its signature is its own; changed by one digit it is not used at
/// all; and without the signature it is as good as its server, and not said to be signed.
#[test]
fn a_list_that_is_not_what_its_maker_signed_is_not_used() {
    const SIGN: &str = include_str!("../../tests/fixtures/official/debian-bt-cd-SHA256SUMS.sign");
    let folder = "https://cdimage.debian.org/debian-cd/current/amd64/bt-cd/";
    let pages = |sums: &str, sign: Option<&str>| {
        let mut pages = vec![
            (folder.to_string(), DEBIAN_CD.as_bytes().to_vec()),
            (format!("{folder}SHA256SUMS"), sums.as_bytes().to_vec()),
        ];
        pages.extend(sign.map(|sign| (format!("{folder}SHA256SUMS.sign"), sign.as_bytes().to_vec())));
        list(&Pages(pages), &PUBLISHERS[0], Arch::X86_64).unwrap()
    };
    let signed = pages(DEBIAN_CD_SUMS, Some(SIGN));
    assert!(signed.len() == 3 && signed.iter().all(|one| one.signed));
    let without = pages(DEBIAN_CD_SUMS, None);
    assert!(without.len() == 3 && without.iter().all(|one| !one.signed));
    let changed = DEBIAN_CD_SUMS.replacen("3770", "3771", 1);
    assert!(pages(&changed, Some(SIGN)).is_empty());
}

/// A system fetched from its recipe's page is the maker's own torrent where the maker's
/// list has the very same one, and only then.
#[test]
fn a_torrent_from_a_recipe_is_known_by_its_makers_list() {
    use sha2::{Digest, Sha256};
    let folder = std::env::temp_dir().join(format!("crumpet-official-known-{}", std::process::id()));
    let file_sum = crate::http::hex(&Sha256::digest(TORRENT));
    let (base, image) = ("https://cdimage.kali.org/current/", "kali-linux-2026.3-live-amd64.iso");
    let web = Pages(vec![
        (base.to_string(), format!(r#"<a href="{image}.torrent">x</a>"#).into_bytes()),
        (
            format!("{base}SHA256SUMS"),
            format!("{file_sum}  {image}.torrent\n{}  {image}\n", "a".repeat(64)).into_bytes(),
        ),
        (format!("{base}{image}.torrent"), TORRENT.to_vec()),
    ]);
    let mut mine = Torrent {
        hash: crate::torrent::from_file(TORRENT).unwrap().hash,
        name: image.into(),
        files: vec![(image.into(), 300)],
        ..Torrent::default()
    };
    let ask = |torrent: &Torrent, name: &str| known(&web, name, torrent, PUBLISHERS, Arch::X86_64, &folder);
    let Known::Listed(found) = ask(&mine, "Kali Linux") else { panic!("it is listed") };
    assert_eq!((found.official.as_str(), found.signed), ("Kali Linux", false));
    assert_eq!(found.sums, [(image.to_string(), "a".repeat(64))]);
    assert_eq!(ask(&mine, "Linux Mint"), Known::NotListed);
    mine.hash = "0".repeat(40);
    assert_eq!(ask(&mine, "Kali Linux"), Known::NotListed, "another torrent of the same name");
    // A list that is not the one that was signed is told apart from one that lacks it.
    const SIGNED: &str = include_str!("../../tests/fixtures/official/kali-2026.4-SHA256SUMS.gpg");
    let mut altered = web.0.clone();
    altered.push((format!("{base}SHA256SUMS.gpg"), SIGNED.as_bytes().to_vec()));
    let said = known(&Pages(altered), "Kali Linux", &mine, PUBLISHERS, Arch::X86_64, &folder);
    assert_eq!(said, Known::Altered);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Ubuntu's, by its release's folder, is held against its key too; and a list kept from before
/// beside a signature of today's is asked for again, and is no altered one.
#[test]
fn a_list_kept_from_before_is_asked_for_again() {
    const LIST: &str = include_str!("../../tests/fixtures/official/ubuntu-2604-SHA256SUMS");
    const SIGN: &str = include_str!("../../tests/fixtures/official/ubuntu-2604-SHA256SUMS.gpg");
    struct Kept(Pages, &'static str);
    impl Http for Kept {
        fn get(&self, url: &str) -> Result<String> {
            match url.ends_with("/SHA256SUMS") {
                true => Ok(self.1.to_string()),
                false => self.0.get(url),
            }
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!("only the list is read")
        }
        fn get_only_now(&self, url: &str, _: &dyn Fn(&str) -> bool, _: u64) -> Result<Vec<u8>> {
            self.0.get(url).map(String::into_bytes)
        }
    }
    let ubuntu = PUBLISHERS.iter().find(|one| one.name == "Ubuntu").unwrap();
    let How::Releases { index, folder } = ubuntu.how else { panic!("by its releases") };
    let at = folder("26.04", Arch::X86_64).unwrap();
    let links: String = sums(LIST).iter().map(|(name, _)| format!("<a href=\"{name}.torrent\">x</a>")).collect();
    let pages = |list: &str| {
        Pages(vec![
            (index.to_string(), b"<a href=\"26.04/\">26.04/</a>".to_vec()),
            (at.clone(), links.clone().into_bytes()),
            (format!("{at}SHA256SUMS"), list.as_bytes().to_vec()),
            (format!("{at}SHA256SUMS.gpg"), SIGN.as_bytes().to_vec()),
        ])
    };
    let found = list(&Kept(pages(LIST), "an older list"), ubuntu, Arch::X86_64).unwrap();
    assert!(!found.is_empty() && found.iter().all(|one| one.signed), "{found:?}");
    // Still not what was signed: none of it.
    let changed = LIST.replacen(&LIST[..4], "0000", 1);
    assert!(list(&Kept(pages(&changed), "an older list"), ubuntu, Arch::X86_64).unwrap().is_empty());
}
