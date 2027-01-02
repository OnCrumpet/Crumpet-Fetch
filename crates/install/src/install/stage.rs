//! What an install is on once its own download is over, for a page to show in place of
//! that download's figure.
//!
//! Setting up a Windows program fetches Proton and what Proton needs the first time,
//! a gigabyte or more, and then runs the program's installer. All of that has no size
//! that is known beforehand, so a page went on showing the last figure it was given:
//! "Downloading · 100%", for three minutes. Here the steps are told in words, with
//! how much has come in where that can be seen, and never a percentage.
//!
//! As with [`super::journal`], they are told on the thread doing the work: [`telling`]
//! wraps one install, and [`on`] anywhere underneath says what it is on now.

use std::cell::RefCell;
use std::path::Path;

/// What an install is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    GettingReady,
    /// Proton is being fetched: so many bytes have come in (0: not known).
    DownloadingProton(u64),
    UnpackingProton,
    /// The runtime Proton runs in, the same way.
    DownloadingRuntime(u64),
    UnpackingRuntime,
    CheckingRuntime,
    /// The pieces its run recipe names.
    AddingPieces,
    /// The app itself.
    Installing,
    /// Google Play itself is being added, in which the system is at work: not to be stopped.
    AddingGooglePlay,
    /// The person is installing it in Google Play.
    InGooglePlay,
}

impl Stage {
    /// What a page says of it, in English, for an app called `name`. Short: it stands
    /// in a button with a size after it, and in a corner. ("What Proton needs" took two
    /// lines on a TV.) "Its parts" are the runtime Proton runs in.
    pub fn line(&self, name: &str) -> String {
        match self {
            Stage::GettingReady => "Getting it ready…".to_string(),
            Stage::DownloadingProton(_) => "Downloading Proton".to_string(),
            Stage::UnpackingProton => "Unpacking Proton…".to_string(),
            Stage::DownloadingRuntime(_) => "Downloading its parts".to_string(),
            Stage::UnpackingRuntime => "Unpacking its parts…".to_string(),
            Stage::CheckingRuntime => "Checking its parts…".to_string(),
            Stage::AddingPieces => "Adding what the app needs…".to_string(),
            Stage::Installing => format!("Installing {name}"),
            Stage::AddingGooglePlay => "Setting up Google Play…".to_string(),
            Stage::InGooglePlay => "Continue in the Play Store window".to_string(),
        }
    }

    /// What helps the person with it, for where there is room for a sentence. Empty for most.
    pub fn hint(&self) -> &'static str {
        match self {
            Stage::InGooglePlay => "If Google asks for a way to pay, Skip is enough for free apps.",
            _ => "",
        }
    }

    /// "325 MB": what has come in, while that is known.
    pub fn downloaded(&self) -> Option<String> {
        match self {
            Stage::DownloadingProton(bytes) | Stage::DownloadingRuntime(bytes) if *bytes > 0 => {
                Some(crumpet_fetch::model::human_size(*bytes))
            }
            _ => None,
        }
    }

    /// How far to fill a bar, 0 to 1. Not a percentage to write down: how much is left
    /// is not known.
    pub fn share(&self) -> f32 {
        let part = |bytes: u64| bytes as f32 / (bytes + HALF_WAY) as f32;
        match self {
            Stage::GettingReady => 0.0,
            Stage::DownloadingProton(bytes) => 0.35 * part(*bytes),
            Stage::UnpackingProton => 0.35,
            Stage::DownloadingRuntime(bytes) => 0.45 + 0.25 * part(*bytes),
            Stage::UnpackingRuntime => 0.7,
            Stage::CheckingRuntime => 0.8,
            Stage::AddingGooglePlay => 0.5,
            Stage::AddingPieces => 0.85,
            Stage::Installing | Stage::InGooglePlay => 0.9,
        }
    }
}

/// How much has come in when the bar is half-way through a download: about half of what
/// Proton and its runtime are. How much there is in all is not told, so the bar fills
/// ever more slowly, as for a system's update (see `os::image_steps`).
const HALF_WAY: u64 = 250 * 1024 * 1024;

/// Whoever is told what an install is on.
type Teller = Box<dyn Fn(Stage)>;

thread_local! {
    static TOLD: RefCell<Option<Teller>> = const { RefCell::new(None) };
}

/// Do `work`, and give `tell` each step of it as it begins.
pub fn telling<T>(tell: impl Fn(Stage) + 'static, work: impl FnOnce() -> T) -> T {
    let before = TOLD.with(|told| told.borrow_mut().replace(Box::new(tell)));
    let done = work();
    TOLD.with(|told| *told.borrow_mut() = before);
    done
}

/// Say what is being done now, if anyone asked to be told.
pub fn on(stage: Stage) {
    TOLD.with(|told| {
        if let Some(tell) = told.borrow().as_ref() {
            tell(stage);
        }
    });
}

/// What `umu-run` is on, by a line it prints (1.4.4: `umu_proton.py`, `umu_runtime.py`);
/// `None` for a line that says nothing of it. Worded another way by a later one, the
/// last step that was known stays.
fn of_umu(line: &str) -> Option<Stage> {
    const RUNTIME: &str = "SteamLinuxRuntime"; // (not shown)
    const RUNTIME_COMING: &str = "please wait..."; // (not shown)
    const IS_WHOLE: &str = "is OK"; // (not shown)
    const CHECKING: &str = "Verifying integrity of "; // (not shown)
    let said = line.split_once(": ").map_or(line, |(_, said)| said).trim();
    // Proton speaks: `umu-run` has all it needs, and has started it on the program.
    if line.starts_with("Proton: ") || line.starts_with("ProtonFixes[") {
        return Some(Stage::Installing);
    }
    let fetching = said.starts_with("Downloading ") || (said.starts_with("Found '") && said.ends_with("resuming..."));
    if fetching {
        // "Downloading steamrt4 (4.0.…), please wait..." is the runtime.
        return Some(match said.ends_with(RUNTIME_COMING) || said.contains(RUNTIME) {
            true => Stage::DownloadingRuntime(0),
            false => Stage::DownloadingProton(0),
        });
    }
    if said.starts_with("Extracting ") {
        return Some(Stage::UnpackingProton);
    }
    if said.starts_with(RUNTIME) && said.ends_with(IS_WHOLE) {
        return Some(Stage::UnpackingRuntime);
    }
    said.starts_with(CHECKING).then_some(Stage::CheckingRuntime)
}

/// Follows one run of `umu-run` by what it prints.
pub(crate) struct Umu {
    /// What the step is called once the program runs: the app's installer, or
    /// something put in for it first.
    at_work: Stage,
    /// How much of what it prints has been read.
    read: usize,
    now: Option<Stage>,
}

impl Umu {
    pub(crate) fn new(at_work: Stage) -> Umu {
        Umu { at_work, read: 0, now: None }
    }

    /// Look again: `log` is where it prints, `process` its number. What it is on is
    /// told when that has changed.
    pub(crate) fn look(&mut self, log: &Path, process: u32) {
        // Once the program runs, what is printed is its own.
        if self.now == Some(self.at_work) {
            return;
        }
        let said = std::fs::read(log).unwrap_or_default();
        let new = said.get(self.read..).unwrap_or_default();
        // Whole lines only: the last may still be being written.
        let whole = new.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        self.read += whole;
        let mut now = self.now;
        for line in String::from_utf8_lossy(&new[..whole]).lines().filter(|line| !line.trim().is_empty()) {
            super::journal::note(line);
            match of_umu(line) {
                Some(Stage::Installing) => {
                    now = Some(self.at_work);
                    break;
                }
                Some(stage) => now = Some(stage),
                None => {}
            }
        }
        match &mut now {
            Some(Stage::DownloadingProton(bytes)) => *bytes = come_in(process, false).max(*bytes),
            Some(Stage::DownloadingRuntime(bytes)) => *bytes = come_in(process, true).max(*bytes),
            _ => {}
        }
        if let Some(stage) = now.filter(|_| now != self.now) {
            on(stage);
        }
        self.now = now;
    }
}

/// How much has come in of what a process is downloading: the size of the unfinished
/// file it has open (`….parts`). `umu-run` keeps it in a folder with a name made up
/// each time, in one of two places, so the process is asked and not the folders. 0
/// where that cannot be seen.
fn come_in(process: u32, runtime: bool) -> u64 {
    let open = std::fs::read_dir(format!("/proc/{process}/fd")).into_iter().flatten().flatten(); // (not shown)
    open.filter_map(|file| {
        let path = std::fs::read_link(file.path()).ok()?;
        let name = path.file_name()?.to_str()?;
        (name.ends_with(".parts") && name.starts_with("SteamLinuxRuntime") == runtime)
            .then(|| std::fs::metadata(&path).ok().map(|file| file.len()))
            .flatten()
    })
    .max()
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// What `umu-run` 1.4.4 printed for a first Windows program on 2026-12-24 (Ubuntu
    /// 24.04), without the lines that say nothing new.
    const PRINTED: &str = "\
INFO: umu-launcher version 1.4.4 (3.14.4 (main, Aug 20 2026, 10:41:58) [GCC 15.2.0])
INFO: Downloading UMU-Proton-11.0-2e-x86_64.sha512sum...
INFO: Downloading UMU-Proton-11.0-2e-x86_64.tar.gz...
INFO: UMU-Proton-11.0-2e-x86_64.tar.gz: SHA512 is OK
INFO: Extracting UMU-Proton-11.0-2e-x86_64.tar.gz...
INFO: Using UMU-Proton-11.0-2e-x86_64
CRITICAL: steamrt4 validation failed
INFO: Setting up Unified Launcher for Windows Games on Linux...
INFO: Downloading steamrt4 (4.0.20261209.273066), please wait...
INFO: SteamLinuxRuntime_4.tar.xz: SHA256 is OK
INFO: Verifying integrity of steamrt4_platform_4.0.20261209.273066...
ProtonFixes[5299] INFO: Non-steam game UNKNOWN (umu-default)
Proton: /home/person/setup.exe
Extracting its own files
";

    fn log(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("crumpet-stage-{}-{tag}.log", std::process::id()))
    }

    #[test]
    fn each_step_of_a_first_windows_program_is_told_once() {
        let file = log("steps");
        let heard = Rc::new(RefCell::new(Vec::new()));
        let to = heard.clone();
        let (_, noted) = super::super::journal::keep(|| {
            telling(
                move |stage| to.borrow_mut().push(stage),
                || {
                    let mut umu = Umu::new(Stage::Installing);
                    // Read as it is written, now and then in the middle of a line.
                    for end in (0..=PRINTED.len()).step_by(7).chain([PRINTED.len()]) {
                        std::fs::write(&file, &PRINTED.as_bytes()[..end]).unwrap();
                        umu.look(&file, u32::MAX);
                    }
                },
            )
        });
        let _ = std::fs::remove_file(&file);
        assert_eq!(
            *heard.borrow(),
            [
                Stage::DownloadingProton(0),
                Stage::UnpackingProton,
                Stage::DownloadingRuntime(0),
                Stage::UnpackingRuntime,
                Stage::CheckingRuntime,
                Stage::Installing,
            ]
        );
        let shares: Vec<f32> = heard.borrow().iter().map(Stage::share).collect();
        assert!(shares.windows(2).all(|two| two[0] < two[1]) && shares.iter().all(|share| *share < 1.0), "{shares:?}");
        assert!(Stage::DownloadingProton(u64::MAX / 2).share() <= Stage::UnpackingProton.share());
        // In the install's log too, up to where the program itself speaks.
        assert!(noted.iter().any(|line| line.contains("SHA512 is OK")), "{noted:?}");
        assert!(!noted.iter().any(|line| line.contains("its own files")), "{noted:?}");
    }

    #[test]
    fn a_download_carried_on_and_a_piece_put_in_first_are_told_as_that() {
        let carried_on = "INFO: Found 'GE-Proton11-19.tar.gz.parts' in cache, resuming...";
        assert_eq!(of_umu(carried_on), Some(Stage::DownloadingProton(0)));
        let runtime = "INFO: Found 'SteamLinuxRuntime_4.tar.xz.20261209.parts' in cache, resuming...";
        assert_eq!(of_umu(runtime), Some(Stage::DownloadingRuntime(0)));
        assert_eq!(of_umu("INFO: Something a later one says"), None);

        let file = log("pieces");
        std::fs::write(&file, "Proton: winetricks\n").unwrap();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let to = heard.clone();
        telling(move |stage| to.borrow_mut().push(stage), || Umu::new(Stage::AddingPieces).look(&file, u32::MAX));
        let _ = std::fs::remove_file(&file);
        assert_eq!(*heard.borrow(), [Stage::AddingPieces]);
    }

    /// The size is that of the file the process has open, wherever it is.
    #[test]
    #[cfg(target_os = "linux")]
    fn how_much_has_come_in_is_seen_from_the_file_being_written() {
        let folder = std::env::temp_dir().join(format!("crumpet-stage-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let open = |name: &str, size: u64| {
            let file = std::fs::File::create(folder.join(name)).unwrap();
            file.set_len(size).unwrap();
            file
        };
        let kept = [open("UMU-Proton-11.tar.gz.parts", 341_000_000), open("SteamLinuxRuntime_4.tar.xz.1.parts", 7)];
        assert_eq!(come_in(std::process::id(), false), 341_000_000);
        assert_eq!(come_in(std::process::id(), true), 7);
        drop(kept);
        assert_eq!(come_in(std::process::id(), false), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_step_is_said_in_words_with_what_has_come_in() {
        let stage = Stage::DownloadingProton(341_000_000);
        assert_eq!(stage.line("Robo 3T"), "Downloading Proton");
        assert_eq!(stage.downloaded().as_deref(), Some("325 MB"));
        assert_eq!(Stage::DownloadingProton(0).downloaded(), None);
        assert_eq!(Stage::Installing.line("Robo 3T"), "Installing Robo 3T");
        for stage in [Stage::AddingGooglePlay, Stage::InGooglePlay, Stage::AddingPieces] {
            assert!(stage.line("Robo 3T").len() <= 34, "it stands in a button: {}", stage.line("Robo 3T"));
        }
        assert!(Stage::InGooglePlay.hint().contains("Skip") && Stage::Installing.hint().is_empty());
    }
}
