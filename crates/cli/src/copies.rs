//! `crumpet-fetch copies <game|film|album> <name>`: physical copies for sale, as a game's
//! page in Crumpet Market lists them.

use crumpet_fetch::listings::{self, Condition, Kind, Wanted};
use crumpet_fetch::{server, Catalog};

pub fn run(catalog: &Catalog, library: &std::path::Path, country: &str, args: &[String]) -> Result<(), String> {
    let kind = match args.first().map(String::as_str) {
        Some("game") => Kind::Game,
        Some("film") => Kind::Film,
        Some("album") => Kind::Album,
        _ => return Err("copies of what: a game, a film or an album?".into()),
    };
    // The one named for this command, or else what the person chose for every Crumpet app.
    let server = match std::env::var("CRUMPET_SERVER") {
        Ok(typed) => server::address(&typed),
        Err(_) => server::to_ask(library),
    };
    let Some(server) = server else {
        return Err("There is no server to ask. Name one in CRUMPET_SERVER (see server/README.md).".into());
    };
    let (title, by) = match args[1..].iter().position(|word| word == "by") {
        Some(at) if kind == Kind::Album => (args[1..=at].join(" "), args[at + 2..].join(" ")),
        _ => (args[1..].join(" "), String::new()),
    };
    let wanted = Wanted { kind, title, by, year: None, country: country.to_string() };
    let found = listings::find(catalog.http().as_ref(), &server, &wanted).map_err(|e| e.to_string())?.listings;
    for one in &found {
        let price = |of: &crumpet_fetch::meta::prices::Money| listings::price(of, country);
        let usual = one.usual.as_ref().map(|(usual, off)| format!(" (usually {}, -{off}%)", price(usual)));
        let sent = one.shipping.as_ref().map(|cost| format!(" + {} to send", price(cost)));
        println!(
            "{:<18} {:<5} {}{}{}  {}  [{}, through {}]\n     {}",
            one.format,
            match one.condition {
                Condition::New => "new",
                Condition::Used => "used",
                Condition::Unsaid => "",
            },
            price(&one.price),
            usual.unwrap_or_default(),
            sent.unwrap_or_default(),
            one.title,
            one.seller,
            one.from,
            one.link
        );
    }
    if found.is_empty() {
        println!("No copy that can be sent to {country} was found.");
    }
    Ok(())
}
