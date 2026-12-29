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
use std::sync::{Arc, RwLock};

/// What the library says of them, for the sources that show it.
pub type Kept = Arc<RwLock<Vec<Favourite>>>;

/// Of all that is installed or marked, what only the library can say anything of.
pub fn kept(installed: &[InstalledApp], marked: &[Favourite]) -> Vec<Favourite> {
    let here = installed.iter().map(|app| Favourite {
        id: app.id.clone(),
        name: app.name.clone(),
        author: app.author.clone(),
        summary: app.summary.clone(),
        brought: false,
    });
    here.chain(marked.iter().cloned())
        .filter(|app| AppId::parse(&app.id).is_some_and(|id| id.source.lists_nothing()))
        .collect()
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
        let kept = self.kept.read().unwrap_or_else(|gone| gone.into_inner());
        let known = kept.iter().find(|app| AppId::parse(&app.id).is_some_and(|known| known.same(&id)));
        let Some(known) = known else {
            return Err(Error::Unsupported(match self.kind {
                SourceKind::XboxCloud => {
                    "Look for games in Xbox Cloud Gaming on Xbox's own page, xbox.com/play.".to_string()
                }
                _ => "Look for this game in Amazon's own app.".to_string(),
            }));
        };
        let mut app = AppSummary::new(id, known.name.clone());
        app.author = known.author.clone();
        app.summary = known.summary.clone();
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
        Ok(Some(match self.kind {
            SourceKind::XboxCloud => "This game runs on Microsoft's computers and is played in your browser. You need an Xbox Game Pass membership that has it, and for most games a controller. Nothing is downloaded, and it can be removed again from your library.".to_string(),
            _ => "Updates come from Amazon's own app.".to_string(),
        }))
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
