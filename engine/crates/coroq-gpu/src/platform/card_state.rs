// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::KernelAdapter;

const NODE_PERFORMANCE: i32 = 61;
const ADAPTER_PERFORMANCE: i32 = 62;
const ENGINE_3D: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NodePerformance {
    node: u32,
    physical: u32,
    frequency: u64,
    most: u64,
    most_overclocked: u64,
    voltage: u32,
    most_voltage: u32,
    most_voltage_overclocked: u32,
    transition: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdapterPerformance {
    physical: u32,
    memory: u64,
    most_memory: u64,
    most_memory_overclocked: u64,
    memory_bandwidth: u64,
    link_bandwidth: u64,
    fan: u32,
    power: u32,
    temperature: u32,
    power_state_override: u8,
}

const _: () = assert!(size_of::<NodePerformance>() == 56 && size_of::<AdapterPerformance>() == 64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CardState {
    pub core: u64,
    pub most_core: u64,
    pub memory: u64,
    pub most_memory: u64,
    pub power: u64,
    pub temperature: u64,
}

impl CardState {
    pub(crate) fn read(adapter: &KernelAdapter) -> CardState {
        let mut node = NodePerformance { node: ENGINE_3D, ..Default::default() };
        if !adapter.query(NODE_PERFORMANCE, &mut node) {
            node = NodePerformance::default();
        }
        let mut card = AdapterPerformance::default();
        if !adapter.query(ADAPTER_PERFORMANCE, &mut card) {
            card = AdapterPerformance::default();
        }
        CardState {
            core: node.frequency,
            most_core: node.most.max(node.most_overclocked),
            memory: card.memory,
            most_memory: card.most_memory,
            power: u64::from(card.power),
            temperature: u64::from(card.temperature),
        }
    }
}
