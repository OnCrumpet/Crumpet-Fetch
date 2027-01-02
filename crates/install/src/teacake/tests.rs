use super::*;
use crate::test_program::a_program;
use crumpet_fetch::model::Asset;
use std::cell::Cell;

pub(super) const PACKAGE: &str = "org.example.mines";
pub(super) const SIGNER: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
const OTHER: &str = "bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22";

/// Stands in for Teacake: writes down what it was asked, keeps the apps it was given in
/// `has` (those it was given for Droidloom in `droidloom`), and says no to what the real one has no such command for. `<command>.fails` holds
/// what it says when that goes wrong, `info.says` what is in the file. `setup` renews its
/// own build of the engine, unless a file `no-engine` says that this could not be had: then
/// it puts the official one there and says that all is well, as the real one does.
pub(super) const TEACAKE: &str = r#"#!/bin/sh
here="@HERE@"
if [ "$*" = --version ]; then echo "teacake $(cat "$here/version")"; exit 0; fi
echo "$*" >> "$here/asked"
json=no
if [ "$1" = --json ]; then json=yes; shift; fi
ends="--engine apk-starter"
has="$here/has"
case "$*" in *"--engine droidloom"*) ends="--engine droidloom"; has="$here/droidloom" ;; esac
engine="$here/flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64"
case "$json $*" in
    "yes info /"* | "yes setup apk-starter" | "yes open /"*" $ends --no-launch" | "yes uninstall "*" $ends" | "yes list") ;;
    "yes engines" | "yes launch "*" --engine droidloom" | "yes google-play" | "yes google-play org."* | "yes list --no-start" | "yes setup apk-starter --with microg" | "yes setup droidloom --with "*" --agreed"*) ;;
    "no launch "*" $ends") [ -e "$has/$2" ]; exit ;;
    *) echo "usage" >&2; exit 2 ;;
esac
if [ "$1" = open ]; then mkdir -p "$has"; : > "$has/org.example.mines"; fi
if [ -e "$here/$1.waits" ]; then sleep 30; fi
if [ -e "$here/$1.fails" ]; then cat "$here/$1.fails"; exit 6; fi
case "$1" in
    info) cat "$here/info.says"; exit ;;
    engines) cat "$here/engines.says"; exit ;;
    google-play)
        if [ ! -e "$here/play.state" ]; then echo "usage" >&2; exit 2; fi
        if [ -z "$2" ]; then echo "{\"ok\":true,\"data\":$(cat "$here/play.state")}"; exit; fi
        if [ -e "$here/installs-at-once" ]; then mkdir -p "$here/droidloom"; : > "$here/droidloom/$2"; fi ;;
    setup)
        if [ -e "$here/setup.slow" ]; then sleep 2; fi
        if [ "$2" = droidloom ]; then echo '{"ok":true,"data":{"engine":"droidloom","restart":true}}'; exit; fi
        branch=teacake
        if [ -e "$here/no-engine" ]; then branch=stable; fi
        state="state-of-$(cat "$here/version")"
        mkdir -p "$engine/$branch/$state"
        ln -sfn "$state" "$engine/$branch/active" ;;
    uninstall)
        if ! rm "$has/$2" 2>/dev/null; then
            echo '{"ok":false,"error":{"code":"general","message":"not installed"}}'; exit 1
        fi ;;
    list)
        if [ -e "$here/list.says" ]; then cat "$here/list.says"; exit; fi
        apps=
        for app in $(ls "$here/has" 2>/dev/null); do
            apps="$apps${apps:+,}{\"package\":\"$app\",\"label\":\"Mines\",\"engine\":\"apk-starter\"}"
        done
        for app in $(ls "$here/droidloom" 2>/dev/null); do
            apps="$apps${apps:+,}{\"package\":\"$app\",\"label\":\"Mines\",\"engine\":\"droidloom\"}"
        done
        echo "{\"ok\":true,\"data\":[$apps]}"; exit ;;
esac
echo '{"ok":true,"data":{}}'
"#;

/// Stands in for Flatpak: takes away the build of the engine that it is told to.
const FLATPAK_PROGRAM: &str = r#"#!/bin/sh
here="@HERE@"
if [ "$1" = --version ]; then echo "Flatpak 1.16.1"; exit 0; fi
echo "$*" >> "$here/flatpak-asked"
if [ -e "$here/flatpak-fails" ]; then exit 1; fi
for last; do :; done
rm -r "$here/flatpak/$last"
"#;

pub(super) struct Trial {
    pub(super) dirs: Dirs,
    pub(super) root: PathBuf,
}

impl Trial {
    /// A computer with Flatpak and Teacake.
    pub(super) fn new(tag: &str) -> Trial {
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
        let here = root.display().to_string();
        a_program(&dirs.flatpak, &FLATPAK_PROGRAM.replace("@HERE@", &here));
        a_program(&root.join("bin/teacake"), &TEACAKE.replace("@HERE@", &here));
        let trial = Trial { dirs, root };
        trial.says("version", "0.1.0");
        trial.says("info.says", &info(PACKAGE, true, true));
        trial.says("game.apk", "not looked at");
        trial
    }

    pub(super) fn says(&self, name: &str, what: &str) {
        std::fs::write(self.root.join(name), what).unwrap();
    }

    pub(super) fn fails(&self, command: &str, code: &str, message: &str) {
        let said = format!(r#"{{"ok":false,"error":{{"code":"{code}","message":"{message}"}}}}"#);
        self.says(&format!("{command}.fails"), &said);
    }

    /// What it was asked since the last time, whole.
    pub(super) fn asked_whole(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.root.join("asked")).unwrap_or_default();
        let _ = std::fs::remove_file(self.root.join("asked"));
        asked.lines().map(str::to_string).collect()
    }

    /// The commands of it alone, less those that only ask what is there.
    pub(super) fn asked(&self) -> Vec<String> {
        let words = self.asked_whole().into_iter().filter_map(|line| line.split(' ').nth(1).map(str::to_string));
        words.filter(|word| word != "list").collect()
    }

    /// The builds of the engine that are there.
    fn builds(&self) -> Vec<String> {
        engines(&self.dirs).into_iter().map(|(build, _)| build).collect()
    }

    fn has_the_app(&self) -> bool {
        self.root.join("has").join(PACKAGE).exists()
    }

    pub(super) fn install(&self, signer: &str) -> Result<PathBuf> {
        self.install_from(&Nothing, None, signer)
    }

    pub(super) fn install_from(&self, http: &dyn Http, release: Option<Release>, signer: &str) -> Result<PathBuf> {
        install_with(
            http,
            &self.dirs,
            self.place(),
            listed(),
            &asset(PACKAGE, signer),
            &self.root.join("game.apk"),
            release,
            &mut |_, _| true,
        )
    }

    /// The game's own project's file, which `signature` says of itself who signed.
    fn install_makers(&self, here: Option<&Path>, signature: &str) -> Result<PathBuf> {
        let said = info(PACKAGE, true, true).replace("\"compatible\"", &format!("{signature}\"compatible\""));
        self.says("info.says", &said);
        self.install_makers_as_said(here)
    }

    fn install_makers_as_said(&self, here: Option<&Path>) -> Result<PathBuf> {
        let here = here.map(entry_at);
        let app = ForApp { id: "github:example/mines", here: here.as_ref() };
        let file = Asset { url: MAKERS.to_string(), ..asset(PACKAGE, "") };
        let wanted = wanted(&self.dirs, Some(app), &file);
        let apk = self.root.join("game.apk");
        install_with(&Nothing, &self.dirs, self.place(), wanted, &file, &apk, None, &mut |_, _| true)
    }

    /// A computer that can keep apps apart.
    fn place(&self) -> Place<'_> {
        Place { home: Some(&self.root), apart: !self.root.join("no-landlock").exists() }
    }

    /// Droidloom's programs.
    pub(super) fn has_droidlooms_programs(&self) -> [PathBuf; 2] {
        let programs = DROIDLOOMS_PROGRAMS.map(|name| self.root.join("bin").join(name));
        programs.iter().for_each(|program| a_program(program, "#!/bin/sh\n"));
        programs
    }

    pub(super) fn folder(&self) -> PathBuf {
        root(&self.dirs).join(PACKAGE)
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const MAKERS: &str = "https://github.com/example/mines/releases/download/1.2/org.example.other_12.apk";

fn listed() -> Wanted {
    Wanted::Package(PACKAGE.to_string())
}

/// What Teacake says of a file these people signed.
fn signed_by(signers: &[&str]) -> String {
    format!(r#""signature":{{"valid":true,"scheme":"v3","signers":["{}"]}},"#, signers.join("\",\""))
}

/// The library's entry of a game that `run` starts.
fn entry_at(run: &Path) -> crumpet_fetch::library::InstalledApp {
    let entry = serde_json::json!({"id": "github:example/mines", "name": "Mines", "version": "1", "path": run});
    serde_json::from_value(entry).unwrap()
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
pub(super) struct Nothing;
impl Http for Nothing {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url}")
    }
    fn download(&self, url: &str, _: &Path, _: side_program::Progress) -> Result<String> {
        panic!("{url}")
    }
}

/// Is stopped by the person as it fetches.
struct Stopped;
impl Http for Stopped {
    fn get(&self, url: &str) -> Result<String> {
        panic!("{url}")
    }
    fn download(&self, _: &str, _: &Path, _: side_program::Progress) -> Result<String> {
        Err(Error::Cancelled)
    }
}

/// Has Teacake's archive, with this in it as the program.
pub(super) struct Site {
    pub(super) program: String,
    pub(super) fails: Cell<bool>,
}

// (Asked by the one thread of its test.)
unsafe impl Sync for Site {}

pub(super) const PINNED: Release =
    Release { version: "0.2.0", url: "https://example.org/teacake.tar.gz", sha256: "AB12" };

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
    assert_eq!(trial.builds(), ["x86_64/teacake"], "the official one does not stay beside it");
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
    // (Linux starts none that is; some versions of it did.)
    if Command::new(&runner).arg("--version").status().is_ok() {
        return;
    }
    let lets_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(held);
    });
    assert!(ask(&runner, &["info", "/game.apk"], &mut || true).unwrap().is_ok());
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
    let file = trial.root.join("game.apk").display().to_string();
    let open = format!("--json open {file} --engine apk-starter --no-launch");
    assert_eq!(
        trial.asked_whole(),
        [&format!("--json info {file}"), "--json setup apk-starter", "--json list", &open],
        "the engine is named, and the game is not started"
    );
    // What starts it asks Teacake to, whatever the folders are called.
    assert!(started(&run));
    assert_eq!(trial.asked_whole(), [format!("launch {PACKAGE} --engine apk-starter")]);
    // The next one needs no engine, until Teacake is another version.
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "open"]);
    trial.says("version", "0.1.1");
    trial.install(SIGNER).unwrap();
    assert_eq!(trial.asked(), ["info", "setup", "open"]);

    assert!(stays_behind(&trial.dirs, &run).is_none());
    trial.asked();
    assert!(crate::install::remove_placed(&trial.dirs, &run), "as Remove does");
    assert_eq!(trial.asked_whole(), [format!("--json uninstall {PACKAGE} --engine apk-starter")]);
    assert!(!trial.folder().exists() && !trial.has_the_app());
}

/// The whole way from the plan: fetched to the store's own folder, checked, handed over.
#[test]
fn an_android_game_goes_from_its_page_to_teacake() {
    use crate::install::{execute, execute_for, finish, plan, Action};
    let trial = Trial::new("way");
    // (The game's file, by its SHA-256.)
    struct Site;
    impl Http for Site {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url}")
        }
        fn download(&self, _: &str, to: &Path, _: side_program::Progress) -> Result<String> {
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(to, "a game")?;
            Ok("ab".repeat(32))
        }
    }
    let mut linux = crumpet_fetch::platform::Platform::preset("linux-x64-arch").unwrap();
    linux.linux.as_mut().unwrap().android = true;
    let mut game = asset(PACKAGE, SIGNER);
    let planned = plan(&game, game.info.as_ref().unwrap(), &linux);
    assert_eq!(planned.action, Action::AndroidApp);
    let go = |game: &Asset| execute(&planned, game, &Site, &trial.dirs, &|_| panic!("opened"), &mut |_, _| true);
    // Nothing but the checksum says that it is F-Droid's file.
    assert!(go(&game).is_err());
    game.digest = Some(format!("sha256:{}", "cd".repeat(32)));
    let refused = go(&game).unwrap_err();
    assert!(matches!(refused, Error::DigestMismatch { .. }), "{refused}");
    assert_eq!(trial.asked().len(), 0);
    game.digest = Some(format!("sha256:{}", "ab".repeat(32)));
    // Which app was asked for goes with it: a repository's file has to be of that one.
    let theirs = Asset { url: "https://apt.example/repo/mines-release.apk".to_string(), ..game.clone() };
    let of = |id: &str| {
        let app = Some(ForApp { id, here: None });
        let host = &crate::os::RealHost;
        let done = &mut |_: u64, _: Option<u64>| true;
        execute_for(app, host, &planned, &theirs, &Site, &trial.dirs, &|_| panic!("opened"), &[], done)
    };
    assert!(detail(of("repo:izzyondroid/org.example.radio").unwrap_err()).contains("another app"));
    assert_eq!(trial.asked(), ["info"]);
    let outcome = go(&game).unwrap();
    assert_eq!(outcome.file, Some(trial.folder().join("run")));
    let apks = trial.dirs.cache.join("apks");
    let given = &trial.asked_whole()[0];
    assert_eq!(given, &format!("--json info {}", apks.join(&game.name).display()));
    assert!(std::fs::read_dir(&apks).unwrap().next().is_none(), "and nothing of it stays there");
    assert!(!trial.dirs.downloads.join(&game.name).exists());
    // Teacake has put it in the app menu: no second entry.
    let summary = crumpet_fetch::model::AppSummary::new(
        crumpet_fetch::model::AppId::parse("fdroid:org.example.mines").unwrap(),
        "Mines",
    );
    let finished = finish::finish(finish::Done {
        summary: &summary,
        name: "Mines",
        version: "1.0",
        label: "APK",
        file_name: &game.name,
        outcome: &outcome,
        before: None,
        is_bilby: false,
        kept_at: None,
        seen: None,
        offered: None,
        now: 1,
    });
    assert!(finished.steps.is_empty(), "{:?}", finished.steps);
}

/// While Teacake gets ready, the file is this install's: see `sweep_parcels`.
#[test]
fn the_file_is_not_swept_away_while_teacake_gets_ready() {
    let trial = Trial::new("swept");
    trial.says("setup.waits", "");
    let mut game = asset(PACKAGE, SIGNER);
    game.digest = Some(format!("sha256:{}", "ab".repeat(32)));
    struct Site;
    impl Http for Site {
        fn get(&self, url: &str) -> Result<String> {
            panic!("{url}")
        }
        fn download(&self, _: &str, to: &Path, _: side_program::Progress) -> Result<String> {
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(to, "a game")?;
            Ok("ab".repeat(32))
        }
    }
    let plan =
        crate::install::InstallPlan { action: crate::install::Action::AndroidApp, ..crate::install::save_only() };
    let file = trial.dirs.cache.join("apks").join(&game.name);
    let mut there = Vec::new();
    // (Asked whether to go on only while a program runs: by then the file is in its place.)
    let mut going = |_: u64, _: Option<u64>| {
        crate::install::sweep_parcels(&trial.dirs);
        there.push(file.exists());
        false
    };
    let stopped = crate::install::execute(&plan, &game, &Site, &trial.dirs, &|_| Ok(()), &mut going);
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(!there.is_empty() && there.iter().all(|there| *there), "{there:?}");
}

/// The engine has the app from the start, and is long in getting it ready.
#[test]
fn an_install_that_was_stopped_leaves_no_app_behind() {
    let trial = Trial::new("stopped");
    trial.install(SIGNER).unwrap();
    crate::install::remove_placed(&trial.dirs, &trial.folder().join("run"));
    let stop_at_open = || {
        let mut going = |_: u64, _: Option<u64>| {
            !std::fs::read_to_string(trial.root.join("asked")).unwrap_or_default().contains("--json open")
        };
        let file = trial.root.join("game.apk");
        trial.says("open.waits", "");
        trial.asked();
        let stopped = install_with(
            &Nothing,
            &trial.dirs,
            trial.place(),
            listed(),
            &asset(PACKAGE, SIGNER),
            &file,
            None,
            &mut going,
        );
        std::fs::remove_file(trial.root.join("open.waits")).unwrap();
        assert!(matches!(stopped, Err(Error::Cancelled)));
    };
    stop_at_open();
    assert!(!trial.has_the_app() && !trial.folder().exists());
    // Removed in APK Starter's own window, which kept what was saved in it: that is not
    // deleted with it.
    let saves = trial.root.join(".var/app/io.github.Jimbambuli.ApkStarter/data/data").join(PACKAGE);
    std::fs::create_dir_all(&saves).unwrap();
    stop_at_open();
    assert!(saves.exists() && !trial.asked().contains(&"uninstall".to_string()));
    assert!(may_have_saves(None, PACKAGE), "it could not be looked for");
    std::fs::remove_dir_all(&saves).unwrap();
    std::fs::remove_dir_all(trial.root.join("has")).unwrap();
    // One that was here before keeps what was saved in it.
    trial.install(SIGNER).unwrap();
    stop_at_open();
    assert!(trial.has_the_app() && trial.folder().join("run").is_file());
    // Also one that Teacake was given without Crumpet.
    std::fs::remove_dir_all(trial.folder()).unwrap();
    stop_at_open();
    assert!(trial.has_the_app());
}

/// Two Crumpet apps install the same game: whoever comes second waits, and stopping that
/// one takes nothing from the first.
#[test]
fn stopping_a_second_install_leaves_the_first_alone() {
    let trial = Trial::new("two");
    trial.install(SIGNER).unwrap();
    crate::install::remove_placed(&trial.dirs, &trial.folder().join("run"));
    trial.asked();
    let first = turn_at(&trial.dirs, PACKAGE, &mut || true).unwrap();
    let file = trial.root.join("game.apk");
    let asked = || std::fs::read_to_string(trial.root.join("asked")).unwrap_or_default();
    let since = Cell::new(None);
    // (Stopped a while after it had nothing left to do but wait.)
    let mut going = |_: u64, _: Option<u64>| {
        if asked().contains("--json info") && since.get().is_none() {
            since.set(Some(std::time::Instant::now()));
        }
        since.get().is_none_or(|since| since.elapsed().as_millis() < 1500)
    };
    let stopped =
        install_with(&Nothing, &trial.dirs, trial.place(), listed(), &asset(PACKAGE, SIGNER), &file, None, &mut going);
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert_eq!(trial.asked(), ["info"], "it neither installed nor uninstalled");
    drop(first);
    trial.install(SIGNER).unwrap();
}

/// The person has Droidloom: new apps run in that, need no other engine, and stay in the one
/// they are in.
#[test]
fn an_app_runs_in_droidloom_where_the_person_set_that_up() {
    let trial = Trial::new("droidloom");
    let old = trial.install(SIGNER).unwrap();
    trial.asked();
    let programs = DROIDLOOMS_PROGRAMS.map(|name| trial.root.join("bin").join(name));
    a_program(&programs[0], "#!/bin/sh\n");
    // Without `adb`, Teacake could not remove an app from it.
    assert!(!has_droidloom(&trial.dirs));
    a_program(&programs[1], "#!/bin/sh\n");
    assert!(has_droidloom(&trial.dirs));
    let opens = |trial: &Trial| trial.asked_whole().into_iter().find(|line| line.contains(" open ")).unwrap();
    trial.install(SIGNER).unwrap();
    assert!(opens(&trial).contains("--engine apk-starter"), "it stays where its saves are");
    remove(&trial.dirs, &old).unwrap();
    assert!(!trial.has_the_app());
    trial.asked();

    // Not one made for an Android that this one refuses.
    let mut ancient = asset(PACKAGE, SIGNER);
    ancient.info.as_mut().unwrap().android.as_mut().unwrap().target_sdk = Some(19);
    assert_eq!(Engine::to_install_in(&trial.dirs, &trial.folder(), &ancient), Engine::ApkStarter);

    std::fs::remove_dir_all(trial.root.join("flatpak")).unwrap();
    let run = trial.install(SIGNER).unwrap();
    let asked = trial.asked_whole();
    assert!(!asked.iter().any(|line| line.contains("setup")), "{asked:?}");
    assert!(asked.last().unwrap().ends_with("--engine droidloom --no-launch"), "{asked:?}");
    assert!(started(&run));
    assert_eq!(trial.asked_whole(), [format!("launch {PACKAGE} --engine droidloom")]);
    trial.install(SIGNER).unwrap();
    assert!(opens(&trial).contains("--engine droidloom"));

    // Another program of APK Starter's is no reason not to remove it.
    a_program(&trial.root.join("bin/apk-starter"), "#!/bin/sh\n");
    assert!(stays_behind(&trial.dirs, &run).is_none());
    trial.fails("uninstall", "install", "this needs adb");
    assert!(detail(remove(&trial.dirs, &run).unwrap_err()).contains("adb") && run.is_file());
    std::fs::remove_file(trial.root.join("uninstall.fails")).unwrap();
    trial.asked();
    remove(&trial.dirs, &run).unwrap();
    assert_eq!(trial.asked_whole(), [format!("--json uninstall {PACKAGE} --engine droidloom")]);
    assert!(!trial.folder().exists() && !trial.root.join("droidloom").join(PACKAGE).exists());

    // With Droidloom gone there is nothing to ask, and that is said.
    std::fs::remove_file(trial.root.join("bin/apk-starter")).unwrap();
    let run = trial.install(SIGNER).unwrap();
    std::fs::remove_file(&programs[0]).unwrap();
    trial.asked();
    assert!(stays_behind(&trial.dirs, &run).unwrap().starts_with("Droidloom had been removed"));
    remove(&trial.dirs, &run).unwrap();
    assert!(trial.asked().is_empty() && !trial.folder().exists());
}

/// Only Teacake's own build of the engine keeps apps apart.
#[test]
fn an_app_is_not_started_in_another_engine() {
    let trial = Trial::new("another");
    let run = trial.install(SIGNER).unwrap();
    trial.asked();
    let engine = trial.root.join("flatpak/app/io.github.Jimbambuli.ApkStarter/x86_64");
    std::fs::rename(engine.join("teacake"), engine.join("stable")).unwrap();
    assert!(!started(&run) && trial.asked_whole().is_empty());
    std::fs::rename(engine.join("stable"), engine.join("teacake")).unwrap();
    assert!(started(&run));
}

/// What an update left behind under another name is cleared by itself, but never an app with
/// what was saved in it; and it is no app that runs as one file, nor asked for its icon.
#[test]
fn an_android_app_is_never_cleared_away_by_itself() {
    let trial = Trial::new("cleared");
    let run = trial.install(SIGNER).unwrap();
    let new = trial.dirs.applications.join("new.AppImage");
    std::fs::write(&new, "new").unwrap();
    let library: crumpet_fetch::library::Library = serde_json::from_value(serde_json::json!({"library": [
        {"id": "fdroid:org.example.mines", "name": "Mines", "version": "1", "path": new, "store_managed": true,
         "left_behind": [run]},
        {"id": "fdroid:org.example.mines2", "name": "Mines", "version": "1", "path": run, "store_managed": true}]}))
    .unwrap();
    let mut alone = library.clone();
    alone.library.pop();
    trial.asked();
    crate::install::clear_left_behind(&trial.dirs, &alone, None);
    assert!(run.is_file() && trial.has_the_app() && trial.asked_whole().is_empty());
    let report = crate::storage::measure(&trial.dirs, &trial.dirs.downloads, &library.library[1..]);
    assert!(report.largest.is_empty(), "{:?}", report.largest);
    crate::install::add_menu_entry(&trial.dirs, "fdroid:org.example.mines", "Mines", &run).unwrap();
    assert!(trial.asked_whole().is_empty(), "asked for its icon, it would have started");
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
    let named = |url: &str| asked_for(&Asset { url: url.to_string(), ..asset(PACKAGE, "") });
    assert_eq!(named("https://f-droid.org/repo/org.example.mines_12.apk").as_deref(), Some(PACKAGE));
    for bad in [
        "https://f-droid.org/repo/..%2F_12.apk",
        "https://f-droid.org/repo/_12.apk",
        "https://f-droid.org/repo/a",
        MAKERS,
    ] {
        assert_eq!(named(bad), None, "{bad}");
    }
}

/// A repository's app is the one its id names, whatever its file is called.
#[test]
fn which_app_a_file_has_to_be_of_comes_from_what_was_asked_for() {
    let trial = Trial::new("wanted");
    let run = trial.install(SIGNER).unwrap();
    let mines = Wanted::Package(PACKAGE.to_string());
    let file = Asset { url: "https://apt.example/repo/mines-release.apk".to_string(), ..asset(PACKAGE, "") };
    let of = |id: &str, here: Option<&Path>, file: &Asset| {
        let here = here.map(entry_at);
        wanted(&trial.dirs, Some(ForApp { id, here: here.as_ref() }), file)
    };
    assert_eq!(of("fdroid:org.example.mines", None, &file), mines);
    assert_eq!(of("repo:izzyondroid/org.example.mines", None, &file), mines);
    assert_eq!(wanted(&trial.dirs, None, &asset(PACKAGE, "")), mines, "by F-Droid's name for it");
    let makers = Asset { url: MAKERS.to_string(), ..file };
    assert_eq!(of("github:example/mines", None, &makers), Wanted::ItsOwn, "its name says nothing");
    assert_eq!(of("github:example/mines", Some(&run), &makers), Wanted::SameAs(PACKAGE.to_string()));
    // (It was an AppImage before.)
    let elsewhere = trial.dirs.applications.join("mines.AppImage");
    assert_eq!(of("github:example/mines", Some(&elsewhere), &makers), Wanted::ItsOwn);
}

/// No signed list says who made a project's own file. The first is trusted, and from then on
/// only whoever signed that one.
#[test]
fn a_projects_own_app_is_updated_only_by_whoever_signed_the_first() {
    let trial = Trial::new("makers");
    // Not without knowing who signed it, nor as nothing at all.
    let unsigned = r#""signature":{"valid":false,"reason":"no signature"},"#;
    let broken = &signed_by(&[SIGNER]).replace("true", "false");
    for signature in ["", unsigned, broken, &signed_by(&[]), &signed_by(&["not a checksum"])] {
        assert!(detail(trial.install_makers(None, signature).unwrap_err()).contains("who signed"), "{signature}");
        assert_eq!(trial.asked(), ["info"], "nor is the engine fetched for it");
    }
    trial.says(
        "info.says",
        &info("../../elsewhere", true, true).replace("\"compatible\"", &(signed_by(&[SIGNER]) + "\"compatible\"")),
    );
    assert!(detail(trial.install_makers_as_said(None).unwrap_err()).contains("which app it is"));
    assert_eq!(trial.asked(), ["info"]);

    let run = trial.install_makers(None, &signed_by(&[SIGNER])).unwrap();
    assert_eq!(run, trial.folder().join("run"));
    assert_eq!(std::fs::read_to_string(trial.folder().join("signer")).unwrap(), SIGNER);
    trial.asked();
    for here in [Some(run.as_path()), None] {
        assert!(detail(trial.install_makers(here, &signed_by(&[OTHER])).unwrap_err()).contains("isn't signed by"));
        assert_eq!(trial.asked(), ["info"], "Teacake would have installed it");
    }
    trial.install_makers(Some(&run), &signed_by(&[SIGNER])).unwrap();
    // Another app under the same project's name does not come in as its update.
    trial.asked();
    let other =
        info("org.example.other", true, true).replace("\"compatible\"", &(signed_by(&[SIGNER]) + "\"compatible\""));
    trial.says("info.says", &other);
    assert!(detail(trial.install_makers_as_said(Some(&run)).unwrap_err()).contains("another app"));
    assert_eq!(trial.asked(), ["info"]);
    // Nor does the project's copy take the place of a repository's that somebody else signed.
    remove(&trial.dirs, &run).unwrap();
    trial.says("info.says", &info(PACKAGE, true, true));
    trial.install(OTHER).unwrap();
    assert!(trial.install_makers(None, &signed_by(&[SIGNER])).is_err());
}

/// Teacake then installs the official engine and says that all is well.
#[test]
fn without_teacakes_own_engine_nothing_is_installed() {
    let trial = Trial::new("engine");
    trial.says("no-engine", "");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("kept apart"));
    assert_eq!(trial.asked(), ["info", "setup"]);
    assert!(!trial.folder().exists());
    // What Teacake installed instead does not stay, or is said to.
    assert_eq!(trial.builds().len(), 0);
    let asked = std::fs::read_to_string(trial.root.join("flatpak-asked")).unwrap();
    let build = "app/io.github.Jimbambuli.ApkStarter/x86_64/stable";
    assert_eq!(asked, format!("uninstall --user --noninteractive {build}\n"));
    trial.says("flatpak-fails", "");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("is still there"));
    // One that was there before is the person's.
    std::fs::remove_file(trial.root.join("flatpak-fails")).unwrap();
    assert!(!detail(trial.install(SIGNER).unwrap_err()).contains("is still there"));
    assert_eq!(trial.builds(), ["x86_64/stable"]);
    trial.asked();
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
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("needs Flatpak"));
    // (As `Dirs` has it on a real computer: a name, found by the system. Any program does.)
    trial.dirs.flatpak = PathBuf::from("true"); // (not shown)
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
    assert!(!crate::install::remove_placed(&trial.dirs, &run) && run.is_file());
    // Nor while Teacake would ask another engine, which does not have it.
    let other = trial.root.join("bin/apk-starter");
    a_program(&other, "#!/bin/sh\n");
    assert!(detail(remove(&trial.dirs, &run).unwrap_err()).contains("apk-starter") && run.is_file());
    std::fs::remove_file(other).unwrap();
    // Nor is it believed to be gone where Teacake cannot say what is there.
    trial.fails("uninstall", "general", "not installed");
    trial.fails("list", "general", "no answer");
    assert!(remove(&trial.dirs, &run).is_err() && run.is_file());
    assert!(stays_behind(&trial.dirs, &run).is_none());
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
    // Removed already without Crumpet, it is only forgotten. (Teacake 0.1.0 says no more of
    // that than that it failed, and leaves what was saved in it. Later ones take that away.)
    list(PACKAGE, "droidloom");
    for later in ["0.1.1", "0.2.0", "0.10.0"] {
        trial.says("version", &format!("teacake {later}"));
        assert!(stays_behind(&trial.dirs, &run).is_none(), "{later}");
        assert!(remove(&trial.dirs, &run).is_err() && run.is_file(), "{later}: what was saved may still be there");
    }
    trial.fails("uninstall", "not_installed", "not there");
    let (kept, runs) = (trial.folder(), trial.root.join("kept"));
    std::fs::create_dir(&runs).unwrap();
    std::fs::copy(kept.join("run"), runs.join("run")).unwrap();
    remove(&trial.dirs, &run).unwrap();
    assert!(!kept.exists(), "nothing of it was there");
    std::fs::rename(runs, kept).unwrap();
    trial.fails("uninstall", "general", "not installed");
    trial.says("version", "teacake 0.1.0");
    assert!(stays_behind(&trial.dirs, &run).unwrap().starts_with("This app had been removed"));
    // Its entry in the app menu goes, and nobody else's.
    std::fs::create_dir_all(&trial.dirs.menu).unwrap();
    let entry = |name: &str, package: &str| {
        let path = trial.dirs.menu.join(format!("{name}.desktop"));
        std::fs::write(&path, format!("[Desktop Entry]\nName=Mines\nX-Teacake-Package={package}\n")).unwrap();
        path
    };
    let its = entry(&format!("io.github.Jimbambuli.ApkStarter.{PACKAGE}"), PACKAGE);
    let others = entry(&format!("droidloom.{PACKAGE}"), PACKAGE);
    remove(&trial.dirs, &run).unwrap();
    assert!(!trial.folder().exists() && !its.exists() && others.exists());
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
    assert!(stays_behind(&trial.dirs, &run).unwrap().starts_with("APK Starter had been removed"));
    // (An entry with its name that Teacake did not write is not Crumpet's to take.)
    std::fs::create_dir_all(&trial.dirs.menu).unwrap();
    let entry = trial.dirs.menu.join(format!("io.github.Jimbambuli.ApkStarter.{PACKAGE}.desktop"));
    std::fs::write(&entry, "[Desktop Entry]\nName=Mines\n").unwrap();
    remove(&trial.dirs, &run).unwrap();
    assert_eq!(trial.asked().len(), 0);
    assert!(!trial.folder().exists() && entry.exists());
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
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("needs Teacake"), "no version to fetch yet");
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
    // Stopped, it is not installed all the same.
    trial.asked();
    let stopped = trial.install_from(&Stopped, Some(newer), SIGNER);
    assert!(matches!(stopped, Err(Error::Cancelled)) && trial.asked().is_empty());
    site.fails.set(false);
    trial.install_from(&site, Some(newer), SIGNER).unwrap();
    trial.install_from(&Nothing, Some(newer), SIGNER).expect("it is here at the same place");
    // Another Crumpet app goes with an older one: what the newer mended is not undone.
    trial.install_from(&Nothing, Some(PINNED), SIGNER).expect("the newer one stays");
    // The system's own is used as it is.
    std::fs::remove_file(own).unwrap();
    a_program(&trial.root.join("bin/teacake"), &TEACAKE.replace("@HERE@", &trial.root.display().to_string()));
    trial.install_from(&Nothing, Some(newer), SIGNER).unwrap();
}

/// An app the person has in Droidloom by other means is theirs: nothing goes over it, and
/// nothing here would later take it away.
#[test]
fn an_app_that_is_in_droidloom_already_is_left_alone() {
    let trial = Trial::new("theirs");
    trial.has_droidlooms_programs();
    let theirs = trial.root.join("droidloom").join(PACKAGE);
    std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    std::fs::write(&theirs, "").unwrap();
    for refused in [trial.install(SIGNER), trial.install_makers(None, &signed_by(&[SIGNER]))] {
        assert!(detail(refused.unwrap_err()).contains("in Droidloom already"));
    }
    assert!(theirs.exists() && !trial.folder().exists());
    assert_eq!(trial.asked(), ["info", "info"]);
    // Nor is anything installed where that cannot be found out.
    std::fs::remove_file(&theirs).unwrap();
    trial.fails("list", "engine_start", "Droidloom did not start");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("did not start"));
    std::fs::remove_file(trial.root.join("list.fails")).unwrap();

    // One that this was installing when it was cut off is not somebody's: it goes on, for
    // whoever signed that one. (And it was not taken out: what may be saved there cannot be
    // seen.)
    trial.fails("open", "install", "no");
    trial.asked();
    assert!(trial.install(SIGNER).is_err());
    assert_eq!(trial.asked(), ["info", "open"]);
    assert!(theirs.exists() && !trial.folder().exists());
    std::fs::remove_file(trial.root.join("open.fails")).unwrap();
    assert!(detail(trial.install(OTHER).unwrap_err()).contains("in Droidloom already"));
    trial.install(SIGNER).unwrap();
    // Once it is in, the note of it is gone.
    std::fs::remove_dir_all(trial.folder()).unwrap();
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("in Droidloom already"));
}

/// Without Landlock Teacake's own engine runs apps all the same, kept apart from nothing.
#[test]
fn where_apps_are_not_kept_apart_none_is_installed_outside_droidloom() {
    let trial = Trial::new("open");
    trial.says("no-landlock", "");
    assert!(detail(trial.install(SIGNER).unwrap_err()).contains("apart from your files"));
    assert_eq!(trial.asked(), ["info"], "nor is the engine fetched for it");
    trial.has_droidlooms_programs();
    trial.install(SIGNER).unwrap();
}

/// What was saved in an app that is gone is not for whoever calls their app the same.
#[test]
fn a_projects_app_does_not_get_what_another_of_its_name_saved() {
    for kind in ["data", "sandbox"] {
        let trial = Trial::new(kind);
        let saved = trial.root.join(".var/app/io.github.Jimbambuli.ApkStarter/data").join(kind).join(PACKAGE);
        std::fs::create_dir_all(&saved).unwrap();
        let refused = trial.install_makers(None, &signed_by(&[SIGNER])).unwrap_err();
        assert!(detail(refused).contains("still here"));
        assert!(!trial.asked().contains(&"open".to_string()));
        // A signed list says whose the name is.
        let run = trial.install(SIGNER).unwrap();
        // And an app that is here has its own.
        trial.install_makers(Some(&run), &signed_by(&[SIGNER])).unwrap();
        remove(&trial.dirs, &run).unwrap();
        std::fs::remove_dir_all(saved).unwrap();
        trial.install_makers(None, &signed_by(&[SIGNER])).unwrap();
    }
}

/// The catalog is told which apps of the library are Android's, and what each is in.
#[test]
fn the_android_apps_of_the_library_are_known_with_their_engine() {
    let trial = Trial::new("known");
    let run = trial.install(SIGNER).unwrap();
    let library: crumpet_fetch::library::Library = serde_json::from_value(serde_json::json!({"library": [
        {"id": "github:example/mines", "name": "Mines", "version": "1", "path": run, "file": "mines-1.apk"},
        {"id": "github:example/lamp", "name": "Lamp", "version": "1", "path": "/apps/lamp"},
        {"id": "flathub:org.example.Tern", "name": "Tern", "version": "1", "label": "Flatpak"}]}))
    .unwrap();
    let known = |droidloom| {
        let (id, package) = ("github:example/mines".to_string(), PACKAGE.to_string());
        [crumpet_fetch::catalog::AndroidHere { id, package, file: "mines-1.apk".to_string(), droidloom }]
    };
    assert_eq!(here(&trial.dirs, &library), known(false));
    std::fs::write(trial.folder().join("engine"), DROIDLOOM).unwrap();
    assert_eq!(here(&trial.dirs, &library), known(true));
    // One that the library brought from another device is named, and as one that is not here.
    let brought: crumpet_fetch::library::Library = serde_json::from_value(serde_json::json!({"library": [
        {"id": "github:example/mines", "name": "Mines", "version": "1", "label": "APK · Universal"},
        {"id": "github:example/lamp", "name": "Lamp", "version": "1", "label": "AppImage · x86_64"}]}))
    .unwrap();
    let ids = |dirs: &Dirs| here(dirs, &brought).into_iter().map(|app| (app.id, app.package)).collect::<Vec<_>>();
    assert_eq!(ids(&trial.dirs), [("github:example/mines".to_string(), String::new())]);
}

/// Removing an app that a version made for Linux took the place of removes the Android one.
#[test]
fn an_android_app_left_behind_goes_with_the_app() {
    let trial = Trial::new("behind");
    let run = trial.install(SIGNER).unwrap();
    let new = trial.dirs.applications.join("new.AppImage");
    std::fs::write(&new, "new").unwrap();
    let mut library: crumpet_fetch::library::Library = serde_json::from_value(serde_json::json!({"library": [
        {"id": "github:example/mines", "name": "Mines", "version": "2", "path": new, "store_managed": true,
         "left_behind": [run]}]}))
    .unwrap();
    let entry = library.remove("github:example/mines").unwrap();
    // Where Teacake cannot, nothing is taken for removed.
    trial.fails("uninstall", "engine_start", "it did not start");
    assert!(!crate::install::remove_app(&trial.dirs, &library, &entry));
    assert!(new.exists() && run.exists() && is_still_here(&trial.dirs, &library, &entry));
    // (Asked before the entry is out of the library, the answer is the same.)
    let itself = crumpet_fetch::library::InstalledApp {
        path: Some(run.to_string_lossy().to_string()),
        left_behind: Vec::new(),
        ..entry.clone()
    };
    let whole = crumpet_fetch::library::Library { library: vec![itself.clone()], ..Default::default() };
    assert!(is_still_here(&trial.dirs, &whole, &itself));
    std::fs::remove_file(trial.root.join("uninstall.fails")).unwrap();
    std::fs::write(trial.root.join("has").join(PACKAGE), "").unwrap();
    assert!(crate::install::remove_app(&trial.dirs, &library, &entry));
    assert!(!is_still_here(&trial.dirs, &library, &entry));
    assert!(!new.exists() && !run.exists() && !trial.has_the_app());
}

/// What was left behind in an Applications folder that is not this one is not Teacake's to
/// remove here, and does not keep the app itself from being removed.
#[test]
fn an_android_app_of_another_applications_folder_does_not_hold_a_removal_up() {
    let trial = Trial::new("elsewhere");
    let other = trial.root.join("old-home/Applications/Android").join(PACKAGE).join("run");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, "run").unwrap();
    std::fs::create_dir_all(&trial.dirs.applications).unwrap();
    let new = trial.dirs.applications.join("new.AppImage");
    std::fs::write(&new, "new").unwrap();
    let mut library: crumpet_fetch::library::Library = serde_json::from_value(serde_json::json!({"library": [
        {"id": "github:example/mines", "name": "Mines", "version": "2", "path": new, "store_managed": true,
         "left_behind": [other]}]}))
    .unwrap();
    let entry = library.remove("github:example/mines").unwrap();
    assert!(crate::install::remove_app(&trial.dirs, &library, &entry));
    assert!(!new.exists() && other.exists());
}

/// Who signed the copy that is here is asked once no other install of it is under way: that
/// one may just be writing it down.
#[test]
fn an_install_that_waited_looks_again_at_who_signed_the_other() {
    let trial = Trial::new("waited");
    std::fs::create_dir_all(runner_home(&trial.dirs)).unwrap();
    let other = crumpet_fetch::turn::Turn::now(&runner_home(&trial.dirs).join(PACKAGE)).unwrap();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| trial.install(SIGNER));
        // (It has read the file, and what comes next is its turn.)
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !std::fs::read_to_string(trial.root.join("asked")).is_ok_and(|asked| asked.contains(" info ")) {
            assert!(std::time::Instant::now() < until, "it never asked");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        write_start(&trial.dirs, Path::new("/teacake"), &trial.folder(), Engine::ApkStarter, PACKAGE, OTHER).unwrap();
        drop(other);
        assert!(detail(waiting.join().unwrap().unwrap_err()).contains("isn't signed by"));
    });
    assert!(!trial.asked().contains(&"open".to_string()));
}
