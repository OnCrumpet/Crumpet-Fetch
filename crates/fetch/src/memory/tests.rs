use super::*;

/// A made-up device with this much memory, in gigabytes.
fn device(name: &str, ram: u64, graphics: Graphics) -> Platform {
    Platform { memory: Some(Memory { ram: ram * GB, graphics }), ..Platform::preset(name).unwrap() }
}

const TB: u64 = 1024 * GB;

#[test]
fn a_model_that_fits_the_graphics_card_is_quick_and_one_that_does_not_is_slow() {
    let pc = device("linux-x64-arch", 32, Graphics::Own(12 * GB));
    let quick = verdict(8 * GB, "a-Q4_K_M.gguf", &pc);
    assert_eq!(quick.level, Level::Native, "{quick:?}");
    // 10 GB with a tenth and a gigabyte more is exactly what the card has: it still fits.
    assert_eq!(verdict(10 * GB, "a-Q4_K_M.gguf", &pc).level, Level::Native);
    let slow = verdict(11 * GB, "a-Q4_K_M.gguf", &pc);
    assert_eq!(slow.level, Level::Compatible, "{slow:?}");
    assert!(slow.note.unwrap().contains("cannot hold all of it"));
    let none = device("linux-x64-arch", 32, Graphics::Unknown);
    assert!(verdict(11 * GB, "a", &none).note.unwrap().contains("on the processor"));
    assert_eq!(verdict(GB, "a", &none).note, None);
    assert!(quick.score > slow.score);
}

#[test]
fn a_model_too_large_for_the_device_is_not_offered_and_says_what_it_needs() {
    let laptop = device("windows-x64", 16, Graphics::Unknown);
    let no = verdict(40 * GB, "a-Q4_K_M.gguf", &laptop);
    assert!(!no.usable());
    assert_eq!(no.note.as_deref(), Some("Needs about 45 GB of memory free. This device has 16 GB in all."));
    let pc = device("linux-x64-arch", 32, Graphics::Own(12 * GB));
    let said = "Needs about 45 GB of memory free. This device has 32 GB, and 12 GB on its graphics card.";
    assert_eq!(verdict(40 * GB, "a", &pc).note.as_deref(), Some(said));
    let mac = device("macos-arm64", 16, Graphics::Shared);
    assert!(verdict(40 * GB, "a", &mac).note.unwrap().ends_with("This device has 16 GB in all."));
    // A quarter is left for everything else: 12 of the 16 may be used.
    assert!(verdict(10 * GB, "a", &laptop).usable());
    assert!(!verdict(10 * GB + GB / 2, "a", &laptop).usable());
    // A phone closes what takes more than its share.
    let phone = device("android-arm64", 8, Graphics::Unknown);
    assert!(verdict(3 * GB, "a", &phone).usable());
    assert!(!verdict(4 * GB, "a", &phone).usable());
}

#[test]
fn what_a_model_takes_of_the_device_is_told_in_whole_gigabytes() {
    // (A device of 16 GB says a little less than that of itself.)
    let mut laptop = device("windows-x64", 16, Graphics::Unknown);
    laptop.memory = Some(Memory { ram: 16 * GB - GB / 3, graphics: Graphics::Unknown });
    assert_eq!(fit(5 * GB, &laptop), Some(Fit { needs: 7, has: 16, card: 0, quick: false }));
    assert_eq!(fit(40 * GB, &laptop), None);
    let pc = device("linux-x64-arch", 32, Graphics::Own(12 * GB));
    assert_eq!(fit(8 * GB, &pc), Some(Fit { needs: 10, has: 32, card: 12, quick: true }));
    // One the card holds and the device's own memory would not.
    let large = device("linux-x64-arch", 16, Graphics::Own(24 * GB));
    assert_eq!(fit(20 * GB, &large), Some(Fit { needs: 23, has: 16, card: 24, quick: true }));
    let mac = device("macos-arm64", 24, Graphics::Shared);
    assert_eq!(fit(GB, &mac).unwrap().card, 0, "it has none of its own");
    assert_eq!(fit(GB, &Platform { memory: None, ..pc }), None);
}

#[test]
fn the_card_and_the_devices_own_memory_hold_a_model_together() {
    let alone = device("linux-x64-arch", 16, Graphics::Unknown);
    let both = device("linux-x64-arch", 16, Graphics::Own(8 * GB));
    assert!(!verdict(16 * GB, "a", &alone).usable());
    assert_eq!(verdict(16 * GB, "a", &both).level, Level::Compatible);
}

#[test]
fn a_mac_shares_its_memory_with_its_graphics() {
    let mac = device("macos-arm64", 24, Graphics::Shared);
    assert_eq!(verdict(12 * GB, "a", &mac).level, Level::Native);
    assert_eq!(verdict(15 * GB, "a", &mac).level, Level::Compatible);
    assert!(!verdict(17 * GB, "a", &mac).usable());
}

#[test]
fn where_the_memory_is_not_known_nothing_is_hidden_and_the_smallest_comes_first() {
    let unknown = Platform::preset("windows-x64").unwrap();
    assert!(unknown.memory.is_none());
    let (small, large) = (verdict(GB, "a", &unknown), verdict(TB, "a", &unknown));
    assert!(small.usable() && large.usable() && small.score > large.score);
    assert!(small.note.is_some());
}

#[test]
fn the_version_most_people_use_comes_first_and_the_fuller_one_of_a_small_model() {
    let pc = device("linux-x64-arch", 64, Graphics::Own(24 * GB));
    let best = |files: &[(&'static str, u64)]| {
        *files.iter().max_by_key(|(name, size)| verdict(*size, name, &pc).score).map(|(name, _)| name).unwrap()
    };
    let large = [
        ("m-Q2_K.gguf", 3 * GB),
        ("m-IQ4_XS.gguf", 4 * GB),
        ("m-Q4_K_S.gguf", 5 * GB),
        ("m-Q4_K_M.gguf", 5 * GB),
        ("m-Q8_0.gguf", 9 * GB),
        ("m-BF16.gguf", 16 * GB),
    ];
    assert_eq!(best(&large), "m-Q4_K_M.gguf");
    let small = [("m-Q4_K_M.gguf", GB / 2), ("m-Q8_0.gguf", GB), ("m-f16.gguf", 2 * GB)];
    assert_eq!(best(&small), "m-Q8_0.gguf");
    // One that fits the card before a better one that does not.
    let tight = device("linux-x64-arch", 64, Graphics::Own(6 * GB));
    assert!(verdict(4 * GB, "m-Q3_K_M.gguf", &tight).score > verdict(6 * GB, "m-Q4_K_M.gguf", &tight).score);
}

#[test]
fn memory_is_read_as_each_system_gives_it() {
    assert_eq!(meminfo("MemTotal:       16303428 kB\nMemFree: 1 kB\n"), Some(16_303_428 * 1024));
    assert_eq!(meminfo("nothing"), None);
    assert_eq!(nvidia("11264\n"), Some(11 * GB));
    // Two cards: the larger. A driver that is not running prints words.
    assert_eq!(nvidia("8192\n24576\n"), Some(24 * GB));
    assert_eq!(nvidia("[N/A]\n"), None);
    let answer = "\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\0000\r\n    HardwareInformation.qwMemorySize    REG_QWORD    0x2c0000000\r\n\r\nHKEY_LOCAL_MACHINE\\SYSTEM\\0001\r\n    HardwareInformation.qwMemorySize    REG_QWORD    0x40000000\r\n\r\nEnd of search: 2 match(es) found.\r\n";
    assert_eq!(registry(answer), Some(11 * GB));
    assert_eq!(registry("ERROR: no"), None);
    #[cfg(unix)]
    assert_eq!(said("sh", &["-c", "echo 7; exit 1"]).as_deref(), Some("7\n"), "what it could read counts");
}

#[test]
fn an_amd_cards_memory_is_read_from_its_driver() {
    let dir = std::env::temp_dir().join(format!("crumpet-fetch-cards-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (card, bytes) in [("card0", Some("536870912\n")), ("card1", Some("17163091968\n")), ("card2", None)] {
        std::fs::create_dir_all(dir.join(card).join("device")).unwrap();
        if let Some(bytes) = bytes {
            std::fs::write(dir.join(card).join("device/mem_info_vram_total"), bytes).unwrap();
        }
    }
    assert_eq!(amd(&dir), Some(17_163_091_968));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(amd(&dir), None);
}

#[cfg(target_os = "linux")]
#[test]
fn this_devices_own_memory_is_known() {
    let here = Memory::here(Os::Linux).unwrap();
    assert!(here.ram > GB / 4, "{here:?}");
}
