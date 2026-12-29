//! A made-up TrueNAS, that answers as the real one does (27.0.0, tried beside it). An app
//! there writes its version into its data, as a real one converts its database, and refuses
//! data of a newer one. Its image's checksum says how it is: 0 cannot be downloaded, 8 runs
//! and never answers, 9 spoils the data and then does not start.

use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

type Data = BTreeMap<String, String>;

#[derive(Default)]
struct Dataset {
    notes: BTreeMap<String, String>,
    data: Data,
    snapshots: Vec<(String, Data)>,
}

#[derive(Default)]
struct Inside {
    pool: Option<String>,
    datasets: BTreeMap<String, Dataset>,
    /// How each is, and what it was told to run.
    apps: BTreeMap<String, (String, Value)>,
    images: BTreeSet<String>,
    starts: usize,
    asked: Vec<String>,
    /// Nothing answers any more after so many questions.
    left: Option<usize>,
    /// The last of them was heard, and only its answer is lost.
    heard: bool,
}

#[derive(Default, Clone)]
struct Nas(Arc<Mutex<Inside>>);

const JELLYFIN: &str = "tank/crumpet/jellyfin";

impl Inside {
    fn start(&mut self, name: &str) {
        let (state, runs) = self.apps.get_mut(name).unwrap();
        let main = &runs["services"]["main"];
        let from = main["volumes"][0]["source"].as_str().unwrap().strip_prefix("/mnt/").unwrap();
        let data = &mut self.datasets.get_mut(from.strip_suffix("/main/config").unwrap()).unwrap().data;
        let new = main["image"].as_str().unwrap().split("@sha256:").nth(1).unwrap()[..1].to_string();
        let old = data.get("version").cloned().unwrap_or("0".into());
        self.starts += 1;
        *state = if old > new { "CRASHED" } else { "RUNNING" }.into();
        if old > new {
            return;
        }
        data.insert("version".into(), new.clone());
        match new.as_str() {
            "8" => *state = "DEPLOYING".into(),
            "9" => {
                data.insert("library".into(), "spoiled".into());
                *state = "CRASHED".into();
            }
            _ => {}
        }
    }

    fn dataset(&mut self, name: &Value) -> Result<&mut Dataset> {
        let gone = || Error::Unsupported(format!("{name} does not exist"));
        self.datasets.get_mut(name.as_str().unwrap()).ok_or_else(gone)
    }

    fn answer(&mut self, what: &str, with: &Value) -> Result<Value> {
        let first = &with[0];
        let filter = &first[0][2];
        let name = first.as_str().unwrap_or_default().to_string();
        let note = |dataset: &mut Dataset, notes: &Value| {
            for one in notes.as_array().into_iter().flatten() {
                let (key, value) = (one["key"].as_str().unwrap(), one["value"].as_str().unwrap());
                assert!(value.chars().count() <= 1024, "TrueNAS takes no longer one: {value}");
                dataset.notes.insert(key.into(), value.into());
            }
        };
        Ok(match what {
            "docker.config" => json!({"pool": self.pool}),
            "docker.status" => json!({"status": "RUNNING"}),
            "docker.update" => {
                self.pool = first["pool"].as_str().map(str::to_string);
                json!(1)
            }
            "pool.query" => {
                json!([
                    {"name": "small", "healthy": true, "free": 10},
                    {"name": "tank", "healthy": true, "free": 90},
                    {"name": "broken", "healthy": false, "free": 900},
                ])
            }
            "core.get_jobs" if first[0][0] == "state" => json!([]),
            "core.get_jobs" => json!([{"state": "SUCCESS"}]),
            "pool.dataset.query" if filter == "tank" => {
                json!([{"id": "tank", "available": {"parsed": 9_000_000_000u64}}])
            }
            "pool.dataset.query" => {
                let wanted = filter.as_str().unwrap();
                let all = self.datasets.iter().filter(|(name, _)| match first[0][1] == "^" {
                    true => name.starts_with(wanted),
                    false => *name == wanted,
                });
                all.map(|(name, dataset)| {
                    let notes: BTreeMap<_, _> =
                        dataset.notes.iter().map(|(key, value)| (key, json!({"value": value}))).collect();
                    json!({"id": name, "mountpoint": format!("/mnt/{name}"), "user_properties": notes})
                })
                .collect()
            }
            "pool.dataset.create" => {
                let name = first["name"].as_str().unwrap().to_string();
                assert!(name
                    .rsplit_once('/')
                    .is_some_and(|(above, _)| above == "tank" || self.datasets.contains_key(above)));
                let mut dataset = Dataset::default();
                note(&mut dataset, &first["user_properties"]);
                assert!(self.datasets.insert(name, dataset).is_none(), "twice");
                json!({})
            }
            "pool.dataset.update" => {
                note(self.dataset(first)?, &with[1]["user_properties_update"]);
                json!({})
            }
            "pool.dataset.delete" => {
                self.dataset(first)?;
                let below = format!("{name}/");
                self.datasets.retain(|one, _| *one != name && !one.starts_with(&below));
                json!(true)
            }
            "pool.snapshot.query" => {
                let all = &self.dataset(filter)?.snapshots;
                all.iter().map(|(name, _)| json!({"snapshot_name": name})).collect()
            }
            "pool.snapshot.create" => {
                let dataset = self.dataset(&first["dataset"])?;
                dataset.snapshots.push((first["name"].as_str().unwrap().into(), dataset.data.clone()));
                json!({})
            }
            "pool.snapshot.delete" | "pool.snapshot.rollback" => {
                let (dataset, snapshot) = name.split_once('@').unwrap();
                let running = self.apps.values().any(|(state, _)| state != "STOPPED");
                let dataset = self.dataset(&json!(dataset))?;
                let at = dataset.snapshots.iter().position(|(name, _)| name == snapshot);
                let at = at.ok_or_else(|| Error::Unsupported("no such snapshot".into()))?;
                if what == "pool.snapshot.delete" {
                    dataset.snapshots.remove(at);
                } else {
                    assert!(!running, "its data is taken from under it");
                    dataset.data = dataset.snapshots[at].1.clone();
                    dataset.snapshots.truncate(at + 1);
                }
                json!(true)
            }
            "app.image.pull" => {
                let image = first["image"].as_str().unwrap();
                if image.contains("@sha256:0") {
                    return Err(Error::Unsupported("manifest unknown".into()));
                }
                self.images.insert(image.into());
                json!(1)
            }
            "app.image.query" => {
                self.images.iter().map(|image| json!({"id": image, "repo_digests": [image]})).collect()
            }
            "app.image.delete" => {
                let used = self.apps.values().any(|(_, runs)| runs["services"]["main"]["image"] == *first);
                if used {
                    return Err(Error::Unsupported("in use".into()));
                }
                self.images.remove(&name);
                json!(true)
            }
            "app.used_ports" => json!([8096]),
            "app.query" => match self.apps.get(filter.as_str().unwrap()) {
                Some((state, runs)) => {
                    let image = &runs["services"]["main"]["image"];
                    let containers = if state == "STOPPED" { json!([]) } else { json!([{"id": "c", "image": image}]) };
                    json!([{"state": state, "active_workloads": {"container_details": containers}}])
                }
                None => json!([]),
            },
            "app.create" => {
                let name = first["app_name"].as_str().unwrap().to_string();
                let new = ("STOPPED".into(), first["custom_compose_config"].clone());
                assert!(self.apps.insert(name.clone(), new).is_none(), "twice");
                self.start(&name);
                json!(1)
            }
            "app.update" => {
                let app = self.apps.get_mut(&name).unwrap();
                assert_eq!(app.0, "STOPPED", "(else it is started, too soon)");
                app.1 = with[1]["custom_compose_config"].clone();
                json!(1)
            }
            "app.start" => {
                self.start(&name);
                json!(1)
            }
            "app.stop" => {
                self.apps.get_mut(&name).unwrap().0 = "STOPPED".into();
                json!(1)
            }
            "app.delete" => {
                self.apps.remove(&name).unwrap();
                json!(1)
            }
            "filesystem.stat" => match name.as_str() {
                "/mnt/tank/link" => json!({"type": "DIRECTORY", "realpath": "/mnt/tank/.ix-apps/docker"}),
                "/mnt/tank/films/a.mkv" => json!({"type": "FILE", "realpath": name}),
                _ => json!({"type": "DIRECTORY", "realpath": name}),
            },
            "filesystem.listdir" => json!([{"name": "tank"}, {"name": ".ix"}, {"name": "Attic"}]),
            other => panic!("{other} is not known here"),
        })
    }
}

impl Asked for Nas {
    fn ask(&self, what: &str, with: Value) -> Result<Value> {
        let mut inside = hold(&self.0);
        let gone = || Error::Network("The power went.".into());
        match inside.left {
            Some(0) => return Err(gone()),
            Some(left) => inside.left = Some(left - 1),
            None => {}
        }
        inside.asked.push(what.into());
        let said = inside.answer(what, &with);
        if inside.left == Some(0) && inside.heard {
            return Err(gone());
        }
        said
    }
    fn log(&self, _: &str, _: &str) -> Vec<String> {
        vec!["starting".into(), "Error: the library could not be opened".into(), "bye".into()]
    }
    fn host(&self) -> String {
        "nas.local".into()
    }
}

impl Nas {
    fn new() -> Nas {
        let nas = Nas::default();
        hold(&nas.0).pool = Some("tank".into());
        nas
    }

    /// With version `number` set up, and a library in it.
    fn with(number: char) -> Nas {
        let nas = Nas::new();
        nas.place().install(&jellyfin(number), &Folders::new(), &mut |_| true).unwrap();
        hold(&nas.0).datasets.get_mut(JELLYFIN).unwrap().data.insert("library".into(), "mine".into());
        nas
    }

    fn place(&self) -> TrueNas {
        let soon = Duration::from_millis(40);
        let patience = Patience { first: soon, update: soon, pause: Duration::from_micros(50) };
        TrueNas { known: Known::default(), way: Box::new(self.clone()), patience, key: None }
    }

    fn cut_after(&self, questions: Option<usize>, heard: bool) {
        let mut inside = hold(&self.0);
        (inside.left, inside.heard) = (questions, heard);
    }

    /// The version that wrote its data last, and the person's library.
    fn kept(&self) -> (String, String) {
        let inside = hold(&self.0);
        let read = |key: &str| inside.datasets.get(JELLYFIN).and_then(|one| one.data.get(key).cloned());
        (read("version").unwrap_or_default(), read("library").unwrap_or_default())
    }

    /// The version TrueNAS runs.
    fn runs(&self) -> Option<String> {
        let inside = hold(&self.0);
        let image = inside.apps.get("crumpet-jellyfin")?.1["services"]["main"]["image"].as_str()?.to_string();
        Some(image.split("@sha256:").nth(1)?[..1].to_string())
    }

    fn snapshots(&self) -> usize {
        hold(&self.0).datasets.get(JELLYFIN).map_or(0, |one| one.snapshots.len())
    }

    fn images(&self) -> usize {
        hold(&self.0).images.len()
    }
}

fn jellyfin(number: char) -> Server {
    let mut app = crumpet_fetch::servers::bundled().remove(0);
    app.version = format!("{number}.0");
    app.parts[0].digest = format!("sha256:{}", number.to_string().repeat(64));
    app
}

fn yes(_: Step) -> bool {
    true
}

#[test]
fn an_app_is_set_up_out_of_sight_until_it_has_its_owner() {
    let nas = Nas::new();
    let place = nas.place();
    let folders = Folders::from([("video".to_string(), "/mnt/tank/films/".to_string())]);
    let one = place.install(&jellyfin('1'), &folders, &mut yes).unwrap();
    assert!(!one.shared && (20_000..32_500).contains(&one.port), "{}", one.port);
    assert_eq!(one.folders["video"], "/mnt/tank/films");
    assert!(place.address_at_home(&one).is_none());
    assert_eq!(place.address(&one).unwrap(), format!("http://nas.local:{}", one.port));
    let found = place.list().unwrap();
    assert_eq!((found.len(), found[0].state, found[0].unfinished), (1, State::Running, false));
    assert!(hold(&nas.0).datasets.contains_key("tank/crumpet/jellyfin/again"));

    // (8096 is taken there.)
    place.move_in(&one).unwrap();
    let one = place.find("jellyfin").unwrap().unwrap().installed;
    assert_eq!((one.port, one.shared), (8097, true));
    assert_eq!(place.address_at_home(&one).unwrap(), "http://nas.local:8097");
    // Once more changes nothing.
    assert_eq!(place.install(&jellyfin('2'), &folders, &mut yes).unwrap(), one);
}

#[test]
fn only_the_persons_own_folders_can_be_given() {
    let nas = Nas::new();
    let place = nas.place();
    for path in ["/mnt/tank", "/etc", "/mnt/tank/link", "/mnt/tank/crumpet/other", "/mnt/tank/films/a.mkv"] {
        let folders = Folders::from([("video".to_string(), path.to_string())]);
        assert!(place.install(&jellyfin('1'), &folders, &mut yes).is_err(), "{path}");
    }
    assert_eq!(nas.images(), 0, "said before anything is downloaded");
    assert_eq!(place.folders_in("").unwrap(), ("/mnt".into(), vec!["Attic".into(), "tank".into()]));
    assert_eq!(place.folders_in("/etc").unwrap().0, "/mnt");
    for (path, may) in [
        (place.top(), false),
        ("/mnt/tank", false),
        ("/mnt/tank/films", true),
        ("/mnt/tank/crumpet", false),
        ("/mnt/tank/crumpet/jellyfin/main", false),
        ("/mnt/old/.ix-apps", false),
        ("/mnt/tank/films/crumpet", true),
    ] {
        assert_eq!(place.may_give(path), may, "{path}");
    }
}

#[test]
fn a_truenas_without_a_pool_for_apps_is_told_one() {
    let nas = Nas::default();
    let place = nas.place();
    assert_eq!(place.ready().unwrap(), Ready::NeedsPodman);
    assert!(place.list().unwrap().is_empty() && place.find("jellyfin").unwrap().is_none());
    assert!(!place.kept("jellyfin").unwrap());
    place.get_podman().unwrap();
    assert_eq!(hold(&nas.0).pool.as_deref(), Some("tank"), "the one with the most room that is well");
    assert_eq!(place.ready().unwrap(), Ready::Yes);
}

#[test]
fn an_app_that_does_not_start_leaves_nothing_behind() {
    let nas = Nas::new();
    let wrong = nas.place().install(&jellyfin('9'), &Folders::new(), &mut yes).unwrap_err();
    let Error::Told(told) = wrong else { panic!("{wrong}") };
    assert!(told.detail.contains("could not be opened"), "in its own words: {}", told.detail);
    let inside = hold(&nas.0);
    assert!(inside.apps.is_empty() && inside.images.is_empty());
    assert_eq!(inside.datasets.keys().collect::<Vec<_>>(), ["tank/crumpet"]);
}

#[test]
fn an_update_keeps_the_data_and_the_way_back() {
    let nas = Nas::with('1');
    let place = nas.place();
    assert_eq!(place.update(&jellyfin('2'), &mut yes).unwrap(), Updated::Yes);
    assert_eq!(nas.kept(), ("2".into(), "mine".into()));
    let found = place.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.before.as_deref()), ("2.0", Some("1.0")));
    assert_eq!(place.update(&jellyfin('2'), &mut yes).unwrap(), Updated::Same);
    // The version before the one before is let go, with its image and its snapshot. One the
    // person made is theirs.
    hold(&nas.0).datasets.get_mut(JELLYFIN).unwrap().snapshots.insert(0, ("auto-daily".into(), Data::new()));
    place.update(&jellyfin('3'), &mut yes).unwrap();
    assert_eq!((nas.images(), nas.snapshots()), (2, 2));
    place.go_back("jellyfin", &mut yes).unwrap();
    assert_eq!(nas.kept(), ("2".into(), "mine".into()));
    let found = place.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.before, found.state), ("2.0", None, State::Running));
    assert_eq!((nas.images(), nas.snapshots()), (1, 1));
}

#[test]
fn an_update_that_does_not_start_or_cannot_be_had_leaves_it_as_it_was() {
    let nas = Nas::with('1');
    let place = nas.place();
    let Updated::WentBack(why) = place.update(&jellyfin('9'), &mut yes).unwrap() else { panic!() };
    assert!(why.contains("could not be opened"), "{why}");
    assert_eq!(nas.kept(), ("1".into(), "mine".into()), "what the new version spoiled is as it was");
    assert!(place.update(&jellyfin('0'), &mut yes).is_err());
    let found = place.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.state, found.unfinished), ("1.0", State::Running, false));
    assert_eq!((nas.images(), nas.snapshots()), (1, 0));
}

/// A version that runs and never answers: called off, it is as it was. Cut off, it is left to
/// what it may be doing, nothing else is done to it, and the person can still go back at once.
#[test]
fn a_version_that_never_answers_can_be_left() {
    let nas = Nas::with('1');
    let place = nas.place();
    let mut asked = 0;
    let called_off = place.update(&jellyfin('8'), &mut |step| {
        asked += usize::from(step == Step::Starting);
        asked < 3
    });
    assert!(matches!(called_off, Err(Error::Cancelled)));
    assert_eq!(nas.kept(), ("1".into(), "mine".into()));
    let cut_off = (1..200).find(|cuts| {
        nas.cut_after(Some(*cuts), false);
        let _ = place.update(&jellyfin('8'), &mut yes);
        nas.cut_after(None, false);
        let found = place.find("jellyfin").unwrap().unwrap();
        found.state == State::Starting && found.unfinished
    });
    assert!(cut_off.is_some());
    let before = hold(&nas.0).starts;
    place.mend("jellyfin", &mut yes).unwrap();
    assert_eq!(hold(&nas.0).starts, before, "it is not disturbed");
    let wrong = place.turn("jellyfin", false, &mut yes).unwrap_err();
    assert!(wrong.to_string().contains("still starting"), "{wrong}");
    place.go_back("jellyfin", &mut yes).unwrap();
    assert_eq!(nas.kept(), ("1".into(), "mine".into()));
    let found = place.find("jellyfin").unwrap().unwrap();
    assert_eq!((found.installed.app.version.as_str(), found.state, found.unfinished), ("1.0", State::Running, false));
}

/// It is cut off after the first question, after the second, and so on through the whole of
/// everything that can be done, with the last question heard there or not. Whenever that is,
/// the app is there afterwards as it was or as it was to be, and the person's library in it.
#[test]
fn everything_can_be_cut_off_anywhere() {
    type Change = fn(&TrueNas) -> Result<()>;
    let changes: [(&str, Change); 8] = [
        ("install", |p| p.install(&jellyfin('2'), &Folders::new(), &mut yes).map(drop)),
        ("again", |p| p.install(&jellyfin('2'), &Folders::new(), &mut yes).map(drop)),
        ("update", |p| p.update(&jellyfin('2'), &mut yes).map(drop)),
        ("spoils", |p| p.update(&jellyfin('9'), &mut yes).map(drop)),
        ("go-back", |p| p.go_back("jellyfin", &mut yes).map(drop)),
        ("off", |p| p.turn("jellyfin", false, &mut yes).map(drop)),
        ("remove", |p| p.remove("jellyfin", false)),
        ("delete", |p| p.remove("jellyfin", true)),
    ];
    for ((name, change), heard) in changes.into_iter().flat_map(|one| [(one, false), (one, true)]) {
        let mut cuts = 1;
        loop {
            let nas = if name == "install" { Nas::new() } else { Nas::with('1') };
            let place = nas.place();
            match name {
                "go-back" => drop(place.update(&jellyfin('2'), &mut yes).unwrap()),
                "again" => place.remove("jellyfin", false).unwrap(),
                _ => {}
            }
            nas.cut_after(Some(cuts), heard);
            let whole = change(&place).is_ok();
            nas.cut_after(None, false);
            place.mend("jellyfin", &mut yes).unwrap();
            let at = format!("{name}, cut after {cuts}, heard: {heard}");
            let mine = nas.kept().1 == "mine";
            match place.find("jellyfin").unwrap() {
                Some(found) => {
                    let version = &found.installed.app.version[..1];
                    assert!(!found.unfinished, "{at}");
                    assert_eq!(nas.kept().0, version, "{at}");
                    assert_eq!(nas.runs().as_deref(), Some(version), "{at}");
                    assert_eq!(found.state, if found.installed.off { State::Off } else { State::Running }, "{at}");
                    assert!(name == "install" || mine, "{at}");
                    assert!(name != "spoils" || version == "1", "{at}");
                    // And the next update goes as if nothing had been.
                    assert_eq!(place.update(&jellyfin('3'), &mut yes).unwrap(), Updated::Yes, "{at}");
                    assert_eq!(nas.kept().0, if found.installed.off { version } else { "3" }, "{at}");
                    // (A download nobody got to use may be left: it is there for the next try.)
                    assert!(nas.snapshots() == 1 && (2..=3).contains(&nas.images()), "{at}");
                }
                None => {
                    assert!(["install", "again", "remove", "delete"].contains(&name), "{at}");
                    assert!(nas.runs().is_none(), "{at}");
                    let stays = place.kept("jellyfin").unwrap();
                    assert!(stays == mine && (stays || ["install", "delete"].contains(&name)), "{at}");
                }
            }
            if whole {
                break;
            }
            cuts += 1;
            assert!(cuts < 300, "it never ends");
        }
        assert!(cuts > 5, "{name}: {cuts}");
    }
}

#[test]
fn removed_it_is_gone_and_its_data_only_when_asked() {
    let nas = Nas::with('2');
    let place = nas.place();
    place.remove("jellyfin", false).unwrap();
    assert!(place.list().unwrap().is_empty() && nas.runs().is_none() && nas.images() == 0);
    assert!(nas.kept().1 == "mine" && place.kept("jellyfin").unwrap());
    // A version that cannot be used takes nothing of what was kept along with it…
    assert!(place.install(&jellyfin('9'), &Folders::new(), &mut yes).is_err());
    assert_eq!(nas.kept(), ("2".into(), "mine".into()));
    // …and the next one finds it all, at its usual port: it has its owner.
    let one = place.install(&jellyfin('3'), &Folders::new(), &mut yes).unwrap();
    assert_eq!((nas.kept().0.as_str(), one.port, one.shared, nas.snapshots()), ("3", 8097, true, 0));
    assert!(!place.kept("jellyfin").unwrap());
    place.remove("jellyfin", false).unwrap();
    place.remove("jellyfin", true).unwrap();
    assert!(!place.kept("jellyfin").unwrap() && hold(&nas.0).datasets.len() == 1);
}

#[test]
fn a_download_can_be_called_off() {
    let nas = Nas::new();
    struct Slow(Nas);
    impl Asked for Slow {
        fn ask(&self, what: &str, with: Value) -> Result<Value> {
            match what {
                "core.get_jobs" => Ok(json!([{"state": "RUNNING", "progress": {"percent": 50}}])),
                "core.job_abort" => Ok(json!(null)),
                _ => self.0.ask(what, with),
            }
        }
        fn log(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn host(&self) -> String {
            String::new()
        }
    }
    let place = TrueNas { way: Box::new(Slow(nas.clone())), ..nas.place() };
    let mut steps = Vec::new();
    let called_off = place.install(&jellyfin('1'), &Folders::new(), &mut |step| {
        steps.push(step);
        steps.len() < 3
    });
    assert!(matches!(called_off, Err(Error::Cancelled)));
    let all = jellyfin('1').download("x86_64");
    assert_eq!(steps[0], Step::Downloading(all / 100 * 50, all));
    assert!(hold(&nas.0).datasets.is_empty());
}
