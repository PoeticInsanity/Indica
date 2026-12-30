// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

pub(in crate::host) const THERE: &str = "COROQ_TEST_TRIAL";
const PLACE: &str = "COROQ_TEST_TRIAL_PLACE";

static STARTED: AtomicU32 = AtomicU32::new(0);

pub(in crate::host) fn trials_started() -> u32 {
    STARTED.load(Ordering::Relaxed)
}

fn there() -> String {
    std::env::var(THERE).unwrap_or_default()
}

pub(super) fn its_process(place: &Place) -> io::Result<Command> {
    assert!(!place.seen, "no window is shown in a test");
    if there() == "absent" {
        return Err(io::ErrorKind::NotFound.into());
    }
    STARTED.fetch_add(1, Ordering::Relaxed);
    let software = std::env::var_os("COROQ_ADAPTER").is_none();
    let mut command = a_process_for(module_path!(), "a_trial_is_played_in_a_process_of_its_own", software);
    command.env(PLACE, place.words().join(" "));
    Ok(command)
}

pub(super) fn limit_for_test() -> Option<Duration> {
    (there() == "silent").then_some(Duration::from_secs(2))
}

pub(super) fn instead(device: &ID3D12Device, image: u64) -> Option<windows::core::HRESULT> {
    if image != 3 {
        return None;
    }
    match there().as_str() {
        "refuses" => return Some(DXGI_ERROR_ACCESS_DENIED),
        "no memory" => return Some(E_OUTOFMEMORY),
        "loses" => unsafe { device.cast::<ID3D12Device5>().expect("a device that can be removed").RemoveDevice() },
        "silent" => std::thread::sleep(LIMIT * 6),
        "ends" => std::process::exit(0),
        _ => {}
    }
    None
}

#[test]
fn what_is_asked_and_answered_is_read_as_it_was_written() {
    for (high, low, seen) in [(0, 0x1_2abc, true), (-1, u32::MAX, false)] {
        let place = Place { card: LUID { LowPart: low, HighPart: high }, area: [-1920, 0, 1920, 1080], seen };
        assert_eq!(Place::read(place.words().into_iter()), Some(place));
        assert_eq!(place.stages(), [[-1440, 270, 960, 540], [-1920, 0, 1920, 1080]]);
        assert_eq!(Place::read(place.words().into_iter().skip(1)), None);
    }
    assert_eq!(Place::read(["0", "1", "0", "0", "0", "1080", "1"].map(str::to_owned).into_iter()), None);
    for answer in [Answer::Took, Answer::Refused, Answer::NotTried].map(|of| of("0x887a002b, said Windows".to_owned())) {
        assert_eq!(Answer::read(&format!("before\ntest a ... {}\r\nafter", answer.line())), Some(answer));
    }
    assert_eq!(["", "other screen: perhaps", "took, 8"].map(Answer::read), [None, None, None]);
}

#[test]
fn a_card_lost_before_the_first_image_is_a_refusal() {
    let answers = |code: windows::core::HRESULT| before_the_first_image(&windows::core::Error::from(code));
    for refused in [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_INVALID_CALL, DXGI_ERROR_ACCESS_DENIED] {
        assert!(matches!(answers(refused), Answer::Refused(_)), "not tried again at each start: {refused:?}");
    }
    let not_the_screen = windows::core::HRESULT(0x887e_0003_u32 as i32);
    for elsewhere in [E_OUTOFMEMORY, DXGI_ERROR_NOT_FOUND, not_the_screen] {
        assert!(matches!(answers(elsewhere), Answer::NotTried(_)), "nothing of the screen was asked: {elsewhere:?}");
    }
}

#[test]
fn an_image_nobody_sees_or_with_no_memory_for_it_is_not_an_answer() {
    assert!(nobody_sees(DXGI_STATUS_OCCLUDED, true), "a screen that is off or locked");
    assert!(!nobody_sees(DXGI_STATUS_OCCLUDED, false) && !nobody_sees(windows::core::HRESULT(0), true));
    let answers = |code: windows::core::HRESULT| stopped_by(&windows::core::Error::from(code), String::new());
    assert!(matches!(answers(E_OUTOFMEMORY), Answer::NotTried(_)));
    for refused in [DXGI_ERROR_ACCESS_DENIED, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_INVALID_CALL] {
        assert!(matches!(answers(refused), Answer::Refused(_)), "{refused:?}");
    }
}

#[test]
fn a_process_windows_cannot_end_does_not_hold_the_game() {
    use windows_sys::Win32::System::Diagnostics::Debug::{DebugActiveProcess, DebugActiveProcessStop};
    let mut ping = Command::new("ping.exe");
    ping.args(["-n", "30", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let child = ping.spawn().expect("a process");
    let number = child.id();
    assert_ne!(unsafe { DebugActiveProcess(number) }, 0, "held as a driver that does not answer holds it");
    let (tells, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tells.send(watched(child, Duration::from_millis(100))));
    let answer = told.recv_timeout(Duration::from_secs(5));
    assert_ne!(unsafe { DebugActiveProcessStop(number) }, 0);
    assert!(matches!(&answer, Ok(Answer::Refused(why)) if why.starts_with("no answer in")), "{answer:?}");
}

#[test]
fn a_trial_is_played_in_a_process_of_its_own() {
    if is_the_child() {
        let words = std::env::var(PLACE).expect("a place");
        plays(words.split(' ').map(str::to_owned));
        return;
    }
    let place = Place { card: LUID::default(), area: [0, 0, 320, 180], seen: false };
    let output = its_process(&place).expect("a process").output().expect("its end");
    let told = String::from_utf8_lossy(&output.stdout);
    let answer = Answer::read(&told);
    println!("{answer:?}");
    let took = matches!(&answer, Some(Answer::Took(said)) if said.starts_with("8 images, "));
    assert!(took, "{told}\n{}", String::from_utf8_lossy(&output.stderr));
}
