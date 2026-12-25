use super::*;
use crate::os::FakeHost;
use std::cell::RefCell;
use std::path::PathBuf;

/// A made-up home: a package file at a path with a space in it, and what the
/// password prompt was asked to run, which ends with `code`.
struct Trial {
    file: PathBuf,
    path: String,
    code: i32,
    asked: RefCell<Vec<String>>,
}

fn trial(tag: &str, file_name: &str, code: i32) -> Trial {
    let root = std::env::temp_dir().join(format!("crumpet-package-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("my parcels");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(file_name);
    std::fs::write(&file, b"package").unwrap();
    let path = file.canonicalize().unwrap().to_string_lossy().into_owned();
    Trial { file, path, code, asked: RefCell::default() }
}

impl Trial {
    /// What the password prompt was asked to run, one command line each time; empty
    /// if it was never asked.
    fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }

    /// The line the prompt is asked to run: `manager` through the step that checks the
    /// file once more and gives it a copy (see `CHECKED_COPY`).
    fn through_the_check(&self, manager: &str) -> String {
        let sum = super::super::sha256_of(&self.file).unwrap();
        format!("pkexec sh -c {CHECKED_COPY} sh {sum} {} {manager}", self.path)
    }

    /// A Debian computer on which the file is the package `kestrel`, made for `arch`.
    fn debian(&self, arch: &str) -> FakeHost {
        let path = &self.path;
        FakeHost { install_code: self.code, ..FakeHost::default() }
            .command(
                &format!("dpkg-deb -f {path} Package Version Architecture"),
                0,
                &format!("Package: kestrel\nVersion: 2.1-1\nArchitecture: {arch}\n"),
            )
            .command("dpkg --print-architecture", 0, "amd64\n")
            .command("dpkg --print-foreign-architectures", 0, "i386\n")
            .command(&format!("dpkg-deb -c {path}"), 0, LISTED)
            .command(
                &format!("apt-get -s install {path}"),
                0,
                "NOTE: This is only a simulation!\nInst libkestrel1 (2.1-1 Debian:13/stable [amd64])\nInst kestrel (2.1-1 local-deb [amd64])\n",
            )
    }

    fn go(&self, host: &FakeHost, tool: PackageTool) -> Result<Installed> {
        self.go_saying(host, tool, None)
    }

    /// The same, where its page said it sets up `announced` as a software source.
    fn go_saying(&self, host: &FakeHost, tool: PackageTool, announced: Option<&str>) -> Result<Installed> {
        self.go_from(host, tool, announced, "https://downloads.example.org/kestrel.deb")
    }

    /// The same, downloaded from `from`.
    fn go_from(&self, host: &FakeHost, tool: PackageTool, announced: Option<&str>, from: &str) -> Result<Installed> {
        let done = carry_out(host, tool, &self.file, announced, from, &mut |_, _| true);
        self.asked.borrow_mut().extend(host.streamed.lock().unwrap().drain(..));
        done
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
        Installed {
            id: AppId::parse("apt:kestrel").unwrap(),
            version: "2.1-1".into(),
            after_restart: false,
            source: None
        }
    );
    // apt, with what the package needs, nothing to answer, through the password
    // prompt. (That the path, space and all, goes as one argument is the real
    // program's to show: the made-up one only joins what it is given.)
    assert_eq!(
        t.asked(),
        [t.through_the_check("env DEBIAN_FRONTEND=noninteractive apt-get install -y -o DPkg::Lock::Timeout=120")]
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
        .command(&format!("dpkg-deb -c {}", t.path), 0, LISTED)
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
        FakeHost::default()
            .command(
                &format!("rpm -qp --queryformat %{{NAME}} %{{VERSION}}-%{{RELEASE}} %{{ARCH}} {}", t.path),
                0,
                &format!("kestrel 2.1-1.fc41 {arch}"),
            )
            .command(&format!("rpm -qp --scripts {}", t.path), 0, "")
            .command(&format!("rpm -qpl {}", t.path), 0, "/usr/bin/kestrel\n")
    };
    let listed = "rpm -q --queryformat %{VERSION}-%{RELEASE} kestrel";
    let t = trial("dnf", "kestrel-2.1-1.noarch.rpm", 0);
    let done = t.go(&rpm(&t, "noarch").command(listed, 0, "2.1-1.fc41"), PackageTool::Dnf).unwrap();
    assert_eq!((done.id.to_string(), done.version.as_str()), ("dnf:kestrel".to_string(), "2.1-1.fc41"));
    assert_eq!(t.asked(), [t.through_the_check("dnf install -y")]);

    let t = trial("zypper", "kestrel-2.1-1.noarch.rpm", 0);
    let checked = format!("rpm --checksig {}", t.path);
    let ok = format!("{}: digests signatures OK\n", t.path);
    let done = t
        .go(&rpm(&t, "noarch").command(listed, 0, "2.1-1.fc41").command(&checked, 0, &ok), PackageTool::Zypper)
        .unwrap();
    assert_eq!(done.id.to_string(), "zypper:kestrel");
    assert_eq!(t.asked(), [t.through_the_check("zypper --non-interactive install")]);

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
    assert_eq!(t.asked(), [t.through_the_check("rpm-ostree install --idempotent")]);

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
    assert_eq!(t.asked(), [t.through_the_check("pacman -U --noconfirm")]);
}

/// A package's files, as `dpkg-deb -c` lists them.
const LISTED: &str = "drwxr-xr-x root/root         0 2026-12-01 10:00 ./usr/bin/\n-rwxr-xr-x root/root   4000000 2026-12-01 10:00 ./usr/bin/kestrel\n";

/// From Chrome's own `postinst` (google-chrome-stable 159, a few of its lines): it
/// asks apt where sources go, and writes Google's there.
const CHROME_LIKE: &str = r#"REPOCONFIG="deb [arch=amd64] https://dl.google.com/linux/chrome/deb/ stable main"
find_apt_sources() {
  eval $("$APT_CONFIG" shell APT_SOURCESDIR 'Dir::Etc::sourceparts/d')
  SOURCES_FILE="$APT_SOURCESDIR/google-chrome.sources"
}
gen_sources_content() {
  cat <<END
Types: deb
URIs: https://dl.google.com/linux/chrome-stable/deb/
END
}"#;

#[test]
fn a_software_source_a_package_sets_up_is_found_in_its_scripts_or_its_files() {
    assert_eq!(source_named(CHROME_LIKE, LISTED).as_deref(), Some("dl.google.com"));
    // One written as a file among its own: found, though which is not said.
    let shipped = "-rw-r--r-- root/root 120 2026-12-01 ./etc/apt/sources.list.d/kestrel.list\n";
    assert_eq!(source_named("", shipped).as_deref(), Some(""));
    // dnf's and zypper's.
    let yum = "postinstall scriptlet (using /bin/sh):\ncat > /etc/yum.repos.d/kestrel.repo <<END\nbaseurl=https://rpm.kestrel.example/stable\nEND\n";
    assert_eq!(source_named(yum, "").as_deref(), Some("rpm.kestrel.example"));
    // Slack's daily script puts packagecloud.io back as a source after the install.
    let cron = "-rwxr-xr-x root/root 9120 2026-12-01 ./etc/cron.daily/slack\n";
    assert_eq!(source_named("", cron).as_deref(), Some(""));
    // Taking an old source file away is not setting one up (Steam's package).
    let steam =
        "dpkg-maintscript-helper rm_conffile /etc/apt/sources.list.d/steam.list 1:1.0.0.76~ steam-launcher -- \"$@\"\n";
    assert_eq!(source_named(steam, LISTED), None);
    // A package that only puts its program in place sets up nothing.
    assert_eq!(source_named("#!/bin/sh\nupdate-desktop-database -q\n", LISTED), None);
}

#[test]
fn hosts_are_one_owners_by_the_name_it_registered() {
    assert_eq!(registered("dl.google.com"), "google.com");
    assert_eq!(registered("packages.microsoft.com"), "microsoft.com");
    assert_eq!(registered("www.example.co.uk"), "example.co.uk");
    assert_eq!(registered("example.de"), "example.de");
    assert_ne!(registered("packagecloud.io"), registered("downloads.slack-edge.com"));
}

#[test]
fn a_package_sets_up_only_the_software_source_its_page_named() {
    let t = trial("source", "google-chrome-stable_159_amd64.deb", 0);
    let chrome = |t: &Trial| {
        t.debian("amd64").command(&format!("dpkg-deb -I {} postinst", t.path), 0, CHROME_LIKE).command(
            "dpkg-query -W -f ${Status} ${Version} kestrel",
            0,
            "install ok installed 2.1-1",
        )
    };
    // Not said on its page: refused before the password.
    let told = t.go(&chrome(&t), PackageTool::Apt).unwrap_err().told("Chrome");
    assert_eq!(told.summary, "Chrome wasn't installed: it would add a software source.");
    assert!(told.detail.contains("dl.google.com"), "{}", told.detail);
    // Its page named another: refused too.
    assert!(t.go_saying(&chrome(&t), PackageTool::Apt, Some("example.com")).is_err());
    // Not said on its page, but its maker's own, where the file came from (a recipe
    // from before recipes said so): asked about, by name.
    let asked = t.go_from(&chrome(&t), PackageTool::Apt, None, "https://dl.google.com/linux/direct/chrome.deb");
    let told = asked.unwrap_err().told("Chrome");
    assert_eq!(told.summary, "Chrome would add dl.google.com as a software source.");
    assert_eq!(told.action, crumpet_fetch::told::Action::AllowSource("dl.google.com".into()));
    assert!(t.asked().is_empty(), "never asked for the password: {:?}", t.asked());
    // Said: installed, and the source is kept to be looked for later.
    let done = t.go_saying(&chrome(&t), PackageTool::Apt, Some("dl.google.com")).unwrap();
    assert_eq!(done.source.as_deref(), Some("dl.google.com"));
    // Said, and the package sets up nothing: nothing to keep.
    let t = trial("no-source", "kestrel_2.1_amd64.deb", 0);
    let plain =
        t.debian("amd64").command("dpkg-query -W -f ${Status} ${Version} kestrel", 0, "install ok installed 2.1-1");
    assert_eq!(t.go_saying(&plain, PackageTool::Apt, Some("dl.google.com")).unwrap().source, None);
}

#[test]
fn what_is_left_of_a_software_source_is_found() {
    let root = std::env::temp_dir().join(format!("crumpet-sources-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let parts = root.join("sources.list.d");
    std::fs::create_dir_all(&parts).unwrap();
    std::fs::write(root.join("sources.list"), "deb http://deb.debian.org/debian trixie main\n").unwrap();
    std::fs::write(
        parts.join("google-chrome.sources"),
        "Types: deb\nURIs: https://dl.google.com/linux/chrome-stable/deb/\n",
    )
    .unwrap();
    std::fs::write(parts.join("old.list"), "# deb https://dl.google.com/linux/chrome/deb/ stable main\n").unwrap();
    std::fs::write(parts.join("other.list"), "deb https://dl.google.com.example/ x main\n").unwrap();
    let places = [root.join("sources.list"), parts.clone()];
    assert_eq!(crate::install::sources_naming("dl.google.com", &places), [parts.join("google-chrome.sources")]);
    std::fs::remove_file(parts.join("google-chrome.sources")).unwrap();
    assert!(crate::install::sources_naming("dl.google.com", &places).is_empty(), "a line put out of use is not one");
    let _ = std::fs::remove_dir_all(&root);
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

/// The demo's made-up machine takes any package file for the package its name
/// says, so that installing one in the demo goes all the way through.
#[test]
fn the_demos_machine_installs_any_package_file_by_its_name() {
    let demo = || FakeHost { package_files: true, ..FakeHost::default() };
    for (file, tool, id) in [
        ("lumen_0.19.2_amd64.deb", PackageTool::Apt, "apt:lumen"),
        ("lumen-0.19.2-1.x86_64.rpm", PackageTool::Dnf, "dnf:lumen"),
        ("lumen-0.19.2-1.x86_64.rpm", PackageTool::Zypper, "zypper:lumen"),
        ("lumen-0.19.2-1-x86_64.pkg.tar.zst", PackageTool::Pacman, "pacman:lumen"),
    ] {
        let t = trial("demo", file, 0);
        let done = t.go(&demo(), tool).unwrap();
        assert_eq!(done.id.to_string(), id, "{file}");
        assert_eq!(t.asked().len(), 1, "{file}");
    }
}

/// What a package file became is taken off through the same made-up machine: the
/// rehearsal stops a removal that would take others with it, what came with it goes
/// in the same run, and a password not given is said as that.
#[test]
fn a_package_is_taken_off_through_the_host_it_was_installed_with() {
    let debian = crumpet_fetch::platform::Platform::preset("linux-x64-debian").unwrap();
    let chrome = AppId::parse("apt:google-chrome-stable").unwrap();
    let removal = crate::install::removal_purging(&chrome, &debian).unwrap();
    let host = |code: i32, rehearsal: &str| {
        FakeHost { install_code: code, ..FakeHost::default() }
            .command("apt-get -s remove google-chrome-stable", 0, rehearsal)
            .command("apt-get -s autoremove", 0, "")
            .command(
                "apt-get -s remove --auto-remove google-chrome-stable",
                0,
                "Remv google-chrome-stable [159]\nRemv fonts-liberation [1:2.1]\n",
            )
    };
    let clean = host(0, "Remv google-chrome-stable [159]\n");
    crate::install::remove_on(&clean, &removal).unwrap();
    assert_eq!(
        *clean.streamed.lock().unwrap(),
        ["pkexec apt-get purge -y google-chrome-stable fonts-liberation"],
        "purged, with what came with it, in one run"
    );
    let needed = host(0, "Remv google-chrome-stable [159]\nRemv chrome-helper [1]\n");
    let refused = crate::install::remove_on(&needed, &removal).unwrap_err();
    assert!(refused.to_string().contains("chrome-helper"), "{refused}");
    assert!(needed.streamed.lock().unwrap().is_empty(), "nothing was run");
    let not_given = crate::install::remove_on(&host(126, "Remv google-chrome-stable [159]\n"), &removal);
    assert_eq!(not_given.unwrap_err().told("Chrome").summary, "Not uninstalled: the password wasn't given.");
}

/// The package installed is the one that was checked, also where another program puts
/// its own in its place while the password prompt is open.
#[test]
#[cfg(unix)]
fn a_package_changed_after_it_was_checked_is_not_installed() {
    let t = trial("swapped", "kestrel 2.1_amd64.deb", 0);
    let sum = super::super::sha256_of(&t.file).unwrap();
    let seen = t.file.with_file_name("seen");
    // A stand-in for the package manager: it notes what it was given, and ends with 7.
    let manager = format!("cat -- \"$2\" > '{}'; echo \"$2\"; exit 7", seen.display());
    let run = || {
        let words = ["-c", CHECKED_COPY, "sh", &sum, &t.path, "sh", "-c", &manager, "manager", "install"];
        std::process::Command::new("sh").args(words).output().unwrap()
    };
    let out = run();
    assert_eq!(out.status.code(), Some(7), "its own answer is passed on: {out:?}");
    assert_eq!(std::fs::read(&seen).unwrap(), b"package");
    // It was given a copy, by the file's own name, which is gone again.
    let copy = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    assert!(copy.ends_with("kestrel 2.1_amd64.deb") && copy != t.file && !copy.parent().unwrap().exists());
    std::fs::remove_file(&seen).unwrap();
    std::fs::write(&t.file, b"another").unwrap();
    assert_eq!(run().status.code(), Some(NOT_THE_ONE_CHECKED));
    assert!(!seen.exists(), "the package manager was not run");
    // And that is what the person is told.
    let host = FakeHost { install_code: NOT_THE_ONE_CHECKED, ..t.debian("amd64") };
    let told = t.go(&host, PackageTool::Apt).unwrap_err().told("Kestrel");
    assert!(told.detail.contains("changed after it had been checked"), "{}", told.detail);
}
