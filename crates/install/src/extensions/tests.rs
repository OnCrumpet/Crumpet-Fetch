use super::*;
use crate::test_program::a_program;
use sha2::Digest;
use std::sync::atomic::{AtomicU32, Ordering};

/// The site, with one file.
struct Web(Vec<u8>, AtomicU32);

impl Http for Web {
    fn get(&self, url: &str) -> Result<String> {
        panic!("nothing is asked but the file: {url}")
    }
    fn download(&self, _: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        if !progress(self.0.len() as u64, None) {
            return Err(Error::Cancelled);
        }
        std::fs::write(dest, &self.0)?;
        Ok(sum(&self.0))
    }
}

fn sum(bytes: &[u8]) -> String {
    crumpet_fetch::http::hex(&sha2::Sha256::digest(bytes))
}

/// A device of its own for one test, gone when the test is over.
struct Device {
    root: PathBuf,
    dirs: Dirs,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn device(tag: &str) -> Device {
    let root = std::env::temp_dir().join(format!("crumpet-extensions-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut dirs = Dirs::for_current_user();
    dirs.config = root.join("config");
    dirs.cache = root.join("cache");
    dirs.programs = vec![root.join("bin")];
    dirs.flatpak = root.join("bin/flatpak");
    dirs.flatpak_roots = vec![root.join("flatpak")];
    std::fs::create_dir_all(root.join("bin")).unwrap();
    Device { root, dirs }
}

impl Device {
    fn copy(&self, extension: &Extension) -> AppCopy {
        copies(&self.dirs, Os::Linux, &extension.id).remove(0)
    }

    fn put(&self, extension: &Extension, file: &str) -> Result<Installed> {
        install(&Web(file.into(), AtomicU32::default()), &self.dirs, extension, &self.copy(extension), &mut |_, _| true)
    }

    /// What the app was started with, once for each time.
    fn told(&self) -> String {
        std::fs::read_to_string(self.root.join("bin/told")).unwrap_or_default()
    }

    fn told_why(&self, extension: &Extension, file: &str) -> Told {
        self.put(extension, file).unwrap_err().told("An add-on")
    }
}

/// As VSCodium's own command answers. The file's text is the version it is.
const EDITOR: &str = r#"#!/bin/sh
here=$(dirname "$0"); echo "$*" >> "$here/told"
echo "(node:7) [DEP0040] DeprecationWarning: The punycode module is deprecated." >&2
case "$1" in
--install-extension)
    if [ "$(cat "$2")" = broken ]; then
        echo "Error: End of central directory record signature not found." >&2
        echo "Failed Installing Extensions: $2" >&2
        exit 1
    fi
    printf 'editorconfig.editorconfig@0.18.2\nredhat.java@%s\n' "$(cat "$2")" > "$here/has" ;;
--list-extensions) cat "$here/has" 2>/dev/null; exit 0 ;;
--uninstall-extension)
    grep -qi "^$2@" "$here/has" || { echo "Extension '$2' is not installed." >&2; exit 1; }
    grep -vi "^$2@" "$here/has" > "$here/left"; mv "$here/left" "$here/has" ;;
esac
"#;

/// As Blender's command line answers, which ends well whatever happens.
const BLENDER: &str = r#"#!/bin/sh
here=$(dirname "$0"); echo "$*" >> "$here/told"
if [ "$1" = --version ]; then
    printf 'Blender %s LTS\n\tbuild date: 2026-07-15\n' "$(cat "$here/version")"; exit 0
fi
case "$3" in
repo-list)
    printf 'blender_org:\n    name: "extensions.blender.org"\n    directory: "%s"\n' "$here/site"
    printf '    url: "https://extensions.blender.org/api/v1/extensions/"\n    access_token: None\n'
    printf 'user_default:\n    name: "User Default"\n    directory: "%s"\n    source: "USER"\n' "$here/own" ;;
install-file)
    for file; do :; done
    if [ "$(cat "$file")" = broken ]; then echo "ERROR Error: not an archive"; exit 0; fi
    mkdir -p "$here/site/direct_dim"
    printf 'schema_version = "1.0.0"\nid = "direct_dim"\nversion = "%s"\n[permissions]\nversion = "9"\n' "$(cat "$file")" \
        > "$here/site/direct_dim/blender_manifest.toml" ;;
remove) rm -r "$here/site/${4#*.}" ;;
esac
"#;

fn extension(key: &str, word: &str, url: &str, file: &str) -> Extension {
    let id = AppId::parse(&format!("ext:{key}")).unwrap();
    Extension {
        site: Key::read(&id.key).unwrap().site,
        id,
        word: word.to_string(),
        name: "An add-on".to_string(),
        version: "1.3.0".to_string(),
        file: Some(File {
            url: url.to_string(),
            name: "a file".to_string(),
            size: Some(file.len() as u64),
            sha256: sum(file.as_bytes()),
        }),
        app_from: None,
        app_before: None,
    }
}

/// (Its site writes `RedHat`, the editor `redhat`.)
fn java(file: &str) -> Extension {
    extension("open-vsx/RedHat/java", "RedHat.java", "https://open-vsx.org/api/redhat/java/1.3.0/file/java.vsix", file)
}

fn direct_dim(file: &str) -> Extension {
    extension(
        "blender/add-ons/direct-dim",
        "direct_dim",
        "https://extensions.blender.org/download/direct_dim.zip",
        file,
    )
}

#[test]
fn an_editor_is_handed_the_file_and_asked_what_it_has() {
    let device = device("editor");
    a_program(&device.root.join("bin/codium"), EDITOR);
    let done = device.put(&java("1.3.0"), "1.3.0").unwrap();
    assert_eq!((done.version.as_str(), done.word.as_str()), ("1.3.0", "RedHat.java"));
    assert_eq!(installed(&device.dirs).unwrap(), std::slice::from_ref(&done));
    assert!(device.told().starts_with("--install-extension /") && device.told().contains("/add-on.vsix\n"));
    // Nothing is left of the file, and a second time is the same one again.
    assert_eq!(std::fs::read_dir(device.dirs.cache.join("extensions")).unwrap().count(), 0);
    device.put(&java("1.3.0"), "1.3.0").unwrap();
    assert_eq!(installed(&device.dirs).unwrap().len(), 1);

    // (As it was put in the first time: the second was later.)
    let done = Installed { installed_at: done.installed_at - 1, ..done };
    remove(&device.dirs, Os::Linux, &done, &mut || true).unwrap();
    assert_eq!(std::fs::read_to_string(device.root.join("bin/has")).unwrap(), "editorconfig.editorconfig@0.18.2\n");
    assert_eq!(installed(&device.dirs).unwrap(), []);
    // The person was quicker: no matter.
    remove(&device.dirs, Os::Linux, &done, &mut || true).unwrap();
}

#[test]
fn what_the_editor_did_not_take_is_told_with_its_reason() {
    let device = device("refused");
    a_program(&device.root.join("bin/codium"), EDITOR);
    let told = device.told_why(&java("broken"), "broken");
    assert_eq!(told.summary, "VSCodium did not install the add-on.");
    assert_eq!(told.detail, "VSCodium said: Error: End of central directory record signature not found.");
    // It keeps the older one it had, and says that all went well.
    assert_eq!(device.told_why(&java("1.2.9"), "1.2.9").summary, "VSCodium did not install the add-on.");
    assert_eq!(installed(&device.dirs).unwrap(), []);
}

#[test]
fn only_the_sites_own_file_with_its_own_checksum_reaches_the_app() {
    let device = device("checked");
    a_program(&device.root.join("bin/codium"), EDITOR);
    let elsewhere = extension("open-vsx/redhat/java", "redhat.java", "https://open-vsx.org.example/java.vsix", "1.3.0");
    let plain = extension("open-vsx/redhat/java", "redhat.java", "http://open-vsx.org/java.vsix", "1.3.0");
    for wrong in [elsewhere, plain] {
        let web = Web(b"1.3.0".to_vec(), AtomicU32::default());
        assert!(install(&web, &device.dirs, &wrong, &device.copy(&wrong), &mut |_, _| true).is_err());
        assert_eq!(web.1.load(Ordering::SeqCst), 0);
    }
    assert!(matches!(device.put(&java("1.3.0"), "1.3.1"), Err(Error::DigestMismatch { .. })));
    assert!(device.told_why(&java("1.3.0"), "1.3.0 and more").summary.starts_with("The download is larger"));
    let option = Extension { word: "--force".to_string(), ..java("1.3.0") };
    assert!(device.put(&option, "1.3.0").is_err());
    assert_eq!(device.told(), "");
}

#[test]
fn a_flatpak_is_shown_the_file_and_nothing_more() {
    let device = device("flatpak");
    std::fs::create_dir_all(device.root.join("flatpak/app/com.vscodium.codium/current")).unwrap();
    // (Stands for `flatpak run [--filesystem=…] com.vscodium.codium …`.)
    let flatpak = EDITOR.replacen("case", "shift; case \"$1\" in --file*) shift ;; esac; shift\ncase", 1);
    a_program(&device.root.join("bin/flatpak"), &flatpak);
    let done = device.put(&java("1.3.0"), "1.3.0").unwrap();
    assert_eq!(done.flatpak.as_deref(), Some("com.vscodium.codium"));
    let told = device.told();
    let mut told = told.lines();
    let first: Vec<&str> = told.next().unwrap().split(' ').collect();
    let [run, shown, id, install, file] = first[..] else { panic!("{first:?}") };
    assert_eq!((run, id, install), ("run", "com.vscodium.codium", "--install-extension"));
    let folder = Path::new(file).parent().unwrap().display().to_string();
    assert_eq!(shown, format!("--filesystem={folder}:ro"));
    assert_eq!(told.next(), Some("run com.vscodium.codium --list-extensions --show-versions"));
}

#[test]
fn blender_keeps_it_with_its_sites_own_and_is_not_believed_unseen() {
    let device = device("blender");
    a_program(&device.root.join("bin/blender"), BLENDER);
    std::fs::write(device.root.join("bin/version"), "4.5.3").unwrap();
    assert_eq!(device.told_why(&direct_dim("broken"), "broken").detail, "Blender said: ERROR Error: not an archive");
    let done = device.put(&direct_dim("1.3.0"), "1.3.0").unwrap();
    assert_eq!(done.version, "1.3.0");
    assert!(device.told().contains("--command extension install-file -r blender_org --enable /"));
    remove(&device.dirs, Os::Linux, &done, &mut || true).unwrap();
    assert!(device.told().contains("--command extension remove blender_org.direct_dim\n"));
    assert!(!device.root.join("bin/site/direct_dim").exists());

    // A theme is there to be chosen, and does not take the place of the person's own.
    let theme = Extension { id: AppId::parse("ext:blender/themes/mizu5").unwrap(), ..direct_dim("1.3.0") };
    let done = device.put(&theme, "1.3.0").unwrap();
    assert!(device.told().contains("install-file -r blender_org /"));
    assert_eq!(done.next_step(), Some("Choose it in Blender's preferences, under Themes."));
}

#[test]
fn a_blender_that_is_too_old_or_too_new_is_told_before_anything_is_fetched() {
    let device = device("versions");
    a_program(&device.root.join("bin/blender"), BLENDER);
    let mut wanted = direct_dim("1.3.0");
    let mut told = |version: &str, from: Option<&str>, before: Option<&str>| {
        std::fs::write(device.root.join("bin/version"), version).unwrap();
        (wanted.app_from, wanted.app_before) = (from.map(str::to_string), before.map(str::to_string));
        let web = Web(b"1.3.0".to_vec(), AtomicU32::default());
        let done = install(&web, &device.dirs, &wanted, &device.copy(&wanted), &mut |_, _| true);
        (done.err().map(|e| e.told("An add-on").detail), web.1.load(Ordering::SeqCst))
    };
    let needs = |oldest: &str, this: &str| {
        (Some(format!("It needs Blender {oldest} or later. This one is Blender {this}.")), 0)
    };
    assert_eq!(told("4.1.1", None, None), needs("4.2", "4.1.1"));
    assert_eq!(told("4.5.3", Some("5.0.0"), None), needs("5.0.0", "4.5.3"));
    let over = "It is for versions before Blender 5.0.0. This one is Blender 5.0.0.";
    assert_eq!(told("5.0.0", Some("4.2.0"), Some("5.0.0")), (Some(over.to_string()), 0));
    assert_eq!(told("4.2.0", Some("4.2.0"), Some("5.0.0")), (None, 1));
}

/// Kodi, as far as it is spoken to: what it is told, and then what it answers each time it
/// is asked for the add-on (`None`: not there) and whether a window of its own is open.
fn a_kodi(
    there: &'static [Option<&str>],
    open: &'static [bool],
) -> (kodi::Running, std::sync::mpsc::Receiver<Vec<u8>>) {
    use std::io::{Read, Write};
    let answers = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let listens = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let kodi = kodi::Running {
        answers: answers.local_addr().unwrap(),
        listens: listens.local_addr().unwrap(),
        patience: std::time::Duration::from_millis(60),
    };
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut packet = [0u8; 2000];
        while let Ok(size) = listens.recv(&mut packet) {
            if tell.send(packet[..size].to_vec()).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        let (mut there, mut open) = (there.iter(), open.iter());
        for line in answers.incoming() {
            let mut line = line.unwrap();
            let mut asked = [0u8; 2000];
            let size = line.read(&mut asked).unwrap();
            let asked: serde_json::Value = serde_json::from_slice(&asked[..size]).unwrap();
            let result = match asked["method"].as_str().unwrap() {
                "Application.GetProperties" => r#""result":{"name":"Kodi"}"#.to_string(),
                "Addons.GetAddonDetails" => match there.next().copied().flatten() {
                    Some(version) => format!(r#""result":{{"addon":{{"version":"{version}"}}}}"#),
                    None => r#""error":{"code":-32602,"message":"Invalid params."}"#.to_string(),
                },
                _ => format!(r#""result":{{"a":false,"b":{}}}"#, open.next().unwrap_or(&false)),
            };
            // (What else goes on in it comes first.)
            let news = r#"{"jsonrpc":"2.0","method":"GUI.OnScreensaverActivated","params":{}}"#;
            write!(line, r#"{news}{{"id":1,"jsonrpc":"2.0",{result}}}"#).unwrap();
        }
    });
    (kodi, told)
}

#[test]
fn kodi_is_told_once_and_waited_for_while_it_asks() {
    let (kodi, told) = a_kodi(&[None, None, None, Some("3.8.0")], &[true, true]);
    assert_eq!(kodi.install("script.trakt", &mut || true).unwrap(), "3.8.0");
    let told: Vec<Vec<u8>> = (0..3).map(|_| told.recv().unwrap()).collect();
    let kinds: Vec<u8> = told.iter().map(|packet| packet[7]).collect();
    assert_eq!(kinds, [1, 0x0A, 2]);
    let action = &told[1];
    assert_eq!(&action[..18], b"XBMC\x02\x00\x00\x0A\x00\x00\x00\x01\x00\x00\x00\x01\x00\x1C");
    assert_eq!(&action[32..], b"\x01InstallAddon(script.trakt)\0");

    // One that is there already is not asked for again.
    let (kodi, told) = a_kodi(&[Some("3.8.0")], &[]);
    assert_eq!(kodi.install("script.trakt", &mut || true).unwrap(), "3.8.0");
    assert!(told.recv_timeout(std::time::Duration::from_millis(100)).is_err());
}

#[test]
fn a_no_in_kodi_and_a_kodi_that_is_closed_are_each_told_as_they_are() {
    let (kodi, _told) = a_kodi(&[], &[true]);
    let why = |kodi: &kodi::Running| kodi.install("script.trakt", &mut || true).unwrap_err().told("An add-on").summary;
    assert_eq!(why(&kodi), "Kodi did not install the add-on.");
    let (kodi, _told) = a_kodi(&[], &[]);
    assert_eq!(why(&kodi), "Kodi didn't offer to install the add-on.");
    // (A port nobody listens at any more.)
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(why(&kodi::Running { answers: nobody, ..kodi }), "Open Kodi, then try again.");
}

/// With a real app: `CRUMPET_REAL_PROGRAMS` is the folder its program is in, and
/// `CRUMPET_REAL_ADDON` has the add-on's key, what the app calls it, its version, and its
/// file where there is one, with a space between them. Run it with a `HOME` of its own.
#[test]
#[ignore = "needs CRUMPET_REAL_PROGRAMS and CRUMPET_REAL_ADDON"]
fn a_real_app_takes_an_add_on_and_gives_it_back() {
    let mut device = device("real");
    device.dirs.programs = vec![std::env::var_os("CRUMPET_REAL_PROGRAMS").unwrap().into()];
    let addon = std::env::var("CRUMPET_REAL_ADDON").unwrap();
    let parts: Vec<&str> = addon.split(' ').collect();
    let file = parts.get(3).map(|path| std::fs::read(path).unwrap()).unwrap_or_default();
    let mut wanted = extension(parts[0], parts[1], "", "");
    wanted.version = parts[2].to_string();
    wanted.file = its_host(wanted.site).map(|host| File {
        url: host.to_string(),
        name: "a file".to_string(),
        size: Some(file.len() as u64),
        sha256: sum(&file),
    });
    let copy = device.copy(&wanted);
    let (done, notes) =
        journal::keep(|| install(&Web(file, AtomicU32::default()), &device.dirs, &wanted, &copy, &mut |_, _| true));
    println!("{}\n{done:#?}", notes.join("\n"));
    let done = done.unwrap();
    let there = |copy: &AppCopy| version_there(wanted.site, &wanted.word, copy, &mut || true).unwrap();
    assert_eq!(there(&copy).as_deref(), Some(done.version.as_str()));
    let gone = remove(&device.dirs, Os::Linux, &done, &mut || true);
    println!("{gone:?}, then {:?}", there(&copy));
}
