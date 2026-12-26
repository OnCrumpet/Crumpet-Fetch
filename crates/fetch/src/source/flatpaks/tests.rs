use super::*;

/// A key made for this test and thrown away; `gpg --list-keys` gave the fingerprint.
const KEY: &str = "mDMEay0BmBYJKwYBBAHaRw8BAQdAH5kH2dnZgAjF2tNPkyTQkUOv9K2daVaIE0x/XoelZPe0IFRlYXBvdCBhcHBzIChtYWRlIHVwIGZvciBhIHRlc3QpiJMEExYKADsWIQRv4XDVA8R4zOsAOdTH9tAh74994AUCay0BmAIbAwULCQgHAgIiAgYVCgkICwIEFgIDAQIeBwIXgAAKCRDH9tAh74994K4vAQC1qizVgqH6M9gN5IWjE6/tBgYOxE2vT2r7kxabkAoF8AD+MWuenQYUYlmIdAZ8d2f2BpUfw3PjWYzB5cH2K2tmOQI=";
const FINGERPRINT: &str = "6FE170D503C478CCEB0039D4C7F6D021EF8F7DE0";

fn described(fields: &str) -> String {
    format!("[Flatpak Repo]\nVersion=1\n{fields}")
}

#[test]
fn a_stores_file_is_read_and_only_that_is_passed_on() {
    let text = described(&format!(
        "Title=Teapot apps\nUrl=https://apps.example.org/repo/\nHomepage=https://example.org\nComment=Kettles\nFilter=/etc/passwd\nGPGKey={KEY}\n\n[Other]\nUrl=https://elsewhere.example/\n"
    ));
    assert!(is_description(&text) && is_description(&format!("\u{feff}# made by hand\n\n{text}")));
    assert!(!is_description("[Flatpak Ref]\nName=org.example.Kettle") && !is_description("{}"));
    let store = read(&text).unwrap();
    assert_eq!((store.name.as_str(), store.about.as_str()), ("Teapot apps", "Kettles"));
    assert_eq!((store.address.as_str(), store.fingerprint.as_str()), ("https://apps.example.org/repo", FINGERPRINT));
    let passed_on = store.written();
    assert!(!passed_on.contains("Filter") && !passed_on.contains("elsewhere"), "{passed_on}");
    assert_eq!(read(&passed_on).unwrap(), store, "what Flatpak is given says the same");
}

#[test]
fn a_store_that_cannot_be_checked_is_refused_with_the_reason() {
    let said = |fields: &str| read(&described(fields)).unwrap_err().told("").summary;
    let url = "Url=https://apps.example.org/repo\n";
    assert!(said(url).contains("doesn't sign its apps"));
    assert!(said(&format!("{url}GPGKey=AAAA\n")).contains("key can't be read"));
    assert!(said(&format!("Url=http://apps.example.org/repo\nGPGKey={KEY}\n")).contains("can't be added"));
    assert!(said(&format!("Url=file:///srv\nGPGKey={KEY}\n")).contains("can't be added"));
    assert!(said(&format!("Url=https://dl.flathub.org/repo/\nGPGKey={KEY}\n")).contains("already has Flathub"));
    // A key cut short, wherever it is cut, is no key and no crash.
    let whole = crate::b64::decode(KEY).unwrap();
    for end in 0..53 {
        assert_eq!(fingerprint(&whole[..end]), None, "{end}");
    }
}

const CATALOG: &str = r#"<components version="0.8" origin="flatpak">
<component type="desktop-application"><id>org.example.Kettle</id><name>Kettle</name><name xml:lang="de">Kessel</name>
<summary>Boils water</summary><description><p>Long words.</p></description><categories><category>Utility</category></categories>
<screenshots><screenshot><image type="source">https://example.org/one.png</image></screenshot></screenshots>
<releases><release version="2.0" date="2026-11-01"/><release version="1.0" date="2026-01-01"/></releases>
<bundle type="flatpak">app/org.example.Kettle/x86_64/beta</bundle></component>
<component type="desktop-application"><id>org.example.Cup</id><name>Cup</name><summary>Holds what Kettle boils</summary>
<releases><release version="7" date="2026-12-01"/></releases>
<bundle type="flatpak">app/org.example.Other/x86_64/beta</bundle></component>
<component type="desktop-application"><id>../../escape</id><name>Kettle trap</name></component>
</components>"#;

fn teapot() -> Added {
    Added {
        remote: "teapot".into(),
        name: "Teapot apps".into(),
        address: "https://apps.example.org/repo".into(),
        fingerprint: FINGERPRINT.into(),
        off: false,
        was_here: false,
    }
}

/// An installation of Flatpak that has the store, its catalog, and one of its apps.
fn installation(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("crumpet-flatpaks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    // (A folder where Flatpak has a link to one, which not every system can make.)
    let active = root.join("appstream/teapot/x86_64/active");
    std::fs::create_dir_all(active.join("icons/64x64")).unwrap();
    std::fs::write(active.join("appstream.xml"), CATALOG).unwrap();
    std::fs::write(active.join("icons/64x64/org.example.Kettle.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::create_dir_all(root.join("repo")).unwrap();
    std::fs::write(
        root.join("repo/config"),
        "[core]\nmode=bare-user-only\n\n[remote \"teapot\"]\nurl=https://apps.example.org/repo\nxa.title=Teapot apps\n\n[remote \"flathub\"]\nurl=https://dl.flathub.org/repo/\n",
    )
    .unwrap();
    for (id, from) in [("org.example.Cup", "teapot"), ("org.example.Spoon", "flathub")] {
        let app = root.join("app").join(id).join("current/active");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("deploy"), format!("{from}\0151e3b29d08c\0\0\0")).unwrap();
    }
    root
}

fn stores(root: &Path, program: &str) -> FlatpakStores {
    let odd = Added { remote: "--system".into(), ..teapot() };
    FlatpakStores::new(vec![odd, teapot()], program.into(), vec![root.to_path_buf()], Arch::X86_64, Arc::default())
}

#[test]
fn its_apps_are_found_in_the_catalog_flatpak_keeps() {
    let root = installation("found");
    let source = stores(&root, "/no/such/flatpak");
    let hits = source.search("kettle", 10).unwrap();
    let ids: Vec<String> = hits.iter().map(|app| app.id.to_string()).collect();
    assert_eq!(ids, ["flatpak:teapot/org.example.Kettle", "flatpak:teapot/org.example.Cup"], "by name first");
    assert_eq!((hits[0].origin.as_deref(), hits[0].version.as_deref()), (Some("Teapot apps"), Some("2.0")));
    assert!(hits[0].icon_url.as_deref().is_some_and(|url| url.starts_with("file://") && url.ends_with("Kettle.png")));
    assert!(hits[0].installed_version.is_none() && hits[1].installed_version.is_some());
    assert!(hits.iter().all(|app| AppId::parse(&app.id.to_string()).as_ref() == Some(&app.id)));

    // Its row on the home page has what changed last first, and it can be browsed.
    let rows = source.collections(5);
    assert_eq!((rows[0].0.as_str(), rows[0].1[0].name.as_str()), ("Teapot apps", "Cup"));

    // The language is changed without anything being fetched.
    *source.language.write().unwrap() = "de".into();
    assert_eq!(source.search("kessel", 10).unwrap()[0].name, "Kessel");

    // A store that is not the person's, or a name made up to lead elsewhere.
    for key in ["other/org.example.Kettle", "teapot/../../x", "org.example.Kettle", "--system/org.example.Kettle"] {
        assert!(source.summary(key).is_err(), "{key}");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_store_switched_off_is_left_out_but_its_apps_still_open() {
    let root = installation("off");
    let off = Added { off: true, ..teapot() };
    let source =
        FlatpakStores::new(vec![off], "/no/such/flatpak".into(), vec![root.clone()], Arch::X86_64, Arc::default());
    assert!(source.search("kettle", 10).unwrap().is_empty() && source.collections(5).is_empty());
    assert!(source.origins().is_empty());
    let on = stores(&root, "/no/such/flatpak");
    let shelf = crate::categories::ALL.iter().map(|one| one.key).find(|key| on.browse(key, None, 5).is_some());
    assert!(shelf.is_some_and(|key| source.browse(key, None, 5).is_none()));
    let key = "teapot/org.example.Kettle";
    assert_eq!(source.summary(key).unwrap().name, "Kettle");
    assert_eq!(source.versions(&[key.to_string()]).len(), 1, "what is installed keeps its updates");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn what_is_installed_says_which_store_it_came_from() {
    let root = installation("origin");
    let roots = [root.clone()];
    assert_eq!(origin(&roots, "org.example.Cup").as_deref(), Some("teapot"));
    assert_eq!(origin(&roots, "org.example.Kettle"), None);
    let id = |app: &str| id_of_installed(&roots, &[teapot()], app).map(|id| id.to_string());
    assert_eq!(id("org.example.Cup").as_deref(), Some("flatpak:teapot/org.example.Cup"));
    assert_eq!(id("org.example.Spoon"), None, "Flathub's");
    assert_eq!((title(&roots, "teapot").as_str(), title(&roots, "gone").as_str()), ("Teapot apps", "gone"));

    // Flathub's page of an app counts only a copy that isn't one of these stores'.
    let here = |added: &[Added], app: &str| crate::source::flathub::is_here(&roots, added, app);
    assert!(!here(&[teapot()], "org.example.Cup") && here(&[], "org.example.Cup"));
    assert!(here(&[teapot()], "org.example.Spoon"));
    std::fs::create_dir_all(root.join("runtime/org.example.Spoon.Tool.Lid")).unwrap();
    assert!(here(&[teapot()], "org.example.Spoon.Tool.Lid"), "an add-on");
    // One from each: Flathub's for everyone, and the store's for this person.
    let both = root.join("own/app/org.example.Spoon/current/active");
    std::fs::create_dir_all(&both).unwrap();
    std::fs::write(both.join("deploy"), "teapot\0abc\0").unwrap();
    let two = [root.clone(), root.join("own")];
    assert!(crate::source::flathub::is_here(&two, &[teapot()], "org.example.Spoon"));
    let lid = root.join("runtime/org.example.Spoon.Tool.Lid/x86_64/stable/active");
    std::fs::create_dir_all(&lid).unwrap();
    std::fs::write(lid.join("deploy"), "teapot\0abc\0").unwrap();
    assert!(!here(&[teapot()], "org.example.Spoon.Tool.Lid"), "the store's own add-on");

    // And both for this person, as two branches, where the store's is the one started.
    let stable = root.join("own/app/org.example.Spoon/x86_64/stable/active");
    std::fs::create_dir_all(&stable).unwrap();
    let only_own = &two[1..];
    std::fs::write(stable.join("deploy"), "teapot\0abc\0").unwrap();
    assert!(!crate::source::flathub::is_here(only_own, &[teapot()], "org.example.Spoon"));
    std::fs::write(stable.join("deploy"), "flathub\0abc\0").unwrap();
    assert!(crate::source::flathub::is_here(only_own, &[teapot()], "org.example.Spoon"));

    // One with a name that is taken gets another.
    let text = described(&format!("Title=Teapot\nUrl=https://b.example.org/r\nGPGKey={KEY}"));
    assert_eq!(read(&text).unwrap().accept(&roots).remote, "teapot-2");
    let text = described(&format!("Title=Flathub\nUrl=https://b.example.org/r\nGPGKey={KEY}"));
    assert_eq!(read(&text).unwrap().accept(&[]).remote, "flathub-2");
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn flatpak_is_asked_what_the_catalog_does_not_say() {
    let root = installation("asked");
    let program = root.join("flatpak");
    // It answers only as it is really asked, and in English.
    let script = "#!/bin/sh\n[ \"$LC_MESSAGES\" = C ] || exit 1\ncase \"$*\" in\n\
        'remote-info --user --show-metadata teapot app/org.example.Kettle/x86_64/beta')\n\
        printf '[Context]\\nshared=network;ipc;\\nfilesystems=home;\\n[Session Bus Policy]\\norg.freedesktop.Flatpak=talk\\n[Other]\\ndevices=all;\\n';;\n\
        'remote-info --user teapot app/org.example.Kettle/x86_64/beta')\n\
        printf '  Download: 4.2\\302\\240MB\\n Installed: 10.3\\302\\240MB\\n';;\n*) exit 1;;\nesac\n";
    let write = "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"";
    assert!(std::process::Command::new("sh")
        .arg("-c")
        .arg(write)
        .arg(&program)
        .arg(script)
        .status()
        .unwrap()
        .success());
    let source = stores(&root, program.to_str().unwrap());
    let key = "teapot/org.example.Kettle";
    assert_eq!(source.summary(key).unwrap().space, Some(10_300_000));
    let releases = source.releases(key).unwrap();
    assert_eq!((releases.len(), releases[0].assets.len(), releases[1].assets.len()), (2, 1, 0));
    let asset = &releases[0].assets[0];
    assert_eq!(asset.size, 4_200_000);
    assert_eq!(asset_from(asset), Some(("teapot", "app/org.example.Kettle/x86_64/beta")));
    let said = &source.safety(key)[0];
    assert!(said.permissions.iter().any(|p| p.text == "It can read and change all your files."), "{said:?}");
    assert!(said.permissions.iter().any(|p| p.text.starts_with("It can run programs outside its sandbox")), "{said:?}");
    assert_eq!(source.about(key).unwrap().as_deref(), Some("Long words."));
    assert_eq!(source.pictures(key), ["https://example.org/one.png"]);

    // The catalog names another app's bundle here: the app's own id is used instead,
    // and what Flatpak would not say is left out.
    let other = source.releases("teapot/org.example.Cup").unwrap();
    assert_eq!(asset_from(&other[0].assets[0]), Some(("teapot", "org.example.Cup")));
    assert!(source.safety("teapot/org.example.Cup").is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_app_of_such_a_store_can_be_installed_where_flathub_is_off() {
    let mut fedora = Platform::preset("linux-x64-fedora").unwrap();
    fedora.linux.as_mut().unwrap().flathub_off = true;
    let root = installation("fedora");
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(stores(&root, "/no/such/flatpak"))];
    let catalog = crate::Catalog::with_sources(fedora, Arc::new(crate::demo::DemoHttp), sources, crate::demo::index());
    let page = catalog.details(&AppId::new(SourceKind::FlatpakStore, "teapot/org.example.Kettle")).unwrap();
    let option = &page.release.unwrap().options[0];
    assert_eq!(
        option.plan.command.as_deref(),
        Some("flatpak install --user teapot app/org.example.Kettle/x86_64/beta")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_file_with_more_than_one_key_is_refused_and_a_field_written_twice_is_read_as_flatpak_does() {
    let key = crate::b64::decode(KEY).unwrap();
    let with = |key: &[u8]| {
        read(&described(&format!("Url=https://apps.example.org/repo\nGPGKey={}\n", crate::b64::encode(key))))
    };
    assert_eq!(with(&key).unwrap().fingerprint, FINGERPRINT);
    assert_eq!(with(&[&key[..], b"\xb4\x01a"].concat()).unwrap().fingerprint, FINGERPRINT, "a name belongs to it");
    // A second key would be trusted as the first is, and only the first is shown. It may
    // also be a secret one (5), packed (8), or in a packet nobody knows.
    for more in [&key[..], b"\x99", b"more", b"\x94\x01a", b"\xa0\x01a", b"\xfc\x01a"] {
        let refused = with(&[&key[..], more].concat()).unwrap_err().told("");
        assert!(refused.summary.contains("key can't be read"), "{refused:?}");
    }
    let twice = described(&format!(
        "Title=One\nTitle=Two\nUrl=https://a.example/repo\nUrl=https://b.example/repo\nGPGKey=AAAA\nGPGKey={KEY}\n"
    ));
    let store = read(&twice).unwrap();
    assert_eq!((store.name.as_str(), store.address.as_str()), ("Two", "https://b.example/repo"));
}

/// A stand-in for Flatpak, which does what this script says.
#[cfg(unix)]
fn program(root: &Path, script: &str) -> PathBuf {
    let program = root.join("flatpak");
    let write = "printf '#!/bin/sh\n%s\n' \"$1\" > \"$0\" && chmod 755 \"$0\"";
    let mut shell = std::process::Command::new("sh");
    assert!(shell.arg("-c").arg(write).arg(&program).arg(script).status().unwrap().success());
    program
}

#[cfg(unix)]
#[test]
fn a_permission_written_twice_or_as_a_whole_bus_is_not_missed() {
    let root = installation("permissions");
    let text = |context: &str| {
        let script = format!("case \"$*\" in *show-metadata*) printf '[Context]\\n{context}\\n';; esac");
        let source = stores(&root, program(&root, &script).to_str().unwrap());
        let said = source.safety("teapot/org.example.Kettle").remove(0).permissions;
        said.into_iter().map(|permission| permission.text).collect::<Vec<_>>().join(" ")
    };
    assert!(text("filesystems=\\nfilesystems=host;").contains("change all your files"));
    let outside = "It can run programs outside its sandbox";
    assert!(!text("sockets=wayland;").contains(outside));
    assert!(text("sockets=wayland;session-bus;").contains(outside));
    assert!(text("sockets=system-bus;").contains(outside));
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn an_old_catalog_is_fetched_before_an_app_is_called_up_to_date() {
    use crate::catalog::UpdateStatus;
    let root = installation("old");
    let counted = root.join("asked").display().to_string();
    let check = |script: &str| {
        let _ = std::fs::remove_file(root.join("asked"));
        let program = program(&root, &format!("case \"$*\" in update*) echo x >> '{counted}'; {script};; esac"));
        let source: Arc<dyn Source> = Arc::new(stores(&root, program.to_str().unwrap()));
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let catalog =
            crate::Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![source], Default::default());
        let kettle = AppId::new(SourceKind::FlatpakStore, "teapot/org.example.Kettle");
        let version = catalog.details(&kettle).unwrap().release.unwrap().version;
        let said = [0, 1].map(|_| catalog.check_update(&kettle, &version));
        assert_eq!(said[0], said[1]);
        let asked = std::fs::read_to_string(root.join("asked")).unwrap_or_default().lines().count();
        (said[0].clone(), asked)
    };
    // Asked once for both, whether it came or not.
    let (said, asked) = check("exit 1");
    assert!(matches!(said, UpdateStatus::Unknown(why) if why.contains("Teapot apps")) && asked == 1);
    assert_eq!(check("exit 0"), (UpdateStatus::UpToDate, 1));
    // What it brings is what is gone by, at once.
    let teapot = root.join("appstream/teapot/x86_64").display().to_string();
    let newer = format!(
        "[ -L '{teapot}/active' ] || {{ cp -r '{teapot}/active' '{teapot}/second'; mv '{teapot}/active' '{teapot}/first'; \
         sed -i.was 's/version=\"2.0\"/version=\"9.0\"/' '{teapot}/second/appstream.xml'; ln -s second '{teapot}/active'; }}"
    );
    assert!(matches!(check(&newer), (UpdateStatus::Available { version, .. }, 1) if version == "9.0"));
    // From today, it is not fetched at all.
    std::fs::write(root.join("appstream/teapot/x86_64/.timestamp"), "").unwrap();
    assert_eq!(check("exit 1"), (UpdateStatus::UpToDate, 0));
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn a_store_that_stalls_holds_up_only_its_own_apps_and_not_for_ever() {
    let root = installation("stalls");
    let program = program(&root, "case \"$*\" in *slow) exec sleep 30;; esac");
    let begun = Instant::now();
    assert!(!refresh_within(&program, "slow", Duration::from_millis(200)));
    assert!(begun.elapsed() < Duration::from_secs(20));
    assert!(refresh_within(&program, "teapot", Duration::from_secs(20)));

    let slow = Added { remote: "slow".into(), ..teapot() };
    let source =
        Arc::new(FlatpakStores::new(vec![slow, teapot()], program, vec![root.clone()], Arch::X86_64, Arc::default()));
    let behind = source.clone();
    // (Left to itself: its Flatpak ends by itself.)
    std::thread::spawn(move || behind.up_to_date("slow/org.example.Kettle"));
    while source.refreshed.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let begun = Instant::now();
    assert!(source.up_to_date("teapot/org.example.Kettle").is_ok());
    assert!(begun.elapsed() < Duration::from_secs(15));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_store_whose_catalog_is_not_here_yet_is_told() {
    let root = installation("in-full");
    let of = |added: Vec<Added>| {
        FlatpakStores::new(added, "flatpak".into(), vec![root.clone()], Arch::X86_64, Arc::default())
    };
    let answer = |added| of(added).search_in_full("kettle", 10).map(|(hits, in_full)| (hits.is_empty(), in_full));
    assert_eq!(answer(vec![teapot()]).unwrap(), (false, true));
    assert!(!of(vec![teapot()]).search_in_full("kettle", 0).unwrap().1, "one of that name is cut off");
    let new = Added { remote: "new".into(), ..teapot() };
    assert_eq!(answer(vec![teapot(), new]).unwrap(), (false, false));
    let _ = std::fs::remove_dir_all(root);
}
