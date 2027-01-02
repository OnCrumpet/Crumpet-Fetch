//! The person's other computers as a client sees them: who is there, what each has ready, and
//! opening one of them here. On a computer it is [`super::moonlight`] and [`super::nearby`];
//! a demonstration and tests have made-up ones.

use super::moonlight::{App, Moonlight};
use super::nearby::{self, Computer, Kept};
use super::Machine;
use crumpet_fetch::error::{Error, Result};
use crumpet_fetch::told::Told;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub trait Others: Send + Sync {
    /// Is Moonlight here, which shows their apps?
    fn ready(&self) -> bool;
    /// Can it be asked here what a computer has ready? (Not Moonlight for Android.)
    fn lists(&self) -> bool {
        true
    }
    /// The ones the person keeps.
    fn kept(&self) -> Result<Vec<Computer>>;
    fn keep(&self, computer: &Computer) -> Result<()>;
    fn forget(&self, id: &str) -> Result<()>;
    /// The ones on this network that send their apps.
    fn look(&self) -> Result<Vec<Computer>>;
    /// The one at an address that was typed.
    fn at(&self, address: &str) -> Result<Computer>;
    fn apps(&self, computer: &Computer) -> Result<Vec<App>>;
    /// Open one of its apps on this screen.
    fn play(&self, computer: &Computer, app: &App) -> Result<()>;
    /// Ask to be let in, with digits that are typed there.
    fn pair(&self, computer: &Computer, digits: &str) -> Result<()>;
}

/// Four digits to be let in with.
pub fn digits() -> Result<String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|e| Error::Unsupported(e.to_string()))?;
    Ok(format!("{:04}", u32::from_le_bytes(bytes) % 10_000))
}

/// The real ones.
pub struct AtHand {
    machine: Arc<dyn Machine>,
    kept: Kept,
}

impl AtHand {
    pub fn new(machine: Arc<dyn Machine>, config: &std::path::Path) -> AtHand {
        AtHand { machine, kept: Kept::at(config) }
    }

    fn moonlight(&self) -> Result<Moonlight> {
        Moonlight::here(self.machine.clone())?
            .ok_or_else(|| Told::new("Moonlight isn't on this device.").detail("Install it first.").into())
    }

    fn start(&self, words: Vec<String>) -> Result<()> {
        let (program, rest) = words.split_first().ok_or_else(|| Error::Unsupported(String::new()))?;
        crate::install::launch_with(&PathBuf::from(program), rest)
    }
}

impl Others for AtHand {
    fn ready(&self) -> bool {
        self.moonlight().is_ok()
    }
    fn kept(&self) -> Result<Vec<Computer>> {
        self.kept.all()
    }
    fn keep(&self, computer: &Computer) -> Result<()> {
        self.kept.keep(computer)
    }
    fn forget(&self, id: &str) -> Result<()> {
        self.kept.forget(id)
    }
    fn look(&self) -> Result<Vec<Computer>> {
        let found = nearby::look(Duration::from_secs(3))?;
        // (What can't be written down now is found the next time.)
        let _ = self.kept.follow(&found, |address| Some(nearby::at(address).ok()?.id));
        Ok(found)
    }
    fn at(&self, address: &str) -> Result<Computer> {
        nearby::at(address)
    }
    fn apps(&self, computer: &Computer) -> Result<Vec<App>> {
        let moonlight = self.moonlight()?;
        // (The router may have given its number to another one, whose apps would be listed
        // under this one's name. Moonlight itself says why one doesn't answer.)
        if nearby::at(&computer.address).is_ok_and(|there| there.id != computer.id) {
            return Err(Told::new("Another computer answers at that address.")
                .detail("Look for your computers again, or remove this one and add it anew.")
                .into());
        }
        moonlight.apps(&computer.address, &|| true)
    }
    fn play(&self, computer: &Computer, app: &App) -> Result<()> {
        self.start(self.moonlight()?.play(&computer.address, app)?)
    }
    fn pair(&self, computer: &Computer, digits: &str) -> Result<()> {
        self.start(self.moonlight()?.pair(&computer.address, digits)?)
    }
}

/// Made-up computers, for a demonstration and for tests: a study PC with a game and a
/// writing program, which lets this device in once it was asked to.
#[derive(Default)]
pub struct Pretend(Mutex<Made>);

#[derive(Default)]
struct Made {
    without_moonlight: bool,
    kept: Vec<Computer>,
    let_in: Vec<String>,
    played: Vec<String>,
    /// What the study PC has, where that is not the usual.
    has: Vec<String>,
    /// Somebody has to type the digits there, and these are the ones it was asked with.
    strict: bool,
    digits: Option<String>,
    without_lists: bool,
}

impl Pretend {
    /// A device without Moonlight.
    pub fn without_moonlight() -> Pretend {
        Pretend(Mutex::new(Made { without_moonlight: true, ..Made::default() }))
    }

    /// One whose study PC was added and lets this device in.
    pub fn with_study() -> Pretend {
        let (kept, let_in) = (vec![study()], vec![study().id]);
        Pretend(Mutex::new(Made { kept, let_in, ..Made::default() }))
    }

    /// The same, and these are what it has.
    pub fn with_study_of(names: &[&str]) -> Pretend {
        let pretend = Pretend::with_study();
        pretend.made().has = names.iter().map(|name| name.to_string()).collect();
        pretend
    }

    /// The study PC lets nobody in until someone typed the digits there.
    pub fn strict() -> Pretend {
        Pretend(Mutex::new(Made { strict: true, ..Made::default() }))
    }

    /// The digits that this device showed last.
    pub fn digits(&self) -> Option<String> {
        self.made().digits.clone()
    }

    /// Someone types them at the study PC.
    pub fn type_them(&self) {
        self.made().let_in.push(study().id);
    }

    /// As on Android: what a computer has is not known here.
    pub fn without_lists() -> Pretend {
        let pretend = Pretend::with_study();
        pretend.made().without_lists = true;
        pretend
    }

    /// What was opened so far: "SuperTuxKart from Study PC".
    pub fn played(&self) -> Vec<String> {
        self.made().played.clone()
    }

    fn made(&self) -> std::sync::MutexGuard<'_, Made> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn study() -> Computer {
    // (not shown)
    Computer { id: "study-0001".into(), name: "Study PC".into(), address: "192.168.1.5".into() }
}

impl Others for Pretend {
    fn ready(&self) -> bool {
        !self.made().without_moonlight
    }
    fn lists(&self) -> bool {
        !self.made().without_lists
    }
    fn kept(&self) -> Result<Vec<Computer>> {
        Ok(self.made().kept.clone())
    }
    fn keep(&self, computer: &Computer) -> Result<()> {
        let mut made = self.made();
        made.kept.retain(|one| one.id != computer.id);
        made.kept.push(computer.clone());
        Ok(())
    }
    fn forget(&self, id: &str) -> Result<()> {
        self.made().kept.retain(|one| one.id != id);
        Ok(())
    }
    fn look(&self) -> Result<Vec<Computer>> {
        Ok(vec![study()])
    }
    fn at(&self, address: &str) -> Result<Computer> {
        super::moonlight::reachable(address.trim())?;
        Ok(Computer { address: address.trim().into(), ..study() })
    }
    fn apps(&self, computer: &Computer) -> Result<Vec<App>> {
        let made = self.made();
        assert!(!made.without_lists, "asked for what it can't say"); // (not shown)
        if !made.let_in.contains(&computer.id) {
            return Err(Told::new(super::moonlight::NOT_LET_IN).into());
        }
        let usual = ["LibreOffice Writer", "Marquee", "Lumen", "SuperTuxKart"].map(String::from);
        let names = if made.has.is_empty() { usual.to_vec() } else { made.has.clone() };
        Ok(names.into_iter().map(|name| App { name, can_start: true }).collect())
    }
    fn play(&self, computer: &Computer, app: &App) -> Result<()> {
        self.made().played.push(format!("{} from {}", app.name, computer.name));
        Ok(())
    }
    fn pair(&self, computer: &Computer, digits: &str) -> Result<()> {
        let mut made = self.made();
        made.digits = Some(digits.into());
        if !made.strict {
            made.let_in.push(computer.id.clone());
        }
        Ok(())
    }
}
