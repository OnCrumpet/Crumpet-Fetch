//! What is known of an app's safety and of the service it belongs to. The fixtures are
//! the real places' answers of 2026-12-29, cut down.

use super::*;
use crate::meta::leaving::Difficulty;

/// 2026-12-29.
const NOW: u64 = 1_798_502_400;

pub(super) const LISTS: [(&str, &str); 6] = [
    ("haveibeenpwned.com/api/v3/breaches", fixture!("hibp_breaches.json")),
    ("cisa.gov/sites/default/files/feeds", fixture!("cisa_kev.json")),
    ("api.2fa.directory/v4/all.json", fixture!("2fa_directory.json")),
    ("jdm-contrib/jdm/master/_data/sites.json", fixture!("justdeleteme.json")),
    ("api.tosdr.org/search/v5?query=spotify.com", fixture!("tosdr_search_spotify.json")),
    ("api.tosdr.org/service/v3?id=225", fixture!("tosdr_service_spotify.json")),
];

fn site(host: &str) -> (String, Matched) {
    (host.to_string(), Matched::Website)
}

fn known(app: &str, name: &str, website: &str) -> Known {
    let website = Some(website.to_string()).filter(|url| !url.is_empty());
    Known { app: app.into(), name: name.into(), website, ..Known::default() }
}

#[test]
fn a_website_is_the_apps_only_where_it_is_not_somebodys_page() {
    let of = |app: &str, website: &str| service::site_of(&known(app, "Spotify", website), None).map(|(host, _)| host);
    assert_eq!(of("flathub:com.spotify.Client", "https://www.spotify.com/download").as_deref(), Some("spotify.com"));
    // An app that is a website is that website, whatever else is said.
    assert_eq!(of("web:open.spotify.com", "https://example.org").as_deref(), Some("open.spotify.com"));
    // Discord's own front page is Discord's; an invitation there is somebody's.
    assert_eq!(of("flathub:com.discordapp.Discord", "https://discord.com/").as_deref(), Some("discord.com"));
    assert_eq!(of("github:a/b", "https://discord.com/invite/abc"), None);
    for page in [
        "https://me.fc2.com/",
        "https://me.typeform.com/to/x",
        "https://me.myfritz.net",
        "https://somebody.github.io/",
        "https://sites.google.com/view/me",
        "https://me.itch.io",
        "",
    ] {
        assert_eq!(of("github:a/b", page), None, "{page}");
    }
    // Somebody's own name at such a host is theirs, opened as an app too; the host itself
    // and a part of a site that has no such names are not.
    for (app, site) in [
        ("web:someone.tumblr.com", None),
        ("web:mygame.itch.io", None),
        ("web:itch.io", Some("itch.io")),
        ("web:www.tumblr.com", Some("tumblr.com")),
        ("web:music.youtube.com", Some("music.youtube.com")),
    ] {
        assert_eq!(of(app, "").as_deref(), site, "{app}");
    }
    // A page about it, somewhere: the forum's leaks are not the app's.
    assert_eq!(of("fdroid:org.example.app", "https://forum.example.org/t/some-app.123/"), None);
    assert_eq!(of("fdroid:org.example.app", "https://forum.xda-developers.com/t/spotify.123/"), None);
    assert_eq!(of("fdroid:org.example.app", "https://app.example.org/").as_deref(), Some("app.example.org"));
    let word = Known {
        developer: "Microsoft Corporation".into(),
        ..known("winget:x", "Word", "https://www.microsoft.com/en/word")
    };
    assert_eq!(service::site_of(&word, None).map(|(host, _)| host).as_deref(), Some("microsoft.com"));
    assert_eq!(service::climb("open.spotify.com"), ["open.spotify.com", "spotify.com"]);
    assert_eq!(service::whole_site("open.spotify.com"), "spotify.com");
    assert_eq!(service::whole_site("www.bbc.co.uk"), "bbc.co.uk");
    assert_eq!(service::whole_site("t.me"), "t.me");
    // An ending has two parts because its country's have, not because it is short.
    assert_eq!(service::whole_site("app.n8n.io"), "n8n.io");
    assert_eq!(service::whole_site("navigator.web.de"), "web.de");
    // The address of a person's own server is nobody else's business.
    for own in [
        "192.168.1.20",
        "93.184.216.34",
        "nas.local",
        "nas",
        "cloud.home.arpa",
        "nas.home",
        "nas.localdomain",
        "nas.fritz.box",
        "fritz.box",
        "me.ts.net",
        "192.168.1.20:8096",
        "[::1]",
    ] {
        assert_eq!(of(&format!("web:{own}"), ""), None, "{own}");
        assert_eq!(of("github:a/b", &format!("https://{own}/")), None, "{own}");
    }
    // Known of the item it was matched to.
    let mut identity =
        wikidata::identify(&Web::with(&HADES_PAGES), &hades(), "en", None, true).unwrap().identity.unwrap();
    identity.website = "https://www.spotify.com/".into();
    let known = known("github:a/b", "Spotify", "");
    assert_eq!(service::site_of(&known, Some(&identity)), Some(("spotify.com".into(), Matched::Wikidata)));
    assert!(service::under("open.spotify.com", "spotify.com") && !service::under("notspotify.com", "spotify.com"));
}

#[test]
fn a_services_leaks_are_found_by_its_website_and_credited() {
    let (web, dir) = (Web::with(&LISTS), temp("breaches"));
    let found = breaches::fetch(&web, &dir, NOW, &site("www.canva.com")).unwrap().unwrap().found;
    assert_eq!(found.len(), 1);
    let leak = &found[0];
    assert_eq!((leak.site.as_str(), leak.date.as_str(), leak.accounts), ("canva.com", "2019-05-24", 137_272_116));
    assert!(leak.kinds.iter().any(|kind| kind == "Passwords"));
    assert_eq!(leak.credit.link, "https://haveibeenpwned.com/Breach/Canva");
    assert_eq!((leak.credit.source.as_str(), leak.credit.licence.as_str()), ("Have I Been Pwned", "CC BY 4.0"));
    // One that is broken does not lose the others; most of them, and it is no such list.
    let entry = |count: usize| "{\"Name\": 7},".repeat(count);
    let list = |count: usize| LISTS[0].1.replacen('[', &format!("[{}", entry(count)), 1);
    for (count, there) in [(1, true), (1000, false)] {
        let (list, folder) = (list(count), temp("breaches-broken"));
        let web = Web::with(&[("haveibeenpwned.com", list.as_str())]);
        let found = breaches::fetch(&web, &folder, NOW, &site("canva.com"));
        assert_eq!(found.is_ok_and(|found| found.is_some()), there, "{count}");
        let _ = std::fs::remove_dir_all(&folder);
    }
    // Left out where the list says it is of spam, of a thief's own collection, or taken back.
    for mark in ["IsSpamList", "IsMalware", "IsStealerLog", "IsRetired", "IsFabricated"] {
        let mut list: serde_json::Value = serde_json::from_str(LISTS[0].1).unwrap();
        let canva = list.as_array_mut().unwrap().iter_mut().find(|one| one["Name"] == "Canva").unwrap();
        assert_eq!(canva[mark], false, "{mark}");
        canva[mark] = true.into();
        let (list, folder) = (list.to_string(), temp("breaches-mark"));
        let web = Web::with(&[("haveibeenpwned.com", list.as_str())]);
        assert_eq!(breaches::fetch(&web, &folder, NOW, &site("canva.com")).unwrap(), None, "{mark}");
        let _ = std::fs::remove_dir_all(&folder);
    }
    // Not verified (126.com), made up (justdate.com), or of another site.
    for other in ["126.com", "justdate.com", "notcanva.com", "canva.com.example.org"] {
        assert_eq!(breaches::fetch(&web, &dir, NOW, &site(other)).unwrap(), None, "{other}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The whole list is asked for once a day, so that nobody learns which app is looked at;
/// when it cannot be had, yesterday's goes on being used and the place is left alone.
#[test]
fn a_whole_list_is_asked_for_once_a_day_and_an_old_one_is_better_than_none() {
    let dir = temp("lists");
    let mut web = Web::with(&LISTS);
    for host in ["canva.com", "adobe.com", "example.org"] {
        let _ = breaches::fetch(&web, &dir, NOW, &site(host)).unwrap();
    }
    assert_eq!(web.asked("haveibeenpwned"), 1);
    assert!(web.asked.lock().unwrap().iter().all(|url| !url.contains("canva")), "it is not told which");
    web.down.push("haveibeenpwned".into());
    let ask = |web: &Web, now: u64| breaches::fetch(web, &dir, now, &site("canva.com")).unwrap().is_some();
    assert!(ask(&web, NOW + 25 * HOUR) && ask(&web, NOW + 25 * HOUR + 60));
    assert_eq!(web.asked("haveibeenpwned"), 2, "asked again once, then left alone for an hour");
    assert!(ask(&web, NOW + 27 * HOUR));
    assert_eq!(web.asked("haveibeenpwned"), 3);
    // A clock set back does not make a list one of the future, never asked for again.
    let _ = ask(&web, NOW - 90 * 24 * HOUR);
    assert_eq!(web.asked("haveibeenpwned"), 4);
    // An answer that is no list does not take the place of one.
    let sorry = Web::with(&[("haveibeenpwned.com", "<html>Try later</html>")]);
    assert!(ask(&sorry, NOW + 50 * HOUR));
    let nothing = temp("no-lists");
    assert!(breaches::fetch(&sorry, &nothing, NOW, &site("canva.com")).is_err(), "none kept, and none came");
    let _ = (std::fs::remove_dir_all(&dir), std::fs::remove_dir_all(&nothing));
}

#[test]
fn a_services_terms_are_told_with_their_grade_and_its_date() {
    let web = Web::with(&LISTS);
    let terms = terms::fetch(&web, &site("open.spotify.com")).unwrap().unwrap();
    assert_eq!((terms.name.as_str(), terms.grade, terms.date.as_str()), ("Spotify", 'E', "2026-06-17"));
    assert_eq!((terms.good, terms.bad), (3, 6));
    assert_eq!(terms.site, "spotify.com", "whose terms they are, not the part of it that was asked about");
    assert_eq!(terms.worst.len(), 3);
    assert_eq!(terms.worst[1], "You waive your moral rights", "what weighs most against it, first");
    assert_eq!(terms.credit.link, "https://tosdr.org/en/service/225");
    assert_eq!(terms.credit.licence, "CC BY-SA 3.0");
    // A service that only has the word in its name, and one with no grade, are not it.
    let web = Web::with(&[("search/v5", fixture!("tosdr_search_spotify.json"))]);
    assert_eq!(terms::fetch(&web, &site("notspotify.com")).unwrap(), None);
    assert_eq!(terms::fetch(&web, &site("statsforspotify.com")).unwrap(), None);
    // Out of reach is not the same as having none.
    let web = Web { down: vec!["tosdr".into()], ..Web::default() };
    assert!(terms::fetch(&web, &site("spotify.com")).is_err());
}

#[test]
fn a_second_step_and_leaving_are_told_only_of_a_listed_service() {
    let (web, dir) = (Web::with(&LISTS), temp("accounts"));
    let two_step = |host: &str| two_step::fetch(&web, &dir, NOW, &site(host)).unwrap();
    assert_eq!(two_step("discord.com").unwrap().methods, ["sms", "totp", "u2f"]);
    assert!(two_step("discord.com").unwrap().how.starts_with("https://support.discord.com/"));
    assert_eq!(two_step("open.spotify.com").unwrap().methods, Vec::<String>::new(), "listed as having none");
    assert_eq!(two_step("example.org"), None, "not listed is not known");
    let leaving = |host: &str| leaving::fetch(&web, &dir, NOW, &site(host)).unwrap();
    let steam = leaving("store.steampowered.com").unwrap();
    assert_eq!((steam.site.as_str(), steam.difficulty), ("steampowered.com", Difficulty::Hard));
    assert_eq!(steam.link, "https://help.steampowered.com/en/wizard/HelpDeleteAccount");
    let folder = temp("accounts-broken");
    let list = LISTS[2].1.replacen('{', "{\"broken.example\": 7,", 1);
    let broken = Web::with(&[("api.2fa.directory", list.as_str())]);
    assert!(two_step::fetch(&broken, &folder, NOW, &site("discord.com")).unwrap().is_some(), "one is broken");
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(leaving("example.org"), None, "a kind not known here is left out, and loses nothing else");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_flaw_attackers_use_is_told_of_the_version_and_of_the_app() {
    let (web, dir) = (Web::with(&LISTS), temp("attacked"));
    let mut winrar = Known { developer: "RARLAB".into(), ..known("winget:RARLab.WinRAR", "WinRAR", "") };
    let ask = |known: &Known, cves: &[&str]| {
        let cves: Vec<String> = cves.iter().map(|id| id.to_string()).collect();
        attacked::fetch(&web, &dir, NOW, known, &cves).unwrap()
    };
    let here = ask(&winrar, &["CVE-2025-8088", "CVE-2020-0001"]).unwrap();
    assert_eq!(here.here.iter().map(|flaw| flaw.id.as_str()).collect::<Vec<_>>(), ["CVE-2025-8088"]);
    assert!(here.here[0].ransom && here.before.is_none());
    assert_eq!(here.here[0].since, "2025-08-12");
    // Which version has it is not known: only that the app is attacked, by the newest.
    let before = ask(&winrar, &[]).unwrap();
    assert!(before.here.is_empty());
    assert_eq!(before.before.unwrap().id, "CVE-2025-6218");
    // By name and maker together, however the maker is known.
    winrar.developer = "win.rar GmbH".into();
    assert_eq!(ask(&winrar, &[]), None);
    winrar.website = Some("https://www.rarlab.com/".into());
    assert!(ask(&winrar, &[]).is_some());
    let other = Known { developer: "RARLAB".into(), ..known("github:a/b", "WinRAR Helper", "") };
    assert_eq!(ask(&other, &[]), None);
    // Firefox's newest there is over two years old; Adobe's newest is of a flaw of 2009.
    let firefox = Known { developer: "Mozilla".into(), ..known("flathub:org.mozilla.firefox", "Firefox", "") };
    assert_eq!(ask(&firefox, &[]), None);
    let reader = Known { developer: "Adobe Inc.".into(), ..known("winget:Adobe.Acrobat", "Reader", "") };
    assert_eq!(ask(&reader, &[]).unwrap().before.unwrap().id, "CVE-2026-34621");
    // A page at Google's is not by Google, nor one at Adobe's portfolios by Adobe.
    let theirs = known("web:x", "WinRAR", "https://sites.google.com/view/winrar");
    let list = fixture!("cisa_kev.json").replace("RARLAB", "Google").replace("Rarlab", "Google");
    let web = Web::with(&[("cisa.gov/sites", list.as_str())]);
    let folder = temp("attacked-google");
    assert_eq!(attacked::fetch(&web, &folder, NOW, &theirs, &[]).unwrap(), None);
    // One entry with a day still to come does not hide the others, nor does a broken one.
    let list = fixture!("cisa_kev.json").replacen(
        "\"vulnerabilities\": [",
        "\"vulnerabilities\": [{\"cveID\": 7}, {\"cveID\": \"CVE-2026-1\", \"dateAdded\": \"2031-01-01\"},",
        1,
    );
    assert!(list.contains("2031"));
    let web = Web::with(&[("cisa.gov/sites", list.as_str())]);
    let folder = temp("attacked-later");
    assert!(attacked::fetch(&web, &folder, NOW, &winrar, &[]).unwrap().is_some());
    for dir in [&dir, &temp("attacked-google"), &temp("attacked-later")] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

const AURORA: &str = "8de3fee45516ceff15564606adc63e1032c9460c49521aa0c2fee9065d0424a1";

#[test]
fn a_file_built_again_is_told_by_its_checksum_alone() {
    let log = fixture!("rbtlog_aurora.json");
    let web = Web::with(&[("raw/branch/izzy/log/logs/com.aurora.store.json", log)]);
    let apk = |sha256: &str, package: &str| Apk {
        url: "https://example.org/a.apk".into(),
        size: 1,
        sha256: Some(sha256.into()),
        package: Some(package.into()),
    };
    let same = rebuilt::fetch(&web, &apk(AURORA, "com.aurora.store")).unwrap().unwrap();
    assert!(same.same);
    assert_eq!((same.version.as_str(), same.date.as_str()), ("4.8.5", "2026-11-28"));
    assert_eq!(same.credit.matched, Matched::File);
    assert_eq!(rebuilt::fetch(&web, &apk(&"0".repeat(64), "com.aurora.store")).unwrap(), None, "another file");
    assert_eq!(rebuilt::fetch(&web, &apk(AURORA, "org.example.app")).unwrap(), None, "never built");
    let asked = web.asked.lock().unwrap().len();
    assert_eq!(rebuilt::fetch(&web, &apk(AURORA, "../../secrets")).unwrap(), None);
    assert_eq!(web.asked.lock().unwrap().len(), asked, "no name of an app, so not asked");
    // Built, and it came out different; and a build that failed, which says nothing.
    let different = log.replace("\"reproducible\": true", "\"reproducible\": false");
    let web = Web::with(&[("com.aurora.store.json", different.as_str())]);
    assert!(!rebuilt::fetch(&web, &apk(AURORA, "com.aurora.store")).unwrap().unwrap().same);
    let failed = log.replace("\"reproducible\": true", "\"reproducible\": null");
    let web = Web::with(&[("com.aurora.store.json", failed.as_str())]);
    assert_eq!(rebuilt::fetch(&web, &apk(AURORA, "com.aurora.store")).unwrap(), None);
    // Built twice, the first time the same and later not: it was the same.
    let mut twice: serde_json::Value = serde_json::from_str(log).unwrap();
    for builds in twice["tags"].as_object_mut().unwrap().values_mut() {
        let builds = builds.as_array_mut().unwrap();
        let mut later = builds.clone();
        for build in &mut later {
            build["reproducible"] = false.into();
            build["timestamp"] = (build["timestamp"].as_i64().unwrap() + 86_400).into();
        }
        builds.extend(later);
    }
    let twice = twice.to_string();
    let web = Web::with(&[("com.aurora.store.json", twice.as_str())]);
    assert!(rebuilt::fetch(&web, &apk(AURORA, "com.aurora.store")).unwrap().unwrap().same);
    let web = Web { down: vec!["com.aurora.store".into()], ..Web::default() };
    assert!(rebuilt::fetch(&web, &apk(AURORA, "com.aurora.store")).is_err(), "out of reach is not never built");
}

/// What was found of one file is not said of the next, and what a source calls the file's
/// checksum and the app's name is what it is asked by.
#[test]
fn a_file_built_again_is_asked_about_by_what_its_source_says() {
    let web = Web::with(&[("raw/branch/izzy/log/logs/com.aurora.store.json", fixture!("rbtlog_aurora.json"))]);
    let dir = temp("rebuilt-gather");
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = AppSummary::new(AppId::parse("repo:izzy/com.aurora.store").unwrap(), "Aurora Store");
    let offer = |sha256: &str| {
        let asset = crate::model::Asset {
            name: "a.apk".into(),
            url: "https://apt.izzysoft.de/a.apk".into(),
            size: 1,
            digest: Some(format!("sha256:{}", sha256.to_uppercase().replace("SHA", "sha"))),
            info: None,
            adds_source: None,
            classic: false,
        };
        let apk = Apk::of(&app, &asset, &crate::asset::classify("a.apk").unwrap());
        assert_eq!(apk.as_ref().and_then(|apk| apk.package.as_deref()), Some("com.aurora.store"));
        Known { apk, ..Known::of(&app) }
    };
    let (this, next) = (offer(AURORA), offer(&"0".repeat(64)));
    assert!(gather_at(&web, &dir, &this, &ask, NOW, &|_| {}).rebuilt.is_some_and(|rebuilt| rebuilt.same));
    assert!(kept(&dir, &this).unwrap().rebuilt.is_some());
    assert!(kept(&dir, &next).unwrap().rebuilt.is_none(), "another file at the same address");
    assert!(gather_at(&web, &dir, &next, &ask, NOW + 60, &|_| {}).rebuilt.is_none());
    // Offered again: it is asked again, and does not pass for never built.
    assert!(gather_at(&web, &dir, &this, &ask, NOW + 120, &|_| {}).rebuilt.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recommended_app_is_known_by_its_id_or_by_name_and_website() {
    let page = |known: &Known| recommended::of(known).map(|it| it.credit.link);
    let passwords = Some("https://www.privacyguides.org/en/passwords/".to_string());
    let listed = Known::of(&AppSummary::new(AppId::parse("flathub:org.keepassxc.KeePassXC").unwrap(), "KeePassXC"));
    assert_eq!(page(&listed), passwords);
    assert_eq!(page(&known("winget:x", "Bitwarden", "https://bitwarden.com/")), passwords);
    assert_eq!(page(&known("winget:x", "Bitwarden Helper", "https://bitwarden.com/")), None);
    assert_eq!(page(&known("winget:x", "Bitwarden", "https://bitwarden.example.org/")), None);
    // Aegis from F-Droid is the Aegis Privacy Guides links to at Google Play.
    let aegis = Known { fdroid: Some("com.beemdevelopment.aegis".into()), ..known("fdroid:x", "Aegis", "") };
    assert!(page(&aegis).is_some_and(|page| page.ends_with("/multi-factor-authentication/")));
    // A repository may say what it likes of what it holds: nothing vouches for this one.
    let posing = Known {
        repository: Some("https://github.com/beemdevelopment/Aegis".into()),
        apk: Some(Apk { package: Some("com.beemdevelopment.aegis".into()), ..Apk::default() }),
        ..known("repo:somebody/com.beemdevelopment.aegis", "Aegis", "https://getaegis.app/")
    };
    assert_eq!(page(&posing), None);
    // A project of several apps, two of them listed: the others are not recommended for it.
    let ente = |app: &str, name: &str| {
        let repository = Some("https://github.com/ente/ente".to_string());
        page(&Known { repository, ..known(app, name, "") })
    };
    for app in ["github:ente/ente#auth", "winget:x"] {
        assert!(ente(app, "Ente Auth").is_some_and(|page| page.ends_with("/multi-factor-authentication/")), "{app}");
        assert!(ente(app, "Ente Photos").is_some_and(|page| page.ends_with("/photo-management/")), "{app}");
        assert_eq!(ente(app, "Ente Locker"), None, "{app}");
    }
    // Nor does anything for a project of the same name with their website, or an app in
    // a store the person added.
    for app in
        ["github:stranger/KeePassXC", "gitlab:stranger/KeePassXC", "flatpak:theirs/org.keepassxc.KeePassXC", "snap:x"]
    {
        let posing = Known {
            repository: Some("https://github.com/keepassxreboot/keepassxc".into()),
            flathub: Some("org.keepassxc.KeePassXC".into()),
            ..known(app, "KeePassXC", "https://keepassxc.org/")
        };
        assert_eq!(page(&posing), None, "{app}");
        assert_eq!(page(&Known { app: "winget:x".into(), ..posing }), passwords);
    }
    assert!(page(&Known { app: "github:beemdevelopment/aegis".into(), ..posing }).is_some());
}

/// A server that was out of reach is asked again. Till then nothing is said of the file:
/// not that it has no trackers, nor that it has those of the file before it.
#[test]
fn trackers_are_not_taken_for_gone_when_the_server_does_not_answer() {
    let dir = temp("trackers-later");
    let file = dir.join("some.apk");
    std::fs::create_dir_all(&dir).unwrap();
    crate::apk::tests::apk_naming(&file, "com.adjust.sdk.AdjustReferrerReceiver");
    let mut web = Web { file: std::fs::read(&file).unwrap(), ..Web::default() };
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = |url: &str| Known {
        apk: Some(Apk { url: url.into(), size: web.file.len() as u64, ..Apk::default() }),
        ..known("github:a/b", "B", "")
    };
    let (first, next) = (app("https://one.example/a.apk"), app("https://two.example/b.apk"));
    let names = |meta: &Meta| meta.trackers.as_ref().map(|all| all.found[0].name.clone());
    assert_eq!(names(&gather_at(&web, &dir, &first, &ask, NOW, &|_| {})).as_deref(), Some("Adjust"));
    web.down = vec!["two.example".into()];
    assert!(kept(&dir, &first).unwrap().trackers.is_some());
    assert!(kept(&dir, &next).unwrap().trackers.is_none(), "another file's");
    assert_eq!(names(&gather_at(&web, &dir, &next, &ask, NOW + 60, &|_| {})), None);
    web.down.clear();
    // Back at the first: it is there again at once, not a month later for being forgotten.
    let back = gather_at(&web, &dir, &first, &ask, NOW + 2 * HOUR, &|_| {});
    assert_eq!(names(&back).as_deref(), Some("Adjust"));
    let asked = web.asked("two.example");
    assert!(names(&gather_at(&web, &dir, &next, &ask, NOW + 2 * HOUR + 60, &|_| {})).is_some());
    assert!(web.asked("two.example") > asked, "asked again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Some put a new file in the place of the last, at the same address: it is told by its
/// checksum, or by its length where it has none.
#[test]
fn a_new_file_at_the_same_address_is_asked_about_anew() {
    let dir = temp("trackers-replaced");
    std::fs::create_dir_all(&dir).unwrap();
    let made = |service: &str| {
        let file = dir.join("some.apk");
        crate::apk::tests::apk_naming(&file, service);
        std::fs::read(&file).unwrap()
    };
    let url = "https://replaced.example/latest.apk";
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = |size: usize, sha256: Option<char>| Known {
        apk: Some(Apk {
            url: url.into(),
            size: size as u64,
            sha256: sha256.map(|one| one.to_string().repeat(64)),
            ..Apk::default()
        }),
        ..known("github:a/replaced", "B", "")
    };
    let names = |meta: &Meta| meta.trackers.as_ref().map(|all| all.found[0].name.clone());
    // Just as long as each other: only the checksum tells them apart.
    let (mut first, mut second) = (made("com.adjust.sdk.Service"), made("com.appsflyer.Service"));
    let length = first.len().max(second.len());
    first.resize(length, 0);
    second.resize(length, 0);
    let mut now = NOW;
    let mut gather = |file: &[u8], sha256: Option<char>| {
        now += 60;
        let web = Web { file: file.to_vec(), ..Web::default() };
        names(&gather_at(&web, &dir, &app(file.len(), sha256), &ask, now, &|_| {}))
    };
    assert_eq!(gather(&first, Some('a')).as_deref(), Some("Adjust"));
    assert_eq!(gather(&second, Some('b')).as_deref(), Some("AppsFlyer"));
    assert_eq!(gather(&first, None).as_deref(), Some("Adjust"));
    second.push(0);
    assert_eq!(gather(&second, None).as_deref(), Some("AppsFlyer"));

    // Its manifest asked for alone (is it for a TV?) keeps nothing of its parts, and does
    // not pass for having found none.
    let web = Web { file: first.clone(), ..Web::default() };
    let (url, size) = ("https://replaced.example/tv.apk", first.len() as u64);
    assert!(crate::apk::manifest_at(&web, url, size).is_some());
    let alone = web.asked(url);
    assert!(crate::apk::contents_at(&web, url, size, None).unwrap().is_some());
    assert!(web.asked(url) > alone, "read again, for its parts");
    let asked = web.asked(url);
    assert!(crate::apk::contents_at(&web, url, size, None).unwrap().is_some());
    assert!(crate::apk::manifest_at(&web, url, size).is_some());
    assert_eq!(web.asked(url), asked, "asked once");
    // Out of reach the second time: what the first read stands.
    let mut web = Web { file: first.clone(), ..Web::default() };
    let url = "https://replaced.example/tv-later.apk";
    assert!(crate::apk::manifest_at(&web, url, size).is_some());
    web.down = vec!["replaced.example".into()];
    assert!(crate::apk::contents_at(&web, url, size, None).is_err());
    assert!(crate::apk::manifest_at(&web, url, size).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// That attackers use a flaw is said of the version it was found in, not of the next one
/// while CISA cannot be reached.
#[test]
fn a_flaw_in_the_last_version_is_not_said_of_the_next() {
    let (mut web, dir) = (Web::with(&LISTS), temp("attacked-next"));
    web.pages.push((
        "api.osv.dev/v1/query".into(),
        r#"{"vulns": [{"id": "GHSA-x", "aliases": ["CVE-2025-8088"], "summary": "Bad"}]}"#.into(),
    ));
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = |version: &str| Known {
        version: version.into(),
        ecosystems: vec![("crates.io".into(), "rar".into(), version.into())],
        ..known("github:a/rar", "Rar", "")
    };
    let first = gather_at(&web, &dir, &app("1.0"), &ask, NOW, &|_| {});
    assert_eq!(first.attacked.map(|attacked| attacked.here.len()), Some(1), "{:?}", first.security);
    web.pages.pop();
    web.pages.push(("api.osv.dev/v1/query".into(), "{}".into()));
    web.down = vec!["cisa.gov".into()];
    let _ = std::fs::remove_dir_all(dir.join("lists"));
    let next = gather_at(&web, &dir, &app("2.0"), &ask, NOW + 60, &|_| {});
    assert!(next.security.is_some_and(|security| security.advisories.is_empty()));
    assert_eq!(next.attacked, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A place the person switched off is not asked, and that goes for the one asked last, by
/// itself, too.
#[test]
fn places_that_know_of_an_apps_safety_are_not_asked_where_they_are_left_out() {
    let (mut web, dir) = (Web::with(&LISTS), temp("safety-left-out"));
    web.pages.push((
        "api.osv.dev/v1/query".into(),
        r#"{"vulns": [{"id": "GHSA-x", "aliases": ["CVE-2025-8088"], "summary": "Bad"}]}"#.into(),
    ));
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = Known {
        version: "1.0".into(),
        ecosystems: vec![("crates.io".into(), "rar".into(), "1.0".into())],
        ..known("web:open.spotify.com", "Spotify", "")
    };
    let all = gather_at(&web, &dir, &app, &ask, NOW, &|_| {});
    assert!(all.attacked.is_some() && all.terms.is_some() && all.two_step.is_some() && all.leaving.is_some());

    use Section::*;
    let off = Ask { leave_out: vec![Attacked, Terms, TwoStep, Leaving, Breaches, Rebuilt, Trackers], ..ask };
    let _ = std::fs::remove_dir_all(dir.join("lists"));
    web.asked.lock().unwrap().clear();
    let some = gather_at(&web, &dir, &app, &off, NOW + 30 * DAY, &|_| {});
    assert!(some.security.is_some_and(|security| !security.advisories.is_empty()), "the others are asked");
    assert!(some.attacked.is_none() && some.terms.is_none() && some.two_step.is_none() && some.leaving.is_none());
    for place in ["cisa.gov", "tosdr.org", "2fa.directory", "jdm-contrib", "haveibeenpwned"] {
        assert_eq!(web.asked(place), 0, "{place}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nor while the places that know the flaws themselves cannot be reached, nor on a page
/// opened before anything was asked. And once they answer, it is asked at once.
#[test]
fn a_flaw_is_not_said_of_the_next_version_while_nobody_can_be_asked() {
    let (mut web, dir) = (Web::with(&LISTS), temp("attacked-offline"));
    web.pages.push((
        "api.osv.dev/v1/query".into(),
        r#"{"vulns": [{"id": "GHSA-x", "aliases": ["CVE-2025-8088"], "summary": "Bad"}]}"#.into(),
    ));
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let app = |version: &str| Known {
        version: version.into(),
        ecosystems: vec![("crates.io".into(), "rar".into(), version.into())],
        ..known("github:a/rar-2", "Rar", "")
    };
    let here = |meta: &Meta| meta.attacked.as_ref().map(|attacked| attacked.here.len());
    assert_eq!(here(&gather_at(&web, &dir, &app("1.0"), &ask, NOW, &|_| {})), Some(1));
    assert_eq!(here(&kept(&dir, &app("1.0")).unwrap()), Some(1));
    assert_eq!(here(&kept(&dir, &app("2.0")).unwrap()), None);
    web.down = vec!["osv.dev".into()];
    let next = gather_at(&web, &dir, &app("2.0"), &ask, NOW + 60, &|_| {});
    assert_eq!(here(&next), None, "{:?}", next.security);
    web.down.clear();
    assert_eq!(here(&gather_at(&web, &dir, &app("2.0"), &ask, NOW + 2 * HOUR, &|_| {})), Some(1));
    // Weeks on it turns out not to have the flaw: at no moment is that still said.
    web.pages.pop();
    web.pages.push(("api.osv.dev/v1/query".into(), "{}".into()));
    let gone = Mutex::new(0);
    let told = |meta: &Meta| {
        if meta.security.as_ref().is_some_and(|security| security.advisories.is_empty()) {
            *gone.lock().unwrap() += 1;
            assert_eq!(here(meta), None);
        }
    };
    assert_eq!(here(&gather_at(&web, &dir, &app("2.0"), &ask, NOW + 60 * DAY, &told)), None);
    assert!(*gone.lock().unwrap() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A place that cannot be reached loses nothing and is asked again.
#[test]
fn leaks_that_could_not_be_asked_about_are_asked_about_again() {
    let (mut web, dir) = (Web::with(&LISTS), temp("breaches-later"));
    web.down = vec!["haveibeenpwned".into()];
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let canva = known("web:www.canva.com", "Canva", "");
    assert!(gather_at(&web, &dir, &canva, &ask, NOW, &|_| {}).breaches.is_none());
    web.down.clear();
    assert!(gather_at(&web, &dir, &canva, &ask, NOW + 2 * HOUR, &|_| {}).breaches.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn everything_is_gathered_kept_and_taken_away_again() {
    let (web, dir) = (Web::with(&LISTS), temp("gather-safety"));
    let ask = Ask { language: "en".into(), choices: dir.join("choices.json"), ..Ask::default() };
    let spotify = known("web:open.spotify.com", "Spotify", "");
    let found = gather_at(&web, &dir, &spotify, &ask, NOW, &|_| {});
    assert_eq!(found.terms.as_ref().map(|terms| terms.grade), Some('E'));
    assert!(found.two_step.is_some() && found.leaving.is_some() && found.breaches.is_none());
    assert_eq!(kept(&dir, &spotify).unwrap(), found, "the next page opened shows it at once");
    let asked = web.asked.lock().unwrap().len();
    gather_at(&web, &dir, &spotify, &ask, NOW + 60, &|_| {});
    let again: Vec<String> = web.asked.lock().unwrap()[asked..].to_vec();
    assert!(again.iter().all(|url| url.contains("wikidata")), "{again:?}");
    // The same app, found to be no website after all.
    let moved = known("web:open.spotify.com", "Spotify", "");
    let moved = Known { app: moved.app.replace("web:", "github:"), ..moved };
    std::fs::rename(record_file(&dir, &spotify.app), record_file(&dir, &moved.app)).unwrap();
    let after = gather_at(&web, &dir, &moved, &ask, NOW + 120, &|_| {});
    assert!(after.terms.is_none() && after.two_step.is_none() && after.leaving.is_none());

    // What was seen in the app's own file is there with nothing ever gathered.
    let trackers = crate::trackers::Trackers {
        found: Vec::new(),
        whole: true,
        looked_for: 428,
        credit: Credit::new("Exodus Privacy", "", ODBL, Matched::File),
    };
    let url = "https://example.org/1.apk".to_string();
    let looked = crate::looked::Looked { file: "1.apk".into(), url, trackers: Some(trackers), ..Default::default() };
    crate::looked::keep(&dir, "github:c/d", &looked);
    let own = known("github:c/d", "D", "");
    assert_eq!(kept(&folder(&dir), &own).unwrap().looked.as_ref(), Some(&looked));
    // That the last file had no trackers is not said of the next one.
    let offered = |url: &str| Known { apk: Some(Apk { url: url.into(), ..Apk::default() }), ..own.clone() };
    let of = |url: &str| kept(&folder(&dir), &offered(url)).unwrap().looked.unwrap();
    assert!(of(&looked.url).trackers.is_some());
    assert!(of("https://example.org/2.apk").trackers.is_none());
    // Where the source gives its checksum that alone tells, wherever the file is; else its
    // length too.
    let looked = crate::looked::Looked { sha256: "ab".repeat(32), size: 5, ..looked };
    crate::looked::keep(&dir, "github:c/d", &looked);
    for (url, size, sha256, same) in [
        ("https://mirror.example/1.apk", 5, Some("AB".repeat(32)), true),
        (looked.url.as_str(), 5, Some("cd".repeat(32)), false),
        (looked.url.as_str(), 5, None, true),
        (looked.url.as_str(), 6, None, false),
        (looked.url.as_str(), 0, None, true),
    ] {
        let apk = Some(Apk { url: url.into(), size, sha256, ..Apk::default() });
        let kept = kept(&folder(&dir), &Known { apk: apk.clone(), ..own.clone() }).unwrap();
        assert_eq!(kept.looked.unwrap().trackers.is_some(), same, "{apk:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
