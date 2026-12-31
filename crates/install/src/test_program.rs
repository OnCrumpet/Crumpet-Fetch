//! Stand-in programs for the tests.

use std::path::Path;

/// Put a script there to be started. Another process writes it: held open for writing by
/// this one, it could be in the hands of a program another test starts just then, and
/// Linux starts nothing that is ("Text file busy").
pub(crate) fn a_program(path: &Path, script: &str) {
    let write = "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"";
    let written = std::process::Command::new("sh").arg("-c").arg(write).arg(path).arg(script).status();
    assert!(written.unwrap().success());
}

/// Is there a Python to run a stand-in written in it? On the machines that try every change
/// there has to be one: a test that does nothing for want of it would pass unnoticed.
pub(crate) fn has_python() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let has = std::env::split_paths(&path).any(|dir| dir.join("python3").is_file());
    assert!(has || std::env::var_os("CI").is_none(), "python3 is missing, and these tests need it");
    has
}
