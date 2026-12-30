// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::Mutex;

use super::lock;
use crate::pipeline::Shader;

pub(crate) fn stores_by_address(shader: &Shader) -> bool {
    static KNOWN: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
    if let Some(&known) = lock(&KNOWN).get(&shader.hash) {
        return known;
    }
    let stores = shader.stores_by_address();
    tracing::info!(
        target: "coroq_gpu::host",
        program = %shader.hash,
        stage = shader.stage,
        "the image in the middle: {}",
        if stores { "a program writes by address, an image it runs in is drawn once" } else { "a program that jumps writes nothing by address" }
    );
    lock(&KNOWN).insert(shader.hash.clone(), stores);
    stores
}
