//! Crumpet OS's own updates, through the command its image comes with.
//!
//! The system is one read-only image. An update is written beside the running one and
//! takes over at the next start; one that does not start is left again for the one
//! before. How that is done is the image's business: `crumpet-os-update` is what it
//! promises to whoever asks, and nothing here knows of what is behind it.
//!
//! - `status`: how things stand, at once and without the network, as one JSON object;
//! - `check`: the same after asking for the newest version (`available`);
//! - `install`: fetch it and make it the next to start. It goes on if the asker goes;
//! - `rollback`: make the version before this one the next to start.
//!
//! None asks for a password of the person at the device: a TV has no keyboard.
//!
//! Run against the real one in a TV image in a virtual machine, all but a version that
//! does not start. [Not on a phone or a desk.]

use super::{Host, Manager, Pending};
use crumpet_fetch::error::{Error, Result};

pub(super) const COMMAND: &str = "crumpet-os-update"; // (not shown)

/// How things stand, by the system's own word. What it does not say is not so.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub(super) struct Status {
    pub running: Option<String>,
    /// In place, and takes over at the next start. Older than `running` when the
    /// person chose to go back.
    pub waiting: Option<String>,
    /// The one before, kept to go back to.
    pub previous: Option<String>,
    /// Tried, did not start, and was left again.
    pub failed: Option<String>,
    /// Being installed right now, whoever asked for it.
    pub busy: bool,
    /// Just updated, and the system is still making sure that it works. Nothing can
    /// be installed until it is.
    pub trial: bool,
    /// The newest there is to install (`check` only).
    pub available: Option<String>,
}

impl Status {
    /// Is what the next start takes older than what is running?
    pub fn goes_back(&self) -> bool {
        match (&self.waiting, &self.running) {
            (Some(waiting), Some(running)) => crumpet_fetch::version::compare_rpm(waiting, running).is_lt(),
            _ => false,
        }
    }

    /// The update that did not start, in words. Not once another one is in place:
    /// that one's restart is what matters then.
    pub fn did_not_start(&self) -> Option<String> {
        let failed = self.failed.as_ref().filter(|_| self.waiting.is_none() && !self.busy)?;
        Some(match &self.running {
            Some(running) => format!("Version {failed} did not start, so this device went back to version {running}."),
            None => format!("Version {failed} did not start, so this device went back to the one before."),
        })
    }
}

fn read(text: &str) -> Option<Status> {
    serde_json::from_str(text.trim()).ok()
}

/// How things stand; `None` on any other system, or where it gave no answer.
pub(super) fn status(host: &dyn Host) -> Option<Status> {
    if !host.has(COMMAND) {
        return None;
    }
    let out = host.run_briefly(COMMAND, &["status"], 20).ok().filter(|out| out.code == 0)?;
    read(&out.stdout)
}

/// Is there a newer version to install?
pub(super) fn pending(host: &dyn Host) -> Result<Vec<Pending>> {
    // (Asking while it installs would only be told that it is busy.)
    if status(host).is_some_and(|status| status.busy) {
        return Ok(Vec::new());
    }
    let out = host.run(COMMAND, &["check"])?;
    let Some(found) = read(&out.stdout).filter(|_| out.code == 0) else {
        return Err(refused(&out.stderr));
    };
    let Some(newest) = found.available.clone() else { return Ok(Vec::new()) };
    // Not one that is in use or in place already, nor one known not to start here.
    if [&found.running, &found.waiting, &found.failed].into_iter().flatten().any(|known| *known == newest) {
        return Ok(Vec::new());
    }
    if found.trial {
        return Err(Error::Unsupported(
            "A newer version is out. It can be installed in a few minutes, once this one has shown that it works."
                .to_string(),
        ));
    }
    Ok(vec![Pending {
        name: "Crumpet OS".to_string(), // (not shown): a name, the same in every language
        from: found.running.unwrap_or_default(),
        to: newest,
        manager: Manager::CrumpetOs,
        release: None,
    }])
}

/// What the command said as it gave up: its last sentence.
pub(super) fn refused(said: &str) -> Error {
    let last = said.lines().map(str::trim).rfind(|line| !line.is_empty());
    Error::Unsupported(match last {
        Some(why) => why.chars().take(240).collect(),
        None => "Crumpet OS could not do that, and did not say why.".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crumpet_fetch::platform::Platform;

    /// The system with `status` and `check` answering this.
    fn system(status: &str, check: &str) -> (FakeHost, Report) {
        let platform = Platform::preset("crumpet-os-tv").unwrap();
        let mut host = demo_host(&platform)
            .command("crumpet-os-update status", 0, status)
            .command("crumpet-os-update check", 0, check)
            .command("flatpak update --user", 0, "Nothing to do.\n")
            .command("flatpak update --system", 0, "Nothing to do.\n");
        host.after_update.clear();
        let report = describe(&host, &platform);
        (host, report)
    }

    #[test]
    fn it_is_updated_whole_and_never_with_pacman() {
        let platform = Platform::preset("crumpet-os-tv").unwrap();
        let host = demo_host(&platform);
        assert!(host.has("pacman"), "it is in the image");
        let report = describe(&host, &platform);
        assert_eq!(report.managers, [Manager::CrumpetOs, Manager::Flatpak]);
        assert!(report.note.contains("one whole image"), "{}", report.note);
        assert!(report.managers.iter().all(|manager| !manager.asks_for_password()));

        let found = check(&host, &report);
        assert!(found.problems.is_empty() && !found.restart_needed, "{found:?}");
        let own: Vec<Pending> = found.pending.into_iter().filter(|p| p.manager == Manager::CrumpetOs).collect();
        assert_eq!((own.len(), own[0].from.as_str(), own[0].to.as_str()), (1, "1", "2"));
        update_waiting(&host, &report, &own, &mut |_| {}).unwrap();
        assert_eq!(*host.streamed.lock().unwrap(), ["crumpet-os-update install"]);
        // In place: a restart is all that is left.
        let after = check(&host, &report);
        assert!(after.restart_needed && !after.goes_back);
        assert!(after.pending.iter().all(|p| p.manager != Manager::CrumpetOs));
    }

    #[test]
    fn an_image_without_the_command_is_left_alone() {
        let platform = Platform::preset("crumpet-os-tv").unwrap();
        let mut host = demo_host(&platform);
        host.programs.retain(|program| program != COMMAND);
        let report = describe(&host, &platform);
        assert_eq!(report.managers, [Manager::Flatpak]);
        assert!(report.note.contains("Use its own updater"), "{}", report.note);
    }

    #[test]
    fn a_version_that_did_not_start_is_said_and_not_offered_again() {
        let failed = r#"{"running":"2","previous":null,"failed":"3","available":"3"}"#;
        let (host, report) = system(failed, failed);
        let found = check(&host, &report);
        assert!(found.pending.is_empty());
        let said = "Version 3 did not start, so this device went back to version 2.";
        assert_eq!(found.restart_failed.as_deref(), Some(said));
        // The one after it is offered, and once in place its restart is asked for.
        let (host, report) = system(failed, r#"{"running":"2","failed":"3","available":"4"}"#);
        assert_eq!(check(&host, &report).pending[0].to, "4");
        let placed = r#"{"running":"2","waiting":"4","failed":"3"}"#;
        let (host, report) = system(placed, placed);
        let found = check(&host, &report);
        assert!(found.restart_needed && found.restart_failed.is_none());
    }

    #[test]
    fn going_back_is_offered_done_and_said_as_that() {
        let two = r#"{"running":"10","previous":"9"}"#;
        let (host, report) = system(two, two);
        assert_eq!(check(&host, &report).rollback.as_deref(), Some("Crumpet OS 9"));
        roll_back(&host, &mut |_| {}).unwrap();
        assert_eq!(*host.streamed.lock().unwrap(), ["crumpet-os-update rollback"]);
        // (9 is before 10, though not by its letters.)
        let back = r#"{"running":"10","waiting":"9","previous":"9"}"#;
        let (host, report) = system(back, back);
        let found = check(&host, &report);
        assert!(found.restart_needed && found.goes_back && found.rollback.is_none());
        // The version gone back from is no fault to report.
        let after = r#"{"running":"9","went_back_from":"10","available":null}"#;
        let (host, report) = system(after, after);
        let found = check(&host, &report);
        assert!(found.restart_failed.is_none() && found.pending.is_empty() && found.problems.is_empty());
    }

    #[test]
    fn with_nothing_newer_out_the_apps_are_still_updated() {
        let (host, report) = system(r#"{"running":"2"}"#, r#"{"running":"2","available":null}"#);
        update(&host, &report, &mut |_| {}).unwrap();
        let ran = host.streamed.lock().unwrap().clone();
        assert!(ran.iter().all(|command| command.starts_with("flatpak")) && !ran.is_empty(), "{ran:?}");
    }

    #[test]
    fn nothing_is_offered_while_it_is_busy_or_on_trial() {
        let busy = r#"{"running":"1","busy":true}"#;
        let (host, report) = system(busy, r#"{"running":"1","available":"2"}"#);
        let found = check(&host, &report);
        assert!(found.installing && found.pending.is_empty());
        let trial = r#"{"running":"2","previous":"1","trial":true,"available":"3"}"#;
        let (host, report) = system(trial, trial);
        let found = check(&host, &report);
        assert!(found.pending.is_empty() && found.problems[0].contains("in a few minutes"), "{found:?}");
    }

    #[test]
    fn what_it_says_when_it_refuses_is_passed_on() {
        let idle = r#"{"running":"1"}"#;
        let (host, report) = system(idle, idle);
        let host = host.failing("crumpet-os-update check", 1, "The update server could not be reached.\n");
        assert_eq!(check(&host, &report).problems, ["The update server could not be reached."]);
        let (mut host, report) = system(idle, r#"{"running":"1","available":"2"}"#);
        host.tool_lines.clear();
        host.install_lines = vec!["Fetching: 5%".into(), "An update is already being installed.".into()];
        host.install_code = 1;
        let pending = check(&host, &report).pending;
        let error = update_waiting(&host, &report, &pending, &mut |_| {}).unwrap_err();
        assert_eq!(error.to_string(), "An update is already being installed.");
        // Nonsense is a check that failed, never "up to date".
        let (host, report) = system(idle, "?");
        assert_eq!(check(&host, &report).problems.len(), 1);
    }

    #[test]
    fn its_full_read_only_root_does_not_stop_an_update() {
        let df = |free_kb: u64, at: &str| {
            format!("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/x 1 1 {free_kb} 1% {at}\n")
        };
        let idle = r#"{"running":"1"}"#;
        let with = |var: u64| {
            let (host, report) = system(idle, idle);
            (host.command("df -Pk /", 0, &df(0, "/")).command("df -Pk /var", 0, &df(var, "/var")), report)
        };
        let pending =
            |manager| Pending { name: String::new(), from: String::new(), to: String::new(), manager, release: None };
        let (host, report) = with(20_000_000);
        assert!(preflight(&host, &report, &[], true).is_ok());
        // Little room for apps holds up the apps, and not the system.
        let (host, report) = with(100_000);
        assert!(preflight(&host, &report, &[pending(Manager::CrumpetOs)], true).is_ok());
        let told = preflight(&host, &report, &[pending(Manager::Flatpak)], true).unwrap_err().told("");
        assert_eq!(told.summary, "Free some room before updating.");
    }
}
