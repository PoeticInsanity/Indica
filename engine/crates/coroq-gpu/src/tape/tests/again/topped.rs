// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const TOPS_ONCE: &str = "COROQ_MIDDLE_IMAGE_TOPS_ONCE";

const NOTHING_READS_THEM: &str = "draw an image in the middle after each, the top levels of its rays built once";
const ONE_IS_READ: &str = "draw an image in the middle after each, the top levels of its rays built once but for the one it reads";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [NOTHING_READS_THEM, ONE_IS_READ].contains(&role) {
        child.env(SWITCH, "1").env(TOPS_ONCE, "1");
    }
}

pub(super) fn begins(role: &str, rays: &rays::Rays) -> bool {
    if role == ONE_IS_READ {
        rays.builds_another_beside();
    }
    [NOTHING_READS_THEM, ONE_IS_READ].contains(&role)
}

pub(super) fn reads(role: &str, list: This, rays: &rays::Rays) {
    if role == ONE_IS_READ {
        let read = |list: &crate::host::HostList| crate::host::middle::note_read(list, Some(rays.top()), "a program that runs again");
        crate::submission::list::with_recording(list, |list, _| read(list)).expect("a list of ours");
    }
}

#[test]
fn a_top_level_is_built_again_only_where_the_image_in_the_middle_reads_it() {
    if let Some((role, folder)) = role() {
        traced(&role, &folder);
        return;
    }
    let images = || (1..=ONE_AT_A_TIME).chain([IMAGES]);
    let alike = (0..tries(Has::Rays)).any(|_| {
        let of = |[once, moved_on, unread, read]: [&Path; 4]| {
            let alike = |one: &Path, other: &Path| images().all(|image| rays::traced_alike(one, other, image) == rays::Ends::Alike);
            assert!(images().all(|image| rays::traced_alike(once, moved_on, image) != rays::Ends::Alike), "nothing moves");
            let beside = rays::beside_of(read);
            let one_by_one = |image| if image == 1 { moved_on } else { once };
            let left = images().all(|image| rays::traced_alike(one_by_one(image), &beside, image) == rays::Ends::Alike);
            [alike(once, unread), alike(moved_on, read), left]
        };
        let test = "topped::a_top_level_is_built_again_only_where_the_image_in_the_middle_reads_it";
        let (told, alike) = told_and_kept(test, [ONCE, MOVED_ON, NOTHING_READS_THEM, ONE_IS_READ], of);
        assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES, IMAGES, IMAGES]);
        let said = |out: u32, again: u32, read: u32| {
            let line = format!("; {out}.0 lists of top levels for the rays left out of each, {again}.0 built again all the same, {read} top levels");
            told.each_ref().map(|told| told.matches(&line).count() as u64)
        };
        assert_eq!([said(2, 0, 0), said(1, 0, 0)], [[0, 0, 1, 0], [0, 0, IMAGES - 1, 0]], "one more in the first image");
        assert_eq!([said(1, 1, 1), said(1, 0, 1)], [[0, 0, 0, 1], [0, 0, 0, IMAGES - 1]], "the one it reads goes with the others at first");
        told.iter().for_each(|told| without_a_fault(told));
        println!("the rays end alike: unread {}, read {}, beside the one read {}", alike[0], alike[1], alike[2]);
        alike == [true; 3]
    });
    assert!(alike, "the rays end elsewhere");
}
