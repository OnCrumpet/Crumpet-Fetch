//! `crumpet-fetch listen`: radio and podcasts, as a client's pages of them would show them,
//! and what is behind an address that is to be played.

use crumpet_fetch::http::Http;
use crumpet_fetch::listen::{self, feed, podcasts, radio, stream, Ask};
use crumpet_fetch::parental::Policy;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

pub fn run(
    http: &Arc<dyn Http>,
    cache: &Path,
    country: &str,
    language: &str,
    policy: Policy,
    args: &[String],
) -> Result<(), String> {
    let ask = Ask { language: language.to_string(), country: country.to_string(), policy, cache: cache.join("listen") };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let credit = match words.as_slice() {
        ["radio", rest @ ..] => {
            stations(http.as_ref(), &ask, rest)?;
            listen::RADIO
        }
        ["podcasts", rest @ ..] => {
            shows(http.as_ref(), &ask, rest)?;
            listen::PODCASTS
        }
        ["show", address] => {
            show(http.as_ref(), &ask, address)?;
            listen::PODCASTS
        }
        ["open", address, rest @ ..] => {
            return open(http, address, rest.contains(&"plain"), rest.iter().find(|word| **word != "plain"))
        }
        _ => {
            return Err("listen radio [here] [kind <kind>] [words], listen podcasts [in <language>] [kind <kind>] \
                        [words], listen show <feed> or listen open <address> [plain] [file]"
                .into())
        }
    };
    if let Some((words, link)) = listen::credits(credit) {
        println!("\n{words} {link}");
    }
    Ok(())
}

fn stations(http: &dyn Http, ask: &Ask, mut rest: &[&str]) -> Result<(), String> {
    let mut wanted = radio::Wanted::default();
    if let ["here", after @ ..] = rest {
        (wanted.country, rest) = (Some(ask.country.clone()), after);
    }
    if let ["kind", kind, after @ ..] = rest {
        (wanted.kind, rest) = (Some(kind.to_string()), after);
    }
    wanted.words = rest.join(" ");
    let page = radio::stations(http, ask, &wanted).map_err(|e| e.to_string())?;
    for station in &page.stations {
        let rate = station.bitrate.map(|rate| format!(", {rate} kbit/s")).unwrap_or_default();
        println!("{} ({}{rate}) {}", station.name, station.country, station.tags.join(", "));
        println!("    {}", station.address);
    }
    println!("\n{} stations{}", page.stations.len(), if page.more { ", and more" } else { "" });
    Ok(())
}

fn shows(http: &dyn Http, ask: &Ask, mut rest: &[&str]) -> Result<(), String> {
    let mut wanted = podcasts::Wanted::default();
    if let ["in", language, after @ ..] = rest {
        (wanted.language, rest) = (Some(language.to_string()), after);
    }
    if let ["kind", kind, after @ ..] = rest {
        let named = |(letter, name): &&(char, &str)| name.eq_ignore_ascii_case(kind) || letter.to_string() == *kind;
        let known = podcasts::KINDS.iter().find(named).ok_or_else(|| {
            let all: Vec<&str> = podcasts::KINDS.iter().map(|(_, name)| *name).collect();
            format!("there is no such kind: {}", all.join(", "))
        })?;
        (wanted.kind, rest) = (Some(known.0), after);
    }
    wanted.words = rest.join(" ");
    // (A list made here, before it is anywhere else.)
    let list = match std::env::var_os("PODCASTS_LIST") {
        Some(file) => podcasts::List::open(Path::new(&file)),
        None => podcasts::fetch(http, podcasts::ADDRESS, &ask.cache.join("podcasts.gz"), &mut |_, _| true),
    }
    .map_err(|e| e.to_string())?;
    let (found, more) = list.find(ask, &wanted, 0, 30);
    for show in &found {
        let explicit = if show.explicit { ", explicit" } else { "" };
        println!("{} – {} ({}{explicit})", show.title, show.author, show.language);
        println!("    {}", show.feed);
    }
    println!(
        "\n{} of {} shows{}, from the index of {}",
        found.len(),
        list.len(),
        if more { ", and more that fit" } else { "" },
        list.made
    );
    Ok(())
}

fn show(http: &dyn Http, ask: &Ask, address: &str) -> Result<(), String> {
    let feed = feed::show(http, address).map_err(|e| e.to_string())?;
    if podcasts::hidden(ask, &feed.show) {
        println!("Family mode leaves this show out.");
        return Ok(());
    }
    println!("{} – {} ({})", feed.show.title, feed.show.author, feed.show.language);
    println!("{}\n", feed.about);
    for episode in feed.episodes.iter().take(20) {
        let day = episode.published.map(crumpet_fetch::model::date_from_unix).unwrap_or_default();
        let minutes = episode.seconds.map(|all| format!(", {} minutes", all.div_ceil(60))).unwrap_or_default();
        println!("{day}{minutes}: {}\n    {}", episode.title, episode.address);
    }
    println!("\n{} episodes", feed.episodes.len());
    Ok(())
}

/// Read what is behind an address for a few seconds: does sound come, and what kind?
fn open(http: &Arc<dyn Http>, address: &str, plain: bool, file: Option<&&str>) -> Result<(), String> {
    const ENOUGH: usize = 300_000;
    let began = Instant::now();
    let mut sound = stream::open(http, address, 0, plain).map_err(|e| e.to_string())?;
    println!("{:?} from {}", sound.codec, sound.address);
    if let Some(whole) = sound.whole {
        println!("a file of {whole} bytes");
    }
    let mut read = Vec::new();
    let mut part = [0; 8192];
    while read.len() < ENOUGH && began.elapsed().as_secs() < 20 {
        match sound.body.read(&mut part).map_err(|e| format!("it broke off after {} bytes: {e}", read.len()))? {
            0 => break,
            some => read.extend_from_slice(&part[..some]),
        }
    }
    println!("{} bytes in {:.1} seconds", read.len(), began.elapsed().as_secs_f32());
    let playing = sound.playing.lock().map(|name| name.clone()).unwrap_or_default();
    if !playing.is_empty() {
        println!("playing: {playing}");
    }
    if let Some(file) = file {
        let mut out = std::fs::File::create_new(file).map_err(|e| format!("{file}: {e}"))?;
        out.write_all(&read).map_err(|e| e.to_string())?;
    }
    Ok(())
}
