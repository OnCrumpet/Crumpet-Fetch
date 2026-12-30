//! `server …`: apps for a home server, set up on this computer.
//!
//! With `CRUMPET_COMPUTER` naming another one (`sam@cellar.local`), Linux or a TrueNAS, it is
//! done there, with the password in `CRUMPET_COMPUTER_PASSWORD`. This device's key is on its list for that long only.
//!
//! With `CRUMPET_SERVERS` naming a file, the list is read from there: for trying an entry
//! before it is published.

use crumpet_fetch::servers::{self as list, Server};
use crumpet_fetch::told::NAME;
use crumpet_fetch::{Catalog, Error};
use crumpet_fetch_install::install::{journal, Dirs};
use crumpet_fetch_install::servers::remote::Key;
use crumpet_fetch_install::servers::{
    AtHome, Computer, Here, Mended, Owner, Place, Reach, Ready, State, Step, Updated,
};
use std::collections::BTreeMap;
use std::sync::Arc;

fn said(error: Error, name: &str) -> String {
    let told = error.told(name);
    let words = [told.summary, told.detail].map(|words| words.replace(NAME, name));
    words.into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n")
}

fn all(catalog: &Catalog) -> Result<Vec<Server>, String> {
    let Ok(file) = std::env::var("CRUMPET_SERVERS") else { return Ok(catalog.servers()) };
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let list = list::listed(&text, env!("CARGO_PKG_VERSION")).ok_or(format!("{file} is no list of such apps"))?;
    Ok(list.chosen)
}

fn check(file: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let entries = crumpet_fetch::published::entries(&text, "servers").ok_or(format!("{file} is no list"))?;
    let mut wrong = Vec::new();
    for entry in &entries {
        match serde_json::from_value::<Server>(entry.clone()) {
            Ok(server) => wrong.extend(server.problem()),
            Err(e) => wrong.push(e.to_string()),
        }
    }
    println!("{} looked at", entries.len());
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("\n"))
    }
}

pub fn run(catalog: &Catalog, dirs: &Dirs, args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["check", file] = words[..] {
        return check(file);
    }
    let Ok(there) = std::env::var("CRUMPET_COMPUTER") else {
        return at(catalog, &Computer(Arc::new(Here { elevate: dirs.elevate.clone() })), &words);
    };
    let (user, address) = there.rsplit_once('@').ok_or("CRUMPET_COMPUTER is name@address")?;
    let password = crate::secret("CRUMPET_COMPUTER_PASSWORD", "your password there")?;
    let key = Key::make().map_err(|e| said(e, "the app"))?.0;
    let (known, far) = AtHome.add(address, user, &password, key).map_err(|e| said(e, "the app"))?;
    eprintln!("On {}, whose key is {}", known.name, known.key);
    let done = at(catalog, far.as_ref(), &words);
    let left = far.let_go().map_err(|e| said(e, "the app"));
    done.and(left)
}

fn at(catalog: &Catalog, place: &dyn Place, words: &[&str]) -> Result<(), String> {
    if words == ["podman"] {
        return place.get_podman().map_err(|e| said(e, "the app"));
    }
    if let Ready::NeedsPodman = place.ready().map_err(|e| said(e, "the app"))? {
        // (The app sees to it itself. A command line does not ask for a password unasked.)
        return Err("Podman, which runs these apps, is not here. \"server podman\" installs it.".into());
    }
    let mut last = String::new();
    let mut tell = |step: Step| {
        let now = match step {
            Step::Downloading(done, of) => format!("Downloading, {}%", done * 100 / of.max(1)),
            Step::Copying => "Copying its data, for the way back".to_string(),
            Step::Starting => "Starting".to_string(),
            Step::GoingBack => "Going back to the version before".to_string(),
        };
        if now != last {
            eprintln!("{now}");
            last = now;
        }
        true
    };
    let id = words.get(1).copied().unwrap_or("");
    let offered = all(catalog)?;
    let entry = offered.iter().find(|server| server.id == id);
    let name = entry.map(|server| server.name.clone()).unwrap_or_else(|| id.to_string());
    let asked = || entry.ok_or(format!("There is no app \"{id}\" on the list."));
    let ((done, notes), what) = match *words {
        [] => {
            for server in &offered {
                println!("{:16} {} {}\n{:16} {}", server.id, server.name, server.version, "", server.summary);
            }
            println!("\nSet up here:");
            for found in place.list().map_err(|e| said(e, "the app"))? {
                let state = match found.state {
                    State::Running => "running",
                    State::Starting => "starting",
                    State::Off => "stopped",
                    State::Failed => "NOT running",
                };
                let app = &found.installed.app;
                let at = place.address(&found.installed).map_err(|e| said(e, &app.name))?;
                println!("{:16} {} {}, {state}, {at}", app.id, app.name, app.version);
                if let Some(at) = place.address_at_home(&found.installed) {
                    println!("{:16} For the other devices at home: {at}", "");
                }
                if let Some(before) = found.before {
                    println!("{:16} Can go back to {before}", "");
                }
                if found.unfinished {
                    println!("{:16} Something was cut off: \"server mend {}\" finishes it", "", app.id);
                }
            }
            return Ok(());
        }
        ["install", _, ref folders @ ..] => {
            let folders = folders.iter().map(|one| one.split_once('=').ok_or(format!("\"{one}\" is no folder=path")));
            let folders = folders.map(|one| one.map(|(key, path)| (key.to_string(), path.to_string())));
            let folders: BTreeMap<String, String> = folders.collect::<Result<_, _>>()?;
            let app = asked()?;
            let there = place.find(id).map_err(|e| said(e, &name))?.is_some_and(|found| !found.unfinished);
            let done = journal::keep(|| match there && !folders.is_empty() {
                true => place.give_folders(id, &folders, &mut tell),
                false => place.install(app, &folders, &mut tell),
            });
            let what = match (there, folders.is_empty()) {
                (false, _) => "It is set up.",
                (true, false) => "It was set up already, and has these folders now.",
                (true, true) => "It was set up already.",
            };
            // (On a TrueNAS it goes to its usual port once it is seen to have its owner.)
            if let Ok(installed) = &done.0 {
                let _ = place.has_owner(catalog.http().as_ref(), installed);
            }
            ((done.0.map(drop), done.1), what)
        }
        ["update", _] => {
            let app = asked()?;
            let mut what = "It is up to date.";
            let done = journal::keep(|| {
                place.update(app, &mut tell).and_then(|updated| match updated {
                    Updated::Same => Ok(()),
                    Updated::Yes => {
                        what = "It is updated.";
                        Ok(())
                    }
                    Updated::WentBack(why) => Err(Error::Unsupported(format!(
                        "The new version did not work, so the old one runs again. {why}"
                    ))),
                })
            });
            (done, what)
        }
        ["account", _, owner] => {
            let password = crate::secret("CRUMPET_PASSWORD", "the password for it")?;
            let found = place.find(id).map_err(|e| said(e, &name))?.ok_or(format!("{name} is not set up here."))?;
            let owner = Owner { name: owner.to_string(), password, language: "en-US".into(), folders: BTreeMap::new() };
            let made = place.make_owner(catalog.http().as_ref(), &found.installed, &owner);
            ((made, Vec::new()), "The account is made.")
        }
        ["share", _] => {
            let found = place.find(id).map_err(|e| said(e, &name))?.ok_or(format!("{name} is not set up here."))?;
            if !place.has_owner(catalog.http().as_ref(), &found.installed).map_err(|e| said(e, &name))? {
                return Err(
                    "Make its owner's account first: without one, whoever opens it first becomes its owner.".into()
                );
            }
            (journal::keep(|| place.share(id, true, &mut tell).map(drop)), "The other devices at home can reach it.")
        }
        ["unshare", _] => {
            (journal::keep(|| place.share(id, false, &mut tell).map(drop)), "Only this computer can reach it.")
        }
        ["start", _] => (journal::keep(|| place.turn(id, true, &mut tell).map(drop)), "It runs."),
        ["stop", _] => (journal::keep(|| place.turn(id, false, &mut tell).map(drop)), "It is stopped."),
        ["back", _] => {
            let found = place.find(id).map_err(|e| said(e, &name))?.ok_or(format!("{name} is not set up here."))?;
            let before = found.before.ok_or("There is no earlier version to go back to.")?;
            let back = journal::keep(|| place.go_back(id, &before, &mut tell).map(drop));
            (back, "It is as it was before the update.")
        }
        ["mend", _] => {
            let mut what = "Nothing is left unfinished.";
            let done = journal::keep(|| match place.mend(id, &mut tell)? {
                Mended::Nothing | Mended::Finished => Ok(()),
                Mended::Starting => {
                    what = "The new version is still starting. It is left to it.";
                    Ok(())
                }
                Mended::WentBack(why) => {
                    Err(Error::Unsupported(format!("The new version did not work, so the old one runs again. {why}")))
                }
                Mended::TakenOff(why) => {
                    Err(Error::Unsupported(format!("It did not start, so it was taken off again. {why}")))
                }
                Mended::Stuck(why) => {
                    let earlier = place.find(id)?.is_some_and(|found| found.before.is_some());
                    let next = match earlier {
                        true => format!("\"server back {id}\" goes back to the version before."),
                        false => {
                            format!("\"server remove {id}\" removes it. Data it had from before stays as it was then, without what was added since.")
                        }
                    };
                    Err(Error::Unsupported(format!("It does not run. {next} {why}")))
                }
            });
            (done, what)
        }
        ["remove", _] => (journal::keep(|| place.remove(id, false)), "It is removed. Its data stays."),
        ["remove", _, "--data"] => (journal::keep(|| place.remove(id, true)), "It is removed, and its data."),
        _ => return Err("That is not a command. \"crumpet-fetch --help\" lists them.".into()),
    };
    if let Err(e) = done {
        for line in notes {
            eprintln!("  {line}");
        }
        return Err(said(e, &name));
    }
    println!("{what}");
    Ok(())
}
