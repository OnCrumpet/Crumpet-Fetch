//! What lets Steam's Flatpak use controllers.
//!
//! A program in Flatpak's sandbox cannot set up the rules by which Linux lets a person's
//! programs use a controller, or make one up (`/dev/uinput`). Without them Steam greets
//! people with a window that tells them to install a package called "steam-devices"
//! themselves. Debian, Ubuntu, Fedora, openSUSE and Arch all have it by that name, and it
//! goes in with Steam. It holds a list of devices, and nothing that runs.
//! [Its window, and the package on Ubuntu 26.04: seen. The other systems' commands are from
//! their lists of packages.]

use super::{journal, package};
use crate::os::Host;

/// Steam, as Flathub names it.
pub(super) const STEAM: &str = "com.valvesoftware.Steam";

const PACKAGE: &str = "steam-devices"; // (not shown)

/// Put it in where Steam would miss it and this system has it, asking for the password. Steam
/// runs without it: where it cannot be had, or the password is not given, that is noted and
/// the install goes on.
pub(super) fn put_in(host: &dyn Host, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) {
    let Some(command) = missing(host).map(super::waiting_its_turn) else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let lists_first = super::around_install(crate::os::fresh_lists_first(host, &command, now), false);
    let args = match &lists_first {
        Some(text) => [&["sh", "-c", text.as_str(), "sh"][..], &command[..]].concat(),
        None => command.clone(),
    };
    // (It is no step of Steam's own install, which begins after it: told as one, the bar stood
    // near its end while all of Steam was still to come.)
    let done = super::stage::telling(|_| {}, || package::run_as_administrator(host, command[0], &args, progress));
    if let Err(e) = done {
        let what = format!("Going on without {PACKAGE}, which controllers may need: {e}"); // (not shown)
        journal::note(what);
    }
}

/// The command that installs it, where Steam's own check would miss it (it looks at
/// `/dev/uinput`) and this system's repositories have it.
fn missing(host: &dyn Host) -> Option<Vec<&'static str>> {
    const CANNOT: &str = "test -e /dev/uinput && ! { test -r /dev/uinput && test -w /dev/uinput; }"; // (not shown)
    let ends_well = |program: &str, args: &[&str]| {
        host.run_briefly(program, args, 30).is_ok_and(|out| out.code == 0 && !out.stdout.trim().is_empty())
    };
    let rules = ["/usr/lib/udev/rules.d", "/etc/udev/rules.d"]; // (not shown)
    let there = rules.iter().flat_map(|folder| host.list(folder)).any(|file| file.contains("steam-input"));
    // (A system that is one image takes no packages like these, and those for games have it.)
    if there || host.exists("/run/ostree-booted") || !host.run("sh", &["-c", CANNOT]).is_ok_and(|out| out.code == 0) {
        return None;
    }
    if host.has("apt-get") {
        ends_well("apt-cache", &["show", PACKAGE]).then(|| vec!["apt-get", "install", "-y", PACKAGE])
    } else if host.has("zypper") {
        ends_well("zypper", &["--non-interactive", "search", "--match-exact", PACKAGE])
            .then(|| vec!["zypper", "--non-interactive", "install", PACKAGE])
    } else if host.has("dnf") {
        ends_well("dnf", &["-q", "repoquery", PACKAGE]).then(|| vec!["dnf", "install", "-y", PACKAGE])
    } else if host.has("pacman") {
        // (Never one package ahead of the rest: see `os::lists_ahead`.)
        (ends_well("pacman", &["-Si", PACKAGE]) && !crate::os::lists_ahead(host))
            .then(|| vec!["pacman", "-S", "--noconfirm", "--needed", PACKAGE])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::FakeHost;

    const CHECK: &str = "sh -c test -e /dev/uinput && ! { test -r /dev/uinput && test -w /dev/uinput; }";

    fn ubuntu(code: i32) -> FakeHost {
        FakeHost { install_code: code, ..FakeHost::default() }.program("apt-get").command(CHECK, 0, "").command(
            "apt-cache show steam-devices",
            0,
            "Package: steam-devices\n",
        )
    }

    fn asked(host: &FakeHost) -> String {
        put_in(host, &mut |_, _| true);
        host.streamed.lock().unwrap().join("\n")
    }

    #[test]
    fn steam_gets_what_controllers_need_and_goes_in_without_it_too() {
        let said = asked(&ubuntu(0));
        assert!(
            said.starts_with("pkexec ")
                && said.ends_with("apt-get install -o DPkg::Lock::Timeout=120 -y steam-devices"),
            "{said}"
        );
        // Refused, or failed: Steam is installed all the same.
        assert!(asked(&ubuntu(126)).contains("steam-devices"));
        assert!(asked(&ubuntu(100)).contains("steam-devices"));
    }

    #[test]
    fn it_is_not_told_as_a_step_of_steams_own_install() {
        let told = std::rc::Rc::new(std::cell::Cell::new(false));
        let hears = told.clone();
        let host = ubuntu(0);
        super::super::stage::telling(move |_| hears.set(true), || asked(&host));
        assert!(!told.get() && !host.streamed.lock().unwrap().is_empty());
    }

    #[test]
    fn nobody_is_asked_for_a_password_where_it_would_change_nothing() {
        assert_eq!(asked(&ubuntu(0).command(CHECK, 1, "")), "", "a controller can be made up already");
        assert_eq!(asked(&ubuntu(0).command("apt-cache show steam-devices", 100, "")), "", "no such package");
        assert_eq!(asked(&ubuntu(0).file("/run/ostree-booted", "")), "", "one image");
        assert_eq!(asked(&ubuntu(0).file("/usr/lib/udev/rules.d/60-steam-input.rules", "")), "", "it is there");
        assert_eq!(asked(&FakeHost::default()), "");
    }

    /// Each system by its own command, where its repositories have it.
    #[test]
    fn every_system_that_has_it_is_asked_in_its_own_way() {
        let on = |program: &str, asked_first: &str| {
            FakeHost::default().program(program).command(CHECK, 0, "").command(asked_first, 0, "steam-devices")
        };
        let suse = "zypper --non-interactive search --match-exact steam-devices";
        assert_eq!(asked(&on("zypper", suse)), "pkexec zypper --non-interactive install steam-devices");
        assert_eq!(asked(&on("dnf", "dnf -q repoquery steam-devices")), "pkexec dnf install -y steam-devices");
        let arch = || on("pacman", "pacman -Si steam-devices");
        assert_eq!(asked(&arch()), "pkexec pacman -S --noconfirm --needed steam-devices");
        // Arch's own rule: never one package ahead of the rest.
        assert_eq!(asked(&arch().command("pacman -Qu", 0, "glibc 2.42-1 -> 2.43-1\n")), "");
        // Its lists come first where a system has none (a new Ubuntu).
        assert!(asked(&ubuntu(0)).contains("apt-get update"));
    }
}
