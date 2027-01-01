use super::*;
use crumpet_fetch::model::{AppId, SourceKind};

fn summary() -> AppSummary {
    AppSummary::new(AppId::new(SourceKind::GitHub, "kestrel-sh/kestrel"), "kestrel")
}

fn placed(file: &str) -> Outcome {
    Outcome {
        message: format!("Installed to {file}"),
        file: Some(PathBuf::from(file)),
        store_managed: true,
        flatpak_app: None,
        package: None,
        source: None,
    }
}

fn done<'a>(summary: &'a AppSummary, outcome: &'a Outcome) -> Done<'a> {
    Done {
        summary,
        name: "Kestrel",
        version: "2.1.0",
        label: "AppImage · x86_64",
        file_name: "Kestrel-2.1.0-x86_64.AppImage",
        outcome,
        before: None,
        is_bilby: false,
        kept_at: None,
        seen: None,
        offered: None,
        now: 1_800_000_000,
    }
}

#[test]
fn who_keeps_what_an_install_puts_on_the_device() {
    assert_eq!(keeper(&Action::ShowCommand), Keeper::Nobody);
    assert_eq!(keeper(&Action::OpenStore), Keeper::Nobody);
    assert_eq!(keeper(&Action::Torrent), Keeper::Nobody);
    assert_eq!(keeper(&Action::RunCommand), Keeper::System);
    assert_eq!(keeper(&Action::BuildFromAur), Keeper::System);
    assert_eq!(keeper(&Action::PlaceAppImage), Keeper::Library);
}

/// The person may close Google Play without installing: nothing is in the library then.
#[test]
fn an_app_from_google_play_is_the_librarys_once_it_has_come() {
    let came = placed("/home/me/Applications/Android/org.example.mines/run.sh");
    let not_yet = Outcome { file: None, store_managed: false, ..came.clone() };
    for action in [Action::GooglePlay, Action::SetUpGooglePlay] {
        assert_eq!(keeper_after(&action, SourceKind::GooglePlay, &came), Keeper::Library);
        assert_eq!(keeper_after(&action, SourceKind::GooglePlay, &not_yet), Keeper::Nobody);
    }
    assert_eq!(keeper_after(&Action::RunCommand, SourceKind::Scoop, &came), Keeper::Library, "as before");
}

/// It is Jan's own entry that opens it, and there is nothing of the model in the menu.
#[test]
fn an_ai_model_gets_no_menu_entry_and_takes_the_place_of_the_one_before() {
    let at = |file: &str| format!("/home/a/Jan/data/llamacpp/models/heronmark/{file}/model.yml");
    let (summary, outcome) = (summary(), placed(&at("Heron-Q8_0")));
    let mut before = InstalledApp::new(&summary, "2026-06-14", "AI model", "Heron-Q4_K_M.gguf", 1);
    before.store_managed = true;
    before.path = Some(at("Heron-Q4_K_M"));
    let finished = finish(Done { before: Some(&before), ..done(&summary, &outcome) });
    assert_eq!(finished.message, None, "the install's own message says where it is");
    assert_eq!(finished.steps, [Step::RemoveOld(at("Heron-Q4_K_M").into())]);
    // Also where the person got the new one in Jan: the old one is still from here.
    let theirs = Outcome { store_managed: false, ..outcome };
    let finished = finish(Done { before: Some(&before), ..done(&summary, &theirs) });
    assert_eq!(finished.steps, [Step::RemoveOld(at("Heron-Q4_K_M").into())]);
    assert!(!finished.entry.store_managed);
    // Any other app that the store does not keep takes the place of nothing.
    let elsewhere = Outcome { store_managed: false, ..placed("/usr/bin/kestrel") };
    before.path = Some("/apps/Kestrel-2.0.0.AppImage".into());
    assert_eq!(finish(Done { before: Some(&before), ..done(&summary, &elsewhere) }).steps, []);
}

#[test]
fn a_placed_app_goes_in_the_menu_and_its_old_file_goes() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel-2.1.0.AppImage"));
    let mut before = InstalledApp::new(&summary, "2.0.0", "AppImage", "Kestrel-2.0.0.AppImage", 1);
    before.store_managed = true;
    before.path = Some("/apps/Kestrel-2.0.0.AppImage".into());
    let finished = finish(Done { before: Some(&before), ..done(&summary, &outcome) });
    assert_eq!(finished.entry.name, "Kestrel", "the name the person saw");
    assert_eq!(finished.entry.path.as_deref(), Some("/apps/Kestrel-2.1.0.AppImage"));
    assert_eq!(
        finished.steps,
        [
            Step::MenuEntry {
                id: finished.entry.id.clone(),
                name: "Kestrel".into(),
                file: "/apps/Kestrel-2.1.0.AppImage".into()
            },
            Step::RemoveOld("/apps/Kestrel-2.0.0.AppImage".into()),
        ]
    );
    assert_eq!(finished.message.as_deref(), Some("Installed to /apps/Kestrel-2.1.0.AppImage. It is in your app menu."));
    assert_eq!(finished.update, UpdateStatus::UpToDate);
    // The same file again (a reinstall): nothing to take away.
    let mut same = before.clone();
    same.path = Some("/apps/Kestrel-2.1.0.AppImage".into());
    assert!(!finish(Done { before: Some(&same), ..done(&summary, &outcome) })
        .steps
        .iter()
        .any(|step| matches!(step, Step::RemoveOld(_))));
}

/// Now made for Linux too: the program's own Windows, with what was saved in it, is
/// not taken for an old file. It goes when the person removes the app.
#[test]
fn a_windows_programs_own_windows_is_not_an_old_file_to_take_away() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel-2.1.0.AppImage"));
    let mut before = InstalledApp::new(&summary, "2.0.0", "Windows installer", "Kestrel-Setup.exe", 1);
    before.store_managed = true;
    before.path = Some("/apps/Windows/kestrel/run".into());
    let finished = finish(Done { before: Some(&before), ..done(&summary, &outcome) });
    assert!(matches!(finished.steps.as_slice(), [Step::MenuEntry { .. }]), "{:?}", finished.steps);
}

#[test]
fn bilby_itself_points_its_own_entry_at_the_new_copy() {
    let (summary, outcome) = (summary(), placed("/apps/Bilby-0.3.0.AppImage"));
    let finished = finish(Done { is_bilby: true, version: "0.3.0", ..done(&summary, &outcome) });
    assert_eq!(finished.steps, [Step::BecomeStore("/apps/Bilby-0.3.0.AppImage".into())], "no second menu entry");
    assert!(finished.message.unwrap().starts_with("Crumpet Market 0.3.0 is on this device."));
}

#[test]
fn an_app_found_on_the_computer_stays_where_the_person_keeps_it() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel.AppImage"));
    let kept = PathBuf::from("/home/someone/Apps/Kestrel.AppImage");
    let finished = finish(Done { kept_at: Some(kept.clone()), ..done(&summary, &outcome) });
    assert_eq!(finished.entry.path.as_deref(), Some("/home/someone/Apps/Kestrel.AppImage"));
    assert_eq!(finished.entry.found_at, "/home/someone/Apps/Kestrel.AppImage");
    assert!(!finished.entry.store_managed, "the person's file, not the store's to delete");
    assert!(finished.steps.is_empty(), "no menu entry of the store's for it");
}

#[test]
fn an_older_version_chosen_on_purpose_leaves_its_update_to_come() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel-2.1.0.AppImage"));
    let finished = finish(Done { offered: Some(("2.2.0", "AppImage".into())), ..done(&summary, &outcome) });
    assert_eq!(finished.update, UpdateStatus::Available { version: "2.2.0".into(), label: "AppImage".into() });
    let current = finish(Done { offered: Some(("2.1.0", "AppImage".into())), ..done(&summary, &outcome) });
    assert_eq!(current.update, UpdateStatus::UpToDate);
}

#[test]
fn who_published_it_is_kept_when_nothing_new_was_found_out() {
    let (summary, outcome) = (summary(), placed("/apps/Kestrel.AppImage"));
    let mut before = InstalledApp::new(&summary, "2.0.0", "AppImage", "x", 1);
    before.seen = Some(crumpet_fetch::guard::Seen::default());
    let finished = finish(Done { before: Some(&before), seen: None, ..done(&summary, &outcome) });
    assert_eq!(finished.entry.seen, before.seen);
}

#[test]
fn a_package_file_is_kept_as_the_system_package_it_became() {
    let summary = summary();
    let outcome = Outcome { message: "Installed.".into(), package: Some("apt:kestrel".into()), ..Outcome::default() };
    assert_eq!(keeper(&Action::SystemPackage), Keeper::Library);
    let finished = finish(Done { label: "Debian package · x86_64", ..done(&summary, &outcome) });
    // The library keeps it under its page's id, and knows which package it is: apt
    // has it from now on, and nothing on disk is the store's to remove.
    assert_eq!(
        (finished.entry.id.as_str(), finished.entry.package.as_str()),
        ("github:kestrel-sh/kestrel", "apt:kestrel")
    );
    assert!(!finished.entry.store_managed && finished.entry.path.is_none() && finished.steps.is_empty());
    assert_eq!(finished.message, None, "the install's own words stand");
}

#[test]
fn what_winget_installed_is_kept_in_the_library_and_a_system_package_is_not() {
    use crumpet_fetch::model::SourceKind;
    assert_eq!(keeper_of(&Action::RunCommand, SourceKind::Scoop), Keeper::Library);
    assert_eq!(keeper_of(&Action::RunCommand, SourceKind::Homebrew), Keeper::Library);
    assert_eq!(keeper_of(&Action::RunCommand, SourceKind::Winget), Keeper::Library);
    assert_eq!(keeper_of(&Action::RunCommand, SourceKind::Pacman), Keeper::System);
    assert_eq!(keeper_of(&Action::OpenStore, SourceKind::Winget), Keeper::Nobody);
}

/// What itch.io's makers call their versions says no order; the day each was put up does.
#[test]
fn an_older_file_of_itchs_leaves_the_newer_one_to_come() {
    let summary = AppSummary::new(AppId::new(SourceKind::Itch, "tarn/glasswing"), "Glasswing");
    let outcome = placed("/apps/itch/itch-tarn-glasswing-0a1b/start.sh");
    let offered = Some(("1.0 (2026-03-03)", "Game".to_string()));
    let older = finish(Done { version: "build 12 (2026-02-02)", offered: offered.clone(), ..done(&summary, &outcome) });
    assert!(matches!(older.update, UpdateStatus::Available { .. }));
    let newest = finish(Done { version: "1.0 (2026-03-03)", offered, ..done(&summary, &outcome) });
    assert_eq!(newest.update, UpdateStatus::UpToDate);
}

/// And of a program unpacked from an archive: what it saved is beside it.
#[test]
fn neither_a_font_nor_an_unpacked_program_is_handled_as_a_file_of_its_own() {
    let (summary, outcome) = (summary(), placed("/home/ann/.local/share/fonts/crumpet/harbor"));
    let finished = finish(done(&summary, &outcome));
    assert_eq!(finished.steps, [], "a font is nothing to start");
    assert_eq!(finished.message, None, "nor is it in the app menu");
    assert!(finished.entry.store_managed);

    let outcome = placed("/apps/Kestrel-2.1.0.AppImage");
    let mut before = InstalledApp::new(&summary, "2.0.0", "Portable archive", "kestrel.tar.gz", 1);
    before.store_managed = true;
    let file =
        PathBuf::from("/apps").join(super::super::unpacked::FOLDER).join("kestrel").join(super::super::unpacked::RUN);
    before.path = Some(file.display().to_string());
    let finished = finish(Done { before: Some(&before), ..done(&summary, &outcome) });
    assert!(matches!(finished.steps.as_slice(), [Step::MenuEntry { .. }]), "{:?}", finished.steps);
}
