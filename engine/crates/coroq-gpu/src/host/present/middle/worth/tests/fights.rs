// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod as_before;

use super::room::{Drive, Moment};
use super::steps::{beside_a_generator, whatever_it_gives};
use super::*;

type Lived = (f64, f64, f64, f64, f64, f64);

const CALM: Lived = (17.0, 16.7, 33.1, 18.5, 14.0, 13.6);

const EXPLOSIONS: [Lived; 80] = [
    (17.0, 16.8, 32.8, 18.4, 14.0, 13.4), (17.6, 17.2, 33.1, 18.5, 13.9, 13.6), (17.5, 17.1, 33.1, 18.5, 13.3, 13.7),
    (17.4, 17.2, 33.0, 18.4, 13.9, 13.6), (17.4, 17.1, 32.9, 18.4, 13.6, 13.5), (16.9, 16.5, 33.0, 18.5, 14.2, 13.5),
    (17.0, 16.7, 32.8, 18.4, 13.3, 13.4), (16.9, 16.7, 33.3, 18.6, 14.0, 13.8), (16.8, 16.6, 33.2, 18.5, 14.1, 13.7),
    (16.9, 16.6, 33.3, 18.7, 14.5, 13.6), (17.0, 16.8, 33.2, 18.7, 14.3, 13.6), (16.9, 16.6, 33.5, 18.7, 14.9, 13.8),
    (17.0, 16.7, 32.9, 18.4, 14.1, 13.5), (16.8, 16.6, 32.8, 18.4, 14.6, 13.5), (16.9, 16.6, 33.0, 18.5, 14.2, 13.5),
    (17.8, 17.4, 33.7, 18.9, 14.0, 13.8), (17.7, 17.5, 33.7, 18.9, 15.0, 13.8), (17.8, 17.3, 33.8, 19.0, 14.3, 13.8),
    (17.9, 17.5, 34.0, 18.9, 14.2, 14.1), (17.6, 17.2, 33.6, 18.9, 14.4, 13.7), (17.5, 17.3, 33.8, 19.0, 15.1, 13.8),
    (17.4, 17.2, 34.1, 19.1, 15.3, 14.0), (17.6, 17.4, 35.4, 19.8, 16.4, 14.5), (17.9, 17.8, 41.1, 22.4, 19.3, 17.5),
    (19.7, 19.4, 41.3, 23.5, 20.8, 16.6), (19.3, 19.2, 40.1, 22.7, 19.5, 16.2), (19.3, 19.1, 39.9, 22.5, 19.2, 16.1),
    (19.7, 19.2, 39.5, 22.4, 19.8, 15.9), (19.9, 19.5, 41.3, 23.6, 18.7, 16.5), (19.7, 19.5, 40.7, 23.4, 17.5, 16.1),
    (19.7, 19.6, 40.7, 23.3, 16.6, 16.2), (19.7, 19.7, 41.2, 23.6, 15.9, 16.4), (20.0, 19.8, 41.8, 24.1, 16.9, 16.4),
    (19.7, 19.5, 41.4, 23.9, 18.2, 16.3), (19.4, 19.1, 40.7, 23.4, 19.7, 16.2), (19.5, 19.2, 40.8, 23.3, 20.2, 16.3),
    (19.6, 19.5, 41.2, 23.5, 17.5, 16.5), (19.7, 19.5, 41.2, 23.5, 17.7, 16.5), (19.6, 19.5, 40.6, 23.2, 17.4, 16.2),
    (19.3, 19.3, 40.6, 23.2, 17.2, 16.3), (19.3, 19.3, 40.2, 22.9, 18.1, 16.1), (19.5, 19.2, 40.0, 22.8, 15.8, 16.0),
    (19.3, 19.2, 40.3, 22.7, 16.4, 16.4), (19.3, 19.1, 39.5, 22.4, 18.5, 15.9), (19.4, 19.0, 39.6, 22.5, 17.6, 15.9),
    (18.5, 18.2, 38.8, 20.1, 15.2, 17.5), (16.4, 16.2, 34.1, 19.0, 13.0, 14.1), (16.5, 16.3, 34.1, 19.0, 12.9, 14.1),
    (16.3, 16.3, 34.1, 18.9, 13.3, 14.2), (16.1, 15.9, 33.9, 19.1, 14.5, 13.8), (16.3, 15.9, 34.3, 19.1, 15.1, 14.1),
    (16.2, 16.0, 34.4, 19.3, 15.4, 14.0), (16.2, 16.1, 34.4, 19.4, 15.1, 14.0), (16.9, 16.5, 34.8, 19.5, 13.6, 14.3),
    (16.7, 16.5, 34.6, 19.3, 14.1, 14.3), (16.6, 16.5, 34.4, 19.3, 13.5, 14.1), (16.7, 16.3, 34.5, 19.2, 13.6, 14.2),
    (16.9, 16.5, 34.6, 19.4, 13.8, 14.2), (17.2, 17.0, 35.6, 19.9, 15.0, 14.7), (17.5, 16.8, 35.4, 19.7, 15.2, 14.6),
    (17.3, 17.0, 35.4, 19.7, 14.1, 14.7), (17.2, 17.0, 35.6, 19.9, 13.7, 14.5), (17.3, 17.1, 35.6, 19.9, 14.3, 14.7),
    (17.2, 17.2, 35.8, 20.0, 14.2, 14.8), (18.0, 17.3, 36.1, 20.1, 14.5, 14.9), (17.5, 17.3, 36.1, 20.1, 15.1, 14.9),
    (17.4, 17.1, 36.1, 20.1, 16.3, 14.9), (17.5, 17.2, 36.4, 20.3, 15.3, 15.0), (17.0, 16.9, 35.6, 19.9, 15.5, 14.7),
    (17.0, 16.7, 35.4, 19.9, 15.4, 14.5), (16.9, 16.8, 35.4, 19.8, 16.5, 14.5), (16.8, 16.6, 35.8, 19.9, 14.9, 14.9),
    (16.0, 15.7, 35.2, 19.6, 15.4, 14.5), (16.1, 15.8, 35.0, 19.5, 14.9, 14.4), (16.1, 15.6, 34.2, 19.2, 13.4, 14.0),
    (16.0, 15.8, 34.1, 19.1, 13.5, 14.0), (16.7, 16.4, 34.0, 19.0, 13.6, 14.0), (17.5, 17.2, 34.2, 19.1, 13.1, 14.0),
    (17.3, 17.3, 34.3, 19.2, 13.0, 14.1), (17.4, 17.0, 34.4, 19.1, 13.5, 14.3),
];

const EXPLOSIONS_AND_A_FIRE_ENGINE: [Lived; 81] = [
    (17.1, 17.0, 36.1, 20.2, 14.6, 14.8), (18.4, 18.2, 36.2, 20.0, 14.3, 15.1), (18.4, 17.9, 36.7, 20.4, 15.1, 15.2),
    (18.8, 18.6, 36.8, 20.5, 14.7, 15.2), (19.2, 18.9, 37.3, 20.7, 14.7, 15.5), (19.4, 18.9, 37.6, 20.9, 14.7, 15.5),
    (19.2, 18.9, 37.1, 20.6, 14.5, 15.5), (19.4, 19.0, 36.8, 20.4, 13.9, 15.3), (19.4, 19.0, 36.7, 20.4, 13.5, 15.2),
    (19.3, 19.1, 36.9, 20.5, 13.9, 15.3), (19.3, 19.0, 37.0, 20.5, 13.6, 15.4), (20.1, 19.6, 37.5, 20.9, 15.9, 15.5),
    (21.4, 21.0, 44.2, 24.8, 18.7, 18.0), (21.7, 21.4, 43.8, 24.9, 18.3, 17.6), (21.8, 21.3, 44.2, 24.9, 18.0, 18.1),
    (21.7, 21.4, 44.3, 25.1, 18.0, 17.9), (22.6, 22.0, 44.8, 25.5, 18.8, 18.0), (22.2, 22.0, 44.2, 25.3, 17.4, 17.6),
    (22.2, 22.0, 44.2, 25.2, 17.4, 17.7), (22.3, 22.2, 44.2, 25.2, 16.8, 17.7), (22.8, 22.8, 44.9, 25.7, 17.1, 17.8),
    (22.8, 22.4, 44.5, 25.4, 16.6, 17.8), (22.2, 22.0, 44.2, 25.2, 17.5, 17.7), (22.2, 22.0, 44.2, 25.0, 16.9, 17.9),
    (22.3, 22.1, 44.1, 25.0, 16.0, 17.8), (21.6, 21.6, 44.0, 24.9, 16.5, 17.7), (21.6, 21.5, 43.6, 24.8, 15.8, 17.4),
    (21.3, 20.9, 43.6, 24.6, 16.1, 17.6), (21.1, 21.0, 43.4, 24.5, 15.4, 17.7), (21.4, 21.0, 43.3, 24.4, 16.2, 17.6),
    (21.4, 21.0, 43.0, 24.3, 17.5, 17.4), (21.4, 21.0, 43.4, 24.5, 18.8, 17.6), (21.1, 20.9, 43.3, 24.3, 16.1, 17.7),
    (20.5, 20.1, 42.1, 21.8, 15.1, 19.0), (18.9, 18.7, 35.5, 19.7, 14.2, 14.7), (19.6, 19.3, 35.4, 19.6, 13.3, 14.7),
    (18.6, 18.2, 35.5, 19.7, 13.3, 14.7), (18.0, 17.5, 35.6, 19.8, 13.2, 14.7), (17.6, 17.3, 35.7, 19.9, 13.5, 14.7),
    (17.6, 17.2, 35.9, 20.0, 12.6, 14.9), (17.6, 17.3, 35.9, 20.1, 12.8, 14.7), (17.6, 17.5, 36.4, 20.3, 12.9, 15.0),
    (17.4, 17.3, 36.2, 20.1, 13.8, 15.0), (17.4, 17.2, 36.3, 20.2, 13.7, 15.0), (16.8, 16.7, 35.9, 19.9, 13.9, 14.9),
    (16.9, 16.8, 36.4, 20.1, 13.7, 15.2), (17.5, 17.1, 36.7, 20.5, 16.4, 15.1), (17.4, 17.0, 36.8, 20.7, 16.2, 15.1),
    (17.6, 17.3, 37.8, 21.1, 17.9, 15.6), (17.5, 17.2, 42.2, 23.3, 18.3, 17.6), (17.5, 17.2, 41.6, 23.2, 19.1, 17.1),
    (17.8, 17.3, 41.6, 23.3, 20.1, 17.1), (17.6, 17.2, 42.3, 23.4, 17.5, 17.6), (17.6, 17.2, 42.3, 23.6, 17.7, 17.4),
    (17.2, 17.1, 42.2, 23.4, 17.6, 17.5), (17.4, 17.2, 42.3, 23.4, 16.6, 17.7), (17.1, 16.9, 41.3, 22.8, 15.6, 17.4),
    (17.2, 17.0, 41.0, 22.8, 15.3, 17.0), (16.9, 16.7, 41.0, 22.8, 15.5, 17.0), (17.2, 16.8, 40.8, 22.5, 14.4, 17.0),
    (16.3, 16.0, 40.0, 22.2, 15.1, 16.5), (16.3, 15.9, 39.9, 22.1, 14.0, 16.6), (16.1, 15.9, 39.9, 22.1, 14.6, 16.6),
    (16.2, 16.0, 39.9, 22.1, 14.3, 16.6), (16.7, 16.6, 39.9, 22.1, 14.8, 16.6), (17.5, 17.2, 39.9, 22.2, 14.7, 16.5),
    (17.5, 17.2, 40.3, 22.3, 14.9, 16.8), (17.5, 17.3, 40.3, 22.5, 14.2, 16.6), (18.0, 17.8, 40.7, 22.5, 14.9, 16.9),
    (18.0, 17.6, 41.1, 22.8, 15.2, 17.0), (17.6, 17.3, 43.8, 24.3, 17.0, 18.2), (17.7, 17.3, 43.6, 24.2, 15.9, 18.1),
    (17.7, 17.4, 43.6, 24.0, 15.3, 18.3), (18.0, 17.6, 43.4, 24.0, 15.4, 18.1), (18.0, 17.9, 43.5, 24.1, 15.2, 18.1),
    (17.3, 17.1, 43.7, 24.1, 16.6, 18.3), (17.1, 17.0, 44.0, 24.4, 17.0, 18.2), (17.2, 17.1, 44.0, 24.2, 16.1, 18.4),
    (17.3, 17.1, 44.0, 24.3, 16.4, 18.3), (17.5, 17.1, 43.9, 24.1, 15.3, 18.4), (17.7, 17.2, 43.9, 24.2, 14.9, 18.4),
];

const A_PLAYER_S_CALM: [(f64, f64); 276] = [
    (48.1, 23.8), (39.5, 20.0), (37.0, 20.3), (38.8, 20.5), (38.2, 20.5), (46.1, 20.1), (36.0, 20.1), (36.2, 18.2),
    (29.5, 16.6), (32.6, 18.2), (34.2, 18.8), (36.4, 19.5), (34.7, 19.1), (35.1, 19.1), (34.2, 19.0), (35.0, 18.9),
    (34.4, 19.1), (33.4, 18.3), (34.0, 18.3), (35.3, 19.2), (35.0, 19.1), (33.8, 18.4), (33.6, 18.2), (33.4, 18.1),
    (32.5, 17.7), (31.7, 17.4), (31.3, 17.2), (32.4, 17.0), (30.6, 16.9), (31.6, 17.3), (31.5, 17.4), (33.4, 18.2),
    (34.2, 18.7), (32.7, 17.8), (29.8, 16.4), (30.4, 17.0), (34.1, 18.1), (35.8, 18.4), (33.0, 18.5), (33.4, 18.5),
    (33.3, 18.4), (33.4, 18.5), (33.7, 18.5), (33.0, 18.4), (33.4, 18.6), (33.1, 18.4), (33.7, 18.6), (33.2, 18.6),
    (33.3, 18.6), (33.0, 18.3), (33.4, 18.4), (33.1, 18.4), (33.3, 18.3), (76.3, 18.3), (34.2, 18.5), (35.2, 19.1),
    (34.5, 18.3), (37.2, 20.3), (36.6, 20.3), (34.8, 19.2), (32.5, 18.2), (39.7, 18.0), (38.2, 17.7), (35.7, 17.8),
    (38.6, 17.4), (33.8, 17.4), (35.8, 17.4), (38.9, 16.8), (38.5, 16.9), (31.2, 17.5), (32.4, 17.8), (33.3, 18.4),
    (33.7, 18.5), (32.9, 17.7), (32.6, 18.2), (33.4, 18.5), (34.2, 19.1), (35.1, 19.6), (33.6, 19.1), (33.4, 19.0),
    (31.3, 18.0), (30.9, 17.7), (31.2, 17.6), (31.4, 17.5), (31.5, 17.4), (32.1, 17.9), (32.3, 18.0), (33.1, 18.6),
    (32.8, 18.4), (35.0, 19.6), (33.6, 18.4), (33.8, 19.2), (34.1, 19.1), (32.6, 18.9), (34.1, 19.4), (34.2, 19.7),
    (31.6, 18.1), (28.9, 16.7), (27.1, 15.7), (27.3, 16.1), (28.1, 16.3), (27.2, 16.2), (29.2, 17.1), (31.1, 18.1),
    (30.7, 18.2), (29.9, 17.1), (29.2, 16.4), (27.9, 15.6), (30.3, 17.0), (30.3, 16.9), (29.8, 16.8), (29.5, 16.6),
    (25.7, 14.5), (25.8, 14.3), (26.7, 14.9), (27.1, 15.2), (27.9, 15.6), (28.4, 16.1), (30.4, 17.0), (29.8, 16.6),
    (29.9, 16.7), (31.8, 17.4), (29.8, 16.8), (29.3, 16.6), (30.3, 16.9), (30.5, 17.1), (30.6, 17.1), (29.0, 16.3),
    (28.2, 15.7), (26.7, 15.1), (27.9, 15.5), (31.2, 17.5), (27.5, 15.5), (26.6, 15.1), (24.2, 13.8), (25.4, 14.2),
    (27.4, 15.2), (27.6, 15.5), (26.9, 15.3), (28.5, 16.2), (31.7, 17.8), (31.4, 17.6), (29.9, 16.7), (30.4, 17.0),
    (29.5, 16.6), (29.7, 16.4), (26.9, 15.4), (26.2, 14.8), (28.5, 15.9), (27.7, 15.6), (27.0, 15.4), (31.3, 17.5),
    (31.5, 17.6), (31.0, 17.3), (28.1, 16.1), (29.2, 16.5), (27.0, 15.3), (29.0, 16.4), (29.0, 16.6), (27.4, 15.6),
    (27.7, 15.6), (29.3, 16.7), (31.9, 17.8), (33.0, 18.2), (34.1, 19.3), (35.2, 19.3), (35.6, 19.8), (30.9, 17.1),
    (28.6, 16.2), (29.8, 16.6), (28.9, 16.3), (27.9, 15.9), (33.1, 18.4), (32.7, 18.1), (34.4, 19.6), (32.9, 18.5),
    (34.4, 19.5), (33.3, 18.3), (32.7, 18.2), (33.9, 19.4), (33.9, 18.6), (32.6, 18.4), (33.1, 18.9), (33.6, 19.1),
    (37.2, 21.1), (40.8, 22.9), (37.9, 21.9), (35.3, 20.5), (32.7, 19.0), (33.4, 19.5), (36.4, 21.0), (36.6, 20.6),
    (37.0, 21.2), (37.9, 21.6), (36.6, 21.0), (36.0, 20.2), (35.1, 20.7), (35.0, 19.8), (35.6, 20.1), (35.0, 20.1),
    (35.3, 20.7), (33.6, 19.6), (31.6, 18.6), (31.7, 18.4), (33.6, 19.1), (33.6, 19.2), (34.8, 19.9), (36.4, 20.3),
    (34.2, 20.2), (37.5, 21.4), (36.6, 20.7), (36.8, 21.0), (36.4, 20.8), (34.8, 19.8), (33.8, 18.9), (33.0, 19.0),
    (33.7, 18.8), (22.4, 10.4), (17.7, 8.3), (30.7, 17.2), (30.6, 17.3), (30.7, 17.1), (30.8, 17.2), (30.7, 17.2), (30.6, 17.2),
    (30.6, 17.2), (30.5, 17.2), (30.4, 17.2), (30.7, 17.6), (30.4, 17.4), (30.5, 17.3), (30.3, 16.3), (32.4, 18.4),
    (32.2, 18.6), (32.5, 18.6), (30.3, 17.4), (31.4, 17.8), (33.8, 18.9), (35.3, 20.5), (34.6, 19.1), (34.2, 20.1),
    (33.0, 19.5), (33.0, 19.1), (32.5, 18.9), (31.4, 18.6), (32.4, 18.7), (32.5, 18.4), (30.2, 16.9), (30.6, 17.3),
    (30.3, 17.0), (29.9, 16.9), (30.6, 17.3), (31.9, 18.1), (31.3, 17.7), (31.2, 17.7), (31.7, 17.8), (31.4, 17.9),
    (32.7, 18.3), (31.8, 18.1), (31.8, 18.2), (33.1, 18.3), (33.4, 19.0), (30.9, 17.4), (31.2, 17.6), (31.1, 17.5),
    (31.5, 17.7), (32.5, 18.3), (33.9, 19.2), (31.7, 17.9), (32.6, 18.4), (33.6, 19.4), (31.5, 17.8), (31.6, 17.7),
    (32.2, 18.0), (32.4, 17.5), (19.2, 16.7),
];

const A_PLAYER_S_FIGHTS: [(f64, f64); 240] = [
    (39.4, 20.6), (38.6, 19.3), (33.9, 17.0), (34.4, 17.0), (33.7, 16.9), (35.5, 18.0), (34.7, 17.9), (37.3, 19.0),
    (46.3, 23.1), (47.6, 23.5), (45.7, 22.3), (43.7, 22.0), (40.7, 20.6), (40.3, 20.7), (40.8, 20.4), (41.5, 20.9),
    (42.7, 21.8), (42.0, 21.3), (43.7, 22.1), (43.1, 21.6), (43.1, 21.6), (37.2, 19.0), (39.7, 20.3), (37.0, 18.8),
    (38.6, 19.5), (40.0, 20.3), (38.5, 20.1), (38.0, 20.0), (37.9, 19.8), (33.9, 17.9), (32.9, 17.3), (32.7, 17.2),
    (33.4, 17.7), (32.3, 17.1), (32.4, 17.5), (30.6, 16.5), (31.5, 16.9), (31.8, 16.8), (30.9, 16.0), (29.2, 15.0),
    (28.7, 14.7), (29.4, 14.7), (30.3, 15.2), (30.4, 15.1), (29.1, 14.5), (30.0, 15.4), (30.9, 15.7), (31.2, 15.7),
    (32.3, 16.5), (32.7, 16.8), (30.9, 16.0), (32.7, 17.1), (34.6, 17.7), (33.0, 16.8), (31.8, 16.2), (30.4, 15.5),
    (29.2, 14.9), (30.3, 15.3), (29.3, 15.0), (29.2, 14.9), (29.8, 15.4), (14.6, 6.8), (31.2, 16.2), (33.8, 17.6), (34.8, 18.5),
    (34.1, 18.3), (35.7, 18.7), (35.2, 18.7), (35.3, 19.0), (37.7, 20.1), (43.7, 23.3), (45.2, 23.8), (43.7, 23.4),
    (44.8, 24.0), (43.3, 22.9), (42.0, 22.3), (42.0, 22.3), (45.0, 22.6), (46.3, 22.7), (44.2, 21.4), (42.6, 21.1),
    (39.5, 19.9), (41.7, 20.9), (42.7, 22.1), (44.8, 23.5), (44.1, 22.8), (41.5, 21.4), (42.0, 22.0), (42.0, 21.6),
    (38.5, 19.6), (38.3, 20.2), (39.8, 20.4), (41.7, 21.4), (42.2, 22.3), (41.0, 21.5), (39.8, 20.4), (40.3, 20.8),
    (38.9, 19.8), (40.2, 20.8), (41.3, 21.0), (40.8, 21.2), (41.7, 21.3), (40.8, 21.0), (41.3, 21.3), (41.8, 22.1),
    (38.9, 20.7), (42.2, 21.6), (43.5, 22.4), (42.0, 21.9), (40.8, 21.4), (42.0, 21.7), (42.9, 22.2), (45.0, 22.7),
    (42.4, 22.2), (40.8, 21.1), (41.3, 21.5), (42.7, 21.5), (41.5, 22.1), (39.8, 21.0), (41.2, 21.4), (41.5, 21.5),
    (39.1, 20.7), (38.9, 20.5), (41.2, 21.3), (38.2, 20.2), (39.1, 20.7), (39.7, 21.1), (36.0, 19.0), (32.5, 17.3),
    (32.2, 17.1), (32.9, 17.5), (32.8, 17.3), (33.0, 17.7), (33.9, 18.2), (34.5, 18.4), (35.8, 19.3), (35.7, 19.2),
    (36.9, 20.0), (37.7, 20.2), (38.2, 20.3), (38.6, 20.7), (40.7, 21.6), (42.6, 22.4), (41.8, 21.1), (41.5, 20.6),
    (42.4, 21.2), (42.2, 21.7), (38.0, 19.5), (36.5, 18.3), (36.6, 18.5), (38.3, 19.7), (40.7, 20.5), (39.4, 19.9),
    (38.8, 19.8), (39.7, 20.2), (39.7, 20.8), (40.5, 21.0), (41.2, 21.4), (40.5, 21.5), (41.3, 21.9), (39.4, 21.1),
    (39.2, 20.9), (39.1, 20.7), (39.8, 21.3), (37.2, 19.9), (37.2, 19.8), (36.4, 19.4), (37.3, 19.6), (39.2, 20.7),
    (40.5, 21.0), (41.5, 22.1), (42.2, 22.5), (43.7, 23.2), (42.9, 22.4), (41.2, 21.8), (38.5, 20.3), (39.1, 20.6),
    (38.8, 20.5), (40.7, 21.5), (41.3, 22.2), (41.7, 22.1), (39.7, 21.1), (39.8, 21.5), (41.0, 21.7), (41.5, 21.3),
    (38.8, 20.7), (40.0, 21.3), (37.9, 20.3), (39.4, 21.2), (40.2, 21.5), (40.3, 21.4), (41.8, 22.2), (43.5, 22.4),
    (43.3, 23.3), (42.4, 21.9), (42.7, 22.4), (44.4, 23.2), (42.9, 23.1), (46.3, 23.8), (43.3, 22.5), (46.1, 24.0),
    (45.7, 23.6), (41.2, 21.1), (40.5, 20.4), (40.7, 20.8), (42.2, 21.4), (41.3, 21.8), (41.7, 21.9), (43.7, 22.8),
    (45.9, 23.7), (42.7, 22.2), (41.7, 21.5), (42.6, 21.2), (44.4, 23.2), (49.5, 24.7), (50.5, 26.0), (47.6, 23.7),
    (44.6, 22.9), (41.2, 21.6), (43.1, 21.9), (43.1, 22.2), (40.5, 21.3), (42.0, 21.5), (44.4, 22.3), (40.2, 20.8),
    (42.7, 21.3), (42.4, 21.5), (44.2, 22.0), (43.5, 21.3), (45.0, 21.5), (43.9, 21.9), (42.7, 21.7), (41.0, 20.6),
    (39.8, 20.3), (37.5, 19.5), (38.2, 19.9), (38.0, 20.0), (40.2, 20.8), (41.2, 20.8), (40.8, 21.1),
];

const NINE_DRAWS: [(f64, u64); 9] =
    [(0.97, 7), (0.97, 11), (0.97, 23), (1.0, 7), (1.0, 11), (1.0, 23), (1.03, 7), (1.03, 11), (1.03, 23)];

struct Fought {
    steps: Vec<f64>,
    shown: f64,
    images: f64,
    alone: f64,
    changes: Vec<(f64, bool)>,
}

impl Fought {
    fn longest_under(&self, steps: f64) -> usize {
        self.steps.split(|each| *each >= steps).map(<[f64]>::len).max().unwrap_or(0)
    }

    fn under(&self, steps: f64) -> usize {
        self.steps.iter().filter(|each| **each < steps).count()
    }

    fn least(&self, seconds: std::ops::Range<usize>) -> f64 {
        self.steps[seconds].iter().copied().fold(f64::INFINITY, f64::min)
    }
}

fn a_player_s((with, card): (f64, f64)) -> Lived {
    let card_alone = 0.92 * card;
    (1.12 * card_alone, card_alone, with, card, 0.42 * with, (0.97 * with - card).max(1.0))
}

fn fights(by_steps: Steps, lived: &[Lived]) -> Fought {
    fights_leaving(middle_image::STEPS_LEFT[0], by_steps, lived)
}

fn fights_leaving(least: u32, by_steps: Steps, lived: &[Lived]) -> Fought {
    fights_of(watched(by_steps, least), lived)
}

fn by_the_steps_alone(least: u32, lived: &[Lived]) -> Fought {
    fights_of(whatever_it_gives(watched(Steps::Enough, least)), lived)
}

fn watched(by_steps: Steps, least: u32) -> Drive {
    let mut drive = Drive::with(32);
    (drive.worth.room, drive.worth.by_steps, drive.worth.least_steps) = (None, by_steps, least);
    drive
}

fn fights_of(mut drive: Drive, lived: &[Lived]) -> Fought {
    let live = |drive: &mut Drive, (alone, card_alone, with, card, update, second): Lived, seconds: f64| {
        let moment: Moment = (alone, card_alone, with, card, update);
        drive.second_ms = Some(second);
        drive.lives(moment, seconds)
    };
    live(&mut drive, CALM, 70.0);
    let (since, gone) = (drive.ms / 1e3, drive.changes.len());
    let mut fought = Fought { steps: Vec::new(), shown: 0.0, images: 0.0, alone: 0.0, changes: Vec::new() };
    for second in lived {
        let (ms, with_it) = (drive.ms, drive.with_it_ms);
        live(&mut drive, *second, 1.0);
        let share = (drive.with_it_ms - with_it) / (drive.ms - ms);
        let [with, without] = [1e3 * share / second.2, 1e3 * (1.0 - share) / second.0];
        fought.steps.push(with + without);
        fought.shown += share / lived.len() as f64;
        fought.images += 2.0 * with + without;
        fought.alone += 1e3 / second.0;
    }
    fought.changes = drive.changes[gone..].iter().map(|(at, on)| (at - since, *on)).collect();
    fought
}

#[test]
fn strictly_the_explosions_measured_keep_the_steps_and_the_images_of_the_title_alone() {
    for (lived, blasts) in [(&EXPLOSIONS[..], 23..45), (&EXPLOSIONS_AND_A_FIRE_ENGINE[..], 11..33)] {
        let fought = fights(Steps::Strict, lived);
        assert!(fought.least(blasts) > 40.0 && fought.images > 0.98 * fought.alone, "{:?}", fought.changes);
        assert!(fought.changes.len() <= 2, "{:?}", fought.changes);
    }
}

#[test]
fn it_goes_within_six_seconds_of_a_blast_and_is_back_six_seconds_after_the_fires() {
    let fought = by_the_steps_alone(24, &EXPLOSIONS);
    let [(gone, false), (back, true), ..] = fought.changes[..] else { panic!("{:?}", fought.changes) };
    assert!((23.0..29.0).contains(&gone) && (45.0..51.0).contains(&back), "{:?}", fought.changes);
    assert!(fought.least(29..45) > 45.0 && fought.changes.len() == 2, "{:?}", fought.changes);
    let heavier = by_the_steps_alone(24, &EXPLOSIONS_AND_A_FIRE_ENGINE);
    assert!(heavier.least(16..36) > 40.0 && heavier.changes.len() <= 5, "{:?}", heavier.changes);
    let before = fights(Steps::Unwatched, &EXPLOSIONS);
    assert!(before.least(23..45) < 24.5 && before.changes.is_empty(), "{:?}", before.changes);
}

#[test]
fn beside_a_generator_it_goes_and_comes_as_without_for_only_the_images_drawn_count() {
    let beside = |lived: &[Lived]| {
        let mut drive = beside_a_generator(watched(Steps::Enough, 24));
        drive.worth.least_gain = 0.0;
        fights_of(drive, lived)
    };
    let fought = beside(&EXPLOSIONS);
    let [(gone, false), (back, true)] = fought.changes[..] else { panic!("{:?}", fought.changes) };
    assert!((23.0..29.0).contains(&gone) && (45.0..51.0).contains(&back), "{:?}", fought.changes);
    assert!(fought.least(29..45) > 45.0, "{:?}", fought.changes);
    assert!(beside(&[CALM; 300]).changes.is_empty());
    let expected = Expected { without: 21.0, with: 40.0 };
    for pictures in [1.0, 2.0, 4.0, 6.0] {
        let mut worth = watched(Steps::Enough, 24).worth;
        (worth.verdict, worth.pictures) = (Verdict::Pays, pictures);
        assert!(worth.is_slow(expected), "five per cent more drawn, whatever is generated: {pictures}");
    }
}

fn drawn(mut drive: Drive, (longer, dice): (f64, u64), lived: &[Lived]) -> Fought {
    drive.dice = dice;
    let stretched = |lived: &Lived| {
        let (alone, card_alone, with, card, update, second) = *lived;
        (longer * alone, longer * card_alone, longer * with, longer * card, longer * update, longer * second)
    };
    fights_of(drive, &lived.iter().map(stretched).collect::<Vec<_>>())
}

#[test]
fn it_is_away_from_the_blasts_and_from_every_calm_and_fight_that_gives_it_too_little() {
    for draw in NINE_DRAWS {
        let [calm, fights] = [A_PLAYER_S_CALM.map(a_player_s).to_vec(), A_PLAYER_S_FIGHTS.map(a_player_s).to_vec()];
        for lived in [&EXPLOSIONS[..], &EXPLOSIONS_AND_A_FIRE_ENGINE, &[CALM; 300], &calm, &fights] {
            let fought = drawn(watched(Steps::Enough, 24), draw, lived);
            assert!(fought.shown < 0.02 && fought.images > 0.995 * fought.alone, "{draw:?}: {} {:?}", fought.shown, fought.changes);
        }
    }
}

struct Place {
    alone: f64,
    card_alone: f64,
    with: f64,
    card: f64,
    second: f64,
}

const BEFORE_A_SHOP_WINDOW: Place = Place { alone: 11.6, card_alone: 10.23, with: 20.39, card: 10.74, second: 9.04 };
const A_FAST_DRIVE: Place = Place { alone: 15.8, card_alone: 13.69, with: 28.37, card: 14.67, second: 12.85 };
const THREADS_ALONE: [f64; 4] = [0.9, 1.05, 1.2, 1.35];

fn held_by_its_threads(alone: f64, images: f64) -> Place {
    let with = 2.0 * alone / images;
    let card = 0.53 * with;
    Place { alone, card_alone: 0.9 * card, with, card, second: 0.85 * card }
}

fn lives_in(drive: &mut Drive, Place { alone, card_alone, with, card, second }: Place, threads_alone: f64, seconds: f64) -> bool {
    (drive.second_ms, drive.threads_alone_ms) = (Some(second), Some(alone));
    drive.lives((alone, card_alone, with, card, alone / threads_alone), seconds)
}

#[test]
fn where_the_card_is_nearly_full_the_title_keeps_its_steps_whatever_its_threads_take() {
    for ((_, dice), threads) in NINE_DRAWS.into_iter().flat_map(|draw| THREADS_ALONE.map(|threads| (draw, threads))) {
        for place in [|| BEFORE_A_SHOP_WINDOW, || A_FAST_DRIVE] {
            let mut drive = watched(Steps::Enough, 24);
            drive.dice = dice;
            assert!(!lives_in(&mut drive, place(), threads, 240.0) && drive.changes.is_empty(), "{threads}: {:?}", drive.changes);
            assert!(lives_in(&mut drive, held_by_its_threads(15.0, 1.35), threads, 60.0), "{threads}: {:?}", drive.changes);
            let since = drive.ms / 1e3;
            assert!(!lives_in(&mut drive, place(), threads, 180.0) && drive.changes.len() == 2, "{threads}: {:?}", drive.changes);
            assert!(drive.changes[1].0 - since < 15.0, "{threads}: {since} {:?}", drive.changes);
        }
    }
}

#[test]
fn on_sixteen_cores_where_its_threads_hold_the_title_it_only_goes_to_look_again_every_four_minutes() {
    for ((_, dice), threads) in NINE_DRAWS.into_iter().flat_map(|draw| THREADS_ALONE.map(|threads| (draw, threads))) {
        for images in [1.24, 1.35, 1.5] {
            let mut drive = watched(Steps::Enough, 24);
            drive.dice = dice;
            let stays = lives_in(&mut drive, held_by_its_threads(13.0, images), threads, 239.0);
            assert!(stays && drive.changes.len() == 1, "{threads}, {images}: {:?}", drive.changes);
            let stays = lives_in(&mut drive, held_by_its_threads(13.0, images), threads, 480.0);
            assert!(stays, "{threads}, {images}: {:?}", drive.changes);
            let away: Vec<f64> = drive.changes[1..].chunks(2).map(|gone| gone[1].0 - gone[0].0).collect();
            let longest = if images > 1.3 { 1.6 } else { 4.5 };
            assert!(away.len() <= 2 && away.iter().all(|away| *away < longest), "{threads}, {images}: {:?}", drive.changes);
            let stays = drive.changes.windows(2).filter(|two| two[0].1).map(|two| two[1].0 - two[0].0);
            assert!(stays.fold(f64::MAX, f64::min) >= 239.0, "{threads}, {images}: {:?}", drive.changes);
            assert_eq!(drive.worth.left_wrongly, 0, "to go and look is not to leave");
        }
    }
}

fn away_to_look(dice: u64) -> Drive {
    let mut drive = watched(Steps::Enough, 24);
    drive.dice = dice;
    assert!(lives_in(&mut drive, held_by_its_threads(13.0, 1.35), 1.2, 230.0), "{:?}", drive.changes);
    while drive.worth.on() {
        assert!(drive.ms < 300e3, "{:?}", drive.changes);
        lives_in(&mut drive, held_by_its_threads(13.0, 1.35), 1.2, 0.01);
    }
    drive
}

#[test]
fn a_look_at_the_title_alone_ends_at_once_only_where_it_clearly_pays() {
    let mut near_the_line = Vec::new();
    for (_, dice) in NINE_DRAWS {
        let back_after = |alone: f64, seconds: f64| {
            let mut drive = away_to_look(dice);
            lives_in(&mut drive, held_by_its_threads(alone, 1.35), 1.2, seconds);
            drive.changes.get(2).map(|back| back.0 - drive.changes[1].0)
        };
        assert!(back_after(13.0, 5.0).is_some_and(|back| (1.2..1.6).contains(&back)), "{:?}", back_after(13.0, 5.0));
        assert_eq!(back_after(11.0, 9.0), None, "14 % more images");
        near_the_line.push(back_after(12.1, 5.0).unwrap_or(f64::INFINITY));
    }
    let longer = near_the_line.iter().filter(|back| (2.4..4.5).contains(*back)).count();
    assert!(near_the_line.iter().all(|back| *back < 4.5) && longer >= 6, "{near_the_line:?}");
}

#[test]
fn a_look_where_the_scene_gets_heavier_for_the_card_brings_nothing_back() {
    for (_, dice) in NINE_DRAWS {
        let mut drive = away_to_look(dice);
        let Place { alone, card_alone, with, card, second } = held_by_its_threads(13.0, 1.35);
        let heavier = Place { alone: 1.2 * alone, card_alone: 1.4 * card_alone, with: 1.4 * with, card: 1.4 * card, second: 1.4 * second };
        lives_in(&mut drive, heavier, 1.2, 9.0);
        assert_eq!(drive.changes.len(), 2, "{:?}", drive.changes);
        let mut a_little = away_to_look(dice);
        let of_14_percent = 1.14 / 1.35 * 1.12;
        let heavier = Place { alone: of_14_percent * alone, card_alone: 1.12 * card_alone, with: 1.12 * with, card: 1.12 * card, second: 1.12 * second };
        lives_in(&mut a_little, heavier, 1.2, 9.0);
        assert_eq!(a_little.changes.len(), 2, "14 % more images, all of it 12 % heavier: {:?}", a_little.changes);
        let mut still_pays = away_to_look(dice);
        let heavier = Place { alone: 1.12 * alone, card_alone: 1.12 * card_alone, with: 1.12 * with, card: 1.12 * card, second: 1.12 * second };
        assert!(lives_in(&mut still_pays, heavier, 1.2, 4.5), "35 % more images, all of it 12 % heavier: {:?}", still_pays.changes);
    }
}

#[test]
fn where_it_left_it_comes_back_by_what_it_was_seen_to_cost_the_card_and_not_by_what_it_costs_elsewhere() {
    let adds_16_percent = || Place { alone: 12.3, card_alone: 10.15, with: 21.2, card: 11.2, second: 10.0 };
    for ((_, dice), threads) in NINE_DRAWS.into_iter().flat_map(|draw| [1.05, 1.2].map(|threads| (draw, threads))) {
        let mut drive = watched(Steps::Enough, 24);
        drive.dice = dice;
        assert!(lives_in(&mut drive, held_by_its_threads(15.0, 1.35), threads, 60.0), "{threads}: {:?}", drive.changes);
        lives_in(&mut drive, adds_16_percent(), threads, 1_200.0);
        assert!(!drive.worth.on() && drive.changes.len() == 2, "{threads}: {:?}", drive.changes);
        let since = drive.ms / 1e3;
        assert!(lives_in(&mut drive, held_by_its_threads(15.0, 1.35), threads, 30.0), "{threads}: {:?}", drive.changes);
        assert!(drive.changes[2].0 - since < 15.0, "{threads}: {since} {:?}", drive.changes);
    }
}

#[test]
fn what_it_cost_the_card_in_a_street_does_not_keep_it_away_from_a_road_where_it_costs_less() {
    let street = || Place { alone: 12.3, card_alone: 10.1, with: 22.6, card: 11.2, second: 11.2 };
    let road = || Place { alone: 17.4, card_alone: 13.7, with: 27.7, card: 15.2, second: 12.2 };
    for (_, dice) in NINE_DRAWS {
        let back_after = |forgets: bool| {
            let mut drive = watched(Steps::Enough, 24);
            drive.dice = dice;
            assert!(lives_in(&mut drive, held_by_its_threads(15.0, 1.35), 1.2, 60.0), "{:?}", drive.changes);
            assert!(!lives_in(&mut drive, street(), 1.2, 60.0) && drive.changes.len() == 2, "{:?}", drive.changes);
            assert!(drive.worth.second_of_first > 0.95, "{}", drive.worth.second_of_first);
            for _ in 0..80 {
                if !forgets {
                    drive.worth.left_a_card_of = None;
                }
                if lives_in(&mut drive, road(), 1.2, 10.0) {
                    return Some(drive.changes[2].0 - drive.changes[1].0);
                }
            }
            None
        };
        let (back, never) = (back_after(true), back_after(false));
        assert!(back.is_some_and(|away| (235.0..760.0).contains(&away)) && never.is_none(), "{back:?} {never:?}");
    }
}

#[test]
fn what_it_was_seen_to_cost_the_card_is_remembered_no_higher_than_the_title_s_own_image() {
    for (seen, remembered) in [(0.6, 0.8), (0.95, 0.95), (1.4, 1.0)] {
        let mut worth = watched(Steps::Enough, 24).worth;
        (worth.second_of_first, worth.unforeseen) = (seen, 1.3);
        worth.forgets_the_place_it_left();
        assert_eq!((worth.second_of_first, worth.unforeseen), (remembered, 1.0));
        (worth.second_of_first, worth.beside) = (seen, 1);
        worth.forgets_the_place_it_left();
        assert_eq!(worth.second_of_first, SECOND_OF_FIRST, "beside a generator, as before");
    }
}

#[test]
fn what_its_threads_take_beside_it_is_learned_once_they_have_settled() {
    for (_, dice) in NINE_DRAWS {
        let mut drive = watched(Steps::Enough, 24);
        drive.dice = dice;
        let pays = || held_by_its_threads(13.0, 1.26);
        while !drive.worth.on() {
            assert!(drive.ms < 30e3, "{:?}", drive.changes);
            lives_in(&mut drive, pays(), 1.2, 0.01);
        }
        lives_in(&mut drive, pays(), 0.91, 2.5);
        let [too_little, learned] = [0.0, 7.0].map(|seconds| {
            lives_in(&mut drive, pays(), 1.2, seconds);
            drive.worth.of_the_threads_alone.unwrap()
        });
        assert!(too_little < 1.0 && (1.15..1.25).contains(&learned), "{too_little} {learned}");
        assert!(lives_in(&mut drive, pays(), 1.2, 220.0) && drive.changes.len() == 1, "{:?}", drive.changes);
    }
}

#[test]
fn what_its_threads_take_right_after_a_loading_screen_is_not_yet_what_is_learned() {
    let mut drive = watched(Steps::Enough, 24);
    let pays = || held_by_its_threads(13.0, 1.26);
    while !drive.worth.on() {
        assert!(drive.ms < 30e3, "{:?}", drive.changes);
        lives_in(&mut drive, pays(), 1.2, 0.01);
    }
    lives_in(&mut drive, pays(), 1.2, 5.0);
    drive.ms += 1_500.0;
    lives_in(&mut drive, pays(), 0.91, 2.5);
    assert!(drive.worth.threads_alone.is_some(), "four and a half seconds have to be seen");
    lives_in(&mut drive, pays(), 1.2, 6.0);
    let learned = drive.worth.of_the_threads_alone.unwrap();
    assert!(drive.worth.threads_alone.is_none() && (1.15..1.25).contains(&learned), "{learned}");
}

#[test]
fn a_look_brings_nothing_back_to_too_few_steps() {
    let mut drive = away_to_look(7);
    drive.worth.least_steps = 60;
    lives_in(&mut drive, held_by_its_threads(13.0, 1.35), 1.2, 9.0);
    assert_eq!(drive.changes.len(), 2, "{:?}", drive.changes);
}

#[test]
fn a_look_that_a_menu_a_loading_screen_or_another_setting_cuts_brings_nothing_back() {
    let pays = || held_by_its_threads(13.0, 1.35);
    let mut in_a_menu = away_to_look(7);
    in_a_menu.stays_in_a_menu(3.0);
    lives_in(&mut in_a_menu, pays(), 1.2, 0.6);
    assert_eq!(in_a_menu.changes.len(), 2, "{:?}", in_a_menu.changes);
    let mut loads = away_to_look(7);
    lives_in(&mut loads, pays(), 1.2, 0.8);
    loads.ms += 1_500.0;
    lives_in(&mut loads, pays(), 1.2, 3.0);
    assert_eq!(loads.changes.len(), 2, "{:?}", loads.changes);
    let mut without_a_world = away_to_look(7);
    for _ in 0..160 {
        lives_in(&mut without_a_world, pays(), 1.2, 0.01);
        let now = without_a_world.now();
        without_a_world.worth.without_a_world.add(now, 0.0);
    }
    assert!(without_a_world.ms - 1e3 * without_a_world.changes[1].0 > 1_600.0);
    assert_eq!(without_a_world.changes.len(), 2, "{:?}", without_a_world.changes);
    let mut set = away_to_look(7);
    lives_in(&mut set, pays(), 1.2, 0.8);
    let now = set.now();
    set.worth.is_set_to(now, ([2560, 1440], 1, false));
    set.worth.is_set_to(now, ([1712, 960], 1, false));
    lives_in(&mut set, pays(), 1.2, 0.8);
    assert_eq!(set.changes.len(), 2, "{:?}", set.changes);
    let mut whole = away_to_look(7);
    lives_in(&mut whole, pays(), 1.2, 1.6);
    assert_eq!(whole.changes.len(), 3, "a look left alone ends: {:?}", whole.changes);
}

#[test]
fn what_its_threads_took_alone_in_one_place_does_not_keep_it_in_another_for_more_than_four_minutes() {
    for ((_, dice), learned) in NINE_DRAWS.into_iter().flat_map(|draw| [1.05, 1.2, 1.35].map(|learned| (draw, learned))) {
        let places = [|| BEFORE_A_SHOP_WINDOW, || A_FAST_DRIVE];
        for (place, lived) in places.into_iter().flat_map(|place| [0.9, 1.05].map(|lived| (place, lived))) {
            let mut drive = watched(Steps::Enough, 24);
            drive.dice = dice;
            let shown = lives_in(&mut drive, held_by_its_threads(15.0, 1.35), learned, 60.0);
            assert!(shown, "{learned}, {lived}: {:?}", drive.changes);
            let shown = lives_in(&mut drive, place(), lived, 600.0);
            assert!(!shown && drive.changes.len() == 2, "{learned}, {lived}: {:?}", drive.changes);
            assert!(drive.changes[1].0 - drive.changes[0].0 < 245.0, "{learned}, {lived}: {:?}", drive.changes);
        }
    }
}

#[test]
fn where_the_scene_changes_it_looks_again_at_once_but_only_once_in_four_minutes() {
    for ((_, dice), learned) in NINE_DRAWS.into_iter().flat_map(|draw| [1.2, 1.35].map(|learned| (draw, learned))) {
        let mut drive = watched(Steps::Enough, 24);
        drive.dice = dice;
        assert!(lives_in(&mut drive, held_by_its_threads(15.0, 1.35), learned, 60.0), "{learned}: {:?}", drive.changes);
        let since = drive.ms / 1e3;
        assert!(!lives_in(&mut drive, A_FAST_DRIVE, 1.05, 120.0) && drive.changes.len() == 2, "{learned}: {:?}", drive.changes);
        assert!(drive.changes[1].0 - since < 10.0, "{learned}: {since} {:?}", drive.changes);
        for images in [1.24, 1.3, 1.4] {
            let mut drive = watched(Steps::Enough, 24);
            drive.dice = dice;
            for longer in [1.0, 1.25, 0.85, 1.1, 1.35, 0.8] {
                lives_in(&mut drive, held_by_its_threads(13.0 * longer, images), learned, 30.0);
            }
            let shown = drive.with_it_ms / drive.ms;
            assert!(drive.changes.len() <= 3 && shown > 0.85, "{learned}, {images}: {shown} {:?}", drive.changes);
        }
    }
}

#[test]
fn on_a_small_processor_where_it_paid_well_it_looks_again_after_ten_minutes_or_four_once_the_scene_changed() {
    let [well, a_little_less] = [|| held_by_its_threads(15.0, 1.28), || held_by_its_threads(15.0, 1.23)];
    for (_, dice) in NINE_DRAWS {
        let drive = |processors: usize, place: Place| {
            let mut drive = watched(Steps::Enough, 24);
            (drive.dice, drive.worth.slower_alone) = (dice, slower_alone(processors));
            assert!(lives_in(&mut drive, place, 1.3, 60.0) && drive.changes.len() == 1, "{:?}", drive.changes);
            drive
        };
        let first_look = |drive: &Drive| drive.changes[1].0 - drive.changes[0].0;
        let mut stays = drive(16, well());
        assert!(lives_in(&mut stays, well(), 1.3, 900.0) && stays.changes.len() == 3, "{:?}", stays.changes);
        assert!((600.0..610.0).contains(&first_look(&stays)), "{:?}", stays.changes);
        let mut a_little = drive(16, a_little_less());
        assert!(lives_in(&mut a_little, a_little_less(), 1.3, 400.0), "{:?}", a_little.changes);
        assert!((240.0..250.0).contains(&first_look(&a_little)), "it paid less: {:?}", a_little.changes);
        for place in [|| BEFORE_A_SHOP_WINDOW, || A_FAST_DRIVE] {
            let mut goes = drive(16, well());
            assert!(!lives_in(&mut goes, place(), 1.15, 400.0) && goes.changes.len() == 2, "{:?}", goes.changes);
            assert!(first_look(&goes) < 250.0, "{:?}", goes.changes);
        }
    }
}

#[test]
fn what_its_threads_took_alone_keeps_it_down_to_the_steps_chosen_but_not_in_the_fights_under_them() {
    for ((_, dice), processors) in NINE_DRAWS.into_iter().flat_map(|draw| [12, 16].map(|processors| (draw, processors))) {
        let drive = || {
            let mut drive = watched(Steps::Enough, 24);
            (drive.dice, drive.worth.slower_alone) = (dice, slower_alone(processors));
            drive
        };
        let mut on_the_road = drive();
        assert!(lives_in(&mut on_the_road, held_by_its_threads(23.75, 1.25), 1.38, 200.0), "{:?}", on_the_road.changes);
        assert_eq!(on_the_road.changes.len(), 1, "{processors}: {:?}", on_the_road.changes);
        let mut fights = drive();
        assert!(lives_in(&mut fights, held_by_its_threads(15.0, 1.35), 1.4, 60.0), "{:?}", fights.changes);
        let mut slow_ms = 0.0;
        for (alone, card_alone, with, card, update, second) in A_PLAYER_S_FIGHTS.map(a_player_s) {
            let shown_ms = fights.with_it_ms;
            (fights.second_ms, fights.threads_alone_ms) = (Some(second), Some(alone.min(1.15 * update)));
            fights.lives((alone, card_alone, with, card, update), 1.0);
            slow_ms += if with > 1e3 / 24.0 { fights.with_it_ms - shown_ms } else { 0.0 };
        }
        assert!(slow_ms < 8e3, "{processors}: {slow_ms} ms {:?}", fights.changes);
    }
}

#[test]
fn it_does_not_look_again_where_it_pays_however_little_its_threads_take_alone() {
    for (processors, threads) in [(12, 1.28), (16, 1.15), (32, 1.05)] {
        let mut drive = watched(Steps::Enough, 24);
        drive.worth.slower_alone = slower_alone(processors);
        assert!(lives_in(&mut drive, held_by_its_threads(20.0, 1.7), threads, 600.0), "{processors}: {:?}", drive.changes);
        assert_eq!(drive.changes.len(), 1, "{processors}: {:?}", drive.changes);
    }
}

#[test]
fn what_the_title_waited_in_the_calm_keeps_it_neither_in_the_blasts_nor_where_it_loses_images() {
    let waited = |mut drive: Drive| {
        drive.second_ms = Some(13.0);
        assert!(drive.lives((25.0, 13.0, 27.5, 14.0, 15.0), 70.0), "{:?}", drive.changes);
        assert!(drive.worth.beside_its_image > 1.3, "{}", drive.worth.beside_its_image);
        drive
    };
    for drive in [watched(Steps::Enough, 24), whatever_it_gives(watched(Steps::Enough, 24))] {
        let mut drive = waited(drive);
        for (alone, card_alone, with, card, update, second) in &EXPLOSIONS[24..34] {
            drive.second_ms = Some(*second);
            drive.lives((*alone, *card_alone, *with, *card, *update), 1.0);
        }
        assert!(!drive.worth.on(), "{:?}", drive.changes);
    }
    let mut drive = waited(watched(Steps::Enough, 24));
    drive.second_ms = Some(19.0);
    assert!(!drive.lives((15.0, 14.5, 36.0, 16.0, 12.0), 20.0), "{:?}", drive.changes);
}

#[test]
fn what_the_title_waited_in_a_light_place_is_no_longer_counted_once_the_card_works_as_long() {
    for (card, waited) in [(12.0, 1.25), (13.0, 1.25), (14.0, 1.25), (15.0, 1.25)] {
        let alone = waited * card;
        let mut drive = watched(Steps::Enough, 24);
        let mut lives = |(alone, card_alone, with, card, update, second): Lived, seconds: f64| {
            drive.second_ms = Some(second);
            drive.lives((alone, card_alone, with, card, update), seconds)
        };
        assert!(!lives(CALM, 70.0), "{card}, {waited}");
        let light = (alone, card, 1.6 * alone, 1.09 * card, 0.8 * card, 1.6 * 0.97 * alone - 1.09 * card);
        assert!(lives(light, 12.0), "{card}, {waited}");
        let shown = EXPLOSIONS.iter().map(|&second| u32::from(lives(second, 1.0))).sum::<u32>();
        assert!(shown <= 18 && drive.changes.len() == 2, "{card}, {waited}: {shown} s, {:?}", drive.changes);
    }
}

fn keeps_to_the_rule_whatever_the_draw(drive: fn() -> Drive, [short, long]: [f64; 2]) {
    for draw in NINE_DRAWS {
        let calm = drawn(drive(), draw, &A_PLAYER_S_CALM.map(a_player_s));
        let least = if draw.0 > 1.0 { long } else { short };
        assert!(calm.shown >= least && calm.changes.len() <= 10, "{draw:?}: {:.2} {:?}", calm.shown, calm.changes);
        let blast = drawn(drive(), draw, &EXPLOSIONS);
        assert!(blast.least(29..45) > 40.0 && blast.changes.len() <= 4, "{draw:?}: {:?}", blast.changes);
        let fought = drawn(drive(), draw, &A_PLAYER_S_FIGHTS.map(a_player_s));
        assert!(fought.longest_under(24.0) <= 8 && fought.images > 0.98 * fought.alone, "{draw:?}: {:?}", fought.changes);
    }
}

#[test]
fn by_the_steps_alone_it_stays_in_a_player_s_calm_and_leaves_the_blasts_whatever_the_draw() {
    keeps_to_the_rule_whatever_the_draw(|| whatever_it_gives(watched(Steps::Enough, 24)), [0.9, 0.65]);
}

#[test]
fn beside_a_generator_too_and_not_as_before() {
    keeps_to_the_rule_whatever_the_draw(|| beside_a_generator(watched(Steps::Enough, 24)), [0.75, 0.6]);
    let before = drawn(beside_a_generator(watched(Steps::Unwatched, 24)), NINE_DRAWS[3], &A_PLAYER_S_CALM.map(a_player_s));
    assert!(before.shown < 0.8, "{:.2} {:?}", before.shown, before.changes);
}

#[test]
fn beside_a_generator_what_the_player_does_still_shows_no_more_than_5_ms_later() {
    let mut drive = beside_a_generator(watched(Steps::Enough, 24));
    drive.lives((25.0, 13.0, 27.5, 14.0, 21.0), 20.0);
    assert!(drive.worth.goes_by_its_loss() && drive.worth.on(), "{:?}", drive.changes);
    let (now, expected) = (drive.now(), Expected { without: 25.0, with: 27.5 });
    let told = |worth: &mut Worth, seconds: f64, later: f64| {
        worth.loses_or_answers_later(now + Duration::from_secs_f64(seconds), expected, 13.0, Some(later))
    };
    assert_eq!([0.0, 2.0, 4.0].map(|at| told(&mut drive.worth, at, 4.9)), [Verdict::Pays; 3]);
    assert_eq!([5.0, 7.0, 8.5].map(|at| told(&mut drive.worth, at, 5.1)), [Verdict::Pays, Verdict::Pays, Verdict::Later]);
    drive.worth.verdict = Verdict::Later;
    drive.worth.turned(now);
    assert_eq!(drive.worth.waits, LEFT_ALONE.least, "and it does not come back every second");
}

#[test]
fn by_the_steps_alone_the_extra_image_stays_shown_in_the_calm() {
    let fought = by_the_steps_alone(24, &[CALM; 300]);
    assert!(fought.changes.is_empty() && fought.images > 1.02 * fought.alone, "{:?}", fought.changes);
    let fought = by_the_steps_alone(24, &A_PLAYER_S_CALM.map(a_player_s));
    assert!(fought.changes.len() <= 3 && fought.images > 1.1 * fought.alone, "{:?}", fought.changes);
}

#[test]
fn the_more_steps_the_player_asks_for_the_more_of_the_explosions_are_left_to_the_title() {
    let under_thirty = |least: u32| by_the_steps_alone(least, &EXPLOSIONS).under(30.0);
    let [twenty, usual, thirty] = [20, 24, 30].map(under_thirty);
    assert!(twenty > 60 && usual < 50 && thirty < 6, "{twenty} {usual} {thirty} s");
}

#[test]
fn a_player_s_fights_measured_are_never_long_under_twenty_four_steps() {
    let lived = A_PLAYER_S_FIGHTS.map(a_player_s);
    let [before, enough, strict] = [Steps::Unwatched, Steps::Enough, Steps::Strict].map(|by_steps| fights(by_steps, &lived));
    let slow = before.under(24.0);
    for fought in [enough, strict] {
        let (seconds, longest) = (fought.under(24.0), fought.longest_under(24.0));
        assert!(2 * seconds < slow && longest <= 8, "{seconds} of {slow} s, {longest} in a row: {:?}", fought.changes);
        assert!(fought.images > 0.98 * fought.alone && fought.changes.len() <= 8, "{:?}", fought.changes);
    }
}
