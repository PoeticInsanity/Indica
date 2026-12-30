// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::host::emulated::tests::groups_as_vertices;
use super::{GraphicsState, HostPipeline, Pending, Shader, pressure};

pub(in crate::pipeline) fn once_there_is_room<T>(mut make: impl FnMut() -> T) -> T {
    const LONGEST: Duration = Duration::from_secs(60);
    let _made_for = pressure::MadeFor::begin(pressure::For::Draw);
    let from = Instant::now();
    loop {
        let made = make();
        if !pressure::take_deferred() || from.elapsed() > LONGEST {
            return made;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Pending {
    pub(in crate::pipeline) fn made_for_test(
        shaders: Vec<Arc<Shader>>,
        graphics: Option<Arc<GraphicsState>>,
        corners: Option<u32>,
    ) -> Option<Arc<Pending>> {
        let made = once_there_is_room(|| match (corners, &graphics) {
            (Some(corners), Some(g)) => groups_as_vertices(&shaders, g, corners),
            _ => HostPipeline::new(&shaders, graphics.as_deref(), false),
        })?;
        let pending = Pending { live: true, ..Pending::new(shaders, graphics) };
        assert!(pending.made.set(Some(made)).is_ok());
        Some(Arc::new(pending))
    }

    pub(in crate::pipeline) fn refused_for_test(shaders: Vec<Arc<Shader>>) -> Arc<Pending> {
        let pending = Pending { live: true, ..Pending::new(shaders, None) };
        assert!(pending.made.set(None).is_ok());
        Arc::new(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_put_off_while_the_pc_is_short_of_memory_is_made_once_there_is_room() {
        let mut asked = 0;
        let made = once_there_is_room(|| {
            asked += 1;
            if asked < 3 {
                let _ = pressure::defer();
                return None;
            }
            Some(asked)
        });
        assert_eq!(made, Some(3));
        assert_eq!(once_there_is_room(|| None::<u32>), None);
    }
}
