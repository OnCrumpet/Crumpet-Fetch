//! What an app's makers declare about the devices it is for: AppStream's
//! `<requires>`, `<recommends>` and `<supports>` (DEP-11's `Requires`, `Recommends`,
//! `Supports`), with the input it takes (`control`) and the screen it fits
//! (`display_length`).
//!
//! The meaning is AppStream's (`docs/xml/metainfo-component.xml` in
//! ximion/appstream, read 2026-12-21): several controls in one block mean any one of
//! them will do; a `display_length` is in logical pixels, on the shortest side unless
//! `side="longest"`, compared with `ge` when no `compare` is given. "Made for a phone"
//! is Flathub's own rule (`isMobileFriendly`, flathub-infra/website
//! backend/app/utils.py): a required or recommended screen size that admits a phone's,
//! and touch among what is recommended or supported. Nothing here is a guess: where
//! the makers say nothing, nothing is known.

/// One of AppStream's three blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Block {
    /// `control` values: pointing, keyboard, touch, gamepad, tv-remote, …
    pub controls: Vec<String>,
    /// Screen sizes on the shortest side: (compare, logical pixels). A size on the
    /// longest side says nothing of a phone and is left out.
    pub displays: Vec<(Compare, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl Compare {
    /// `ge`, `>=` and the like (XML attributes and DEP-11 prefixes).
    fn parse(word: &str) -> Option<Compare> {
        Some(match word.trim() {
            "eq" | "==" => Compare::Eq,
            "ne" | "!=" => Compare::Ne,
            "lt" | "<<" | "<" => Compare::Lt,
            "gt" | ">>" | ">" => Compare::Gt,
            "le" | "<=" => Compare::Le,
            "ge" | ">=" => Compare::Ge,
            _ => return None,
        })
    }
}

/// An app's three blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relations {
    pub requires: Block,
    pub recommends: Block,
    pub supports: Block,
}

/// A `display_length` being read from YAML: (compare, size, on the longest side).
type Pending = Option<(Option<Compare>, String, bool)>;

impl Relations {
    pub fn is_empty(&self) -> bool {
        *self == Relations::default()
    }

    /// What one installed app's own AppStream file (`/usr/share/metainfo/<id>.metainfo.xml`)
    /// declares, where it is an app people open and declares anything.
    pub fn of_metainfo(text: &str) -> Option<Relations> {
        Relations::of_component(text.split("<component").nth(1)?)
    }

    /// The same of one component, from just after its `<component`.
    pub fn of_component(component: &str) -> Option<Relations> {
        let kind = component.split('>').next().unwrap_or("");
        if !(kind.contains("desktop") || kind.contains("console-application") || kind.contains("web-application")) {
            return None;
        }
        let relations = Relations::from_xml(component.split("</component>").next().unwrap_or(component));
        (!relations.is_empty()).then_some(relations)
    }

    /// Read from one `<component>`'s XML.
    pub fn from_xml(component: &str) -> Relations {
        let block = |tag: &str| -> Block {
            let mut found = Block::default();
            for part in component.split(&format!("<{tag}>")).skip(1) {
                let inside = part.split(&format!("</{tag}>")).next().unwrap_or("");
                for rest in inside.split("<control").skip(1) {
                    if let Some(value) = rest.strip_prefix('>').and_then(|r| r.split('<').next()) {
                        found.controls.push(value.trim().to_string());
                    }
                }
                for rest in inside.split("<display_length").skip(1) {
                    let Some((attributes, after)) = rest.split_once('>') else { continue };
                    let attribute = |name: &str| {
                        attributes
                            .split(&format!("{name}=\""))
                            .nth(1)
                            .and_then(|value| value.split('"').next())
                            .map(str::to_string)
                    };
                    if attribute("side").is_some_and(|side| side == "longest") {
                        continue;
                    }
                    let value = after.split('<').next().unwrap_or("").trim();
                    let compare = attribute("compare").as_deref().and_then(Compare::parse);
                    if let Some(display) = display(compare, value) {
                        found.displays.push(display);
                    }
                }
            }
            found
        };
        Relations { requires: block("requires"), recommends: block("recommends"), supports: block("supports") }
    }

    /// Read from one DEP-11 YAML document:
    ///
    /// ```yaml
    /// Recommends:
    ///   - control: touch
    ///   - display_length: '>= 360'
    /// ```
    ///
    /// (A `display_length` written as a mapping, with `side:` and `value:` on lines
    /// of their own, is read too.)
    pub fn from_yaml(document: &str) -> Relations {
        fn finish(pending: &mut Pending, block: Option<&mut Block>) {
            if let (Some((compare, value, longest)), Some(block)) = (pending.take(), block) {
                if let Some(found) = display(compare, &value).filter(|_| !longest) {
                    block.displays.push(found);
                }
            }
        }
        let mut blocks = [Block::default(), Block::default(), Block::default()];
        let mut which: Option<usize> = None;
        let mut pending: Pending = None;
        for line in document.lines() {
            if !line.starts_with(' ') && !line.starts_with('-') {
                // A new top-level key ends the block.
                finish(&mut pending, which.map(|i| &mut blocks[i]));
                which = ["Requires:", "Recommends:", "Supports:"].iter().position(|key| line.trim_end() == *key);
                continue;
            }
            let Some(index) = which else { continue };
            let trimmed = line.trim();
            let item = trimmed.strip_prefix("- ");
            let Some((key, value)) = item.unwrap_or(trimmed).split_once(':') else { continue };
            let value = value.trim().trim_matches(['\'', '"']);
            if item.is_some() {
                finish(&mut pending, Some(&mut blocks[index]));
            }
            match key.trim() {
                "control" if item.is_some() => blocks[index].controls.push(value.to_string()),
                "display_length" if item.is_some() => {
                    let (compare, size) = split_compare(value);
                    pending = Some((compare, size.to_string(), false));
                }
                "side" => {
                    if let Some(p) = pending.as_mut() {
                        p.2 = value == "longest";
                    }
                }
                "compare" => {
                    if let Some(p) = pending.as_mut() {
                        p.0 = Compare::parse(value);
                    }
                }
                "value" => {
                    if let Some(p) = pending.as_mut() {
                        let (compare, size) = split_compare(value);
                        p.0 = p.0.or(compare);
                        p.1 = size.to_string();
                    }
                }
                _ => {}
            }
        }
        finish(&mut pending, which.map(|i| &mut blocks[i]));
        let [requires, recommends, supports] = blocks;
        Relations { requires, recommends, supports }
    }

    /// What the declarations say, as Fetch keeps it.
    pub fn controls(&self) -> crate::model::Controls {
        let all = [&self.requires, &self.recommends, &self.supports];
        let declared = |value: &str| all.iter().any(|block| block.controls.iter().any(|c| c == value));
        // Flathub's rule: a screen it fits that admits a phone's, on the shortest side.
        let phone_screen = [&self.requires, &self.recommends].iter().any(|block| {
            block.displays.iter().any(|&(compare, px)| match compare {
                Compare::Ge => px <= 360,
                Compare::Gt => px <= 359,
                Compare::Le => px >= 768,
                Compare::Lt => px >= 769,
                Compare::Eq | Compare::Ne => false,
            })
        });
        let touch_offered = [&self.recommends, &self.supports].iter().any(|b| b.controls.iter().any(|c| c == "touch"));
        let required = &self.requires.controls;
        // Several controls in one block: any one will do. So "needs a mouse" only where
        // every control it requires is a desk's, and "needs touch" where touch is all.
        let only = |allowed: &[&str]| !required.is_empty() && required.iter().all(|c| allowed.contains(&c.as_str()));
        let needs_big_screen = self.requires.displays.iter().any(|&(compare, px)| match compare {
            Compare::Ge | Compare::Eq => px >= 768,
            Compare::Gt => px >= 767,
            _ => false,
        });
        crate::model::Controls {
            remote: declared("tv-remote"),
            gamepad: declared("gamepad"),
            partly: false,
            touch: phone_screen && touch_offered,
            needs_mouse: only(&["pointing", "keyboard"]),
            needs_big_screen,
            needs_touch: only(&["touch"]),
            phone_tested: false,
            deck_playable: false,
            deck_unsupported: false,
        }
    }
}

/// `>= 360` into its comparison and the rest.
fn split_compare(value: &str) -> (Option<Compare>, &str) {
    let value = value.trim();
    for prefix in [">=", "<=", "==", "!=", ">>", "<<", ">", "<"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            return (Compare::parse(prefix), rest.trim());
        }
    }
    (None, value)
}

/// A size in pixels, or one of the names AppStream used before 1.0 (as GNOME Software
/// maps them: xsmall 0-360, small 360-768, medium 768-1024, large 1024-3840, xlarge
/// 3840 and up). No comparison means `ge`.
fn display(compare: Option<Compare>, value: &str) -> Option<(Compare, u32)> {
    let compare = compare.unwrap_or(Compare::Ge);
    let px = match value.trim() {
        "xsmall" => 0,
        "small" => 360,
        "medium" => 768,
        "large" => 1024,
        "xlarge" => 3840,
        number => number.parse().ok()?,
    };
    Some((compare, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shape of GNOME Calls' metainfo relations (GNOME/calls,
    // data/org.gnome.Calls.metainfo.xml.in): a phone app.
    const CALLS: &str = r#"<component type="desktop-application">
  <id>org.gnome.Calls</id>
  <requires>
    <display_length compare="ge">360</display_length>
  </requires>
  <recommends>
    <control>touch</control>
  </recommends>
  <supports>
    <control>keyboard</control>
    <control>pointing</control>
  </supports>
</component>"#;

    #[test]
    fn a_phone_app_by_its_own_xml_is_made_for_phones() {
        let relations = Relations::from_xml(CALLS);
        assert_eq!(relations.requires.displays, vec![(Compare::Ge, 360)]);
        assert_eq!(relations.recommends.controls, vec!["touch"]);
        let controls = relations.controls();
        assert!(controls.touch);
        assert!(!controls.needs_mouse && !controls.needs_big_screen && !controls.needs_touch);
    }

    #[test]
    fn a_desk_app_says_so_only_where_it_requires_a_desk() {
        let desk = r#"<component><requires><control>pointing</control><control>keyboard</control>
            <display_length>768</display_length></requires></component>"#;
        let controls = Relations::from_xml(desk).controls();
        assert!(controls.needs_mouse && controls.needs_big_screen && !controls.touch);
        // A mouse *or* touch: not a desk's alone.
        let either = "<component><requires><control>pointing</control><control>touch</control></requires></component>";
        assert!(!Relations::from_xml(either).controls().needs_mouse);
        // Supporting a mouse is not needing one.
        let supports = "<component><supports><control>pointing</control></supports></component>";
        assert!(!Relations::from_xml(supports).controls().needs_mouse);
    }

    #[test]
    fn a_tv_app_and_a_touch_only_app_are_read() {
        let kodi =
            "<component><recommends><control>tv-remote</control><control>gamepad</control></recommends></component>";
        let controls = Relations::from_xml(kodi).controls();
        assert!(controls.remote && controls.gamepad && !controls.touch);
        let touch_only = "<component><requires><control>touch</control></requires></component>";
        assert!(Relations::from_xml(touch_only).controls().needs_touch);
    }

    #[test]
    fn touch_without_a_phone_sized_screen_is_not_made_for_phones() {
        let tablet = r#"<component><requires><display_length compare="ge">768</display_length></requires>
            <recommends><control>touch</control></recommends></component>"#;
        let controls = Relations::from_xml(tablet).controls();
        assert!(!controls.touch && controls.needs_big_screen);
        // The longest side says nothing of a phone.
        let longest = r#"<component><recommends><display_length side="longest" compare="ge">360</display_length>
            <control>touch</control></recommends></component>"#;
        assert!(!Relations::from_xml(longest).controls().touch);
        // AppStream's old names still count.
        let named = "<component><recommends><display_length>small</display_length><control>touch</control></recommends></component>";
        assert!(Relations::from_xml(named).controls().touch);
    }

    #[test]
    fn nothing_declared_is_nothing_known() {
        let plain = "<component type=\"desktop-application\"><id>org.example.Plain</id></component>";
        let relations = Relations::from_xml(plain);
        assert!(relations.is_empty());
        assert_eq!(relations.controls(), crate::model::Controls::default());
    }

    #[test]
    fn dep11_yaml_is_read_the_same() {
        let calls = "Type: desktop-application\nID: org.gnome.Calls\nPackage: gnome-calls\nRequires:\n  - display_length: '>= 360'\nRecommends:\n  - control: touch\nSupports:\n  - control: keyboard\n  - control: pointing\nName:\n  C: Calls\n";
        let relations = Relations::from_yaml(calls);
        assert_eq!(relations, Relations::from_xml(CALLS));
        assert!(relations.controls().touch);
        // A size written as a mapping, on the longest side: left out.
        let mapping =
            "Recommends:\n  - display_length:\n      side: longest\n      value: '>= 360'\n  - control: touch\n";
        assert!(Relations::from_yaml(mapping).recommends.displays.is_empty());
        let mapping = "Recommends:\n  - display_length:\n      value: '>= 360'\n  - control: touch\n";
        assert_eq!(Relations::from_yaml(mapping).recommends.displays, vec![(Compare::Ge, 360)]);
    }
}
