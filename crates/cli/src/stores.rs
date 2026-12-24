//! `store …`: adding other people's stores, and running one.

use crumpet_fetch::source::{flatpaks, own, signed};
use crumpet_fetch::stores::{Accepted, Have, Offer};
use crumpet_fetch::{Catalog, Error};
use crumpet_fetch_install::install::{self, Dirs};
use std::path::Path;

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
        let list = |l: &List| own::Added { name: l.name.clone(), url: l.url.clone(), key: l.key.clone() };
        let flatpak = |f: &Flatpak| flatpaks::Added {
            remote: f.remote.clone(),
            name: f.name.clone(),
            address: f.address.clone(),
            fingerprint: f.fingerprint.clone(),
        };
        Have { lists: self.lists.iter().map(list).collect(), flatpaks: self.flatpaks.iter().map(flatpak).collect() }
    }

    pub fn use_in(&self, catalog: &mut Catalog, dirs: &Dirs) {
        let have = self.have();
        catalog.use_own_sources(have.lists);
        catalog.use_flatpak_stores(have.flatpaks, dirs.flatpak.clone(), dirs.flatpak_roots.clone());
    }
}

/// A refusal in full: the line, and what is under it.
fn said(error: Error) -> String {
    let told = error.told("the store");
    match told.detail.is_empty() {
        true => told.summary,
        false => format!("{}\n{}", told.summary, told.detail),
    }
}

pub fn run(catalog: &Catalog, stores: &Stores, dirs: &Dirs, settings: &Path, args: &[String]) -> Result<(), String> {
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
                    Accepted::List(own::Added { name, url, key }) => stores.lists.push(List { name, url, key }),
                    Accepted::Flatpak(described) => {
                        let flatpaks::Added { remote, name, address, fingerprint } =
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
        _ => Err("usage: crumpet-fetch store [look <address> | add <address> | remove <name> | key <file> | sign <crumpet-store.json> <key file>... | check <address>]".to_string()),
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
