//! What is written down about an app on its dataset, and how TrueNAS is told to run it.

use super::super::quadlet::called;
use super::super::{now, Installed};
use crumpet_fetch::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// How far a change got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Stage {
    /// It is set up for the first time.
    Installing,
    /// Its snapshot is being made. Nothing of the app has changed.
    Copying,
    /// The snapshot is there. `target` is put in place and started.
    Switching,
    /// `target` is the version before, on its way back.
    GoingBack,
    /// It is set up another way (other folders, another port). Its data is not touched.
    Changing,
    /// It is taken away.
    Removing,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Doing {
    pub stage: Stage,
    pub target: Installed,
    /// The snapshot this goes by.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub snapshot: String,
    /// Removing: its data goes too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub data_too: bool,
    /// Going back: its data is as it was already, and may have been in use again since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rolled: bool,
    /// When this began, in seconds, by the clock of whoever began it.
    #[serde(default)]
    pub since: u64,
}

impl Doing {
    pub fn new(stage: Stage, target: &Installed, snapshot: &str) -> Doing {
        Doing { stage, target: slim(target), snapshot: snapshot.into(), data_too: false, rolled: false, since: now() }
    }
}

/// The version it can go back to.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Before {
    pub installed: Installed,
    pub snapshot: String,
}

/// All that is known of one app.
#[derive(Debug, Clone, Default)]
pub(super) struct Notes {
    /// Where its dataset is in the file system.
    pub at: String,
    pub app: Option<Installed>,
    pub before: Option<Before>,
    pub doing: Option<Doing>,
    /// The passwords its parts have among themselves.
    pub words: BTreeMap<String, String>,
    /// It was removed, and its data stayed.
    pub kept: bool,
}

pub(super) const APP: &str = "org.crumpet:app"; // (not shown)
pub(super) const BEFORE: &str = "org.crumpet:before"; // (not shown)
pub(super) const DOING: &str = "org.crumpet:doing"; // (not shown)
pub(super) const WORDS: &str = "org.crumpet:words"; // (not shown)
pub(super) const KEPT: &str = "org.crumpet:kept"; // (not shown)

/// Who changes the app `id`: on the dataset that all of them are in, since its own is made and
/// taken away meanwhile.
pub(super) fn held(id: &str) -> String {
    format!("org.crumpet:held-{id}") // (not shown)
}

/// (Written in place of a note that is taken off: all the notes of one change are written
/// together that way.)
pub(super) const NONE: &str = "none"; // (not shown)

/// TrueNAS takes a note of up to 1024 characters. A longer one is written in pieces, each
/// under the name with its number behind it, and ends before the first that is [`NONE`].
const PIECE: usize = 1000;
const PIECES: usize = 12;

/// The name of the piece with that number, from 0.
fn piece(key: &str, number: usize) -> String {
    if number == 0 {
        return key.into();
    }
    format!("{key}.{}", number + 1) // (not shown)
}

/// One note, as TrueNAS is told it.
pub(super) fn note<T: Serialize>(key: &str, what: Option<&T>) -> Result<Vec<Value>> {
    let text = match what {
        Some(what) => serde_json::to_string(what).map_err(|e| Error::Parse(e.to_string()))?,
        None => String::new(),
    };
    let text: Vec<char> = text.chars().collect();
    let mut pieces: Vec<String> = text.chunks(PIECE).map(|piece| piece.iter().collect()).collect();
    pieces.push(NONE.into());
    if pieces.len() > PIECES {
        let much = "there is too much to note about this app"; // (not shown)
        return Err(Error::Unsupported(much.into()));
    }
    let pieces = pieces.into_iter().enumerate();
    Ok(pieces.map(|(number, text)| json!({"key": piece(key, number), "value": text})).collect())
}

/// Without what the store knows from its list anyway, so that it fits.
pub(super) fn slim(installed: &Installed) -> Installed {
    let mut slim = installed.clone();
    slim.app.about = String::new();
    slim.app.words = Vec::new();
    slim.app.apps = Vec::new();
    slim
}

impl Notes {
    /// The notes on a dataset, as TrueNAS describes it.
    pub fn read(name: &str, said: &Value) -> Result<Notes> {
        fn of<T: serde::de::DeserializeOwned>(own: &Value, key: &str) -> Result<Option<T>> {
            let pieces = (0..PIECES).map_while(|number| own[piece(key, number)]["value"].as_str());
            let text: String = pieces.take_while(|text| !text.is_empty() && *text != NONE).collect();
            if text.is_empty() {
                return Ok(None);
            }
            serde_json::from_str(&text).map(Some).map_err(|e| Error::Parse(format!("{key}: {e}")))
            // (not shown)
        }
        let own = &said["user_properties"];
        let notes = Notes {
            at: said["mountpoint"].as_str().map_or_else(|| format!("/mnt/{name}"), str::to_string),
            app: of(own, APP)?,
            before: of(own, BEFORE)?,
            doing: of(own, DOING)?,
            words: of(own, WORDS)?.unwrap_or_default(),
            kept: of::<bool>(own, KEPT)?.unwrap_or(false),
        };
        // (Checked as the list's are: this is what TrueNAS is told to run.)
        let all = [
            notes.app.as_ref(),
            notes.before.as_ref().map(|before| &before.installed),
            notes.doing.as_ref().map(|doing| &doing.target),
        ];
        let problem = all.into_iter().flatten().find_map(|one| one.app.problem());
        problem.map_or(Ok(notes), |problem| Err(Error::Parse(problem)))
    }
}

/// An app whose dataset is at `at`, as TrueNAS is told to run it: a compose file, as an
/// object.
///
/// Everything an app is and is not allowed is written here, as `quadlet` does for Podman.
pub(super) fn compose(installed: &Installed, at: &str, words: &BTreeMap<String, String>) -> Value {
    let app = &installed.app;
    // (`$` begins a variable in such a file.)
    let plain = |text: &str| text.replace('$', "$$");
    let mut services = Map::new();
    for (number, part) in app.parts.iter().enumerate() {
        let mut says: BTreeMap<&str, String> =
            part.says.iter().map(|(name, word)| (name.as_str(), plain(word))).collect();
        for (name, word) in &part.secrets {
            says.insert(name, words.get(word).cloned().unwrap_or_default());
        }
        let mount = |from: &str, to: &str, reads: bool| {
            // (Its own folders are made the first time.)
            let bind = json!({"create_host_path": !reads});
            json!({"type": "bind", "source": plain(from), "target": to, "read_only": reads, "bind": bind})
        };
        let mut volumes = Vec::new();
        for keeps in &part.keeps {
            let under = if keeps.again { "/again" } else { "" }; // (not shown)
            volumes.push(mount(&format!("{at}{under}/{}/{}", part.name, keeps.name), &keeps.at, false));
        }
        let mut rights = part.rights.clone();
        let given = app.folders.iter().filter_map(|one| Some((one, installed.folders.get(&one.key)?)));
        for (folder, path) in given.filter(|_| number == 0) {
            volumes.push(mount(path, &folder.at, !folder.writes));
            // Who may open the person's files is written on each of them, for the people of
            // the house. The app is none of them, and changing that would be to change every
            // file. So it may pass by those lists, for what it was given and nothing else:
            // no other file of that computer is in its sight.
            if !rights.iter().any(|right| right == "DAC_OVERRIDE") {
                rights.push("DAC_OVERRIDE".into());
            }
        }
        // Up once each question is answered with something, as `Podman` asks them itself.
        let ready = part.ready.iter().map(|asked| format!("[ -n \"$$({})\" ]", asked.join(" "))); // (not shown)
        let mut service = json!({
            "container_name": called(&app.id, number, &part.name),
            "image": part.pinned(),
            "restart": "unless-stopped",
            "cap_drop": ["ALL"],
            "cap_add": rights,
            "security_opt": ["no-new-privileges:true"],
            "environment": says,
            "volumes": volumes,
            "healthcheck": {
                "test": ["CMD-SHELL", ready.collect::<Vec<_>>().join(" && ")],
                "interval": "30s", "timeout": "20s", "retries": 3,
                // (It may have a large library to convert first.)
                "start_period": "3600s", "start_interval": "3s",
            },
        });
        if number == 0 {
            let port = json!({"target": app.listens(), "published": installed.port.to_string(), "protocol": "tcp"});
            service["ports"] = json!([port]);
            service["depends_on"] = app.parts[1..].iter().map(|part| part.name.as_str()).collect();
        }
        services.insert(part.name.clone(), service);
    }
    json!({"services": services})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crumpet_fetch::servers::bundled;

    fn jellyfin() -> Installed {
        let mut installed = Installed::of(bundled().remove(0), 8096);
        installed.folders.insert("video".into(), "/mnt/tank/My $Films".into());
        installed
    }

    #[test]
    fn an_app_gets_what_it_needs_and_nothing_else() {
        let made = compose(&jellyfin(), "/mnt/tank/crumpet/jellyfin", &BTreeMap::new());
        let one = &made["services"]["main"];
        assert_eq!(one["cap_drop"], json!(["ALL"]));
        assert_eq!(one["cap_add"], json!(["DAC_OVERRIDE"]));
        assert_eq!(one["security_opt"], json!(["no-new-privileges:true"]));
        assert_eq!(one["ports"], json!([{"target": 8096, "published": "8096", "protocol": "tcp"}]));
        assert!(one["image"].as_str().unwrap().contains("@sha256:"));
        let volumes = one["volumes"].as_array().unwrap();
        let sources: Vec<&str> = volumes.iter().map(|one| one["source"].as_str().unwrap()).collect();
        assert_eq!(
            sources,
            [
                "/mnt/tank/crumpet/jellyfin/main/config",
                "/mnt/tank/crumpet/jellyfin/again/main/cache",
                "/mnt/tank/My $$Films"
            ]
        );
        // (The person's own is only read, and never made where it is missing.)
        assert_eq!(volumes[2]["read_only"], json!(true));
        assert_eq!(volumes[2]["bind"]["create_host_path"], json!(false));
        for never in ["privileged", "network_mode", "devices", "docker.sock", "pid"] {
            assert!(!made.to_string().contains(never), "{never}: {made}");
        }

        let mut bare = jellyfin();
        bare.folders.clear();
        assert_eq!(compose(&bare, "/mnt/x", &BTreeMap::new())["services"]["main"]["cap_add"], json!([]));
    }

    #[test]
    fn an_app_of_several_parts_opens_one_port_and_shares_its_password() {
        let mut one = jellyfin();
        let mut base = one.app.parts[0].clone();
        base.name = "database".into();
        base.secrets.insert("PASSWORD".into(), "database".into());
        one.app.parts.push(base);
        let words = BTreeMap::from([("database".to_string(), "abc".to_string())]);
        let made = compose(&one, "/mnt/x", &words);
        assert_eq!(made["services"]["main"]["depends_on"], json!(["database"]));
        let base = &made["services"]["database"];
        assert!(base.get("ports").is_none() && base["environment"]["PASSWORD"] == "abc", "{base}");
        assert_eq!(base["volumes"].as_array().unwrap().len(), 2, "none of the person's folders: {base}");
    }

    #[test]
    fn what_is_noted_is_read_again_and_fits() {
        let doing = Doing::new(Stage::Switching, &jellyfin(), "one");
        // (A name in letters that take more room than one, across the pieces.)
        let mut long = doing.clone();
        long.target.folders.insert("music".into(), format!("/mnt/tank/{}", "Mu\u{308}sik ".repeat(300)));
        let mut own = serde_json::Map::new();
        // One over the other, longer and shorter, as they come.
        for one in [Some(&long), Some(&doing), Some(&long), None, Some(&doing)] {
            for note in note(DOING, one).unwrap() {
                let text = note["value"].as_str().unwrap();
                assert!(text.chars().count() <= 1024 && !text.is_empty(), "{text}");
                own.insert(note["key"].as_str().unwrap().into(), json!({"value": text}));
            }
            let notes = Notes::read("a", &json!({"mountpoint": "/mnt/a", "user_properties": own})).unwrap();
            assert_eq!(notes.doing.as_ref(), one);
        }
        assert!(own.len() > 3, "the long one was in pieces: {}", own.len());
        for app in bundled() {
            assert!(note(APP, Some(&slim(&Installed::of(app, 1)))).unwrap().len() < PIECES / 2);
        }
    }
}
