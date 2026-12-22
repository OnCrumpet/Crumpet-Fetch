//! How far a new image of the whole system has come (Kinoite, Silverblue), as
//! `rpm-ostree` tells it.
//!
//! What it prints says nothing while it downloads, unless a terminal is there to draw
//! on: ten minutes of silence on a slow line. Its service tells whoever listens much
//! more: how much has been downloaded, how fast, and which part of the work it is on.
//! That is listened to here ([`listen`]) and put into a few steps ([`Steps`]).
//!
//! It never says how much there is to download in all. The files it asks for grow as
//! it reads what the new image holds (559, then 752, 1668, 3607, 5824, 6812, 7140 on
//! one update), and Fedora does not write the size into the image. So there are steps
//! and megabytes here, and no percentage to show a person.

/// Something `rpm-ostree` said besides what it prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// So much has come in, so fast (bytes, and bytes a second).
    Download { bytes: u64, speed: u64 },
    /// It began on a part of the work, named as it names it.
    Begins(String),
}

/// Where the new image of the system is.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// This one, counted from 1, and how many there are.
    pub number: u32,
    pub of: u32,
    /// "Downloading": to be put into the person's language by whoever shows it.
    pub what: &'static str,
    /// While downloading: how much has come in, and how fast (bytes, bytes a second).
    pub bytes: u64,
    pub speed: u64,
    /// How far to fill a bar, 0 to 1. It never goes back. Not a percentage to write
    /// down: how much is left is not known.
    pub share: f32,
}

impl Step {
    /// "Step 1 of 4: Downloading, 325 MB, 20 MB/s", in English, for a log.
    pub fn line(&self) -> String {
        let mut said = format!("Step {} of {}: {}", self.number, self.of, self.what); // (not shown)
        for part in [self.downloaded(), self.pace()].into_iter().flatten() {
            said.push_str(", ");
            said.push_str(&part);
        }
        said
    }

    /// "325 MB": what has come in, while downloading.
    pub fn downloaded(&self) -> Option<String> {
        (self.bytes > 0).then(|| crumpet_fetch::model::human_size(self.bytes))
    }

    /// "20 MB/s", while downloading.
    pub fn pace(&self) -> Option<String> {
        (self.speed > 0).then(|| format!("{}/s", crumpet_fetch::model::human_size(self.speed)))
        // (not shown)
    }
}

/// What the parts are called on screen.
const DOWNLOADING: &str = "Downloading";
const UNPACKING: &str = "Unpacking";
const OWN_PACKAGES: &str = "Adding the packages you installed";
const GETTING_READY: &str = "Getting it ready for the next start";

/// How much has come in when the bar is half-way through the download. How much there
/// is in all is not known, so the bar fills by what has come in, ever more slowly, and
/// never reaches the end of the step by itself. (The share of the files asked for was
/// tried: it was full within a second and stood there, see above.)
const HALF_WAY: u64 = 400 * 1024 * 1024;

/// What `rpm-ostree` calls the first of its work after the download, and the last.
const TREE: &str = "Checking out tree"; // (not shown)
const STAGING: &str = "Staging deployment"; // (not shown)

/// What `rpm-ostree` calls the parts of adding the person's own packages, in their
/// order: each one begun fills the bar a little further.
const OWN_PARTS: [&str; 11] = [
    "Importing rpm-md",          // (not shown)
    "Resolving dependencies",    // (not shown)
    "Downloading from",          // (not shown)
    "Importing packages",        // (not shown)
    "Relabeling",                // (not shown)
    "Checking out packages",     // (not shown)
    "Running systemd-sysusers",  // (not shown)
    "Running pre scripts",       // (not shown)
    "Running post scripts",      // (not shown)
    "Running posttrans scripts", // (not shown)
    "Writing",                   // (not shown)
];

/// The steps of one update, from what is heard of it.
pub struct Steps {
    /// Packages the person added are put onto the new image, which takes two steps
    /// more: the image is unpacked for it, and written again afterwards.
    layered: bool,
    step: Option<Step>,
}

impl Steps {
    pub fn new(layered: bool) -> Steps {
        Steps { layered, step: None }
    }

    /// Take what was heard. The answer is where it is now, when that has changed.
    pub fn heard(&mut self, heard: &Heard) -> Option<Step> {
        let (what, part, bytes, speed) = match heard {
            Heard::Download { bytes, speed } => {
                (DOWNLOADING, *bytes as f32 / (*bytes + HALF_WAY) as f32, *bytes, *speed)
            }
            Heard::Begins(name) => {
                if name.starts_with(TREE) {
                    (UNPACKING, 0.0, 0, 0)
                } else if name.starts_with(STAGING) {
                    (GETTING_READY, 0.0, 0, 0)
                } else {
                    let at = OWN_PARTS.iter().position(|part| name.starts_with(part))?;
                    (OWN_PACKAGES, at as f32 / OWN_PARTS.len() as f32, 0, 0)
                }
            }
        };
        // (Counted wrong at the start, by a system that would not say what is layered.)
        self.layered |= matches!(what, UNPACKING | OWN_PACKAGES);
        // How much of the bar each step has: about the time each took on a Kinoite box
        // with packages of its own (68, 12, 82 and 57 seconds), with more for the
        // download, which is what a slower line makes longer.
        let (number, from, to) = match (what, self.layered) {
            (DOWNLOADING, true) => (1, 0.0, 0.45),
            (DOWNLOADING, false) => (1, 0.0, 0.75),
            (UNPACKING, _) => (2, 0.45, 0.5),
            (OWN_PACKAGES, _) => (3, 0.5, 0.8),
            (_, true) => (4, 0.8, 1.0),
            (_, false) => (2, 0.75, 1.0),
        };
        let before = self.step.as_ref();
        // (A word of an earlier step that comes late does not lead back to it.)
        if before.is_some_and(|step| number < step.number) {
            return None;
        }
        // (Never back, whatever is heard.)
        let share = (from + (to - from) * part.clamp(0.0, 1.0)).max(before.map_or(0.0, |step| step.share));
        let step = Step { number, of: if self.layered { 4 } else { 2 }, what, bytes, speed, share };
        if before == Some(&step) {
            return None;
        }
        self.step = Some(step.clone());
        Some(step)
    }
}

/// Listens to `rpm-ostree` until it is dropped.
pub struct Listener {
    #[cfg(target_os = "linux")]
    shared: std::sync::Arc<linux::Shared>,
    heard: std::sync::mpsc::Receiver<Heard>,
}

impl Listener {
    /// The next thing heard, where there is one already.
    pub fn next(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
}

/// Listen to what `rpm-ostree`'s service tells of the update that is running, or about
/// to. Where it cannot be listened to nothing is heard, and the update goes on as well.
#[cfg(target_os = "linux")]
pub fn listen() -> Listener {
    let (tell, heard) = std::sync::mpsc::channel();
    let shared = std::sync::Arc::new(linux::Shared::default());
    let theirs = shared.clone();
    std::thread::spawn(move || {
        // (Not listened to: the update goes on, with only what it prints.)
        let _ = linux::follow(&theirs, &tell);
    });
    Listener { shared, heard }
}

#[cfg(not(target_os = "linux"))]
pub fn listen() -> Listener {
    Listener { heard: std::sync::mpsc::channel().1 }
}

#[cfg(target_os = "linux")]
impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::Heard;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use zbus::blocking::{connection::Builder, Connection, MessageIterator};

    #[derive(Default)]
    pub struct Shared {
        over: AtomicBool,
        line: Mutex<Option<Connection>>,
    }

    impl Shared {
        /// The line is closed, not left to itself: `rpm-ostree` counts an update as
        /// going on for as long as somebody listens to it.
        pub fn stop(&self) {
            let mut line = self.line.lock().unwrap();
            self.over.store(true, Ordering::SeqCst);
            if let Some(line) = line.take() {
                let _ = line.close();
            }
        }
    }

    /// Wait for the update to have an address of its own, and pass on what is said there.
    pub fn follow(shared: &Shared, tell: &std::sync::mpsc::Sender<Heard>) -> zbus::Result<()> {
        let system = Connection::system()?;
        let address = loop {
            if shared.over.load(Ordering::SeqCst) {
                return Ok(());
            }
            // (Empty until the update has begun.)
            match address(&system)? {
                there if !there.is_empty() => break there,
                _ => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        };
        let line = Builder::address(address.as_str())?.p2p().build()?;
        {
            let mut kept = shared.line.lock().unwrap();
            if shared.over.load(Ordering::SeqCst) {
                return Ok(());
            }
            *kept = Some(line.clone());
        }
        for message in MessageIterator::from(line) {
            let message = message?;
            let header = message.header();
            let Some(member) = header.member() else { continue };
            let said = match member.as_str() {
                "DownloadProgress" => download(&message.body()),
                "TaskBegin" => message.body().deserialize::<String>().ok().map(Heard::Begins),
                "PercentProgress" => {
                    message.body().deserialize::<(String, u32)>().ok().map(|(name, _)| Heard::Begins(name))
                }
                "Finished" => break,
                _ => None,
            };
            if said.is_some_and(|said| tell.send(said).is_err()) {
                break;
            }
        }
        shared.stop();
        Ok(())
    }

    /// Where the update that is running is listened to. (`rpm-ostree cancel` finds it
    /// the same way.)
    fn address(system: &Connection) -> zbus::Result<String> {
        let service = "org.projectatomic.rpmostree1"; // (not shown)
        let path = "/org/projectatomic/rpmostree1/Sysroot"; // (not shown)
        let asked = ("org.projectatomic.rpmostree1.Sysroot", "ActiveTransactionPath"); // (not shown)
        let said = system.call_method(Some(service), path, Some("org.freedesktop.DBus.Properties"), "Get", &asked)?; // (not shown)
        let value: zbus::zvariant::OwnedValue = said.body().deserialize()?;
        Ok(String::try_from(value).unwrap_or_default())
    }

    /// `DownloadProgress`: when it began and for how long, what is outstanding, the
    /// lists read, the deltas, the files, and the bytes (come in, a
    /// second).
    type Progress = ((u64, u64), (u32, u32), (u32, u32, u32), (u32, u32, u32, u64), (u32, u32), (u64, u64));

    fn download(body: &zbus::message::Body) -> Option<Heard> {
        let (_, _, _, _, _, (bytes, speed)) = body.deserialize::<Progress>().ok()?;
        Some(Heard::Download { bytes, speed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn down(mb: u64) -> Heard {
        Heard::Download { bytes: mb * 1024 * 1024, speed: 20 * 1024 * 1024 }
    }

    fn begins(name: &str) -> Heard {
        Heard::Begins(name.to_string())
    }

    #[test]
    fn an_image_with_packages_of_ones_own_comes_in_four_steps_and_the_bar_never_goes_back() {
        let mut steps = Steps::new(true);
        // As heard from a Kinoite box.
        let heard = [
            down(3),
            down(325),
            down(474),
            down(548),
            down(675),
            begins("Checking out tree 58451ec"),
            begins("Importing rpm-md"),
            begins("Relabeling (3/19)"),
            begins("Checking out packages (19/19)"),
            begins("Running posttrans scripts"),
            begins("Writing rpmdb"),
            begins("Writing OSTree commit"),
            begins("Staging deployment"),
        ];
        let told: Vec<Step> = heard.iter().filter_map(|one| steps.heard(one)).collect();
        assert!(told.windows(2).all(|two| two[0].share <= two[1].share && two[0].number <= two[1].number), "{told:?}");
        assert!(told.iter().all(|step| step.of == 4 && step.share <= 1.0));
        let bar: Vec<f32> = told[..5].iter().map(|step| step.share).collect();
        assert!(
            bar[0] < 0.01 && bar.windows(2).all(|two| two[0] < two[1]) && bar[4] < 0.45,
            "moving all along: {bar:?}"
        );
        assert_eq!(told[1].line(), "Step 1 of 4: Downloading, 325 MB, 20.0 MB/s");
        assert_eq!(told.last().unwrap().line(), "Step 4 of 4: Getting it ready for the next start");
        assert_eq!(told.iter().map(|step| step.number).collect::<std::collections::BTreeSet<_>>().len(), 4);
    }

    #[test]
    fn an_image_as_it_comes_is_two_steps() {
        let mut steps = Steps::new(false);
        assert_eq!(steps.heard(&down(10)).map(|step| (step.number, step.of)), Some((1, 2)));
        assert_eq!(steps.heard(&down(10)), None, "nothing new");
        assert_eq!(steps.heard(&begins("Something it never said before")), None);
        assert_eq!(steps.heard(&begins("Staging deployment")).map(|step| (step.number, step.of)), Some((2, 2)));
        assert_eq!(steps.heard(&down(11)), None, "late, and not gone back to");
    }
}
