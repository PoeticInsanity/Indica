// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::super::driving::{self, Title};
use super::super::mouse::{gestures, title};
use super::super::{A, B, DOWN, LEFT_SHOULDER, PADS, PadState, RIGHT_SHOULDER, X, YAW_LEFT, YAW_RIGHT};
use super::translate::Named;
use super::{PLACED, prepared, table, values};

const YAW: u32 = YAW_LEFT | YAW_RIGHT;
const BUMPERS: u32 = LEFT_SHOULDER | RIGHT_SHOULDER;
const ROUTED: u32 = BUMPERS | X | A;
const SILENT: Duration = Duration::from_secs(3);

fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::switch(std::env::var("COROQ_FLIGHT_YAW").ok().as_deref());
        tracing::info!(
            "flight: the yaw keys {} (COROQ_FLIGHT_YAW=0: X and B)",
            if on { "turn an aircraft by the title's own yaw, without X and B" } else { "press X and B" }
        );
        on
    })
}

pub(super) fn values_of(named: &Named, actions: u32) -> Vec<(u16, f32)> {
    let [left, right] = &named.yaw;
    [(YAW_LEFT, left), (YAW_RIGHT, right), (A, &named.fire)]
        .into_iter()
        .filter(|&(action, _)| actions & action != 0)
        .flat_map(|(_, list)| list.iter().map(|&index| (index, 1.0)))
        .collect()
}

fn answers(sides: &[Vec<u16>]) -> bool {
    let (Some(placed), Some(prepared)) = (PLACED.get(), prepared()) else {
        return false;
    };
    sides.iter().all(|side| {
        side.iter().any(|&index| {
            values::BANK.asked(index) && table::live(&Title, prepared.table.actions.at(index, &placed.layout), index, &placed.layout)
        })
    })
}

#[derive(Clone, Copy, Debug, Default)]
struct World {
    pilots: bool,
    yaw: bool,
    fire: bool,
    bumpers: bool,
    wheel: bool,
}

impl World {
    fn now(own: bool, pads: &[Option<PadState>; PADS]) -> World {
        let pilots = driving::pilots_aircraft() && wanted();
        let yaw = pilots && prepared().is_some_and(|p| answers(&p.named.yaw));
        let asked = pilots
            && pads.iter().flatten().any(|pad| pad.buttons & ROUTED != 0)
            && crate::settings::profile::current().bumper_yaw
            && !crate::camera_fov::cinematic();
        let wheel = asked && title::weapon_wheel_shown();
        let bumpers = asked && bumpers_turn(own, yaw, wheel, gestures::on());
        let fire = bumpers && prepared().is_some_and(|p| answers(std::slice::from_ref(&p.named.fire)));
        World { pilots, yaw, fire, bumpers, wheel }
    }
}

fn bumpers_turn(own: bool, yaw: bool, wheel: bool, gesture: bool) -> bool {
    if wheel { own || yaw } else { yaw && !gesture }
}

#[derive(Clone, Copy, Debug, Default)]
struct Bumpers {
    x: bool,
    wheel_by_x: bool,
    wheel: bool,
    right: bool,
    right_spent: bool,
}

impl Bumpers {
    fn route(&mut self, pad: &mut PadState, fire: bool, wheel: bool) -> u32 {
        let x = pad.buttons & X != 0;
        self.wheel_by_x = x && (self.wheel_by_x || (!wheel && !self.x));
        self.x = x;
        if self.wheel != wheel {
            self.right_spent |= self.right;
        }
        self.wheel = wheel;
        self.right = pad.buttons & RIGHT_SHOULDER != 0;
        self.right_spent &= self.right;
        if self.right_spent {
            pad.buttons &= !RIGHT_SHOULDER;
        }
        let taken = if wheel {
            pad.buttons &= !LEFT_SHOULDER;
            0
        } else {
            let taken = pad.buttons & (BUMPERS | if fire { A } else { 0 });
            pad.buttons &= !(BUMPERS | X);
            taken
        };
        if self.wheel_by_x {
            pad.buttons = pad.buttons & !X | LEFT_SHOULDER;
        }
        let turns = [(LEFT_SHOULDER, YAW_LEFT), (RIGHT_SHOULDER, YAW_RIGHT), (A, A)];
        turns.into_iter().filter(|&(button, _)| taken & button != 0).fold(0, |all, (_, action)| all | action)
    }
}

#[derive(Default)]
pub(in super::super) struct Flight {
    own: bool,
    began: Option<Instant>,
    said: bool,
    bumpers: [Bumpers; PADS],
}

impl Flight {
    pub(in super::super) fn step(&mut self, pads: &mut [Option<PadState>; PADS], keys: &mut PadState) -> u32 {
        let world = World::now(self.own, pads);
        if world.pilots != self.began.is_some() {
            self.began = world.pilots.then(Instant::now);
            self.said = false;
            values::follow_flight(world.pilots);
        }
        let own = self.own;
        let actions = self.route(pads, keys, &world);
        self.say(own);
        actions
    }

    fn route(&mut self, pads: &mut [Option<PadState>; PADS], keys: &mut PadState, world: &World) -> u32 {
        let held = keys.buttons & YAW;
        keys.buttons &= !YAW;
        self.own = if world.pilots { self.own || world.yaw } else { self.own && held != 0 };
        let mut actions = if keys.buttons & DOWN == 0 { held } else { 0 };
        if !self.own {
            for (yaw, button) in [(YAW_LEFT, X), (YAW_RIGHT, B)] {
                if actions & yaw != 0 {
                    keys.buttons |= button;
                }
            }
            actions = 0;
        }
        for (pad, bumpers) in pads.iter_mut().zip(&mut self.bumpers) {
            match pad {
                Some(pad) if world.bumpers && pad.buttons & ROUTED != 0 && pad.buttons & DOWN == 0 => {
                    actions |= bumpers.route(pad, world.fire, world.wheel);
                }
                _ => *bumpers = Bumpers::default(),
            }
        }
        if world.pilots { actions } else { 0 }
    }

    fn say(&mut self, before: bool) {
        let Some(began) = self.began else { return };
        if self.own && !before {
            self.said = true;
            tracing::info!("flight: the title's own yaw answers: the yaw keys no longer press X and B");
        } else if !self.own && !self.said && began.elapsed() > SILENT {
            self.said = true;
            let prepared = prepared();
            let asked: Vec<bool> = prepared
                .iter()
                .flat_map(|p| p.named.yaw.iter().flatten())
                .map(|&index| values::BANK.asked(index))
                .collect();
            tracing::info!(
                table = prepared.is_some(),
                ?asked,
                "flight: the title's own yaw does not answer: the yaw keys press X and B"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{MENU, UP, Y};
    use super::*;

    const FLYING: World = World { pilots: true, yaw: true, fire: false, bumpers: false, wheel: false };
    const NO_YAW_YET: World = World { yaw: false, ..FLYING };
    const LANDED: World = World { pilots: false, ..NO_YAW_YET };

    fn keys(flight: &mut Flight, buttons: u32, world: &World) -> (u32, u32) {
        let mut keys = PadState { buttons, left_x: 0.5, ..PadState::default() };
        let actions = flight.route(&mut [None; PADS], &mut keys, world);
        assert_eq!(keys.left_x, 0.5);
        (keys.buttons, actions)
    }

    fn pad(flight: &mut Flight, buttons: u32, fire: bool, wheel: bool) -> (u32, u32) {
        let world = World { bumpers: true, fire, wheel, ..FLYING };
        let mut pads = [None; PADS];
        pads[1] = Some(PadState { buttons, right_x: 0.6, ..PadState::default() });
        let actions = flight.route(&mut pads, &mut PadState::default(), &world);
        let pad = pads[1].unwrap();
        assert_eq!(pad.right_x, 0.6);
        (pad.buttons, actions)
    }

    #[test]
    fn the_yaw_keys_leave_x_and_b_alone_once_the_titles_yaw_answers() {
        let mut flight = Flight::default();
        assert_eq!(keys(&mut flight, YAW_LEFT, &NO_YAW_YET), (X, 0));
        assert_eq!(keys(&mut flight, YAW_RIGHT | UP, &NO_YAW_YET), (B | UP, 0));
        assert_eq!(keys(&mut flight, YAW_RIGHT | UP, &FLYING), (UP, YAW_RIGHT));
        assert_eq!(keys(&mut flight, YAW_LEFT | X, &FLYING), (X, YAW_LEFT));
        assert_eq!(keys(&mut flight, YAW, &NO_YAW_YET), (0, YAW), "for the whole flight");
        assert_eq!(keys(&mut flight, 0, &NO_YAW_YET), (0, 0));
    }

    #[test]
    fn the_quick_navigation_gets_no_yaw() {
        let mut flight = Flight::default();
        assert_eq!(keys(&mut flight, YAW_LEFT | DOWN, &NO_YAW_YET), (DOWN, 0));
        assert_eq!(keys(&mut flight, YAW_LEFT | DOWN, &FLYING), (DOWN, 0));
        assert_eq!(keys(&mut flight, YAW_LEFT, &FLYING), (0, YAW_LEFT));
    }

    #[test]
    fn a_yaw_key_held_past_the_flight_presses_nothing_until_it_is_let_go() {
        let mut flight = Flight::default();
        assert_eq!(keys(&mut flight, YAW_RIGHT, &FLYING), (0, YAW_RIGHT));
        assert_eq!(keys(&mut flight, YAW_RIGHT, &LANDED), (0, 0));
        assert_eq!(keys(&mut flight, YAW_RIGHT, &LANDED), (0, 0));
        assert_eq!(keys(&mut flight, 0, &LANDED), (0, 0));
        assert_eq!(keys(&mut flight, YAW_RIGHT, &NO_YAW_YET), (B, 0), "the next flight asks again");
    }

    #[test]
    fn a_controller_plays_its_own_buttons_without_the_option() {
        let mut flight = Flight::default();
        let held = BUMPERS | X | A | B;
        let mut pads = [Some(PadState { buttons: held, ..PadState::default() }), None, None, None];
        assert_eq!(flight.route(&mut pads, &mut PadState::default(), &World { fire: true, wheel: true, ..FLYING }), 0);
        assert_eq!(pads[0].unwrap().buttons, held);
        assert_eq!(pad(&mut flight, held | DOWN, true, false), (held | DOWN, 0), "quick navigation");
    }

    #[test]
    fn the_phone_and_a_stick_game_keep_the_controllers_buttons_and_the_open_wheel_its_x() {
        assert!(bumpers_turn(true, true, false, false));
        assert!(!bumpers_turn(true, false, false, false), "the title takes no yaw now");
        assert!(!bumpers_turn(true, true, false, true), "a game played with the right stick");
        assert!(bumpers_turn(true, false, true, true) && bumpers_turn(false, true, true, false));
        assert!(!bumpers_turn(false, false, true, false), "no yaw in this flight yet");
    }

    #[test]
    fn the_bumpers_turn_and_a_fires_without_losing_confirm_or_cancel() {
        for (held, fire, left, actions) in [
            (LEFT_SHOULDER | X, true, LEFT_SHOULDER, YAW_LEFT),
            (RIGHT_SHOULDER, true, 0, YAW_RIGHT),
            (A | B | RIGHT_SHOULDER, true, A | B, A | YAW_RIGHT),
            (BUMPERS | A | X | B, true, A | B | LEFT_SHOULDER, YAW | A),
            (A | X | B, false, A | B | LEFT_SHOULDER, 0),
            (B | MENU, true, B | MENU, 0),
        ] {
            assert_eq!(pad(&mut Flight::default(), held, fire, false), (left, actions), "{held:#x}");
        }
    }

    #[test]
    fn x_held_opens_the_weapon_wheel_and_lets_it_go_even_with_lb_down() {
        let mut flight = Flight::default();
        assert_eq!(pad(&mut flight, X, true, false), (LEFT_SHOULDER, 0));
        let held = LEFT_SHOULDER | A | Y | RIGHT_SHOULDER;
        assert_eq!(pad(&mut flight, X | held, true, true), (held, 0));
        assert_eq!(pad(&mut flight, LEFT_SHOULDER, true, true), (0, 0));
        assert_eq!(pad(&mut flight, LEFT_SHOULDER, true, false), (0, YAW_LEFT));
    }

    #[test]
    fn a_wheel_opened_by_a_key_keeps_its_buttons_and_rb_is_let_go_between_its_two_uses() {
        let mut flight = Flight::default();
        for (held, wheel, expected) in [
            (RIGHT_SHOULDER, false, (0, YAW_RIGHT)),
            (X | Y | RIGHT_SHOULDER, true, (X | Y, 0)),
            (X | Y, true, (X | Y, 0)),
            (X | RIGHT_SHOULDER, true, (X | RIGHT_SHOULDER, 0)),
            (X | RIGHT_SHOULDER, false, (0, 0)),
            (0, false, (0, 0)),
            (X | RIGHT_SHOULDER, false, (LEFT_SHOULDER, YAW_RIGHT)),
        ] {
            assert_eq!(pad(&mut flight, held, true, wheel), expected, "{held:#x}, wheel {wheel}");
        }
    }

    #[test]
    fn a_hold_on_one_controller_is_not_the_other_ones() {
        let mut flight = Flight::default();
        let x = Some(PadState { buttons: X, ..PadState::default() });
        let open = World { bumpers: true, ..FLYING };
        let mut pads = [x, None, None, None];
        assert_eq!(flight.route(&mut pads, &mut PadState::default(), &open), 0);
        assert_eq!(pads[0].unwrap().buttons, LEFT_SHOULDER);
        let mut pads = [None, x, None, None];
        assert_eq!(flight.route(&mut pads, &mut PadState::default(), &World { wheel: true, ..open }), 0);
        assert_eq!(pads[1].unwrap().buttons, X);
    }

    #[test]
    fn each_side_reaches_the_helicopters_and_the_planes_action() {
        let named = Named { yaw: [vec![3, 5], vec![4, 6]], fire: vec![9], ..Named::default() };
        assert_eq!(values_of(&named, YAW_LEFT), [(3, 1.0), (5, 1.0)]);
        assert_eq!(values_of(&named, YAW_RIGHT | A), [(4, 1.0), (6, 1.0), (9, 1.0)]);
        assert!(values_of(&named, 0).is_empty());
    }
}
