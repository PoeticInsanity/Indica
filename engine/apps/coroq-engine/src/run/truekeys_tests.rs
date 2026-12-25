// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod made;

use std::ffi::{CStr, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_hle::modules::input::gameinput::{mouse, truekeys};
use coroq_hle::{HleResolver, HostPolicy};
use coroq_image::ImportRef;
use coroq_loader::{
    ImportResolver, LoadedImage, Provenance, Resolution, UnimplementedPolicy, WithTitleDlls, load, load_title_dlls,
    prepare, store,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::UI::Input::{
    GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;
use windows_sys::core::{s, w};

use super::{FFX_DLL, take_upscaler_calls};
use made::Made;

const CHILD: &str = "COROQ_TEST_TRUEKEYS";
const LOADER: &str = "amd_fidelityfx_loader_xbox.dll";
const GAME_LOADER: &str = "amd_fidelityfx_loader_xbox_original.dll";
const OURS: &str = "coroq-tests.dll";
const MODULES: &str = "api-ms-win-core-libraryloader-l1-2-0.dll";
const CALLS: [&str; 5] = ["ffxConfigure", "ffxCreateContext", "ffxDestroyContext", "ffxDispatch", "ffxQuery"];
const STAMP: u32 = 0x6AF7_83D4;
const SIZE: u32 = 0x0B06_D000;
const SITES: [usize; 13] = [
    0x01A3_00B0, 0x01BE_3FC7, 0x01BE_3E06, 0x01BE_4755, 0x062F_3370, 0x058C_95A6, 0x01B4_E61F, 0x01B4_E791, 0x0227_2103,
    0x0227_220E, 0x036E_9084, 0x0572_7186, 0x0572_71AA,
];
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const LOCK: usize = 0x4B40;
const COMPARED: [u8; 10] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83];
const TITLES_OWN: [u8; 5] = [0xE8, 1, 2, 3, 4];
const REPLACED: [u8; 5] = [0xE9, 5, 6, 7, 8];
const DLL_PROCESS_ATTACH: u32 = 1;
const ASKS_FOR_THE_FRONT: usize = 0x4FF8;
const RAW: u32 = size_of::<RAWINPUTDEVICE>() as u32;
const BY_THE_GAME: u32 = 0x100;
const BY_US: u32 = 0x200;

static TITLES_IMPORTS: AtomicUsize = AtomicUsize::new(0);
static READS_THE_MOUSE: AtomicUsize = AtomicUsize::new(0);

extern "system" fn answered<const WHO: u32>(call: u32) -> u32 {
    WHO | call
}

unsafe fn imported(base: usize, wanted: &CStr) -> usize {
    let word = |at: usize| unsafe { (at as *const u32).read_unaligned() as usize };
    let long = |at: usize| unsafe { (at as *const usize).read_unaligned() };
    let mut library = base + TITLES_IMPORTS.load(Ordering::Relaxed);
    while word(library + 12) != 0 {
        let (mut name, mut bound) = (base + word(library), base + word(library + 16));
        while long(name) != 0 {
            if unsafe { CStr::from_ptr((base + long(name) + 2) as *const _) } == wanted {
                return long(bound);
            }
            (name, bound) = (name + 8, bound + 8);
        }
        library += 20;
    }
    0
}

fn reads_the_mouse() -> usize {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let none = std::ptr::null_mut();
        let window =
            wm::CreateWindowExW(0, w!("Static"), std::ptr::null(), 0, 0, 0, 0, 0, wm::HWND_MESSAGE, none, none, none);
        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        assert_ne!(RegisterRawInputDevices(&mouse, 1, RAW), 0);
        tell.send(window as usize).unwrap();
        let mut message = std::mem::zeroed();
        while wm::GetMessageW(&mut message, window, 0, 0) > 0 {}
    });
    told.recv().unwrap()
}

fn mouse_read_by() -> usize {
    let (mut devices, mut count) = ([RAWINPUTDEVICE::default(); 4], 4);
    let read = unsafe { GetRegisteredRawInputDevices(devices.as_mut_ptr(), &mut count, RAW) };
    assert!(read <= 1, "one reader of the mouse");
    devices[0].hwndTarget as usize
}

fn asked_of_windows() -> usize {
    unsafe { GetProcAddress(GetModuleHandleW(w!("user32.dll")), s!("GetForegroundWindow")) }.unwrap() as usize
}

unsafe fn titles_lock(title: usize) -> [u8; 10] {
    unsafe { ((title + LOCK) as *const [u8; 10]).read_unaligned() }
}

unsafe fn put_the_titles_loops(title: usize) {
    let fixes = coroq_game::hooks::find_build_hooks(BUILD).unwrap().spin_fixes.unwrap();
    let lock = fixes.critical_lock;
    let next = (lock.rva + lock.entry.len(), fixes.critical_lock_next);
    let entries = [lock, fixes.mpmc_pop, fixes.frameheap_alloc].map(|function| (function.rva, function.entry));
    for (at, code) in entries.into_iter().chain([next]) {
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), (title + at) as *mut u8, code.len()) };
    }
}

extern "system" fn stand_in_main(its: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    let title = coroq_hle::modules::system::kernel::GetModuleHandleW(std::ptr::null()) as usize;
    unsafe {
        let header = title + ((title + 0x3C) as *const u32).read_unaligned() as usize;
        let field = |at: usize| ((header + at) as *const u32).read_unaligned();
        assert_eq!([field(8), field(0x50)], [STAMP, SIZE]);
        assert_eq!(titles_lock(title), COMPARED);
        for at in SITES {
            let code = (title + at) as *mut [u8; 5];
            assert_eq!(code.read_unaligned(), TITLES_OWN, "title+{at:#x}");
            code.write_unaligned(REPLACED);
        }
        let name: extern "system" fn(usize, *mut u16, u32) -> u32 = std::mem::transmute(imported(title, c"GetModuleFileNameW"));
        let mut path = [0; 520];
        let length = name(0, path.as_mut_ptr(), 520) as usize;
        let folder = PathBuf::from(String::from_utf16_lossy(&path[..length])).with_file_name("truekeys-status.txt");
        std::fs::write(folder, "version 0.6.2\nloads 1\nproblems 0\n").unwrap();
        ((its as usize + ASKS_FOR_THE_FRONT) as *mut usize).write(asked_of_windows());
    }
    READS_THE_MOUSE.store(reads_the_mouse(), Ordering::Relaxed);
    1
}

struct Tests(HleResolver);

impl ImportResolver for Tests {
    fn resolve(&self, dll: &str, symbol: &ImportRef) -> Resolution {
        let address = match symbol.to_string().as_str() {
            _ if dll != OURS => return self.0.resolve(dll, symbol),
            "answered" => answered::<BY_THE_GAME> as *const () as usize,
            "stand_in_main" => stand_in_main as *const () as usize,
            _ => return Resolution::Missing,
        };
        Resolution::Found { address, provenance: Provenance::Host }
    }
}

fn game_loader() -> Vec<u8> {
    let exports = CALLS.map(|call| (call, "answered"));
    let imports: &[(&str, &[&str])] = &[(OURS, &["answered"])];
    Made { library: true, stamp: 1, size: 0, name: LOADER, imports, exports: &exports, entry: "", text: "" }.file()
}

fn stand_in() -> Vec<u8> {
    let mut exports = CALLS.map(|call| (call, call)).to_vec();
    exports.push(("truekeys_dll_main", "stand_in_main"));
    Made {
        library: true,
        stamp: 2,
        size: 0,
        name: LOADER,
        imports: &[(GAME_LOADER, &CALLS), (MODULES, &["GetModuleHandleW"]), (OURS, &["stand_in_main"])],
        exports: &exports,
        entry: "stand_in_main",
        text: "truekeys-runtime 0.6.2 started, image at ",
    }
    .file()
}

fn title() -> Vec<u8> {
    let imports: &[(&str, &[&str])] = &[(LOADER, &CALLS), (MODULES, &["GetModuleHandleW", "GetModuleFileNameW"])];
    Made { library: false, stamp: STAMP, size: SIZE, name: "", imports, exports: &[], entry: "", text: "" }.file()
}

fn answers(image: &LoadedImage) -> Vec<u32> {
    let call = |(at, name): (usize, &&str)| {
        let (_, bound) = image.bound_import(FFX_DLL, name).unwrap();
        let call: extern "system" fn(u32) -> u32 = unsafe { std::mem::transmute(bound) };
        call(at as u32)
    };
    CALLS.iter().enumerate().map(call).collect()
}

struct Case {
    name: &'static str,
    variables: &'static [(&'static str, &'static str)],
    installed: bool,
    game_loader_kept: bool,
    runs: bool,
    our_mouse: bool,
}

const CASES: [Case; 5] = [
    Case { name: "installed", variables: &[], installed: true, game_loader_kept: true, runs: true, our_mouse: false },
    Case {
        name: "installed-and-ours-chosen",
        variables: &[("COROQ_TRUEKEYS", "0")],
        installed: true,
        game_loader_kept: true,
        runs: false,
        our_mouse: true,
    },
    Case {
        name: "installed-in-a-benchmark",
        variables: &[("BENCHMARK_RUN_DIR", "here")],
        installed: true,
        game_loader_kept: true,
        runs: false,
        our_mouse: false,
    },
    Case {
        name: "installed-without-the-games-loader",
        variables: &[],
        installed: true,
        game_loader_kept: false,
        runs: true,
        our_mouse: false,
    },
    Case { name: "removed", variables: &[], installed: false, game_loader_kept: false, runs: false, our_mouse: true },
];

fn started(case: &Case, folder: &Path) {
    let game = folder.join("game");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::write(game.join(LOADER), if case.installed { stand_in() } else { game_loader() }).unwrap();
    if case.game_loader_kept {
        std::fs::write(game.join(GAME_LOADER), game_loader()).unwrap();
    }
    let file = title();
    TITLES_IMPORTS.store(u32::from_le_bytes(file[0xD0..0xD4].try_into().unwrap()) as usize, Ordering::Relaxed);
    let images = folder.join("images");
    let image = load(store(prepare(&file).unwrap(), &images).unwrap()).unwrap();
    for at in SITES {
        unsafe { ((image.base() + at) as *mut [u8; 5]).write_unaligned(TITLES_OWN) };
    }
    unsafe { put_the_titles_loops(image.base()) };
    coroq_hle::runtime::set_main_image(image.base());
    coroq_hle::runtime::set_image_path(image.base(), &game.join("game.exe"));

    truekeys::start(&game);
    let wanted = |dll: &str| super::title_dll(&HostPolicy::default(), dll);
    let dlls = load_title_dlls(image.info(), &|name| truekeys::file_in(&game, name), &images, &wanted).unwrap();
    dlls.iter().for_each(|(name, dll)| truekeys::mapped(name, dll));
    let names: Vec<&str> = dlls.iter().map(|(name, _)| name.as_str()).collect();
    let both = case.runs && case.game_loader_kept;
    assert_eq!(names, if both { vec![GAME_LOADER, LOADER] } else { vec![LOADER] });
    let providers = WithTitleDlls { inner: &Tests(HleResolver::new(HostPolicy::default())), dlls: &dlls };
    for (_, dll) in dlls.iter().chain([&(String::new(), image.clone())]) {
        let missing = dll.bind_imports(&providers, UnimplementedPolicy::ReturnZero).unwrap().missing;
        let alone = case.runs && !case.game_loader_kept && dll.base() != image.base();
        assert_eq!(missing.len(), if alone { CALLS.len() } else { 0 }, "{missing:?}");
    }
    crate::hooks::spin_fixes::install(BUILD, image.base());
    for (_, dll) in &dlls {
        unsafe { dll.attach() }.unwrap();
    }
    assert_eq!(unsafe { titles_lock(image.base()) } == COMPARED, case.runs, "the title's lock");

    assert_eq!((truekeys::in_charge(), mouse::enabled()), (case.runs, case.our_mouse));
    let sites = SITES.map(|at| unsafe { ((image.base() + at) as *const [u8; 5]).read_unaligned() });
    assert_eq!(sites, [if case.runs { REPLACED } else { TITLES_OWN }; SITES.len()]);
    assert_eq!(game.join("truekeys-status.txt").exists(), case.runs);
    if !case.our_mouse {
        mouse::install("", image.base());
        assert_eq!(mouse_read_by(), READS_THE_MOUSE.load(Ordering::Relaxed));
    }
    truekeys::poll();
    if case.runs {
        let asks = unsafe { ((dlls.last().unwrap().1.base() + ASKS_FOR_THE_FRONT) as *const usize).read() };
        assert_ne!(asks, asked_of_windows());
        let front: extern "system" fn() -> usize = unsafe { std::mem::transmute(asks) };
        assert_eq!(front(), 0, "the window in front is not the game's");
    }

    let served = if case.runs && !case.game_loader_kept { [0; 5] } else { [0, 1, 2, 3, 4].map(|call| BY_THE_GAME | call) };
    assert_eq!(answers(&image), served, "the console's own FidelityFX");
    let taken: Vec<_> = CALLS[1..].iter().map(|call| (*call, answered::<BY_US> as *const () as usize)).collect();
    take_upscaler_calls(&image, &taken).unwrap();
    let ours = [served[0], BY_US | 1, BY_US | 2, BY_US | 3, BY_US | 4];
    assert_eq!(answers(&image), ours, "DLSS, FSR or XeSS");
}

#[test]
fn a_stand_in_of_ours_takes_its_place_and_the_games_calls_still_arrive() {
    if let Ok(name) = std::env::var(CHILD) {
        let folder = std::env::temp_dir().join(format!("coroq-truekeys-{}", std::process::id()));
        return started(CASES.iter().find(|case| case.name == name).unwrap(), &folder);
    }
    for case in &CASES {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", std::thread::current().name().unwrap()]).env_remove("COROQ_TRUEKEYS");
        command.envs(case.variables.iter().copied()).env("COROQ_MOUSE", "1").env(CHILD, case.name);
        let child = command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let folder = std::env::temp_dir().join(format!("coroq-truekeys-{}", child.id()));
        let done = child.wait_with_output().unwrap();
        let _ = std::fs::remove_dir_all(folder);
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && said.contains("1 passed"), "{}: {done:?}", case.name);
    }
}
