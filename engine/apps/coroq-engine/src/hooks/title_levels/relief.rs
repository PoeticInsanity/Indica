// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::settings::levels::SURFACE_RELIEF;

pub(super) fn applied(_: usize) {
    coroq_hle::surface_relief::choose(SURFACE_RELIEF.level());
}
