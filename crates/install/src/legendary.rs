//! Epic's games, through Legendary.
//!
//! Legendary (GPL-3.0, github.com/legendary-gl/legendary) speaks to Epic as Epic's own
//! launcher does. Crumpet does not contain it: its makers' own release is fetched when
//! the person first signs in to Epic, checked against a pinned SHA-256, and run as a
//! program of its own, told what to do on its command line and answering in lines of text.
//!
//! ```text
//! Applications/Epic/.legendary/legendary-<version>   the program
//! Applications/Epic/.legendary/data/                 what it keeps: which games are here
//! Applications/Epic/<game>/                          a game, on Windows and macOS
//! Applications/Windows/<game>/game/                  a game, on Linux, beside its Windows
//! ```
//!
//! **The person's Epic session.** Legendary keeps it in a file, `user.json`, that anyone
//! who can read the person's files could read. Crumpet keeps it in the keyring and gives
//! it to Legendary only while it is needed: written just before, taken back as soon as
//! Legendary has signed in, and removed. On Linux the file is in the session's own folder
//! in memory (`$XDG_RUNTIME_DIR`), never on a disk; elsewhere it is a file only the
//! person can read, for those seconds. Epic gives a new key as the old is used, so one
//! asker at a time has it, whichever of Crumpet's apps that is.
//!
//! The one-time codes (from the sign-in page, and the one a starting game is told) are on
//! command lines, where other programs of the same person can see them for a moment. That
//! is how Epic's own launcher starts games too. Each is good once.
//!
//! **What it tells others.** When it signs in, Legendary asks its makers' server
//! (`api.legendary.gl`) at most once a day for the version numbers Epic's launcher goes
//! by, without which Epic can refuse it. Nothing of the person is in that question.
//!
//! [Read from Legendary 0.21.1's source, and that version run on Arch, on 2026-12-24:
//! it starts, and says that a made-up code was refused. Signing in, listing, downloading
//! and starting a real game have not been tried, nor anything on Windows or macOS.]

use crate::install::Dirs;
use crumpet_fetch::account::{epic_app_ok, EpicAccount};
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use crumpet_fetch::turn::Turn;
use crumpet_fetch_accounts::epic_account::{self, Kept};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// The version of Legendary that is fetched.
pub const VERSION: &str = "0.21.1";

/// Told of what has come in, of how much; answers whether to go on.
pub type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>) -> bool;

/// Its program for this computer, and the SHA-256 it must have.
pub fn release() -> Option<(String, &'static str)> {
    let (name, sha256) = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        ("legendary_linux_x64", "dbed33bbe96031e65858233e4badf0a1d401bb6cb0cc995d1237cf3a0c826a45")
    // (not shown)
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        ("legendary_linux_arm64", "e901cb52ada10d5cef6ffb2a0985099958124457bfb455a571023d1e042143d9")
    // (not shown)
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        ("legendary_windows_x64.exe", "6be77857dc0a6dd33ea7442ce8b5291944ec6da53757f81ca95b57ce794baf5b")
    // (not shown)
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        ("legendary_windows_arm64.exe", "5ca178d75713cb92ee24daa5df1905c75f05b8b403383669ca7aa32a5809fba3")
    // (not shown)
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        ("legendary_macOS_x64", "3dfab50277284b5bb0104f8710e4ff1d9ff00c992e44f5843fd0c977c5cc99c4")
    // (not shown)
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        ("legendary_macOS_arm64", "d87978321dba9cb731fab40c72f0a30bed55baca8b5341ab21024c5733cd837e")
    // (not shown)
    } else {
        return None;
    };
    Some((format!("https://github.com/legendary-gl/legendary/releases/download/{VERSION}/{name}"), sha256))
    // (not shown)
}

/// Where Legendary and what it keeps live.
pub fn home(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Epic").join(".legendary")
}

fn data(dirs: &Dirs) -> PathBuf {
    home(dirs).join("data")
}

fn program(dirs: &Dirs) -> PathBuf {
    home(dirs).join(format!("legendary-{VERSION}{}", std::env::consts::EXE_SUFFIX))
    // (not shown)
}

static FETCHING: Mutex<()> = Mutex::new(());

/// Fetch Legendary unless it is here, check it is the file that was pinned, and put it in
/// place. Older versions are removed.
pub fn fetch(http: &dyn Http, dirs: &Dirs, progress: Progress) -> Result<PathBuf> {
    let (url, sha256) =
        release().ok_or_else(|| Error::Unsupported("Epic's games cannot be downloaded on this system.".into()))?;
    fetch_from(http, dirs, &url, sha256, progress)
}

pub fn fetch_from(http: &dyn Http, dirs: &Dirs, url: &str, sha256: &str, progress: Progress) -> Result<PathBuf> {
    let _one_at_a_time = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    let (home, target) = (home(dirs), program(dirs));
    if target.is_file() {
        return Ok(target);
    }
    std::fs::create_dir_all(&home)?;
    let part = home.join(format!(".fetching-{}", std::process::id())); // (not shown)
    let actual = http.download(url, &part, progress)?;
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(Error::DigestMismatch { expected: sha256.to_string(), actual });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&part, &target)?;
    for entry in std::fs::read_dir(&home)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with("legendary-") && entry.path() != target {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(target)
}

/// One use of the session at a time in this app; [`Turn`] keeps the others away.
static HOLDING: Mutex<()> = Mutex::new(());

/// The session, in the file Legendary reads it from: gone from there when this is.
struct Session<'a> {
    file: PathBuf,
    /// The file itself where `file` only points to it.
    real: PathBuf,
    /// What was lent, to tell whether the person signed in or out meanwhile.
    before: Option<String>,
    kept: &'a dyn Kept,
    _turn: Turn,
    _one: MutexGuard<'static, ()>,
}

impl<'a> Session<'a> {
    /// `signing_in` starts with none.
    fn open(dirs: &Dirs, kept: &'a dyn Kept, signing_in: bool) -> Result<Session<'a>> {
        let _one = HOLDING.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(&dirs.config)?;
        let _turn = Turn::wait(&dirs.config.join("epic-sign-in"));
        // Read only once it is this one's turn: it may just have been changed.
        let before = kept.session()?;
        if before.is_none() && !signing_in {
            return Err(crate::said::sign_in_to_epic());
        }
        let data = data(dirs);
        std::fs::create_dir_all(&data)?;
        #[cfg(unix)]
        {
            // Legendary writes files anyone may read: so nobody else gets into the folder.
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700))?;
        }
        let file = data.join("user.json");
        let _ = std::fs::remove_file(&file);
        let real = in_memory(&file).unwrap_or_else(|| file.clone());
        let session = Session { file, real, before, kept, _turn, _one };
        if let (Some(before), false) = (&session.before, signing_in) {
            private(&session.real, before)?;
        }
        Ok(session)
    }

    /// Take the session back, keeping what Epic changed in it. Legendary removes the file
    /// when Epic no longer takes what is in it.
    fn close(self) -> Result<String> {
        // (Asked of `file`: where that only points to the real one, it is the pointer that
        // Legendary removes.)
        let now = std::fs::read_to_string(&self.file).ok();
        let now = now.and_then(|text| epic_account::session_of(&text, cfg!(windows)));
        let now = now.ok_or_else(crate::said::sign_in_to_epic_again)?;
        // Signed out, or in as someone else, while this was going on. (A keyring that does
        // not answer says nothing of that, and may yet take the new session.)
        if self.kept.session().is_ok_and(|kept| kept != self.before) {
            return Err(crate::said::sign_in_to_epic());
        }
        if self.before.as_ref() != Some(&now) {
            self.kept.keep(&now)?;
        }
        Ok(now)
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.real);
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Have `file` point to one in the folder the system keeps in memory for whoever is
/// logged in; `None` where there is none.
#[cfg(target_os = "linux")]
fn in_memory(file: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let meta = std::fs::metadata(&folder).ok()?;
    // Theirs alone, as the specification has it: not a folder anyone may look into.
    if !folder.is_absolute() || meta.mode() & 0o077 != 0 {
        return None;
    }
    let real = folder.join(format!("crumpet-epic-{}.json", crumpet_fetch::http::hex(&digest(file))));
    let _ = std::fs::remove_file(&real);
    std::os::unix::fs::symlink(&real, file).ok()?;
    Some(real)
}

#[cfg(target_os = "linux")]
fn digest(file: &Path) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha256::digest(file.display().to_string())[..8].to_vec()
}

#[cfg(not(target_os = "linux"))]
fn in_memory(_: &Path) -> Option<PathBuf> {
    None
}

/// Write a file only the person can read, from its first byte.
fn private(file: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(file)?.write_all(text.as_bytes())?;
    Ok(())
}

/// What Legendary said, once it has ended.
struct Answer {
    /// Its answer proper.
    out: String,
    ended_well: bool,
    /// The last thing it called an error.
    wrong: String,
}

impl Answer {
    fn well(self) -> Result<String> {
        if self.ended_well {
            return Ok(self.out);
        }
        let said = if self.wrong.is_empty() { "It stopped without saying why.".to_string() } else { self.wrong };
        Err(crumpet_fetch::told::Told::new("Epic's games could not be reached.")
            .detail(format!("Legendary said: {said}"))
            .action(crumpet_fetch::told::Action::TryAgain)
            .into())
    }
}

/// What it calls an error, from a line of its log: "[cli] ERROR: …". Never with an
/// address in it, which could carry a key.
fn error_in(line: &str) -> Option<String> {
    let (_, said) = line.split_once("] ERROR: ").or_else(|| line.split_once("] CRITICAL: "))?;
    let said: Vec<&str> = said.split_whitespace().filter(|word| !word.contains("://")).collect();
    Some(said.join(" ").chars().take(300).collect())
}

/// Run Legendary and wait. `line` is given each line of its log as it comes; `going`
/// is asked twice a second whether to carry on.
fn run(
    dirs: &Dirs,
    words: &[&str],
    line: &mut dyn FnMut(&str) -> Result<()>,
    going: &mut dyn FnMut() -> bool,
) -> Result<Answer> {
    let program = program(dirs);
    // For Linux it is a Python program in one file; elsewhere it brings its own Python.
    let mut command = if cfg!(target_os = "linux") {
        let python = crate::winrun::python(dirs).ok_or_else(|| {
            crate::said::needs(
                "Install Python 3 to use your Epic games.",
                "Legendary, which downloads them, needs Python 3, and it isn't on this device.",
                crumpet_fetch::told::Helper::Python,
            )
        })?;
        let mut command = Command::new(python);
        // (-I: nothing lying in a folder of the person's is taken for a part of it.)
        command.arg("-I").arg(&program);
        command
    } else {
        Command::new(&program)
    };
    command.args(words).env("LEGENDARY_CONFIG_PATH", data(dirs)).env("PYTHONUTF8", "1").env("PYTHONUNBUFFERED", "1");
    command.current_dir(home(dirs));
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        // It starts helpers of its own to download with: stopped together.
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no window of its own
    }
    let mut child = command.spawn()?;
    let (out, log) = (child.stdout.take(), child.stderr.take());
    let answer = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut out) = out {
            let _ = std::io::Read::read_to_end(&mut out, &mut text);
        }
        String::from_utf8_lossy(&text).to_string()
    });
    let (said, lines) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let Some(log) = log else { return };
        let mut log = std::io::BufReader::new(log);
        let mut one = Vec::new();
        while log.read_until(b'\n', &mut one).is_ok_and(|read| read > 0) {
            if said.send(String::from_utf8_lossy(&one).trim_end().to_string()).is_err() {
                return;
            }
            one.clear();
        }
    });
    let mut wrong = String::new();
    let stopped = loop {
        match lines.recv_timeout(Duration::from_millis(500)) {
            Ok(one) => {
                if let Some(error) = error_in(&one) {
                    wrong = error;
                }
                if let Err(e) = line(&one) {
                    break Some(e);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
        }
        if !going() {
            break Some(Error::Cancelled);
        }
    };
    if let Some(why) = stopped {
        stop(&mut child);
        return Err(why);
    }
    let ended_well = child.wait()?.success();
    Ok(Answer { out: answer.join().unwrap_or_default(), ended_well, wrong })
}

/// Ask Legendary to stop, as Ctrl+C would, so that it notes how far it came and can go
/// on from there; and make it, with all it started, if it has not in ten seconds.
fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    if let Ok(group) = libc::pid_t::try_from(child.id()) {
        // SAFETY: signals to the group of the program started here, which is its own
        // leader and has not been waited for, so the number is still its.
        unsafe { libc::kill(-group, libc::SIGINT) };
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if matches!(child.try_wait(), Ok(None)) {
            // SAFETY: as above.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
    }
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).output();
    let _ = child.kill();
    let _ = child.wait();
}

fn quiet() -> impl FnMut(&str) -> Result<()> {
    |_| Ok(())
}

/// Sign in with the one-time code Epic's page ended with: the session goes to the
/// keyring, and what the account owns is answered.
pub fn sign_in(
    http: &dyn Http,
    dirs: &Dirs,
    kept: &dyn Kept,
    code: &str,
    going: &mut dyn FnMut() -> bool,
) -> Result<EpicAccount> {
    let code = epic_account::code_of(code).ok_or_else(|| Error::Parse("Epic's answer could not be read.".into()))?;
    fetch(http, dirs, &mut |_, _| going())?;
    let session = Session::open(dirs, kept, true)?;
    run(dirs, &["auth", "--code", &code], &mut quiet(), going)?;
    // (It ends well also when Epic refused the code: only the session tells.)
    session.close().map_err(|e| match e {
        e @ Error::Io(_) => e,
        _ if matches!(kept.session(), Ok(Some(_))) => crate::said::sign_in_to_epic_again(),
        _ => Error::NotFound("Epic did not know that sign-in. Try signing in again.".into()),
    })?;
    library(http, dirs, kept, going)
}

/// What the account owns now.
pub fn library(http: &dyn Http, dirs: &Dirs, kept: &dyn Kept, going: &mut dyn FnMut() -> bool) -> Result<EpicAccount> {
    fetch(http, dirs, &mut |_, _| going())?;
    let session = Session::open(dirs, kept, false)?;
    let platform = if cfg!(target_os = "macos") { "Mac" } else { "Windows" };
    let answer = run(dirs, &["list", "--json", "--platform", platform], &mut quiet(), going)?;
    // The session first: a new key is not to be lost for a list that could not be read.
    let session = session.close()?;
    Ok(EpicAccount { name: epic_account::name_in(&session), owned: epic_account::owned(&answer.well()?)? })
}

/// Signed out: nothing of the account is left with Legendary. The games stay. (The
/// keyring's own entry is for whoever called to forget.)
pub fn signed_out(dirs: &Dirs) {
    let _one = HOLDING.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = Turn::wait(&dirs.config.join("epic-sign-in"));
    for name in ["user.json", "entitlements.json", "assets.json"] {
        let _ = std::fs::remove_file(data(dirs).join(name));
    }
    let _ = std::fs::remove_dir_all(data(dirs).join("metadata"));
    let _ = std::fs::remove_dir_all(data(dirs).join("tmp"));
}

/// A game Legendary has put on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    pub folder: PathBuf,
    pub program: PathBuf,
    /// What the game is always told when it starts.
    pub words: Vec<String>,
    pub version: String,
}

/// The game as Legendary's own notes have it, where it is here whole.
pub fn here(dirs: &Dirs, app: &str) -> Option<Here> {
    let read = |file: PathBuf| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(file).ok()?).ok();
    let noted = read(data(dirs).join("installed.json"))?.get(app)?.clone();
    let folder = PathBuf::from(noted["install_path"].as_str()?);
    // Written the Windows way at times; plain names only, so it stays in the folder.
    let mut program = folder.clone();
    for part in noted["executable"].as_str()?.split(['\\', '/']).filter(|part| !part.is_empty()) {
        if matches!(part, "." | "..") || part.contains(':') {
            return None;
        }
        program.push(part);
    }
    let mut words = crate::install::gog::words_of(noted["launch_parameters"].as_str().unwrap_or_default());
    if let Some(about) = read(data(dirs).join("metadata").join(format!("{app}.json"))) {
        let more = about["metadata"]["customAttributes"]["AdditionalCommandLine"]["value"].as_str();
        words.extend(crate::install::gog::words_of(more.unwrap_or_default().trim()));
    }
    let version = noted["version"].as_str().unwrap_or_default().to_string();
    (program != folder && program.is_file()).then_some(Here { folder, program, words, version })
}

/// Have Legendary forget a game whose folder is gone (it was removed here, or by hand):
/// it would otherwise take the next install for an update of what is not there.
fn forget_missing(dirs: &Dirs, app: &str) -> Result<()> {
    let file = data(dirs).join("installed.json");
    let Some(mut all) =
        std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return Ok(());
    };
    let at = all.get(app).and_then(|game| game["install_path"].as_str()).map(str::to_string);
    let gone = at.as_deref().is_some_and(|at| !Path::new(at).is_dir());
    if let (true, Some(games)) = (gone, all.as_object_mut()) {
        // (Its extra content is noted with the same folder.)
        games.retain(|_, game| game["install_path"].as_str() != at.as_deref());
        let part = file.with_extension("part");
        std::fs::write(&part, all.to_string())?;
        std::fs::rename(&part, &file)?;
    }
    Ok(())
}

/// How far a download is, from Legendary's log.
#[derive(Debug, Default, PartialEq)]
struct Far {
    whole: Option<u64>,
    done: u64,
}

impl Far {
    /// Take in a line; says whether it told anything new.
    fn hear(&mut self, line: &str) -> bool {
        if let Some((_, rest)) = line.split_once("Download size: ") {
            let size = rest.split_whitespace().next().and_then(|n| n.parse::<f64>().ok());
            self.whole = size.map(|mib| (mib * 1024.0 * 1024.0) as u64);
            return self.whole.is_some();
        }
        let share = line.split_once("= Progress: ").and_then(|(_, rest)| rest.split_once('%'));
        let Some(share) = share.and_then(|(share, _)| share.parse::<f64>().ok()) else { return false };
        self.done = (self.whole.unwrap_or(0) as f64 * share.clamp(0.0, 100.0) / 100.0) as u64;
        true
    }
}

/// Download a game the account owns into `folder`, or bring it up to date there. One that
/// was stopped goes on from where it was.
pub fn download(
    http: &dyn Http,
    dirs: &Dirs,
    kept: &dyn Kept,
    app: &str,
    os: &str,
    folder: &Path,
    progress: Progress,
) -> Result<Here> {
    if !epic_app_ok(app) {
        return Err(Error::Unsupported("That is not a game from an Epic library.".into()));
    }
    fetch(http, dirs, progress)?;
    forget_missing(dirs, app)?;
    let (Some(base), Some(name)) =
        (folder.parent().and_then(Path::to_str), folder.file_name().and_then(|n| n.to_str()))
    else {
        return Err(Error::Unsupported("The folder for the game has a name that cannot be used.".into()));
    };
    std::fs::create_dir_all(base)?;
    let platform = if os == "mac" { "Mac" } else { "Windows" };
    let words = [
        "-y",
        "install",
        app,
        "--base-path",
        base,
        "--game-folder",
        name,
        "--platform",
        platform,
        "--skip-sdl",
        "--skip-dlcs",
    ];
    install(dirs, kept, &words, progress)?;
    // Extra content that is a download of its own. One that will not come (given back at
    // Epic since) leaves the game as it is.
    for add_on in add_ons(dirs, app) {
        let words = ["-y", "install", &add_on, "--platform", platform, "--skip-sdl"];
        match install(dirs, kept, &words, progress) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => crate::install::journal::note(format!("Extra content was left out: {e}")),
            Ok(()) => {}
        }
    }
    here(dirs, app)
        .ok_or_else(|| Error::Unsupported("The game was downloaded, but what starts it was not found.".into()))
}

/// Run one of Legendary's installs, telling how far it is.
fn install(dirs: &Dirs, kept: &dyn Kept, words: &[&str], progress: Progress) -> Result<()> {
    let mut session = Some(Session::open(dirs, kept, false)?);
    let mut far = Far::default();
    let news = std::cell::Cell::new((0u64, None));
    let answer = run(
        dirs,
        words,
        &mut |line| {
            if far.hear(line) {
                news.set((far.done, far.whole));
                // It has signed in and knows what to fetch: the session is not left lying
                // there for the hours a download may take, and others may have it.
                if let Some(session) = session.take() {
                    session.close()?;
                }
            }
            Ok(())
        },
        &mut || {
            let (done, whole) = news.get();
            progress(done, whole)
        },
    );
    // (Stopped, or with nothing to fetch, it may still be there.)
    let closed = session.take().map_or(Ok(()), |session| session.close().map(|_| ()));
    let answer = answer?;
    if !answer.ended_well {
        closed?;
    }
    answer.well().map(|_| ())
}

/// What the account owns that goes into this game and is a download of its own, by the
/// names Epic downloads it by.
fn add_ons(dirs: &Dirs, app: &str) -> Vec<String> {
    let about = |file: &Path| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(file).ok()?).ok();
    let folder = data(dirs).join("metadata");
    let Some(game) = about(&folder.join(format!("{app}.json"))) else { return Vec::new() };
    let Some(id) = game["metadata"]["id"].as_str() else { return Vec::new() };
    let mut found: Vec<String> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| about(&entry.path()))
        .filter(|one| one["metadata"]["mainGameItem"]["id"].as_str() == Some(id))
        .filter(|one| one["asset_infos"].as_object().is_some_and(|on| !on.is_empty()))
        .filter_map(|one| one["app_name"].as_str().filter(|name| epic_app_ok(name)).map(str::to_string))
        .collect();
    found.sort();
    found
}

/// What a game is told so that it knows who is playing: a one-time code from Epic, good
/// for a few minutes, and the account's name and number. Asked just before it starts.
/// Many games start without it, signed out.
pub fn words_to_start(dirs: &Dirs, kept: &dyn Kept, app: &str) -> Result<Vec<String>> {
    if !epic_app_ok(app) || !program(dirs).is_file() {
        return Err(Error::Unsupported("That is not a game from an Epic library.".into()));
    }
    let session = Session::open(dirs, kept, false)?;
    let until = std::time::Instant::now() + Duration::from_secs(40);
    let words = ["launch", app, "--json", "--skip-version-check"];
    let answer = run(dirs, &words, &mut quiet(), &mut || std::time::Instant::now() < until);
    session.close()?;
    let said: serde_json::Value = serde_json::from_str(answer?.well()?.trim())
        .map_err(|_| Error::Parse("Legendary's answer could not be read.".into()))?;
    let words = said["egl_parameters"].as_array().into_iter().flatten();
    Ok(words.filter_map(|word| word.as_str().map(str::to_string)).collect())
}

#[cfg(all(test, unix))]
pub(crate) mod tests;
