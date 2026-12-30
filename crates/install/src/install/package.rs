//! A package file (`.deb`, `.rpm`, pacman's), installed by the system's own package
//! manager, as a person would in a terminal: `apt-get install ./file.deb`.
//!
//! Before the password is asked for, the file is read without it: which package it
//! is, and that it is for this computer's processor. On apt, a rehearsal says what
//! installing it would do, and it is refused if that takes anything else away.
//! Afterwards the package manager itself is asked whether the package is there, and
//! only then is it said to be installed. From then on it is that manager's package:
//! it is opened, updated and taken off as one ([`Installed::id`]).
//!
//! Every program is given its arguments one by one, never as one line: a file's
//! path may hold spaces.

use super::{journal, PackageTool};
use crate::os::Host;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::model::AppId;
use crumpet_fetch::told::{Told, NAME};
use std::path::Path;

/// What rpm is asked to say of a package file, of an installed package, and what it
/// says of a file whose signature it checked with a key the system has.
const RPM_HEADER: &str = "%{NAME} %{VERSION}-%{RELEASE} %{ARCH}"; // (not shown)
const RPM_VERSION: &str = "%{VERSION}-%{RELEASE}"; // (not shown)
const RPM_VERIFIED: &str = "signatures OK"; // (not shown)

/// Run as root in the package manager's place, told the file's SHA-256, its path and the
/// package manager's own words: the file is copied to where only root can write, and the
/// copy is what is compared and installed. The password prompt can be open for minutes,
/// and all that time the file lies where any program of this person can put another in
/// its place. Fixed text: what differs is given as arguments.
/// [Run here with a stand-in for the package manager; not yet through a real pkexec.]
const CHECKED_COPY: &str = "sum=$1 file=$2; shift 2; dir=$(mktemp -d /var/tmp/crumpet.XXXXXXXX) || exit 1; \
    copy=$dir/${file##*/}; cp -- \"$file\" \"$copy\" || { rm -rf -- \"$dir\"; exit 1; }; \
    now=$(sha256sum < \"$copy\"); [ \"${now%% *}\" = \"$sum\" ] || { rm -rf -- \"$dir\"; exit 97; }; \
    \"$@\" \"$copy\"; code=$?; rm -rf -- \"$dir\"; exit $code"; // (not shown)
/// What it ends with where the file is not the one that was checked.
const NOT_THE_ONE_CHECKED: i32 = 97;

/// What went in, as the package manager knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The package, as the system's source knows it: `apt:google-chrome-stable`.
    pub id: AppId,
    /// As the package manager reports it once installed (`159.0.8154.112-1`). Empty
    /// on a system that is one image, until the computer has restarted.
    pub version: String,
    /// It is there only after the next start (rpm-ostree).
    pub after_restart: bool,
    /// The software source its package set up for itself (`dl.google.com`), which
    /// its page said it would. Kept so that what is left of it after it is taken off
    /// can be looked for.
    pub source: Option<String>,
}

/// What a package file says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    pub name: String,
    pub version: String,
    /// As the package names it: `amd64`, `all`, `x86_64`, `noarch`. Empty where the
    /// package manager checks it itself (pacman).
    pub arch: String,
}

/// Install `file` with `tool` on the computer `host` is: it answers the questions
/// that need no password, and runs the package manager through the system's
/// password prompt (`pkexec`; on a TV, Crumpet Market's own stand-in for it, which
/// `host` knows). `announced` is the software source the page said the package sets
/// up (see `Asset::adds_source`); `from`, the address the file was downloaded from.
pub fn carry_out(
    host: &dyn Host,
    tool: PackageTool,
    file: &Path,
    announced: Option<&str>,
    from: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Installed> {
    let sum = super::sha256_of(file)?;
    carry_out_checked(host, tool, file, &sum, announced, from, progress)
}

/// The same, for a file whose SHA-256 was found to be `sum` when it was downloaded:
/// nothing else is installed in its place.
pub(super) fn carry_out_checked(
    host: &dyn Host,
    tool: PackageTool,
    file: &Path,
    sum: &str,
    announced: Option<&str>,
    from: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Installed> {
    // The package managers take a file only by a path that is plainly one:
    // `apt-get install name.deb` looks for a package of that name.
    let file = file.canonicalize()?;
    let path = file.to_string_lossy().into_owned();
    let header = read(host, tool, &path)?;
    journal::note(format!("The file is {} {} ({})", header.name, header.version, header.arch)); // (not shown)
    fits_here(host, tool, &header)?;
    let source = source_allowed(sets_up(host, tool, &path)?, announced, from)?;
    match tool {
        PackageTool::Apt => rehearse(host, &path)?,
        PackageTool::Zypper => signed(host, &path)?,
        _ => {}
    }
    let manager = tool.name();
    // (Each is given the file last, by the step that checks it once more.)
    let words: Vec<&str> = match tool {
        // Nothing to answer: a question would wait for nobody. A package that asks
        // one through debconf gets its default answer. (Another apt at work for a
        // moment, as its own timer's is each day, is waited for.)
        PackageTool::Apt => {
            vec!["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=120"]
        }
        // dnf never takes another package away to make room unless told
        // `--allowerasing`, and refuses an older version than the one installed.
        PackageTool::Dnf => vec!["dnf", "install", "-y"],
        // With nobody to answer, zypper takes the answer it offers first to a
        // conflict, which is to cancel. Its signature check stays on: see `signed`.
        PackageTool::Zypper => vec!["zypper", "--non-interactive", "install"],
        // [Not tried on a real image system.]
        PackageTool::RpmOstree => vec!["rpm-ostree", "install", "--idempotent"],
        // Asked of pacman, a conflict's default answer is no. (Its two questions,
        // `-Qp` and `-Q`, were asked for real on Arch; the install was not.)
        PackageTool::Pacman => vec!["pacman", "-U", "--noconfirm"],
    };
    let args = [&["sh", "-c", CHECKED_COPY, "sh", sum, &path][..], &words].concat(); // (not shown)
    run_as_administrator(host, manager, &args, progress)?;
    let id = AppId::new(tool.source(), header.name.clone());
    if tool == PackageTool::RpmOstree {
        return Ok(Installed { id, version: String::new(), after_restart: true, source });
    }
    // The manager said it went through; it is believed only once it lists it.
    let version =
        installed_version(host, tool, &header.name).ok_or_else(|| -> Error { not_there(manager, &header.name) })?;
    Ok(Installed { id, version, after_restart: false, source })
}

/// Run the package manager as administrator, through the password prompt, telling
/// `progress` it is still going as it prints. It is never stopped half way (a
/// package manager stopped there can leave a system that does not start): it runs to
/// its end, and how it ended is told. What it printed goes to the install's log.
pub(super) fn run_as_administrator(
    host: &dyn Host,
    manager: &str,
    args: &[&str],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    super::stage::on(super::stage::Stage::Installing);
    // (Not the text of the step that checks the file, which is always the same.)
    let shown: Vec<&str> = args.iter().copied().filter(|arg| *arg != CHECKED_COPY).collect();
    journal::note(format!("Running pkexec {}", shown.join(" "))); // (not shown)
    let mut said = journal::Printed::default();
    let code = host.stream("pkexec", args, &mut |line| {
        let _ = progress(0, None);
        said.line(line);
    });
    let printed = said.text();
    journal::note_said("It printed", &printed); // (not shown)
                                                // There is no password prompt to start at all.
    let code = code.map_err(|_| crate::said::no_password_prompt())?;
    match code {
        0 => Ok(()),
        // The prompt's own codes: closed, or permission refused; or, from a shell, no
        // prompt on this system at all.
        127 if crate::said::was_not_found(&printed) => Err(crate::said::no_password_prompt()),
        126 | 127 => Err(crate::said::password_not_given()),
        NOT_THE_ONE_CHECKED => {
            Err(not_installed("The package file was changed after it had been checked, so it wasn't used.".to_string()))
        }
        _ => Err(crate::said::not_installed(manager, &said.last_line().unwrap_or_else(|| "it gave no reason".into()))),
    }
}

/// What its scripts and files say of a software source: `Some` where installing it
/// sets one up, with its host where they name one (`dl.google.com`) and empty where
/// they do not. Read from the file, without the password. A package that cannot be
/// looked into is not installed: what it would set up is not known.
pub(crate) fn sets_up(host: &dyn Host, tool: PackageTool, path: &str) -> Result<Option<String>> {
    let ask = |program: &str, args: &[&str]| -> Result<String> {
        let said = host.run(program, args).map_err(|_| missing(program))?;
        match said.code {
            0 => Ok(said.stdout),
            _ => Err(not_installed(format!(
                "The package file could not be read. {program} said: {}",
                last_line(&said.stderr, &said.stdout)
            ))),
        }
    };
    let (scripts, files) = match tool {
        // Each script by itself: dpkg-deb ends with 2 for one the package does not
        // have, which most do not. (The file itself was read already.)
        PackageTool::Apt => {
            let mut scripts = String::new();
            for script in ["preinst", "postinst", "config"] {
                if let Ok(said) = host.run("dpkg-deb", &["-I", path, script]) {
                    if said.code == 0 {
                        scripts.push_str(&said.stdout);
                        scripts.push('\n');
                    }
                }
            }
            (scripts, ask("dpkg-deb", &["-c", path])?)
        }
        PackageTool::Dnf | PackageTool::Zypper | PackageTool::RpmOstree => {
            (ask("rpm", &["-qp", "--scripts", path])?, ask("rpm", &["-qpl", path])?)
        }
        // A package for Arch is a project's own build; none of the ones looked at
        // sets up a repository for pacman. [Not looked for.]
        PackageTool::Pacman => return Ok(None),
    };
    Ok(source_named(&scripts, &files))
}

/// The software source a package's scripts or files set up, if any (see `sets_up`).
pub(crate) fn source_named(scripts: &str, files: &str) -> Option<String> {
    // Where the package managers keep their sources and the keys they trust, as a
    // script names them (Chrome's asks apt for `Dir::Etc::sourceparts`).
    const IN_SCRIPTS: [&str; 10] = [
        "sources.list",       // (not shown)
        "sourceparts",        // (not shown)
        "trusted.gpg",        // (not shown)
        "/etc/apt/keyrings",  // (not shown)
        "apt-key add",        // (not shown)
        "add-apt-repository", // (not shown)
        "yum.repos.d",        // (not shown)
        "zypp/repos.d",       // (not shown)
        "config-manager",     // (not shown)
        "rpm --import",       // (not shown)
    ];
    // And as a package ships one among its files; or a script the system runs each
    // day or week: Slack's, Chrome's and Edge's put their maker's source back if it has
    // gone, after the install, where no script of the package's own shows it. [Any such
    // script is taken for one: read in Slack's, Edge's and Vivaldi's packages, it is
    // what theirs do; another package's may not.]
    const AMONG_FILES: [&str; 6] = [
        "etc/apt/sources.list", // (not shown)
        "etc/apt/trusted.gpg",  // (not shown)
        "etc/yum.repos.d/",     // (not shown)
        "etc/zypp/repos.d/",    // (not shown)
        "etc/cron.daily/",      // (not shown)
        "etc/cron.weekly/",     // (not shown)
    ];
    // A line that takes an old one away is not one that sets one up: Steam's package
    // has `dpkg-maintscript-helper rm_conffile /etc/apt/sources.list.d/steam.list`.
    let setting_up: Vec<&str> = scripts.lines().filter(|line| !line.contains("rm_conffile")).collect(); // (not shown)
    let touched = IN_SCRIPTS.iter().any(|mark| setting_up.iter().any(|line| line.contains(mark)))
        || files.lines().any(|line| AMONG_FILES.iter().any(|mark| line.contains(mark)));
    if !touched {
        return None;
    }
    // The address a source line gives: `deb [arch=amd64] https://dl.google.com/…`,
    // `URIs: https://…`, `baseurl=https://…`.
    let host = scripts
        .lines()
        .filter(|line| ["deb ", "URIs:", "baseurl"].iter().any(|mark| line.contains(mark))) // (not shown)
        .find_map(|line| {
            let rest = &line[line.find("://")? + 3..];
            let host: String =
                rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
            (host.contains('.') && !host.starts_with('.')).then(|| host.to_ascii_lowercase())
        });
    Some(host.unwrap_or_default())
}

/// The part of a host its owner registered: `dl.google.com` is `google.com`, and
/// `www.example.co.uk` is `example.co.uk` (a short second-level name under a
/// two-letter country is taken as part of the suffix).
/// [A rule of thumb, not the public suffix list: it errs towards two hosts not
/// being one owner's, which ends in a refusal, never in a question it should not ask.]
pub(crate) fn registered(host: &str) -> String {
    let labels: Vec<&str> = host.trim_end_matches('.').split('.').filter(|label| !label.is_empty()).collect();
    let under_country = labels.len() >= 3
        && labels[labels.len() - 1].len() == 2
        && ["co", "com", "org", "net", "ac", "gov", "edu"].contains(&labels[labels.len() - 2]); // (not shown)
    let keep = if under_country { 3 } else { 2 };
    labels[labels.len().saturating_sub(keep)..].join(".").to_ascii_lowercase()
}

/// A package may set up the software source its page named. One its page did not
/// name, on the same owner's site as the file came from (Chrome's `dl.google.com`,
/// downloaded from `dl.google.com`), is asked about: the person is shown which, and
/// says yes or no (`Action::AllowSource`). Any other is refused: one on someone
/// else's site, or one whose address the package does not say, cannot be shown to
/// the person for what it is.
fn source_allowed(found: Option<String>, announced: Option<&str>, from: &str) -> Result<Option<String>> {
    let Some(found) = found else { return Ok(None) };
    let same = |said: &str| found.is_empty() || found == said || found.ends_with(&format!(".{said}"));
    if let Some(said) = announced.filter(|said| same(said)) {
        return Ok(Some(said.to_string()));
    }
    let came_from = from.split("://").nth(1).and_then(|rest| rest.split(['/', ':']).next()).unwrap_or_default();
    if !found.is_empty() && !came_from.is_empty() && registered(&found) == registered(came_from) {
        return Err(Told::new(format!("{NAME} would add {found} as a software source."))
            .plain(format!("This would add {found} as a software source."))
            .detail(format!(
                "Its package sets up {found}, its maker's own, as a place this system installs and updates software from. Its page did not say so, so Crumpet Market asks first."
            ))
            .action(crumpet_fetch::told::Action::AllowSource(found))
            .into());
    }
    let detail = match found.is_empty() {
        true => "Its package sets up a place this system installs and updates software from. Crumpet Market installs such a package only when its page says so first.".to_string(),
        false => format!("Its package sets up {found} as a place this system installs and updates software from. Crumpet Market installs such a package only when its page says so first."),
    };
    Err(Told::new(format!("{NAME} wasn't installed: it would add a software source."))
        .plain("This wasn't installed: it would add a software source.")
        .detail(detail)
        .into())
}

/// Which package the file holds, read without the password.
pub(crate) fn read(host: &dyn Host, tool: PackageTool, path: &str) -> Result<Header> {
    let (program, args): (&str, Vec<&str>) = match tool {
        PackageTool::Apt => ("dpkg-deb", vec!["-f", path, "Package", "Version", "Architecture"]),
        PackageTool::Dnf | PackageTool::Zypper | PackageTool::RpmOstree => {
            ("rpm", vec!["-qp", "--queryformat", RPM_HEADER, path])
        }
        PackageTool::Pacman => ("pacman", vec!["-Qp", path]),
    };
    // (Not there to be run at all: the system's own tool for its packages is missing.)
    let said = host.run(program, &args).map_err(|_| missing(program))?;
    if said.code != 0 {
        // What the tool said is its own words, after a sentence of ours.
        let why = last_line(&said.stderr, &said.stdout);
        return Err(not_installed(format!("The package file could not be read. {program} said: {why}")));
    }
    let header = match tool {
        PackageTool::Apt => {
            let field = |name: &str| {
                said.stdout
                    .lines()
                    .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
                    .map(|value| value.trim().to_string())
                    .unwrap_or_default()
            };
            Header { name: field("Package"), version: field("Version"), arch: field("Architecture") }
        }
        _ => {
            // rpm may warn about the signature's key before it answers: the answer is
            // the last line.
            let line = said.stdout.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default();
            let mut words = line.split_whitespace();
            let (name, version) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            Header {
                name: name.to_string(),
                version: version.to_string(),
                arch: words.next().unwrap_or_default().to_string(),
            }
        }
    };
    // The name goes on to the package manager, as root, and into the library: only
    // a plain package name will do.
    if !plain_name(&header.name) || header.version.is_empty() {
        return Err(not_installed("The package file doesn't name a package that can be installed.".to_string()));
    }
    Ok(header)
}

/// A package's name as package managers write them, and nothing that could be read
/// as an option or a path.
pub(crate) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name.len() <= 200
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._".contains(c))
}

/// Is the package made for this computer's processor? (Offered files are chosen by
/// their names; this is what the file itself says.)
fn fits_here(host: &dyn Host, tool: PackageTool, header: &Header) -> Result<()> {
    let ok = match tool {
        // dpkg's own names (`amd64`), and those it was told this computer also runs.
        PackageTool::Apt => {
            let ask = |args: &[&str]| host.run("dpkg", args).map(|said| said.stdout).unwrap_or_default();
            let native = ask(&["--print-architecture"]);
            let foreign = ask(&["--print-foreign-architectures"]);
            header.arch == "all"
                || native.split_whitespace().chain(foreign.split_whitespace()).any(|a| a == header.arch)
        }
        // pacman refuses another processor's package itself, in its own words.
        PackageTool::Pacman => true,
        // rpm names processors as the kernel does (`x86_64`, `aarch64`).
        _ => {
            let native = std::env::consts::ARCH;
            let thirty_two = matches!(header.arch.as_str(), "i386" | "i486" | "i586" | "i686");
            header.arch == "noarch" || header.arch == native || (native == "x86_64" && thirty_two)
        }
    };
    if ok {
        return Ok(());
    }
    Err(Told::new("This package isn't made for this computer.")
        .detail(format!("It is for {} processors.", header.arch))
        .into())
}

/// What apt would do: refused if it takes anything else off the system, which
/// `apt-get -y` would do without asking. [The commands of this file were run by hand
/// on Debian 13, with ripgrep's and Lutris's packages from their releases, as the
/// person (the rehearsal and the questions) and through pkexec (the install), and
/// they answered as read here; this code itself was not run there.]
fn rehearse(host: &dyn Host, path: &str) -> Result<()> {
    let said = host.run("apt-get", &["-s", "install", path]).map_err(|_| missing("apt-get"))?;
    if said.code != 0 {
        // What it cannot resolve (a dependency this system does not have) is apt's to
        // say: all of it in the log, and its first complaint under the line. apt 3
        // follows that with a long account of its solver, whose last line is a
        // fragment ("xdg-desktop-portal-kde but it is not installable", seen with
        // Lutris's package on Debian 13).
        journal::note_said("apt's rehearsal said", &format!("{}{}", said.stdout, said.stderr)); // (not shown)
        let first = said.stderr.lines().map(str::trim).find(|line| line.starts_with("E: "));
        return Err(crate::said::not_installed("apt", first.unwrap_or(last_line(&said.stderr, &said.stdout))));
    }
    let removed = super::removed_with(&said.stdout, "");
    if removed.is_empty() {
        return Ok(());
    }
    let mut list = removed.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
    if removed.len() > 4 {
        list.push_str(", …");
    }
    Err(Told::new(format!("{NAME} wasn't installed: it would remove other software."))
        .plain("This wasn't installed: it would remove other software.")
        .detail(format!("Installing it would take these off the system: {list}"))
        .into())
}

/// zypper installs a package file only once its signature checks out, and asks
/// what to do when it cannot be checked; with nobody to answer, it gives up. The
/// way round is to tell it not to check (`--no-gpg-checks`, `--allow-unsigned-rpm`),
/// which Crumpet Market never does. So rpm is asked first, without the password,
/// and a file signed with a key this system has not been given, or not signed at
/// all, is refused in words that say why. rpm says "digests signatures OK" only
/// when there is a signature and the key that made it is known here. [Not tried on
/// openSUSE: read in rpm's own documentation of `--checksig`.]
fn signed(host: &dyn Host, path: &str) -> Result<()> {
    let said = host.run("rpm", &["--checksig", path]).map_err(|_| missing("rpm"))?;
    let answer = said.stdout.trim().rsplit(": ").next().unwrap_or_default();
    if said.code == 0 && answer.contains(RPM_VERIFIED) {
        return Ok(());
    }
    let detail = match answer.contains("signatures") || answer.contains("SIGNATURES") {
        true => "It is signed with a key this system hasn't been given, so zypper can't check it, and Crumpet Market doesn't install it with the check switched off. Its maker's site says how to add their signing key.",
        false => "It isn't signed, so zypper can't check it, and Crumpet Market doesn't install it with the check switched off.",
    };
    Err(Told::new(format!("{NAME} wasn't installed: its signature can't be checked here."))
        .plain("This wasn't installed: its signature can't be checked here.")
        .detail(detail)
        .into())
}

/// The version of `name` its package manager has installed, if it has.
pub fn installed_version(host: &dyn Host, tool: PackageTool, name: &str) -> Option<String> {
    let said = match tool {
        PackageTool::Apt => host.run("dpkg-query", &["-W", "-f", "${Status} ${Version}", name]).ok()?, // (not shown)
        PackageTool::Dnf | PackageTool::Zypper | PackageTool::RpmOstree => {
            host.run("rpm", &["-q", "--queryformat", RPM_VERSION, name]).ok()?
        }
        PackageTool::Pacman => host.run("pacman", &["-Q", name]).ok()?,
    };
    if said.code != 0 {
        return None;
    }
    let text = said.stdout.trim();
    let version = match tool {
        // "install ok installed 1.2-1": one taken off but with its settings kept is
        // "deinstall ok config-files".
        PackageTool::Apt => text.strip_prefix("install ok installed ")?, // (not shown)
        // "name 1.2-1"
        PackageTool::Pacman => text.split_whitespace().nth(1)?,
        _ => text,
    };
    (!version.is_empty() && !version.contains(' ')).then(|| version.to_string())
}

/// It could not be installed, for the reason in `detail`: a whole sentence (with a
/// tool's own words after it, where they say more).
fn not_installed(detail: String) -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail(detail)
        .action(crumpet_fetch::told::Action::TryAgain)
        .into()
}

/// The system's own tool for its packages is not there to be run.
fn missing(program: &str) -> Error {
    not_installed(format!("{program} could not be started. It reads package files on this system."))
}

fn not_there(manager: &str, name: &str) -> Error {
    Told::new(format!("{NAME} could not be installed."))
        .plain("This could not be installed.")
        .detail(format!("{manager} finished, but does not list {name} as installed."))
        .with_log()
        .into()
}

/// The last thing a tool said, where it says why it stopped.
fn last_line<'a>(stderr: &'a str, stdout: &'a str) -> &'a str {
    let last = |text: &'a str| text.lines().rev().map(str::trim).find(|line| !line.is_empty());
    last(stderr).or_else(|| last(stdout)).unwrap_or("it did not say why")
}

#[cfg(test)]
mod tests;
