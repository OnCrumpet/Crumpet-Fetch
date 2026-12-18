// The password prompt is a stand-in shell script: these run where there is a shell.
#![cfg(unix)]

use super::*;
use crate::os::FakeHost;
use std::path::PathBuf;

/// A made-up home: a package file at a path with a space in it, and a password
/// prompt (named as the real one is, so that its "not given" is understood) that
/// writes each argument it is given on a line of its own, and ends with `code`.
struct Trial {
    dirs: Dirs,
    file: PathBuf,
    path: String,
    asked: PathBuf,
}

fn trial(tag: &str, file_name: &str, code: u8) -> Trial {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("crumpet-package-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("my parcels");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    let file = folder.join(file_name);
    std::fs::write(&file, b"package").unwrap();
    let asked = root.join("asked");
    let prompt = root.join("bin").join("pkexec");
    let script = format!("#!/bin/sh\nfor a in \"$@\"; do echo \"$a\"; done >> '{}'\nexit {code}\n", asked.display());
    std::fs::write(&prompt, script).unwrap();
    std::fs::set_permissions(&prompt, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dirs = Dirs { elevate: prompt, cache: root.join("cache"), ..Dirs::for_current_user() };
    let path = file.canonicalize().unwrap().to_string_lossy().into_owned();
    Trial { dirs, file, path, asked }
}

impl Trial {
    /// What the password prompt was asked to run, one argument a line; empty if it
    /// was never asked.
    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(&self.asked).unwrap_or_default().lines().map(str::to_string).collect()
    }

    /// A Debian computer on which the file is the package `kestrel`, made for `arch`.
    fn debian(&self, arch: &str) -> FakeHost {
        let path = &self.path;
        FakeHost::default()
            .command(
                &format!("dpkg-deb -f {path} Package Version Architecture"),
                0,
                &format!("Package: kestrel\nVersion: 2.1-1\nArchitecture: {arch}\n"),
            )
            .command("dpkg --print-architecture", 0, "amd64\n")
            .command("dpkg --print-foreign-architectures", 0, "i386\n")
            .command(
                &format!("apt-get -s install {path}"),
                0,
                "NOTE: This is only a simulation!\nInst libkestrel1 (2.1-1 Debian:13/stable [amd64])\nInst kestrel (2.1-1 local-deb [amd64])\n",
            )
    }

    fn go(&self, host: &dyn Host, tool: PackageTool) -> Result<Installed> {
        carry_out(host, &self.dirs, tool, &self.file, &mut |_, _| true)
    }
}

#[test]
fn a_deb_is_installed_by_apt_and_believed_once_dpkg_lists_it() {
    let t = trial("apt", "kestrel 2.1_amd64.deb", 0);
    let host =
        t.debian("amd64").command("dpkg-query -W -f ${Status} ${Version} kestrel", 0, "install ok installed 2.1-1");
    let done = t.go(&host, PackageTool::Apt).unwrap();
    assert_eq!(
        done,
        Installed { id: AppId::parse("apt:kestrel").unwrap(), version: "2.1-1".into(), after_restart: false }
    );
    // apt, with what the package needs, nothing to answer, and the path as one
    // argument, space and all.
    assert_eq!(
        t.asked(),
        ["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=120", &t.path]
    );
    // One for a processor this computer also runs, and one for any.
    for arch in ["i386", "all"] {
        assert!(t
            .go(
                &t.debian(arch).command(
                    "dpkg-query -W -f ${Status} ${Version} kestrel",
                    0,
                    "install ok installed 2.1-1"
                ),
                PackageTool::Apt
            )
            .is_ok());
    }
}

#[test]
fn nothing_is_asked_for_a_package_that_cannot_go_in_as_it_is() {
    // Made for another processor: refused before the password, in words that say so.
    let t = trial("arch", "kestrel_2.1_arm64.deb", 0);
    let wrong = t.go(&t.debian("arm64"), PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(wrong.summary, "This package isn't made for this computer.");
    assert!(wrong.detail.contains("arm64"), "{}", wrong.detail);

    // apt would take other software away to put it in: refused, saying what.
    let host = t.debian("amd64").command(
        &format!("apt-get -s install {}", t.path),
        0,
        "Remv kestrel-legacy [1.0]\nRemv libold2 [2.0]\nInst kestrel (2.1-1 local-deb [amd64])\n",
    );
    let removes = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(removes.summary, "Kestrel wasn't installed: it would remove other software.");
    assert!(removes.detail.ends_with("kestrel-legacy, libold2"), "{}", removes.detail);

    // apt cannot find what it needs: its own words, under the line.
    let host = FakeHost::default()
        .command(
            &format!("dpkg-deb -f {} Package Version Architecture", t.path),
            0,
            "Package: kestrel\nVersion: 2.1-1\nArchitecture: all\n",
        )
        .command("dpkg --print-architecture", 0, "amd64\n")
        .failing(&format!("apt-get -s install {}", t.path), 100, APT3_UNMET);
    let unmet = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(unmet.summary, "Kestrel could not be installed.");
    assert!(unmet.detail.starts_with("apt said: E: Unable to correct problems"), "{}", unmet.detail);

    // A file that does not name a plain package: nothing is run as root with it.
    for header in [
        "Package: -o=evil\nVersion: 1\nArchitecture: all\n",
        "Package: a/../b\nVersion: 1\nArchitecture: all\n",
        "Version: 1\n",
    ] {
        let host =
            t.debian("amd64").command(&format!("dpkg-deb -f {} Package Version Architecture", t.path), 0, header);
        let refused = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
        assert!(refused.detail.starts_with("The package file"), "{header}: {}", refused.detail);
    }
    // A file dpkg cannot read at all.
    let host = FakeHost::default().failing(
        &format!("dpkg-deb -f {} Package Version Architecture", t.path),
        2,
        "dpkg-deb: error: 'x' is not a Debian format archive\n",
    );
    let broken = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
    assert!(broken.detail.contains("not a Debian format archive"), "{}", broken.detail);
    // No dpkg-deb on this system at all: said in a sentence of its own.
    let missing = t.go(&FakeHost::default(), PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(missing.detail, "dpkg-deb could not be started. It reads package files on this system.");
    assert!(t.asked().is_empty(), "the password was never asked for: {:?}", t.asked());
}

#[test]
fn what_the_package_manager_does_not_list_is_not_said_to_be_installed() {
    // apt ended well, but dpkg has only its settings, or nothing.
    let t = trial("unlisted", "kestrel_2.1_amd64.deb", 0);
    for status in ["deinstall ok config-files 2.1-1", ""] {
        let host = t.debian("amd64").command("dpkg-query -W -f ${Status} ${Version} kestrel", 0, status);
        let told = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
        assert_eq!(told.summary, "Kestrel could not be installed.");
        assert_eq!(told.detail, "apt finished, but does not list kestrel as installed.");
    }
    // The password was not given: said as that, and nothing is believed installed.
    let t = trial("refused", "kestrel_2.1_amd64.deb", 126);
    let told = t.go(&t.debian("amd64"), PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(told.summary, crate::said::PASSWORD_NOT_GIVEN);
    // apt failed: what it said last.
    let t = trial("failed", "kestrel_2.1_amd64.deb", 100);
    let told = t.go(&t.debian("amd64"), PackageTool::Apt).unwrap_err().told("Kestrel");
    assert_eq!(told.summary, "Kestrel could not be installed.");
}

#[test]
fn an_rpm_is_installed_by_dnf_zypper_or_rpm_ostree_and_a_pacman_file_by_pacman() {
    let rpm = |t: &Trial, arch: &str| {
        FakeHost::default().command(
            &format!("rpm -qp --queryformat %{{NAME}} %{{VERSION}}-%{{RELEASE}} %{{ARCH}} {}", t.path),
            0,
            &format!("kestrel 2.1-1.fc41 {arch}"),
        )
    };
    let listed = "rpm -q --queryformat %{VERSION}-%{RELEASE} kestrel";
    let t = trial("dnf", "kestrel-2.1-1.noarch.rpm", 0);
    let done = t.go(&rpm(&t, "noarch").command(listed, 0, "2.1-1.fc41"), PackageTool::Dnf).unwrap();
    assert_eq!((done.id.to_string(), done.version.as_str()), ("dnf:kestrel".to_string(), "2.1-1.fc41"));
    assert_eq!(t.asked(), ["dnf", "install", "-y", &t.path]);

    let t = trial("zypper", "kestrel-2.1-1.noarch.rpm", 0);
    let checked = format!("rpm --checksig {}", t.path);
    let ok = format!("{}: digests signatures OK\n", t.path);
    let done = t
        .go(&rpm(&t, "noarch").command(listed, 0, "2.1-1.fc41").command(&checked, 0, &ok), PackageTool::Zypper)
        .unwrap();
    assert_eq!(done.id.to_string(), "zypper:kestrel");
    assert_eq!(t.asked(), ["zypper", "--non-interactive", "install", &t.path]);

    // zypper is never told to skip its check: a file it could not check is refused
    // before the password, signed with a key it lacks, or not signed at all.
    let t = trial("zypper-key", "kestrel-2.1-1.noarch.rpm", 0);
    let checked = format!("rpm --checksig {}", t.path);
    for (code, answer, why) in [
        (1, "digests SIGNATURES NOT OK", "signed with a key this system hasn't been given"),
        (0, "digests OK", "isn't signed"),
    ] {
        let host = rpm(&t, "noarch").command(&checked, code, &format!("{}: {answer}\n", t.path));
        let told = t.go(&host, PackageTool::Zypper).unwrap_err().told("Kestrel");
        assert_eq!(told.summary, "Kestrel wasn't installed: its signature can't be checked here.");
        assert!(told.detail.contains(why) && told.detail.contains("switched off"), "{}", told.detail);
    }
    assert!(t.asked().is_empty(), "never asked for the password: {:?}", t.asked());

    // Added to the image: there after a restart, so not looked for now.
    let t = trial("ostree", "kestrel-2.1-1.noarch.rpm", 0);
    let done = t.go(&rpm(&t, "noarch"), PackageTool::RpmOstree).unwrap();
    assert!(done.after_restart && done.version.is_empty() && done.id.to_string() == "dnf:kestrel");
    assert_eq!(t.asked(), ["rpm-ostree", "install", "--idempotent", &t.path]);

    // An rpm for a processor no test computer has.
    let t = trial("rpm-arch", "kestrel-2.1-1.s390x.rpm", 0);
    assert!(t.go(&rpm(&t, "s390x"), PackageTool::Dnf).is_err() && t.asked().is_empty());

    let t = trial("pacman", "kestrel-2.1-1-x86_64.pkg.tar.zst", 0);
    let host = FakeHost::default().command(&format!("pacman -Qp {}", t.path), 0, "kestrel 2.1-1\n").command(
        "pacman -Q kestrel",
        0,
        "kestrel 2.1-1\n",
    );
    let done = t.go(&host, PackageTool::Pacman).unwrap();
    assert_eq!((done.id.to_string(), done.version.as_str()), ("pacman:kestrel".to_string(), "2.1-1"));
    assert_eq!(t.asked(), ["pacman", "-U", "--noconfirm", &t.path]);
}

/// What apt 3.0 said on Debian 13 of Lutris's package (shortened): the reason first,
/// then an account of its solver that ends in the middle of a list.
const APT3_UNMET: &str = "E: Unable to correct problems, you have held broken packages.
E: The following information from --solver 3.0 may provide additional context:
   Unable to satisfy dependencies. Reached two conflicting decisions:
   1. kestrel:amd64=2.1-1 is selected for install
   2. kestrel:amd64 Depends python3-lxml
      but none of the choices are installable:
      [no choices]
          Recommends: xdg-desktop-portal-gtk but it is not installable or
                      xdg-desktop-portal-kde but it is not installable
";

#[test]
fn package_names_are_plain() {
    for good in ["google-chrome-stable", "libstdc++6", "python3.12", "zoom_x86_64"] {
        assert!(plain_name(good), "{good}");
    }
    for bad in ["", "-y", ".hidden", "a b", "a/b", "a;b", "a:b", "$(x)"] {
        assert!(!plain_name(bad), "{bad}");
    }
}
