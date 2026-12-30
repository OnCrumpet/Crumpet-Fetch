//! What itch's own app has installed, by the receipt it leaves with each game. Its list of
//! everything (`butler.db`) also holds the key to the person's account, and is not opened.
//! So a game it was told to put in a folder elsewhere is not found, and since the number
//! it starts a game by is only in that list, it is asked to open the game's page.
//!
//! \[The receipt's form as itch's butler (MIT) writes it: `game` in it is itch's own record of
//! one, whose `url` is the "canonical address of the game's page" (`types.go` in go-itchio,
//! MIT). No real one was read here.\]

use super::*;

pub(super) fn find(finder: &mut Finder) {
    let places = finder.places;
    within(finder, &places.config.join("itch/apps"), false);
    if places.os == Os::Linux {
        within(finder, &places.sandbox(Launcher::Itch).join("config/itch/apps"), true);
    }
}

fn within(finder: &mut Finder, apps: &Path, flatpak: bool) {
    for folder in folders_in(apps) {
        let receipt = folder.join(".itch/receipt.json.gz");
        let Some(packed) = finder.read(Launcher::Itch, &receipt) else { continue };
        let Some(read) = unpacked(&packed) else {
            finder.unread(Launcher::Itch, &receipt);
            continue;
        };
        let Some(game) = read.get("game") else { continue };
        // Tools, books and music are there as well.
        if !matches!(said(game, "classification"), "" | "game") {
            continue;
        }
        let Some(number) = game.get("id").and_then(|id| id.as_u64()) else { continue };
        let ask = Ask::Address(format!("itch://games/{number}")); // (not shown)
        let through = Through { flatpak, folder: Some(folder), only_page: true, ..Through::new(Launcher::Itch, ask) };
        // The address of its page is its id at itch.io, by which it is one with the same game
        // in the person's account. (Else itch's number of it, the same wherever it was
        // installed from.)
        let id = match crate::source::itch::key_of(said(game, "url")) {
            Some(key) => AppId::new(SourceKind::Itch, key),
            None => id_at(Launcher::Itch, false, &number.to_string()),
        };
        finder.add(id, said(game, "title"), through);
    }
}

fn unpacked(packed: &[u8]) -> Option<serde_json::Value> {
    use std::io::Read;
    let mut text = Vec::new();
    flate2::read::MultiGzDecoder::new(packed).take(MOST_BYTES).read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}
