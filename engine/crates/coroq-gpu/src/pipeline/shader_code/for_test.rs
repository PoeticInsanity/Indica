// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use coroq_shader::UsedResource;
use coroq_shader::emit::HostShader;

use super::super::host::GraphicsState;
use super::super::{ContainerBytes, FUNCTIONS, PIPELINE_INTERFACES, Pipeline, make};
use super::{ListReads, Recipe, Shader, Slot, Translated, lists_as_read};
use crate::device::object::{self, Object, PIPELINE, This};

const PLAIN: Recipe = Recipe { edited: false, quad: false, lean: false, fixed_rows: false };

impl Shader {
    pub(crate) fn of_host_for_test(
        stage: &'static str,
        number: u64,
        host: HostShader,
        used: Vec<UsedResource>,
        stores: bool,
    ) -> Arc<Shader> {
        let translated = Translated {
            host,
            used,
            stores,
            stores_by_address: false,
            stores_images: stores,
            threads: (stage == "compute").then_some([8, 8, 1]),
            replaced: false,
            code: Slot::InPlace(Some(PLAIN)),
        }
        .sealed();
        Arc::new(Shader {
            stage,
            hash: format!("{number:016x}"),
            container: ContainerBytes::copy(b"a program of the bench"),
            prune: None,
            fp16: 0,
            fixed_rows: false,
            effects: Some(0),
            carries: OnceLock::from(0),
            translated: OnceLock::from(Some(translated)),
            original: OnceLock::new(),
            quad: OnceLock::new(),
            lean: Default::default(),
        })
    }

    pub(crate) fn that_reads_for_test(self: Arc<Shader>, entries: Vec<(u8, u32)>) -> Arc<Shader> {
        let Some(Some(Translated { code: Slot::Apart(code), .. })) = self.translated.get() else {
            unreachable!("a program without its code")
        };
        assert!(code.lists.set(lists_as_read().then(|| ListReads::of(entries))).is_ok());
        self
    }

    pub(crate) fn pipeline_for_test(shaders: Vec<Arc<Shader>>, graphics: Option<Arc<GraphicsState>>) -> Option<This> {
        let host = make::Pending::made_for_test(shaders.clone(), graphics, None)?;
        Some(Self::handed_out_for_test(shaders, host))
    }

    pub(crate) fn groups_as_vertices_for_test(
        shaders: Vec<Arc<Shader>>,
        graphics: Arc<GraphicsState>,
        corners: u32,
    ) -> Option<This> {
        let host = make::Pending::made_for_test(shaders.clone(), Some(graphics), Some(corners))?;
        Some(Self::handed_out_for_test(shaders, host))
    }

    pub(crate) fn refused_pipeline_for_test(shaders: Vec<Arc<Shader>>) -> This {
        let host = make::Pending::refused_for_test(shaders.clone());
        Self::handed_out_for_test(shaders, host)
    }

    fn handed_out_for_test(shaders: Vec<Arc<Shader>>, host: Arc<make::Pending>) -> This {
        let pipeline = Box::new(Pipeline {
            object: Object::new(&FUNCTIONS),
            packet: [0; 8],
            host,
            quad: OnceLock::new(),
            builder: false,
            shaders,
            bound: AtomicBool::new(false),
            forms: OnceLock::new(),
        });
        let mut out = std::ptr::null();
        assert_eq!(object::hand_out(PIPELINE, pipeline, &PIPELINE_INTERFACES[0], &PIPELINE_INTERFACES, &mut out), 0);
        out
    }
}
