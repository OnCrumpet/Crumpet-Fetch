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
}

const AT: &str = "https://meadow.example";

impl Meadow {
    fn new() -> (Arc<Meadow>, Added) {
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
        let store = serde_json::json!({ "name": "Meadow", "apps": [{ "url": "apps.json" }], "live": {
            "search": "api/search", "ratings": "api/ratings", "reviews": "api/reviews",
            "owned": "api/owned", "files": "https://meadow.example/api/files?v=1",
            "sign_in": { "device": "api/device", "token": "api/token", "client_id": "crumpet", "scope": "apps" } } });
        let list = list.to_string();
        let (file, sig) = signed::publish(&[&secret], &store.to_string(), |_| Some(list.clone().into_bytes())).unwrap();
        let files = [("crumpet-store.json", file), ("crumpet-store.json.sig", sig), ("apps.json", list)];
        let files = files.into_iter().map(|(name, text)| (format!("{AT}/{name}"), text)).collect();
        let added = Added { name: "Meadow".into(), url: format!("{AT}/crumpet-store.json"), key, off: false };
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
        let mut state = self.state.lock().unwrap();
        state.asked.push(url.to_string());
        assert!(body.contains("client_id=crumpet"), "{body}");
        let handed = |key: u32| {
            format!(r#"{{"access_token":"access-{key}","refresh_token":"refresh-{key}","expires_in":3600}}"#)
        };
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
    kept.get_mut("meadow").unwrap().access = "stale".into();
    keeper.put(ADDED_STORES, &serde_json::to_string(&kept).unwrap()).unwrap();
    owned(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!(all(&keeper)["meadow"].access, "access-2");
    // One that is about to run out is renewed before it is used.
    let mut kept = all(&keeper);
    kept.get_mut("meadow").unwrap().until = now() + 5;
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

    // Only while the sign-in is lent, and only at an address that can be used.
    take_back();
    assert!(file_address(web.as_ref(), &bought).is_err());
    lend(web.as_ref(), &keeper, &store).unwrap();
    assert_eq!(file_address(web.as_ref(), &bought).unwrap(), "https://files.meadow.example/one-time");
    assert!(file_address(web.as_ref(), &Bought::read(&assets[1].url).unwrap()).is_err(), "a file: address");
    let refused = file_address(web.as_ref(), &Bought { app: "other".into(), ..bought }).unwrap_err();
    assert!(refused.to_string().contains("haven't bought"), "{refused}");
    take_back();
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
