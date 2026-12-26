use super::*;
use crate::secrets::{Place, Vault};
use crumpet_fetch::reviewing::Draft;
use crumpet_fetch::source::own::{Added, OwnSources};
use crumpet_fetch::source::{signed, Source};
use std::path::Path;
use std::sync::Arc;

/// A made-up store: its signed files, and a server that signs people in, knows what
/// they bought and takes reviews.
struct Meadow {
    files: BTreeMap<String, String>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    approved: bool,
    /// The access key it takes now, by number; each renewal makes the next.
    key: u32,
    ended: bool,
    reviews: Vec<serde_json::Value>,
    asked: Vec<String>,
    /// The pages the code is typed on, where a test says other ones.
    pages: Option<(String, String)>,
    /// What happens while a sign-in is being renewed.
    meanwhile: Option<Box<dyn FnOnce() + Send>>,
}

const AT: &str = "https://meadow.example";

impl Meadow {
    fn new() -> (Arc<Meadow>, Added) {
        Meadow::with(serde_json::json!({
            "search": "api/search", "ratings": "api/ratings", "reviews": "api/reviews",
            "owned": "api/owned", "files": "https://meadow.example/api/files?v=1",
            "sign_in": { "device": "api/device", "token": "api/token", "client_id": "crumpet", "scope": "apps" } }))
    }

    fn with(live: serde_json::Value) -> (Arc<Meadow>, Added) {
        let (secret, key) = signed::new_key().unwrap();
        let sum = "ab".repeat(32);
        let list = serde_json::json!({ "format": 1, "apps": [
            { "id": "kettle", "name": "Kettle Timer", "summary": "Says when the tea is ready",
              "releases": [{ "version": "1", "files": [{ "url": "kettle-x86_64.AppImage", "sha256": sum }] }] },
            { "id": "almanac", "name": "Garden Almanac", "summary": "When to sow what",
              "price": "€4.99", "buy": "/buy/almanac",
              "releases": [{ "version": "2.0", "files": [
                { "url": "almanac-x86_64.AppImage", "sha256": sum }, { "url": "almanac-arm64.AppImage", "sha256": sum },
                { "url": "almanac-setup.exe", "sha256": sum }] }] },
        ]});
        let store = serde_json::json!({ "name": "Meadow", "apps": [{ "url": "apps.json" }], "live": live });
        let list = list.to_string();
        let (file, sig) = signed::publish(&[&secret], &store.to_string(), |_| Some(list.clone().into_bytes())).unwrap();
        let files = [("crumpet-store.json", file), ("crumpet-store.json.sig", sig), ("apps.json", list)];
        let files = files.into_iter().map(|(name, text)| (format!("{AT}/{name}"), text)).collect();
        let added = Added { name: "Meadow".into(), url: format!("{AT}/crumpet-store.json"), key, ..Default::default() };
        (Arc::new(Meadow { files, state: Mutex::default() }), added)
    }

    fn let_in(&self, authorization: &str, url: &str) -> Result<()> {
        let state = self.state.lock().unwrap();
        match !state.ended && authorization == format!("Bearer access-{}", state.key) {
            true => Ok(()),
            false => Err(Error::Status { code: 401, url: url.into() }),
        }
    }
}

impl Http for Meadow {
    fn get(&self, url: &str) -> Result<String> {
        self.state.lock().unwrap().asked.push(url.to_string());
        let path = url.strip_prefix(AT).unwrap();
        Ok(match path {
            // An id nobody signed for is answered with too, as a broken-into server might.
            "/api/search?q=brew&limit=10" => r#"{"apps":["evil","kettle"]}"#.into(),
            "/api/ratings" => r#"{"kettle":{"average":4.5,"count":12},"almanac":"odd"}"#.into(),
            "/api/reviews?app=kettle&language=de" => {
                r#"{"reviews":[{"stars":5,"title":"Gut","text":"Pfeift leise.","author":"Ana","link":"javascript:1"},
                               {"stars":9}, "odd"],"next":"2"}"#
                    .into()
            }
            "/api/reviews?app=kettle&language=de&after=2" => r#"{"reviews":[{"stars":2,"text":"Too quiet"}]}"#.into(),
            _ => return self.files.get(url).cloned().ok_or_else(|| Error::NotFound(url.into())),
        })
    }

    fn ask_form(&self, url: &str, body: &str) -> Result<String> {
        let renewing = body.contains("grant_type=refresh_token");
        let meanwhile = renewing.then(|| self.state.lock().unwrap().meanwhile.take()).flatten();
        meanwhile.into_iter().for_each(|meanwhile| meanwhile());
        let mut state = self.state.lock().unwrap();
        state.asked.push(url.to_string());
        assert!(body.contains("client_id=crumpet"), "{body}");
        let handed = |key: u32| {
            format!(r#"{{"access_token":"access-{key}","refresh_token":"refresh-{key}","expires_in":3600}}"#)
        };
        if let Some((page, whole)) = state.pages.as_ref().filter(|_| url.ends_with("/api/device")) {
            return Ok(format!(
                r#"{{"device_code":"d","user_code":"A","verification_uri":"{page}","verification_uri_complete":"{whole}",
                    "expires_in":18446744073709551615}}"#
            ));
        }
        Ok(match url.strip_prefix(AT).unwrap() {
            "/api/device" => r#"{"device_code":"d&1","user_code":"WDJB-MJHT",
                "verification_uri":"https://meadow.example/code","interval":0}"#
                .into(),
            "/api/token" if body.contains("device_code=d%261") && state.approved => {
                state.key += 1;
                handed(state.key)
            }
            "/api/token" if body.contains("device_code=") => r#"{"error":"authorization_pending"}"#.into(),
            "/api/token" if !state.ended && body.contains(&format!("refresh_token=refresh-{}&", state.key)) => {
                state.key += 1;
                handed(state.key)
            }
            _ => r#"{"error":"invalid_grant"}"#.into(),
        })
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.let_in(authorization, url)?;
        Ok(match url.strip_prefix(AT).unwrap() {
            "/api/owned" => r#"{"apps":["almanac"],"account":"Ana"}"#.into(),
            "/api/files?v=1&app=almanac&version=2.0&file=almanac-x86_64.AppImage" => {
                r#"{"url":"https://files.meadow.example/one-time"}"#.into()
            }
            "/api/files?v=1&app=almanac&version=2.0&file=almanac-arm64.AppImage" => {
                r#"{"url":"file:///etc/passwd"}"#.into()
            }
            _ => return Err(Error::Status { code: 403, url: url.into() }),
        })
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        self.let_in(authorization, url)?;
        let review: serde_json::Value = serde_json::from_str(body).unwrap();
        if review["app"] != "kettle" {
            return Ok(r#"{"error":"Only for apps you have."}"#.into());
        }
        self.state.lock().unwrap().reviews.push(review);
        Ok("{}".into())
    }

    fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        unreachable!()
    }
}

#[derive(Default)]
struct Drawer(Mutex<BTreeMap<String, String>>);

impl Vault for Drawer {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn forget(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

fn keeper() -> Keeper {
    Keeper::new(Arc::new(Drawer::default()))
}

fn stores(web: &Arc<Meadow>, added: &Added) -> (OwnSources, AddedStore) {
    let sources = OwnSources::new(web.clone(), vec![added.clone()]);
    let store = sources.stores().remove(0);
    (sources, store)
}

fn signed_in_to(web: &Arc<Meadow>, store: &AddedStore) -> Keeper {
    let keeper = keeper();
    let code = start(web.as_ref(), store).unwrap();
    web.state.lock().unwrap().approved = true;
    assert_eq!(poll(web.as_ref(), &keeper, store, &code).unwrap(), Poll::Done);
    keeper
}

#[test]
fn a_store_signs_the_person_in_with_a_code() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let keeper = keeper();
    let code = start(web.as_ref(), &store).unwrap();
    assert_eq!((code.user_code.as_str(), code.interval), ("WDJB-MJHT", 1), "never without a pause");
    assert_eq!(poll(web.as_ref(), &keeper, &store, &code).unwrap(), Poll::Pending);
    assert!(!signed_in(&keeper, &store));
    web.state.lock().unwrap().approved = true;
    assert_eq!(poll(web.as_ref(), &keeper, &store, &code).unwrap(), Poll::Done);
    assert!(signed_in(&keeper, &store));
    let (apps, account) = owned(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!((apps.into_iter().collect::<Vec<_>>(), account.as_str()), (vec!["almanac".to_string()], "Ana"));

    sign_out(&keeper, &store).unwrap();
    assert!(!signed_in(&keeper, &store));
    assert!(owned(web.as_ref(), &keeper, &store).unwrap_err().to_string().contains("Sign in to Meadow first"));
}

#[test]
fn a_key_that_ran_out_is_renewed_and_one_the_store_ended_is_forgotten() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let keeper = signed_in_to(&web, &store);
    // The store no longer takes the key: the lasting one gets the next.
    let mut kept = all(&keeper);
    kept.get_mut(&store.id).unwrap().access = "stale".into();
    keeper.put(ADDED_STORES, &serde_json::to_string(&kept).unwrap()).unwrap();
    owned(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!(all(&keeper)[&store.id].access, "access-2");
    // One that is about to run out is renewed before it is used.
    let mut kept = all(&keeper);
    kept.get_mut(&store.id).unwrap().until = now() + 5;
    keeper.put(ADDED_STORES, &serde_json::to_string(&kept).unwrap()).unwrap();
    owned(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!(web.state.lock().unwrap().key, 3);

    web.state.lock().unwrap().ended = true;
    assert!(owned(web.as_ref(), &keeper, &store).is_err());
    assert!(!signed_in(&keeper, &store));
}

#[test]
fn a_sign_in_is_not_shown_to_another_store_of_the_same_name() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let keeper = signed_in_to(&web, &store);
    let mut other = store.clone();
    other.live.sign_in.as_mut().unwrap().token = "https://elsewhere.example/token".into();
    assert!(!signed_in(&keeper, &other));
    // Nor to one that says it signs in at the first one's address: it has its own key.
    let (_, posing) = stores(&web, &Added { key: "another".into(), ..added.clone() });
    assert_eq!((&posing.slug, &store.slug), (&"meadow".to_string(), &"meadow".to_string()));
    let posing = AddedStore { live: store.live.clone(), ..posing };
    assert!(!signed_in(&keeper, &posing));
    sign_out(&keeper, &posing).unwrap();
    assert!(signed_in(&keeper, &store), "and it is not signed out of the first by that");
    // Taken out, whether or not it can be reached.
    forget(&keeper, &added.id()).unwrap();
    assert!(!signed_in(&keeper, &store) && all(&keeper).is_empty());
}

#[test]
fn a_store_signs_people_in_on_one_server_only() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    assert!(store.live.sells());
    // What each address would be with the store's owner writing another site's there.
    let with = |change: fn(&mut Live)| {
        let mut live = store.live.clone();
        change(&mut live);
        let (web, added) = Meadow::with(serde_json::to_value(&live).unwrap());
        let problems = live.problems(&added.url);
        (stores(&web, &added).1.live, problems)
    };
    let away: [fn(&mut Live); 6] = [
        |live| live.sign_in.as_mut().unwrap().device = "https://code.example/device".into(),
        |live| live.sign_in.as_mut().unwrap().token = "https://code.example/token".into(),
        |live| live.owned = "https://meadow.example.evil.example/owned".into(),
        |live| live.owned = "https://meadow.example:8443/owned".into(),
        |live| live.files = "https://elsewhere.example/files".into(),
        |live| live.reviews = "https://elsewhere.example/reviews".into(),
    ];
    for (at, change) in away.into_iter().enumerate() {
        let (live, problems) = with(change);
        assert!(live.sign_in.is_none() && !live.sells(), "{at}: {live:?}");
        assert!(problems.len() == 1 && problems[0].contains("another server"), "{at}: {problems:?}");
    }
    // Nobody signs in for these, so they may be anywhere.
    let (live, problems) = with(|live| live.ratings = "https://elsewhere.example/ratings".into());
    assert!(live.sells() && problems.is_empty());
    // Never in the open.
    let (live, problems) = with(|live| {
        live.search = "http://meadow.example/search".into();
        live.sign_in.as_mut().unwrap().token = "http://meadow.example/token".into();
    });
    assert!(live.search.is_empty() && live.sign_in.is_none());
    assert_eq!(problems.len(), 2, "{problems:?}");
}

/// A store on the internet has no business with the programs on this device.
#[test]
fn only_a_store_on_this_device_answers_on_it() {
    let live = Live { search: "http://127.0.0.1:631/x".into(), ..Default::default() };
    for (base, wrong) in [
        ("https://meadow.example/s.json", 1),
        ("http://192.168.1.2/s.json", 1),
        ("http://127.0.0.1:8000/s.json", 0),
        ("http://localhost:8000/s.json", 0),
    ] {
        assert_eq!(live.problems(base).len(), wrong, "{base}");
    }
}

#[test]
fn the_code_is_typed_on_the_stores_own_server_or_nowhere() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let page = |page: &str, whole: &str| {
        web.state.lock().unwrap().pages = Some((page.into(), whole.into()));
        start(web.as_ref(), &store)
    };
    let refused = page("https://github.example/login/device", "").err().unwrap().told("");
    assert!(refused.detail.contains("github.example"), "{refused:?}");
    assert!(page("http://meadow.example/code", "").is_err() && page("javascript:alert(1)", "").is_err());
    let code = page("https://Meadow.example/code", "https://github.example/login/device?code=1").unwrap();
    assert_eq!(code.verification_uri_complete, "");
    let code = page("https://meadow.example/code", "https://meadow.example/code?c=1").unwrap();
    assert_eq!(code.verification_uri_complete, "https://meadow.example/code?c=1");
    // However long it says the code is good for, it is not waited for that long.
    assert_eq!(code.expires_in, 60 * 60);
}

#[test]
fn a_store_that_does_not_answer_is_named_and_the_others_are_not_lost() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let keeper = signed_in_to(&web, &store);
    let mut quiet =
        AddedStore { slug: "quiet".into(), id: "quiet".into(), name: "Quiet".into(), live: store.live.clone() };
    quiet.live.owned = format!("{AT}/api/nothing");
    let kept = all(&keeper).remove(&store.id);
    keep(&keeper, "quiet", kept, None).unwrap();
    let (known, silent) = all_owned(web.as_ref(), &keeper, &[quiet.clone(), store.clone()]);
    assert_eq!((known.len(), known["meadow"].len()), (1, 1));
    assert_eq!(silent, ["Quiet"]);

    // Signing out of one leaves the other's sign-in.
    sign_out(&keeper, &quiet).unwrap();
    assert!(signed_in(&keeper, &store) && !signed_in(&keeper, &quiet));
}

#[test]
fn a_keyring_that_does_not_answer_loses_nothing() {
    struct Stuck(Drawer, std::sync::atomic::AtomicBool);
    impl Vault for Stuck {
        fn place(&self) -> Place {
            Place::Keyring
        }
        fn get(&self, name: &str) -> Result<Option<String>> {
            match self.1.load(std::sync::atomic::Ordering::SeqCst) {
                true => Err(Error::Unsupported("locked".into())),
                false => self.0.get(name),
            }
        }
        fn set(&self, name: &str, value: &str) -> Result<()> {
            self.0.set(name, value)
        }
        fn forget(&self, name: &str) -> Result<()> {
            self.0.forget(name)
        }
    }
    let vault = Arc::new(Stuck(Drawer::default(), false.into()));
    let keeper = Keeper::new(vault.clone());
    let one = || Some(Kept { access: "a".into(), ..Kept::default() });
    keep(&keeper, "one", one(), None).unwrap();
    vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(keep(&keeper, "two", one(), None).is_err());
    vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(all(&keeper).into_keys().collect::<Vec<_>>(), ["one"]);
}

#[test]
fn a_sign_in_is_lent_to_the_installs_of_its_own_store_until_each_is_over() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    // (Under names of this test's own: what is lent is one place for the whole program.)
    let store = AddedStore { slug: "lender".into(), ..store };
    let keeper = signed_in_to(&web, &store);
    let file = |at: &str| Bought {
        store: at.into(),
        app: "almanac".into(),
        version: "2.0".into(),
        file: "almanac-x86_64.AppImage".into(),
    };
    let (mine, others) = (file("lender"), file("another"));
    let all = [store.clone()];
    let first = lend_for(web.as_ref(), &keeper, &all, &mine.written()).unwrap();
    assert!(file_address(web.as_ref(), &others).is_err(), "a sign-in for one store is not used at another");
    assert!(lend_for(web.as_ref(), &keeper, &all, &others.written()).is_err());
    // Two at once: the end of one is not the end of the other's, nor is an ordinary file's.
    let second = lend_for(web.as_ref(), &keeper, &all, &mine.written()).unwrap();
    drop(first);
    drop(lend_for(web.as_ref(), &keeper, &all, "https://example.org/plain.zip").unwrap());
    file_address(web.as_ref(), &mine).unwrap();
    drop(second);
    assert!(file_address(web.as_ref(), &mine).is_err());
}

#[test]
fn an_app_that_is_sold_is_a_page_until_it_is_bought_and_a_file_after() {
    let (web, added) = Meadow::new();
    let (sources, store) = stores(&web, &added);
    assert_eq!(sources.summary("meadow/almanac").unwrap().price.as_deref(), Some("€4.99"));
    let release = sources.releases("meadow/almanac").unwrap().remove(0);
    // A page for each system, and none of the files' addresses.
    assert_eq!(release.assets.len(), 2);
    for asset in &release.assets {
        assert_eq!(live::buying_page(&asset.url), Some("https://meadow.example/buy/almanac"));
    }

    let keeper = signed_in_to(&web, &store);
    let (mine, _) = owned(web.as_ref(), &keeper, &store).unwrap();
    let (web2, added2) = (web.clone(), added.clone());
    let kept = Arc::new(std::sync::RwLock::new(BTreeMap::from([("meadow".to_string(), mine)])));
    let sources = OwnSources::new(web2, vec![added2]).owned_by(kept);
    let assets = sources.releases("meadow/almanac").unwrap().remove(0).assets;
    assert_eq!(assets.len(), 3);
    assert!(assets.iter().all(|asset| asset.digest.is_some()), "held to the signed checksum");
    let bought = Bought::read(&assets[0].url).unwrap();
    assert_eq!((bought.app.as_str(), bought.file.as_str()), ("almanac", "almanac-x86_64.AppImage"));

    // Only at an address that can be used.
    let _lent = lend(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!(file_address(web.as_ref(), &bought).unwrap(), "https://files.meadow.example/one-time");
    assert!(file_address(web.as_ref(), &Bought::read(&assets[1].url).unwrap()).is_err(), "a file: address");
    let refused = file_address(web.as_ref(), &Bought { app: "other".into(), ..bought }).unwrap_err();
    assert!(refused.to_string().contains("haven't bought"), "{refused}");
}

#[test]
fn the_stores_search_ratings_and_reviews_are_used_and_its_list_still_decides() {
    let (web, added) = Meadow::new();
    let (sources, _) = stores(&web, &added);
    let found = sources.search("brew", 10).unwrap();
    assert_eq!(found.iter().map(|app| app.id.key.as_str()).collect::<Vec<_>>(), ["meadow/kettle"]);
    assert_eq!(found[0].rating.as_ref().map(|rating| rating.count), Some(12));
    // Its search not answering: the words of its list are looked through.
    assert_eq!(sources.search("sow", 10).unwrap().len(), 1);

    let (first, mark) = sources.reviews_after("meadow/kettle", "de", "");
    assert_eq!((first.len(), first[0].author.as_str(), first[0].link.as_str(), mark.as_str()), (1, "Ana", "", "2"));
    let (second, mark) = sources.reviews_after("meadow/kettle", "de", "2");
    assert_eq!((second.len(), mark.as_str()), (1, ""));
}

#[test]
fn a_review_is_posted_as_the_person_and_a_refusal_is_the_stores_own() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let keeper = signed_in_to(&web, &store);
    let draft = Draft { stars: 4, title: "Good".into(), text: "It whistles when it should.".into(), name: "".into() };
    write_review(web.as_ref(), &keeper, &store, "kettle", &draft, "1", "en").unwrap();
    assert_eq!(web.state.lock().unwrap().reviews[0]["stars"], 4);
    let why = write_review(web.as_ref(), &keeper, &store, "almanac", &draft, "1", "en").unwrap_err();
    assert!(why.to_string().contains("Only for apps you have."), "{why}");
}

/// The store calls the old sign-in ended because there is a newer one already, which
/// another Crumpet app or the person got meanwhile: that one is used.
#[test]
fn a_sign_in_that_was_replaced_meanwhile_is_not_lost() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let vault = Arc::new(Drawer::default());
    let keeper = Keeper::new(vault.clone());
    let code = start(web.as_ref(), &store).unwrap();
    web.state.lock().unwrap().approved = true;
    poll(web.as_ref(), &keeper, &store, &code).unwrap();
    let mut kept = all(&keeper);
    kept.get_mut(&store.id).unwrap().until = now() + 5;
    keeper.put(ADDED_STORES, &serde_json::to_string(&kept).unwrap()).unwrap();
    let (theirs, there, again) = (Keeper::new(vault), web.clone(), store.clone());
    web.state.lock().unwrap().meanwhile = Some(Box::new(move || {
        assert_eq!(poll(there.as_ref(), &theirs, &again, &code).unwrap(), Poll::Done);
    }));
    assert_eq!(owned(web.as_ref(), &keeper, &store).unwrap().1, "Ana");
}

/// Nobody waits for a store that takes its time over a renewal, and what it hands out
/// for a sign-in that is no more is not kept.
#[test]
fn signing_out_while_a_sign_in_is_renewed_holds() {
    let (web, added) = Meadow::new();
    let (_, store) = stores(&web, &added);
    let vault = Arc::new(Drawer::default());
    let keeper = Keeper::new(vault.clone());
    let code = start(web.as_ref(), &store).unwrap();
    web.state.lock().unwrap().approved = true;
    poll(web.as_ref(), &keeper, &store, &code).unwrap();
    let mut kept = all(&keeper);
    kept.get_mut(&store.id).unwrap().until = now() + 5;
    keeper.put(ADDED_STORES, &serde_json::to_string(&kept).unwrap()).unwrap();

    let (done, signed_out) = std::sync::mpsc::channel();
    let (theirs, id) = (vault.clone(), store.id.clone());
    web.state.lock().unwrap().meanwhile = Some(Box::new(move || {
        std::thread::spawn(move || {
            let keeper = Keeper::new(theirs);
            keep(&keeper, "another", Some(Kept { access: "b".into(), ..Kept::default() }), None).unwrap();
            forget(&keeper, &id).unwrap();
            done.send(()).unwrap();
        });
        // (A limit, so that one that waits by mistake fails and does not hang.)
        signed_out.recv_timeout(Duration::from_secs(10)).expect("signing out waited for the store");
    }));
    assert!(owned(web.as_ref(), &keeper, &store).unwrap_err().to_string().contains("Sign in to Meadow first"));
    let keeper = Keeper::new(vault);
    assert_eq!(all(&keeper).into_keys().collect::<Vec<_>>(), ["another"]);
}
