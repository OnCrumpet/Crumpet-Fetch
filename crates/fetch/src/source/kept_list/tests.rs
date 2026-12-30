use super::*;
use std::sync::atomic::AtomicUsize;

/// A folder of a test's own, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-kept-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A server with one list at each address, that can be told to answer nothing.
struct Server {
    asked: AtomicUsize,
    away: AtomicBool,
    text: Mutex<String>,
}

impl Server {
    fn new(text: &str) -> Arc<Server> {
        Arc::new(Server { asked: AtomicUsize::new(0), away: AtomicBool::new(false), text: Mutex::new(text.into()) })
    }
}

impl Http for Server {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.away.load(Ordering::SeqCst) {
            return Err(Error::Network("no connection".into()));
        }
        std::fs::write(dest, self.text.lock().unwrap().as_str())?;
        Ok(String::new())
    }
}

/// Reads one item from each line, with the part's name before it.
fn lines(part: &str, fetched: &Path) -> Result<Vec<String>> {
    Ok(std::fs::read_to_string(fetched)?.lines().map(|line| format!("{part}/{line}")).collect())
}

fn list(server: &Arc<Server>, dir: &Path) -> KeptList<String> {
    let parts = ["one", "two"].map(|name| Part { name, url: format!("https://lists.example/{name}") });
    KeptList::new(server.clone(), dir.to_path_buf(), parts.to_vec(), lines)
}

fn make_old(dir: &Path) {
    let long_ago = SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60);
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        std::fs::File::options().write(true).open(file.path()).unwrap().set_modified(long_ago).unwrap();
    }
}

fn wait_for(so: impl Fn() -> bool) {
    for _ in 0..500 {
        if so() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("it did not come");
}

#[test]
fn a_search_does_not_wait_for_a_list_that_was_never_fetched() {
    let (server, dir) = (Server::new("lamps"), folder("first"));
    let list = list(&server, &dir);
    assert!(list.at_hand().is_none() && !list.is_whole());
    // It is fetched meanwhile, once, and is there for the next search.
    wait_for(|| list.is_whole() && list.is_read());
    assert_eq!(*list.at_hand().unwrap(), ["one/lamps", "two/lamps"]);
    assert_eq!(server.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn a_list_is_fetched_once_a_day_and_kept_when_a_newer_one_cannot_be_had() {
    let (server, dir) = (Server::new("lamps"), folder("daily"));
    assert_eq!(list(&server, &dir).all().unwrap().len(), 2);
    // Another start of Crumpet the same day asks nobody.
    assert_eq!(list(&server, &dir).all().unwrap().len(), 2);
    assert_eq!(server.asked.load(Ordering::SeqCst), 2);

    // Days later the server is away: the copy from before is what there is.
    make_old(&dir);
    server.away.store(true, Ordering::SeqCst);
    let later = list(&server, &dir);
    assert_eq!(*later.at_hand().unwrap(), ["one/lamps", "two/lamps"]);
    wait_for(|| server.asked.load(Ordering::SeqCst) == 4);
    assert_eq!(later.all().unwrap().len(), 2);
    // And it is not asked again by every search.
    assert_eq!(server.asked.load(Ordering::SeqCst), 4);

    // It is back, with more.
    server.away.store(false, Ordering::SeqCst);
    *server.text.lock().unwrap() = "lamps\nboats".into();
    let again = list(&server, &dir);
    assert!(again.at_hand().is_some());
    wait_for(|| again.at_hand().is_some_and(|items| items.len() == 4));
}

#[test]
fn an_empty_answer_does_not_empty_the_list() {
    let (server, dir) = (Server::new("lamps"), folder("empty"));
    assert_eq!(list(&server, &dir).all().unwrap().len(), 2);
    make_old(&dir);
    *server.text.lock().unwrap() = String::new();
    let later = list(&server, &dir);
    later.at_hand();
    wait_for(|| server.asked.load(Ordering::SeqCst) == 4);
    assert_eq!(later.all().unwrap().len(), 2);
}

#[test]
fn a_kept_list_that_was_cut_short_is_fetched_again() {
    let (server, dir) = (Server::new("lamps"), folder("short"));
    list(&server, &dir).all().unwrap();
    std::fs::write(dir.join("one.json"), "[\"one/la").unwrap();
    let later = list(&server, &dir);
    assert_eq!(*later.at_hand().unwrap(), ["two/lamps"], "what can be read is used");
    wait_for(|| later.at_hand().is_some_and(|items| items.len() == 2));
}

#[test]
fn a_name_that_was_typed_comes_before_one_that_holds_it() {
    let items = [
        ("VLC media player", "vlc", "Plays most files"),
        ("Clementine", "clementine", "A music player like vlc"),
        ("vlc-remote", "vlc-remote", "Controls it"),
        ("Notes", "notes", "Writes things down"),
    ];
    let found = |query: &str| -> Vec<&str> {
        best(&items, query, 9, |item| (item.0, item.1, item.2, 0)).iter().map(|item| item.0).collect()
    };
    assert_eq!(found("VLC"), ["VLC media player", "vlc-remote", "Clementine"]);
    assert_eq!(found("vlcremote"), ["vlc-remote"]);
    assert_eq!(found("media vlc"), ["VLC media player"]);
    assert_eq!(found("n"), [] as [&str; 0], "one letter is no search");
    assert_eq!(found("like"), ["Clementine"]);
}
