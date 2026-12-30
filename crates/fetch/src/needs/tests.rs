use super::*;
use crate::computer::Graphics;
use crate::platform::Platform;

/// Eight games' requirements, word for word as Steam's appdetails gave them on
/// 2026-12-29.
const SAMPLES: &str = include_str!("../../tests/fixtures/steam_requirements.json");

fn needs(app: &str, of: Os) -> Option<Needs> {
    let all: serde_json::Value = serde_json::from_str(SAMPLES).unwrap();
    let list = match of {
        Os::MacOs => "mac_requirements",
        Os::Linux => "linux_requirements",
        _ => "pc_requirements",
    };
    let part = |which: &str| all[app][list][which].as_str().unwrap_or("").to_string();
    read(of, &part("minimum"), &part("recommended"))
}

const CYBERPUNK: &str = "1091500";
const BALDUR: &str = "1086940";
const TERRARIA: &str = "105600";
const STARDEW: &str = "413150";
const PORTAL: &str = "620";
const DOTA: &str = "570";
const RED_DEAD: &str = "1174180";

fn gib(number: f64) -> u64 {
    (number * GIB) as u64
}

/// A Windows 11 desktop with an RTX 3070.
fn desktop() -> Computer {
    Computer {
        windows_build: Some(22631),
        memory: Some(gib(15.9)),
        free: Some(400_000_000_000),
        ssd: Some(true),
        processor: "13th Gen Intel(R) Core(TM) i7-13700K".into(),
        cores: Some(16),
        threads: Some(24),
        mhz: Some(3400),
        graphics: vec![Graphics { name: "NVIDIA GeForce RTX 3070".into(), memory: Some(gib(8.0)) }],
        portable: Some(false),
        ..Computer::unknown(&Platform::preset("windows-x64").unwrap())
    }
}

fn verdict(lines: &[Line], part: Part) -> Verdict {
    lines.iter().find(|line| line.part == part).unwrap_or_else(|| panic!("no line for {part:?}")).verdict
}

#[test]
fn steams_lists_are_read_as_they_are_written() {
    let game = needs(CYBERPUNK, Os::Windows).unwrap();
    let least = Asked {
        system: "64-bit Windows 10".into(),
        bits64: true,
        apple: false,
        memory: Some(gib(12.0)),
        graphics_memory: None,
        memory_of_one: false,
        space: Some(70_000_000_000),
        ssd: true,
        directx: "12".into(),
        processor: "Core i7-6700 or Ryzen 5 1600".into(),
        graphics: "GeForce GTX 1060 6GB or Radeon RX 580 8GB or Arc A380".into(),
    };
    assert_eq!(game.minimum, least);
    assert_eq!(game.recommended.unwrap().memory, Some(gib(16.0)));

    // The label and what it says in one bold text, tabs, and "Hard Disk Space".
    let game = needs(TERRARIA, Os::Windows).unwrap();
    let least = &game.minimum;
    assert_eq!((least.system.as_str(), least.processor.as_str()), ("Windows Xp, Vista, 7, 8/8.1, 10", "2.0 Ghz"));
    assert_eq!((least.memory, least.space), (Some(gib(2.5)), Some(200_000_000)));
    assert_eq!((least.graphics_memory, least.directx.as_str()), (Some(128 << 20), "9.0"));
    assert!(!least.bits64 && !least.ssd);

    let baldur = needs(BALDUR, Os::Windows).unwrap();
    assert_eq!(baldur.minimum.graphics_memory, Some(gib(4.0)), "(4GB+ of VRAM)");
    assert_eq!(needs(STARDEW, Os::Windows).unwrap().minimum.graphics_memory, Some(256 << 20));
    assert_eq!(needs(PORTAL, Os::Windows).unwrap().minimum.graphics_memory, Some(128 << 20), "must be 128 MB or more");
    assert_eq!(needs(RED_DEAD, Os::Windows).unwrap().minimum.graphics_memory, None, "each card's own");
    assert!(needs(CYBERPUNK, Os::MacOs).unwrap().minimum.apple);
    assert_eq!(needs(STARDEW, Os::Windows).unwrap().recommended, None);
    // Steam's lists for a system the game is not for hold a heading and nothing else.
    assert_eq!(needs(CYBERPUNK, Os::Linux), None);
    assert_eq!(read(Os::Windows, "", ""), None);
}

#[test]
fn odd_requirements_are_read_without_a_fall() {
    for odd in [
        "<",
        "<li>",
        "Memory:",
        "<li>Memory: 9999999999999999999999999 TB",
        "<li>Storage: , GB",
        "é<é:é>",
        "<li>Graphics: 4GB+ µ of VRAM İ 6 GB VRAM",
    ] {
        read(Os::Windows, odd, odd);
    }
    read(Os::Windows, &"é".repeat(70_000), &"<li>Memory: 8 GB".repeat(9_000));
    let one = |line: &str| read(Os::Windows, &format!("<ul><li>{line}</li></ul>"), "").unwrap().minimum;
    assert_eq!(one("Memory: 1,024 MB RAM").memory, Some(gib(1.0)));
    assert_eq!(one("Memory: 2,5 GB RAM").memory, Some(gib(2.5)));
    assert_eq!(read(Os::Windows, "<li>Additional Notes: SSD recommended</li>", ""), None, "advised is not required");
    assert!(read(Os::Windows, "", "<li>Additional Notes: SSD recommended</li>").unwrap().recommended.unwrap().ssd);
    assert!(!one("Storage: 50 GB available space, HDD or SSD").ssd);
    // An old page: one item with a line for each.
    let old = read(Os::Windows, "<strong>Minimum:</strong> <br>OS: Windows XP<br>Memory: 512 MB<br>", "").unwrap();
    assert_eq!((old.minimum.system.as_str(), old.minimum.memory), ("Windows XP", Some(512 << 20)));
}

#[test]
fn a_computer_with_everything_recommended_runs_it_well() {
    let answer = needs(CYBERPUNK, Os::Windows).unwrap().on(&desktop());
    assert_eq!(answer.overall, Overall::RunsWell, "{answer:#?}");
    let memory = answer.minimum.iter().find(|line| line.part == Part::Memory).unwrap();
    assert_eq!((memory.asked.as_str(), memory.here.as_str()), ("12 GB", "15.9 GB"));
    // Only what is asked for at least: 12 GB, and a card below the recommended one.
    let mut less = desktop();
    less.memory = Some(gib(11.7));
    less.graphics = vec![Graphics { name: "NVIDIA GeForce GTX 1660".into(), memory: Some(gib(6.0)) }];
    assert_eq!(needs(CYBERPUNK, Os::Windows).unwrap().on(&less).overall, Overall::ShouldRun);
}

#[test]
fn what_falls_short_is_named() {
    let game = needs(CYBERPUNK, Os::Windows).unwrap();
    let mut old = desktop();
    old.processor = "Intel(R) Core(TM) i5-2500K CPU @ 3.30GHz".into();
    old.memory = Some(gib(7.6));
    old.graphics = vec![Graphics { name: "NVIDIA GeForce GTX 960".into(), memory: Some(gib(2.0)) }];
    old.ssd = Some(false);
    let short = vec![Part::Processor, Part::Memory, Part::Graphics, Part::Ssd];
    assert_eq!(game.on(&old).overall, Overall::TooWeak(short));
    // The same card with half the memory of the one that is asked for.
    let mut half = desktop();
    half.graphics = vec![Graphics { name: "NVIDIA GeForce GTX 1060 3GB".into(), memory: Some(gib(3.0)) }];
    assert_eq!(game.on(&half).overall, Overall::TooWeak(vec![Part::Graphics]));
    // A full disk is no weakness, and no matter once the game is there.
    let mut full = desktop();
    full.free = Some(20_000_000_000);
    assert_eq!(game.on(&full).overall, Overall::NoRoom);
    assert_eq!(game.once_installed().on(&full).overall, Overall::RunsWell);
}

/// Whatever single thing is not known, it is not said to run, and that thing is named.
#[test]
fn it_never_runs_where_something_that_matters_is_unknown() {
    let game = needs(CYBERPUNK, Os::Windows).unwrap();
    type Forget = fn(&mut Computer);
    let forgotten: [(Part, Forget); 6] = [
        (Part::Processor, |c| c.processor.clear()),
        (Part::Memory, |c| c.memory = None),
        (Part::Graphics, |c| c.graphics.clear()),
        (Part::Space, |c| c.free = None),
        (Part::Ssd, |c| c.ssd = None),
        (Part::Graphics, |c| c.graphics[0].name = "AMD Radeon(TM) Graphics".into()),
    ];
    for (part, forget) in forgotten {
        let mut computer = desktop();
        forget(&mut computer);
        assert_eq!(game.on(&computer).overall, Overall::CannotTell(vec![part]), "{part:?}");
    }
    let mut computer = desktop();
    computer.windows_build = None;
    assert_eq!(game.on(&computer).overall, Overall::CannotTell(vec![Part::System, Part::DirectX]));
    let platform = Platform::preset("windows-x64").unwrap();
    for app in [CYBERPUNK, BALDUR, TERRARIA, STARDEW, PORTAL, DOTA, RED_DEAD, "1245620"] {
        let overall = needs(app, Os::Windows).unwrap().on(&Computer::unknown(&platform)).overall;
        assert!(matches!(overall, Overall::CannotTell(_)), "{app}: {overall:?}");
    }
    // A page that leaves out what every game needs does not say that it runs either.
    let silent = read(Os::Windows, "<li>OS: Windows 10</li><li>Memory: 4 GB RAM</li>", "").unwrap();
    assert_eq!(silent.on(&desktop()).overall, Overall::CannotTell(vec![Part::Processor, Part::Graphics]));
}

#[test]
fn memory_allows_for_what_the_system_keeps() {
    let game = needs(BALDUR, Os::Windows).unwrap();
    let with = |has: f64| {
        let mut computer = desktop();
        computer.memory = Some(gib(has));
        verdict(&game.on(&computer).minimum, Part::Memory)
    };
    assert_eq!(with(7.6), Verdict::Enough, "an 8 GB computer");
    assert_eq!(with(6.8), Verdict::CannotTell, "8 GB with much given to the graphics, or less");
    assert_eq!(with(5.8), Verdict::NotEnough, "a 6 GB one");
}

#[test]
fn a_windows_game_on_linux_is_held_against_the_hardware_alone() {
    let mut linux = desktop();
    (linux.os, linux.windows_build) = (Os::Linux, None);
    linux.graphics =
        vec![Graphics { name: "AMD Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]".into(), memory: Some(gib(16.0)) }];
    let answer = needs(CYBERPUNK, Os::Windows).unwrap().on(&linux);
    assert_eq!(answer.overall, Overall::RunsWell, "{answer:#?}");
    assert!(answer.minimum.iter().all(|line| !matches!(line.part, Part::System | Part::DirectX)));
    // A game's own Linux version names a distribution, which decides nothing.
    let answer = needs(STARDEW, Os::Linux).unwrap().on(&linux);
    assert_eq!(verdict(&answer.minimum, Part::System), Verdict::CannotTell);
    assert_eq!(answer.overall, Overall::ShouldRun, "{answer:#?}");
}

#[test]
fn a_laptops_card_is_one_whether_or_not_its_name_says_so() {
    let game = needs(CYBERPUNK, Os::Windows).unwrap();
    let mut laptop = desktop();
    laptop.graphics = vec![Graphics { name: "NVIDIA GeForce GTX 1060 6GB".into(), memory: Some(gib(6.0)) }];
    assert_eq!(verdict(&game.on(&laptop).minimum, Part::Graphics), Verdict::Enough);
    for portable in [Some(true), None] {
        laptop.portable = portable;
        assert_eq!(verdict(&game.on(&laptop).minimum, Part::Graphics), Verdict::CannotTell);
    }
    // Linux may know a desktop's only together with a laptop's.
    let mut desk = desktop();
    desk.graphics = vec![Graphics { name: "AMD Navi 22 [Radeon RX 6700/6700M]".into(), memory: Some(gib(10.0)) }];
    let rx_5700 = read(Os::Windows, "<li>Graphics: RX 5700</li>", "").unwrap();
    assert_eq!(verdict(&rx_5700.on(&desk).minimum, Part::Graphics), Verdict::Enough);
    desk.portable = Some(true);
    assert_eq!(verdict(&rx_5700.on(&desk).minimum, Part::Graphics), Verdict::CannotTell);
    // Beside the processor's own graphics, the card is what games use.
    laptop.graphics = vec![
        Graphics { name: "Intel(R) UHD Graphics 630".into(), memory: Some(128 << 20) },
        Graphics { name: "NVIDIA GeForce RTX 3060 Laptop GPU".into(), memory: Some(gib(6.0)) },
    ];
    let answer = game.on(&laptop);
    let line = answer.minimum.iter().find(|line| line.part == Part::Graphics).unwrap();
    assert_eq!((line.verdict, line.here.as_str()), (Verdict::Enough, "NVIDIA GeForce RTX 3060 Laptop GPU"));
}

#[test]
fn old_games_that_name_only_a_speed_and_a_size_are_told_too() {
    let mut computer = desktop();
    for app in [TERRARIA, STARDEW, PORTAL, DOTA] {
        let answer = needs(app, Os::Windows).unwrap().on(&computer);
        assert!(matches!(answer.overall, Overall::RunsWell | Overall::ShouldRun), "{app}: {answer:#?}");
    }
    // A slow clock is not called too slow: the numbers do not compare across the years.
    computer.mhz = Some(1600);
    let answer = needs(DOTA, Os::Windows).unwrap().on(&computer);
    assert_eq!(verdict(&answer.minimum, Part::Processor), Verdict::CannotTell);
    // A name that is not known here is not passed over for the speed beside it.
    let game = read(Os::Windows, "<li>Processor: Intel Core i9 at 1.0 GHz</li>", "").unwrap();
    assert_eq!(verdict(&game.on(&desktop()).minimum, Part::Processor), Verdict::CannotTell);
    // Nor is what a graphics card has to do, where it is more than any does.
    assert!(any_card_does("256 mb video memory, shader model 3.0+", true));
    assert!(!any_card_does("4 GB video memory, Shader Model 6.0", true));
    assert!(!any_card_does("Matrox with 32 MB", true));
    assert!(!any_card_does("", false));
}

#[test]
fn windows_versions_are_compared_by_the_oldest_named() {
    let on = |build: u32, text: &str| windows(&text.to_lowercase(), Some(build));
    assert_eq!(on(22631, "Windows 7 / Vista / XP"), Some(true));
    assert_eq!(on(19045, "Windows 10/11"), Some(true));
    assert_eq!(on(19045, "Windows 11 64-bit"), Some(false));
    assert_eq!(on(7601, "64-bit Windows 10"), Some(false));
    assert_eq!(on(19045, "Windows 10 version 1909 or newer"), None, "a release of the one that is here");
    assert_eq!(on(19045, "Windows 10 (20H2)"), None);
    assert_eq!(on(22631, "Windows 10 version 1909 or newer"), Some(true));
    assert_eq!(on(22631, "Any"), None);
}

#[test]
fn macs_go_by_their_version_and_their_processor() {
    let mac = Computer {
        macos: Some((26, 5)),
        memory: Some(gib(16.0)),
        free: Some(400_000_000_000),
        ssd: Some(true),
        processor: "Apple M2".into(),
        graphics: vec![Graphics { name: "Apple M2".into(), memory: None }],
        ..Computer::unknown(&Platform::preset("macos-arm64").unwrap())
    };
    assert_eq!(needs(CYBERPUNK, Os::MacOs).unwrap().on(&mac).overall, Overall::ShouldRun);
    let older = Computer { macos: Some((15, 1)), ..mac.clone() };
    assert_eq!(needs(CYBERPUNK, Os::MacOs).unwrap().on(&older).overall, Overall::TooWeak(vec![Part::System]));
    let intel =
        Computer { arch: Arch::X86_64, processor: "Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz".into(), ..mac.clone() };
    let answer = needs(CYBERPUNK, Os::MacOs).unwrap().on(&intel);
    assert_eq!(answer.overall, Overall::TooWeak(vec![Part::Processor]));
    // Made for a macOS that still ran 32-bit programs: this one may not run it at all.
    let answer = needs(PORTAL, Os::MacOs).unwrap().on(&mac);
    assert_eq!(verdict(&answer.minimum, Part::System), Verdict::CannotTell);
}

/// The size said of one card is not asked of another; memory kept for a processor's own
/// graphics is not missing; and cores that are asked for are counted.
#[test]
fn what_is_said_of_something_else_is_not_held_against_a_computer() {
    let of = |graphics: &str, processor: &str| {
        let list = format!("<li>Processor: {processor}</li><li>Memory: 16 GB RAM</li><li>Graphics: {graphics}</li>");
        read(Os::Windows, &list, "").unwrap()
    };
    let verdict = |needs: &Needs, here: &Computer, part: Part| {
        let answer = needs.on(here);
        answer.minimum.iter().find(|line| line.part == part).map(|line| line.verdict)
    };
    let mut here = desktop();
    here.graphics = vec![Graphics { name: "NVIDIA GeForce GTX 1060 6GB".into(), memory: Some(gib(6.0)) }];
    let two = of("GTX 1060 6GB or AMD Radeon RX 580 with 8GB VRAM", "i5-2500K");
    assert_eq!(verdict(&two, &here, Part::Graphics), Some(Verdict::Enough));
    assert_eq!(verdict(&two, &here, Part::GraphicsMemory), Some(Verdict::CannotTell));
    let all = of("Nvidia RTX 2060 / RX 5700 (8GB VRAM)", "i5-2500K");
    assert_eq!(verdict(&all, &here, Part::GraphicsMemory), Some(Verdict::CannotTell));
    let line = "<li>Graphics: GTX 1060 or RX 580</li><li>VRAM: 8 GB</li>";
    let own_line = read(Os::Windows, line, "").unwrap();
    assert_eq!(verdict(&own_line, &here, Part::GraphicsMemory), Some(Verdict::NotEnough), "asked of every card");
    let one = of("Video card with 8GB VRAM", "i5-2500K");
    assert_eq!(verdict(&one, &here, Part::GraphicsMemory), Some(Verdict::NotEnough));

    // A handheld with 16 GB, 4 of them its graphics'.
    let mut handheld = desktop();
    handheld.memory = Some(gib(11.6));
    assert_eq!(verdict(&one, &handheld, Part::Memory), Some(Verdict::NotEnough));
    handheld.graphics = vec![Graphics { name: "AMD Radeon Graphics".into(), memory: Some(gib(4.0)) }];
    assert_eq!(verdict(&one, &handheld, Part::Memory), Some(Verdict::CannotTell));

    handheld.graphics = vec![Graphics { name: "NVIDIA Quadro P4000".into(), memory: Some(gib(8.0)) }];
    assert_eq!(verdict(&one, &handheld, Part::Memory), Some(Verdict::NotEnough), "a card's own is no one else's");

    let mut four = desktop();
    (four.processor, four.cores, four.threads, four.mhz) = ("Intel Celeron".into(), Some(4), Some(4), Some(4000));
    for (asked, enough) in [
        ("12-core processor at 3.0 GHz", Verdict::CannotTell),
        ("4 physical cores at 3.0 GHz", Verdict::CannotTell),
        ("4-core at 3.0 GHz", Verdict::Enough),
        ("Intel Core 2 Duo 2.4 GHz", Verdict::Enough),
        ("Intel(R) Core(TM) 2 Quad or Core2 Duo 2.4 GHz", Verdict::Enough),
        ("Quad Core 2 GHz", Verdict::Enough),
        ("8 core 2 GHz", Verdict::CannotTell),
        ("Intel Core 2 Quad Q6600 2.4 GHz", Verdict::Enough),
        ("Dual core from Intel or AMD at 2.8 GHz", Verdict::Enough),
    ] {
        assert_eq!(verdict(&of("256 mb video memory", asked), &four, Part::Processor), Some(enough), "{asked}");
    }
    four.cores = Some(2);
    let quad = of("256 mb video memory", "Intel Core 2 Quad Q6600 2.4 GHz");
    assert_eq!(verdict(&quad, &four, Part::Processor), Some(Verdict::CannotTell), "four cores, by its name");
    let first = of("256 mb video memory", "Core 2 Quad Q6600 2.4 GHz");
    assert_eq!(verdict(&first, &four, Part::Processor), Some(Verdict::CannotTell), "also as the first word");
}

#[test]
fn an_answer_is_said_part_by_part_in_the_persons_words() {
    let line = |part, asked: &str, here: &str, verdict| Line {
        part,
        asked: asked.into(),
        here: here.into(),
        verdict,
        matters: true,
    };
    let least = vec![
        line(Part::Memory, "8 GB", "4 GB", Verdict::NotEnough),
        line(Part::Space, "20 GB", "90 GB", Verdict::Enough),
        line(Part::Processor, "Core i5", "", Verdict::CannotTell),
        line(Part::Graphics, "", "Radeon", Verdict::CannotTell),
    ];
    let most = vec![line(Part::Memory, "16 GB", "32 GB", Verdict::Enough)];
    let weak =
        Answer { overall: Overall::TooWeak(vec![Part::Memory]), minimum: least.clone(), recommended: most.clone() };
    let tr = |text: &str| text.replace("asks for", "wants").replace("Memory", "RAM");
    let said = weak.said(&tr);
    assert_eq!((said.verdict, said.note.as_str()), (Verdict::NotEnough, "RAM"));
    assert_eq!(
        said.lines[..2],
        ["RAM: wants 8 GB. Here: 4 GB, not enough", "Free disk space: wants 20 GB. Here: 90 GB, enough"]
    );
    assert_eq!(said.lines[2], "Processor: wants Core i5", "what is not known of this computer is not said");
    assert_eq!(said.lines.len(), 4, "and nothing of what the page leaves out");
    let well = Answer { overall: Overall::RunsWell, minimum: least, recommended: most }.said(&tr);
    assert_eq!((well.verdict, well.lines[0].as_str()), (Verdict::Enough, "RAM: wants 16 GB. Here: 32 GB, enough"));
}
