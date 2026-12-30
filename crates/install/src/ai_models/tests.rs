use super::*;

const MODEL: &str = "bartowski/Llama-3.2-1B-Instruct-GGUF";

fn asset(url: &str, name: &str) -> Asset {
    Asset {
        name: name.to_string(),
        size: 5,
        url: url.to_string(),
        digest: Some("sha256:ab12".to_string()),
        info: None,
        adds_source: None,
        classic: false,
    }
}

fn llama() -> Asset {
    let name = "Llama-3.2-1B-Instruct-Q8_0.gguf";
    asset(&format!("https://huggingface.co/{MODEL}/resolve/0000/{name}"), name)
}

/// A folder of a test's own, which goes with it.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("crumpet-models-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    fn jan(&self) -> Jan {
        Jan { own: self.0.join("Jan"), start: (PathBuf::from("jan"), Vec::new()), made: None }
    }
    fn fetched(&self) -> PathBuf {
        let file = self.0.join("fetched");
        std::fs::write(&file, b"GGUF.").unwrap();
        file
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_model_is_put_where_jan_looks_and_removed_again() {
    let at = Folder::new("put");
    let listed = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    let models = at.0.join("Jan/data/llamacpp/models");
    let folder = models.join("bartowski/Llama-3_2-1B-Instruct-GGUF_Llama-3_2-1B-Instruct-Q8_0");
    assert_eq!(listed, folder.join("model.yml"));
    assert_eq!(std::fs::read(folder.join("model.gguf")).unwrap(), b"GGUF.");
    assert_eq!(
        std::fs::read_to_string(&listed).unwrap(),
        "model_path: \"llamacpp/models/bartowski/Llama-3_2-1B-Instruct-GGUF_Llama-3_2-1B-Instruct-Q8_0/model.gguf\"\n\
         name: \"Llama 3.2 1B Instruct\"\nsize_bytes: 5\nmodel_sha256: \"ab12\"\nmodel_size_bytes: 5\n"
    );
    assert!(!at.0.join("fetched").exists());
    assert!(is_model(&listed));
    assert_eq!(size_of(&listed), 5);
    // Installed again, it takes its own place.
    assert_eq!(put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap(), listed);

    assert!(remove(&listed));
    assert!(!models.join("bartowski").exists() && models.exists());
    assert!(!remove(&listed), "nothing is there to remove any more");
}

/// Jan's own download of the same file, as Jan leaves it.
fn from_jan(at: &Folder, sum: &str) -> PathBuf {
    let folder = at.0.join("Jan/data/llamacpp/models/bartowski/Llama-3_2-1B-Instruct-Q8_0");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("model.gguf"), "theirs").unwrap();
    std::fs::write(folder.join("model.yml"), format!("name: theirs\nmodel_sha256: {sum}\n")).unwrap();
    folder.join("model.yml")
}

#[test]
fn a_model_the_person_got_in_jan_is_neither_written_over_nor_removed() {
    let at = Folder::new("theirs");
    let listed = from_jan(&at, "AB12");
    assert_eq!(already_theirs(&at.jan(), &llama()), Some(listed.clone()));
    assert!(!is_ours(&listed) && !remove(&listed) && listed.is_file());

    // Another model whose file is called the same is not this one, and is left alone.
    let other = from_jan(&at, "cd34");
    assert_eq!(already_theirs(&at.jan(), &llama()), None);
    let placed = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    assert!(placed != other && is_ours(&placed));
    assert_eq!(std::fs::read(other.with_file_name("model.gguf")).unwrap(), b"theirs");
    assert!(remove(&placed) && other.is_file());
}

#[test]
fn two_models_whose_files_are_called_the_same_lie_side_by_side() {
    let at = Folder::new("two");
    let one = asset(
        "https://huggingface.co/openbmb/MiniCPM-V-2_6-gguf/resolve/0/ggml-model-Q4_0.gguf",
        "ggml-model-Q4_0.gguf",
    );
    let two = asset(
        "https://huggingface.co/openbmb/MiniCPM-o-2_6-gguf/resolve/0/ggml-model-Q4_0.gguf",
        "ggml-model-Q4_0.gguf",
    );
    let one = put(&at.jan(), &one, "ab12", &at.fetched()).unwrap();
    let two = put(&at.jan(), &two, "cd34", &at.fetched()).unwrap();
    assert!(is_ours(&one) && is_ours(&two) && one != two);
    assert!(remove(&one) && is_ours(&two));
}

/// A model that works is not lost to a second install that does not.
#[test]
fn a_model_stays_as_it_was_until_the_new_one_is_whole() {
    let at = Folder::new("again");
    let listed = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    let own = listed.with_file_name("model.gguf");
    assert!(put(&at.jan(), &llama(), "cd34", &at.0.join("never fetched")).is_err());
    assert!(is_ours(&listed) && listed.is_file());
    assert!(std::fs::read_to_string(&listed).unwrap().contains("ab12"));

    // What the person set for it in Jan stays with the same model, and what a copy that was
    // cut off left goes.
    // (As Jan writes it once it has read it.)
    let set = "name: Llama\nmodel_path: x\nmodel_sha256: ab12\nembedding: false\nctx_len: 8192\n".to_string();
    std::fs::write(&listed, &set).unwrap();
    let left = listed.with_file_name(".model.gguf.7.coming");
    std::fs::write(&left, "half").unwrap();
    std::fs::write(&own, "broken").unwrap();
    assert_eq!(put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap(), listed);
    assert_eq!(std::fs::read_to_string(&listed).unwrap(), set);
    assert_eq!(std::fs::read(&own).unwrap(), b"GGUF.");
    assert!(!left.exists());

    // The first install of one that fails leaves nothing.
    assert!(remove(&listed));
    assert!(put(&at.jan(), &llama(), "ab12", &at.0.join("never fetched")).is_err());
    assert!(!at.0.join("Jan/data/llamacpp/models/bartowski").exists());
}

/// Said by who removes it: a model that would not go is still there, whole.
#[test]
fn a_model_that_cannot_be_removed_stays_whole() {
    let at = Folder::new("stays");
    let listed = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    // (A folder in the file's place, which cannot be removed as a file: as one that is open
    // on Windows. Root may remove any file, so rights would test nothing.)
    let own = listed.with_file_name("model.gguf");
    std::fs::remove_file(&own).unwrap();
    std::fs::create_dir(&own).unwrap();
    assert!(!remove(&listed));
    assert!(listed.is_file() && own.exists() && is_ours(&listed), "it is still here, and is still said to be");
}

#[test]
fn jans_data_is_found_where_the_person_moved_it() {
    let at = Folder::new("moved");
    let elsewhere = at.0.join("big disk");
    std::fs::create_dir_all(at.0.join("Jan")).unwrap();
    let settings = serde_json::json!({ "data_folder": elsewhere });
    std::fs::write(at.0.join("Jan/settings.json"), settings.to_string()).unwrap();
    assert_eq!(models(&at.jan()), elsewhere.join("llamacpp/models"));
    // What cannot be read, or names no place, leaves the usual one.
    for text in ["{", "{\"data_folder\": \"./data\"}"] {
        std::fs::write(at.0.join("Jan/settings.json"), text).unwrap();
        assert_eq!(models(&at.jan()), at.0.join("Jan/data/llamacpp/models"));
    }
}

#[test]
fn no_name_leads_out_of_jans_folder() {
    let at = |url: &str, name: &str| names(&asset(url, name)).map(|names| (names.owner, names.ours));
    let from = format!("https://huggingface.co/{MODEL}/resolve/0/x");
    assert_eq!(at(&from, "../../x.gguf"), Some(("bartowski".into(), "Llama-3_2-1B-Instruct-GGUF_____x".into())));
    assert_eq!(at(&from, ".gguf"), None);
    assert_eq!(at(&from, "model.bin"), None);
    assert_eq!(at("https://huggingface.co/../x/resolve/0/x", "x.gguf"), None);
    assert_eq!(at("https://example.org/a/b/resolve/0/x", "x.gguf"), None);
    for path in ["/home/a/model.yml", "/a/llamacpp/models/b/c/model.gguf", "/a/llamacpp/other/b/c/model.yml"] {
        assert!(!is_model(Path::new(path)), "{path}");
    }
}

/// The whole way: fetched, checked, put into the Jan that is here, opened and removed.
#[cfg(target_os = "linux")]
#[test]
fn a_model_is_installed_opened_and_removed_as_an_app_is() {
    use crumpet_fetch::http::{hex, Http};
    use crumpet_fetch::plan::{Action, InstallPlan};
    use sha2::{Digest, Sha256};
    struct Site(std::sync::atomic::AtomicU32);
    impl Http for Site {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, _: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(to, b"GGUF.")?;
            Ok(hex(&Sha256::digest(b"GGUF.")))
        }
    }
    let at = Folder::new("whole");
    let mut dirs = Dirs::for_current_user();
    dirs.flatpak_roots = Vec::new();
    dirs.programs = vec![at.0.join("bin")];
    dirs.menu = at.0.join("share/applications");
    dirs.cache = at.0.join("cache");
    dirs.applications = at.0.join("Applications");
    let plan = InstallPlan { action: Action::AiModel, verb: "Install".into(), steps: Vec::new(), command: None };
    let site = Site(Default::default());
    let install =
        |model: &Asset| crate::install::execute(&plan, model, &site, &dirs, &|_| unreachable!(), &mut |_, _| true);
    let fetched = || site.0.load(std::sync::atomic::Ordering::SeqCst);
    let sum = hex(&Sha256::digest(b"GGUF."));
    let right = Asset { digest: Some(format!("sha256:{sum}")), ..llama() };

    assert!(install(&right).is_err() && fetched() == 0, "without Jan nothing is fetched");
    std::fs::create_dir_all(at.0.join("bin")).unwrap();
    std::fs::write(at.0.join("bin/Jan-Desktop"), "").unwrap();
    assert!(install(&Asset { digest: None, ..llama() }).is_err() && fetched() == 0, "nor what nobody vouches for");
    let models = at.0.join("share/Jan/data/llamacpp/models");
    assert!(install(&Asset { digest: Some(format!("sha256:{}", "0".repeat(64))), ..llama() }).is_err());
    assert!(!models.exists(), "one that is not what it should be never reaches Jan");

    let done = install(&right).unwrap();
    let listed = done.file.unwrap();
    assert!(done.store_managed && listed.starts_with(&models) && is_ours(&listed));
    assert_eq!(opener(&dirs).unwrap().0, at.0.join("bin/Jan-Desktop"));
    assert!(crate::install::remove_placed(&dirs, &listed) && !listed.exists());

    // The person had Jan move its data to a larger disk, which copies all of it and leaves
    // the old: the model opens, and removed it is gone from both.
    let listed = install(&right).unwrap().file.unwrap();
    let mut entry = InstalledApp::new(
        &crumpet_fetch::model::AppSummary::new(
            crumpet_fetch::model::AppId::parse(&format!("hf:{MODEL}")).unwrap(),
            "Llama",
        ),
        "1",
        "",
        "",
        1,
    );
    entry.store_managed = true;
    entry.path = Some(listed.display().to_string());
    let disk = at.0.join("disk");
    let now = disk.join("llamacpp/models").join(listed.strip_prefix(&models).unwrap());
    std::fs::create_dir_all(now.parent().unwrap()).unwrap();
    for file in std::fs::read_dir(listed.parent().unwrap()).unwrap().flatten() {
        std::fs::copy(file.path(), now.with_file_name(file.file_name())).unwrap();
    }
    let settings = at.0.join("share/Jan/settings.json");
    std::fs::write(&settings, serde_json::json!({ "data_folder": disk }).to_string()).unwrap();
    assert_eq!(find(&dirs, &listed), Some(listed.clone()));
    let library = crumpet_fetch::library::Library::default();
    assert!(still_here(&dirs, &entry) && crate::install::remove_app(&dirs, &library, &entry));
    assert!(!listed.exists() && !now.exists() && !still_here(&dirs, &entry));
    assert_eq!(find(&dirs, &listed), None);
    // The old folder thrown away by the person: it is found where it is now.
    let now = install(&right).unwrap().file.unwrap();
    assert!(now.starts_with(&disk));
    assert_eq!(find(&dirs, &listed), Some(now.clone()));
    assert!(crate::install::remove_app(&dirs, &library, &entry) && !now.exists());
    std::fs::remove_file(&settings).unwrap();

    // Another file of it takes its place while Jan has the old one open: that is remembered,
    // tried again, and goes at the latest with the app.
    let old = install(&right).unwrap().file.unwrap();
    let named = Asset { name: "Llama-3.2-1B-Instruct-Q4_K_M.gguf".into(), ..right.clone() };
    entry.path = Some(install(&named).unwrap().file.unwrap().display().to_string());
    let own = old.with_file_name("model.gguf");
    std::fs::remove_file(&own).unwrap();
    std::fs::create_dir(&own).unwrap();
    crate::install::replace_old(&dirs, &library, &mut entry, &old);
    assert_eq!(entry.left_behind, [old.display().to_string()]);
    let mut library = library;
    library.library.push(entry.clone());
    assert!(crate::install::clear_left_behind(&dirs, &library, None).is_empty() && is_ours(&old));
    std::fs::remove_dir(&own).unwrap();
    std::fs::write(&own, "GGUF.").unwrap();
    assert_eq!(crate::install::clear_left_behind(&dirs, &library, None), [old.display().to_string()]);
    assert!(!old.exists() && still_here(&dirs, &entry));
    assert!(crate::install::remove_app(&dirs, &Default::default(), &entry) && !still_here(&dirs, &entry));

    // One the person got in Jan: found there, not fetched, and theirs.
    let theirs = models.join("bartowski/Llama-3_2-1B-Instruct-Q8_0");
    std::fs::create_dir_all(&theirs).unwrap();
    std::fs::write(theirs.join("model.gguf"), "GGUF.").unwrap();
    std::fs::write(theirs.join("model.yml"), format!("model_sha256: {sum}\n")).unwrap();
    let before = fetched();
    let done = install(&right).unwrap();
    assert!(!done.store_managed && done.file == Some(theirs.join("model.yml")) && fetched() == before);
    assert!(!crate::install::remove_placed(&dirs, &theirs.join("model.yml")) && theirs.join("model.gguf").exists());

    std::fs::remove_file(at.0.join("bin/Jan-Desktop")).unwrap();
    assert!(opener(&dirs).is_err(), "Jan was taken away");
}
