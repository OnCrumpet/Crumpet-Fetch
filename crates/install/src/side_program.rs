//! Running somebody else's program for the person: one that is fetched whole from its
//! makers when it is first needed, told what to do on its command line, and answers in
//! lines of text (`legendary`, `nile`).

use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::http::Http;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

/// Told of what has come in, of how much; answers whether to go on.
pub type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>) -> bool;

static FETCHING: Mutex<()> = Mutex::new(());

/// Fetch the program to `target` unless it is there, and check that it is the file that was
/// pinned. Others beside it whose names begin with `called` are older versions, and go.
pub(crate) fn fetch(
    http: &dyn Http,
    target: &Path,
    called: &str,
    url: &str,
    sha256: &str,
    progress: Progress,
) -> Result<PathBuf> {
    let _one_at_a_time = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    if target.is_file() {
        return Ok(target.to_path_buf());
    }
    let home = target.parent().ok_or_else(|| Error::Unsupported("There is nowhere to put the program.".into()))?;
    std::fs::create_dir_all(home)?;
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
    std::fs::rename(&part, target)?;
    for entry in std::fs::read_dir(home)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(called) && entry.path() != target {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(target.to_path_buf())
}

/// Write a file only the person can read, from its first byte.
pub(crate) fn private(file: &Path, text: &str) -> Result<()> {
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

/// What the program said, once it has ended.
pub(crate) struct Answer {
    /// Its answer proper.
    pub out: String,
    pub ended_well: bool,
    /// The last thing it called an error.
    pub wrong: String,
    /// The last thing it called worse than one, which it can say and still end well.
    pub grave: Option<String>,
}

impl Answer {
    /// Its answer, or in `failed`'s words that there is none, and what `program` said of it.
    pub fn well(self, failed: &str, program: &str) -> Result<String> {
        if self.ended_well {
            return Ok(self.out);
        }
        let said = if self.wrong.is_empty() { "It stopped without saying why.".to_string() } else { self.wrong };
        Err(crumpet_fetch::told::Told::new(failed)
            .detail(format!("{program} said: {said}"))
            .action(crumpet_fetch::told::Action::TryAgain)
            .into())
    }
}

/// Run it and wait. `line` is given each line of its log as it comes, `error_in` finds what
/// one calls an error, and `going` is asked twice a second whether to carry on.
pub(crate) fn run(
    mut command: Command,
    error_in: &dyn Fn(&str) -> Option<String>,
    line: &mut dyn FnMut(&str) -> Result<()>,
    going: &mut dyn FnMut() -> bool,
) -> Result<Answer> {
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
    // A program that was fetched a moment ago can still be open for writing, in the hands of
    // another that was being started just then. It lets go as soon as it runs.
    let mut tries = 0;
    let mut child = loop {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            started => break started?,
        }
    };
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
    let (mut wrong, mut grave) = (String::new(), None);
    let stopped = loop {
        match lines.recv_timeout(Duration::from_millis(500)) {
            Ok(one) => {
                if let Some(error) = error_in(&one) {
                    if one.contains("] CRITICAL: ") {
                        grave = Some(error.clone());
                    }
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
    Ok(Answer { out: answer.join().unwrap_or_default(), ended_well, wrong, grave })
}

/// Ask it to stop, as Ctrl+C would, so that it notes how far it came and can go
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
