//! How much memory this device has, and whether an AI model fits in it.
//!
//! A model that runs on the person's own device is read into memory whole: into the
//! graphics card's where it fits, which is quick, or into the computer's own, which is
//! several times slower. One that fits in neither does not run, or brings the whole
//! device to a crawl. No list of models says so of the device in hand, so it is worked
//! out here before several gigabytes are fetched for nothing.
//!
//! [The room a model needs is an estimate: its file, a tenth more, and a gigabyte for the
//! conversation. The program that runs it decides how it is shared out between the graphics
//! card and the processor, and a long conversation takes more.]

use crate::compat::{Level, Verdict};
use crate::platform::{Os, Platform};
use std::path::Path;

/// A gigabyte as memory is counted.
pub const GB: u64 = 1024 * 1024 * 1024;

/// Below this the fuller file of a model is the one put first (see [`liked`]).
pub const SMALL: u64 = 5 * GB / 2;

/// The memory of a graphics card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Graphics {
    /// None of its own that is known: a model runs on the processor.
    #[default]
    Unknown,
    /// This many bytes of its own.
    Own(u64),
    /// The computer's own memory, which its graphics use as well (Apple's processors).
    Shared,
    /// Only a program of the system's can say, which takes a moment and may wake the card:
    /// asked when somebody looks at a model, and once (see [`Memory::graphics`]).
    Ask,
}

/// What a device has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// The device's own memory, in bytes.
    pub ram: u64,
    pub graphics: Graphics,
}

impl Memory {
    /// This device's. `None` where the system does not say.
    pub fn here(os: Os) -> Option<Memory> {
        let ram = match os {
            Os::Linux | Os::Android => meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)?,
            Os::MacOs => said("sysctl", &["-n", "hw.memsize"])?.trim().parse().ok()?,
            Os::Windows => windows_ram()?,
            Os::Ios => return None,
        };
        let graphics = match os {
            Os::Linux if Path::new("/proc/driver/nvidia/version").exists() => Graphics::Ask,
            Os::Linux => amd(Path::new("/sys/class/drm")).map_or(Graphics::Unknown, Graphics::Own),
            Os::MacOs if cfg!(target_arch = "aarch64") => Graphics::Shared,
            Os::Windows => Graphics::Ask,
            _ => Graphics::Unknown,
        };
        Some(Memory { ram, graphics })
    }

    /// The most a model may take of the graphics card's memory. 0 where there is none, or
    /// none that is known. (May run a program of the system's, once.)
    fn quick(&self) -> u64 {
        match self.graphics {
            Graphics::Unknown => 0,
            Graphics::Own(bytes) => bytes,
            // [macOS lets graphics use about two thirds of a small Mac's memory.]
            Graphics::Shared => self.ram / 3 * 2,
            Graphics::Ask => {
                static SAID: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
                SAID.get_or_init(ask_graphics).unwrap_or(0)
            }
        }
    }

    /// The most a model may take in all, the rest being what the system and the person's
    /// other apps need.
    fn most(&self, os: Os) -> u64 {
        match (os, self.graphics) {
            // (Android closes an app that takes more than its share.)
            (Os::Android, _) => self.ram / 5 * 3,
            (_, Graphics::Shared) => self.ram / 4 * 3,
            // What does not fit on the card is left to the processor.
            _ => self.ram / 4 * 3 + self.quick(),
        }
    }
}

/// The memory a model's file needs once it runs.
pub fn needed(file: u64) -> u64 {
    file + file / 10 + GB
}

/// Does a model with a file of this size run on this device, and how well? (`name` is the
/// file's, which says how much the model was made smaller: see [`liked`].)
pub fn verdict(file: u64, name: &str, platform: &Platform) -> Verdict {
    let Some(memory) = platform.memory else {
        // Not known: the smaller, the likelier it runs.
        let score = 40 - (file / GB).min(40) as i32;
        let note = "Crumpet Market could not see how much memory this device has.";
        return Verdict { level: Level::Compatible, note: Some(note.to_string()), score };
    };
    let needs = needed(file);
    if needs > memory.most(platform.os) {
        // (What the card has counts too, where it has its own.)
        let card = if memory.graphics == Graphics::Shared { 0 } else { memory.quick() };
        return Verdict::not_enough_memory(needs, memory.ram, card);
    }
    if needs <= memory.quick() {
        return Verdict { level: Level::Native, note: None, score: 200 + liked(file, name) };
    }
    let note = match platform.os {
        // (A small one is quick enough on any processor.)
        _ if file < SMALL => None,
        Os::Android => None,
        _ if memory.quick() > 0 => Some("The graphics here cannot hold all of it, so it answers slowly."),
        _ => Some("It runs on the processor here, so it answers slowly."),
    };
    let note = note.map(str::to_string);
    // (Slow as it is, a smaller one is the better choice.)
    let score = 100 + liked(file, name) - (file / GB).min(60) as i32;
    Verdict { level: Level::Compatible, note, score }
}

/// What a model's file takes of this device, for its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    /// The memory it needs once it runs, and all this device has, in whole gigabytes.
    pub needs: u64,
    pub has: u64,
    /// What its graphics card has besides, where it has memory of its own. 0 where not, or
    /// where it is not known.
    pub card: u64,
    /// All of it fits on the graphics card, where it answers quickly.
    pub quick: bool,
}

/// How a model of this size fits this device. `None` where it does not, or where the
/// device's memory is not known.
pub fn fit(file: u64, platform: &Platform) -> Option<Fit> {
    let memory = platform.memory?;
    let needs = needed(file);
    let card = if memory.graphics == Graphics::Shared { 0 } else { memory.quick() };
    (needs <= memory.most(platform.os)).then(|| Fit {
        needs: needs.div_ceil(GB),
        has: memory.ram.div_ceil(GB),
        card: card.div_ceil(GB),
        quick: needs <= memory.quick(),
    })
}

/// How well a model's file does for its size, 0 to 99. The same model is published many times
/// over, each made smaller by keeping fewer digits: "Q4_K_M" keeps about four bits of
/// each number, and is what most people who run models at home use. Below that the answers
/// get noticeably worse; above it the file grows much faster than the answers improve. A
/// small model loses more by it and is quick anyway, so there the fuller file is put first.
fn liked(file: u64, name: &str) -> i32 {
    let name = name.to_ascii_uppercase();
    // (The longer names first: "Q4_K_S" is no "Q4_K_M".)
    const ORDER: [(&str, i32); 16] = [
        ("Q4_K_M", 90),
        ("Q4_K_XL", 86),
        ("Q5_K_M", 84),
        ("Q4_K_L", 82),
        ("Q4_K_S", 80),
        ("Q5_K_S", 78),
        ("Q5_K_L", 77),
        ("Q6_K", 76),
        ("Q8_0", 74),
        ("IQ4", 70),
        ("Q4_0", 68),
        ("Q3_K", 50),
        ("IQ3", 45),
        ("Q2", 10),
        ("IQ2", 8),
        ("IQ1", 1),
    ];
    if name.contains("Q8_0") && file < SMALL {
        return 95;
    }
    ORDER.iter().find(|(part, _)| name.contains(part)).map_or(30, |(_, liked)| *liked)
}

/// The device's own memory, from Linux's own account of it.
fn meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

/// The largest memory of an AMD graphics card, which its driver writes under `/sys`.
/// [Intel's cards say nothing of theirs there: not known.]
fn amd(cards: &Path) -> Option<u64> {
    let found = std::fs::read_dir(cards).ok()?.flatten().filter_map(|card| {
        let text = std::fs::read_to_string(card.path().join("device/mem_info_vram_total")).ok()?;
        text.trim().parse::<u64>().ok()
    });
    found.max().filter(|bytes| *bytes > 0)
}

/// What a program of the system's prints, or nothing where it is not there. (Also where it
/// says that it failed: Windows' `reg` does over one key it may not read, after all the
/// others. What it printed is read for numbers, and words are none.)
fn said(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let out = crate::platform::no_window(&mut command).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The graphics card's memory where only a program knows it.
fn ask_graphics() -> Option<u64> {
    if cfg!(windows) {
        // The display drivers' own place in the registry.
        const DRIVERS: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"; // (not shown)
        return registry(&said("reg", &["query", DRIVERS, "/s", "/v", "HardwareInformation.qwMemorySize"])?);
        // (not shown)
    }
    let own = said("nvidia-smi", &["--query-gpu=memory.total", "--format=csv,noheader,nounits"]);
    let nvidia = own.as_deref().and_then(nvidia);
    nvidia.max(amd(Path::new("/sys/class/drm")))
}

/// The largest of what `nvidia-smi` prints: a line for each card, in mebibytes.
fn nvidia(text: &str) -> Option<u64> {
    text.lines().filter_map(|line| line.trim().parse::<u64>().ok()).max().map(|mib| mib * 1024 * 1024)
}

/// The largest of what Windows' `reg query` prints:
/// `    HardwareInformation.qwMemorySize    REG_QWORD    0x2c0000000`.
/// [Written from Microsoft's documentation of `reg` and the name drivers use; not run.]
fn registry(text: &str) -> Option<u64> {
    let values = text.lines().filter_map(|line| line.split("REG_QWORD").nth(1)); // (not shown)
    values.filter_map(|hex| u64::from_str_radix(hex.trim().trim_start_matches("0x"), 16).ok()).max()
}

#[cfg(windows)]
fn windows_ram() -> Option<u64> {
    /// Windows' `MEMORYSTATUSEX`.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        others: [u64; 6],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut status = Status { length: std::mem::size_of::<Status>() as u32, ..Status::default() };
    // SAFETY: the structure is Windows' own, says its own length as it asks, and lives
    // through the call.
    let answered = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    (answered && status.total > 0).then_some(status.total)
}

#[cfg(not(windows))]
fn windows_ram() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests;
