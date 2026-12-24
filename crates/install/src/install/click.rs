//! Ubuntu Touch's apps ("click" packages), put on the phone and taken off it by the
//! phone's own service, which does both for whoever asks and wants no password.
//! Asked with `busctl`, which every Ubuntu Touch has.
//! [Both run on Ubuntu Touch 24.04, 2026-12-22.]

use super::launch::run_program;
use crumpet_fetch::error::Result;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The service, its place, its interface, and how long it may take.
const ASK: &str = "--system --timeout=600 call com.lomiri.click /com/lomiri/click com.lomiri.click"; // (not shown)

/// Where the service, which is another user, can read a file: not in the person's own
/// folders, nor in a program's own temporary one (`TMPDIR`).
pub(super) const OPEN_TO_ALL: &str = "/tmp";
const COPY: &str = "crumpet-click-"; // (not shown)
/// After this long, a copy is nobody's: the service has ten minutes for an install.
pub(super) const LEFT_BEHIND: Duration = Duration::from_secs(3600);

pub(super) fn install(package: &Path, keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    let copy = copy_for_all(package, Path::new(OPEN_TO_ALL))?;
    let readable = copy.to_string_lossy();
    let mut args: Vec<&str> = ASK.split(' ').collect();
    args.extend(["Install", "s", &readable]); // (not shown)
    let done = run_program(Path::new("busctl"), &args, "Ubuntu Touch", keep_going);
    if let Some(folder) = copy.parent() {
        let _ = std::fs::remove_dir_all(folder);
    }
    done
}

/// A copy of the checked package that everyone can read and only the person can change, in
/// a new folder under `place`. (One that is there already is somebody else's, perhaps put
/// there to swap the package: it is never used.)
fn copy_for_all(package: &Path, place: &Path) -> Result<PathBuf> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let folder = place.join(format!("{COPY}{}-{now}", std::process::id()));
    std::fs::create_dir(&folder)?;
    let copy = folder.join("app.click"); // (not shown)
    let made = std::fs::copy(package, &copy).and_then(|_| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o644))?;
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    });
    if let Err(e) = made {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e.into());
    }
    Ok(copy)
}

/// Throw away the copies older than `age`: left when the program ended while the service
/// was still at work. (Another user's cannot be removed, and stay.)
pub(super) fn sweep(place: &Path, age: Duration) {
    for entry in std::fs::read_dir(place).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(COPY);
        let old = || {
            entry.metadata().and_then(|about| about.modified()).is_ok_and(|then| then.elapsed().is_ok_and(|e| e >= age))
        };
        if ours && entry.file_type().is_ok_and(|kind| kind.is_dir()) && old() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The command that takes `name` off the phone.
pub(super) fn removal(name: &str) -> String {
    format!("busctl {ASK} Remove s {name}") // (not shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_gets_a_copy_it_can_read_and_one_left_behind_is_cleared_away() {
        let place = std::env::temp_dir().join(format!("crumpet-clicks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("somebody-elses")).unwrap();
        let package = place.join("package");
        std::fs::write(&package, b"data").unwrap();
        let copy = copy_for_all(&package, &place).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"data");
        assert_ne!(copy_for_all(&package, &place).unwrap(), copy, "never a folder that is there already");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&copy), mode(copy.parent().unwrap())), (0o644, 0o755));
        }
        sweep(&place, LEFT_BEHIND);
        assert!(copy.is_file(), "one being installed just now stays");
        sweep(&place, Duration::ZERO);
        assert!(!copy.exists() && package.is_file() && place.join("somebody-elses").is_dir());
        let _ = std::fs::remove_dir_all(&place);
    }
}
