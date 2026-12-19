//! What is not listed because of what it says it is for.
//!
//! A code host and the Internet Archive take anything anyone puts there. Some of it
//! says of itself, in its own name or description, that it gets round a licence or
//! a check that something was bought: a copy of a program with that check taken out,
//! a maker of serial numbers. Crumpet Market does not list those, whatever else they
//! are and however many people download them. It goes only by the project's own
//! words, and a short list of them: it judges nothing it cannot read.
//!
//! Where the words could be meant harmlessly and that cannot be told apart, the
//! project is left out: a listing lost matters less than one that should not be
//! there. [The lists were chosen by reading, not measured against a body of real
//! projects.]

use crate::model::AppSummary;

/// Words that say it by themselves, each as a whole word.
const WORDS: &[&str] = &[
    "crack",
    "cracks",
    "cracked",
    "keygen",
    "keygens",
    "warez",
    "nulled",
    "pirated",
    "activator",
    "activators", // (not shown)
];

/// What is got round, and the words for getting round it: one of each, a few words
/// apart, says it too ("bypasses the licence check", "unblocks offline accounts").
const ROUND: &[&str] = &[
    "bypass",
    "bypasses",
    "bypassing",
    "bypassed",
    "circumvent",
    "circumvents",
    "circumventing",
    "unblock", // (not shown)
    "unblocks",
    "unblocking",
    "unlock",
    "unlocks",
    "unlocked",
    "unlocker",
    "remove",
    "removes",
    "removing", // (not shown)
    "disable",
    "disables",
    "disabling", // (not shown)
];
const CHECKS: &[&str] = &[
    "licence",
    "license",
    "licensing",
    "licenses",
    "licences",
    "activation",
    "drm",
    "paywall",
    "premium", // (not shown)
];
/// (Two words that are a check only together.)
const CHECK_PAIRS: &[(&str, &str)] = &[("offline", "accounts"), ("offline", "account"), ("serial", "key")]; // (not shown)

/// How far apart the two may stand, in words.
const NEAR: usize = 6;

/// A text as its words, in small letters: split at anything that is not a letter or
/// a digit, and where a small letter meets a capital ("SomeApp-Cracked" is three).
fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut before: Option<char> = None;
    for c in text.chars() {
        let breaks = !c.is_alphanumeric() || (c.is_uppercase() && before.is_some_and(char::is_lowercase));
        if breaks && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        before = Some(c);
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Does this text say that the thing gets round a licence or a check of ownership?
pub fn says_it_gets_round_a_check(text: &str) -> bool {
    let words = words(text);
    if words.iter().any(|word| WORDS.contains(&word.as_str())) {
        return true;
    }
    let is_check = |at: usize| {
        CHECKS.contains(&words[at].as_str())
            || CHECK_PAIRS
                .iter()
                .any(|(one, two)| words[at] == *one && words.get(at + 1).is_some_and(|next| next == two))
    };
    // (An account that was never bought is "enabled" or "supported" as often as it
    // is "unblocked": for that pair those words count as well.)
    let offline = |at: usize| words[at] == "offline" && words.get(at + 1).is_some_and(|w| w.starts_with("account"));
    let switched_on = |word: &str| ["enable", "enables", "enabled", "enabling", "support", "supports"].contains(&word); // (not shown)
    let near = |at: usize| at.saturating_sub(NEAR)..(at + NEAR + 1).min(words.len());
    if (0..words.len()).filter(|at| offline(*at)).any(|at| near(at).any(|other| switched_on(&words[other]))) {
        return true;
    }
    (0..words.len()).filter(|at| ROUND.contains(&words[*at].as_str())).any(|at| {
        let from = at.saturating_sub(NEAR);
        let to = (at + NEAR + 1).min(words.len());
        (from..to).any(|other| other != at && is_check(other))
    })
}

/// Is this entry one that is not listed: by its name, its id or its own few words?
pub fn declined(app: &AppSummary) -> bool {
    says_it_gets_round_a_check(&format!("{} . {} . {}", app.name, app.id.key, app.summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_that_says_it_gets_round_a_check_is_not_listed() {
        // (Made-up names throughout.)
        for text in [
            "ExampleLauncher-Cracked",
            "example_app_crack",
            "Keygen for Example Suite",
            "A fork of Example Launcher which unblocks the use of offline accounts",
            "Example Player with premium features unlocked",
            "Patch that bypasses the licence check of Example Editor",
            "Example Launcher fork with offline account support enabled",
            "Removes DRM from Example Reader books",
        ] {
            assert!(says_it_gets_round_a_check(text), "{text}");
        }
    }

    #[test]
    fn honest_projects_are_listed() {
        for text in [
            "Example Launcher: a custom launcher for a block-building game",
            "A password manager that unlocks with your fingerprint",
            "Nutcracker, a tool to test how strong your own passwords are",
            "Wisecrack Notes",
            "Licence: GPL-3.0. A media player.",
            "Reads the licence of every dependency and lists them",
            "Disables telemetry and removes bloat from the desktop",
            "An editor for subtitles, with offline spell checking",
            "A notes app that works without a subscription or an account",
        ] {
            assert!(!says_it_gets_round_a_check(text), "{text}");
        }
    }

    #[test]
    fn an_entry_is_judged_by_its_name_its_id_and_its_summary() {
        let entry = |id: &str, name: &str, summary: &str| {
            let mut app = AppSummary::new(crate::model::AppId::parse(id).unwrap(), name);
            app.summary = summary.to_string();
            app
        };
        assert!(declined(&entry("github:someone/ExampleLauncher-Cracked", "ExampleLauncher", "A launcher")));
        assert!(declined(&entry("github:someone/example", "Example", "Example Suite activator")));
        assert!(!declined(&entry("github:example/launcher", "Example Launcher", "A launcher for a game")));
        // Downloaders are listed like anything else: only getting round a licence
        // or an ownership check is declined.
        assert!(!declined(&entry(
            "github:yt-dlp/yt-dlp",
            "yt-dlp",
            "A feature-rich command-line audio/video downloader"
        )));
        assert!(!declined(&entry(
            "github:spotDL/spotify-downloader",
            "spotDL",
            "Download your Spotify playlists and songs along with album art and metadata"
        )));
    }
}
