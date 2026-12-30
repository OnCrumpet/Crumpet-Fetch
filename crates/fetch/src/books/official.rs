//! The publishers' own shops, apps and readers. MangaUpdates' descriptions, which anyone
//! can edit, link to where a series is read: a link is taken only where it leads to one of
//! these, so that nothing put up without its maker's leave is ever offered.

use super::Way;
use crate::meta::wikidata::language_code;

/// Its address (and anything under it), its name, and the language it is in where the link
/// itself does not say.
#[rustfmt::skip]
const PLACES: &[(&str, &str, &str)] = &[
    // (not shown: names of places)
    ("webtoons.com", "WEBTOON", ""),
    ("mangaplus.shueisha.co.jp", "MANGA Plus", ""), // (not shown)
    ("viz.com", "VIZ", "en"),
    ("tapas.io", "Tapas", "en"),
    ("manta.net", "Manta", "en"),
    ("tappytoon.com", "Tappytoon", ""),
    ("pocketcomics.com", "Pocket Comics", "en"), // (not shown)
    ("comikey.com", "Comikey", ""),
    ("azuki.co", "Azuki", "en"),
    ("kmanga.kodansha.com", "K MANGA", "en"),
    ("kodansha.us", "Kodansha", "en"),
    ("global.manga-up.com", "Manga UP!", "en"), // (not shown)
    ("mangaplaza.com", "MangaPlaza", "en"),
    ("global.bookwalker.jp", "BOOK WALKER", "en"), // (not shown)
    ("yenpress.com", "Yen Press", "en"), // (not shown)
    ("sevenseasentertainment.com", "Seven Seas", "en"), // (not shown)
    ("darkhorse.com", "Dark Horse", "en"), // (not shown)
    ("webnovel.com", "Webnovel", "en"),
    ("lezhinus.com", "Lezhin", "en"),
    ("lezhinfr.com", "Lezhin", "fr"),
    ("lezhinde.com", "Lezhin", "de"),
    ("lezhin.com", "Lezhin", "ko"),
    ("comic.naver.com", "Naver Webtoon", "ko"), // (not shown)
    ("series.naver.com", "Naver Series", "ko"), // (not shown)
    ("page.kakao.com", "KakaoPage", "ko"),
    ("th.kakaowebtoon.com", "Kakao Webtoon", "th"), // (not shown)
    ("webtoon.kakao.com", "Kakao Webtoon", "ko"), // (not shown)
    ("ridibooks.com", "RIDI", "ko"),
    ("mrblue.com", "Mr. Blue", "ko"),
    ("shonenjumpplus.com", "Shonen Jump+", "ja"), // (not shown)
    ("zebrack-comic.shueisha.co.jp", "Zebrack", "ja"),
    ("ynjn.jp", "Young Jump+", "ja"), // (not shown)
    ("manga.line.me", "LINE Manga", "ja"), // (not shown)
    ("piccoma.com", "Piccoma", "ja"),
    ("comic.pixiv.net", "pixiv Comic", "ja"), // (not shown)
    ("comic-walker.com", "Comic Walker", "ja"), // (not shown)
    ("tonarinoyj.jp", "Tonari no Young Jump", "ja"), // (not shown)
    ("sunday-webry.com", "Sunday Webry", "ja"), // (not shown)
    ("dongmanmanhua.cn", "Dongman Manhua", "zh-hans"), // (not shown)
    ("manga.bilibili.com", "Bilibili Comics", "zh-hans"), // (not shown)
    ("kuaikanmanhua.com", "Kuaikan", "zh-hans"),
    ("ac.qq.com", "Tencent Comics", "zh-hans"), // (not shown)
    ("carlsen.de", "Carlsen", "de"),
    ("egmont-manga.de", "Egmont Manga", "de"), // (not shown)
    ("tokyopop.de", "Tokyopop", "de"),
    ("altraverse.de", "altraverse", "de"),
    ("panini.it", "Panini", "it"),
    ("planetadelibros.com", "Planeta", "es"),
    ("normaeditorial.com", "Norma", "es"),
    ("pika.fr", "Pika", "fr"),
    ("glenat.com", "Glénat", "fr"),
    ("kana.fr", "Kana", "fr"),
    ("ki-oon.com", "Ki-oon", "fr"),
    ("waneko.pl", "Waneko", "pl"),
];

/// How MangaUpdates' editors write the languages (slips included), and their codes.
#[rustfmt::skip]
const LANGUAGES: &[(&str, &str)] = &[
    // (not shown: read, never written)
    ("English", "en"), ("French", "fr"), ("German", "de"), ("Spanish", "es"), ("Italian", "it"),
    ("Portuguese", "pt"), ("Portugese", "pt"), ("Brazilian Portuguese", "pt"), ("Polish", "pl"), // (not shown)
    ("Russian", "ru"), ("Turkish", "tr"), ("Japanese", "ja"), ("Korean", "ko"), ("Chinese", "zh-hans"),
    ("S.Chinese", "zh-hans"), ("S. Chinese", "zh-hans"), ("Simplified Chinese", "zh-hans"), // (not shown)
    ("T.Chinese", "zh-hant"), ("T. Chinese", "zh-hant"), ("Traditional Chinese", "zh-hant"), // (not shown)
    ("Indonesian", "id"), ("Thai", "th"), ("Vietnamese", "vi"), ("Arabic", "ar"),
];

/// Most links a series has are under thirty. A description with thousands is broken.
const MOST: usize = 60;

/// An address's host, where it is one a link may have: https, no port, no name before it.
pub(super) fn host(url: &str) -> Option<&str> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    plain.then_some(host)
}

fn place(url: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let host = host(url)?.to_ascii_lowercase();
    let under = |at: &str| host.strip_suffix(at).is_some_and(|before| before.is_empty() || before.ends_with('.'));
    PLACES.iter().find(|(at, _, _)| under(at))
}

/// The links `[English](https://…)` in a text, as (words, address).
fn links(text: &str) -> Vec<(&str, String)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let words = rest[..at].rsplit_once('[').map(|(_, words)| words.trim());
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let url = rest[..end].trim();
        // (Old links are written without the s; every place here answers with it.)
        let url = url.strip_prefix("http://").map_or_else(|| url.to_string(), |rest| format!("https://{rest}"));
        rest = &rest[end + 1..];
        let whole = !url.contains(|c: char| c.is_whitespace() || c.is_control() || "\"<>\\".contains(c));
        if let Some(words) = words.filter(|_| whole && url.len() < 500) {
            found.push((words, url));
        }
        if found.len() == MOST {
            break;
        }
    }
    found
}

/// The official places a description links to, those in the person's language first, then
/// in English, then the others as they stand.
pub fn ways(description: &str, language: &str) -> Vec<Way> {
    let mut ways: Vec<Way> = Vec::new();
    for (words, url) in links(description) {
        let Some((at, name, only)) = place(&url) else { continue };
        let said = LANGUAGES.iter().find(|(name, _)| name.eq_ignore_ascii_case(words)).map(|(_, code)| *code);
        // WEBTOON's language is a part of its addresses.
        let own = (*at == "webtoons.com").then(|| super::webtoon::language(&url)).flatten();
        let there = own.or(said.map(str::to_string)).unwrap_or_else(|| only.to_string());
        if ways.iter().all(|way| way.url != url && (way.name != *name || way.language != there)) {
            ways.push(Way { name: name.to_string(), url, language: there });
        }
    }
    ways.sort_by_key(|way| nearness(&way.language, language));
    ways
}

/// 0 for the person's own language, 1 for English or where nobody says, 2 for any other.
pub(super) fn nearness(there: &str, wanted: &str) -> u8 {
    let full = wanted.to_lowercase().replace('_', "-");
    // Chinese is written in two ways, and who reads one may not read the other.
    let wanted = match full.as_str() {
        "zh-tw" | "zh-hk" | "zh-mo" => "zh-hant".to_string(), // (not shown)
        written if written.starts_with("zh-hant") => "zh-hant".to_string(), // (not shown)
        written if written.starts_with("zh") => "zh-hans".to_string(), // (not shown)
        _ => language_code(wanted),
    };
    match there {
        there if there == wanted => 0,
        "en" | "" => 1,
        _ => 2,
    }
}
