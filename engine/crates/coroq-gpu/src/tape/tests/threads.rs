// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Barrier;

use super::title::Scene;

struct Shared<'a>(&'a Scene);

unsafe impl Sync for Shared<'_> {}

impl Shared<'_> {
    fn scene(&self) -> &Scene {
        self.0
    }
}

struct NoneIsLeftWaiting;

impl Drop for NoneIsLeftWaiting {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::process::abort();
        }
    }
}

fn recorded_before_the_one_before_is_sent(frame: u64) -> bool {
    frame.is_multiple_of(2)
}

pub(super) fn side_by_side(scene: &Scene, frames: u64, checked: impl Fn(u64)) {
    let recorders: [fn(&Scene, u64); 2] = [Scene::drawn, Scene::computed];
    let (shared, begun, all_recorded, ended) = (&Shared(scene), &Barrier::new(3), &Barrier::new(3), &Barrier::new(3));
    std::thread::scope(|threads| {
        for recorded in recorders {
            threads.spawn(move || {
                let _none = NoneIsLeftWaiting;
                for frame in 1..=frames {
                    begun.wait();
                    recorded(shared.scene(), frame + 1);
                    if recorded_before_the_one_before_is_sent(frame) {
                        all_recorded.wait();
                    }
                    ended.wait();
                }
            });
        }
        let _none = NoneIsLeftWaiting;
        for frame in 1..=frames {
            scene.announced(frame + 1);
            begun.wait();
            if recorded_before_the_one_before_is_sent(frame) {
                all_recorded.wait();
            }
            scene.sent(frame);
            scene.presented();
            ended.wait();
            checked(frame);
        }
    });
}
