use super::*;
use sha2::{Digest, Sha256};

/// As `scripts/made_with.py` puts them there: a line "# <file>", then the file's lines.
fn steamdbs_cases() -> Vec<(String, Vec<String>)> {
    use std::io::Read;
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../../tests/fixtures/made-cases.txt.gz")[..])
        .read_to_string(&mut text)
        .unwrap();
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        match line.strip_prefix("# ") {
            Some(name) => cases.push((name.to_string(), Vec::new())),
            None => cases.last_mut().unwrap().1.push(line.to_string()),
        }
    }
    cases
}

fn of(files: &[&str]) -> Made {
    detect(files.iter().copied())
}

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str, files: &[&str]) -> Folder {
        let root = std::env::temp_dir().join(format!("crumpet-made-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game")).unwrap();
        let folder = Folder(root);
        for file in files {
            let path = folder.game().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        folder
    }

    fn game(&self) -> std::path::PathBuf {
        self.0.join("game")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const UNITY: &[&str] = &[
    "Tide.exe",
    "UnityPlayer.dll",
    "UnityCrashHandler64.exe",
    "MonoBleedingEdge/EmbedRuntime/mono-2.0-bdwgc.dll",
    "Tide_Data/globalgamemanagers",
    "Tide_Data/globalgamemanagers.assets",
    "Tide_Data/level0",
    "Tide_Data/Managed/UnityEngine.dll",
    "Tide_Data/Managed/Unity.RenderPipelines.Universal.Runtime.dll",
    "Tide_Data/Managed/Assembly-CSharp.dll",
    "Tide_Data/Plugins/x86_64/fmodstudio.dll",
    "Tide_Data/Plugins/x86_64/steam_api64.dll",
];

#[test]
fn every_pattern_is_read_and_has_a_name_people_know() {
    let written = lines(RULES).count();
    assert!(written > 390, "{written}");
    assert_eq!(parse(RULES).len(), written, "a rule without a line in made-names.txt");
    assert_eq!(rules().set.len(), written, "the set was not made");
    for (section, name, value) in lines(RULES) {
        let pattern = plain(value);
        assert!(!pattern.contains("(?>") && !pattern.contains("++") && !pattern.contains("}+"), "{pattern}");
        if let Err(why) = RegexBuilder::new(&pattern).case_insensitive(true).unicode(false).build() {
            panic!("{section}.{name}: {why}");
        }
    }
    // What only stands together with others is known too, and no name is left over from a
    // rule that is gone.
    let deduced =
        ["Engine.ApexEngine", "Engine.RAGE", "Engine.Heaps", "Engine.Aurora", "Engine.Infinity", "Engine.SCI"];
    let ruled: HashSet<&str> = rules().rules.iter().map(|rule| rule.id).chain(deduced).collect();
    for (id, name) in names() {
        assert!(ruled.contains(id), "{id} is no rule");
        assert!(!name.contains('_') && !name.is_empty(), "{id}: {name}");
    }
    assert!(deduced.iter().all(|id| names().contains_key(id)));
    let known: Vec<String> = names().keys().map(|id| id.split_once('.').unwrap().1.to_string()).collect();
    for name in UPSCALING.iter().chain(SOUND_AND_VIDEO) {
        assert!(known.iter().any(|id| id == name), "{name} is no rule");
    }
}

#[test]
fn what_saves_pcre_time_is_written_another_way() {
    assert_eq!(plain(r"a(?>b|c)?\w++\.[0-9]{1,3}+$"), r"a(?:b|c)?\w+\.[0-9]{1,3}$");
    assert_eq!(plain(r"c\++x?+\{+"), r"c\++x?\{+", "a plus that is a plus stays");
}

#[test]
fn steamdbs_own_cases_come_out_as_steamdb_says() {
    let cases = steamdbs_cases();
    assert!(cases.len() > 330);
    let id_of = |file: &str| file.rsplit('/').next().unwrap().split('.').take(2).collect::<Vec<_>>().join(".");
    let mut wrong = Vec::new();
    for (file, paths) in &cases {
        let id = id_of(file);
        if file.starts_with("filelists/") {
            let made = detect(paths.iter().map(String::as_str));
            let engines: Vec<&str> = made.parts.iter().filter(|p| p.kind == Kind::Engine).map(|p| p.id).collect();
            if engines != [id.as_str()] {
                wrong.push(format!("{file}: {engines:?}"));
            }
            continue;
        }
        for path in paths {
            let mut found = HashSet::new();
            rules().of(path, &mut |rule| {
                let evidence = rule.joined.0 == "Evidence";
                found.insert(if evidence { format!("Evidence.{}", rule.id) } else { rule.id.to_string() });
            });
            // One that is concluded from this file alone counts as well, as at SteamDB.
            found.extend(detect([path.as_str()].into_iter()).parts.iter().map(|part| part.id.to_string()));
            let right = match id.as_str() {
                "_NonMatchingTests.txt" => detect([path.as_str()].into_iter()).is_empty(),
                _ => found.contains(&id),
            };
            if !right {
                wrong.push(format!("{file}: {path}: {found:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_unity_game() {
    let made = of(UNITY);
    assert_eq!(made.named(Kind::Engine), ["Unity"]);
    assert_eq!(made.named(Kind::SoundAndVideo), ["FMOD"]);
    assert_eq!(made.named(Kind::Other), ["Mono", "Unity Universal Render Pipeline"]);
    assert!(made.whole && made.named(Kind::AntiCheat).is_empty());
    let shown: Vec<_> = made.groups().into_iter().filter(|(kind, _)| !kind.is_technical()).collect();
    assert_eq!(shown, [(Kind::Engine, vec!["Unity"])]);
}

#[test]
fn an_unreal_game_with_dlss_and_fsr_and_an_anti_cheat() {
    let made = of(&[
        "Harbor.exe",
        "EasyAntiCheat/EasyAntiCheat_EOS_Setup.exe",
        "Engine/Binaries/ThirdParty/NVIDIA/NVaftermath/Win64/GFSDK_Aftermath_Lib.x64.dll",
        "Engine/Plugins/Marketplace/DLSS/Binaries/ThirdParty/Win64/nvngx_dlss.dll",
        "Engine/Plugins/Marketplace/DLSS/Binaries/ThirdParty/Win64/nvngx_dlssg.dll",
        "Engine/Plugins/Marketplace/FSR/amd_fidelityfx_upscaler_dx12.dll",
        "Engine/Plugins/Marketplace/FSR/amd_fidelityfx_framegeneration_dx12.dll",
        "Harbor/Binaries/Win64/Harbor-Win64-Shipping.exe",
        "Harbor/Binaries/Win64/libxess.dll",
        "Harbor/Content/Paks/pakchunk0-WindowsNoEditor.pak",
    ]);
    assert_eq!(
        made.groups(),
        [
            (Kind::Engine, vec!["Unreal Engine"]),
            (
                Kind::Upscaling,
                vec![
                    "AMD FSR Frame Generation",
                    "AMD FSR Upscaling",
                    "Intel XeSS",
                    "NVIDIA DLSS",
                    "NVIDIA DLSS Frame Generation"
                ]
            ),
            (Kind::AntiCheat, vec!["Easy Anti-Cheat"]),
            (Kind::Other, vec!["NVIDIA Nsight Aftermath"]),
        ]
    );
    // The same whatever order a disk gives them in, and however they are written.
    let mut other: Vec<String> = of_upper(&["Harbor/Binaries/Win64/libxess.dll", "Engine/x/nvngx_dlss.dll"]);
    other.reverse();
    let made = detect(other.iter().map(String::as_str));
    assert_eq!(made.named(Kind::Upscaling), ["Intel XeSS", "NVIDIA DLSS"]);
}

fn of_upper(files: &[&str]) -> Vec<String> {
    files.iter().map(|file| file.to_uppercase()).collect()
}

#[test]
fn a_godot_game_by_the_pack_beside_its_program() {
    let made = of(&["Lantern.x86_64", "Lantern.pck", "libsteam_api.so", "README"]);
    assert_eq!(made.named(Kind::Engine), ["Godot"]);
    assert!(made.parts[0].deduced);
    // Another program's pack, in another folder: Wwise calls its own that too.
    assert!(of(&["Game.exe", "Sound/Game.pck"]).is_empty());
    assert_eq!(of(&["A.app/Contents/MacOS/A", "A.app/Contents/Resources/A.pck"]).named(Kind::Engine), ["Godot"]);
    // Found by a file that says so alone, it is not a conclusion.
    let made = of(&["Lantern.exe", "Lantern.pck", "GodotSharp.dll"]);
    assert_eq!((made.parts.len(), made.parts[0].deduced), (1, false));
}

#[test]
fn a_source_game() {
    let made = of(&[
        "hl2.exe",
        "bin/engine.dll",
        "bin/vphysics.dll",
        "bin/tier0.dll",
        "bin/mss32.dll",
        "quarry/gameinfo.txt",
        "quarry/pak01_dir.vpk",
        "quarry/cfg/config_default.cfg",
        "quarry/maps/intro.bsp",
    ]);
    assert_eq!(made.named(Kind::Engine), ["Source"]);
    assert_eq!(made.named(Kind::SoundAndVideo), ["Miles Sound System"]);
    assert_eq!(of(&["game/quarry/gameinfo.gi"]).named(Kind::Engine), ["Source 2"]);
}

#[test]
fn a_file_is_one_thing_of_those_looked_for_together() {
    // Both words are in it: the one that comes first counts.
    let ids = |file: &str| of(&[file]).parts.iter().map(|part| part.id).collect::<Vec<_>>();
    assert_eq!(ids("vivox/vorbis.so"), ["SDK.Vivox"]);
    assert_eq!(ids("vorbis/vivox.so"), ["SDK.Vorbis"]);
    // (No two of the rules there are now begin at one place; ones to come may.)
    let two = compiled("[SDK]\nOgg = (?:^|/)sound\nOpus = (?:^|/)sounds?_new\nOpenAL = \\.dll$\n");
    let mut found = Vec::new();
    two.of("x/sound_new.dll", &mut |rule| found.push(rule.id));
    assert_eq!(found, ["SDK.Opus", "SDK.OpenAL"]);
}

#[test]
fn anti_cheat_is_called_what_the_list_of_games_calls_it() {
    let list: serde_json::Value = serde_json::from_str(include_str!("../../data/anticheat.json")).unwrap();
    let theirs: HashSet<String> = list
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|game| game["anticheats"].as_array().cloned().unwrap_or_default())
        .map(|name| name.as_str().unwrap().to_lowercase())
        .collect();
    let ours: Vec<&str> = names().iter().filter(|(id, _)| id.starts_with("AntiCheat.")).map(|(_, n)| *n).collect();
    assert_eq!(ours.len(), 16);
    for name in ours {
        assert!(theirs.contains(&name.to_lowercase()), "{name}");
    }
}

#[test]
fn odd_names_and_nothing_at_all() {
    assert_eq!(of(&[]), Made { parts: Vec::new(), whole: true });
    let long = "a/".repeat(5000) + "b.dll";
    assert!(of(&["", "/", "//", ".", "..", ".pck", "a.", "MacOS/é", "漢字/ü.dll", "\u{0}\n", &long]).is_empty());
}

#[test]
fn a_folder_says_what_its_files_say() {
    let folder = Folder::new("unity", UNITY);
    assert_eq!(of_folder(&folder.game()), of(UNITY));
    let empty = Folder::new("empty", &[]);
    assert_eq!(of_folder(&empty.game()), Made { parts: Vec::new(), whole: true });
    // Not there, or a file: nothing was looked at, which is not "nothing there".
    assert_eq!(of_folder(&empty.game().join("gone")), Made { parts: Vec::new(), whole: false });
    assert!(!of_folder(&folder.game().join("Tide.exe")).whole);
}

#[test]
fn the_windows_a_game_was_set_up_in_is_not_the_game() {
    let folder = Folder::new(
        "windows",
        &["prefix/drive_c/windows/mono/libmono-2.0.dylib", "prefix/drive_c/GOG Games/Tide/fna.dll", "windows/fmod.dll"],
    );
    let made = of_folder(&folder.game());
    assert_eq!(made.groups(), [(Kind::Engine, vec!["FNA"]), (Kind::SoundAndVideo, vec!["FMOD"])]);
}

#[cfg(unix)]
#[test]
fn links_are_names_and_lead_nowhere() {
    use std::os::unix::fs::symlink;
    let folder = Folder::new("links", &["lib/libfmod.so.13"]);
    std::fs::write(folder.0.join("UnityPlayer.dll"), "").unwrap();
    symlink("libfmod.so.13", folder.game().join("lib/libfmod.so")).unwrap();
    symlink("..", folder.game().join("out")).unwrap();
    symlink(".", folder.game().join("round")).unwrap();
    symlink("nowhere", folder.game().join("libbass.so")).unwrap();
    let made = of_folder(&folder.game());
    assert_eq!(made.groups(), [(Kind::SoundAndVideo, vec!["BASS", "FMOD"])]);
    assert!(made.whole);
    // The game's own folder may be a link: a library on another drive.
    symlink(folder.game(), folder.0.join("link")).unwrap();
    assert_eq!(of_folder(&folder.0.join("link")), made);
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_text_does_not_stop_it() {
    use std::os::unix::ffi::OsStrExt;
    let folder = Folder::new("bytes", &["fna.dll"]);
    std::fs::write(folder.game().join(std::ffi::OsStr::from_bytes(b"\xff\xfe.dll")), "").unwrap();
    assert_eq!(of_folder(&folder.game()).named(Kind::Engine), ["FNA"]);
}

#[test]
fn a_very_deep_or_very_big_folder_is_said_not_to_be_looked_at_whole() {
    let deep = format!("{}fmod.dll", "a/".repeat(LIMITS.depth + 1));
    let folder = Folder::new("deep", &["fna.dll", "options.ini", "data.win", &deep]);
    let made = of_folder(&folder.game());
    // What was seen counts; what goes by everything there is does not.
    assert_eq!((made.named(Kind::Engine), made.named(Kind::SoundAndVideo)), (vec!["FNA"], vec![]));
    assert!(!made.whole);
    let deeper = Limits { depth: LIMITS.depth + 1, ..LIMITS };
    let made = within(&folder.game(), deeper);
    assert_eq!((made.named(Kind::Engine), made.named(Kind::SoundAndVideo)), (vec!["FNA", "GameMaker"], vec!["FMOD"]));
    assert!(made.whole);
    for limits in
        [Limits { files: 2, ..deeper }, Limits { folders: 1, ..deeper }, Limits { time: Duration::ZERO, ..deeper }]
    {
        let made = within(&folder.game(), limits);
        assert!(!made.whole && made.named(Kind::SoundAndVideo).is_empty(), "{made:?}");
    }
}

/// How long it takes: `cargo test --release -- --ignored how_long --nocapture`.
#[test]
#[ignore]
fn how_long() {
    let started = Instant::now();
    rules();
    eprintln!("patterns: {:?}", started.elapsed());
    let cases = steamdbs_cases();
    let paths: Vec<&str> = cases.iter().flat_map(|(_, paths)| paths.iter().map(String::as_str)).collect();
    let started = Instant::now();
    let made = detect(paths.iter().copied().cycle().take(100_000));
    eprintln!("100,000 names: {:?}, {} parts", started.elapsed(), made.parts.len());
    // Names that are nothing but a checksum, as some games keep their files.
    let sums: Vec<String> = (0..100_000u32)
        .map(|n| {
            let sum: String = Sha256::digest(n.to_le_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
            format!("assets/{:02x}/{sum}", n % 256)
        })
        .collect();
    let started = Instant::now();
    detect(sums.iter().map(String::as_str));
    eprintln!("100,000 checksums: {:?}", started.elapsed());
}
