//! Taking off a Windows program its own installer put on (an `.msi` from a project's
//! releases): Windows keeps a record of each under its Uninstall key, and an `.msi`'s
//! record names its product code, which `msiexec /x` takes it off by. Taken out of
//! the library only, it stayed installed and the library said "removed".
//!
//! [Written from the registry's layout as Windows documents it and `reg query`'s
//! output format; parsing tested with made-up output, not run on Windows.]

use crumpet_fetch::{Error, Result};

/// The places Windows records installed programs: for everyone, for 32-bit
/// programs on a 64-bit Windows, and for this person.
const UNINSTALL: [&str; 3] = [
    "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
    "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
    "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
];

/// Of `reg query <key> /s` output, the product code of the Windows Installer program
/// called `name` (see `is_called`): its record's key is the code, `{8-4-4-4-12}`, and
/// its UninstallString runs MsiExec. None where two different ones are.
pub fn product_code(said: &str, name: &str) -> Option<String> {
    only(product_codes(said, name))
}

/// The one of these there is: with two, which is meant is not known, and a wrong guess
/// takes off a program the person did not choose.
fn only(mut codes: Vec<String>) -> Option<String> {
    codes.sort_by_key(|code| code.to_ascii_lowercase());
    codes.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    match codes.len() {
        1 => codes.pop(),
        _ => None,
    }
}

/// Is a program Windows lists as `shown` the one called `name`? Its name, and after it
/// nothing but which version it is and for which processor ("PowerShell 7-x64",
/// "Lumen 1.4.0 (64-bit)"). Not another that begins the same ("PowerShell 7-preview-x64",
/// "Driftwood Accounts" for "Drift").
fn is_called(shown: &str, name: &str) -> bool {
    let (shown, name) = (shown.trim().to_lowercase(), name.trim().to_lowercase());
    let Some(rest) = shown.strip_prefix(&name) else { return false };
    let between = |c: char| c.is_whitespace() || matches!(c, '-' | '_' | '(' | ')' | '[' | ']' | ',');
    if !rest.is_empty() && !rest.starts_with(between) {
        return false;
    }
    rest.split(between).filter(|word| !word.is_empty()).all(|word| {
        let number = word.strip_prefix('v').unwrap_or(word);
        let version = number.starts_with(|c: char| c.is_ascii_digit())
            && number.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '+'));
        version
            || ["version", "x64", "x86", "x86_64", "amd64", "arm64", "win64", "win32", "bit", "64bit", "32bit"]
                .contains(&word) // (not shown)
    })
}

fn product_codes(said: &str, name: &str) -> Vec<String> {
    let name = name.trim();
    if name.chars().count() < 2 {
        return Vec::new();
    }
    let mut key = String::new();
    let (mut shown, mut by_msi) = (false, false);
    let mut found = Vec::new();
    let mut close = |key: &str, shown: bool, by_msi: bool| {
        let code = key.rsplit('\\').next().unwrap_or_default();
        let guid = code.len() == 38
            && code.starts_with('{')
            && code.ends_with('}')
            && code[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if shown && by_msi && guid {
            found.push(code.to_string());
        }
    };
    for line in said.lines() {
        if line.starts_with("HKEY_") {
            close(&key, shown, by_msi);
            key = line.trim().to_string();
            (shown, by_msi) = (false, false);
            continue;
        }
        let line = line.trim();
        let value = |field: &str| {
            line.strip_prefix(field).and_then(|rest| rest.split_once("REG_")).map(|(_, rest)| {
                rest.split_once(char::is_whitespace).map(|(_, value)| value.trim().to_string()).unwrap_or_default()
            })
        };
        if let Some(display) = value("DisplayName") {
            shown = is_called(&display, name);
        }
        if let Some(command) = value("UninstallString") {
            by_msi = command.to_lowercase().starts_with("msiexec");
        }
    }
    close(&key, shown, by_msi);
    found
}

/// The command that takes the program called `name` off this Windows, where it was
/// installed by Windows Installer: `msiexec /x {code} /passive` (a progress bar, no
/// questions; Windows' own permission prompt where it needs one). None where no
/// such record is found, or more than one: the person then chooses it themselves in
/// Windows' Settings.
pub fn uninstall_command(name: &str) -> Option<Vec<String>> {
    if !cfg!(windows) {
        return None;
    }
    // (All three places, so that one in another of them counts too.)
    let codes = UNINSTALL.iter().flat_map(|key| {
        let mut command = std::process::Command::new("reg");
        let out = crumpet_fetch::platform::no_window(&mut command)
            .args(["query", key, "/s"])
            .stdin(std::process::Stdio::null())
            .output();
        out.map(|out| product_codes(&String::from_utf8_lossy(&out.stdout), name)).unwrap_or_default()
    });
    let code = only(codes.collect())?;
    Some(vec!["/x".to_string(), code, "/passive".to_string(), "/norestart".to_string()])
}

/// Does this Windows list a program called `name` among its installed ones, whatever
/// put it there? Asked where winget has nothing by an app's name: it may be gone, or
/// installed in a way winget does not recognise.
fn is_listed(name: &str) -> bool {
    cfg!(windows)
        && UNINSTALL.iter().any(|key| {
            let mut command = std::process::Command::new("reg");
            command.args(["query", key, "/s"]).stdin(std::process::Stdio::null());
            crumpet_fetch::platform::no_window(&mut command)
                .output()
                .is_ok_and(|out| lists(&String::from_utf8_lossy(&out.stdout), name))
        })
}

/// How taking an app off with winget went (`ran`), where winget has nothing by its name:
/// an app Windows still lists as `name` is said to be still installed. One it does not
/// list stays [`Error::NotFound`], which is not proof that it is gone: apps from the
/// Microsoft Store are not in that list, and an app can be listed under another name.
pub fn unless_listed(ran: Result<()>, name: &str) -> Result<()> {
    unless(ran, || is_listed(name))
}

fn unless(ran: Result<()>, listed: impl FnOnce() -> bool) -> Result<()> {
    match ran {
        Err(Error::NotFound(_)) if listed() => Err(crate::said::still_installed()),
        ran => ran,
    }
}

/// Of `reg query <key> /s` output: is a program called `name` in it (see [`is_called`])?
/// Whatever its installer adds in brackets at the end is passed over: "Mozilla Firefox
/// (x64 en-US)", "Visual Studio Code (User)". (To be told an app is there costs nothing,
/// where [`product_codes`] would take off the wrong one.)
fn lists(said: &str, name: &str) -> bool {
    !name.trim().is_empty()
        && said.lines().any(|line| {
            let value = line.trim().strip_prefix("DisplayName").and_then(|rest| rest.split_once("REG_SZ")); // (not shown)
            value.is_some_and(|(before, shown)| {
                let shown = shown.trim();
                let short =
                    shown.strip_suffix(')').and_then(|rest| rest.rsplit_once('(')).map_or(shown, |(short, _)| short);
                before.trim().is_empty() && (is_called(shown, name) || is_called(short, name))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\7-Zip\r\n    DisplayName    REG_SZ    7-Zip 26.06 (x64)\r\n    UninstallString    REG_SZ    C:\\Program Files\\7-Zip\\Uninstall.exe\r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{0A1B2C3D-1111-2222-3333-444455556666}\r\n    DisplayName    REG_SZ    Lumen 1.4.0\r\n    UninstallString    REG_EXPAND_SZ    MsiExec.exe /X{0A1B2C3D-1111-2222-3333-444455556666}\r\n";

    #[test]
    fn an_msi_programs_product_code_is_found_by_its_name() {
        assert_eq!(product_code(SAID, "Lumen").as_deref(), Some("{0A1B2C3D-1111-2222-3333-444455556666}"));
        // One its own uninstaller takes off (not Windows Installer): not this way.
        assert_eq!(product_code(SAID, "7-Zip"), None);
        assert_eq!(product_code(SAID, "Kestrel"), None);
        assert_eq!(product_code(SAID, "L"), None, "too short to go by");
    }

    #[test]
    fn a_program_is_known_to_be_there_whatever_put_it_there() {
        assert!(lists(SAID, "7-Zip") && lists(SAID, "Lumen"));
        assert!(!lists(SAID, "Kestrel") && !lists(SAID, "Lum") && !lists(SAID, ""));
        let shown = |shown: &str| format!("    DisplayName    REG_SZ    {shown}\r\n");
        for there in ["Harbor Notes (x64 en-US)", "Harbor Notes (User)", "Harbor Notes 2.1 (System)"] {
            assert!(lists(&shown(there), "Harbor Notes"), "{there}");
        }
        assert!(!lists(&shown("Harbor Notes Accounts (User)"), "Harbor Notes"));
    }

    #[test]
    fn an_app_winget_does_not_know_is_still_installed_where_windows_lists_it() {
        let none = || Err(Error::NotFound("winget".to_string()));
        let said = unless(none(), || true).unwrap_err().told("Notes").summary;
        assert_eq!(said, "Notes is still installed. Uninstall it in Windows' Settings, under Apps.");
        assert!(matches!(unless(none(), || false), Err(Error::NotFound(_))));
        // Any other answer is passed on, and Windows is not asked.
        assert!(unless(Ok(()), || unreachable!()).is_ok());
        assert!(matches!(unless(Err(Error::Cancelled), || unreachable!()), Err(Error::Cancelled)));
    }

    #[test]
    fn a_program_whose_name_only_begins_the_same_is_left_alone() {
        let record = |code: u8, shown: &str| {
            let code = format!("{{0A1B2C3D-1111-2222-3333-4444555566{code:02}}}");
            format!(
                "HKEY_LOCAL_MACHINE\\SOFTWARE\\X\\Uninstall\\{code}\r\n    DisplayName    REG_SZ    {shown}\r\n    UninstallString    REG_EXPAND_SZ    MsiExec.exe /X{code}\r\n\r\n"
            )
        };
        let (preview, normal) = (record(1, "PowerShell 7-preview-x64"), record(2, "PowerShell 7-x64"));
        let code = |said: &str, name: &str| product_code(said, name).map(|code| code[35..37].to_string());
        // Whichever is listed first, and with only the other one left.
        assert_eq!(code(&format!("{preview}{normal}"), "PowerShell").as_deref(), Some("02"));
        assert_eq!(code(&preview, "PowerShell"), None);
        assert_eq!(code(&record(3, "Driftwood Accounts"), "Drift"), None);
        // Two that fit: which is meant is not known.
        assert_eq!(code(&format!("{normal}{}", record(4, "PowerShell 7-x86")), "PowerShell"), None);
        // The same one said twice is one.
        assert_eq!(code(&format!("{normal}{normal}"), "powershell").as_deref(), Some("02"));
        for shown in ["Lumen", "Lumen 1.4.0", "Lumen v1.4 (64-bit)", "Lumen (x64) 2026.1", "Lumen version 3"] {
            assert!(is_called(shown, "Lumen"), "{shown}");
        }
        for shown in ["Lumen Studio", "Lumen 2 Beta", "Lumens", "Other Lumen", "Lumen-cli 1.0"] {
            assert!(!is_called(shown, "Lumen"), "{shown}");
        }
    }
}
