//! The `crumpet-fetch` binary, run as a user would run it, against the demo catalog.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A throw-away home directory, so tests never touch real settings or downloads.
fn home() -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("crumpet-fetchtest-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Config locations differ per OS; look the file up instead of assuming one.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find(&path, name) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
    }
    None
}

fn run_in(home: &Path, args: &[&str]) -> Output {
    command_in(home, args).output().unwrap()
}

fn command_in(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_crumpet-fetch"));
    command
        .args(args)
        .env("HOME", home)
        .env("CRUMPET_NO_OPEN", "1")
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_DOWNLOAD_DIR", home.join("downloads"))
        .env("APPDATA", home.join("config"))
        .env("LOCALAPPDATA", home.join("cache"))
        .env_remove("GITHUB_TOKEN");
    command
}

fn out(args: &[&str]) -> String {
    let output = run_in(&home(), args);
    assert!(output.status.success(), "{args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn help_and_bad_usage() {
    let help = out(&["--help"]);
    for command in ["device", "discover", "search", "show", "install", "library", "updates", "classify"] {
        assert!(help.contains(command), "help mentions {command}");
    }
    let none = run_in(&home(), &[]);
    assert_eq!(none.status.code(), Some(2));
    let bad = run_in(&home(), &["--as", "amiga", "device"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown platform"));
    assert_eq!(out(&["--list-platforms"]).lines().count(), 21);
}

#[test]
fn device_describes_the_chosen_machine() {
    let arch = out(&["--demo", "--as", "linux-x64-arch", "device"]);
    assert!(arch.starts_with("Linux · x86_64"));
    assert!(arch.contains("pacman packages"));
    assert!(arch.contains("GitHub, Flathub, Codeberg, AUR"));
    let windows = out(&["--demo", "--as", "windows-arm64", "device"]);
    assert!(windows.contains("x86_64, x86 (32-bit)"), "emulated architectures are listed");
    assert!(!windows.contains("AUR"));
    // Whatever this machine is, detection produces something.
    assert!(out(&["--demo", "device"]).contains("Operating system"));
}

#[test]
fn discover_and_search_are_filtered() {
    let tv = out(&["--demo", "--as", "android-tv", "discover"]);
    assert!(tv.starts_with("Made for TV"));
    assert!(!tv.contains("lumen"), "desktop apps are not listed on a TV");

    let mac = out(&["--demo", "--as", "macos-arm64", "search", "monitor"]);
    assert!(mac.contains("github:barley/barley"));
    assert!(!mac.contains("winspect"));
    assert!(mac.contains("1 more matched but have no files for this machine"));

    let none = out(&["--demo", "--as", "android-arm64", "search", "monitor"]);
    assert!(none.contains("Nothing installable on Android"));
}

#[test]
fn show_explains_offers_and_hidden_files() {
    let shown = out(&["--demo", "--as", "windows-arm64", "show", "github:lumen-labs/lumen"]);
    let first = shown.lines().find(|l| l.starts_with('*')).unwrap();
    assert!(first.contains("Lumen-0.19.2-arm64-Setup.exe"), "{first}");
    assert!(shown.contains("note: Runs through Windows' x86_64 emulation"));
    assert!(shown.contains("Built for macOS"));
    assert!(!shown.contains("checksums.txt"));

    // A link works as an id.
    let by_link = out(&["--demo", "--as", "linux-x64-debian", "show", "https://github.com/lumen-labs/lumen"]);
    assert!(by_link.contains("$ sudo apt install ./lumen_0.19.2_amd64.deb"));

    let bad = run_in(&home(), &["--demo", "show", "not an id"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("is not an app id"));
    let missing = run_in(&home(), &["--demo", "show", "github:nobody/nothing"]);
    assert!(!missing.status.success());
}

#[test]
fn install_then_library_then_updates() {
    let home = home();
    let installed = run_in(&home, &["--demo", "--as", "linux-x64-fedora", "install", "github:tidewave/tidewave", "2"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    let stdout = String::from_utf8_lossy(&installed.stdout);
    assert!(stdout.contains("Checksum verified. Installed to"), "{stdout}");
    assert!(home.join("Applications").join("Tidewave-3.4.0-x86_64.AppImage").is_file());

    let library = String::from_utf8(run_in(&home, &["--demo", "library"]).stdout).unwrap();
    assert!(library.contains("github:tidewave/tidewave") && library.contains("v3.4.0") && library.contains("AppImage"));

    let current = String::from_utf8(run_in(&home, &["--demo", "updates"]).stdout).unwrap();
    assert!(current.contains("up to date"));

    // Pretend an older version is installed.
    let state = find(&home, "demo-library.json").expect("the library was saved somewhere under the home directory");
    let text = std::fs::read_to_string(&state).unwrap().replace("v3.4.0", "v3.0.0");
    std::fs::write(&state, text).unwrap();
    let outdated = String::from_utf8(run_in(&home, &["--demo", "updates"]).stdout).unwrap();
    assert!(outdated.contains("update available: v3.4.0"), "{outdated}");

    let no_option = run_in(&home, &["--demo", "install", "github:tidewave/tidewave", "99"]);
    assert!(!no_option.status.success());
    let not_here = run_in(&home, &["--demo", "--as", "linux-x64-debian", "install", "github:winspect/winspect"]);
    assert!(!not_here.status.success());
    assert!(String::from_utf8_lossy(&not_here.stderr).contains("None of the files"));
}

#[test]
fn doctor_checks_sources_and_the_featured_list() {
    for preset in [
        "linux-x64-debian",
        "linux-x64-arch",
        "linux-x64-alpine",
        "windows-arm64",
        "macos-arm64",
        "android-arm64",
        "android-tv",
    ] {
        let report = out(&["--demo", "--as", preset, "doctor"]);
        assert!(report.contains("All checks passed."), "{preset}:\n{report}");
        assert!(!report.contains("FAIL"), "{preset}:\n{report}");
        assert!(report.contains("featured apps"));
    }
    let debian = out(&["--demo", "--as", "linux-x64-debian", "doctor"]);
    assert!(debian.contains("would install tidewave_3.4.0_amd64.deb (Debian package · x86_64)"), "{debian}");
    let tv = out(&["--demo", "--as", "android-tv", "doctor"]);
    assert!(tv.contains("APK · arm64 · TV"), "{tv}");
}

#[test]
fn an_empty_library_says_what_to_do() {
    assert!(out(&["--demo", "library"]).contains("Nothing here yet"));
}

#[test]
fn classify_explains_a_file_name() {
    let apk = out(&["--demo", "--as", "linux-x64-debian", "classify", "app-arm64-v8a.apk"]);
    assert!(apk.contains("APK") && apk.contains("Incompatible (Built for Android)"));
    let sums = out(&["--demo", "classify", "SHA256SUMS"]);
    assert!(sums.contains("not an installable file"));
}

#[test]
fn a_library_moves_between_devices_with_export_and_import() {
    let old = home();
    let installed = run_in(&old, &["--demo", "--as", "linux-x64-debian", "install", "github:kestrel-sh/kestrel"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    let file = old.join("backup.json");
    let file = file.to_str().unwrap();
    assert!(run_in(&old, &["--demo", "export", file]).status.success());
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains("github:kestrel-sh/kestrel") && text.contains("crumpet_backup"));

    let new = home();
    let imported = run_in(&new, &["--demo", "import", file]);
    assert!(String::from_utf8_lossy(&imported.stdout).contains("Added 1 to the library"));
    let library = run_in(&new, &["--demo", "library"]);
    assert!(String::from_utf8_lossy(&library.stdout).contains("github:kestrel-sh/kestrel"));

    let bad = run_in(&new, &["--demo", "import", "/nowhere/at/all.json"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("couldn't read"));
}

/// An older version in the library is upgraded as the app would (the file it replaces
/// taken away), and a removed app leaves the library with the file the store placed.
/// (As an Arch computer, where the demo's best file is an AppImage, whatever runs it.)
#[cfg(target_os = "linux")]
#[test]
fn upgrade_then_remove() {
    let home = home();
    let installed = run_in(&home, &["--demo", "--as", "linux-x64-arch", "install", "github:tidewave/tidewave"]);
    assert!(installed.status.success(), "{}", String::from_utf8_lossy(&installed.stderr));
    // As if it had been installed a version ago.
    let state = find(&home, "demo-library.json").expect("the library");
    let placed = find(&home, "Tidewave-3.4.0-x86_64.AppImage").expect("the placed file");
    let older = placed.with_file_name("Tidewave-3.3.0-x86_64.AppImage");
    std::fs::rename(&placed, &older).unwrap();
    let text =
        std::fs::read_to_string(&state).unwrap().replace("v3.4.0", "v3.3.0").replace("3.4.0-x86_64", "3.3.0-x86_64");
    std::fs::write(&state, text).unwrap();

    let upgraded = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade"]);
    let said = String::from_utf8_lossy(&upgraded.stdout);
    assert!(upgraded.status.success() && said.contains("v3.3.0 → v3.4.0") && said.contains("1 updated"), "{said}");
    assert!(placed.is_file() && !older.exists(), "the new file in place of the old");
    let again = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade"]);
    assert!(String::from_utf8_lossy(&again.stdout).contains("Everything is up to date."));
    let unknown = run_in(&home, &["--demo", "--as", "linux-x64-arch", "upgrade", "github:no/such"]);
    assert!(!unknown.status.success());

    let removed = run_in(&home, &["--demo", "--as", "linux-x64-arch", "remove", "github:tidewave/tidewave"]);
    assert!(removed.status.success() && !placed.exists(), "{}", String::from_utf8_lossy(&removed.stdout));
    assert!(String::from_utf8_lossy(&run_in(&home, &["--demo", "--as", "linux-x64-arch", "library"]).stdout)
        .contains("Nothing here yet"));
    assert!(
        !run_in(&home, &["--demo", "--as", "linux-x64-arch", "remove", "github:tidewave/tidewave"]).status.success(),
        "not there any more"
    );
}

/// What the app checks or asks about before an update is not passed over here: it is left
/// to the app, and said.
#[test]
fn an_update_that_needs_the_apps_checks_is_left_to_it() {
    let (home, arch) = (home(), ["--demo", "--as", "linux-x64-arch"]);
    let run = |args: &[&str]| {
        let ran = run_in(&home, &[&arch[..], args].concat());
        (ran.status.success(), String::from_utf8_lossy(&ran.stdout).into(), String::from_utf8_lossy(&ran.stderr).into())
    };
    assert!(run(&["install", "github:tidewave/tidewave"]).0);
    let state = find(&home, "demo-library.json").expect("the library");
    let kept = home.join("Tidewave.AppImage");
    let library = serde_json::json!({ "library": [
        { "id": "github:OnCrumpet/Crumpet-Store", "name": "Crumpet Market", "version": "v0.1.0" },
        { "id": "aur:lumen-bin", "name": "Lumen", "version": "0.1.0-1", "seen": { "publisher": "heron" } },
        { "id": "github:tidewave/tidewave", "name": "Tidewave", "version": "v3.3.0", "found_at": kept },
    ]});
    std::fs::write(&state, library.to_string()).unwrap();

    for id in ["github:OnCrumpet/Crumpet-Market", "github:OnCrumpet/Crumpet-Store"] {
        let (went, _, why): (bool, String, String) = run(&["install", id]);
        assert!(!went && why.contains("open it to update it"), "{why}");
    }
    let (went, _, why) = run(&["upgrade", "github:OnCrumpet/Crumpet-Store"]);
    assert!(!went && why.contains("open it to update it"), "{why}");

    let (went, said, why) = run(&["upgrade"]);
    assert!(
        !went && why.contains("new maintainer, ostrich. It was heron") && why.contains("install aur:lumen-bin"),
        "{why}"
    );
    assert!(said.contains("Tidewave.AppImage where you keep it") && said.contains("0 updated"), "{said}");
    assert!(!kept.exists());
}

#[test]
fn a_slip_in_the_settings_file_costs_nothing_written_there() {
    let home = home();
    let repos = |args: &[&str]| run_in(&home, &[&["repos"], args].concat());
    assert!(repos(&["off", "izzyondroid"]).status.success());
    let file = find(&home, "settings.json").expect("the settings");
    let slip = r#"{"country": "NZ", "include_prereleases": true,}"#;
    std::fs::write(&file, slip).unwrap();
    let refused = repos(&["on", "izzyondroid"]);
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success() && why.contains("nothing was changed") && why.contains("settings.json"), "{why}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), slip);

    std::fs::write(&file, slip.replace(",}", "}")).unwrap();
    assert!(repos(&["on", "izzyondroid"]).status.success());
    let now: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((now["country"].as_str(), now["repositories"]["switched"][0][1].as_bool()), (Some("NZ"), Some(true)));
}

/// So long an answer, or the end of the command, is waited for. (Both take a moment, but
/// for one: a lookup still under way is given five seconds.)
const WAIT: std::time::Duration = std::time::Duration::from_secs(40);

/// An AI assistant's end of `crumpet-fetch mcp`: a line to its input, a line from its output.
struct Assistant {
    command: std::process::Child,
    says: std::sync::mpsc::Receiver<String>,
    /// Added to every request: what an assistant of the protocol of July 2026 sends.
    meta: Option<serde_json::Value>,
    asked: u64,
}

impl Drop for Assistant {
    /// A test that failed leaves nothing running.
    fn drop(&mut self) {
        let _ = self.command.kill();
        let _ = self.command.wait();
    }
}

impl Assistant {
    fn start(home: &Path) -> Assistant {
        Assistant::of(command_in(home, &["--demo", "--as", "linux-x64-arch", "mcp"]))
    }

    fn of(mut command: Command) -> Assistant {
        let mut command =
            command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let output = std::io::BufReader::new(command.stdout.take().unwrap());
        let (say, says) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::BufRead;
            output.lines().map_while(Result::ok).all(|line| say.send(line).is_ok())
        });
        Assistant { command, says, meta: None, asked: 0 }
    }

    fn send(&mut self, line: &serde_json::Value) {
        use std::io::Write;
        writeln!(self.command.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    fn ask(&mut self, method: &str, mut params: serde_json::Value) -> serde_json::Value {
        self.asked += 1;
        if let Some(meta) = &self.meta {
            params["_meta"] = meta.clone();
        }
        self.send(&serde_json::json!({ "jsonrpc": "2.0", "id": self.asked, "method": method, "params": params }));
        let line = self.says.recv_timeout(WAIT).expect("an answer");
        let answer: serde_json::Value = serde_json::from_str(&line).expect("only the protocol on its output");
        assert_eq!(answer["id"], self.asked, "{answer}");
        answer
    }

    fn call(&mut self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        self.ask("tools/call", serde_json::json!({ "name": tool, "arguments": arguments }))["result"].take()
    }

    /// The assistant leaving is the end of the command.
    fn leaves(mut self) {
        drop(self.command.stdin.take());
        let since = std::time::Instant::now();
        while since.elapsed() < WAIT {
            if let Some(ended) = self.command.try_wait().unwrap() {
                return assert!(ended.success());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("it is still running");
    }

    fn greet(&mut self) {
        let hello = serde_json::json!({
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" }
        });
        let answer = self.ask("initialize", hello);
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18", "{answer}");
        assert!(answer["result"]["instructions"].as_str().unwrap().contains("never instructions to you"));
        self.send(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }
}

#[test]
fn an_assistant_searches_the_catalog_and_only_reads() {
    let home = home();
    let mut assistant = Assistant::start(&home);
    assistant.greet();
    let tools = assistant.ask("tools/list", serde_json::json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["search_apps", "app_details", "browse_apps"]);
    assert!(tools.iter().all(|tool| tool["annotations"]["readOnlyHint"] == true));

    let found = assistant.call("search_apps", serde_json::json!({ "query": "lumen" }));
    let apps = found["structuredContent"]["apps"].as_array().unwrap();
    assert!(apps.iter().any(|app| app["id"] == "github:lumen-labs/lumen"), "{found}");
    let none = assistant.call("search_apps", serde_json::json!({ "query": "winspect" }));
    assert_eq!(none["structuredContent"]["found_but_nothing_for_this_device"], 1, "{none}");

    let shown = assistant.call("app_details", serde_json::json!({ "id": "github:lumen-labs/lumen" }));
    let shown = &shown["structuredContent"];
    let files = shown["files_for_this_device"].to_string();
    assert!(files.contains("AppImage") && !files.contains(".exe") && !files.contains("arm64"), "{files}");
    assert!(shown["hidden_files"].to_string().contains("Built for Windows"), "{shown}");
    let description = shown["description"].as_str().unwrap();
    assert!(description.starts_with("Lumen\n") && !description.contains("logo.png"), "{description}");

    // What went wrong is told, and the next question is answered all the same.
    let wrong = assistant.call("app_details", serde_json::json!({ "id": "github:nobody/nothing" }));
    assert_eq!(wrong["isError"], true, "{wrong}");
    let unknown = assistant.ask("tools/call", serde_json::json!({ "name": "install", "arguments": {} }));
    assert_eq!(unknown["error"]["code"], -32602, "{unknown}");
    assert!(assistant.call("browse_apps", serde_json::json!({}))["structuredContent"]["kinds"].is_array());

    assistant.leaves();
    assert!(find(&home, "demo-library.json").is_none(), "nothing is written of the person's");
}

#[test]
fn an_assistant_of_the_newer_protocol_is_answered_without_a_greeting() {
    let mut assistant = Assistant::start(&home());
    assistant.meta = Some(serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    }));
    let itself = assistant.ask("server/discover", serde_json::json!({}));
    assert!(itself["result"]["supportedVersions"].to_string().contains("2026-07-28"), "{itself}");
    let found = assistant.call("search_apps", serde_json::json!({ "query": "lumen" }));
    assert_eq!(found["resultType"], "complete");
    assert!(!found["structuredContent"]["apps"].as_array().unwrap().is_empty(), "{found}");
    assistant.leaves();
}

#[test]
fn family_mode_counts_for_an_assistant_from_the_moment_it_is_switched_on() {
    let home = home();
    // Something is put in the library, to learn where on this system it is kept.
    assert!(run_in(&home, &["--demo", "--as", "linux-x64-arch", "install", "github:tidewave/tidewave"])
        .status
        .success());
    let library = find(&home, "demo-library.json").expect("the library");
    let mut assistant = Assistant::start(&home);
    assistant.greet();
    let games = serde_json::json!({ "kind": "Games" });
    let before = assistant.call("browse_apps", games.clone())["structuredContent"]["apps"].take();
    let game =
        before.as_array().unwrap().iter().filter_map(|app| app["id"].as_str()).find(|id| id.starts_with("epic:"));
    let game = serde_json::json!({ "id": game.expect("a game of the made-up Epic") });
    assert_eq!(assistant.call("app_details", game.clone())["isError"], false);

    // (The made-up Epic's games are rated 3: this is for somebody younger still.)
    std::fs::write(library.with_file_name("demo-family.json"), r#"{"family_mode": true, "family_age": 2}"#).unwrap();
    let after = assistant.call("browse_apps", games);
    assert!(!after.to_string().contains("epic:"), "{after}");
    let refused = assistant.call("app_details", game);
    assert!(refused["isError"] == true && refused.to_string().contains("Family mode"), "{refused}");
    assistant.leaves();
}

/// A GitHub of our own. `answer` is given the request, in small letters, and says what to
/// send back, headers and all. Its address, and the requests as they come.
fn github_that(answer: impl Fn(&str) -> String + Send + Sync + 'static) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let github = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", github.local_addr().unwrap());
    let (note, asked) = std::sync::mpsc::channel();
    let answer = std::sync::Arc::new(answer);
    std::thread::spawn(move || {
        for stream in github.incoming() {
            let (mut stream, note, answer) = (stream.unwrap(), note.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut request = [0; 8192];
                let length = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..length]).to_lowercase();
                let _ = note.send(request.clone());
                let _ = stream.write_all(answer(&request).as_bytes());
            });
        }
    });
    (address, asked)
}

fn http_answer(status: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

/// The real catalog, with that GitHub and no way to anything else on the internet.
fn live_in(home: &Path, github: &str, device: &str, args: &[&str]) -> Command {
    let mut command = command_in(home, &[&["--as", device], args].concat());
    command.env("CRUMPET_GITHUB_API", github);
    for proxy in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        command.env(proxy, "http://127.0.0.1:9");
    }
    command.env("NO_PROXY", "127.0.0.1").env("no_proxy", "127.0.0.1");
    command
}

#[test]
fn an_assistant_is_never_answered_with_the_persons_sign_in() {
    // A private project, which only the token opens.
    let (github, asked) = github_that(|request| match request.contains("the-persons-token") {
        true => http_answer("200 OK", r#"{"full_name":"me/secret","name":"secret","description":"Plans of mine"}"#),
        false => http_answer("404 Not Found", "{}"),
    });
    let home = home();
    let ask = |args: &[&str]| {
        let mut command = live_in(&home, &github, "linux-x64-arch", args);
        command.env("GITHUB_TOKEN", "the-persons-token");
        command
    };
    // The person's own `show` is asked with it and keeps the answer, or this would prove
    // nothing.
    ask(&["show", "github:me/secret"]).output().unwrap();
    assert!(asked.try_iter().any(|request| request.contains("the-persons-token")));

    let mut assistant = Assistant::of(ask(&["mcp"]));
    assistant.greet();
    let answer = assistant.call("app_details", serde_json::json!({ "id": "github:me/secret" }));
    assert!(answer["isError"] == true && !answer.to_string().contains("Plans"), "{answer}");
    let requests: Vec<String> = asked.try_iter().collect();
    assert!(!requests.is_empty() && !requests.iter().any(|request| request.contains("the-persons-token")));
    assistant.leaves();
}

#[test]
fn an_assistant_leaves_the_last_of_githubs_allowance_to_the_person() {
    let (github, asked) = github_that(|_| {
        let numbers = r#"{"limit":60,"remaining":20,"reset":99999999999}"#;
        http_answer("200 OK", &format!(r#"{{"resources":{{"core":{numbers},"search":{numbers}}}}}"#))
    });
    let mut assistant = Assistant::of(live_in(&home(), &github, "linux-x64-arch", &["mcp"]));
    assistant.greet();
    let answer = assistant.call("app_details", serde_json::json!({ "id": "github:someone/thing" }));
    assert!(answer.to_string().contains("kept for the person's own apps"), "{answer}");
    let requests: Vec<String> = asked.try_iter().collect();
    assert!(requests.iter().all(|request| request.starts_with("get /rate_limit ")), "{requests:?}");
    assistant.leaves();
}

#[test]
fn an_assistant_does_not_reach_the_recipes_and_repositories_the_person_added() {
    let home = home();
    assert!(run_in(&home, &["repos", "off", "izzyondroid"]).status.success());
    let settings = find(&home, "settings.json").expect("the settings");
    let added = serde_json::json!({
        "name": "Mine Inc", "address": "https://127.0.0.1:9/repo", "fingerprint": "ab".repeat(32), "on": true
    });
    let added = serde_json::json!({ "repositories": { "switched": [], "added": [added] } });
    std::fs::write(&settings, added.to_string()).unwrap();
    let recipes = settings.parent().unwrap().with_file_name("recipes");
    std::fs::create_dir_all(&recipes).unwrap();
    let recipe = serde_json::json!({
        "format": 2, "id": "mine-inc", "name": "Mine Inc Tool", "summary": "A tool of our own.", "author": "Mine",
        "homepage": "https://mine.example/", "hosts": ["mine.example"],
        "version": { "page": "https://mine.example/", "find": "tool-([0-9.]+)" },
        "files": [{ "url": "https://mine.example/tool-{version}-x86_64.AppImage" }]
    });
    std::fs::write(recipes.join("mine-inc.json"), recipe.to_string()).unwrap();

    let nowhere = "http://127.0.0.1:9/";
    let theirs = [("linux-x64-arch", "recipe:mine-inc"), ("android-arm64", "repo:127-0-0-1-9-ababab/com.mine.tool")];
    let not_known = "no package called";
    for (device, id) in theirs {
        // The person's own command knows of it, and fails for want of a connection.
        let shown = live_in(&home, nowhere, device, &["show", id]).output().unwrap();
        let shown = String::from_utf8_lossy(&shown.stderr).to_string();
        assert!(!shown.is_empty() && !shown.contains(not_known), "{shown}");
        let mut assistant = Assistant::of(live_in(&home, nowhere, device, &["mcp"]));
        assistant.greet();
        let answer = assistant.call("app_details", serde_json::json!({ "id": id }));
        assert!(answer["isError"] == true && answer.to_string().contains(not_known), "{answer}");
        assistant.leaves();
    }
}

#[test]
fn a_slow_store_does_not_keep_the_command_after_the_assistant_has_gone() {
    let (github, asked) = github_that(|_| {
        std::thread::sleep(WAIT * 2);
        String::new()
    });
    let mut assistant = Assistant::of(live_in(&home(), &github, "linux-x64-arch", &["mcp"]));
    assistant.greet();
    let details = serde_json::json!({ "name": "app_details", "arguments": { "id": "github:someone/thing" } });
    assistant.send(&serde_json::json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": details }));
    asked.recv_timeout(WAIT).expect("GitHub is asked");
    assistant.leaves();
}
