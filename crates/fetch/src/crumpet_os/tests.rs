use super::*;
use crate::error::{Error, Result};
use std::collections::HashMap;

// A small release, made and signed with Crumpet OS's own `tools/release.sh` and a key that
// was made for this and thrown away.
const SUMS: &[u8] = include_bytes!("../../tests/fixtures/crumpet-os/SHA256SUMS");
const SIGNATURE: &[u8] = include_bytes!("../../tests/fixtures/crumpet-os/SHA256SUMS.gpg");
const ABOUT: &[u8] = include_bytes!("../../tests/fixtures/crumpet-os/crumpet-os.json");
const TEST_KEY: Key = crate::openpgp::tests::CRUMPET_OS_TEST_KEY;
const FOLDER: &str = "https://github.com/OnCrumpet/Crumpet-OS/releases/download/2027.02.01";

fn linux() -> Platform {
    Platform::preset("linux-x64-fedora").unwrap()
}

fn reads(sums: &[u8], about: &[u8]) -> std::result::Result<Vec<Image>, NotYet> {
    read(FOLDER, sums, SIGNATURE, about, Arch::X86_64, &TEST_KEY)
}

fn an_image() -> Image {
    reads(SUMS, ABOUT).unwrap().into_iter().find(|image| image.edition == Edition::Desk).unwrap()
}

#[derive(Default)]
struct Web {
    leads_to: Option<&'static str>,
    /// The connection is gone.
    away: std::sync::atomic::AtomicBool,
    files: HashMap<String, Vec<u8>>,
    asked: Mutex<usize>,
}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        assert_eq!(url, "https://github.com/OnCrumpet/Crumpet-OS/releases/latest");
        *self.asked.lock().unwrap() += 1;
        let there = !self.away.load(std::sync::atomic::Ordering::Relaxed);
        self.leads_to
            .filter(|_| there)
            .map(str::to_string)
            .ok_or_else(|| Error::Network("No connection to github.com.".into()))
    }
    fn get_if_changed(
        &self,
        url: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: u64,
    ) -> Result<Option<crate::http::Changed>> {
        let bytes = self.files.get(url).cloned().ok_or_else(|| Error::Status { code: 404, url: url.into() })?;
        Ok(Some(crate::http::Changed { bytes, etag: None, modified: None }))
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.into()))
    }
}

fn published() -> Web {
    let files = [("SHA256SUMS", SUMS), ("SHA256SUMS.gpg", SIGNATURE), ("crumpet-os.json", ABOUT)];
    Web {
        leads_to: Some("https://github.com/OnCrumpet/Crumpet-OS/releases/tag/2027.02.01"),
        files: files.into_iter().map(|(name, bytes)| (format!("{FOLDER}/{name}"), bytes.to_vec())).collect(),
        ..Web::default()
    }
}

#[test]
fn a_signed_release_offers_its_installers_for_this_processor() {
    let images = release_by(&published(), &linux(), &TEST_KEY).unwrap();
    let mut editions: Vec<_> = images.iter().map(|image| image.edition.label()).collect();
    editions.sort_unstable();
    // (Neither the one for a phone with another processor, nor what is for virtual machines.)
    assert_eq!(editions, ["For a TV", "For a desk"]);
    let desk = an_image();
    assert_eq!(desk.version, "2027.02.01");
    assert_eq!(desk.url, format!("{FOLDER}/install-crumpet-os-desk_2027.02.01.raw.xz"));
    assert_eq!((desk.bytes, desk.unpacked, desk.sha256.len()), (100064, 100000, 64));
    assert_eq!(desk.needs.beside, 32 << 30);
}

/// Today there is no release, and one signed by anybody else is none.
#[test]
fn nothing_is_offered_without_a_release_that_its_maker_signed() {
    let none = Web { leads_to: Some("https://github.com/OnCrumpet/Crumpet-OS/releases"), ..Web::default() };
    assert_eq!(release(&none, &linux()), Err(NotYet::NoRelease));
    // The test's key is not Crumpet OS's.
    assert_eq!(release(&published(), &linux()), Err(NotYet::NotSigned));
    let offline = release(&Web::default(), &linux()).unwrap_err();
    assert_eq!(offline, NotYet::Unreachable("No connection to github.com.".into()));
    // A release that was made before there was `crumpet-os.json`, or without a signature.
    let mut without = published();
    without.files.remove(&format!("{FOLDER}/SHA256SUMS.gpg"));
    assert_eq!(release_by(&without, &linux(), &TEST_KEY), Err(NotYet::NoRelease));
}

#[test]
fn a_changed_list_or_description_is_refused() {
    let changed = |bytes: &[u8]| [bytes, b"\n"].concat();
    assert_eq!(reads(&changed(SUMS), ABOUT), Err(NotYet::NotSigned));
    assert_eq!(reads(SUMS, &changed(ABOUT)), Err(NotYet::NotSigned));
}

/// What is not known here yet is left alone, and the reason is said. (Past the signature,
/// which is looked at in the test before this.)
#[test]
fn what_this_version_cannot_install_says_why() {
    let about = |from: &str, to: &str| {
        let text = std::str::from_utf8(ABOUT).unwrap();
        assert!(text.contains(from));
        text.replace(from, to)
    };
    let read = |text: &str| {
        understood(FOLDER, &crate::official::sums(std::str::from_utf8(SUMS).unwrap()), text.as_bytes(), Arch::X86_64)
    };
    assert_eq!(read(&about("\"format\": 1", "\"format\": 2")), Err(NotYet::Newer));
    assert_eq!(read("{}"), Err(NotYet::Newer));
    assert_eq!(read(&about("\"beside_running\": true,", "")), Err(NotYet::OnlyByStick));
    assert_eq!(read(&about("x86-64", "riscv64")), Err(NotYet::NotForThisProcessor));
    // A sum that is not the one in the signed list.
    assert_eq!(read(&about(&an_image().sha256, &"0".repeat(64))), Err(NotYet::NotSigned));
    // An edition that came later is passed over, and the others stay.
    assert_eq!(read(&about("\"desk\"", "\"wall\"")).unwrap().len(), 1);
}

#[test]
fn only_a_linux_that_is_not_crumpet_os_is_asked_about() {
    assert!(is_for(&linux()));
    for other in ["windows-x64", "android-arm64", "macos-arm64"] {
        assert!(!is_for(&Platform::preset(other).unwrap()), "{other}");
    }
    let mut own = linux();
    own.linux.as_mut().unwrap().family = LinuxFamily::CrumpetOs;
    assert!(!is_for(&own));
    let web = published();
    assert_eq!(release(&web, &own), Err(NotYet::NotHere));
    assert_eq!(*web.asked.lock().unwrap(), 0);
}

#[test]
fn the_newest_release_is_asked_for_once_an_hour_and_again_after_no_connection() {
    let web = Arc::new(Web { leads_to: Some("https://github.com/x/y/releases"), ..Web::default() });
    let offer = Offer::new(web.clone(), &linux());
    assert!(offer.summary().is_none() && offer.images().is_err());
    assert_eq!(*web.asked.lock().unwrap(), 1);
    let gone = Arc::new(Web::default());
    let offer = Offer::new(gone.clone(), &linux());
    assert!(offer.images().is_err() && offer.images().is_err());
    assert_eq!(*gone.asked.lock().unwrap(), 2);
}

/// What was fetched can still be opened by somebody who is offline an hour later.
#[test]
fn without_a_connection_what_was_known_stays() {
    let web = Arc::new(published());
    let offer = Offer::new(web.clone(), &linux());
    let known: Arc<[Image]> = vec![an_image()].into();
    *offer.newest.lock().unwrap() = Some((Instant::now() - KNOWN_FOR, Ok(known.clone())));
    web.away.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(offer.images(), Ok(known.clone()));
    assert_eq!(*web.asked.lock().unwrap(), 1);
    // (What there is now is no release of this maker's: that counts.)
    *offer.newest.lock().unwrap() = Some((Instant::now() - KNOWN_FOR, Ok(known)));
    web.away.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(offer.images(), Err(NotYet::NotSigned));
}

fn why(change: impl Fn(&mut Ground)) -> String {
    let mut image = an_image();
    (image.bytes, image.unpacked) = (2_400_000_000, 8_600_000_000);
    let mut ground = Ground::made_up();
    change(&mut ground);
    why_not(&ground, &image).unwrap_or_default()
}

#[test]
fn what_is_in_the_way_is_said() {
    assert_eq!(why(|_| {}), "");
    // (Its installer also removes it: what only a new one needs is not in the way of that.)
    let there = |g: &mut Ground| (g.there, g.files_on, g.free) = (true, "ext4".into(), Some(10 << 30));
    assert_eq!(why(there), "");
    assert_eq!(why(|g| (g.there, g.secure_boot, g.memory) = (true, true, Some(1 << 30))), "");
    assert!(why(|g| (g.there, g.free) = (true, Some(5 << 30))).contains("10 GB of free space while"));
    assert!(why(|g| g.uefi = false).contains("needs UEFI"));
    assert!(why(|g| g.secure_boot = true).contains("Secure Boot is on"));
    assert!(why(|g| g.memory = Some(2 << 30)).contains("4 GB of memory"));
    // (A "4 GB" computer says it has less.)
    assert_eq!(why(|g| g.memory = Some(3_800_000_000)), "");
    assert!(why(|g| g.lacks = vec!["xz", "erofs"]).ends_with("needs: xz, erofs."));
    assert!(why(|g| g.files_on = "ext4".into()).contains("USB stick"));
    assert_eq!(why(|g| g.free = Some(40 << 30)), "It needs 53 GB of free space, and there are 40 GB.");
    // With room that belongs to nobody, this system need not get smaller, whatever it is on.
    let beside = |g: &mut Ground| (g.files_on, g.empty) = ("ext4".into(), 40 << 30);
    assert_eq!(why(beside), "");
    assert!(why(|g| {
        beside(g);
        g.free = Some(5 << 30);
    })
    .contains("12 GB of free space while"));
    let phone = Image { edition: Edition::Phone, ..an_image() };
    assert_eq!(why_not(&Ground::made_up(), &phone).as_deref(), Some("It is made for phones."));
}

/// Files as Linux has them, in a folder.
#[cfg(unix)]
#[test]
fn a_computer_is_read_from_what_linux_says_of_it() {
    let root = std::env::temp_dir().join(format!("crumpet-ground-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let put = |path: &str, text: &[u8]| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    put("proc/meminfo", b"MemTotal:       16384 kB\n");
    put("proc/sys/kernel/osrelease", b"6.1\n");
    put("lib/modules/6.1/modules.dep", b"kernel/fs/erofs/erofs.ko.xz:\n");
    put(
        "proc/self/mountinfo",
        b"1 0 0:1 / / ro - overlay composefs ro\n2 1 0:2 /root /var rw - btrfs /dev/mapper/luks rw\n3 1 0:3 / /home rw - ext4 /dev/sda3 rw\n",
    );
    put("sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c", &[6, 0, 0, 0, 0]);
    let disk = |name: &str, size: &str, parts: &[(u64, u64)], id: &str| {
        put(&format!("sys/block/{name}/size"), size.as_bytes());
        put(&format!("sys/block/{name}/removable"), b"0\n");
        put(&format!("sys/block/{name}/ro"), b"0\n");
        put(&format!("sys/block/{name}/dev"), id.as_bytes());
        for (n, (start, length)) in parts.iter().enumerate() {
            put(&format!("sys/block/{name}/{name}p{n}/partition"), b"1");
            put(&format!("sys/block/{name}/{name}p{n}/start"), start.to_string().as_bytes());
            put(&format!("sys/block/{name}/{name}p{n}/size"), length.to_string().as_bytes());
        }
    };
    // 10,000 of room between the two, and next to none after them.
    disk("nvme0n1", "1000000\n", &[(512_000, 485_000), (2048, 499_952)], "259:0");
    let has = |program: &str| program != "xz";
    let ground = Ground::read(&root, &has);
    assert!(ground.uefi && !ground.secure_boot && !ground.there);
    assert_eq!((ground.files_on.as_str(), ground.memory), ("btrfs", Some(16384 * 1024)));
    assert_eq!((ground.empty, ground.lacks.as_slice()), (10_000 * 512, &["xz"][..]));

    // A disk nothing is known of, one with files and no partitions, and one that is empty.
    disk("sda", "4000000\n", &[], "8:0");
    assert_eq!(empty_on(&root, "sda"), 0);
    put("run/udev/data/b8:0", b"E:ID_FS_TYPE=ext4\n");
    assert_eq!(empty_on(&root, "sda"), 0);
    put("run/udev/data/b8:0", b"E:ID_MODEL=Made_up\n");
    assert_eq!(empty_on(&root, "sda"), (4_000_000 - 4096) * 512);
    put("sys/block/sda/removable", b"1\n");
    assert_eq!(empty_on(&root, "sda"), 0);

    put("sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c", &[6, 0, 0, 0, 1]);
    put("dev/disk/by-partlabel/crumpet-os_2027.02.01", b"");
    put(".flatpak-info", b"");
    let ground = Ground::read(&root, &has);
    assert!(ground.secure_boot && ground.there);
    assert_eq!(ground.lacks, ["xz", "Flatpak"]);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_demo_has_its_page_and_hides_nothing_without_a_reason() {
    let catalog = crate::Catalog::demo(linux());
    let listed = catalog.crumpet_os().unwrap().summary().unwrap();
    assert_eq!(listed.id.to_string(), "recipe:crumpet-os");
    let found = catalog.search("crumpet os");
    assert!(found.apps.iter().any(|app| app.id == listed.id));
    let releases = catalog.crumpet_os().unwrap().releases().unwrap();
    let (newest, _) = catalog.pick_release(&releases);
    let newest = newest.unwrap();
    assert_eq!(newest.options.len(), 2);
    assert_eq!(newest.options[0].plan.action, crate::plan::Action::NewSystem);
    // The one for a desk first, on a desk.
    assert!(newest.options[0].asset.name.contains("desk"));
}

/// What a client is told of it: through the catalog, as a page asks.
#[test]
fn what_is_in_the_way_hides_its_files_and_is_the_reason_on_its_page() {
    let id = crate::model::AppId::parse("recipe:crumpet-os").unwrap();
    let page = |platform: Platform, change: &dyn Fn(&mut Ground)| {
        let mut ground = Ground::made_up();
        change(&mut ground);
        let images = [Edition::Tv, Edition::Desk, Edition::Phone].map(|edition| Image {
            edition,
            file: format!("install-{edition:?}.raw.xz"),
            ..an_image()
        });
        let http = Arc::new(Web::default());
        let offer = Arc::new(Offer::made_up(http.clone(), &platform, images.to_vec(), ground));
        crate::Catalog::of_crumpet_os(platform, http, offer).details(&id).unwrap()
    };
    let names = |page: &crate::model::AppDetails| -> Vec<String> {
        page.release.as_ref().unwrap().options.iter().map(|option| option.asset.name.clone()).collect()
    };
    let fine = page(linux(), &|_| {});
    assert_eq!(names(&fine), ["install-Desk.raw.xz", "install-Tv.raw.xz"]);
    assert_eq!(fine.unavailable_reason, None);
    let tv = Platform { form_factor: FormFactor::Tv, ..linux() };
    assert_eq!(names(&page(tv.clone(), &|_| {})), ["install-Tv.raw.xz", "install-Desk.raw.xz"]);
    for platform in [linux(), tv] {
        let secure = page(platform, &|ground| ground.secure_boot = true);
        assert!(names(&secure).is_empty());
        assert!(secure.unavailable_reason.unwrap().starts_with("Secure Boot is on"));
        let hidden = secure.release.unwrap().hidden;
        assert!(hidden.len() == 3 && hidden.iter().all(|file| !file.reason.is_empty()));
    }
    let there = page(linux(), &|ground| (ground.there, ground.secure_boot) = (true, true));
    let note = there.release.unwrap().options[0].verdict.note.clone();
    assert_eq!(note.as_deref(), Some(IT_IS_THERE));
}

/// Not "there is no such app": its page says what is the matter, and can be tried again.
#[test]
fn a_page_that_cannot_be_shown_says_what_is_the_matter() {
    let id = crate::model::AppId::parse("recipe:crumpet-os").unwrap();
    let said = |web: Web| {
        let http = Arc::new(web);
        let offer = Arc::new(Offer::new(http.clone(), &linux()));
        crate::Catalog::of_crumpet_os(linux(), http, offer).details(&id).unwrap_err()
    };
    assert!(matches!(said(Web::default()), Error::Network(why) if why.contains("github.com")));
    // (Signed with the key for tests, which the program does not go by.)
    assert_eq!(said(published()).to_string(), NotYet::NotSigned.why());
}
