//! What this computer is made of, as far as a game asks: memory, room on the disk,
//! processor and graphics cards. Read from the system itself and sent nowhere; what
//! cannot be read is `None` or empty, never a guess (see [`crate::needs`], which compares).

use crate::platform::{Arch, Os, Platform};
use std::path::Path;

/// A graphics card, or the graphics part of a processor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graphics {
    /// As the system calls it: "NVIDIA GeForce RTX 3060", "Navi 23 [Radeon RX 6600/6600 XT]".
    pub name: String,
    /// The memory it is given for itself, in bytes.
    pub memory: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Computer {
    pub os: Os,
    pub arch: Arch,
    /// 22631 is a Windows 11.
    pub windows_build: Option<u32>,
    pub macos: Option<(u32, u32)>,
    /// What the system has to give, in bytes: a little less than what is built in.
    pub memory: Option<u64>,
    /// Free on the disk that the games go to, for this person, in bytes.
    pub free: Option<u64>,
    /// Whether that disk is a solid-state drive.
    pub ssd: Option<bool>,
    /// The processor's name as it gives it itself.
    pub processor: String,
    pub cores: Option<u32>,
    /// What the system sees, two for each core of many processors.
    pub threads: Option<u32>,
    /// The speed it goes up to, or where the system does not say that, its ordinary one.
    pub mhz: Option<u32>,
    pub graphics: Vec<Graphics>,
    /// It runs on a battery: a laptop or a handheld, whose graphics are slower than a
    /// desktop's of the same number.
    pub portable: Option<bool>,
}

impl Computer {
    /// A computer of which only the system is known.
    pub fn unknown(platform: &Platform) -> Computer {
        Computer {
            os: platform.os,
            arch: platform.arch,
            windows_build: None,
            macos: platform.macos,
            memory: None,
            free: None,
            ssd: None,
            processor: String::new(),
            cores: None,
            threads: None,
            mhz: None,
            graphics: Vec::new(),
            portable: None,
        }
    }

    /// This computer, for games that go into a folder (which need not be there yet).
    /// `None` on a phone or a tablet, which runs no computer's games. Reads files and may
    /// start small programs of the system's: not for the thread that draws.
    pub fn here(platform: &Platform, games: &Path) -> Option<Computer> {
        Computer::with_most_room(platform, &[games])
    }

    /// The same, where there are several folders a game can go to (Steam asks which): with the
    /// room of the one that has the most.
    pub fn with_most_room(platform: &Platform, games: &[&Path]) -> Option<Computer> {
        let each = games.iter().filter_map(|games| Computer::with_room_at(platform, games));
        each.max_by_key(|computer| computer.free)
    }

    fn with_room_at(platform: &Platform, games: &Path) -> Option<Computer> {
        // (A client can be shown as if on another device: then nothing here is that one's.)
        let same = matches!(
            (platform.os, std::env::consts::OS),
            (Os::Linux, "linux") | (Os::Windows, "windows") | (Os::MacOs, "macos")
        );
        if !same {
            return None;
        }
        let mut computer = Computer::unknown(platform);
        computer.threads = std::thread::available_parallelism().ok().map(|n| n.get() as u32);
        let folder = games.ancestors().find(|folder| folder.is_dir());
        system::read(&mut computer, folder);
        computer.processor = computer.processor.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(computer)
    }

    /// The system and its version, in a few words.
    pub(crate) fn system(&self) -> String {
        match (self.os, self.windows_build, self.macos) {
            (Os::Windows, Some(build), _) => match build {
                22000.. => "Windows 11".to_string(),
                10240.. => "Windows 10".to_string(),
                9600.. => "Windows 8.1".to_string(),
                9200.. => "Windows 8".to_string(),
                7600.. => "Windows 7".to_string(),
                _ => "Windows".to_string(),
            },
            (Os::MacOs, _, Some((major, minor))) => format!("macOS {major}.{minor}"), // (not shown)
            _ => self.os.label().to_string(),
        }
    }
}

/// `/proc/meminfo`'s whole, in bytes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn memory_of(meminfo: &str) -> Option<u64> {
    let kb = meminfo.lines().find_map(|line| line.strip_prefix("MemTotal:"))?; // (not shown)
    kb.split_whitespace().next()?.parse::<u64>().ok()?.checked_mul(1024).filter(|bytes| *bytes > 0)
}

/// The processor's name, and how many cores it has, of `/proc/cpuinfo`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn processor_of(cpuinfo: &str) -> (String, Option<u32>) {
    let value = |line: &str, name: &str| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == name).then(|| value.trim().to_string())
    };
    let name = cpuinfo.lines().find_map(|line| value(line, "model name")).unwrap_or_default(); // (not shown)
                                                                                               // Each core of each processor once, though it is listed for every thread.
    let mut cores: Vec<(String, String)> = Vec::new();
    let mut package = String::new();
    for line in cpuinfo.lines() {
        let (of_package, of_core) = ("physical id", "core id"); // (not shown)
        if let Some(id) = value(line, of_package) {
            package = id;
        } else if let Some(id) = value(line, of_core) {
            let core = (package.clone(), id);
            if !cores.contains(&core) {
                cores.push(core);
            }
        }
    }
    (name, Some(cores.len() as u32).filter(|n| *n > 0))
}

/// The speed a processor's own name gives: "Intel(R) Core(TM) i7-6700 CPU @ 3.40GHz".
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
fn speed_in(name: &str) -> Option<u32> {
    let said = name.rsplit_once('@')?.1.trim().to_lowercase();
    let ghz: f64 = said.strip_suffix("ghz")?.trim().parse().ok()?;
    (0.1..10.0).contains(&ghz).then_some((ghz * 1000.0).round() as u32)
}

/// A device's name in the list of PCI's numbers that Linux systems carry (`pci.ids`): a
/// maker's line starts at the margin, its devices' are set in by one tab.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn pci_name(list: &str, maker: &str, device: &str) -> Option<String> {
    let mut lines =
        list.lines().skip_while(|line| !line.strip_prefix(maker).is_some_and(|rest| rest.starts_with("  ")));
    lines.next()?;
    lines
        .take_while(|line| line.starts_with(['\t', '#']) || line.is_empty())
        .find_map(|line| line.strip_prefix('\t')?.strip_prefix(device)?.strip_prefix("  "))
        .map(|name| name.trim().to_string())
}

/// The device a folder is on, of `/proc/self/mountinfo`: "/dev/nvme0n1p2". The deepest
/// mount above it, and of two on one place the later, which covers the other.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn device_of(mountinfo: &str, folder: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in mountinfo.lines() {
        let Some((before, after)) = line.split_once(" - ") else { continue };
        // (A space in a path is written \040.)
        let Some(at) = before.split(' ').nth(4).map(|at| at.replace("\\040", " ")) else { continue };
        let Some(device) = after.split(' ').nth(1) else { continue };
        let deep = Path::new(&at).components().count();
        if folder.starts_with(&at) && best.as_ref().is_none_or(|(before, _)| deep >= *before) {
            best = Some((deep, device.to_string()));
        }
    }
    best.map(|(_, device)| device).filter(|device| device.starts_with("/dev/"))
}

/// What `nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits` answers:
/// "NVIDIA GeForce RTX 3060, 12288", in MiB.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn nvidia_cards(answer: &str) -> Vec<Graphics> {
    let read = answer.lines().filter_map(|line| {
        let (name, memory) = line.rsplit_once(',')?;
        let memory = memory.trim().parse::<u64>().ok().filter(|mib| (1..1 << 30).contains(mib)).map(|mib| mib << 20);
        Some(Graphics { name: name.trim().to_string(), memory })
    });
    read.collect()
}

/// Of `system_profiler SPDisplaysDataType`: each "Chipset Model:" and its "VRAM (Total): 4 GB".
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_graphics(text: &str) -> Vec<Graphics> {
    let mut found: Vec<Graphics> = Vec::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(": ") else { continue };
        let card = "Chipset Model"; // (not shown)
        if key == card {
            found.push(Graphics { name: value.to_string(), memory: None });
        } else if key == "VRAM (Total)" {
            let mut words = value.split_whitespace();
            let number = words.next().and_then(|number| number.parse::<u64>().ok()).filter(|n| *n < 1 << 30);
            let step = match words.next() {
                Some("GB") => 1 << 30,
                Some("MB") => 1 << 20,
                _ => 0,
            };
            if let Some(last) = found.last_mut() {
                last.memory = number.map(|number| number * step).filter(|bytes| *bytes > 0);
            }
        }
    }
    found
}

/// Free room for this person on the disk that holds a folder.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(clippy::unnecessary_cast)] // (The fields are of other sizes on the other system.)
pub(crate) fn free_at(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut said = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: a name with its closing zero, and room for the answer, which is all zeros
    // before and read only where the call says it went well.
    let said = unsafe {
        if libc::statvfs(path.as_ptr(), said.as_mut_ptr()) != 0 {
            return None;
        }
        said.assume_init()
    };
    (said.f_bavail as u64).checked_mul(said.f_frsize as u64)
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;

    pub(super) fn read(computer: &mut Computer, folder: Option<&Path>) {
        let text = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
        computer.memory = memory_of(&text("/proc/meminfo"));
        (computer.processor, computer.cores) = processor_of(&text("/proc/cpuinfo"));
        let khz = (0..computer.threads.unwrap_or(1))
            .filter_map(|n| {
                text(&format!("/sys/devices/system/cpu/cpu{n}/cpufreq/cpuinfo_max_freq")).trim().parse::<u32>().ok()
            })
            .max();
        computer.mhz = khz.map(|khz| khz / 1000).or_else(|| speed_in(&computer.processor));
        computer.free = folder.and_then(free_at);
        computer.ssd = folder.and_then(ssd_at);
        computer.graphics = graphics();
        computer.portable = Some(on_battery());
    }

    /// Whether the disk under a folder is a solid-state drive, as far as Linux is sure of
    /// it: a memory card is none though nothing in it turns, and what hangs on USB or is
    /// only made to look like a disk says that it turns when it may not.
    fn ssd_at(folder: &Path) -> Option<bool> {
        let folder = std::fs::canonicalize(folder).ok()?;
        let device = device_of(&std::fs::read_to_string("/proc/self/mountinfo").ok()?, &folder)?;
        let device = std::fs::canonicalize(&device).unwrap_or_else(|_| device.into());
        let mut at = std::fs::canonicalize(Path::new("/sys/class/block").join(device.file_name()?)).ok()?;
        // Under an encrypted disk or a volume of several, the disks it is made of.
        for _ in 0..4 {
            let under: Vec<_> = std::fs::read_dir(at.join("slaves")).into_iter().flatten().flatten().collect();
            match under.as_slice() {
                [] => break,
                [only] => at = std::fs::canonicalize(only.path()).ok()?,
                _ => return None,
            }
        }
        // A part of a disk keeps what is said of it one folder up.
        let disk = if at.join("queue").is_dir() { at } else { at.parent()?.to_path_buf() };
        let place = disk.to_string_lossy().to_string();
        if ["/mmc", "/usb", "/virtio", "/virtual/"].iter().any(|odd| place.contains(odd)) {
            return None;
        }
        match std::fs::read_to_string(disk.join("queue/rotational")).ok()?.trim() {
            "0" => Some(true),
            "1" => Some(false),
            _ => None,
        }
    }

    /// What a program says, if it is done in time: with a driver that hangs, one that asks
    /// it never is. (For a few lines: more than a pipe holds would keep it waiting.)
    /// One that was not is not asked again for ten minutes.
    fn said_within(program: &mut std::process::Command, most: std::time::Duration) -> Option<String> {
        use std::io::Read;
        use std::process::Stdio;
        use std::sync::{Mutex, PoisonError};
        static HUNG: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        let hung = *HUNG.lock().unwrap_or_else(PoisonError::into_inner);
        if hung.is_some_and(|then| then.elapsed() < std::time::Duration::from_secs(600)) {
            return None;
        }
        let started = std::time::Instant::now();
        let mut running = program.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
        while running.try_wait().ok()?.is_none() {
            if started.elapsed() > most {
                // (Waited for elsewhere: one stuck in the driver does not end when told to.)
                *HUNG.lock().unwrap_or_else(PoisonError::into_inner) = Some(std::time::Instant::now());
                let _ = running.kill();
                std::thread::spawn(move || running.wait());
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut said = Vec::new();
        running.stdout.take()?.read_to_end(&mut said).ok()?;
        Some(String::from_utf8_lossy(&said).into_owned())
    }

    /// A battery of its own (not a mouse's, which says that it is a device's).
    fn on_battery() -> bool {
        let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
        let supplies = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten();
        supplies.map(|supply| supply.path()).any(|supply| {
            read(supply.join("type")).trim() == "Battery" && read(supply.join("scope")).trim() != "Device"
        })
    }

    fn graphics() -> Vec<Graphics> {
        // NVIDIA's own driver tells a card's name and memory only to its own program.
        let mut found = Vec::new();
        if Path::new("/proc/driver/nvidia/version").exists() {
            let mut asked = std::process::Command::new("nvidia-smi");
            asked.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]);
            if let Some(answer) = said_within(&mut asked, std::time::Duration::from_secs(5)) {
                found = nvidia_cards(&answer);
            }
        }
        let named = !found.is_empty();
        let mut list: Option<String> = None;
        let mut cards: Vec<_> = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().collect();
        cards.sort_by_key(|card| card.file_name());
        for card in cards {
            // "card0", and not its sockets ("card0-HDMI-A-1").
            let name = card.file_name().to_string_lossy().to_string();
            if !name.strip_prefix("card").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit())) {
                continue;
            }
            let read = |what: &str| std::fs::read_to_string(card.path().join("device").join(what)).unwrap_or_default();
            let number = |what: &str| read(what).trim().trim_start_matches("0x").to_lowercase();
            let (maker, device) = (number("vendor"), number("device"));
            if maker.len() != 4 || device.len() != 4 || (named && maker == "10de") {
                continue;
            }
            let list = list.get_or_insert_with(|| {
                const LISTS: [&str; 5] = [
                    "/usr/share/hwdata/pci.ids",
                    "/usr/share/misc/pci.ids",
                    "/usr/share/pci.ids",
                    // (From inside a Flatpak.)
                    "/run/host/usr/share/hwdata/pci.ids",
                    "/run/host/usr/share/misc/pci.ids",
                ];
                // (Read loosely: one odd letter in it must not lose the list.)
                let bytes = LISTS.iter().find_map(|path| std::fs::read(path).ok()).unwrap_or_default();
                String::from_utf8_lossy(&bytes).to_string()
            });
            let brand = match maker.as_str() {
                "10de" => "NVIDIA ",
                "1002" => "AMD ",
                "8086" => "Intel ",
                _ => "",
            };
            let Some(name) = pci_name(list, &maker, &device) else { continue };
            // (Only AMD's driver says how much memory there is.)
            let memory = read("mem_info_vram_total").trim().parse().ok().filter(|bytes| *bytes > 0);
            found.push(Graphics { name: format!("{brand}{name}"), memory });
        }
        found
    }
}

/// [Written from Microsoft's documentation of these calls and checked by the compiler;
/// not run on Windows.]
#[cfg(target_os = "windows")]
mod system {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total: u64,
        others: [u64; 6],
    }

    #[repr(C)]
    #[derive(Default)]
    struct PowerStatus {
        line: u8,
        battery: u8,
        percent: u8,
        saver: u8,
        life: u32,
        full: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
        fn GetDiskFreeSpaceExW(folder: *const u16, mine: *mut u64, total: *mut u64, free: *mut u64) -> i32;
        fn GetVolumePathNameW(folder: *const u16, out: *mut u16, length: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(place: *const u16, out: *mut u16, length: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const c_void,
            how: u32,
            flags: u32,
            template: *mut c_void,
        ) -> *mut c_void;
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    #[link(name = "dxgi")]
    extern "system" {
        fn CreateDXGIFactory1(kind: *const Guid, out: *mut *mut c_void) -> i32;
    }

    pub(super) fn read(computer: &mut Computer, folder: Option<&Path>) {
        let mut status = MemoryStatus { length: 0, load: 0, total: 0, others: [0; 6] };
        status.length = std::mem::size_of::<MemoryStatus>() as u32;
        // SAFETY: the structure is as documented and says its own size.
        if unsafe { GlobalMemoryStatusEx(&mut status) } != 0 {
            computer.memory = Some(status.total).filter(|bytes| *bytes > 0);
        }
        let mut power = PowerStatus::default();
        // SAFETY: as documented; 128 is "no battery", 255 "not known".
        if unsafe { GetSystemPowerStatus(&mut power) } != 0 && power.battery != 255 {
            computer.portable = Some(power.battery & 128 == 0);
        }
        let ver = crate::platform::no_window(std::process::Command::new("cmd").args(["/C", "ver"])).output().ok();
        computer.windows_build =
            ver.and_then(|out| crate::platform::windows_build(&String::from_utf8_lossy(&out.stdout)));
        const KEY: &str = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0"; // (not shown)
        let said = crate::platform::no_window(std::process::Command::new("reg").args(["query", KEY])).output().ok();
        let said = said.map(|out| String::from_utf8_lossy(&out.stdout).to_string()).unwrap_or_default();
        computer.processor = registry_value(&said, "ProcessorNameString").unwrap_or_default();
        let mhz =
            registry_value(&said, "~MHz").and_then(|mhz| u32::from_str_radix(mhz.trim_start_matches("0x"), 16).ok()); // (not shown)
        computer.mhz = mhz.or_else(|| speed_in(&computer.processor));
        computer.free = folder.and_then(free_at);
        computer.ssd = folder.and_then(ssd_at);
        computer.graphics = graphics();
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    fn free_at(folder: &Path) -> Option<u64> {
        let mut mine = 0;
        // SAFETY: a name with its closing zero; the two answers not wanted may be null.
        let went = unsafe {
            GetDiskFreeSpaceExW(wide(folder).as_ptr(), &mut mine, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (went != 0).then_some(mine)
    }

    /// Whether the disk under a folder is a solid-state drive. A disk that says it has to
    /// seek is believed only where it is wired in as disks that turn are: over USB an SSD
    /// says it too. A memory card is none.
    fn ssd_at(folder: &Path) -> Option<bool> {
        let (mut place, mut volume) = ([0u16; 512], [0u16; 64]);
        // SAFETY: names with their closing zero, and the room there is for each answer.
        let named = unsafe {
            GetVolumePathNameW(wide(folder).as_ptr(), place.as_mut_ptr(), place.len() as u32) != 0
                && GetVolumeNameForVolumeMountPointW(place.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) != 0
        };
        // "\\?\Volume{…}\": without its last stroke it is the volume and not its top folder.
        let end = volume.iter().position(|c| *c == 0).filter(|end| named && *end > 1)?;
        volume[end - 1] = 0;
        // SAFETY: opened to be asked about only (no access), shared with everybody, and
        // closed below.
        let device = unsafe { CreateFileW(volume.as_ptr(), 0, 3, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
        if device.is_null() || device as isize == -1 {
            return None;
        }
        let ask = |property: u32| -> Option<[u32; 256]> {
            // The property, what is asked of it (0: what it is), and room for more.
            let asked = [property, 0u32, 0];
            let mut answer = [0u32; 256];
            let mut written = 0;
            const QUERY_PROPERTY: u32 = 0x002D_1400;
            // SAFETY: both sizes are those of what is handed over.
            let went = unsafe {
                DeviceIoControl(
                    device,
                    QUERY_PROPERTY,
                    asked.as_ptr().cast(),
                    std::mem::size_of_val(&asked) as u32,
                    answer.as_mut_ptr().cast(),
                    std::mem::size_of_val(&answer) as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            (went != 0 && written >= 9).then_some(answer)
        };
        // The disk itself (its eighth number is how it is wired in), and whether it seeks.
        let (bus, seeks) = (ask(0).map(|said| said[7]), ask(7).map(|said| said[2] & 0xff != 0));
        // SAFETY: opened above, and not used after.
        unsafe { CloseHandle(device) };
        match (bus?, seeks?) {
            // An SD or MMC card; a disk that is only a file or made to look like one.
            (12..=15, _) => None,
            (_, false) => Some(true),
            // ATA, SAS, SATA.
            (3 | 10 | 11, true) => Some(false),
            _ => None,
        }
    }

    #[repr(C)]
    struct AdapterDescription {
        name: [u16; 128],
        numbers: [u32; 4],
        dedicated: usize,
        dedicated_system: usize,
        shared: usize,
        luid: [u32; 2],
        flags: u32,
    }

    /// The graphics cards as DirectX lists them, those with no screen on them too.
    fn graphics() -> Vec<Graphics> {
        const FACTORY: Guid = Guid(0x770a_ae78, 0xf26f, 0x4dba, [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87]);
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        type EnumAdapters = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
        type Describe = unsafe extern "system" fn(*mut c_void, *mut AdapterDescription) -> i32;
        /// One of an object's functions, by its place in the table that it starts with.
        unsafe fn function(object: *mut c_void, place: usize) -> *const c_void {
            // SAFETY: the caller hands over a live COM object and a place its interface has.
            unsafe { *(*object.cast::<*const *const c_void>()).add(place) }
        }
        let mut found: Vec<Graphics> = Vec::new();
        // SAFETY: the interfaces' tables are fixed for good: IDXGIFactory1 has EnumAdapters1
        // in place 12, IDXGIAdapter1 GetDesc1 in place 10, and every one Release in 2.
        // Each object is released once, and used only where its call went well.
        unsafe {
            let mut factory = std::ptr::null_mut();
            if CreateDXGIFactory1(&FACTORY, &mut factory) < 0 || factory.is_null() {
                return found;
            }
            let next: EnumAdapters = std::mem::transmute(function(factory, 12));
            for n in 0..16 {
                let mut adapter = std::ptr::null_mut();
                if next(factory, n, &mut adapter) < 0 || adapter.is_null() {
                    break;
                }
                let describe: Describe = std::mem::transmute(function(adapter, 10));
                let mut said = std::mem::MaybeUninit::<AdapterDescription>::zeroed();
                if describe(adapter, said.as_mut_ptr()) >= 0 {
                    let said = said.assume_init();
                    let end = said.name.iter().position(|c| *c == 0).unwrap_or(said.name.len());
                    let name = String::from_utf16_lossy(&said.name[..end]);
                    // (2: drawn by the processor, "Microsoft Basic Render Driver".)
                    if said.flags & 2 == 0 {
                        let memory = Some(said.dedicated as u64).filter(|bytes| *bytes > 0);
                        found.push(Graphics { name: name.trim().to_string(), memory });
                    }
                }
                let release: Release = std::mem::transmute(function(adapter, 2));
                release(adapter);
            }
            let release: Release = std::mem::transmute(function(factory, 2));
            release(factory);
        }
        found
    }
}

/// One value of what `reg query` answers: "    ~MHz    REG_DWORD    0xe10".
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn registry_value(answer: &str, name: &str) -> Option<String> {
    answer.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(name)?.trim_start();
        let (kind, value) = rest.split_once(char::is_whitespace)?;
        kind.starts_with("REG_").then(|| value.trim().to_string()) // (not shown)
    })
}

/// [Written from Apple's documentation of these programs; not run on a Mac.]
#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub(super) fn read(computer: &mut Computer, folder: Option<&Path>) {
        let run = |program: &str, args: &[&str]| {
            let out = std::process::Command::new(program).args(args).output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|text| !text.is_empty())
        };
        let ask = |name: &str| run("/usr/sbin/sysctl", &["-n", name]);
        computer.memory = ask("hw.memsize").and_then(|bytes| bytes.parse().ok());
        computer.processor = ask("machdep.cpu.brand_string").unwrap_or_default();
        computer.cores = ask("hw.physicalcpu").and_then(|n| n.parse().ok());
        // (Apple's own processors do not say how fast they go.)
        let hz = ask("hw.cpufrequency_max").and_then(|hz| hz.parse::<u64>().ok());
        computer.mhz = hz.map(|hz| (hz / 1_000_000) as u32).or_else(|| speed_in(&computer.processor));
        computer.portable = ask("hw.model").map(|model| model.starts_with("MacBook"));
        computer.free = folder.and_then(free_at);
        let own = computer.arch == Arch::Aarch64;
        // Every Mac with Apple's processor has one built in; another disk is not asked.
        let built_in = folder.is_some_and(|folder| !folder.starts_with("/Volumes"));
        computer.ssd = (own && built_in).then_some(true);
        computer.graphics = if own {
            vec![Graphics { name: computer.processor.clone(), memory: None }]
        } else {
            run("/usr/sbin/system_profiler", &["SPDisplaysDataType"])
                .map(|text| mac_graphics(&text))
                .unwrap_or_default()
        };
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod system {
    use super::*;

    pub(super) fn read(_computer: &mut Computer, _folder: Option<&Path>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linuxs_own_files_are_read() {
        let meminfo = "MemTotal:        8040212 kB\nMemFree:          812 kB\n";
        assert_eq!(memory_of(meminfo), Some(8_233_177_088));
        assert_eq!(memory_of("MemTotal: lots"), None);
        let thread = |n: u32, core: u32| {
            format!("processor\t: {n}\nmodel name\t: AMD Ryzen 5 3600 6-Core Processor\nphysical id\t: 0\ncore id\t\t: {core}\n\n")
        };
        let cpuinfo: String =
            [(0, 0), (1, 1), (2, 2), (3, 0), (4, 1), (5, 2)].map(|(n, core)| thread(n, core)).concat();
        assert_eq!(processor_of(&cpuinfo), ("AMD Ryzen 5 3600 6-Core Processor".to_string(), Some(3)));
        assert_eq!(processor_of("Hardware : board\n"), (String::new(), None));
        assert_eq!(speed_in("Intel(R) Core(TM) i7-6700 CPU @ 3.40GHz"), Some(3400));
        assert_eq!(speed_in("AMD Ryzen 5 3600 6-Core Processor"), None);
    }

    #[test]
    fn a_card_is_named_by_its_makers_list_and_not_by_anothers() {
        let list = "# a comment\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t73ff  Navi 23 [Radeon RX 6600/6600 XT/6600M]\n\t\t1002 0001  A board\n\t7480  Navi 33\n10de  NVIDIA Corporation\n\t2504  GA106 [GeForce RTX 3060 Lite Hash Rate]\n";
        assert_eq!(pci_name(list, "1002", "73ff").as_deref(), Some("Navi 23 [Radeon RX 6600/6600 XT/6600M]"));
        assert_eq!(pci_name(list, "10de", "2504").as_deref(), Some("GA106 [GeForce RTX 3060 Lite Hash Rate]"));
        assert_eq!(pci_name(list, "1002", "2504"), None, "another maker's number");
        assert_eq!(pci_name("", "1002", "73ff"), None);
        let nvidia =
            nvidia_cards("NVIDIA GeForce RTX 3060, 12288\nNVIDIA GeForce GT 710, [N/A]\nNo devices were found\n");
        let card = |name: &str, memory| Graphics { name: name.into(), memory };
        assert_eq!(nvidia, [card("NVIDIA GeForce RTX 3060", Some(12 << 30)), card("NVIDIA GeForce GT 710", None)]);
    }

    #[test]
    fn a_folders_disk_is_that_of_the_deepest_mount_above_it() {
        let mounts = "22 1 259:2 / / rw shared:1 - ext4 /dev/nvme0n1p2 rw\n\
                      30 22 8:1 / /home/ann/Big\\040Games rw - ext4 /dev/sda1 rw\n\
                      31 22 0:30 / /tmp rw - tmpfs tmpfs rw\n";
        let on = |folder: &str| device_of(mounts, Path::new(folder));
        assert_eq!(on("/home/ann/.local").as_deref(), Some("/dev/nvme0n1p2"));
        assert_eq!(on("/home/ann/Big Games/steam").as_deref(), Some("/dev/sda1"));
        assert_eq!(on("/home/ann/Big Gamesome").as_deref(), Some("/dev/nvme0n1p2"));
        assert_eq!(on("/tmp/x"), None, "memory, and no disk");
    }

    #[test]
    fn the_other_systems_answers_are_read() {
        let said = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\r\n    ProcessorNameString    REG_SZ    Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz\r\n    ~MHz    REG_DWORD    0xe70\r\n";
        assert_eq!(
            registry_value(said, "ProcessorNameString").as_deref(),
            Some("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz")
        );
        assert_eq!(registry_value(said, "~MHz").as_deref(), Some("0xe70"));
        assert_eq!(registry_value(said, "Missing"), None);
        let mac = "Graphics/Displays:\n\n    AMD Radeon Pro 5500M:\n\n      Chipset Model: AMD Radeon Pro 5500M\n      VRAM (Total): 4 GB\n";
        assert_eq!(mac_graphics(mac), [Graphics { name: "AMD Radeon Pro 5500M".into(), memory: Some(4 << 30) }]);
    }

    /// On whatever runs the tests: what is read makes sense, and a phone is told nothing.
    #[test]
    fn this_computer_is_read_and_a_phone_is_not() {
        let platform = Platform::detect();
        let missing = std::env::temp_dir().join("not-there-yet").join("games"); // (not shown)
        let here = Computer::here(&platform, &missing).expect("tests run on computers");
        assert!(here.memory.is_some_and(|bytes| bytes > 100 << 20), "{here:?}");
        assert!(here.free.is_some() && here.threads.is_some_and(|n| n > 0), "{here:?}");
        assert_eq!(Computer::here(&Platform::preset("android-arm64").unwrap(), &missing), None);
    }
}
