//! What to tell the person when something did not work: a line, the rest, and what
//! would put it right.
//!
//! An error used to be one sentence that had to do all three: say what happened,
//! say why, and say what to do about it, in words that fit beside a button and in a
//! message that is gone after seven seconds. "This system has updates its package
//! lists already know of. Update the system first, then install this: one package
//! brought in ahead of the rest can stop others from working." is all three at
//! once, with the one thing to do in the middle, beside a "Try again" that fails
//! again.
//!
//! A [`Told`] keeps them apart. `summary` is one short sentence that starts with
//! what to do or with what happened to the person's thing, and reads right with
//! nothing in front of it. `detail` is the reason, the code, the tool's own words:
//! what a client shows under "More info". `action` is what would put it right, as
//! something a client can put on a button, so that nobody has to guess it from the
//! words. `log` says there is a log worth reading.
//!
//! Fetch decides all of it; a client only draws it. `Error::told` gives one for
//! every error, also for those not yet written this way: their sentence is the
//! summary, with nothing under it.

use crate::model::AppId;
use std::path::PathBuf;

/// Where the name of the thing concerned goes in a summary or a detail: the app
/// being installed, as its page calls it. The place that makes the error seldom
/// knows that name; whoever shows it does ([`Told::about`]).
pub const NAME: &str = "{name}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// "Update your system before installing Steam."
    pub summary: String,
    /// The reason, the cause, what the tool printed. Empty where there is no more.
    pub detail: String,
    /// What would put it right.
    pub action: Action,
    /// There is a log worth reading.
    pub log: bool,
    /// The summary where nobody knows the name of what it is about: a whole
    /// sentence of its own ("Update your system before installing this."), since a
    /// stand-in word put where the name goes would stay in English inside a
    /// translated sentence. Empty for a summary that names nothing.
    pub plain: String,
    /// The summary names something of the person's beside what it is about: another app
    /// they have, a store they added. Such a line is never put in a report to Crumpet's
    /// makers (see `troubles`).
    pub names_others: bool,
}

/// What would put it right, for a client to offer as its main button.
/// What is said where this device could not reach the internet, whatever found it out.
pub const NO_INTERNET: &str = "No internet connection.";

/// Did something fail for want of the internet, by what the network library or a
/// tool said of it (a name that could not be resolved, no route)?
pub fn sounds_offline(said: &str) -> bool {
    let said = said.to_lowercase();
    [
        "could not resolve",                    // (not shown)
        "couldn't resolve",                     // (not shown)
        "failed to lookup address",             // (not shown)
        "dns error",                            // (not shown)
        "name or service not known",            // (not shown)
        "temporary failure in name resolution", // (not shown)
        "network is unreachable",               // (not shown)
        "no route to host",                     // (not shown)
        "no internet connection",               // (not shown)
    ]
    .iter()
    .any(|words| said.contains(words))
}

/// Could one address not be reached, by what `http` said of it? That may be the
/// internet, or that one store being down: a connection that was interrupted says no
/// more than that, so it is not called being offline by itself.
pub fn sounds_unreachable(said: &str) -> bool {
    let low = said.to_lowercase();
    sounds_offline(said)
        || ["no connection to", "the connection was interrupted", "couldn't reach"] // (not shown)
            .iter()
            .any(|words| low.contains(words))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing the person can do from here.
    None,
    TryAgain,
    /// Install the system's waiting updates.
    UpdateSystem,
    /// Finish an update that was cut off.
    Repair,
    /// Restart the device.
    Restart,
    /// Something this needs is not on the device: put it in, then go on with this.
    Install(Helper),
    /// The same, where it is known which app it is: the launcher a game is played
    /// through, the game some extra content goes into.
    InstallFirst(First),
    SignIn(Account),
    /// The person's password on the other computer this is done on (`servers::remote`).
    Password,
    /// Android's "install unknown apps", for this app.
    AllowInstalls,
    /// Make room on the disk.
    FreeRoom,
    OpenPage(AppId),
    OpenFolder(PathBuf),
    OpenAddress(String),
    Settings(Section),
    /// A maker's package sets up its maker's own software source (`dl.google.com`)
    /// that its page did not name: the person is asked whether to add it, and the
    /// install goes ahead with their yes.
    AllowSource(String),
    /// A downloaded Flatpak file goes by the name (`id`) of an app that is on the
    /// device already and did not come from here, whose place it would take: the
    /// person is asked, told that app's name (`there`), and the install goes ahead
    /// with their yes (`install::may_replace`).
    AllowReplacing {
        id: String,
        there: String,
    },
    /// Something by this name, which Crumpet did not put there, is where an add-on for a
    /// game goes: the person is asked, and the install goes ahead with their yes
    /// (`addons::install` with `take_over`). What was there is kept in a folder of
    /// Crumpet's.
    TakeOver(String),
    /// World of Warcraft is not where it usually is: the person may choose its folder
    /// (`addons::remember_folder`), and the install is tried again.
    FindGame,
    /// Turn on a source that is set up here but off.
    TurnOn(Switched),
    /// Switch off the system's software sources that could not be read and stop
    /// every update: each entry in its own file, as `os::switch_off_source` takes
    /// them (the file, the address and the suite; one per line).
    SwitchOffSource(String),
}

/// A source that is set up on the device but turned off, which can be turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switched {
    /// Flathub in Flatpak (see `platform::LinuxInfo::flathub_off`).
    Flathub,
    /// Arch's multilib repository in pacman.conf (see `platform::LinuxInfo::multilib_off`).
    Multilib,
}

/// Something another thing needs before it can be installed or started. Which
/// package or app that is on this device is the client's to work out: the place
/// that finds it missing knows only what is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Helper {
    Steam,
    Fuse,
    /// A browser that gives a web app a window of its own.
    Browser,
    Python,
    Flatpak,
    /// Snap's service, for the Snap Store (offered on Ubuntu, whose own it is).
    Snapd,
    /// A program that downloads torrents.
    TorrentApp,
    /// Podman, which runs apps for a home server.
    Podman,
    /// A way to ask for the system's password (pkexec, from polkit).
    PasswordPrompt,
    /// Feral's GameMode, which has the system give a game its all.
    GameMode,
    /// MangoHud, which draws frames a second and temperatures over a game.
    MangoHud,
}

/// An app another one cannot do without, and what it is to be had as on this device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct First {
    /// What people call it: "Battle.net". Empty where whoever found it missing does not
    /// know; the client then has it from the app's own page.
    pub name: String,
    /// Best first: the first of them that the sources here have is the one to install.
    pub any: Vec<AppId>,
    /// Where only its build for one system will do ("linux", "windows"): a game's extra
    /// content goes into the build it was made for. Empty where its best file here does.
    pub build: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    GitHub,
    Gog,
    Steam,
    Epic,
}

/// A part of a client's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Sources,
    Torrents,
    Accounts,
    Updates,
    Storage,
}

impl Told {
    /// A line, with nothing under it and nothing to do about it.
    pub fn new(summary: impl Into<String>) -> Told {
        Told {
            summary: summary.into(),
            detail: String::new(),
            action: Action::None,
            log: false,
            plain: String::new(),
            names_others: false,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Told {
        self.detail = detail.into();
        self
    }

    pub fn action(mut self, action: Action) -> Told {
        self.action = action;
        self
    }

    /// What to say where the name is not known (see `plain`).
    pub fn plain(mut self, sentence: impl Into<String>) -> Told {
        self.plain = sentence.into();
        self
    }

    pub fn with_log(mut self) -> Told {
        self.log = true;
        self
    }

    /// The summary names something else of the person's (see `names_others`).
    pub fn that_names_others(mut self) -> Told {
        self.names_others = true;
        self
    }

    /// Is the thing's name still to be filled in?
    pub fn names_it(&self) -> bool {
        self.summary.contains(NAME) || self.detail.contains(NAME)
    }

    /// The same, about `name`: "Update your system before installing Steam."
    pub fn about(mut self, name: &str) -> Told {
        self.summary = self.summary.replace(NAME, name);
        self.detail = self.detail.replace(NAME, name);
        self
    }

    /// The summary where nobody knows what it is about: the sentence written for
    /// that (`plain`). [One that names something and was given no such sentence
    /// falls back to "this" in the name's place, which reads right in English only.]
    pub fn plainly(&self) -> String {
        if !self.plain.is_empty() || !self.summary.contains(NAME) {
            return if self.plain.is_empty() { self.summary.clone() } else { self.plain.clone() };
        }
        match self.summary.strip_prefix(NAME) {
            // Kept out of the catalogue: as a key, "This{}" would match every line starting "This".
            Some(rest) => format!("This{}", rest.replace(NAME, "this")), // (not shown)
            None => self.summary.replace(NAME, "this"),
        }
    }
}

impl From<Told> for crate::error::Error {
    fn from(told: Told) -> Self {
        crate::error::Error::Told(Box::new(told))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn a_told_error_is_a_line_the_rest_and_what_to_do() {
        let told = Told::new("Update your system before installing {name}.")
            .plain("Update your system before installing this.")
            .detail("This system already knows of newer packages than it has installed.")
            .action(Action::UpdateSystem);
        assert!(told.names_it());
        // Whoever shows it knows the name; printed bare, the sentence still stands.
        let error: Error = told.clone().into();
        assert_eq!(error.to_string(), "Update your system before installing this.");
        let said = error.told("Steam");
        assert_eq!(said.summary, "Update your system before installing Steam.");
        assert_eq!(said.action, Action::UpdateSystem);
        assert!(!said.names_it() && !said.log);
        assert_eq!(Told::new("{name} was not installed.").plainly(), "This was not installed.");
    }

    #[test]
    fn every_other_error_is_told_too() {
        // One not yet written this way: its sentence, and nothing more.
        let old = Error::Unsupported("That is not a torrent file.".to_string()).told("Harbor");
        assert_eq!((old.summary.as_str(), old.detail.as_str()), ("That is not a torrent file.", ""));
        assert_eq!(old.action, Action::None);
        // The ones Fetch makes itself say what happened first, and keep the figures
        // for whoever asks.
        let sums = Error::DigestMismatch { expected: "aa11".into(), actual: "bb22".into() }.told("Harbor");
        assert_eq!(sums.summary, "The download didn't match its checksum, so it was deleted.");
        assert!(sums.detail.contains("aa11") && sums.detail.contains("bb22"));
        assert_eq!(sums.action, Action::TryAgain);
        let busy = Error::Status { code: 503, url: "https://files.example/a".into() }.told("Harbor");
        assert_eq!(busy.action, Action::TryAgain);
        assert!(busy.summary.starts_with("files.example"), "{}", busy.summary);
        let limit = Error::RateLimited { source: "GitHub", hint: "Signing in raises it.".into() }.told("Harbor");
        assert_eq!(limit.action, Action::SignIn(Account::GitHub));
        // A whole sentence each, with a capital: none is glued after another.
        for error in [
            Error::Parse("eof".into()),
            Error::Io(std::io::Error::other("disk")),
            Error::Cancelled,
            Error::Network("No connection to files.example. Check your internet connection.".into()),
        ] {
            let said = error.told("Harbor").summary;
            assert!(said.starts_with(char::is_uppercase) && said.ends_with('.'), "{said}");
        }
    }
}
