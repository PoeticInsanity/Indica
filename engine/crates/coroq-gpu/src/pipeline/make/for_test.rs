// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use super::{GraphicsState, HostPipeline, Pending, Shader};

impl Pending {
    pub(in crate::pipeline) fn made_for_test(
        shaders: Vec<Arc<Shader>>,
        graphics: Option<Arc<GraphicsState>>,
    ) -> Option<Arc<Pending>> {
        let made = HostPipeline::new(&shaders, graphics.as_deref(), false)?;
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
