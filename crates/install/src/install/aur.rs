//! Building a package from the AUR, and telling which of the ones on this computer
//! have a newer version there.
//!
//! An AUR package is a build script. Crumpet Market does what a person would do at a terminal,
//! step by step, and asks nothing on the way: it fetches the script, installs what
//! the build needs, builds the package as the person (never as administrator), and
//! installs what was built. The two installs go through the system's password prompt.
//! What the script needs from the AUR itself is built first, in the same way.
//!
//! [Run for real on Arch Linux, through the app, with the password prompt answered:
//! a package with nothing missing, one that needed a package from the system's
//! repositories, one that needed another package from the AUR, and an update of an
//! older build. Not tried: a package that asks for a signing key the person does not
//! have (it fails at the build, with makepkg's own words in the log), and a build
//! that takes a long time or a great deal of room.]

use crate::install::journal;
use crate::install::Outcome;
use crate::os::{Host, Manager, Pending};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use std::path::Path;

const AUR: &str = "https://aur.archlinux.org";
/// How deep "needs something from the AUR, which needs something from the AUR" may go.
const DEEPEST: usize = 4;
/// The steps of one build, for the bar that shows how far it is.
const STEPS: u64 = 5;

/// The packages on this computer that its repositories do not carry (so, on Arch,
/// from the AUR or built by hand), with the versions installed.
pub fn foreign(host: &dyn Host) -> Vec<(String, String)> {
    let Ok(out) = host.run("pacman", &["-Qm"]) else { return Vec::new() };
    out.stdout
        .lines()
        .filter_map(|line| {
            let (name, version) = line.trim().split_once(' ')?;
            Some((name.to_string(), version.trim().to_string()))
        })
        .collect()
}

/// Which of `installed` are older than what the AUR has now. `newest` is the AUR's
/// version of each name it knows; pacman's own `vercmp` says which of two is newer.
pub fn pending(host: &dyn Host, installed: &[(String, String)], newest: &[(String, String)]) -> Vec<Pending> {
    installed
        .iter()
        .filter_map(|(name, have)| {
            let (_, there) = newest.iter().find(|(known, _)| known == name)?;
            let older = host.run("vercmp", &[have, there]).ok()?.stdout.trim() == "-1";
            older.then(|| Pending {
                name: name.clone(),
                from: have.clone(),
                to: there.clone(),
                // pacman is what has it installed; it is only brought up to date
                // another way (see `Build`).
                manager: Manager::Pacman,
                release: None,
            })
        })
        .collect()
}

/// What a build needs, from the `.SRCINFO` beside its script: to run, to build and to
/// test, for every processor and for this one. Only what reads as a package name,
/// with a version where one is given: the file is the script writer's, and a need
/// becomes a folder's name and a word handed to pacman.
pub fn needs(srcinfo: &str, arch: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in srcinfo.lines() {
        let Some((key, value)) = line.trim().split_once(" = ") else { continue };
        let kind = key.strip_suffix(&format!("_{arch}")).unwrap_or(key);
        let (wanted, value) = (matches!(kind, "depends" | "makedepends" | "checkdepends"), value.trim()); // (not shown)
        let named = crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Aur, plain(value))
            && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+@<>=:~".contains(c)); // (not shown)
        if wanted && named && !found.iter().any(|known| known == value) {
            found.push(value.to_string());
        }
    }
    found
}

/// The packages one build script makes, from its `.SRCINFO`: most make one, some
/// several (`foo` and `foo-cli`). And of those, the ones to install for `name`: itself,
/// and what it needs of the others, for they come from this build and nowhere else.
fn made_with(srcinfo: &str, arch: &str, name: &str) -> (Vec<String>, Vec<String>) {
    let made: Vec<String> = srcinfo
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pkgname = ")) // (not shown)
        .map(|made| made.trim().to_string())
        .collect();
    let mut wanted = vec![name.to_string()];
    let mut at = 0;
    while at < wanted.len() {
        for need in needs(&section(srcinfo, &wanted[at]), arch) {
            let need = plain(&need).to_string();
            if made.contains(&need) && !wanted.contains(&need) {
                wanted.push(need);
            }
        }
        at += 1;
    }
    (made, wanted)
}

/// What a `.SRCINFO` says of one of its packages: what comes before the first of them
/// holds for all, and what stands under its own name for it alone.
fn section(srcinfo: &str, name: &str) -> String {
    let mut here = true;
    let mut said = String::new();
    for line in srcinfo.lines() {
        if let Some(made) = line.trim().strip_prefix("pkgname = ") {
            here = made.trim() == name;
        }
        if here {
            said.push_str(line);
            said.push('\n');
        }
    }
    said
}

/// "libfoo>=1.2" is the package "libfoo".
fn plain(need: &str) -> &str {
    need.split(['<', '>', '=']).next().unwrap_or(need).trim()
}

/// A package file's package: "paru-bin-2.0-1-x86_64.pkg.tar.zst" is "paru-bin".
fn package_of(file: &str) -> String {
    let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or(file);
    let mut parts: Vec<&str> = name.split('-').collect();
    parts.truncate(parts.len().saturating_sub(3));
    parts.join("-")
}

/// What pacman says of one package, installed or in a file (`-Qi`, `-Qip`).
#[derive(Default)]
struct Told {
    name: String,
    version: String,
    url: String,
    description: String,
    /// Who looks after it in the AUR, which only the AUR says.
    packager: String,
    groups: Vec<String>,
    // Each of these as pacman writes it ("glibc>=2.38").
    provides: Vec<String>,
    conflicts: Vec<String>,
    depends: Vec<String>,
    /// Another installed package needs it.
    needed: bool,
}

/// Every package in what `pacman -Qi` printed, in English.
fn told(printed: &str) -> Vec<Told> {
    let mut found: Vec<Told> = Vec::new();
    for line in printed.lines() {
        // (A line that begins with a space goes on with the one before it, in the
        // package's own words.)
        let Some((what, said)) = line.split_once(" : ").filter(|_| !line.starts_with(' ')) else { continue };
        let said = said.trim();
        if what.trim() == "Name" {
            found.push(Told { name: said.to_string(), ..Told::default() });
        }
        let Some(package) = found.last_mut() else { continue };
        let all = || match said {
            "None" => Vec::new(),
            _ => said.split_whitespace().map(str::to_string).collect::<Vec<_>>(),
        };
        match what.trim() {
            "Version" => package.version = said.to_string(),
            "URL" => package.url = said.to_string(),
            "Description" => package.description = said.to_string(),
            "Provides" => package.provides = all(),
            "Conflicts With" => package.conflicts = all(), // (not shown)
            "Depends On" => package.depends = all(),       // (not shown)
            "Groups" => package.groups = all(),
            "Required By" => package.needed = said != "None", // (not shown)
            _ => {}
        }
    }
    found
}

/// Is `package` what `wanted` asks for ("lumen", "lumen<2"), by its own name or by one it
/// provides? As pacman has it, a version is met only where one is given. Where the two
/// versions cannot be compared, yes.
fn meets(host: &dyn Host, package: &Told, wanted: &str) -> bool {
    let name = plain(wanted);
    let rest = wanted[wanted.find(['<', '>', '=']).unwrap_or(wanted.len())..].trim();
    let version = rest.trim_start_matches(['<', '>', '=']);
    let how = &rest[..rest.len() - version.len()];
    if how.is_empty() {
        return package.name == name || package.provides.iter().any(|one| plain(one) == name);
    }
    let own = (package.name == name).then_some(package.version.as_str());
    let provided = package.provides.iter().filter_map(|one| one.split_once('=')).filter(|(one, _)| *one == name);
    own.into_iter().chain(provided.map(|(_, version)| version)).any(|there| {
        let compared = host.run("vercmp", &[there, version]).ok().filter(|out| out.code == 0);
        match compared.and_then(|out| out.stdout.trim().parse::<i32>().ok()) {
            Some(order) => {
                (order < 0 && how.contains('<'))
                    || (order > 0 && how.contains('>'))
                    || (order == 0 && how.contains('='))
            }
            None => true,
        }
    })
}

impl Told {
    /// Can the two not be installed together?
    fn conflicts_with(&self, host: &dyn Host, other: &Told) -> bool {
        let one_way = |a: &Told, b: &Told| a.conflicts.iter().any(|wanted| meets(host, b, wanted));
        one_way(self, other) || one_way(other, self)
    }

    /// May this installed package make way for `chosen`? Only where it is another package of
    /// the same app that nothing else on the computer needs, the person does not hold back,
    /// and the computer does not start with.
    fn makes_way_for(&self, chosen: &Told, host: &dyn Host, http: &dyn Http, aur: &str) -> bool {
        use crumpet_fetch::merge::{known_same, same_app};
        use crumpet_fetch::model::{AppId, SourceKind};
        let id = AppId::new(SourceKind::Pacman, self.name.clone());
        // By what the AUR says of both, too: who looks after them is not in the packages.
        // (Never by what a search or a page has put on one card: that goes by names as well,
        // and "parsec" is two programs.)
        let one_app = || {
            same_app(&chosen.summary(), &self.summary())
                || known_same(&chosen.summary().id, &id)
                || known_same(&chosen.summary().id, &self.summary().id)
                || listing(http, aur, &self.name)
                    .zip(listing(http, aur, &chosen.name))
                    .is_some_and(|(one, other)| same_app(&one.summary(), &other.summary()))
        };
        !self.needed && super::remove::keeps_the_system_running(host, &id).is_none() && !held(host, self) && one_app()
    }

    fn summary(&self) -> crumpet_fetch::model::AppSummary {
        use crumpet_fetch::model::{AppId, AppSummary, SourceKind};
        let mut app = AppSummary::new(AppId::new(SourceKind::Aur, self.name.clone()), self.name.clone());
        app.homepage = self.url.clone();
        app.summary = self.description.clone();
        app.author = self.packager.clone();
        app
    }
}

/// What `pacman -Qi` or `-Qip` says, asked for in English; nothing where it fails.
fn asked(host: &dyn Host, args: &[&str]) -> Vec<Told> {
    let args = [&["LC_ALL=C", "pacman"], args].concat(); // (not shown)
    host.run("env", &args).ok().filter(|out| out.code == 0).map(|out| told(&out.stdout)).unwrap_or_default()
}

/// Does `name` fit `pattern`, as pacman's settings write it ("linux*")? A set of letters
/// ("linux\[56\]") is not read: it is taken to fit whatever the rest of it does.
fn fits(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.first(), name.first()) {
        (None, None) => true,
        (Some(b'*' | b'['), _) => (0..=name.len()).any(|at| fits(&pattern[1..], &name[at..])) || pattern[0] == b'[',
        (Some(b'?'), Some(_)) => fits(&pattern[1..], &name[1..]),
        (Some(a), Some(b)) => a == b && fits(&pattern[1..], &name[1..]),
        _ => false,
    }
}

/// Did the person tell pacman to leave this package as it is (`IgnorePkg`, `IgnoreGroup`),
/// or never to take it off (`HoldPkg`)? Where pacman's settings cannot be read, yes.
fn held(host: &dyn Host, package: &Told) -> bool {
    let set = |what: &str| -> Option<Vec<String>> {
        let out = host.run("pacman-conf", &[what]).ok().filter(|out| out.code == 0)?;
        Some(out.stdout.split_whitespace().map(str::to_string).collect())
    };
    let any = |what: &str, names: &[String]| {
        set(what).is_none_or(|held| {
            held.iter().any(|pattern| names.iter().any(|name| fits(pattern.as_bytes(), name.as_bytes())))
        })
    };
    let name = std::slice::from_ref(&package.name);
    any("IgnorePkg", name) || any("HoldPkg", name) || any("IgnoreGroup", &package.groups)
}

/// What the AUR says of one package, by its exact name.
fn told_by_the_aur(http: &dyn Http, aur: &str, name: &str) -> Option<serde_json::Value> {
    let asked = crumpet_fetch::http::url_encode(name);
    let text = http.get(&format!("{aur}/rpc/v5/info?arg[]={asked}")).ok()?; // (not shown)
    let said: serde_json::Value = serde_json::from_str(&text).ok()?;
    said["results"].as_array()?.iter().find(|one| one["Name"].as_str() == Some(name)).cloned()
}

/// The same as what pacman would say of it.
fn listing(http: &dyn Http, aur: &str, name: &str) -> Option<Told> {
    let said = told_by_the_aur(http, aur, name)?;
    let all = |what: &str| -> Vec<String> {
        said[what].as_array().into_iter().flatten().filter_map(|one| one.as_str()).map(str::to_string).collect()
    };
    let word = |what: &str| said[what].as_str().unwrap_or_default().to_string();
    Some(Told {
        name: name.to_string(),
        version: word("Version"),
        url: word("URL"),
        description: word("Description"),
        packager: word("Maintainer"),
        conflicts: all("Conflicts"),
        provides: all("Provides"),
        ..Told::default()
    })
}

/// The installed packages that cannot be here together with one of the AUR's.
#[derive(Debug, Default, PartialEq)]
pub struct InTheWay {
    pub names: Vec<String>,
    /// Do they all make way: is each another package of the same app that can go?
    pub may_go: bool,
}

/// What is in the way of the AUR's `name`, for a page to say before a long build, from what
/// the AUR says of the package (which does not say what holds for one processor only). None
/// where it or pacman does not answer: then it is not known, and a page must not say that nothing is.
/// What `names` says, once the person was told, is what `carry_out` may take away.
pub fn in_the_way(host: &dyn Host, http: &dyn Http, name: &str) -> Option<InTheWay> {
    in_the_way_of(host, http, AUR, name)
}

fn in_the_way_of(host: &dyn Host, http: &dyn Http, aur: &str, name: &str) -> Option<InTheWay> {
    let here = asked(host, &["-Qi"]);
    if here.is_empty() {
        return None;
    }
    // (An update of it takes nothing away.)
    if here.iter().any(|package| package.name == name) {
        return Some(InTheWay::default());
    }
    let chosen = listing(http, aur, name)?;
    let found: Vec<&Told> = here.iter().filter(|package| chosen.conflicts_with(host, package)).collect();
    Some(InTheWay {
        may_go: !found.is_empty() && found.iter().all(|package| package.makes_way_for(&chosen, host, http, aur)),
        names: found.iter().map(|package| package.name.clone()).collect(),
    })
}

/// The installed packages that `name`, built as `files`, takes the place of: "wowup" when
/// the person chose "wowup-bin". Only where everything in its way may make way for it (see
/// `makes_way_for`); else none, and pacman refuses and changes nothing, as it does for any conflict. Nor where
/// `name` is here already: that is an update of it, which takes nothing away. Nor where it
/// needs a package that is not here, which pacman would bring in along with it: what that
/// one is in conflict with is not known, and `--ask 4` would answer for it too.
/// [pacman's side was run on Arch in a system folder of its own, on 2026-12-29: without
/// `--ask 4` it refuses, with it the old one is taken off as the new one goes on, in one step.]
fn in_place_of(host: &dyn Host, http: &dyn Http, aur: &str, name: &str, files: &[&str]) -> Vec<String> {
    let new = asked(host, &[&["-Qip", "--"], files].concat());
    let here = asked(host, &["-Qi"]);
    let Some(chosen) = new.iter().find(|package| package.name == name) else { return Vec::new() };
    if here.iter().any(|package| package.name == name) {
        return Vec::new();
    }
    let in_the_way: Vec<&Told> = here
        .iter()
        .filter(|package| !new.iter().any(|one| one.name == package.name))
        .filter(|package| new.iter().any(|one| one.conflicts_with(host, package)))
        .collect();
    if in_the_way.is_empty() {
        return Vec::new();
    }
    let built = |need: &str| {
        new.iter().any(|one| one.name == plain(need) || one.provides.iter().any(|p| plain(p) == plain(need)))
    };
    let needs = new.iter().flat_map(|one| &one.depends).map(String::as_str).filter(|need| !built(need));
    let needs: Vec<&str> = needs.collect();
    // (`-T` prints what is missing, and ends well only where nothing is.)
    let complete = needs.is_empty()
        || host.run("pacman", &[&["-T", "--"], needs.as_slice()].concat()).is_ok_and(|out| out.code == 0);
    match complete && in_the_way.iter().all(|package| package.makes_way_for(chosen, host, http, aur)) {
        true => in_the_way.iter().map(|package| package.name.clone()).collect(),
        false => Vec::new(),
    }
}

/// Stop where `found` would be taken away for `name` and the person was not told of it.
fn only_agreed(name: &str, found: &[String], agreed: &[String]) -> Result<()> {
    let more: Vec<&str> = found.iter().filter(|one| !agreed.contains(one)).map(String::as_str).collect();
    match more.is_empty() {
        true => Ok(()),
        false => Err(Error::Unsupported(format!(
            "{name} would replace {0}, which you were not told before, so nothing was replaced. Remove {0} first if you want {name}.",
            more.join(", ")
        ))),
    }
}

pub struct Build<'a> {
    pub host: &'a dyn Host,
    pub http: &'a dyn Http,
    /// A folder of Crumpet Market's own to build in.
    pub work: &'a Path,
    /// The program that asks for the password and runs a command as administrator.
    pub elevate: &'a str,
    /// The AUR's address; another one in tests.
    pub aur: &'a str,
    /// This computer's processor, as pacman names it ("x86_64").
    pub arch: &'a str,
}

/// Build and install the package an install plan names, on the computer `host` is.
/// `agreed`: the installed packages the person was told it takes the place of (see
/// `in_the_way`); none for an update. Nothing else is taken away: where something else would
/// have to go, it stops and says so, before the build where the AUR tells.
pub fn carry_out(
    host: &dyn Host,
    http: &dyn Http,
    dirs: &crate::install::Dirs,
    name: &str,
    agreed: &[String],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let elevate = dirs.elevate.to_string_lossy();
    let work = dirs.cache.join("aur");
    let replaced = Build::on(host, http, &work, &elevate).package(name, agreed, keep_going)?;
    Ok(Outcome {
        message: match replaced.is_empty() {
            true => "Built and installed.".to_string(),
            false => format!("Built and installed, in place of {}.", replaced.join(", ")),
        },
        file: None,
        store_managed: false,
        flatpak_app: None,
        package: None,
        source: None,
    })
}

impl<'a> Build<'a> {
    pub fn on(host: &'a dyn Host, http: &'a dyn Http, work: &'a Path, elevate: &'a str) -> Build<'a> {
        Build { host, http, work, elevate, aur: AUR, arch: std::env::consts::ARCH }
    }

    /// Build `name` and install it. `keep_going` is told how far it is, and stops the
    /// build between steps by answering no.
    ///
    /// Not on a system that is behind its own package lists: what the build needs would
    /// be brought in at versions made for libraries this system does not have yet (see
    /// `os::lists_ahead`), and what is built would be made against that mixture.
    ///
    /// Says which installed packages it took the place of, which are never others than
    /// `agreed` (see `carry_out`).
    pub fn package(
        &self,
        name: &str,
        agreed: &[String],
        keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<Vec<String>> {
        if !crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Aur, name) {
            return Err(Error::NotFound(format!("\"{name}\" is not an AUR package name")));
        }
        if crate::os::lists_ahead(self.host) {
            return Err(crate::said::update_first());
        }
        if let Some(found) = in_the_way_of(self.host, self.http, self.aur, name).filter(|found| found.may_go) {
            only_agreed(name, &found.names, agreed)?;
        }
        let mut replaced = Vec::new();
        self.one(name, Some((agreed, &mut replaced)), &mut vec![name.to_string()], keep_going)?;
        Ok(replaced)
    }

    /// The name the AUR keeps the build script of `name` under: another package's where
    /// one script makes several. Its own where the AUR does not say.
    fn base_of(&self, name: &str) -> String {
        told_by_the_aur(self.http, self.aur, name)
            .and_then(|said| said["PackageBase"].as_str().map(str::to_string))
            .filter(|base| crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Aur, base))
            .unwrap_or_else(|| name.to_string())
    }

    /// `chosen`: what the person agreed to lose for it, and where to put what went. None for
    /// a package that is only needed by another.
    fn one(
        &self,
        name: &str,
        chosen: Option<(&[String], &mut Vec<String>)>,
        chain: &mut Vec<String>,
        keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<()> {
        let mut step = |done: u64| match keep_going(done, Some(STEPS)) {
            true => Ok(()),
            false => Err(Error::Cancelled),
        };
        // 1. The build script, as the AUR hands it out: one archive, unpacked into a
        //    folder named after it.
        step(0)?;
        // A name that is a package's and nothing else: the folder it is built in is
        // emptied first, and must be one of Crumpet Market's own.
        let base = self.base_of(name);
        let folder = self.work.join(&base);
        if !crumpet_fetch::model::valid_key(crumpet_fetch::model::SourceKind::Aur, name)
            || folder.parent() != Some(self.work)
        {
            return Err(Error::NotFound(format!("\"{name}\" is not an AUR package name")));
        }
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(self.work)?;
        let archive = self.work.join(format!("{base}.tar.gz"));
        let from = format!("{}/cgit/aur.git/snapshot/{base}.tar.gz", self.aur);
        journal::note(format!("Fetching the build script from {from}"));
        let dir = folder.to_string_lossy().into_owned();
        let (packed, work) = (archive.to_string_lossy().into_owned(), self.work.to_string_lossy().into_owned());
        // The AUR makes the archive when it is first asked for, and now and then
        // hands over an empty one while it does: asked once more, a moment later.
        let mut unpacked = false;
        for attempt in 0..2 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            self.http
                .download(&from, &archive, &mut |_, _| true)
                .map_err(|e| Error::Unsupported(format!("The build script for {name} could not be fetched. {e}")))?;
            unpacked = self.host.run("tar", &["-xzf", &packed, "-C", &work]).is_ok_and(|out| out.code == 0);
            if unpacked {
                break;
            }
        }
        if !unpacked {
            return Err(Error::Unsupported(format!("The build script for {name} could not be unpacked.")));
        }
        // 2. What the build needs and this computer lacks.
        step(1)?;
        let srcinfo = self.host.read(&format!("{dir}/.SRCINFO")).unwrap_or_default();
        // (Not what only the script's other packages need, nor what the script itself
        // makes: that is there once it is built.)
        let (made, wanted) = made_with(&srcinfo, self.arch, name);
        let mut all: Vec<String> = Vec::new();
        for need in wanted.iter().flat_map(|wanted| needs(&section(&srcinfo, wanted), self.arch)) {
            if !made.iter().any(|made| made == plain(&need)) && !all.contains(&need) {
                all.push(need);
            }
        }
        // "--" before the names: none of them is ever read as an option.
        let mut asked = vec!["-T", "--"];
        asked.extend(all.iter().map(String::as_str));
        let lacking: Vec<String> = match all.is_empty() {
            true => Vec::new(),
            false => self.host.run("pacman", &asked)?.stdout.lines().map(|l| l.trim().to_string()).collect(),
        };
        let mut from_system: Vec<&str> = Vec::new();
        for need in lacking.iter().filter(|need| !need.is_empty()) {
            // In the system's repositories, under this name or as something that provides it?
            let listed =
                self.host.run("pacman", &["-Sp", "--print-format", "%n", "--", need]).is_ok_and(|out| out.code == 0);
            if listed {
                from_system.push(need);
                continue;
            }
            // Else it is the AUR's too, and is built first.
            let other = plain(need).to_string();
            if chain.len() >= DEEPEST || chain.contains(&other) {
                return Err(Error::Unsupported(format!(
                    "{name} needs {other}, which could not be found for this computer."
                )));
            }
            journal::note(format!("{name} needs {other}, which is also from the AUR. Building that first."));
            chain.push(other.clone());
            self.one(&other, None, chain, &mut |_, _| keep_going(1, Some(STEPS)))?;
            chain.pop();
        }
        let mut step = |done: u64| match keep_going(done, Some(STEPS)) {
            true => Ok(()),
            false => Err(Error::Cancelled),
        };
        if !from_system.is_empty() {
            journal::note(format!("Installing what the build needs: {}", from_system.join(", ")));
            let mut args = vec!["pacman", "-S", "--asdeps", "--needed", "--noconfirm", "--"];
            args.extend(from_system.iter().copied());
            self.as_administrator(&args, &format!("What {name} needs could not be installed."))?;
        }
        // 3. The build, as the person: makepkg refuses to run as administrator.
        step(2)?;
        journal::note(format!("Building {name}. This can take a while."));
        let out = format!("PKGDEST={dir}");
        // What the build says is kept in the log, and looked over for the one
        // failure that has a plain reason: a signature by a key not known here.
        let mut unknown_key = None;
        let built = self.host.stream("env", &["-C", &dir, &out, "makepkg", "-f", "--noconfirm"], &mut |line| {
            journal::note(line);
            // "... FAILED (unknown public key 3FEF9748469ADBE15DA7CA80AC2D62742012EA22)"
            let unknown = "unknown public key "; // (not shown)
            if let Some((_, rest)) = line.split_once(unknown) {
                // (not shown)
                let key: String = rest.chars().take_while(char::is_ascii_hexdigit).take(40).collect();
                unknown_key = Some(key);
            }
        })?;
        if built != 0 {
            use crumpet_fetch::told::{Action, Told};
            return Err(match unknown_key {
                Some(key) => Told::new(format!(
                    "{name} could not be built: its files are signed with a key this computer doesn't know."
                ))
                .detail(format!(
                    "Key {key}. Crumpet Market adds no signing keys by itself. The package's page on the AUR usually says how to add it."
                ))
                .action(Action::OpenAddress(format!("https://aur.archlinux.org/packages/{name}")))
                .with_log(),
                None => Told::new(format!("{name} could not be built.")).action(Action::TryAgain).with_log(),
            }
            .into());
        }
        // 4. What it made. One script can make several packages; only the one asked for
        //    is installed, with those of the others it needs. Where that one was not made,
        //    another in its place would be something the person did not ask for.
        step(3)?;
        let listed = self.host.run("env", &["-C", &dir, &out, "makepkg", "--packagelist"])?.stdout;
        let all: Vec<&str> = listed.lines().map(str::trim).filter(|file| !file.is_empty()).collect();
        let files: Vec<&str> = all.iter().copied().filter(|file| wanted.contains(&package_of(file))).collect();
        if !files.iter().any(|file| package_of(file) == name) {
            return Err(Error::Unsupported(format!("Building {name} made no package to install.")));
        }
        // 5. Installing it.
        step(4)?;
        journal::note(format!("Installing {}", files.join(", ")));
        let mut args = vec!["pacman", "-U", "--noconfirm"];
        if chosen.is_none() {
            args.push("--asdeps");
        }
        // Another package of the same app makes way for it: with nobody to answer, pacman
        // would refuse. (4 is its question whether to take the one in conflict away; it is
        // asked that one alone, and all else is answered as before.)
        let making_way = match &chosen {
            Some((agreed, _)) => {
                let found = in_place_of(self.host, self.http, self.aur, name, &files);
                only_agreed(name, &found, agreed)?;
                found
            }
            None => Vec::new(),
        };
        let all = || -> Vec<String> {
            let out = self.host.run("pacman", &["-Qq"]).ok().filter(|out| out.code == 0);
            out.map(|out| out.stdout.lines().map(str::to_string).collect()).unwrap_or_default()
        };
        let before = if making_way.is_empty() { Vec::new() } else { all() };
        if !making_way.is_empty() {
            journal::note(format!("It takes the place of {}", making_way.join(", "))); // (not shown)
            args.extend(["--ask", "4"]);
        }
        args.push("--");
        args.extend(files.iter().copied());
        self.as_administrator(&args, &format!("{name} was built, but could not be installed."))?;
        if let Some((_, replaced)) = chosen {
            // What is said to be gone is what is gone, whatever was meant to go.
            let after = if making_way.is_empty() { Vec::new() } else { all() };
            *replaced = match before.is_empty() || after.is_empty() {
                true => making_way,
                false => before.into_iter().filter(|one| !after.contains(one)).collect(),
            };
        }
        let _ = std::fs::remove_dir_all(&folder);
        // (Whoever stops it now is too late: it is done, and said to be.)
        let _ = step(5);
        Ok(())
    }

    /// Run a command through the password prompt. Turning the prompt away is the
    /// person saying no, not a failure.
    fn as_administrator(&self, args: &[&str], failed: &str) -> Result<()> {
        match self.host.stream(self.elevate, args, &mut |line| journal::note(line))? {
            0 => Ok(()),
            // pkexec: 126 when the person dismissed the prompt, 127 when not allowed.
            126 | 127 => Err(Error::Cancelled),
            _ => Err(Error::Unsupported(format!("{failed} The install log shows what pacman said."))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::FakeHost;

    /// An AUR that hands out any build script asked for, as an empty file.
    struct Hands;
    impl Http for Hands {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::write(dest, "")?;
            Ok(String::new())
        }
    }

    fn work(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bilby-aur-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn packages_older_than_the_aurs_have_an_update_waiting() {
        let host = FakeHost::default()
            .command("pacman -Qm", 0, "paru-bin 2.0.3-1\nlumen-bin 0.19.2-1\nmine 1-1\n")
            .command("vercmp 2.0.3-1 2.0.4-1", 0, "-1\n")
            .command("vercmp 0.19.2-1 0.19.2-1", 0, "0\n");
        let have = foreign(&host);
        assert_eq!(have.len(), 3);
        let there = [("paru-bin", "2.0.4-1"), ("lumen-bin", "0.19.2-1")].map(|(n, v)| (n.to_string(), v.to_string()));
        // One is older; one is the same; one the AUR has never heard of.
        let waiting = pending(&host, &have, &there);
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (waiting[0].name.as_str(), waiting[0].from.as_str(), waiting[0].to.as_str()),
            ("paru-bin", "2.0.3-1", "2.0.4-1")
        );
    }

    #[test]
    fn what_a_build_needs_is_read_for_this_processor() {
        let srcinfo = "pkgbase = lumen\n\tdepends = gtk4\n\tdepends = libfoo>=1.2\n\tmakedepends = cargo\n\tdepends_x86_64 = lib32-thing\n\tdepends_aarch64 = other\n\toptdepends = extras: more\n\npkgname = lumen\n\tdepends = gtk4\n";
        assert_eq!(needs(srcinfo, "x86_64"), ["gtk4", "libfoo>=1.2", "cargo", "lib32-thing"]);
        assert_eq!(plain("libfoo>=1.2"), "libfoo");
        // A script's writer cannot name a folder outside Crumpet Market's, nor an option.
        let hostile = "depends = ../../../.config\ndepends = /home\ndepends = .hidden\ndepends = $(rm -rf ~)\ndepends = foo bar\nmakedepends = python>=3:3.12-1\n";
        assert_eq!(needs(hostile, "x86_64"), ["python>=3:3.12-1"]);
        assert_eq!(package_of("/w/lumen/paru-bin-2.0.4-1-x86_64.pkg.tar.zst"), "paru-bin");
    }

    // (The commands are compared as written, with the paths of a Unix system: the
    // only kind this ever runs on.)
    #[cfg(unix)]
    #[test]
    fn a_package_is_fetched_built_and_installed_without_a_question() {
        let dir = work("build");
        let at = |rest: &str| format!("{}/{rest}", dir.display());
        let host = FakeHost::default()
            .command(&format!("tar -xzf {} -C {}", at("lumen.tar.gz"), dir.display()), 0, "")
            .file(&at("lumen/.SRCINFO"), "depends = gtk4\nmakedepends = cargo\n")
            // gtk4 is here already; cargo is not, and the repositories have it.
            .command("pacman -T -- gtk4 cargo", 127, "cargo\n")
            .command("pacman -Sp --print-format %n -- cargo", 0, "rust\n")
            .command(
                &format!("env -C {0} PKGDEST={0} makepkg --packagelist", at("lumen")),
                0,
                &format!(
                    "{0}\n{1}\n",
                    at("lumen/lumen-1.0-1-x86_64.pkg.tar.zst"),
                    at("lumen/lumen-debug-1.0-1-x86_64.pkg.tar.zst")
                ),
            );
        let mut steps = Vec::new();
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        build
            .package("lumen", &[], &mut |done, _| {
                steps.push(done);
                true
            })
            .unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            [
                "pkexec pacman -S --asdeps --needed --noconfirm -- cargo".to_string(),
                format!("env -C {0} PKGDEST={0} makepkg -f --noconfirm", at("lumen")),
                format!("pkexec pacman -U --noconfirm -- {}", at("lumen/lumen-1.0-1-x86_64.pkg.tar.zst")),
            ],
            "the build itself is never run as administrator, and the debug package is left"
        );
        assert_eq!(steps, [0, 1, 2, 3, 4, 5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What pacman says of a package, as it prints it.
    fn printed(name: &str, provides: &str, conflicts: &str, needed_by: &str) -> String {
        format!(
            "Name            : {name}\nVersion         : 1.0-1\nDescription     : Dims the lights\nURL             : https://lumen.example\nProvides        : {provides}\nDepends On      : gtk4  glibc>=2.38\nRequired By     : {needed_by}\nConflicts With  : {conflicts}\nReplaces        : None\n\n"
        )
    }

    /// The AUR's answer: these words for the package it is asked for, none for any other.
    struct Says(&'static str, String);
    impl Http for Says {
        fn get(&self, url: &str) -> Result<String> {
            match url.rsplit_once('=').unwrap().1 == self.0 {
                true => Ok(self.1.clone()),
                false => Err(Error::NotFound(url.to_string())),
            }
        }
        fn download(&self, url: &str, dest: &Path, keep: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Hands.download(url, dest, keep)
        }
    }

    /// `lumen-bin`, in version 1.0-1 and of the same project as `printed`'s.
    fn says(provides: &str, conflicts: &str) -> Says {
        let list = |all: &str| all.split_whitespace().map(|one| format!("\"{one}\"")).collect::<Vec<_>>().join(",");
        let (provides, conflicts) = (list(provides), list(conflicts));
        Says(
            "lumen-bin",
            format!(
                r#"{{"results":[{{"Name":"lumen-bin","Version":"1.0-1","URL":"https://lumen.example","Description":"Dims the lights","Provides":[{provides}],"Conflicts":[{conflicts}]}}]}}"#
            ),
        )
    }

    const BIN: &str = "/w/lumen-bin-1.0-1-any.pkg.tar.zst";
    const FREE: [&str; 3] = ["", "", "pacman\nglibc\n"];

    /// A computer with the packages `here` on it, and `new` just built. `held`: pacman's
    /// IgnorePkg, IgnoreGroup and HoldPkg; where there are none they cannot be read.
    fn computer(new: &str, files: &[&str], here: &str, held: &[&str]) -> FakeHost {
        let mut host = FakeHost::default()
            .command(&format!("env LC_ALL=C pacman -Qip -- {}", files.join(" ")), 0, new)
            .command("env LC_ALL=C pacman -Qi", 0, here)
            .command("vercmp 1.0-1 2", 0, "-1\n")
            .command("vercmp 3.0-1 2", 0, "1\n")
            .command("vercmp 2 2", 0, "0\n");
        for times in 1..=files.len() {
            let needs = ["gtk4 glibc>=2.38"].repeat(times).join(" ");
            host = host.command(&format!("pacman -T -- {needs}"), 0, "");
        }
        for (what, held) in ["IgnorePkg", "IgnoreGroup", "HoldPkg"].iter().zip(held) {
            host = host.command(&format!("pacman-conf {what}"), 0, held);
        }
        host
    }

    /// What goes for `lumen-bin`, once it is built. What a page says before must be the same.
    fn goes(provides: &str, conflicts: &str, here: &str, held: &[&str]) -> String {
        let list = |all: &str| if all.is_empty() { "None".to_string() } else { all.to_string() };
        let new = printed("lumen-bin", &list(provides), &list(conflicts), "None");
        let host = computer(&new, &[BIN], here, held);
        let gone = in_place_of(&host, &Hands, AUR, "lumen-bin", &[BIN]).join(" ");
        let before = in_the_way(&host, &says(provides, conflicts), "lumen-bin").unwrap();
        assert_eq!(if before.may_go { before.names.join(" ") } else { String::new() }, gone, "{here}");
        gone
    }

    /// Choosing another package of an app that is here puts it in the other's place; with
    /// anything else in its way, or something that needs the other, pacman is left to refuse.
    #[test]
    fn another_package_of_the_same_app_makes_way_and_nothing_else_does() {
        let ask = |here: &str| goes("lumen=1.0", "lumen", here, &FREE);
        let gtk = printed("gtk4", "libgtk-4.so=1-64", "None", "lumen");
        let lumen = printed("lumen", "None", "None", "None");
        let dimmer = |provides: &str, conflicts: &str| {
            format!("{lumen}{}", printed("dimmer", provides, conflicts, "None").replace("lumen.example", "dim.example"))
        };
        assert_eq!(ask(&format!("{gtk}{lumen}")), "lumen");
        assert_eq!(ask(&gtk), "", "nothing is in its way");
        // Something else needs it: a system's parts are never pulled from under it.
        assert_eq!(ask(&format!("{gtk}{}", printed("lumen", "None", "None", "desk-plugins"))), "");
        // A package's own words are not taken for another package.
        let odd = printed("lumen", "None", "None", "desk")
            .replace("Required By", "Optional Deps   : a\n                  Name : harmless\nRequired By");
        assert_eq!(ask(&odd), "");
        // Another app is in its way too, by its own word or for what it provides.
        let another = |here: &str| {
            here.replace(
                "Description     : Dims the lights\nURL             : https://dim",
                "Description     : Bakes bread\nURL             : https://dim",
            )
        };
        assert_eq!(ask(&another(&dimmer("None", "None"))), "lumen", "it is in nothing's way");
        assert_eq!(ask(&another(&dimmer("None", "lumen-bin"))), "");
        assert_eq!(ask(&another(&dimmer("lumen", "None"))), "");
        // Or by a version, or a version of what it provides.
        assert_eq!(goes("", "lumen dimmer<2", &another(&dimmer("None", "None")), &FREE), "");
        assert_eq!(goes("", "lumen lamp-core", &another(&dimmer("lamp-core=2", "None")), &FREE), "");
        // It is here itself: an update.
        assert_eq!(ask(&format!("{}{lumen}", printed("lumen-bin", "lumen", "lumen", "None"))), "");
        // Another app is in the way of a package that is built along with it.
        let libs = "/w/lumen-bin-libs-1.0-1-any.pkg.tar.zst";
        let new = printed("lumen-bin", "None", "lumen", "None") + &printed("lumen-bin-libs", "None", "dimmer", "None");
        let host = computer(&new, &[BIN, libs], &another(&dimmer("None", "None")), &FREE);
        assert!(in_place_of(&host, &Hands, AUR, "lumen-bin", &[BIN, libs]).is_empty());
        // It needs something that is not here, which may be in conflict with something else.
        let host = computer(&printed("lumen-bin", "None", "lumen", "None"), &[BIN], &lumen, &FREE);
        assert_eq!(in_place_of(&host, &Hands, AUR, "lumen-bin", &[BIN]), ["lumen"]);
        let host = host.command("pacman -T -- gtk4 glibc>=2.38", 127, "gtk4\n");
        assert!(in_place_of(&host, &Hands, AUR, "lumen-bin", &[BIN]).is_empty());
    }

    /// What the person told pacman to leave as it is stays, however they wrote it.
    #[test]
    fn a_package_the_person_holds_never_makes_way() {
        let lumen = printed("lumen", "None", "None", "None").replace("Provides", "Groups          : lamps\nProvides");
        let with = |held: &[&str]| goes("", "lumen", &lumen, held);
        assert_eq!(with(&["", "", ""]), "lumen");
        for held in ["lumen\n", "linux\nlum*\n", "lume?\n", "l[aeu]men\n"] {
            assert_eq!(with(&[held, "", ""]), "", "{held}");
            assert_eq!(with(&["", "", held]), "", "never to be taken off: {held}");
        }
        assert_eq!(with(&["lumen-*\nlume\nlumen??\n", "desk\n", "pacman\n"]), "lumen");
        assert_eq!(with(&["", "lamps\n", ""]), "", "one of a group that is held");
        assert_eq!(with(&[]), "", "where the settings cannot be read, all may be held");
    }

    /// A conflict with some versions only is one where such a version is here.
    #[test]
    fn a_conflict_with_other_versions_takes_nothing_away() {
        let lumen =
            |version: &str| printed("lumen", "None", "None", "None").replace(": 1.0-1", &format!(": {version}"));
        for (version, conflict, gone) in [
            ("1.0-1", "lumen<2", "lumen"),
            ("3.0-1", "lumen<2", ""),
            ("2", "lumen<2", ""),
            ("2", "lumen<=2", "lumen"),
            ("2", "lumen=2", "lumen"),
            ("3.0-1", "lumen=2", ""),
            ("3.0-1", "lumen>=2", "lumen"),
            ("1.0-1", "lumen>2", ""),
            ("not known", "lumen<2", "lumen"),
        ] {
            assert_eq!(goes("", conflict, &lumen(version), &FREE), gone, "{version} and {conflict}");
        }
        // The other way round, and by what one provides: a version is met only by a version.
        let here = |conflicts: &str| printed("lumen", "None", conflicts, "None");
        assert_eq!(goes("", "", &here("lumen-bin<2"), &FREE), "lumen");
        assert_eq!(goes("", "", &here("lumen-bin>2"), &FREE), "");
        assert_eq!(goes("lamp=3.0-1", "", &here("lamp>2"), &FREE), "lumen");
        assert_eq!(goes("lamp=3.0-1", "", &here("lamp<2"), &FREE), "");
        assert_eq!(goes("lamp", "", &here("lamp<2"), &FREE), "");
    }

    /// What the computer starts with is not taken away, for any package.
    #[test]
    fn what_the_computer_starts_with_never_makes_way() {
        for (name, aur, starts) in
            [("linux-lumen", "linux-lumen-git", true), ("grub", "grub-git", true), ("lumen", "lumen-git", false)]
        {
            let new = printed(aur, "None", name, "None");
            let host = computer(&new, &[BIN], &printed(name, "None", "None", "None"), &FREE)
                .file("/proc/sys/kernel/osrelease", "6.1-lumen\n")
                .file("/usr/lib/modules/6.1-lumen/pkgbase", "linux-lumen\n");
            assert_eq!(in_place_of(&host, &Hands, AUR, aur, &[BIN]).is_empty(), starts, "{name}");
            let said = Says(aur, says("", name).1.replace("\"lumen-bin\"", &format!("\"{aur}\"")));
            let before = in_the_way(&host, &said, aur).unwrap();
            assert_eq!((before.names, before.may_go), (vec![name.to_string()], !starts), "it is still in the way");
        }
    }

    /// One of the system's own packages makes way too, where more than a name says that it is
    /// the same app: a search has put both on one card for the name alone.
    #[test]
    fn a_package_of_the_systems_makes_way_for_the_same_app_from_the_aur() {
        use crumpet_fetch::model::{AppId, AppSummary, SourceKind};
        let elsewhere = |name: &str| {
            let other = printed(name, "None", "None", "None").replace("lumen.example", "elsewhere.example");
            other.replace("Dims the lights", "Another thing altogether")
        };
        for (own, aur, gone) in [("dbeaver", "dbeaver-ce-bin", true), ("parsec", "parsec-bin", false)] {
            let found = [(SourceKind::Pacman, own), (SourceKind::Aur, own), (SourceKind::Aur, aur)];
            crumpet_fetch::merge::remember(
                &found.map(|(source, name)| AppSummary::new(AppId::new(source, name), name)),
            );
            let known = crumpet_fetch::merge::sources_of(&format!("aur:{aur}"));
            assert!(known.iter().any(|one| one.id == format!("pacman:{own}")), "{own} is on the same card");
            let host = computer(&printed(aur, "None", own, "None"), &[BIN], &elsewhere(own), &FREE);
            assert_eq!(!in_place_of(&host, &Hands, AUR, aur, &[BIN]).is_empty(), gone, "{own}");
        }
    }

    /// Two packages that agree on nothing but their name are one app where one person looks
    /// after both in the AUR, which only the AUR says.
    #[test]
    fn a_package_of_the_same_packagers_makes_way() {
        struct Both(&'static str);
        impl Http for Both {
            fn get(&self, url: &str) -> Result<String> {
                Ok(match url.rsplit_once('=').unwrap().1 {
                    "lumen" => format!(r#"{{"results":[{{"Name":"lumen","Maintainer":{}}}]}}"#, self.0),
                    _ => r#"{"results":[{"Name":"lumen-bin","Maintainer":"ada","Conflicts":["lumen"]}]}"#.to_string(),
                })
            }
            fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                unreachable!()
            }
        }
        let here = printed("lumen", "None", "None", "None").replace("lumen.example", "elsewhere.example");
        let here = here.replace("Dims the lights", "Another thing altogether");
        let host = computer(&printed("lumen-bin", "None", "lumen", "None"), &[BIN], &here, &FREE);
        for (packager, gone) in [("\"ada\"", true), ("\"bo\"", false), ("null", false)] {
            let http = Both(packager);
            assert_eq!(!in_place_of(&host, &http, AUR, "lumen-bin", &[BIN]).is_empty(), gone, "{packager}");
            assert_eq!(in_the_way(&host, &http, "lumen-bin").unwrap().may_go, gone, "{packager}");
        }
        assert!(in_place_of(&host, &Hands, AUR, "lumen-bin", &[BIN]).is_empty(), "the AUR does not answer");
    }

    /// Where the AUR does not answer, or with something that makes no sense, it is not known
    /// what makes way, which is not the same as nothing.
    #[test]
    fn what_makes_way_is_not_known_without_the_aurs_answer() {
        let host = computer("", &[BIN], &printed("lumen", "None", "None", "None"), &FREE);
        for odd in ["[]", "5", "\"x\"", "{}", "{\"results\":5}", "{\"results\":[{\"Name\":\"lumen\"}]}", ""] {
            assert_eq!(in_the_way(&host, &Says("lumen-bin", odd.to_string()), "lumen-bin"), None, "{odd}");
        }
        assert_eq!(in_the_way(&host, &Hands, "lumen-bin"), None);
        assert_eq!(in_the_way(&FakeHost::default(), &says("", ""), "lumen-bin"), None, "nor without pacman's");
        assert_eq!(in_the_way(&host, &says("", ""), "lumen-bin"), Some(InTheWay::default()));
    }

    /// The whole of it, as an app asks for it: the other goes where the person was told, and
    /// nothing does where they were not, before the build or, where the AUR did not say, after.
    #[cfg(unix)]
    #[test]
    fn the_chosen_package_is_installed_in_the_others_place_only_as_agreed() {
        let cache = work("instead");
        let dir = cache.join("aur");
        let file = format!("{}/lumen-bin/lumen-bin-1.0-1-any.pkg.tar.zst", dir.display());
        let dirs = crate::install::Dirs {
            cache: cache.clone(),
            elevate: "pkexec".into(),
            ..crate::install::Dirs::for_current_user()
        };
        let new = printed("lumen-bin", "lumen", "lumen", "None");
        let host = |here: &str| {
            computer(&new, &[&file], here, &FREE)
                .command(&format!("tar -xzf {0}/lumen-bin.tar.gz -C {0}", dir.display()), 0, "")
                .command(
                    &format!("env -C {0}/lumen-bin PKGDEST={0}/lumen-bin makepkg --packagelist", dir.display()),
                    0,
                    &file,
                )
        };
        let lumen = printed("lumen", "None", "None", "None");
        let agreed = ["lumen".to_string()];
        let known = says("lumen", "lumen");
        let whole = |host: &FakeHost, http: &dyn Http, agreed: &[String]| {
            let done = carry_out(host, http, &dirs, "lumen-bin", agreed, &mut |_, _| true);
            (done.map(|done| done.message).map_err(|e| e.to_string()), host.streamed.lock().unwrap().clone())
        };
        let (said, ran) = whole(&host(&lumen), &known, &agreed);
        assert_eq!(said.unwrap(), "Built and installed, in place of lumen.");
        assert_eq!(ran[1..], [format!("pkexec pacman -U --noconfirm --ask 4 -- {file}")]);
        // What is said to be gone is what went, whatever was meant to.
        let more = host(&lumen).command("pacman -Qq", 0, "gtk4\nlumen\nlumen-extras\n").then(
            "pacman -Qq",
            0,
            "gtk4\nlumen-bin\n",
        );
        assert_eq!(whole(&more, &known, &agreed).0.unwrap(), "Built and installed, in place of lumen, lumen-extras.");
        // Not told: it stops before the build, or before anything goes where only what was
        // built tells.
        let refused = "lumen-bin would replace lumen, which you were not told before, so nothing was replaced. Remove lumen first if you want lumen-bin.";
        assert_eq!(whole(&host(&lumen), &known, &[]), (Err(refused.to_string()), vec![]));
        for http in [&says("", "") as &dyn Http, &Hands] {
            let (said, ran) = whole(&host(&lumen), http, &["lumen-cf".to_string()]);
            assert_eq!((said, ran.len()), (Err(refused.to_string()), 1), "only the build ran");
        }
        // An update, with nothing in its way: installed as any other.
        let here = printed("lumen-bin", "lumen", "lumen", "None");
        let (said, ran) = whole(&host(&here), &known, &[]);
        assert_eq!(said.unwrap(), "Built and installed.");
        assert_eq!(ran[1..], [format!("pkexec pacman -U --noconfirm -- {file}")]);
        // Stopped when pacman is done: what was done is said.
        let late = carry_out(&host(&lumen), &known, &dirs, "lumen-bin", &agreed, &mut |done, _| done < 5);
        assert_eq!(late.unwrap().message, "Built and installed, in place of lumen.");
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// The AUR's answer for `foo-cli`, which the script of `foo` makes.
    struct Shared;
    impl Http for Shared {
        fn get(&self, url: &str) -> Result<String> {
            assert_eq!(url, "https://aur.test/rpc/v5/info?arg[]=foo-cli");
            Ok(r#"{"results":[{"Name":"foo-cli","PackageBase":"foo"}]}"#.to_string())
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            assert_eq!(url, "https://aur.test/cgit/aur.git/snapshot/foo.tar.gz");
            std::fs::write(dest, "")?;
            Ok(String::new())
        }
    }

    /// One script makes `foo`, `foo-cli` (which needs `foo-libs`), `foo-libs` and
    /// `foo-gtk`: only what was asked for is installed, and what that needs.
    #[cfg(unix)]
    #[test]
    fn of_several_packages_one_script_makes_the_one_asked_for_is_installed() {
        let dir = work("shared");
        let at = |rest: &str| format!("{}/{rest}", dir.display());
        let srcinfo = "pkgbase = foo\n\tmakedepends = cargo\n\npkgname = foo\n\tdepends = foo-gtk\n\npkgname = foo-cli\n\tdepends = foo-libs=1.0\n\npkgname = foo-libs\n\npkgname = foo-gtk\n\tdepends = gtk4\n";
        let host = |makes: &[&str]| {
            let files: String = makes.iter().map(|name| at(&format!("foo/{name}-1.0-1-any.pkg.tar.zst\n"))).collect();
            FakeHost::default()
                .command(&format!("tar -xzf {} -C {}", at("foo.tar.gz"), dir.display()), 0, "")
                .file(&at("foo/.SRCINFO"), srcinfo)
                // Not gtk4, which only another of its packages needs, nor its own.
                .command("pacman -T -- cargo", 0, "")
                .command(&format!("env -C {0} PKGDEST={0} makepkg --packagelist", at("foo")), 0, &files)
        };
        let run = |host: &FakeHost| {
            let build =
                Build { host, http: &Shared, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
            build.package("foo-cli", &[], &mut |_, _| true).map(|_| ())
        };
        let whole = host(&["foo", "foo-cli", "foo-libs", "foo-gtk"]);
        run(&whole).unwrap();
        assert_eq!(
            whole.streamed.lock().unwrap()[1],
            format!(
                "pkexec pacman -U --noconfirm -- {} {}",
                at("foo/foo-cli-1.0-1-any.pkg.tar.zst"),
                at("foo/foo-libs-1.0-1-any.pkg.tar.zst")
            )
        );
        // Not made after all: said, and nothing else is installed in its place.
        let without = host(&["foo", "foo-debug"]);
        assert!(run(&without).unwrap_err().to_string().contains("foo-cli made no package"));
        assert_eq!(without.streamed.lock().unwrap().len(), 1, "only the build ran");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With the package lists newer than the system, nothing is fetched, built or
    /// brought in: the system is updated first.
    #[test]
    fn nothing_is_built_on_a_system_that_is_behind_its_package_lists() {
        let dir = work("behind");
        let host = FakeHost::default().command("pacman -Qu", 0, "libz9 1-1 -> 2-1\n");
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &[], &mut |_, _| true).unwrap_err().to_string();
        assert_eq!(said, crate::said::update_first().to_string());
        assert!(!dir.exists() && host.streamed.lock().unwrap().is_empty());
    }

    // (The commands are compared as written, with the paths of a Unix system: the
    // only kind this ever runs on.)
    #[cfg(unix)]
    #[test]
    fn stopping_or_a_failed_build_installs_nothing() {
        let dir = work("stop");
        let at = |rest: &str| format!("{}/{rest}", dir.display());
        let tar = format!("tar -xzf {} -C {}", at("lumen.tar.gz"), dir.display());
        // Stopped before the build: nothing was run at all.
        let host = FakeHost::default().command(&tar, 0, "");
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        assert!(matches!(build.package("lumen", &[], &mut |done, _| done < 2), Err(Error::Cancelled)));
        assert!(host.streamed.lock().unwrap().is_empty());
        // (An archive that will not unpack is fetched once more before giving up.)
        let host = FakeHost::default().command(&tar, 1, "");
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &[], &mut |_, _| true).unwrap_err().to_string();
        assert_eq!(said, "The build script for lumen could not be unpacked.");
        // A build that fails says so, and pacman is never asked to install.
        let host = FakeHost { install_code: 1, ..FakeHost::default().command(&tar, 0, "") };
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &[], &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("lumen could not be built"), "{said}");
        assert_eq!(host.streamed.lock().unwrap().len(), 1);
        // One that stops at a signature by a key not known here says that, and which key.
        let signed = "    lumen-1.0.tar.gz ... FAILED (unknown public key 3FEF9748469ADBE1)".to_string();
        let host =
            FakeHost { install_code: 1, install_lines: vec![signed], ..FakeHost::default().command(&tar, 0, "") };
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &[], &mut |_, _| true).unwrap_err().told("lumen");
        assert_eq!(
            said.summary,
            "lumen could not be built: its files are signed with a key this computer doesn't know."
        );
        assert!(said.detail.starts_with("Key 3FEF9748469ADBE1."), "{}", said.detail);
        // Its page, which usually says how to add the key, is one press away.
        let page = crumpet_fetch::told::Action::OpenAddress("https://aur.archlinux.org/packages/lumen".into());
        assert!(said.action == page && said.log);
        assert!(build.package("../etc", &[], &mut |_, _| true).is_err(), "only a package's name is ever put in a path");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
