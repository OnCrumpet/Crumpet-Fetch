//! Made-up radio stations and podcasts. Their sound is silence.

use crate::error::{Error, Result};
use crate::listen::stream::Heard;
use serde_json::{json, Value};
use std::io::{Read, Write};

/// The day the newest episodes are of: 2026-12-23.
const NOW: i64 = 1_798_000_000;

/// Name, country, tags, whether its sound only comes over plain http.
const STATIONS: &[(&str, &str, &str, bool)] = &[
    ("Kettle FM", "CA", "pop,charts", false),
    ("Night Train Jazz", "US", "jazz,smooth jazz", false),
    ("Radio Larkspur", "GB", "news,talk", false),
    ("Harbour Classics", "GB", "classical,opera", false),
    ("Prairie Country 98", "CA", "country,americana", false),
    ("Funkhaus Lindenau", "DE", "rock,pop", false),
    ("Onda Marejada", "ES", "dance,electronic", false),
    ("Radio Petit Matin", "FR", "news,talk", false),
    ("Deep Field Ambient", "NL", "ambient,electronic", false),
    ("Gravel Pit Metal", "SE", "metal,rock", false),
    ("Rádio Maré Alta", "BR", "pop,samba", false),
    ("Sunday Vinyl", "US", "oldies,soul", true),
    ("Yuzu Beats", "JP", "hip hop,ambient", false),
    ("Terrace Sports Radio", "GB", "sports,talk", false),
    ("Island Sound System", "JM", "reggae", false),
    ("Fiddle and Bow", "IE", "folk", false),
];

/// Title, makers, language, kinds, whether it is explicit, what it says.
const SHOWS: &[(&str, &str, &str, &str, bool, &str)] = &[
    ("The Long Kettle", "Mara Quill", "en", "sc", false, "Slow conversations over a pot of tea."),
    ("Lighthouse Files", "Northlight Audio", "en", "t", false, "Old cases from small harbors, opened again."),
    ("Tomorrow's Weather", "Civic Radio", "en", "n", false, "The news of the day in twenty minutes."),
    ("Roots and Numbers", "Ines Okafor", "en", "ie", false, "Mathematics, told through plants."),
    ("Patch Notes", "Two Left Thumbs", "en", "gw", false, "Games, old and new, by two people who finish none."),
    ("Unfiltered at Midnight", "Jo Brandt", "en", "c", true, "Late, loud and not for children."),
    ("A Short History of Doors", "Pelham & Shaw", "en", "ha", false, "One doorway at a time."),
    ("Bench Press Release", "Sam Adeyemi", "en", "lp", false, "Getting strong without shouting about it."),
    ("Der Kiosk um die Ecke", "Lena Vogt", "de", "s", false, "Geschichten aus der Nachbarschaft."),
    ("Kaffee und Quanten", "Institut Lindenau", "de", "i", false, "Physik zum Frühstück."),
    ("Le quart d'heure", "Studio Petit Matin", "fr", "n", false, "L'actualité en quinze minutes."),
    ("Cuentos de la marea", "Voces del Sur", "es", "fk", false, "Un cuento cada noche."),
    ("Conversa de Varanda", "Bia e Téo", "pt-br", "sc", false, "Papo sem pressa no fim da tarde."),
    ("朝の一杯", "湯気スタジオ", "ja", "s", false, "一日のはじまりに、短いおしゃべりを。"),
];

fn slug(name: &str) -> String {
    let at = STATIONS.iter().map(|s| s.0).chain(SHOWS.iter().map(|s| s.0)).position(|one| one == name);
    format!("air{}", at.unwrap_or_default())
}

fn station(at: usize) -> Value {
    let (name, country, tags, plain) = STATIONS[at];
    let slug = slug(name);
    let scheme = if plain { "http" } else { "https" }; // (not shown)
    json!({
        "stationuuid": format!("00000000-0000-4000-8000-{at:012}"), "name": name, "url": format!("{scheme}://{slug}.example/live"),
        "homepage": format!("https://{slug}.example/"), "favicon": format!("https://{slug}.example/icon.png"),
        "tags": tags, "countrycode": country, "codec": "MP3", "bitrate": 128,
    })
}

/// What the directory of stations or a show's maker answers. `None` for any other address.
pub(super) fn said(url: &str) -> Option<String> {
    if let Some(rest) = url.strip_prefix("https://all.api.radio-browser.info/json/") {
        let Some(asked) = rest.strip_prefix("stations/search?") else { return Some("[]".into()) };
        let of = |name: &str| {
            let value = asked.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
            value.map(|value| value.replace("%20", " ").to_lowercase())
        };
        let fits = |(name, country, tags, _): &(&str, &str, &str, bool)| {
            of("name").is_none_or(|words| name.to_lowercase().contains(&words))
                && of("countrycode").is_none_or(|code| country.to_lowercase() == code)
                && of("tag").is_none_or(|tag| tags.split(',').any(|one| one == tag))
        };
        let from = of("offset").and_then(|from| from.parse().ok()).unwrap_or(0);
        let found = (0..STATIONS.len()).filter(|at| fits(&STATIONS[*at])).skip(from).map(station);
        return Some(Value::from_iter(found).to_string());
    }
    let (title, by, language, _, explicit, about) =
        SHOWS.iter().find(|show| url == format!("https://{}.example/feed", slug(show.0)))?;
    let host = format!("https://{}.example", slug(title));
    let escaped = |text: &str| text.replace('&', "&amp;");
    let episodes: String = (1..=12)
        .rev()
        .map(|number| {
            // (One a week, the newest on the day the demo's world is at.)
            let day = NOW - (12 - number) * 7 * 86_400;
            let date = crate::model::date_from_unix(day);
            let (year, rest) = date.split_once('-').unwrap_or_default();
            let (month, day) = rest.split_once('-').unwrap_or_default();
            let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let month = months[month.parse::<usize>().unwrap_or(1) - 1];
            let minutes = 18 + number * 7 % 40;
            format!(
                "<item><title>{number}. {}</title><guid>{number}</guid><pubDate>{day} {month} {year} 06:00:00 +0000</pubDate>\
                 <description>{}\n\n(Made up for the demo.)\n\nMusic by nobody.</description><itunes:duration>{}</itunes:duration>\
                 <enclosure url=\"{host}/{number}-{minutes}.mp3\" type=\"audio/mpeg\"/></item>",
                escaped(title), escaped(about), minutes * 60
            )
        })
        .collect();
    Some(format!(
        "<rss><channel><title>{}</title><itunes:author>{}</itunes:author><language>{language}</language>\
         <itunes:explicit>{explicit}</itunes:explicit><link>{host}/</link><description>{about}</description>\
         <itunes:image href=\"{host}/icon.png\"/>{episodes}</channel></rss>",
        escaped(title),
        escaped(by)
    ))
}

/// The list of podcasts, packed.
pub(super) fn list() -> Result<Vec<u8>> {
    let mut text = format!("crumpet podcasts 1 {}\n", crate::model::date_from_unix(NOW)); // (not shown)
    for (at, (title, by, language, kinds, explicit, about)) in SHOWS.iter().enumerate() {
        let (flags, host) = (if *explicit { "e" } else { "" }, format!("https://{}.example", slug(title)));
        text += &format!(
            "{at}\t{}\t{language}\t{flags}\t{kinds}\t{title}\t{by}\t{host}/feed\t{host}/icon.png\t{about}\n",
            900 - at
        );
    }
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packer.write_all(text.as_bytes())?;
    Ok(packer.finish()?)
}

/// One frame of silence as an MP3: 128 kbit/s, 44.1 kHz, one channel, 26 thousandths of a
/// second.
const FRAME: [u8; 417] = {
    let mut frame = [0; 417];
    (frame[0], frame[1], frame[2], frame[3]) = (0xff, 0xfb, 0x90, 0xc4);
    frame
};
const A_SECOND: u64 = 16_000;

struct Silence {
    at: u64,
    end: Option<u64>,
}

impl Read for Silence {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let left = self.end.map_or(u64::MAX, |end| end.saturating_sub(self.at));
        let most = into.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        for byte in &mut into[..most] {
            *byte = FRAME[(self.at % FRAME.len() as u64) as usize];
            self.at += 1;
        }
        Ok(most)
    }
}

pub(super) fn listen(url: &str, from: u64, plain: bool) -> Result<Heard> {
    let none = || Error::NotFound(url.to_string());
    let host = url.split("://").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or_default();
    let heard = |length: Option<u64>, from| Heard {
        landed: url.to_string(),
        content_type: "audio/mpeg".into(), // (not shown)
        length: length.map(|length| length - from),
        from,
        names_every: None,
        body: Box::new(Silence { at: from, end: length }),
    };
    if url.ends_with("/live") {
        let (.., only_plain) =
            STATIONS.iter().find(|one| format!("{}.example", slug(one.0)) == host).ok_or_else(none)?;
        if *only_plain && (!plain || url.starts_with("https")) {
            return Err(none());
        }
        return Ok(heard(None, 0));
    }
    let minutes = url.strip_suffix(".mp3").and_then(|url| url.rsplit_once('-')?.1.parse::<u64>().ok()); // (not shown)
    let whole = minutes.ok_or_else(none)? * 60 * A_SECOND;
    Ok(heard(Some(whole), from.min(whole)))
}

#[cfg(test)]
mod tests {
    use crate::http::Http;
    use crate::listen::{feed, podcasts, radio, stream, Ask};
    use std::io::Read;
    use std::sync::Arc;

    #[test]
    fn the_demo_has_stations_and_shows_that_open() {
        let http: Arc<dyn Http> = Arc::new(crate::demo::DemoHttp);
        let folder = std::env::temp_dir().join(format!("crumpet-demo-air-{}", std::process::id()));
        let ask = Ask { cache: folder.clone(), ..Ask::default() };
        let stations = |wanted: radio::Wanted| radio::stations(&*http, &ask, &wanted).unwrap().stations;
        let all = stations(radio::Wanted::default());
        assert_eq!(all.len(), super::STATIONS.len());
        assert_eq!(stations(radio::Wanted { kind: Some("jazz".into()), ..Default::default() }).len(), 1);
        for station in &all {
            // (One of them asks about plain http first.)
            let opened = stream::open(&http, &station.address, 0, false);
            let agreed = || stream::open(&http, &station.address, 0, true);
            assert_eq!(opened.is_err(), station.name == "Sunday Vinyl");
            let mut some = [0; 1000];
            opened.or_else(|_| agreed()).unwrap().body.read_exact(&mut some).unwrap();
        }
        let list = podcasts::fetch(&*http, podcasts::ADDRESS, &folder.join("l.gz"), &mut |_, _| true).unwrap();
        let (shows, _) = list.find(&ask, &podcasts::Wanted::default(), 0, 100);
        assert_eq!(shows.len(), super::SHOWS.len());
        for show in &shows {
            let feed = feed::show(&*http, &show.feed).unwrap();
            assert_eq!((&feed.show.title, feed.episodes.len()), (&show.title, 12));
            let sound = stream::open(&http, &feed.episodes[0].address, 500, false).unwrap();
            assert!(sound.from == 500 && sound.whole.is_some_and(|whole| whole > 1_000_000));
        }
        let _ = std::fs::remove_dir_all(folder);
    }
}
