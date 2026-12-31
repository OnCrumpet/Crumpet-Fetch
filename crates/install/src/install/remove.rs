//! Taking an app off the device with the tool that put it there.

use super::launch::run_program;
use crumpet_fetch::dirs::Dirs;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::Platform;
use std::path::PathBuf;

/// How the system's own tools take an app off the device, for what they look after:
/// a package, a snap, a winget package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    /// What to run. One that starts with `sudo` asks for the system's password.
    pub command: String,
    /// Run first, where the tool would otherwise take other things away with it:
    /// see [`removed_with`].
    pub rehearsal: Option<String>,
    /// Two more rehearsals, where the tool leaves on the device what it brought
    /// with the app: see [`brought_along`].
    pub sweep: Option<Sweep>,
}

/// What says which packages came with an app and are needed by nothing else now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sweep {
    /// What the tool would clear away today, with the app still there.
    pub before: String,
    /// What it would clear away together with the app.
    pub with: String,
}

/// Why a package must not be taken off this computer, in a line for the person, or
/// `None` where it may: the kernel it is running or the last one it has, and what it
/// needs to start (its init and C library, the boot loader, what builds the
/// start-up image, firmware, the package manager, and on Arch what `base` needs).
/// Asked before any removal is run: on Arch, removing the only kernel was done and
/// said done, and the computer no longer started.
/// [Each system's own files, read as documented: Arch's `/usr/lib/modules/*/pkgbase`,
/// dpkg's `Essential`/`Priority: required`, dnf's `/etc/dnf/protected.d`, on openSUSE and
/// Alpine the package that owns the kernel's files, by rpm's and apk's word. Tested with
/// stand-ins of them.]
pub fn keeps_the_system_running(host: &dyn crate::os::Host, id: &AppId) -> Option<&'static str> {
    const KERNEL: &str = "This is the kernel your computer starts with.";
    const LAST_KERNEL: &str = "This is the only kernel on your computer: without it, it cannot start.";
    const NEEDED: &str = "Your computer needs this to start, so it stays.";
    const DEPENDS: &str = "Depends On"; // (not shown)
    const INSTALLED: &str = "Status: install ok installed"; // (not shown)
    let name = id.key.as_str();
    let running = host.read("/proc/sys/kernel/osrelease").map(|r| r.trim().to_string()).unwrap_or_default();
    // What starts the computer, by name, on every family. (Kernels are below.)
    const BOOT: &[&str] = &[
        "base",
        "filesystem",
        "glibc",
        "libc6",
        "systemd",
        "systemd-libs",
        "systemd-sysvcompat",
        "init",
        "sysvinit",
        "openrc",
        "runit",
        "grub",
        "grub2",
        "grub2-efi-x64",
        "grub-efi-amd64",
        "grub-pc",
        "grub-common",
        "shim",
        "shim-x64",
        "shim-signed",
        "efibootmgr",
        "systemd-boot",
        "refind",
        "limine",
        "mkinitcpio",
        "dracut",
        "booster",
        "initramfs-tools",
        "linux-firmware",
        "pacman",
        "dpkg",
        "apt",
        "rpm",
        "dnf",
        "dnf5",
        "zypper",
        "bash",
        "coreutils",
        "util-linux",
        "sudo",
        "polkit",
    ]; // (not shown)
    if BOOT.contains(&name) || name.starts_with("linux-firmware") {
        return Some(NEEDED);
    }
    match id.source {
        SourceKind::Pacman => {
            // Each Arch kernel says which package it is, beside its modules.
            let kernels: Vec<(String, String)> = host
                .list("/usr/lib/modules")
                .into_iter()
                .filter_map(|release| {
                    let base = host.read(&format!("/usr/lib/modules/{release}/pkgbase"))?;
                    Some((release, base.trim().to_string()))
                })
                .collect();
            if kernels.iter().any(|(release, base)| base == name && *release == running) {
                return Some(KERNEL);
            }
            let others = kernels.iter().filter(|(_, base)| base != name).count();
            if kernels.iter().any(|(_, base)| base == name) && others == 0 {
                return Some(LAST_KERNEL);
            }
            // And what Arch's `base` itself needs.
            let base = host.run_briefly("pacman", &["-Qi", "base"], 10).map(|out| out.stdout).unwrap_or_default();
            let needs = base
                .lines()
                .find_map(|line| line.strip_prefix(DEPENDS))
                .map(|rest| rest.trim_start_matches([' ', ':']).to_string())
                .unwrap_or_default();
            if needs.split_whitespace().any(|wanted| wanted.split(['>', '<', '=']).next() == Some(name)) {
                return Some(NEEDED);
            }
            None
        }
        SourceKind::Apt => {
            if name == format!("linux-image-{running}") {
                return Some(KERNEL);
            }
            let status = host.read("/var/lib/dpkg/status").unwrap_or_default();
            let named = format!("Package: {name}"); // (not shown)
            let entry = status.split("\n\n").find(|entry| entry.lines().any(|line| line == named));
            let entry = entry.unwrap_or_default();
            if entry.lines().any(|line| line == "Essential: yes" || line == "Priority: required") {
                return Some(NEEDED);
            }
            // The last kernel image installed.
            if name.starts_with("linux-image-") {
                let images = status
                    .split("\n\n")
                    .filter(|entry| {
                        entry.lines().any(|line| line.starts_with("Package: linux-image-"))
                            && entry.lines().any(|line| line == INSTALLED)
                    })
                    .count();
                if images <= 1 {
                    return Some(LAST_KERNEL);
                }
            }
            None
        }
        SourceKind::Dnf => {
            let owner = host
                .run_briefly("rpm", &["-qf", "--qf", "%{NAME}", &format!("/lib/modules/{running}")], 10)
                .map(|out| out.stdout.trim().to_string())
                .unwrap_or_default();
            if !owner.is_empty() && (owner == name || name == "kernel" || name == "kernel-core") {
                return Some(KERNEL);
            }
            let protected: Vec<String> = host
                .list("/etc/dnf/protected.d")
                .into_iter()
                .filter_map(|file| host.read(&format!("/etc/dnf/protected.d/{file}")))
                .flat_map(|text| text.lines().map(|line| line.trim().to_string()).collect::<Vec<_>>())
                .collect();
            protected.iter().any(|kept| kept == name).then_some(NEEDED)
        }
        SourceKind::Zypper => {
            // Which packages own a kernel's own file, for one release of it.
            let owners = |release: &str| -> Vec<String> {
                let places = [
                    format!("/usr/lib/modules/{release}/vmlinuz"),
                    format!("/boot/vmlinuz-{release}"),
                    format!("/lib/modules/{release}"),
                ];
                let ask = |place: &String| {
                    let out = host.run_briefly("rpm", &["-qf", "--qf", "%{NAME}\\n", place], 10).ok()?;
                    let names: Vec<String> = out.stdout.split_whitespace().map(str::to_string).collect();
                    (out.code == 0 && !names.is_empty()).then_some(names)
                };
                places.iter().find_map(ask).unwrap_or_default()
            };
            kept_kernel(host, name, &running, &owners, &|name| {
                const PARTS: [&str; 6] = ["devel", "source", "firmware", "docs", "headers", "macros"]; // (not shown)
                name.starts_with("kernel-") && !PARTS.iter().any(|part| name.contains(part))
            })
            .map(|running| if running { KERNEL } else { LAST_KERNEL })
        }
        SourceKind::Apk => {
            // Alpine's own basic folders and tools, and what postmarketOS starts a phone
            // with: `apk del` takes any of them without a word.
            const NAMES: [&str; 8] = [
                "musl",
                "apk-tools",
                "mkinitfs",
                "syslinux",
                "boot-deploy",
                "alpine-keys",
                "alpine-conf",
                "libc-utils",
            ]; // (not shown)
            const FAMILIES: [&str; 5] =
                ["alpine-base", "busybox", "postmarketos-base", "postmarketos-mkinitfs", "device-"]; // (not shown)
            if NAMES.contains(&name) || FAMILIES.iter().any(|family| name.starts_with(family)) {
                return Some(NEEDED);
            }
            // "/lib/modules/6.12.8-0-lts/modules.order is owned by linux-lts-6.12.8-r0"
            const OWNED: &str = " is owned by "; // (not shown)
            let owners = |release: &str| -> Vec<String> {
                ["modules.order", "modules.builtin"] // (not shown)
                    .iter()
                    .find_map(|file| {
                        let place = format!("/lib/modules/{release}/{file}");
                        let out = host.run_briefly("apk", &["info", "--who-owns", &place], 10).ok()?;
                        let owner =
                            out.stdout.lines().find_map(|line| Some(line.split_once(OWNED)?.1.trim().to_string()))?;
                        Some(vec![owner.rsplitn(3, '-').nth(2)?.to_string()])
                    })
                    .unwrap_or_default()
            };
            kept_kernel(host, name, &running, &owners, &|name| {
                name.strip_prefix("linux-").is_some_and(|flavor| {
                    host.exists(&format!("/boot/vmlinuz-{flavor}"))
                        || host.exists(&format!("/usr/share/kernel/{flavor}"))
                })
            })
            .map(|running| if running { KERNEL } else { LAST_KERNEL })
        }
        _ => None,
    }
}

/// Is this package the kernel that runs now (true) or the last one there is (false),
/// where the package manager has to be asked which package a kernel is? None where it is
/// neither. `owners`: the packages one release's kernel belongs to; `looks_like_one`: a
/// kernel by its name, for where nobody can say whose the kernels are: that one stays.
fn kept_kernel(
    host: &dyn crate::os::Host,
    name: &str,
    running: &str,
    owners: &dyn Fn(&str) -> Vec<String>,
    looks_like_one: &dyn Fn(&str) -> bool,
) -> Option<bool> {
    let owns = |release: &str| owners(release).iter().any(|owner| owner == name);
    if !running.is_empty() && owns(running) {
        return Some(true);
    }
    let mut releases = host.list("/usr/lib/modules");
    releases.extend(host.list("/lib/modules"));
    releases.sort();
    releases.dedup();
    let whose: Vec<Vec<String>> = releases.iter().map(|release| owners(release)).filter(|o| !o.is_empty()).collect();
    let mine = |owners: &Vec<String>| owners.iter().any(|owner| owner == name);
    let last = match whose.iter().any(mine) {
        true => whose.iter().all(mine),
        false => whose.is_empty() && looks_like_one(name),
    };
    last.then_some(false)
}

/// The removal of one package and nothing else. Each tool is asked in the way that
/// refuses when something else needs the package (pacman, rpm), or is rehearsed
/// first (apt), so that removing one app never quietly takes others with it.
pub fn removal(id: &AppId, p: &Platform) -> Option<Removal> {
    removal_of(id, p, false)
}

/// The same, for a package Crumpet Market installed from a package file: on apt, its
/// settings under `/etc` go with it (`purge`). A maker's package can set up its own
/// software source there, and take it away only when purged: Chrome's `postrm`
/// leaves Google's source and key behind on a plain removal. The person asked for
/// the app to go, and what it set up for itself is part of it. (What the rehearsal
/// and the sweep find is the same either way: purging takes the same packages.)
/// [Purging was tried by hand on Debian 13 with ripgrep's package; that Chrome's
/// source goes with it was only read in its scripts.]
pub fn removal_purging(id: &AppId, p: &Platform) -> Option<Removal> {
    removal_of(id, p, true)
}

fn removal_of(id: &AppId, p: &Platform, purge: bool) -> Option<Removal> {
    // (Scoop is asked for a program by its name alone, without the list it is from; and a
    // Homebrew key without "formula/" is a Mac app's, which is not removed this way.)
    let name = match id.source {
        SourceKind::Scoop => id.key.split_once('/')?.1,
        SourceKind::Homebrew => id.key.strip_prefix(crumpet_fetch::source::linuxbrew::FORMULA)?,
        _ => id.key.as_str(),
    };
    let plain = !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._:@".contains(c));
    if !plain {
        return None;
    }
    let image = p.linux.as_ref().is_some_and(|l| l.image);
    // apt's VLC is a package of 100 KB that only asks for the others: removing it
    // alone left `/usr/bin/vlc` and 107 packages on a Debian, and the page said VLC
    // was gone. So apt is asked what would go unused with it.
    let sweep = (id.source == SourceKind::Apt).then(|| Sweep {
        before: "apt-get -s autoremove".to_string(),
        with: format!("apt-get -s remove --auto-remove {name}"),
    });
    let (command, rehearsal) = match id.source {
        // With what came along for it and nothing else needs (`-s`: never what the
        // person installed themselves), and its settings files (`-n`), as Arch's
        // own guide removes a package. pacman still refuses where something needs it.
        // A kernel takes what depends on it along (`-c`): its headers and modules,
        // which nothing else needs. Alone, pacman refused, "required by
        // linux-cachyos-lts-headers", and the person heard only that it failed (C08).
        SourceKind::Pacman if crate::install::is_kernel_package(name) => {
            (format!("sudo pacman -Rnsc --noconfirm {name}"), None) // (not shown)
        }
        SourceKind::Pacman | SourceKind::Aur => (format!("sudo pacman -Rns --noconfirm {name}"), None),
        // On a system that is one image, only what was added on top can come off.
        SourceKind::Dnf if image => (format!("sudo rpm-ostree uninstall {name}"), None), // (not shown)
        // dnf takes away with it what nothing else needs once it has gone (`rpm -e`
        // left every dependency); asked first, without doing it, what else would go.
        SourceKind::Dnf => (format!("sudo dnf remove -y {name}"), Some(format!("dnf remove --assumeno {name}"))), // (not shown)
        SourceKind::Zypper => (format!("sudo rpm -e {name}"), None), // (not shown)
        // (apk takes away with it what nothing else needs: it keeps only what was
        // asked for, its "world".)
        SourceKind::Apk => (format!("sudo apk del --no-interactive {name}"), None), // (not shown)
        SourceKind::Apt => {
            let how = if purge { "purge" } else { "remove" }; // (not shown)
            let command = format!("sudo apt-get {how} -y {name}"); // (not shown)
            (command, Some(format!("apt-get -s remove {name}"))) // (not shown)
        }
        SourceKind::Snap => (format!("sudo snap remove {name}"), None), // (not shown)
        SourceKind::OpenStore => (super::click::removal(name), None),
        SourceKind::Scoop => (format!("scoop uninstall {name}"), None), // (not shown)
        SourceKind::Homebrew => (format!("brew uninstall {name}"), None), // (not shown)
        // Asked of winget's own list only, as the install is. With no list named, winget
        // asks the Microsoft Store's too, and does nothing at all until the person has
        // agreed to that store's terms: on a Windows where nobody had, the app stayed.
        SourceKind::Winget => (
            format!("winget uninstall --id {name} --exact --source winget --silent --accept-source-agreements --disable-interactivity"),
            None,
        ),
        _ => return None,
    };
    Some(Removal { command, rehearsal, sweep })
}

/// What else a rehearsed removal (`apt-get -s remove`) would take away besides the
/// package itself.
/// (Or `dnf remove --assumeno`: what it lists under "Removing dependent packages",
/// the ones that need it. What it lists as unused dependencies goes gladly.)
pub fn removed_with(rehearsal: &str, name: &str) -> Vec<String> {
    let mut found: Vec<String> = rehearsal
        .lines()
        .filter_map(|line| line.strip_prefix("Remv "))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(|package| package.split(':').next().unwrap_or(package).to_string())
        .filter(|package| package != name)
        .collect();
    let mut dependents = false;
    for line in rehearsal.lines() {
        if !line.starts_with(' ') {
            dependents = line.trim_start().starts_with("Removing dependent packages"); // (not shown)
            continue;
        }
        if let Some(package) = line.split_whitespace().next().filter(|_| dependents) {
            if package != name {
                found.push(package.to_string());
            }
        }
    }
    found
}

/// The packages that came with `name` and that nothing else needs once it is gone,
/// from two rehearsals of apt's clearing away: `with` the app removed, and `before`,
/// as things stand. Only the difference: what was unused already is not this app's,
/// and the person did not ask for it to go. (Named as apt names them, `libx:i386`
/// with its architecture, so that the same package for another one is left alone.)
pub fn brought_along(before: &str, with: &str, name: &str) -> Vec<String> {
    let listed = |text: &str| -> Vec<String> {
        text.lines()
            .filter_map(|line| line.strip_prefix("Remv "))
            .filter_map(|rest| rest.split_whitespace().next())
            .map(str::to_string)
            .collect()
    };
    let already = listed(before);
    let safe = |package: &String| {
        !package.starts_with('-') && package.chars().all(|c| c.is_ascii_alphanumeric() || "+-._:".contains(c))
    };
    listed(with)
        .into_iter()
        .filter(|package| package.split(':').next() != Some(name) && !already.contains(package))
        .filter(safe)
        .collect()
}

/// Ask the tool, without doing it, what removing `name` would do: an error where it
/// would take something else away with it, or where that cannot be known.
///
/// dnf told "no" ends with an error by design, so what it printed is its answer. dnf 4
/// (RHEL, Alma, Rocky) says nothing to anyone but the administrator: rpm, which holds
/// the same list, is asked instead, and names whatever needs the package.
fn nothing_else_goes(ask: &dyn Fn(&str) -> Option<crate::os::Output>, rehearsal: &str, name: &str) -> Result<()> {
    let tool = rehearsal.split_whitespace().next().unwrap_or_default();
    let said = ask(rehearsal);
    let mut others = said.as_ref().map(|said| removed_with(&said.stdout, name)).unwrap_or_default();
    let mut answered =
        said.as_ref().is_some_and(|said| said.code == 0 || (tool == "dnf" && said.stdout.contains("Removing")));
    if !answered && tool == "dnf" {
        if let Some(said) = ask(&format!("rpm -e --test {name}")) {
            others = needed_by(&said.stderr);
            answered = said.code == 0;
        }
    }
    if answered && others.is_empty() {
        return Ok(());
    }
    let mut list = others.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    if others.len() > 4 {
        list.push_str(", …");
    }
    Err(Error::Unsupported(if others.is_empty() {
        format!("{tool} could not say what removing it would do")
    } else {
        format!("other things on this device need it ({list})")
    }))
}

/// The packages rpm names as needing the one it was asked to remove:
/// "foo is needed by (installed) bar-1-1.noarch" is "bar".
/// [Read from rpm 4.18, asked as an ordinary person.]
fn needed_by(said: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in said.lines() {
        let Some((_, who)) = line.split_once("is needed by (installed) ") else { continue }; // (not shown)
                                                                                             // Its name, before the version and the release.
        let name = who.trim().rsplitn(3, '-').last().unwrap_or(who).to_string();
        if !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// Scoop and Homebrew are run from their own folders, and looked at afterwards (see
/// `scoop` and `brew`). `None` for every other tool.
fn by_its_own_tool(host: &dyn crate::os::Host, removal: &Removal) -> Option<Result<()>> {
    // (A made-up computer has neither: it is asked as it is for everything else.)
    if !host.is_this_computer() {
        return None;
    }
    match removal.command.split_whitespace().collect::<Vec<_>>()[..] {
        ["scoop", "uninstall", name] => Some(super::scoop::uninstall(name)), // (not shown)
        ["brew", "uninstall", name] => Some(super::brew::uninstall(name)),   // (not shown)
        _ => None,
    }
}

/// Run a [`Removal`]'s command, asking for the system's password where it needs it.
pub fn remove_with(removal: &Removal, dirs: &Dirs) -> Result<()> {
    if let Some(done) = by_its_own_tool(&crate::os::RealHost, removal) {
        return done;
    }
    remove_asking_every(std::time::Duration::from_secs(3), removal, dirs)
}

/// The same; `wait` is how long lies between asking winget and asking it again.
fn remove_asking_every(wait: std::time::Duration, removal: &Removal, dirs: &Dirs) -> Result<()> {
    let mut words = removal.command.split_whitespace();
    let (program, rest): (PathBuf, Vec<&str>) = match words.next() {
        Some("sudo") => (dirs.elevate.clone(), words.collect()),
        Some(program) => (PathBuf::from(program), words.collect()),
        None => return Err(Error::Unsupported("There is nothing to run.".to_string())),
    };
    // (Asked to answer in English, as `os::RealHost` asks: what is printed is read.)
    let ask = |command: &str| -> Option<crate::os::Output> {
        let mut words = command.split_whitespace();
        let mut asked = std::process::Command::new(words.next()?);
        asked.args(words).env("LC_ALL", "C").stdin(std::process::Stdio::null());
        let said = crumpet_fetch::platform::no_window(&mut asked).output().ok()?;
        Some(crate::os::Output {
            code: said.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&said.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&said.stderr).into_owned(),
        })
    };
    if let Some(rehearsal) = &removal.rehearsal {
        nothing_else_goes(&ask, rehearsal, rest.last().copied().unwrap_or_default())?;
    }
    // What came with it goes in the same run, so the password is asked for once.
    // (A rehearsal that fails takes nothing more away: the app itself still goes.)
    let mut also: Vec<String> = Vec::new();
    if let Some(sweep) = &removal.sweep {
        let say = |command: &str| ask(command).filter(|said| said.code == 0).map(|said| said.stdout);
        if let (Some(before), Some(with)) = (say(&sweep.before), say(&sweep.with)) {
            also = brought_along(&before, &with, rest.last().copied().unwrap_or_default());
        }
    }
    let mut args = rest.clone();
    args.extend(also.iter().map(String::as_str));
    run_program(&program, &args, spoken_of(&removal.command), &mut |_, _| true).map_err(crate::said::for_removal)?;
    match winget_list(&removal.command) {
        Some(list) => gone_from_winget(&|| ask(&list), wait),
        None => Ok(()),
    }
}

/// What asks winget whether it still has what `command` took off; None where the
/// command is not winget's.
fn winget_list(command: &str) -> Option<String> {
    let (program, rest) = command.split_once(" uninstall --id ")?; // (not shown)
    let id = rest.split_whitespace().next()?;
    program.ends_with("winget").then(|| {
        format!("{program} list --id {id} --exact --source winget --accept-source-agreements --disable-interactivity")
    })
}

/// winget says an app is uninstalled once the app's own uninstaller has ended, and one
/// of those can end without having done it (the person said no in its window). So winget
/// is asked whether it still has it: a few times, since others go on by themselves for
/// a while after they have ended. Only its own word that it has none counts as gone: a
/// list it could not read (no internet, its source broken) says nothing either way.
fn gone_from_winget(list: &dyn Fn() -> Option<crate::os::Output>, wait: std::time::Duration) -> Result<()> {
    const TRIES: usize = 6;
    let mut there = false;
    for turn in 0..TRIES {
        match list().map(|said| said.code as u32) {
            Some(super::launch::WINGET_NOT_FOUND) => return Ok(()),
            Some(0) => there = true,
            _ => {}
        }
        if turn + 1 < TRIES {
            std::thread::sleep(wait);
        }
    }
    Err(if there { crate::said::still_there() } else { crate::said::not_known_to_be_gone() })
}

/// What the person is told refused, where a removal fails: the tool that was run. An
/// Ubuntu Touch app is taken off by the phone's own service, not by `busctl`.
pub(super) fn spoken_of(command: &str) -> &str {
    match command.split_whitespace().find(|word| *word != "sudo") {
        Some("busctl") => "Ubuntu Touch", // (not shown)
        Some(tool) => tool,
        None => "it",
    }
}

/// [`remove_with`] on the computer `host` is: what the removal is rehearsed with
/// and the removal itself go to it, the removal through the system's password
/// prompt (`pkexec`, which on a TV a client's host answers on screen). A client
/// gives the host it installs package files with; a demonstration or a test, a
/// made-up one.
pub fn remove_on(host: &dyn crate::os::Host, removal: &Removal) -> Result<()> {
    if let Some(done) = by_its_own_tool(host, removal) {
        return done;
    }
    let words: Vec<&str> = removal.command.split_whitespace().collect();
    let (program, rest): (&str, Vec<&str>) = match words.split_first() {
        Some((&"sudo", rest)) => ("pkexec", rest.to_vec()),
        Some((program, rest)) => (program, rest.to_vec()),
        None => return Err(Error::Unsupported("There is nothing to run.".to_string())),
    };
    let name = rest.last().copied().unwrap_or_default();
    let ask = |command: &str| -> Option<crate::os::Output> {
        let mut words = command.split_whitespace();
        let tool = words.next()?;
        host.run(tool, &words.collect::<Vec<_>>()).ok()
    };
    if let Some(rehearsal) = &removal.rehearsal {
        nothing_else_goes(&ask, rehearsal, name)?;
    }
    // What came with it goes in the same run, so the password is asked for once.
    let mut also: Vec<String> = Vec::new();
    if let Some(sweep) = &removal.sweep {
        let said = |command: &str| ask(command).filter(|said| said.code == 0).map(|said| said.stdout);
        if let (Some(before), Some(with)) = (said(&sweep.before), said(&sweep.with)) {
            also = brought_along(&before, &with, name);
        }
    }
    let mut args = rest.clone();
    args.extend(also.iter().map(String::as_str));
    let tool = spoken_of(&removal.command);
    let mut printed: Vec<String> = Vec::new();
    let code = host
        .stream(program, &args, &mut |line| printed.push(line.to_string()))
        .map_err(|_| crate::said::no_password_prompt())?;
    match code {
        0 => Ok(()),
        126 | 127 if program == "pkexec" => Err(crate::said::for_removal(crate::said::password_not_given())),
        _ => {
            let why = printed.iter().rev().map(|line| line.trim()).find(|line| !line.is_empty());
            Err(crate::said::for_removal(crate::said::not_installed(tool, why.unwrap_or("it gave no reason"))))
        }
    }
}

/// Where the package managers keep the software sources the system installs from:
/// apt's (both forms), dnf's and zypper's.
pub const SOURCE_PLACES: [&str; 4] =
    ["/etc/apt/sources.list", "/etc/apt/sources.list.d", "/etc/yum.repos.d", "/etc/zypp/repos.d"]; // (not shown)

/// The files among `places` (each a file or a folder of them) that still name
/// `host` as a software source, on a line that is not put out of use with `#`.
/// Asked once a package that set one up for itself is taken off: what is left of it
/// is said, never quietly left.
pub fn sources_naming(host: &str, places: &[PathBuf]) -> Vec<PathBuf> {
    let host = host.to_ascii_lowercase();
    let names = |text: &str| {
        text.lines().filter(|line| !line.trim_start().starts_with('#')).any(|line| {
            let line = line.to_ascii_lowercase();
            line.match_indices(&format!("://{host}")).any(|(at, found)| {
                // The host itself, not one whose name only begins the same.
                !line[at + found.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            })
        })
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for place in places {
        if place.is_file() {
            files.push(place.clone());
        } else {
            files.extend(std::fs::read_dir(place).into_iter().flatten().flatten().map(|entry| entry.path()));
        }
    }
    files.sort();
    files.into_iter().filter(|file| std::fs::read_to_string(file).is_ok_and(|text| names(&text))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::FakeHost;

    fn dnf() -> Removal {
        Removal {
            command: "sudo dnf remove -y foo".to_string(),
            rehearsal: Some("dnf remove --assumeno foo".to_string()),
            sweep: None,
        }
    }

    /// winget is asked for its own list alone, as an install asks it, and afterwards
    /// whether the app has gone.
    #[test]
    fn winget_takes_an_app_off_from_its_own_list_and_is_asked_whether_it_went() {
        let id = AppId::parse("winget:Harbor.Notes").unwrap();
        let command = removal(&id, &Platform::preset("windows-x64").unwrap()).unwrap().command;
        assert!(command.starts_with("winget uninstall --id Harbor.Notes --exact --source winget "), "{command}");
        let list = winget_list(&command).unwrap();
        assert!(list.starts_with("winget list --id Harbor.Notes --exact --source winget "), "{list}");
        assert_eq!(winget_list("sudo snap remove notes"), None);
        // Its uninstaller goes on for a while; or it never does it.
        let asked = std::cell::Cell::new(0);
        let there_until = |last: usize| {
            let asked = &asked;
            move || {
                asked.set(asked.get() + 1);
                let code = if asked.get() < last { 0 } else { -1978335212 };
                Some(crate::os::Output { code, stdout: String::new(), stderr: String::new() })
            }
        };
        gone_from_winget(&there_until(3), std::time::Duration::ZERO).unwrap();
        assert_eq!(asked.replace(0), 3);
        let said = gone_from_winget(&there_until(usize::MAX), std::time::Duration::ZERO).unwrap_err();
        assert_eq!(said.told("Notes").summary, "Notes is still on this device");
        // Its source could not be opened, or it could not be started: not known.
        let broken = || Some(crate::os::Output { code: -1978335217, stdout: String::new(), stderr: String::new() });
        for said in [&broken as &dyn Fn() -> Option<crate::os::Output>, &|| None] {
            let said = gone_from_winget(said, std::time::Duration::ZERO).unwrap_err();
            assert_eq!(said.told("Notes").summary, "It is not known whether Notes is gone. Try again.");
        }
    }

    /// A winget that says it uninstalled an app, and still lists it, is not believed.
    #[test]
    fn scoop_and_homebrew_are_asked_for_a_program_by_its_name() {
        let command = |id: &str, system: &str| {
            removal(&AppId::parse(id).unwrap(), &Platform::preset(system).unwrap()).map(|removal| removal.command)
        };
        assert_eq!(command("scoop:extras/harbor", "windows-x64").as_deref(), Some("scoop uninstall harbor"));
        assert_eq!(command("brew:formula/quay", "linux-x64-debian").as_deref(), Some("brew uninstall quay"));
        assert_eq!(command("brew:quay", "linux-x64-debian"), None, "a Mac app's name");
    }

    #[test]
    #[cfg(unix)]
    fn an_app_winget_still_lists_after_uninstalling_it_is_not_called_gone() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("crumpet-winget-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (winget, log) = (folder.join("winget"), folder.join("log"));
        std::fs::write(&winget, format!("#!/bin/sh\necho \"$1\" >> '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&winget, std::fs::Permissions::from_mode(0o755)).unwrap();
        let id = AppId::parse("winget:Harbor.Notes").unwrap();
        let mut removal = removal(&id, &Platform::preset("windows-x64").unwrap()).unwrap();
        removal.command = removal.command.replacen("winget", &winget.display().to_string(), 1);
        let ran = remove_asking_every(std::time::Duration::ZERO, &removal, &Dirs::for_current_user());
        assert_eq!(ran.unwrap_err().told("Notes").summary, "Notes is still on this device");
        let asked = std::fs::read_to_string(&log).unwrap();
        assert!(asked.starts_with("uninstall\nlist\n"), "{asked}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// dnf 4 answers nobody but the administrator, so rpm is asked what needs it.
    #[test]
    fn where_dnf_will_not_say_rpm_says_what_needs_a_package() {
        let refused = || FakeHost::default().command("dnf remove --assumeno foo", 1, "");
        let host = refused().command("rpm -e --test foo", 0, "");
        remove_on(&host, &dnf()).unwrap();
        assert_eq!(*host.streamed.lock().unwrap(), ["pkexec dnf remove -y foo"]);
        // Neither says: nothing is removed.
        let host = refused();
        assert!(remove_on(&host, &dnf()).unwrap_err().to_string().contains("could not say"));
        assert!(host.streamed.lock().unwrap().is_empty());
        let said = "error: Failed dependencies:\n\tfoo is needed by (installed) my-bar-1:2-3.noarch\n\tlibfoo.so.1()(64bit) is needed by (installed) my-bar-1:2-3.noarch\n";
        assert_eq!(needed_by(said), ["my-bar"]);
    }

    /// What a tool prints is read in English, whatever the person's language.
    #[test]
    #[cfg(unix)]
    fn a_removal_is_rehearsed_in_the_language_it_is_read_in() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("crumpet-rehearse-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let tool = root.join("tool");
        std::fs::write(&tool, "#!/bin/sh\n[ \"$LC_ALL\" = C ] && echo 'Remv other [1]' || echo 'Entf other [1]'\n")
            .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let removal = Removal {
            command: "/nothing/to/run remove foo".to_string(),
            rehearsal: Some(format!("{} -s remove foo", tool.display())),
            sweep: None,
        };
        let said = remove_with(&removal, &Dirs::for_current_user()).unwrap_err().to_string();
        assert!(said.contains("other things on this device need it (other)"), "{said}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
