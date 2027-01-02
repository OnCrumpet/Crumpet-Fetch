//! Moonlight on this device, which shows what runs on another computer of the person's: the
//! other half of [`super::sunshine`]. Crumpet asks it what that computer has, and starts the
//! one the person pressed, so that nobody looks for it in a second list.
//!
//! Done with the words its program takes, as version 6.2.0 has them (tried with Sunshine
//! 2026.914). Its Android app takes none of them and is not reached from here.

use super::Machine;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::{Action, Told};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Something that the other computer has ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// Can it be started from here? Moonlight is told the name alone and takes the first that
    /// fits, large and small letters alike. So a second one of the same name would open the
    /// first, and a name that begins as an option does would be read as one.
    pub can_start: bool,
}

/// Where Moonlight's program is, the system's own first.
const WHERE: &str = r#"for one in moonlight moonlight-qt; do
  command -v "$one" >/dev/null && { echo "$one"; exit 0; }
done
flatpak info "$1" >/dev/null 2>&1 && echo flatpak
exit 0"#; // (not shown)
const NAMED: &str = "com.moonlight_stream.Moonlight"; // (not shown)

/// What [`Moonlight::apps`] says where this device was never let in.
pub const NOT_LET_IN: &str = "That computer doesn't know this device yet.";

pub struct Moonlight {
    machine: Arc<dyn Machine>,
    /// What its program is started with.
    program: Vec<String>,
}

/// Where its installer puts it on Windows and a Mac. [Not tried there.]
fn own_folder() -> Vec<PathBuf> {
    if cfg!(windows) {
        let programs = ["ProgramFiles", "LOCALAPPDATA"].into_iter().filter_map(std::env::var_os); // (not shown)
        let all = programs.map(|all| PathBuf::from(all).join("Moonlight Game Streaming").join("Moonlight.exe")); // (not shown)
        all.collect()
    } else if cfg!(target_os = "macos") {
        let mut all = vec![PathBuf::from("/Applications")]; // (not shown)
        all.extend(std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"))); // (not shown)
        all.into_iter().map(|one| one.join("Moonlight.app/Contents/MacOS/Moonlight")).collect()
    // (not shown)
    // (not shown)
    } else {
        Vec::new()
    }
}

impl Moonlight {
    /// The one on this device, if there is one.
    pub fn here(machine: Arc<dyn Machine>) -> Result<Option<Moonlight>> {
        if let Some(program) = own_folder().into_iter().find(|program| !cfg!(test) && program.is_file()) {
            return Ok(Some(Moonlight { machine, program: vec![program.to_string_lossy().into_owned()] }));
        }
        if cfg!(not(target_os = "linux")) && !cfg!(test) {
            return Ok(None);
        }
        let found = machine.as_ref().script(WHERE, &[NAMED])?;
        let program = match found.trim() {
            "" => return Ok(None),
            "flatpak" => ["flatpak", "run", NAMED].map(String::from).to_vec(), // (not shown)
            own => vec![own.to_string()],
        };
        Ok(Some(Moonlight { machine, program }))
    }

    /// What the computer at `address` has ready. `going` as in [`Machine::run`]: Moonlight
    /// looks for a while for one that does not answer.
    ///
    /// (Not with `--csv`, which says more about each: where it has not fetched their pictures
    /// before, 6.2.0 then never ends, and doesn't stop when it is told to.)
    pub fn apps(&self, address: &str, going: &dyn Fn() -> bool) -> Result<Vec<App>> {
        let words = self.words(&["list", reachable(address)?]); // (not shown)
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let output = self.machine.run(&words, "", going)?;
        if output.code == 0 {
            return Ok(read(&output.stdout));
        }
        // (These words it has in English alone, whatever language it speaks otherwise. Its
        // other answer to a list that it can't give is that nobody let this device in.)
        const NO_ANSWER: &str = "Failed to connect to"; // (not shown)
        if output.code == 1 || output.stderr.contains(NO_ANSWER) {
            return Err(Told::new("That computer doesn't answer.")
                .detail("Is it on, and on the same network as this device?")
                .action(Action::TryAgain)
                .with_log()
                .into());
        }
        Err(Told::new(NOT_LET_IN).detail("Let this device in there first, with four digits.").into())
    }

    /// What to run so that `app` opens on this screen. Leaving it does not close it there:
    /// Moonlight would close it without asking about unsaved work (tried with 6.2.0), and
    /// does so as well where the person set that in Moonlight, unless it is told not to.
    pub fn play(&self, address: &str, app: &App) -> Result<Vec<String>> {
        if !app.can_start {
            return Err(Told::new("This one can't be opened from here.")
                .detail("Choose it in Moonlight itself.")
                .into());
        }
        let how = ["stream", "--no-quit-after"]; // (not shown)
        Ok(self.words(&[how[0], how[1], reachable(address)?, &app.name]))
    }

    /// What to run to be let in, showing `digits`, which are then typed on the computer. Its
    /// window stays open when that is done: [`Moonlight::apps`] says whether it was.
    pub fn pair(&self, address: &str, digits: &str) -> Result<Vec<String>> {
        Ok(self.words(&["pair", "--pin", digits, reachable(address)?])) // (not shown)
    }

    fn words(&self, more: &[&str]) -> Vec<String> {
        self.program.iter().cloned().chain(more.iter().map(ToString::to_string)).collect()
    }
}

/// An address is handed over as a word of its own, which must not read as an option.
pub(super) fn reachable(address: &str) -> Result<&str> {
    let fits = |c: char| c.is_ascii_alphanumeric() || ".:-_[]%".contains(c);
    if address.is_empty() || address.starts_with('-') || !address.chars().all(fits) {
        return Err(Error::Unsupported("That isn't a computer's address.".into()));
    }
    Ok(address)
}

/// Its list, a name on each line.
fn read(said: &str) -> Vec<App> {
    let mut seen = HashSet::new();
    said.lines()
        .filter(|name| !name.trim().is_empty())
        .map(|name| {
            let can_start = seen.insert(name.to_lowercase()) && !name.starts_with('-');
            App { name: name.to_string(), can_start }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::Output;
    use std::sync::Mutex;

    /// A computer whose programs answer with this, and that remembers what it was asked.
    struct Answers {
        found: &'static str,
        said: Output,
        asked: Mutex<Vec<String>>,
    }

    impl Machine for Answers {
        fn run(&self, words: &[&str], _: &str, _: &dyn Fn() -> bool) -> Result<Output> {
            if words[0] == "sh" {
                return Ok(Output { code: 0, stdout: self.found.into(), stderr: String::new() });
            }
            self.asked.lock().unwrap().push(words.join(" "));
            Ok(Output { code: self.said.code, stdout: self.said.stdout.clone(), stderr: self.said.stderr.clone() })
        }
        fn as_administrator(&self, _: &[&str]) -> Result<Output> {
            panic!("nothing here needs a password")
        }
        fn web(&self, _: u16) -> Result<String> {
            unreachable!()
        }
        fn address(&self) -> Option<String> {
            None
        }
    }

    fn with(found: &'static str, code: i32, stdout: &str, stderr: &str) -> (Arc<Answers>, Option<Moonlight>) {
        let said = Output { code, stdout: stdout.into(), stderr: stderr.into() };
        let machine = Arc::new(Answers { found, said, asked: Mutex::default() });
        (machine.clone(), Moonlight::here(machine).unwrap())
    }

    #[test]
    fn what_the_other_computer_has_is_read_whatever_it_is_called() {
        let list = "Desktop\nSay \"hi\", 2,true\n\ndesktop\n\u{dc}n\u{ef}code \u{65e5}\u{672c}\n--quit-after\n";
        let (asked, moonlight) = with("moonlight\n", 0, list, "");
        let moonlight = moonlight.unwrap();
        let apps = moonlight.apps("192.168.1.5", &|| true).unwrap();
        let read: Vec<_> = apps.iter().map(|app| (app.name.as_str(), app.can_start)).collect();
        assert_eq!(
            read,
            [
                ("Desktop", true),
                ("Say \"hi\", 2,true", true),
                ("desktop", false),
                ("\u{dc}n\u{ef}code \u{65e5}\u{672c}", true),
                ("--quit-after", false)
            ]
        );
        assert_eq!(*asked.asked.lock().unwrap(), ["moonlight list 192.168.1.5"]);

        let words = moonlight.play("192.168.1.5", &apps[1]).unwrap();
        assert_eq!(words, ["moonlight", "stream", "--no-quit-after", "192.168.1.5", "Say \"hi\", 2,true"]);
        assert!(moonlight.play("192.168.1.5", &apps[2]).is_err() && moonlight.play("192.168.1.5", &apps[4]).is_err());
    }

    /// A computer with nothing, one that is off and one that never let this device in
    /// are three different things to the person.
    #[test]
    fn a_list_that_could_not_be_had_is_never_an_empty_one() {
        let ask = |code, out: &str, err: &str| {
            let (_, moonlight) = with("flatpak\n", code, out, err);
            moonlight.unwrap().apps("study-pc", &|| true).map_err(|error| error.told("Moonlight").summary)
        };
        assert_eq!(ask(0, "", ""), Ok(Vec::new()));
        assert_eq!(ask(255, "", "Failed to connect to study-pc\n"), Err("That computer doesn't answer.".into()));
        let unpaired = "Computer STUDY wurde nicht gekoppelt.";
        assert_eq!(ask(1, "", "Connection refused"), Err("That computer doesn't answer.".into()));
        assert_eq!(ask(255, "", unpaired), Err("That computer doesn't know this device yet.".into()));
    }

    #[test]
    fn it_is_started_the_way_it_was_installed_and_an_address_is_never_an_option() {
        assert!(with("", 0, "", "").1.is_none());
        let moonlight = with("flatpak\n", 0, "", "").1.unwrap();
        assert_eq!(
            moonlight.pair("fe80::1%eth0", "0412").unwrap().join(" "),
            "flatpak run com.moonlight_stream.Moonlight pair --pin 0412 fe80::1%eth0"
        );
        for address in ["", "--quit-after", "a b", "a;b"] {
            assert!(moonlight.pair(address, "0412").is_err(), "{address}");
        }
    }
}
