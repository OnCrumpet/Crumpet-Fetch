//! What the person has from a place that is no source any more (see
//! [`SourceKind::lists_nothing`]): the games of Amazon Games that are on this device, and
//! those in Xbox Cloud Gaming that they put among their apps or marked.
//!
//! Neither place lets its lists be used by others, so nothing is asked of either, and
//! nothing is found or offered here. Each game keeps a page, made of what the library says
//! of it, from which it is started and removed.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::library::{Favourite, InstalledApp};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, FormFactor, Os, Platform};
use crate::safety::{About, Fact, Mark};
use std::sync::{Arc, RwLock};

/// What the library says of them, for the sources that show it.
pub type Kept = Arc<RwLock<Vec<Known>>>;

/// Said of a game of Amazon's that Crumpet installed when it still did that. (One that
/// Amazon's own app or another launcher installed is updated there.)
pub const NO_MORE_UPDATES: &str = "Crumpet no longer updates this game.";

/// One of them, as the library has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    id: AppId,
    name: String,
    author: String,
    summary: String,
    /// Its source said once that it is for adults (see [`InstalledApp::adult`]).
    adult: bool,
    /// Among what is installed, and not only marked.
    here: bool,
}

/// What is known of them now: of all that is installed or marked, what only the library can
/// say anything of. One that was known `before` stays, as one that is not here.
pub fn kept(before: &[Known], installed: &[InstalledApp], marked: &[Favourite]) -> Vec<Known> {
    let theirs = |id: &str| AppId::parse(id).filter(|id| id.source.lists_nothing());
    let mut now: Vec<Known> = Vec::new();
    for app in installed {
        let Some(id) = theirs(&app.id) else { continue };
        let (name, author, summary) = (app.name.clone(), app.author.clone(), app.summary.clone());
        now.push(Known { id, name, author, summary, adult: app.adult, here: true });
    }
    // (A mark from an earlier version does not say whom it is for: what the entry said is
    // remembered while the app runs.)
    let was_for_adults = |id: &AppId| before.iter().any(|was| was.adult && was.id.same(id));
    for app in marked {
        let Some(id) = theirs(&app.id).filter(|id| !now.iter().any(|known| known.id.same(id))) else { continue };
        let (name, author, summary) = (app.name.clone(), app.author.clone(), app.summary.clone());
        now.push(Known { adult: app.adult || was_for_adults(&id), id, name, author, summary, here: false });
    }
    let gone = before.iter().filter(|was| !now.iter().any(|known| known.id.same(&was.id)));
    let gone: Vec<Known> = gone.map(|was| Known { here: false, ..was.clone() }).collect();
    now.extend(gone);
    now
}

pub struct Theirs {
    kind: SourceKind,
    kept: Kept,
    os: Os,
    tv: bool,
}

impl Theirs {
    pub fn new(kind: SourceKind, kept: Kept, platform: &Platform) -> Theirs {
        let tv = platform.os == Os::Linux && platform.form_factor == FormFactor::Tv;
        Theirs { kind, kept, os: platform.os, tv }
    }

    fn known(&self, key: &str) -> Option<Known> {
        let id = AppId::new(self.kind, key);
        let kept = self.kept.read().unwrap_or_else(|gone| gone.into_inner());
        kept.iter().find(|app| app.id.same(&id)).cloned()
    }

    /// Did Crumpet install this game of Amazon's, and is it still here?
    fn put_here(&self, key: &str) -> bool {
        self.kind == SourceKind::Amazon && self.known(key).is_some_and(|app| app.here)
    }
}

impl Source for Theirs {
    fn kind(&self) -> SourceKind {
        self.kind
    }

    fn available_on(&self, platform: &Platform) -> bool {
        match (self.kind, platform.os) {
            // A game in the cloud opens wherever there is a browser.
            (SourceKind::XboxCloud, os) => matches!(os, Os::Linux | Os::Windows | Os::MacOs | Os::Android),
            // All of Amazon's are for Windows. On Linux they run through Proton.
            (_, Os::Windows) => true,
            (_, Os::Linux) => platform.arch == Arch::X86_64,
            _ => false,
        }
    }

    fn readable_on(&self, _: &Platform) -> bool {
        true
    }

    fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let id = AppId::new(self.kind, key);
        let Some(known) = self.known(key) else {
            return Err(Error::Unsupported(match self.kind {
                SourceKind::XboxCloud => {
                    "Look for games in Xbox Cloud Gaming on Xbox's own page, xbox.com/play.".to_string()
                }
                _ => "Look for this game in Amazon's own app.".to_string(),
            }));
        };
        let mut app = AppSummary::new(id, known.name.clone());
        app.author = known.author;
        app.summary = known.summary;
        app.adult = known.adult;
        app.categories = vec!["games"];
        if self.kind == SourceKind::XboxCloud {
            app.homepage = super::xcloud::address(key, &known.name);
            // Microsoft: "Most games require a gamepad."
            // (news.xbox.com, "Getting started with Xbox Cloud Gaming", 2025-12-19)
            app.controls.gamepad = true;
        }
        Ok(app)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        self.summary(key)?;
        Ok(match self.kind {
            SourceKind::XboxCloud => Some("This game runs on Microsoft's computers and is played in your browser. You need an Xbox Game Pass membership that has it, and for most games a controller. Nothing is downloaded, and it can be removed again from your library.".to_string()),
            _ => self.put_here(key).then(|| NO_MORE_UPDATES.to_string()),
        })
    }

    /// In place of what is said of Amazon Games: nothing is downloaded or updated here.
    fn safety(&self, key: &str) -> Vec<Fact> {
        if !self.put_here(key) {
            return Vec::new();
        }
        let said = |about: About, text: &str| Fact {
            about,
            mark: Mark::Note,
            text: text.to_string(),
            permissions: Vec::new(),
        };
        vec![
            said(
                About::Download,
                "An earlier version of Crumpet downloaded it. Crumpet no longer downloads games from Amazon.",
            ),
            said(About::Updates, NO_MORE_UPDATES),
        ]
    }

    /// A game in the cloud can be put among the apps again, which is only a link. One of
    /// Amazon's has nothing to download.
    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let app = self.summary(key)?;
        if self.kind != SourceKind::XboxCloud {
            return Ok(Vec::new());
        }
        Ok(vec![Release {
            version: "web".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: app.name,
                size: 0,
                url: app.homepage,
                digest: None,
                info: Some(AssetInfo {
                    format: Format::WebApp,
                    os: TargetOs::Known(self.os),
                    arch: TargetArch::Any,
                    libc: None,
                    tv: self.tv,
                    debug: false,
                    android: None,
                }),
                adds_source: None,
                classic: false,
            }],
        }])
    }
}
