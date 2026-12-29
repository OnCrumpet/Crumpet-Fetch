//! `server …`: apps for a home server, set up on this computer.
//!
//! With `CRUMPET_SERVERS` naming a file, the list is read from there: for trying an entry
//! before it is published.

use crumpet_fetch::servers::{self as list, Server};
use crumpet_fetch::told::NAME;
use crumpet_fetch::{Catalog, Error};
use crumpet_fetch_install::install::{journal, Dirs};
use crumpet_fetch_install::servers::{account, Here, Podman, Ready, State, Step, Updated};
use std::collections::BTreeMap;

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
    let here = Here { elevate: dirs.elevate.clone() };
    let podman = Podman::on(&here).map_err(|e| said(e, "the app"))?;
    if let Ready::NeedsPodman = podman.ready().map_err(|e| said(e, "the app"))? {
        // (The app sees to it itself. A command line does not ask for a password unasked.)
        return Err("Podman, which runs these apps, is not here. It is in your system's packages.".into());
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
    let ((done, notes), what) = match words[..] {
        [] => {
            for server in &offered {
                println!("{:16} {} {}\n{:16} {}", server.id, server.name, server.version, "", server.summary);
            }
            println!("\nSet up here:");
            for found in podman.list().map_err(|e| said(e, "the app"))? {
                let state = match found.state {
                    State::Running => "running",
                    State::Starting => "starting",
                    State::Off => "stopped",
                    State::Failed => "NOT running",
                };
                let app = &found.installed.app;
                let at = podman.address(&found.installed).map_err(|e| said(e, &app.name))?;
                println!("{:16} {} {}, {state}, {at}", app.id, app.name, app.version);
                if let Some(at) = podman.address_at_home(&found.installed) {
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
            (journal::keep(|| podman.install(app, &folders, &mut tell).map(drop)), "It is set up.")
        }
        ["update", _] => {
            let app = asked()?;
            let mut what = "It is up to date.";
            let done = journal::keep(|| {
                podman.update(app, &mut tell).and_then(|updated| match updated {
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
            let found = podman.find(id).map_err(|e| said(e, &name))?.ok_or(format!("{name} is not set up here."))?;
            let base = podman.address(&found.installed).map_err(|e| said(e, &name))?;
            let http = catalog.http();
            let made = account::make(http.as_ref(), &found.installed.app, &base, owner, &password, "en-US");
            ((made, Vec::new()), "The account is made.")
        }
        ["share", _] => {
            let found = podman.find(id).map_err(|e| said(e, &name))?.ok_or(format!("{name} is not set up here."))?;
            let base = podman.address(&found.installed).map_err(|e| said(e, &name))?;
            if !account::is_made(catalog.http().as_ref(), &found.installed.app, &base).map_err(|e| said(e, &name))? {
                return Err(
                    "Make its owner's account first: without one, whoever opens it first becomes its owner.".into()
                );
            }
            (journal::keep(|| podman.share(id, true, &mut tell).map(drop)), "The other devices at home can reach it.")
        }
        ["unshare", _] => {
            (journal::keep(|| podman.share(id, false, &mut tell).map(drop)), "Only this computer can reach it.")
        }
        ["start", _] => (journal::keep(|| podman.turn(id, true, &mut tell).map(drop)), "It runs."),
        ["stop", _] => (journal::keep(|| podman.turn(id, false, &mut tell).map(drop)), "It is stopped."),
        ["back", _] => {
            (journal::keep(|| podman.go_back(id, &mut tell).map(drop)), "It is as it was before the update.")
        }
        ["mend", _] => (journal::keep(|| podman.mend(id, &mut tell)), "Nothing is left unfinished."),
        ["remove", _] => (journal::keep(|| podman.remove(id, false)), "It is removed. Its data stays."),
        ["remove", _, "--data"] => (journal::keep(|| podman.remove(id, true)), "It is removed, and its data."),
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
