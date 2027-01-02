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
        version: "0.1.3",
        url: "https://github.com/OnCrumpet/Teacake/releases/download/v0.1.3/teacake-0.1.3-x86_64.tar.gz",
        sha256: "decc2ecc68ed864455bc5e195aaff6c719747e4df919392b1fa0d7aaa5cc3488",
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
