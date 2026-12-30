// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
use crate::host::Host;

const PC: &str = "coroq 1.6.0, driver 32.0.101.9261";
const SPANS: [[u32; 3]; 3] = [[5, 1, 1], [0, 2, 40], [8, 30, 32]];

#[test]
fn an_arc_takes_the_picture_at_once_the_others_in_small_pieces_and_after_a_loss_nobody_does() {
    for (vendor, at_once) in [(AMD, false), (INTEL, true), (NVIDIA, false), (0x1414, false)] {
        assert_eq!(whole(None, vendor), at_once, "{vendor:#06x}");
        assert!(whole(Some(" 1 "), vendor) && !whole(Some("0"), vendor), "{vendor:#06x}");
    }
    assert_eq!([form_of(None, true), form_of(None, false)], [Form::Whole, Form::Pieces]);
    for lost in [Lost::SessionBefore, Lost::Looking] {
        assert_eq!([true, false].map(|whole| form_of(Some(lost), whole)), [Form::None; 2], "{lost:?}");
    }
    assert!(stops(None) && stops(Some("1")) && !stops(Some(" 0 ")));
}

#[test]
fn the_small_pieces_are_those_of_before_and_the_whole_picture_is_one() {
    let points = (0..16).map(|i| [100 * i, i, 1]);
    let rows = (0..64).map(|r| [0, 20 * r, 2560]);
    let spans = Vec::from_iter(points.chain(rows));
    let small = pieces(Form::Pieces, [2560, 1440], 4, &spans);
    let expected = |i: u64| if i < 16 { (512 * i, 512) } else { (8192 + 10240 * (i - 16), 10240) };
    assert_eq!(small.len(), 80);
    for (i, (piece, [x, y, width])) in small.iter().zip(spans.iter().copied()).enumerate() {
        assert_eq!((piece.offset, piece.pitch), expected(i as u64));
        assert_eq!((piece.at, piece.size), ([x, y], [width, 1]));
    }
    for (width, texel, pitch) in [(2560, 4, 10240), (1366, 4, 5632), (3440, 8, 27648)] {
        let whole = Piece { offset: 0, pitch, at: [0; 2], size: [width, 1440] };
        assert_eq!(pieces(Form::Whole, [width, 1440], texel, &spans), [whole]);
    }
    assert!(pieces(Form::None, [2560, 1440], 4, &spans).is_empty());
}

#[test]
fn the_mark_of_a_loss_holds_for_one_version_with_one_driver() {
    let dir = std::env::temp_dir().join(format!("coroq-picture-looks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    assert!(!left(&dir, || unreachable!("nothing was lost: the driver is not asked")));
    leave(&dir, PC).expect("a mark");
    assert!(left(&dir, || PC) && left(&dir, || PC), "each session from then on");
    for other in ["coroq 1.6.1, driver 32.0.101.9261", "coroq 1.6.0, driver 32.0.101.926", "coroq 1.6.0, driver unknown"] {
        leave(&dir, PC).expect("a mark");
        assert!(!left(&dir, || other) && !dir.join(MARK).exists(), "{other} starts anew");
    }
    std::fs::remove_dir(&dir).expect("nothing left in the folder");
}

fn picture(host: &Host) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: 40,
        Height: 32,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_SOURCE, None, &mut made)
            .expect("a picture");
    }
    made.expect("a picture")
}

fn looks_once(host: &Host, form: Form) -> Option<Taken> {
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let picture = picture(host);
    let list = host.new_list().expect("a list");
    let taken = take(form, &host.device, &list.list, &picture, &SPANS, &KEPT);
    list.close();
    host.execute(&[&list]);
    taken
}

#[test]
fn a_whole_picture_waits_for_its_buffer_and_each_piece_starts_where_it_stands() {
    const NAME: &str = "a_whole_picture_waits_for_its_buffer_and_each_piece_starts_where_it_stands";
    if !is_the_child() {
        of_cards(&that_are(|card| card.word == "b580"), module_path!(), NAME, &[]);
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    assert_eq!(form(), Form::Whole);
    assert!(looks_once(host, Form::None).is_none());
    assert!(looks_once(host, Form::Whole).is_none(), "a buffer made at this very moment");
    std::thread::sleep(2 * REST);
    let whole = looks_once(host, Form::Whole).expect("a look");
    assert_eq!(whole.starts, SPANS.map(|[x, y, _]| (256 * y + 4 * x) as usize));
    assert_eq!((whole.size, whole.read(<[u8]>::len)), (256 * 32, Some(256 * 32)));
    let small = looks_once(host, Form::Pieces).expect("a look at once");
    assert_eq!((small.starts, small.size), (vec![0, 512, 1024], 1536));
}

const LOOKS: &str = "COROQ_TEST_LOOKS";
const LOSES: &str = "COROQ_TEST_LOSES_THE_CARD";
const EXPECTED: &str = "COROQ_TEST_EXPECTED";

fn a_session() {
    let asked = |what| std::env::var_os(what).is_some();
    coroq_base::logging::init_session().expect("a log");
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    assert_eq!(format!("{:?}", form()), std::env::var(EXPECTED).expect("a form"));
    if asked(LOOKS) {
        looks_once(host, Form::Pieces).expect("a look");
    }
    if asked(LOSES) {
        assert!(crate::host::remove_device_for_test());
        crate::host::log_removal_context();
    }
    crate::diag::unclean_end::clean_exit();
    coroq_base::logging::shutdown();
    coroq_base::logging::flush();
}

#[test]
fn the_start_after_a_lost_card_takes_no_look_and_after_a_loss_by_one_none_does() {
    const NAME: &str = "the_start_after_a_lost_card_takes_no_look_and_after_a_loss_by_one_none_does";
    if is_the_child() {
        return a_session();
    }
    for (card, usual) in [("b580", "Whole"), ("rtx5080", "Pieces"), ("rx7900xtx", "Pieces")] {
        let dir = std::env::temp_dir().join(format!("coroq-picture-looks-{card}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let mark = dir.join(MARK);
        let play = |expected: &str, set: &[(&str, &str)]| {
            let set = [&[("COROQ_LOG_DIR", dir.to_str().expect("a path")), ("COROQ_ALIAS_SHARE", "0"), (EXPECTED, expected)], set].concat();
            of_cards(&that_are(|sheet| sheet.word == card), module_path!(), NAME, &set);
        };
        play(usual, &[(LOOKS, "1")]);
        play(usual, &[(LOSES, "1")]);
        assert!(!mark.exists(), "{card}: a card lost while nobody looked");
        play("None", &[]);
        play(usual, &[(LOOKS, "1"), (LOSES, "1")]);
        let pc = std::fs::read_to_string(&mark).expect("the mark of a loss by a look");
        assert!(pc.starts_with(concat!("coroq ", env!("CARGO_PKG_VERSION"), ", driver ")) && !pc.contains("unknown"), "{pc}");
        for _ in 0..3 {
            play("None", &[]);
        }
        play(usual, &[(STOP, "0")]);
        assert!(mark.exists(), "{card}: asked for once");
        std::fs::write(&mark, pc.replace("coroq ", "coroq 0.")).expect("a mark");
        play(usual, &[]);
        assert!(!mark.exists(), "{card}: another version starts anew");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
