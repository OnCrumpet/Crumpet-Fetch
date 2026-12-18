//! The repositories Crumpet knows without being told: each with its address, the
//! fingerprint of the key it signs with, who runs it, and how its files are made.
//!
//! Every fingerprint here was read on 2026-12-18 from the page named beside it (the
//! repository's own, in its raw text) and is the one the repository's live
//! `entry.jar` was signed under that day, with one exception, said at its entry:
//! IzzyOnDroid, which did not answer from the network this was written on.
//!
//! F-Droid's own repository is not in this list: it is the source "F-Droid" (see
//! `source::fdroid`), read with the same reader under [`FDROID`].
//!
//! Which are on before the person chooses is [`Known::on`]: F-Droid's archive and
//! the makers' own repositories are off, IzzyOnDroid is on. Changing one is changing
//! that one word.
//!
//! Left out on purpose: sites that hand on other makers' files without their say
//! (APK mirror sites). They are not repositories of this kind and are not sources.

/// How the files in a repository come to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Built {
    /// The repository builds every app itself from its source code (F-Droid).
    FromSource,
    /// The repository hands on the file the app's developer built and signed
    /// (IzzyOnDroid).
    ByDeveloper,
    /// Whoever runs the repository makes the apps in it and publishes its own
    /// builds there (Bitwarden, Threema, Briar).
    ByOperator,
    /// Not known: a repository the person added.
    NotKnown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    /// Its short name in app ids: `repo:izzyondroid/org.example.app`.
    pub id: &'static str,
    pub name: &'static str,
    /// Who runs it and what it is, in one short line.
    pub about: &'static str,
    /// Who runs it, as the subject of a sentence.
    pub by: &'static str,
    pub address: &'static str,
    pub fingerprint: &'static str,
    pub built: Built,
    /// Searched before the person has chosen anything.
    pub on: bool,
    /// The page the fingerprint was read from.
    pub confirmed: &'static str,
}

/// F-Droid's own repository. Confirmed at
/// <https://f-droid.org/docs/Release_Channels_and_Signing_Keys/>.
pub const FDROID: Known = Known {
    id: "f-droid",
    name: "F-Droid",
    about: "Free and open-source Android apps, built from source by F-Droid",
    by: "F-Droid",
    address: "https://f-droid.org/repo",
    fingerprint: "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab",
    built: Built::FromSource,
    on: true,
    confirmed: "https://f-droid.org/docs/Release_Channels_and_Signing_Keys/",
};

const fn maker(
    id: &'static str,
    name: &'static str,
    about: &'static str,
    address: &'static str,
    fingerprint: &'static str,
    confirmed: &'static str,
) -> Known {
    Known { id, name, about, by: name, address, fingerprint, built: Built::ByOperator, on: false, confirmed }
}

pub const KNOWN: &[Known] = &[
    // [Not confirmed from IzzyOnDroid's own page: apt.izzysoft.de refused every
    // connection from the VPN this was written behind, and izzyondroid.org prints
    // no fingerprint. This one is from F-Droid's own client, which pins it for the
    // same address. It was not held against a live entry.jar either. A wrong
    // fingerprint here could only make the repository be refused, never trusted.]
    Known {
        id: "izzyondroid",
        name: "IzzyOnDroid",
        about: "Open-source apps as their developers built them, run by volunteers",
        by: "IzzyOnDroid",
        address: "https://apt.izzysoft.de/fdroid/repo",
        fingerprint: "3bf0d6abfeae2f401707b6d966be743bf0eee49c2561b9ba39073711f628937a",
        built: Built::ByDeveloper,
        on: true,
        confirmed: "https://gitlab.com/fdroid/fdroidclient/-/blob/master/libs/database/src/main/java/org/fdroid/repo/KnownRepos.kt",
    },
    Known {
        id: "f-droid-archive",
        name: "F-Droid Archive",
        about: "Older versions of the apps on F-Droid, kept by F-Droid",
        by: "F-Droid",
        address: "https://f-droid.org/archive",
        fingerprint: FDROID.fingerprint,
        built: Built::FromSource,
        on: false,
        confirmed: "https://f-droid.org/archive/index.html",
    },
    maker(
        "guardian-project",
        "Guardian Project",
        "Orbot and other privacy apps, from the Guardian Project",
        "https://guardianproject.info/fdroid/repo",
        "b7c2eefd8dac7806af67dfcd92eb18126bc08312a7f2d6f3862e46013c7a6135",
        "https://guardianproject.info/fdroid/",
    ),
    maker(
        "microg",
        "microG",
        "The open-source stand-in for Google Play services, from the microG project",
        "https://microg.org/fdroid/repo",
        "9bd06727e62796c0130eb6dab39b73157451582cbd138e86c468acc395d14165",
        "https://github.com/microg/GmsCore/wiki/Downloads",
    ),
    maker(
        "bitwarden",
        "Bitwarden",
        "The Bitwarden password manager, from Bitwarden",
        "https://mobileapp.bitwarden.com/fdroid/repo",
        "bc54ea6fd1cd5175bcccc47c561c5726e1c3ed7e686b6db4b18bac843a3efe6c",
        "https://mobileapp.bitwarden.com/fdroid/repo/index.html",
    ),
    maker(
        "threema",
        "Threema",
        "Threema Libre, the messenger without Google's services, from Threema",
        "https://releases.threema.ch/fdroid/repo",
        "5734e753899b25775d90fe85362a49866e05ac4f83c05bef5a92880d2910639e",
        "https://threema.com/en/faq/libre_installation",
    ),
    maker(
        "briar",
        "Briar",
        "The Briar messenger, from the Briar Project",
        "https://briarproject.org/fdroid/repo",
        "1fb874bee7276d28ecb2c9b06e8a122ec4bcb4008161436ce474c257cbf49bd6",
        "https://briarproject.org/installing-briar-via-f-droid/",
    ),
    // Molly publishes two repositories. This is the one without Google's
    // libraries, which is the one an F-Droid user would expect.
    maker(
        "molly",
        "Molly",
        "Molly-FOSS, a messenger built on Signal's code, from the Molly project",
        "https://molly.im/fdroid/foss/fdroid/repo",
        "5198daef37fc23c14d5ee32305b2af45787bd7df2034de33ad302bdb3446df74",
        "https://molly.im/fdroid/",
    ),
    maker(
        "futo",
        "FUTO",
        "Grayjay, FUTO Keyboard and other apps, from FUTO",
        "https://app.futo.org/fdroid/repo",
        "39d47869d29cbfce4691d9f7e6946a7b6d7e6ff4883497e6e675744ecdfa6d6d",
        "https://app.futo.org/fdroid/repo/",
    ),
    maker(
        "session",
        "Session",
        "The Session messenger, from Session",
        "https://fdroid.getsession.org/fdroid/repo",
        "db0e5297eb65cc22d6bd93c869943bdcfcb6a07dc69a48a0dd8c7ba698ec04e6",
        "https://fdroid.getsession.org/",
    ),
    maker(
        "kde",
        "KDE",
        "KDE's Android apps in their released versions, from KDE",
        "https://cdn.kde.org/android/stable-releases/fdroid/repo",
        "13784ba6c80ff4e2181e55c56f961eed5844cea16870d3b38d58780b85e1158f",
        "https://community.kde.org/Android/F-Droid",
    ),
    maker(
        "newpipe",
        "NewPipe",
        "NewPipe as its own team builds it, from Team NewPipe",
        "https://archive.newpipe.net/fdroid/repo",
        "e2402c78f9b97c6c89e97db914a2751fda1d02fe2039cc0897a462bdb57e7501",
        "https://newpipe.net/FAQ/tutorials/install-add-fdroid-repo/",
    ),
    maker(
        "brave",
        "Brave",
        "The Brave browser, from Brave",
        "https://brave-browser-apk-release.s3.brave.com/fdroid/repo",
        "3c60de135aa19ec949e998469c908f7171885c1e2805f39eb403ddb0f37b4bd2",
        "https://brave-browser-apk-release.s3.brave.com/fdroid/repo/index.html",
    ),
    maker(
        "ironfox",
        "IronFox",
        "The IronFox browser, from the IronFox project",
        "https://fdroid.ironfoxoss.org/fdroid/repo",
        "c5e291b5a571f9c8cd9a9799c2c94e02ec9703948893f2ca756d67b94204f904",
        "https://ironfoxoss.org/download/",
    ),
    maker(
        "collabora",
        "Collabora Office",
        "Collabora Office for documents, spreadsheets and slides, from Collabora",
        "https://pkgs.collaboraoffice.com/downloads/fdroid/repo",
        "573258c84e149b5f4d9299e7434b2b69a8410372921d4ae586ba91ec767892cc",
        "https://www.collaboraoffice.com/downloads/fdroid/repo/",
    ),
    maker(
        "simplex",
        "SimpleX Chat",
        "The SimpleX Chat messenger, from its developers",
        "https://app.simplex.chat/fdroid/repo",
        "9f358ff284d1f71656a2bfaf0e005deae6aa14143720e089f11ff2ddcfeb01ba",
        "https://simplex.chat/fdroid/",
    ),
    maker(
        "fedilab",
        "Fedilab",
        "Fedilab and its sister apps for the fediverse, from their developer",
        "https://fdroid.fedilab.app/repo",
        "11f0a69910a4280e2cd3ccc3146337d006be539b18e1a9feace15ff757a94feb",
        "https://fdroid.fedilab.app/repo/",
    ),
];

/// The built-in repository at this address, if it is one (F-Droid's own too).
pub fn at(address: &str) -> Option<&'static Known> {
    let address = address.trim_end_matches('/');
    std::iter::once(&FDROID).chain(KNOWN).find(|known| known.address.eq_ignore_ascii_case(address))
}

pub fn by_id(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.id == id)
}
