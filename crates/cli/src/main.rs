//! `crumpet-fetch`: the store without a window. Useful on servers, in scripts, and for checking
//! what the compatibility engine thinks of a release.

use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::library::{now_unix, Files, InstalledApp, Library, Opened};
use crumpet_fetch::model::{human_count, human_size, AppId, SourceKind};
use crumpet_fetch::parental::Family;
use crumpet_fetch::platform::PRESETS;
use crumpet_fetch::switches::{self, Switches};
use crumpet_fetch::{Catalog, Platform};
use crumpet_fetch_install::install::{self, Dirs};
use std::path::Path;
use std::process::ExitCode;

mod copies;
mod listen;
mod mcp;
mod meta;
mod plugins;
mod servers;
mod stores;

const USAGE: &str = "\
crumpet-fetch - an app store that only shows what runs on your device, without the window

USAGE:
    crumpet-fetch [OPTIONS] <COMMAND>

COMMANDS:
    device                 Show what was detected about this machine
    discover               List featured apps that work here
    category [name]        The kinds of app there are here, or every app of one kind
                           (a category or a kind of game), each source's list in turn
    tag <id> <tag>         The games filed under a tag of this game (Roguelite), the best
                           of each source in turn
    search <words>         Search all sources; only installable apps are listed
    show <id>              Files this machine can install from an app, and why others are hidden
    install <id> [n]       Download and install option n (default 1) of an app
    library                Apps installed through the store
    updates                Check the library for newer releases
    upgrade [id]...        Install the updates the library's apps have (all, or these),
                           as the app does: not one held back, nor a version skipped.
                           Left to the app: Crumpet Market itself, and one that has
                           changed hands since you installed it
    remove <id>            Take an app out of the library, and uninstall what the store
                           put on this computer for it
    export [file]          Write the library and favourites to a file (no settings, no token)
    import <file>          Add an exported library and favourites to this device
    classify <file name>   Explain how a release file name is interpreted
    made-with <folder or steam:id>
                           What an installed game is made with (engine, upscaling, anti-cheat),
                           by the names of its files
    repos                  The Android app repositories there are (F-Droid's format),
                           which are on, and what is kept of each
    repos refresh [--now]  Ask F-Droid and each repository that is on whether it changed;
                           only those due for it, or with --now all of them
    repos look <link>      Fetch and check the repository a link names, and say what
                           adding it would add (fdroidrepos://… or https://…?fingerprint=…)
    repos add <link>       The same, and add it
    repos on|off <id>      Switch a repository on or off
    repos remove <id>      Take out a repository that was added
    plugin                 The plugins people shared on GitHub, and those left out, with why
    plugin look <owner/repository>  What adding one would add, and what to know first
    plugin add <owner/repository>   Add one
    plugin check <file>    Say what is wrong with a crumpet-plugin.json you are writing
    store                  The stores you added: Flatpak stores, Crumpet stores, lists of apps
    store look <address>   Work out what kind of store an address leads to, and say what
                           adding it would add (a .flatpakrepo file on this device works too)
    store add <address>    The same, and add it
    store remove <name>    Take it out. Apps installed from it stay
    store sign-in <name>   Sign in to a signed store that has accounts, for what you bought there
    store sign-out <name>
    store key <file>       For running a store: make a key, and keep the secret half in a file
    store sign <crumpet-store.json> <key file>...
                           Fill in the checksums of its lists and sign it, ready to publish
    store check <address>  Look at a store as a stranger would, and list what is wrong with it
    server                 Apps for a home server: those there are, and those set up here
    server install <id> [folder=path]...
                           Set one up, with the folders of yours it may see (video=/films)
    server account <id> <name>
                           Make its owner's account, with the password from CRUMPET_PASSWORD
    server share|unshare <id>
                           Let the other devices at home reach it, or this computer alone
    server update <id>     Update it. If the new version does not start, the old one stays
    server back <id>       Go back to the version before the last update, with its data
    server start|stop <id>
    server remove <id> [--data]
                           Remove it. Its data stays unless --data is given
    server mend <id>       Finish or undo what was cut off
    server podman          Install Podman, which runs these apps
    server check <servers.json>
                           Say what is wrong with a list of such apps you are writing
                           (CRUMPET_COMPUTER=name@address does any of these on another
                           Linux computer or a TrueNAS, with CRUMPET_COMPUTER_PASSWORD)
    makers <crumpet.json, or a project>
                           What an app's makers say of it, and what of that is left out
    system                 Say what updates wait for the system itself (its packages, Flatpaks)
    system update          Install the system's packages and Flatpaks, through the system's
                           own tools; asks for the password as the desktop does, or
                           needs none run as root
    system firmware        Install waiting firmware through fwupd (never part of `update`)
    system repair          Put right what an update that was cut off left behind
    doctor                 Check that the sources answer and that every featured app
                           really has something for this machine
    recipe check <file>... Follow recipes against the real websites and say what was found
    recipe share <file>    Check a recipe and print the address that sends it to the shared list
    run-recipe check <file>...          Check run recipes (how a Windows program is set up) for form
    run-recipe index <folder> [file]    Put a folder of run recipes together as the one published list
    run-recipe from-lutris <name> [n]   Draft a run recipe from Lutris's install script of that name
    recipe index <folder> [file]
                           Put a folder of recipes together as the one list Crumpet Market fetches
    tested new <id> <version> <system> <works|works-with-notes|fails> <person|ai>
               <real|virtual> [notes]...
                           Write down a test done today, of the version the app itself says
                           it is, on a system such as 'Windows 11'. It was done on this
                           kind of device, or the one --as names
    tested check <file>... Check tests for form
    tested index <folder> [file]
                           Put a folder of tests together as the one published list
    meta <id> [--json]     What other places know of an app (Wikidata, Wikipedia, OSV.dev,
                           OpenSSF Scorecard, F-Droid, endoflife.date, Repology,
                           ProtonDB, SteamGridDB, IsThereAnyDeal and others),
                           with sources
    meta <id> choose <Q…|none|forget>
                           Say which of the offered candidates an app is
    copies <game|film|album> <name>
                           Physical copies for sale that can be sent to your country, with
                           their prices (an album: <name> by <artist>)
    listen radio [here] [kind <kind>] [words]
                           Radio stations: the most played, those of your country
                           (here), of a kind (jazz), or by name
    listen podcasts [in <language>] [kind <kind>] [words]
                           Podcasts, by title or who makes them
    listen show <feed>     One podcast and its newest episodes
    listen open <address> [plain] [file]
                           Read a few seconds of a station or episode, and say what it
                           is (plain: also without an encrypted connection)
    scan [folder]...       Find AppImages already on this computer and where each
                           says its updates come from

    elsewhere              List the games other launchers on this computer installed
                           (Heroic, Lutris, Bottles, Epic, GOG Galaxy and others)
    elsewhere start <id>   Start one of them, through its own launcher

    mcp                    Let an AI assistant on this computer search the catalog and
                           read about apps (Model Context Protocol). The assistant
                           starts it; it installs nothing, and tells nothing of what
                           you have. See the README

    <id> is github:owner/repo or aur:package; a repository URL works too

    A recipe says how to get an app from its maker's website (docs/RECIPES.md). One
    in the recipes folder of Crumpet Market's settings folder is used on this device.

OPTIONS:
    --as <platform>        Pretend to be another machine (see --list-platforms)
    --sdk <level>          With an Android platform: its API level (34 is Android 14),
                           so that apps needing a newer Android are left out
    --demo                 Use the built-in fictional catalog instead of the network
    --list-platforms       Print the platform names accepted by --as
    -V, --version          Print the version

ENVIRONMENT:
    GITHUB_TOKEN           Raises GitHub's API limit from 60 to 5,000 requests per hour
    STEAMGRIDDB_KEY        Your own SteamGridDB key, for `meta` to ask it for pictures
    ITAD_KEY               Your own IsThereAnyDeal key, for `meta` to ask it for prices
    CRUMPET_SERVER         The server `copies` asks, such as http://127.0.0.1:8787 (see server/)
";

/// The command's own settings (`fetch/settings.json` in Crumpet's settings folder):
/// the few things it can be told once and for all. What the person has, and what they
/// are signed in to, is the library every Crumpet client shares.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Own {
    /// The country whose prices are asked for; the system's where empty.
    country: String,
    include_prereleases: bool,
    hide_windows_apps: bool,
    /// Offer Android apps on Linux, through Teacake. Off until it is asked for: Teacake
    /// is young, and says itself that it is not ready for everyday use.
    show_android_apps: bool,
    /// The Android app repositories switched on or off, and those added (`repos`).
    repositories: Repositories,
    /// The other stores the person added (`store`).
    stores: stores::Stores,
}

#[derive(Default, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Repositories {
    /// Built-in ones by id, with whether each was switched on or off.
    switched: Vec<(String, bool)>,
    added: Vec<AddedRepository>,
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
struct AddedRepository {
    name: String,
    address: String,
    fingerprint: String,
    on: bool,
}

impl Repositories {
    fn settings(&self) -> crumpet_fetch::fdroid::Settings {
        crumpet_fetch::fdroid::Settings {
            switched: self.switched.clone(),
            added: self
                .added
                .iter()
                .map(|added| crumpet_fetch::fdroid::Added {
                    name: added.name.clone(),
                    address: added.address.clone(),
                    fingerprint: added.fingerprint.clone(),
                    on: added.on,
                })
                .collect(),
        }
    }

    /// Written into the command's settings file, leaving the rest of it as it is.
    fn save(&self, path: &Path) -> Result<(), String> {
        save_setting(path, "repositories", self)
    }
}

/// Write one of the command's settings into its file, leaving the rest of it as it is.
fn save_setting(path: &Path, name: &str, value: &impl serde::Serialize) -> Result<(), String> {
    let mut all: serde_json::Value = match std::fs::read(path) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|e| e.to_string())
            .and_then(|all: serde_json::Value| all.is_object().then_some(all).ok_or("not a list of settings".into()))
            .map_err(|e| {
                // Most likely a slip in what the person wrote there by hand, which is
                // theirs to put right: written over, all of it would be gone.
                format!("nothing was changed: {} cannot be read ({e}). Put it right, then try again.", path.display())
            })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(format!("nothing was changed: {} cannot be read ({e}).", path.display())),
    };
    all[name] = serde_json::to_value(value).map_err(|e| e.to_string())?;
    let text = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
    crumpet_fetch::library::write_private(path, &text).map_err(|e| e.to_string())
}

/// Leave out what is switched off in a Crumpet app on this device. `goes_by`: whether the
/// catalog went by the anti-cheat list and by Crumpet's own tests to begin with.
pub(crate) fn go_by_switches(catalog: &mut Catalog, goes_by: (bool, bool), library: &Path) -> Switches {
    let switches = Switches::look(library);
    catalog.disabled = switches.disabled();
    catalog.ask_protondb(switches.asks(switches::PROTONDB));
    catalog.anticheat = goes_by.0 && switches.asks(switches::ANTICHEAT);
    catalog.own_tests = goes_by.1 && switches.asks(switches::OWN_TESTS);
    switches
}

impl Own {
    fn read(path: &Path) -> Own {
        let Ok(text) = std::fs::read(path) else { return Own::default() };
        serde_json::from_slice(&text).unwrap_or_else(|e| {
            eprintln!("{} cannot be read ({e}): none of it is used.", path.display());
            Own::default()
        })
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut demo = false;
    let mut platform = None;
    let mut sdk = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => {
                demo = true;
                args.remove(i);
            }
            "--list-platforms" => {
                println!("{}", PRESETS.join("\n"));
                return ExitCode::SUCCESS;
            }
            "--as" if i + 1 < args.len() => {
                let name = args.remove(i + 1);
                args.remove(i);
                match Platform::preset(&name) {
                    Some(p) => platform = Some(p),
                    None => {
                        eprintln!("unknown platform \"{name}\". Known: {}", PRESETS.join(", "));
                        return ExitCode::from(2);
                    }
                }
            }
            "--sdk" if i + 1 < args.len() => {
                let level = args.remove(i + 1);
                args.remove(i);
                match level.parse::<u32>() {
                    Ok(level) => sdk = Some(level),
                    Err(_) => {
                        eprintln!("\"{level}\" is not an API level (34 is Android 14).");
                        return ExitCode::from(2);
                    }
                }
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("crumpet-fetch {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }
    let pretending = platform.is_some();
    let mut platform = platform.unwrap_or_else(Platform::detect);
    if let (Some(device), Some(level)) = (platform.android.as_mut(), sdk) {
        device.sdk = Some(level);
    }
    let dirs = Dirs::for_current_user();
    // What is kept about an unfinished download goes where only Crumpet Market writes.
    crumpet_fetch::http::keep_resume_notes_in(&dirs.cache.join("resume")); // (not shown)
                                                                           // The command is a client like any other: settings of its own (`fetch`), and the
                                                                           // library every Crumpet client shares.
    let state_path = Files::of(&dirs.config, "fetch", demo);
    // What an assistant is told goes to the company behind it: it is answered without the
    // person's sign-ins, and without the recipes, repositories and stores they added themselves.
    let for_an_assistant = args.first().is_some_and(|command| command == "mcp");
    let mut saved = if for_an_assistant { Library::default() } else { Library::open(&state_path.library).0 };
    let own = Own::read(&state_path.settings);
    // A sign-in the app has put in the system's keyring is read from there (read
    // only: what the command line saves is the library, never a sign-in).
    // Not asked for where the token is given another way, and not waited for long.
    if !pretending
        && !demo
        && !for_an_assistant
        && !saved.sign_ins.keys_id.is_empty()
        && std::env::var_os("GITHUB_TOKEN").is_none()
    {
        let vault = crumpet_fetch_accounts::secrets::open(&dirs.config, &saved.sign_ins.keys_id);
        crumpet_fetch_accounts::secrets::Keeper::new(vault)
            .fill(&mut saved.sign_ins, std::time::Duration::from_secs(3));
    }
    // Windows programs, set up to run here through Proton: on the real device only.
    if !pretending && !demo {
        platform.offer_windows(!own.hide_windows_apps);
        platform.offer_android(own.show_android_apps);
        if platform.runs_android() {
            platform.know_google_play(crumpet_fetch_install::teacake::google_play_here(&dirs));
            if !for_an_assistant {
                take_in_from_play(&dirs, &state_path);
            }
        }
        if let Some(why) = platform.why_no_android().filter(|_| own.show_android_apps && !for_an_assistant) {
            eprintln!("Android apps are not shown: {why}");
        }
    }
    let token = std::env::var("GITHUB_TOKEN").ok().or(Some(saved.sign_ins.github_token.clone()));
    let token = token.filter(|_| !for_an_assistant);
    // Prices are those of the country in the settings, else the one the system is set to.
    let country = crumpet_fetch::region::country(&own.country)
        .or_else(crumpet_fetch::region::from_env)
        .unwrap_or_else(|| "US".to_string());
    let catalog = if demo {
        Catalog::demo(platform)
    } else {
        Catalog::live_for(platform, token, &if for_an_assistant { mcp::dirs(&dirs) } else { dirs.clone() }, &country)
    };
    let mut catalog = catalog;
    catalog.know_android_here(crumpet_fetch_install::teacake::here(&dirs, &saved));
    catalog.include_prereleases = own.include_prereleases;
    // The language texts are wanted in where a source has several: the system's.
    let language = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| std::env::var(name).ok());
    let language = language.as_deref().and_then(|said| said.split(['.', '@']).next()).unwrap_or("en");
    let catalog_language = if matches!(language, "C" | "POSIX" | "") { "en" } else { language };
    catalog.set_language(catalog_language);
    let mut repositories = own.repositories.settings();
    if for_an_assistant {
        repositories.added.clear();
    }
    catalog.use_repositories(&repositories);
    // What finds or shows something goes by Family mode as the apps do. What looks after
    // the programs already here does not: their updates are for everyone's good.
    let finds = ["discover", "category", "tag", "search", "show", "install", "archive", "indexers"]; // (not shown)
    let family = Family::look(&state_path.library).policy();
    if args.first().is_some_and(|command| finds.contains(&command.as_str())) {
        catalog.set_parental(family);
    }
    if !demo && !for_an_assistant {
        own.stores.use_in(&mut catalog, &dirs);
    }
    // The sources and the places asked about an app that the person switched off in a
    // Crumpet app are off here too. (Windows and Android apps have settings of the
    // command's own, from before.)
    //
    // An assistant's end reads them itself, at every question. (It starts before the
    // system's keyring is reached, which it has no use for.)
    if for_an_assistant && args.len() == 1 {
        return ended(mcp::run(catalog, &state_path));
    }
    let goes_by = (catalog.anticheat, catalog.own_tests);
    let switches = go_by_switches(&mut catalog, goes_by, &state_path.library);

    let keeper = stores::keeper(&dirs, &saved.sign_ins.keys_id);
    if !demo && matches!(args.first().map(String::as_str), Some("show" | "install" | "library" | "updates" | "upgrade"))
    {
        stores::know_bought(&catalog, &keeper);
    }

    let result = match args.first().map(String::as_str) {
        Some("device") => {
            device(&catalog);
            Ok(())
        }
        Some("discover") => {
            // (The order is by the stores' own numbers, asked for once a day.)
            if !demo {
                catalog.load_charts(&dirs.cache);
            }
            discover(&catalog);
            Ok(())
        }
        Some("category") if args.len() <= 2 => {
            category(&catalog, args.get(1).map(String::as_str));
            Ok(())
        }
        Some("tag") if args.len() > 2 => {
            tagged(&catalog, &args[1], &args[2..].join(" "));
            Ok(())
        }
        Some("search") if args.len() > 1 => {
            search(&catalog, &args[1..].join(" "));
            Ok(())
        }
        Some("show") if args.len() == 2 => show(&catalog, &args[1]),
        Some("install") if args.len() >= 2 => install_cmd(&catalog, &dirs, &keeper, &state_path, &args[1], args.get(2)),
        Some("system") if args.len() <= 2 && !demo => system(&catalog, args.get(1).map(String::as_str)),
        Some("doctor") => doctor(&catalog, demo),
        Some("export") if args.len() <= 2 => export(&state_path, args.get(1)),
        Some("import") if args.len() == 2 => import(&state_path, &args[1]),
        Some("library") => {
            library(&catalog, &state_path, false);
            Ok(())
        }
        Some("updates") => {
            library(&catalog, &state_path, true);
            Ok(())
        }
        Some("upgrade") => upgrade(&catalog, &dirs, &keeper, &state_path, &args[1..]),
        Some("remove") if args.len() == 2 => remove(&dirs, &state_path, &own.stores, &args[1]),
        Some("scan") => {
            scan(&args[1..]);
            Ok(())
        }
        Some("elsewhere") if !pretending && !demo && matches!(args.len(), 1 | 3) => {
            elsewhere(&catalog, &dirs, &saved, args.get(1).map(String::as_str), args.get(2))
        }
        Some("qbittorrent") if args.len() >= 4 => qbittorrent(&catalog, &args[1..]),
        Some("torrent") if args.len() == 3 => fetch_torrent(&args[1], &args[2]),
        // As in the apps: what people upload is not searched for, since nothing says what
        // of it is for adults.
        Some("archive" | "indexers") if family.family_mode => {
            Err("This is not available while Family mode is on.".to_string())
        }
        Some("indexers") if args.len() >= 2 => indexers(&catalog, &args[1..]),
        Some("archive") if args.len() >= 2 => {
            // crumpet-fetch archive [--unstated] <words>: what the Internet Archive search finds.
            let unstated = args[1] == "--unstated";
            let words = args[1 + usize::from(unstated)..].join(" ");
            let http = catalog.http();
            match crumpet_fetch::archive::search(http.as_ref(), &words, unstated) {
                Ok(found) => {
                    for (one, rights) in found.iter().take(12) {
                        println!("{:>14}  {:16}  {}", one.size.unwrap_or(0), rights, one.name);
                    }
                    println!("{} found", found.len());
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Some("recipe") if args.len() >= 3 && args[1] == "check" => recipe_check(&catalog, &args[2..]),
        Some("recipe") if args.len() == 3 && args[1] == "share" => recipe_share(&catalog, &args[2]),
        Some("recipe") if (3..=4).contains(&args.len()) && args[1] == "index" => recipe_index(&args[2], args.get(3)),
        Some("run-recipe") if args.len() >= 3 && args[1] == "check" => run_recipe_check(&args[2..]),
        Some("run-recipe") if (3..=4).contains(&args.len()) && args[1] == "index" => {
            run_recipe_index(&args[2], args.get(3))
        }
        Some("run-recipe") if (3..=4).contains(&args.len()) && args[1] == "from-lutris" => {
            run_recipe_from_lutris(&catalog, &args[2], args.get(3))
        }
        Some("tested") if args.len() >= 8 && args[1] == "new" => tested_new(&catalog, demo, &args[2..]),
        Some("tested") if args.len() >= 3 && args[1] == "check" => tested_check(&args[2..]),
        Some("tested") if (3..=4).contains(&args.len()) && args[1] == "index" => tested_index(&args[2], args.get(3)),
        Some("meta") if args.len() >= 2 => meta::run(&catalog, &dirs.cache, &dirs.config, &switches, &args[1..]),
        Some("listen") if !demo => {
            listen::run(&catalog.http(), &dirs.cache, &country, catalog_language, family, &args[1..])
        }
        // (What a shop writes nobody has looked at.)
        Some("copies") if family.family_mode => Err("Copies for sale are not looked for in Family mode.".into()),
        Some("copies") if args.len() >= 3 => copies::run(&catalog, &state_path.library, &country, &args[1..]),
        Some("repos") if !demo => repos(&mut catalog, &own.repositories, &state_path.settings, &args[1..]),
        Some("makers") => makers(&catalog, &args[1..]),
        Some("store") if !demo => stores::run(&catalog, &own.stores, &dirs, &keeper, &state_path.settings, &args[1..]),
        Some("server") if !demo => servers::run(&catalog, &dirs, &args[1..]),
        Some("plugin") if !demo || args.get(1).is_none_or(|what| what != "add") => {
            plugins::run(&catalog, &own.stores, &dirs, &state_path.settings, &args[1..])
        }
        Some("classify") if args.len() == 2 => {
            classify(&catalog, &args[1]);
            Ok(())
        }
        Some("made-with") if args.len() == 2 => made_with(&catalog, &args[1]),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    ended(result)
}

fn ended(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn device(catalog: &Catalog) {
    println!("{}", catalog.platform.title());
    for (k, v) in catalog.platform.facts() {
        println!("  {k:<20} {v}");
    }
    let sources: Vec<_> = catalog.active_sources().iter().map(|s| s.label()).collect();
    println!("  {:<20} {}", "Sources", sources.join(", "));
}

fn discover(catalog: &Catalog) {
    catalog.look_up_featured_ages();
    for section in catalog.featured() {
        println!("{}", section.title);
        for app in section.apps {
            println!("  {:<38} {}", app.id.to_string(), app.summary);
        }
        println!();
    }
}

fn category(catalog: &Catalog, name: Option<&str>) {
    let Some(name) = name else {
        for title in catalog.categories() {
            println!("{title}");
        }
        return;
    };
    let lists = catalog.category_lists(name, 30);
    if lists.is_empty() {
        println!("Nothing here is filed under \"{name}\".");
    }
    for list in lists {
        println!("{} ({})", list.title, list.apps.len());
        for app in list.apps {
            let kinds = app.categories.iter().copied().chain(app.game_kind).collect::<Vec<_>>().join(" ");
            println!("  {:<44} {:<24} {}", app.id.to_string(), kinds, app.name);
        }
        println!();
    }
}

/// The games filed under a tag of a game, as pressing it on the game's page lists them.
fn tagged(catalog: &Catalog, of: &str, tag: &str) {
    let Some(apps) = AppId::parse(of).and_then(|of| catalog.tagged(tag, &[of], 60)) else {
        println!("No games are filed under \"{tag}\" here. Try: crumpet-fetch search {tag}");
        return;
    };
    for app in apps {
        let liked = app.rating.map(|rating| format!("{:.0}% of {}", rating.stars * 20.0, rating.count));
        println!("  {:<44} {:<16} {}", app.id.to_string(), liked.unwrap_or_default(), app.name);
    }
}

/// What is known of an app that was typed and is not to be had here, in a line or two.
fn not_offered(absent: &crumpet_fetch::absent::Absent) -> String {
    use crumpet_fetch::absent::{Device, Why};
    let name = &absent.name;
    let list = |devices: &[Device]| devices.iter().map(|device| device.label()).collect::<Vec<_>>().join(", ");
    let said = match &absent.why {
        Why::NoSource => format!("{name} isn't offered here: none of the sources has it for this device."),
        Why::MadeFor(devices) => format!("{name} isn't offered here. Its makers have it for: {}.", list(devices)),
        Why::OfferedFor(devices) => format!("{name} isn't offered here. The sources have it for: {}.", list(devices)),
        Why::Closed { by, year, now } => {
            format!("{name} has closed. {by} ended it in {year} and moved people to {now}.")
        }
        Why::Unknown => format!("No app named \"{name}\" was found. These are the closest."),
    };
    match &absent.site {
        Some(site) => format!("{said}\nIts makers' page: {site}"),
        None => said,
    }
}

fn search(catalog: &Catalog, query: &str) {
    let outcome = catalog.search(query);
    if let Some(absent) = &outcome.absent {
        println!("{}\n", not_offered(absent));
    }
    for app in &outcome.apps {
        let pop = app.popularity.map(human_count).unwrap_or_default();
        println!(
            "{:<34} {:<12} {:<28} {}",
            app.id.to_string(),
            app.version.clone().unwrap_or_default(),
            app.install_label.clone().unwrap_or_default(),
            pop
        );
        if !app.summary.is_empty() {
            println!("    {}", app.summary);
        }
    }
    if outcome.apps.is_empty() {
        println!("Nothing installable on {} matches \"{query}\".", catalog.platform.title());
    }
    if outcome.hidden > 0 {
        println!("({} more matched but have no files for this machine)", outcome.hidden);
    }
    for e in outcome.errors {
        eprintln!("warning: {e}");
    }
}

fn parse_id(id: &str) -> Result<AppId, String> {
    AppId::from_user_input(id).ok_or_else(|| format!("\"{id}\" is not an app id; use github:owner/repo or aur:package"))
}

fn show(catalog: &Catalog, id: &str) -> Result<(), String> {
    let details = catalog.details(&parse_id(id)?).map_err(|e| e.to_string())?;
    let s = &details.summary;
    println!("{} by {}  ({})", s.name, s.author, crumpet_fetch::merge::source_label(s));
    if !s.summary.is_empty() {
        println!("{}", s.summary);
    }
    if let Some(w) = &s.warning {
        println!("! {w}");
    }
    for mark in &details.marks {
        println!("  {}: {}", mark.group().label(), mark.label());
    }
    print_needs(catalog, &s.id, s.installed_version.is_some());
    let Some(release) = details.release else {
        println!("\n{}", details.unavailable_reason.unwrap_or_default());
        return Ok(());
    };
    if let Some(installed) = &s.installed_version {
        println!("Installed on this system: {installed}");
    }
    if release.published.is_empty() {
        println!("\nVersion {}", release.version);
    } else {
        println!("\nRelease {} ({})", release.version, release.published);
    }
    if let Some(reason) = &details.unavailable_reason {
        println!("{reason}");
    } else {
        println!("Works on {}:", catalog.platform.title());
    }
    for (n, o) in release.options.iter().enumerate() {
        let mark = if n == 0 { "*" } else { " " };
        println!("{mark} {}. {:<46} {:<30} {}", n + 1, o.asset.name, o.label(), human_size(o.asset.size));
        if let Some(note) = &o.verdict.note {
            println!("       note: {note}");
        }
        if let Some(digest) = &o.asset.digest {
            println!("       {digest}");
        }
        if let Some(needs) = &o.info.android {
            let mut asks = vec![format!("API level {} or newer", needs.min_sdk)];
            asks.extend(needs.features.iter().cloned());
            println!("       asks for: {}", asks.join(", "));
            if !needs.signers.is_empty() {
                println!("       signed with: {}", needs.signers.join(", "));
            }
        }
        if let Some(cmd) = &o.plan.command {
            println!("       $ {cmd}");
        }
    }
    if !release.hidden.is_empty() {
        println!("Hidden ({}):", release.hidden.len());
        for h in &release.hidden {
            println!("    {:<46} {}", h.name, h.reason);
        }
    }
    // What is said of its safety: the source's five things, and the app's own.
    let own = catalog.safety(&s.id);
    let mut facts = crumpet_fetch::safety::of_app(s, release.options.first(), own, &catalog.platform.os_name);
    if catalog.is_built_in(&s.id) {
        crumpet_fetch::safety::as_part_of_system(&mut facts);
    }
    println!("\nSafety:");
    for fact in facts {
        let mark = match fact.mark {
            crumpet_fetch::safety::Mark::Good => "+",
            crumpet_fetch::safety::Mark::Note => "-",
            crumpet_fetch::safety::Mark::Risk => "!",
        };
        println!("  {mark} {}", fact.text);
    }
    Ok(())
}

/// Whether this computer can run a game, line by line, where its store says what it needs.
/// (The games are taken to go where the person's own files are.)
fn print_needs(catalog: &Catalog, id: &AppId, installed: bool) {
    let Some(needs) = catalog.needs(id) else { return };
    let needs = if installed { needs.once_installed() } else { needs };
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    let Some(here) = crumpet_fetch::computer::Computer::here(&catalog.platform, std::path::Path::new(&home)) else {
        return;
    };
    let answer = needs.on(&here);
    let parts: Vec<&str> = answer.overall.parts().iter().map(|part| part.label()).collect();
    let said = parts.is_empty() || answer.overall == crumpet_fetch::needs::Overall::NoRoom;
    let about = if said { String::new() } else { format!(": {}", parts.join(", ")) };
    println!("\n{}{about}", answer.overall.label());
    for (title, lines) in [("Minimum", &answer.minimum), ("Recommended", &answer.recommended)] {
        if !lines.is_empty() {
            println!("  {title}:");
        }
        for line in lines {
            let known = |text: &str| if text.is_empty() { "not known".to_string() } else { text.to_string() };
            let (part, verdict) = (line.part.label(), line.verdict.label());
            println!("    {part:<24} {verdict:<12} asked: {}; here: {}", known(&line.asked), known(&line.here));
        }
    }
}

/// `repos …`: the F-Droid-format repositories, as a client's Settings would have them.
fn repos(catalog: &mut Catalog, chosen: &Repositories, settings: &Path, args: &[String]) -> Result<(), String> {
    use crumpet_fetch::fdroid::{self, cache::Refreshed};
    let mut chosen = chosen.clone();
    let word = |n: usize| args.get(n).map(String::as_str);
    match (word(0), word(1)) {
        (None, _) => {
            let kept = |id: &str| {
                let state = std::fs::read(Dirs::for_current_user().cache.join("repos").join(id).join("state.json"));
                let state: Option<fdroid::cache::State> = state.ok().and_then(|text| serde_json::from_slice(&text).ok());
                state.filter(|state| state.timestamp > 0).map_or("nothing kept".to_string(), |state| {
                    format!("{} apps kept, as of {}", state.apps, crumpet_fetch::model::date_from_unix((state.timestamp / 1000) as i64))
                })
            };
            let known = &fdroid::known::FDROID;
            println!("on   {:<18} {}\n     {:<18} {}  ({})", known.id, known.about, "", known.address, kept(known.id));
            for listed in fdroid::listed(&chosen.settings()) {
                let on = if listed.on { "on " } else { "off" };
                println!("{on}  {:<18} {}\n     {:<18} {}  ({})", listed.id, listed.about, listed.name, listed.address, kept(&listed.id));
            }
            Ok(())
        }
        (Some("refresh"), flag) => {
            for (name, done) in catalog.refresh_repositories(flag == Some("--now")) {
                match done {
                    Ok(Refreshed::NotDue) => println!("{name}: asked recently, not asked again"),
                    Ok(Refreshed::Unchanged) => println!("{name}: unchanged"),
                    Ok(Refreshed::CaughtUp) => println!("{name}: caught up from its list of changes"),
                    Ok(Refreshed::ReadWhole) => println!("{name}: read whole"),
                    Err(error) => {
                        let told = error.told(&name);
                        println!("{name}: {}", told.summary);
                        if !told.detail.is_empty() {
                            println!("    {}", told.detail);
                        }
                    }
                }
            }
            Ok(())
        }
        (Some(what @ ("look" | "add")), Some(link)) => {
            let offer = catalog.look_at_repository(link).map_err(|error| {
                let told = error.told("the repository");
                match told.detail.is_empty() {
                    true => told.summary,
                    false => format!("{}\n{}", told.summary, told.detail),
                }
            })?;
            println!("{}\n{}", offer.name, offer.description.trim());
            println!("Address:     {}\nFingerprint: {}\nApps:        {}", offer.address, offer.fingerprint, offer.apps);
            println!("\n{}\n{}", offer.warning, offer.detail);
            if offer.unchecked {
                println!("{}", crumpet_fetch::plugins::UNCHECKED);
            }
            match (what, offer.built_in) {
                ("add", Some(id)) => {
                    chosen.switched.retain(|(known, _)| known != id);
                    chosen.switched.push((id.to_string(), true));
                    chosen.save(settings)?;
                    println!("\nIt is one of the built-in repositories ({id}): switched on.");
                }
                ("add", None) => {
                    let added = offer.accept();
                    chosen.added.retain(|seen| seen.address != added.address);
                    chosen.added.push(AddedRepository {
                        name: added.name,
                        address: added.address,
                        fingerprint: added.fingerprint,
                        on: true,
                    });
                    chosen.save(settings)?;
                    println!("\nAdded as {}.", offer.id);
                }
                // Only looked at: what was fetched to look is not kept.
                _ => catalog.forget_repository(&offer),
            }
            Ok(())
        }
        (Some(what @ ("on" | "off" | "remove")), Some(id)) => {
            let all = fdroid::listed(&chosen.settings());
            let listed = all.iter().find(|listed| listed.id == id).ok_or(format!("there is no repository \"{id}\"; see `crumpet-fetch repos`"))?;
            match (what, listed.built_in) {
                ("remove", true) => return Err(format!("{} is built in: it can be switched off, not removed", listed.name)),
                ("remove", false) => chosen.added.retain(|added| added.address.trim_end_matches('/') != listed.address),
                (_, true) => {
                    chosen.switched.retain(|(known, _)| known != id);
                    chosen.switched.push((id.to_string(), what == "on"));
                }
                (_, false) => {
                    for added in chosen.added.iter_mut().filter(|added| added.address.trim_end_matches('/') == listed.address) {
                        added.on = what == "on";
                    }
                }
            }
            chosen.save(settings)?;
            println!("{}: {}", listed.name, match what { "on" => "on", "off" => "off", _ => "removed" });
            Ok(())
        }
        _ => Err("usage: crumpet-fetch repos [refresh [--now] | look <link> | add <link> | on <id> | off <id> | remove <id>]".to_string()),
    }
}

/// Crumpet Market is never put in place from here: it takes a new copy of itself only
/// where GitHub's signed record says its own release workflow built the file, and that
/// check is the app's.
const NOT_ITSELF: &str =
    "Crumpet Market looks after itself: open it to update it. A first copy is at https://github.com/OnCrumpet/Crumpet-Market";

fn install_cmd(
    catalog: &Catalog,
    dirs: &Dirs,
    keeper: &crumpet_fetch_accounts::secrets::Keeper,
    state_path: &Files,
    id: &str,
    choice: Option<&String>,
) -> Result<(), String> {
    let asked = parse_id(id)?;
    if crumpet_fetch::model::is_itself(&asked) {
        return Err(NOT_ITSELF.to_string());
    }
    // (One of a project's several apps may be here under the project's own id.)
    let library = Library::open(&state_path.library).0;
    let (details, known) = catalog.details_here(&asked, &library.of_project(&asked)).map_err(|e| e.to_string())?;
    let known = known.unwrap_or(asked);
    // (Under a name it has not had yet, too.)
    if crumpet_fetch::model::is_itself(&details.summary.id) {
        return Err(NOT_ITSELF.to_string());
    }
    let release = details.release.clone().ok_or_else(|| details.unavailable_reason.clone().unwrap_or_default())?;
    let n: usize = match choice {
        Some(c) => c.parse().map_err(|_| format!("\"{c}\" is not an option number"))?,
        None => 1,
    };
    let option = release.options.get(n.wrapping_sub(1)).ok_or_else(|| {
        details
            .unavailable_reason
            .clone()
            .unwrap_or_else(|| format!("there is no option {n}; see `crumpet-fetch show {id}`"))
    })?;
    if option.plan.action == crumpet_fetch::plan::Action::NewSystem {
        // (Where it goes is chosen on a page, and gigabytes are not fetched for nothing.)
        return Err(format!("Open Crumpet Market to install {}.", details.summary.name));
    }
    for step in &option.plan.steps {
        println!("- {step}");
    }
    if option.plan.action == crumpet_fetch::plan::Action::AiModel {
        terms_accepted(&details.summary)?;
    }
    let mut said_yes_to = Vec::new();
    if option.plan.action == crumpet_fetch::plan::Action::SetUpGooglePlay {
        google_play_accepted(&catalog.platform, dirs)?;
        said_yes_to.push(crumpet_fetch::teacake::googles_terms().key);
    }
    let http = catalog.http();
    let mut last = 0;
    // (Under the name its project had before, too: it is the same app.)
    let own = details.summary.id.to_string();
    let here = library.installed(&own).or_else(|| library.installed(&known.to_string()));
    // Asked for by name, so said and not stopped at.
    let seen = catalog.seen_now(&details.summary);
    for change in changed(here, &details.summary, &seen) {
        eprintln!("Changed since you installed it: {change}");
    }
    said_yes_to.extend(held(here));
    let outcome = stores::with_sign_in(catalog, keeper, &option.asset.url, || {
        install::execute_for(
            Some(install::ForApp { id: &own, here }),
            &crumpet_fetch_install::os::RealHost,
            &option.plan,
            &option.asset,
            http.as_ref(),
            dirs,
            // Tests of this program must not open a file manager on whoever runs them.
            &|path: &std::path::Path| match std::env::var_os("CRUMPET_NO_OPEN") {
                Some(_) => Ok(()),
                None => install::open_with_system(path),
            },
            &said_yes_to,
            &mut |done, total| {
                if let Some(total) = total.filter(|t| *t > 0) {
                    let pct = done * 100 / total;
                    if pct >= last + 10 {
                        last = pct;
                        eprintln!("  {pct}%");
                    }
                }
                true
            },
        )
    })
    .map_err(|e| why_not(&e, &details.summary.name))?;
    println!("{}", outcome.message);
    record(dirs, state_path, &known, &details, &release.version, option, &outcome, seen)
}

/// Google Play is put on this computer once the person has read what that means.
fn google_play_accepted(platform: &Platform, dirs: &Dirs) -> Result<(), String> {
    use crumpet_fetch_install::teacake::{droidloom_is_here, microg_here, MicroG};
    let for_microg = droidloom_is_here(dirs) && microg_here(dirs, false) == MicroG::Here;
    for line in crumpet_fetch::teacake::before_google_play(platform, for_microg) {
        eprintln!("{line}");
    }
    let terms = crumpet_fetch::teacake::googles_terms();
    eprint!("{}\n  {}\nSet up Google Play? [y/N] ", terms.name, terms.url);
    let mut said = String::new();
    let _ = std::io::stdin().read_line(&mut said);
    match said.trim().to_lowercase().as_str() {
        "y" | "yes" => Ok(()),
        _ => Err("Google Play was not set up, and nothing was installed.".to_string()),
    }
}

/// Apps that came from Google Play since this program last sent the person there for them.
fn take_in_from_play(dirs: &Dirs, state_path: &Files) {
    let came = crumpet_fetch_install::teacake::kept_from_play(dirs, &Library::open(&state_path.library).0);
    if came.is_empty() {
        return;
    }
    let kept = state_to_change(state_path).and_then(|(mut state, mut was)| {
        came.iter().for_each(|app| state.record_install(app.entry(now_unix())));
        state.save_beside(&state_path.library, &mut was).map_err(|e| e.to_string())
    });
    if let Err(why) = kept {
        eprintln!("An app from Google Play is here, but not in the library: {why}");
    }
}

/// An AI model with terms of its maker's own is fetched once the person has said yes to them.
fn terms_accepted(app: &crumpet_fetch::model::AppSummary) -> Result<(), String> {
    for terms in &app.agreements {
        eprint!("{}\n  {}\nDo you accept this? [y/N] ", terms.name, terms.url);
        let mut said = String::new();
        let _ = std::io::stdin().read_line(&mut said);
        if !matches!(said.trim().to_lowercase().as_str(), "y" | "yes") {
            return Err("Not installed: its terms were not accepted.".to_string());
        }
    }
    Ok(())
}

/// What is no longer as it was when the person installed this app (see `guard`).
fn changed(
    here: Option<&InstalledApp>,
    app: &crumpet_fetch::model::AppSummary,
    now: &crumpet_fetch::guard::Seen,
) -> Vec<String> {
    let before = here.and_then(|here| here.seen.as_ref());
    before.map(|before| crumpet_fetch::guard::changes(app.id.source, before, now)).unwrap_or_default()
}

/// The Flatpak app a library entry holds, which a new file for it may update. Nothing
/// is asked here, so a file that would take another app's place is refused.
fn held(entry: Option<&InstalledApp>) -> Vec<String> {
    entry.filter(|entry| !entry.flatpak.is_empty()).map(|entry| install::holds(&entry.flatpak)).into_iter().collect()
}

/// Why an install did not go through. Of one that would take another app's place, with
/// the way to go on from a terminal.
fn why_not(error: &crumpet_fetch::Error, name: &str) -> String {
    match error {
        crumpet_fetch::Error::Told(told) => match &told.action {
            crumpet_fetch::told::Action::AllowReplacing { id, .. } => {
                format!(
                    "{} Both go by the name {id}. To have this one instead, uninstall the other first.",
                    error.told(name).summary
                )
            }
            // (With why: there is no page here to say it on.)
            _ if !told.detail.is_empty() => format!("{} {}", error.told(name).summary, told.detail),
            _ => error.told(name).summary,
        },
        _ => error.to_string(),
    }
}

/// Keep an install that went through in the library, as the app does (see
/// `install::finish`): its entry, its menu entry, and the file of the version before
/// taken away.
#[allow(clippy::too_many_arguments)]
fn record(
    dirs: &Dirs,
    state_path: &Files,
    asked: &AppId,
    details: &crumpet_fetch::model::AppDetails,
    version: &str,
    option: &crumpet_fetch::model::InstallOption,
    outcome: &install::Outcome,
    seen: crumpet_fetch::guard::Seen,
) -> Result<(), String> {
    use install::finish::{self, Keeper, Step};
    if finish::keeper_after(&option.plan.action, details.summary.id.source, outcome) != Keeper::Library {
        return Ok(());
    }
    let (mut state, mut was) = state_to_change(state_path).map_err(|e| format!("installed, but {e}"))?;
    let id = details.summary.id.to_string();
    // Its project was renamed since: what was here under the old name is this app.
    if state.follow_rename(asked, &details.summary.id) {
        install::rename_menu_entry(dirs, &asked.to_string(), &id);
    }
    let before = state.installed(&id).cloned();
    let mut finished = finish::finish(finish::Done {
        summary: &details.summary,
        name: &details.summary.name,
        version,
        label: &option.label(),
        file_name: &option.asset.name,
        outcome,
        before: before.as_ref(),
        // A newer Crumpet Market is the store, not one more app: its own menu entry.
        is_bilby: crumpet_fetch::model::is_itself(&details.summary.id),
        kept_at: None,
        seen: Some(seen),
        offered: None,
        now: now_unix(),
    });
    for step in &finished.steps {
        match step {
            Step::MenuEntry { id, name, file } => {
                if install::add_menu_entry(dirs, id, name, file).is_ok() {
                    println!("Added to your app menu.");
                }
            }
            Step::RemoveOld(old) => {
                install::replace_old(dirs, &state, &mut finished.entry, old);
            }
            Step::BecomeStore(file) => {
                install::repoint_self(dirs, file);
            }
        }
    }
    // Extra content for a GOG game went into that game: it leaves the library with it.
    finished.entry.inside = install::gog::put_into(&option.asset.url, outcome).unwrap_or_default();
    state.record_install(finished.entry);
    let done = install::clear_left_behind(dirs, &state, None);
    state.forget_left_behind(&done);
    state
        .save_beside(&state_path.library, &mut was)
        .map(|_| ())
        .map_err(|e| format!("installed, but the library could not be saved: {e}"))
}

/// Install the updates the library's apps have: every one, or those named. As in the
/// app: the best file for this computer, and not an app held at its version or an
/// update the person chose to skip. What the app would ask about or do its own way is
/// left to it, and said: Crumpet Market itself, an app whose publisher or build is no
/// longer the one the person installed, and a file of the person's own that is kept
/// where they put it.
fn upgrade(
    catalog: &Catalog,
    dirs: &Dirs,
    keeper: &crumpet_fetch_accounts::secrets::Keeper,
    state_path: &Files,
    named: &[String],
) -> Result<(), String> {
    let state = Library::open(&state_path.library).0;
    // (What runs the Android apps is no entry of the library, and is renewed with all of it.)
    if named.is_empty() {
        use crumpet_fetch_install::teacake::Renewed;
        match crumpet_fetch_install::teacake::renew(catalog.http().as_ref(), dirs, &mut |_, _| true) {
            Ok(Renewed::Yes) => {
                println!("What runs your Android apps was updated. It is used the next time you open one.")
            }
            Ok(Renewed::NotNeeded) => {}
            Ok(Renewed::SystemsIsOld) => eprintln!(
                "Your system's Teacake is too old to keep Android apps away from your saved passwords. Update it the way you installed it."
            ),
            Ok(Renewed::StillOld) => {
                eprintln!("What runs your Android apps is still an older version. A newer one could not be had.")
            }
            Err(e) => eprintln!("What runs your Android apps could not be updated: {}", why_not(&e, "Teacake")),
        }
    }
    let wanted: Vec<&InstalledApp> = state
        .library
        .iter()
        .filter(|app| named.is_empty() || named.iter().any(|id| id.eq_ignore_ascii_case(&app.id)))
        .collect();
    if let Some(unknown) = named.iter().find(|id| !wanted.iter().any(|app| app.id.eq_ignore_ascii_case(id))) {
        return Err(format!("{unknown} is not in the library; see `crumpet-fetch library`"));
    }
    if named.iter().any(|id| crumpet_fetch::model::names_itself(id)) {
        return Err(NOT_ITSELF.to_string());
    }
    // (Only what has an id that can be read: each answer below is matched to its app
    // by its place in the list.)
    let mut wanted: Vec<_> = wanted.into_iter().filter(|a| AppId::parse(&a.id).is_some()).collect();
    // (A game in the cloud is a link: it is only worth a word where it was asked about.)
    let left_out = |app: &InstalledApp| app.without_updates() && (!named.is_empty() || app.id.starts_with("amazon:"));
    let others = wanted.iter().filter(|app| left_out(app)).count();
    for app in wanted.iter().filter(|app| left_out(app)) {
        println!("{}: {}", app.id, nobody_looks(app));
    }
    wanted.retain(|app| !app.without_updates());
    if wanted.is_empty() && others > 0 {
        return Ok(());
    }
    // Only games in the cloud: nothing was looked at, so nothing is said to be up to date.
    if wanted.is_empty() && !state.library.is_empty() {
        println!("There is nothing to update.");
        return Ok(());
    }
    let apps: Vec<_> = wanted.iter().filter_map(|a| Some((AppId::parse(&a.id)?, a.version.clone()))).collect();
    let statuses = catalog.check_updates(&apps);
    let (mut done, mut failed) = (0, 0);
    for (app, status) in wanted.iter().zip(statuses) {
        let UpdateStatus::Available { version, .. } = status else { continue };
        if app.held || version == app.skipped_version {
            println!("{}: {version} is there, left as you asked", app.id);
            continue;
        }
        if crumpet_fetch::model::names_itself(&app.id) {
            println!("{}: {version} is there. {NOT_ITSELF}", app.id);
            continue;
        }
        if !app.found_at.is_empty() {
            println!("{}: {version} is there. Crumpet Market updates {} where you keep it.", app.id, app.found_at);
            continue;
        }
        println!("{}: {} → {version}", app.id, app.version);
        let attempt = (|| -> Result<(), String> {
            // (The next version of what is installed: one project can have several programs.)
            let details = catalog.details_for(&parse_id(&app.id)?, Some(&app.version)).map_err(|e| e.to_string())?;
            if crumpet_fetch::model::is_itself(&details.summary.id) {
                return Err(NOT_ITSELF.to_string());
            }
            let seen = catalog.seen_now(&details.summary);
            let changes = changed(Some(app), &details.summary, &seen);
            if !changes.is_empty() {
                return Err(format!(
                    "it has changed since you installed it. {} To have it as it is now: crumpet-fetch install {}",
                    changes.join(" "),
                    app.id
                ));
            }
            let release =
                details.release.clone().ok_or_else(|| details.unavailable_reason.clone().unwrap_or_default())?;
            let option = release.options.first().ok_or("nothing for this computer in the new version")?;
            let http = catalog.http();
            let outcome = stores::with_sign_in(catalog, keeper, &option.asset.url, || {
                install::execute_for(
                    Some(install::ForApp { id: &details.summary.id.to_string(), here: Some(app) }),
                    &crumpet_fetch_install::os::RealHost,
                    &option.plan,
                    &option.asset,
                    http.as_ref(),
                    dirs,
                    &|path: &std::path::Path| match std::env::var_os("CRUMPET_NO_OPEN") {
                        Some(_) => Ok(()),
                        None => install::open_with_system(path),
                    },
                    &held(Some(app)),
                    &mut |_, _| true,
                )
            })
            .map_err(|e| why_not(&e, &app.name))?;
            record(dirs, state_path, &parse_id(&app.id)?, &details, &release.version, option, &outcome, seen)
        })();
        match attempt {
            Ok(()) => done += 1,
            Err(e) => {
                failed += 1;
                eprintln!("  could not be updated: {e}");
            }
        }
    }
    match (done, failed) {
        (0, 0) if others > 0 => println!("Everything else is up to date."),
        (0, 0) => println!("Everything is up to date."),
        _ => println!("{done} updated, {failed} not."),
    }
    if failed > 0 {
        return Err(format!("{failed} could not be updated"));
    }
    Ok(())
}

/// `makers …`: read a `crumpet.json`, from a file before it is published or from the
/// project it is in.
fn makers(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    let [given] = args else { return Err("usage: crumpet-fetch makers <crumpet.json, or a project>".into()) };
    let file = std::path::Path::new(given);
    let (makers, key) = match file.is_file() {
        true => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{given}: {e}"))?;
            (crumpet_fetch::makers::read(&text).map_err(|e| e.to_string())?, None)
        }
        false => {
            let id = AppId::parse(given).ok_or_else(|| format!("{given} is no file here and no project"))?;
            (catalog.makers_now(&id).map_err(|e| e.to_string())?, Some(id.key))
        }
    };
    let problems = makers.problems(key.as_deref());
    problems.iter().for_each(|problem| println!("- {problem}"));
    match problems.len() {
        0 => println!("Nothing wrong was found."),
        n => println!("{n} to look at."),
    }
    Ok(())
}

/// Take an app out of the library, and uninstall what the store put on this computer
/// for it: a file it placed (in its own Applications folder only), its menu entry, a
/// Flatpak. What the system's package manager installed is its to remove: that it is
/// still there is said.
fn remove(dirs: &Dirs, state_path: &Files, stores: &stores::Stores, id: &str) -> Result<(), String> {
    let (mut state, mut was) = state_to_change(state_path)?;
    let entry = state.remove(id).ok_or_else(|| format!("{id} is not in the library; see `crumpet-fetch library`"))?;
    // What Scoop or Homebrew installed for the store is theirs to take off, and they are
    // asked to: neither needs a password for it. (Until they have, it stays in the library.)
    let theirs = AppId::parse(&entry.id).filter(|id| {
        let formula = crumpet_fetch::source::linuxbrew::FORMULA;
        id.source == SourceKind::Scoop || (id.source == SourceKind::Homebrew && id.key.starts_with(formula))
    });
    if let Some(removal) = theirs.as_ref().and_then(|id| install::removal(id, &Platform::detect())) {
        install::remove_with(&removal, dirs).map_err(|e| why_not(&e, &entry.name))?;
        println!("{} uninstalled {}.", theirs.as_ref().map(|id| id.source.label()).unwrap_or_default(), entry.name);
    }
    let path = entry.path.as_deref().map(std::path::Path::new);
    let stays = path.and_then(|path| crumpet_fetch_install::teacake::stays_behind(dirs, path));
    let is_model = path.is_some_and(crumpet_fetch_install::ai_models::is_model);
    let models = crumpet_fetch_install::ai_models::placed_for(dirs, &entry);
    let removed = install::remove_app(dirs, &state, &entry);
    // Android apps are Teacake's to remove. One that is still there stays in the library,
    // unless it stays for another entry that is started by the same file.
    if !removed && crumpet_fetch_install::teacake::is_still_here(dirs, &state, &entry) {
        return Err(format!("{} could not be removed: Teacake did not remove it. It is still here.", entry.name));
    }
    if !removed && install::itch::is_still_here(dirs, &entry) {
        return Err(format!(
            "{} could not be removed: it is being installed or updated, or its files could not be deleted. It is still here.",
            entry.name
        ));
    }
    // Nor is a model of many gigabytes forgotten while it is here.
    let anothers = state.library.iter().any(|other| other.path == entry.path);
    if !anothers && crumpet_fetch_install::ai_models::still_here(dirs, &entry) {
        let said = crumpet_fetch_install::said::model_stays(&entry.name);
        return Err(format!("{} {}", said.summary, said.detail));
    }
    if let Some(stays) = stays.filter(|_| removed) {
        println!("{stays}");
    }
    // (A model may have been in other places than the entry's own, and that be the person's.)
    for model in models.iter().filter(|model| !model.exists()) {
        println!("Removed {}", model.display());
    }
    if removed && !is_model {
        println!("Removed {}", entry.path.as_deref().unwrap_or_default());
    }
    install::remove_menu_entry(dirs, &entry.id);
    let bundled = Some(entry.flatpak.as_str()).filter(|f| install::flatpak_app_id_ok(f));
    let from_store = entry.id.strip_prefix("flatpak:").and_then(|key| key.split_once('/'));
    if let Some(app_id) = entry.id.strip_prefix("flathub:").or(from_store.map(|(_, app)| app)).or(bundled) {
        let removed = match from_store {
            Some((remote, _)) => install::uninstall_from_store(dirs, remote, app_id),
            None => install::uninstall_flatpak(dirs, app_id, bundled.is_some(), &stores.have().flatpaks).map(|()| true),
        };
        match removed {
            Ok(false) => println!("The copy of {app_id} from that store was not there any more."),
            Ok(true) => println!("Flatpak uninstalled {app_id}."),
            Err(_) => eprintln!("Flatpak could not uninstall {app_id}: run `flatpak uninstall {app_id}`."),
        }
    }
    state.save_beside(&state_path.library, &mut was).map_err(|e| format!("the library could not be saved: {e}"))?;
    println!("{} is no longer in the library.", entry.name);
    let systems = AppId::parse(&entry.id).is_some_and(|id| {
        use crumpet_fetch::model::SourceKind::*;
        matches!(id.source, Pacman | Apt | Dnf | Zypper | Apk | Aur | Snap | Winget | Homebrew)
    });
    let still = path.filter(|_| is_model && !entry.store_managed);
    if still.is_some_and(|path| crumpet_fetch_install::ai_models::find(dirs, path).is_some()) {
        println!("It is still in Jan: you got it there yourself, and can delete it there.");
    }
    // (A winget app set up here through Proton was the store's own, and is gone.)
    if systems && !entry.store_managed && theirs.is_none() {
        println!("It is still installed: your system's own package manager put it there, and removes it.");
    }
    Ok(())
}

fn library(catalog: &Catalog, state_path: &Files, check: bool) {
    let state = Library::open(&state_path.library).0;
    if state.library.is_empty() {
        println!("Nothing here yet. Apps you install with `crumpet-fetch install` are listed here.");
        return;
    }
    // Each answer beside the entry it is for: an entry whose id cannot be read is not
    // asked about, and must not shift the others' answers up by one.
    let mut statuses: Vec<Option<UpdateStatus>> = state.library.iter().map(|_| None).collect();
    if check {
        let (places, apps): (Vec<usize>, Vec<_>) = state
            .library
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.without_updates())
            .filter_map(|(i, a)| Some((i, (AppId::parse(&a.id)?, a.version.clone()))))
            .unzip();
        for (place, status) in places.into_iter().zip(catalog.check_updates(&apps)) {
            statuses[place] = Some(status);
        }
    }
    for (i, app) in state.library.iter().enumerate() {
        let status = match statuses[i].as_ref() {
            _ if check && app.without_updates() => nobody_looks(app).to_string(),
            Some(UpdateStatus::Available { version, .. }) if *version == app.skipped_version => {
                format!("up to date (skipping {version})")
            }
            Some(UpdateStatus::Available { version, .. }) => format!("update available: {version}"),
            Some(UpdateStatus::UpToDate) => "up to date".to_string(),
            Some(UpdateStatus::Unknown(why)) => format!("could not check: {why}"),
            None => String::new(),
        };
        println!("{:<34} {:<14} {:<28} {}", app.id, app.version_to_show(), app.label, status);
    }
}

/// Of an app nobody here looks for updates of (`InstalledApp::without_updates`), so that
/// nobody says it is up to date.
fn nobody_looks(app: &InstalledApp) -> &'static str {
    match app.id.starts_with("amazon:") {
        true => crumpet_fetch::source::theirs::NO_MORE_UPDATES,
        false => "There is nothing to update.",
    }
}

/// Write the library and favourites to a file (or standard output) to move or share.
fn export(state_path: &Files, to: Option<&String>) -> Result<(), String> {
    let text = Library::open(&state_path.library).0.backup_json().map_err(|e| e.to_string())?;
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("couldn't write {file}: {e}"))?;
            println!("Saved to {file}");
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// The state, to be changed and saved again: not where the file is there and could
/// not be read, since saving would replace the library and settings in it. Twice:
/// the second is kept as it was read, so that what Crumpet Market (or another
/// `crumpet-fetch`) writes while this one works is still there after the save.
fn state_to_change(state_path: &Files) -> Result<(Library, Library), String> {
    match Library::open(&state_path.library) {
        (_, Opened::Unreadable(why)) => {
            Err(format!("the library could not be saved: {} could not be read ({why})", state_path.library.display()))
        }
        (state, _) => Ok((state.clone(), state)),
    }
}

/// Merge an exported file into this device's library and favourites.
fn import(state_path: &Files, file: &str) -> Result<(), String> {
    let (mut state, mut was) = state_to_change(state_path)?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("couldn't read {file}: {e}"))?;
    let (apps, favourites) = state.restore(&text).map_err(|e| e.to_string())?;
    state.save_beside(&state_path.library, &mut was).map_err(|e| e.to_string())?;
    println!(
        "Added {apps} to the library and {favourites} to favourites. Run `crumpet-fetch updates` to see what is newer."
    );
    Ok(())
}

/// What waits for the system itself, and installing it: the same code the app's
/// device page runs.
fn system(catalog: &Catalog, what: Option<&str>) -> Result<(), String> {
    use crumpet_fetch_install::os;
    let host = os::RealHost;
    let report = os::describe(&host, &catalog.platform);
    if report.managers.is_empty() {
        return Err(match report.note.is_empty() {
            true => "there is nothing here that Crumpet Market can update".to_string(),
            false => report.note.clone(),
        });
    }
    let check = os::check_at(&host, &report, &Dirs::for_current_user().cache);
    for problem in &check.problems {
        eprintln!("{problem}");
    }
    // Before anything is changed: is this a moment an update could be cut off in?
    let ready = |waiting: &[os::Pending]| -> Result<(), String> {
        for note in os::preflight(&host, &report, waiting, true).map_err(|e| e.to_string())? {
            println!("{note}");
        }
        Ok(())
    };
    match what {
        None => {
            println!("{}: {} waiting", report.name, check.pending.len());
            for pending in &check.pending {
                println!("  {:<40} {} → {}  ({})", pending.name, pending.from, pending.to, pending.manager.label());
            }
            match &check.restart_failed {
                Some(why) => println!("The update was not applied when this device restarted. {why}"),
                None if check.restart_needed => println!("A restart is needed to finish an earlier update."),
                None => {}
            }
            if let Some(repair) = check.repair {
                println!("{} (`crumpet-fetch system repair`)", repair.why());
            }
            if let Some(newer) = &check.newer_release {
                println!("A newer release of this system is out: {newer}. Its own upgrader moves to it.");
            }
            Ok(())
        }
        // The system's packages and Flatpaks. The tools are run whatever the lists on
        // disk say is waiting: each fetches fresh lists itself, which a check without
        // a password cannot (a server just set up knows of nothing waiting). Firmware
        // is left out: it is asked for by name, never brought along.
        Some("update") => {
            let mut packages = report.clone();
            packages.managers.retain(|manager| *manager != os::Manager::Firmware);
            if packages.managers.is_empty() {
                return Err("there is nothing here but firmware; see `crumpet-fetch system firmware`".to_string());
            }
            ready(&[])?;
            os::update(&host, &packages, &mut |line| println!("{line}")).map_err(|e| e.to_string())?;
            said_after(&host, &report);
            Ok(())
        }
        // The firmware of this device and what is plugged into it, through fwupd.
        Some("firmware") => {
            let waiting: Vec<os::Pending> =
                check.pending.iter().filter(|p| p.manager == os::Manager::Firmware).cloned().collect();
            if waiting.is_empty() {
                println!("No firmware is waiting.");
                return Ok(());
            }
            ready(&waiting)?;
            os::update_waiting(&host, &report, &waiting, &mut |line| println!("{line}")).map_err(|e| e.to_string())?;
            said_after(&host, &report);
            Ok(())
        }
        // What an update that was cut off left behind, put right.
        Some("repair") => {
            if check.installing {
                return Err("an update is being installed right now; look again when it has finished".to_string());
            }
            let Some(repair) = check.repair else {
                println!("Nothing needs repairing.");
                return Ok(());
            };
            println!("{}", repair.why());
            os::repair(&host, repair, &mut |line| println!("{line}")).map_err(|e| e.to_string())?;
            said_after(&host, &report);
            Ok(())
        }
        Some(other) => Err(format!("`system {other}` is not something crumpet-fetch does; see `crumpet-fetch help`")),
    }
}

/// How things stand once the tools have run.
fn said_after(host: &dyn crumpet_fetch_install::os::Host, report: &crumpet_fetch_install::os::Report) {
    let after = crumpet_fetch_install::os::check(host, report);
    println!("Done. {} still waiting.", after.pending.len());
    if after.restart_needed {
        println!("Restart this device to finish.");
    }
}

/// A self-check against whatever the catalog talks to. Each line is one thing a person
/// would otherwise discover by something not working.
fn doctor(catalog: &Catalog, demo: bool) -> Result<(), String> {
    // Probe with an app the featured list says exists for this machine.
    let first = catalog.featured().into_iter().flat_map(|s| s.apps).find(|a| a.id.source == SourceKind::GitHub);
    let (query, probe) = match &first {
        Some(app) => (app.name.clone(), app.id.clone()),
        None => ("ripgrep".to_string(), AppId::new(SourceKind::GitHub, "BurntSushi/ripgrep")),
    };
    let query = query.as_str();
    let mut problems = 0;
    let mut report = |ok: bool, line: String| {
        println!("{} {line}", if ok { "ok  " } else { "FAIL" });
        if !ok {
            problems += 1;
        }
    };

    println!("Checking as {}{}", catalog.platform.title(), if demo { " (demo catalog)" } else { "" });
    let sources: Vec<_> = catalog.active_sources().iter().map(|s| s.label()).collect();
    report(!sources.is_empty(), format!("sources for this machine: {}", sources.join(", ")));

    let outcome = catalog.search(query);
    for error in &outcome.errors {
        report(false, error.clone());
    }
    report(
        outcome.errors.is_empty(),
        format!(
            "search \"{query}\": {} installable, {} without a file for this machine",
            outcome.apps.len(),
            outcome.hidden
        ),
    );

    match catalog.details(&probe) {
        Ok(details) => match details.release.as_ref().and_then(|r| r.options.first().map(|o| (r, o))) {
            Some((release, option)) => report(
                true,
                format!("{probe} {}: would install {} ({})", release.version, option.asset.name, option.label()),
            ),
            None => report(false, format!("{probe}: {}", details.unavailable_reason.unwrap_or_default())),
        },
        Err(e) => report(false, format!("{probe}: {e}")),
    }

    // The featured list ships inside the app and promises each entry works here.
    // Hold it to that: one request per entry.
    let featured: Vec<_> = catalog.featured().into_iter().flat_map(|s| s.apps).collect();
    let mut seen = std::collections::HashSet::new();
    let mut checked = 0;
    for app in featured.iter().filter(|a| seen.insert(a.id.clone())) {
        checked += 1;
        match catalog.details(&app.id) {
            Ok(details) if details.unavailable_reason.is_none() => {}
            Ok(details) => {
                report(false, format!("featured {}: {}", app.id, details.unavailable_reason.unwrap_or_default()))
            }
            Err(e) => report(false, format!("featured {}: {e}", app.id)),
        }
    }
    report(true, format!("checked {checked} featured apps"));

    if let Some(quota) = catalog.quota() {
        report(quota.remaining > 0, quota.describe(now_unix()));
    }
    if problems == 0 {
        println!("\nAll checks passed.");
        Ok(())
    } else {
        Err(format!("{problems} check{} failed", if problems == 1 { "" } else { "s" }))
    }
}

/// What the files of a game that is installed hold, for its folder or its id at Steam.
fn made_with(catalog: &Catalog, game: &str) -> Result<(), String> {
    use crumpet_fetch::source::steam;
    let folder = match game.strip_prefix("steam:") {
        Some(id) => {
            steam::installed_folder(&steam::default_libraries(catalog.platform.os), id)
                .ok_or_else(|| format!("Steam has no installed game {id} here."))?
                .0
        }
        None => std::path::PathBuf::from(game),
    };
    let made = crumpet_fetch::made::of_folder(&folder);
    println!("{}", folder.display());
    for (kind, names) in made.groups() {
        println!("  {:<32} {}", kind.label(), names.join(", "));
    }
    match (made.whole, made.is_empty()) {
        (true, true) => println!("  Nothing known by the names of its files."),
        (true, false) => {}
        (false, true) => return Err("The folder could not be read, or not to its end.".into()),
        (false, false) => println!("  Not every folder in it could be looked at: there may be more."),
    }
    Ok(())
}

fn classify(catalog: &Catalog, name: &str) {
    match crumpet_fetch::asset::classify(name) {
        None => println!("{name}: not an installable file (checksum, signature, source, ...)"),
        Some(info) => {
            let v = crumpet_fetch::compat::evaluate(&info, &catalog.platform);
            println!("{name}");
            println!("  format   {}", info.format.label());
            println!("  system   {:?}", info.os);
            println!("  cpu      {:?}", info.arch);
            println!(
                "  on {}: {:?}{}",
                catalog.platform.title(),
                v.level,
                v.note.map(|n| format!(" ({n})")).unwrap_or_default()
            );
        }
    }
}

/// Follow each recipe against the real website, and say what it found, asking for
/// each file to see that it is there. Nothing is downloaded or installed. Fails when any recipe, or any file of one, is not found.
fn recipe_check(catalog: &Catalog, files: &[String]) -> Result<(), String> {
    // Asked afresh every time: an answer remembered from before a recipe was mended
    // would say it still fails.
    let http = crumpet_fetch::http::NetHttp::new(None);
    let mut failed = 0;
    for file in files {
        let recipe = match crumpet_fetch::recipe::read_file(Path::new(file)) {
            Ok(recipe) => recipe,
            Err(why) => {
                println!("✗ {file}: {why}");
                failed += 1;
                continue;
            }
        };
        match recipe.run(&http) {
            Err(e) => {
                println!("✗ {} ({file}): {e}", recipe.name);
                failed += 1;
            }
            Ok(found) => {
                // Said after everything was looked at, under one mark for the recipe.
                let mut said = Vec::new();
                let mut wrong = found.missing.len();
                for one in &found.files {
                    let what = match crumpet_fetch::asset::classify(&one.name) {
                        Some(info) => format!("{}, {:?}, {:?}", info.format.label(), info.os, info.arch),
                        None => "not a file Crumpet Market installs".to_string(),
                    };
                    let here = crumpet_fetch::asset::classify(&one.name)
                        .map(|info| format!("{:?}", crumpet_fetch::compat::evaluate(&info, &catalog.platform).level))
                        .unwrap_or_else(|| "-".to_string());
                    said.push(format!("    {}  ({what}; on this device: {here})", one.name));
                    said.push(format!("      {}", one.url));
                    if let Some(sum) = &one.sha256 {
                        said.push(format!("      sha256 {sum}"));
                    }
                    wrong += usize::from(crumpet_fetch::asset::classify(&one.name).is_none());
                    // Is the file really there? The address is asked for and the
                    // answer dropped unread, so nothing is downloaded.
                    if let Err(e) = crumpet_fetch::http::Http::lands_at(&http, &one.url) {
                        said.push(format!("      ✗ the file does not answer: {e}"));
                        wrong += 1;
                    }
                }
                for missing in &found.missing {
                    said.push(format!("    not found: {missing}"));
                }
                println!("{} {} {}", if wrong == 0 { "✓" } else { "✗" }, recipe.name, found.version);
                println!("{}", said.join("\n"));
                failed += usize::from(wrong > 0);
            }
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} of the recipes need mending")),
    }
}

/// Write every recipe in a folder as the one list that is published. A folder with a
/// broken recipe in it makes no list, so that a mistake is noticed where it was made.
fn recipe_index(folder: &str, to: Option<&String>) -> Result<(), String> {
    let (recipes, bad) = crumpet_fetch::recipe::read_folder(Path::new(folder));
    if let Some((path, why)) = bad.first() {
        return Err(format!("{}: {why}", path.display()));
    }
    if recipes.is_empty() {
        return Err(format!("there are no recipes in {folder}"));
    }
    let text = crumpet_fetch::recipe::as_shelf(&recipes);
    // Two copies of a recipe for the same version, which no reader could choose between.
    let version = crumpet_fetch::published::VERSION;
    if let Some(problem) = crumpet_fetch::recipe::list_problems(&text, version).first() {
        return Err(problem.clone());
    }
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("cannot write {file}: {e}"))?;
            println!("Wrote {} recipes to {file}", recipes.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Write the file of a test. The version and the system are the tester's to say: the
/// library knows what it installed, not what an update has made of it since, and a TV or
/// a phone has no command line to ask.
fn tested_new(catalog: &Catalog, demo: bool, args: &[String]) -> Result<(), String> {
    use crumpet_fetch::tested::{device_of, Test, FORMAT};
    let id = AppId::parse(&args[0]).ok_or_else(|| format!("\"{}\" is not an app's id", args[0]))?;
    let device = device_of(&catalog.platform).ok_or("no test can name a device like this one: --as names one")?;
    // Its page gives the name, and shows that there is such an app.
    let name = catalog.details(&id).map_err(|e| format!("{id}: {e}"))?.summary.name;
    let (app, date) = (id.to_string(), crumpet_fetch::model::date_from_unix(now_unix() as i64));
    let mut test = Test {
        format: FORMAT,
        id: Test::id_for(&date, &app, device),
        app,
        name,
        version: args[1].clone(),
        device: device.to_string(),
        system: args[2].clone(),
        result: one_of(&args[3], "works, works-with-notes or fails")?,
        by: one_of(&args[4], "person or ai")?,
        machine: one_of(&args[5], "real or virtual")?,
        date,
        notes: args[6..].join(" "),
        withdrawn: None,
        fetch: None,
    };
    if let Some(why) = test.problem() {
        return Err(why);
    }
    // Never over one that is there: a test is written once, and another of that day is
    // numbered.
    let first = test.id.clone();
    let mut number = 1;
    let (file, mut to) = loop {
        let file = format!("{}.json", test.id);
        match std::fs::File::create_new(&file) {
            Ok(to) => break (file, to),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && number < 99 => {
                number += 1;
                test.id = format!("{first}-{number}");
            }
            Err(e) => return Err(format!("cannot write {file}: {e}")),
        }
    };
    let text = serde_json::to_string_pretty(&test).map_err(|e| e.to_string())? + "\n";
    std::io::Write::write_all(&mut to, text.as_bytes()).map_err(|e| format!("cannot write {file}: {e}"))?;
    if demo {
        println!("(Of a made-up app, from --demo: not one to publish.)");
    }
    println!("Wrote {file}");
    Ok(())
}

/// One of the few words an argument may be, as a test's file spells it.
fn one_of<T: serde::de::DeserializeOwned>(text: &str, words: &str) -> Result<T, String> {
    serde_json::from_value(text.into()).map_err(|_| format!("\"{text}\" is not {words}"))
}

/// Check tests for form.
fn tested_check(files: &[String]) -> Result<(), String> {
    let mut wrong = 0;
    for file in files {
        match crumpet_fetch::tested::read_file(Path::new(file), now_unix()) {
            Ok(test) => println!("✓ {} {} on {}", test.name, test.version, test.system),
            Err(why) => {
                wrong += 1;
                println!("✗ {file}\n    {why}");
            }
        }
    }
    match wrong {
        0 => Ok(()),
        n => Err(format!("{n} of the tests need mending")),
    }
}

/// Put a folder of tests together as the one list that is published. One that is not in
/// shape makes no list, so that a mistake is noticed where it was made.
fn tested_index(folder: &str, to: Option<&String>) -> Result<(), String> {
    let (tests, bad) =
        crumpet_fetch::tested::read_folder(Path::new(folder), now_unix()).map_err(|e| format!("{folder}: {e}"))?;
    if let Some((path, why)) = bad.first() {
        return Err(format!("{}: {why}", path.display()));
    }
    if tests.is_empty() {
        return Err(format!("there are no tests in {folder}"));
    }
    let text = crumpet_fetch::tested::as_list(&tests);
    if crumpet_fetch::tested::Known::parse(&text).is_none() {
        return Err("the list has grown longer than any copy reads: leave out the oldest tests".into());
    }
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("cannot write {file}: {e}"))?;
            println!("Wrote {} tests to {file}", tests.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Check run recipes for form, and say of each what an install would do with it.
fn run_recipe_check(files: &[String]) -> Result<(), String> {
    let mut wrong = 0;
    for file in files {
        let path = Path::new(file);
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| crumpet_fetch::runrecipe::read(&text, &name));
        match read {
            Ok(recipe) => {
                println!("✓ {}", recipe.name);
                for (name, value) in crumpet_fetch_install::winrun::told_by(&recipe) {
                    println!("    sets {name}={value}");
                }
                if !recipe.winetricks.is_empty() {
                    println!("    puts in first: {}", recipe.winetricks.join(", "));
                }
                for written in &recipe.files {
                    println!("    writes {}", written.path);
                }
                if let Some(program) = &recipe.program {
                    println!("    starts {program}");
                }
                match &recipe.tried {
                    Some(tried) => println!("    run for real on {} with {}", tried.date, tried.proton),
                    None => println!("    not yet run for real by anyone"),
                }
            }
            Err(why) => {
                wrong += 1;
                println!("✗ {file}\n    {why}");
            }
        }
    }
    match wrong {
        0 => Ok(()),
        n => Err(format!("{n} of the run recipes need mending")),
    }
}

/// Put a folder of run recipes together as the one list that is published.
fn run_recipe_index(folder: &str, to: Option<&String>) -> Result<(), String> {
    let (recipes, bad) = crumpet_fetch::runrecipe::read_folder(Path::new(folder));
    if let Some((path, why)) = bad.first() {
        return Err(format!("{}: {why}", path.display()));
    }
    let text = crumpet_fetch::runrecipe::as_shelf(&recipes);
    let version = crumpet_fetch::published::VERSION;
    if let Some(problem) = crumpet_fetch::runrecipe::list_problems(&text, version).first() {
        return Err(problem.clone());
    }
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("cannot write {file}: {e}"))?;
            println!("Wrote {} run recipes to {file}", recipes.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Draft a run recipe from one of Lutris's install scripts: what a run recipe can
/// say is taken over and printed, and what it cannot is listed after it, for whoever
/// writes the recipe to weigh. Nothing is run and nothing is installed.
fn run_recipe_from_lutris(catalog: &Catalog, name: &str, which: Option<&String>) -> Result<(), String> {
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !plain {
        return Err("give Lutris's own name for it, in small letters and hyphens: ubisoft-connect".into());
    }
    let which = which.and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
    let answer = catalog.http().get(&format!("https://lutris.net/api/installers/{name}")).map_err(|e| e.to_string())?;
    let (recipe, left_out) = crumpet_fetch::runrecipe::from_lutris(&answer, which)?;
    print!("{}", crumpet_fetch::runrecipe::as_text(&recipe));
    if let Some(problem) = recipe.problem() {
        eprintln!("\nAs drafted it is not yet in good form: {problem}");
    }
    if !left_out.is_empty() {
        eprintln!("\nLeft out, for you to weigh ({}):", left_out.len());
        for line in &left_out {
            eprintln!("  - {line}");
        }
    }
    eprintln!("\nThis is a draft. Run it for real before proposing it, and say so under \"tried\".");
    Ok(())
}

/// Check a recipe, then print the address of the page on GitHub that proposes it for
/// the shared list, with the file already filled in. Nothing is sent from here: the
/// person opens the address and sends it under their own GitHub account.
fn recipe_share(catalog: &Catalog, file: &str) -> Result<(), String> {
    recipe_check(catalog, std::slice::from_ref(&file.to_string()))?;
    let recipe = crumpet_fetch::recipe::read_file(Path::new(file))?;
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    println!();
    println!("It works. To share it, open this address and press \"Propose new file\":");
    println!(
        "https://github.com/OnCrumpet/Crumpet-Fetch-Recipes/new/main/recipes?filename={}.json&value={}",
        recipe.id,
        crumpet_fetch::http::url_encode(&text)
    );
    Ok(())
}

/// The games other launchers have here, or start one. (An assistant is not told of them:
/// see `mcp`.)
fn elsewhere(
    catalog: &Catalog,
    dirs: &Dirs,
    saved: &Library,
    what: Option<&str>,
    id: Option<&String>,
) -> Result<(), String> {
    use crumpet_fetch::elsewhere::{start, Places, Start};
    let mut places = Places::here(dirs);
    places.own = saved.library.iter().filter_map(|app| app.path.as_ref()).map(std::path::PathBuf::from).collect();
    let found = catalog.games_elsewhere(&places);
    for (launcher, file) in &found.unread {
        eprintln!("Some games of {} may be missing: {} cannot be read.", launcher.name(), file.display());
    }
    let games = found.copies.iter().filter_map(|copy| Some((copy, copy.through.as_ref()?)));
    match (what, id) {
        (Some("start"), Some(id)) => {
            let (copy, through) =
                games.into_iter().find(|(copy, _)| copy.id.to_string() == *id).ok_or("No launcher here has it.")?;
            let how = start(&places, through).map_err(|e| e.told(&copy.name).summary)?;
            install::launch_through(&how).map_err(|e| e.to_string())?;
            match through.only_page {
                true => {
                    println!("Asked {} to show the page of {}. Start it there.", through.launcher.name(), copy.name)
                }
                false => println!("Asked {} to start {}.", through.launcher.name(), copy.name),
            }
            Ok(())
        }
        (None, None) => {
            for (copy, through) in games {
                println!("{}  ({}, {})", copy.name, copy.id, through.launcher.name());
                if copy.played > 0 {
                    println!("    Played for {} minutes", copy.played / 60);
                }
                if let Some(folder) = &through.folder {
                    println!("    {}", folder.display());
                }
                match start(&places, through) {
                    Ok(Start::Address(address)) if through.only_page => println!("    Its page opens by {address}"),
                    Ok(Start::Address(address)) => println!("    Starts by {address}"),
                    Ok(Start::Program { program, args, .. }) => println!("    Starts by {program:?} {args:?}"),
                    Err(e) => println!("    {}", e.told(&copy.name).summary),
                }
            }
            if found.copies.is_empty() {
                println!("None found.");
            }
            Ok(())
        }
        _ => Err("What to do with it? See --help.".to_string()),
    }
}

/// AppImages already on the computer, and where each says its updates come from.
fn scan(folders: &[String]) {
    let folders: Vec<std::path::PathBuf> = if folders.is_empty() {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        ["Applications", "Downloads", "Desktop", ".local/bin", "bin", "AppImages"]
            .iter()
            .map(|f| home.join(f))
            .collect()
    } else {
        folders.iter().map(std::path::PathBuf::from).collect()
    };
    let found = crumpet_fetch::found::appimages(&folders);
    if found.is_empty() {
        println!("No AppImages found.");
    }
    for app in found {
        let from = app.id.map(|id| id.to_string()).unwrap_or_else(|| "does not say where its updates are".to_string());
        println!("{}  {}  {}\n    {}", app.name, app.version, from, app.path.display());
    }
}

/// Speak to the person's qBittorrent from a terminal: to see that the address, name
/// and password are right, and to try what the app does with it.
///
/// ```text
///   crumpet-fetch qbittorrent <address> <name> version
///   crumpet-fetch qbittorrent <address> <name> add <magnet link>
///   crumpet-fetch qbittorrent <address> <name> progress <hash>
///   crumpet-fetch qbittorrent <address> <name> search <words>...
/// ```
///
/// Its password is read from `CRUMPET_QBITTORRENT_PASSWORD`.
fn qbittorrent(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    use crumpet_fetch_install::qbittorrent::{sign_in, Connection};
    let password = secret("CRUMPET_QBITTORRENT_PASSWORD", "qBittorrent's password")?;
    let connection = Connection { address: args[0].clone(), name: args[1].clone(), password };
    let http = catalog.http();
    let session = sign_in(http.as_ref(), &connection).map_err(|e| e.to_string())?;
    match (args[2].as_str(), &args[3..]) {
        ("version", _) => println!("{}", session.version().map_err(|e| e.to_string())?),
        ("add", [link]) => {
            session.add(link).map_err(|e| e.to_string())?;
            println!("Handed to qBittorrent.");
        }
        ("progress", [hash]) => match session.progress(hash).map_err(|e| e.to_string())? {
            Some(p) => println!(
                "{}: {:.1}%{} in {}",
                p.name,
                p.done * 100.0,
                if p.finished { ", finished" } else { "" },
                p.path
            ),
            None => println!("qBittorrent does not have that torrent."),
        },
        ("search", words) if !words.is_empty() => {
            let found =
                session.search(&words.join(" "), std::time::Duration::from_secs(20)).map_err(|e| e.to_string())?;
            for (_, one) in &found {
                println!("{:>6} seeds  {:>10}  {}", one.seeds.unwrap_or(0), one.size.unwrap_or(0), one.name);
            }
            println!("{} found", found.len());
        }
        _ => {
            return Err(
                "use: qbittorrent <address> <name> version | add <link> | progress <hash> | search <words>".to_string()
            )
        }
    }
    Ok(())
}

/// Fetch a torrent with Crumpet Market's own client into a folder, saying how far it is
/// until all of it is here: to try the client without the app.
///
/// ```text
///   crumpet-fetch torrent <magnet link, address or .torrent file> <folder>
/// ```
fn fetch_torrent(link: &str, folder: &str) -> Result<(), String> {
    use crumpet_fetch::torrent::Client;
    let folder = std::path::Path::new(folder);
    let hash = match crumpet_fetch::torrent::from_magnet(link) {
        Some(torrent) => torrent.hash,
        None => return Err("give a magnet link: the hash in it is what progress is asked by".to_string()),
    };
    let client = crumpet_fetch_install::torrent_client::Own::new(folder, &folder.join(".bilby-torrent-notes"));
    client.add(&hash, link).map_err(|e| e.to_string())?;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        match client.progress(&hash) {
            Some(p) if p.finished => {
                println!("All here: {}", p.path);
                return Ok(());
            }
            Some(p) if p.trouble => return Err("the client reports a problem".to_string()),
            Some(p) if p.waiting => println!("looking for others who have it…"),
            Some(p) => println!("{:5.1}%  {}", p.done * 100.0, p.name),
            None => return Err("the client does not have it".to_string()),
        }
    }
}

/// A password or key, from the environment and never from the command line: what is typed
/// there can be read by every program on the computer, and stays in the shell's history.
fn secret(name: &str, what: &str) -> Result<String, String> {
    match std::env::var(name) {
        Ok(word) if !word.is_empty() => Ok(word),
        _ => Err(format!("put {what} in the environment variable {name}, not on the command line")),
    }
}

/// Ask the person's Prowlarr or Jackett from a terminal: which it is, and, given
/// words, what it finds for them.
///
/// ```text
///   crumpet-fetch indexers <address> [words...]
/// ```
///
/// Its API key is read from `CRUMPET_INDEXER_KEY`.
fn indexers(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    use crumpet_fetch::indexers::{check, search, Connection};
    let connection = Connection { address: args[0].clone(), key: secret("CRUMPET_INDEXER_KEY", "its API key")? };
    let http = catalog.http();
    let (kind, what) = check(http.as_ref(), &connection).map_err(|e| e.to_string())?;
    println!("{what}");
    if args.len() > 1 {
        let found = search(http.as_ref(), &connection, kind, &args[1..].join(" ")).map_err(|e| e.to_string())?;
        for (site, one) in found.iter().take(12) {
            let (seeds, leech) = (one.seeds.unwrap_or(0), one.leech.unwrap_or(0));
            let day = one.published.map(crumpet_fetch::model::date_from_unix).unwrap_or_default();
            println!(
                "{seeds:>5} seeds {leech:>4} leech  {:>12}  {day:10}  {site}: {}",
                one.size.unwrap_or(0),
                one.name
            );
            println!("      {}  |  {}", one.link.chars().take(70).collect::<String>(), one.page);
        }
        println!("{} found", found.len());
    }
    Ok(())
}
