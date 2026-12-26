//! `store …`: adding other people's stores, and running one.

use crumpet_fetch::http::Http;
use crumpet_fetch::plugins::Kind;
use crumpet_fetch::source::live::Bought;
use crumpet_fetch::source::{flatpaks, own, signed};
use crumpet_fetch::stores::{Accepted, Have, Offer};
use crumpet_fetch::{Catalog, Error};
use crumpet_fetch_accounts::secrets::{self, Keeper};
use crumpet_fetch_accounts::store_account::{self, Poll};
use crumpet_fetch_install::install::{self, Dirs};
use std::path::Path;
use std::time::{Duration, Instant};

/// The stores the person added, as the command's settings file has them.
#[derive(Default, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Stores {
    lists: Vec<List>,
    flatpaks: Vec<Flatpak>,
}

#[derive(Default, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct List {
    name: String,
    url: String,
    /// Empty for a plain list.
    key: String,
    /// The kind of plugin it was added as (`plugins::Kind::word`). Empty: by its address.
    #[serde(skip_serializing_if = "String::is_empty")]
    plugin: String,
}

#[derive(Default, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Flatpak {
    remote: String,
    name: String,
    address: String,
    fingerprint: String,
    /// Flatpak knew it before it was added here.
    was_here: bool,
}

impl List {
    fn for_fetch(&self) -> own::Added {
        // (A kind this version does not know is held to as much as one it does.)
        let plugin = (!self.plugin.is_empty()).then(|| Kind::of(&self.plugin).unwrap_or(Kind::Source));
        own::Added { name: self.name.clone(), url: self.url.clone(), key: self.key.clone(), off: false, plugin }
    }
}

impl Flatpak {
    fn for_fetch(&self) -> flatpaks::Added {
        flatpaks::Added {
            off: false,
            remote: self.remote.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            fingerprint: self.fingerprint.clone(),
            was_here: self.was_here,
        }
    }
}

impl Stores {
    pub fn have(&self) -> Have {
        Have {
            lists: self.lists.iter().map(List::for_fetch).collect(),
            flatpaks: self.flatpaks.iter().map(Flatpak::for_fetch).collect(),
        }
    }

    /// Take out the one store that is called this, or named so to Flatpak. Two of one
    /// name are not guessed between.
    fn take(&mut self, name: &str) -> Result<Taken, String> {
        let lists: Vec<usize> = (0..self.lists.len()).filter(|at| self.lists[*at].is(name)).collect();
        let flatpaks: Vec<usize> = (0..self.flatpaks.len()).filter(|at| self.flatpaks[*at].is(name)).collect();
        match (&lists[..], &flatpaks[..]) {
            ([], []) => Err(format!("there is no store \"{name}\"; see `crumpet-fetch store`")),
            ([at], []) => Ok(Taken::List(self.lists.remove(*at))),
            ([], [at]) => Ok(Taken::Flatpak(self.flatpaks.remove(*at))),
            _ => Err(format!("several stores are called \"{name}\": give the address of the one you mean")),
        }
    }

    pub fn use_in(&self, catalog: &mut Catalog, dirs: &Dirs) {
        let have = self.have();
        catalog.use_own_sources(have.lists);
        catalog.use_flatpak_stores(have.flatpaks, dirs.flatpak.clone(), dirs.flatpak_roots.clone());
    }
}

impl List {
    fn is(&self, name: &str) -> bool {
        self.name == name || self.url == name
    }
}

impl Flatpak {
    fn is(&self, name: &str) -> bool {
        self.name == name || self.remote == name || self.address == name
    }
}

/// A store that was taken out.
enum Taken {
    List(List),
    Flatpak(Flatpak),
}

/// Where the sign-ins to stores are kept: the app's own keyring entries where it is
/// here too, else the command's.
pub fn keeper(dirs: &Dirs, id: &str) -> Keeper {
    Keeper::new(secrets::open(&dirs.config, if id.is_empty() { "fetch" } else { id }))
}

/// Carry out an install, with the sign-in to the store it was bought at at hand.
pub fn with_sign_in<T>(
    catalog: &Catalog,
    keeper: &Keeper,
    address: &str,
    install: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    if Bought::read(address).is_none() {
        return install();
    }
    let _lent = store_account::lend_for(catalog.http().as_ref(), keeper, &catalog.added_stores(), address)?;
    install()
}

/// Know what the person bought at the stores they are signed in to.
pub fn know_bought(catalog: &Catalog, keeper: &Keeper) {
    let (owned, silent) = store_account::all_owned(catalog.http().as_ref(), keeper, &catalog.added_stores());
    for store in silent {
        eprintln!("{store} did not say what you bought there: its apps are shown as for sale.");
    }
    catalog.set_stores_owned(owned);
}

fn sign_in(catalog: &Catalog, keeper: &Keeper, name: &str, out: bool) -> Result<(), String> {
    let stores = catalog.added_stores();
    let store = stores.iter().find(|store| store.name == name || store.slug == name);
    let store = store.ok_or_else(|| format!("there is no signed store \"{name}\"; see `crumpet-fetch store`"))?;
    if out {
        store_account::sign_out(keeper, store).map_err(said)?;
        println!("Signed out of {name}.");
        return Ok(());
    }
    let http = catalog.http();
    let code = store_account::start(http.as_ref(), store).map_err(said)?;
    println!("Open {} on any device and type {}", code.verification_uri, code.user_code);
    let until = Instant::now() + Duration::from_secs(code.expires_in);
    let mut pause = code.interval;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_secs(pause));
        let answer = match store_account::poll(http.as_ref(), keeper, store, &code) {
            // (The connection is lost for a moment: the code is still good.)
            Err(Error::Network(_)) => continue,
            answer => answer.map_err(said)?,
        };
        match answer {
            Poll::Pending => {}
            Poll::SlowDown(longer) => pause = longer,
            Poll::Denied => return Err("The sign-in was turned down.".into()),
            Poll::Expired => break,
            Poll::Done => {
                match store_account::owned(http.as_ref(), keeper, store) {
                    Ok((apps, account)) => {
                        let whom = if account.is_empty() { String::new() } else { format!(" as {account}") };
                        println!("Signed in to {}{whom}. Bought there: {}", store.name, apps.len());
                    }
                    Err(e) => {
                        println!("Signed in to {}. What you bought there it did not say: {}", store.name, said(e));
                    }
                }
                return Ok(());
            }
        }
    }
    Err("The code ran out before it was used. Try again.".into())
}

/// A refusal in full: the line, and what is under it.
fn said(error: Error) -> String {
    let told = error.told("the store");
    match told.detail.is_empty() {
        true => told.summary,
        false => format!("{}\n{}", told.summary, told.detail),
    }
}

pub fn run(
    catalog: &Catalog,
    stores: &Stores,
    dirs: &Dirs,
    keeper: &Keeper,
    settings: &Path,
    args: &[String],
) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut stores = stores.clone();
    match words[..] {
        [] => {
            for list in &stores.lists {
                let kind = if list.key.is_empty() { "list of apps" } else { "Crumpet store" };
                println!("{}  ({kind})\n     {}", list.name, list.url);
            }
            for store in &stores.flatpaks {
                println!("{}  (Flatpak store, {} in Flatpak)\n     {}", store.name, store.remote, store.address);
            }
            if stores.lists.is_empty() && stores.flatpaks.is_empty() {
                println!("None added. Add one with `crumpet-fetch store add <address>`.");
            }
            Ok(())
        }
        [what @ ("look" | "add"), address] => {
            let offer = look(catalog, &stores, address)?;
            show(&offer);
            match what {
                "add" => add(offer.accepted, stores, dirs, settings),
                _ => Ok(()),
            }
        }
        ["remove", name] => {
            let taken = stores.take(name)?;
            crate::save_setting(settings, "stores", &stores)?;
            match taken {
                Taken::List(list) => {
                    let list = list.for_fetch();
                    match catalog.forget_store(&list) {
                        Ok(false) => {
                            println!("What is kept of it, and any sign-in, stays: another Crumpet app here has it too.")
                        }
                        forgotten => {
                            if let Err(e) = forgotten {
                                eprintln!("What was kept of it could not be deleted: {}", said(e));
                            }
                            // (A plain list has no accounts.)
                            let signed = !list.key.is_empty();
                            if let Some(e) = signed.then(|| store_account::forget(keeper, &list.id()).err()).flatten() {
                                eprintln!("Your sign-in there could not be taken off this device: {}", said(e));
                            }
                        }
                    }
                }
                Taken::Flatpak(store) => match install::remove_store(dirs, &store.for_fetch()) {
                    install::Removed::Gone => {}
                    install::Removed::InUse => println!(
                        "Flatpak keeps {}, so that the apps installed from it still get updates.",
                        store.remote
                    ),
                    install::Removed::Leftovers => println!(
                        "Flatpak keeps {} while what its apps ran on is installed. `flatpak uninstall --user --unused` takes that off, once no other app runs on it.",
                        store.remote
                    ),
                    install::Removed::WasThere => {
                        println!("Flatpak keeps {}: it was there before you added it here.", store.remote)
                    }
                    install::Removed::Failed => println!(
                        "Flatpak did not take {0} out. To do it yourself: flatpak remote-delete --user {0}",
                        store.remote
                    ),
                },
            }
            println!("{name}: removed");
            Ok(())
        }
        [what @ ("sign-in" | "sign-out"), name] => sign_in(catalog, keeper, name, what == "sign-out"),
        ["key", file] => {
            let (secret, public) = signed::new_key().map_err(said)?;
            write_secret(Path::new(file), &secret).map_err(|e| format!("{file} could not be written: {e}"))?;
            println!("The secret key is in {file}. Whoever has it can publish as your store: keep it safe, keep a copy, and never put it online.");
            println!("Public key:  {public}\nFingerprint: {}", signed::fingerprint(&public).unwrap_or_default());
            Ok(())
        }
        ["sign", file, ref keys @ ..] if !keys.is_empty() => {
            let path = Path::new(file);
            let read = |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
            let folder = path.parent().unwrap_or(Path::new(""));
            // A list beside the file, by its plain name: never one from elsewhere.
            let beside = |url: &str| {
                let plain = !url.contains("://") && !url.starts_with('/') && !url.contains("..");
                plain.then(|| std::fs::read(folder.join(url)).ok()).flatten()
            };
            let keys = keys.iter().map(|key| read(Path::new(key))).collect::<Result<Vec<String>, String>>()?;
            let keys: Vec<&str> = keys.iter().map(|key| key.trim()).collect();
            let (text, signature) = signed::publish(&keys, &read(path)?, beside).map_err(said)?;
            let sig = format!("{file}.sig");
            std::fs::write(path, text).and_then(|()| std::fs::write(&sig, signature)).map_err(|e| e.to_string())?;
            println!("Signed. Publish {file}, {sig} and the lists it names together.");
            Ok(())
        }
        ["check", address] => {
            let now = crumpet_fetch::http::Now(catalog.http());
            let offer = match Path::new(address).is_file() {
                true => look(catalog, &Stores::default(), address)?,
                false => catalog.look_at_store_now(address).map_err(said)?,
            };
            show(&offer);
            let problems = match &offer.accepted {
                Accepted::List(added) if added.key.is_empty() => {
                    let text = now.get(&added.url).map_err(said)?;
                    own::problems(&text, &added.url, false)
                }
                Accepted::List(added) => {
                    let (file, lists) = signed::as_published(&now, &added.name, &added.url, &added.key).map_err(said)?;
                    let of_file = file.problems(&added.url);
                    let lists = lists.iter().flat_map(|(address, text)| own::problems(text, address, true));
                    of_file.into_iter().chain(lists).collect()
                }
                _ => Vec::new(),
            };
            println!();
            problems.iter().for_each(|problem| println!("- {problem}"));
            match problems.len() {
                0 => println!("Nothing wrong was found."),
                n => println!("{n} to look at."),
            }
            Ok(())
        }
        _ => Err("usage: crumpet-fetch store [look <address> | add <address> | remove <name> | sign-in <name> | sign-out <name> | key <file> | sign <crumpet-store.json> <key file>... | check <address>]".to_string()),
    }
}

/// Keep a store the person agreed to.
pub fn add(accepted: Accepted, mut stores: Stores, dirs: &Dirs, settings: &Path) -> Result<(), String> {
    // First as they are: where that cannot be written, Flatpak is told nothing.
    crate::save_setting(settings, "stores", &stores)?;
    let mut told = None;
    match accepted {
        Accepted::List(own::Added { name, url, key, plugin, .. }) => {
            let plugin = plugin.map(Kind::word).unwrap_or_default().to_string();
            stores.lists.push(List { name, url, key, plugin });
        }
        Accepted::Flatpak(described) => {
            let added = install::add_store(dirs, &described).map_err(said)?;
            told = Some(added.clone());
            let flatpaks::Added { remote, name, address, fingerprint, was_here, .. } = added;
            stores.flatpaks.push(Flatpak { remote, name, address, fingerprint, was_here });
        }
        Accepted::Repository(_) => return Err("Add this one with `crumpet-fetch repos add`.".into()),
    }
    if let Err(why) = crate::save_setting(settings, "stores", &stores) {
        if let Some(added) = told {
            install::remove_store(dirs, &added);
        }
        return Err(why);
    }
    println!("\nAdded.");
    Ok(())
}

fn look(catalog: &Catalog, stores: &Stores, address: &str) -> Result<Offer, String> {
    let file = Path::new(address);
    if address.ends_with(".flatpakrepo") && file.is_file() {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        return crumpet_fetch::stores::of_flatpak(&text, &catalog.platform, &stores.have()).map_err(said);
    }
    catalog.look_at_store(address, &stores.have()).map_err(said)
}

fn show(offer: &Offer) {
    println!("{}  ({})", offer.name, offer.kind);
    if !offer.about.is_empty() {
        println!("{}", offer.about);
    }
    println!("Run by:      {}\nAddress:     {}", offer.by, offer.address);
    println!("Fingerprint: {}", offer.fingerprint.as_deref().unwrap_or("none, it isn't signed"));
    if let Some(apps) = offer.apps {
        println!("Apps:        {apps}");
    }
    println!("\n{}\n{}", offer.warning, offer.detail);
    if offer.unchecked {
        println!("{}", crumpet_fetch::plugins::UNCHECKED);
    }
}

/// A new file only its owner can read, never over one that is there: a store's old key
/// lost is a store its people have to add anew.
fn write_secret(path: &Path, secret: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    writeln!(options.open(path)?, "{secret}")
}
