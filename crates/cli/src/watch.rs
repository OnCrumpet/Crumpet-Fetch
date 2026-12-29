//! `crumpet-fetch watch`: movies and TV, as a client's pages of them would show them.
//! With a key of the person's own (`TMDB_KEY`) it is what each service has in their
//! country; without one, what is known without.

use crumpet_fetch::http::Http;
use crumpet_fetch::parental::Policy;
use crumpet_fetch::watch::{self, links, open, Ask, Details, Guide, Kind, Page, Paid, Sort, Title, TitleId, Wanted};
use std::path::Path;

pub fn run(
    http: &dyn Http,
    cache: &Path,
    country: &str,
    language: &str,
    policy: Policy,
    args: &[String],
) -> Result<(), String> {
    let ask = Ask {
        key: std::env::var("TMDB_KEY").unwrap_or_default(),
        language: language.to_string(),
        country: country.to_string(),
        policy,
        cache: cache.join("watch"),
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] => services(http, &ask)?,
        ["on", service, rest @ ..] => on(http, &ask, service, rest)?,
        ["find", words @ ..] if !words.is_empty() => {
            print(&watch::find(http, &ask, &words.join(" ")).map_err(|e| e.to_string())?)
        }
        ["show", id] => {
            let id = TitleId::parse(id).ok_or_else(|| format!("\"{id}\" is not a title (movie:45745, show:maze-83)"))?;
            match watch::details(http, &ask, id).map_err(|e| e.to_string())? {
                Some(details) => page(http, &ask, &details),
                None => println!("Family mode leaves this title out."),
            }
        }
        ["new"] => {
            let now = crumpet_fetch::library::now_unix();
            for episode in open::new_episodes(http, &ask, now).map_err(|e| e.to_string())? {
                let number = episode.number.map(|number| format!(", episode {number}")).unwrap_or_default();
                println!("{:<18} {} (season {}{number}) {}", episode.on, episode.show.name, episode.season, episode.name);
            }
        }
        _ => return Err("watch, watch on <service> [movies|shows] [newest] [buy] [page], watch find <words>, watch show <id> or watch new".into()),
    }
    println!();
    for (words, link) in watch::credits(ask.guide()) {
        println!("{words} {link}");
    }
    Ok(())
}

fn services(http: &dyn Http, ask: &Ask) -> Result<(), String> {
    for service in watch::services(http, ask).map_err(|e| e.to_string())? {
        let has: Vec<&str> =
            Kind::BOTH.into_iter().filter(|kind| service.has(*kind)).map(|kind| kind.label()).collect();
        println!("{:<20} {:<28} {}", service.id, service.name, has.join(", "));
    }
    if ask.guide() == Guide::Open {
        println!("\nWithout a key (TMDB_KEY) these are the services something is known of anyway.");
    }
    Ok(())
}

fn on(http: &dyn Http, ask: &Ask, service: &str, rest: &[&str]) -> Result<(), String> {
    let services = watch::services(http, ask).map_err(|e| e.to_string())?;
    let service = services.iter().find(|known| known.id == service || known.plugin() == service);
    let service = service.ok_or("there is no such service here: `watch` lists them")?;
    let kind = if rest.contains(&"shows") { Kind::Show } else { Kind::Movie };
    let sort = if rest.contains(&"newest") { Sort::Newest } else { Sort::Popular };
    let paid = if rest.contains(&"buy") { Paid::RentOrBuy } else { Paid::Included };
    let page = rest.iter().find_map(|word| word.parse().ok()).unwrap_or(1);
    let page = watch::on(http, ask, service, Wanted { kind, sort, paid, page }).map_err(|e| e.to_string())?;
    print(&page);
    if !page.here {
        println!("\nKnown to be on {}, or to have been. It may not have them in your country.", service.name);
    }
    Ok(())
}

fn line(title: &Title) -> String {
    let year = title.year.map(|year| format!(" ({year})")).unwrap_or_default();
    let age = title.min_age.map(|age| format!(", {age}+")).unwrap_or_default();
    let picture = match (&title.poster, &title.logo) {
        (Some(_), _) => ", poster",
        (None, Some(_)) => ", logo",
        _ => "",
    };
    format!("{:<18} {}{year}{age}{picture}", title.id.to_string(), title.name)
}

fn print(page: &Page) {
    for title in &page.titles {
        println!("{}", line(title));
    }
    let total = page.total.map(|total| format!(", {total} in all")).unwrap_or_default();
    let left_out =
        if page.left_out > 0 { format!(", {} left out by Family mode", page.left_out) } else { String::new() };
    println!(
        "\n{} titles on page {}{total}{left_out}{}",
        page.titles.len(),
        page.page,
        if page.more { ", and more" } else { "" }
    );
}

fn page(http: &dyn Http, ask: &Ask, details: &Details) {
    println!("{}\n", line(&details.title));
    println!("{}\n", details.title.about);
    let list = |label: &str, said: &str| {
        if !said.is_empty() {
            println!("{label:<12} {said}");
        }
    };
    let number = |number: Option<u32>| number.map(|number| number.to_string()).unwrap_or_default();
    list("Released", &details.released);
    list("Rated", details.rating.as_deref().unwrap_or_default());
    list("Genres", &details.genres.join(", "));
    list("By", &details.by.join(", "));
    list("With", &details.cast.join(", "));
    list("Minutes", &number(details.minutes));
    list("Seasons", &number(details.seasons));
    list("Episodes", &number(details.episodes));
    list(
        "Score",
        &details.title.score.map(|score| format!("{} ({})", score.of_100, score.from.label())).unwrap_or_default(),
    );
    list("Poster", details.title.poster.as_deref().unwrap_or_default());
    println!(
        "\n{}",
        if details.here { "In your country:" } else { "Known to be on these, or to have been, somewhere:" }
    );
    for offer in &details.offers {
        let how: Vec<&str> = offer.how.iter().map(|how| how.label()).collect();
        let way = links::way(&offer.service, details);
        println!("  {:<20} {} {:?} {}", offer.name, how.join(", "), way.leads, way.url);
    }
    list("Who has it", details.offers_page.as_deref().unwrap_or_default());
    let similar = match details.similar.is_empty() && ask.guide() == Guide::Open {
        true => open::similar(http, ask, &details.title).unwrap_or_default(),
        false => details.similar.clone(),
    };
    let similar: Vec<String> = similar.iter().take(8).map(|title| title.name.clone()).collect();
    list("Similar", &similar.join(", "));
    for (name, link) in &details.from {
        println!("from {name}: {link}");
    }
}
