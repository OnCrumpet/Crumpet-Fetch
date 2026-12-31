use super::*;
use crate::error::Result;
use crate::http::{CachedHttp, Http};
use std::path::PathBuf;
use std::time::Duration;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crumpet-withdrawn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Answers every address with the same text.
struct Says(&'static str);
impl Http for Says {
    fn get(&self, _: &str) -> Result<String> {
        Ok(self.0.to_string())
    }
    fn get_only(&self, url: &str, _: &dyn Fn(&str) -> bool) -> Result<(String, String)> {
        Ok((self.0.to_string(), url.to_string()))
    }
    fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        std::fs::write(dest, self.0)?;
        Ok(String::new())
    }
}

/// The file an answer is kept in, kept there the way the app does it.
fn keep(cache: &Path, address: &str, text: &'static str) -> PathBuf {
    let http = CachedHttp::new(Says(text), cache.join("http"), Duration::from_secs(3600));
    http.get(address).unwrap();
    let file = cache.join("http").join(format!("{}.json", crate::http::hex(&name_of(address))));
    assert!(file.exists(), "{address}");
    file
}

const PLAY_PAGE: &str = r#"<!doctype html><html lang="en"><head><title>Tern - Apps on Google Play</title>
<a href="/store/apps/details?id=org.example.gull"></a>
<script type="application/ld+json" nonce="x">{"@type":"SoftwareApplication","name":"Tern","url":"https://play.google.com/store/apps/details/Tern?id\u003dorg.example.tern\u0026hl\u003den"}</script></head></html>"#;

#[test]
fn answers_of_google_play_and_game_pass_go_and_no_others() {
    let cache = folder("answers");
    let app = "https://play.google.com/store/apps/details?id=org.example.tern&hl=en&gl=";
    let ids = r#"[{"siglId":"a","title":"All games"},{"id":"9AAAAAAAAAA1"}]"#;
    let games = r#"{"BigIds":["9AAAAAAAAAA1"],"HasMorePages":false,"Products":[]}"#;
    let turned = r#"{"Products":[{"LocalizedProperties":[{}]}],"HasMorePages":false}"#;
    let microsoft = "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds=9AAAAAAAAAA1&market=CA";
    let play_list = "https://play.google.com/store/apps/category/GAME_WORD?hl=en&gl=NZ";
    // Its four lists, as 0.12 to 0.14 asked for them.
    let pass_list = |number: &str| {
        let address = format!("https://catalog.gamepass.com/sigls/v2?id={number}&language=en-us&market=DE");
        keep(&cache, &address, ids)
    };
    let going = [
        keep(&cache, &format!("{app}US"), PLAY_PAGE),
        keep(&cache, &format!("{app}CA"), PLAY_PAGE),
        keep(&cache, play_list, "<html></html>"),
        pass_list("609d944c-d395-4c0a-9ea4-e9f39b52c1ad"),
        pass_list("163cdff5-442e-4957-97f5-1050a3546511"),
        pass_list("29a81209-df6f-41fd-a528-2ae6b91f719c"),
        pass_list("f13cf6b4-57e6-4459-89df-6aec18cf0538"),
        keep(&cache, microsoft, games),
        keep(&cache, &format!("{microsoft}&x"), turned),
    ];
    // One cut short while it was written.
    let part = cache.join("http").join(format!("{}.part", crate::http::hex(&name_of(play_list))));
    std::fs::write(&part, "<ht").unwrap();

    let mut staying = vec![
        // The very same page from anywhere else, as a maker's that links to Google Play is.
        keep(&cache, "https://tern.example/", PLAY_PAGE),
        keep(&cache, "https://api.github.com/repos/example/tern", r#"{"homepage":"https://play.google.com/"}"#),
        keep(&cache, "https://storeedgefd.dsx.mp.microsoft.com/v9.0/products/9A", r#"{"Payload":{"Products":[]}}"#),
        keep(&cache, "https://tern.example/ids", ids),
    ];
    let others = ["library.json", "0123456789abcdef0123456789abcdef", "zz23456789abcdef0123456789abcdef.json"];
    staying.extend(others.map(|name| cache.join("http").join(name)));
    for file in &staying[4..] {
        std::fs::write(file, games).unwrap();
    }
    // A folder named as an answer is.
    let inside = cache.join("http").join("fedcba9876543210fedcba9876543210.json");
    std::fs::create_dir(&inside).unwrap();

    forget(&cache);
    for file in going.iter().chain([&part]) {
        assert!(!file.exists(), "{}", file.display());
    }
    for file in staying.iter().chain([&inside]) {
        assert!(file.exists(), "{}", file.display());
    }
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn screenshots_from_google_play_go_and_no_others() {
    let cache = folder("screenshots");
    let dir = cache.join("screenshots");
    let kept = |url: &str| {
        // (Fetched as the app does, from a server that sends a picture.)
        struct Picture;
        impl Http for Picture {
            fn get(&self, url: &str) -> Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, to: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                if url.contains("missing") {
                    return self.get(url);
                }
                std::fs::write(to, [0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0])?;
                Ok(String::new())
            }
        }
        crate::screenshots::fetch(&Picture, &dir, url).unwrap()
    };
    let play = kept("https://play-lh.googleusercontent.com/abc=w1052-h592").unwrap();
    assert!(play.exists() && play.with_extension("from").exists());
    assert_eq!(kept("https://play-lh.googleusercontent.com/missing=w1052-h592"), None);
    assert_eq!(kept("https://example.org/missing.png"), None);
    let steam = kept("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1/ss_1.jpg").unwrap();
    let named_alike = kept("https://play-lh.googleusercontent.com.example.org/abc").unwrap();
    // Not a screenshot, whatever it says.
    let other = dir.join("app-play-x.from");
    std::fs::write(&other, format!("{PLAY_PICTURES}x\n")).unwrap();
    assert_eq!(files(&dir).filter(|name| name.ends_with(".none")).count(), 2);

    forget(&cache);
    assert!(!play.exists() && !play.with_extension("from").exists());
    for file in [&steam, &named_alike] {
        assert!(file.exists() && file.with_extension("from").exists(), "{}", file.display());
    }
    assert!(other.exists());
    assert_eq!(files(&dir).filter(|name| name.ends_with(".none")).count(), 1, "what another could not give stays");
    let _ = std::fs::remove_dir_all(&cache);
}

/// Nothing says where one from before there were notes is from.
#[test]
fn screenshots_from_before_there_were_notes_go() {
    let cache = folder("unnamed");
    let dir = cache.join("screenshots");
    std::fs::create_dir(&dir).unwrap();
    let (old, other) = (dir.join("0123456789abcdef01234567.jpg"), dir.join("app-play-x.jpg"));
    std::fs::write(&old, "x").unwrap();
    std::fs::write(&other, "x").unwrap();
    forget(&cache);
    assert!(!old.exists() && other.exists());
    let _ = std::fs::remove_dir_all(&cache);
}

/// Without its note, a picture that could not be deleted would never be known again.
#[test]
fn the_note_stays_as_long_as_its_picture_does() {
    let cache = folder("note");
    let dir = cache.join("screenshots");
    std::fs::create_dir(&dir).unwrap();
    let (note, picture) = (dir.join("shot-a.from"), dir.join("shot-a.png"));
    std::fs::write(&note, format!("{PLAY_PICTURES}x\n")).unwrap();
    // (A folder in its place: what is no file cannot be deleted as one, on any system.)
    std::fs::create_dir(&picture).unwrap();
    forget(&cache);
    assert!(note.exists() && picture.exists());
    std::fs::remove_dir(&picture).unwrap();
    std::fs::write(&picture, "x").unwrap();
    forget(&cache);
    assert!(!note.exists() && !picture.exists(), "it goes the next time");
    let _ = std::fs::remove_dir_all(&cache);
}

/// The person may have put a link there: it is no answer of ours, and what it leads to is theirs.
#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let (cache, outside) = (folder("links"), folder("outside"));
    let theirs = outside.join("mine");
    std::fs::write(&theirs, "<html>").unwrap();
    std::fs::create_dir(cache.join("http")).unwrap();
    std::fs::create_dir(cache.join("screenshots")).unwrap();
    let list = name_of("https://play.google.com/store/apps/category/TOOLS?hl=en&gl=US");
    let link = cache.join("http").join(format!("{}.json", crate::http::hex(&list)));
    std::os::unix::fs::symlink(&theirs, &link).unwrap();
    let picture = cache.join("screenshots").join("shot-a.png");
    std::fs::write(picture.with_extension("from"), format!("{PLAY_PICTURES}x\n")).unwrap();
    std::os::unix::fs::symlink(&theirs, &picture).unwrap();
    forget(&cache);
    assert!(link.symlink_metadata().is_ok());
    assert!(picture.symlink_metadata().is_err(), "the link goes");
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "<html>", "and what it led to stays");
    let _ = (std::fs::remove_dir_all(&cache), std::fs::remove_dir_all(&outside));
}

#[test]
fn a_cache_that_is_missing_or_unreadable_is_no_error() {
    let cache = folder("unreadable");
    forget(&cache);
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0, "nothing is made either");
    // Files where the folders should be.
    std::fs::write(cache.join("http"), "x").unwrap();
    std::fs::write(cache.join("screenshots"), "x").unwrap();
    forget(&cache);
    assert!(cache.join("http").exists() && cache.join("screenshots").exists());
    // What is no text, beside something to forget.
    std::fs::remove_file(cache.join("http")).unwrap();
    std::fs::create_dir(cache.join("http")).unwrap();
    let broken = cache.join("http").join("0123456789abcdef0123456789abcdef.json");
    std::fs::write(&broken, [b'<', 0xFF, 0xC3, 0x28, b'"']).unwrap();
    let play = keep(&cache, "https://play.google.com/store/apps/category/TOOLS?hl=en&gl=US", "x");
    forget(&cache);
    assert!(broken.exists() && !play.exists());
    let _ = std::fs::remove_dir_all(&cache);
}

/// An app has to do nothing for it: making its catalog is enough.
#[cfg(feature = "net")]
#[test]
fn making_the_catalog_forgets_them() {
    let cache = folder("catalog");
    let play = keep(&cache, "https://play.google.com/store/apps/category/TOOLS?hl=en&gl=US", "x");
    let staying = keep(&cache, "https://tern.example/", PLAY_PAGE);
    let names = cache.join("game-pass-names.json");
    std::fs::write(&names, "{}").unwrap();
    let dirs = crate::dirs::Dirs {
        cache: cache.clone(),
        config: cache.join("settings"),
        ..crate::dirs::Dirs::for_current_user()
    };
    let _catalog = crate::Catalog::live_for(crate::Platform::detect(), None, &dirs, "US");
    assert!(!names.exists());
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while play.exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!play.exists() && staying.exists());
    let _ = std::fs::remove_dir_all(&cache);
}
