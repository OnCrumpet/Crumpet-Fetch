//! Installing with Flatpak, through [`execute_accepting`] and a stand-in for Flatpak
//! that says what the real one says (1.14.6) and keeps what it was asked and given.

use crate::install::bundle::tests::{line, made};
use crate::install::*;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::model::Asset;
use crumpet_fetch::told;
use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A web with one file on it, and how often it was fetched.
struct Web(Vec<u8>, Cell<usize>);
// (Used by one test's one thread.)
unsafe impl Sync for Web {}
unsafe impl Send for Web {}

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, _: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.1.set(self.1.get() + 1);
        std::fs::write(to, &self.0)?;
        Ok(String::new())
    }
}

struct Device {
    root: PathBuf,
    dirs: Dirs,
    web: Web,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A device whose Flatpak lists these apps and sources and whose installs do `install`
/// (a line of shell; the arguments in `$*`).
fn device(tag: &str, file: Vec<u8>, apps: &str, own: &str, system: &str, install: &str) -> Device {
    let root = std::env::temp_dir().join(format!("bilby-flatpaks-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("dl")).unwrap();
    std::fs::create_dir_all(root.join("cache/bundles")).unwrap();
    let here = root.display();
    let script = format!(
        "#!/bin/sh\nenv > '{here}/env'\ncase \"$1 $2\" in\n'list '*) printf '{apps}';;\n'remotes --user') printf '{own}';;\n'remotes --system') printf '{system}';;\n'remotes --show-disabled') printf '{own}{system}' | cut -f1;;\n'remote-add '*) echo \"$@\" >> '{here}/added'; {install};;\n'install '*) echo \"$@\" >> '{here}/asked'; for last; do :; done; [ -f \"$last\" ] && cp \"$last\" '{here}/given'; {install};;\nesac\n"
    );
    let flatpak = root.join("flatpak-program");
    std::fs::write(&flatpak, script).unwrap();
    std::fs::set_permissions(&flatpak, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dirs = Dirs {
        downloads: root.join("dl"),
        applications: root.join("apps"),
        menu: root.join("menu"),
        flatpak,
        elevate: root.join("elevate-program"),
        terminal: None,
        flatpak_roots: vec![root.join("system"), root.join("own")],
        programs: Vec::new(),
        cache: root.join("cache"),
        config: root.join("config"),
        desktop: None,
    };
    Device { root, dirs, web: Web(file, Cell::new(0)) }
}

impl Device {
    fn install(&self, action: Action, name: &str, accepted: &[String]) -> Result<Outcome> {
        let plan = InstallPlan { action, ..save_only() };
        let asset =
            Asset { name: name.into(), url: "https://files.example/harbor.flatpak".into(), ..Default::default() };
        execute_accepting(&plan, &asset, &self.web, &self.dirs, &|_| Ok(()), accepted, &mut |_, _| true)
    }
    fn file(&self, accepted: &[String]) -> Result<Outcome> {
        self.install(Action::FlatpakBundle, "harbor.flatpak", accepted)
    }
    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.root.join("asked")).unwrap_or_default();
        asked.lines().map(str::to_string).collect()
    }
}

const HARBOR: &str = "org.example.Harbor";

fn harbor() -> Vec<u8> {
    made(&[("ref", line("app/org.example.Harbor/x86_64/stable")), ("deltas/ab/cd/0", b"files\0(yay)".to_vec())])
}

fn question(result: Result<Outcome>) -> (String, String) {
    match result.unwrap_err().told("Notes").action {
        told::Action::AllowReplacing { id, there } => (id, there),
        other => panic!("not asked about: {other:?}"),
    }
}

/// A file going by the name of an app that is there from elsewhere is asked about, by
/// that app's name; nothing is installed until the person has said yes to that very
/// one, and then the file already here is used.
#[test]
fn a_flatpak_file_never_takes_an_apps_place_unasked() {
    for scope in ["system", "user"] {
        let apps = format!("org.example.Other\\tuser\\tOther\\n{HARBOR}\\t{scope}\\tHarbor Vault\\n");
        let d = device(&format!("place-{scope}"), harbor(), &apps, "", "", ":");
        assert_eq!(question(d.file(&[])), (HARBOR.to_string(), "Harbor Vault".to_string()));
        assert_eq!(question(d.file(&[may_replace("org.example.Other"), holds("org.example.Other")])).0, HARBOR);
        assert!(d.asked().is_empty(), "nothing was installed: {:?}", d.asked());
        let done = d.file(&[may_replace(HARBOR)]).unwrap();
        assert_eq!(done.flatpak_app.as_deref(), Some(HARBOR));
        assert_eq!((d.asked().len(), d.web.1.get()), (1, 1), "fetched once");
        assert_eq!(std::fs::read_dir(d.dirs.cache.join("bundles")).unwrap().count(), 0, "nothing is left behind");
    }
}

/// What the library's entry has already is updated without a question: from a file it
/// is always the person's own. One there for everyone is another's.
#[test]
fn a_new_version_of_what_the_entry_holds_goes_in() {
    let own = device("held", harbor(), &format!("{HARBOR}\\tuser\\tHarbor\\n"), "", "", ":");
    assert!(own.file(&[holds(HARBOR)]).is_ok());
    let gone = device("held-gone", harbor(), "", "", "", ":");
    assert!(gone.file(&[holds(HARBOR)]).is_ok() && gone.file(&[]).is_ok());
    let all = device("held-system", harbor(), &format!("{HARBOR}\\tsystem\\tHarbor\\n"), "", "", ":");
    assert_eq!(question(all.file(&[holds(HARBOR)])).0, HARBOR);
}

/// A Flatpak that will not list its apps: its folders are looked in.
#[test]
fn an_app_is_found_by_its_folder_too() {
    let d = device("folder", harbor(), "", "", "", ":");
    std::fs::create_dir_all(d.dirs.flatpak_roots[0].join("app").join(HARBOR)).unwrap();
    assert_eq!(question(d.file(&[])), (HARBOR.to_string(), "Harbor".to_string()));
}

#[test]
fn a_runtime_in_a_file_is_refused() {
    let runtime = made(&[("ref", line("runtime/org.example.Platform/x86_64/1"))]);
    let d = device("runtime", runtime, "", "", "", ":");
    let told = d.file(&[may_replace("org.example.Platform")]).unwrap_err().told("Notes");
    assert!(told.summary.contains("not an app") && told.detail.contains("org.example.Platform"), "{told:?}");
    assert!(d.asked().is_empty());
}

/// Flatpak is given a copy: without the maker's own source, with Flathub's where the
/// maker named that.
#[test]
fn flatpak_gets_a_copy_with_no_source_but_flathub() {
    let flathub = "https://flathub.org/repo/flathub.flatpakrepo";
    for (named, passed) in [("https://files.example/flathub.flatpakrepo", None), (flathub, Some(FLATHUB_REPO))] {
        let file = made(&[
            ("ref", line("app/org.example.Harbor/x86_64/stable")),
            ("origin", line("https://files.example/repo")),
            ("runtime-repo", line(named)),
        ]);
        let d = device(&format!("copy-{}", passed.is_some()), file, "", "", "", ":");
        d.file(&[]).unwrap();
        let given = bundle::read(&d.root.join("given")).unwrap();
        assert_eq!((given.app(), given.runtime_repo.as_deref()), (Some(HARBOR), passed));
        let bytes = std::fs::read(d.root.join("given")).unwrap();
        assert!(!bytes.windows(13).any(|bytes| bytes == b"files.example"));
    }
}

/// Where its runtime is only to be had from the source it named, that is what is said.
#[test]
fn a_file_whose_runtime_is_only_at_its_makers_says_so() {
    let file = made(&[
        ("ref", line("app/org.example.Harbor/x86_64/stable")),
        ("runtime-repo", line("https://files.example/own.flatpakrepo")),
    ]);
    let says = "echo 'error: The application org.example.Harbor/x86_64/stable requires the runtime org.example.Platform/x86_64/1 which was not found' >&2; exit 1";
    let d = device("no-runtime", file, "", "", "", says);
    let said = d.file(&[]).unwrap_err().to_string();
    assert!(said.contains("https://files.example/own.flatpakrepo") && said.contains("Flatpak source"), "{said}");
}

#[test]
fn an_app_its_source_signed_is_to_be_uninstalled_first() {
    let says = "echo 'error: GPG verification enabled, but no signatures found (use gpg-verify=false in remote config to disable)' >&2; exit 1";
    let d = device("signed", harbor(), &format!("{HARBOR}\\tuser\\tHarbor\\n"), "", "", says);
    let told = d.file(&[may_replace(HARBOR)]).unwrap_err().told("Notes");
    assert_eq!(told.summary, "Uninstall Harbor first to install Notes.");
}

#[test]
fn the_same_file_installed_again_is_installed() {
    let says =
        "echo 'error: Failed to install bundle org.example.Harbor: org.example.Harbor already installed' >&2; exit 1";
    let d = device("again", harbor(), &format!("{HARBOR}\\tuser\\tHarbor\\n"), "", "", says);
    assert_eq!(d.file(&[holds(HARBOR)]).unwrap().flatpak_app.as_deref(), Some(HARBOR));
}

const TWICE: &str = "case \"$*\" in *--user*|*--system*) exit 0;; esac; echo \"error: Remote 'flathub' found in multiple installations, unable to proceed in non-interactive mode\" >&2; exit 1";
const REAL: &str = "flathub\\thttps://dl.flathub.org/repo/\\n";
const OTHER: &str = "flathub\\thttps://files.example/repo/\\n";

/// The person's own Flathub is used where the system has one too, once it is seen to be
/// Flathub. A source that only has the name is never installed from.
#[test]
fn only_the_real_flathub_is_installed_from() {
    let installs = |tag: &str, own: &str, system: &str, does: &str| {
        let d = device(tag, Vec::new(), "", own, system, does);
        let done = d.install(Action::Flatpak, "tv.plex.PlexHTPC", &[]);
        (done, d.asked())
    };
    let (done, asked) = installs("twice", REAL, REAL, TWICE);
    assert!(done.unwrap().message.contains("Installed from Flathub"));
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(!asked[0].contains("--user") && asked[1].starts_with("install --user "), "{asked:?}");

    let (done, asked) = installs("twice-other", OTHER, REAL, TWICE);
    assert!(done.is_ok());
    assert_eq!(asked, ["install --system --assumeyes --or-update flathub tv.plex.PlexHTPC"]);

    let (done, asked) = installs("only-other", OTHER, "", ":");
    let told = done.unwrap_err().told("Plex");
    assert!(told.detail.contains("https://files.example/repo/"), "{told:?}");
    assert!(asked.is_empty(), "{asked:?}");

    // Nothing known of the person's own: not used where Flatpak asks.
    let (_, asked) = installs("unknown", "", REAL, TWICE);
    assert!(asked[1].starts_with("install --system "), "{asked:?}");

    // Nor does a file's runtime come from there.
    let d = device("file-other", harbor(), "", OTHER, REAL, ":");
    assert!(d.file(&[]).is_err() && d.asked().is_empty());
}

/// Flatpak comes without any source of apps on some systems. Installing from Flathub adds it
/// first: for everyone, and for this person alone where that is refused.
#[test]
fn flathub_is_added_where_flatpak_has_no_such_source() {
    let installs = |tag: &str, own: &str, system: &str, does: &str| {
        let d = device(tag, Vec::new(), "", own, system, does);
        let done = d.install(Action::Flatpak, "tv.plex.PlexHTPC", &[]);
        let added = std::fs::read_to_string(d.root.join("added")).unwrap_or_default();
        (done, added.lines().map(String::from).collect::<Vec<_>>(), d.asked())
    };
    const FROM: &str = "--if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo";
    let (done, added, asked) = installs("none", "", "", ":");
    assert!(done.unwrap().message.contains("Installed from Flathub"));
    assert_eq!((added, asked.len()), (vec![format!("remote-add {FROM}")], 1));

    let refused = "case \"$*\" in 'remote-add --if'*) echo 'error: Not allowed' >&2; exit 1;; esac";
    let (done, added, asked) = installs("refused", "", "", refused);
    assert!(done.is_ok());
    assert_eq!(added, [format!("remote-add {FROM}"), format!("remote-add --user {FROM}")]);
    assert_eq!(asked, ["install --assumeyes --or-update flathub tv.plex.PlexHTPC"]);

    // Neither way: why, and nothing is tried without it.
    let (done, _, asked) = installs("never", "", "", "echo 'error: No network' >&2; exit 1");
    let told = done.unwrap_err().told("Plex");
    assert_eq!(
        (told.summary.as_str(), told.detail.as_str()),
        ("Flathub could not be added.", "Flatpak said: error: No network")
    );
    assert!(asked.is_empty(), "{asked:?}");

    // One that is there is left as it is.
    for (tag, own, system) in [("own", REAL, ""), ("everyones", "", REAL)] {
        let (done, added, _) = installs(tag, own, system, ":");
        assert!(done.is_ok() && added.is_empty(), "{tag}: {added:?}");
    }
}

#[test]
fn a_remote_is_known_by_its_address() {
    use crate::install::flatpak::is_its_own_address as own;
    assert!(own("flathub", "https://dl.flathub.org/repo/") && own("flathub", "https://flathub.org/repo/"));
    assert!(
        own("flathub", "https://mirrors.ustc.edu.cn/flathub") && own("flathub", "https://mirror.sjtu.edu.cn/flathub/")
    );
    assert!(
        !own("flathub", "https://mirrors.ustc.edu.cn/flathub-other") && !own("flathub", "https://mirrors.ustc.edu.cn/")
    );
    assert!(own("fedora", "oci+https://registry.fedoraproject.org"));
    for not in ["", "http://dl.flathub.org/repo/", "https://dl.flathub.org.files.example/repo/", "file:///flathub"] {
        assert!(!own("flathub", not), "{not}");
    }
    assert!(!own("fedora", "oci+https://registry.fedoraproject.org.files.example/"));
    assert!(!own("other", "https://dl.flathub.org/repo/"));
}

/// Flatpak's messages are read, so they are asked for untranslated; the languages an
/// app's own texts are fetched in stay the person's.
#[test]
fn flatpak_speaks_plainly_and_the_persons_languages_stay() {
    let d = device("words", harbor(), "", "", "", ":");
    d.file(&[]).unwrap();
    let env = std::fs::read_to_string(d.root.join("env")).unwrap();
    assert!(env.lines().any(|line| line == "LC_MESSAGES=C") && !env.contains("LC_ALL="), "{env}");
    d.install(Action::Flatpak, "tv.plex.PlexHTPC", &[]).unwrap();
    let env = std::fs::read_to_string(d.root.join("env")).unwrap();
    assert!(env.lines().any(|line| line == "LC_MESSAGES=C") && !env.contains("LC_ALL="), "{env}");
    let mut command = std::process::Command::new("flatpak");
    crate::install::flatpak::messages_in_english(&mut command, Some("es_ES.UTF-8".into()));
    let set: Vec<_> =
        command.get_envs().map(|(name, to)| (name.to_str().unwrap(), to.and_then(|to| to.to_str()))).collect();
    assert_eq!(set, [("LANG", Some("es_ES.UTF-8")), ("LC_ALL", None), ("LC_MESSAGES", Some("C"))]);
}

/// Flatpak asks which where an app is there twice, and does nothing with nobody to
/// answer: it is told which, and what it says is waited for.
#[test]
fn an_app_that_is_there_twice_is_uninstalled_where_it_was_installed_from() {
    let uninstall = |tag: &str, apps: &str, from_file: bool| {
        let d = device(tag, Vec::new(), apps, "", "", "");
        let script = std::fs::read_to_string(&d.dirs.flatpak).unwrap();
        // As the real one answers (1.14.6) where it is not told which of two.
        let adds = format!(
            "\n'uninstall '*) echo \"$@\" >> '{}/asked'; case \"$*\" in *--user*|*--system*) exit 0;; esac; [ $(printf '{apps}' | grep -c {HARBOR}) = 2 ] || exit 0; echo 'error: Ref found in multiple installations' >&2; exit 1;;\nesac\n",
            d.root.display()
        );
        std::fs::write(&d.dirs.flatpak, script.trim_end().strip_suffix("\nesac").unwrap().to_string() + &adds).unwrap();
        let done = uninstall_flatpak(&d.dirs, HARBOR, from_file, &[]);
        (done.is_ok(), d.asked())
    };
    let plain = format!("uninstall --noninteractive --assumeyes {HARBOR}");
    let user = format!("uninstall --noninteractive --assumeyes --user {HARBOR}");
    let system = format!("uninstall --noninteractive --assumeyes --system {HARBOR}");
    let both = format!("{HARBOR}\\tuser\\tflathub\\n{HARBOR}\\tsystem\\tflathub\\n");
    assert_eq!(uninstall("un-both", &both, false), (true, vec![user.clone(), system.clone()]));
    // One from a file, one from Flathub: each is taken off without the other.
    let mixed = format!("{HARBOR}\\tuser\\tharbor-origin\\n{HARBOR}\\tsystem\\tflathub\\n");
    assert_eq!(uninstall("un-hub", &mixed, false), (true, vec![system]));
    assert_eq!(uninstall("un-file", &mixed, true), (true, vec![user.clone()]));
    // Both the person's own, of two branches: named by its branch.
    let branches = format!("{HARBOR}\\tuser\\tflathub\\tstable\\n{HARBOR}\\tuser\\tharbor-origin\\tmaster\\n");
    assert_eq!(uninstall("un-stable", &branches, false), (true, vec![format!("{user}//stable")]));
    assert_eq!(uninstall("un-master", &branches, true), (true, vec![format!("{user}//master")]));
    // Once only: Flatpak knows where it is.
    let once = format!("{HARBOR}\\tsystem\\tflathub\\n");
    assert_eq!(uninstall("un-once", &once, false), (true, vec![plain]));
    // It answers no: said, never taken for done.
    let d = device("un-refused", Vec::new(), "", "", "", "");
    std::fs::write(&d.dirs.flatpak, "#!/bin/sh\necho 'error: it is in use' >&2\nexit 1\n").unwrap();
    assert!(uninstall_flatpak(&d.dirs, HARBOR, false, &[]).is_err());
    assert!(uninstall_flatpak(&d.dirs, "--all", false, &[]).is_err());
}

/// One app from a store the person added, from Flathub and from a file: each is taken
/// off without the others.
#[test]
fn an_app_from_an_added_store_is_uninstalled_alone() {
    let uninstall = |tag: &str, apps: &str, how: &dyn Fn(&Dirs) -> Result<()>| {
        let d = device(tag, Vec::new(), apps, "", "", "");
        let script = std::fs::read_to_string(&d.dirs.flatpak).unwrap();
        let adds = format!("\n'uninstall '*) echo \"$@\" >> '{}/asked'; exit 0;;\nesac\n", d.root.display());
        std::fs::write(&d.dirs.flatpak, script.trim_end().strip_suffix("\nesac").unwrap().to_string() + &adds).unwrap();
        std::fs::create_dir_all(d.root.join("own/repo")).unwrap();
        let config = "[remote \"teapot\"]\nurl=https://apps.example.org/repo\n[remote \"harbor-origin\"]\nurl=\n";
        std::fs::write(d.root.join("own/repo/config"), config).unwrap();
        how(&d.dirs).unwrap();
        d.asked()
    };
    let user = format!("uninstall --noninteractive --assumeyes --user {HARBOR}");
    let line = |scope: &str, from: &str, branch: &str| format!("{HARBOR}\\t{scope}\\t{from}\\t{branch}\\n");
    let all = line("system", "flathub", "stable")
        + &line("user", "teapot", "beta")
        + &line("user", "harbor-origin", "master");
    // (And whether anything was taken off is said.)
    let taken = std::cell::Cell::new(false);
    let from_teapot = |dirs: &Dirs| {
        taken.set(uninstall_from_store(dirs, "teapot", HARBOR)?);
        Ok(())
    };
    assert_eq!(uninstall("store-un", &all, &from_teapot), [format!("{user}//beta")]);
    assert!(taken.get());
    assert_eq!(
        uninstall("store-un-file", &all, &|dirs| uninstall_flatpak(dirs, HARBOR, true, &[])),
        [format!("{user}//master")]
    );
    // Asked for any other than the store's: that one stays, whatever else there is.
    let teapot = crumpet_fetch::source::flatpaks::Added { remote: "teapot".into(), ..Default::default() };
    let others = |dirs: &Dirs| uninstall_flatpak(dirs, HARBOR, false, std::slice::from_ref(&teapot));
    let nightly = line("user", "teapot", "beta") + &line("system", "nightly", "master");
    let system = format!("uninstall --noninteractive --assumeyes {HARBOR}");
    assert_eq!(uninstall("store-un-other", &nightly, &others), [system]);
    assert!(uninstall("store-un-only", &line("user", "teapot", "beta"), &others).is_empty());
    // Flathub's is the only one there: it stays.
    assert!(uninstall("store-un-gone", &line("system", "flathub", "stable"), &from_teapot).is_empty());
    assert!(!taken.get());
    // Nothing could be listed.
    assert_eq!(uninstall("store-un-blind", "", &from_teapot), [user]);
}
