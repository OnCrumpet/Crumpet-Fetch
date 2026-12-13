//! Handing Steam a `steam://` address, waiting for it to be ready where it was not
//! running (see `open_with_system`).

use crumpet_fetch::error::Result;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static WAITING: AtomicBool = AtomicBool::new(false);

/// Is Steam being waited for, to hand it an address once it is ready?
pub fn waiting() -> bool {
    WAITING.load(Ordering::SeqCst)
}

/// Where Steam keeps its signs: its own folder, and the Flatpak's.
pub fn homes() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    vec![home.join(".steam"), home.join(".var/app/com.valvesoftware.Steam/.steam")]
}

/// Is Steam running and ready to be handed an address, by its signs in one of
/// `homes`: its pipe is there, and its pid file names a live process (or, for the
/// Flatpak, whose process numbers are its own, was written since `since`).
pub fn ready_in(homes: &[PathBuf], since: Option<std::time::SystemTime>) -> bool {
    homes.iter().any(|home| {
        let (pid, pipe) = (home.join("steam.pid"), home.join("steam.pipe"));
        if !pipe.exists() {
            return false;
        }
        let Ok(said) = std::fs::read_to_string(&pid) else { return false };
        let flatpak = home.to_string_lossy().contains("/.var/app/");
        let fresh = since.is_none_or(|since| {
            std::fs::metadata(&pid).and_then(|m| m.modified()).is_ok_and(|written| written >= since)
        });
        match (flatpak, said.trim().parse::<u32>()) {
            (true, Ok(_)) => fresh,
            (false, Ok(number)) => alive(number),
            _ => false,
        }
    })
}

#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

// [Elsewhere not tried: taken as running, as before.]
#[cfg(not(target_os = "linux"))]
fn alive(_: u32) -> bool {
    true
}

/// Hand an address to whichever Steam is here: the desktop's handler for
/// `steam://`, or, where none is registered and Steam is the Flatpak, that.
pub fn open_in_steam(address: &Path) -> Result<()> {
    if cfg!(target_os = "linux") && !handled() && flatpak_steam() {
        std::process::Command::new("flatpak")
            .args(["run", "com.valvesoftware.Steam"])
            .arg(address)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| crumpet_fetch::error::Error::Unsupported(format!("Could not start Steam: {e}")))
    } else {
        super::system_open(address)
    }
}

/// Does the desktop know what opens `steam://`?
fn handled() -> bool {
    std::process::Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/steam"])
        .output()
        .is_ok_and(|said| !String::from_utf8_lossy(&said.stdout).trim().is_empty())
}

/// Is Steam here as the Flatpak?
fn flatpak_steam() -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    [
        home.join(".local/share/flatpak/app/com.valvesoftware.Steam"),
        PathBuf::from("/var/lib/flatpak/app/com.valvesoftware.Steam"),
    ]
    .iter()
    .any(|place| place.is_dir())
}

/// Wait until Steam is ready, looking every `step`, for at most `longest`.
pub fn wait_ready(homes: &[PathBuf], since: Option<std::time::SystemTime>, step: Duration, longest: Duration) -> bool {
    let began = Instant::now();
    while began.elapsed() < longest {
        if ready_in(homes, since) {
            return true;
        }
        std::thread::sleep(step);
    }
    false
}

/// Hand `address` to Steam: at once where it is running; else start it with the
/// address, wait for it to be ready (a minute and a half at most), and hand it over
/// again, without keeping the caller waiting.
pub fn hand_over(address: &str, open: &(dyn Fn(&Path) -> Result<()> + Sync)) -> Result<()> {
    let homes = homes();
    let unknown = homes.iter().all(|home| !home.exists());
    if !cfg!(target_os = "linux") || unknown || ready_in(&homes, None) {
        return open(Path::new(address));
    }
    let since = std::time::SystemTime::now();
    open(Path::new(address))?;
    if WAITING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let address = address.to_string();
    std::thread::spawn(move || {
        if wait_ready(&homes, Some(since), Duration::from_secs(1), Duration::from_secs(90)) {
            // Its window is up a moment after its pipe: a little more, then again.
            std::thread::sleep(Duration::from_secs(3));
            let _ = open_in_steam(Path::new(&address));
        }
        WAITING.store(false, Ordering::SeqCst);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_is_ready_when_its_pid_is_alive_and_its_pipe_is_there() {
        let root = std::env::temp_dir().join(format!("crumpet-steam-signs-{}", std::process::id()));
        let (native, flatpak) = (root.join(".steam"), root.join(".var/app/com.valvesoftware.Steam/.steam"));
        std::fs::create_dir_all(&native).unwrap();
        std::fs::create_dir_all(&flatpak).unwrap();
        let homes = [native.clone(), flatpak.clone()];
        assert!(!ready_in(&homes, None), "nothing there");
        std::fs::write(native.join("steam.pid"), std::process::id().to_string()).unwrap();
        assert!(!ready_in(&homes, None), "no pipe yet: still starting");
        std::fs::write(native.join("steam.pipe"), "").unwrap();
        assert!(ready_in(&homes, None));
        // A pid file left by a Steam that has ended.
        std::fs::write(native.join("steam.pid"), "4194999").unwrap();
        #[cfg(target_os = "linux")]
        assert!(!ready_in(&homes, None), "not alive");
        // The Flatpak's: written since the address was handed over.
        let since = std::time::SystemTime::now() - Duration::from_secs(5);
        std::fs::write(flatpak.join("steam.pid"), "2").unwrap();
        std::fs::write(flatpak.join("steam.pipe"), "").unwrap();
        assert!(ready_in(&homes, Some(since)));
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        #[cfg(target_os = "linux")]
        assert!(!ready_in(&homes, Some(later)), "an old pid file is no sign");
        // Waiting ends when the signs come, and gives up when they do not.
        assert!(wait_ready(&homes, Some(since), Duration::from_millis(10), Duration::from_millis(100)));
        std::fs::remove_file(flatpak.join("steam.pipe")).unwrap();
        #[cfg(target_os = "linux")]
        assert!(!wait_ready(&homes, Some(since), Duration::from_millis(10), Duration::from_millis(60)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
