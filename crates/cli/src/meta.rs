//! `crumpet-fetch meta <id>`: what other places know of an app, as its page would
//! show it, with where each fact came from. `meta <id> choose <item|none|forget>`
//! keeps the person's choice among the candidates.

use crumpet_fetch::meta::{self, Ask, Choice, Credit, Known, Meta};
use crumpet_fetch::model::AppId;
use crumpet_fetch::switches::Switches;
use crumpet_fetch::Catalog;
use std::path::Path;

pub fn run(catalog: &Catalog, cache: &Path, config: &Path, switches: &Switches, args: &[String]) -> Result<(), String> {
    let json = args.iter().any(|arg| arg == "--json");
    let args: Vec<&String> = args.iter().filter(|arg| *arg != "--json").collect();
    let Some(id) = args.first() else { return Err("meta needs an app's id".into()) };
    let id = AppId::from_user_input(id).ok_or_else(|| format!("\"{id}\" is not an app id"))?;
    let choices = meta::choices_file(config);
    if args.get(1).map(|arg| arg.as_str()) == Some("choose") {
        let choice = match args.get(2).map(|arg| arg.as_str()) {
            Some("none") => Some(Choice::None),
            Some("forget") => None,
            Some(item) => Some(Choice::Item(item.to_string())),
            None => return Err("choose what: a Wikidata item (Q…), none or forget".into()),
        };
        return meta::choose(&choices, &id.to_string(), choice).map_err(|e| e.to_string());
    }
    let details = catalog.details(&id).map_err(|e| e.to_string())?;
    let mut known = Known::of(&details.summary);
    if let Some(release) = details.release.as_ref().or(details.versions.first()) {
        known.version = release.version.clone();
    }
    // A Steam game's own store has its pictures; SteamGridDB is for those without.
    known.has_art = id.source == crumpet_fetch::model::SourceKind::Steam;
    let language = std::env::var("LANG")
        .ok()
        .map(|lang| crumpet_fetch::meta::wikidata::language_code(&lang))
        .unwrap_or_else(|| "en".to_string());
    let key = |name: &str| std::env::var(name).ok().filter(|key| !key.trim().is_empty());
    let ask = Ask {
        language,
        country: crumpet_fetch::region::from_env().unwrap_or_else(|| "US".to_string()),
        steamgriddb_key: key("STEAMGRIDDB_KEY"),
        itad_key: key("ITAD_KEY"),
        // This command shows all there is, on any system.
        apple_chips: true,
        choices,
        price_record: meta::price_record_file(config),
        leave_out: switches.left_out(),
    };
    let http = catalog.http();
    let found = meta::gather(http.as_ref(), &cache.join("meta"), &known, &ask, &|_| {});
    if json {
        println!("{}", serde_json::to_string_pretty(&found).map_err(|e| e.to_string())?);
    } else {
        print(&known, &found);
    }
    Ok(())
}

fn credit(credit: &Credit) -> String {
    let by = if credit.by.is_empty() { String::new() } else { format!(", by {}", credit.by) };
    format!("{} ({}{by}; {}, {})", credit.source, credit.link, credit.licence, credit.matched.describe())
}

fn print(known: &Known, found: &Meta) {
    println!("{}  [{}]", known.name, known.app);
    if let Some(identity) = &found.identity {
        println!("\nWikidata {}: {}", identity.item, identity.name);
        if !identity.description.is_empty() {
            println!("  {}", identity.description);
        }
        let list = |label: &str, items: &[String]| {
            if !items.is_empty() {
                println!("  {label:<14} {}", items.join(", "));
            }
        };
        list("Developer", &identity.developers);
        list("Publisher", &identity.publishers);
        list("Series", &identity.series);
        list("Genre", &identity.genres);
        list("Ways to play", &identity.modes);
        if let Some(players) = &identity.players {
            let fewest = players.fewest.filter(|n| *n < players.most).map(|n| format!("{n} to ")).unwrap_or_default();
            println!("  {:<14} {fewest}{}", "Players", players.most);
        }
        list("Made with", &identity.engines);
        list("Music", &identity.composers);
        if !identity.trailer.is_empty() {
            println!("  {:<14} {}", "Trailer", identity.trailer);
        }
        if !identity.released.is_empty() {
            println!("  {:<14} {}", "Released", identity.released);
        }
        if !identity.website.is_empty() {
            println!("  {:<14} {}", "Website", identity.website);
        }
        if let Some(score) = &identity.score {
            let reviews = score.reviews.map(|n| format!(", {n} reviews")).unwrap_or_default();
            println!("  {:<14} {}/100 at {}{reviews}", "Critics", score.score, score.by);
        }
        for rating in &identity.ratings {
            println!("  {:<14} {}", rating.board, rating.rating);
        }
        if !identity.how_long_to_beat.is_empty() {
            println!("  {:<14} {}", "HowLongToBeat", identity.how_long_to_beat);
        }
        println!("  {:<14} {:?}", "Other ids", identity.ids);
        println!("  from {}", credit(&identity.credit));
    }
    if !found.candidates.is_empty() {
        println!("\nNothing matched. Which of these is it? (meta {} choose <item|none>)", known.app);
        for candidate in &found.candidates {
            let year = candidate.year.map(|year| format!(" ({year})")).unwrap_or_default();
            println!("  {}  {}{year}: {}", candidate.item, candidate.name, candidate.description);
        }
    }
    if found.identity.is_none() && found.candidates.is_empty() {
        println!("\nNothing matched, and nothing looks like it.");
    }
    if let Some(about) = &found.about {
        println!("\nAbout ({}): {}\n  from {}", about.language, about.text, credit(&about.credit));
    }
    if let Some(security) = &found.security {
        println!(
            "\nKnown vulnerabilities in {} (asked: {}): {}",
            security.version,
            security.asked.join("; "),
            security.advisories.len()
        );
        for advisory in &security.advisories {
            let fixed =
                if advisory.fixed.is_empty() { String::new() } else { format!(", fixed in {}", advisory.fixed) };
            println!(
                "  {} [{}{fixed}] {}\n    {}",
                advisory.id,
                advisory.severity,
                advisory.summary,
                credit(&advisory.credit)
            );
        }
    }
    if let Some(card) = &found.scorecard {
        println!("\nOpenSSF Scorecard {}/10 ({})", card.score, card.date);
        for check in &card.checks {
            let score = check.score.map_or("n/a".to_string(), |score| score.to_string());
            println!("  {:<20} {score:>4}  {}", check.name, check.reason);
        }
        println!("  from {}", credit(&card.credit));
    }
    if let Some(anti) = &found.anti_features {
        println!("\nF-Droid anti-features: {}", if anti.found.is_empty() { "none" } else { "" });
        for one in &anti.found {
            println!("  {}: {} {}", one.id, one.meaning, one.detail);
        }
        println!("  from {}", credit(&anti.credit));
    }
    if let Some(support) = &found.support {
        let state = if support.ended { "ended" } else { "supported" };
        println!(
            "\nSupport: {} {} {state}, until {} (latest in cycle {}, newest cycle {})\n  from {}",
            support.product,
            support.cycle,
            support.ends,
            support.latest_in_cycle,
            support.newest_cycle,
            credit(&support.credit)
        );
    }
    if let Some(newest) = &found.newest {
        println!(
            "\nNewest packaged: {} ({} repositories; own package outdated: {:?})\n  from {}",
            newest.version,
            newest.repositories,
            newest.own_outdated,
            credit(&newest.credit)
        );
    }
    if let Some(proton) = &found.proton {
        println!(
            "\nProtonDB: {} ({} reports; trending {})\n  from {}",
            proton.tier,
            proton.reports,
            proton.trending,
            credit(&proton.credit)
        );
    }
    if let Some(report) = &found.apple_chips {
        let since = if report.since.is_empty() { String::new() } else { format!(" (version {})", report.since) };
        println!(
            "\nOn Macs with Apple's chips: {}{since}\n  \"{}\"\n  from {}",
            report.runs.describe(),
            report.said,
            credit(&report.credit)
        );
    }
    if let Some(art) = &found.art {
        for (kind, picture) in [("poster", &art.poster), ("hero", &art.hero), ("logo", &art.logo), ("icon", &art.icon)]
        {
            if let Some(picture) = picture {
                println!("\nSteamGridDB {kind}: {}\n  from {}", picture.url, credit(&picture.credit));
            }
        }
    }
    if let Some(prices) = &found.prices {
        println!("\nPrices:");
        let money = |money: &crumpet_fetch::meta::prices::Money| {
            format!("{}.{:02} {}", money.hundredths / 100, money.hundredths % 100, money.currency)
        };
        for deal in &prices.deals {
            println!(
                "  {:<20} {} (usually {}, -{}%)  {}",
                deal.store,
                money(&deal.price),
                money(&deal.regular),
                deal.cut,
                deal.link
            );
        }
        if let Some(low) = &prices.lowest_ever {
            println!("  Lowest ever: {} {}", money(&low.price), low.date);
        }
        println!("  from {}", credit(&prices.credit));
    }
    if let Some(funding) = &found.funding {
        println!("\nTakes donations:");
        for way in &funding.ways {
            println!("  {:<20} {}", way.place, way.link);
        }
        println!("  from {}", funding.credit.link);
    }
    if let Some(views) = &found.views {
        println!("\nWikipedia: opened {} times in {} ({})", views.views, views.month, views.language);
        println!("  from {}", credit(&views.credit));
    }
    if let Some(seen) = &found.seen {
        println!("\nLowest seen: {} on {}", seen.lowest, seen.lowest_on);
    }
}
