//! `store …`: adding other people's stores, and running one.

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
}

#[derive(Default, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Flatpak {
    remote: String,
    name: String,
    address: String,
    fingerprint: String,
}

impl Stores {
    fn have(&self) -> Have {
        let list = |l: &List| own::Added { name: l.name.clone(), url: l.url.clone(), key: l.key.clone(), off: false };
        let flatpak = |f: &Flatpak| flatpaks::Added {
            remote: f.remote.clone(),
            name: f.name.clone(),
            address: f.address.clone(),
            fingerprint: f.fingerprint.clone(),
            off: false,
        };
        Have { lists: self.lists.iter().map(list).collect(), flatpaks: self.flatpaks.iter().map(flatpak).collect() }
    }

    pub fn use_in(&self, catalog: &mut Catalog, dirs: &Dirs) {
        let have = self.have();
        catalog.use_own_sources(have.lists);
        catalog.use_flatpak_stores(have.flatpaks, dirs.flatpak.clone(), dirs.flatpak_roots.clone());
    }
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
    store_account::lend_for(catalog.http().as_ref(), keeper, &catalog.added_stores(), address)?;
    let done = install();
    store_account::take_back();
    done
}

/// Know what the person bought at the stores they are signed in to.
pub fn know_bought(catalog: &Catalog, keeper: &Keeper) {
    catalog.set_stores_owned(store_account::all_owned(catalog.http().as_ref(), keeper, &catalog.added_stores()));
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
        match store_account::poll(http.as_ref(), keeper, store, &code).map_err(said)? {
            Poll::Pending => {}
            Poll::SlowDown(longer) => pause = longer,
            Poll::Denied => return Err("The sign-in was turned down.".into()),
            Poll::Expired => break,
            Poll::Done => {
                let (apps, account) = store_account::owned(http.as_ref(), keeper, store).map_err(said)?;
                let whom = if account.is_empty() { String::new() } else { format!(" as {account}") };
                println!("Signed in to {}{whom}. Bought there: {}", store.name, apps.len());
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
            if what == "add" {
                match offer.accepted {
                    Accepted::List(own::Added { name, url, key, .. }) => stores.lists.push(List { name, url, key }),
                    Accepted::Flatpak(described) => {
                        let flatpaks::Added { remote, name, address, fingerprint, .. } =
                            install::add_store(dirs, &described).map_err(said)?;
                        stores.flatpaks.push(Flatpak { remote, name, address, fingerprint });
                    }
                    Accepted::Repository(_) => return Err("Add this one with `crumpet-fetch repos add`.".into()),
                }
                crate::save_setting(settings, "stores", &stores)?;
                println!("\nAdded.");
            }
            Ok(())
        }
        ["remove", name] => {
            let before = stores.lists.len() + stores.flatpaks.len();
            stores.lists.retain(|list| list.name != name);
            let (gone, kept) = stores.flatpaks.into_iter().partition(|store| store.name == name || store.remote == name);
            stores.flatpaks = kept;
            if stores.lists.len() + stores.flatpaks.len() == before {
                return Err(format!("there is no store \"{name}\"; see `crumpet-fetch store`"));
            }
            crate::save_setting(settings, "stores", &stores)?;
            let gone: Vec<Flatpak> = gone;
            for store in gone.iter().filter(|store| !install::remove_store(dirs, &store.remote)) {
                println!("Flatpak keeps {}, so that the apps installed from it still get updates.", store.remote);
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
            let offer = look(catalog, &Stores::default(), address)?;
            show(&offer);
            let problems = match &offer.accepted {
                Accepted::List(added) if added.key.is_empty() => {
                    let text = catalog.http().get(&added.url).map_err(said)?;
                    own::problems(&text, &added.url, false)
                }
                Accepted::List(added) => {
                    signed::lists(catalog.http().as_ref(), &added.name, &added.url, &added.key)
                        .map_err(said)?
                        .iter()
                        .flat_map(|(address, text)| own::problems(text, address, true))
                        .collect()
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
