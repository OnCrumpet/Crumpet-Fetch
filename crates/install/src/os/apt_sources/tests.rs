use super::*;
use crate::os::FakeHost;

fn failed_at(address: &str, suite: &str) -> Failed {
    Failed { address: address.to_string(), suite: suite.to_string() }
}

/// As apt 3.0 said it on Debian 13, with a working source of the same address above.
const DEBIAN: &str = "Hit:6 https://deb.debian.org/debian-security trixie-security InRelease
Err:8 https://deb.debian.org/debian zena Release
  404  Not Found [IP: 140.248.162.132 443]
Reading package lists...
E: The repository 'https://deb.debian.org/debian zena Release' does not have a Release file.
pkexec failed with exit status 100.";

/// As apt said it on Mint 22.3, its own source working above the broken ones.
const MINT: &str = "Hit:1 http://packages.linuxmint.com zena InRelease
Ign:10 http://security.ubuntu.com/ubuntu zena-security InRelease
Err:11 http://archive.ubuntu.com/ubuntu zena Release
  404  Not Found [IP: 91.189.91.81 80]
Err:12 http://archive.ubuntu.com/ubuntu zena-updates Release
  404  Not Found [IP: 91.189.91.81 80]
Err:14 http://security.ubuntu.com/ubuntu zena-security Release
  404  Not Found [IP: 91.189.92.22 80]
Reading package lists...
E: The repository 'http://archive.ubuntu.com/ubuntu zena Release' does not have a Release file.
E: The repository 'http://archive.ubuntu.com/ubuntu zena-updates Release' does not have a Release file.
E: The repository 'http://security.ubuntu.com/ubuntu zena-security Release' does not have a Release file.";

const MINT_UBUNTU_SOURCES: &str = "Types: deb
URIs: http://archive.ubuntu.com/ubuntu/
Suites: zena zena-updates
Components: main restricted universe multiverse
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg

Types: deb
URIs: http://security.ubuntu.com/ubuntu/
Suites: zena-security
Components: main restricted universe multiverse
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
";

const MINT_OWN: &str = "deb http://packages.linuxmint.com zena main upstream import backport\n";

#[test]
fn the_sources_apt_could_not_read_are_those_its_errors_name() {
    // Not the first address it printed (a working one), but the one that failed.
    assert_eq!(failed(DEBIAN), [failed_at("https://deb.debian.org/debian", "zena")]);
    assert_eq!(
        failed(MINT),
        [
            failed_at("http://archive.ubuntu.com/ubuntu", "zena"),
            failed_at("http://archive.ubuntu.com/ubuntu", "zena-updates"),
            failed_at("http://security.ubuntu.com/ubuntu", "zena-security"),
        ]
    );
    let other = "E: Failed to fetch http://ppa.example.org/tools/ubuntu/dists/zena/InRelease  404  Not Found [IP: 192.0.2.1 80]
W: GPG error: https://repo.example.com/apt stable InRelease: The following signatures couldn't be verified because the public key is not available: NO_PUBKEY 0123456789ABCDEF
E: The repository 'https://repo.example.com/apt stable InRelease' is not signed.";
    assert_eq!(
        failed(other),
        [failed_at("http://ppa.example.org/tools/ubuntu", "zena"), failed_at("https://repo.example.com/apt", "stable")]
    );
    // A package that has gone from a mirror is not a source that failed, nor is a
    // network that is down.
    let not = "E: Failed to fetch http://archive.ubuntu.com/ubuntu/pool/main/g/git/git_2.43.0_amd64.deb  404  Not Found
Err:1 http://archive.ubuntu.com/ubuntu noble InRelease
  Temporary failure resolving 'archive.ubuntu.com'";
    assert!(failed(not).is_empty());
    let malformed_said = "E: Malformed entry 3 in list file /etc/apt/sources.list.d/extra.list (Component)\nE: The list of sources could not be read.";
    assert_eq!(malformed(malformed_said).as_deref(), Some("/etc/apt/sources.list.d/extra.list"));
}

#[test]
fn each_failed_source_is_found_in_its_own_file_and_only_that_entry_switched_off() {
    // Debian: its own sources come through a list of mirrors; the broken one, of the
    // same address, is in a file of its own, and that file is the one named.
    let extra = "Types: deb\nURIs: https://deb.debian.org/debian\nSuites: zena\nComponents: main\n";
    let debian_sources =
        "Types: deb\nURIs: mirror+file:/etc/apt/mirrors/debian.list\nSuites: trixie trixie-updates\nComponents: main\n";
    let debian = FakeHost::default()
        .file("/etc/apt/sources.list.d/debian.sources", debian_sources)
        .file("/etc/apt/sources.list.d/extra-tools.sources", extra)
        .file("/etc/apt/sources.list.d/notes.txt", extra);
    let found = declared(&debian, &failed(DEBIAN));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, "/etc/apt/sources.list.d/extra-tools.sources");
    let off = switch_off(&found[0].file, extra, &failed(DEBIAN)).unwrap();
    assert_eq!(off, "Types: deb\nURIs: https://deb.debian.org/debian\nSuites: zena\nComponents: main\nEnabled: no\n");
    // Switched off, it is not found again.
    assert!(switch_off(&found[0].file, &off, &failed(DEBIAN)).is_none());

    // Mint: the broken ones are both stanzas of ubuntu.sources; Mint's own list,
    // which works, is left alone.
    let mint = FakeHost::default()
        .file("/etc/apt/sources.list.d/official-package-repositories.list", MINT_OWN)
        .file("/etc/apt/sources.list.d/ubuntu.sources", MINT_UBUNTU_SOURCES);
    let found = declared(&mint, &failed(MINT));
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|d| d.file == "/etc/apt/sources.list.d/ubuntu.sources"), "{found:?}");
    let off = switch_off(&found[0].file, MINT_UBUNTU_SOURCES, &failed(MINT)).unwrap();
    assert_eq!(off.matches("Enabled: no").count(), 2, "{off}");
    assert_eq!(off.replace("\nEnabled: no", ""), MINT_UBUNTU_SOURCES, "nothing else changed");
    assert!(switch_off("/etc/apt/sources.list.d/official-package-repositories.list", MINT_OWN, &failed(MINT)).is_none());

    // A stanza already saying "Enabled: yes" is set to no, in that line.
    let yes = "Types: deb\nURIs: https://repo.example.com/apt\nSuites: stable\nEnabled: yes\nComponents: main\n";
    let off =
        switch_off("/etc/apt/sources.list.d/x.sources", yes, &[failed_at("https://repo.example.com/apt", "stable")]);
    assert_eq!(off.unwrap(), yes.replace("Enabled: yes", "Enabled: no"));

    // A one-line entry, with options in brackets, is made a comment, and the rest
    // of the file stays as it was.
    let list = "# Tools\ndeb [arch=amd64 signed-by=/usr/share/keyrings/tools.gpg] http://archive.ubuntu.com/ubuntu/ zena main\ndeb http://archive.ubuntu.com/ubuntu noble main\n";
    let off = switch_off("/etc/apt/sources.list", list, &failed(MINT)).unwrap();
    assert_eq!(off, list.replace("deb [arch", "# deb [arch"));
}

/// Only what failed is taken out of a stanza that has more, with a note of it, and what
/// is left still reads as apt reads it.
#[test]
fn a_stanza_keeps_what_did_not_fail() {
    let file = "/etc/apt/sources.list.d/tools.sources";
    let off = |text: &str, suites: &[(&str, &str)]| {
        let failed: Vec<Failed> = suites.iter().map(|(address, suite)| failed_at(address, suite)).collect();
        switch_off(file, text, &failed).unwrap()
    };
    let (one, two) = ("https://one.example.org/apt", "https://two.example.org/apt");
    let text = format!("Types: deb\nURIs: {one}/\nSuites: noble\n noble-updates\n# Slow\n noble-backports\n# Parts\nComponents: main\n");
    let new = off(&text, &[(one, "noble-backports")]);
    assert_eq!(new, format!("Types: deb\nURIs: {one}/\n# Switched off by Crumpet Market: noble-backports\nSuites: noble noble-updates\n# Parts\nComponents: main\n"));
    let host = FakeHost::default().file(file, &new);
    let left: Vec<String> = switched_on(&host).into_iter().map(|(_, suite)| suite).collect();
    assert_eq!(left, ["noble", "noble-updates"]);
    // Every suite gone: the stanza as a whole.
    let new = off(&text, &[(one, "noble"), (one, "noble-updates"), (one, "noble-backports")]);
    assert_eq!(new, format!("{text}Enabled: no\n"));
    // One address of two gone; and one suite at one address only.
    let text = format!("Types: deb\nURIs: {one} {two}\nSuites: a b\nComponents: main\n");
    let new = off(&text, &[(one, "a"), (one, "b")]);
    assert!(new.contains(&format!("\nURIs: {two}\nSuites: a b\n")), "{new}");
    let host = FakeHost::default().file(file, &off(&text, &[(one, "b")]));
    let left = switched_on(&host);
    let pair = |address: &str, suite: &str| (address.to_string(), suite.to_string());
    assert_eq!(left, [pair(one, "a"), pair(two, "a"), pair(two, "b")]);
}

#[test]
fn the_system_s_own_archive_is_known_by_its_server_and_its_release() {
    let system = |about: &str| FakeHost::default().file("/etc/os-release", about);
    let mint = system("ID=linuxmint\nVERSION_CODENAME=zena\nUBUNTU_CODENAME=noble\n");
    let debian = system("ID=debian\nVERSION_CODENAME=trixie\n");
    let own = |host: &FakeHost, address: &str, suite: &str| is_the_system_s(host, &failed_at(address, suite));
    assert!(own(&mint, "http://archive.ubuntu.com/ubuntu", "noble-updates"));
    assert!(own(&mint, "http://de.archive.ubuntu.com/ubuntu", "noble"));
    assert!(own(&mint, "http://packages.linuxmint.com", "zena"));
    // A suite that server never had will not come back: it may be switched off.
    assert!(!own(&mint, "http://archive.ubuntu.com/ubuntu", "zena"));
    assert!(own(&debian, "https://deb.debian.org/debian", "trixie-updates"));
    assert!(own(&debian, "http://security.debian.org/debian-security", "trixie-security"));
    assert!(!own(&debian, "https://deb.debian.org/debian", "bookworm-backports"));
    assert!(!own(&debian, "https://notdebian.org/debian", "trixie"));
    // A mirror of it in the main list, and somebody else's packages there.
    let list = "deb http://mirror.example.edu/debian trixie main\ndeb [arch=amd64] https://download.example.org/tool/debian trixie contrib\n";
    let debian = debian
        .file(MAIN_LIST, list)
        .file("/etc/apt/sources.list.d/x.list", "deb https://x.example.org/debian trixie main\n");
    assert!(own(&debian, "http://mirror.example.edu/debian", "trixie"));
    assert!(!own(&debian, "https://download.example.org/tool/debian", "trixie"));
    assert!(!own(&debian, "https://x.example.org/debian", "trixie"));
}

#[test]
fn what_is_switched_off_is_said_as_one_word_and_read_back_safely() {
    let declared = Declared {
        file: "/etc/apt/sources.list.d/ubuntu.sources".to_string(),
        failed: Some(failed_at("http://archive.ubuntu.com/ubuntu", "zena")),
    };
    let both = format!("{}\n/etc/apt/sources.list.d/extra.list *", declared.word());
    let back = Declared::from_words(&both).unwrap();
    assert_eq!(back[0], declared);
    assert_eq!(back[1].failed, None);
    // Never anything but apt's own source files, and never the main list as a whole.
    for bad in [
        "/etc/passwd *",
        "/etc/apt/sources.list *",
        "/etc/apt/sources.list.d/../../shadow.list http://x zena",
        "/etc/apt/sources.list.d/sub/x.list http://x zena",
        "/etc/apt/sources.list.d/x.list http://x",
        "/etc/apt/sources.list.d/x.list.disabled *",
        "",
    ] {
        assert!(Declared::from_words(bad).is_none(), "{bad}");
    }
    assert!(Declared::from_words("/etc/apt/sources.list http://archive.ubuntu.com/ubuntu zena").is_some());
}
