//! Is this computer a gaming handheld: a Steam Deck, a ROG Ally, a Legion Go?
//!
//! No system says it is one (a Steam Deck's desktop is an ordinary Plasma), so the
//! makers' own model names are gone by, as the machine's firmware gives them.
//! [Read from Linux's own tables of these machines, 2026-12-21: `drm_panel_orientation_
//! quirks.c`, `oxpec.c`, `gpd-fan.c`, `ayaneo-ec.c`, `asus-armoury.h`,
//! `lenovo/wmi-gamezone.c`. The MSI Claw is in none of them: its name is as MSI sells
//! it, not read on one.]

/// What a machine's firmware calls it, as Linux gives it under `/sys/class/dmi/id`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    pub maker: String,
    pub product: String,
    pub version: String,
    pub board_maker: String,
    pub board: String,
}

impl Machine {
    /// This machine; empty names where the system gives none (a phone, a container,
    /// anything but Linux).
    pub fn here() -> Machine {
        let read = |name: &str| {
            let text = match cfg!(target_os = "linux") {
                true => std::fs::read_to_string(format!("/sys/class/dmi/id/{name}")).unwrap_or_default(),
                false => String::new(),
            };
            text.trim().to_string()
        };
        Machine {
            maker: read("sys_vendor"),
            product: read("product_name"),
            version: read("product_version"),
            board_maker: read("board_vendor"),
            board: read("board_name"),
        }
    }

    /// Is it one of the gaming handhelds? A small laptop with a controller built in
    /// (GPD's Win Max) is taken for the laptop it is.
    pub fn is_handheld(&self) -> bool {
        let maker = self.maker.to_lowercase();
        let board_maker = self.board_maker.to_lowercase();
        let by = |name: &str| maker.starts_with(name) || board_maker.starts_with(name);
        let starts = |names: &[&str]| {
            [&self.product, &self.board].iter().any(|said| names.iter().any(|name| said.starts_with(name)))
        };
        if by("valve") {
            return starts(&["Jupiter", "Galileo"]);
        }
        if by("asustek") {
            return starts(&["RC71", "RC72", "RC73", "RC74", "ROG Ally", "ROG Xbox Ally"]);
        }
        if by("lenovo") {
            return self.version.starts_with("Legion Go");
        }
        if by("gpd") {
            return starts(&["WIN2", "G1617-", "G1618-"]);
        }
        if by("ayaneo") || by("ayadevice") || by("aya neo") {
            // Everything it makes with these names is one; its small desktops are not.
            return starts(&["AYANEO", "AYA NEO", "AIR", "FLIP", "GEEK", "NEXT", "KUN", "SLIDE", "AB05-"]);
        }
        if by("one-netbook") {
            return starts(&["ONE XPLAYER", "ONEXPLAYER"]);
        }
        (by("aokzoe") && starts(&["AOKZOE A"]))
            || (by("ayn") && starts(&["Loki"]))
            || (by("zotac") && starts(&["G0A1W"]))
            || (by("orangepi") && starts(&["NEO-01"]))
            || (by("anbernic") && starts(&["Win600"]))
            || (by("micro-star") && starts(&["Claw "]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gaming_handheld_is_known_by_its_makers_name_for_it() {
        let machine = |maker: &str, product: &str, version: &str, board: &str| Machine {
            maker: maker.into(),
            product: product.into(),
            version: version.into(),
            board_maker: maker.into(),
            board: board.into(),
        };
        for handheld in [
            machine("Valve", "Jupiter", "1", "Jupiter"),
            machine("Valve", "Galileo", "1", "Galileo"),
            machine("ASUSTeK COMPUTER INC.", "ROG Ally RC71L_RC71L", "1.0", "RC71L"),
            machine("ASUSTeK COMPUTER INC.", "", "1.0", "RC73XA"),
            machine("LENOVO", "83E1", "Legion Go 8APU1", "LNVNB161216"),
            machine("LENOVO", "83N6", "Legion Go S 8ARP1", ""),
            machine("AYANEO", "AIR", "", "AIR Pro"),
            machine("GPD", "G1618-04", "Default string", "G1618-04"),
            machine("ONE-NETBOOK", "ONEXPLAYER F1Pro", "", "ONEXPLAYER F1Pro"),
            machine("ZOTAC", "ZGC-G1A1W", "", "G0A1W"),
        ] {
            assert!(handheld.is_handheld(), "{handheld:?}");
        }
        for other in [
            Machine::default(),
            machine("Valve", "Fremont", "1", "Fremont"),
            machine("ASUSTeK COMPUTER INC.", "ROG Zephyrus G14 GA402RJ", "1.0", "GA402RJ"),
            machine("LENOVO", "82WQ", "Legion Pro 7 16IRX8H", "LNVNB161216"),
            machine("GPD", "G1619-04", "", "G1619-04"),
            machine("QEMU", "Standard PC (Q35 + ICH9, 2009)", "pc-q35-9.0", ""),
            // Another maker's machine with a name of the kind.
            machine("Dell Inc.", "AIR", "", "NEXT"),
        ] {
            assert!(!other.is_handheld(), "{other:?}");
        }
    }
}
