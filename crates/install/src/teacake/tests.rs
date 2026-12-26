use super::*;
use crate::test_program::a_program;
use crumpet_fetch::model::Asset;
use std::cell::Cell;

const PACKAGE: &str = "org.example.mines";
const SIGNER: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
const OTHER: &str = "bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22";

/// Stands in for Teacake: writes down what it was asked, and answers with the file named
/// after the command, else that all went well. `setup` renews its own build of the engine,
/// unless a file `no-engine` says that this could not be had: then it puts the official one
/// there and says that all is well, as the real one does.
const TEACAKE: &str = r#"#!/bin/sh
here="@HERE@"
if [ "$1" = --version ]; then echo "teacake $(cat "$here/version")"; exit 0; fi
shift
echo "$*" >> "$here/asked"
if [ "$1" = setup ] && [ ! -e "$here/setup.fails" ]; then
    branch=teacake
    if [ -e "$here/no-engine" ]; then branch=stable; fi
    mkdir -p "$here/flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64/$branch"
    ln -sfn "state-of-$(cat "$here/version")" "$here/flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64/$branch/active"
fi
if [ -e "$here/$1.fails" ]; then cat "$here/$1.fails"; exit 6; fi
if [ -e "$here/$1.says" ]; then cat "$here/$1.says"; exit 0; fi
echo '{"ok":true,"data":{}}'
"#;

struct Trial {
    dirs: Dirs,
    root: PathBuf,
}

impl Trial {
    /// A computer with Flatpak and Teacake.
    fn new(tag: &str) -> Trial {
        // (A quote in its name: the paths are written into a script.)
        let root = std::env::temp_dir().join(format!("crumpet-teacake-{tag}-it's-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = Dirs {
            downloads: root.join("dl"),
            applications: root.join("apps"),
            menu: root.join("menu"),
            flatpak: root.join("flatpak-program"),
            elevate: root.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![root.join("flatpak")],
            programs: vec![root.join("bin")],
            cache: root.join("cache"),
            config: root.join("config"),
            desktop: None,
        };
        std::fs::create_dir_all(root.join("bin")).unwrap();
        a_program(&dirs.flatpak, "#!/bin/sh\n");
        a_program(&root.join("bin/teacake"), &TEACAKE.replace("@HERE@", &root.display().to_string()));
        let trial = Trial { dirs, root };
        trial.says("version", "0.1.0");
        trial.says("info.says", &info(PACKAGE, true, true));
        trial.says("game.apk", "not looked at");
        trial
    }

    fn says(&self, name: &str, what: &str) {
        std::fs::write(self.root.join(name), what).unwrap();
    }

    fn fails(&self, command: &str, code: &str, message: &str) {
        let said = format!(r#"{{"ok":false,"error":{{"code":"{code}","message":"{message}"}}}}"#);
        self.says(&format!("{command}.fails"), &said);
    }

    /// The commands it was asked since the last time, by their first word.
    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.root.join("asked")).unwrap_or_default();
        let _ = std::fs::remove_file(self.root.join("asked"));
        asked.lines().filter_map(|line| line.split(' ').next()).map(str::to_string).collect()
    }

    fn install(&self, signer: &str) -> Result<PathBuf> {
        self.install_from(&Nothing, None, signer)
    }

    fn install_from(&self, http: &dyn Http, release: Option<Release>, signer: &str) -> Result<PathBuf> {
        install_with(http, &self.dirs, &asset(PACKAGE, signer), &self.root.join("game.apk"), release, &mut |_, _| true)
    }

    fn folder(&self) -> PathBuf {
        root(&self.dirs).join(PACKAGE)
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn info(package: &str, compatible: bool, window: bool) -> String {
    format!(r#"{{"ok":true,"data":{{"package":"{package}","compatible":{compatible},"has_window":{window}}}}}"#)
}

fn asset(package: &str, signer: &str) -> Asset {
    let signers = if signer.is_empty() { Vec::new() } else { vec![signer.to_string()] };
    let info = crumpet_fetch::asset::AssetInfo {
        android: Some(AndroidNeeds { signers, ..Default::default() }),
        ..crumpet_fetch::asset::classify("game.apk").unwrap()
    };
    Asset {
        name: format!("{package}_12.apk"),
        size: 1,
        url: format!("https://f-droid.org/repo/{package}_12.apk"),
        digest: None,
        info: Some(info),
        adds_source: None,
        classic: false,
    }
}

/// Is asked for nothing.
struct Nothing;
impl Http for Nothing {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url}")
    }
    fn download(&self, url: &str, _: &Path, _: side_program::Progress) -> Result<String> {
        panic!("{url}")
    }
}

/// Has Teacake's archive, with this in it as the program.
struct Site {
    program: String,
    fails: Cell<bool>,
}

// (Asked by the one thread of its test.)
unsafe impl Sync for Site {}

const PINNED: Release = Release { version: "0.2.0", url: "https://example.org/teacake.tar.gz", sha256: "AB12" };

impl Http for Site {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url}")
    }
    fn download(&self, url: &str, to: &Path, _: side_program::Progress) -> Result<String> {
        assert_eq!(url, PINNED.url);
        if self.fails.get() {
            return Err(Error::Network("no answer".to_string()));
        }
        let packed = flate2::write::GzEncoder::new(std::fs::File::create(to)?, Default::default());
        let mut archive = tar::Builder::new(packed);
        for (path, what) in [("teacake-0.2.0/README.md", "about it"), ("teacake-0.2.0/teacake", &self.program)] {
            let mut header = tar::Header::new_gnu();
            header.set_size(what.len() as u64);
            header.set_mode(0o644);
            archive.append_data(&mut header, path, what.as_bytes())?;
        }
        archive.into_inner()?.finish()?;
        Ok("ab12".to_string())
    }
}

/// Start what starts an app. (By way of a shell: see `test_program` for why a file just
/// written is not started outright.)
fn started(run: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let may_be_run = std::fs::metadata(run).unwrap().permissions().mode() & 0o111 == 0o111;
    may_be_run && Command::new("sh").arg(run).stdout(std::process::Stdio::null()).status().unwrap().success()
}

/// Its own build could not be had for a newer Teacake, which then says all the same that it
/// is set up. The older one does, and the newer is asked for again.
#[test]
fn an_engine_that_was_not_renewed_is_not_taken_for_the_new_one() {
    let trial = Trial::new("renewed");
    trial.install(SIGNER).unwrap();
    trial.says("version", "0.1.1");
    trial.says("no-engine", "");
    trial.install(SIGNER).unwrap();
    std::fs::remove_file(trial.root.join("no-engine")).unwrap();
    trial.asked();
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "setup", "open"]);
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "open"], "it was renewed");
}

/// A program held open for writing is tried again, as is one fetched a moment ago.
#[test]
fn a_program_still_being_let_go_of_is_waited_for() {
    let trial = Trial::new("busy");
    let runner = trial.root.join("bin/teacake");
    let held = std::fs::OpenOptions::new().append(true).open(&runner).unwrap();
    assert!(Command::new(&runner).status().is_err(), "Linux starts none that is");
    let lets_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(held);
    });
    assert!(ask(&runner, &["info", "game.apk"], &mut || true).unwrap().is_ok());
    lets_go.join().unwrap();
}

fn detail(error: Error) -> String {
    match error {
        Error::Told(told) => format!("{told:?}"),
        other => panic!("not told: {other}"),
    }
}

#[test]
fn an_android_game_is_installed_started_updated_and_removed() {
    let trial = Trial::new("whole");
    let run = trial.install(SIGNER).unwrap();
    assert_eq!(run, trial.folder().join("run"));
    assert_eq!(folder_of(&trial.dirs, &run), Some(trial.folder()));
    assert!(is_launcher(&run));
    assert_eq!(trial.asked(), ["info", "setup", "open"]);
    // What starts it asks Teacake to, whatever the folders are called.
    assert!(started(&run));
    // (`launch` comes without `--json`, so the stand-in drops it as its first word.)
    assert_eq!(trial.asked(), [PACKAGE]);
    // The next one needs no engine, until Teacake is another version.
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "open"]);
    trial.says("version", "0.1.1");
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "setup", "open"]);

    remove(&trial.dirs, &run).unwrap();
    assert_eq!(trial.asked(), ["uninstall"]);
    assert!(!trial.folder().exists());
}

#[test]
fn a_copy_signed_by_somebody_else_does_not_take_its_place() {
    let trial = Trial::new("signer");
    trial.install(SIGNER).unwrap();
    trial.asked();
    for newer in [OTHER, ""] {
        assert!(detail(trial.install(newer).unwrap_err()).contains("signed"), "{newer}");
        assert_eq!(trial.asked().len(), 0, "Teacake would have installed it");
    }
    trial.install(SIGNER).unwrap();
}

#[test]
fn what_is_not_the_app_that_was_asked_for_is_not_installed() {
    let trial = Trial::new("other");
    for (said, why) in [
        (info("org.example.other", true, true), "another app"),
        (info(PACKAGE, false, true), "no code"),
        (info(PACKAGE, true, false), "add-on"),
    ] {
        trial.says("info.says", &said);
        assert!(detail(trial.install(SIGNER).unwrap_err()).contains(why));
        assert_eq!(trial.asked(), ["info"], "nor is the engine fetched for it");
    }
    assert_eq!(asked_for("https://f-droid.org/repo/org.example.mines_12.apk").as_deref(), Some(PACKAGE));
    for bad in
        ["https://f-droid.org/repo/..%2F_12.apk", "https://f-droid.org/repo/_12.apk", "https://f-droid.org/repo/a"]
    {
        assert_eq!(asked_for(bad), None, "{bad}");
    }
}

/// Teacake then installs the official engine and says that all is well.
#[test]
fn without_teacakes_own_engine_nothing_is_installed() {
    let trial = Trial::new("engine");
    trial.says("no-engine", "");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("kept apart"));
    assert_eq!(trial.asked(), ["info", "setup"]);
    assert!(!trial.folder().exists());
    // Nor beside a program that Teacake would use instead of it.
    std::fs::remove_file(trial.root.join("no-engine")).unwrap();
    a_program(&trial.root.join("bin/apk-starter"), "#!/bin/sh\n");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("apk-starter"));
    assert_eq!(trial.asked(), ["info"]);
}

#[test]
fn flatpak_is_known_by_its_name_or_its_path() {
    let mut trial = Trial::new("flatpak");
    trial.dirs.flatpak = PathBuf::from("no-such-flatpak");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("Install Flatpak"));
    // (As `Dirs` has it on a real computer: a name, found by the system. Any program does.)
    trial.dirs.flatpak = PathBuf::from("true");
    trial.install(SIGNER).unwrap();
}

#[test]
fn an_older_engine_does_where_a_newer_cannot_be_had() {
    let trial = Trial::new("older");
    trial.install(SIGNER).unwrap();
    trial.says("version", "0.1.1");
    trial.fails("setup", "engine_start", "no answer");
    trial.asked();
    trial.install(SIGNER).unwrap();
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "setup", "open", "info", "setup", "open"], "and is asked for again");
}

#[test]
fn what_teacake_says_of_a_refusal_is_told() {
    let trial = Trial::new("refusal");
    trial.fails("open", "install", "INSTALL_FAILED_OLDER_SDK");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("INSTALL_FAILED_OLDER_SDK"));
    assert!(!trial.folder().exists());
}

#[test]
fn an_app_teacake_could_not_remove_stays() {
    let trial = Trial::new("stays");
    let run = trial.install(SIGNER).unwrap();
    trial.fails("uninstall", "engine_start", "no answer");
    assert!(detail(remove(&trial.dirs, &run).unwrap_err()).contains("no answer"));
    assert!(run.is_file());
    // Nor is it believed to be gone where Teacake cannot say what is there.
    trial.fails("uninstall", "general", "not installed");
    trial.fails("list", "general", "no answer");
    assert!(remove(&trial.dirs, &run).is_err() && run.is_file());
    std::fs::remove_file(trial.root.join("list.fails")).unwrap();
    let list = |package: &str, engine: &str| {
        let app = format!(r#"{{"package":"{package}","label":"Mines","engine":"{engine}"}}"#);
        trial.says("list.says", &format!(r#"{{"ok":true,"data":[{app}]}}"#));
    };
    list(PACKAGE, "apk-starter");
    assert!(remove(&trial.dirs, &run).is_err() && run.is_file());
    // Without Teacake it cannot be asked.
    let runner = trial.root.join("bin/teacake");
    std::fs::rename(&runner, trial.root.join("away")).unwrap();
    assert!(remove(&trial.dirs, &run).is_err() && run.is_file());
    std::fs::rename(trial.root.join("away"), &runner).unwrap();
    // Removed already without Crumpet, it is only forgotten. (Teacake says no more of that
    // than that it failed.)
    list(PACKAGE, "droidloom");
    remove(&trial.dirs, &run).unwrap();
    assert!(!trial.folder().exists());
}

/// With only the official engine left the app is still there, and still removed by asking.
#[test]
fn an_app_is_removed_by_asking_as_long_as_there_is_any_engine() {
    let trial = Trial::new("any");
    let engine = trial.root.join("flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64");
    let run = trial.install(SIGNER).unwrap();
    std::fs::rename(engine.join("teacake"), engine.join("stable")).unwrap();
    trial.asked();
    assert!(!engine_is_gone(&trial.dirs));
    remove(&trial.dirs, &run).unwrap();
    assert_eq!(trial.asked(), ["uninstall"]);
    // Without one there is nothing to ask.
    std::fs::remove_dir_all(trial.root.join("flatpak")).unwrap();
    let run = trial.install(SIGNER).unwrap();
    std::fs::remove_dir_all(trial.root.join("flatpak")).unwrap();
    trial.asked();
    assert!(engine_is_gone(&trial.dirs));
    remove(&trial.dirs, &run).unwrap();
    assert_eq!(trial.asked().len(), 0);
    assert!(!trial.folder().exists());
}

/// Its engine closes the app to put a newer one in: nobody's game ends by itself.
#[test]
fn an_android_app_is_not_updated_with_nobody_there() {
    let plan =
        crate::install::InstallPlan { action: crate::install::Action::AndroidApp, ..crate::install::save_only() };
    assert!(!crate::install::unattended(&plan));
}

#[test]
fn teacake_is_fetched_once_and_only_as_it_was_pinned() {
    let trial = Trial::new("fetched");
    std::fs::remove_file(trial.root.join("bin/teacake")).unwrap();
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("Install Teacake"), "no version to fetch yet");
    let program = TEACAKE.replace("@HERE@", &trial.root.display().to_string());
    let site = Site { program, fails: Cell::new(false) };
    let changed = Release { sha256: "CD34", ..PINNED };
    let refused = trial.install_from(&site, Some(changed), SIGNER).unwrap_err();
    assert!(matches!(refused, Error::DigestMismatch { .. }), "{refused}");
    assert_eq!(find_runner(&trial.dirs), None);

    let run = trial.install_from(&site, Some(PINNED), SIGNER).unwrap();
    let own = runner_home(&trial.dirs).join("teacake");
    assert_eq!(find_runner(&trial.dirs), Some(own.clone()));
    assert!(started(&run), "it may be run");
    trial.install_from(&Nothing, Some(PINNED), SIGNER).expect("it is here");
    // A newer one that cannot be had is no reason not to install the game.
    let newer = Release { version: "0.3.0", ..PINNED };
    site.fails.set(true);
    trial.install_from(&site, Some(newer), SIGNER).unwrap();
    site.fails.set(false);
    trial.install_from(&site, Some(newer), SIGNER).unwrap();
    trial.install_from(&Nothing, Some(newer), SIGNER).expect("it is here at the same place");
    // The system's own is used as it is.
    std::fs::remove_file(own).unwrap();
    a_program(&trial.root.join("bin/teacake"), &TEACAKE.replace("@HERE@", &trial.root.display().to_string()));
    trial.install_from(&Nothing, Some(newer), SIGNER).unwrap();
}
