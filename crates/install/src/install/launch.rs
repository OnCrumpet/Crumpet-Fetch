//! Starting other programs: an installed app, the system's installer, a terminal, the
//! browser. Also the notifications and folder dialogs asked of the desktop.

use super::journal;
use crumpet_fetch::error::{Error, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What an AppImage tells the program inside it about itself: where its file is and
/// where it is mounted. When the store runs from an AppImage these are about the
/// store, and a program it starts must not inherit them and take them for its own.
pub const APPIMAGE_SAYS: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

pub(super) fn not_ours(command: &mut std::process::Command) {
    for name in APPIMAGE_SAYS {
        command.env_remove(name);
    }
    cache_back(command);
    carry_activation(command);
}

/// The graphics driver's (Mesa's) settings that leave its shader cache on disk off. A
/// store may turn it off for itself: a disk that filled while the cache was written
/// ended it with no word. The store draws little and hardly misses it; a game without
/// it stutters, and loads slowly at every start.
pub const CACHE_OFF: [&str; 2] = ["MESA_SHADER_CACHE_DISABLE", "MESA_GLSL_CACHE_DISABLE"];

/// Set beside [`CACHE_OFF`] by a store that turned the cache off itself, where the
/// person had not set either.
pub const CACHE_OFF_MARK: &str = "CRUMPET_CACHE_OFF"; // (not shown)

/// Give a program the store starts the graphics cache back, where the store turned it
/// off (and not the person: what they set is theirs, and passed on).
pub fn cache_back(command: &mut std::process::Command) -> &mut std::process::Command {
    cache_back_if(command, std::env::var_os(CACHE_OFF_MARK).is_some())
}

pub(crate) fn cache_back_if(command: &mut std::process::Command, the_stores: bool) -> &mut std::process::Command {
    if the_stores {
        for name in CACHE_OFF.into_iter().chain([CACHE_OFF_MARK]) {
            command.env_remove(name);
        }
    }
    command
}

/// Leave to come to the front, from the window system, for the next program started.
pub(super) static ACTIVATION: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Hand the next program the store starts the right to come to the front.
///
/// A window system such as Wayland does not let a program put its own window in front
/// of the one being used. That is felt when the program is already running: started
/// again, it tells its running copy what to open, and that copy stays behind the
/// store, as if nothing had happened. The window that was just pressed can ask for a
/// token that carries its leave to do so, and pass it on; this keeps one for the next
/// program started. It is used once.
pub fn grant_activation(token: String) {
    *ACTIVATION.lock().unwrap() = Some(token).filter(|t| !t.is_empty());
}

/// Give `command` the token, if there is one, under the names programs look for it by
/// (Wayland's and, for the X Window System, the older start-up notification's).
pub(super) fn carry_activation(command: &mut std::process::Command) {
    if let Some(token) = ACTIVATION.lock().unwrap().take() {
        command.env("XDG_ACTIVATION_TOKEN", &token).env("DESKTOP_STARTUP_ID", &token);
    }
}

/// The file or folder a running program was started from, for a store that wants to
/// know where it itself lives: the AppImage, when the program really is running out
/// of the one named (a name inherited from whoever started it does not count), or the
/// `AppRun` of the folder an AppImage was unpacked into.
pub fn own_program(exe: &Path, appimage: Option<&Path>, appdir: Option<&Path>) -> Option<PathBuf> {
    if let (Some(file), Some(mounted)) = (appimage, appdir) {
        if file.is_file() && exe.starts_with(mounted) {
            return Some(file.to_path_buf());
        }
    }
    exe.ancestors()
        .find(|folder| folder.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("AppDir")))
        .map(|folder| folder.join("AppRun"))
        .filter(|run| run.is_file())
}

/// Start something, trying again for a moment if the system says its file is busy.
/// A file only just written (a download, an update) can still be held open for
/// writing for an instant, and a program cannot be started from one that is.
pub(crate) fn not_while_busy<T>(mut start: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        match start() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            other => return other,
        }
    }
}

/// Show one of the desktop's own notifications. True when something was found to
/// show it with. [Run for real with notify-send on KDE. The macOS and Windows forms
/// are written from their documentation.]
pub fn notify(title: &str, body: &str) -> bool {
    use std::process::{Command, Stdio};
    let quiet = |command: &mut Command| {
        let command = crumpet_fetch::platform::no_window(command);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
    };
    if cfg!(target_os = "macos") {
        // Passed as arguments, never spliced into the script.
        let script = "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run";
        return quiet(Command::new("osascript").args(["-e", script, title, body]));
    }
    if cfg!(windows) {
        // A balloon from the notification area. The texts arrive in the environment:
        // after `-Command`, PowerShell joins every further argument into the script
        // itself, where a title would be run as code. [Written from PowerShell's
        // documentation; not run on Windows.]
        let script = "Add-Type -AssemblyName System.Windows.Forms; \
                      $n = New-Object System.Windows.Forms.NotifyIcon; \
                      $n.Icon = [System.Drawing.SystemIcons]::Information; $n.Visible = $true; \
                      $n.ShowBalloonTip(10000, $env:CRUMPET_NOTE_TITLE, $env:CRUMPET_NOTE_BODY, 'Info'); \
                      Start-Sleep -Seconds 11; $n.Dispose()";
        return quiet(
            Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
                .env("CRUMPET_NOTE_TITLE", title) // (not shown)
                .env("CRUMPET_NOTE_BODY", body), // (not shown)
        );
    }
    quiet(Command::new("notify-send").args([
        "--app-name=Crumpet Market",
        &format!("--icon={}", super::menu::SELF_ID),
        "--",
        title,
        body,
    ])) || quiet(Command::new("gdbus").args([
        "call",
        "--session",
        "--dest=org.freedesktop.Notifications",
        "--object-path=/org/freedesktop/Notifications",
        "--method=org.freedesktop.Notifications.Notify",
        "Crumpet Market",
        "0",
        super::menu::SELF_ID,
        title,
        body,
        "[]",
        "{}",
        "10000",
    ]))
}

/// Let the person choose a folder with the system's own dialog, starting at `start`.
/// `None` when they cancel, or when this system has no dialog the store can call
/// (then the folder can still be typed into Settings). [Run for real with kdialog on
/// KDE. The zenity, macOS and Windows forms are written from their documentation.]
pub fn pick_folder(start: &Path) -> Option<PathBuf> {
    use std::process::{Command, Stdio};
    let on_path = |program: &str| {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
    };
    let ask = |command: &mut Command| -> Option<PathBuf> {
        let command = crumpet_fetch::platform::no_window(command);
        let said = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&said.stdout).trim().to_string();
        let path = PathBuf::from(text);
        (said.status.success() && path.is_absolute() && path.is_dir()).then_some(path)
    };
    if cfg!(target_os = "macos") {
        return ask(Command::new("osascript")
            // (not shown: AppleScript, whose prompt is in English on every Mac for now)
            .args(["-e", "POSIX path of (choose folder with prompt \"Where should downloads go?\")"]));
        // (not shown)
    }
    if cfg!(target_os = "windows") {
        let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Where should downloads go?'; if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }";
        return ask(Command::new("powershell").args(["-NoProfile", "-Command", script]));
    }
    if on_path("kdialog") {
        return ask(Command::new("kdialog")
            .arg("--getexistingdirectory")
            .arg(start)
            .args(["--title", "Where should downloads go?"]));
    }
    if on_path("zenity") {
        let mut from = start.display().to_string();
        from.push('/');
        return ask(Command::new("zenity")
            .args(["--file-selection", "--directory", "--title=Where should downloads go?"])
            .arg(format!("--filename={from}")));
    }
    None
}

/// A new file for a program to print into, readable by this person alone. The folder is
/// one every account on the computer may write to: a file or a link somebody else put
/// there under this name is never opened, another name is taken instead.
/// `crumpet-run-<this program's number>-…<ending>` (see `os::sweep_run_files`).
pub(crate) fn run_file(ending: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    use std::hash::{BuildHasher, Hasher};
    let mut tries = 0;
    loop {
        let chance = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let path = std::env::temp_dir().join(format!("crumpet-run-{}-{chance:016x}{ending}", std::process::id())); // (not shown)
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 20 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Run a program and wait for it, giving up (and stopping it) when `keep_going` says
/// so. `name` is what to call it when it fails.
pub fn run_program(
    program: &Path,
    args: &[&str],
    name: &str,
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    run_watched(program, args, name, None, keep_going)
}

/// [`run_program`], reading how far the program has got from what it prints: `read`
/// turns a line into thousandths done, and `keep_going` is told the latest.
/// winget's exit code where what it was asked to install is installed already.
const WINGET_ALREADY_INSTALLED: u32 = 0x8A15_002B;
/// winget's exit code where it has nothing installed by the name it was given (its
/// APPINSTALLER_CLI_ERROR_NO_APPLICATIONS_FOUND).
pub(super) const WINGET_NOT_FOUND: u32 = 0x8A15_0014;
/// Did winget, asked to take an app off, end with `code` because it has nothing by that
/// name? Said apart from other failures ([`Error::NotFound`]): what it means is for
/// [`super::msi::unless_listed`], which knows what the app is called in Windows' own list.
fn winget_has_none(code: Option<u32>, args: &[&str]) -> bool {
    code == Some(WINGET_NOT_FOUND) && args.first() == Some(&"uninstall")
}
/// What winget meant by ending with `code`, having printed `lower` (all of it, in small
/// letters) with `said` among its errors.
fn winget_ended(code: Option<u32>, lower: &str, said: &str, args: &[&str], name: &str) -> Result<()> {
    if code == Some(WINGET_ALREADY_INSTALLED) || lower.contains("0x8a15002b") {
        return Ok(());
    }
    if winget_has_none(code, args) {
        return Err(Error::NotFound(name.to_string()));
    }
    if code == Some(WINDOWS_CANCELLED) || lower.contains("0x800704c7") {
        // (Of a removal, "Not installed" would be the wrong way round: they said no, and
        // the app is still there. Seen on Windows 11.)
        if args.first() == Some(&"uninstall") {
            return Err(Error::Cancelled);
        }
        return Err(crate::said::permission_not_given());
    }
    let why = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason").trim().to_string();
    // (Not on the internet, by its exit code (0x80072EE7, the name could not
    // be resolved) or by what it printed on either output: it said "it gave
    // no reason" over 0x80072ee7 on Windows 10.)
    let offline_code = code == Some(WINDOWS_NO_NAME);
    if offline_code || crate::said::sounds_offline(lower) || crumpet_fetch::source::winget::offline(lower) {
        return Err(crate::said::offline(name, &why));
    }
    Err(crate::said::not_installed(name, &why))
}
/// Windows' code for a question the person said no to (the permission prompt).
const WINDOWS_CANCELLED: u32 = 0x8007_04C7;
/// Windows' code for a server's name that could not be resolved: no internet.
const WINDOWS_NO_NAME: u32 = 0x8007_2EE7;

/// Is this the PowerShell that is part of Windows? Started from within a newer one (a
/// store that was opened from its window), it is handed the newer one's folders of
/// modules, takes those for its own, and then knows none of its everyday commands: seen
/// with Scoop's installer. Without being told, it knows its folders.
fn is_windows_powershell(program: &Path) -> bool {
    program.file_name().is_some_and(|name| name.eq_ignore_ascii_case("powershell.exe"))
    // (not shown)
}

pub(super) fn run_watched(
    program: &Path,
    args: &[&str],
    name: &str,
    read: Option<fn(&str) -> Option<u64>>,
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    // What it prints goes to two files that are read as they grow, not down pipes
    // to this program: were this program to die, a pipe would end the other at its
    // next line, and for a package manager that is the middle of changing the system.
    let (out_path, out_file) = run_file(".out")?; // (not shown)
    let (err_path, err_file) = run_file(".err")?; // (not shown)
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let tidy = |paths: [&std::path::PathBuf; 2]| paths.iter().for_each(|path| drop(std::fs::remove_file(path)));
    let delicate = changes_the_system(program, args);
    let mut command = Command::new(program);
    cache_back(&mut command).args(args).stdin(Stdio::null()).stdout(out_file).stderr(err_file);
    if name == "Flatpak" {
        super::flatpak::say_it_in_english(&mut command);
    }
    if is_windows_powershell(program) {
        command.env_remove("PSModulePath"); // (not shown)
    }
    // And one that changes the system leads a group of its own: what is sent to
    // this program's group (Ctrl-C in a terminal) is not sent to it.
    #[cfg(unix)]
    if delicate {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    journal::note(format!("Running {} {}", program.display(), args.join(" "))); // (not shown)
                                                                                // Thousandths done, plus one; nothing while it has not said.
    let done = std::sync::Arc::new(AtomicU64::new(0));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without this a console window flashes up behind the store.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| {
        tidy([&out_path, &err_path]);
        // The password prompt itself is what is missing.
        if e.kind() == std::io::ErrorKind::NotFound && program.ends_with("pkexec") {
            return crate::said::no_password_prompt();
        }
        // Flatpak itself is missing (taken off since the device was looked at): the
        // person is offered to set it up, as on a Flatpak's page.
        if e.kind() == std::io::ErrorKind::NotFound && name == "Flatpak" {
            use crumpet_fetch::told::{Action, Helper, Told};
            return Told::new(crumpet_fetch::compat::NO_FLATPAK).action(Action::Install(Helper::Flatpak)).into();
        }
        // A Windows without winget has nothing that winget could take off.
        if e.kind() == std::io::ErrorKind::NotFound && name == "winget" && args.first() == Some(&"uninstall") {
            return Error::NotFound(name.to_string());
        }
        Error::Unsupported(format!("{name} could not be started ({e}). Is it installed?"))
    })?;
    let following =
        |path: &std::path::PathBuf| std::fs::File::open(path).ok().map(|file| Following { file, ended: ended.clone() });
    // Both of the things it writes to are read as it goes: a program that is not
    // listened to stops when it has said enough to fill the pipe.
    let printed = std::sync::Arc::new(std::sync::Mutex::new(journal::Printed::default()));
    let mut readers = Vec::new();
    if let Some(mut out) = following(&out_path) {
        let (done, printed) = (done.clone(), printed.clone());
        // It redraws one line over and over: what ends a line is either kind of return.
        readers.push(std::thread::spawn(move || {
            let (mut line, mut buffer) = (Vec::new(), [0u8; 4096]);
            while let Ok(count @ 1..) = std::io::Read::read(&mut out, &mut buffer) {
                for byte in &buffer[..count] {
                    if matches!(byte, b'\r' | b'\n') {
                        let text = String::from_utf8_lossy(&line).to_string();
                        if let Some(so_far) = read.and_then(|read| read(&text)) {
                            done.store(so_far + 1, Ordering::Relaxed);
                        }
                        // A line that is drawn over is how far it has got, not
                        // something it said: only finished lines are kept.
                        if *byte == b'\n' {
                            printed.lock().unwrap().line(&text);
                        }
                        line.clear();
                    } else if line.len() < 4096 {
                        line.push(*byte);
                    }
                }
            }
        }));
    }
    let errors = std::sync::Arc::new(std::sync::Mutex::new(journal::Printed::default()));
    if let Some(mut err) = following(&err_path) {
        let errors = errors.clone();
        readers.push(std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while let Ok(count @ 1..) = std::io::Read::read(&mut err, &mut buffer) {
                errors.lock().unwrap().push(&String::from_utf8_lossy(&buffer[..count]));
            }
        }));
    }
    // Once it has ended: everything it said, for whoever asks to see it.
    let mut finished = |how: String| -> String {
        ended.store(true, std::sync::atomic::Ordering::SeqCst);
        for reader in readers.drain(..) {
            let _ = reader.join();
        }
        let said = errors.lock().unwrap().text();
        journal::note_said("It printed", &printed.lock().unwrap().text()); // (not shown)
        journal::note_said("It reported", &said); // (not shown)
        journal::note(how);
        tidy([&out_path, &err_path]);
        said
    };
    // Asked to stop while it was changing the system: it is let finish, and what
    // it did is what is reported.
    let mut asked_to_stop = false;
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => {
                finished("It finished without an error".to_string()); // (not shown)
                return Ok(());
            }
            // The password prompt's own codes: it was closed, or permission was refused.
            // (Or there is no prompt on this system at all, and a shell said so with
            // the second of them: that is another thing to tell the person.)
            Some(status) if matches!(status.code(), Some(126 | 127)) && program.ends_with("pkexec") => {
                let said = finished(format!("It ended with {status}")); // (not shown)
                return Err(match status.code() == Some(127) && crate::said::was_not_found(&said) {
                    true => crate::said::no_password_prompt(),
                    false => crate::said::password_not_given(),
                });
            }
            // winget's own codes: what it was asked to install is there already
            // (0x8A15002B), which is what was wanted; Windows' permission was not
            // given at its question (0x800704C7, ERROR_CANCELLED).
            // [The codes winget 1.9 gave on Windows 11 in a test run; not run here.]
            Some(status) if program.ends_with("winget") || program.ends_with("winget.exe") => {
                let said = finished(format!("It ended with {status}")); // (not shown)
                let code = status.code().map(|code| code as u32);
                // (winget says it on its own output, not among its errors.)
                let lower = format!("{}\n{said}", printed.lock().unwrap().text()).to_lowercase();
                return winget_ended(code, &lower, &said, args, name);
            }
            Some(status) => {
                let said = finished(format!("It ended with {status}")); // (not shown)
                if crate::said::was_killed(&status) {
                    return Err(crate::said::ended_by_the_system(name));
                }
                // The program's own last line is the most useful thing to show.
                let why =
                    said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason").trim().to_string();
                // Not on the internet: said as that, not as the tool's own words
                // ("Unable to load summary… Could not resolve hostname").
                // Nor could the lists be fetched that were to say where the package is (see
                // `os::fresh_lists_first`): it is "not found" for the same reason.
                const NOT_LISTED: [&str; 3] =
                    ["Unable to locate package", "has no installation candidate", "unable to select packages"]; // (not shown)
                let not_listed = NOT_LISTED.iter().any(|words| said.contains(words));
                if crate::said::sounds_offline(&said)
                    || (not_listed && crate::said::sounds_offline(&printed.lock().unwrap().text()))
                {
                    return Err(crate::said::offline(name, &why));
                }
                // An earlier update left dpkg part way: Repair, not "could not be
                // installed" with apt's own instruction to run a command.
                let cut_off = "dpkg was interrupted"; // (not shown)
                if said.contains(cut_off) {
                    return Err(crate::said::cut_off());
                }
                return Err(crate::said::not_installed(name, &why));
            }
            None => {
                let going = match done.load(Ordering::Relaxed) {
                    0 => keep_going(0, None),
                    so_far => keep_going(so_far - 1, Some(1000)),
                };
                // A package manager is not stopped half way: packages half put in
                // place can leave a system that does not start. It carries on to
                // its end, and how it ended is told, never "cancelled" for
                // something that was installed.
                if !going && delicate {
                    if !asked_to_stop {
                        asked_to_stop = true;
                        journal::note("Asked to stop; it changes the system, so it is let finish");
                        // (not shown)
                    }
                } else if !going {
                    let _ = child.kill();
                    let _ = child.wait();
                    finished("It was stopped before it had finished".to_string()); // (not shown)
                    return Err(Error::Cancelled);
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

/// What a running program has written to a file so far, read as a pipe would be:
/// waits for more while the program runs, and ends once it has ended and all of it
/// has been read.
struct Following {
    file: std::fs::File,
    ended: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl std::io::Read for Following {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        loop {
            // Asked before reading: once it has ended, this reading is the last.
            let ended = self.ended.load(std::sync::atomic::Ordering::SeqCst);
            let count = self.file.read(buffer)?;
            if count > 0 || ended {
                return Ok(count);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
}

/// Is this a program that changes the system's own packages (through the password
/// prompt or as it is)? Stopping one half way can leave the system broken, so such
/// a program is never stopped once started (see `run_watched`).
pub fn changes_the_system(program: &Path, args: &[&str]) -> bool {
    const MANAGERS: [&str; 14] = [
        "pacman",
        "apt-get",
        "apt",
        "dpkg",
        "dnf",
        "dnf5",
        "yum",
        "zypper",
        "apk",
        "rpm-ostree",
        "rpm",
        "snap",
        "winget",
        "busctl",
    ];
    let named = |text: &str| {
        let name = Path::new(text).file_stem().and_then(|stem| stem.to_str()).unwrap_or(text).to_ascii_lowercase();
        MANAGERS.contains(&name.as_str())
    };
    let program = program.to_string_lossy();
    // Behind the password prompt, or `sudo`, or `env VAR=…`: whatever is run in the end.
    // (`sh -c "apt-get …"` among them: the words of each are looked through.)
    named(&program) || args.iter().take(6).any(|arg| arg.split_whitespace().take(8).any(named))
}

/// [`run_program`], also returning what the program printed, in its own words
/// ([`super::flatpak::say_it_in_english`]). It is written to `log`
/// as the program runs (a pipe nobody reads would stop it), and the file is removed.
pub(super) fn run_program_said(
    program: &Path,
    args: &[&str],
    name: &str,
    log: &Path,
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<String> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(program);
    cache_back(&mut command).args(args).stdin(Stdio::null()).stdout(std::fs::File::create(log)?).stderr(Stdio::piped());
    super::flatpak::say_it_in_english(&mut command);
    journal::note(format!("Running {} {}", program.display(), args.join(" "))); // (not shown)
    let finish = |result: Result<()>| {
        let said = std::fs::read_to_string(log).unwrap_or_default();
        let _ = std::fs::remove_file(log);
        journal::note_said("It printed", &said); // (not shown)
        if let Err(e) = &result {
            journal::note(format!("It did not finish: {e}")); // (not shown)
        }
        result.map(|()| said)
    };
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            return finish(Err(Error::Unsupported(format!("{name} could not be started ({e}). Is it installed?"))))
        }
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return finish(Ok(())),
            Ok(Some(status)) if crate::said::was_killed(&status) => {
                return finish(Err(crate::said::ended_by_the_system(name)));
            }
            Ok(Some(_)) => {
                let mut said = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut said);
                }
                let why =
                    said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason").trim().to_string();
                return finish(Err(crate::said::not_installed(name, &why)));
            }
            Ok(None) => {
                if !keep_going(0, None) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return finish(Err(Error::Cancelled));
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => return finish(Err(e.into())),
        }
    }
}

/// Start a program the store placed (an AppImage), without waiting for it.
pub fn launch(path: &Path) -> Result<()> {
    launch_watched(path, &[], std::time::Duration::from_millis(2500))
}

/// Start a program and watch its first moments. One that closes straight away with an
/// error did not start, and saying "Opening…" would be untrue: what it printed is
/// turned into the reason, in words a person can act on where the cause is known.
pub fn launch_watched(path: &Path, args: &[String], watch: std::time::Duration) -> Result<()> {
    start_watched(path, args, watch).map(|_| ())
}

/// Start a program as [`launch`] does, and say how long it runs: `played` is told
/// every five minutes how much longer it has run, and what is left when it ends,
/// with `true` that last time (whatever is left, nothing included).
/// Told as it goes, not only at the end, so that little of the time is lost when
/// the store itself is closed before the program is. (Not more often: each telling
/// is written down, and a file rewritten every minute for hours is wear for nothing.)
///
/// A program that hands over to another and ends at once (a launcher of its own)
/// is timed only as long as it runs itself. Says whether it was still running after
/// its first moments, and so is being timed: one that ended at once is told nothing.
pub fn launch_timed(path: &Path, played: Box<dyn FnMut(u64, bool) + Send>) -> Result<bool> {
    launch_timed_with(path, &[], played)
}

/// The same, with arguments: a game handed to the program that plays it.
pub fn launch_timed_with(path: &Path, args: &[String], played: Box<dyn FnMut(u64, bool) + Send>) -> Result<bool> {
    launch_told(path, args, played, None)
}

/// How long after its start a program that ends with an error has still not really been
/// used. (A Windows game's own first moments come after Proton has made ready for it, which
/// takes most of this the first time.)
const SOON: std::time::Duration = std::time::Duration::from_secs(60);

/// What a start that came to nothing is told to, with why.
pub type ClosedSoon = Box<dyn FnOnce(Error) + Send>;

/// The same, and a program that is past its first moments but ends with an error soon
/// after them is said to `closed_soon`, before `played` is told that it ended: a game that
/// found no way to draw was gone again without a word. `played` is then told of no time.
pub fn launch_told(
    path: &Path,
    args: &[String],
    mut played: Box<dyn FnMut(u64, bool) + Send>,
    mut closed_soon: Option<ClosedSoon>,
) -> Result<bool> {
    let Some((mut child, at)) = start_watched(path, args, std::time::Duration::from_millis(2500))? else {
        return Ok(false);
    };
    std::thread::spawn(move || {
        let mut told = 0u64;
        loop {
            let now = child.try_wait();
            let ended = !matches!(now, Ok(None));
            let run = at.elapsed();
            let soon = matches!(now, Ok(Some(status)) if came_to_nothing(run, &status));
            if let Some(tell) = closed_soon.take_if(|_| soon) {
                // (What it printed is not quoted: of a program that got as far as running it is
                // mostly chatter.)
                tell(Error::Unsupported("It closed soon after it started, with an error.".to_string()));
                played(0, true);
                break;
            }
            let run = run.as_secs();
            if ended || run >= told + 300 {
                if run > told || ended {
                    played(run.saturating_sub(told), ended);
                }
                told = run;
            }
            if ended {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
    Ok(true)
}

/// Did a program end with an error before it can have been used?
pub(super) fn came_to_nothing(run: std::time::Duration, status: &std::process::ExitStatus) -> bool {
    run < SOON && broke_off(status)
}

/// Did a program end by itself with an error? Not where it was told to end: the person
/// closed it, from a task manager say, or the system did as it shut down. (Windows does not
/// tell the two apart: there one ended from the Task Manager counts.)
fn broke_off(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let told = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGKILL];
        // (A shell that started it passes that on as 128 and the signal's number.)
        let by = status.signal().or_else(|| status.code().filter(|code| *code > 128).map(|code| code - 128));
        if by.is_some_and(|by| told.contains(&by)) {
            return false;
        }
    }
    !status.success()
}

/// Was the last thing printed that a library is missing? That is the system's own word, for a
/// program that never began. (Only the last: a script that goes on after it found another way.)
fn lacks_library(said: &str) -> bool {
    let last = said.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or("");
    last.contains(LACKS_LIBRARY)
}

/// How the system says so.
const LACKS_LIBRARY: &str = "error while loading shared libraries"; // (not shown)

/// The program that opens this, and what it is told: an AI model starts nothing itself, the
/// app that runs it does.
fn started_with(dirs: &crate::install::Dirs, path: &Path, args: &[String]) -> Result<(PathBuf, Vec<OsString>)> {
    match crate::ai_models::is_model(path) {
        true => crate::ai_models::opener(dirs),
        false => Ok((path.to_path_buf(), args.iter().map(OsString::from).collect())),
    }
}

/// Start a program and watch its first moments (see [`launch_watched`]). Hands back
/// the program, and when it started, where it is still running when the watching is over.
fn start_watched(
    path: &Path,
    args: &[String],
    watch: std::time::Duration,
) -> Result<Option<(std::process::Child, std::time::Instant)>> {
    // A font is not run: its files are shown, where the desktop opens one to look at.
    if super::fonts::is_font(path) {
        return open_with_system(path).map(|_| None);
    }
    use std::io::Read;
    use std::process::{Command, Stdio};
    let (path, args) = started_with(&crate::install::Dirs::for_current_user(), path, args)?;
    let mut child = not_while_busy(|| {
        let mut command = Command::new(&path);
        not_ours(&mut command);
        command.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()
    })?;
    // What it prints as errors is read through a pipe, not a file in a shared place:
    // the start of it kept for the reason, the rest let go, for as long as it runs,
    // so that it never waits on a full pipe nor fills a disk.
    let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let (read_all, all_read) = std::sync::mpsc::channel::<()>();
    let watched = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (handed_over, handed) = std::sync::mpsc::channel::<()>();
    if let Some(mut errors) = child.stderr.take() {
        let (kept, watched) = (said.clone(), watched.clone());
        std::thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            loop {
                // Its first moments are over: from here on another reads it.
                if watched.load(std::sync::atomic::Ordering::SeqCst) {
                    match read_on(errors, &handed_over) {
                        Ok(()) => break,
                        Err(back) => errors = back,
                    }
                    let _ = handed_over.send(());
                    watched.store(false, std::sync::atomic::Ordering::SeqCst);
                }
                if !something_said(&errors) {
                    continue;
                }
                let Ok(n) = errors.read(&mut chunk) else { break };
                if n == 0 {
                    break;
                }
                let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                let room = (64 * 1024usize).saturating_sub(kept.len()).min(n);
                kept.extend_from_slice(&chunk[..room]);
            }
            let _ = read_all.send(());
        });
    }
    let started = std::time::Instant::now();
    let mut running = false;
    let failed = loop {
        match child.try_wait() {
            Ok(Some(status)) => break !status.success(),
            Ok(None) if started.elapsed() >= watch => {
                running = true;
                watched.store(true, std::sync::atomic::Ordering::SeqCst);
                // Not before that is done: whoever asked may close the store next.
                if cfg!(unix) {
                    let _ = handed.recv_timeout(std::time::Duration::from_secs(1));
                }
                break false;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => break false,
        }
    };
    if running {
        return Ok(Some((child, started)));
    }
    // Closed: what it printed last is read before it is looked at (not longer than
    // a moment: something it started may hold the pipe open).
    let nothing_left = all_read.recv_timeout(std::time::Duration::from_millis(500)).is_ok();
    let said = String::from_utf8_lossy(&said.lock().unwrap_or_else(|e| e.into_inner())).to_string();
    // (The script GOG's Linux games are started by ends well whatever became of the game:
    // one that lacked a library was "opened", and nothing came. Where something still holds
    // the pipe, it was a helper that lacked one, and the game runs.)
    if failed || nothing_left && lacks_library(&said) {
        return Err(closed(&said));
    }
    Ok(None)
}

/// Hand what a program prints as errors to a small program of its own (`cat`, into
/// nothing), which goes on reading when the store is closed. With the store its only
/// reader, the first word the program printed after that ended it: a pipe nobody reads
/// is an error, and most programs die of it (the new Crumpet Market did, on
/// "Restart now", where its window took longer to come than the old one to go).
/// The pipe comes back where that program cannot be started: read here then, as before.
#[cfg(unix)]
fn read_on(
    errors: std::process::ChildStderr,
    handed_over: &std::sync::mpsc::Sender<()>,
) -> std::result::Result<(), std::process::ChildStderr> {
    use std::os::fd::AsFd;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let Ok(copy) = errors.as_fd().try_clone_to_owned() else { return Err(errors) };
    let mut reader = Command::new("cat");
    // (Not `not_ours`: that gives away the word that lets the next app's window come to the front.)
    for name in APPIMAGE_SAYS {
        reader.env_remove(name);
    }
    // (A group of its own: Ctrl+C in the terminal the store was started from is not for it.)
    reader.stdin(Stdio::from(copy)).stdout(Stdio::null()).stderr(Stdio::null()).current_dir("/").process_group(0);
    match reader.spawn() {
        Ok(mut reader) => {
            drop(errors);
            let _ = handed_over.send(());
            // It ends with the program; waited for, so that nothing dead is left behind.
            let _ = reader.wait();
            Ok(())
        }
        Err(_) => Err(errors),
    }
}

/// On Windows a program does not end because nobody reads what it prints.
#[cfg(not(unix))]
fn read_on(
    errors: std::process::ChildStderr,
    _: &std::sync::mpsc::Sender<()>,
) -> std::result::Result<(), std::process::ChildStderr> {
    Err(errors)
}

/// Wait a moment for the program to print something (or to close its end).
#[cfg(unix)]
fn something_said(errors: &std::process::ChildStderr) -> bool {
    use std::os::fd::AsRawFd;
    let mut wanted = libc::pollfd { fd: errors.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd, and its descriptor is open for as long as `errors` is borrowed.
    unsafe { libc::poll(&mut wanted, 1, 200) != 0 }
}

#[cfg(not(unix))]
fn something_said(_: &std::process::ChildStderr) -> bool {
    true
}

/// A program closed as soon as it started, and said `said`. Without FUSE an AppImage
/// cannot start: the way on is to install it, one press away. Anything else is
/// [`why_it_closed`].
pub fn closed(said: &str) -> Error {
    if said.to_lowercase().contains("fuse") {
        return crate::said::needs(
            &format!("{} needs FUSE to run.", crumpet_fetch::told::NAME),
            "It is an AppImage, which needs FUSE, and this system does not have it. The package is libfuse2 (libfuse2t64 on newer systems, fuse2 on Arch).",
            crumpet_fetch::told::Helper::Fuse,
        );
    }
    Error::Unsupported(why_it_closed(said))
}

/// The reason a program gave for not starting, for a person. Known causes get advice;
/// anything else is the program's own last words.
pub fn why_it_closed(said: &str) -> String {
    let lower = said.to_lowercase();
    if lower.contains("sandbox") {
        return "It closed straight away: its built-in browser could not start its sandbox on this system. This is a known limit of some Linux setups for apps built this way; its developer's page usually says how to allow it.".to_string();
    }
    if lower.contains(LACKS_LIBRARY) {
        let library = said
            .lines()
            .find(|l| l.contains("shared libraries")) // (not shown)
            .and_then(|l| l.split(": ").nth(2))
            .unwrap_or("a library");
        return format!("It closed straight away: this system is missing something it needs ({library}).");
    }
    let last = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    let last: String = last.chars().filter(|c| !c.is_control()).take(160).collect();
    if last.is_empty() {
        "It closed straight away without saying why.".to_string()
    } else {
        format!("It closed straight away. It said: {last}")
    }
}

/// Start a program with arguments, without waiting for it.
pub fn launch_with(path: &Path, args: &[String]) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(path);
    not_ours(&mut command);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// Start a game another program installed, the way `crumpet_fetch::elsewhere::start` says.
/// On Windows this may wait for the person to answer Windows' question whether a program
/// may have administrator rights: not to be waited for by an interface.
pub fn launch_through(start: &crumpet_fetch::elsewhere::Start) -> Result<()> {
    launch_through_with(start, steam_link::flatpak_home())
}

fn launch_through_with(start: &crumpet_fetch::elsewhere::Start, steam_flatpak: Vec<PathBuf>) -> Result<()> {
    use crumpet_fetch::elsewhere::Start;
    use std::process::{Command, Stdio};
    match start {
        Start::Address(address) => open_with_system(Path::new(address)),
        // (One that was not running drops the address while it starts.)
        Start::Program { program, args, .. } if steam_link::asks_flatpak(args) => {
            steam_link::hand_to_flatpak(steam_flatpak, program, args)
        }
        Start::Program { program, args, folder } => {
            let mut command = Command::new(program);
            not_ours(&mut command);
            if let Some(folder) = folder {
                command.current_dir(folder);
            }
            command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match command.spawn() {
                Err(e) if cfg!(windows) && e.raw_os_error() == Some(WANTS_ADMINISTRATOR) => {
                    asked_of_windows(program, args, folder.as_deref())
                }
                started => Ok(started.map(drop)?),
            }
        }
    }
}

/// Windows' number for "this program wants administrator rights" (ERROR_ELEVATION_REQUIRED).
/// A program is not started by another one then: only Windows' shell asks the person.
const WANTS_ADMINISTRATOR: i32 = 740;

/// Start a program as a press on it in Explorer would, where Windows asks the person if it
/// may have the rights it wants. (Explorer itself, which opens files here, takes neither
/// words for a program nor a folder to start it in.)
/// [Written from Microsoft's documentation of ShellExecuteW. Built for Windows, not run there.]
#[cfg(windows)]
fn asked_of_windows(program: &Path, args: &[String], folder: Option<&Path>) -> Result<()> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            window: *const c_void,
            verb: *const u16,
            file: *const u16,
            words: *const u16,
            folder: *const u16,
            show: i32,
        ) -> *const c_void;
    }
    const SHOWN: i32 = 1;
    let wide = |text: &OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (file, words) = (wide(program.as_os_str()), wide(OsStr::new(&on_one_line(args))));
    let folder = folder.map(|folder| wide(folder.as_os_str()));
    let folder = folder.as_ref().map_or(null(), |folder| folder.as_ptr());
    // SAFETY: each text ends in a zero and outlives the call, and the rest may be null.
    let said = unsafe { ShellExecuteW(null(), null(), file.as_ptr(), words.as_ptr(), folder, SHOWN) };
    // (What it answers is a number: above 32 it did.)
    if said as usize > 32 {
        return Ok(());
    }
    Err(why_windows_did_not(std::io::Error::last_os_error()))
}

/// Why Windows did not start a program, by the number it left. It may leave none, and has
/// words for that too: "The operation completed successfully."
#[cfg(any(windows, test))]
fn why_windows_did_not(left: std::io::Error) -> Error {
    use crumpet_fetch::told::{Action, Told};
    const SAID_NO: i32 = 1223;
    match left.raw_os_error() {
        Some(SAID_NO) => Error::Cancelled,
        Some(0) => Told::new("{name} didn't start.")
            .plain("The game didn't start.")
            .detail("Windows gave no reason. Try again.")
            .action(Action::TryAgain)
            .into(),
        _ => left.into(),
    }
}

#[cfg(not(windows))]
fn asked_of_windows(_: &Path, _: &[String], _: Option<&Path>) -> Result<()> {
    Err(Error::Cancelled)
}

/// Words as one line that a program on Windows takes apart into the same words: one with a
/// space in it, or with nothing, goes in quotes, and a quote in one gets a backslash.
#[cfg(any(windows, test))]
fn on_one_line(args: &[String]) -> String {
    let word = |arg: &String| {
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            return arg.clone();
        }
        let (mut quoted, mut slashes) = (String::from('"'), 0);
        for letter in arg.chars() {
            // (Backslashes are themselves, but for those that stand before a quote.)
            match letter {
                '\\' => slashes += 1,
                '"' => quoted.extend(std::iter::repeat_n('\\', std::mem::take(&mut slashes) + 1)),
                _ => slashes = 0,
            }
            quoted.push(letter);
        }
        quoted.extend(std::iter::repeat_n('\\', slashes));
        quoted.push('"');
        quoted
    };
    args.iter().map(word).collect::<Vec<_>>().join(" ")
}

/// Open a file or folder with the desktop's default handler. A `steam://` address
/// waits for Steam to be ready where Steam is not running yet (see [`steam_link`]).
pub fn open_with_system(path: &Path) -> Result<()> {
    if let Some(address) = path.to_str().filter(|text| text.starts_with("steam://")) {
        return steam_link::hand_over(address, &steam_link::open_in_steam);
    }
    system_open(path)
}

/// Steam drops a `steam://` address handed to it while it is starting (signing in,
/// updating, Big Picture): it starts, and the game's page never opens. So where it is
/// not running, the address starts it, and once it is ready (its own signs: see
/// [`steam_link::ready_in`]) it is handed the address again.
///
/// [Not tried against a real Steam starting up: that needs a signed-in account, which
/// is not to be the maintainer's. Steam's signs (`steam.pid`, `steam.pipe`) were read
/// from its documented layout; the waiting is tested with stand-in files.]
pub mod steam_link;

/// A link of a kind nothing on this desktop opens (a scheme with no handler named for
/// it): handed to the opener, it is taken for a file, and KDE puts up its own error
/// dialog ("Could not read file …") over the store. Said here instead.
const NOTHING_OPENS: &str = "Nothing on this computer opens links of this kind.";

/// The scheme of `text` where it is a link of its own kind: not a file, not the web.
pub(crate) fn custom_scheme(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once(':')?;
    let plain = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    (plain && !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "file")).then_some(scheme)
}

/// Open with the desktop's default handler, whatever it is.
fn system_open(path: &Path) -> Result<()> {
    let link = path.to_str().is_some_and(|text| {
        text.starts_with("https://") || text.starts_with("http://") || custom_scheme(text).is_some()
    });
    let lomiri = match cfg!(target_os = "linux") && link {
        true => {
            let programs = std::env::var_os("PATH").unwrap_or_default();
            super::menu::link_opener(&programs).filter(|opener| opener.ends_with(super::menu::LOMIRI_OPENER))
        }
        false => None,
    };
    if cfg!(target_os = "linux") && lomiri.is_none() {
        if let Some(scheme) = path.to_str().and_then(custom_scheme) {
            let named = std::process::Command::new("xdg-mime")
                .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
                .output()
                .is_ok_and(|said| !String::from_utf8_lossy(&said.stdout).trim().is_empty());
            if !named {
                return Err(Error::Unsupported(NOTHING_OPENS.to_string()));
            }
        }
    }
    // A link of its own kind on Windows (ms-windows-store://pdp/?productid=…): Explorer
    // read it as a path and opened Documents. Windows' own handler for links takes it
    // as one argument, as Explorer takes a file. [Read from Windows' documentation;
    // not run on Windows here.]
    if cfg!(target_os = "windows") && path.to_str().and_then(custom_scheme).is_some() {
        let mut cmd = std::process::Command::new("rundll32");
        carry_activation(&mut cmd);
        return cmd
            .arg("url.dll,FileProtocolHandler") // (not shown)
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| Error::Unsupported(format!("Could not open {}: {e}", path.display())));
    }
    let mut cmd = if cfg!(target_os = "windows") {
        // Not `cmd /C start`: file names come from release authors, and cmd.exe gives
        // characters such as & and ^ a meaning even inside quotes. Explorer receives the
        // path as a plain argument and opens it with the default handler.
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if let Some(opener) = lomiri {
        std::process::Command::new(opener)
    } else {
        std::process::Command::new("xdg-open")
    };
    cache_back(&mut cmd);
    carry_activation(&mut cmd);
    cmd.arg(path).spawn().map(|_| ()).map_err(|e| Error::Unsupported(format!("Could not open {}: {e}", path.display())))
}

/// Open a web page in the person's browser. Only `https://` links are opened: URLs come
/// from repository metadata, which anyone can write.
pub fn open_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Error::Unsupported(format!("Refusing to open \"{url}\": not an https link")));
    }
    open_with_system(Path::new(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a tool prints goes to a new file of this person's own, each time another.
    #[test]
    fn what_a_program_prints_goes_to_a_new_file_nobody_else_can_read() {
        let (one, _) = run_file(".out").unwrap();
        let (other, _) = run_file(".out").unwrap();
        assert_ne!(one, other);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&one).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_file(one);
        let _ = std::fs::remove_file(other);
    }

    #[test]
    fn words_go_to_a_program_on_windows_as_they_are() {
        let line = |args: &[&str]| on_one_line(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        assert_eq!(line(&["--exec=launch WoW", "-b"]), r#""--exec=launch WoW" -b"#);
        assert_eq!(line(&[r"/path=C:\Games\", "", r"C:\Old Games\"]), r#"/path=C:\Games\ "" "C:\Old Games\\""#);
        // One word stays one, whatever is in it.
        assert_eq!(line(&[r#"a" --b"#, r#"c\"d"#]), r#""a\" --b" "c\\\"d""#);
    }

    #[test]
    fn windows_giving_no_reason_is_not_said_to_be_a_success() {
        let told = |number| why_windows_did_not(std::io::Error::from_raw_os_error(number));
        let none = told(0).told("Tidewater");
        assert_eq!(
            (none.summary.as_str(), none.detail.as_str()),
            ("Tidewater didn't start.", "Windows gave no reason. Try again.")
        );
        assert_eq!(none.action, crumpet_fetch::told::Action::TryAgain);
        assert!(matches!(told(1223), Error::Cancelled), "the person said no");
        assert!(matches!(told(2), Error::Io(_)));
    }

    /// Asked by its name, since another Steam is here too: a stand-in for `flatpak`, which
    /// writes down what it is asked, and Steam's signs a moment after it was started. (A file's
    /// time is a few thousandths of a second behind the clock: at once would be before.)
    #[test]
    #[cfg(target_os = "linux")]
    fn the_steam_from_flathub_is_asked_again_once_it_has_started() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("crumpet-two-steams-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let signs = root.join(".var/app/com.valvesoftware.Steam/.steam");
        std::fs::create_dir_all(&signs).unwrap();
        let (program, asked) = (root.join("flatpak"), root.join("asked"));
        let script = "#!/bin/sh\n[ $# = 0 ] && exit\ncd \"${0%/*}\"\necho \"$*\" >> asked\n\
                      cd .var/app/*/.steam && sleep 0.1 && echo 2 > steam.pid && echo > steam.pipe\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // (A program another test starts just now may hold the file open for a moment.)
        not_while_busy(|| std::process::Command::new(&program).status()).unwrap();
        let args = ["run", "com.valvesoftware.Steam", "steam://rungameid/7"].map(String::from).to_vec();
        // (While another Steam, which never comes up, is waited for as well.)
        let other = root.join("other");
        std::fs::create_dir_all(&other).unwrap();
        steam_link::hand_to_flatpak(vec![other], Path::new("true"), &[]).unwrap();
        assert!(steam_link::waiting());
        let start = crumpet_fetch::elsewhere::Start::Program { program, args, folder: None };
        launch_through_with(&start, vec![signs]).unwrap();
        let lines = || std::fs::read_to_string(&asked).unwrap_or_default();
        let began = std::time::Instant::now();
        while lines().lines().count() < 2 && began.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(lines(), "run com.valvesoftware.Steam steam://rungameid/7\n".repeat(2));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The reason a tool gives as it stops is told, however much it printed before.
    #[test]
    #[cfg(unix)]
    fn the_reason_at_the_end_of_a_long_output_is_the_one_told() {
        let script = "i=0; while [ $i -lt 9000 ]; do echo \"Unpacking library $i\" >&2; i=$((i+1)); done; echo 'No space left on device' >&2; exit 1";
        let said = run_program(Path::new("/bin/sh"), &["-c", script], "Tool", &mut |_, _| true).unwrap_err();
        assert!(said.told("").detail.contains("No space left on device"), "{:?}", said.told(""));
    }

    /// winget has nothing by that name, or is not there at all: said apart from a
    /// removal that failed, and only of a removal.
    #[test]
    fn winget_having_nothing_to_take_off_is_told_apart() {
        assert!(winget_has_none(Some(0x8A15_0014), &["uninstall", "--id"]));
        assert!(!winget_has_none(Some(0x8A15_0014), &["install", "--id"]));
        assert!(!winget_has_none(Some(0x8A15_0046), &["uninstall", "--id"]), "the terms not agreed to");
        assert!(!winget_has_none(None, &["uninstall"]));
        let ended = |code: u32, args: &[&str]| winget_ended(Some(code), "", "", args, "winget");
        assert!(matches!(ended(0x8A15_0014, &["uninstall"]), Err(Error::NotFound(_))));
        assert!(!matches!(ended(0x8A15_0014, &["install"]), Err(Error::NotFound(_))));
        assert!(matches!(ended(0x8A15_0046, &["uninstall"]), Err(Error::Told(_))));
        // No said to Windows' question: a removal was called off, not an install refused.
        assert!(matches!(ended(0x8007_04C7, &["uninstall"]), Err(Error::Cancelled)));
        assert!(matches!(ended(0x8007_04C7, &["install"]), Err(Error::Told(_))));
        let none = Path::new("no-such-folder/winget");
        let ran = |args: &[&str]| run_program(none, args, "winget", &mut |_, _| true).unwrap_err();
        assert!(matches!(ran(&["uninstall"]), Error::NotFound(_)));
        assert!(!matches!(ran(&["install"]), Error::NotFound(_)));
    }
}
