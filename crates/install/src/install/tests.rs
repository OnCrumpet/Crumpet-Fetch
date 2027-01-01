//! Tests of planning an install, carrying it out, starting programs and unpacking
//! AppImages. Programs are stand-ins written by the tests; nothing real is installed.

use super::*;
use crumpet_fetch::asset::{AssetInfo, Format};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::Platform;

pub(super) mod planning_and_installing {
    use super::*;
    use crumpet_fetch::asset::classify;
    use crumpet_fetch::http::hex;
    use sha2::{Digest, Sha256};
    use std::cell::RefCell;

    struct Fake(&'static [u8]);
    impl Http for Fake {
        // Nothing is read but the list of run recipes, which a Windows install
        // asks for, and which is not to be had here.
        fn get(&self, url: &str) -> Result<String> {
            // (The newer list, then the one older releases read; each at its new home
            // first, then where it was: see `moved`.)
            assert!(
                url == crumpet_fetch::runrecipe::SHARED
                    || url == crumpet_fetch::runrecipe::SHARED_BEFORE
                    || crumpet_fetch::moved::new_home(crumpet_fetch::runrecipe::SHARED).as_deref() == Some(url),
                "{url}"
            );
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, _: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::create_dir_all(dest.parent().unwrap())?;
            std::fs::write(dest, self.0)?;
            assert!(progress(self.0.len() as u64, Some(self.0.len() as u64)));
            Ok(hex(&Sha256::digest(self.0)))
        }
    }

    fn asset(name: &str, digest: Option<String>) -> Asset {
        Asset {
            name: name.to_string(),
            size: 4,
            url: format!("https://example.invalid/{name}"),
            digest,
            info: None,
            adds_source: None,
            classic: false,
        }
    }

    /// A torrent file published with its checksum is fetched and checked by Crumpet Market,
    /// and only then handed on; one that differs is refused; a magnet link or a file
    /// without a checksum has nothing to check.
    #[test]
    fn a_torrent_file_with_a_checksum_is_checked_before_a_client_gets_it() {
        const TORRENT: &[u8] = b"d8:announce30:udp://tracker.example.org:13374:infod6:lengthi300e4:name6:My App12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";
        let dirs = temp_dirs("checked-torrent");
        let right = format!("sha256:{}", hex(&Sha256::digest(TORRENT)));
        let (file, magnet) =
            checked_torrent(&Fake(TORRENT), &asset("app.torrent", Some(right)), &dirs).unwrap().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), TORRENT);
        assert!(magnet.starts_with("magnet:?xt=urn:btih:") && magnet.contains("&dn=My%20App"), "{magnet}");
        let wrong = format!("sha256:{}", "0".repeat(64));
        let refused = checked_torrent(&Fake(TORRENT), &asset("app.torrent", Some(wrong)), &dirs);
        assert!(matches!(refused, Err(Error::DigestMismatch { .. })), "{refused:?}");
        assert!(!file.exists(), "a wrong one is not kept");
        assert!(checked_torrent(&Fake(TORRENT), &asset("app.torrent", None), &dirs).unwrap().is_none());
        let mut magnet_asset = asset("app", Some(format!("sha256:{}", "0".repeat(64))));
        magnet_asset.url = "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a".into();
        assert!(checked_torrent(&Fake(TORRENT), &magnet_asset, &dirs).unwrap().is_none());
        let _ = std::fs::remove_dir_all(dirs.cache.parent().unwrap());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_usual_browser_is_the_one_a_web_app_opens_in_when_it_can() {
        let dirs = temp_dirs("web-usual");
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for program in ["chromium", "brave-browser", "firefox"] {
            std::fs::write(bin.join(program), "").unwrap();
        }
        let dirs = Dirs { programs: vec![bin.clone()], ..dirs };
        let lists = dirs.config.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&lists).unwrap();
        let usual = |entry: &str| {
            let text = format!("[Added Associations]\nx-scheme-handler/https=other.desktop;\n\n[Default Applications]\ntext/html={entry}\nx-scheme-handler/https={entry};chromium.desktop;\n");
            std::fs::write(lists.join("mimeapps.list"), text).unwrap();
        };
        // Brave is the usual browser and can do it: Brave, though Chromium is here too.
        usual("brave-browser.desktop");
        assert_eq!(default_browser(&dirs).as_deref(), Some("brave-browser"));
        assert_eq!(find_app_browser(&dirs).unwrap().program, bin.join("brave-browser"));
        // Firefox is the usual browser and cannot: one that is installed and can.
        usual("firefox.desktop");
        assert_eq!(default_browser(&dirs).as_deref(), Some("firefox"));
        assert_eq!(find_app_browser(&dirs).unwrap().program, bin.join("chromium"));
        // Only Firefox here: none, and the store offers one to install.
        std::fs::remove_file(bin.join("chromium")).unwrap();
        std::fs::remove_file(bin.join("brave-browser")).unwrap();
        assert_eq!(find_app_browser(&dirs), None);
        let arch = Platform::preset("linux-x64-arch").unwrap();
        let offered = |sources: &[SourceKind]| app_browser_to_install(&arch, sources).map(|id| id.to_string());
        assert_eq!(offered(&[SourceKind::Flathub, SourceKind::Pacman]).as_deref(), Some("pacman:chromium"));
        assert_eq!(offered(&[SourceKind::Flathub]).as_deref(), Some("flathub:org.chromium.Chromium"));
        assert_eq!(offered(&[SourceKind::GitHub]), None);
        assert_eq!(app_browser_to_install(&Platform::preset("windows-x64").unwrap(), &[SourceKind::Winget]), None);
        // An odd list names no browser.
        assert_eq!(browser_in_list("[Default Applications]\nx-scheme-handler/https=../../x y.desktop\n"), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn two_games_of_one_cloud_site_are_two_apps() {
        use crumpet_fetch::source::xcloud::address;
        assert_eq!(site_id("https://tsn.ca/live"), "web:tsn.ca");
        assert_eq!(site_id("https://www.xbox.com/play"), "web:www.xbox.com");
        let dirs = temp_dirs("xcloud");
        let entries = [("9AAAAAAAAAA1", "Copper Tides"), ("9AAAAAAAAAA2", "Night Orchard")].map(|(id, name)| {
            let url = address(id, name);
            assert_eq!(site_id(&url), format!("xcloud:{id}"));
            write_web_shortcut(&dirs, &site_id(&url), name, &url).unwrap()
        });
        assert_ne!(entries[0], entries[1]);
        let text = std::fs::read_to_string(&entries[1]).unwrap();
        assert!(text.contains("X-Crumpet-App=xcloud:9AAAAAAAAAA2") && text.contains("Name=Night Orchard"), "{text}");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn links_go_to_ubuntu_touchs_own_opener_where_there_is_no_other() {
        use super::super::menu::link_opener;
        let bin = temp_dirs("link-opener").cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(link_opener(bin.as_os_str()), None);
        std::fs::write(bin.join("lomiri-url-dispatcher"), "").unwrap();
        assert_eq!(link_opener(bin.as_os_str()), Some(bin.join("lomiri-url-dispatcher")));
        std::fs::write(bin.join("xdg-open"), "").unwrap();
        assert_eq!(link_opener(bin.as_os_str()), Some(bin.join("xdg-open")));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_website_gets_a_window_of_its_own_where_a_browser_can_give_it_one() {
        // Only Firefox, or nothing: the site opens in the usual browser, as before.
        let plain = temp_dirs("web-plain");
        assert_eq!(find_app_browser(&plain), None);
        let entry = write_web_shortcut(&plain, "web:plex.tv", "Plex", "https://plex.tv/").unwrap();
        let text = std::fs::read_to_string(entry).unwrap();
        assert!(text.contains("xdg-open\" \"https://plex.tv/\"") && !text.contains("--app="), "{text}");

        // Chromium on the PATH: the entry starts it on the site as an app, and says
        // what that window is called so the desktop gives it the site's icon.
        let mut dirs = temp_dirs("web-app");
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("chromium"), "").unwrap();
        dirs.programs = vec![bin.clone()];
        let browser = find_app_browser(&dirs).unwrap();
        assert_eq!(browser.args("https://plex.tv/"), ["--app=https://plex.tv/"]);
        // (Chosen for web apps: by default the system's own browser is, and this one's
        // has none.)
        choose_web_browser("chromium");
        let entry = write_web_shortcut(&dirs, "web:plex.tv", "Plex", "https://plex.tv/").unwrap();
        let text = std::fs::read_to_string(entry).unwrap();
        assert!(
            text.contains(&format!("Exec=\"{}\" \"--app=https://plex.tv/\"", bin.join("chromium").display())),
            "{text}"
        );
        assert!(text.contains("StartupWMClass=chrome-plex.tv__-Default\n"), "{text}");

        // Firefox chosen: the site opens in a tab of it, with no window of its own.
        std::fs::write(bin.join("firefox"), "").unwrap();
        choose_web_browser("firefox");
        let opener = web_opener(&dirs).unwrap();
        assert_eq!(
            (opener.browser.name, opener.args("https://plex.tv/")),
            ("Firefox", vec!["https://plex.tv/".to_string()])
        );
        assert!(!opener.browser.own_window() && opener.window_class("https://plex.tv/").is_none());
        // Chosen but not here: the system's own browser, here Firefox, by its menu entry.
        choose_web_browser("vivaldi");
        let lists = dirs.config.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&lists).unwrap();
        std::fs::write(lists.join("mimeapps.list"), "[Default Applications]\nx-scheme-handler/https=firefox.desktop\n")
            .unwrap();
        assert_eq!(web_opener(&dirs).map(|opener| opener.browser.key), Some("firefox"));
        assert_eq!(system_web_browser(&dirs).map(|browser| browser.key), Some("firefox"));
        let keys: Vec<&str> = installed_web_browsers(&dirs).iter().map(|opener| opener.browser.key).collect();
        assert_eq!(keys, ["firefox", "chromium"]);
        // Named by the list but not on the device (Bazzite's list names Firefox): none.
        std::fs::remove_file(bin.join("firefox")).unwrap();
        assert_eq!(system_web_browser(&dirs).map(|browser| browser.key), None);
        std::fs::write(bin.join("firefox"), "").unwrap();
        // Where each comes from, of the sources in use.
        let brave = KNOWN_BROWSERS.iter().find(|browser| browser.key == "brave").unwrap();
        assert_eq!(
            brave.install_id(&[SourceKind::Pacman, SourceKind::Flathub]).map(|id| id.to_string()).as_deref(),
            Some("flathub:com.brave.Browser")
        );
        choose_web_browser("");

        // Chrome as a Flatpak does as well.
        let mut dirs = temp_dirs("web-flatpak");
        std::fs::create_dir_all(dirs.flatpak_roots[0].join("app").join("com.google.Chrome")).unwrap();
        dirs.programs.clear();
        let browser = find_app_browser(&dirs).unwrap();
        assert_eq!(browser.args("https://youtube.com/"), ["run", "com.google.Chrome", "--app=https://youtube.com/"]);
        assert_eq!(browser.window_class("https://music.youtube.com/"), "chrome-music.youtube.com__-Default");
    }

    #[test]
    fn what_the_system_looks_after_is_removed_alone_or_not_at_all() {
        let said = |id: &str, preset: &str| {
            removal(&AppId::parse(id).unwrap(), &Platform::preset(preset).unwrap()).map(|r| r.command)
        };
        assert_eq!(said("pacman:vlc", "linux-x64-arch").as_deref(), Some("sudo pacman -Rns --noconfirm vlc"));
        assert_eq!(said("dnf:vlc", "linux-x64-fedora").as_deref(), Some("sudo dnf remove -y vlc"));
        assert_eq!(said("apt:vlc", "linux-x64-debian").as_deref(), Some("sudo apt-get remove -y vlc"));
        assert_eq!(said("snap:vlc", "linux-x64-debian").as_deref(), Some("sudo snap remove vlc"));
        // What the person is told refused is a name they know, never an option.
        let spoken = |id: &str| super::remove::spoken_of(&said(id, "linux-x64-debian").unwrap()).to_string();
        assert_eq!((spoken("openstore:tele.ubports"), spoken("snap:vlc")), ("Ubuntu Touch".into(), "snap".into()));
        // Nothing the store cannot name plainly, and nothing it does not know how to remove.
        assert_eq!(said("github:kestrel-sh/kestrel", "linux-x64-debian"), None);
        let mut image = Platform::preset("linux-x64-fedora").unwrap();
        image.linux.as_mut().unwrap().image = true;
        let layered = removal(&AppId::parse("dnf:vlc").unwrap(), &image).unwrap();
        assert_eq!(layered.command, "sudo rpm-ostree uninstall vlc");
        // apt is rehearsed: what else would go is found, and stops the removal.
        let apt =
            removal(&AppId::parse("apt:python3").unwrap(), &Platform::preset("linux-x64-debian").unwrap()).unwrap();
        assert_eq!(apt.rehearsal.as_deref(), Some("apt-get -s remove python3"));
        let rehearsal = "Reading package lists...\nRemv python3 [3.11.2-1]\nRemv gnome-shell:amd64 [43.9]\nRemv ubuntu-desktop [1.5]\n";
        assert_eq!(removed_with(rehearsal, "python3"), ["gnome-shell", "ubuntu-desktop"]);
        assert!(removed_with("Remv vlc:amd64 [3.0]\n", "vlc").is_empty());
        // A package installed from a maker's file goes with what it set up for itself
        // under /etc (Chrome's software source), rehearsed and swept the same way.
        let debian = Platform::preset("linux-x64-debian").unwrap();
        let chrome = removal_purging(&AppId::parse("apt:google-chrome-stable").unwrap(), &debian).unwrap();
        assert_eq!(chrome.command, "sudo apt-get purge -y google-chrome-stable");
        assert_eq!(chrome.rehearsal.as_deref(), Some("apt-get -s remove google-chrome-stable"));
        assert!(chrome.sweep.is_some());
        let fedora = Platform::preset("linux-x64-fedora").unwrap();
        let dnf = removal_purging(&AppId::parse("dnf:vlc").unwrap(), &fedora).unwrap();
        assert_eq!(dnf.command, "sudo dnf remove -y vlc");
        // dnf is rehearsed too: what it would take away because it needs the package
        // stops the removal; what nothing needs once it is gone goes with it.
        assert_eq!(dnf.rehearsal.as_deref(), Some("dnf remove --assumeno vlc"));
        let alone = "Package   Arch   Version   Repository   Size\nRemoving:\n vlc   x86_64   1:3.0.24   fedora   1 KiB\nRemoving unused dependencies:\n vlc-libs   x86_64   1:3.0.24   fedora   9 MiB\n\nOperation aborted by the user.\n";
        assert!(removed_with(alone, "vlc").is_empty());
        let needed = "Removing:\n gtk3   x86_64   3.24   fedora   1 MiB\nRemoving dependent packages:\n gnome-shell   x86_64   47   fedora   9 MiB\n";
        assert_eq!(removed_with(needed, "gtk3"), ["gnome-shell"]);
    }

    /// Found on a Debian: "Uninstall" on apt's VLC removed the package `vlc` alone,
    /// which only asks for the others. `/usr/bin/vlc` and 107 packages stayed, and
    /// the page said it was gone.
    #[test]
    fn what_came_with_an_apt_app_goes_with_it_and_nothing_else_does() {
        let apt = removal(&AppId::parse("apt:vlc").unwrap(), &Platform::preset("linux-x64-debian").unwrap()).unwrap();
        let sweep = apt.sweep.expect("apt is asked what would go unused");
        assert_eq!(sweep.before, "apt-get -s autoremove");
        assert_eq!(sweep.with, "apt-get -s remove --auto-remove vlc");
        // Unused already, before VLC is touched: not VLC's, and not asked for.
        let before = "Reading package lists...\nRemv linux-image-6.12.1-amd64 [6.12.1-1]\nRemv libold1 [1.0]\n";
        let with = "Reading package lists...\nThe following packages will be REMOVED:\n  vlc vlc-bin\n\
                    Remv vlc [3.0.21-10]\nRemv vlc-bin [3.0.21-10]\nRemv vlc-plugin-qt:amd64 [3.0.21-10]\n\
                    Remv libvlc5:i386 [3.0.21-10]\nRemv libold1 [1.0]\nRemv linux-image-6.12.1-amd64 [6.12.1-1]\n";
        assert_eq!(brought_along(before, with, "vlc"), ["vlc-bin", "vlc-plugin-qt:amd64", "libvlc5:i386"]);
        // Nothing apt could say, nothing more taken.
        assert!(brought_along("", "", "vlc").is_empty());
        // The other tools remove the one package, as before.
        let pacman =
            removal(&AppId::parse("pacman:vlc").unwrap(), &Platform::preset("linux-x64-arch").unwrap()).unwrap();
        assert_eq!(pacman.sweep, None);
    }

    /// An app that is sold: its page until it is bought, and then the file, which the store
    /// says the address of and the signed list the checksum.
    #[test]
    fn an_app_bought_at_an_added_store_is_fetched_with_the_sign_in_and_held_to_its_checksum() {
        use crumpet_fetch::source::live::{AddedStore, Bought, Live, SignIn};
        use crumpet_fetch_accounts::secrets::{Keeper, Place, Vault};
        use crumpet_fetch_accounts::store_account;
        /// A keyring with one sign-in in it.
        struct SignedIn;
        impl Vault for SignedIn {
            fn place(&self) -> Place {
                Place::Keyring
            }
            fn get(&self, _: &str) -> Result<Option<String>> {
                Ok(Some(r#"{"orchard-id":{"access":"KEY","from":"https://orchard.example/token"}}"#.into()))
            }
            fn set(&self, _: &str, _: &str) -> Result<()> {
                Ok(())
            }
            fn forget(&self, _: &str) -> Result<()> {
                Ok(())
            }
        }
        struct Orchard(&'static [u8]);
        impl Http for Orchard {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
                assert_eq!(authorization, "Bearer KEY");
                Ok(match url {
                    "https://orchard.example/owned" => r#"{"apps":["cider"]}"#,
                    "https://orchard.example/files?app=cider&version=1&file=cider-x86_64.AppImage" => {
                        r#"{"url":"https://files.example/once"}"#
                    }
                    other => panic!("{other}"),
                }
                .into())
            }
            fn download(&self, url: &str, to: &Path, how: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                assert_eq!(url, "https://files.example/once");
                Fake(self.0).download(url, to, how)
            }
        }
        let dirs = temp_dirs("bought");
        let at = |what: &str| format!("https://orchard.example/{what}");
        let store = AddedStore {
            slug: "orchard".into(),
            id: "orchard-id".into(),
            name: "Orchard".into(),
            live: Live {
                owned: at("owned"),
                files: at("files"),
                sign_in: Some(SignIn { device: at("device"), token: at("token"), ..Default::default() }),
                ..Default::default()
            },
        };
        let file = |digest: &[u8]| Asset {
            url: Bought {
                store: "orchard".into(),
                app: "cider".into(),
                version: "1".into(),
                file: "cider-x86_64.AppImage".into(),
            }
            .written(),
            ..asset("cider-x86_64.AppImage", Some(format!("sha256:{}", hex(&Sha256::digest(digest)))))
        };
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let install = |asset: &Asset| {
            let info = crumpet_fetch::asset::classify(&asset.name).unwrap();
            let made = plan(asset, &info, &platform);
            execute(&made, asset, &Orchard(b"cider"), &dirs, &|_| Ok(()), &mut |_, _| true)
        };
        let genuine = file(b"cider");
        let refused = install(&genuine).unwrap_err().to_string();
        assert!(refused.contains("Sign in to orchard first"), "{refused}");
        let keeper = Keeper::new(std::sync::Arc::new(SignedIn));
        let lent = store_account::lend_for(&Orchard(b""), &keeper, &[store], &genuine.url).unwrap();
        let other = install(&file(b"something else"));
        let done = install(&genuine);
        drop(lent);
        assert!(matches!(other, Err(Error::DigestMismatch { .. })), "{other:?}");
        assert!(done.unwrap().message.contains("Checksum verified"));

        // Not bought: its page is opened, and only ever a page.
        let opened = RefCell::new(Vec::new());
        let open = |page: &Path| {
            opened.borrow_mut().push(page.display().to_string());
            Ok(())
        };
        for (page, opens) in
            [("https://orchard.example/buy", true), ("file:///etc/passwd", false), ("http://a.example/", false)]
        {
            let made = InstallPlan { action: Action::OpenStore, ..plan_of_a_page() };
            let sold = Asset { url: format!("crumpet-buy:{page}"), ..asset("Orchard", None) };
            let done = execute(&made, &sold, &Orchard(b""), &dirs, &open, &mut |_, _| true);
            assert_eq!(done.is_ok(), opens, "{page}");
        }
        assert_eq!(*opened.borrow(), ["https://orchard.example/buy"]);
    }

    /// The plan of a hand-over to another store, for its other fields.
    fn plan_of_a_page() -> InstallPlan {
        let steam = Asset { url: "steam://install/620".into(), ..asset("Steam", None) };
        let info = AssetInfo {
            format: Format::StoreApp,
            os: crumpet_fetch::asset::TargetOs::Known(crumpet_fetch::platform::Os::Linux),
            arch: crumpet_fetch::asset::TargetArch::Unknown,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        };
        plan(&steam, &info, &Platform::preset("linux-x64-debian").unwrap())
    }

    #[test]
    fn handing_over_to_another_store_opens_its_link_and_downloads_nothing() {
        let dirs = temp_dirs("handoff");
        let link = |url: &str| Asset {
            name: "Install with Steam".into(),
            size: 0,
            url: url.into(),
            digest: None,
            info: Some(AssetInfo {
                format: Format::StoreApp,
                os: crumpet_fetch::asset::TargetOs::Known(crumpet_fetch::platform::Os::Linux),
                arch: crumpet_fetch::asset::TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        };
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let asset = link("steam://install/620");
        let made = plan(&asset, asset.info.as_ref().unwrap(), &platform);
        assert!(made.action == Action::OpenStore && made.verb == "Install with Steam");
        let opened = RefCell::new(Vec::new());
        let open = |path: &Path| {
            opened.borrow_mut().push(path.to_path_buf());
            Ok(())
        };
        let outcome = execute(&made, &asset, &Fake(b""), &dirs, &open, &mut |_, _| true).unwrap();
        assert_eq!(opened.borrow()[0].to_str(), Some("steam://install/620"));
        assert!(outcome.file.is_none() && outcome.message.starts_with("Steam is taking it from here"));
        assert!(!dirs.downloads.exists(), "nothing was downloaded");

        // Only a store's own link followed by a number is ever opened.
        for bad in [
            "steam://install/620/../x",
            "steam://run/620",
            "file:///etc/passwd",
            "https://example.com/app/620",
            "steam://install/",
        ] {
            assert!(!store_link_ok(bad), "{bad}");
            let asset = link(bad);
            assert!(execute(&made, &asset, &Fake(b""), &dirs, &open, &mut |_, _| true).is_err(), "{bad}");
        }
        assert!(store_link_ok("macappstore://apps.apple.com/app/id6746662575"));
        assert_eq!(opened.borrow().len(), 1);
        // A model handed to PocketPal AI where that is not installed: it is what goes in first.
        let model =
            link("pocketpal://hub/run?repo_id=ggml-org%2FQwen3.5-4B-GGUF&filename=Qwen3.5-4B-Q4_K_M.gguf&source=hf");
        let nobody = |_: &Path| Err(Error::Unsupported("Nothing on this device can show that address.".to_string()));
        let missing = execute(&made, &model, &Fake(b""), &dirs, &nobody, &mut |_, _| true).unwrap_err();
        let Error::Told(told) = missing else { panic!("{missing}") };
        assert!(matches!(&told.action, crumpet_fetch::told::Action::InstallFirst(app) if app.name == "PocketPal AI"));
        let outcome = execute(&made, &model, &Fake(b""), &dirs, &open, &mut |_, _| true).unwrap();
        assert!(outcome.message.starts_with("PocketPal AI is taking it"), "{}", outcome.message);
        let mac = link("macappstore://apps.apple.com/app/id1");
        assert_eq!(plan(&mac, mac.info.as_ref().unwrap(), &platform).verb, "Get on the App Store");
        // The Microsoft Store: its own scheme and a product id, nothing else after it.
        assert!(store_link_ok("ms-windows-store://pdp/?ProductId=9NCBCSZSJRSB"));
        assert!(store_link_ok("https://apps.microsoft.com/detail/XPDC2RH70K22MN"));
        assert!(store_link_ok("https://www.gog.com/en/game/the_witcher_3_wild_hunt_game"));
        assert!(!store_link_ok("https://www.gog.com/en/game/../../account"));
        assert!(store_link_ok("https://store.epicgames.com/en-US/p/tidewater-1a2b3c"));
        assert!(!store_link_ok("https://store.epicgames.com/en-US/p/../../account"));
        assert!(!store_link_ok("https://store.epicgames.com.example/en-US/p/tidewater"));
        assert!(store_link_ok("https://www.xbox.com/play/games/glass-tramway/9DEMOCLOUD01"));
        assert!(!store_link_ok("https://www.xbox.com/play/games/../9DEMOCLOUD01"));
        assert!(!store_link_ok("https://www.xbox.com/play/games/glass-tramway/9DEMOCLOUD01/buy"));
        assert!(!store_link_ok("https://www.xbox.com/play/games/a?x=b#/9DEMOCLOUD01"));
        assert!(!store_link_ok("https://www.gog.com/en/game/x?redirect=elsewhere"));
        assert!(store_link_ok("https://play.google.com/store/apps/details?id=org.mozilla.firefox"));
        assert!(!store_link_ok("https://play.google.com/store/apps/details?id=org.mozilla.firefox&referrer=x"));
        assert!(!store_link_ok("https://play.google.com/store/search?q=firefox"));
        let model = "pocketpal://hub/run?repo_id=ggml-org%2FQwen3.5-4B-GGUF&filename=Qwen3.5-4B-Q4_K_M.gguf&source=hf";
        assert!(store_link_ok(model));
        assert!(!store_link_ok("pocketpal://hub/run?repo_id=ggml-org%2F..%2Fx&filename=a.gguf&source=hf"));
        assert!(!store_link_ok(&model.replace("&source", "&token=x&source")));
        assert!(!store_link_ok("pocketpal://hub/chat?repo_id=ggml-org%2Fa&filename=a.gguf&source=hf"));
        for bad in [
            "ms-windows-store://pdp/?ProductId=",
            "ms-windows-store://pdp/?ProductId=9NCBCSZSJRSB&mode=mini",
            "ms-windows-store://pdp/?ProductId=9ncbcszsjrsb",
            "ms-windows-store://navigatetopage/?Id=Gaming",
            "ms-settings:privacy",
        ] {
            assert!(!store_link_ok(bad), "{bad}");
        }
        let windows = link("ms-windows-store://pdp/?ProductId=9NCBCSZSJRSB");
        assert_eq!(plan(&windows, windows.info.as_ref().unwrap(), &platform).verb, "Get from the Microsoft Store");
    }

    #[test]
    fn the_store_puts_itself_in_the_app_menu_once_and_follows_its_file() {
        let dirs = temp_dirs("self");
        let program = Path::new("/home/someone/My Apps/bilby-v0.1.3-x86_64.AppImage");
        assert!(register_self(&dirs, program, b"png").unwrap(), "the first run writes the entry");
        let entry = std::fs::read_to_string(self_entry_path(&dirs)).unwrap();
        assert!(entry.contains("\nName=Crumpet Market\n"));
        // What it is asked to open comes after it, and it says it opens torrents and
        // Flathub's install links.
        assert!(entry.contains("\nExec=\"/home/someone/My Apps/bilby-v0.1.3-x86_64.AppImage\" %u\n"), "{entry}");
        assert!(entry.contains(&format!("\nMimeType={}\n", super::OPENS)), "{entry}");
        assert!(
            super::OPENS.contains("x-scheme-handler/magnet;") && super::OPENS.contains("application/vnd.flatpak.ref;")
        );
        // Joined piece by piece, as the code does, so the separators agree on every system.
        let icons = ["icons", "hicolor", "512x512", "apps"]
            .iter()
            .fold(dirs.menu.parent().unwrap().to_path_buf(), |path, part| path.join(part));
        let icon_named_in = |entry: &str| -> PathBuf {
            PathBuf::from(entry.lines().find_map(|line| line.strip_prefix("Icon=")).unwrap())
        };
        let icon = icon_named_in(&entry);
        assert_eq!(icon.parent(), Some(icons.as_path()), "{entry}");
        assert_eq!(std::fs::read(&icon).unwrap(), b"png");
        assert_eq!(
            std::fs::read(icons.join(format!("{SELF_ID}.png"))).unwrap(),
            b"png",
            "found by name too, for notifications"
        );

        // A new logo goes in a file with a new name, because a launcher that has shown
        // the old file goes on showing what it remembers of it. The old file is removed.
        assert!(register_self(&dirs, program, b"new logo").unwrap());
        let newer = icon_named_in(&std::fs::read_to_string(self_entry_path(&dirs)).unwrap());
        assert_ne!(newer, icon);
        assert_eq!(std::fs::read(&newer).unwrap(), b"new logo");
        assert_eq!(std::fs::read(icons.join(format!("{SELF_ID}.png"))).unwrap(), b"new logo");
        assert!(!icon.exists(), "the earlier logo is not left behind");
        assert!(register_self(&dirs, program, b"png").unwrap());

        // Starting again changes nothing; starting from somewhere else updates it.
        assert!(!register_self(&dirs, program, b"png").unwrap());
        assert!(register_self(&dirs, Path::new("/opt/bilby.AppImage"), b"png").unwrap());
        assert!(std::fs::read_to_string(self_entry_path(&dirs)).unwrap().contains("Exec=\"/opt/bilby.AppImage\""));

        // Only its own entry is ever removed.
        unregister_self(&dirs);
        assert!(!self_entry_path(&dirs).exists());
        std::fs::write(self_entry_path(&dirs), "[Desktop Entry]\nName=Someone else's\n").unwrap();
        unregister_self(&dirs);
        assert!(self_entry_path(&dirs).exists());
    }

    /// Crumpet Store's own entry and pictures (0.9, `io.github.oncrumpet.store`) go
    /// once Crumpet Market writes its own: one in the list, under the new name.
    #[test]
    #[cfg(target_os = "linux")]
    fn crumpet_stores_entry_gives_way_to_crumpet_markets() {
        let dirs = temp_dirs("renamed");
        let old = dirs.menu.join(format!("{SELF_ID_AS_STORE}.desktop"));
        std::fs::create_dir_all(&dirs.menu).unwrap();
        std::fs::write(&old, "[Desktop Entry]\nName=Crumpet Store\nX-Crumpet-Self=true\n").unwrap(); // (not shown)
        let icons = dirs.menu.parent().unwrap().join("icons").join("hicolor").join("512x512").join("apps");
        std::fs::create_dir_all(&icons).unwrap();
        std::fs::write(icons.join(format!("{SELF_ID_AS_STORE}-0a1b2c3d.png")), b"png").unwrap();
        assert!(register_self(&dirs, Path::new("/opt/crumpet-market.AppImage"), b"png").unwrap());
        assert!(!old.exists() && !icons.join(format!("{SELF_ID_AS_STORE}-0a1b2c3d.png")).exists());
        let entry = std::fs::read_to_string(self_entry_path(&dirs)).unwrap();
        assert!(self_entry_path(&dirs).ends_with("io.github.oncrumpet.market.desktop"));
        assert!(entry.contains("Name=Crumpet Market\n") && entry.contains("GenericName=App Store\n"), "{entry}");
        assert!(entry.contains("Keywords=store;app store;"), "{entry}");
    }

    /// What an update recorded under another name left on the disk goes, and nothing
    /// else does: not the last copy, the one running, or what the store did not place.
    #[test]
    #[cfg(unix)]
    fn what_a_renamed_app_left_behind_is_taken_away_with_care() {
        use crumpet_fetch::library::Library;
        let dirs = temp_dirs("left-behind");
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let (old, new) = (dirs.applications.join("old.AppImage"), dirs.applications.join("new.AppImage"));
        let theirs = dirs.applications.parent().unwrap().join("their-own.AppImage");
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&theirs, b"theirs").unwrap();
        let mut library: Library = serde_json::from_value(serde_json::json!({"library": [
            {"id": "github:o/new", "name": "new", "version": "v2", "path": new, "store_managed": true,
             "left_behind": [old, theirs]}]}))
        .unwrap();
        // The new file is not there: the old one is the only copy, and stays.
        let outside = theirs.display().to_string();
        assert_eq!(clear_left_behind(&dirs, &library, None), std::slice::from_ref(&outside));
        assert!(old.exists() && theirs.exists());
        std::fs::write(&new, b"new").unwrap();
        // It is the one running: later.
        assert_eq!(clear_left_behind(&dirs, &library, Some(&old)), [outside]);
        assert!(old.exists());
        let done = clear_left_behind(&dirs, &library, Some(&new));
        assert!(!old.exists() && new.exists() && theirs.exists());
        library.forget_left_behind(&done);
        assert!(library.library[0].left_behind.is_empty());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_menu_entry_follows_a_renamed_project() {
        let dirs = temp_dirs("menu-rename");
        let file = dirs.applications.join("app.AppImage");
        let old = add_menu_entry(&dirs, "github:o/old", "App", &file).unwrap();
        rename_menu_entry(&dirs, "github:o/old", "github:o/new");
        let new = menu_entry_path(&dirs, "github:o/new");
        assert!(!old.exists());
        let text = std::fs::read_to_string(&new).unwrap();
        assert!(text.contains("\nX-Crumpet-App=github:o/new\n") && text.contains("app.AppImage"), "{text}");
        // With both there, the new one stands and the old one goes.
        add_menu_entry(&dirs, "github:o/old", "Old", &file).unwrap();
        rename_menu_entry(&dirs, "github:o/old", "github:o/new");
        assert!(!old.exists() && std::fs::read_to_string(&new).unwrap() == text);
        remove_menu_entry(&dirs, "github:o/new");
        assert!(!new.exists());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_store_is_in_the_app_menu_once_whoever_updated_it() {
        let dirs = temp_dirs("once");
        let old = dirs.applications.join("crumpet-store-0.8.0.AppImage");
        assert!(register_self(&dirs, &old, b"png").unwrap());
        // `crumpet-fetch` up to 0.8.1 gave an updated store the entry any app gets.
        let stray = add_menu_entry(&dirs, crumpet_fetch::model::ITSELF, "Crumpet Market", &old).unwrap();
        assert!(stray.exists() && stray != self_entry_path(&dirs));
        // The command now moves the store's own entry to the new file instead, and
        // the second entry goes.
        let new = dirs.applications.join("crumpet-store-0.8.2.AppImage");
        assert!(repoint_self(&dirs, &new));
        assert!(!stray.exists(), "one Crumpet Market in the list");
        let entry = std::fs::read_to_string(self_entry_path(&dirs)).unwrap();
        assert!(entry.contains(&format!("Exec=\"{}\" %u\n", new.display())), "{entry}");
        assert!(entry.contains("\nX-Crumpet-Self=true\n") && entry.contains("\nStartupNotify=true\n"));
        // The store's own start takes a stray away too, and finds nothing to change
        // in what the command wrote.
        add_menu_entry(&dirs, crumpet_fetch::model::ITSELF, "Crumpet Market", &old).unwrap();
        // (And the one Crumpet Store 0.9 made for itself under the new name.)
        let as_market = add_menu_entry(&dirs, crumpet_fetch::model::ITSELF_AS_MARKET, "Crumpet-Store", &new).unwrap(); // (not shown)
        assert!(!register_self(&dirs, &new, b"png").unwrap());
        assert!(!stray.exists() && !as_market.exists());
        // Nobody's entry but the store's is pointed anywhere.
        unregister_self(&dirs);
        assert!(!repoint_self(&dirs, &new));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_website_on_a_tv_follows_crumpet_browser_to_its_new_file() {
        let dirs = temp_dirs("webmend");
        std::fs::create_dir_all(&dirs.menu).unwrap();
        std::fs::create_dir_all(&dirs.applications).unwrap();
        // Added when the browser was Longboard: the entry starts that file.
        let gone = dirs.applications.join("Longboard-0.3.0-x86_64.AppImage");
        std::fs::write(
            dirs.menu.join("bilby-web-video-example.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName=Video 100%\nExec=\"{}\" \"--url=https://video.example/tv?a=1&b=50%%\"\nTerminal=false\nCategories=Network;\nX-Bilby-App=web:video.example\n",
                gone.display()
            ),
        )
        .unwrap();
        // One that opens in the person's own browser is theirs, and one nobody here wrote.
        let own = "[Desktop Entry]\nName=Mail\nExec=\"/usr/bin/chromium\" \"--app=https://mail.example\"\nX-Crumpet-App=web:mail.example\n";
        std::fs::write(dirs.menu.join("crumpet-web-mail-example.desktop"), own).unwrap();
        // No Crumpet Browser on the device: nothing to point them at.
        assert_eq!(mend_tv_web_entries(&dirs), 0);
        let now = dirs.applications.join("Crumpet-Browser-0.4.2-x86_64.AppImage");
        std::fs::write(&now, b"x").unwrap();
        assert_eq!(mend_tv_web_entries(&dirs), 1);
        let mended = std::fs::read_to_string(dirs.menu.join("crumpet-web-video-example.desktop")).unwrap();
        assert!(
            mended.contains(&format!("Exec=\"{}\" \"--url=https://video.example/tv?a=1&b=50%%\"\n", now.display())),
            "{mended}"
        );
        assert!(mended.contains("\nName=Video 100%\n") && mended.contains("\nX-Crumpet-App=web:video.example\n"));
        assert!(mended.contains("\nStartupWMClass=io.github.oncrumpet.browser\n"));
        assert!(!dirs.menu.join("bilby-web-video-example.desktop").exists(), "not twice in the list");
        assert_eq!(std::fs::read_to_string(dirs.menu.join("crumpet-web-mail-example.desktop")).unwrap(), own);
        // Nothing to do the second time.
        assert_eq!(mend_tv_web_entries(&dirs), 0);
    }

    #[test]
    fn a_downloaded_file_is_taken_only_from_the_downloads_folder() {
        let dirs = temp_dirs("downloaded");
        std::fs::create_dir_all(dirs.downloads.join("pack")).unwrap();
        let inside = dirs.downloads.join("pack").join("tool.AppImage");
        std::fs::write(&inside, b"abc").unwrap();
        let to = dirs.cache.join("copy.AppImage");
        let sum = crate::install::copy_downloaded(&inside, &to, &dirs).unwrap();
        assert_eq!(sum, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        // Already where it is wanted: left as it is, and still summed.
        assert_eq!(crate::install::copy_downloaded(&inside, &inside, &dirs).unwrap(), sum);
        assert_eq!(std::fs::read(&inside).unwrap(), b"abc");
        // Anywhere else on the device, by any spelling: refused.
        let outside = dirs.cache.join("secret");
        std::fs::write(&outside, b"no").unwrap();
        assert!(crate::install::copy_downloaded(&outside, &to, &dirs).is_err());
        let sneaky = dirs.downloads.join("pack").join("..").join("..").join("cache").join("secret");
        assert!(crate::install::copy_downloaded(&sneaky, &to, &dirs).is_err());
        assert!(crate::install::copy_downloaded(&dirs.downloads.join("missing"), &to, &dirs).is_err());
    }

    pub(in crate::install) fn temp_dirs(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("bilby-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Dirs {
            downloads: root.join("dl"),
            applications: root.join("apps"),
            menu: root.join("menu"),
            flatpak: root.join("flatpak-program"),
            elevate: root.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![root.join("flatpak")],
            programs: Vec::new(),
            cache: root.join("cache"),
            config: root.join("config"),
            desktop: None,
        }
    }

    fn plan_for(name: &str, preset: &str) -> InstallPlan {
        plan(&asset(name, None), &classify(name).unwrap(), &Platform::preset(preset).unwrap())
    }

    /// A Linux computer that installs Windows programs as the store does: carried out,
    /// worked out (`finish`), and then what that says to do on disk. Its stand-in for
    /// what runs them "installs" the program named by the installer's first word, and a
    /// file with "portable" in its name does nothing.
    #[cfg(unix)]
    struct WithWindows {
        dirs: Dirs,
        linux: Platform,
        library: crumpet_fetch::library::Library,
    }

    #[cfg(unix)]
    impl WithWindows {
        fn new(tag: &str) -> WithWindows {
            use std::os::unix::fs::PermissionsExt;
            let mut linux = Platform::preset("linux-x64-debian").unwrap();
            linux.linux.as_mut().unwrap().windows = true;
            let mut dirs = temp_dirs(tag);
            let bin = dirs.cache.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let body = "#!/bin/sh\nfor last; do case \"$last\" in *.exe|*.msi) file=$last;; esac; done\n\
                file=${file##*[/\\\\]}; name=${file%%-*}\n\
                case \"$file\" in *portable*) exit 0;; esac\n\
                mkdir -p \"$WINEPREFIX/drive_c/Program Files/$name\"\n\
                printf %s \"$file\" > \"$WINEPREFIX/drive_c/Program Files/$name/$name.exe\"\n";
            std::fs::write(bin.join("umu-run"), body).unwrap();
            std::fs::set_permissions(bin.join("umu-run"), std::fs::Permissions::from_mode(0o755)).unwrap();
            dirs.programs = vec![bin];
            WithWindows { dirs, linux, library: Default::default() }
        }

        fn install(&mut self, id: &str, version: &str, url: &str) -> PathBuf {
            let name = url.trim_end_matches("/download").rsplit('/').next().unwrap();
            let mut file = asset(name, None);
            file.url = url.to_string();
            let made = plan(&file, &classify(name).unwrap(), &self.linux);
            assert_eq!(made.action, Action::WindowsApp);
            let body: &[u8] =
                if name.ends_with(".msi") { b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1" } else { b"MZ..NullsoftInst" };
            let before = self.library.installed(id).cloned();
            let app = ForApp { id, here: before.as_ref() };
            let open = |_: &Path| -> Result<()> { unreachable!("nothing is opened") };
            let host = &crate::os::RealHost;
            let outcome =
                execute_for(Some(app), host, &made, &file, &Fake(body), &self.dirs, &open, &[], &mut |_, _| true)
                    .unwrap();
            let summary =
                crumpet_fetch::model::AppSummary::new(crumpet_fetch::model::AppId::parse(id).unwrap(), "An app");
            let finished = finish::finish(finish::Done {
                summary: &summary,
                name: "An app",
                version,
                label: "Windows installer",
                file_name: name,
                outcome: &outcome,
                before: before.as_ref(),
                is_bilby: false,
                kept_at: None,
                seen: None,
                offered: None,
                now: 1,
            });
            for step in &finished.steps {
                if let finish::Step::RemoveOld(old) = step {
                    remove_placed(&self.dirs, old);
                }
            }
            self.library.record_install(finished.entry);
            outcome.file.unwrap()
        }

        fn remove(&mut self, id: &str) -> bool {
            let entry = self.library.remove(id).unwrap();
            remove_app(&self.dirs, &self.library, &entry)
        }

        /// Something the person saved in the Windows that `launcher` is beside.
        fn document(launcher: &Path) -> PathBuf {
            let file = launcher.with_file_name("prefix").join("drive_c/users/steamuser/Documents/letter.txt");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "Dear").unwrap();
            file
        }

        /// The program a launcher starts, by the end of its path.
        fn starts(launcher: &Path) -> String {
            let script = std::fs::read_to_string(launcher).unwrap();
            let program = script.lines().last().unwrap().split('\'').nth(3).unwrap().to_string();
            program.rsplit('/').next().unwrap().to_string()
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_newer_windows_program_keeps_the_windows_it_has_and_is_what_starts() {
        // Whether or not its file is named after its version, and as either kind of
        // installer: the same folder, all that was saved in it, and the program started.
        let release = |v: u32, end: &str| format!("https://github.com/a/b/releases/download/v{v}/App-{v}-Setup.{end}");
        let file = |v: u32, end: &str| format!("https://www.example.org/files/App-{v}-x64.{end}");
        for (tag, id, one, two) in [
            ("release", "github:a/b", release(1, "exe"), release(2, "exe")),
            ("release-msi", "github:a/b", release(1, "msi"), release(2, "msi")),
            ("file", "winget:A.B", file(1, "exe"), file(2, "exe")),
            ("file-msi", "winget:A.B", file(1, "msi"), file(2, "msi")),
        ] {
            let mut computer = WithWindows::new(&format!("windows-update-{tag}"));
            let first = computer.install(id, "1", &one);
            let letter = WithWindows::document(&first);
            let second = computer.install(id, "2", &two);
            assert_eq!(first, second, "{tag}");
            assert_eq!(std::fs::read_to_string(&letter).unwrap(), "Dear", "{tag}");
            assert_eq!(WithWindows::starts(&second), "App.exe", "{tag}");
            let folder = second.parent().unwrap();
            let program = std::fs::read_to_string(folder.join("prefix/drive_c/Program Files/App/App.exe")).unwrap();
            assert!(program.contains("App-2"), "{tag}: {program}");
            assert!(!std::fs::read_dir(folder)
                .unwrap()
                .flatten()
                .any(|f| f.file_name().to_string_lossy().contains("App-")));
            // Removed by the person, all of it goes.
            assert!(computer.remove(id) && !folder.exists(), "{tag}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_windows_program_set_up_by_an_earlier_version_stays_in_its_folder() {
        let mut computer = WithWindows::new("windows-earlier");
        let first = computer.install("winget:A.B", "1", "https://www.example.org/App-1-x64.exe");
        // As an earlier version left it: a folder named after the address, whose
        // launcher starts a copy of the installer.
        let earlier = crate::winrun::root(&computer.dirs).join("www.example.org-app-1-x64");
        std::fs::rename(first.parent().unwrap(), &earlier).unwrap();
        let copy = earlier.join("App-1-x64.exe");
        std::fs::write(&copy, "MZ..NullsoftInst").unwrap();
        let run = crate::winrun::write_launcher(&earlier, Path::new("/umu-run"), &copy).unwrap();
        computer.library.library[0].path = Some(run.display().to_string());
        let letter = WithWindows::document(&run);
        assert_eq!(computer.install("winget:A.B", "2", "https://www.example.org/App-2-x64.exe"), run);
        assert!(letter.is_file());
        assert_eq!(WithWindows::starts(&run), "App.exe", "the program, no longer its installer");
        assert!(!copy.exists());
        // A program that is its own file is replaced by the newer file.
        let one = computer.install("winget:C.D", "1", "https://www.example.org/Tool-portable-1.exe");
        assert_eq!(WithWindows::starts(&one), "Tool-portable-1.exe");
        let two = computer.install("winget:C.D", "2", "https://www.example.org/Tool-portable-2.exe");
        assert_eq!((&one, WithWindows::starts(&two).as_str()), (&two, "Tool-portable-2.exe"));
        assert!(!two.with_file_name("Tool-portable-1.exe").exists());
    }

    #[test]
    #[cfg(unix)]
    fn two_windows_programs_never_share_a_folder_and_one_is_removed_without_the_other() {
        let mut computer = WithWindows::new("windows-two");
        let from = |app: &str| format!("https://sourceforge.net/projects/x/files/{app}-1-Setup.exe/download");
        let lamp = computer.install("winget:A.Lamp", "1", &from("Lamp"));
        let kettle = computer.install("winget:B.Kettle", "1", &from("Kettle"));
        assert_ne!(lamp, kettle);
        assert_eq!(
            (WithWindows::starts(&lamp), WithWindows::starts(&kettle)),
            ("Lamp.exe".into(), "Kettle.exe".into())
        );
        let letter = WithWindows::document(&lamp);
        assert!(computer.remove("winget:B.Kettle") && !kettle.exists());
        assert!(letter.is_file() && lamp.is_file());
        // Two that an earlier version put in one folder: it goes with the last of them.
        computer.install("winget:B.Kettle", "1", &from("Kettle"));
        computer.library.library.iter_mut().for_each(|app| app.path = Some(lamp.display().to_string()));
        assert!(!computer.remove("winget:B.Kettle"), "not said to be off the computer");
        assert!(letter.is_file() && lamp.is_file());
        assert!(computer.remove("winget:A.Lamp") && !lamp.exists());
    }

    #[test]
    #[cfg(unix)]
    fn a_windows_installer_is_set_up_on_linux_and_removed_with_everything_it_brought() {
        use std::os::unix::fs::PermissionsExt;
        let mut linux = Platform::preset("linux-x64-debian").unwrap();
        let exe = asset("thing-setup-x64.exe", None);
        let info = classify(&exe.name).unwrap();
        // Where Windows programs are not offered, an installer is only a file to keep.
        assert_ne!(plan(&exe, &info, &linux).action, Action::WindowsApp);
        linux.linux.as_mut().unwrap().windows = true;
        let made = plan(&exe, &info, &linux);
        assert_eq!((&made.action, made.verb.as_str()), (&Action::WindowsApp, "Install"));
        assert!(made.steps.iter().any(|step| step.contains("700 MB")), "{:?}", made.steps);
        assert!(!unattended(&made) && saves_a_file(&made.action));

        // A stand-in for the launcher: its "install" makes the app.
        let mut dirs = temp_dirs("windows-app");
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("umu-run");
        let body = "#!/bin/sh\nmkdir -p \"$WINEPREFIX/drive_c/Program Files/Thing\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files/Thing/Thing.exe\"\n";
        std::fs::write(&fake, body).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        dirs.programs = vec![bin];
        let open = |_: &Path| -> Result<()> { unreachable!("nothing is opened: the store runs the installer itself") };
        let outcome = execute(&made, &exe, &Fake(b"MZ..installer"), &dirs, &open, &mut |_, _| true).unwrap();
        let launcher = outcome.file.clone().unwrap();
        assert!(outcome.store_managed && outcome.message.contains("Proton"), "{}", outcome.message);
        assert!(launcher.starts_with(&dirs.applications) && launcher.is_file());
        assert!(!dirs.downloads.join("thing-setup-x64.exe").exists(), "the installer is not left in Downloads");
        // Its entry in the app menu starts the launcher, and asking for its picture does not.
        let entry = add_menu_entry(&dirs, "github:x/thing", "Thing", &launcher).unwrap();
        let text = std::fs::read_to_string(&entry).unwrap();
        assert!(text.contains(&format!("Exec=\"{}\"", launcher.display())) && !text.contains("Icon="), "{text}");
        // Removing it removes its whole folder, and nothing outside it.
        let folder = launcher.parent().unwrap().to_path_buf();
        assert!(folder.join("prefix").join("drive_c").is_dir());
        assert!(remove_placed(&dirs, &launcher));
        assert!(!folder.exists() && crate::winrun::root(&dirs).is_dir());
    }

    #[test]
    fn plans_match_the_format() {
        assert_eq!(
            plan_for("a_1.0_amd64.deb", "linux-x64-debian").command.as_deref(),
            Some("sudo apt install ./a_1.0_amd64.deb")
        );
        assert_eq!(
            plan_for("a-1.0.x86_64.rpm", "linux-x64-fedora").command.as_deref(),
            Some("sudo dnf install ./a-1.0.x86_64.rpm")
        );
        assert_eq!(plan_for("a_1.0_amd64.deb", "linux-x64-debian").action, Action::SystemPackage);
        assert_eq!(plan_for("a-1.0-1-x86_64.pkg.tar.zst", "linux-x64-arch").action, Action::SystemPackage);
        assert_eq!(plan_for("A-x86_64.AppImage", "linux-x64-fedora").action, Action::PlaceAppImage);
        assert_eq!(plan_for("a-arm64-v8a.apk", "android-arm64").action, Action::AndroidInstaller);
        assert_eq!(plan_for("a-x64.msi", "windows-x64").action, Action::OpenFile);
        // A program in an archive is installed on Linux, and only fetched elsewhere.
        let archive = plan_for("a-linux-x86_64.tar.gz", "linux-x64-debian");
        assert_eq!((archive.action, archive.verb.as_str()), (Action::PlaceArchive, "Install"));
        assert_eq!(plan_for("a-linux-amd64", "linux-x64-debian").action, Action::PlaceArchive);
        assert_eq!(plan_for("a-linux-x86_64.7z", "linux-x64-debian").action, Action::Reveal);
        assert_eq!(plan_for("a-windows-x64.zip", "windows-x64").action, Action::Reveal);
        assert_eq!(plan_for("a-macos-arm64.zip", "macos-arm64").verb, "Download");
        use crumpet_fetch::platform::Os;
        for (label, os, only) in [
            ("Portable archive · x86_64", Os::Linux, false),
            ("Standalone binary", Os::Linux, false),
            ("Portable archive · x86_64", Os::Windows, true),
            ("Torrent", Os::Linux, true),
            ("AppImage", Os::Linux, false),
        ] {
            assert_eq!(only_downloaded(label, os), only, "{label}");
        }
    }

    /// Each package file goes to its own system's package manager: zypper on
    /// openSUSE, rpm-ostree on a Fedora that is one image. A `.deb` on a system that
    /// is one image has none, and is left to the system's own installer.
    #[test]
    fn a_package_file_goes_to_the_package_manager_of_its_system() {
        let tool = |name: &str, platform: &Platform| {
            let made = plan(&asset(name, None), &classify(name).unwrap(), platform);
            (made.action == Action::SystemPackage).then(|| PackageTool::of(&made)).flatten()
        };
        let preset = |name: &str| Platform::preset(name).unwrap();
        assert_eq!(tool("a_1.0_amd64.deb", &preset("linux-x64-debian")), Some(PackageTool::Apt));
        assert_eq!(tool("a-1.0.x86_64.rpm", &preset("linux-x64-fedora")), Some(PackageTool::Dnf));
        assert_eq!(tool("a-1.0-1-x86_64.pkg.tar.zst", &preset("linux-x64-arch")), Some(PackageTool::Pacman));
        let mut suse = preset("linux-x64-fedora");
        suse.linux.as_mut().unwrap().family = crumpet_fetch::platform::LinuxFamily::Suse;
        assert_eq!(tool("a-1.0.x86_64.rpm", &suse), Some(PackageTool::Zypper));
        let mut kinoite = preset("linux-x64-fedora");
        kinoite.linux.as_mut().unwrap().image = true;
        assert_eq!(tool("a-1.0.x86_64.rpm", &kinoite), Some(PackageTool::RpmOstree));
        let layered = plan(&asset("a-1.0.x86_64.rpm", None), &classify("a-1.0.x86_64.rpm").unwrap(), &kinoite);
        assert!(layered.steps.iter().any(|step| step.contains("restarted")), "{:?}", layered.steps);
        // A software source the package sets up is said before anything is fetched.
        let chrome = Asset {
            adds_source: Some("dl.google.com".into()),
            classic: false,
            ..asset("google-chrome-stable_current_amd64.deb", None)
        };
        let said = plan(&chrome, &classify(&chrome.name).unwrap(), &preset("linux-x64-debian"));
        let step = "It sets up dl.google.com as a software source, so it updates with the rest of the system";
        assert!(said.steps.iter().any(|said| said == step), "{:?}", said.steps);
        let mut image = preset("linux-x64-debian");
        image.linux.as_mut().unwrap().image = true;
        let opened = plan(&asset("a_1.0_amd64.deb", None), &classify("a_1.0_amd64.deb").unwrap(), &image);
        assert_eq!((opened.action, opened.command), (Action::OpenFile, None));
        // It asks for the password, so nobody-there updates leave it alone; and it is
        // a parcel, never left among the person's downloads.
        let debian = plan_for("a_1.0_amd64.deb", "linux-x64-debian");
        assert!(!unattended(&debian) && !saves_a_file(&debian.action));
    }

    /// The whole of it on a made-up Debian: fetched into Crumpet Market's own folder,
    /// which only the person can open, checked, handed to apt, and gone afterwards;
    /// the outcome names the package apt has now.
    #[test]
    #[cfg(unix)]
    fn a_deb_from_a_release_becomes_the_package_apt_has() {
        use std::os::unix::fs::PermissionsExt;
        let mut dirs = temp_dirs("deb-file");
        let bin = dirs.cache.parent().unwrap().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        dirs.elevate = bin.join("pkexec");
        std::fs::write(&dirs.elevate, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&dirs.elevate, std::fs::Permissions::from_mode(0o755)).unwrap();
        let digest = format!("sha256:{}", hex(&Sha256::digest(b"deb")));
        let deb = asset("kestrel_2.1_amd64.deb", Some(digest));
        let made = plan(&deb, &classify(&deb.name).unwrap(), &Platform::preset("linux-x64-debian").unwrap());
        let folder = dirs.cache.join("packages");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.canonicalize().unwrap().join("kestrel_2.1_amd64.deb").display().to_string();
        let host = crate::os::FakeHost::default()
            .command(
                &format!("dpkg-deb -f {path} Package Version Architecture"),
                0,
                "Package: kestrel\nVersion: 2.1-1\nArchitecture: amd64\n",
            )
            .command("dpkg --print-architecture", 0, "amd64\n")
            .command(&format!("dpkg-deb -c {path}"), 0, "-rwxr-xr-x root/root 4 2026-12-01 ./usr/bin/kestrel\n")
            .command(&format!("apt-get -s install {path}"), 0, "Inst kestrel (2.1-1 local-deb [amd64])\n")
            .command("dpkg-query -W -f ${Status} ${Version} kestrel", 0, "install ok installed 2.1-1");
        let open = |_: &Path| -> Result<()> { unreachable!("nothing is opened: apt is asked") };
        let outcome = execute_on(&host, &made, &deb, &Fake(b"deb"), &dirs, &open, &[], &mut |_, _| true).unwrap();
        assert_eq!(outcome.message, "Checksum verified. Installed.");
        assert_eq!((outcome.package.as_deref(), outcome.file.as_ref()), (Some("apt:kestrel"), None));
        assert!(!Path::new(&path).exists(), "the parcel is gone");
        assert!(!dirs.downloads.join("kestrel_2.1_amd64.deb").exists(), "nothing left in Downloads");
        assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        // A refusal before the password leaves nothing behind either.
        let host = crate::os::FakeHost::default();
        assert!(execute_on(&host, &made, &deb, &Fake(b"deb"), &dirs, &open, &[], &mut |_, _| true).is_err());
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn only_https_links_are_opened() {
        for bad in
            ["file:///etc/passwd", "javascript:alert(1)", "http://example.com", "", "https://a b", "/bin/sh", "-rf"]
        {
            assert!(open_url(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn repository_packages_are_left_to_the_package_manager() {
        use crumpet_fetch::asset::{TargetArch, TargetOs};
        use crumpet_fetch::platform::Os;
        let info = AssetInfo {
            format: Format::RepoPackage,
            os: TargetOs::Known(Os::Linux),
            arch: TargetArch::Any,
            libc: None,
            tv: false,
            debug: false,
            android: None,
        };
        let a = asset("linux-cachyos (cachyos-v3)", None);
        let arch = plan(&a, &info, &Platform::preset("linux-x64-arch").unwrap());
        assert_eq!(arch.action, Action::RunCommand);
        assert_eq!(arch.command.as_deref(), Some("sudo pacman -S --noconfirm --needed linux-cachyos"));
        assert_eq!(arch.verb, "Install");
        let on = |preset: &str| {
            plan(&asset("ripgrep (repo)", None), &info, &Platform::preset(preset).unwrap()).command.unwrap()
        };
        assert_eq!(on("linux-x64-debian"), "sudo apt-get install -y ripgrep");
        assert_eq!(on("linux-x64-fedora"), "sudo dnf install -y ripgrep");

        // The store runs it: "sudo" becomes the desktop's own password prompt, and
        // nothing is downloaded by the store itself.
        let dirs = temp_dirs("repo");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(dirs.elevate.parent().unwrap()).unwrap();
            let log = dirs.elevate.with_extension("log");
            let script = |code: u8| {
                format!("#!/bin/sh\necho \"$@\" >> '{}'\necho 'it said why' >&2\nexit {code}\n", log.display())
            };
            std::fs::write(&dirs.elevate, script(0)).unwrap();
            std::fs::set_permissions(&dirs.elevate, std::fs::Permissions::from_mode(0o755)).unwrap();
            let out = execute(&arch, &a, &Fake(b""), &dirs, &|_| unreachable!(), &mut |_, _| true).unwrap();
            assert_eq!(out.message, "Installed.");
            // (A kernel: GRUB's menu is written again after it, in the same run.)
            let ran = std::fs::read_to_string(&log).unwrap();
            assert!(ran.trim().starts_with("sh -c before=$(ls /boot/vmlinuz-*"), "{ran}");
            assert!(ran.contains("GRUB_TOP_LEVEL"), "the kernel it had stays GRUB's first: {ran}");
            assert!(
                ran.trim().ends_with(
                    "grub-mkconfig -o /boot/grub/grub.cfg; fi sh pacman -S --noconfirm --needed linux-cachyos"
                ),
                "{ran}"
            );
            // A failure passes on what the package manager said.
            std::fs::write(&dirs.elevate, script(1)).unwrap();
            let failed = execute(&arch, &a, &Fake(b""), &dirs, &|_| unreachable!(), &mut |_, _| true).unwrap_err();
            assert_eq!(failed.to_string(), "This could not be installed.");
            let told = failed.told("Harbor");
            assert_eq!(
                (told.summary.as_str(), told.detail.as_str()),
                ("Harbor could not be installed.", "pacman said: it said why")
            );
            assert!(told.log);
        }
        // Without a way to ask for the password, it says so instead of pretending.
        let nowhere = Dirs { elevate: dirs.elevate.with_extension("missing"), ..temp_dirs("repo2") };
        let failed = execute(&arch, &a, &Fake(b""), &nowhere, &|_| unreachable!(), &mut |_, _| true).unwrap_err();
        assert!(failed.to_string().contains("could not be started"), "{failed}");
        assert!(!dirs.downloads.exists());
    }

    #[test]
    fn file_names_cannot_escape() {
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("..\\evil.exe"), "_evil.exe");
        assert_eq!(safe_file_name(".."), "download");
        assert_eq!(safe_file_name("Thing-1.0.AppImage"), "Thing-1.0.AppImage");
    }

    #[test]
    fn appimage_is_verified_made_executable_and_moved() {
        let dirs = temp_dirs("appimage");
        let good = format!("sha256:{}", hex(&Sha256::digest(b"data")));
        let a = asset("Thing-x86_64.AppImage", Some(good));
        let p = plan_for("Thing-x86_64.AppImage", "linux-x64-fedora");
        let out = execute(&p, &a, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true).unwrap();
        let file = out.file.unwrap();
        assert_eq!(file, dirs.applications.join("Thing-x86_64.AppImage"));
        assert!(out.message.starts_with("Checksum verified."));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o111, 0o111);
        }
    }

    /// A Windows program that was changed after its maker signed it is never opened, however
    /// it would have been, unless its source says by a checksum that it is the right one.
    #[test]
    fn a_changed_windows_program_is_not_opened_unless_its_checksum_is_right() {
        let dirs = temp_dirs("changed");
        let body = b"MZ and more";
        let opened = RefCell::new(Vec::new());
        let open = |path: &Path| -> Result<()> {
            opened.borrow_mut().push(path.to_path_buf());
            Ok(())
        };
        let right = format!("sha256:{}", hex(&Sha256::digest(body)));
        let app = ForApp { id: "github:harbor/notes", here: None };
        let run = |action: Action, digest: Option<&String>| {
            let made = InstallPlan { action, ..plan_for("Setup.exe", "windows-x64") };
            let file = asset("Setup.exe", digest.cloned());
            let host = &crate::os::RealHost;
            execute_for(Some(app), host, &made, &file, &Fake(body), &dirs, &open, &[], &mut |_, _| true)
        };
        assert_eq!(plan_for("Setup.exe", "windows-x64").action, Action::OpenFile);
        signature::SAID.set(Some(crumpet_fetch::looked::Signature::Broken("VideoLAN".into())));
        for action in [Action::OpenFile, Action::RunSilently, Action::Reveal] {
            let said = run(action.clone(), None).expect_err("not opened").to_string();
            assert!(said.contains("was changed after its maker signed it"), "{action:?}: {said}");
            assert!(opened.borrow().is_empty(), "{action:?}");
            assert_eq!(std::fs::read_dir(&dirs.downloads).unwrap().count(), 0, "{action:?}: it is not left there");
        }
        run(Action::OpenFile, Some(&right)).unwrap();
        assert_eq!(opened.take(), [dirs.downloads.join("Setup.exe")]);
        // One signed as it should be, or not at all, is opened.
        for fine in [crumpet_fetch::looked::Signature::By("VideoLAN".into()), crumpet_fetch::looked::Signature::None] {
            signature::SAID.set(Some(fine));
            run(Action::OpenFile, None).unwrap();
            assert_eq!(opened.take().len(), 1);
        }
        signature::SAID.set(None);
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    /// The library's entry for an app the store put in place.
    fn placed(id: &str, path: &Path) -> crumpet_fetch::library::InstalledApp {
        let mut json = serde_json::json!({"id": id, "name": "An app", "version": "1", "store_managed": true});
        json["path"] = path.display().to_string().into();
        serde_json::from_value(json).unwrap()
    }

    /// An Android app is gone through once it is here, and what is in it kept for its page.
    /// (`tracked.apk` holds three made-up classes, one of them named as Adjust's are, and
    /// names one of Facebook's that is not in it.)
    #[test]
    fn the_trackers_in_a_fetched_app_are_kept_for_its_page() {
        let dirs = temp_dirs("looked");
        let made = plan_for("Notes.apk", "android-arm64");
        assert_eq!(made.action, Action::AndroidInstaller);
        let app = ForApp { id: "github:harbor/notes", here: None };
        let open = |_: &Path| -> Result<()> { Ok(()) };
        let (host, body) = (&crate::os::RealHost, include_bytes!("../../tests/fixtures/tracked.apk"));
        // (Only Android itself installs it: here it is fetched and looked at, no more.)
        let file = asset("Notes.apk", None);
        let _ = execute_for(Some(app), host, &made, &file, &Fake(body), &dirs, &open, &[], &mut |_, _| true);
        let summary = crumpet_fetch::model::AppSummary::new(
            crumpet_fetch::model::AppId::parse("github:harbor/notes").unwrap(),
            "Notes",
        );
        let known = crumpet_fetch::meta::Known::of(&summary);
        let kept = crumpet_fetch::meta::kept(&crumpet_fetch::meta::folder(&dirs.cache), &known);
        let looked = kept.and_then(|meta| meta.looked).expect("what was seen is kept");
        assert_eq!((looked.file.as_str(), looked.url.as_str()), ("Notes.apk", file.url.as_str()));
        assert_eq!(looked.size, body.len() as u64);
        assert_eq!(looked.sha256, crumpet_fetch::http::hex(&<sha2::Sha256 as sha2::Digest>::digest(body)));
        let trackers = looked.trackers.unwrap();
        assert!(trackers.whole);
        assert_eq!(trackers.found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["Adjust"]);
        // The next one cannot be read: what was seen of the last is not said of it.
        let _ = execute_for(Some(app), host, &made, &file, &Fake(b"no app"), &dirs, &open, &[], &mut |_, _| true);
        let kept = crumpet_fetch::meta::kept(&crumpet_fetch::meta::folder(&dirs.cache), &known);
        assert_eq!(kept.and_then(|meta| meta.looked), None);
        let _ = std::fs::remove_dir_all(&dirs.cache);
    }

    /// What is in the Applications folder is replaced by a newer version of the same app
    /// only: neither a program the person put there nor another app that publishes under
    /// the same file name is.
    #[test]
    fn an_appimage_never_takes_the_place_of_anything_but_itself() {
        let dirs = temp_dirs("appimage-names");
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let name = "Notes-x86_64.AppImage";
        let theirs = dirs.applications.join(name);
        std::fs::write(&theirs, b"the person's own").unwrap();
        let install = |id: &str, body: &'static [u8], here: Option<&crumpet_fetch::library::InstalledApp>| {
            let app = ForApp { id, here };
            let open = |_: &Path| -> Result<()> { unreachable!("nothing is opened") };
            let made = plan_for(name, "linux-x64-fedora");
            let host = &crate::os::RealHost;
            execute_for(Some(app), host, &made, &asset(name, None), &Fake(body), &dirs, &open, &[], &mut |_, _| true)
                .unwrap()
                .file
                .unwrap()
        };
        let first = install("github:harbor/notes", b"harbor", None);
        let second = install("github:glacier/notes", b"glacier", None);
        assert_eq!(first, dirs.applications.join("Notes-x86_64 (2).AppImage"));
        assert_eq!(second, dirs.applications.join("Notes-x86_64 (3).AppImage"));
        // An update of one of them goes where it was.
        let entry = placed("github:harbor/notes", &first);
        assert_eq!(install("github:harbor/notes", b"harbor 2", Some(&entry)), first);
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert_eq!(
            [read(&theirs), read(&first), read(&second)],
            ["the person's own", "harbor 2", "glacier"].map(String::from)
        );
        // The folder one was unpacked into is as good as its file.
        let apps = temp_dirs("appimage-unpacked").applications;
        std::fs::create_dir_all(apps.join("Notes.AppDir")).unwrap();
        let start = apps.join("Notes.AppDir").join("AppRun");
        assert_eq!(appimage::place_of_program(&apps, "Notes.AppImage", None), apps.join("Notes (2).AppImage"));
        assert_eq!(appimage::place_of_program(&apps, "Notes.AppImage", Some(&start)), apps.join("Notes.AppImage"));
    }

    /// Two apps that an earlier version put in one place: updating one under a new name
    /// does not take the file the other is started by.
    #[test]
    fn the_file_before_stays_where_another_app_is_started_by_it() {
        let dirs = temp_dirs("replaced");
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let old = dirs.applications.join("Notes.AppImage");
        std::fs::write(&old, b"x").unwrap();
        let mut library = crumpet_fetch::library::Library::default();
        library.library.push(placed("github:harbor/notes", &old));
        library.library.push(placed("github:glacier/notes", &old));
        assert!(!remove_replaced(&dirs, &library, "github:harbor/notes", &old));
        assert!(old.exists());
        library.library.pop();
        assert!(remove_replaced(&dirs, &library, "github:harbor/notes", &old));
        assert!(!old.exists());
    }

    #[test]
    fn a_copy_that_fails_leaves_the_version_that_was_there() {
        let dirs = temp_dirs("into-place");
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let old = dirs.applications.join("Notes.AppImage");
        std::fs::write(&old, b"old").unwrap();
        assert!(appimage::copy_into_place(&dirs.cache.join("not-there"), &old).is_err());
        assert_eq!(std::fs::read(&old).unwrap(), b"old");
        let new = dirs.applications.join("new");
        std::fs::write(&new, b"new").unwrap();
        appimage::copy_into_place(&new, &old).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
        // Nothing half done is left beside it.
        assert_eq!(std::fs::read_dir(&dirs.applications).unwrap().count(), 2);
    }

    /// The version that is running can be replaced: the system refuses to write into a
    /// program while it runs.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_program_is_replaced_while_it_runs() {
        let dirs = temp_dirs("running");
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let program = dirs.applications.join("sleeper");
        // (The shell, waiting for a line, by its own name: some systems' `sleep` is one program
        // with many others, and ends at once under another name.)
        std::fs::copy("/bin/sh", &program).unwrap();
        let mut running = super::super::not_while_busy(|| {
            use std::os::unix::process::CommandExt;
            let mut waits = std::process::Command::new(&program);
            waits.arg0("sh").args(["-c", "read line"]).stdin(std::process::Stdio::piped()).spawn()
        })
        .unwrap();
        let refused = std::fs::write(&program, b"x").is_err();
        let new = dirs.applications.join("new");
        std::fs::write(&new, b"new").unwrap();
        let copied = appimage::copy_into_place(&new, &program);
        let still = running.try_wait().unwrap().is_none();
        let _ = running.kill();
        let _ = running.wait();
        assert!(refused && still, "the test would show nothing");
        copied.unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
    }

    /// Two ids can come out as one name for a menu entry: each app has an entry of its
    /// own all the same, and taking one away leaves the other's.
    #[test]
    fn two_apps_never_share_a_menu_entry() {
        let mut dirs = temp_dirs("menu-names");
        dirs.desktop = Some(dirs.cache.join("desktop"));
        std::fs::create_dir_all(dirs.desktop.as_ref().unwrap()).unwrap();
        let (one, two) = ("github:foo-bar/baz", "github:foo/bar-baz");
        let add = |id: &str, name: &str| {
            let entry = add_menu_entry(&dirs, id, name, &dirs.applications.join(name)).unwrap();
            put_on_desktop(&dirs, id, &entry);
            entry
        };
        let first = add(one, "One");
        assert_eq!(first, dirs.menu.join("crumpet-github-foo-bar-baz.desktop"), "as it always was");
        let second = add(two, "Two");
        assert_ne!(first, second);
        let names = |path: &Path| std::fs::read_to_string(path).unwrap().contains("Name=One");
        assert!(names(&first) && !names(&second));
        // Written again (an update), each stays where it is.
        assert_eq!((add(one, "One"), add(two, "Two")), (first.clone(), second.clone()));
        let on_desktop = |entry: &Path| dirs.desktop.as_ref().unwrap().join(entry.file_name().unwrap());
        assert!(on_desktop(&first).exists() && on_desktop(&second).exists());
        remove_menu_entry(&dirs, one);
        assert!(!first.exists() && !on_desktop(&first).exists());
        assert!(second.exists() && on_desktop(&second).exists());
        // With the first gone, the second still has its own.
        assert_eq!(menu_entry_path(&dirs, two), second);
        remove_menu_entry(&dirs, one);
        assert!(second.exists());
        remove_menu_entry(&dirs, two);
        assert!(!second.exists() && !on_desktop(&second).exists());
    }

    #[test]
    fn only_a_digest_that_can_be_checked_counts_as_one() {
        let dirs = temp_dirs("digest-kinds");
        let p = plan_for("a-linux-x86_64.tar.gz", "linux-x64-debian");
        for odd in ["sha512:abcdef", "md5:900150983cd24fb0d6963f7d28e17f72", "sha256:", "sha256:xyz", "garbage"] {
            let a = asset("a-linux-x86_64.tar.gz", Some(odd.to_string()));
            assert_eq!(checkable_digest(&a), None, "{odd}");
            let planned = plan(&a, &classify(&a.name).unwrap(), &Platform::preset("linux-x64-debian").unwrap());
            assert!(!planned.steps.iter().any(|s| s.contains("SHA-256")), "{odd}: no check is promised");
            let out = execute(&p, &a, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true).unwrap();
            assert!(!out.message.contains("verified"), "{odd}: no check is claimed: {}", out.message);
        }
        // Upper-case hex is the same digest.
        let upper = format!("sha256:{}", hex(&Sha256::digest(b"data")).to_uppercase());
        let a = asset("a-linux-x86_64.tar.gz", Some(upper));
        let out = execute(&p, &a, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true).unwrap();
        assert!(out.message.starts_with("Checksum verified."));
    }

    /// An archive with a program in it: fetched to the store's own folder, unpacked, and
    /// kept in the library by what starts it. One without is the person's to look at.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_program_in_an_archive_is_installed_and_leaves_no_archive_behind() {
        let dirs = temp_dirs("archive");
        let (name, p) = ("say-linux-x86_64", plan_for("say-linux-x86_64", "linux-x64-debian"));
        let run = |bytes: &'static [u8], here: Option<&crumpet_fetch::library::InstalledApp>| {
            let app = Some(ForApp { id: "github:a/say", here });
            let host = crate::os::RealHost;
            let opened = RefCell::new(0);
            let open = |_: &Path| {
                *opened.borrow_mut() += 1;
                Ok(())
            };
            let a = asset(name, None);
            let out = execute_for(app, &host, &p, &a, &Fake(bytes), &dirs, &open, &[], &mut |_, _| true);
            (out, opened.into_inner())
        };
        let downloads = || std::fs::read_dir(&dirs.downloads).map_or(0, |files| files.count());
        let (nothing, opened) = run(b"only words", None);
        let nothing = nothing.unwrap();
        assert!(!nothing.store_managed && opened == 1 && downloads() == 1, "{nothing:?}");
        assert_eq!(nothing.file, Some(dirs.downloads.join(name)));
        // The next one is not fetched by itself, to be put beside it.
        let summary = crumpet_fetch::model::AppSummary::new(AppId::parse("github:a/say").unwrap(), "Say");
        let mut entry = crumpet_fetch::library::InstalledApp::new(&summary, "1", "Archive", name, 0);
        assert!(!unattended_update(&p, &entry));
        entry.store_managed = true;
        assert!(unattended_update(&p, &entry));
        let (out, opened) = run(b"#!/bin/sh\necho hello\n", None);
        let out = out.unwrap();
        let program = out.file.clone().unwrap();
        assert!(out.store_managed && opened == 0 && downloads() == 1, "{out:?}");
        assert!(unpacked::is_launcher(&program) && unattended(&p));
        assert_eq!(std::fs::read_dir(dirs.cache.join("archives")).unwrap().count(), 0);
        // Installed, and the next version has nothing to start: the one there stays.
        let summary = crumpet_fetch::model::AppSummary::new(AppId::parse("github:a/say").unwrap(), "Say");
        let mut entry = crumpet_fetch::library::InstalledApp::new(&summary, "1", "Standalone binary", name, 0);
        entry.path = Some(program.display().to_string());
        entry.store_managed = true;
        let (refused, _) = run(b"only words", Some(&entry));
        assert!(refused.is_err() && program.is_file() && downloads() == 1);
        // Removed, it goes whole, whatever its entry in the library is started by now.
        let library = crumpet_fetch::library::Library::default();
        entry.path = Some(dirs.applications.join("Say.AppImage").display().to_string());
        remove_app(&dirs, &library, &entry);
        assert!(!program.parent().unwrap().exists());
    }

    /// OpenStore gives SHA-512 sums, and those are checked too.
    #[test]
    fn a_sha512_is_checked_as_well() {
        let dirs = temp_dirs("sha512");
        let p = plan_for("a-linux-x86_64.tar.gz", "linux-x64-debian");
        let sum = |of: &[u8]| Some(format!("sha512:{}", hex(&sha2::Sha512::digest(of))));
        let right = asset("a-linux-x86_64.tar.gz", sum(b"data"));
        let out = execute(&p, &right, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true).unwrap();
        assert!(out.message.starts_with("Checksum verified."));
        let wrong = asset("a-linux-x86_64.tar.gz", sum(b"other"));
        let out = execute(&p, &wrong, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true);
        assert!(matches!(out, Err(Error::DigestMismatch { .. })));
    }

    /// Nothing but its checksum speaks for an Ubuntu Touch package.
    #[test]
    fn an_ubuntu_touch_package_without_a_checksum_is_not_installed() {
        let dirs = temp_dirs("click");
        let mut p = plan_for("a-linux-x86_64.tar.gz", "linux-x64-debian");
        p.action = Action::Click;
        let bare = asset("a.b_1_all.click", Some("sha512:abc".to_string()));
        let out = execute(&p, &bare, &Fake(b"data"), &dirs, &|_| Ok(()), &mut |_, _| true);
        assert!(matches!(out, Err(Error::Unsupported(_))));
    }

    #[test]
    fn tampered_download_is_rejected_and_deleted() {
        let dirs = temp_dirs("tamper");
        let a = asset("a_1.0_amd64.deb", Some(format!("sha256:{}", "0".repeat(64))));
        let p = plan_for("a_1.0_amd64.deb", "linux-x64-debian");
        let opened = RefCell::new(Vec::new());
        let err = execute(
            &p,
            &a,
            &Fake(b"data"),
            &dirs,
            &|path| {
                opened.borrow_mut().push(path.to_path_buf());
                Ok(())
            },
            &mut |_, _| true,
        )
        .unwrap_err();
        assert!(matches!(err, Error::DigestMismatch { .. }));
        assert!(opened.borrow().is_empty(), "a file that fails verification is never opened");
        assert!(!dirs.downloads.join("a_1.0_amd64.deb").exists());
        assert!(!dirs.cache.join("packages").join("a_1.0_amd64.deb").exists(), "nor kept to be installed");
    }

    /// Where the package manager cannot be asked (a `.deb` on a system that is one
    /// image), the file is handed to the system's own installer.
    #[test]
    fn a_package_file_no_manager_can_take_is_handed_to_the_system() {
        let dirs = temp_dirs("deb");
        let a = asset("a_1.0_amd64.deb", None);
        let mut image = Platform::preset("linux-x64-debian").unwrap();
        image.linux.as_mut().unwrap().image = true;
        let p = plan(&a, &classify(&a.name).unwrap(), &image);
        let opened = RefCell::new(Vec::new());
        execute(
            &p,
            &a,
            &Fake(b"data"),
            &dirs,
            &|path| {
                opened.borrow_mut().push(path.to_path_buf());
                Ok(())
            },
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!(*opened.borrow(), vec![dirs.downloads.join("a_1.0_amd64.deb")]);
    }

    #[test]
    fn an_appimage_gets_one_menu_entry_that_cannot_be_broken_out_of() {
        let dirs = temp_dirs("menu");
        let file = dirs.applications.join("My $HOME `app` \"x\" 100%.AppImage");
        let path = add_menu_entry(&dirs, "github:Owner/Thing", "Thing\nExec=evil", &file).unwrap();
        assert_eq!(path, dirs.menu.join("crumpet-github-owner-thing.desktop"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().filter(|l| l.starts_with("Exec=")).count(), 1, "a name cannot add keys: {text}");
        assert!(text.contains("Name=ThingExec=evil\n"));
        let exec = text.lines().find(|l| l.starts_with("Exec=")).unwrap();
        assert!(exec.contains(r#"\\$HOME"#) && exec.contains(r#"\\`app\\`"#) && exec.contains(r#"\\"x\\""#), "{exec}");
        assert!(exec.contains("100%%") && exec.ends_with("\" %U"), "{exec}");

        // A new version of the same app replaces the entry instead of adding one.
        add_menu_entry(&dirs, "github:Owner/Thing", "Thing", &dirs.applications.join("Thing-2.AppImage")).unwrap();
        assert_eq!(std::fs::read_dir(&dirs.menu).unwrap().count(), 1);
        assert!(std::fs::read_to_string(&path).unwrap().contains("Thing-2.AppImage"));

        // Removing only ever touches entries the store wrote.
        let foreign = menu_entry_path(&dirs, "github:someone/else");
        std::fs::write(&foreign, "[Desktop Entry]\nName=Not ours\n").unwrap();
        remove_menu_entry(&dirs, "github:someone/else");
        assert!(foreign.exists());
        remove_menu_entry(&dirs, "github:Owner/Thing");
        assert!(!path.exists());
    }

    /// Cancel stops a download or an installer; it does not stop a package manager
    /// half way through changing the system, which is let finish, and then what it
    /// did is what is said.
    /// What the computer needs to start is never taken off: on Arch the running
    /// kernel and the last one (removing the only `linux` left it unable to start),
    /// what `base` needs; on Debian the running kernel's image and dpkg's essential
    /// packages; on Fedora the running kernel and dnf's protected packages.
    #[test]
    fn what_the_computer_needs_to_start_is_never_removed() {
        use crate::os::FakeHost;
        let id = |text: &str| AppId::parse(text).unwrap();
        let arch_box = || {
            FakeHost::default()
                .file("/proc/sys/kernel/osrelease", "6.18.2-arch1-1\n")
                .file("/usr/lib/modules/6.18.2-arch1-1/pkgbase", "linux\n")
                .command("pacman -Qi base", 0, "Name            : base\nDepends On      : filesystem  gcc-libs  glibc  bash  coreutils  file  systemd\n")
        };
        let arch = arch_box();
        assert_eq!(
            keeps_the_system_running(&arch, &id("pacman:linux")),
            Some("This is the kernel your computer starts with.")
        );
        assert_eq!(
            keeps_the_system_running(&arch, &id("pacman:gcc-libs")),
            Some("Your computer needs this to start, so it stays.")
        );
        assert_eq!(
            keeps_the_system_running(&arch, &id("pacman:grub")),
            Some("Your computer needs this to start, so it stays.")
        );
        assert_eq!(keeps_the_system_running(&arch, &id("pacman:kmines")), None);
        // A second kernel may go; the last one may not.
        let two = arch_box().file("/usr/lib/modules/6.12.9-1-lts/pkgbase", "linux-lts\n");
        assert_eq!(keeps_the_system_running(&two, &id("pacman:linux-lts")), None);
        let only_lts = FakeHost::default()
            .file("/proc/sys/kernel/osrelease", "6.18.2-arch1-1\n")
            .file("/usr/lib/modules/6.12.9-1-lts/pkgbase", "linux-lts\n");
        assert!(keeps_the_system_running(&only_lts, &id("pacman:linux-lts"))
            .unwrap()
            .starts_with("This is the only kernel"));
        // Debian.
        let status = "Package: bash\nEssential: yes\nStatus: install ok installed\n\nPackage: linux-image-6.12.9-amd64\nStatus: install ok installed\n\nPackage: vlc\nStatus: install ok installed\nPriority: optional\n";
        let debian = FakeHost::default()
            .file("/proc/sys/kernel/osrelease", "6.12.9-amd64\n")
            .file("/var/lib/dpkg/status", status);
        assert_eq!(
            keeps_the_system_running(&debian, &id("apt:linux-image-6.12.9-amd64")),
            Some("This is the kernel your computer starts with.")
        );
        assert!(keeps_the_system_running(&debian, &id("apt:bash")).is_some());
        assert_eq!(keeps_the_system_running(&debian, &id("apt:vlc")), None);
        // Fedora.
        let fedora = FakeHost::default()
            .file("/proc/sys/kernel/osrelease", "6.17.4-300.fc45.x86_64\n")
            .command("rpm -qf --qf %{NAME} /lib/modules/6.17.4-300.fc45.x86_64", 0, "kernel-core")
            .file("/etc/dnf/protected.d/sudo.conf", "sudo\n")
            .file("/etc/dnf/protected.d/firefox.conf", "gnome-shell\n");
        assert_eq!(
            keeps_the_system_running(&fedora, &id("dnf:kernel-core")),
            Some("This is the kernel your computer starts with.")
        );
        assert!(keeps_the_system_running(&fedora, &id("dnf:gnome-shell")).is_some());
        assert_eq!(keeps_the_system_running(&fedora, &id("dnf:vlc")), None);
        // openSUSE: the kernel is known by who owns its files.
        const RUNNING: Option<&str> = Some("This is the kernel your computer starts with.");
        const LAST: Option<&str> = Some("This is the only kernel on your computer: without it, it cannot start.");
        let owner = |release: &str| format!("rpm -qf --qf %{{NAME}}\\n /usr/lib/modules/{release}/vmlinuz");
        let suse = || {
            FakeHost::default()
                .file("/proc/sys/kernel/osrelease", "6.18.2-1-default\n")
                .file("/usr/lib/modules/6.18.2-1-default/vmlinuz", "x")
        };
        let one = suse().command(&owner("6.18.2-1-default"), 0, "kernel-default\n");
        assert_eq!(keeps_the_system_running(&one, &id("zypper:kernel-default")), RUNNING);
        for free in ["zypper:vlc", "zypper:kernel-devel", "zypper:kernel-longterm"] {
            assert_eq!(keeps_the_system_running(&one, &id(free)), None, "{free}");
        }
        let two = suse()
            .command(&owner("6.18.2-1-default"), 0, "kernel-default\n")
            .file("/usr/lib/modules/6.12.60-1-longterm/vmlinuz", "x")
            .command(&owner("6.12.60-1-longterm"), 0, "kernel-longterm\n");
        assert_eq!(keeps_the_system_running(&two, &id("zypper:kernel-longterm")), None, "a second one may go");
        // Updated since the start: the running one's files are gone, and one is left.
        let newer = FakeHost::default()
            .file("/proc/sys/kernel/osrelease", "6.18.1-1-default\n")
            .file("/usr/lib/modules/6.18.2-1-default/vmlinuz", "x")
            .command(&owner("6.18.2-1-default"), 0, "kernel-default\n");
        assert_eq!(keeps_the_system_running(&newer, &id("zypper:kernel-default")), LAST);
        // rpm gives no answer: a kernel stays.
        assert_eq!(keeps_the_system_running(&suse(), &id("zypper:kernel-default")), LAST);
        assert_eq!(keeps_the_system_running(&suse(), &id("zypper:vlc")), None);
        // Alpine, and postmarketOS.
        let alpine = || {
            FakeHost::default()
                .file("/proc/sys/kernel/osrelease", "6.12.8-0-lts\n")
                .file("/lib/modules/6.12.8-0-lts/modules.order", "x")
                .file("/boot/vmlinuz-lts", "x")
        };
        let order = "/lib/modules/6.12.8-0-lts/modules.order";
        let one = alpine().command(
            &format!("apk info --who-owns {order}"),
            0,
            &format!("{order} is owned by linux-lts-6.12.8-r0\n"),
        );
        assert_eq!(keeps_the_system_running(&one, &id("apk:linux-lts")), RUNNING);
        assert_eq!(keeps_the_system_running(&alpine(), &id("apk:linux-lts")), LAST);
        for needed in ["apk:alpine-baselayout", "apk:busybox", "apk:musl", "apk:apk-tools", "apk:postmarketos-base"] {
            assert!(keeps_the_system_running(&one, &id(needed)).is_some(), "{needed}");
        }
        for free in ["apk:htop", "apk:linux-virt", "apk:linux-headers"] {
            assert_eq!(keeps_the_system_running(&one, &id(free)), None, "{free}");
        }
    }

    /// winget saying the app is installed already is a success; Windows' permission
    /// refused is said as that, not as "it gave no reason".
    #[test]
    #[cfg(unix)]
    fn wingets_already_installed_is_installed_and_a_refusal_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = temp_dirs("wingetcodes");
        std::fs::create_dir_all(&dirs.cache).unwrap();
        let winget = dirs.cache.join("winget");
        let says = |text: &str| {
            std::fs::write(&winget, format!("#!/bin/sh\necho '{text}'\nexit 1\n")).unwrap();
            std::fs::set_permissions(&winget, std::fs::Permissions::from_mode(0o755)).unwrap();
            run_program(&winget, &["install"], "The installer", &mut |_, _| true)
        };
        assert!(says("Found an existing package already installed. 0x8A15002B").is_ok());
        let refused = says("Installer failed with exit code: 0x800704c7").unwrap_err().told("Zoom");
        assert_eq!(refused.summary, "Not installed: Windows' permission wasn't given.");
        let other = says("Installer failed with exit code: 1603").unwrap_err().told("Zoom");
        assert_ne!(other.summary, refused.summary);
    }

    #[test]
    #[cfg(unix)]
    fn a_package_manager_asked_to_stop_is_let_finish() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = temp_dirs("letfinish");
        std::fs::create_dir_all(&dirs.cache).unwrap();
        let stand_in = |name: &str| {
            let path = dirs.cache.join(name);
            std::fs::write(&path, "#!/bin/sh\nsleep 0.4\necho done > \"$1\"\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // Asked to stop at once, each of them.
        let (pacman, other) = (stand_in("pacman"), stand_in("unpacker"));
        let (did, did_not) = (dirs.cache.join("pacman-did"), dirs.cache.join("unpacker-did"));
        let ran = run_program(&pacman, &[&did.display().to_string()], "pacman", &mut |_, _| false);
        assert!(ran.is_ok(), "installed, so not called cancelled: {ran:?}");
        assert!(did.is_file(), "it went on to its end");
        let ran = run_program(&other, &[&did_not.display().to_string()], "The unpacker", &mut |_, _| false);
        assert!(matches!(ran, Err(Error::Cancelled)), "{ran:?}");
        assert!(!did_not.exists(), "anything else is stopped as before");
        // Whichever way it is started.
        use crate::install::changes_the_system as delicate;
        assert!(delicate(Path::new("pkexec"), &["pacman", "-S", "--needed", "x"]));
        assert!(delicate(
            Path::new("/usr/bin/pkexec"),
            &["sh", "-c", "DEBIAN_FRONTEND=noninteractive apt-get -y install x"]
        ));
        assert!(delicate(Path::new("C:\\Windows\\winget.exe"), &["install", "x"]) || cfg!(unix));
        assert!(delicate(Path::new("winget.exe"), &["install", "x"]));
        assert!(!delicate(Path::new("flatpak"), &["install", "--user", "flathub", "org.example.App"]));
        assert!(!delicate(Path::new("sh"), &["-c", "tar xf game.tar"]));
    }

    #[test]
    #[cfg(unix)]
    fn what_a_failed_command_printed_is_kept_for_whoever_asks() {
        let (result, lines) = journal::keep(|| {
            run_program(
                Path::new("sh"),
                &["-c", "echo unpacking; printf 'half\\rdone\\n'; echo 'no space left' >&2; exit 3"],
                "The installer",
                &mut |_, _| true,
            )
        });
        // The person is told that it was not installed; the program's own last word
        // is there for whoever asks.
        assert_eq!(result.unwrap_err().told("Harbor").detail, "The installer said: no space left");
        // And everything else is there to be read: what was run, both things it wrote
        // to, and how it ended. A line it drew over ("half") is not something it said.
        let all = lines.join("\n");
        assert!(lines[0].starts_with("Running sh -c echo unpacking"), "{all}");
        assert!(all.contains("It printed:\n  unpacking\n  done\n"), "{all}");
        assert!(all.contains("It reported:\n  no space left\n"), "{all}");
        assert!(all.contains("It ended with exit status: 3"), "{all}");
        assert!(!all.contains("\n  half"), "{all}");

        // A command that cannot be started at all says so too.
        let (result, lines) = journal::keep(|| {
            let plan = InstallPlan {
                command: Some("bilby-no-such-program --now".to_string()),
                ..plan_for("x.AppImage", "linux-x64-debian")
            };
            let plan = InstallPlan { action: Action::RunCommand, ..plan };
            let dirs = temp_dirs("journal");
            execute(&plan, &asset("thing", None), &Fake(b""), &dirs, &|_| Ok(()), &mut |_, _| true)
        });
        assert!(result.is_err());
        assert!(lines.iter().any(|line| line.starts_with("Running bilby-no-such-program --now")), "{lines:?}");
        assert!(lines.last().unwrap().starts_with("Failed: "), "{lines:?}");
    }
}

mod launch_tests {
    use super::*;

    #[test]
    fn how_far_a_flatpak_install_has_got_is_read_from_what_it_prints() {
        assert_eq!(flatpak_progress("Installing 1/5…"), Some(0));
        assert_eq!(flatpak_progress("Installing 1/5… ███████████▍         47%  30.9 MB/s"), Some(94));
        assert_eq!(flatpak_progress("Installing 4/5… ██████████▌           53%  30.9 MB/s"), Some(706));
        assert_eq!(flatpak_progress("Updating 2/2… ████████████████████ 100%  1.0 MB/s"), Some(990));
        assert_eq!(flatpak_progress("Installing 1/1… ████████████████████ 100%"), Some(990));
        // Of many things, the last is still being fetched at 97%, and is not called done.
        assert_eq!(flatpak_progress("Installing 9/9… ███████████████████▍  97%  9.1 MB/s"), Some(989));
        assert_eq!(flatpak_progress("Installing 8/9… ████████████████████ 100%  9.1 MB/s"), Some(888));
        // One thing to install is not counted.
        assert_eq!(flatpak_progress("Installing…"), Some(0));
        assert_eq!(flatpak_progress("Installing… █████▍                27%  8.5 MB/s  00:13"), Some(270));
        assert_eq!(flatpak_progress("Updating… ████████████████████ 100%"), Some(990));
        // A system without a language of its own set has no "…" to print.
        assert_eq!(flatpak_progress("Installing 6/6? ???????????           51%"), Some(918));
        assert_eq!(flatpak_progress("Installing? ???????????           51%"), Some(510));
        assert_eq!(flatpak_progress("Installation complete."), None);
        assert_eq!(flatpak_progress("Looking for matches…"), None);
        assert_eq!(flatpak_progress("Installing runtime/org.freedesktop.Platform/x86_64/23.08"), None);
        assert_eq!(flatpak_progress(" 1.\t   \ttv.plex.PlexHTPC\tstable\ti\tflathub\t< 150.7 MB"), None);
    }

    /// Flatpak speaks the person's language, and is asked for English; but not with
    /// `LC_ALL`, by which it would fetch every language's translations.
    #[test]
    fn flatpak_answers_in_english_and_still_knows_the_persons_language() {
        let set = |all: Option<&str>| {
            let mut command = std::process::Command::new("flatpak");
            flatpak::messages_in_english(&mut command, all.map(Into::into));
            let named = |name: &str| command.get_envs().find(|(key, _)| *key == name).map(|(_, value)| value);
            let owned = |name: &str| named(name).map(|value| value.map(|v| v.to_string_lossy().into_owned()));
            (owned("LC_ALL"), owned("LC_MESSAGES"), owned("LANG"))
        };
        let english = Some(Some("C".to_string()));
        assert_eq!(set(None), (Some(None), english.clone(), None));
        assert_eq!(set(Some("")), (Some(None), english.clone(), None));
        assert_eq!(set(Some("zh_CN.UTF-8")), (Some(None), english, Some(Some("zh_CN.UTF-8".to_string()))));
    }

    /// The whole way: a stand-in that speaks Chinese unless it is asked not to.
    #[cfg(unix)]
    #[test]
    fn a_flatpak_install_says_how_far_it_is_whatever_the_language() {
        let mut dirs = super::planning_and_installing::temp_dirs("flatpak-language");
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        dirs.flatpak = dirs.downloads.join("flatpak");
        let script = "#!/bin/sh\n[ -z \"$LC_ALL\" ] && [ \"$LC_MESSAGES\" = C ] && say=Installing || say=正在安装\n\
                      echo \"${say}… ██████████            50%\"\nsleep 1\n";
        crate::test_program::a_program(&dirs.flatpak, script);
        let mut seen = Vec::new();
        run_flatpak(&dirs, &["install"], &mut |done, of| {
            seen.push((done, of));
            true
        })
        .unwrap();
        assert!(seen.contains(&(500, Some(1000))), "{seen:?}");
    }

    /// Found by Crumpet OS's audience: "Downloading 99%" for minutes.
    #[cfg(unix)]
    #[test]
    fn once_flatpak_has_fetched_everything_the_install_says_it_is_installing() {
        use crate::install::stage::{telling, Stage};
        let mut dirs = super::planning_and_installing::temp_dirs("flatpak-in-place");
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        dirs.flatpak = dirs.downloads.join("flatpak");
        let run = |lines: &str| {
            crate::test_program::a_program(&dirs.flatpak, &format!("#!/bin/sh\n{lines}\n"));
            let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let to = heard.clone();
            let done = telling(
                move |stage| to.borrow_mut().push(stage),
                || run_flatpak(&dirs, &["install"], &mut |_, _| true),
            );
            done.unwrap();
            let heard = heard.borrow().clone();
            heard
        };
        assert_eq!(run("echo 'Installing 2/2…  97%'\nsleep 0.5"), [], "still fetching");
        assert_eq!(
            run("echo 'Installing 2/2…  99%'\nsleep 0.5\necho 'Installing 2/2… 100%'\nsleep 0.5"),
            [Stage::Installing]
        );
    }

    /// Found by Crumpet OS's audience: an install that ended at 7% and gave no reason.
    #[cfg(unix)]
    #[test]
    fn an_installer_the_system_ended_says_that_and_what_usually_helps() {
        let mut dirs = super::planning_and_installing::temp_dirs("flatpak-ended");
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        dirs.flatpak = dirs.downloads.join("flatpak");
        let why = |script: &str| {
            crate::test_program::a_program(&dirs.flatpak, &format!("#!/bin/sh\n{script}\n"));
            run_flatpak(&dirs, &["install"], &mut |_, _| true).unwrap_err().told("Harbor")
        };
        let ended = why("echo 'Warning: something small' >&2\nkill -KILL $$");
        assert_eq!(ended.summary, "Harbor could not be installed.");
        assert!(ended.detail.starts_with("The system ended Flatpak"), "{ended:?}");
        assert!(ended.detail.contains("memory"), "{ended:?}");
        assert_eq!(ended.action, crumpet_fetch::told::Action::TryAgain);
        // Ended in another way, memory is not to blame, and what it said is what is known.
        assert_eq!(why("echo 'error: no such app' >&2\nexit 1").detail, "Flatpak said: error: no such app");
        assert_eq!(why("echo 'error: asked to stop' >&2\nkill -TERM $$").detail, "Flatpak said: error: asked to stop");
    }

    #[test]
    fn a_program_that_closes_at_once_gives_its_reason() {
        // Without FUSE: one line saying what is missing, for a client to put in.
        let fuse = closed("dlopen(): error loading libfuse.so.2\nAppImages require FUSE to run.").told("Pixel Tool");
        assert_eq!(fuse.summary, "Pixel Tool needs FUSE to run.");
        assert!(fuse.detail.contains("libfuse2"), "{fuse:?}");
        assert_eq!(fuse.action, crumpet_fetch::told::Action::Install(crumpet_fetch::told::Helper::Fuse));
        assert!(why_it_closed("FATAL:setuid_sandbox_host.cc(163)] The SUID sandbox helper binary was found, but is not configured correctly.").contains("sandbox"));
        let missing = why_it_closed(
            "app: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file",
        );
        assert!(missing.contains("libwebkit2gtk-4.1.so.0"), "{missing}");
        assert_eq!(why_it_closed("first\nsecond line\n\n"), "It closed straight away. It said: second line");
        assert_eq!(why_it_closed(""), "It closed straight away without saying why.");
    }

    /// The store may close while what it started runs on: that must not lose its
    /// reader, for a program that prints to a pipe nobody reads is ended by it.
    #[cfg(unix)]
    #[test]
    fn what_was_started_outlives_the_store() {
        use std::os::unix::fs::PermissionsExt;
        // The second time round this is the "store": it starts the program and closes.
        const PROGRAM: &str = "CRUMPET_TEST_OUTLIVES";
        if let Some(program) = std::env::var_os(PROGRAM) {
            launch_watched(std::path::Path::new(&program), &[], std::time::Duration::from_millis(300)).unwrap();
            std::process::exit(0);
        }
        let _one_at_a_time = super::SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("crumpet-outlives-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (program, done) = (dir.join("program"), dir.join("done"));
        let body = format!("#!/bin/sh\nsleep 2\necho one >&2\necho two >&2 && echo yes > '{}'\n", done.display());
        std::fs::write(&program, body).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let store = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["what_was_started_outlives_the_store", "--nocapture"])
            .env(PROGRAM, &program)
            .status()
            .unwrap();
        assert!(store.success());
        assert!(!done.exists(), "it had finished before the store closed");
        let started = std::time::Instant::now();
        while !done.exists() && started.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(done.exists(), "it was ended by what it printed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn starting_is_watched_for_a_moment() {
        use std::os::unix::fs::PermissionsExt;
        let _one_at_a_time = super::SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("bilby-launch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let watch = std::time::Duration::from_millis(1500);
        let broken = script("broken", "echo 'AppImages require FUSE to run.' >&2; exit 127");
        assert!(launch_watched(&broken, &[], watch).unwrap_err().to_string().contains("FUSE"));
        // One that stays up, and one that finishes cleanly, both count as started.
        assert!(launch_watched(&script("stays", "sleep 5"), &[], std::time::Duration::from_millis(300)).is_ok());
        assert!(launch_watched(&script("done", "exit 0"), &[], watch).is_ok());
        // Timed: one that is still running after its first moments says, when it
        // ends, how long it ran; one that ended at once says nothing.
        let (tell, told) = std::sync::mpsc::channel::<u64>();
        let quick = tell.clone();
        assert!(!launch_timed(
            &script("quick", "exit 0"),
            Box::new(move |seconds, _| quick.send(seconds + 1000).unwrap())
        )
        .unwrap());
        assert!(launch_timed(
            &script("plays", "sleep 4"),
            Box::new(move |seconds, ended| {
                assert!(ended, "told before it ended");
                tell.send(seconds).unwrap()
            }),
        )
        .unwrap());
        let seconds = told.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        assert!((3..=15).contains(&seconds), "{seconds}");
        assert!(told.recv_timeout(std::time::Duration::from_millis(1200)).is_err(), "told twice, or by the quick one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The script GOG's Linux games are started by ends well though the game lacked a
    /// library; and a game can close a moment after the watching is over.
    #[cfg(unix)]
    #[test]
    fn a_program_that_came_to_nothing_is_said_to_have() {
        use std::os::unix::fs::PermissionsExt;
        let _one_at_a_time = super::SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("crumpet-launch-nothing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let lacks =
            "echo './game: error while loading shared libraries: libjpeg.so.8: cannot open shared object file' >&2";
        let watch = std::time::Duration::from_millis(1500);
        let said = launch_watched(&script("lacks", lacks), &[], watch).unwrap_err().to_string();
        assert!(said.contains("libjpeg.so.8"), "{said}");
        // One that found another way after that, and says so, did start.
        let other = script("other", &format!("{lacks}; echo 'using our own' >&2"));
        assert!(launch_watched(&other, &[], watch).is_ok());
        // Nor is it one that left a game running, whatever a helper lacked.
        assert!(launch_watched(&script("helper", &format!("{lacks}; sleep 2 &")), &[], watch).is_ok());

        // Past its first moments: why, then that it ended, with no time played.
        let ends = |name: &str, body: &str| {
            let (tell, told) = std::sync::mpsc::channel::<String>();
            let why = tell.clone();
            let played = Box::new(move |seconds: u64, ended: bool| tell.send(format!("{seconds} {ended}")).unwrap());
            let soon: ClosedSoon = Box::new(move |error| why.send(error.to_string()).unwrap());
            assert!(launch_told(&script(name, body), &[], played, Some(soon)).unwrap());
            told.into_iter().collect::<Vec<String>>()
        };
        let broke = std::thread::scope(|scope| {
            let broke = scope.spawn(|| ends("broke", "sleep 5; exit 3"));
            let well = scope.spawn(|| ends("well", "sleep 3"));
            let untold = scope.spawn(|| {
                let (tell, told) = std::sync::mpsc::channel::<(u64, bool)>();
                let played = Box::new(move |seconds: u64, ended: bool| tell.send((seconds, ended)).unwrap());
                assert!(launch_timed_with(&script("untold", "sleep 5; exit 3"), &[], played).unwrap());
                told.into_iter().collect::<Vec<_>>()
            });
            let told = scope.spawn(|| ends("told", "sleep 5; kill -TERM $$"));
            for quiet in [well, told] {
                let quiet = quiet.join().unwrap();
                assert!(quiet.len() == 1 && quiet[0].ends_with("true") && !quiet[0].starts_with('0'), "{quiet:?}");
            }
            // (Where nobody asked to be told, its time counts.)
            let untold = untold.join().unwrap();
            assert!(untold.len() == 1 && untold[0].0 > 0 && untold[0].1, "{untold:?}");
            broke.join().unwrap()
        });
        assert_eq!(broke, ["It closed soon after it started, with an error.", "0 true"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_program_is_not_its_error_and_neither_is_one_after_a_while() {
        use super::launch::came_to_nothing;
        use std::os::unix::process::ExitStatusExt;
        let ended = |raw| std::process::ExitStatus::from_raw(raw);
        let (soon, later) = (std::time::Duration::from_secs(20), std::time::Duration::from_secs(70));
        for told in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGKILL] {
            // By the signal itself, and as a shell passes it on.
            assert!(
                !came_to_nothing(soon, &ended(told)) && !came_to_nothing(soon, &ended((128 + told) << 8)),
                "{told}"
            );
        }
        for broke in [libc::SIGSEGV, libc::SIGABRT, (128 + libc::SIGSEGV) << 8, 1 << 8] {
            assert!(came_to_nothing(soon, &ended(broke)) && !came_to_nothing(later, &ended(broke)), "{broke}");
        }
        assert!(!came_to_nothing(soon, &ended(0)));
    }
}

/// Tests that write a script and start it take turns. A script still open for writing
/// in one test, when another test starts a program, cannot be started ("text file
/// busy"): the new process holds the open file for a moment.
#[cfg(unix)]
static SCRIPTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(unix)]
mod unpack_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in AppImage: a script that unpacks itself the way a real one does.
    fn stand_in(dir: &Path, name: &str, works: bool) -> PathBuf {
        let body = if works {
            "#!/bin/sh\nif [ \"$1\" = \"--appimage-extract\" ]; then mkdir -p squashfs-root/usr/share; printf '#!/bin/sh\\necho started\\n' > squashfs-root/AppRun; chmod 644 squashfs-root/AppRun; printf '\\211PNG....' > squashfs-root/usr/share/app.png; ln -s usr/share/app.png squashfs-root/.DirIcon; exit 0; fi\nexit 1\n"
        } else {
            "#!/bin/sh\nexit 1\n"
        };
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_program_knows_where_it_lives_and_is_not_told_by_whoever_started_it() {
        let root = std::env::temp_dir().join(format!("bilby-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("Downloads").join("bilby-old.AppImage");
        let mounted = root.join("mount_old");
        let unpacked = root.join("Applications").join("bilby-new.AppDir");
        for folder in [old.parent().unwrap(), &mounted.join("usr/bin"), &unpacked.join("usr/bin")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        for file in [&old, &mounted.join("usr/bin/bilby"), &unpacked.join("usr/bin/bilby"), &unpacked.join("AppRun")] {
            std::fs::write(file, b"x").unwrap();
        }
        // Running out of the AppImage that is named: that file.
        assert_eq!(own_program(&mounted.join("usr/bin/bilby"), Some(&old), Some(&mounted)), Some(old.clone()));
        // An unpacked copy started by the old AppImage, which left its own name behind:
        // it lives in its folder, not in the file that started it.
        let exe = unpacked.join("usr/bin/bilby");
        assert_eq!(own_program(&exe, Some(&old), Some(&mounted)), Some(unpacked.join("AppRun")));
        assert_eq!(own_program(&exe, None, None), Some(unpacked.join("AppRun")));
        // A plain program somewhere: nowhere in particular.
        assert_eq!(own_program(&root.join("bin/bilby"), None, None), None);
        assert_eq!(own_program(&root.join("bin/bilby"), Some(&old), Some(&mounted)), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_started_is_not_told_it_is_the_stores_appimage() {
        let _one_at_a_time = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("bilby-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("says");
        std::fs::write(&script, format!("#!/bin/sh\nenv > '{}/env'\n", dir.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut command = std::process::Command::new(&script);
        command.env("APPIMAGE", "/somewhere/store.AppImage").env("APPDIR", "/tmp/.mount_store").env("KEPT", "yes");
        not_ours(&mut command);
        assert!(not_while_busy(|| command.status()).unwrap().success());
        let env = std::fs::read_to_string(dir.join("env")).unwrap();
        assert!(!env.contains("APPIMAGE=") && !env.contains("APPDIR="), "{env}");
        assert!(env.contains("KEPT=yes"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_started_gets_the_graphics_cache_back_only_where_the_store_turned_it_off() {
        let removed = |command: &std::process::Command| {
            let mut gone: Vec<String> = command
                .get_envs()
                .filter(|(_, value)| value.is_none())
                .map(|(name, _)| name.to_string_lossy().into_owned())
                .collect();
            gone.sort();
            gone
        };
        let mut command = std::process::Command::new("true");
        cache_back_if(&mut command, true);
        assert_eq!(removed(&command), ["CRUMPET_CACHE_OFF", "MESA_GLSL_CACHE_DISABLE", "MESA_SHADER_CACHE_DISABLE"]);
        // The person's own setting is passed on as it is.
        let mut command = std::process::Command::new("true");
        command.env("MESA_SHADER_CACHE_DISABLE", "true");
        cache_back_if(&mut command, false);
        assert!(removed(&command).is_empty());
        assert!(command.get_envs().any(|(name, value)| name == "MESA_SHADER_CACHE_DISABLE" && value.is_some()));
    }

    #[test]
    fn an_appimage_is_unpacked_into_a_folder_that_runs_without_fuse() {
        let _one_at_a_time = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("bilby-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = Dirs {
            applications: root.join("Applications"),
            cache: root.join("cache"),
            menu: root.join("menu"),
            ..Dirs::for_current_user()
        };
        std::fs::create_dir_all(&dirs.applications).unwrap();
        let appimage = stand_in(&dirs.applications, "Gauge-2.1.0-x86_64.AppImage", true);

        let program = unpack_appimage(&appimage).unwrap();
        assert_eq!(program, dirs.applications.join("Gauge-2.1.0-x86_64.AppDir").join("AppRun"));
        assert!(program.is_file() && !appimage.exists(), "the folder takes the file's place");
        assert_ne!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o111, 0, "and can be started");
        assert!(!dirs.applications.join(".unpacking-Gauge-2.1.0-x86_64").exists(), "nothing is left lying about");
        assert_eq!(unpacked_folder(&program), Some(dirs.applications.join("Gauge-2.1.0-x86_64.AppDir")));
        assert_eq!(unpacked_folder(&dirs.applications.join("x.AppImage")), None);
        // It starts like any program.
        assert!(launch_watched(&program, &[], std::time::Duration::from_millis(800)).is_ok());

        // Its menu entry starts the folder's program and carries its icon.
        let entry = add_menu_entry(&dirs, "own:workshop/gauge", "Gauge", &program).unwrap();
        let text = std::fs::read_to_string(entry).unwrap();
        assert!(text.contains("Gauge-2.1.0-x86_64.AppDir/AppRun"), "{text}");
        // Icons are taken out of the app only on Linux, where menu entries are used.
        assert!(text.contains("Icon=") || !cfg!(target_os = "linux"), "{text}");

        // Removing it removes the whole folder, and nothing outside Applications.
        assert!(!remove_placed(&dirs, &root.join("elsewhere").join("AppRun")));
        assert!(remove_placed(&dirs, &program));
        assert!(!dirs.applications.join("Gauge-2.1.0-x86_64.AppDir").exists());

        // One that cannot unpack itself is left as it was, with the reason.
        let stubborn = stand_in(&dirs.applications, "Old.AppImage", false);
        assert!(unpack_appimage(&stubborn).unwrap_err().to_string().contains("could not be unpacked"));
        assert!(stubborn.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(unix)]
mod unpack_for_real {
    /// Not a check that runs by itself: unpacks a real AppImage named in
    /// `CRUMPET_APPIMAGE` and prints the program to start.
    #[test]
    #[ignore]
    fn unpack_the_named_appimage() {
        let Ok(path) = std::env::var("CRUMPET_APPIMAGE") else { return };
        let program = super::unpack_appimage(std::path::Path::new(&path)).unwrap();
        println!("PROGRAM {}", program.display());
    }
}

/// A second download of a file the downloads folder has already gets a name of its
/// own, the number before its ending; the first is left as it is.
#[test]
fn a_download_never_takes_the_place_of_a_file_already_there() {
    let folder = std::env::temp_dir().join(format!("bilby-free-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(super::free_name(&folder, "Drift-2.2.0.flatpak"), folder.join("Drift-2.2.0.flatpak"));
    for name in ["Drift-2.2.0.flatpak", "tool-1.0.tar.gz", "README"] {
        std::fs::write(folder.join(name), b"mine").unwrap();
    }
    assert_eq!(super::free_name(&folder, "Drift-2.2.0.flatpak"), folder.join("Drift-2.2.0 (2).flatpak"));
    assert_eq!(super::free_name(&folder, "tool-1.0.tar.gz"), folder.join("tool-1.0 (2).tar.gz"));
    assert_eq!(super::free_name(&folder, "README"), folder.join("README (2)"));
    let part = crumpet_fetch::http::part_beside(&folder.join("x.tar.gz"));
    assert_ne!(part, crumpet_fetch::http::part_beside(&folder.join("x.tar.gz")), "each download its own");
    assert!(part.to_string_lossy().ends_with(".part") && part.to_string_lossy().contains("x.tar.gz."));
    let _ = std::fs::remove_dir_all(&folder);
}

/// A program that closes at once with an error is said to have, with what it
/// printed; nothing of it is left in a shared folder.
#[cfg(unix)]
#[test]
fn a_program_that_closes_at_once_says_why_and_leaves_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("bilby-launch-closes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join("closes");
    std::fs::write(&program, "#!/bin/sh\necho first >&2\necho 'it needs libfoo.so.3' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let said = super::launch::launch_watched(&program, &[], std::time::Duration::from_secs(5)).unwrap_err().to_string();
    assert!(said.contains("libfoo.so.3"), "{said}");
    assert!(!std::env::temp_dir().join(format!("bilby-launch-{}.log", std::process::id())).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn parcels_left_from_an_earlier_run_are_thrown_away_and_nothing_else() {
    let dirs = planning_and_installing::temp_dirs("sweep");
    let (bundles, apks) = (dirs.cache.join("bundles"), dirs.cache.join("apks"));
    let model = dirs.cache.join("models/.left.gguf.0123456789ab.download.part");
    let archives = dirs.cache.join("archives");
    for folder in [&bundles, &apks, &archives, model.parent().unwrap(), &dirs.downloads, &dirs.cache.join("http")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(bundles.join("left.flatpak"), "x").unwrap();
    let week_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 60 * 60);
    std::fs::File::create(&model).unwrap().set_modified(week_ago).unwrap();
    let lately = model.with_file_name(".lately.gguf.0123456789ab.download.part");
    std::fs::write(&lately, "x").unwrap();
    std::fs::write(archives.join("left.tar.gz"), "x").unwrap();
    std::fs::write(apks.join(".left.apk.0123456789ab.download.part"), "x").unwrap();
    std::fs::write(dirs.downloads.join("mine.apk"), "x").unwrap();
    std::fs::write(dirs.cache.join("http").join("kept.json"), "x").unwrap();
    // One another program is fetching at this moment is not left from before.
    let coming = apks.join(".now.apk.0123456789ab.download");
    std::fs::write(crumpet_fetch::http::resume_file(&coming), "x").unwrap();
    let tag = crumpet_fetch::http::resume_tag(&coming);
    let turn = crumpet_fetch::turn::Turn::now(&tag).unwrap();
    // Nor is an app that is about to be installed, however long Teacake takes to get ready.
    let installing = apks.join("installing.apk");
    std::fs::write(&installing, "x").unwrap();
    let its_turn = crumpet_fetch::turn::Turn::wait(&installing);
    sweep_parcels(&dirs);
    assert!(crumpet_fetch::http::resume_file(&coming).exists());
    assert!(installing.exists() && crumpet_fetch::turn::lock_of(&installing).exists());
    drop((turn, its_turn));
    sweep_parcels(&dirs);
    assert!(
        std::fs::read_dir(&bundles).unwrap().next().is_none() && std::fs::read_dir(&apks).unwrap().next().is_none()
    );
    assert!(!model.exists(), "a model may be gigabytes");
    assert!(lately.exists(), "and is carried on with where it was paused lately");
    assert!(std::fs::read_dir(&archives).unwrap().next().is_none());
    assert!(dirs.downloads.join("mine.apk").exists(), "the person's own downloads are theirs");
    assert!(dirs.cache.join("http").join("kept.json").exists());
    // Nothing there to sweep is nothing to do.
    sweep_parcels(&planning_and_installing::temp_dirs("sweep-none"));
}

/// Which version of an add-on to install, where Flathub has several.
mod add_on_versions {
    use crate::install::flatpak::{extension_of, version_to_install, versions_listed, versions_wanted};

    #[test]
    fn the_version_its_app_takes_is_chosen_else_the_newest() {
        // As `flatpak remote-ls flathub --all --columns=ref` lists them.
        let listing = "runtime/com.example.Code.tool.fish.Sources/x86_64/25.08\n\
            runtime/com.example.Code.tool.fish/x86_64/9.08\n\
            runtime/com.example.Code.tool.fish/x86_64/24.08\n\
            runtime/com.example.Code.tool.fish/x86_64/25.08\n\
            runtime/com.example.Code.tool.fish/aarch64/26.08\n\
            runtime/com.example.Code.tool.fish/x86_64/bad;name\n\
            app/com.example.Code/x86_64/stable\n";
        let there = versions_listed(listing, "com.example.Code.tool.fish", "x86_64");
        assert_eq!(there, ["9.08", "24.08", "25.08"]);
        // As the add-on and its app describe themselves.
        let add_on = "[Runtime]\nname=com.example.Code.tool.fish\n\n[ExtensionOf]\nref=app/com.example.Code/x86_64/stable\nruntime=x\n";
        assert_eq!(extension_of(add_on).as_deref(), Some("app/com.example.Code/x86_64/stable"));
        assert_eq!(extension_of("[Runtime]\nref=app/a.b.C/x86_64/stable\n"), None, "said elsewhere, it is not that");
        assert_eq!(extension_of("[ExtensionOf]\nref=app/a.b.C/../../x\n"), None);
        assert_eq!(extension_of("[ExtensionOf]\nref=runtime/a.b.C/x86_64/1 --user\n"), None);
        let app = "[Application]\nname=com.example.Code\n\n[Extension com.example.Code.tool]\ndirectory=tools\nversion=24.08\n\n\
            [Extension com.example.Code.Debug]\nversion=1\n\n[Extension com.example.Other]\nversions=7;8\n";
        assert_eq!(versions_wanted(app, "com.example.Code.tool.fish"), ["24.08"]);
        assert_eq!(versions_wanted(app, "com.example.Other"), ["7", "8"]);
        // (A name that only begins with the same letters is another add-on's.)
        assert!(versions_wanted(app, "com.example.Code.toolbox").is_empty());
        let wanted = |said: &[&str]| -> Vec<String> { said.iter().map(|v| v.to_string()).collect() };
        // The one the app takes; where it takes none that is there, the newest by
        // its numbers (not by its letters: "9.08" is the oldest here).
        assert_eq!(version_to_install(&wanted(&["24.08"]), &there).as_deref(), Some("24.08"));
        assert_eq!(version_to_install(&wanted(&["26.08"]), &there).as_deref(), Some("25.08"));
        assert_eq!(version_to_install(&[], &wanted(&["21.08", "stable", "25.08"])).as_deref(), Some("stable"));
        assert_eq!(version_to_install(&wanted(&["1"]), &[]), None);
    }
}

mod gog_games {
    use super::planning_and_installing::temp_dirs;
    use crate::install::{gog, plan, Action};
    use crumpet_fetch::asset::{AssetInfo, Format, TargetArch, TargetOs};
    use crumpet_fetch::error::{Error, Result};
    use crumpet_fetch::http::Http;
    use crumpet_fetch::model::Asset;
    use crumpet_fetch::platform::{Os, Platform};
    use std::io::Write;
    use std::path::Path;
    use std::sync::Mutex;

    /// An installer as GOG makes them for Linux: a script, then a zip holding the game
    /// under `data/noarch/` beside things that are the installer's own.
    fn installer(with_start: bool) -> Vec<u8> {
        let mut bytes = b"#!/bin/sh\n# This script was generated using Makeself\nexit 0\n".to_vec();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, mode: u32, text: &[u8]| {
            zip.start_file(name, plain.unix_permissions(mode)).unwrap();
            zip.write_all(text).unwrap();
        };
        if with_start {
            put("data/noarch/start.sh", 0o755, b"#!/bin/sh\nexec ./game/run\n");
        }
        put("data/noarch/game/run", 0o755, b"the game");
        put("data/noarch/game/data.bin", 0o644, b"its data");
        put("data/noarch/gameinfo", 0o644, b"A Game\n1.0\n");
        put("data/noarch/support/icon.png", 0o644, b"\x89PNG its picture");
        put("meta/config.lua", 0o644, b"the installer's own");
        put("scripts/mojosetup_init.lua", 0o644, b"the installer's own");
        // A library under a second name, as these installers have them; and two
        // links that lead out of the game's folder.
        zip.start_file("data/noarch/game/libs/libthing.so.1.2", plain.unix_permissions(0o644)).unwrap();
        zip.write_all(b"a library").unwrap();
        zip.add_symlink("data/noarch/game/libs/libthing.so.1", "libthing.so.1.2", plain).unwrap();
        zip.add_symlink("data/noarch/game/libs/out", "../../../../elsewhere", plain).unwrap();
        zip.add_symlink("data/noarch/game/passwd", "/etc/passwd", plain).unwrap();
        // Links that each read as staying inside, and together lead out: "here", then
        // "up from here" twice, and a file to be written through them. And a link to
        // a link that comes after it, which is fine; one to nothing; one to itself.
        zip.add_symlink("data/noarch/here", ".", plain).unwrap();
        zip.add_symlink("data/noarch/up", "here/..", plain).unwrap();
        zip.add_symlink("data/noarch/upper", "up/..", plain).unwrap();
        zip.start_file("data/noarch/up/escaped", plain.unix_permissions(0o644)).unwrap();
        zip.write_all(b"written outside").unwrap();
        zip.add_symlink("data/noarch/climbs", "here/..", plain).unwrap();
        // Up and out, and back in by the name the folder has while it is unpacked.
        zip.add_symlink("data/noarch/round", "here/../7.unpacking/start.sh", plain).unwrap();
        zip.add_symlink("data/noarch/game/libs/libthing.so", "libthing.so.1", plain).unwrap();
        zip.add_symlink("data/noarch/game/libs/nothing", "not-there", plain).unwrap();
        zip.add_symlink("data/noarch/game/libs/self", "self", plain).unwrap();
        bytes.extend(zip.finish().unwrap().into_inner());
        bytes
    }

    /// A Windows game says itself how it is started; only a program inside its own
    /// folder is believed.
    #[test]
    fn a_windows_game_is_started_as_its_own_file_says() {
        let root = std::env::temp_dir().join(format!("bilby-gog-task-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("drive_c").join("GOG Games").join("A Game");
        std::fs::create_dir_all(game.join("DOSBOX")).unwrap();
        std::fs::write(game.join("DOSBOX").join("dosbox.exe"), b"MZ").unwrap();
        let info = |path: &str, from: &str| {
            let text = serde_json::json!({ "gameId": "7", "playTasks": [
                { "category": "tool", "path": "other.exe", "type": "FileTask" },
                { "isPrimary": true, "type": "FileTask", "path": path, "workingDir": from,
                  "arguments": "-conf \"..\\a game.conf\" -noconsole -c \"exit\" \"\" \"say \\\"hi\\\"\" \"C:\\dir\\\\\" end" },
            ]});
            std::fs::write(game.join("goggame-7.info"), text.to_string()).unwrap();
        };
        info("DOSBOX\\dosbox.exe", "DOSBOX");
        let task = gog::play_task(&root, 7).unwrap();
        assert_eq!(task.program, game.join("DOSBOX").join("dosbox.exe"));
        assert_eq!(task.from, game.join("DOSBOX"));
        assert_eq!(
            task.arguments,
            ["-conf", "..\\a game.conf", "-noconsole", "-c", "exit", "", "say \"hi\"", "C:\\dir\\", "end"]
        );
        // Spelled with other capitals than the file has, as Windows allows.
        info("dosbox\\DOSBox.EXE", "Dosbox");
        let task = gog::play_task(&root, 7).unwrap();
        assert_eq!(task.program, game.join("DOSBOX").join("dosbox.exe"));
        assert_eq!(task.from, game.join("DOSBOX"));
        // No folder said: the program's own.
        info("DOSBOX\\dosbox.exe", "");
        assert_eq!(gog::play_task(&root, 7).unwrap().from, game.join("DOSBOX"));
        // Another game's file, a program that is not there, and ways out of the folder.
        assert_eq!(gog::play_task(&root, 8), None);
        for (path, from) in [
            ("DOSBOX\\gone.exe", "DOSBOX"),
            ("..\\..\\windows\\system32\\cmd.exe", ""),
            ("C:\\windows\\system32\\cmd.exe", ""),
            ("DOSBOX\\dosbox.exe", "..\\.."),
        ] {
            info(path, from);
            assert_eq!(gog::play_task(&root, 7), None, "{path} from {from}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_linux_installer_is_unpacked_without_being_run() {
        let dirs = temp_dirs("gog-unpack");
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let file = dirs.downloads.join("a_game_1_0.sh");
        std::fs::write(&file, installer(true)).unwrap();
        let into = dirs.applications.join("GOG").join("7");
        let start = gog::unpack(&file, &into, &mut |_, _| true).unwrap().start;
        assert_eq!(start, into.join("start.sh"));
        assert_eq!(std::fs::read(into.join("game").join("data.bin")).unwrap(), b"its data");
        // A link is a link again, and reads as what it points to; one that leads
        // out of the game's folder is not made at all.
        #[cfg(unix)]
        {
            let link = into.join("game").join("libs").join("libthing.so.1");
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
            assert_eq!(std::fs::read(&link).unwrap(), b"a library");
            assert!(std::fs::symlink_metadata(into.join("game").join("libs").join("out")).is_err());
            assert!(std::fs::symlink_metadata(into.join("game").join("passwd")).is_err());
            // A link to a link is made, whichever came first in the installer.
            assert_eq!(std::fs::read(into.join("game").join("libs").join("libthing.so")).unwrap(), b"a library");
            assert!(std::fs::symlink_metadata(into.join("game").join("libs").join("nothing")).is_err());
            assert!(std::fs::symlink_metadata(into.join("game").join("libs").join("self")).is_err());
            // "here" is harmless and stays. The file "written through" the link up is
            // inside, in a folder of that name: no link was there to be written
            // through. Nothing was written beside the game's folder.
            assert!(std::fs::symlink_metadata(into.join("here")).unwrap().file_type().is_symlink());
            assert!(std::fs::symlink_metadata(into.join("up")).unwrap().is_dir());
            assert_eq!(std::fs::read(into.join("up").join("escaped")).unwrap(), b"written outside");
            // ("upper" is "up from that folder": the game's own folder, and fine.)
            assert_eq!(std::fs::canonicalize(into.join("upper")).unwrap(), std::fs::canonicalize(&into).unwrap());
            // The same climb with no folder in its way leads out, and is not made.
            assert!(std::fs::symlink_metadata(into.join("climbs")).is_err());
            assert!(std::fs::symlink_metadata(into.join("round")).is_err());
            assert!(!into.parent().unwrap().join("escaped").exists());
            assert!(!into.parent().unwrap().parent().unwrap().join("escaped").exists());
        }
        // Installed again over itself: what the person has there is still there, also in a
        // file the game came with, whose own is then beside it.
        std::fs::create_dir_all(into.join("game").join("saves")).unwrap();
        std::fs::write(into.join("game").join("saves").join("one.sav"), b"hours of play").unwrap();
        std::fs::write(into.join("game").join("data.bin"), b"changed").unwrap();
        gog::unpack(&file, &into, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(into.join("game").join("saves").join("one.sav")).unwrap(), b"hours of play");
        assert_eq!(std::fs::read(into.join("game").join("data.bin")).unwrap(), b"changed");
        assert_eq!(std::fs::read(into.join("game").join("data.bin (came with the game)")).unwrap(), b"its data");
        assert!(!into.with_extension("replaced").exists() && !into.with_extension("unpacking").exists());
        // Cut short at the worst moment, the game is in the folder set aside and
        // nowhere else: the next install starts from it, and the save is still there.
        std::fs::rename(&into, into.with_extension("replaced")).unwrap();
        gog::unpack(&file, &into, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(into.join("game").join("saves").join("one.sav")).unwrap(), b"hours of play");
        assert!(!into.with_extension("replaced").exists() && !into.with_extension("unpacking").exists());
        // Only the game: what is the installer's own stays in the installer.
        assert!(!into.join("meta").exists() && !into.join("scripts").exists() && !into.join("data").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name: &str| std::fs::metadata(into.join(name)).unwrap().permissions().mode() & 0o111;
            assert!(mode("start.sh") != 0 && mode("game/run") != 0, "what is run can be run");
            assert_eq!(mode("game/data.bin"), 0, "and what is not, is not");
        }
        // Removing the game is removing its folder, and nothing beside it.
        assert_eq!(gog::folder_of(&dirs, &start), Some(into.clone()));
        assert_eq!(gog::folder_of(&dirs, &dirs.applications.join("GOG")), None);
        assert_eq!(gog::folder_of(&dirs, &dirs.applications.join("Other").join("x")), None);

        // An installer that is not one leaves the game that was there as it was.
        std::fs::write(&file, b"#!/bin/sh\nnot a zip at all").unwrap();
        assert!(gog::unpack(&file, &into, &mut |_, _| true).is_err());
        std::fs::write(&file, installer(false)).unwrap();
        let odd = gog::unpack(&file, &into, &mut |_, _| true).unwrap_err().to_string();
        assert!(odd.contains("not one of GOG's installers"), "{odd}");
        assert!(into.join("start.sh").is_file() && !into.with_extension("unpacking").exists());
        // Stopped part way: the same.
        std::fs::write(&file, installer(true)).unwrap();
        assert!(matches!(gog::unpack(&file, &into, &mut |_, _| false), Err(Error::Cancelled)));
        assert!(into.join("start.sh").is_file() && !into.with_extension("unpacking").exists());
    }

    /// GOG, for a game numbered 7 with one installer for Linux and one for Macs. (It gives
    /// no sum for either.)
    struct Gog {
        installer: Vec<u8>,
        asked: Mutex<Vec<String>>,
    }

    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            if url == "https://api.gog.com/products/7?expand=downloads" {
                let size = self.installer.len();
                return Ok(format!(
                    r#"{{"id":7,"downloads":{{"installers":[{{"os":"linux","language":"en","version":"1.0","total_size":{size},
                    "files":[{{"id":"en3installer0","size":{size},"downlink":"https://api.gog.com/products/7/downlink/installer/en3installer0"}}]}},
                    {{"os":"mac","language":"en","version":"1.0","total_size":{size},
                    "files":[{{"id":"en2installer0","size":{size},"downlink":"https://api.gog.com/products/7/downlink/installer/en2installer0"}}]}}]}}}}"#
                ));
            }
            Err(Error::NotFound(url.to_string()))
        }
        fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
            self.asked.lock().unwrap().push(format!("{url} as {authorization}"));
            match authorization {
                // (A Mac's is no program for Windows; here it is named like one, to be opened
                // on Linux too, as GOG's for Windows are on Windows.)
                "Bearer LENT" if url.ends_with("en2installer0") => {
                    Ok(r#"{"downlink":"https://cdn.example.net/a/setup_a_game.exe?token=t"}"#.to_string())
                }
                "Bearer LENT" => Ok(r#"{"downlink":"https://cdn.example.net/a/a_game_1_0.sh?token=t"}"#.to_string()),
                _ => Err(Error::Status { code: 401, url: url.to_string() }),
            }
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            self.asked.lock().unwrap().push(format!("download {}", url.split('?').next().unwrap_or(url)));
            std::fs::write(dest, &self.installer)?;
            Ok(String::new())
        }
    }

    fn game(os: &str) -> Asset {
        Asset {
            name: "GOG installer".to_string(),
            size: 0,
            url: gog::name_of(7, os),
            digest: None,
            info: Some(AssetInfo {
                format: Format::GogGame,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
                android: None,
            }),
            adds_source: None,
            classic: false,
        }
    }

    /// A piece of extra content as GOG packs one for Linux: files for the game's
    /// folder, with a `start.sh` and `gameinfo` of its own that are not the game's.
    fn extra_content() -> Vec<u8> {
        let mut bytes = b"#!/bin/sh\n# This script was generated using Makeself\nexit 0\n".to_vec();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, mode, text) in [
            ("data/noarch/start.sh", 0o755, &b"#!/bin/sh\nexit 1\n"[..]),
            ("data/noarch/gameinfo", 0o644, b"Extra\n1.0\n"),
            ("data/noarch/game/data.bin", 0o644, b"its data, changed"),
            ("data/noarch/game/extra/skin.bin", 0o644, b"a new skin"),
        ] {
            zip.start_file(name, plain.unix_permissions(mode)).unwrap();
            zip.write_all(text).unwrap();
        }
        zip.add_symlink("data/noarch/game/extra/latest", "skin.bin", plain).unwrap();
        zip.add_symlink("data/noarch/game/extra/out", "../../../elsewhere", plain).unwrap();
        bytes.extend(zip.finish().unwrap().into_inner());
        bytes
    }

    /// An installer that holds these in the game's folder.
    fn holding(files: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes = b"#!/bin/sh\nexit 0\n".to_vec();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in files {
            zip.start_file(format!("data/noarch/{name}"), plain.unix_permissions(0o644)).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.add_symlink("data/noarch/latest", files[0].0, plain).unwrap();
        bytes.extend(zip.finish().unwrap().into_inner());
        bytes
    }

    const ONE: &[(&str, &str)] =
        &[("start.sh", "#!one"), ("gameinfo", "G\n1\n"), ("save.dat", "new game"), ("level.pak", "level 1")];
    const TWO: &[(&str, &str)] =
        &[("start.sh", "#!two"), ("gameinfo", "G\n2\n"), ("save.dat", "new one"), ("level.pak", "level 2")];
    const LIST: &str = ".crumpet-files";

    /// A game numbered 7 from an installer that is kept where installers are.
    fn kept_and_unpacked(tag: &str) -> (crate::install::Dirs, std::path::PathBuf, std::path::PathBuf) {
        let dirs = temp_dirs(tag);
        let (kept, into) = (dirs.downloads.join("GOG/7"), dirs.applications.join("GOG/7"));
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("g_1.sh"), holding(ONE)).unwrap();
        std::fs::write(kept.join("g_2.sh"), holding(TWO)).unwrap();
        gog::unpack(&kept.join("g_1.sh"), &into, &mut |_, _| true).unwrap();
        (dirs, kept, into)
    }

    /// What is written down of what came out of a real installer is what is in the files: they
    /// are known when nothing but that is left to know them by.
    #[test]
    fn a_games_files_are_known_by_what_its_installer_held() {
        let (dirs, kept, into) = kept_and_unpacked("gog-sums");
        for (name, _) in ONE {
            let file = std::fs::File::options().write(true).open(into.join(name)).unwrap();
            file.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        }
        std::fs::remove_file(kept.join("g_1.sh")).unwrap();
        let done = gog::unpack(&kept.join("g_2.sh"), &into, &mut |_, _| true).unwrap().kept;
        assert!(done.beside.is_empty() && done.used.is_empty() && done.parts.is_empty(), "{done:?}");
        assert_eq!(std::fs::read(into.join("save.dat")).unwrap(), b"new one");
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    /// The first update of a game that Crumpet Fetch 0.14 or before unpacked.
    #[test]
    fn a_save_played_before_there_was_a_list_is_still_the_one_that_is_read() {
        let (dirs, kept, into) = kept_and_unpacked("gog-first");
        // Extra content was added then too: its installer is in a folder of its own.
        let extra = dirs.downloads.join("GOG/9/extra.sh");
        std::fs::create_dir_all(extra.parent().unwrap()).unwrap();
        std::fs::write(&extra, holding(&[("level.pak", "a skin")])).unwrap();
        std::fs::remove_file(into.join(LIST)).unwrap();
        gog::unpack_over(&extra, &into, &mut |_, _| true).unwrap();
        assert!(!into.join(LIST).exists(), "a list of the content alone makes all else the person's");
        std::fs::write(into.join("save.dat"), "forty hours").unwrap();
        let done = gog::unpack(&kept.join("g_2.sh"), &into, &mut |_, _| true).unwrap().kept;
        let read = |name: &str| std::fs::read_to_string(into.join(name)).unwrap();
        assert_eq!([read("save.dat"), read("level.pak"), read("start.sh")], ["forty hours", "level 2", "#!two"]);
        assert_eq!(done.used, [into.join("save.dat")]);
        assert!(done.beside.is_empty() && done.parts.is_empty(), "{done:?}");
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    /// Two of Crumpet's apps, and one game.
    #[test]
    fn a_game_is_done_something_to_by_one_app_at_a_time() {
        let (dirs, kept, into) = kept_and_unpacked("gog-turns");
        std::fs::write(into.join("save.dat"), "forty hours").unwrap();
        let theirs = crumpet_fetch::turn::Turn::now(&into).unwrap();
        for refused in [
            gog::unpack(&kept.join("g_2.sh"), &into, &mut |_, _| true).map(|_| ()),
            gog::unpack_over(&kept.join("g_2.sh"), &into, &mut |_, _| true),
        ] {
            let refused = refused.unwrap_err().to_string();
            assert!(refused.contains("already being downloaded"), "{refused}");
        }
        assert!(!crate::install::remove_placed(&dirs, &into.join("start.sh")), "nor is it removed meanwhile");
        assert_eq!(std::fs::read(into.join("save.dat")).unwrap(), b"forty hours");
        assert_eq!(std::fs::read(into.join("level.pak")).unwrap(), b"level 1");
        drop(theirs);
        gog::unpack(&kept.join("g_2.sh"), &into, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(into.join("level.pak")).unwrap(), b"level 2");
        // Where nothing came of an install, no mark of the turn is left either.
        let other = into.with_file_name("8");
        std::fs::write(kept.join("not_one.sh"), "nothing").unwrap();
        gog::unpack(&kept.join("not_one.sh"), &other, &mut |_, _| true).unwrap_err();
        assert!(!crumpet_fetch::turn::lock_of(&other).exists());
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    #[test]
    fn removing_a_game_removes_what_updates_left_and_says_so_before() {
        let (dirs, _, into) = kept_and_unpacked("gog-remove");
        // (As the folder is read, with this system's own sign between two names.)
        let into: std::path::PathBuf = into.components().collect();
        let entry = |id: &str, path: &Path| crumpet_fetch::library::InstalledApp {
            id: id.to_string(),
            path: Some(path.display().to_string()),
            store_managed: true,
            ..Default::default()
        };
        let start = into.join("start.sh");
        let said = |id: &str, path: &Path| crate::install::saves_go_too(&dirs, &entry(id, path));
        let plain = "Saved games and settings in the game's own folder are removed with it.";
        assert_eq!(said("gog:7", &start).as_deref(), Some(plain));
        let (aside, before) = (into.with_extension("kept-2"), into.with_extension("replaced"));
        for left in [&aside, &before, &into.with_extension("finished"), &into.with_file_name("77.kept-1")] {
            std::fs::create_dir_all(left).unwrap();
            std::fs::write(left.join("save.dat"), "forty hours").unwrap();
        }
        let more = format!("{plain} So is what is left in {}, {}.", aside.display(), before.display());
        assert_eq!(said("gog:7", &start), Some(more));
        // One for Windows has a Windows of its own, and an app that is no game of a store's
        // keeps nothing in the folder of its program.
        let windows = crate::winrun::folder_for(&dirs, &gog::name_of(8, "windows")).join("run");
        assert_eq!(said("gog:8", &windows).as_deref(), Some(plain));
        assert_eq!(said("epic:tidewater", &windows).as_deref(), Some(plain));
        assert_eq!(said("github:harbor/notes", &windows), None);
        assert_eq!(said("gog:7", Path::new("/usr/bin/tidewater")), None);
        assert!(crate::install::remove_placed(&dirs, &start));
        let left: Vec<_> =
            std::fs::read_dir(into.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["77.kept-1"], "another game's stays");
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    /// Its version for Windows is installed instead: the saves of the one for Linux are not gone
    /// before the person removes the game.
    #[test]
    fn what_a_game_for_linux_saved_stays_when_its_other_version_takes_its_place() {
        let (dirs, _, into) = kept_and_unpacked("gog-other-version");
        std::fs::write(into.join("saved.dat"), "forty hours").unwrap();
        let library = crumpet_fetch::library::Library::default();
        assert!(!crate::install::remove_replaced(&dirs, &library, "gog:7", &into.join("start.sh")));
        assert_eq!(std::fs::read(into.join("saved.dat")).unwrap(), b"forty hours");
        let windows = crate::winrun::folder_for(&dirs, &gog::name_of(7, "windows"));
        std::fs::create_dir_all(windows.join("prefix/drive_c")).unwrap();
        crate::winrun::write_launcher(&windows, Path::new("/x/umu-run"), &windows.join("prefix/a.exe")).unwrap();
        let entry = crumpet_fetch::library::InstalledApp {
            id: "gog:7".to_string(),
            path: Some(windows.join("run").display().to_string()),
            store_managed: true,
            ..Default::default()
        };
        // The person is told before it that both go, and what an update of that one left.
        let aside = into.with_extension("kept-1");
        std::fs::create_dir_all(&aside).unwrap();
        let into: std::path::PathBuf = into.components().collect();
        let aside: std::path::PathBuf = aside.components().collect();
        let said = crate::install::saves_go_too(&dirs, &entry).unwrap();
        let both = format!("So is what is left in {}, {}.", into.display(), aside.display());
        assert!(said.ends_with(&both), "{said}");
        // And where the one for Linux took the place of the one for Windows.
        let start = Some(into.join("start.sh").display().to_string());
        let other = crumpet_fetch::library::InstalledApp { path: start, ..entry.clone() };
        let said = crate::install::saves_go_too(&dirs, &other).unwrap();
        let both = format!("So is what is left in {}, {}.", aside.display(), windows.display());
        assert!(said.ends_with(&both), "{said}");
        // What cannot be deleted is still said to be there, also once the game itself has gone,
        // and goes the next time. (A file, where a folder is expected, is not deleted.)
        std::fs::remove_dir(&aside).unwrap();
        std::fs::write(&aside, "").unwrap();
        assert!(crate::install::take_off(&dirs, &library, &entry).is_err());
        assert!(!into.exists() && !windows.exists() && aside.exists());
        assert!(crate::install::take_off(&dirs, &library, &entry).is_err());
        std::fs::remove_file(&aside).unwrap();
        std::fs::create_dir_all(&aside).unwrap();
        // So is a Windows whose way in went, and not the rest: the person is told of it again.
        std::fs::create_dir_all(windows.join("prefix/drive_c")).unwrap();
        assert!(crate::install::saves_go_too(&dirs, &other).unwrap().ends_with(&both));
        crate::install::take_off(&dirs, &library, &entry).unwrap();
        assert!(!into.exists() && !windows.exists() && !aside.exists());
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    /// Said before many gigabytes are fetched, and not after.
    #[cfg(target_os = "linux")]
    #[test]
    fn nothing_is_fetched_for_a_game_that_is_running_or_is_being_updated() {
        let _one_at_a_time = crate::carry::tests::LENDING.lock().unwrap_or_else(|e| e.into_inner());
        let (dirs, _, into) = kept_and_unpacked("gog-runs");
        let gog = Gog { installer: installer(true), asked: Mutex::default() };
        let update = || {
            crumpet_fetch_accounts::gog_account::lend("LENT");
            let done = gog::carry_out(&gog, &dirs, &game("linux"), &|_| Ok(()), &[], false, &mut |_, _| true);
            crumpet_fetch_accounts::gog_account::take_back();
            done.unwrap_err().to_string()
        };
        let mut running = std::process::Command::new("sleep").arg("60").current_dir(&into).spawn().unwrap();
        let refused = update();
        running.kill().unwrap();
        running.wait().unwrap();
        assert!(refused.contains("Close the game first"), "{refused}");
        let theirs = crumpet_fetch::turn::Turn::now(&into).unwrap();
        assert!(update().contains("already being downloaded"));
        drop(theirs);
        assert!(gog.asked.lock().unwrap().is_empty(), "{:?}", gog.asked.lock().unwrap());
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    #[test]
    fn extra_content_is_laid_over_the_game_it_is_for() {
        let dirs = temp_dirs("gog-extra");
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let (game_file, extra_file) = (dirs.downloads.join("a_game.sh"), dirs.downloads.join("extra.sh"));
        std::fs::write(&game_file, installer(true)).unwrap();
        std::fs::write(&extra_file, extra_content()).unwrap();
        let game = dirs.applications.join("GOG").join("7");
        // With no game there, nothing is written anywhere.
        assert!(gog::unpack_over(&extra_file, &game, &mut |_, _| true).is_err());
        assert!(!game.exists() && !game.with_extension("adding").exists());
        gog::unpack(&game_file, &game, &mut |_, _| true).unwrap();
        std::fs::write(game.join("game").join("save.dat"), b"the person's own").unwrap();
        gog::unpack_over(&extra_file, &game, &mut |_, _| true).unwrap();
        let read = |inside: &str| std::fs::read(game.join(inside)).unwrap();
        // Its files are in, in place of the game's by the same name; the rest stays.
        assert_eq!(read("game/extra/skin.bin"), b"a new skin");
        assert_eq!(read("game/data.bin"), b"its data, changed");
        assert_eq!(read("game/run"), b"the game");
        assert_eq!(read("game/save.dat"), b"the person's own");
        // What starts the game and what it says of itself are still the game's.
        assert_eq!(read("start.sh"), b"#!/bin/sh\nexec ./game/run\n");
        assert_eq!(read("gameinfo"), b"A Game\n1.0\n");
        #[cfg(unix)]
        {
            assert_eq!(std::fs::read_link(game.join("game/extra/latest")).unwrap(), Path::new("skin.bin"));
            assert!(std::fs::symlink_metadata(game.join("game/extra/out")).is_err(), "a link leading out was made");
        }
        assert!(!game.with_extension("adding").exists(), "the folder it was taken out into is left behind");
        // Stopped, or not an installer: the game is as it was, and nothing is left beside it.
        assert!(matches!(gog::unpack_over(&extra_file, &game, &mut |_, _| false), Err(Error::Cancelled)));
        std::fs::write(&extra_file, b"not a zip at all").unwrap();
        assert!(gog::unpack_over(&extra_file, &game, &mut |_, _| true).is_err());
        assert!(!game.with_extension("adding").exists());
        assert_eq!(read("game/extra/skin.bin"), b"a new skin");
        // A link in the game where the content has a folder: followed where it leads
        // inside the game, and nothing is written through one that leads out of it.
        #[cfg(unix)]
        {
            let outside = dirs.downloads.join("outside");
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(&extra_file, extra_content()).unwrap();
            std::fs::rename(game.join("game/extra"), game.join("game/extra_v2")).unwrap();
            std::os::unix::fs::symlink("extra_v2", game.join("game/extra")).unwrap();
            std::fs::remove_file(game.join("game/extra_v2/skin.bin")).unwrap();
            gog::unpack_over(&extra_file, &game, &mut |_, _| true).unwrap();
            assert_eq!(read("game/extra_v2/skin.bin"), b"a new skin");
            assert!(std::fs::symlink_metadata(game.join("game/extra")).unwrap().file_type().is_symlink());
            std::fs::remove_file(game.join("game/extra")).unwrap();
            std::os::unix::fs::symlink(&outside, game.join("game/extra")).unwrap();
            assert!(gog::unpack_over(&extra_file, &game, &mut |_, _| true).is_err());
            assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "written outside the game");
            std::fs::remove_file(game.join("game/extra")).unwrap();
            std::fs::rename(game.join("game/extra_v2"), game.join("game/extra")).unwrap();
        }
        // The game has a folder where the content has a file: said, and left alone.
        std::fs::remove_file(game.join("game/data.bin")).unwrap();
        std::fs::create_dir_all(game.join("game/data.bin")).unwrap();
        std::fs::write(&extra_file, extra_content()).unwrap();
        let said = gog::unpack_over(&extra_file, &game, &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("has a folder where this content has a file"), "{said}");
        assert!(game.join("game/data.bin").is_dir());
        std::fs::remove_dir(game.join("game/data.bin")).unwrap();
        // Installing the game again keeps what was added that the game has no file for.
        gog::unpack(&game_file, &game, &mut |_, _| true).unwrap();
        assert_eq!(read("game/extra/skin.bin"), b"a new skin");
        assert_eq!(read("game/data.bin"), b"its data");
        // And a file of the content's in place of the game's is not taken for a save.
        gog::unpack_over(&extra_file, &game, &mut |_, _| true).unwrap();
        assert_eq!(read("game/data.bin"), b"its data, changed");
        let kept = gog::unpack(&game_file, &game, &mut |_, _| true).unwrap().kept;
        assert_eq!(read("game/data.bin"), b"its data");
        assert!(kept.beside.is_empty() && !game.join("game/data.bin (came with the game)").exists());
        let _ = std::fs::remove_dir_all(dirs.downloads.parent().unwrap());
    }

    #[test]
    fn extra_content_is_named_with_its_game_and_refused_without_it() {
        assert_eq!(gog::name_of_add_on(9, "linux", 7), "gog-game://9/linux/for/7");
        assert_eq!(gog::parts_of("gog-game://9/linux/for/7"), Some((9, "linux")));
        assert_eq!(gog::game_of("gog-game://9/linux/for/7"), Some(7));
        assert_eq!(gog::game_of("gog-game://9/linux"), None);
        // Put into its game, the library's entry names the game; only saved or
        // opened (a file is handed back), or a game itself, it names none.
        let outcome = |file: Option<&str>| crate::install::Outcome {
            message: String::new(),
            file: file.map(std::path::PathBuf::from),
            store_managed: false,
            flatpak_app: None,
            package: None,
            source: None,
        };
        assert_eq!(gog::put_into("gog-game://9/linux/for/7", &outcome(None)), Some("gog:7".to_string()));
        assert_eq!(gog::put_into("gog-game://9/mac/for/7", &outcome(Some("setup.pkg"))), None);
        assert_eq!(gog::put_into("gog-game://9/linux", &outcome(None)), None);
        for not in [
            "gog-game://9/linux/for/",
            "gog-game://9/linux/for/x",
            "gog-game://9/linux/for/7/8",
            "gog-game://9/linux/with/7",
            "gog-game://9/linux/for/../7",
            "gog-game://9/plan9/for/7",
            "https://example.org/for/7",
        ] {
            assert_eq!((gog::parts_of(not), gog::game_of(not)), (None, None), "{not}");
        }
    }

    #[test]
    fn a_game_from_the_persons_gog_library_is_planned_and_named() {
        assert_eq!(gog::name_of(7, "linux"), "gog-game://7/linux");
        assert_eq!(gog::parts_of("gog-game://1207658924/windows"), Some((1207658924, "windows")));
        for not in [
            "gog-game://7/plan9",
            "gog-game://x/linux",
            "gog-game://7",
            "https://gog.com/7/linux",
            "gog-game://-7/linux",
        ] {
            assert_eq!(gog::parts_of(not), None, "{not}");
        }
        let asset = game("windows");
        let on_linux = plan(&asset, asset.info.as_ref().unwrap(), &Platform::preset("linux-x64-arch").unwrap());
        assert_eq!((on_linux.action, on_linux.verb.as_str()), (Action::GogGame, "Install"));
        assert!(on_linux.steps[2].contains("Proton"), "{:?}", on_linux.steps);
        let asset = game("linux");
        let native = plan(&asset, asset.info.as_ref().unwrap(), &Platform::preset("linux-x64-arch").unwrap());
        assert!(native.steps[2].contains("unpacked"), "{:?}", native.steps);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_game_is_fetched_with_the_lent_key_and_set_up_and_not_without_one() {
        let _one_at_a_time = crate::carry::tests::LENDING.lock().unwrap_or_else(|e| e.into_inner());
        let dirs = temp_dirs("gog-game");
        let gog = Gog { installer: installer(true), asked: Mutex::default() };
        let asset = game("linux");
        let opened = |_: &Path| -> Result<()> { Ok(()) };
        // No key lent: nothing is asked of GOG at all.
        crumpet_fetch_accounts::gog_account::take_back();
        let refused =
            gog::carry_out(&gog, &dirs, &asset, &opened, &[], false, &mut |_, _| true).unwrap_err().to_string();
        assert!(refused.contains("Sign in to GOG"), "{refused}");
        assert!(gog.asked.lock().unwrap().is_empty());

        crumpet_fetch_accounts::gog_account::lend("LENT");
        // Extra content for a game that is not here: said before GOG is asked anything.
        for os in ["linux", "windows"] {
            let mut extra = game(os);
            extra.url = gog::name_of_add_on(9, os, 8);
            let refused = |dirs: &crate::install::Dirs| {
                gog::carry_out(&gog, dirs, &extra, &opened, &[], false, &mut |_, _| true).unwrap_err().told("")
            };
            // What runs a game for Windows needs Python, and that comes before everything else.
            let python = crumpet_fetch::told::Action::Install(crumpet_fetch::told::Helper::Python);
            assert_eq!(refused(&dirs).action == python, os == "windows", "{os}");
            let mut dirs = crate::install::Dirs { programs: vec![dirs.cache.join("bin")], ..dirs.clone() };
            std::fs::create_dir_all(&dirs.programs[0]).unwrap();
            std::fs::write(dirs.programs[0].join("python3"), "").unwrap();
            // The game itself is named, in the build that this is for.
            let first = crumpet_fetch::told::First {
                name: String::new(),
                any: vec![crumpet_fetch::model::AppId::new(crumpet_fetch::model::SourceKind::Gog, "8")],
                build: os.to_string(),
            };
            assert_eq!(refused(&dirs).action, crumpet_fetch::told::Action::InstallFirst(first), "{os}");
            // It is here in its other build: that one is not put in over it unasked.
            dirs.applications = dirs.cache.join(format!("other-{os}"));
            let other = match os {
                "linux" => {
                    let folder = crate::winrun::folder_for(&dirs, &gog::name_of(8, "windows"));
                    std::fs::create_dir_all(folder.join("prefix/drive_c")).unwrap();
                    crate::winrun::write_launcher(&folder, Path::new("/x/umu-run"), &folder.join("prefix/a.exe"))
                        .unwrap();
                    crate::winrun::is_set_up(&folder)
                }
                _ => {
                    let folder = dirs.applications.join("GOG").join("8");
                    std::fs::create_dir_all(&folder).unwrap();
                    std::fs::write(folder.join("start.sh"), "").is_ok()
                }
            };
            assert!(other && refused(&dirs) == crate::said::for_the_other_build(os == "windows").told(""), "{os}");
        }
        assert!(gog.asked.lock().unwrap().is_empty());
        let outcome = gog::carry_out(&gog, &dirs, &asset, &opened, &[], false, &mut |_, _| true);
        crumpet_fetch_accounts::gog_account::take_back();
        let outcome = outcome.unwrap();
        let start = dirs.applications.join("GOG").join("7").join("start.sh");
        assert_eq!(outcome.file.as_deref(), Some(start.as_path()));
        assert!(outcome.store_managed && start.is_file());
        // The installer is kept, where GOG's downloads are kept.
        assert!(dirs.downloads.join("GOG").join("7").join("a_game_1_0.sh").is_file());
        assert_eq!(
            *gog.asked.lock().unwrap(),
            [
                "https://api.gog.com/products/7?expand=downloads",
                "https://api.gog.com/products/7/downlink/installer/en3installer0 as Bearer LENT",
                "download https://cdn.example.net/a/a_game_1_0.sh",
            ]
        );
        // Only saved, as for a game made for another system: fetched and checked the
        // same way (here, already there), and nothing set up.
        crumpet_fetch_accounts::gog_account::lend("LENT");
        let saved = gog::carry_out(&gog, &dirs, &asset, &opened, &[], true, &mut |_, _| true);
        crumpet_fetch_accounts::gog_account::take_back();
        let saved = saved.unwrap();
        assert!(!saved.store_managed && saved.message.contains("Saved to"), "{}", saved.message);
        assert_eq!(saved.file.as_deref(), Some(dirs.downloads.join("GOG").join("7").join("a_game_1_0.sh").as_path()));
        // An installer that is opened, changed after GOG signed it, and with no sum of
        // GOG's to say it should be so: it is not opened.
        crumpet_fetch_accounts::gog_account::lend("LENT");
        let (times, broken) = (std::cell::Cell::new(0), crumpet_fetch::looked::Signature::Broken("GOG".into()));
        let count = |_: &Path| -> Result<()> {
            times.set(times.get() + 1);
            Ok(())
        };
        let run = || gog::carry_out(&gog, &dirs, &game("mac"), &count, &[], false, &mut |_, _| true);
        crate::install::signature::SAID.set(Some(broken));
        let refused = run();
        crate::install::signature::SAID.set(None);
        let left = dirs.downloads.join("GOG").join("7").join("setup_a_game.exe").exists();
        let fine = run();
        crumpet_fetch_accounts::gog_account::take_back();
        assert!(refused.unwrap_err().to_string().contains("was changed after its maker signed it"));
        assert!(!left);
        // (Nothing was there to check it by, so that is not said.)
        assert!(fine.unwrap().message.starts_with("Opened "));
        assert_eq!(times.get(), 1, "only the one that is as it was signed");
        // Its menu entry is made without the game being started: what starts it is a
        // script, and asked for an icon as an AppImage is, it would run. (This one
        // leaves a mark if it is ever run.) The game's own picture is used.
        std::fs::write(&start, format!("#!/bin/sh\ntouch '{}'\n", dirs.cache.join("was-run").display())).unwrap();
        let entry = crate::install::add_menu_entry(&dirs, "gog:7", "A Game", &start).unwrap();
        assert!(!dirs.cache.join("was-run").exists(), "the game was started to make its menu entry");
        let written = std::fs::read_to_string(&entry).unwrap();
        assert!(written.contains("Icon=") && written.contains("gog-7.png"), "{written}");
        // An update says where it kept what was changed in it.
        crumpet_fetch_accounts::gog_account::lend("LENT");
        let again = gog::carry_out(&gog, &dirs, &asset, &opened, &[], false, &mut |_, _| true);
        crumpet_fetch_accounts::gog_account::take_back();
        let said = again.unwrap().message;
        let wanted = format!("The game uses its own start.sh. The one that was there is {} (older).", start.display());
        assert!(said.ends_with(&wanted), "{said}");
        // Removing the game takes its folder, and leaves the installer that was kept.
        assert!(crate::install::remove_placed(&dirs, &start));
        assert!(!dirs.applications.join("GOG").join("7").exists());
        assert!(dirs.downloads.join("GOG").join("7").join("a_game_1_0.sh").is_file());
    }
}

/// A link of its own kind (a launcher's, a store's) is told from a file and the web:
/// only those are checked for something that opens them before the desktop is asked.
#[test]
fn a_link_of_its_own_kind_is_told_from_a_file_and_the_web() {
    use super::launch::custom_scheme;
    for (link, scheme) in [
        ("steam://install/2694490", "steam"),
        ("heroic://launch/legendary/x", "heroic"),
        ("lutris:rungame/x", "lutris"),
        ("com.epicgames.launcher://apps/x", "com.epicgames.launcher"),
        ("magnet:?xt=urn:btih:00", "magnet"),
    ] {
        assert_eq!(custom_scheme(link), Some(scheme), "{link}");
    }
    for plain in [
        "https://example.org",
        "http://example.org",
        "file:///tmp/a",
        "/home/a/Game.AppImage",
        "C:\\Games\\a.exe",
        "notes.txt",
    ] {
        assert_eq!(custom_scheme(plain), None, "{plain}");
    }
}

#[cfg(unix)]
mod flatpaks;

/// A stand-in for Flatpak that writes down what it was asked, and knows Flathub's
/// runtimes only once it was told of Flathub.
#[cfg(unix)]
fn a_flatpak(tag: &str) -> (Dirs, std::path::PathBuf) {
    let mut dirs = planning_and_installing::temp_dirs(tag);
    let root = dirs.cache.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    let log = root.join("asked");
    let script = format!(
        "#!/bin/sh\nhere='{}'\necho \"$*\" >> \"$here/asked\"\ncase \"$*\" in\n\
        *'--if-not-exists flathub'*) touch \"$here/flathub\";;\n\
        'remote-add --user --prio=0 --from refused'*) exit 1;;\n\
        'remote-add --user --prio=0 --from'*) cp \"$6\" \"$here/given\";;\n\
        'remote-delete --user in-use') echo \"error: Can't remove remote 'in-use' with installed refs\" >&2; exit 1;;\n\
        'install --user --no-auto-pin'*) [ -e \"$here/moved\" ] || touch \"$here/just-now\"; exit 0;;\n\
        install*) [ -e \"$here/flathub\" ] || {{ echo 'error: The application app/x requires the runtime org.y/x86_64/1 which was not found' >&2; exit 1; }};;\n\
        *'--appstream broken') exit 1;;\n\
        'list --user --app --columns=origin') cat \"$here/origins\" 2>/dev/null; exit 0;;\n\
        'list --user --runtime --columns=origin') cat \"$here/runtimes\" 2>/dev/null; exit 0;;\n\
        'remotes --user --columns=name') cut -f1 \"$here/remotes\"; exit 0;;\n\
        'remote-info --user teapot app/org.example.Kettle/'*) cat \"$here/renamed\" 2>/dev/null; exit 0;;\n\
        'remote-info --user teapot '*) exit 0;;\n\
        *'--show-runtime teapot app/org.example.Urn/x86_64/1') echo org.example.Iron/x86_64/1; exit 0;;\n\
        remote-info*) cat \"$here/runs-on\" 2>/dev/null; exit 0;;\n\
        info*) [ -e \"$here/just-now\" ] || [ -e \"$here/here\" ]; exit;;\n\
        'remote-ls --user flathub --all --columns=ref') cat \"$here/on-flathub\" 2>/dev/null; exit;;\n\
        'remotes --user --show-disabled'*) cat \"$here/off\" 2>/dev/null; cat \"$here/remotes\" 2>/dev/null; exit 0;;\n\
        remotes*) cat \"$here/remotes\" 2>/dev/null; exit 0;;\nesac\n",
        root.display()
    );
    dirs.flatpak = root.join("flatpak");
    dirs.flatpak_roots = vec![root.join("system"), root.join("user")];
    crate::test_program::a_program(&dirs.flatpak, &script);
    (dirs, log)
}

/// What an app from an added store runs on comes from Flathub, or from that store itself
/// where Flathub does not have it: never from another store the person added.
#[cfg(unix)]
#[test]
fn an_app_from_an_added_flatpak_store_gets_its_runtime_from_flathub() {
    let (dirs, log) = a_flatpak("store-runtime");
    let app = "app/org.example.Kettle/x86_64/beta";
    let install = format!("install --user --assumeyes --or-update teapot {app}");
    let runtime = "runtime/org.example.Clay/x86_64/1";
    let runtime_of = |place: &str| format!("install --user --no-auto-pin --assumeyes --or-update {place} {runtime}");
    let write = |name: &str, text: &str| std::fs::write(log.with_file_name(name), text).unwrap();
    // What was done, beside looking at what there is.
    let install_it = || {
        write("asked", "");
        let _ = std::fs::remove_file(log.with_file_name("just-now"));
        let done = super::flatpak::install_from_store(&dirs, "teapot", app, &mut |_, _| true);
        let asked = std::fs::read_to_string(&log).unwrap();
        let did = |line: &&str| line.starts_with("install ") || line.starts_with("remote-add ");
        (done.is_ok(), asked.lines().filter(did).map(str::to_string).collect::<Vec<_>>())
    };
    // No other store: Flatpak finds it by itself, and Flathub is added for it first.
    write("remotes", "teapot\n");
    let (done, asked) = install_it();
    assert!(done && asked.len() == 2 && asked[0].contains("--user --if-not-exists flathub"), "{asked:?}");
    assert_eq!(asked[1], install);
    let flathub = "flathub\thttps://dl.flathub.org/repo/\n";
    write("remotes", &format!("{flathub}teapot\n"));
    assert_eq!(install_it(), (true, vec![install.clone()]), "it is there");

    // With another store beside it.
    write("remotes", &format!("{flathub}teapot\nanother\n"));
    assert_eq!(install_it(), (false, Vec::new()), "it isn't known what it runs on");
    write("runs-on", "org.example.Clay/x86_64/1\n");
    assert_eq!(install_it(), (false, Vec::new()), "nor what Flathub has");
    write("on-flathub", "runtime/org.example.Clay/x86_64/2\n");
    assert_eq!(install_it(), (true, vec![runtime_of("teapot"), install.clone()]));
    write("on-flathub", &format!("{runtime}\n"));
    assert_eq!(install_it(), (true, vec![runtime_of("flathub"), install.clone()]));
    write("on-flathub", "org.example.Clay/x86_64/1\n");
    assert_eq!(install_it(), (true, vec![runtime_of("flathub"), install.clone()]));
    write("moved", "");
    assert_eq!(install_it(), (false, vec![runtime_of("flathub")]), "Flathub has it under another name only");
    std::fs::remove_file(log.with_file_name("moved")).unwrap();
    write("here", "");
    assert_eq!(install_it(), (true, vec![install.clone()]), "it is here already");

    // The store says it goes by another name, and what that runs on is not here.
    write("renamed", "Ref: app/org.example.Kettle/x86_64/beta\nEnd-of-life-rebase: app/org.example.Urn/x86_64/1\n");
    std::fs::remove_file(log.with_file_name("here")).unwrap();
    let iron = runtime_of("teapot").replace("Clay", "Iron");
    assert_eq!(install_it(), (true, vec![iron, install.clone()]));
    write("renamed", "End-of-life-rebase: app/org.example.Kettle/x86_64/beta\n");
    assert_eq!(install_it(), (false, Vec::new()), "round and round");
    write("renamed", "");

    // It could not be added, or the person turned it off: then it isn't asked, and nor is
    // the other store.
    std::fs::remove_file(log.with_file_name("on-flathub")).unwrap();
    write("remotes", "teapot\nanother\n");
    assert!(!install_it().0);
    write("off", flathub);
    assert_eq!(install_it(), (true, vec![runtime_of("teapot"), install.clone()]));
    std::fs::remove_file(log.with_file_name("off")).unwrap();
    write("remotes", &format!("{flathub}teapot\nanother\n"));
    write("on-flathub", "runtime/org.example.Clay/x86_64/1\n");
    for odd in ["", "--system", "org.example.Clay/x86_64", "org.example.Clay/x86_64/1 --system", "a/-b/c"] {
        write("runs-on", odd);
        assert_eq!(install_it(), (false, Vec::new()), "{odd}");
    }

    // Not while a source of the person's own that is called Flathub is another.
    write("remotes", "flathub\thttps://elsewhere.example/repo\n");
    assert_eq!(install_it(), (false, Vec::new()));
    let _ = std::fs::remove_dir_all(log.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn a_flatpak_store_is_added_for_this_person_alone_and_taken_out_again() {
    use crumpet_fetch::source::flatpaks;
    let (dirs, log) = a_flatpak("store-added");
    let asked = || std::fs::read_to_string(&log).unwrap_or_default();
    let described = |name: &str| flatpaks::Described {
        name: name.into(),
        about: String::new(),
        homepage: String::new(),
        address: "https://apps.example.org/repo".into(),
        key: "AAAA".into(),
        fingerprint: "00".into(),
    };
    let added = add_store(&dirs, &described("Teapot apps")).unwrap();
    assert_eq!(added.remote, "teapot-apps");
    assert!(asked().lines().all(|line| line.contains("--user")), "{}", asked());
    assert!(asked().contains("update --user --appstream teapot-apps"));
    let given = std::fs::read_to_string(log.with_file_name("given")).unwrap();
    assert_eq!(given, described("Teapot apps").written());
    assert!(!dirs.cache.join("teapot-apps.flatpakrepo").exists(), "nothing is left lying about");

    // One whose apps cannot be listed is taken out again.
    assert!(add_store(&dirs, &described("Broken")).is_err());
    assert!(asked().ends_with("remote-delete --user broken\n"));

    let called = |remote: &str| flatpaks::Added { remote: remote.into(), ..added.clone() };
    assert_eq!(remove_store(&dirs, &added), Removed::Gone);
    std::fs::write(log.with_file_name("remotes"), "flathub\nin-use\n").unwrap();
    std::fs::write(log.with_file_name("origins"), "flathub\nin-use\n").unwrap();
    assert_eq!(remove_store(&dirs, &called("in-use")), Removed::InUse, "an app from it is still installed");
    std::fs::write(log.with_file_name("origins"), "flathub\n").unwrap();
    assert_eq!(remove_store(&dirs, &called("in-use")), Removed::Failed, "not for an app's sake");
    std::fs::write(log.with_file_name("runtimes"), "in-use\n").unwrap();
    assert_eq!(remove_store(&dirs, &called("in-use")), Removed::Leftovers);
    std::fs::write(log.with_file_name("remotes"), "flathub\n").unwrap();
    assert_eq!(remove_store(&dirs, &called("in-use")), Removed::Gone, "somebody took it out before");
    let none = Dirs { flatpak: "/no/such/flatpak".into(), ..dirs.clone() };
    assert_eq!(remove_store(&none, &added), Removed::Failed, "nobody was asked");
    assert_eq!(remove_store(&dirs, &called("--force")), Removed::Failed);
    assert!(!asked().contains("--force"));

    // One that had to stay for its apps, and is added again, is still not the person's.
    let repo = dirs.flatpak_roots[1].join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let kept = add_store(&dirs, &described("In use")).unwrap();
    std::fs::write(log.with_file_name("remotes"), "in-use\n").unwrap();
    std::fs::write(log.with_file_name("origins"), "in-use\n").unwrap();
    assert_eq!(remove_store(&dirs, &kept), Removed::InUse);
    std::fs::write(repo.join("config"), "[remote \"in-use\"]\nurl=https://apps.example.org/repo\n").unwrap();
    let again = add_store(&dirs, &described("Teapot apps")).unwrap();
    assert_eq!((again.remote.as_str(), again.was_here), ("in-use", false));
    std::fs::write(log.with_file_name("remotes"), "").unwrap();
    assert_eq!(remove_store(&dirs, &again), Removed::Gone);
    // Gone is gone: one of that name that is there later is the person's own. So is one
    // that Flatpak did not take from here.
    assert!(add_store(&dirs, &described("Teapot apps")).unwrap().was_here);
    std::fs::remove_file(repo.join("config")).unwrap();
    assert!(add_store(&dirs, &described("Refused")).is_err());
    std::fs::write(repo.join("config"), "[remote \"refused\"]\nurl=https://apps.example.org/repo\n").unwrap();
    assert!(add_store(&dirs, &described("Teapot apps")).unwrap().was_here);

    // One this person's Flatpak has already is not added a second time.
    std::fs::write(repo.join("config"), "[remote \"mine\"]\nurl=https://apps.example.org/repo/\n").unwrap();
    let changes = || asked().lines().filter(|line| line.starts_with("remote-")).count();
    let before = changes();
    let theirs = add_store(&dirs, &described("Teapot apps")).unwrap();
    assert_eq!((theirs.remote.as_str(), theirs.was_here), ("mine", true));
    // It is theirs: neither taking it out here nor a failure takes it from Flatpak.
    assert_eq!(remove_store(&dirs, &theirs), Removed::WasThere);
    std::fs::write(repo.join("config"), "[remote \"broken\"]\nurl=https://apps.example.org/repo/\n").unwrap();
    assert!(add_store(&dirs, &described("Teapot apps")).is_err());
    assert_eq!(changes(), before, "{}", asked());
    // One that Flatpak was told not to check is not taken for the store.
    let unchecked = "[remote \"mine\"]\nurl=https://apps.example.org/repo\ngpg-verify=true\ngpg-verify=false\n";
    std::fs::write(repo.join("config"), unchecked).unwrap();
    let refused = add_store(&dirs, &described("Teapot apps")).unwrap_err().told("");
    assert!(refused.detail.contains("told not to check"), "{refused:?}");
    let _ = std::fs::remove_dir_all(log.parent().unwrap());
}

/// What the password is asked for once: the lists before a package, and Flathub after
/// Flatpak, where a failure of the package itself is still the answer.
#[test]
#[cfg(unix)]
fn one_password_fetches_the_lists_and_adds_flathub() {
    assert_eq!(around_install(None, false), None);
    let run = |lists: Option<&str>, flathub: bool, package: &str| {
        let text = around_install(lists, flathub).unwrap().replace("flatpak remote-add", "echo added");
        let text = format!("umask 077; {text}"); // (The person keeps what they make to themselves.)
        let out = std::process::Command::new("sh").args(["-c", &text, "sh", "sh", "-c", package]).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    assert_eq!(run(Some("echo lists; "), false, "echo package"), (Some(0), "lists\npackage\n".into()));
    let (code, said) = run(Some("false; "), true, "echo package");
    assert!(code == Some(0) && said.starts_with("package\nadded") && said.contains(FLATHUB_REPO), "{said}");
    assert_eq!(run(None, true, "exit 100"), (Some(100), String::new()));
    // What is made for everyone can be read by everyone.
    assert!(run(None, true, "umask").1.starts_with("0022\n"));
    // Flathub could not be added: Flatpak is in all the same, and that is what was asked.
    let text = around_install(None, true).unwrap().replace("flatpak remote-add", "false");
    assert!(std::process::Command::new("sh").args(["-c", &text, "sh", "true"]).status().unwrap().success());
}

/// What the password prompt is asked to run, as an install of `package` does it.
#[cfg(unix)]
fn asked_as_administrator(tag: &str, host: &crate::os::FakeHost, command: &str, url: &str) -> String {
    let mut dirs = planning_and_installing::temp_dirs(tag);
    let root = dirs.cache.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    dirs.elevate = root.join("pkexec");
    crate::test_program::a_program(&dirs.elevate, "#!/bin/sh\necho \"$*\" > \"$(dirname \"$0\")/asked\"\n");
    let plan = InstallPlan {
        action: Action::RunCommand,
        verb: "Install".to_string(),
        steps: Vec::new(),
        command: Some(command.to_string()),
    };
    let asset = Asset { name: "it".to_string(), url: url.to_string(), ..Asset::default() };
    let open = |_: &Path| -> Result<()> { Ok(()) };
    execute_on(host, &plan, &asset, &crumpet_fetch::demo::DemoHttp, &dirs, &open, &[], &mut |_, _| true).unwrap();
    let asked = std::fs::read_to_string(root.join("asked")).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    asked
}

/// A package on a new system: its lists before it, its turn waited for, and Flathub with
/// Flatpak, all in the one thing the password is asked for.
#[test]
#[cfg(unix)]
fn a_package_is_installed_with_all_that_belongs_to_it() {
    let host = crate::os::FakeHost::default();
    let apt = "sudo apt-get install -y flatpak";
    let asked = asked_as_administrator("with-lists", &host, apt, FLATHUB_REPO);
    assert!(asked.contains("apt-get update"), "{asked}");
    assert!(asked.contains("flatpak remote-add --if-not-exists flathub"), "{asked}");
    assert!(asked.trim_end().ends_with("sh apt-get install -o DPkg::Lock::Timeout=120 -y flatpak"), "{asked}");
    let asked = asked_as_administrator("with-lists-only", &host, apt, "https://packages.example.org/");
    assert!(asked.contains("apt-get update") && !asked.contains("flathub"), "{asked}");
    let asked = asked_as_administrator("with-apk", &host, "sudo apk add flatpak", FLATHUB_REPO);
    assert!(asked.contains("apk update") && asked.trim_end().ends_with("sh apk add flatpak"), "{asked}");
    // Lists that are new enough are left as they are.
    let lists = "/var/lib/apt/lists";
    let mut fresh = host.file(&format!("{lists}/x_Packages"), "Package: x");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    fresh.modified.insert(lists.to_string(), now);
    let asked = asked_as_administrator("no-lists", &fresh, apt, "https://packages.example.org/");
    assert_eq!(asked.trim_end(), "apt-get install -o DPkg::Lock::Timeout=120 -y flatpak");
}

/// Steam's Flatpak brings what controllers need the first time, not with an update, which
/// nobody may be there for; and Cancel while the password is asked for holds.
#[test]
#[cfg(unix)]
fn steam_from_flathub_brings_what_controllers_need_the_first_time() {
    let install = |host: &crate::os::FakeHost, here: bool, goes_on: bool| {
        let (dirs, log) = a_flatpak("steam-devices");
        std::fs::write(log.with_file_name("flathub"), "").unwrap();
        if here {
            std::fs::create_dir_all(dirs.flatpak_roots[0].join("app/com.valvesoftware.Steam")).unwrap();
        }
        let plan =
            InstallPlan { action: Action::Flatpak, verb: "Install".to_string(), steps: Vec::new(), command: None };
        let asset = Asset { name: "com.valvesoftware.Steam".to_string(), ..Asset::default() };
        let open = |_: &Path| -> Result<()> { Ok(()) };
        if !goes_on {
            // (With no Flatpak there, starting it all the same would say another thing.)
            std::fs::remove_file(&dirs.flatpak).unwrap();
        }
        let done =
            execute_on(host, &plan, &asset, &crumpet_fetch::demo::DemoHttp, &dirs, &open, &[], &mut |_, _| goes_on);
        let installed = std::fs::read_to_string(&log).unwrap_or_default().contains("install ");
        let _ = std::fs::remove_dir_all(dirs.cache.parent().unwrap());
        (
            done.map(|_| ()).map_err(|e| matches!(e, Error::Cancelled)),
            installed,
            host.streamed.lock().unwrap().join("\n"),
        )
    };
    let new = || {
        let check = "sh -c test -e /dev/uinput && ! { test -r /dev/uinput && test -w /dev/uinput; }";
        crate::os::FakeHost::default().program("apt-get").command(check, 0, "").command(
            "apt-cache show steam-devices",
            0,
            "Package: steam-devices",
        )
    };
    let (done, installed, asked) = install(&new(), false, true);
    assert!(
        done.is_ok() && installed && asked.contains("apt-get update") && asked.contains("steam-devices"),
        "{asked}"
    );
    assert_eq!(install(&new(), true, true), (Ok(()), true, String::new()), "an update");
    let (done, installed, asked) = install(&new(), false, false);
    assert!(done == Err(true) && !installed && asked.contains("steam-devices"), "{done:?} {asked}");
}

/// Fetching the lists before a package may fail in part (one maker's server is down) and says
/// so: that is not what an install that then fails has failed of, unless the lists are what
/// it lacked.
#[test]
#[cfg(unix)]
fn a_list_that_could_not_be_fetched_is_not_blamed_for_everything() {
    let lists = "echo 'W: Failed to fetch https://a.example: Temporary failure resolving' 2>&1; ";
    let run = |says: &str| {
        let text = around_install(Some(lists), false).unwrap();
        let package = format!("echo '{says}' >&2; exit 100");
        let args = ["-c", text.as_str(), "sh", "sh", "-c", package.as_str()];
        run_program(Path::new("sh"), &args, "Flatpak", &mut |_, _| true).unwrap_err().told("Flatpak").detail
    };
    let cut_off = run("E: dpkg was interrupted, you must manually run dpkg --configure -a");
    assert_eq!(cut_off, crate::said::cut_off().told("Flatpak").detail);
    let offline = crate::said::offline("Flatpak", "E: Unable to locate package flatpak").told("Flatpak").detail;
    assert_eq!(run("E: Unable to locate package flatpak"), offline);
    assert_ne!(run("E: Unmet dependencies"), offline);
}

/// Another install at work is waited for, and one that changes the system is known as that
/// with all that stands around it: Cancel must not stop it half way.
#[test]
fn a_package_waits_for_the_one_before_it_and_is_never_stopped_half_way() {
    let command = waiting_its_turn(vec!["apt-get", "install", "-y", "flatpak"]);
    assert_eq!(command.join(" "), "apt-get install -o DPkg::Lock::Timeout=120 -y flatpak");
    assert_eq!(waiting_its_turn(vec!["pacman", "-S", "flatpak"]), ["pacman", "-S", "flatpak"]);
    for lists in [None, Some("umask 022; apt-get update; ")] {
        let text = around_install(lists, true).unwrap();
        let args = [&["sh", "-c", text.as_str(), "sh"][..], &command[..]].concat();
        assert!(changes_the_system(Path::new("/usr/bin/pkexec"), &args), "{args:?}");
    }
    assert!(changes_the_system(Path::new("/usr/bin/pkexec"), &["apk", "add", "flatpak"]));
}

/// What Scoop and a Mac app's own updates could not do is said, and not taken for done.
#[test]
#[cfg(target_os = "linux")]
fn what_another_systems_tool_would_do_is_an_error_here() {
    use crumpet_fetch::plan::{Action, InstallPlan};
    let dirs = planning_and_installing::temp_dirs("own-tools");
    let asset = Asset {
        name: "extras/harbor".into(),
        size: 0,
        url: "https://example.org/harbor".into(),
        digest: None,
        info: None,
        adds_source: None,
        classic: false,
    };
    let go = |id: &str, action: Action, command: Option<&str>| {
        let plan =
            InstallPlan { action, verb: "Install".into(), steps: Vec::new(), command: command.map(str::to_string) };
        let app = Some(ForApp { id, here: None });
        let http = crumpet_fetch::demo::DemoHttp;
        let open = |_: &Path| -> Result<()> { panic!("nothing is opened") };
        execute_for(app, &crate::os::RealHost, &plan, &asset, &http, &dirs, &open, &[], &mut |_, _| true)
    };
    let scoop = go("scoop:extras/harbor", Action::RunCommand, Some("scoop install extras/harbor"));
    assert!(scoop.unwrap_err().to_string().contains("Scoop is only for Windows"));
    for action in [Action::UpdateMacApp, Action::UpgradeMacApp] {
        assert!(go("sparkle:com.example.Harbor", action.clone(), None).is_err());
        let not_said = go("github:ann/harbor", action, None).unwrap_err().to_string();
        assert!(not_said.contains("not said which app"), "{not_said}");
    }
    let id = crumpet_fetch::model::AppId::parse("scoop:extras/harbor").unwrap();
    let removal = removal(&id, &crumpet_fetch::Platform::preset("windows-x64").unwrap()).unwrap();
    assert!(remove_with(&removal, &dirs).unwrap_err().to_string().contains("Scoop is only for Windows"));
}
