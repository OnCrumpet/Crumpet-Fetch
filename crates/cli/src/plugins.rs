//! `plugin …`: what people shared on GitHub, and checking one of one's own.

use crumpet_fetch::plugins::{self, HOW_TO};
use crumpet_fetch::safety::{Fact, Mark};
use crumpet_fetch::stores::Have;
use crumpet_fetch::{Catalog, Error};

fn said(error: Error) -> String {
    let told = error.told("the plugin");
    [told.summary, told.detail].into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join("\n")
}

fn facts<'a>(all: impl Iterator<Item = &'a Fact>) {
    for fact in all {
        let mark = match fact.mark {
            Mark::Good => "+",
            Mark::Note => "~",
            Mark::Risk => "!",
        };
        println!("  {mark} {}", fact.text);
    }
}

pub fn run(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        [] => {
            let all = catalog.community_plugins().map_err(said)?;
            for plugin in &all.plugins {
                println!("{}  ({}, updated {})\n     {}", plugin.name, plugin.id, plugin.updated, plugin.about);
            }
            if all.plugins.is_empty() {
                println!("None for this device yet. How to make one: {HOW_TO}");
            }
            for hidden in &all.hidden {
                println!("Left out: {} ({}). {}", hidden.name, hidden.id, hidden.why);
            }
            if !all.reports_read {
                println!("The list of reported plugins could not be read, so none is left out for being on it.");
            }
            Ok(())
        }
        ["look", id] => {
            let id = plugins::repository(id).unwrap_or_else(|| id.to_string());
            let plugin = catalog.plugin_in(&id).map_err(said)?;
            if plugin.theme.is_some() {
                println!("{}, by {}\n{}", plugin.name, plugin.by, plugin.about);
                let (can, know) = plugins::look_at_theme(&plugin, crumpet_fetch::library::now_unix());
                facts(can.iter().chain(&know));
                return Ok(());
            }
            let look = catalog.look_at_plugin(&plugin, &Have::default()).map_err(said)?;
            println!("{}, by {}\n{}\n{}", plugin.name, plugin.by, plugin.about, plugin.address);
            if let (Some(here), Some(all)) = (look.here, look.offer.apps) {
                println!("Apps for this device: {here} of {all}");
            }
            facts(look.can.iter().chain(&look.risks));
            println!("Add it with `crumpet-fetch store add {}`", plugin.address);
            Ok(())
        }
        ["check", file] => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            let wrong = plugins::problems(&text);
            if wrong.is_empty() {
                println!("{file} is in order.");
                return Ok(());
            }
            Err(wrong.join("\n"))
        }
        _ => Err("see `crumpet-fetch help`".into()),
    }
}
