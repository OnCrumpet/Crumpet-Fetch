//! Can this computer run it? What a game's page on Steam asks of a computer, held line
//! by line against the computer it would run on (see [`crate::computer`]).
//!
//! Steam gives each system's requirements as a list in HTML, "Minimum" and "Recommended",
//! whose lines have fixed names and whose words are the makers' own. Memory, disk space
//! and the system can be compared as numbers. For processors and graphics cards nothing
//! is asked but their makers' own numbering (see `numbering`), and where that does not
//! settle it the answer is that it cannot be told, never a guess.
//!
//! [The names of the lines were read from eight games' pages on 2026-12-29; the tests
//! hold them.]

mod numbering;

use crate::computer::Computer;
use crate::platform::{Arch, Os};
use numbering::{card_does, cards, processor_does, processors, Card, Maker};

const GIB: f64 = 1_073_741_824.0;

/// What one of the two lists asks for. Empty or `None` where it does not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asked {
    /// The version of the system, in the makers' words: "Windows 10 64-bit".
    pub system: String,
    /// A 64-bit processor and system.
    pub bits64: bool,
    /// A Mac with Apple's own processor.
    pub apple: bool,
    /// In bytes.
    pub memory: Option<u64>,
    /// The graphics card's own memory, in bytes, where it is asked for by itself.
    pub graphics_memory: Option<u64>,
    /// That was said in one breath with several cards, and may be the size of one of them:
    /// "GTX 1060 6GB or RX 580 with 8GB VRAM".
    pub memory_of_one: bool,
    /// Room on the disk, in bytes.
    pub space: Option<u64>,
    /// A solid-state drive is required (in the minimum), or advised (in the recommended).
    pub ssd: bool,
    /// "12", "9.0".
    pub directx: String,
    pub processor: String,
    pub graphics: String,
}

/// What a game asks of a computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Needs {
    /// The system these are for. Windows' on Linux too, for a game that runs there
    /// through Proton: then only the hardware is compared.
    pub of: Os,
    pub minimum: Asked,
    /// `None` where the page has only one list.
    pub recommended: Option<Asked>,
}

/// One of the things that are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    System,
    Bits64,
    Processor,
    Memory,
    Graphics,
    GraphicsMemory,
    DirectX,
    Space,
    Ssd,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Part::System => "System version",
            Part::Bits64 => "64-bit system",
            Part::Processor => "Processor",
            Part::Memory => "Memory",
            Part::Graphics => "Graphics card",
            Part::GraphicsMemory => "Graphics memory",
            Part::DirectX => "DirectX",
            Part::Space => "Free disk space",
            Part::Ssd => "Solid-state drive (SSD)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    Enough,
    NotEnough,
    CannotTell,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Enough => "Enough",
            Verdict::NotEnough => "Not enough",
            Verdict::CannotTell => "Cannot tell",
        }
    }

    fn of(enough: bool) -> Verdict {
        if enough {
            Verdict::Enough
        } else {
            Verdict::NotEnough
        }
    }
}

/// One thing a game asks for, beside what is here.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub part: Part,
    /// "12 GB", "GeForce GTX 1060 6GB or Radeon RX 580 8GB". Empty where the page does not
    /// say though every game needs one.
    pub asked: String,
    /// "15.4 GB", "NVIDIA GeForce RTX 3060". Empty where it could not be read.
    pub here: String,
    pub verdict: Verdict,
    /// Whether the game cannot do without it. Not so the name of a Linux distribution:
    /// Steam brings what a Linux game needs of it.
    pub matters: bool,
}

/// The answer to "Can my computer run it?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overall {
    /// Everything the page recommends is here.
    RunsWell,
    /// Everything the page asks for at least is here.
    ShouldRun,
    /// These fall short of what it asks for at least.
    TooWeak(Vec<Part>),
    /// Only room on the disk is missing, which the person can make.
    NoRoom,
    /// Nothing is known to be missing, and these could not be compared.
    CannotTell(Vec<Part>),
}

impl Overall {
    pub fn label(&self) -> &'static str {
        match self {
            Overall::RunsWell => "Strong enough to run it well",
            Overall::ShouldRun => "Strong enough to run it",
            Overall::TooWeak(_) => "This computer is not enough for it",
            Overall::NoRoom => "Not enough free disk space for it",
            Overall::CannotTell(_) => "Cannot tell if this computer is strong enough",
        }
    }

    /// The parts it is about: what falls short, or what could not be compared.
    pub fn parts(&self) -> &[Part] {
        match self {
            Overall::TooWeak(parts) | Overall::CannotTell(parts) => parts,
            Overall::NoRoom => &[Part::Space],
            Overall::RunsWell | Overall::ShouldRun => &[],
        }
    }
}

/// An [`Answer`] in words, for a game's page.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// "Strong enough to run it well".
    pub title: String,
    /// Why, in a few words. Empty where the title says it all.
    pub note: String,
    /// Whether that speaks for the game or against it. What cannot be told does neither.
    pub verdict: Verdict,
    /// Every part compared, a line each, and what the answer goes by.
    pub lines: Vec<String>,
}

impl Answer {
    /// It in the person's language, into which `tr` puts a text.
    pub fn said(&self, tr: &dyn Fn(&str) -> String) -> Said {
        let parts = |parts: &[Part]| parts.iter().map(|part| tr(part.label())).collect::<Vec<_>>().join(", ");
        let (verdict, note) = match &self.overall {
            Overall::RunsWell => (Verdict::Enough, tr("Meets what its makers recommend")),
            Overall::ShouldRun => (Verdict::Enough, tr("Meets the least its makers ask for")),
            Overall::TooWeak(weak) => (Verdict::NotEnough, parts(weak)),
            Overall::NoRoom => (Verdict::NotEnough, tr("Make room first")),
            Overall::CannotTell(unknown) => (Verdict::CannotTell, parts(unknown)),
        };
        // Compared with what is recommended where there is that much to say, else with the
        // least it asks for: one list, not two of nearly the same.
        let compared = match self.overall {
            Overall::RunsWell | Overall::ShouldRun if !self.recommended.is_empty() => &self.recommended,
            _ => &self.minimum,
        };
        // (What its page leaves out is nothing to compare: the title names it.)
        let mut lines: Vec<String> = compared
            .iter()
            .filter(|line| !line.asked.is_empty())
            .map(|line| {
                let said = match (line.here.is_empty(), line.verdict) {
                    (true, _) => tr("{}: asks for {}"),
                    (false, Verdict::Enough) => tr("{}: asks for {}. Here: {}, enough"),
                    (false, Verdict::NotEnough) => tr("{}: asks for {}. Here: {}, not enough"),
                    (false, Verdict::CannotTell) => tr("{}: asks for {}. Here: {}"),
                };
                let words = [tr(line.part.label()), line.asked.clone(), tr(&line.here)];
                words.iter().fold(said, |said, word| said.replacen("{}", word, 1))
            })
            .collect();
        lines.push(tr("By what its page at Steam asks for. How fast it runs also depends on its settings."));
        Said { title: tr(self.overall.label()), note, verdict, lines }
    }
}

/// How a game's needs and a computer compare.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub overall: Overall,
    pub minimum: Vec<Line>,
    /// Empty where the page recommends nothing.
    pub recommended: Vec<Line>,
}

/// Steam's two lists for one system, as HTML. `None` where neither says anything.
pub fn read(of: Os, minimum: &str, recommended: &str) -> Option<Needs> {
    let (minimum, recommended) = (asked(minimum, false), asked(recommended, true));
    if minimum == Asked::default() && recommended == Asked::default() {
        return None;
    }
    Some(Needs { of, minimum, recommended: Some(recommended).filter(|asked| *asked != Asked::default()) })
}

/// The lines of a list, their tags left out: each item, and each part of one set apart by
/// a line break.
fn lines(html: &str) -> Vec<String> {
    let mut text = String::new();
    // (No more than a page has: what comes from outside may be huge.)
    let mut rest = html.get(..60_000).unwrap_or(if html.len() > 60_000 { "" } else { html });
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[start + 1..start + end].trim_start_matches('/').to_ascii_lowercase();
        let name: String = tag.chars().take_while(char::is_ascii_alphanumeric).collect();
        if matches!(name.as_str(), "li" | "br" | "ul" | "ol" | "p" | "div" | "h1" | "h2" | "h3") {
            text.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    text.lines()
        .map(|line| crate::source::flathub::strip_html(line).split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

fn asked(html: &str, recommended: bool) -> Asked {
    let mut asked = Asked::default();
    for line in lines(html) {
        let (label, value) = line.split_once(':').unwrap_or(("", &line));
        let label: String = label.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        let value = value.trim();
        let set = |field: &mut String| {
            if field.is_empty() {
                *field = value.to_string();
            }
        };
        match label.as_str() {
            "os" | "operatingsystem" | "supportedos" | "system" => {
                set(&mut asked.system);
                asked.bits64 |= says_64_bit(value);
            }
            "processor" | "cpu" | "cpuprocessor" => set(&mut asked.processor),
            "memory" | "ram" | "systemmemory" | "systemram" => {
                asked.memory = asked.memory.or_else(|| size(value, GIB).map(|(bytes, _)| bytes));
            }
            "graphics" | "videocard" | "graphicscard" | "video" | "gpu" => {
                set(&mut asked.graphics);
                if asked.graphics_memory.is_none() {
                    asked.graphics_memory = memory_in(value);
                    asked.memory_of_one = asked.graphics_memory.is_some() && cards(value).len() > 1;
                }
            }
            "vram" | "videomemory" | "graphicsmemory" | "videoram" => {
                asked.graphics_memory = asked.graphics_memory.or_else(|| size(value, GIB).map(|(bytes, _)| bytes));
            }
            "directx" | "directxversion" => {
                let number: String = value
                    .chars()
                    .skip_while(|c| !c.is_ascii_digit())
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                set_if(&mut asked.directx, number.trim_end_matches('.'));
            }
            "storage" | "harddrive" | "harddiskspace" | "harddisk" | "diskspace" | "hdspace" => {
                asked.space = asked.space.or_else(|| size(value, 1e9).map(|(bytes, _)| bytes));
                asked.ssd |= wants_ssd(value, recommended);
            }
            _ => {
                asked.ssd |= wants_ssd(&line, recommended);
                // Steam's own sentences: "Requires a 64-bit processor and operating system".
                let line = line.to_lowercase();
                asked.bits64 |= line.starts_with("requires a 64-bit processor"); // (not shown)
                asked.apple |= line.starts_with("requires an apple processor"); // (not shown)
            }
        }
    }
    asked
}

fn set_if(field: &mut String, value: &str) {
    if field.is_empty() {
        *field = value.to_string();
    }
}

fn says_64_bit(text: &str) -> bool {
    let text = text.to_lowercase();
    // ("32/64-bit" and "32-bit or 64-bit" ask for neither.)
    let bits = ["64-bit", "64 bit", "64bit", "x64"].iter().any(|said| text.contains(said));
    bits && !text.contains("32") && !text.contains("x86")
}

/// Does a sentence here ask for a solid-state drive? "SSD recommended" in the minimum
/// asks for none.
fn wants_ssd(text: &str, recommended: bool) -> bool {
    text.to_lowercase().split(['.', ';']).any(|said| {
        let named = said.contains("solid state") // (not shown)
            || said.contains("solid-state")
            || said.split(|c: char| !c.is_alphanumeric()).any(|word| word == "ssd");
        let either = said.contains("hdd") || said.contains("hard drive") || said.contains("not required"); // (not shown)
        let advised =
            ["recommend", "prefer", "advised", "suggest", "optional", "better"].iter().any(|w| said.contains(w));
        named && !either && (recommended || !advised)
    })
}

/// The first size in a text, in bytes, and where in it the text goes on after it. `gb` is
/// what a GB is: memory is counted in 1024s, disks in 1000s.
fn size(text: &str, gb: f64) -> Option<(u64, usize)> {
    let small = text.to_ascii_lowercase();
    let step = if gb == GIB { 1024.0 } else { 1000.0 };
    let mut from = 0;
    while let Some(start) = small[from..].find(|c: char| c.is_ascii_digit()).map(|at| from + at) {
        let digits = small[start..].find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','));
        let end = digits.map_or(small.len(), |n| start + n);
        let after = small[end..].trim_start();
        let unit =
            [("tb", gb * step), ("gb", gb), ("mb", gb / step), ("gib", gb), ("mib", gb / step)].into_iter().find(
                |(unit, _)| after.strip_prefix(unit).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphabetic())),
            );
        if let Some((unit, worth)) = unit {
            let said = small[start..end].trim_end_matches(['.', ',']);
            // "1,024 MB" is a thousand and more, "2,5 GB" two and a half.
            let thousands = said.split_once(',').is_some_and(|(_, rest)| rest.len() == 3 && !rest.contains(['.', ',']));
            let number = if thousands { said.replace(',', "") } else { said.replace(',', ".") };
            let bytes = number.parse::<f64>().ok()? * worth;
            let on = small.len() - after.len() + unit.len();
            return (1.0..1e18).contains(&bytes).then_some((bytes as u64, on));
        }
        from = end;
    }
    None
}

/// The memory a graphics line asks for by itself: "256 mb video memory", "(4GB+ of VRAM)",
/// "must be 128 MB or more". Not the size that is part of a card's name ("GTX 1060 6GB"),
/// and none where it names several sizes, one for each card.
fn memory_in(text: &str) -> Option<u64> {
    let mut found: Vec<u64> = Vec::new();
    let mut rest = text;
    while let Some((bytes, on)) = size(rest, GIB) {
        let before = rest.get(..on).unwrap_or("").to_lowercase();
        // (In small letters after the cut, which could change how long they are.)
        rest = rest.get(on..).unwrap_or("");
        let after = rest.to_lowercase();
        let after = after.trim_start_matches(['+', ' ']);
        let by_itself = ["vram", "of vram", "video", "of video", "graphics memory", "dedicated", "of dedicated"] // (not shown)
            .iter()
            .any(|said| after.starts_with(said));
        let in_words = ["must be", "must have"].iter().any(|said| before.contains(said)); // (not shown)
        if by_itself || in_words {
            found.push(bytes);
        }
    }
    found.dedup();
    match found[..] {
        [only] => Some(only),
        _ => None,
    }
}

/// "16 GB", "7.6 GB", "512 MB", as memory is sold.
fn in_words(bytes: u64, gb: f64) -> String {
    let (step, worth) = (if gb == GIB { 1024.0 } else { 1000.0 }, bytes as f64);
    let (number, unit) = match worth {
        _ if worth >= gb * step => (worth / gb / step, "TB"),
        _ if worth >= gb * 0.99 => (worth / gb, "GB"),
        _ => (worth / gb * step, "MB"),
    };
    let text = if unit == "MB" { format!("{number:.0}") } else { format!("{number:.1}") };
    format!("{} {unit}", text.strip_suffix(".0").unwrap_or(&text))
}

impl Needs {
    /// The same for a game that is installed already: it has its room on the disk.
    pub fn once_installed(mut self) -> Needs {
        self.minimum.space = None;
        if let Some(recommended) = &mut self.recommended {
            recommended.space = None;
        }
        self
    }

    /// Hold what is asked against a computer.
    pub fn on(&self, computer: &Computer) -> Answer {
        let minimum = self.compare(&self.minimum, computer);
        let recommended = self.recommended.as_ref().map(|asked| self.compare(asked, computer)).unwrap_or_default();
        let overall = overall(&minimum, &recommended);
        Answer { overall, minimum, recommended }
    }

    fn compare(&self, asked: &Asked, here: &Computer) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut line = |part, asked: String, here: String, verdict, matters| {
            lines.push(Line { part, asked, here, verdict, matters });
        };
        // (Windows' on Linux: Proton stands in for the system, and for DirectX.)
        let own = self.of == here.os;
        if own && !asked.system.is_empty() {
            line(Part::System, asked.system.clone(), here.system(), system(asked, here), here.os != Os::Linux);
        }
        if asked.bits64 {
            let bits = matches!(here.arch, Arch::X86_64 | Arch::Aarch64 | Arch::Riscv64);
            line(Part::Bits64, "64-bit".into(), here.arch.label().into(), Verdict::of(bits), true);
        }
        line(Part::Processor, asked.processor.clone(), here.processor.clone(), processor(asked, here), true);
        let verdict = match (asked.memory, here.memory) {
            (Some(asked), Some(has)) => {
                // What is set aside for a processor's own graphics is not missing: a handheld
                // with 16 GB may say that it has 12.
                let kept: u64 = if discrete(here).is_empty() {
                    let built_in = here.graphics.iter().filter(|one| !workstation(&one.name));
                    built_in.filter_map(|one| one.memory).fold(0, u64::saturating_add)
                } else {
                    0
                };
                match memory(asked, has) {
                    Verdict::NotEnough if memory(asked, has.saturating_add(kept)) != Verdict::NotEnough => {
                        Verdict::CannotTell
                    }
                    verdict => verdict,
                }
            }
            _ => Verdict::CannotTell,
        };
        let sized = |bytes: Option<u64>, gb| bytes.map(|bytes| in_words(bytes, gb)).unwrap_or_default();
        line(Part::Memory, sized(asked.memory, GIB), sized(here.memory, GIB), verdict, true);
        // A Mac's graphics are part of its processor, and pages may leave them out.
        let in_processor = asked.graphics.is_empty() && !processors_of(&asked.processor, Maker::Apple).is_empty();
        if !in_processor {
            let (verdict, name) = graphics(asked, here);
            line(Part::Graphics, asked.graphics.clone(), name, verdict, true);
        }
        if let Some(wanted) = asked.graphics_memory {
            // Only of a card known to have its own: a processor's graphics are given part
            // of the computer's, as much as they need.
            let has = discrete(here).into_iter().filter_map(|(at, _)| here.graphics[at].memory).max();
            let verdict = has.map_or(Verdict::CannotTell, |has| Verdict::of(has as f64 >= wanted as f64 * 0.9));
            let of_another = asked.memory_of_one && verdict == Verdict::NotEnough;
            let verdict = if of_another { Verdict::CannotTell } else { verdict };
            line(Part::GraphicsMemory, in_words(wanted, GIB), sized(has, GIB), verdict, true);
        }
        if own && here.os == Os::Windows && !asked.directx.is_empty() {
            // What Windows itself brings. Whether the graphics card keeps up is the card's line.
            let has = here.windows_build.map(|build| if build >= 10240 { 12.0 } else { 11.0 });
            let verdict = match (asked.directx.parse::<f64>(), has) {
                (Ok(wanted), Some(has)) => Verdict::of(wanted < has + 1.0),
                _ => Verdict::CannotTell,
            };
            let has = has.map(|has| format!("{has:.0}")).unwrap_or_default();
            line(Part::DirectX, asked.directx.clone(), has, verdict, true);
        }
        if let Some(wanted) = asked.space {
            let verdict = here.free.map_or(Verdict::CannotTell, |free| Verdict::of(free >= wanted));
            line(Part::Space, in_words(wanted, 1e9), sized(here.free, 1e9), verdict, true);
        }
        if asked.ssd {
            let has = here.ssd.map(|ssd| if ssd { "SSD" } else { "Hard disk" }).unwrap_or_default();
            line(Part::Ssd, "SSD".into(), has.into(), here.ssd.map_or(Verdict::CannotTell, Verdict::of), true);
        }
        lines
    }
}

/// What the lines come to. It says that a game runs only where nothing that matters is
/// unknown.
fn overall(minimum: &[Line], recommended: &[Line]) -> Overall {
    let missing: Vec<Part> = minimum
        .iter()
        .filter(|line| line.verdict == Verdict::NotEnough && line.matters)
        .map(|line| line.part)
        .collect();
    let hardware: Vec<Part> = missing.iter().copied().filter(|part| *part != Part::Space).collect();
    if !hardware.is_empty() {
        return Overall::TooWeak(hardware);
    }
    if !missing.is_empty() {
        return Overall::NoRoom;
    }
    // What does as much as is recommended does the minimum, whatever could be told of that.
    let well = |part: Part| recommended.iter().any(|line| line.part == part && line.verdict == Verdict::Enough);
    let unknown: Vec<Part> = minimum
        .iter()
        .filter(|line| line.matters && line.verdict == Verdict::CannotTell && !well(line.part))
        .map(|line| line.part)
        .collect();
    if !unknown.is_empty() {
        return Overall::CannotTell(unknown);
    }
    let all = recommended.iter().filter(|line| line.matters).all(|line| line.verdict == Verdict::Enough);
    if all && !recommended.is_empty() {
        Overall::RunsWell
    } else {
        Overall::ShouldRun
    }
}

/// Memory as it is sold against memory as it is reported: the system and the graphics
/// keep a part, so an 8 GB computer has about 7.6 to give. Between what that explains and
/// what is plainly the next size down, it cannot be told.
fn memory(asked: u64, here: u64) -> Verdict {
    match here as f64 / asked as f64 {
        part if part >= 0.9 => Verdict::Enough,
        part if part >= 0.82 => Verdict::CannotTell,
        _ => Verdict::NotEnough,
    }
}

/// The system itself, by its version. A newer Windows runs what an older one did; a
/// newer macOS does not always.
fn system(asked: &Asked, here: &Computer) -> Verdict {
    let text = asked.system.to_lowercase();
    let told = match here.os {
        Os::Windows => windows(&text, here.windows_build),
        Os::MacOs => {
            // "macOS 14.7.1 or newer", "OSX 10.9.5 - 10.11.6": the oldest comes first.
            let number: String = text
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            match (crate::platform::macos_version(&number), here.macos) {
                // From 10.15 on, macOS runs no 32-bit programs, which what was made for an
                // older one may well be.
                (Some(asked_for), Some(has)) if asked_for < (10, 15) && has >= (10, 15) && !asked.bits64 => None,
                (Some(asked), Some(has)) => Some(has >= asked),
                _ => None,
            }
        }
        // (A distribution's name says little: Steam brings what its games need of one.)
        _ => None,
    };
    told.map_or(Verdict::CannotTell, Verdict::of)
}

/// Whether this build of Windows is at least the oldest one a text names. `None` where it
/// names none, or a release of the very one that is here ("Windows 10 1909 or newer").
fn windows(text: &str, build: Option<u32>) -> Option<bool> {
    let build = build?;
    let words: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '.')).filter(|w| !w.is_empty()).collect();
    let mut oldest: Option<u32> = None;
    let mut finer = false;
    for (n, word) in words.iter().enumerate() {
        let of = match word.trim_start_matches("windows").trim_start_matches("win") {
            "xp" => 2600,
            "vista" => 6000,
            "7" => 7600,
            "8" => 9200,
            "8.1" => 9600,
            "10" => 10240,
            "11" => 22000,
            // "20H2", "1909", "19041", "10.0.19041".
            other => {
                let release = other.len() == 4 && other.get(2..3) == Some("h");
                finer |= release || other.starts_with("10.0.") || matches!(other.parse(), Ok(1500_u32..=40000));
                continue;
            }
        };
        // ("DirectX 11" or "Service Pack 1" on the same line is no Windows.)
        if n > 0 && matches!(words[n - 1], "directx" | "pack" | "sp" | "version" | "build") {
            continue;
        }
        oldest = Some(oldest.map_or(of, |before| before.min(of)));
    }
    let oldest = oldest?;
    let same = (oldest >= 22000) == (build >= 22000) && (oldest >= 10240) == (build >= 10240);
    match build >= oldest {
        true if finer && same => None,
        enough => Some(enough),
    }
}

fn processors_of(text: &str, maker: Maker) -> Vec<numbering::Processor> {
    processors(text).into_iter().filter(|one| one.maker == maker).collect()
}

/// The verdict where every one of several comparisons comes out the same, and there is one.
fn agreed(mut verdicts: impl Iterator<Item = Option<bool>>) -> Verdict {
    match verdicts.next().flatten() {
        Some(first) if verdicts.all(|verdict| verdict == Some(first)) => Verdict::of(first),
        _ => Verdict::CannotTell,
    }
}

fn processor(asked: &Asked, here: &Computer) -> Verdict {
    if asked.apple && here.os == Os::MacOs && here.arch != Arch::Aarch64 {
        return Verdict::NotEnough;
    }
    let named = processors(&asked.processor);
    if let Some(own) = processors(&here.processor).first() {
        let alike = named.iter().filter(|one| one.maker == own.maker);
        let verdict = agreed(alike.map(|one| processor_does(own, one)));
        if verdict != Verdict::CannotTell {
            return verdict;
        }
    }
    if !named.is_empty() {
        return Verdict::CannotTell;
    }
    speed(&asked.processor, here)
}

/// A processor asked for by its speed alone: "Dual core from Intel or AMD at 2.8 GHz".
/// Not where it names one that is not known here ("Snapdragon X Elite", "Core i5 at 3 GHz").
fn speed(text: &str, here: &Computer) -> Verdict {
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        // ("Intel(R) Core(TM) 2 Duo")
        .filter(|w| !matches!(*w, "" | "r" | "tm"))
        .collect();
    const NAMES: [&str; 14] = [
        "i3",
        "i5",
        "i7",
        "i9",
        "ryzen",
        "xeon",
        "threadripper",
        "snapdragon",
        "apple",
        "ultra",
        "gen",
        "generation",
        "epyc",
        "fx",
    ]; // (not shown)
    if words.iter().any(|word| NAMES.contains(word)) {
        return Verdict::CannotTell;
    }
    let mut mhz: Option<u32> = None;
    let mut cores: u32 = 1;
    for (n, word) in words.iter().enumerate() {
        let next = words.get(n + 1).copied().unwrap_or("");
        let number = word.strip_suffix("ghz").or((next == "ghz").then_some(*word)); // (not shown)
        if let Some(ghz) = number.and_then(|number| number.parse::<f64>().ok()).filter(|ghz| (0.1..10.0).contains(ghz))
        {
            mhz = mhz.max(Some((ghz * 1000.0) as u32));
        }
        // (In "Intel Core 2 Duo" it is a name.)
        let after = |at: usize| words.get(n + at).copied().unwrap_or("");
        let model = |word: &str| matches!(word, "duo" | "solo" | "quad" | "extreme");
        let named = next == "core2" || next == "core" && (model(after(2)) || after(2) == "2" && model(after(3)));
        if next.starts_with("core") && !named {
            let many = match *word {
                "single" | "one" => 1,
                "dual" | "two" => 2,
                "quad" | "four" => 4,
                "hexa" | "six" => 6,
                "octa" | "eight" => 8,
                number => match number.parse() {
                    Ok(many) => many,
                    // ("4 physical cores": how many is not known, and never taken for one.)
                    Err(_) => return Verdict::CannotTell,
                },
            };
            cores = cores.max(many);
        } else if named {
            // (Core 2 Quad, Core 2 Duo, Core 2 Extreme.)
            let of = [after(2), after(3)].into_iter().find(|word| model(word)); // (not shown)
            cores = cores.max(match of {
                Some("quad" | "extreme") => 4,
                Some("solo") => 1,
                _ => 2,
            });
        }
    }
    let Some(asked) = mhz else { return Verdict::CannotTell };
    let enough_cores = match (here.cores, here.threads) {
        _ if cores == 1 => true,
        (Some(has), _) => has >= cores,
        (None, Some(threads)) => threads >= cores * 2,
        _ => false,
    };
    // (Slower by the clock may still be the faster one: twenty years lie between them.)
    match here.mhz {
        Some(has) if enough_cores && has + 50 >= asked => Verdict::Enough,
        _ => Verdict::CannotTell,
    }
}

/// The graphics cards here that are known by their number, by their place among
/// `graphics`, each with what its name can mean (Linux knows some only as "RX 6800/6900
/// XT"). A laptop's is taken for one also where its name keeps quiet about it.
fn discrete(here: &Computer) -> Vec<(usize, Vec<Card>)> {
    let read = here.graphics.iter().enumerate().map(|(at, one)| {
        let mut named = cards(&one.name);
        // "RX 6600/6600 XT/6600M": in a desktop it is not the laptop's.
        if here.portable == Some(false) && named.iter().any(|card| !card.laptop) {
            named.retain(|card| !card.laptop);
        }
        for card in &mut named {
            card.laptop |= here.portable != Some(false) && card.maker != Maker::Apple;
        }
        (at, named)
    });
    read.filter(|(_, named)| !named.is_empty()).collect()
}

/// A card with its own memory that is not known by its number here: a workstation's.
fn workstation(name: &str) -> bool {
    let name = name.to_lowercase();
    let marks = ["nvidia", "quadro", "tesla", "firepro", "radeon pro"]; // (not shown)
    marks.iter().any(|said| name.contains(said))
}

/// The graphics cards, and the name of the one that the answer is about.
fn graphics(asked: &Asked, here: &Computer) -> (Verdict, String) {
    let own = discrete(here);
    let all = || here.graphics.iter().map(|one| one.name.as_str()).collect::<Vec<_>>().join(", ");
    let wanted = cards(&asked.graphics);
    let mut verdicts: Vec<(Verdict, usize)> = Vec::new();
    for (at, named) in &own {
        let verdict = if wanted.is_empty() {
            let all = named.iter().all(Card::does_directx_11);
            if all {
                Verdict::Enough
            } else {
                Verdict::CannotTell
            }
        } else {
            let pairs = named.iter().flat_map(|here| wanted.iter().map(move |asked| (here, asked)));
            agreed(pairs.filter(|(here, asked)| here.maker == asked.maker).map(|(one, asked)| {
                let does = card_does(one, asked);
                // The same card is sold with more memory and less, which its name does not say.
                match (does, asked.memory, here.graphics[*at].memory.or(one.memory)) {
                    (Some(true), Some(wanted), Some(has)) if (has as f64) < wanted as f64 * 0.9 => {
                        (card_does(asked, one) == Some(true)).then_some(false)
                    }
                    (Some(true), Some(_), None) => None,
                    _ => does,
                }
            }))
        };
        verdicts.push((verdict, *at));
    }
    // No card is named, only what one can do.
    if wanted.is_empty() && !any_card_does(&asked.graphics, asked.graphics_memory.is_some()) {
        return (Verdict::CannotTell, all());
    }
    let best = [Verdict::Enough, Verdict::CannotTell, Verdict::NotEnough]
        .into_iter()
        .find_map(|verdict| verdicts.iter().find(|(one, _)| *one == verdict));
    match best {
        Some((verdict, at)) => (*verdict, here.graphics[*at].name.clone()),
        None => (Verdict::CannotTell, all()),
    }
}

/// Is what a line asks of a graphics card no more than every card known here by its number
/// since about 2010 does: "256 mb video memory, shader model 3.0+"? Its memory
/// is a line of its own.
fn any_card_does(text: &str, memory: bool) -> bool {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '.')).filter(|w| !w.is_empty()).collect();
    // Every word has to be known: one that is not may name a card or ask for more.
    const PLAIN: [&str; 30] = [
        "video",
        "memory",
        "vram",
        "ram",
        "of",
        "or",
        "and",
        "more",
        "higher",
        "greater",
        "with",
        "capable",
        "support",
        "compatible",
        "card",
        "graphics",
        "at",
        "least",
        "a",
        "the",
        "arb",
        "extensions",
        "acceptable",
        "shader",
        "model",
        "opengl",
        "directx",
        "pixel",
        "mb",
        "gb",
    ]; // (not shown)
    let mut after = "";
    let mut asks = memory;
    for word in words {
        let digits = word.trim_end_matches(|c: char| c.is_alphabetic());
        let known = match digits.parse::<f64>() {
            Ok(_) if word.ends_with("mb") || word.ends_with("gb") => true,
            Ok(number) if after == "model" || after == "shader" => {
                asks = true;
                number <= 5.0
            }
            Ok(number) if after == "opengl" => {
                asks = true;
                number <= 4.0
            }
            Ok(number) if after == "directx" => {
                asks = true;
                number < 12.0
            }
            // The size of its memory, and an older OpenGL in brackets.
            Ok(_) => true,
            Err(_) => PLAIN.contains(&word),
        };
        if !known {
            return false;
        }
        after = word;
    }
    asks
}

#[cfg(test)]
mod tests;
