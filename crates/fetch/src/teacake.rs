//! Teacake (github.com/OnCrumpet/Teacake, GPL-3.0-or-later): the program that runs
//! Android apps on Linux. It is fetched from its makers and run as a program of its own;
//! none of its code is here. What it is fetched for, and how it is told what to do, is in
//! Crumpet Fetch's installer.

use crate::platform::Arch;

/// A version of Teacake that Crumpet goes with, for one kind of processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub version: &'static str,
    /// Its archive (`teacake-<version>-<processor>.tar.gz`).
    pub url: &'static str,
    pub sha256: &'static str,
}

/// Can Teacake's engine keep the apps apart from the person's files, and from each other,
/// on this computer? It does so by Landlock's second version (Linux 5.19), and where that
/// is missing or switched off it runs them all the same, without. Here none is offered
/// then: that they are kept apart is what an app's page says of them.
pub fn keeps_apart() -> bool {
    #[cfg(target_os = "linux")]
    {
        // `landlock_create_ruleset`, by the number it has on every processor, asked for the
        // version alone (LANDLOCK_CREATE_RULESET_VERSION): it then makes nothing.
        const CREATE_RULESET: libc::c_long = 444;
        // SAFETY: no pointer is passed, and with that flag the call only answers a number.
        let version = unsafe { libc::syscall(CREATE_RULESET, std::ptr::null::<libc::c_void>(), 0usize, 1u32) };
        enough(version)
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// May Crumpet set Google Play up, where the person asks for it? It is Google's software,
/// which Droidloom supplies: should Google object, this is the one line to change. The setup
/// is then offered nowhere, and a Google Play that is there already is still opened.
pub const SETS_UP_GOOGLE_PLAY: bool = true;

/// What the person says yes to with Google Play's setup, kept with the other agreements.
pub fn googles_terms() -> crate::agreements::Agreement {
    crate::agreements::Agreement {
        key: "google-play".to_string(),
        name: "Google Play's terms of service".to_string(),
        url: "https://play.google.com/about/play-terms/".to_string(),
    }
}

/// What to tell the person before Google Play is set up on this device, a paragraph each.
/// They have to have said yes to it: see `plan::Action::SetUpGooglePlay`.
/// `for_microg`: it takes the place of microG, which the Android here has.
pub fn before_google_play(platform: &crate::platform::Platform, for_microg: bool) -> Vec<&'static str> {
    let mut said = vec![
        "This app comes from Google Play, which isn't on this computer yet. Crumpet Market can add it now. You only do this once.",
        "It downloads about 1.3 GB, which takes a few minutes, and your system asks for your password.",
    ];
    said.extend(what_the_system_does(platform));
    if for_microg {
        said.push("It takes the place of microG, which your Android apps use now.");
    }
    said.push("Google Play is Google's software, and not open source. It is supplied by the Droidloom project, which runs Android apps here, and not by Google. It connects to Google from then on, also before you sign in. You sign in there yourself: Crumpet Market never sees your account.");
    said
}

/// Kept with what the person said yes to for one install alone: that Android may start empty.
pub const STARTS_OVER: &str = "google-play: start over"; // (not shown)

/// What to tell the person before Android starts empty for Google Play, a paragraph each: a
/// question of its own, after [`before_google_play`], with No as its first answer.
pub fn before_a_fresh_android() -> [&'static str; 2] {
    [
        "Google Play needs a fresh Android. The Android apps you have in Droidloom now, and what you saved in them, will no longer be there.",
        "A copy of the old data is kept on this computer, where it takes up room. Crumpet Market can't bring it back for you.",
    ]
}

/// What adding something to Droidloom brings with it on this system.
pub fn what_the_system_does(platform: &crate::platform::Platform) -> Vec<&'static str> {
    let linux = platform.linux.as_ref();
    let mut said = Vec::new();
    // (Its packages can only be had together with all the others there.)
    if linux.is_some_and(|linux| linux.family == crate::platform::LinuxFamily::Arch) {
        said.push("On this system, it also installs all waiting system updates.");
    }
    if linux.is_some_and(|linux| linux.image) {
        said.push("You have to restart the computer once afterwards.");
    }
    said
}

/// What is known of Google Play on this Linux, where it runs in Droidloom, a whole Android
/// (Teacake tells: see the installer's `teacake::google_play_here`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayHere {
    /// Nobody asked, or this Teacake is older than the question. Nothing is said of Google
    /// Play then, and none of its apps is offered.
    #[default]
    Unknown,
    /// It can open an app's page.
    Ready,
    /// It is not here, and could be.
    CanBeSetUp,
    /// It could be, in an Android that starts empty: the one here has apps already, and was
    /// started without it (or with microG). Asked about on its own: see [`before_a_fresh_android`].
    StartsOver,
    WrongProcessor,
    NoGraphics,
    NoWayland,
}

impl PlayHere {
    /// Why no app can be had from Google Play here, for somebody who has heard of none of
    /// this. `None`: one can, or nothing is known.
    pub fn why_not(self, on_a_tv: bool) -> Option<&'static str> {
        Some(match self {
            PlayHere::Unknown | PlayHere::Ready => return None,
            PlayHere::CanBeSetUp | PlayHere::StartsOver if !SETS_UP_GOOGLE_PLAY => "This app comes from Google Play, which isn't on this computer",
            // (The system asks for a password in a window of its own, which no remote reaches.)
            PlayHere::CanBeSetUp | PlayHere::StartsOver if on_a_tv => {
                "This app comes from Google Play. To set that up, plug in a keyboard and mouse once and open Crumpet Market on the desktop"
            }
            PlayHere::CanBeSetUp | PlayHere::StartsOver => return None,
            PlayHere::WrongProcessor => "This app comes from Google Play, which can't run on this computer's processor",
            PlayHere::NoGraphics => "This app comes from Google Play, which can't run with this computer's graphics",
            PlayHere::NoWayland => {
                "This app comes from Google Play, which doesn't work in this kind of desktop session. Sign out, and choose the one with Wayland in its name where you sign in"
            }
        })
    }
}

/// Is this version of Landlock enough? (Below nought: there is none.)
#[cfg(target_os = "linux")]
fn enough(version: libc::c_long) -> bool {
    version >= 2
}

/// The first version whose engine keeps Android apps away from the desktop's password store.
pub const SAFE: &str = "0.1.3";

/// The one to fetch on a computer that has none. Always one that was tried with Crumpet,
/// never "the newest".
///
/// [None for 64-bit ARM: Teacake publishes one, but on 2026-12-26 nobody had run it. There,
/// only a computer that has Teacake already is offered Android apps.]
pub fn release(arch: Arch) -> Option<Release> {
    (arch == Arch::X86_64).then_some(Release {
        version: "0.1.4",
        url: "https://github.com/OnCrumpet/Teacake/releases/download/v0.1.4/teacake-0.1.4-x86_64.tar.gz",
        sha256: "cbe05b23c6b6ab8f76d57d4e91d7076595f5e0ac0f924408825c5f4602fc27c0",
    })
}

#[cfg(test)]
mod tests {
    use crate::platform::Arch;

    #[test]
    fn the_version_to_fetch_is_named_the_same_throughout() {
        let release = super::release(Arch::X86_64).unwrap();
        let version = release.version;
        assert!(!crate::version::is_newer(super::SAFE, version));
        assert_eq!(
            release.url,
            format!(
                "https://github.com/OnCrumpet/Teacake/releases/download/v{version}/teacake-{version}-x86_64.tar.gz"
            )
        );
        assert!(release.sha256.len() == 64 && release.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!([Arch::Aarch64, Arch::X86, Arch::Arm32].map(super::release), [None; 3], "none that was not tried");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_engine_that_could_not_keep_apps_apart_is_not_enough() {
        assert_eq!([-1, 0, 1, 2, 7].map(super::enough), [false, false, false, true, true]);
    }
}
