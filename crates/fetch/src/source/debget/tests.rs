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
    let pattern = r"/lamps_.*_${HOST_ARCH}\.deb".to_string();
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
    let dir = std::env::temp_dir().join(format!("crumpet-debget-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let all = [entry("lamps", LAMPS).unwrap(), entry("boats", BOATS).unwrap()];
    std::fs::write(dir.join("deb-get.json"), serde_json::to_vec(&all).unwrap()).unwrap();
    let hosts = Hosts::among(&[Arc::new(Web(files)) as Arc<dyn Source>]);
    let platform = Platform::preset("linux-x64-debian").unwrap();
    DebGet::new(Arc::new(Web(files)), dir, hosts, &platform, System::read(os_release))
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
    assert_eq!(is(MINT), System { id: "ubuntu".into(), codename: "noble".into() });
    assert_eq!(is("ID=debian\nVERSION_CODENAME=trixie"), System { id: "debian".into(), codename: "trixie".into() });
    // Linux Mint's Debian edition names the Debian it is built on.
    let lmde = is("ID=linuxmint\nID_LIKE=debian\nVERSION_CODENAME=gigi\nDEBIAN_CODENAME=trixie");
    assert_eq!(lmde, System { id: "debian".into(), codename: "trixie".into() });
}
