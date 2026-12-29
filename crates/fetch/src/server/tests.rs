use super::*;

#[test]
fn an_address_is_https_or_on_the_persons_own_network() {
    assert_eq!(address(" https://copies.example.com/ ").as_deref(), Some("https://copies.example.com"));
    assert_eq!(address("copies.example.com").as_deref(), Some("https://copies.example.com"));
    assert_eq!(address("nas:8787").as_deref(), Some("http://nas:8787"));
    assert_eq!(address("http://192.168.1.4:8787").as_deref(), Some("http://192.168.1.4:8787"));
    for not in [
        "",
        "http://copies.example.com",
        "ftp://nas",
        "https://",
        "https://a b.example.com",
        "https://x.example.com/?a=",
        "https://me@x.example.com",
    ] {
        assert_eq!(address(not), None, "{not}");
    }
}

/// A folder of its own for one test, gone with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("crumpet-server-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }
    fn library(&self) -> PathBuf {
        self.0.join("library.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn nobody_is_asked_until_there_is_somebody_and_never_once_switched_off() {
    let folder = Folder::new("asked");
    let library = folder.library();
    assert_eq!(to_ask(&library), (!ADDRESS.is_empty()).then(|| ADDRESS.to_string()));
    assert!(!Choice::file(&library).exists(), "looking writes nothing");
    Choice::change(&library, |choice| choice.own = "nas:8787".into()).unwrap();
    assert_eq!(to_ask(&library).as_deref(), Some("http://nas:8787"));
    Choice::change(&library, |choice| choice.off = true).unwrap();
    assert_eq!(to_ask(&library), None);
    assert_eq!(Choice::read(&library).own, "nas:8787", "it is there again when switched on");
    Choice::change(&library, |choice| (choice.off, choice.own) = (false, "ftp://nas".into())).unwrap();
    assert_eq!(to_ask(&library), None, "an address that is none is not Crumpet's either");
    let own = |own: &str| Choice { own: own.into(), ..Choice::default() };
    assert_eq!(own("ftp://nas").address_or("https://crumpets.example"), None);
    assert_eq!(own("nas").address_or("https://crumpets.example").as_deref(), Some("http://nas"));
    assert_eq!(own(" ").address_or("https://crumpets.example").as_deref(), Some("https://crumpets.example"));
    assert_eq!(own(" ").address_or(""), None);
}

#[test]
fn a_choice_that_cannot_be_read_counts_as_off() {
    let folder = Folder::new("damaged");
    let library = folder.library();
    std::fs::write(Choice::file(&library), "{\"off\": tr").unwrap();
    assert!(Choice::read(&library).off);
    assert_eq!(to_ask(&library), None);
    Choice::change(&library, |choice| choice.off = true).unwrap();
    Choice::change(&library, |choice| (choice.off, choice.own) = (false, "nas".into())).unwrap();
    assert_eq!(to_ask(&library).as_deref(), Some("http://nas"));
    // What it said is not written over: it is beside it, under another name.
    let aside =
        std::fs::read_dir(&folder.0).unwrap().filter_map(|file| std::fs::read_to_string(file.ok()?.path()).ok());
    assert_eq!(aside.filter(|text| text == "{\"off\": tr").count(), 1);
}

/// A file that is there and cannot be opened (a folder stands in for one) is left as it is.
#[test]
fn a_choice_that_cannot_be_opened_is_not_written_over() {
    let folder = Folder::new("closed");
    let library = folder.library();
    std::fs::create_dir(Choice::file(&library)).unwrap();
    assert_eq!(to_ask(&library), None);
    assert!(Choice::change(&library, |choice| choice.own = "nas".into()).is_err());
    assert!(Choice::file(&library).is_dir());
}

#[test]
fn what_a_newer_app_wrote_is_kept_and_a_demonstration_has_its_own() {
    let folder = Folder::new("newer");
    let library = folder.library();
    std::fs::write(Choice::file(&library), r#"{"own":"nas","later":[1,2]}"#).unwrap();
    Choice::change(&library, |choice| choice.off = true).unwrap();
    let text = std::fs::read_to_string(Choice::file(&library)).unwrap();
    assert!(text.contains("later") && text.contains("nas"), "{text}");
    let demo = library.with_file_name("demo-library.json");
    assert_eq!(Choice::file(&demo).file_name().unwrap(), "demo-server.json");
    assert!(!Choice::read(&demo).off);
}
