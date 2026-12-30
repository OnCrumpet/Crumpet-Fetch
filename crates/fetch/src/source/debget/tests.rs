use super::*;

/// The list as it is today, fetched beforehand (see Scoop's test of the kind).
#[test]
#[ignore = "needs the list, fetched beforehand"]
fn the_real_list_of_deb_get_is_read() {
    let folder = std::path::PathBuf::from(std::env::var("CRUMPET_LISTS").expect("CRUMPET_LISTS"));
    let all = read("", &folder.join("deb-get.tgz")).unwrap();
    let of_projects = all.iter().filter(|e| matches!(e.place, Place::Project { .. })).count();
    let unread =
        all.iter().filter(|e| matches!(&e.place, Place::Project { pattern, .. } if pattern.is_empty())).count();
    println!("{}, {of_projects} of projects, {unread} of them with no pattern", all.len());
    all.iter().step_by(50).for_each(|entry| println!("{entry:?}"));
    assert!(all.len() > 600);
}

const LAMPS: &str = r#"DEFVER=1
ARCHS_SUPPORTED="amd64 arm64"
get_github_releases "ann/lamps" "latest"
if [ "${ACTION}" != "prettylist" ]; then
    URL=$(grep -m 1 "browser_download_url.*/lamps_.*_${HOST_ARCH}\.deb\"" "${CACHE_FILE}" | cut -d '"' -f 4)
    VERSION_PUBLISHED=$(cut -d '/' -f 8 <<< "${URL//v/}")
fi
PRETTY_NAME="Lamps"
WEBSITE="https://lamps.example/"
SUMMARY="Switches your lamps."
"#;

/// An entry that searches once for each kind of processor, as deb-get's for duf does.
const TORCHES: &str = r#"ARCHS_SUPPORTED="amd64"
ARCHS_SUPPORTED="amd64 arm64 armhf"
get_github_releases "ann/lamps" "latest"
if [ "${ACTION}" != "prettylist" ]; then
    case "${HOST_ARCH}" in
        armhf) URL=$(grep -m 1 "browser_download_url.*torches.*armv7\.deb\"" "${CACHE_FILE}" | cut -d '"' -f 4)
               ;;
        *)     URL=$(grep -m 1 "browser_download_url.*torches.*_(${HOST_ARCH}|${HOST_CPU})\.deb\"" "${CACHE_FILE}" | cut -d '"' -f 4)
    esac
fi
PRETTY_NAME="Torches"
"#;

/// An entry whose project makes one package for each release of the system.
const FLAGS: &str = r#"get_github_releases "ann/lamps" "latest"
URL="$(grep -m 1 "browser_download_url.*${UPSTREAM_CODENAME}\.deb\"" "${CACHE_FILE}" | cut -d '"' -f 4)"
PRETTY_NAME="Flags"
"#;

const BOATS: &str = r#"DEFVER=1
ARCHS_SUPPORTED="amd64"
CODENAMES_SUPPORTED="trixie noble"
ASC_KEY_URL="https://apt.boats.example/key.asc"
APT_REPO_URL="https://apt.boats.example/${UPSTREAM_ID}/ ${UPSTREAM_CODENAME} main"
PRETTY_NAME="Boats"
WEBSITE="https://boats.example/"
SUMMARY="Counts boats."
"#;

#[test]
fn an_entry_is_read_and_not_run() {
    let lamps = entry("lamps", LAMPS).unwrap();
    assert_eq!((lamps.name.as_str(), lamps.about.as_str()), ("Lamps", "Switches your lamps."));
    assert_eq!(lamps.arches, ["amd64", "arm64"]);
    let pattern = r"(?:/lamps_.*_${HOST_ARCH}\.deb)".to_string();
    assert_eq!(lamps.place, Place::Project { project: "https://github.com/ann/lamps".into(), pattern });

    let boats = entry("boats", BOATS).unwrap();
    assert_eq!(boats.releases, ["trixie", "noble"]);
    let place = |base: &str| Place::Repository {
        base: base.into(),
        suite: "${UPSTREAM_CODENAME}".into(),
        component: "main".into(),
    };
    assert_eq!(boats.place, place("https://apt.boats.example/${UPSTREAM_ID}"));
}

#[test]
fn an_entry_that_cannot_be_gone_by_is_left_out() {
    // Over a line anybody can change, worked out by a command, one of two repositories,
    // somebody's personal archive, or a website taken apart.
    for (from, to) in [
        ("APT_REPO_URL=\"https", "APT_REPO_URL=\"http"),
        ("${UPSTREAM_ID}", "$(uname -m)"),
        ("${UPSTREAM_ID}", "${OBS_TARGET}"),
        ("PRETTY_NAME", "APT_REPO_URL=\"https://b.example x main\"\nPRETTY_NAME"),
        ("PRETTY_NAME", "PPA=\"ppa:ann/boats\"\nPRETTY_NAME"),
        ("APT_REPO_URL=", "URL="),
        ("PRETTY_NAME=", "NAME="),
    ] {
        assert!(entry("boats", &BOATS.replacen(from, to, 1)).is_none(), "{to}");
    }
}

/// A code host with one project, whose files are these, and the makers' repository.
struct Web(&'static [&'static str]);
impl Source for Web {
    fn kind(&self) -> SourceKind {
        SourceKind::GitHub
    }
    fn available_on(&self, _: &Platform) -> bool {
        true
    }
    fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }
    fn summary(&self, key: &str) -> Result<AppSummary> {
        Err(Error::NotFound(key.to_string()))
    }
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        assert_eq!(key, "ann/lamps");
        let asset = |name: &&str| Asset {
            name: name.to_string(),
            size: 1,
            url: format!("https://github.com/ann/lamps/releases/download/v2/{name}"),
            digest: None,
            info: None,
            adds_source: None,
            classic: false,
        };
        Ok(vec![Release {
            version: "v2".into(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: self.0.iter().map(asset).collect(),
        }])
    }
}

const LISTED: &str = "Package: boats-server\nVersion: 9\nFilename: pool/s.deb\nSHA256: 1111111111111111111111111111111111111111111111111111111111111111\n\nPackage: boats\nVersion: 1.10-1\nFilename: ./pool/b/boats_1.10-1_amd64.deb\nSize: 77\nSHA256: 2222222222222222222222222222222222222222222222222222222222222222\n\nPackage: boats\nVersion: 1.9-1\nFilename: pool/b/boats_1.9-1_amd64.deb\nSHA256: 3333333333333333333333333333333333333333333333333333333333333333\n\nPackage: boats\nVersion: 2.0\nFilename: ../../boats.deb\nSHA256: 4444444444444444444444444444444444444444444444444444444444444444\n\nPackage: boats\nVersion: 3.0\nFilename: pool/b/boats_3.deb\n";

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        match url {
            "https://apt.boats.example/ubuntu/dists/noble/main/binary-amd64/Packages" => Ok(LISTED.to_string()),
            _ => Err(Error::NotFound(url.to_string())),
        }
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

fn source(files: &'static [&'static str], os_release: &str, test: &str) -> DebGet {
    source_on("linux-x64-debian", Arc::new(Web(files)), files, os_release, test)
}

fn source_on(
    device: &str,
    http: Arc<dyn Http>,
    files: &'static [&'static str],
    os_release: &str,
    test: &str,
) -> DebGet {
    let dir = std::env::temp_dir().join(format!("crumpet-debget-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let all = [("lamps", LAMPS), ("torches", TORCHES), ("flags", FLAGS), ("boats", BOATS)];
    let all = all.map(|(package, text)| entry(package, text).unwrap());
    std::fs::write(dir.join("deb-get.json"), serde_json::to_vec(&all).unwrap()).unwrap();
    let hosts = Hosts::among(&[Arc::new(Web(files)) as Arc<dyn Source>]);
    let platform = Platform::preset(device).unwrap();
    DebGet::new(http, dir, hosts, &platform, System::read(os_release))
}

const MINT: &str = "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\nVERSION_CODENAME=zara\nUBUNTU_CODENAME=noble\n";

#[test]
fn the_package_of_a_project_is_the_one_the_entry_looks_for() {
    let files = &["lamps_2_amd64.deb", "lamps_2_arm64.deb", "lamps-server_2_amd64.deb", "lamps.zip"];
    let release = source(files, MINT, "project").releases("lamps").unwrap().remove(0);
    let names: Vec<&str> = release.assets.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(names, ["lamps_2_amd64.deb"], "not the server's, though it is a package too");
}

#[test]
fn an_entry_that_searches_once_for_each_processor_finds_this_ones() {
    let files = &["torches_2_armv7.deb", "torches_2_amd64.deb", "torches_2_arm64.deb", "torches_2_amd64_small.deb"];
    let release = source(files, MINT, "torches").releases("torches").unwrap().remove(0);
    let names: Vec<&str> = release.assets.iter().map(|asset| asset.name.as_str()).collect();
    // (Which of the two is for this processor is told from the name, as on every page.)
    assert_eq!(names, ["torches_2_armv7.deb", "torches_2_amd64.deb"]);
    let files = &["torches_2_x86_64.deb", "torches_2_aarch64.deb"];
    let arm = source_on("linux-arm64-debian", Arc::new(Web(files)), files, MINT, "torches-arm");
    let release = arm.releases("torches").unwrap().remove(0);
    assert_eq!(release.assets.iter().map(|asset| asset.name.as_str()).collect::<Vec<_>>(), [files[1]]);
    assert_eq!(entry("torches", TORCHES).unwrap().arches, ["amd64", "arm64", "armhf"], "said twice");
}

#[test]
fn of_packages_for_each_release_of_the_system_this_ones_is_had() {
    let files = &["flags-trixie.deb", "flags-noble.deb"];
    let release = source(files, MINT, "flags").releases("flags").unwrap().remove(0);
    let names: Vec<&str> = release.assets.iter().map(|asset| asset.name.as_str()).collect();
    assert_eq!(names, ["flags-noble.deb"]);
    // Where the system's release is not known, nothing is taken away.
    let devuan = "ID=devuan\nID_LIKE=debian\nVERSION_CODENAME=daedalus\n";
    let release = source(files, devuan, "flags-devuan").releases("flags").unwrap().remove(0);
    assert_eq!(release.assets.len(), 2);
    // One with nothing for this release has none at all: see the catalog's `NOTHING_FOR_HERE`.
    assert!(source(&["flags-questing.deb"], MINT, "flags-none").releases("flags").unwrap().is_empty());
    // An Ubuntu newer than the names that are known goes by its number.
    let newer = "ID=ubuntu\nID_LIKE=debian\nVERSION_ID=\"27.04\"\nVERSION_CODENAME=zz\nUBUNTU_CODENAME=zz\n";
    let release = source(files, newer, "flags-newer").releases("flags").unwrap().remove(0);
    assert_eq!(release.assets.iter().map(|asset| asset.name.as_str()).collect::<Vec<_>>(), ["flags-noble.deb"]);
}

/// An entry with a great many searches costs no more than one with a few.
#[test]
fn only_so_many_searches_of_an_entry_are_read() {
    let search = "URL=$(grep \"browser_download_url.*lamps\\.deb\\\"\")\n";
    let text = LAMPS.replace("fi\n", &format!("{}fi\n", search.repeat(500)));
    let Place::Project { pattern, .. } = entry("lamps", &text).unwrap().place else { panic!("a project") };
    assert_eq!(pattern.matches("(?:").count(), MOST_SEARCHES);
    let heavy = LAMPS.replace("lamps_.*_", "lamps_([a-z]{150}){150}");
    let Place::Project { pattern, .. } = entry("lamps", &heavy).unwrap().place else { panic!("a project") };
    assert_eq!(pattern, "", "one that is too large is left out");
}

#[test]
fn a_package_is_had_from_its_makers_repository_with_its_checksum() {
    let boats = source(&[], MINT, "repository");
    let release = boats.releases("boats").unwrap().remove(0);
    // The newest by dpkg's order; not one with no checksum, nor one outside the place.
    assert_eq!(release.version, "1.10-1");
    let asset = &release.assets[0];
    assert_eq!(asset.url, "https://apt.boats.example/ubuntu/pool/b/boats_1.10-1_amd64.deb");
    assert_eq!(crate::plan::checkable_digest(asset), Some("2".repeat(64).as_str()));
    assert_eq!(asset.info.as_ref().unwrap().format, Format::Deb);
}

#[test]
fn only_what_is_for_this_release_is_offered() {
    let found = |os_release: &str, test: &str| -> Vec<String> {
        source(&[], os_release, test).search("boats", 9).unwrap().into_iter().map(|app| app.name).collect()
    };
    assert_eq!(found(MINT, "mint"), ["Boats"]);
    assert!(found("ID=debian\nVERSION_CODENAME=bookworm\n", "older").is_empty());
    assert!(found("ID=debian\n", "unknown").is_empty());
}

#[test]
fn a_system_built_on_ubuntu_goes_by_the_ubuntu_underneath() {
    let is = |text: &str| System::read(text);
    assert_eq!(is(MINT), System { id: "ubuntu".into(), codename: "noble".into(), number: String::new() });
    assert_eq!(
        is("ID=debian\nVERSION_CODENAME=trixie"),
        System { id: "debian".into(), codename: "trixie".into(), number: String::new() }
    );
    // Ubuntu's own number, and not that of a system built on it, which counts its own.
    assert_eq!(is("ID=ubuntu\nVERSION_ID=\"26.04\"\nUBUNTU_CODENAME=resolute").number, "26.04");
    assert_eq!(is("ID=zorin\nID_LIKE=\"ubuntu debian\"\nVERSION_ID=\"18.04\"\nUBUNTU_CODENAME=zz").number, "");
    // Linux Mint's Debian edition names the Debian it is built on.
    let lmde = is("ID=linuxmint\nID_LIKE=debian\nVERSION_CODENAME=gigi\nDEBIAN_CODENAME=trixie");
    assert_eq!(lmde, System { id: "debian".into(), codename: "trixie".into(), number: String::new() });
}

/// What does not fit is not there on its page either.
#[test]
fn what_is_not_for_this_release_or_processor_has_no_files() {
    let bookworm = source(&[], "ID=debian\nVERSION_CODENAME=bookworm\n", "page-older");
    assert!(bookworm.releases("boats").unwrap().is_empty());
    let files = &["lamps_2_amd64.deb", "lamps_2_arm64.deb"];
    let arm = source_on("linux-arm64-debian", Arc::new(Web(files)), files, MINT, "page-arm");
    assert!(arm.releases("boats").unwrap().is_empty() && arm.search("boats", 9).unwrap().is_empty());
    let lamps = arm.releases("lamps").unwrap().remove(0);
    assert_eq!(lamps.assets.iter().map(|asset| asset.name.as_str()).collect::<Vec<_>>(), ["lamps_2_arm64.deb"]);
}

/// The makers' repository, packed as they all are, and what it was asked for.
struct Packed(std::sync::Mutex<&'static str>, std::sync::atomic::AtomicUsize);
impl Http for Packed {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        assert_eq!(url, "https://apt.boats.example/ubuntu/dists/noble/main/binary-amd64/Packages.gz");
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let version = *self.0.lock().unwrap();
        if version.is_empty() {
            return Err(Error::NotFound(url.to_string()));
        }
        let list = format!("Package: boats\nVersion: {version}\nFilename: pool/b.deb\nSHA256: {}\n", "5".repeat(64));
        let mut packed = flate2::write::GzEncoder::new(std::fs::File::create(to)?, Default::default());
        std::io::Write::write_all(&mut packed, list.as_bytes())?;
        packed.finish()?;
        Ok(String::new())
    }
}

#[test]
fn a_makers_list_is_kept_some_hours_and_then_read_again() {
    let web = Arc::new(Packed(std::sync::Mutex::new("1.0"), Default::default()));
    let boats = source_on("linux-x64-debian", web.clone(), &[], MINT, "kept");
    let now = || boats.releases("boats").unwrap().remove(0).version;
    let asked = || web.1.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!((now().as_str(), asked()), ("1.0", 1));
    *web.0.lock().unwrap() = "1.1";
    assert_eq!((now().as_str(), asked()), ("1.0", 1), "not asked again so soon");
    let kept = std::fs::read_dir(&boats.dir).unwrap().flatten().map(|file| file.path());
    let kept = kept.into_iter().find(|path| path.extension().is_some_and(|end| end == "packages")).unwrap();
    let age = |hours: u64| {
        let at = SystemTime::now() - Duration::from_secs(hours * 60 * 60);
        std::fs::File::options().write(true).open(&kept).unwrap().set_modified(at).unwrap();
    };
    age(7);
    assert_eq!((now().as_str(), asked()), ("1.1", 2));
    // One that cannot be had leaves the old one to go by.
    age(7);
    *web.0.lock().unwrap() = "";
    assert_eq!((now().as_str(), asked()), ("1.1", 3));
}

/// A server that answers everything with a page of its own, as one being mended does.
struct BackSoon;
impl Http for BackSoon {
    fn get(&self, _: &str) -> Result<String> {
        Ok("<html><body>We are back soon.</body></html>".to_string())
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

#[test]
fn a_page_in_place_of_a_makers_list_is_not_taken_for_an_empty_one() {
    let boats = source_on("linux-x64-debian", Arc::new(BackSoon), &[], MINT, "back-soon");
    assert!(matches!(boats.releases("boats"), Err(Error::Parse(_))));
    let kept = std::fs::read_dir(&boats.dir).unwrap().flatten();
    assert!(!kept.into_iter().any(|file| file.path().extension().is_some_and(|end| end == "packages")), "nor kept");
}
