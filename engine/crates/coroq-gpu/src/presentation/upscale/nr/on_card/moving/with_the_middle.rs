// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::Guides;
use crate::presentation::between::CameraStep;
use crate::presentation::framegen::dlssfg::submit_for_nr;

pub(super) const PART: &str = "with-the-middle";
const THIRD: u32 = 6;
const TITLES: u32 = 4;
const PLAYS: usize = 4;

struct Play {
    host: &'static Host,
    serial: u64,
    made: Vec<Vec<u8>>,
}

impl Play {
    fn keeps(&mut self, picture: &HostTexture) {
        drawn(held(&STATE).as_ref().expect("it runs"));
        self.made.push(read(self.host, &picture.texture, D3D12_RESOURCE_STATE_COMMON));
    }

    fn shows(&mut self, seen: &Seen, around: Around) -> Option<Enhanced> {
        self.serial += 1;
        submit_for_nr([seen.inputs.depth.clone(), seen.inputs.vectors.clone()], seen.inputs.render, self.serial);
        present_among(self.host, &seen.picture, (seen.size, PROXY_FORMAT), around)
    }

    fn title(&mut self, seen: &Seen, one_before: bool) {
        let shown = self.shows(seen, Around { one_before, one_after: true }).expect("the title's image is enhanced");
        self.keeps(&shown.picture);
    }

    fn middle(&self, seen: &Seen, guides: &Guides) -> Option<Arc<HostTexture>> {
        let common = D3D12_RESOURCE_STATE_COMMON.0 as u32;
        present_middle(self.host, &Arc::new(HostTexture::own(seen.picture.texture.clone(), common)), guides)
    }

    fn turned_on(&mut self, seen: &Seen) {
        dlss::ask_upscaler(Some(dlss::DLSS));
        choose(Choices { mode: Mode::On, ..Choices::DEFAULT });
        let began = Instant::now();
        while self.shows(seen, Around::default()).is_none() {
            assert!(began.elapsed() < Duration::from_secs(60), "{}", status());
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn guides(share: f32, vectors: Option<&ID3D12Resource>) -> Guides {
    Guides { share, vectors: vectors.cloned(), ..Guides::for_test(CameraStep::NONE) }
}

pub(in super::super) fn played(host: &'static Host) -> Vec<Vec<u8>> {
    let [size, guide] = SMALLER;
    let far = |_, y| (y as f32 / guide[1] as f32 - 0.45).max(0.0) * 0.05;
    let at = |by: u32, moved: u32| {
        let motion = u32::from(whole_half(moved * guide[0] / size[0])).to_le_bytes();
        Seen::new(host, SMALLER, |x, y| scene(size, x + by, y), far, |_, _| motion)
    };
    let titles: Vec<Seen> = (0..TITLES).map(|n| at(3 * THIRD * n, 2 * THIRD)).collect();
    let middles: Vec<Seen> = (0..TITLES).map(|n| at(3 * THIRD * n + THIRD, THIRD)).collect();
    let mut play = Play { host, serial: 0, made: Vec::new() };
    play.turned_on(&titles[0]);
    for (n, (title, middle)) in titles.iter().zip(&middles).enumerate() {
        play.title(title, n == 0);
        play.title(middle, false);
    }
    for exact in [false, true] {
        for (title, middle) in titles.iter().zip(&middles) {
            play.title(title, true);
            let told = if exact { guides(0.1, Some(&middle.inputs.vectors)) } else { guides(0.5, None) };
            let shown = play.middle(middle, &told).expect("the image in the middle is enhanced");
            play.keeps(&shown);
            assert!(play.middle(middle, &told).is_none(), "one image in the middle for one of the title's");
        }
        play.title(&titles[0], false);
        play.made.pop();
    }
    for title in &titles {
        play.title(title, true);
        play.title(title, true);
        play.made.pop();
    }
    choose(Choices::DEFAULT);
    assert!(play.shows(&titles[0], Around { one_before: false, one_after: true }).is_none());
    let as_drawn = play.middle(&middles[0], &guides(0.5, None)).expect("shown as the title's image before it");
    assert_eq!(as_drawn.texture, middles[0].picture.texture);
    play.made
}

#[test]
fn the_image_in_the_middle_goes_on_in_the_model_s_history() {
    let made = a_part_of_its_own(PART);
    let each = 2 * TITLES as usize;
    assert_eq!(made.len(), (PLAYS - 1) * each + TITLES as usize);
    let [alone, shared, exact] = [0, 1, 2].map(|play| &made[play * each..(play + 1) * each]);
    let far = |other: &[Vec<u8>]| alone.iter().zip(other).map(|(a, b)| apart(a, b)).collect::<Vec<_>>();
    println!("by a share of the title's motion {:?}, by its own {:?}", far(shared), far(exact));
    assert!(alone == shared, "with a share of the title's motion it is what the model makes of one more image");
    assert!(alone == exact, "and so it is with its own motion");
    let unseen = &made[3 * each..];
    for (n, anew) in unseen.iter().enumerate().skip(1) {
        assert!(apart(&alone[2 * n], anew).0 > 0.0, "image {n}: the model began anew, it had not seen the one in the middle");
    }
}
