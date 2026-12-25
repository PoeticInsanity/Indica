// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use super::{KeyState, MENU_HELD, PadState, harness, lock};

mod front;
#[cfg(test)]
pub(crate) use front::set_quiet;

const LOADER: &str = "amd_fidelityfx_loader_xbox.dll";
const GAME_LOADER: &str = "amd_fidelityfx_loader_xbox_original.dll";
const ENTRY: &str = "truekeys_dll_main";
const SAID: &[u8] = b"truekeys-runtime ";
const STATUS: &str = "truekeys-status.txt";
const SWITCH: &str = "COROQ_TRUEKEYS";
const LARGEST: u64 = 64 << 20;
const LONGEST_VERSION: usize = 24;
const LOOK: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(60);
const F11: u8 = 0x7A;
const CTRL: [u8; 3] = [0x11, 0xA2, 0xA3];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    version: Option<String>,
    game_loader: bool,
}

struct Seen {
    loaded: bool,
    status: PathBuf,
    since: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Phase {
    Aside,
    Expected,
    Running,
    Silent,
}

static SEEN: OnceLock<Seen> = OnceLock::new();
static PHASE: AtomicU8 = AtomicU8::new(Phase::Aside as u8);

fn version_at(text: &[u8]) -> Option<String> {
    let part = |b: &u8| b.is_ascii_alphanumeric() || b".+-".contains(b);
    let length = text.iter().take_while(|b| part(b)).count();
    let version = text.first().is_some_and(u8::is_ascii_digit) && length <= LONGEST_VERSION;
    version.then(|| String::from_utf8_lossy(&text[..length]).into_owned())
}

fn version_in(dll: &[u8]) -> Option<String> {
    let mut said = dll.windows(SAID.len()).enumerate().filter(|(_, text)| *text == SAID);
    said.find_map(|(at, _)| version_at(&dll[at + SAID.len()..]))
}

fn version_of(status: &str) -> Option<String> {
    status.lines().find_map(|line| version_at(line.strip_prefix("version ")?.as_bytes()))
}

fn look(title_dir: &Path) -> Option<Found> {
    let file = title_dir.join(LOADER);
    if std::fs::metadata(&file).ok()?.len() > LARGEST {
        return None;
    }
    let dll = std::fs::read(&file).ok()?;
    let exports = coroq_image::Image::parse(&dll).ok()?.exports;
    exports.iter().find(|export| export.name.as_deref() == Some(ENTRY))?;
    let status = || std::fs::read_to_string(title_dir.join(STATUS)).ok();
    Some(Found {
        version: version_in(&dll).or_else(|| version_of(&status()?)),
        game_loader: title_dir.join(GAME_LOADER).is_file(),
    })
}

fn wanted_by(value: Option<&str>) -> bool {
    let value = value.map(|v| v.trim().to_ascii_lowercase());
    !matches!(value.as_deref(), Some("0" | "off" | "false" | "coroq"))
}

pub fn start(title_dir: &Path) {
    let Some(found) = look(title_dir) else { return };
    let wanted = wanted_by(std::env::var(SWITCH).ok().as_deref());
    let loaded = wanted && !harness::real_input_kept();
    let version = found.version.as_deref().unwrap_or("unknown");
    if loaded {
        tracing::info!(
            version,
            "truekeys: found in the game's folder and loaded in place of the FidelityFX loader, whose calls it hands \
             on: it has the keyboard and the mouse; our keyboard, our mouse and our key pictures are set aside \
             ({SWITCH}=0: ours)"
        );
    } else {
        tracing::info!(
            version,
            "truekeys: found in the game's folder and not loaded ({}): the game's own FidelityFX loader takes its \
             place; the keyboard and the mouse are ours",
            if wanted { "this run ignores the player's keys".to_owned() } else { format!("{SWITCH}=0") }
        );
    }
    if !found.game_loader {
        tracing::warn!(
            "truekeys: the game's own FidelityFX loader is not in the game's folder under the name TrueKeys gives it, \
             {GAME_LOADER}: the title's own FSR cannot run"
        );
    }
    let seen = Seen { loaded, status: title_dir.join(STATUS), since: SystemTime::now() };
    if SEEN.set(seen).is_ok() && loaded {
        PHASE.store(Phase::Expected as u8, Ordering::Release);
    }
}

pub fn file_in(title_dir: &Path, name: &str) -> PathBuf {
    let replaced = SEEN.get().is_some_and(|seen| !seen.loaded);
    title_dir.join(file_of(name, replaced))
}

fn file_of(name: &str, replaced: bool) -> &str {
    if replaced && name.eq_ignore_ascii_case(LOADER) { GAME_LOADER } else { name }
}

pub fn mapped(name: &str, dll: &coroq_loader::LoadedImage) {
    if in_charge() && name.eq_ignore_ascii_case(LOADER) {
        front::mapped(dll);
    }
}

#[cfg(any(test, feature = "overlay-shot"))]
thread_local! {
    static SHOWN: std::cell::Cell<Option<Phase>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "overlay-shot"))]
pub(crate) fn found_as(phase: Option<Phase>) {
    SHOWN.set(phase);
}

pub(crate) fn found() -> bool {
    #[cfg(any(test, feature = "overlay-shot"))]
    if SHOWN.get().is_some() {
        return true;
    }
    SEEN.get().is_some()
}

fn phase() -> Phase {
    #[cfg(any(test, feature = "overlay-shot"))]
    if let Some(phase) = SHOWN.get() {
        return phase;
    }
    match PHASE.load(Ordering::Acquire) {
        1 => Phase::Expected,
        2 => Phase::Running,
        3 => Phase::Silent,
        _ => Phase::Aside,
    }
}

pub fn in_charge() -> bool {
    phase() != Phase::Aside
}

pub(super) fn running() -> bool {
    phase() == Phase::Running
}

pub(crate) fn has_the_keys() -> bool {
    matches!(phase(), Phase::Expected | Phase::Running)
}

pub(crate) fn silent() -> bool {
    phase() == Phase::Silent
}

struct Watch {
    since: Instant,
    looked: Option<Instant>,
}

impl Watch {
    fn over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= PATIENCE
    }

    fn next(&mut self, phase: Phase, now: Instant, lives: impl FnOnce() -> bool) -> Phase {
        if !matches!(phase, Phase::Expected | Phase::Silent)
            || self.looked.is_some_and(|at| now.saturating_duration_since(at) < LOOK)
        {
            return phase;
        }
        self.looked = Some(now);
        if lives() {
            self.since = now;
            Phase::Running
        } else if self.over(now) {
            Phase::Silent
        } else {
            phase
        }
    }
}

fn wrote(status: &Path, since: SystemTime) -> bool {
    std::fs::metadata(status).and_then(|file| file.modified()).is_ok_and(|at| at >= since)
}

pub fn poll() {
    static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
    let before = phase();
    let Some(seen) = SEEN.get().filter(|_| before != Phase::Aside) else { return };
    let up = MENU_HELD.load(Ordering::Relaxed) || coroq_gpu::overlay::screen_up();
    let now = Instant::now();
    let mut watch = lock(&WATCH);
    let watch = watch.get_or_insert_with(|| Watch { since: now, looked: None });
    if up {
        watch.since = now;
    }
    front::poll(up, !watch.over(now));
    let after = watch.next(before, now, || front::answered() || wrote(&seen.status, seen.since));
    if after == Phase::Running && watch.over(now) {
        front::never_asked();
    }
    if after == before {
        return;
    }
    PHASE.store(after as u8, Ordering::Release);
    if after == Phase::Running {
        tracing::info!("truekeys: running: the title's keyboard and mouse are its own from now on");
    } else {
        tracing::warn!(
            "truekeys: loaded, and no sign of it after {} s: our keyboard and our mouse serve until it runs",
            PATIENCE.as_secs()
        );
    }
}

pub(super) fn any_key(keys: &[KeyState]) -> PadState {
    let buttons = keys.iter().fold(0, |all, key| all | 1 << (key.virtual_key & 0x0F));
    PadState { buttons, ..PadState::default() }
}

pub(super) fn keep_f11(keys: &mut Vec<KeyState>) {
    if in_charge() {
        without_f11(keys);
    }
}

pub(crate) fn wheel_is_ours(message: u32) -> bool {
    message == windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL && front::quiet()
}

pub(crate) fn ctrl_f11(message: u32, wparam: usize) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    message == windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN
        && wparam == usize::from(F11)
        && in_charge()
        && unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0
}

fn without_f11(keys: &mut Vec<KeyState>) {
    if !keys.iter().any(|key| CTRL.contains(&key.virtual_key)) {
        keys.retain(|key| key.virtual_key != F11);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Bindings, FALLBACK, Hub, KEYBOARD, Rumbler, Source, State, Value, mouse};
    use super::*;

    const W: u8 = b'W';

    struct Nothing;

    impl Source for Nothing {
        fn pad(&mut self, _: usize) -> Option<PadState> {
            None
        }
        fn keys(&mut self) -> Vec<KeyState> {
            Vec::new()
        }
        fn rumbler(&self) -> Rumbler {
            Box::new(|_, _, _| {})
        }
    }

    fn held(keys: &[u8]) -> Vec<KeyState> {
        keys.iter().map(|&virtual_key| KeyState { virtual_key, ..Default::default() }).collect()
    }

    fn during<T>(phase: Phase, work: impl FnOnce() -> T) -> T {
        found_as(Some(phase));
        let done = work();
        found_as(None);
        done
    }

    fn stand_in(state: &State) -> Option<PadState> {
        let slot = &state.slots[FALLBACK];
        match slot.history.back().filter(|_| slot.connected).map(|reading| &reading.value) {
            Some(Value::Pad(pad)) => Some(*pad),
            _ => None,
        }
    }

    fn keyboard(state: &State) -> Vec<u8> {
        match state.slots[KEYBOARD].history.back().map(|reading| &reading.value) {
            Some(Value::Keys(keys)) => keys.iter().map(|key| key.virtual_key).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_version_is_read_in_the_dll_then_in_the_status_file() {
        let dll = b"\0truekeys-runtime \0..truekeys-runtime 0.6.2 started, image at \0";
        assert_eq!(version_in(dll).as_deref(), Some("0.6.2"));
        assert_eq!(version_in(b"truekeys-runtime 1.0.0-rc.1+b7"), Some("1.0.0-rc.1+b7".to_owned()));
        assert_eq!(version_in(b"truekeys-runtime {} started"), None);
        assert_eq!(version_at(&[b'1'; LONGEST_VERSION + 1]), None);
        assert_eq!(version_of("# truekeys status\nversion 0.7.0\nnote 9 keys\n").as_deref(), Some("0.7.0"));
        assert_eq!(version_of("loads 3\n"), None);
    }

    #[test]
    fn it_has_the_keys_unless_the_player_gives_them_to_us() {
        assert!([None, Some(""), Some("1"), Some("auto"), Some("TrueKeys")].into_iter().all(wanted_by));
        assert!([Some("0"), Some(" off"), Some("Coroq"), Some("false")].into_iter().all(|v| !wanted_by(v)));
    }

    #[test]
    fn the_games_own_loader_is_read_in_its_place_when_it_is_not_loaded() {
        assert_eq!(file_of(LOADER, false), LOADER);
        assert_eq!(file_of("AMD_FidelityFX_loader_xbox.dll", true), GAME_LOADER);
        assert_eq!([file_of(GAME_LOADER, true), file_of("other.dll", true)], [GAME_LOADER, "other.dll"]);
        assert_eq!(file_in(Path::new("game"), LOADER), Path::new("game").join(LOADER));
    }

    #[test]
    fn our_keys_and_mouse_come_back_when_it_gives_no_sign() {
        let began = Instant::now();
        let mut watch = Watch { since: began, looked: None };
        let ms = |ms| began + Duration::from_millis(ms);
        let mut at = |phase, now, lives| watch.next(phase, ms(now), || lives);
        assert_eq!(at(Phase::Expected, 0, false), Phase::Expected);
        assert_eq!(at(Phase::Expected, 499, true), Phase::Expected, "two looks a second at most");
        assert_eq!(at(Phase::Expected, 59_999, false), Phase::Expected);
        assert_eq!(at(Phase::Expected, 60_500, false), Phase::Silent);
        assert_eq!(at(Phase::Silent, 61_000, true), Phase::Running);
        assert_eq!(at(Phase::Running, 99_000, false), Phase::Running);
        assert_eq!(at(Phase::Aside, 99_000, true), Phase::Aside);
        assert!(!watch.over(ms(120_999)) && watch.over(ms(121_000)), "a minute from its sign of life");
    }

    #[test]
    fn a_status_file_of_another_session_is_no_sign() {
        let file = std::env::temp_dir().join(format!("coroq-truekeys-status-{}", std::process::id()));
        let before = SystemTime::now() - Duration::from_secs(5);
        assert!(!wrote(&file, before));
        std::fs::write(&file, "version 0.6.2\n").unwrap();
        assert!(wrote(&file, before) && !wrote(&file, SystemTime::now() + Duration::from_secs(5)));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn f11_stays_ours_and_goes_to_it_with_ctrl() {
        let left = |keys: &[u8]| {
            let mut keys = held(keys);
            keep_f11(&mut keys);
            keys.iter().map(|key| key.virtual_key).collect::<Vec<_>>()
        };
        assert_eq!(left(&[W, F11]), [W, F11]);
        during(Phase::Running, || {
            assert_eq!(left(&[W, F11]), [W]);
            assert_eq!(left(&[0xA2, F11]), [0xA2, F11]);
        });
    }

    #[test]
    fn the_title_gets_the_keys_and_a_pad_at_rest_while_it_runs() {
        let hub = Hub::new(Box::new(Nothing));
        let mut ms = 0;
        let mut poll = |pad: Option<PadState>, keys: &[u8]| {
            ms += 8;
            let clicked = PadState { right_trigger: 1.0, ..PadState::default() };
            let mut state = hub.state();
            state.poll(&hub.devices, [pad, None, None, None], held(keys), Bindings::default, || clicked, ms * 1000);
            (stand_in(&state), keyboard(&state))
        };
        let rest = Some(PadState::default());
        during(Phase::Running, || {
            assert_eq!(poll(None, &[]), (rest, Vec::new()));
            assert_eq!(poll(None, &[W, 0x01]), (rest, vec![W]));
            assert_eq!(poll(rest, &[W]), (None, vec![W]), "a controller is there");
            assert_eq!(poll(None, &[]), (None, Vec::new()));
            assert_eq!(poll(None, &[W]), (rest, vec![W]), "any key of its own brings the stand-in back");
            assert_eq!(poll(None, &[]), (rest, Vec::new()));
        });
        for phase in [Phase::Aside, Phase::Expected, Phase::Silent] {
            let (pad, keys) = during(phase, || poll(None, &[W]));
            assert_eq!((pad.map(|pad| (pad.left_y, pad.right_trigger)), keys), (Some((1.0, 1.0)), vec![W]), "{phase:?}");
        }
    }

    #[test]
    fn our_mouse_waits_for_it_and_comes_back_without_it() {
        let on = |phase| during(phase, mouse::enabled);
        assert!(on(Phase::Aside) && on(Phase::Silent));
        assert!(!on(Phase::Expected) && !on(Phase::Running));
    }
}
