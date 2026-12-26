//! Themes people share: other colours for a client, as a community plugin
//! (`crate::plugins`).
//!
//! A theme is nine colours for light pages, nine for dark ones, or both, written in the
//! plugin's own file. It can change nothing else: no text, no picture, no place of
//! anything. What stays a client's own is every colour that carries a meaning (good,
//! careful, wrong, where the keyboard is, one for each source), so a theme can't make a
//! warning look like praise.
//!
//! **A theme that is hard to read is refused.** Every pair of colours that is drawn one on
//! the other is measured as the Web Content Accessibility Guidelines do: 4.5 to 1 for
//! words, 3 to 1 for what makes a control out. The client's own colours are measured with
//! them, as [`AROUND`] has them.
//!
//! [Which pairs those are, and the colours in [`AROUND`], are Crumpet Kit's
//! (`ui/theme.slint`, `tests/contrast.rs`), written again here so that whoever makes a theme
//! can check it with the command-line tool. Crumpet Market's own test says when the two
//! have come apart.]
//!
//! What this file says is for whoever makes a theme, at a terminal, in English.
//! `scripts/i18n.py` leaves this file out. (What a person is told is in `crate::plugins`.)

use serde_json::Value;

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// The colours a theme gives for one brightness, by the names its file uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Colours {
    /// Behind everything.
    pub page: Rgb,
    /// A card on the page.
    pub card: Rgb,
    /// What is set apart on a card: a chosen row, a quiet button.
    pub raised: Rgb,
    /// The lines between things.
    pub line: Rgb,
    /// The outline of what can be typed in or switched.
    pub outline: Rgb,
    pub text: Rgb,
    /// Notes and small print.
    pub quiet_text: Rgb,
    /// The main button, links and what is chosen.
    pub accent: Rgb,
    /// Words on the main button.
    pub on_accent: Rgb,
}

/// What a theme's file calls each colour, in the order of [`Colours`].
const NAMES: [&str; 9] = ["page", "card", "raised", "line", "outline", "text", "quiet-text", "accent", "on-accent"];

impl Colours {
    fn of(all: [Rgb; 9]) -> Colours {
        let [page, card, raised, line, outline, text, quiet_text, accent, on_accent] = all;
        Colours { page, card, raised, line, outline, text, quiet_text, accent, on_accent }
    }

    /// In the order of the names.
    pub fn all(&self) -> [Rgb; 9] {
        [
            self.page,
            self.card,
            self.raised,
            self.line,
            self.outline,
            self.text,
            self.quiet_text,
            self.accent,
            self.on_accent,
        ]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Theme {
    pub light: Option<Colours>,
    pub dark: Option<Colours>,
}

/// The colours a client keeps as they are, whatever the theme, for one brightness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Around {
    pub good: Rgb,
    pub careful: Rgb,
    pub wrong: Rgb,
    /// The ring around what the keyboard or the remote is on.
    pub focus: Rgb,
    /// One for each source of apps.
    pub sources: [Rgb; 23],
}

const fn rgb(c: u32) -> Rgb {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// Crumpet Kit's, for light pages and for dark ones.
pub const AROUND: [Around; 2] = [
    Around {
        good: rgb(0x0d5c34),
        careful: rgb(0x734600),
        wrong: rgb(0xad2222),
        focus: rgb(0x151821),
        sources: [
            rgb(0x0d740a),
            rgb(0x0996ad),
            rgb(0x6a4d91),
            rgb(0x137ce4),
            rgb(0x016397),
            rgb(0xc64d71),
            rgb(0x3d7bc9),
            rgb(0x64733b),
            rgb(0xa28305),
            rgb(0xd45e00),
            rgb(0x815419),
            rgb(0x3f4cc3),
            rgb(0xa9281e),
            rgb(0x719300),
            rgb(0x146b6b),
            rgb(0x105fd3),
            rgb(0x2f7ec4),
            rgb(0x7b2eb3),
            rgb(0x1763c6),
            rgb(0x6e7278),
            rgb(0xa83892),
            rgb(0x7a333a),
            rgb(0x2496a6),
        ],
    },
    Around {
        good: rgb(0x62d6a0),
        careful: rgb(0xf2bd6b),
        wrong: rgb(0xf38181),
        focus: rgb(0xffffff),
        sources: [
            rgb(0x50bf49),
            rgb(0x49e2ff),
            rgb(0xae91db),
            rgb(0x93c3fe),
            rgb(0x1babfd),
            rgb(0xfea2b8),
            rgb(0x97c4fe),
            rgb(0xa9ba7f),
            rgb(0xf2ca43),
            rgb(0xfabfa1),
            rgb(0xdc9025),
            rgb(0x7e95fe),
            rgb(0xfa7463),
            rgb(0xb2dd46),
            rgb(0x53b3b4),
            rgb(0x77abff),
            rgb(0x92c6fa),
            rgb(0xbe76fe),
            rgb(0x6da9fe),
            rgb(0xb4b8be),
            rgb(0xc04aa6),
            rgb(0xc8787d),
            rgb(0x3fd1b0),
        ],
    },
];

fn luminance(colour: Rgb) -> f64 {
    let linear = |c: u8| match c as f64 / 255.0 {
        c if c <= 0.03928 => c / 12.92,
        c => ((c + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * linear(colour[0]) + 0.7152 * linear(colour[1]) + 0.0722 * linear(colour[2])
}

/// How far two colours stand apart, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// One colour laid over another at so much of its strength.
fn over(top: Rgb, under: Rgb, strength: f64) -> Rgb {
    [0, 1, 2].map(|at| (top[at] as f64 * strength + under[at] as f64 * (1.0 - strength)).round() as u8)
}

/// A colour made brighter, or darker, by so much, as Slint does it for a button under the
/// pointer and one that is pressed (what is brighter than there is stays at the brightest).
fn brighter(colour: Rgb, by: f64) -> Rgb {
    colour.map(|c| (f64::from(c) * (1.0 + by)).round().min(255.0) as u8)
}

fn darker(colour: Rgb, by: f64) -> Rgb {
    colour.map(|c| (f64::from(c) / (1.0 + by)).round() as u8)
}

/// Words, and what is not words, need this much.
const WORDS: f64 = 4.5;
const SHAPES: f64 = 3.0;

/// Every pair that is too close, as (what, on what, how far, how far it should be).
fn too_close(colours: &Colours, around: &Around) -> Vec<(String, String, f64, f64)> {
    let mut found = Vec::new();
    let mut ask = |what: &str, on: &str, a: Rgb, b: Rgb, least: f64| {
        let far = contrast(a, b);
        if far < least {
            found.push((what.to_string(), on.to_string(), far, least));
        }
    };
    let grounds = [("page", colours.page), ("card", colours.card), ("raised", colours.raised)];
    let words = [
        ("text", colours.text),
        ("quiet-text", colours.quiet_text),
        ("accent", colours.accent),
        ("Crumpet Market's green for what is good", around.good),
        ("Crumpet Market's brown for a warning", around.careful),
        ("Crumpet Market's red for what is wrong", around.wrong),
    ];
    for (what, colour) in words {
        for (at, (on, ground)) in grounds.into_iter().enumerate() {
            ask(what, on, colour, ground, WORDS);
            // A chip is its own colour over the page, faintly, with its words on that.
            if at < 2 {
                ask(what, &format!("its own chip on {on}"), colour, over(colour, ground, 0.14), WORDS);
            }
        }
    }
    ask("on-accent", "accent", colours.on_accent, colours.accent, WORDS);
    for (on, ground) in [
        ("accent under the pointer, which is lighter", brighter(colours.accent, 0.08)),
        ("accent while pressed, which is darker", darker(colours.accent, 0.15)),
    ] {
        ask("on-accent", on, colours.on_accent, ground, WORDS);
    }
    // A running download fills its bar with the accent, and its words stay on it.
    for (on, ground) in &grounds[1..] {
        ask("text", &format!("a filled bar on {on}"), colours.text, over(colours.accent, *ground, 0.32), WORDS);
    }
    // An app's maker is named over its picture, which may be of any colour.
    for (on, art) in [("a white picture", [255; 3]), ("a black picture", [0; 3])] {
        ask("quiet-text", &format!("page over {on}"), colours.quiet_text, over(colours.page, art, 0.84), WORDS);
    }
    for (on, ground) in grounds {
        ask("outline", on, colours.outline, ground, SHAPES);
    }
    for (on, ground) in &grounds[..2] {
        ask("Crumpet Market's focus ring", on, around.focus, *ground, SHAPES);
        for source in around.sources {
            ask("a source's own colour", on, source, *ground, SHAPES);
            ask("text", &format!("a source's chip on {on}"), colours.text, over(source, *ground, 0.2), WORDS);
        }
    }
    found
}

/// A colour as `#1e2a38`.
fn colour(text: &str) -> Option<Rgb> {
    let hex = text.trim().strip_prefix('#').filter(|hex| hex.len() == 6 && hex.is_ascii())?;
    u32::from_str_radix(hex, 16).ok().filter(|_| hex.chars().all(|c| c.is_ascii_hexdigit())).map(rgb)
}

/// Why a theme isn't used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A colour is missing, or is written as something else.
    Unreadable,
    HardToRead,
}

fn side(file: &Value, name: &str) -> std::result::Result<Option<Colours>, String> {
    let Some(given) = file.get(name).filter(|given| !given.is_null()) else { return Ok(None) };
    let mut all = [Rgb::default(); 9];
    for (at, of) in NAMES.iter().enumerate() {
        let text = given[*of].as_str().ok_or_else(|| format!("{name}: there is no \"{of}\""))?;
        all[at] = colour(text).ok_or_else(|| format!("{name}: \"{of}\" is not a colour such as #1e2a38"))?;
    }
    Ok(Some(Colours::of(all)))
}

fn both(file: &Value) -> std::result::Result<Theme, String> {
    let theme = Theme { light: side(file, "light")?, dark: side(file, "dark")? };
    match theme {
        Theme { light: None, dark: None } => Err("it has neither \"light\" nor \"dark\" colours".into()),
        _ => Ok(theme),
    }
}

impl Theme {
    fn sides(&self) -> Vec<(&'static str, Colours, &'static Around)> {
        let [light, dark] = &AROUND;
        let both = [("light", self.light, light), ("dark", self.dark, dark)];
        both.into_iter().filter_map(|(name, side, around)| Some((name, side?, around))).collect()
    }

    /// Read from a plugin's file, or from [`Theme::written`].
    pub fn read(file: &Value) -> std::result::Result<Theme, Refused> {
        let theme = both(file).map_err(|_| Refused::Unreadable)?;
        match theme.sides().iter().all(|(_, side, around)| too_close(side, around).is_empty()) {
            true => Ok(theme),
            false => Err(Refused::HardToRead),
        }
    }

    /// As it is kept, and as a plugin's file has it.
    pub fn written(&self) -> Value {
        let mut file = serde_json::Map::new();
        for (name, side, _) in self.sides() {
            let hex = |[r, g, b]: Rgb| Value::from(format!("#{r:02x}{g:02x}{b:02x}"));
            let all = NAMES.iter().zip(side.all()).map(|(of, colour)| (of.to_string(), hex(colour)));
            file.insert(name.into(), Value::Object(all.collect()));
        }
        Value::Object(file)
    }
}

/// What is wrong with a theme, for whoever is making it: each pair of colours that is too
/// close, the worst first.
pub fn problems(file: &Value) -> Vec<String> {
    let theme = match both(file) {
        Ok(theme) => theme,
        Err(why) => return vec![why],
    };
    let mut found = Vec::new();
    for (name, side, around) in theme.sides() {
        let mut close = too_close(&side, around);
        close.sort_by(|a, b| (a.2 / a.3).total_cmp(&(b.2 / b.3)));
        // (Said once of each two, however many sources there are.)
        let mut said = std::collections::HashSet::new();
        close.retain(|(what, on, _, _)| said.insert((what.clone(), on.clone())));
        found.extend(close.into_iter().map(|(what, on, far, least)| {
            format!("{name}: {what} on {on} is {far:.2} to 1, and has to be {least} to 1")
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Crumpet Kit's own colours, which are what a theme starts from.
    fn own() -> Value {
        json!({
            "light": { "page": "#f4f5f8", "card": "#ffffff", "raised": "#e9ecf2", "line": "#d9dde6",
                       "outline": "#7a8194", "text": "#151821", "quiet-text": "#4a5263",
                       "accent": "#30539a", "on-accent": "#ffffff" },
            "dark": { "page": "#0e1014", "card": "#161920", "raised": "#1e222b", "line": "#282d38",
                      "outline": "#6e7689", "text": "#eceef3", "quiet-text": "#98a1b3",
                      "accent": "#86b1ff", "on-accent": "#0a1022" },
        })
    }

    #[test]
    fn the_colours_there_are_now_pass_and_come_back_as_they_went() {
        assert_eq!(problems(&own()), [""; 0]);
        let theme = Theme::read(&own()).unwrap();
        assert_eq!(theme.written(), own());
        assert_eq!(theme.light.unwrap().page, [0xf4, 0xf5, 0xf8]);
    }

    #[test]
    fn one_side_is_enough_and_none_is_not() {
        let mut one = own();
        one["light"] = Value::Null;
        let theme = Theme::read(&one).unwrap();
        assert!(theme.light.is_none() && theme.dark.is_some());
        assert_eq!(Theme::read(&json!({})), Err(Refused::Unreadable));
    }

    #[test]
    fn a_theme_that_is_hard_to_read_is_refused_and_its_maker_told_where() {
        let with = |side: &str, name: &str, colour: &str| {
            let mut file = own();
            file[side][name] = colour.into();
            file
        };
        for (side, name, colour) in [
            ("light", "quiet-text", "#8a92a3"),
            ("light", "on-accent", "#7090d0"),
            ("light", "outline", "#d0d4dd"),
            ("dark", "accent", "#30539a"),
            // The client's own warnings have to be read on it too.
            ("dark", "page", "#6a5a10"),
            // Light and dark mixed up.
            ("light", "page", "#0e1014"),
        ] {
            let file = with(side, name, colour);
            assert_eq!(Theme::read(&file), Err(Refused::HardToRead), "{side} {name}");
            assert!(problems(&file)[0].starts_with(side), "{:?}", problems(&file));
        }
        for odd in ["red", "#fff", "#12345g", "#+12345", "", "#1234567", "url(x)"] {
            assert_eq!(Theme::read(&with("dark", "card", odd)), Err(Refused::Unreadable), "{odd}");
        }
    }

    /// Every pair that is measured, each just on the wrong side of what it needs.
    #[test]
    fn each_pair_is_measured_by_what_it_needs() {
        let grey = |n: u8| format!("#{n:02x}{n:02x}{n:02x}");
        // Of the greys, from the unreadable end, the last that is still refused for this pair.
        let edge = |side: &str, name: &str, pair: &str, up: bool| {
            let found = |n: u8| {
                let mut file = own();
                file[side][name] = grey(n).into();
                problems(&file).into_iter().find(|line| line.starts_with(&format!("{side}: {pair} is ")))
            };
            let all: Vec<Option<String>> = (0..=255u8).map(|n| found(if up { n } else { 255 - n })).collect();
            let last = all.iter().rposition(Option::is_some).unwrap_or_else(|| panic!("{side}: {pair} is not asked"));
            let line = all[last].clone().unwrap();
            let far: f64 = line.split(" is ").last().unwrap().split(' ').next().unwrap().parse().unwrap();
            assert!(last < 255 || !up, "{pair} is refused whatever it is");
            far
        };
        let words = 4.2..=4.5;
        let shapes = 2.8..=3.0;
        // Lighter and lighter words on dark grounds.
        for (name, pair) in [
            ("text", "text on page"),
            ("text", "text on card"),
            ("text", "text on raised"),
            ("text", "text on a filled bar on card"),
            ("text", "text on a filled bar on raised"),
            ("text", "text on a source's chip on page"),
            ("text", "text on a source's chip on card"),
            ("quiet-text", "quiet-text on page"),
            ("quiet-text", "quiet-text on raised"),
            ("quiet-text", "quiet-text on its own chip on card"),
            ("quiet-text", "quiet-text on page over a white picture"),
            ("accent", "accent on card"),
            ("accent", "on-accent on accent"),
            ("accent", "on-accent on accent while pressed, which is darker"),
        ] {
            let far = edge("dark", name, pair, true);
            assert!(words.contains(&far), "{pair}: {far}");
        }
        // And darker and darker ones on light grounds.
        for (name, pair) in [
            ("text", "text on card"),
            ("quiet-text", "quiet-text on page"),
            ("quiet-text", "quiet-text on page over a black picture"),
            ("accent", "on-accent on accent under the pointer, which is lighter"),
        ] {
            let far = edge("light", name, pair, false);
            assert!(words.contains(&far), "{pair}: {far}");
        }
        for (side, up) in [("dark", true), ("light", false)] {
            for on in ["page", "card", "raised"] {
                let far = edge(side, "outline", &format!("outline on {on}"), up);
                assert!(shapes.contains(&far), "{side} outline on {on}: {far}");
            }
        }
        // What stays the client's own is measured on each ground a theme gives.
        for (name, pair, least) in [
            ("page", "Crumpet Market's red for what is wrong on page", &words),
            ("card", "Crumpet Market's red for what is wrong on card", &words),
            ("raised", "Crumpet Market's red for what is wrong on raised", &words),
            ("raised", "Crumpet Market's green for what is good on raised", &words),
            ("raised", "Crumpet Market's brown for a warning on raised", &words),
            ("page", "Crumpet Market's red for what is wrong on its own chip on page", &words),
            ("page", "a source's own colour on page", &shapes),
            ("card", "a source's own colour on card", &shapes),
            ("page", "Crumpet Market's focus ring on page", &shapes),
        ] {
            // (From a white ground down to one dark enough.)
            let mut nearest = 0.0f64;
            for n in 0..=255u8 {
                let mut file = own();
                file["dark"][name] = grey(n).into();
                for line in problems(&file).iter().filter(|line| line.starts_with(&format!("dark: {pair} is "))) {
                    nearest =
                        nearest.max(line.split(" is ").last().unwrap().split(' ').next().unwrap().parse().unwrap());
                }
            }
            assert!(least.contains(&nearest), "{pair}: {nearest}");
        }
    }

    /// As Slint makes them, which is how they are drawn (its `Color::brighter` and `darker`).
    #[test]
    fn a_button_under_the_pointer_is_measured_as_it_is_drawn() {
        assert_eq!(brighter([100, 50, 250], 0.08), [108, 54, 255]);
        assert_eq!(darker([115, 230, 0], 0.15), [100, 200, 0]);
        // Fine as it is, and not while the pointer is on it.
        let mut file = own();
        file["light"]["accent"] = "#747474".into();
        let found = problems(&file);
        let of = |pair: &str| found.iter().any(|line| line.starts_with(&format!("light: on-accent on {pair} is ")));
        assert!(!of("accent") && of("accent under the pointer, which is lighter"), "{found:?}");
    }

    #[test]
    fn the_worst_is_said_first() {
        let mut file = own();
        file["dark"]["quiet-text"] = "#606060".into();
        file["dark"]["outline"] = "#101010".into();
        let far = |line: &String| -> f64 {
            let numbers: Vec<f64> = line.split(' ').filter_map(|word| word.parse().ok()).collect();
            numbers[0] / numbers[numbers.len() - 2]
        };
        let all: Vec<f64> = problems(&file).iter().map(far).collect();
        assert!(all.len() > 3 && all.windows(2).all(|two| two[0] <= two[1] + 0.01), "{all:?}");
    }
}
