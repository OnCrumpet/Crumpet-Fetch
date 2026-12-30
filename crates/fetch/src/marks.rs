//! What a store ticks off on a game's page besides what is shown elsewhere: what makes it
//! playable for more people, its sound, its picture, the controllers it knows.
//!
//! Steam files these beside its other "categories", each by a number and a name in the
//! language that was asked for, so they are told by the number. The numbers and their
//! names are Valve's own list. [Read from `api.steampowered.com/IStoreBrowseService/
//! GetStoreCategories/v1` on 2026-12-29, and held against eight games' pages.]
//!
//! Left out because it is shown already or is of no use to somebody choosing a game:
//! Steam Cloud, achievements, full or partial controller support, trading cards, and
//! Steam Input, which only its programmers have any use for.

/// What a mark is about, for a client that shows them in groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Accessibility,
    Sound,
    Play,
    Controllers,
    Picture,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Accessibility => "Accessibility",
            Group::Sound => "Sound",
            Group::Play => "Sharing",
            Group::Controllers => "Controllers",
            Group::Picture => "Picture",
        }
    }
}

/// One thing a store says a game has. That one is missing says nothing: its makers may
/// only not have ticked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    TextSize,
    Subtitles,
    Captions,
    Colors,
    Contrast,
    CameraComfort,
    Difficulty,
    NoTimedInput,
    OwnPace,
    SaveAnytime,
    WithoutSight,
    NarratedMenus,
    KeyboardOnly,
    MouseOnly,
    TouchOnly,
    ChatToText,
    ChatToSpeech,
    VolumeControls,
    Stereo,
    Surround,
    HighQualityAudio,
    FamilySharing,
    RemotePlayTogether,
    ControllerAdvised,
    DualShock,
    DualSense,
    Hdr,
}

/// Every mark in the order they are shown in, group by group: Steam's numbers for it (a
/// PlayStation controller has one for its cable and one for Bluetooth), which group it is
/// in, and what it is called.
const ALL: [(Mark, &[u32], Group, &str); 27] = [
    (Mark::TextSize, &[64], Group::Accessibility, "Text size can be changed"),
    (Mark::Subtitles, &[65], Group::Accessibility, "Subtitles can be adjusted"),
    (Mark::Captions, &[13], Group::Accessibility, "Captions for speech and sounds"),
    (Mark::Colors, &[66], Group::Accessibility, "Does not rely on color alone"),
    (Mark::Contrast, &[82], Group::Accessibility, "Contrast can be changed"),
    (Mark::CameraComfort, &[67], Group::Accessibility, "Camera shake and motion can be reduced"),
    (Mark::Difficulty, &[78], Group::Accessibility, "Difficulty can be changed"),
    (Mark::NoTimedInput, &[74], Group::Accessibility, "Can be played without timed button presses"),
    (Mark::OwnPace, &[80], Group::Accessibility, "Play at your own pace"),
    (Mark::SaveAnytime, &[79], Group::Accessibility, "Save at any time"),
    (Mark::WithoutSight, &[81], Group::Accessibility, "Can be played without sight"),
    (Mark::NarratedMenus, &[71], Group::Accessibility, "Menus are read aloud"),
    (Mark::KeyboardOnly, &[75], Group::Accessibility, "Can be played with the keyboard alone"),
    (Mark::MouseOnly, &[76], Group::Accessibility, "Can be played with the mouse alone"),
    (Mark::TouchOnly, &[77], Group::Accessibility, "Can be played by touch alone"),
    (Mark::ChatToText, &[72], Group::Accessibility, "Voice chat is shown as text"),
    (Mark::ChatToSpeech, &[73], Group::Accessibility, "Text chat is read aloud"),
    (Mark::VolumeControls, &[68], Group::Sound, "Separate volume controls"),
    (Mark::Stereo, &[69], Group::Sound, "Stereo sound"),
    (Mark::Surround, &[70], Group::Sound, "Surround sound"),
    (Mark::HighQualityAudio, &[50], Group::Sound, "Extra high-quality sound"),
    (Mark::FamilySharing, &[62], Group::Play, "Can be shared with your Steam family"),
    (Mark::RemotePlayTogether, &[44], Group::Play, "Friends can join over the internet without owning it"),
    (Mark::ControllerAdvised, &[60], Group::Controllers, "Best with a controller"),
    (Mark::DualShock, &[55, 56], Group::Controllers, "PlayStation 4 controller (DualShock)"),
    (Mark::DualSense, &[57, 58], Group::Controllers, "PlayStation 5 controller (DualSense)"),
    (Mark::Hdr, &[61], Group::Picture, "Brighter picture on screens with HDR"),
];

impl Mark {
    fn row(self) -> &'static (Mark, &'static [u32], Group, &'static str) {
        ALL.iter().find(|(mark, ..)| *mark == self).unwrap_or(&ALL[0]) // (every mark has its row: see the tests)
    }

    /// What it says in plain words, in English.
    pub fn label(self) -> &'static str {
        self.row().3
    }

    pub fn group(self) -> Group {
        self.row().2
    }
}

/// These marks under the words over each group of them, in English, for a page that shows them.
pub fn grouped(marks: &[Mark]) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut groups: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for mark in marks {
        let group = mark.group().label();
        match groups.iter_mut().find(|(name, _)| *name == group) {
            Some((_, labels)) => labels.push(mark.label()),
            None => groups.push((group, vec![mark.label()])),
        }
    }
    groups
}

/// The marks among the numbers Steam files a game under: each once, in the order they are
/// shown in, whatever order Steam gave.
pub fn of_steam(numbers: &[u32]) -> Vec<Mark> {
    ALL.iter().filter(|(_, known, ..)| known.iter().any(|n| numbers.contains(n))).map(|(mark, ..)| *mark).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cyberpunk 2077's and Portal 2's numbers, as Steam gave them on 2026-12-29.
    #[test]
    fn a_games_marks_are_told_by_steams_numbers_each_once_and_in_order() {
        let cyberpunk = [2, 22, 28, 29, 64, 67, 66, 68, 78, 74, 55, 57, 58, 79, 69, 65, 70, 23, 61, 62];
        use Mark::*;
        let accessible = [TextSize, Subtitles, Colors, CameraComfort, Difficulty, NoTimedInput, SaveAnytime];
        let rest = [VolumeControls, Stereo, Surround, FamilySharing, DualShock, DualSense, Hdr];
        assert_eq!(of_steam(&cyberpunk), [&accessible[..], &rest[..]].concat());
        let portal = [2, 1, 9, 13, 51, 30, 55, 56, 57, 58, 59, 23, 44, 62];
        assert_eq!(of_steam(&portal), [Captions, FamilySharing, RemotePlayTogether, DualShock, DualSense]);
        // What is shown elsewhere (cloud saves, achievements, controllers) is not a mark.
        assert!(of_steam(&[22, 23, 28, 18, 9999]).is_empty());
    }

    #[test]
    fn marks_stand_under_the_words_over_their_group() {
        let some = [Mark::Subtitles, Mark::Colors, *of_steam(&[62]).first().unwrap()];
        let groups = grouped(&some);
        assert_eq!(groups[0], ("Accessibility", vec!["Subtitles can be adjusted", "Does not rely on color alone"]));
        assert_eq!((groups.len(), groups[1].0), (2, some[2].group().label()));
        assert!(grouped(&[]).is_empty());
    }

    #[test]
    fn every_mark_has_its_own_row_number_and_words_and_the_groups_stay_together() {
        for (n, (mark, numbers, group, label)) in ALL.iter().enumerate() {
            assert_eq!((mark.group(), mark.label()), (*group, *label), "{mark:?} has one row");
            for (other, other_numbers, other_group, other_label) in &ALL[n + 1..] {
                assert!(mark != other && label != other_label, "{mark:?} {other:?}");
                assert!(numbers.iter().all(|number| !other_numbers.contains(number)), "{mark:?} {other:?}");
                assert!(group <= other_group, "{mark:?} {other:?}");
            }
        }
    }
}
