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
