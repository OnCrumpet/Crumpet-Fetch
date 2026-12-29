use super::*;

const MODEL: &str = "bartowski/Llama-3.2-1B-Instruct-GGUF";

fn asset(url: &str, name: &str) -> Asset {
    Asset {
        name: name.to_string(),
        size: 5,
        url: url.to_string(),
        digest: None,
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
        Jan { own: self.0.join("Jan"), start: (PathBuf::from("jan"), Vec::new()) }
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
    // As Jan's own download names it, dots and all.
    let folder = models.join("bartowski/Llama-3_2-1B-Instruct-Q8_0");
    assert_eq!(listed, folder.join("model.yml"));
    assert_eq!(std::fs::read(folder.join("model.gguf")).unwrap(), b"GGUF.");
    assert_eq!(
        std::fs::read_to_string(&listed).unwrap(),
        "model_path: \"llamacpp/models/bartowski/Llama-3_2-1B-Instruct-Q8_0/model.gguf\"\n\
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

#[test]
fn a_model_the_person_got_in_jan_is_neither_written_over_nor_removed() {
    let at = Folder::new("theirs");
    let folder = at.0.join("Jan/data/llamacpp/models/bartowski/Llama-3_2-1B-Instruct-Q8_0");
    std::fs::create_dir_all(&folder).unwrap();
    let listed = folder.join("model.yml");
    std::fs::write(&listed, "name: theirs\n").unwrap();
    assert_eq!(already_theirs(&at.jan(), &llama()), Some(listed.clone()));
    assert!(put(&at.jan(), &llama(), "ab12", &at.fetched()).is_err());
    assert!(!remove(&listed));
    assert_eq!(std::fs::read_to_string(&listed).unwrap(), "name: theirs\n");
}

#[test]
fn jans_data_is_found_where_the_person_moved_it() {
    let at = Folder::new("moved");
    let elsewhere = at.0.join("big disk");
    std::fs::create_dir_all(at.0.join("Jan")).unwrap();
    let settings = serde_json::json!({ "data_folder": elsewhere });
    std::fs::write(at.0.join("Jan/settings.json"), settings.to_string()).unwrap();
    assert_eq!(at.jan().models(), elsewhere.join("llamacpp/models"));
    // What cannot be read, or names no place, leaves the usual one.
    for text in ["{", "{\"data_folder\": \"./data\"}"] {
        std::fs::write(at.0.join("Jan/settings.json"), text).unwrap();
        assert_eq!(at.jan().models(), at.0.join("Jan/data/llamacpp/models"));
    }
}

#[test]
fn jan_from_flathub_comes_before_a_program_of_its_name() {
    let at = Folder::new("here");
    let mut dirs = Dirs::for_current_user();
    dirs.flatpak_roots = vec![at.0.join("system"), at.0.join("own")];
    dirs.programs = vec![at.0.join("bin")];
    dirs.menu = at.0.join(".local/share/applications");
    assert_eq!(Jan::on_linux(&dirs, &at.0), None);

    std::fs::create_dir_all(at.0.join("bin")).unwrap();
    std::fs::write(at.0.join("bin/Jan-Desktop"), "").unwrap();
    let own = Jan::on_linux(&dirs, &at.0).unwrap();
    assert_eq!(own, Jan { own: at.0.join(".local/share/Jan"), start: (at.0.join("bin/Jan-Desktop"), vec![]) });

    std::fs::create_dir_all(at.0.join("own/app").join(JAN)).unwrap();
    let flathubs = Jan::on_linux(&dirs, &at.0).unwrap();
    assert_eq!(flathubs.own, at.0.join(".var/app/ai.jan.Jan/data/Jan"));
    assert_eq!(flathubs.start, (dirs.flatpak.clone(), vec!["run".into(), JAN.into()]));
}

#[test]
fn no_name_leads_out_of_jans_folder() {
    let at = |url: &str, name: &str| name_in_jan(&asset(url, name));
    let from = format!("https://huggingface.co/{MODEL}/resolve/0/x");
    assert_eq!(at(&from, "../../x.gguf"), Some(("bartowski".into(), "____x".into())));
    assert_eq!(at(&from, ".gguf"), None);
    assert_eq!(at(&from, "model.bin"), None);
    assert_eq!(at("https://huggingface.co/../x/resolve/0/x", "x.gguf"), None);
    assert_eq!(at("https://example.org/a/b/resolve/0/x", "x.gguf"), None);
    for path in ["/home/a/model.yml", "/a/llamacpp/models/b/c/model.gguf", "/a/llamacpp/other/b/c/model.yml"] {
        assert!(!is_model(Path::new(path)), "{path}");
    }
}
