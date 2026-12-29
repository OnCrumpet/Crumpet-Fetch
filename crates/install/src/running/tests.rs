use super::*;
use crate::os::FakeHost;

const BOOT: u64 = 1_000_000;

fn machine() -> FakeHost {
    // (A bracket in a program's name, and one that is not the person's to look at.)
    FakeHost::default()
        .file("/proc/stat", &format!("cpu 1 2\nbtime {BOOT}\n"))
        .running(1, 0, 0, "/usr/lib/systemd/systemd")
        .file("/proc/77/stat", &format!("77 (odd) name) S 1 {}500 0", "0 ".repeat(17)))
}

fn open(host: &FakeHost, known: Known) -> Option<Open> {
    // Updated a thousand seconds after the machine started.
    let updated = [Updated { known, at: BOOT + 1000 }];
    still_open(host, &[PathBuf::from("/flatpak")], &updated).into_iter().next().map(|(_, open)| open)
}

fn asked(host: &FakeHost, known: Known) -> Vec<u32> {
    open(host, known).map(|open| open.ask.iter().map(|p| p.pid).collect()).unwrap_or_default()
}

fn package(source: SourceKind, name: &str) -> Known {
    Known::Package {
        id: AppId::new(source, name),
        entry: PathBuf::from(format!("/usr/share/applications/{name}.desktop")),
    }
}

fn with_entry(host: FakeHost, name: &str, exec: &str, kinds: &str) -> FakeHost {
    let text = format!("[Desktop Entry]\nName={name}\nExec={exec} %U\nCategories={kinds}\n");
    host.file(&format!("/usr/share/applications/{name}.desktop"), &text)
}

// (Linux's paths, put together: Windows would join them its own way.)
#[cfg(unix)]
#[test]
fn a_flatpak_is_old_while_it_runs_another_build_than_the_one_in_place() {
    let ps = "flatpak ps --columns=application,arch,branch,commit,child-pid";
    let host = |runs: &str| {
        machine()
            .command(ps, 0, &format!("org.example.Kestrel\tx86_64\tstable\t{runs}\t201\n"))
            .link_to("/flatpak/app/org.example.Kestrel/x86_64/stable/active", "bbbb22223333444455556666")
            .running(200, 1, 5, "/usr/bin/bwrap")
            .running(201, 200, 5, "/usr/bin/bwrap")
            .running(202, 201, 5, "/usr/bin/bash")
            .running(203, 202, 5, "/app/bin/kestrel")
            .running(204, 203, 5, "/app/bin/kestrel-helper")
    };
    let kestrel = Known::Flatpak("org.example.Kestrel".to_string());
    // The app is asked, not the script that started it nor the sandbox: ended first,
    // those would take the app with them.
    assert_eq!(asked(&host("aaaa11112222"), kestrel.clone()), [203]);
    assert_eq!(asked(&host("bbbb22223333"), kestrel), [0u32; 0], "it was opened again since");
    assert_eq!(asked(&host("aaaa11112222"), Known::Flatpak("org.example.Other".to_string())), [0u32; 0]);
}

#[test]
fn an_appimage_is_old_while_it_runs_from_the_file_before() {
    let old = "/home/me/Applications/Kestrel-1.AppImage";
    let env = |file: &str| format!("HOME=/home/me\0APPIMAGE={file}\0APPDIR=/tmp/.mount_Kes\0");
    let host = machine()
        // What keeps the AppImage opened up, the app, a helper of its own, and a program
        // of somebody else's that the person started from it.
        .running(300, 1, 5, &format!("{old} (deleted)"))
        .running(301, 1, 5, "/tmp/.mount_Kes/usr/bin/kestrel")
        .file("/proc/301/environ", &env(old))
        .running(302, 301, 5, "/tmp/.mount_Kes/usr/bin/helper")
        .file("/proc/302/environ", &env(old))
        .running(303, 301, 5, "/usr/bin/xterm")
        .file("/proc/303/environ", &env(old));
    let file = |before: &str, now: &str| Known::File { before: before.into(), now: now.into() };
    let found = open(&host, file(old, "/home/me/Applications/Kestrel-2.AppImage")).unwrap();
    assert_eq!(found.ask.iter().map(|p| p.pid).collect::<Vec<_>>(), [301]);
    assert_eq!(found.all.len(), 2, "{found:?}");
    assert!(asked(&host, file("/home/me/Other.AppImage", "/home/me/Other-2.AppImage")).is_empty());

    // Its new version went over the same file: old is what was started before that.
    let host = host
        .running(310, 1, 1001 * ticks(), "/tmp/.mount_New/usr/bin/kestrel")
        .file("/proc/310/environ", &format!("APPIMAGE={old}\0APPDIR=/tmp/.mount_New\0"));
    assert_eq!(asked(&host, file(old, old)), [301]);

    // One that says nothing of where it came from (Electron's): by what is mounted, as
    // long as the file is running.
    let mounted = "60 28 0:52 / /tmp/.mount_Kes ro,nosuid - fuse.Kestrel-1.AppImage Kestrel-1.AppImage ro\n";
    let silent = |host: FakeHost| {
        host.file("/proc/self/mountinfo", mounted)
            .running(301, 1, 5, "/tmp/.mount_Kes/kestrel")
            .file("/proc/301/environ", "\0\0\0\0")
            .running(302, 301, 5, "/tmp/.mount_Kes/kestrel")
            .running(303, 301, 5, "/usr/bin/xterm")
    };
    let host = silent(machine().running(300, 1, 5, &format!("{old} (deleted)")));
    assert_eq!(asked(&host, file(old, "/home/me/Applications/Kestrel-2.AppImage")), [301]);
    let elsewhere = silent(machine().running(300, 1, 5, "/home/me/Downloads/Kestrel-1.AppImage"));
    assert!(asked(&elsewhere, file(old, "/home/me/Applications/Kestrel-2.AppImage")).is_empty());

    // Unpacked into a folder, where there is no FUSE.
    let host = machine().running(320, 1, 5, "/home/me/Applications/Kestrel-1.AppDir/usr/bin/kestrel (deleted)");
    let run = |version: u32| format!("/home/me/Applications/Kestrel-{version}.AppDir/AppRun");
    assert_eq!(asked(&host, file(&run(1), &run(2))), [320]);
}

#[test]
fn a_package_s_app_is_old_while_its_program_has_been_replaced() {
    let host = |exe: &str| {
        with_entry(machine(), "harbor", "/usr/bin/harbor", "Network;")
            .command("dpkg-query -S /usr/lib/harbor/harbor-bin", 0, "harbor:amd64: /usr/lib/harbor/harbor-bin\n")
            .command("pacman -Qoq /usr/lib/harbor/harbor-bin", 0, "harbor\n")
            .command("rpm -qf --queryformat %{NAME}\\n /usr/lib/harbor/harbor-bin", 0, "harbor\n")
            .command("apk info --who-owns -q /usr/lib/harbor/harbor-bin", 0, "harbor\n")
            .running(400, 1, 5, exe)
            .running(401, 400, 5, exe)
    };
    for source in
        [SourceKind::Apt, SourceKind::Pacman, SourceKind::Aur, SourceKind::Dnf, SourceKind::Zypper, SourceKind::Apk]
    {
        assert_eq!(
            asked(&host("/usr/lib/harbor/harbor-bin (deleted)"), package(source, "harbor")),
            [400],
            "{source:?}"
        );
        assert!(asked(&host("/usr/lib/harbor/harbor-bin"), package(source, "harbor")).is_empty(), "{source:?}");
    }
    // Another package's program was replaced, not this one's.
    let other = with_entry(host("/usr/lib/harbor/harbor-bin (deleted)"), "quay", "quay", "Network;");
    assert!(asked(&other, package(SourceKind::Apt, "quay")).is_empty());
}

// (Linux's paths, put together: Windows would join them its own way.)
#[cfg(unix)]
#[test]
fn an_app_in_two_packages_or_run_by_python_is_found_too() {
    // The menu entry is in one package, the program in another, in the same folder.
    let host = with_entry(machine(), "writer", "lettersuite --writer", "Office;")
        .link_to("/usr/bin/lettersuite", "../lib/lettersuite/program/start")
        .running(500, 1, 5, "/usr/lib/lettersuite/program/suite.bin (deleted)");
    assert_eq!(asked(&host, package(SourceKind::Apt, "writer")), [500]);

    // A script, which Python runs: by its name, and when it was started.
    let script = |started: u64| {
        with_entry(machine(), "lute", "lute", "Game;")
            .running(510, 1, started, "/usr/bin/python3.14")
            .file("/proc/510/cmdline", "/usr/bin/python3\0/usr/bin/lute\0")
    };
    assert_eq!(asked(&script(5), package(SourceKind::Pacman, "lute")), [510]);
    assert!(asked(&script(1001 * ticks()), package(SourceKind::Pacman, "lute")).is_empty(), "opened since");
}

#[test]
fn the_desktop_and_its_tools_are_left_alone() {
    let host = |kinds: &str| {
        with_entry(machine(), "panel", "/usr/bin/panel", kinds)
            .command("pacman -Qoq /usr/bin/panel", 0, "panel\n")
            .running(600, 1, 5, "/usr/bin/panel (deleted)")
    };
    assert_eq!(asked(&host("Utility;"), package(SourceKind::Pacman, "panel")), [600]);
    assert!(asked(&host("Settings;Utility;"), package(SourceKind::Pacman, "panel")).is_empty());
    assert!(asked(&host("System;TerminalEmulator;"), package(SourceKind::Pacman, "panel")).is_empty());
    let shell = host("Utility;").file("/proc/600/cgroup", "0::/user.slice/session.slice/panel.service\n");
    assert!(asked(&shell, package(SourceKind::Pacman, "panel")).is_empty());
}

#[test]
fn an_app_is_asked_to_close_and_never_forced() {
    let old = "/home/me/Applications/kestrel-1";
    let known = Known::File { before: old.into(), now: "/home/me/Applications/kestrel-2".into() };
    let mut host = machine().running(700, 1, 5, &format!("{old} (deleted)"));
    let found = open(&host, known.clone()).unwrap();
    assert!(close(&host, &found, Duration::from_millis(300)));
    assert_eq!(*host.closed.lock().unwrap(), [700]);
    assert!(open(&host, known.clone()).is_none(), "and it is open no longer");

    host.closed.lock().unwrap().clear();
    host.stubborn = vec![700];
    assert!(!close(&host, &found, Duration::from_millis(300)));
    assert_eq!(*host.closed.lock().unwrap(), [700], "asked once");

    // It ended by itself, and its number went to another program: that one is not asked.
    let host = machine().running(700, 1, 99, "/usr/bin/other");
    assert!(close(&host, &found, Duration::from_millis(300)));
    assert!(host.closed.lock().unwrap().is_empty());
}

#[test]
fn only_what_was_here_before_and_is_a_program_can_be_open_as_it_was() {
    let app = |id: &str| -> InstalledApp {
        serde_json::from_value(serde_json::json!({"id": id, "name": "Kestrel", "version": "1"})).unwrap()
    };
    let placed =
        |file: &str| InstalledApp { path: Some(file.to_string()), store_managed: true, ..app("github:a/kestrel") };
    let (one, two) = (placed("/a/1.AppImage"), placed("/a/2.AppImage"));
    assert_eq!(
        Known::of(Some(&one), &two),
        Some(Known::File { before: "/a/1.AppImage".into(), now: "/a/2.AppImage".into() })
    );
    assert_eq!(Known::of(None, &two), None, "installed for the first time");
    let flatpak = app("flathub:org.example.Kestrel");
    assert_eq!(Known::of(Some(&flatpak), &flatpak), Some(Known::Flatpak("org.example.Kestrel".to_string())));
    let added = app("flatpak:teapot/org.example.Kettle");
    assert_eq!(Known::of(Some(&added), &added), Some(Known::Flatpak("org.example.Kettle".to_string())));
    let download = InstalledApp { store_managed: false, ..one };
    assert_eq!(Known::of(Some(&download), &download), None, "a file that was only saved");
}

/// The real thing: this machine's own programs, one of which is replaced as it runs.
#[cfg(target_os = "linux")]
#[test]
fn a_real_program_replaced_as_it_runs_is_found_and_closes() {
    let folder = std::env::temp_dir().join(format!("crumpet-running-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (old, new) = (folder.join("reader-1"), folder.join("reader-2"));
    // A shell that waits for a line it is never given. (Not `sleep`: Ubuntu 26.04's will
    // not run under another name.)
    std::fs::copy("/bin/sh", &old).unwrap();
    let start = || {
        use std::os::unix::process::CommandExt;
        let mut shell = std::process::Command::new(&old);
        shell.arg0("sh").args(["-c", "read line"]).stdin(std::process::Stdio::piped()).spawn()
    };
    let mut child = crate::install::not_while_busy(start).unwrap();
    std::fs::remove_file(&old).unwrap();
    let updated = [Updated { known: Known::File { before: old, now: new }, at: 0 }];
    let found = still_open(&crate::os::RealHost, &[], &updated);
    let closed = found.first().map(|(_, open)| close(&crate::os::RealHost, open, Duration::from_secs(5)));
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(closed, Some(true), "{found:?}");
}

/// One unpacked from an archive runs from its folder, whichever of its programs it is.
#[cfg(unix)]
#[test]
fn a_program_out_of_an_archive_is_old_while_it_runs_from_its_folder() {
    let folder = "/home/me/Applications/Unpacked/lumen";
    let run = format!("{folder}/run");
    assert!(crate::install::unpacked::is_launcher(Path::new(&run)));
    let host = machine().running(400, 1, 5, &format!("{folder}/bin/lumen")).running(
        401,
        1,
        5,
        "/home/me/Applications/Unpacked/lumen-two/bin/lumen",
    );
    let known = || Known::File { before: run.clone().into(), now: run.clone().into() };
    assert_eq!(asked(&host, known()), [400]);
}
