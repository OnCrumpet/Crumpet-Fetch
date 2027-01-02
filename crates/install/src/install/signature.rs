//! Who signed a downloaded Windows program, as Windows itself says.
//!
//! A maker signs a program with a certificate that an authority gave them after checking
//! who they are. Windows shows the name as it asks for permission, which is late, and only
//! for a program that needs it. So a file is looked at once it is here and before it is
//! opened: the page says who signed it, and one that was changed after its maker signed it
//! is not opened.
//!
//! Asked of PowerShell's `Get-AuthenticodeSignature`, which every Windows has. Elsewhere
//! nothing can tell, and nothing is said. [Not on a Mac either: macOS checks an app itself
//! as it is first opened, and says so.]

use crumpet_fetch::looked::Signature;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long Windows may take over one file. (It may ask the authority whether the
/// certificate still stands, over a network that may not be there.)
/// The tests wait longer: what they ask about is the answer, and a computer busy with all of
/// them at once can take more than half a minute to start PowerShell for the first time.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 180 } else { 30 });

/// Is this a file Windows looks for a signature in?
fn can_be_signed(file: &Path) -> bool {
    let kind = file.extension().and_then(|kind| kind.to_str()).unwrap_or_default().to_ascii_lowercase();
    ["exe", "msi", "msix", "msixbundle", "appx", "appxbundle"].contains(&kind.as_str())
}

/// Is Windows here to be asked, and this a file to ask it about?
fn asked_of(file: &Path) -> bool {
    cfg!(windows) && can_be_signed(file)
}

#[cfg(test)]
thread_local! {
    /// What Windows says of every program, in a test: a real one that was changed cannot be
    /// made everywhere the tests run.
    pub(super) static SAID: std::cell::RefCell<Option<Signature>> = const { std::cell::RefCell::new(None) };
}

/// Who signed the file, or `None` where this is no Windows or it does not say. Written into
/// the journal.
pub(super) fn of(file: &Path) -> Option<Signature> {
    #[cfg(test)]
    if let Some(said) = SAID.with_borrow(Clone::clone).filter(|_| can_be_signed(file)) {
        return Some(said);
    }
    if !asked_of(file) {
        return None;
    }
    let signature = ask(file);
    super::journal::note(match &signature {
        Some(signature) => format!("Its signature: {signature:?}"), // (not shown)
        None => "Windows did not say who signed it.".to_string(),   // (not shown)
    });
    signature
}

fn ask(file: &Path) -> Option<Signature> {
    // (The file's name arrives in the environment: spliced into the script, a name with a
    // quote in it would be run as code.)
    let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
                  $s = Get-AuthenticodeSignature -LiteralPath $env:CRUMPET_LOOK_AT; $s.Status.ToString(); \
                  if ($s.SignerCertificate) { $s.SignerCertificate.GetNameInfo('SimpleName', $false) }"; // (not shown)

    // Windows' own, by its whole address: never one that lies beside the download.
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let shell = Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"); // (not shown)
    let mut command = std::process::Command::new(shell);
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("CRUMPET_LOOK_AT", file) // (not shown)
        // (Set by a newer PowerShell this may have been started from, it hides the old
        // one's own commands from it.)
        .env_remove("PSModulePath")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut running = crumpet_fetch::platform::no_window(&mut command).spawn().ok()?;
    let until = Instant::now() + PATIENCE;
    while running.try_wait().ok()?.is_none() {
        if Instant::now() > until {
            let _ = running.kill();
            let _ = running.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = running.wait_with_output().ok()?;
    read(&String::from_utf8_lossy(&said.stdout))
}

/// Why a file with this signature is not opened, where it is not: it was changed after its
/// maker signed it, and no checksum of its source's (`checked`) says it should be so.
pub(super) fn refused(signature: Option<&Signature>, checked: bool) -> Option<&'static str> {
    let changed = matches!(signature, Some(Signature::Broken(_)));
    (changed && !checked).then_some(
        "This file was changed after its maker signed it, so it was not opened. Try again, or get it from another source.",
    )
}

/// What the two lines say: how the signature stands, and whose it is.
fn read(said: &str) -> Option<Signature> {
    let mut lines = said.trim_start_matches('\u{feff}').lines().map(str::trim);
    let status = lines.next()?;
    let name = lines.next().unwrap_or_default().to_string();
    match status {
        "Valid" if !name.is_empty() => Some(Signature::By(name)),
        "NotSigned" => Some(Signature::None),
        "HashMismatch" => Some(Signature::Broken(name)),
        // ("UnknownError" is a certificate no authority Windows trusts stands for.)
        "NotTrusted" | "UnknownError" if !name.is_empty() => Some(Signature::Unproven(name)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_says_is_read() {
        assert_eq!(read("Valid\r\nIgor Pavlov\r\n"), Some(Signature::By("Igor Pavlov".into())));
        assert_eq!(read("NotSigned\r\n"), Some(Signature::None));
        assert_eq!(read("HashMismatch\r\nVideoLAN\r\n"), Some(Signature::Broken("VideoLAN".into())));
        assert_eq!(read("UnknownError\r\nMy Own\r\n"), Some(Signature::Unproven("My Own".into())));
        // Nothing is said of what is not known.
        for said in ["", "Valid\r\n", "NotSupportedFileFormat\r\n", "Get-AuthenticodeSignature : no such file"] {
            assert_eq!(read(said), None, "{said:?}");
        }
    }

    #[test]
    fn only_a_changed_file_that_nothing_vouches_for_is_refused() {
        let broken = Signature::Broken("VideoLAN".into());
        assert!(refused(Some(&broken), false).is_some());
        assert!(refused(Some(&broken), true).is_none(), "its source says it is the right one");
        for other in [Signature::None, Signature::Unproven("My Own".into()), Signature::By("VideoLAN".into())] {
            assert!(refused(Some(&other), false).is_none(), "{other:?}");
        }
        assert!(refused(None, false).is_none());
    }

    #[test]
    fn only_windows_programs_are_looked_at() {
        for (name, can) in [("a.EXE", true), ("a.msi", true), ("a.exe.zip", false), ("a.apk", false), ("exe", false)] {
            assert_eq!(can_be_signed(Path::new(name)), can, "{name}");
        }
    }

    /// Windows asked about real files: its own, one nobody signed, one signed with a
    /// certificate made for this and thrown away again, and that one changed afterwards.
    #[cfg(windows)]
    #[test]
    fn windows_tells_a_signed_file_from_a_changed_one() {
        let windows = std::env::var_os("SystemRoot").unwrap();
        let shell = Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        assert!(matches!(of(&shell), Some(Signature::By(name)) if name.contains("Microsoft")), "{:?}", of(&shell));

        let folder = std::env::temp_dir().join(format!("crumpet-signed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // (A quote in its name, as a person's folder may have one.)
        let file = folder.join("it's mine.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        assert_eq!(of(&file), Some(Signature::None));

        let script = "$c = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=Crumpet Test' \
                      -CertStoreLocation Cert:\\CurrentUser\\My; \
                      Set-AuthenticodeSignature -LiteralPath $env:SIGN_THIS -Certificate $c | Out-Null; \
                      Remove-Item -LiteralPath $c.PSPath";
        let signed = std::process::Command::new(&shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("SIGN_THIS", &file)
            .env_remove("PSModulePath")
            .status();
        assert!(signed.unwrap().success());
        assert_eq!(of(&file), Some(Signature::Unproven("Crumpet Test".into())));

        let mut bytes = std::fs::read(&file).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        std::fs::write(&file, bytes).unwrap();
        assert_eq!(of(&file), Some(Signature::Broken("Crumpet Test".into())));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
