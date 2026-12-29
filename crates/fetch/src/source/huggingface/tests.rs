use super::*;
use crate::memory::{Graphics, Memory, GB};
use std::sync::Mutex;

/// Hugging Face as it answered on 2026-12-29, cut short.
struct Site {
    asked: Mutex<Vec<String>>,
}

const STATE: &str = "067b946cf014b7c697f3654f621d577a3e3afd1c";

fn listed(id: &str, downloads: u64, numbers: u64, rest: &str) -> String {
    let tags = match rest.contains("\"tags\"") {
        true => String::new(),
        false => r#", "tags": ["gguf", "conversational", "license:apache-2.0"]"#.to_string(),
    };
    format!(
        r#"{{"_id": "1", "id": "{id}", "createdAt": "2026-10-01T09:00:00.000Z", "downloads": {downloads}, "gated": false,
        "gguf": {{"total": {numbers}, "architecture": "llama"}}{tags}{rest}}}"#
    )
}

impl Http for Site {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        // Jan's newest version came out on 28 October 2026: files up to 7 October are read.
        if url == "https://flathub.org/api/v2/appstream/ai.jan.Jan" {
            return Ok(r#"{"releases": [{"timestamp": "1793145600"}, {"timestamp": 1790000000}]}"#.to_string());
        }
        if url.starts_with("https://api.github.com/repos/a-ghorbani/pocketpal-ai/") {
            return Err(Error::NotFound(url.to_string()));
        }
        let path = url.strip_prefix(SITE).expect("only Hugging Face is asked");
        if path.starts_with("/api/models?search=llama%203.2&") {
            return Ok(format!(
                "[{}]",
                [
                    listed("somebody/Llama-3.2-1B-Instruct-Heretic-GGUF", 900_000, 1_235_814_432, ""),
                    listed("somebody/Llama-3.2-1B-Instruct-Q4_K_M-GGUF", 700_000, 1_235_814_432, ""),
                    listed("somebody/Llama-3.2-3B-Instruct-GGUF", 30_000, 3_212_749_888, ""),
                    listed("bartowski/Llama-3.2-1B-Instruct-GGUF", 173_223, 1_235_814_432, ""),
                    listed("unsloth/Llama-3.2-1B-Instruct-GGUF", 70_238, 1_235_814_432, ""),
                    listed("bartowski/Llama-3.2-70B-Instruct-GGUF", 188_828, 70_553_706_560, ""),
                    listed("nobody/Llama-3.2-tiny-GGUF", 12, 1_000_000_000, ""),
                    listed("bartowski/Llama-Guard-3.2-1B-GGUF", 50_000, 1_235_814_432, ""),
                    listed("bartowski/Mistral-3.2-GGUF", 60_000, 1_000_000_000, ""),
                    listed("closed/Llama-3.2-3B-GGUF", 60_000, 1_000_000_000, r#", "gated": "manual""#).replacen(
                        r#""gated": false,"#,
                        "",
                        1
                    ),
                    // An answer in a shape not known costs that one only.
                    r#"{"id": 7}"#.to_string(),
                ]
                .join(",")
            ));
        }
        // Three copies of one model: one made anew since Jan came out, one from before, and one
        // of the next model, which there was not yet then.
        let changed = |day: &str| format!(r#", "lastModified": "{day}T09:22:37.000Z""#);
        if path.starts_with("/api/models?search=heron") {
            return Ok(format!(
                "[{},{},{}]",
                listed("ggml-org/Heron-1B-GGUF", 90_000, 1_000_000_000, &changed("2026-11-26")),
                listed("bartowski/Heron-1B-GGUF", 20_000, 1_000_000_000, &changed("2026-10-02")),
                listed("bartowski/Heron-2B-GGUF", 90_000, 2_000_000_000, "").replace("2026-10-01T", "2026-11-12T"),
            ));
        }
        if path.starts_with("/api/models/ggml-org/Heron-1B-GGUF/tree/") {
            let sum = "6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83";
            let file = |name: &str, day: &str| {
                format!(
                    r#"{{"path": "Heron-1B-{name}.gguf", "size": 600000000, "lfs": {{"oid": "{sum}"}}, "lastCommit": {{"date": "{day}T09:22:37.000Z"}}}}"#
                )
            };
            return Ok(format!("[{},{}]", file("Q4_K_M", "2026-10-07"), file("Q8_0", "2026-10-08")));
        }
        if path.starts_with("/api/models/ggml-org/Heron-1B-GGUF?") {
            let state = format!(r#", "sha": "{STATE}"{}"#, changed("2026-11-26"));
            return Ok(listed("ggml-org/Heron-1B-GGUF", 90_000, 1_000_000_000, &state));
        }
        if path.starts_with("/api/models?search=huge") {
            return Ok(format!("[{}]", listed("bartowski/Huge-400B-GGUF", 90_000, 400_000_000_000, "")));
        }
        if path.starts_with("/api/models?author=ggml-org&") {
            let own = r#", "tags": ["conversational", "base_model:quantized:Qwen/Qwen3.5-4B", "license:apache-2.0"]"#;
            let other = r#", "tags": ["conversational", "base_model:quantized:someone/Thing-4B"]"#;
            return Ok(format!(
                "[{},{},{},{}]",
                listed("ggml-org/Qwen3.5-4B-GGUF", 482_846, 4_205_751_296, own),
                listed("ggml-org/Thing-4B-GGUF", 900_000, 4_205_751_296, other),
                listed("ggml-org/Qwen_Qwen3.5-9B-GGUF", 990_000, 9_205_751_296, own),
                listed("ggml-org/embeddinggemma-300M-GGUF", 390_687, 307_581_696, ""),
            ));
        }
        if path.starts_with("/api/models?author=") {
            return Err(Error::Network("no answer".to_string()));
        }
        match path {
            "/api/models/bartowski/Llama-3.2-1B-Instruct-GGUF?securityStatus=true" => Ok(format!(
                r#"{{"id": "bartowski/Llama-3.2-1B-Instruct-GGUF", "sha": "{STATE}", "createdAt": "2024-09-25T18:35:25.000Z",
                "lastModified": "2024-10-08T14:00:29.000Z", "private": false, "gated": false, "disabled": false, "downloads": 173223,
                "pipeline_tag": "text-generation", "gguf": {{"total": 1235814432}},
                "tags": ["gguf", "llama", "base_model:meta-llama/Llama-3.2-1B-Instruct",
                         "base_model:quantized:meta-llama/Llama-3.2-1B-Instruct", "license:llama3.2", "conversational"],
                "cardData": {{"license": "llama3.2"}},
                "securityRepoStatus": {{"scansDone": true, "filesWithIssues": [{{"path": "Llama-3.2-1B-Instruct-Q6_K.gguf", "level": "unsafe"}}]}}}}"#
            )),
            "/meta-llama/Llama-3.2-1B-Instruct/raw/main/README.md" => Err(Error::NotFound("gated".to_string())),
            "/bartowski/Llama-3.2-1B-Instruct-GGUF/raw/main/README.md" => {
                Ok("---\nlicense: llama3.2\ntags:\n- a\n---\n\n# Llama\n\nWords.\n".to_string())
            }
            path if path.starts_with("/api/models/bartowski/Llama-3.2-1B-Instruct-GGUF/tree/") => {
                assert!(path.ends_with(&format!("/tree/{STATE}?recursive=true&expand=true")), "{path}");
                let file = |path: &str, size: u64| {
                    let sum = "6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83";
                    format!(
                        r#"{{"type": "file", "oid": "x", "size": {size}, "path": "{path}", "lfs": {{"oid": "{sum}", "size": {size}}}}}"#
                    )
                };
                Ok(format!(
                    "[{}]",
                    [
                        r#"{"type": "directory", "oid": "x", "size": 0, "path": "big"}"#.to_string(),
                        r#"{"type": "file", "oid": "x", "size": 24342, "path": "README.md"}"#.to_string(),
                        file("Llama-3.2-1B-Instruct.imatrix", 1_314_426),
                        file("mmproj-Llama-3.2-1B-Q8_0.gguf", 366_894_560),
                        file("mtp-Llama-3.2-1B-Q8_0.gguf", 814_560_704),
                        file("Llama-3.2-1B-Instruct-Q4_0_4_4.gguf", 770_928_768),
                        file("Llama-3.2-1B-Instruct-Q4_K_M.gguf", 807_694_464),
                        file("Llama-3.2-1B-Instruct-Q6_K.gguf", 1_021_800_576),
                        file("Llama-3.2-1B-Instruct-Q8_0.gguf", 1_321_083_008),
                        file("big/Llama-3.2-1B-Instruct-f32-00001-of-00002.gguf", 5_000_000_000),
                        file("big/Llama-3.2-1B-Instruct-f32-00002-of-00002.gguf", 1_000_000_000),
                        file("model.safetensors", 2_000_000_000),
                        file("pytorch_model.bin", 2_000_000_000),
                    ]
                    .join(",")
                ))
            }
            _ => Err(Error::NotFound(path.to_string())),
        }
    }

    fn download(&self, _: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

fn on(name: &str, ram: u64) -> (Arc<Site>, HuggingFace, Platform) {
    let memory = Some(Memory { ram: ram * GB, graphics: Graphics::Unknown });
    let device = Platform { memory, ..Platform::preset(name).unwrap() };
    let site = Arc::new(Site { asked: Mutex::default() });
    (site.clone(), HuggingFace::new(site, &device), device)
}

fn names(apps: &[AppSummary]) -> Vec<&str> {
    apps.iter().map(|app| app.id.key.as_str()).collect()
}

const LLAMA: &str = "bartowski/Llama-3.2-1B-Instruct-GGUF";

#[test]
fn a_search_shows_each_model_once_from_whoever_is_known_for_it() {
    let (_, source, _) = on("linux-x64-arch", 16);
    let found = source.search("Llama 3.2", 10).unwrap();
    // Unsloth's copy comes before bartowski's and somebody's, whatever is fetched most; the
    // one with its manners taken out is last. Not there: one too large, one few fetch, one for guarding, one asked for by nobody,
    // one that lets in only those with an account.
    assert_eq!(
        names(&found),
        [
            "unsloth/Llama-3.2-1B-Instruct-GGUF",
            "somebody/Llama-3.2-3B-Instruct-GGUF",
            "somebody/Llama-3.2-1B-Instruct-Heretic-GGUF"
        ]
    );
    assert!(found[2].restricted && !found[0].restricted);
    assert_eq!(found[0].name, "Llama 3.2 1B Instruct");
}

#[test]
fn a_model_too_large_for_the_device_is_found_only_where_nothing_else_is() {
    let (_, source, _) = on("linux-x64-arch", 16);
    assert_eq!(names(&source.search("huge", 10).unwrap()), ["bartowski/Huge-400B-GGUF"]);
}

/// Seen with Jan 0.8.8 and a model whose files were made anew a month after it: Jan lists it
/// and then cannot start it.
#[test]
fn a_file_newer_than_the_app_that_would_open_it_is_not_offered() {
    let (_, source, device) = on("linux-x64-debian", 16);
    assert_eq!(names(&source.search("heron", 10).unwrap()), ["bartowski/Heron-1B-GGUF"]);
    let files = &source.releases("ggml-org/Heron-1B-GGUF").unwrap()[0].assets;
    let on_device = |at: usize| crate::compat::model(&files[at], &device);
    assert!(on_device(0).usable(), "made three weeks before Jan came out");
    assert!(!on_device(1).usable());
    assert!(on_device(1).note.unwrap().contains("newer than Jan"));
}

#[test]
fn asking_for_the_kind_of_thing_gives_the_models_of_makers_people_know() {
    let (site, source, _) = on("linux-x64-arch", 16);
    let found = source.search("AI model", 10).unwrap();
    // The one that is quick here first, though the other is fetched more.
    assert_eq!(names(&found), ["ggml-org/Qwen3.5-4B-GGUF", "ggml-org/Qwen_Qwen3.5-9B-GGUF"]);
    assert_eq!(found[1].name, "Qwen3.5 9B");
    assert_eq!(found[0].author, "Alibaba's Qwen team");
    assert!(site.asked.lock().unwrap().iter().all(|url| !url.contains("search=")));
    // The same to browse; and it is no list of any other kind.
    assert_eq!(source.browse("ai", None, 10).unwrap().apps.len(), 2);
    assert!(source.browse("games", None, 10).is_none());
}

#[test]
fn only_files_a_model_runs_from_are_offered_each_with_its_checksum() {
    let (_, source, _) = on("linux-x64-arch", 16);
    let releases = source.releases(LLAMA).unwrap();
    assert_eq!(releases.len(), 1);
    // The day it was published, not the one its description was last touched.
    assert_eq!(releases[0].version, "2024-09-25");
    let assets = &releases[0].assets;
    let files: Vec<&str> = assets.iter().map(|asset| asset.name.as_str()).collect();
    // (Q6_K is flagged by Hugging Face's scanners in this answer.)
    assert_eq!(
        files,
        [
            "Llama-3.2-1B-Instruct-Q4_K_M.gguf",
            "Llama-3.2-1B-Instruct-Q8_0.gguf",
            "Llama-3.2-1B-Instruct-f32-00001-of-00002.gguf"
        ]
    );
    assert_eq!(assets[2].size, 6_000_000_000);
    assert_eq!(
        assets[0].url,
        format!("https://huggingface.co/{LLAMA}/resolve/{STATE}/Llama-3.2-1B-Instruct-Q4_K_M.gguf")
    );
    assert_eq!(
        assets[0].digest.as_deref(),
        Some("sha256:6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83")
    );
}

#[test]
fn the_file_that_suits_the_device_is_the_one_to_install() {
    let (site, source, device) = on("linux-x64-arch", 16);
    let catalog = crate::Catalog::new(device, site, crate::index::Index::default());
    let release = catalog.resolve_release(&source.releases(LLAMA).unwrap()[0]);
    let first = &release.options[0];
    assert_eq!(first.asset.name, "Llama-3.2-1B-Instruct-Q8_0.gguf");
    assert_eq!(first.plan.action, crate::plan::Action::AiModel);
    assert_eq!(first.info.label(), "AI model");
    assert!(first.plan.steps.iter().any(|step| step.contains("Jan")));
    // The one in two files is told of, with why it is not offered.
    assert_eq!(release.hidden.len(), 1);
    assert!(release.hidden[0].reason.contains("several files"), "{:?}", release.hidden);
}

#[test]
fn nothing_says_that_what_is_written_never_leaves_the_device() {
    // Jan searches the web unless it is told not to: that is said, and how to stop it.
    let (_, source, device) = on("linux-x64-arch", 16);
    let site = crate::Catalog::new(device, on("linux-x64-arch", 16).0, crate::index::Index::default());
    let steps = site.resolve_release(&source.releases(LLAMA).unwrap()[0]).options[0].plan.steps.join("\n");
    assert!(steps.contains("Jan may search the web, and run commands") && steps.contains("switch both off"), "{steps}");
    assert!(!steps.contains("stays on it"), "{steps}");
}

#[test]
fn on_a_phone_pocketpal_is_opened_on_the_model() {
    let (site, source, device) = on("android-arm64", 8);
    assert!(source.available_on(&device));
    let catalog = crate::Catalog::new(device, site, crate::index::Index::default());
    let release = catalog.resolve_release(&source.releases(LLAMA).unwrap()[0]);
    let first = &release.options[0];
    assert_eq!(
        first.asset.url,
        "pocketpal://hub/run?repo_id=bartowski%2FLlama-3.2-1B-Instruct-GGUF&filename=Llama-3.2-1B-Instruct-Q8_0.gguf&source=hf"
    );
    assert_eq!(first.plan.action, crate::plan::Action::OpenStore);
    // PocketPal AI fetches it: nothing of it is checked here, so nothing says it is.
    assert_eq!(first.asset.digest, None);
}

#[test]
fn a_device_no_app_for_models_can_be_set_up_on_has_none() {
    for (name, wanted) in [
        ("linux-x64-arch", Some(Runner::Jan)),
        ("linux-tv", Some(Runner::Jan)),
        ("steam-deck", Some(Runner::Jan)),
        ("windows-arm64", Some(Runner::Jan)),
        ("macos-arm64", Some(Runner::Jan)),
        ("android-arm64", Some(Runner::PocketPal)),
        ("linux-arm64-debian", None),
        ("ubuntu-touch", None),
        ("android-tv", None),
        ("android-arm32", None),
        ("ios", None),
    ] {
        assert_eq!(runner(&Platform::preset(name).unwrap()), wanted, "{name}");
    }
}

#[test]
fn without_flatpak_a_model_that_would_fit_waits_for_it() {
    let (site, source, mut device) = on("linux-x64-arch", 16);
    device.linux.as_mut().unwrap().flatpak = false;
    let catalog = crate::Catalog::new(device, site, crate::index::Index::default());
    let release = catalog.resolve_release(&source.releases(LLAMA).unwrap()[0]);
    assert!(release.options.is_empty());
    assert!(release.hidden.iter().any(|file| file.reason == crate::compat::NO_FLATPAK));
}

#[test]
fn a_models_own_terms_are_agreed_to_and_an_open_licence_is_not_asked_about() {
    let (_, source, _) = on("linux-x64-arch", 16);
    let llama = source.summary(LLAMA).unwrap();
    assert_eq!(llama.license.as_deref(), Some("Llama 3.2 Community License"));
    assert_eq!(llama.agreements.len(), 1);
    assert_eq!(llama.agreements[0].url, format!("https://huggingface.co/{LLAMA}"));
    assert_eq!(llama.author, "Meta");
    let qwen = &source.browse("ai", None, 10).unwrap().apps[0];
    assert_eq!(qwen.license.as_deref(), Some("Apache-2.0"));
    assert!(qwen.agreements.is_empty());

    assert_eq!(allows("Apache-2.0"), Allows::Anything);
    assert_eq!(allows("MIT"), Allows::Anything);
    assert_eq!(allows("CC-BY-4.0"), Allows::Anything);
    assert_eq!(allows("CC-BY-NC-4.0"), Allows::NotForMoney);
    assert_eq!(allows("Gemma Terms of Use"), Allows::ItsOwn);
    assert_eq!(allows(""), Allows::ItsOwn);
}

#[test]
fn what_a_model_is_about_is_read_without_the_lines_for_machines() {
    let (_, source, _) = on("linux-x64-arch", 16);
    // (Its maker's own page is closed to those without an account: the copy's is shown.)
    assert_eq!(source.about(LLAMA).unwrap().as_deref(), Some("# Llama\n\nWords."));
    assert_eq!(described("No head.\n"), "No head.");
}

#[test]
fn names_are_said_as_people_say_them() {
    for (id, said) in [
        ("Llama-3.2-1B-Instruct-GGUF", "Llama 3.2 1B Instruct"),
        ("gemma-3-1b-it-GGUF", "Gemma 3 1B Instruct"),
        ("gpt-oss-20b-GGUF", "GPT oss 20B"),
        ("Qwen3-30B-A3B_GGUF", "Qwen3 30B A3B"),
        ("Llama-3.2-1B-Instruct-Q4_K_M-GGUF", "Llama 3.2 1B Instruct"),
        ("gpt-oss-20b-VietMind-i1-GGUF", "GPT oss 20B VietMind"),
        ("GGUF", "GGUF"),
    ] {
        assert_eq!(readable(id), said);
    }
}

#[test]
fn a_models_size_is_its_names_where_its_file_says_less() {
    let of = |id: &str, total: u64| {
        let model: Model = serde_json::from_str(&listed(id, 1, total, "")).unwrap();
        model.numbers()
    };
    assert_eq!(of("a/Qwen4-35B-A3B-GGUF", 49_909_760), Some(35_000_000_000));
    assert_eq!(of("a/gemma-4-E4B-it-GGUF", 7_518_069_290), Some(7_518_069_290));
    assert_eq!(of("a/SmolLM-360M-GGUF", 0), Some(360_000_000));
    assert_eq!(of("a/Something-GGUF", 0), None);
}

#[test]
fn links_people_paste_lead_to_a_model_and_nothing_else_there_does() {
    let id = |text: &str| AppId::from_user_input(text).map(|id| id.to_string());
    let model = Some(format!("hf:{LLAMA}"));
    assert_eq!(id(&format!("https://huggingface.co/{LLAMA}")), model);
    assert_eq!(id(&format!("huggingface.co/{LLAMA}/blob/main/README.md?x=1")), model);
    assert_eq!(id(&format!("https://hf.co/{LLAMA}")), model);
    assert_eq!(id(&format!("hf:{LLAMA}")), model);
    assert_eq!(id("https://huggingface.co/datasets/someone/words"), None);
    assert_eq!(id("https://huggingface.co/docs/hub"), None);
    assert_eq!(id("https://huggingface.co/openai"), None);
}

#[test]
fn a_model_is_never_taken_for_an_app_of_the_same_name() {
    let model = AppSummary::new(AppId::new(SourceKind::HuggingFace, "someone/Falcon"), "Falcon");
    let app = AppSummary::new(AppId::new(SourceKind::Flathub, "org.kde.falkon"), "Falcon");
    assert!(!crate::merge::same_app(&model, &app));
}
