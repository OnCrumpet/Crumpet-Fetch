//! The consoles and computers whose games are known, and how their files are told.

/// A console or an older computer.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct System {
    pub key: &'static str,
    pub name: &'static str,
    /// What RetroArch calls it, in what it says of its cores and in its folders of pictures.
    pub database: &'static str,
    /// Endings only its games have.
    pub endings: &'static [&'static str],
    /// Endings its games share with others: a file is taken for one of its games by the
    /// folder it is in.
    pub shared: &'static [&'static str],
    /// What folders of its games are called, besides the names above (small letters and
    /// digits only): what RetroPie, ES-DE and EmuDeck call them, and common short forms.
    pub folders: &'static [&'static str],
    /// RetroArch's cores for it, the one to prefer first of those that are here. (The
    /// order was chosen here, for running well on most computers. Any other core for the
    /// system that is installed does as well.) Which one to get is [`System::core_to_get`]'s.
    pub cores: &'static [&'static str],
}

impl System {
    /// Whether a file that ends so may be one of its games.
    pub fn takes(&self, ending: &str) -> bool {
        self.endings.contains(&ending) || self.shared.contains(&ending)
    }

    /// The core to get for it where none is here: one under a free licence. `None` where
    /// there is no such core, and another program has to do.
    pub fn core_to_get(&self) -> Option<&'static str> {
        self.cores.iter().copied().find(|core| is_free(core))
    }
}

pub(super) fn is_free(core: &str) -> bool {
    !NOT_FREE.contains(&core)
}

/// Cores that may not be used in anything that earns money, as their notes say
/// (`license`, read in `libretro-core-info` on 2026-12-29). One that is here is the
/// person's own choice and is used; none of them is ever got for somebody.
const NOT_FREE: [&str; 4] = ["snes9x", "genesis_plus_gx", "picodrive", "fmsx"];

macro_rules! systems {
    ($(#[$about:meta])* $list:ident: $($key:literal, $name:literal, $database:literal, [$($ending:literal)*], [$($shared:literal)*], [$($folder:literal)*], [$($core:literal)*];)*) => {
        $(#[$about])*
        pub const $list: &[System] = &[$(System {
            key: $key,
            name: $name,
            database: $database,
            endings: &[$($ending),*],
            shared: &[$($shared),*],
            folders: &[$($folder),*],
            cores: &[$($core),*],
        }),*];
    };
}

// (not shown) Every name here is a product's own, the same in every language.
systems! {
    /// Those [`super::look`] finds games of. Endings and databases are as RetroArch's own
    /// notes on its cores have them (`dist/info` in libretro's `libretro-super`, read
    /// 2026-12-23).
    SYSTEMS:
    "nes", "Nintendo Entertainment System", "Nintendo - Nintendo Entertainment System", ["nes" "unf" "unif"], [], ["nes" "famicom" "nintendo" "nesfamicom"], ["mesen" "fceumm" "nestopia"];
    "fds", "Famicom Disk System", "Nintendo - Family Computer Disk System", ["fds"], [], ["fds" "famicomdisk"], ["mesen" "fceumm" "nestopia"];
    "snes", "Super Nintendo", "Nintendo - Super Nintendo Entertainment System", ["sfc" "smc" "swc" "fig"], [], ["snes" "sfc" "superfamicom" "snesna" "supernes" "supernintendoentertainmentsystem"], ["snes9x" "bsnes" "mesen-s"];
    "gb", "Game Boy", "Nintendo - Game Boy", ["gb"], [], ["gb"], ["gambatte" "mgba" "sameboy"];
    "gbc", "Game Boy Color", "Nintendo - Game Boy Color", ["gbc"], ["gb"], ["gbc"], ["gambatte" "mgba" "sameboy"];
    "gba", "Game Boy Advance", "Nintendo - Game Boy Advance", ["gba"], ["bin"], ["gba"], ["mgba" "vbam" "gpsp"];
    "vb", "Virtual Boy", "Nintendo - Virtual Boy", ["vboy"], ["vb" "bin"], ["vb" "virtualboy"], ["mednafen_vb"];
    "n64", "Nintendo 64", "Nintendo - Nintendo 64", ["n64" "z64" "v64"], ["bin"], ["n64"], ["mupen64plus_next" "parallel_n64"];
    "nds", "Nintendo DS", "Nintendo - Nintendo DS", ["nds"], ["bin"], ["nds" "ds"], ["melondsds" "melonds" "desmume"];
    "gc", "GameCube", "Nintendo - GameCube", ["gcm"], ["iso" "rvz" "ciso" "gcz" "m3u"], ["gc" "gamecube" "ngc" "nintendogamecube"], ["dolphin"];
    "wii", "Wii", "Nintendo - Wii", ["wbfs"], ["iso" "rvz" "ciso" "gcz" "m3u"], ["wii"], ["dolphin"];
    "pokemini", "Pokémon Mini", "Nintendo - Pokemon Mini", [], ["min"], ["pokemini" "pokemonmini"], ["pokemini"];
    "sg1000", "SG-1000", "Sega - SG-1000", ["sg"], ["bin"], ["sg1000"], ["genesis_plus_gx" "gearsystem"];
    "mastersystem", "Master System", "Sega - Master System - Mark III", ["sms"], ["bin"], ["mastersystem" "sms" "markiii" "segamastersystem"], ["genesis_plus_gx" "gearsystem" "picodrive"];
    "gamegear", "Game Gear", "Sega - Game Gear", ["gg"], ["bin"], ["gamegear" "gg" "segagamegear"], ["genesis_plus_gx" "gearsystem"];
    "megadrive", "Mega Drive / Genesis", "Sega - Mega Drive - Genesis", ["md" "gen" "smd"], ["bin" "68k"], ["megadrive" "genesis" "md" "segamegadrive" "segagenesis" "megadrivejp" "genesiswide"], ["genesis_plus_gx" "picodrive" "blastem"];
    "megacd", "Mega-CD / Sega CD", "Sega - Mega-CD - Sega CD", [], ["cue" "chd" "iso" "m3u" "bin"], ["megacd" "segacd" "megacdjp"], ["genesis_plus_gx" "picodrive"];
    "32x", "32X", "Sega - 32X", ["32x"], ["bin"], ["32x" "sega32x" "sega32" "sega32xjp" "sega32xna"], ["picodrive"];
    "saturn", "Saturn", "Sega - Saturn", [], ["cue" "chd" "ccd" "iso" "mds" "toc" "m3u"], ["saturn" "segasaturn" "saturnjp"], ["mednafen_saturn" "yabasanshiro" "kronos" "yabause"];
    "dreamcast", "Dreamcast", "Sega - Dreamcast", ["gdi" "cdi"], ["cue" "chd" "m3u"], ["dreamcast" "dc" "segadreamcast"], ["flycast"];
    "psx", "PlayStation", "Sony - PlayStation", [], ["cue" "chd" "pbp" "ccd" "img" "iso" "mds" "toc" "m3u" "bin"], ["psx" "ps1" "psone" "ps" "sonyplaystation" "playstation1"], ["swanstation" "pcsx_rearmed" "mednafen_psx_hw" "mednafen_psx"];
    "psp", "PlayStation Portable", "Sony - PlayStation Portable", ["cso"], ["iso" "pbp" "chd"], ["psp" "sonypsp"], ["ppsspp"];
    "pcengine", "PC Engine / TurboGrafx-16", "NEC - PC Engine - TurboGrafx 16", ["pce"], [], ["pcengine" "tg16" "turbografx16" "turbografx" "pce" "tgfx16"], ["mednafen_pce" "mednafen_pce_fast" "geargrafx"];
    "pcenginecd", "PC Engine CD / TurboGrafx-CD", "NEC - PC Engine CD - TurboGrafx-CD", [], ["cue" "chd" "ccd" "toc" "m3u"], ["pcenginecd" "tgcd" "turbografxcd" "tgcd16" "pcecd"], ["mednafen_pce" "mednafen_pce_fast" "geargrafx"];
    "ngp", "Neo Geo Pocket", "SNK - Neo Geo Pocket", ["ngp"], [], ["ngp"], ["mednafen_ngp" "race"];
    "ngpc", "Neo Geo Pocket Color", "SNK - Neo Geo Pocket Color", ["ngc" "ngpc"], ["ngp"], ["ngpc"], ["mednafen_ngp" "race"];
    "wonderswan", "WonderSwan", "Bandai - WonderSwan", ["ws"], [], ["wonderswan" "ws"], ["mednafen_wswan"];
    "wonderswancolor", "WonderSwan Color", "Bandai - WonderSwan Color", ["wsc"], ["ws"], ["wonderswancolor" "wsc" "wswanc"], ["mednafen_wswan"];
    "atari2600", "Atari 2600", "Atari - 2600", ["a26"], ["bin"], ["atari2600" "a2600" "2600" "atarivcs"], ["stella" "stella2014" "stella2023"];
    "atari7800", "Atari 7800", "Atari - 7800", ["a78"], ["bin"], ["atari7800" "a7800" "7800"], ["prosystem"];
    "lynx", "Atari Lynx", "Atari - Lynx", ["lnx" "lyx"], [], ["lynx" "atarilynx"], ["handy" "mednafen_lynx"];
    "coleco", "ColecoVision", "Coleco - ColecoVision", ["col"], ["bin" "rom"], ["coleco" "colecovision"], ["gearcoleco" "bluemsx"];
    "msx", "MSX", "Microsoft - MSX", ["mx1"], ["rom" "dsk" "cas" "m3u"], ["msx" "msx1"], ["bluemsx" "fmsx"];
    "msx2", "MSX2", "Microsoft - MSX2", ["mx2"], ["rom" "dsk" "cas" "m3u"], ["msx2"], ["bluemsx" "fmsx"];
    "c64", "Commodore 64", "Commodore - 64", ["d64" "t64" "g64" "crt" "d81"], ["prg" "tap" "m3u"], ["c64" "commodore64"], ["vice_x64" "vice_x64sc"];
    "amiga", "Amiga", "Commodore - Amiga", ["adf" "adz" "ipf" "lha"], ["dms" "hdf" "m3u"], ["amiga" "amiga500" "amiga1200" "amiga600" "commodoreamiga"], ["puae" "puae2021"];
    "zxspectrum", "ZX Spectrum", "Sinclair - ZX Spectrum", ["tzx" "z80"], ["tap" "sna" "dsk" "trd" "scl"], ["zxspectrum" "spectrum" "zx"], ["fuse"];
}

systems! {
    /// Further ones, whose games are for programs of their own ([`super::emulators`]) more
    /// than for RetroArch: [`super::look_at_all`] finds these too. A game of the
    /// PlayStation 3, of MS-DOS or of ScummVM is a folder as often as a file, which
    /// [`super::folders`] tells.
    MORE:
    "ps2", "PlayStation 2", "Sony - PlayStation 2", [], ["iso" "chd" "cso" "zso" "cue" "bin" "img" "mdf" "nrg" "gz" "m3u"], ["ps2" "sonyplaystation2"], ["pcsx2"];
    "ps3", "PlayStation 3", "Sony - PlayStation 3", [], ["iso"], ["ps3" "sonyplaystation3"], [];
    "wiiu", "Wii U", "Nintendo - Wii U", ["wua" "wud" "wux"], ["rpx"], ["wiiu" "nintendowiiu"], [];
    "3ds", "Nintendo 3DS", "Nintendo - Nintendo 3DS", ["3ds" "3dsx" "cci" "cxi" "zcci" "zcxi" "z3dsx"], [], ["3ds" "n3ds"], ["azahar" "citra"];
    "xbox", "Xbox", "Microsoft - Xbox", ["xiso"], ["iso"], ["xbox" "microsoftxbox"], [];
    "supergrafx", "SuperGrafx", "NEC - PC Engine SuperGrafx", ["sgx"], ["pce"], ["supergrafx" "sgfx" "pcenginesupergrafx"], ["mednafen_supergrafx" "mednafen_pce" "geargrafx"];
    "dos", "MS-DOS", "DOS", ["dosz"], ["exe" "com" "bat"], ["dos" "msdos" "pc" "dosbox"], ["dosbox_pure" "dosbox_core"];
    "scummvm", "ScummVM", "ScummVM", ["scummvm"], ["svm"], ["scummvm" "scumm"], ["scummvm"];
    "arcade", "Arcade", "MAME", [], [], ["arcade" "mame" "fbneo" "finalburnneo" "fba" "neogeo" "cps1" "cps2" "cps3"], ["mame"];
}
