//! How much comes down for a Flathub app in all: the app itself, and the runtime and
//! graphics parts it shares with other apps where those are not here yet.

use super::flatpak::flatpak_app_id_ok;
use crumpet_fetch::dirs::Dirs;
use std::collections::{BTreeMap, BTreeSet};

/// What Flatpak would fetch besides the app: how many shared parts are missing here,
/// and the download of the app and all of them, in bytes.
///
/// Asked of Flatpak itself, with commands that only read. Two things keep it a figure
/// to call "about": the languages (Flatpak fetches only the person's own, and does not
/// say how much that is) are left out, and so are the few parts Flatpak adds to suit a
/// desktop's theme. `None` where Flatpak cannot say, or nothing is missing.
/// [Checked against flathub.org on 2026-12-24 for VLC: Flatpak's own list, less its
/// languages and a theme of 6.6 MB, is what this adds up.]
pub fn flatpak_brings(dirs: &Dirs, id: &str) -> Option<(usize, u64)> {
    if !flatpak_app_id_ok(id) {
        return None;
    }
    // In English whatever the system speaks: the sizes are read below ("58.1 MB").
    let says = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(&dirs.flatpak)
            .args(args)
            .env("LC_ALL", "C.UTF-8")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
    };
    let arch = says(&["--default-arch"])?.trim().to_string();
    let app = says(&["remote-info", "--show-metadata", "flathub", id])?; // (not shown)
    let runtime = runtime_of(&app)?;
    let named = format!("runtime/{runtime}");
    let base = says(&["remote-info", "--show-metadata", "flathub", &named])?; // (not shown)
    let drivers = says(&["--gl-drivers"]).unwrap_or_default();
    let here = says(&["list", "--all", "--columns=ref"])?; // (not shown)
    let there = says(&["remote-ls", "flathub", "--all", "--columns=ref,download-size"])?; // (not shown)
    let sizes = sizes_listed(&there);
    let own = *sizes.get(&format!("app/{id}/{arch}/stable"))?;
    let here: BTreeSet<&str> = here.lines().map(|line| plain_ref(line.trim())).collect();
    let mut wanted = BTreeSet::from([runtime.clone()]);
    let branch = runtime.rsplit('/').next().unwrap_or_default();
    wanted.extend(parts_wanted(&base, branch, &arch, &drivers));
    wanted.extend(parts_wanted(&app, "stable", &arch, &drivers));
    let missing: Vec<u64> = wanted
        .iter()
        .filter(|part| !here.contains(part.as_str()))
        .filter_map(|part| sizes.get(&format!("runtime/{part}")).copied())
        .collect();
    (!missing.is_empty()).then(|| (missing.len(), own + missing.iter().sum::<u64>()))
}

/// `app/a.b.C/x86_64/stable` and `a.b.C/x86_64/stable` are the same thing: which of the
/// two is listed depends on Flatpak's version.
fn plain_ref(said: &str) -> &str {
    said.strip_prefix("app/").or_else(|| said.strip_prefix("runtime/")).unwrap_or(said)
}

/// The runtime an app says it needs, `org.kde.Platform/x86_64/6.10`.
fn runtime_of(metadata: &str) -> Option<String> {
    let said = metadata.lines().find_map(|line| line.trim().strip_prefix("runtime="))?;
    let ok = said.split('/').count() == 3
        && !said.starts_with('-')
        && said.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c));
    ok.then(|| said.to_string())
}

/// The add-ons Flatpak fetches by itself with something of this description, as
/// `<id>/<arch>/<version>`: each `[Extension …]` that is not marked to be left out, and
/// the graphics drivers in use. `branch` is the version of what is described, which an
/// add-on that names none takes.
fn parts_wanted(metadata: &str, branch: &str, arch: &str, drivers: &str) -> BTreeSet<String> {
    let mut parts = BTreeSet::new();
    for section in metadata.split("\n[").filter_map(|part| part.strip_prefix("Extension ")) {
        let Some((id, rest)) = section.split_once(']') else { continue };
        let value = |key: &str| rest.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='));
        let versions: Vec<&str> = match value("versions").or_else(|| value("version")) {
            Some(said) => said.split(';').map(str::trim).filter(|v| !v.is_empty()).collect(),
            None => vec![branch],
        };
        if value("download-if") == Some("active-gl-driver") {
            for driver in drivers.lines().map(str::trim).filter(|d| !d.is_empty() && *d != "host") {
                parts.extend(versions.iter().map(|version| format!("{id}.{driver}/{arch}/{version}")));
            }
        } else if value("no-autodownload") != Some("true") && value("locale-subset") != Some("true") {
            parts.extend(versions.iter().map(|version| format!("{id}/{arch}/{version}")));
        }
    }
    parts
}

/// The download of everything a remote lists, by its full name. Flatpak writes a size
/// as people read it, with a space that does not break: "373.7 MB", "117 bytes".
fn sizes_listed(listing: &str) -> BTreeMap<String, u64> {
    let read = |said: &str| -> Option<u64> {
        let mut words = said.split_whitespace();
        let number: f64 = words.next()?.parse().ok()?;
        let unit = match words.next()? {
            "byte" | "bytes" => 1.0,
            "kB" => 1e3,
            "MB" => 1e6,
            "GB" => 1e9,
            _ => return None,
        };
        Some((number * unit) as u64)
    };
    listing
        .lines()
        .filter_map(|line| {
            let (name, size) = line.split_once('\t')?;
            Some((name.trim().to_string(), read(size)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "[Application]\nname=com.example.Player\nruntime=org.example.Platform/x86_64/6\n\n\
        [Extension com.example.Player.Plugin]\nno-autodownload=true\n\n\
        [Extension com.example.Player.Locale]\nlocale-subset=true\n";
    const BASE: &str = "[Runtime]\nname=org.example.Platform\n\n\
        [Extension org.example.GL]\nversions=25;25-extra\nno-autodownload=true\ndownload-if=active-gl-driver\n\n\
        [Extension org.example.codecs]\nversion=25\n\n[Extension org.example.Zones]\n";

    #[test]
    fn the_parts_flatpak_fetches_by_itself_are_read_from_what_describes_them() {
        assert_eq!(runtime_of(APP).as_deref(), Some("org.example.Platform/x86_64/6"));
        assert_eq!(runtime_of("runtime=--user"), None, "never passed as an option");
        assert!(parts_wanted(APP, "stable", "x86_64", "default\nhost\n").is_empty());
        let parts: Vec<String> = parts_wanted(BASE, "6", "x86_64", "default\nhost\n").into_iter().collect();
        assert_eq!(
            parts,
            [
                "org.example.GL.default/x86_64/25",
                "org.example.GL.default/x86_64/25-extra",
                "org.example.Zones/x86_64/6",
                "org.example.codecs/x86_64/25",
            ]
        );
    }

    #[test]
    fn sizes_are_read_as_flatpak_writes_them() {
        let sizes = sizes_listed("app/a.b.C/x86_64/stable\t58.1\u{a0}MB\nruntime/x\t1.2 GB\nruntime/y\t117 bytes\nz\n");
        assert_eq!(sizes["app/a.b.C/x86_64/stable"], 58_100_000);
        assert_eq!(sizes["runtime/x"], 1_200_000_000);
        assert_eq!(sizes["runtime/y"], 117);
        assert_eq!(sizes.len(), 3);
    }

    /// Only what is missing is counted: the second app on the same runtime brings nothing.
    #[cfg(unix)]
    #[test]
    fn what_is_here_already_is_not_counted() {
        let root = std::env::temp_dir().join(format!("crumpet-flatpak-brings-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app"), APP).unwrap();
        std::fs::write(root.join("base"), BASE).unwrap();
        std::fs::write(root.join("here"), "").unwrap();
        let sizes = "app/com.example.Player/x86_64/stable\t50.0 MB\nruntime/org.example.Platform/x86_64/6\t400.0 MB\n\
            runtime/org.example.GL.default/x86_64/25\t150.0 MB\nruntime/org.example.codecs/x86_64/25\t10.0 MB\n";
        std::fs::write(root.join("there"), sizes).unwrap();
        let at = root.display();
        let script = format!(
            "#!/bin/sh\ncase \"$*\" in\n  --default-arch) echo x86_64 ;;\n  --gl-drivers) echo default ;;\n  \
             list*) cat '{at}/here' ;;\n  remote-ls*) cat '{at}/there' ;;\n  *runtime/*) cat '{at}/base' ;;\n  \
             remote-info*) cat '{at}/app' ;;\nesac\n"
        );
        let program = root.join("flatpak");
        // (By another process: held open for writing by this one, it could be in the hands
        // of a program another test starts just then, and Linux starts nothing that is.)
        let write = "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"";
        let written = std::process::Command::new("sh").arg("-c").arg(write).arg(&program).arg(script).status();
        assert!(written.unwrap().success());
        let dirs = Dirs { flatpak: program, ..Dirs::for_current_user() };
        assert_eq!(flatpak_brings(&dirs, "com.example.Player"), Some((3, 610_000_000)));
        assert_eq!(flatpak_brings(&dirs, "--user"), None, "never passed as an option");
        let all =
            "org.example.Platform/x86_64/6\nruntime/org.example.GL.default/x86_64/25\norg.example.codecs/x86_64/25\n";
        std::fs::write(root.join("here"), all).unwrap();
        assert_eq!(flatpak_brings(&dirs, "com.example.Player"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
