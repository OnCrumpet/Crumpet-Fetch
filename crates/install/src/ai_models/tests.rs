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

#[test]
fn a_folder_of_the_persons_own_keeps_what_is_in_it() {
    let at = Folder::new("own");
    let listed = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    // What they added to a model from here stays when that goes, or is installed again.
    let added = listed.with_file_name("mmproj.gguf");
    std::fs::write(&added, "added").unwrap();
    assert!(remove(&listed) && !listed.with_file_name("model.gguf").exists() && !is_ours(&listed));
    assert_eq!(std::fs::read(&added).unwrap(), b"added");
    assert!(put(&at.jan(), &llama(), "ab12", &at.0.join("never fetched")).is_err() && added.is_file());
    assert_eq!(put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap(), listed);

    // A model of theirs in a folder of the very name: the one from here goes beside it.
    std::fs::remove_file(listed.with_file_name(".crumpet")).unwrap();
    std::fs::write(&listed, "name: theirs\n").unwrap();
    let beside = put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap();
    assert!(beside != listed && is_model(&beside) && is_ours(&beside) && !is_ours(&listed));
    assert_eq!(std::fs::read_to_string(&listed).unwrap(), "name: theirs\n");
    let place = beside.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
    assert!(std::fs::read_to_string(&beside).unwrap().contains(&format!("/{place}/model.gguf")));
    assert_eq!(put(&at.jan(), &llama(), "ab12", &at.fetched()).unwrap(), beside, "again, in its own place");
}

/// What a site gives: a small model, whatever is asked for. How often, and where to.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Site(std::sync::Mutex<Vec<PathBuf>>);
#[cfg(target_os = "linux")]
impl crumpet_fetch::http::Http for Site {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, _: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.0.lock().unwrap().push(to.to_path_buf());
        std::fs::create_dir_all(to.parent().unwrap())?;
        std::fs::write(to, b"GGUF.")?;
        Ok(small_sum())
    }
}
#[cfg(target_os = "linux")]
fn small_sum() -> String {
    use sha2::{Digest, Sha256};
    crumpet_fetch::http::hex(&Sha256::digest(b"GGUF."))
}
#[cfg(target_os = "linux")]
impl Site {
    fn install(&self, model: &Asset, dirs: &Dirs) -> Result<crate::install::Outcome> {
        use crumpet_fetch::plan::{Action, InstallPlan};
        let plan = InstallPlan { action: Action::AiModel, verb: "Install".into(), steps: Vec::new(), command: None };
        crate::install::execute(&plan, model, self, dirs, &|_| unreachable!(), &mut |_, _| true)
    }
    /// The same as a client does it: installed over what the library has, and written there.
    fn install_into(&self, library: &mut crumpet_fetch::library::Library, model: &Asset, dirs: &Dirs) -> PathBuf {
        use crate::install::finish::{finish, Done, Step};
        use crumpet_fetch::model::{AppId, AppSummary};
        let summary = AppSummary::new(AppId::parse(&format!("hf:{MODEL}")).unwrap(), "Llama");
        let outcome = self.install(model, dirs).unwrap();
        let mut finished = finish(Done {
            summary: &summary,
            name: "Llama",
            version: "1",
            label: "",
            file_name: &model.name,
            outcome: &outcome,
            before: library.library.first(),
            is_bilby: false,
            kept_at: None,
            seen: None,
            offered: None,
            now: 1,
        });
        for step in &finished.steps {
            let Step::RemoveOld(old) = step else { panic!("{step:?}") };
            crate::install::replace_old(dirs, library, &mut finished.entry, old);
        }
        library.record_install(finished.entry);
        outcome.file.unwrap()
    }
}
/// Folders of a test's own, with a Jan or without one.
#[cfg(target_os = "linux")]
fn dirs_in(at: &Folder, with_jan: bool) -> Dirs {
    let mut dirs = Dirs::for_current_user();
    dirs.flatpak_roots = Vec::new();
    dirs.programs = vec![at.0.join("bin")];
    dirs.menu = at.0.join("share/applications");
    dirs.cache = at.0.join("cache");
    dirs.downloads = at.0.join("Downloads");
    dirs.applications = at.0.join("Applications");
    if with_jan {
        std::fs::create_dir_all(at.0.join("bin")).unwrap();
        std::fs::write(at.0.join("bin/Jan-Desktop"), "").unwrap();
    }
    dirs
}
/// The person has Jan keep its data there.
#[cfg(target_os = "linux")]
fn move_data(at: &Folder, to: &Path) {
    std::fs::create_dir_all(at.0.join("share/Jan")).unwrap();
    let settings = serde_json::json!({ "data_folder": to }).to_string();
    std::fs::write(at.0.join("share/Jan/settings.json"), settings).unwrap();
}
/// Something in the place of a model's file that cannot be removed as a file, as one that a
/// program has open on Windows.
#[cfg(target_os = "linux")]
fn hold(listed: &Path) {
    std::fs::remove_file(listed.with_file_name("model.gguf")).unwrap();
    std::fs::create_dir(listed.with_file_name("model.gguf")).unwrap();
}
#[cfg(target_os = "linux")]
fn let_go(listed: &Path) {
    std::fs::remove_dir(listed.with_file_name("model.gguf")).unwrap();
    std::fs::write(listed.with_file_name("model.gguf"), "GGUF.").unwrap();
}

/// The folder Jan's data is in may be named in two ways: the model just installed is then not
/// the one before it.
#[cfg(target_os = "linux")]
#[test]
fn a_model_reached_by_another_path_is_not_taken_for_an_old_one() {
    let at = Folder::new("link");
    let dirs = dirs_in(&at, true);
    let model = Asset { digest: Some(format!("sha256:{}", small_sum())), ..llama() };
    let (site, mut library) = (Site::default(), crumpet_fetch::library::Library::default());
    std::fs::create_dir_all(at.0.join("disk")).unwrap();
    std::os::unix::fs::symlink(at.0.join("disk"), at.0.join("link")).unwrap();
    move_data(&at, &at.0.join("link"));
    let first = site.install_into(&mut library, &model, &dirs);
    move_data(&at, &at.0.join("disk"));
    let again = site.install_into(&mut library, &model, &dirs);
    assert!(first != again && is_ours(&again) && again.is_file());
    assert!(library.library[0].left_behind.is_empty());
    // Nor is it cleared away where the library still knows the other name.
    library.library[0].left_behind = vec![first.display().to_string()];
    assert!(crate::install::clear_left_behind(&dirs, &library, None).is_empty() && is_ours(&again));
    let entry = library.library.remove(0);
    assert_eq!(placed_for(&dirs, &entry).len(), 2);
    assert!(crate::install::remove_app(&dirs, &library, &entry) && !again.exists());
}

/// Jan leaves its data where it was as it copies it to where the person wants it: the model
/// that another takes the place of is in both, and goes from both.
#[cfg(target_os = "linux")]
#[test]
fn an_old_model_goes_from_everywhere_jan_has_it() {
    let at = Folder::new("both");
    let dirs = dirs_in(&at, true);
    let old = Asset { digest: Some(format!("sha256:{}", small_sum())), ..llama() };
    let new = Asset { name: "Llama-3.2-1B-Instruct-Q4_K_M.gguf".into(), ..old.clone() };
    let models = at.0.join("share/Jan/data/llamacpp/models");
    let disk = at.0.join("disk");
    // Installed, and then moved. Gives where it was, and where it is.
    let moved = |site: &Site, library: &mut crumpet_fetch::library::Library| {
        let _ = std::fs::remove_file(at.0.join("share/Jan/settings.json"));
        let was = site.install_into(library, &old, &dirs);
        let now = disk.join("llamacpp/models").join(was.strip_prefix(&models).unwrap());
        std::fs::create_dir_all(now.parent().unwrap()).unwrap();
        for file in std::fs::read_dir(was.parent().unwrap()).unwrap().flatten() {
            std::fs::copy(file.path(), now.with_file_name(file.file_name())).unwrap();
        }
        move_data(&at, &disk);
        assert!(is_ours(&was) && is_ours(&now));
        (was, now)
    };
    let site = Site::default();

    let mut library = crumpet_fetch::library::Library::default();
    let (was, now) = moved(&site, &mut library);
    let other = site.install_into(&mut library, &new, &dirs);
    assert!(other.starts_with(&disk) && is_ours(&other) && !was.exists() && !now.exists());
    assert!(library.library[0].left_behind.is_empty());
    assert!(crate::install::remove_app(&dirs, &Default::default(), &library.library[0]) && !other.exists());

    // Jan has the one it uses open: that one is remembered, though the library never named it.
    let mut library = crumpet_fetch::library::Library::default();
    let (was, now) = moved(&site, &mut library);
    hold(&now);
    let other = site.install_into(&mut library, &new, &dirs);
    assert!(!was.exists() && is_ours(&now) && is_ours(&other));
    assert_eq!(library.library[0].left_behind, [now.display().to_string()]);
    // The app removed right then: it stays, with what is still here.
    let entry = library.library[0].clone();
    crate::install::remove_app(&dirs, &Default::default(), &entry);
    assert!(!other.exists() && still_here(&dirs, &entry));
    // And tried again it goes.
    let_go(&now);
    assert!(crate::install::remove_app(&dirs, &Default::default(), &entry) && !now.exists());

    // The library remembers one by where it was before Jan's data moved.
    let mut library = crumpet_fetch::library::Library::default();
    let (was, now) = moved(&site, &mut library);
    let other = site.install_into(&mut library, &Asset { url: old.url.replace("1B", "3B"), ..new }, &dirs);
    std::fs::create_dir_all(now.parent().unwrap()).unwrap();
    for (name, holds) in [("model.yml", ""), ("model.gguf", "GGUF."), (".crumpet", "")] {
        std::fs::write(now.with_file_name(name), holds).unwrap();
    }
    library.library[0].left_behind = vec![was.display().to_string()];
    hold(&now);
    assert!(crate::install::clear_left_behind(&dirs, &library, None).is_empty(), "not forgotten while it is there");
    let_go(&now);
    assert_eq!(crate::install::clear_left_behind(&dirs, &library, None), [was.display().to_string()]);
    assert!(!now.exists() && is_ours(&other));
}

/// The same model, left behind in Jan's first folder and since moved with the rest to a
/// third: the one Jan has there now is not the one left behind.
#[cfg(target_os = "linux")]
#[test]
fn the_model_jan_has_now_is_not_the_one_left_behind() {
    let at = Folder::new("twice");
    let dirs = dirs_in(&at, true);
    let model = Asset { digest: Some(format!("sha256:{}", small_sum())), ..llama() };
    let (site, mut library) = (Site::default(), crumpet_fetch::library::Library::default());
    let first = site.install_into(&mut library, &model, &dirs);
    hold(&first);
    move_data(&at, &at.0.join("second"));
    let second = site.install_into(&mut library, &model, &dirs);
    assert_eq!(library.library[0].left_behind, [first.display().to_string()]);
    let third = at.0.join("third").join(second.strip_prefix(at.0.join("second")).unwrap());
    std::fs::create_dir_all(third.parent().unwrap()).unwrap();
    for file in std::fs::read_dir(second.parent().unwrap()).unwrap().flatten() {
        std::fs::copy(file.path(), third.with_file_name(file.file_name())).unwrap();
    }
    move_data(&at, &at.0.join("third"));
    crate::install::clear_left_behind(&dirs, &library, None);
    assert!(is_ours(&third) && is_ours(&second));
    // Moved back to where it was at first: what is there is then the one Jan has.
    let_go(&first);
    std::fs::remove_file(at.0.join("share/Jan/settings.json")).unwrap();
    crate::install::clear_left_behind(&dirs, &library, None);
    assert!(is_ours(&first));
    // With the app they all go but the one in a place nothing names any more.
    assert!(crate::install::remove_app(&dirs, &Default::default(), &library.library[0]));
    assert!(!first.exists() && !second.exists());
}

/// The whole way: fetched, checked, put into the Jan that is here, opened and removed.
#[cfg(target_os = "linux")]
#[test]
fn a_model_is_installed_opened_and_removed_as_an_app_is() {
    use crumpet_fetch::told::Action;
    let at = Folder::new("whole");
    let dirs = dirs_in(&at, false);
    let site = Site::default();
    let install = |model: &Asset| site.install(model, &dirs);
    let fetched = || site.0.lock().unwrap().len();
    let sum = small_sum();
    let right = Asset { digest: Some(format!("sha256:{sum}")), ..llama() };

    let missing = install(&right).unwrap_err().told("Llama");
    assert!(matches!(&missing.action, Action::InstallFirst(first) if first.name == "Jan"), "{missing:?}");
    assert_eq!(fetched(), 0, "without Jan nothing is fetched");
    dirs_in(&at, true);
    for name in ["\u{5343}\u{95ee}.gguf".to_string(), format!("{}.gguf", "a".repeat(200))] {
        assert!(install(&Asset { name, ..right.clone() }).is_err() && fetched() == 0, "nor what has no place there");
    }
    assert!(install(&Asset { digest: None, ..llama() }).is_err() && fetched() == 0, "nor what nobody vouches for");
    let models = at.0.join("share/Jan/data/llamacpp/models");
    assert!(install(&Asset { digest: Some(format!("sha256:{}", "0".repeat(64))), ..llama() }).is_err());
    assert!(!models.exists(), "one that is not what it should be never reaches Jan");

    let done = install(&right).unwrap();
    // (Not in the downloads folder, where other programs may write.)
    let parcels = site.0.lock().unwrap().clone();
    assert!(parcels.iter().all(|to| to.starts_with(at.0.join("cache/models"))), "{parcels:?}");
    let listed = done.file.unwrap();
    assert!(done.store_managed && listed.starts_with(&models) && is_ours(&listed));
    assert_eq!(opener(&dirs).unwrap().0, at.0.join("bin/Jan-Desktop"));
    // (A device only made up to be of another kind has none of what is here.)
    let device = |name: &str| crumpet_fetch::platform::Platform::preset(name).unwrap();
    assert!(Jan::on(&device("linux-x64-arch"), &dirs).is_some() && Jan::on(&device("windows-x64"), &dirs).is_none());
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
    move_data(&at, &disk);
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
    hold(&old);
    crate::install::replace_old(&dirs, &library, &mut entry, &old);
    assert_eq!(entry.left_behind, [old.display().to_string()]);
    let mut library = library;
    library.library.push(entry.clone());
    assert!(crate::install::clear_left_behind(&dirs, &library, None).is_empty() && is_ours(&old));
    let_go(&old);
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
