use super::*;

const GB: u64 = 1 << 30;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("crumpet-try-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn each_reason_is_said_and_what_is_not_known_holds_nothing_up() {
    let can = Machine::MADE_UP;
    assert_eq!(why_not(&can, "recipe:debian"), None);
    assert_eq!(why_not(&Machine { memory: None, free: None, ..can }, "recipe:debian"), None);
    // (What a "4 GB" computer says it has.)
    assert_eq!(why_not(&Machine { memory: Some(3_900_000_000), ..can }, "recipe:debian"), None);
    let says = |machine: Machine, word: &str| {
        let said = why_not(&machine, "recipe:debian").unwrap();
        assert!(said.contains(word), "{said}");
    };
    says(Machine { memory: Some(2 * GB), ..can }, "memory");
    says(Machine { free: Some(GB), ..can }, "disk");
    says(Machine { virtual_machines: Virtual::Lacking, ..can }, "processor");
    says(Machine { virtual_machines: Virtual::Off, ..can }, "turned off");
    says(Machine { virtual_machines: Virtual::NotAllowed, ..can }, "allowed");
    assert!(why_not(&can, "recipe:qubes-os").unwrap().contains("whole computer"));
}

#[test]
fn whether_the_processor_can_is_read_from_the_kernel() {
    let here = folder("kvm");
    let (gone, door) = (here.join("gone"), here.join("kvm"));
    std::fs::write(&door, "").unwrap();
    assert_eq!(virtual_machines(&door, ""), Virtual::Ready);
    assert_eq!(virtual_machines(&gone, "model name : X\nflags\t\t: fpu vmx sse\n"), Virtual::Off);
    assert_eq!(virtual_machines(&gone, "flags\t\t: fpu svm sse\n"), Virtual::Off);
    // (A word that only holds it, and another line that has it, are not it.)
    assert_eq!(virtual_machines(&gone, "flags\t\t: fpu svm_lock\nbugs : vmx\n"), Virtual::Lacking);
    let _ = std::fs::remove_dir_all(&here);
}

#[test]
fn the_image_is_found_wherever_the_client_put_it() {
    let pc = Platform::preset("linux-x64-arch").unwrap();
    let here = folder("image");
    let names = |names: &[&str]| names.iter().map(|name| (name.to_string(), 8u64)).collect::<Vec<_>>();
    let single = here.join("debian-13.8.0-amd64-netinst.iso");
    std::fs::write(&single, "image").unwrap();
    assert_eq!(image_in(&pc, &single, &[]), Some(single.clone()));
    // Fedora's, in a folder with its checksums, by either way of counting that folder.
    let fedora = here.join("Fedora");
    std::fs::create_dir_all(&fedora).unwrap();
    let image = fedora.join("Fedora-Workstation-Live-45-1.4.x86_64.iso");
    std::fs::write(&image, "image").unwrap();
    let list = "Fedora/Fedora-45-CHECKSUM";
    for path in ["Fedora/Fedora-Workstation-Live-45-1.4.x86_64.iso", "Fedora-Workstation-Live-45-1.4.x86_64.iso"] {
        assert_eq!(image_in(&pc, &fedora, &names(&[list, path])), Some(image.clone()), "{path}");
    }
    // Not one of several, one for another processor, one that is gone, or anything else.
    let one = "Fedora-Workstation-Live-45-1.4.x86_64.iso";
    assert_eq!(image_in(&pc, &fedora, &names(&[one, "other.iso"])), None);
    let arm = fedora.join("debian-13.8.0-arm64-netinst.iso");
    std::fs::write(&arm, "image").unwrap();
    assert_eq!(image_in(&pc, &arm, &[]), None);
    assert_eq!(image_in(&pc, &fedora, &names(&["gone.iso"])), None);
    assert_eq!(image_in(&pc, &fedora, &names(&["setup.exe"])), None);
    // And nothing outside the download's folder, whatever it calls its files.
    assert_eq!(image_in(&pc, &fedora, &names(&["../debian-13.8.0-amd64-netinst.iso"])), None);
    let _ = std::fs::remove_dir_all(&here);
}

#[test]
fn boxes_from_flathub_comes_before_the_systems_own() {
    let here = folder("boxes");
    let dirs = Dirs {
        downloads: here.join("downloads"),
        applications: here.join("apps"),
        menu: here.join("menu"),
        flatpak: here.join("flatpak-program"),
        elevate: here.join("elevate"),
        terminal: None,
        flatpak_roots: vec![here.join("flatpak")],
        programs: vec![here.join("bin")],
        cache: here.join("cache"),
        config: here.join("config"),
        desktop: None,
    };
    let image = here.join("a system.iso");
    assert_eq!(opens_with(&dirs, &image), None);
    std::fs::create_dir_all(here.join("bin")).unwrap();
    std::fs::write(here.join("bin/gnome-boxes"), "").unwrap();
    let said = image.to_string_lossy().into_owned();
    assert_eq!(opens_with(&dirs, &image), Some((here.join("bin/gnome-boxes"), vec![said.clone()])));
    std::fs::create_dir_all(here.join("flatpak/app").join(BOXES)).unwrap();
    let flatpak = vec!["run".to_string(), BOXES.to_string(), said];
    assert_eq!(opens_with(&dirs, &image), Some((dirs.flatpak.clone(), flatpak)));
    let _ = std::fs::remove_dir_all(&here);
}

#[test]
fn it_is_for_linux_computers() {
    for (preset, is) in [("linux-x64-arch", true), ("windows-x64", false), ("android-arm64", false)] {
        assert_eq!(is_for(&Platform::preset(preset).unwrap()), is, "{preset}");
    }
}

/// Opened without a word only where it was checked and matches; and never before it was
/// looked at.
#[test]
fn only_what_was_looked_at_is_opened() {
    use crumpet_fetch::torrent::{DIFFERS, MATCHES};
    assert_eq!(verdict("", None), Verdict::CheckFirst);
    assert_eq!(verdict(MATCHES, None), Verdict::Open);
    assert_eq!(verdict("", Some(Found::Unchecked)), Verdict::OpenUnchecked);
    assert_eq!(verdict("", Some(Found::Altered)), Verdict::Altered);
    for found in [None, Some(Found::Unchecked), Some(Found::Altered)] {
        assert_eq!(verdict(DIFFERS, found), Verdict::Differs);
    }
}

#[test]
fn an_older_release_is_told_by_its_name() {
    let offered = "debian-13.9.0-amd64-netinst.iso.torrent";
    assert!(is_older("13.9.0", offered, &["debian-13.8.0-amd64-netinst.iso"]));
    assert!(!is_older("13.9.0", offered, &["debian-13.9.0-amd64-netinst.iso"]));
    // (Fedora's has a folder of its own name.)
    let fedora = "Fedora-KDE-Desktop-Live-x86_64-45.torrent";
    assert!(!is_older("45", fedora, &["Fedora-KDE-Desktop-Live-x86_64-45", "Fedora-KDE-Desktop-Live-45-1.9.iso"]));
    // Nothing that says: left as it is.
    // (Its description has yet to come.)
    assert!(!is_older("13.9.0", offered, &[""]));
    assert!(!is_older("", offered, &["x.iso"]));
    assert!(!is_older("3", "system-amd64.iso.torrent", &["system-amd64.iso"]));
}
