//! Ubuntu Touch's apps ("click" packages), put on the phone and taken off it by the
//! phone's own service, which does both for whoever asks and wants no password.
//! Asked with `busctl`, which every Ubuntu Touch has.
//! [Both run on Ubuntu Touch 24.04, 2026-12-22.]

use super::launch::run_program;
use crumpet_fetch::error::Result;
use std::path::{Path, PathBuf};

/// The service, its place, its interface, and how long it may take.
const ASK: &str = "--system --timeout=600 call com.lomiri.click /com/lomiri/click com.lomiri.click"; // (not shown)

pub(super) fn install(package: &Path, keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    let readable = package.to_string_lossy();
    // The service reads the file as another user.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(package, std::fs::Permissions::from_mode(0o644))?;
        if let Some(folder) = package.parent() {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    let mut args: Vec<&str> = ASK.split(' ').collect();
    args.extend(["Install", "s", &readable]); // (not shown)
    run_program(Path::new("busctl"), &args, "Ubuntu Touch", keep_going)
}

/// The command that takes `name` off the phone.
pub(super) fn removal(name: &str) -> String {
    format!("busctl {ASK} Remove s {name}") // (not shown)
}

/// Where a package is kept until it is installed: a new folder of this run's own,
/// which the service can look into.
pub(super) fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("crumpet-click-{}", std::process::id())) // (not shown)
}
