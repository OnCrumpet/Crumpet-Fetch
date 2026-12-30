//! Which of two processors or graphics cards is the faster, as far as their makers' own
//! numbering says so for certain: a newer generation of the same or a higher tier is at
//! least as fast. Everything it does not settle (two makers, a newer but lower model, a
//! laptop's chip against a desktop's near it) is left unsaid. No benchmark is used, and
//! where the numbering is known to mislead, the tier here is set so that nothing is said.

/// A graphics card with its own memory (or Apple's chip), read from a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Card {
    pub maker: Maker,
    /// Counted up from the maker's oldest, a step for each generation.
    generation: i32,
    /// Its place within the generation, higher is faster: the number (60 of a 3060), then
    /// what is put after it (Ti, SUPER, XT).
    tier: (u32, i32),
    /// A laptop's, by its name: slower than the desktop's of the same number.
    pub laptop: bool,
    /// The memory its name gives, in bytes, where it does ("GTX 1060 6GB").
    pub memory: Option<u64>,
    /// GeForce GT and the like, whose numbers were often given to older chips.
    loose: bool,
    /// Of an AMD card from before the RX 5000, whose tiers above hold several cards each:
    /// which way of numbering it is of, and its number there (870 of an HD 5870).
    old: Option<(char, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    Nvidia,
    Amd,
    Intel,
    Apple,
}

/// What a text is cut into: a run of letters, a number, or something between two names.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Word(String),
    Number(String),
    /// A comma, a slash, a bracket, "or", "and".
    Between,
}

/// "RTX3060Ti / RX 480" as its pieces. Small letters, and without (R) and (TM). Says of
/// each whether it is written right after the one before ("980M", not "980 M").
fn pieces(text: &str) -> Vec<(Piece, bool)> {
    let mut text = text.to_lowercase();
    for mark in ["(r)", "(tm)", "(c)", "®", "™"] {
        text = text.replace(mark, " ");
    }
    let mut out: Vec<(Piece, bool)> = Vec::new();
    let mut now = String::new();
    let mut joined = false;
    let end = |out: &mut Vec<(Piece, bool)>, now: &mut String, joined: bool| {
        let said = std::mem::take(now);
        match said.as_str() {
            "" => {}
            "or" | "and" => out.push((Piece::Between, false)),
            _ if said.starts_with(|c: char| c.is_ascii_digit()) => out.push((Piece::Number(said), joined)),
            _ => out.push((Piece::Word(said), joined)),
        }
    };
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        // (The point of "2.0", not one that ends a sentence.)
        let point = c == '.'
            && now.starts_with(|c: char| c.is_ascii_digit())
            && rest.peek().is_some_and(|next| next.is_ascii_digit());
        let digit = c.is_ascii_digit() || point;
        if !digit && !c.is_alphabetic() {
            end(&mut out, &mut now, joined);
            joined = false;
            if matches!(c, '/' | ',' | '|' | ';' | '(' | ')' | '[' | ']' | '\n') {
                out.push((Piece::Between, false));
            }
            continue;
        }
        if now.chars().last().is_some_and(|before| before.is_alphabetic() == digit) {
            end(&mut out, &mut now, joined);
            joined = true;
        }
        now.push(c);
    }
    end(&mut out, &mut now, joined);
    out
}

/// The graphics cards a text names, in its order: "Nvidia 2060 Super / RX 5700 XT".
/// What it does not know (a workstation's card, one built into a processor) is left out.
pub fn cards(text: &str) -> Vec<Card> {
    #[derive(Clone, Copy, PartialEq)]
    enum Line {
        GeForce,
        Gt,
        Rx,
        /// An R that a 5, 7 or 9 has to follow (and not an "R350", a chip's own name).
        R,
        R9,
        Vega,
        Hd,
        Arc(u32),
        Apple,
    }
    let pieces = pieces(text);
    // (AMD and NVIDIA have called chips of theirs M9 and M11 too.)
    let apple = pieces.iter().any(|(piece, _)| *piece == Piece::Word("apple".into()));
    let mut found: Vec<Card> = Vec::new();
    let mut line: Option<Line> = None;
    // The last piece belonged to a card's name: what says more of it is still its own.
    let mut open = false;
    // As much, with a bracket or a comma since: "GTX 1060 (6 GB)".
    let mut near = false;
    // What was named last is Intel's, whose "HD 4000" is no Radeon HD.
    let mut intel = false;
    let mut n = 0;
    while n < pieces.len() {
        let (piece, joined) = &pieces[n];
        n += 1;
        match piece {
            Piece::Between => open = false,
            Piece::Word(word) => {
                let word = word.as_str();
                // What follows a card's number.
                if let Some(card) = found.last_mut() {
                    let max_q =
                        word == "max" && pieces.get(n).is_some_and(|(next, _)| *next == Piece::Word("q".into()));
                    let laptop = max_q
                        || matches!(word, "laptop" | "mobile" | "notebook")
                        || (*joined
                            && open
                            && matches!((card.maker, word), (Maker::Nvidia | Maker::Amd, "m") | (Maker::Amd, "s")));
                    if laptop {
                        card.laptop = true;
                        continue;
                    }
                    let more = match (card.maker, word) {
                        (Maker::Nvidia, "super") => Some(1),
                        (Maker::Nvidia, "ti") => Some(2),
                        (Maker::Amd, "x") => Some(1),
                        // (The one card with a GRE below the plain one.)
                        (Maker::Amd, "gre") => Some(if card.tier.0 == 70 && card.generation == 15 { -1 } else { 1 }),
                        (Maker::Amd, "xt") => Some(2),
                        (Maker::Amd, "xtx") => Some(3),
                        (Maker::Apple, "pro") => Some(1),
                        (Maker::Apple, "max") => Some(2),
                        (Maker::Apple, "ultra") => Some(3),
                        _ => None,
                    };
                    if let Some(more) = more.filter(|_| open) {
                        card.tier.1 += more;
                        continue;
                    }
                    let filler =
                        matches!(word, "gt" | "gts" | "gtx" | "gs" | "oem" | "q" | "series" | "gpu" | "graphics");
                    if open && filler && !matches!(pieces.get(n), Some((Piece::Number(_), _))) {
                        continue;
                    }
                }
                (open, near) = (false, false);
                match word {
                    "intel" => intel = true,
                    "amd" | "ati" | "radeon" | "nvidia" => intel = false,
                    _ => {}
                }
                line = match word {
                    "nvidia" | "geforce" | "gtx" | "rtx" => Some(Line::GeForce),
                    "gt" => Some(Line::Gt),
                    "rx" => Some(Line::Rx),
                    "r" => Some(Line::R),
                    "vega" => Some(Line::Vega),
                    "hd" if !intel => Some(Line::Hd),
                    // (Followed by a letter and a number: "Arc A380".)
                    "arc" => Some(Line::Arc(0)),
                    "a" if matches!(line, Some(Line::Arc(_))) => Some(Line::Arc(1)),
                    "b" if matches!(line, Some(Line::Arc(_))) => Some(Line::Arc(2)),
                    "m" if apple => Some(Line::Apple),
                    _ => None,
                };
            }
            Piece::Number(number) => {
                let unit = match pieces.get(n) {
                    Some((Piece::Word(unit), joined)) => Some((unit.as_str(), *joined)),
                    _ => None,
                };
                // The size of its memory: "GTX 1060 6GB".
                if let Some(("gb", _)) = unit {
                    n += 1;
                    if let Some(card) = found.last_mut().filter(|_| near) {
                        card.memory = number.parse::<f64>().ok().filter(|gb| *gb < 1024.0).map(|gb| (gb * GIB) as u64);
                    }
                    (open, near) = (false, false);
                    continue;
                }
                // A picture's height or a clock: "1080p".
                if matches!(unit, Some(("p" | "hz" | "mhz" | "ghz" | "mb" | "fps" | "k", true))) {
                    (open, near, line) = (false, false, None);
                    continue;
                }
                // "R9 280": the 9 is of the line's name.
                if line == Some(Line::R) && matches!(number.as_str(), "5" | "7" | "9") && *joined {
                    (open, near, line) = (false, false, Some(Line::R9));
                    continue;
                }
                let read = number.parse::<u32>().ok().zip(line).and_then(|(number, line)| match line {
                    Line::GeForce => geforce(number).map(|it| (Maker::Nvidia, it, false)),
                    Line::Gt => geforce(number).map(|it| (Maker::Nvidia, it, true)),
                    Line::Rx => radeon_rx(number).map(|it| (Maker::Amd, it, false)),
                    Line::R9 => radeon_r9(number).map(|it| (Maker::Amd, it, false)),
                    Line::Vega => matches!(number, 56 | 64).then_some((Maker::Amd, (11, number + 3), false)),
                    Line::Hd => radeon_hd(number).map(|it| (Maker::Amd, it, false)),
                    Line::Arc(letter @ 1..) if (300..800).contains(&number) => {
                        Some((Maker::Intel, (letter as i32, number / 10), false))
                    }
                    Line::Apple if *joined && (1..20).contains(&number) => {
                        Some((Maker::Apple, (number as i32, 0), false))
                    }
                    _ => None,
                });
                open = read.is_some();
                near = open;
                if let Some((maker, (generation, tier), loose)) = read {
                    let of = number.parse::<u32>().unwrap_or_default();
                    let old = match line {
                        Some(Line::Hd) => Some(('h', of % 1000)),
                        Some(Line::R9) => Some(('r', of % 100)),
                        Some(Line::Rx) if of < 1000 => Some(('x', of % 100)),
                        _ => None,
                    };
                    found.push(Card { maker, generation, tier: (tier, 0), laptop: false, memory: None, loose, old });
                } else {
                    line = None;
                }
            }
        }
    }
    found
}

const GIB: f64 = 1_073_741_824.0;

/// (generation, tier) of a GeForce's number.
fn geforce(number: u32) -> Option<(i32, u32)> {
    let (front, tier) = (number / 100, number % 100);
    let whole = (10..=95).contains(&tier) && tier % 5 == 0;
    match (front, tier) {
        // 6600 to 9800, before "GTX" came in front: 8600 is the 60 of its time.
        (60..=99, 0) => Some((front as i32 / 10 - 5, front % 10 * 10)),
        (2..=9, _) if whole => Some((front as i32 + 3, tier)),
        (10, _) if whole => Some((13, tier)),
        (16, _) if whole => Some((14, tier)),
        (20 | 30 | 40 | 50, _) if whole => Some((front as i32 / 10 + 13, tier)),
        _ => None,
    }
}

/// Of a Radeon RX's number. The three-digit ones are on another scale than what came
/// after: AMD put the RX 5500 where the RX 480 and 580 had been, and the RX 6500 XT and
/// 6400 do less than their numbers say.
fn radeon_rx(number: u32) -> Option<(i32, u32)> {
    let tier = number % 1000 / 10;
    Some(match (number, number / 1000) {
        (6400, _) => (13, 35),
        (6500, _) => (13, 45),
        (400..=599, _) => {
            let tier = match number % 100 {
                50 | 60 => 35,
                70 => 52,
                80 => 55,
                90 => 57,
                _ => return None,
            };
            (number as i32 / 100 + 5, tier)
        }
        (_, front @ 5..=7) if (30..=99).contains(&tier) && number.is_multiple_of(50) => (front as i32 + 7, tier),
        (9040..=9099, _) if number.is_multiple_of(10) => (15, number % 100),
        _ => return None,
    })
}

/// Of a Radeon R5, R7 or R9, on the RX's scale.
fn radeon_r9(number: u32) -> Option<(i32, u32)> {
    let tier = match number % 100 {
        30 | 40 => 15,
        50 | 60 => 30,
        70 => 42,
        80 | 85 => 48,
        90 => 60,
        _ => return None,
    };
    matches!(number / 100, 2 | 3).then_some((number as i32 / 100 + 5, tier))
}

/// Of a Radeon HD, on the RX's scale. (Not Intel's HD Graphics: its numbers of four
/// digits are taken out by the words around them, "Intel HD".)
fn radeon_hd(number: u32) -> Option<(i32, u32)> {
    let (front, hundreds) = (number / 1000, number / 100 % 10);
    let tier = match (front, hundreds) {
        (7, 9) => 48,
        (7, 8) => 42,
        (7, 7) => 30,
        (5 | 6, 8 | 9) => 40,
        (2..=7, _) => 20,
        _ => return None,
    };
    (number < 8000 && number.is_multiple_of(10)).then_some((front as i32 - 1, tier))
}

impl Card {
    /// Made since about 2010, and so able to do what DirectX 11 and OpenGL 4 ask of one.
    pub fn does_directx_11(&self) -> bool {
        match self.maker {
            Maker::Nvidia => self.generation >= 7,
            Maker::Amd => self.generation >= 4,
            Maker::Intel | Maker::Apple => true,
        }
    }
}

/// The same model, whatever memory either has.
fn same_card(a: &Card, b: &Card) -> bool {
    a.generation == b.generation && a.tier == b.tier && a.old == b.old
}

/// Is `a` certainly at least as fast as `b`? (Two of one maker; memory is not looked at.)
fn card_at_least(a: &Card, b: &Card) -> bool {
    if a.maker != b.maker {
        return false;
    }
    let newer = a.generation - b.generation;
    let same = same_card(a, b);
    // A laptop's can be a good deal slower than its number: two generations make up for it
    // (four before the GTX 10s: a 960M is behind a GTX 660; and no number of them for an old
    // Radeon's).
    let made_up = match a.maker {
        Maker::Nvidia if a.generation < 13 => newer >= 4,
        _ => newer >= 2 && a.old.is_none(),
    };
    // Against another laptop's, or a desktop's below it, it stands as the desktop's does
    // only where both are the same.
    if a.laptop && !(same && b.laptop) && !made_up {
        return false;
    }
    if same {
        return true;
    }
    if a.loose || b.loose {
        return b.loose && !a.loose && newer >= 1 && a.tier >= b.tier;
    }
    if let (Some(one), Some(other)) = (a.old, b.old) {
        return old_radeon_at_least(a, one, b, other);
    }
    // Six generations are more than ten years: any of today's from the 50 up is faster
    // than the best of then.
    let long_ago = a.maker == Maker::Nvidia && newer >= 6 && a.tier.0 >= 50;
    (newer >= 0 && a.tier >= b.tier) || long_ago
}

/// Is an old Radeon certainly at least as fast as another?
fn old_radeon_at_least(a: &Card, (way, number): (char, u32), b: &Card, (other, least): (char, u32)) -> bool {
    let (slowest, _) = old_radeon_speed(a, way, number);
    let (_, fastest) = old_radeon_speed(b, other, least);
    // By their numbers, where they are one chip or two of one family, however close: an
    // RX 580 and an RX 480, an R9 390 and an R9 290, an HD 7870 and an HD 7850. (Not an R9 285
    // and an R9 280X, nor an R7 370, which is slower than an R9 270.)
    let family = way == other && slowest > 0 && least > 0 && (way, number) != ('r', 85);
    let again = a.generation > b.generation
        && match way {
            'x' => number >= least,
            'r' => number == least && number >= 80,
            // (An HD 6770 is an HD 5770.)
            _ => (number, least, b.generation) == (770, 770, 4),
        };
    let sibling = a.generation == b.generation && number >= least;
    (family && (again || sibling) && (number, a.tier.1) >= (least, b.tier.1)) || slowest >= fastest
}

/// How fast an old Radeon is in games, at the least and at the most, where an HD 7770 is
/// 100. From what is generally known of these cards, not measured: so each is taken for
/// eight in a hundred slower or faster, and one of which only the series is told for all of it
/// ("Radeon HD 7900 Series", as Windows has it).
fn old_radeon_speed(card: &Card, way: char, number: u32) -> (u32, u32) {
    const UNKNOWN: (u32, u32) = (0, 1000);
    let suffix = card.tier.1 > 0;
    let (slowest, fastest) = match (way, card.generation, number) {
        ('h', 6, 700) => (75, 130),
        ('h', 6, 750) => (75, 75),
        ('h', 6, 770) => (100, 100),
        ('h', 6, 790) => (130, 130),
        ('h', 6, 800) => (165, 200),
        ('h', 6, 850) => (165, 165),
        ('h', 6, 870) => (200, 200),
        ('h', 6, 900) => (235, 290),
        ('h', 6, 950) => (235, 235),
        ('h', 6, 970) => (290, 290),
        ('h', 5, 700) => (70, 95),
        ('h', 5, 750) => (70, 70),
        ('h', 5, 770) => (85, 85),
        ('h', 5, 790) => (95, 95),
        ('h', 5, 800) => (125, 145),
        ('h', 5, 850) => (125, 125),
        ('h', 5, 870) => (145, 145),
        ('h', 5, 900) => (145, 185),
        ('h', 5, 950) => (165, 165),
        ('h', 5, 970) => (185, 185),
        ('h', 4, 700) => (70, 85),
        ('h', 4, 750) => (70, 70),
        ('h', 4, 770) => (85, 85),
        ('h', 4, 800) => (105, 150),
        ('h', 4, 830) => (105, 105),
        ('h', 4, 850) => (130, 130),
        ('h', 4, 870) => (150, 150),
        ('h', 3, 700) => (50, 65),
        ('h', 3, 770) => (65, 65),
        ('h', 3, 800) => (60, 105),
        ('h', 3, 830) => (60, 60),
        ('h', 3, 850) => (75, 75),
        ('h', 3, 870) => (90, 90),
        ('h', 3, 890) => (105, 105),
        // The small ones, and all that came before.
        ('h', 3..=6, 600..700) => (30, 65),
        ('h', 3..=6, 300..600) => (5, 50),
        ('h', ..3, 1..) => (5, 50),
        ('r', _, 30 | 40) => (10, 45),
        ('r', _, 50) if suffix => (100, 100),
        ('r', _, 50) => (35, 60),
        ('r', 7, 60) if suffix => (140, 140),
        ('r', _, 60) => (115, 125),
        ('r', _, 70) if card.generation == 8 => (180, 180),
        ('r', _, 70) if suffix => (210, 210),
        ('r', _, 70) => (195, 195),
        ('r', 7, 80) if suffix => (300, 300),
        ('r', 7, 80) => (250, 250),
        ('r', _, 80 | 85) => (265, 290),
        ('r', _, 90) => (370, 420),
        ('x', _, 50) => (90, 110),
        ('x', _, 60) => (155, 190),
        ('x', _, 70) => (340, 360),
        ('x', _, 80 | 90) => (380, 430),
        // (Two chips on one card, which few games use, and "HD 7000 series".)
        _ => return UNKNOWN,
    };
    (slowest * 92 / 100, fastest * 108 / 100)
}

/// Whether this card does what is asked of it. `None` where the numbers do not say.
pub fn card_does(here: &Card, asked: &Card) -> Option<bool> {
    if card_at_least(here, asked) {
        return Some(true);
    }
    // (What is asked is the slower of the two in a laptop: then nothing is certain. Nor
    // where only the laptop's name sets them apart.)
    // Nor is a card "not enough" for being a little behind: an RX 480 beside the RX 580 it
    // became, a 1660 SUPER beside a 1660 Ti. It takes two generations, or a real step down.
    let step = match asked.maker {
        Maker::Apple => asked.tier.1 > here.tier.1,
        _ => asked.tier.0 >= here.tier.0 + 10,
    };
    let newer = asked.generation - here.generation;
    // (From a GTX 960 to a 1060 was as far as two generations are elsewhere; not from a 950
    // to a 1050.)
    let leap = asked.maker == Maker::Nvidia && asked.generation == 13 && asked.tier.0 >= 60;
    let behind = match (here.old, asked.old) {
        (Some((way, number)), Some((other, wanted))) => {
            // (A tenth more than what the two could be off by.)
            old_radeon_speed(asked, other, wanted).0 * 10 >= old_radeon_speed(here, way, number).1 * 11
        }
        _ => newer >= 2 || step || (newer == 1 && asked.old.is_none() && (leap || asked.tier > here.tier)),
    };
    (!asked.laptop && behind && !same_card(here, asked) && card_at_least(asked, here)).then_some(false)
}

/// A processor, read from a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Processor {
    pub maker: Maker,
    generation: i32,
    /// 3, 5, 7 or 9 (i5, Ryzen 5); 0 to 3 for Apple's plain, Pro, Max and Ultra.
    tier: u32,
    /// The rest of its number: 700 of a 12700.
    number: u32,
    build: Build,
    /// With the large cache AMD sells for games (X3D).
    cache: bool,
    /// Sold as the faster of two with the same number (K, X).
    fast: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Build {
    Desktop,
    /// A fast laptop's, or a desktop's cut down (a Ryzen G).
    Less,
    /// A thin laptop's, whose number says little of its speed.
    Thin,
}

/// The processors a text names: "Intel I5 4690 / AMD FX 8350".
pub fn processors(text: &str) -> Vec<Processor> {
    let pieces: Vec<Piece> = pieces(text).into_iter().map(|(piece, _)| piece).collect();
    let word = |n: usize| match pieces.get(n) {
        Some(Piece::Word(word)) => word.as_str(),
        _ => "",
    };
    let number = |n: usize| match pieces.get(n) {
        Some(Piece::Number(number)) => number.parse::<u32>().ok(),
        _ => None,
    };
    let mut found = Vec::new();
    for n in 0..pieces.len() {
        let tier = number(n + 1).filter(|tier| matches!(tier, 3 | 5 | 7 | 9));
        // Past "PRO" and "CPU": "Ryzen 5 PRO 3600", "Core(TM) i5 CPU 750".
        let at = if matches!(word(n + 2), "pro" | "cpu") { n + 3 } else { n + 2 };
        match (word(n), tier, number(at)) {
            ("i", Some(tier), Some(model)) => found.extend(core_i(tier, model, word(at + 1), number(at + 2))),
            // (Core Ultra's own numbering, of which only the desktop's follows on.)
            ("ultra", Some(tier), Some(model @ 200..=299)) => {
                let build = if matches!(word(at + 1), "" | "k" | "kf" | "f") { Build::Desktop } else { Build::Thin };
                let fast = word(at + 1).starts_with('k');
                found.push(Processor {
                    maker: Maker::Intel,
                    generation: 15,
                    tier,
                    number: model - 200,
                    build,
                    cache: false,
                    fast,
                });
            }
            ("ryzen" | "r", Some(tier), Some(model @ 1000..=9999)) => {
                let after = word(at + 1);
                let cache = after == "x" && number(at + 2) == Some(3) && word(at + 3) == "d";
                let build = match after {
                    "g" | "ge" | "h" | "hs" | "hx" => Build::Less,
                    "u" | "e" | "c" => Build::Thin,
                    _ => Build::Desktop,
                };
                let (generation, number) = (model as i32 / 1000, model % 1000);
                // (The desktop's 8000s are laptop chips, with half the cache.)
                let build = if generation == 8 && build == Build::Desktop { Build::Less } else { build };
                let fast = after.starts_with('x');
                found.push(Processor { maker: Maker::Amd, generation, tier, number, build, cache, fast });
            }
            _ => {}
        }
        // AMD's FX, from before Ryzen: every Ryzen 5 is faster than any of them.
        if let ("fx", Some(model @ 4000..=9999)) = (word(n), number(n + 1)) {
            let (maker, build) = (Maker::Amd, Build::Desktop);
            found.push(Processor { maker, generation: -4, tier: 4, number: model, build, cache: false, fast: false });
        }
        // (Intel has had a "Core m3" as well.)
        let intel = n > 0 && word(n - 1) == "core";
        if let ("m", Some(generation @ 1..=19), false) = (word(n), number(n + 1), intel) {
            let tier = match word(n + 2) {
                "pro" => 1,
                "max" => 2,
                "ultra" => 3,
                _ => 0,
            };
            let (maker, build) = (Maker::Apple, Build::Desktop);
            found.push(Processor {
                maker,
                generation: generation as i32,
                tier,
                number: 0,
                build,
                cache: false,
                fast: false,
            });
        }
    }
    found
}

/// Intel's Core i3 to i9: "i5-2500K", "i7-12700H", "i5-1135G7".
fn core_i(tier: u32, model: u32, after: &str, more: Option<u32>) -> Option<Processor> {
    let (generation, number) = match model {
        100..=999 => (1, model),
        // (An anniversary's number, for a faster 8700K.)
        8086 => (8, 750),
        // A thin laptop's of the 10th and later: "1135G7", "1240P".
        1000..=1999 => (model / 100, model % 100),
        2000..=9999 => (model / 1000, model % 1000),
        10000..=14999 => (model / 1000, model % 1000),
        _ => return None,
    };
    let build = match after {
        _ if (1000..2000).contains(&model) || (after == "g" && more.is_some()) => Build::Thin,
        "h" | "hk" | "hq" | "hx" | "hf" | "mq" | "mx" | "qm" | "hs" | "t" | "x" | "xe" => Build::Less,
        "u" | "y" | "m" | "p" | "e" | "um" | "lm" | "te" => Build::Thin,
        _ => Build::Desktop,
    };
    let fast = after.starts_with('k');
    Some(Processor { maker: Maker::Intel, generation: generation as i32, tier, number, build, cache: false, fast })
}

/// Is `a` certainly at least as fast as `b`?
fn processor_at_least(a: &Processor, b: &Processor) -> bool {
    if a.maker != b.maker || a.tier < b.tier || a.generation < b.generation {
        return false;
    }
    let newer = a.generation - b.generation;
    if a.maker == Maker::Apple {
        return true;
    }
    if a == b {
        return true;
    }
    // The large cache is worth more to a game than a generation is.
    if b.cache && !a.cache {
        return false;
    }
    match a.build {
        Build::Thin => false,
        Build::Less => newer >= 4,
        // A lower number of the next generation can be the slower one (an i5-3330 beside an
        // i5-2500K), three generations on it no longer is.
        Build::Desktop if newer >= 3 || a.tier > b.tier => true,
        Build::Desktop => a.number > b.number || (a.number == b.number && (newer > 0 || a.fast >= b.fast)),
    }
}

/// Whether this processor does what is asked of it. `None` where the numbers do not say.
pub fn processor_does(here: &Processor, asked: &Processor) -> Option<bool> {
    if processor_at_least(here, asked) {
        return Some(true);
    }
    // (A 5600 beside a 5600X is a few in a hundred slower, and an i7-6700K is no slower than
    // an i7-7700: too close to call too weak. It takes generations, or a tier less as well.)
    let newer = asked.generation - here.generation;
    let behind = match (asked.maker, asked.tier.saturating_sub(here.tier)) {
        (Maker::Apple, _) => newer >= 2,
        (Maker::Intel, 0) => newer >= 3,
        (_, 0) => newer >= 2,
        // (An i5 and an i7 of one generation can be near each other, and a Ryzen 3 and a Ryzen
        // 5. An i3 was not near either from the second generation to the ninth.)
        (Maker::Intel, 1..=3) => newer >= 1 || (here.tier <= 3 && (2..=9).contains(&here.generation)),
        (_, 1..=3) => newer >= 1,
        _ => true,
    };
    (behind && asked.build == Build::Desktop && processor_at_least(asked, here)).then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(here: &str, asked: &str) -> Option<bool> {
        let (here_cards, asked_cards) = (cards(here), cards(asked));
        assert_eq!((here_cards.len(), asked_cards.len()), (1, 1), "{here} {here_cards:?}, {asked} {asked_cards:?}");
        card_does(&here_cards[0], &asked_cards[0])
    }

    fn processor(here: &str, asked: &str) -> Option<bool> {
        let (here_read, asked_read) = (processors(here), processors(asked));
        assert_eq!((here_read.len(), asked_read.len()), (1, 1), "{here} {here_read:?}, {asked} {asked_read:?}");
        processor_does(&here_read[0], &asked_read[0])
    }

    #[test]
    fn a_newer_card_of_the_same_tier_is_enough_and_an_older_one_is_not() {
        assert_eq!(card("NVIDIA GeForce RTX 3060", "GeForce GTX 1060 6GB"), Some(true));
        assert_eq!(card("NVIDIA GeForce GTX 1060 6GB", "GeForce RTX 2060 SUPER"), Some(false));
        assert_eq!(card("NVIDIA GeForce GTX 1050", "GTX 1060"), Some(false));
        assert_eq!(card("NVIDIA GeForce RTX 2070 SUPER", "Nvidia 2070"), Some(true));
        assert_eq!(card("NVIDIA GeForce RTX 4070 Ti SUPER", "RTX 4070 Ti"), Some(true));
        assert_eq!(card("AMD Radeon RX 6600 XT", "Radeon RX 580 8GB"), Some(true));
        assert_eq!(card("AMD Radeon RX 580", "RX 5700 XT"), Some(false));
        assert_eq!(card("AMD Radeon RX 7900 XTX", "RX 7900 XT"), Some(true));
        assert_eq!(card("AMD Radeon RX 6700 XT", "AMD RADEON RX VEGA 56 8 GB"), Some(true));
        assert_eq!(card("AMD Radeon (TM) R9 280", "AMD Radeon RX 480 4GB"), Some(false));
        assert_eq!(card("Intel(R) Arc(TM) A770 Graphics", "Intel Arc A380"), Some(true));
        assert_eq!(card("NVIDIA GeForce GTX 1650", "NVIDIA GeForce GTX 480"), Some(true), "ten years apart");
    }

    #[test]
    fn what_the_numbers_do_not_settle_is_left_unsaid() {
        assert_eq!(card("NVIDIA GeForce GTX 1080 Ti", "RTX 2060"), None, "older, and of a higher tier");
        assert_eq!(card("NVIDIA GeForce RTX 4060", "RTX 3070"), None, "newer, and of a lower tier");
        assert_eq!(card("NVIDIA GeForce RTX 4060", "RTX 3060 Ti"), None);
        assert_eq!(card("AMD Radeon RX 6600", "GTX 1060"), None, "two makers");
        assert_eq!(card("AMD Radeon RX 6500 XT", "RX 580"), None, "a number that promises too much");
        assert_eq!(card("Intel Arc B580", "Arc A770"), None);
        assert_eq!(card("NVIDIA GeForce GT 1030", "GTX 750"), None);
        // A laptop's is slower than its number, by nobody knows how much.
        assert_eq!(card("NVIDIA GeForce RTX 3060 Laptop GPU", "RTX 3060"), None);
        assert_eq!(card("NVIDIA GeForce RTX 3060 Laptop GPU", "RTX 2060"), None);
        assert_eq!(card("NVIDIA GeForce RTX 3060 Laptop GPU", "GTX 1060"), Some(true));
        assert_eq!(card("NVIDIA GeForce GTX 1050 Ti with Max-Q Design", "GTX 1060"), Some(false));
        assert_eq!(card("NVIDIA GeForce GTX 1060", "GTX 1070M"), None);
    }

    /// Seen as "strong enough" once: old Radeons whose numbers say little until all of each
    /// is read. And as "too weak": cards and processors a few in a hundred apart, or the
    /// same chip under its next name.
    #[test]
    fn neighbours_are_not_told_apart_by_more_than_their_numbers_say() {
        for (here, asked) in [
            ("ATI Radeon HD 5450", "HD 4870"),
            ("ATI Radeon HD 5450", "HD 5670"),
            ("AMD Radeon HD 6450", "HD 5770"),
            ("AMD Radeon HD 6310", "HD 5770"),
            ("AMD Radeon R7 250", "HD 7770"),
            ("AMD Radeon HD 7750", "HD 7790"),
            ("AMD Radeon RX 550", "RX 560"),
            ("AMD Radeon HD 7850", "HD 7870"),
            ("AMD Radeon HD 6850", "HD 5870"),
            ("AMD Radeon HD 6870", "HD 5870"),
            ("AMD Radeon RX 550X", "RX 560"),
            ("AMD Radeon R7 250X", "HD 7790"),
            ("AMD Radeon R7 250X", "R7 260"),
            ("AMD Radeon R7 250", "HD 5770"),
            ("AMD Radeon R7 250", "HD 4870"),
            ("AMD Radeon RX 550", "HD 7790"),
            ("AMD Radeon R7 370", "R9 270"),
            ("AMD Radeon R7 360", "R7 260X"),
            ("AMD Radeon R9 285", "R9 280X"),
            ("AMD Radeon RX 470", "R9 290"),
            ("AMD Radeon HD 7970M", "HD 7950"),
            ("NVIDIA GeForce GTX 960M", "GTX 660"),
            ("NVIDIA GeForce GTX 960M", "GTX 760"),
        ] {
            assert_ne!(card(here, asked), Some(true), "{here} for {asked}");
        }
        for (here, asked) in [
            ("AMD Radeon HD 7950", "R9 280 3GB"),
            ("AMD Radeon RX 480", "RX 580 8GB"),
            ("AMD Radeon HD 7970", "R9 280 3GB"),
            ("AMD Radeon HD 7900 Series", "R9 280"),
            ("AMD Radeon HD 7900 Series", "R9 280X"),
            ("AMD Radeon HD 7900 Series", "R9 380"),
            ("AMD Radeon HD 7900 Series", "HD 7970"),
            ("AMD Radeon HD 7800 Series", "R9 270"),
            ("AMD Radeon HD 7800 Series", "R7 370"),
            ("AMD Radeon HD 7700 Series", "R7 250X"),
            ("AMD Radeon R9 270X", "HD 7950"),
            ("AMD Radeon R9 270", "HD 7950"),
            ("AMD Radeon R7 260X", "HD 7850"),
            ("AMD Radeon HD 7870", "R9 280"),
            ("ATI Radeon HD 5750", "HD 7750"),
            ("AMD Radeon R5 230", "Radeon HD 7000 series"),
            ("ATI Radeon HD 5770", "HD 7750"),
            ("AMD Radeon HD 7950", "R9 380"),
            ("AMD Radeon HD 7850", "RX 460"),
            ("AMD Radeon R9 390", "RX 480"),
            ("NVIDIA GeForce GTX 950", "GTX 1050"),
            ("NVIDIA GeForce GTX 1660 SUPER", "GTX 1660 Ti"),
            ("NVIDIA GeForce RTX 2060", "Nvidia 2060 Super"),
        ] {
            assert_eq!(card(here, asked), None, "{here} for {asked}");
        }
        for (here, asked) in [
            ("AMD Radeon RX 480", "HD 7870"),
            ("AMD Radeon RX 570", "R9 280"),
            ("AMD Radeon RX 560", "HD 7770"),
            ("AMD Radeon R9 380", "R9 270X"),
            ("AMD Radeon R9 390", "R9 290"),
            ("AMD Radeon R9 270", "HD 7850"),
            ("AMD Radeon HD 7850", "HD 6850"),
            ("AMD Radeon HD 7970", "HD 5870"),
            ("ATI Radeon HD 5770", "HD 6450"),
            ("AMD Radeon HD 7870", "HD 7850"),
            ("AMD Radeon HD 7900 Series", "HD 7870"),
            ("AMD Radeon RX 580", "RX 570"),
            ("AMD Radeon RX 580", "RX 470"),
            ("AMD Radeon RX 590", "RX 480"),
            ("AMD Radeon HD 6770", "HD 5770"),
        ] {
            assert_eq!(card(here, asked), Some(true), "{here} for {asked}");
        }
        for (here, asked) in
            [("AMD Radeon HD 7770", "R9 270X"), ("AMD Radeon HD 5670", "HD 7850"), ("AMD Radeon R7 250", "RX 460")]
        {
            assert_eq!(card(here, asked), Some(false), "{here} for {asked}");
        }
        assert_eq!(card("AMD Radeon RX 580", "Radeon RX 480"), Some(true));
        assert_eq!(card("AMD Radeon RX 480", "Radeon RX 480"), Some(true));
        assert_eq!(card("AMD Radeon RX 6600", "Radeon R9 390"), Some(true));
        assert_eq!(card("AMD Radeon R9 390", "RX 6600"), Some(false));
        assert_eq!(card("NVIDIA GeForce GTX 960", "GTX 1060"), Some(false));
        assert_eq!(processor("Intel(R) Core(TM) i3-2100 CPU @ 3.10GHz", "i5-2500K"), Some(false));
        assert_eq!(processor("Intel(R) Core(TM) i5-4690K CPU @ 3.50GHz", "i7-4770"), None);
        assert_eq!(card("AMD Radeon HD 5870", "HD 4850"), Some(true));
        for (here, asked) in [
            ("Intel(R) Core(TM) i7-6700K CPU @ 4.00GHz", "i7-7700"),
            ("Intel(R) Core(TM) i5-8400 CPU @ 2.80GHz", "i5-9400F"),
            ("Intel(R) Core(TM) i7-4770 CPU @ 3.40GHz", "i7-4790"),
            ("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz", "i7-9700"),
            ("AMD Ryzen 7 8700F 8-Core Processor", "Ryzen 7 7700X"),
            ("AMD Ryzen 3 3300X 4-Core Processor", "Ryzen 5 3600"),
            ("AMD Ryzen 3 1300X Quad-Core Processor", "Ryzen 5 1400"),
            ("Intel(R) Core(TM) i3 CPU 560 @ 3.33GHz", "i5-650"),
            ("12th Gen Intel(R) Core(TM) i3-12100F", "i5-12400"),
            ("Intel(R) Core(TM) i3-10100 CPU @ 3.60GHz", "i5-10400"),
        ] {
            assert_eq!(processor(here, asked), None, "{here} for {asked}");
        }
    }

    #[test]
    fn cards_are_read_from_messy_text_and_nothing_else_is_taken_for_one() {
        let count = |text: &str| cards(text).len();
        assert_eq!(count("NVIDIA GeForce 8600/9600GT, ATI/AMD Radeon HD2600/3600"), 4);
        assert_eq!(count("Nvidia GTX 970 / RX 480 / Intel Arc A380 / Qualcomm Adreno X1 (4GB+ of VRAM)"), 3);
        assert_eq!(count("RTX3060Ti or RX6700XT"), 2);
        let ti = cards("RTX3060Ti")[0];
        assert_eq!((ti.tier, ti.memory), ((60, 2), None));
        assert_eq!(count("Curacao PRO [Radeon R7 370 / R9 270/370 OEM]"), 3);
        assert_eq!(cards("GTX 1060 6 GB")[0].memory, Some(6 << 30));
        assert!(cards("GeForce GTX 980M")[0].laptop && cards("RTX 4060 Max-Q / Mobile")[0].laptop);
        for other in [
            "AMD Radeon Graphics",
            "AMD Radeon 780M Graphics",
            "Intel(R) UHD Graphics 620",
            "Intel HD Graphics 2000",
            "Intel HD 4000",
            "NVIDIA RTX A2000",
            "Quadro RTX 4000",
            "NVIDIA RTX 5000 Ada",
            "Radeon Vega 8",
            "Video card with 256 mb video memory, shader model 3.0+",
            "NVIDIA 1080p at 60 fps",
            "VanGogh [AMD Custom GPU 0405]",
            "R360 [Radeon 9800 XXL/XT]",
            "RV350/M10 / RV360/M11 [Mobility Radeon 9600 (PRO) / 9700]",
            "",
            "RTX RTX 99999999999999999999 GB",
        ] {
            assert_eq!(cards(other), [], "{other}");
        }
    }

    #[test]
    fn processors_go_by_generation_tier_and_number() {
        assert_eq!(processor("Intel(R) Core(TM) i5-8400 CPU @ 2.80GHz", "Core i5-2500K"), Some(true));
        assert_eq!(processor("Intel(R) Core(TM) i5-2500K CPU @ 3.30GHz", "INTEL CORE I5-8400"), Some(false));
        assert_eq!(processor("12th Gen Intel(R) Core(TM) i7-12700K", "Core i7-12700"), Some(true));
        assert_eq!(processor("13th Gen Intel(R) Core(TM) i9-13900K", "Core i7-12700"), Some(true));
        assert_eq!(processor("AMD Ryzen 5 5600X 6-Core Processor", "AMD r5 3600"), Some(true));
        assert_eq!(processor("AMD Ryzen 5 1600 Six-Core Processor", "AMD Ryzen 5 3600X"), Some(false));
        assert_eq!(processor("AMD Ryzen 7 9800X3D 8-Core Processor", "Ryzen 7 7800X3D"), Some(true));
        assert_eq!(processor("AMD Ryzen 5 3600 6-Core Processor", "AMD FX 8350"), Some(true));
        assert_eq!(processor("Intel(R) Core(TM) Ultra 7 265K", "Core i7-12700"), Some(true));
        assert_eq!(processor("Intel(R) Core(TM) i7-8086K CPU @ 4.00GHz", "i7-8700K"), Some(true));
        assert_eq!(processor("Apple M3", "Apple M1"), Some(true));
        assert_eq!(processor("Apple M1", "M3 Pro"), Some(false));
        assert_eq!(processor("Apple M4", "Apple M1 Pro or better"), None);
        // Left unsaid.
        assert_eq!(processor("Intel(R) Core(TM) i5-3330 CPU @ 3.00GHz", "i5-2500K"), None, "newer, a lower number");
        assert_eq!(processor("Intel(R) Core(TM) i3-12100", "Core i7-6700"), None, "newer, a lower tier");
        assert_eq!(processor("AMD Ryzen 7 5800X", "Core i7-6700"), None, "two makers");
        assert_eq!(processor("AMD Ryzen 5 5600 6-Core Processor", "Ryzen 5 5600X"), None, "too close");
        assert_eq!(processor("AMD Ryzen 7 9700X", "Ryzen 7 7800X3D"), None, "without the large cache");
        assert_eq!(processor("11th Gen Intel(R) Core(TM) i5-1135G7 @ 2.40GHz", "i5-2500K"), None, "a thin laptop's");
        assert_eq!(processor("Intel(R) Core(TM) i7-8750H CPU @ 2.20GHz", "i7-6700"), None, "a laptop's");
        assert_eq!(processor("12th Gen Intel(R) Core(TM) i7-12700H", "i7-6700"), Some(true));
        for other in [
            "Dual core from Intel or AMD at 2.8 GHz",
            "Intel(R) Xeon(R) Processor @ 2.30GHz",
            "Snapdragon X Elite",
            "Intel(R) Core(TM) m3-7Y30 CPU @ 1.00GHz",
            "",
        ] {
            assert_eq!(processors(other), [], "{other}");
        }
    }
}
