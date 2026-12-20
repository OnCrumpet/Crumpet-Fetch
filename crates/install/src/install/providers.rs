//! Which package gives a graphics driver, where pacman would otherwise pick one itself.
//!
//! Some packages ask for a driver by what it does, not by name: Steam needs a
//! `vulkan-driver` and a `lib32-vulkan-driver`. Several packages provide each, and
//! pacman, asked no questions (`--noconfirm`), takes the first it lists: on CachyOS
//! that was `mesa-git`, which conflicts with the `mesa` already there, and on an Arch
//! with no NVIDIA card it was NVIDIA's own driver. So where one of these is not yet
//! on the device and the install would bring it, the provider that fits the
//! device's graphics is named along with the package, by the rules CachyOS's own
//! hardware tool (chwd) follows for its graphics profiles
//! (`profiles/pci/graphic_drivers/profiles.toml` in github.com/CachyOS/chwd).
//!
//! [Read from chwd's profiles and Arch's package lists; run here only against
//! stand-ins, not yet on a real Arch or CachyOS.]

use crate::os::Host;

/// What a package can ask for by what it does, and which provider each kind of
/// graphics takes for it: AMD, Intel, NVIDIA with its own driver loaded, NVIDIA
/// without (the open nouveau), a virtual machine's (QEMU's virtio), and anything
/// else (chwd's fallback: drawn by the processor).
const WANTED: [(&str, [&str; 6]); 4] = [
    (
        "vulkan-driver",
        ["vulkan-radeon", "vulkan-intel", "nvidia-utils", "vulkan-nouveau", "vulkan-virtio", "vulkan-swrast"],
    ), // (not shown)
    (
        "lib32-vulkan-driver",
        [
            "lib32-vulkan-radeon",
            "lib32-vulkan-intel",
            "lib32-nvidia-utils",
            "lib32-vulkan-nouveau",
            "lib32-vulkan-virtio",
            "lib32-vulkan-swrast",
        ],
    ), // (not shown)
    ("opengl-driver", ["mesa", "mesa", "nvidia-utils", "mesa", "mesa", "mesa"]), // (not shown)
    (
        "lib32-opengl-driver",
        ["lib32-mesa", "lib32-mesa", "lib32-nvidia-utils", "lib32-mesa", "lib32-mesa", "lib32-mesa"],
    ), // (not shown)
];

/// The kinds of graphics in `WANTED`'s order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Graphics {
    Amd = 0,
    Intel = 1,
    Nvidia = 2,
    Nouveau = 3,
    Virtual = 4,
    Other = 5,
}

/// The graphics this device has, each kind once, by the PCI vendor of each display
/// device (`/sys/class/drm/card*/device/vendor`), as chwd matches them.
fn graphics(host: &dyn Host) -> Vec<Graphics> {
    let mut found = Vec::new();
    for card in host.list("/sys/class/drm") {
        // ("card0", not "card0-HDMI-A-1", which is one of its outputs.)
        if !card.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let Some(vendor) = host.read(&format!("/sys/class/drm/{card}/device/vendor")) else { continue };
        let kind = match vendor.trim().trim_start_matches("0x").to_lowercase().as_str() {
            "1002" => Graphics::Amd,
            "8086" => Graphics::Intel,
            // NVIDIA's own driver only where its kernel part is loaded: without it,
            // its Vulkan driver has nothing to drive.
            "10de" if host.exists("/sys/module/nvidia") => Graphics::Nvidia,
            "10de" => Graphics::Nouveau,
            "1af4" | "1b36" | "1013" | "1234" => Graphics::Virtual,
            _ => Graphics::Other,
        };
        if !found.contains(&kind) {
            found.push(kind);
        }
    }
    if found.is_empty() {
        found.push(Graphics::Other);
    }
    found
}

/// The drivers to name along with `package` in `pacman -S`, so that pacman does not
/// pick them: for each of `WANTED` that is not on the device (`pacman -T` names it)
/// and that the install would bring (what pacman would install changes when it is
/// assumed there), the provider for each kind of graphics here. Empty where nothing
/// is to be chosen, or pacman could not be asked.
pub fn gpu_providers(host: &dyn Host, package: &str) -> Vec<String> {
    let would_install = |assumed: Option<&str>| -> Option<Vec<String>> {
        let mut args = vec!["-Sp", "--print-format", "%n"];
        if let Some(virtual_name) = assumed {
            args.extend(["--assume-installed", virtual_name]);
        }
        args.extend(["--", package]);
        let out = host.run("pacman", &args).ok().filter(|out| out.code == 0)?;
        let mut names: Vec<String> =
            out.stdout.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        names.sort();
        Some(names)
    };
    let Some(plain) = would_install(None) else { return Vec::new() };
    let kinds = graphics(host);
    let mut chosen: Vec<String> = Vec::new();
    for (virtual_name, by_kind) in WANTED {
        // `pacman -T` prints what is missing and ends with 127; 0 when it is there.
        let missing = host.run("pacman", &["-T", virtual_name]).is_ok_and(|out| out.code == 127);
        // Or pacman's own plan already holds a provider of it that does not fit the
        // graphics here: on an Arch VM, Steam's brought nvidia-utils though the 32-bit
        // driver was named, and assuming the driver there changed nothing to see (A29).
        let fitting: Vec<&str> = kinds.iter().map(|kind| by_kind[*kind as usize]).collect();
        let wrong =
            by_kind.iter().any(|provider| !fitting.contains(provider) && plain.iter().any(|name| name == provider));
        let brought = missing && would_install(Some(virtual_name)).is_some_and(|without| without != plain);
        if !wrong && !brought {
            continue;
        }
        for kind in &kinds {
            let provider = by_kind[*kind as usize].to_string();
            if !chosen.contains(&provider) {
                chosen.push(provider);
            }
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::FakeHost;

    /// Steam on a machine with no Vulkan driver yet: pacman would bring one of its
    /// own choosing for each, unless one is assumed there.
    fn steam_machine(vendors: &[&str]) -> FakeHost {
        let mut host = FakeHost::default()
            .command("pacman -Sp --print-format %n -- steam", 0, "steam\nmesa-git\nlib32-mesa-git\n")
            .command(
                "pacman -Sp --print-format %n --assume-installed vulkan-driver -- steam",
                0,
                "steam\nlib32-mesa-git\n",
            )
            .command(
                "pacman -Sp --print-format %n --assume-installed lib32-vulkan-driver -- steam",
                0,
                "steam\nmesa-git\n",
            )
            .command(
                "pacman -Sp --print-format %n --assume-installed opengl-driver -- steam",
                0,
                "steam\nmesa-git\nlib32-mesa-git\n",
            )
            .command(
                "pacman -Sp --print-format %n --assume-installed lib32-opengl-driver -- steam",
                0,
                "steam\nmesa-git\nlib32-mesa-git\n",
            )
            .command("pacman -T vulkan-driver", 127, "vulkan-driver\n")
            .command("pacman -T lib32-vulkan-driver", 127, "lib32-vulkan-driver\n")
            .command("pacman -T opengl-driver", 0, "")
            .command("pacman -T lib32-opengl-driver", 127, "lib32-opengl-driver\n");
        for (at, vendor) in vendors.iter().enumerate() {
            host = host.file(&format!("/sys/class/drm/card{at}/device/vendor"), &format!("{vendor}\n"));
            host = host.file(&format!("/sys/class/drm/card{at}-HDMI-A-1/status"), "connected\n");
        }
        host
    }

    #[test]
    fn the_driver_that_fits_the_graphics_is_named_not_left_to_pacman() {
        let amd = steam_machine(&["0x1002"]);
        assert_eq!(gpu_providers(&amd, "steam"), ["vulkan-radeon", "lib32-vulkan-radeon"]);
        assert_eq!(gpu_providers(&steam_machine(&["0x8086"]), "steam"), ["vulkan-intel", "lib32-vulkan-intel"]);
        assert_eq!(gpu_providers(&steam_machine(&["0x1af4"]), "steam"), ["vulkan-virtio", "lib32-vulkan-virtio"]);
        // NVIDIA's own only with its driver loaded; else the open one.
        assert_eq!(gpu_providers(&steam_machine(&["0x10de"]), "steam"), ["vulkan-nouveau", "lib32-vulkan-nouveau"]);
        let loaded = steam_machine(&["0x10de"]).file("/sys/module/nvidia", "");
        assert_eq!(gpu_providers(&loaded, "steam"), ["nvidia-utils", "lib32-nvidia-utils"]);
        // A laptop with two: both.
        assert_eq!(
            gpu_providers(&steam_machine(&["0x8086", "0x1002"]), "steam"),
            ["vulkan-intel", "vulkan-radeon", "lib32-vulkan-intel", "lib32-vulkan-radeon"]
        );
        // Nothing known of the graphics: drawn by the processor, as chwd falls back to.
        assert_eq!(gpu_providers(&steam_machine(&[]), "steam"), ["vulkan-swrast", "lib32-vulkan-swrast"]);
    }

    #[test]
    fn a_driver_pacman_would_pick_that_does_not_fit_is_replaced_by_one_that_does() {
        // On a VM (virtio): pacman's plan for Steam holds nvidia-utils, with the driver
        // seen as there and assuming it changing nothing.
        let vm = FakeHost::default()
            .file("/sys/class/drm/card0", "")
            .file("/sys/class/drm/card0/device/vendor", "0x1af4\n")
            .command("pacman -Sp --print-format %n -- steam", 0, "steam\nnvidia-utils\nlib32-vulkan-virtio\n")
            .command("pacman -T vulkan-driver", 0, "")
            .command("pacman -T lib32-vulkan-driver", 0, "")
            .command("pacman -T lib32-opengl-driver", 0, "");
        // (nvidia-utils stands in for the OpenGL driver too: mesa is named for that,
        // which `--needed` leaves alone where it is installed.)
        assert_eq!(gpu_providers(&vm, "steam"), ["vulkan-virtio", "mesa"]);
    }

    #[test]
    fn nothing_is_named_where_the_driver_is_there_or_not_wanted() {
        // Already there (chwd set it up, say).
        let there = steam_machine(&["0x1002"]).command("pacman -T vulkan-driver", 0, "").command(
            "pacman -T lib32-vulkan-driver",
            0,
            "",
        );
        assert!(gpu_providers(&there, "steam").is_empty());
        // A package that asks for none of them.
        let host = FakeHost::default()
            .command("pacman -Sp --print-format %n -- kmines", 0, "kmines\nlibkdegames\n")
            .command(
                "pacman -Sp --print-format %n --assume-installed vulkan-driver -- kmines",
                0,
                "kmines\nlibkdegames\n",
            )
            .command("pacman -T vulkan-driver", 127, "vulkan-driver\n")
            .file("/sys/class/drm/card0/device/vendor", "0x1002\n");
        assert!(gpu_providers(&host, "kmines").is_empty());
        // pacman could not be asked: nothing added, pacman's own way stands.
        assert!(gpu_providers(&FakeHost::default(), "steam").is_empty());
    }
}
