//! Taking off a Windows program its own installer put on (an `.msi` from a project's
//! releases): Windows keeps a record of each under its Uninstall key, and an `.msi`'s
//! record names its product code, which `msiexec /x` takes it off by. Taken out of
//! the library only, it stayed installed and the library said "removed".
//!
//! [Written from the registry's layout as Windows documents it and `reg query`'s
//! output format; parsing tested with made-up output, not run on Windows.]

/// The places Windows records installed programs: for everyone, for 32-bit
/// programs on a 64-bit Windows, and for this person.
const UNINSTALL: [&str; 3] = [
    "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
    "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
    "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", // (not shown)
];

/// Of `reg query <key> /s` output, the product code of the Windows Installer program
/// whose DisplayName starts with `name` (case aside): its record's key is the code,
/// `{8-4-4-4-12}`, and its UninstallString runs MsiExec.
pub fn product_code(said: &str, name: &str) -> Option<String> {
    let name = name.trim().to_lowercase();
    if name.chars().count() < 2 {
        return None;
    }
    let mut key = String::new();
    let (mut shown, mut by_msi) = (false, false);
    let mut found = None;
    let mut close = |key: &str, shown: bool, by_msi: bool| {
        let code = key.rsplit('\\').next().unwrap_or_default();
        let guid = code.len() == 38
            && code.starts_with('{')
            && code.ends_with('}')
            && code[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if shown && by_msi && guid && found.is_none() {
            found = Some(code.to_string());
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
            shown = display.to_lowercase().starts_with(&name);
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
/// such record is found.
pub fn uninstall_command(name: &str) -> Option<Vec<String>> {
    if !cfg!(windows) {
        return None;
    }
    UNINSTALL.iter().find_map(|key| {
        let mut command = std::process::Command::new("reg");
        let out = crumpet_fetch::platform::no_window(&mut command)
            .args(["query", key, "/s"])
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        let code = product_code(&String::from_utf8_lossy(&out.stdout), name)?;
        Some(vec!["/x".to_string(), code, "/passive".to_string(), "/norestart".to_string()])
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
}
