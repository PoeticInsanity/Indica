// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    PAGE_WRITECOPY, VirtualQuery,
};

use super::super::schedule::CallSite;

pub(super) const RETAIL: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
pub(super) const RETAIL_RUN_PHASES: usize = 0x43C_38A0;

#[derive(Clone, Copy)]
pub(super) struct ByteCheck {
    pub(super) name: &'static str,
    pub(super) rva: usize,
    pub(super) expected: &'static [u8],
}

const fn site(name: &'static str, rva: usize, bytes: [u8; 5]) -> CallSite {
    CallSite { name, rva, bytes }
}

pub(super) const FREE_PHASE: usize = 0x04EA_5B20;
pub(super) const FREE_PHASE_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
pub(super) const FREE_PHASE_CHECKS: [ByteCheck; 2] = [
    ByteCheck { name: "the phase release's entry", rva: FREE_PHASE, expected: &FREE_PHASE_ENTRY },
    ByteCheck {
        name: "the phase release's thread slot clear",
        rva: 0x04EA_5B43,
        expected: &[0x48, 0xC7, 0x80, 0xE8, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    },
];
pub(super) const THREAD_PHASE_SLOT: usize = 0x10E8;

pub(super) const SHARED_FILL: usize = 0x04FD_29E0;
pub(super) const SHARED_FILL_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54];
pub(super) const ASYNC_COMPUTE: usize = 0x0A94_3959;

pub(super) const LIGHTING_BODY: usize = 0x015B_4AB0;
pub(super) const LIGHTING_EPILOG: usize = 0x015B_6D84;
pub(super) const LIGHTING_BODY_END: usize = 0x015B_6E83;
pub(super) const LIGHTING_PHASE: usize = 0x015B_4AA0;
pub(super) const LIGHTING_A2_START: usize = 0x015B_5120;
pub(super) const LIGHTING_B_START: usize = 0x015B_5C3C;
pub(super) const LIGHTING_C_START: usize = 0x015B_63AB;
pub(super) const LIGHTING_FLAG_CELL: usize = 0x08FD_C570;
pub(super) const P11_BODY: usize = 0x0125_8AE0;
pub(super) const P11_BODY_END: usize = 0x0125_93CB;
pub(super) const P11_PHASE: usize = 0x0125_8AD0;
pub(super) const P11_B_START: usize = 0x0125_90B2;
pub(super) const P11_CLEANUP: usize = 0x0125_9370;
pub(super) const P11_LIST_CLEARED: usize = 0x0327_70F1;
pub(super) const ENTER_PHASE: usize = 0x0036_9A80;

pub(super) const FRAME_INDEX: usize = 0x0533_AD50;
pub(super) const FRAMES: usize = 0x0842_0E30;
pub(super) const FRAME_SIZE: usize = 0x0003_68E0;
pub(super) const FRAME_LIST_COUNT: usize = 0x0410;

pub(super) const MARKER: usize = 0x0036_9A50;
pub(super) const SET_VIEWPORT: usize = 0x0500_3EE0;
pub(super) const BIND_DEPTH_VIEW: usize = 0x050C_CB70;
pub(super) const LOCK_TARGETS: usize = 0x052D_22E0;
pub(super) const RESOLVE_49B: usize = 0x0329_8510;
pub(super) const LIGHT_REFLECTIONS: usize = 0x0359_A320;
pub(super) const MIRROR_VIEW_BIND: usize = 0x0202_E7D0;
pub(super) const MIRROR_FLAGS_ID: usize = 0x0765_8A00;
pub(super) const MIRROR_FLAGS: usize = 0x0765_8974;
pub(super) const MIRROR_BLEND_ID: usize = 0x0765_8A02;
pub(super) const MIRROR_WEIGHTS_OF: usize = 0x025E_85C0;
pub(super) const MIRROR_TAU_OF: usize = 0x025E_6980;
pub(super) const TITLE_EXPF: usize = 0x05F4_0780;
pub(super) const MIRROR_STEP: usize = 0x0A94_3794;
pub(super) const BIND_GBUFFERS: usize = 0x050D_0D10;
pub(super) const BIND_CONSTANTS_1: usize = 0x001D_9C50;
pub(super) const BIND_CONSTANTS_2: usize = 0x001D_9CF0;
pub(super) const BIND_GI_CONSTANTS: usize = 0x0357_4440;
pub(super) const BIND_TARGET_GLOBAL: usize = 0x050C_C3C0;
pub(super) const SET_SCALE_CONSTANTS: usize = 0x0533_8CA0;
pub(super) const SET_LIGHT_CONSTANTS: usize = 0x0533_8C90;
pub(super) const SET_SIZE_CONSTANTS: usize = 0x050D_3DA0;
pub(super) const SET_SUN_CONSTANTS: usize = 0x050C_C340;
pub(super) const SET_TIMED_CONSTANTS: usize = 0x0118_1300;
pub(super) const SET_DRAW_MODE: usize = 0x04ED_7E40;
pub(super) const SKY: usize = 0x0327_8690;
pub(super) const SKY_VALUE: usize = 0x0049_6FC0;
pub(super) const SCENE_UAV: usize = 0x0542_5710;
pub(super) const TRACK_REQUEST: usize = 0x04DB_CE00;
pub(super) const TEXTURE_LIMIT: usize = 0x0A94_3AB8;
pub(super) const STATIC_CONSTANTS: [(usize, usize); 2] = [(0x0876_A790, 0x0876_A750), (0x0876_F2E0, 0x0876_F2A0)];

pub(super) const LIGHT_VP: CallSite = site("the lighting viewport's setter", 0x015B_4B3A, [0xE8, 0xA1, 0xF3, 0xA4, 0x03]);
pub(super) const LIGHT_3F: CallSite = site("lighting marker 0x3f", 0x015B_4B71, [0xE8, 0xDA, 0x4E, 0xDB, 0xFE]);
pub(super) const LIGHT_5120: CallSite = site("the lighting depth view bind", 0x015B_5120, [0xE8, 0x4B, 0x7A, 0xB1, 0x03]);
pub(super) const MIRROR_WEIGHTS: CallSite = site("the mirror weights upload", 0x025E_852E, [0xE8, 0x2D, 0x4F, 0x85, 0x02]);
pub(super) const LIGHT_47: CallSite = site("lighting marker 0x47", 0x015B_58AE, [0xE8, 0x9D, 0x41, 0xDB, 0xFE]);
pub(super) const LIGHT_48: CallSite = site("lighting marker 0x48", 0x015B_5C14, [0xE8, 0x37, 0x3E, 0xDB, 0xFE]);
pub(super) const LIGHT_49: CallSite = site("lighting marker 0x49", 0x015B_5C66, [0xE8, 0xE5, 0x3D, 0xDB, 0xFE]);
pub(super) const LIGHT_49B: CallSite = site("the lighting resolve after 0x49", 0x015B_6207, [0xE8, 0x04, 0x23, 0xCE, 0x01]);
pub(super) const LIGHT_62EB: CallSite = site("the lighting of the reflections", 0x015B_62EB, [0xE8, 0x30, 0x40, 0xFE, 0x01]);
pub(super) const LIGHT_63B4: CallSite = site("the lighting target lock", 0x015B_63B4, [0xE8, 0x27, 0xBF, 0xD1, 0x03]);
pub(super) const LIGHT_4E: CallSite = site("lighting marker 0x4e", 0x015B_644A, [0xE8, 0x01, 0x36, 0xDB, 0xFE]);
pub(super) const P11_58: CallSite = site("phase 11 marker 0x58", 0x0125_8B62, [0xE8, 0xE9, 0x0E, 0x11, 0xFF]);
pub(super) const P11_6D: CallSite = site("phase 11 marker 0x6d", 0x0125_90BA, [0xE8, 0x91, 0x09, 0x11, 0xFF]);
pub(super) const P11_ENTER: CallSite = site("phase 11's entry", 0x002E_6E7F, [0xE8, 0xFC, 0x2B, 0x08, 0x00]);
pub(super) const P11_SKY: CallSite = site("phase 11's sky", 0x0125_912D, [0xE8, 0x5E, 0xF5, 0x01, 0x02]);
pub(super) const SKY_VALUE_READ: CallSite =
    site("phase 0x28's read of the sky's value", 0x011A_9284, [0xE8, 0x37, 0xDD, 0x2E, 0xFF]);
pub(super) const P11_LIST_CLEAR: CallSite = site("phase 11's list clear", 0x0327_70D1, [0xE8, 0x7A, 0x3C, 0x0C, 0x02]);

pub(super) const MIRROR_UPLOAD: ByteCheck = ByteCheck {
    name: "the mirror weights upload",
    rva: 0x04E3_D460,
    expected: &[0x48, 0x81, 0xC1, 0x80, 0x27, 0x01, 0x00, 0xE9, 0x54, 0xA4, 0x1F, 0xFB],
};
pub(super) const MIRROR_NOTIFY: ByteCheck = ByteCheck {
    name: "the mirror weights notification",
    rva: 0x04DA_8E20,
    expected: &[0x0F, 0xB7, 0xD2, 0x41, 0xB1, 0x01, 0xC1, 0xEA, 0x02, 0xE9, 0xE2, 0xDC, 0x25, 0xFB],
};

pub(super) const LIGHT_2WAY_CHECKS: [ByteCheck; 7] = [
    MIRROR_UPLOAD,
    MIRROR_NOTIFY,
    ByteCheck {
        name: "the mirror weights upload's arguments",
        rva: 0x025E_851B,
        expected: &[
            0x4C, 0x8D, 0x44, 0x24, 0x20, 0x41, 0xB9, 0x30, 0x00, 0x00, 0x00, 0x89, 0xF2, 0xC1, 0xEB, 0x02, 0x48,
            0x89, 0xF9,
        ],
    },
    ByteCheck {
        name: "the mirror weights notification and clear",
        rva: 0x025E_8533,
        expected: &[
            0x48, 0x89, 0xF9, 0x89, 0xF2, 0x49, 0x89, 0xC0, 0xE8, 0xE0, 0x08, 0x7C, 0x02, 0x66, 0xC7, 0x84, 0x5F,
            0xC0, 0x70, 0x00, 0x00, 0x00, 0x00,
        ],
    },
    ByteCheck {
        name: "the lighting viewport and its saved slot",
        rva: 0x015B_4B2B,
        expected: &[0x48, 0x8D, 0x8B, 0x80, 0x07, 0x00, 0x00, 0x48, 0x89, 0x8C, 0x24, 0x98, 0x00, 0x00, 0x00],
    },
    ByteCheck { name: "the lighting body", rva: LIGHTING_BODY, expected: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54] },
    ByteCheck {
        name: "the lighting epilog",
        rva: LIGHTING_EPILOG,
        expected: &[0xE8, 0xF7, 0x65, 0xA7, 0x00, 0xE8, 0xD2, 0xD3, 0xA4, 0x03],
    },
];

const SCALE_SETTER: ByteCheck = ByteCheck {
    name: "the scale constants' setter",
    rva: SET_SCALE_CONSTANTS,
    expected: &[0x53, 0x48, 0x83, 0xEC, 0x30, 0xC5, 0xFA, 0x10, 0x05, 0x2B, 0xE2, 0xC8, 0x00, 0x89, 0xCB],
};
const LIGHT_SETTER: ByteCheck =
    ByteCheck { name: "the light constants' setter", rva: SET_LIGHT_CONSTANTS, expected: &[0xE9, 0x1B, 0x07, 0x00, 0x00] };
const DRAW_MODE_PLACE: ByteCheck = ByteCheck {
    name: "the draw mode's place in the thread block",
    rva: 0x04ED_7E89,
    expected: &[0x48, 0x8B, 0x00, 0x89, 0x88, 0xF8, 0x11, 0x00, 0x00, 0xC3],
};

pub(super) const LIGHTING_DRAW_MODE_SET: ByteCheck = ByteCheck {
    name: "the draw mode the lighting sets",
    rva: 0x00FE_4A71,
    expected: &[0xB9, 0x03, 0x00, 0x00, 0x00, 0xE8, 0xC5, 0x33, 0xEF, 0x03],
};
pub(super) const LIGHTING_CONSTANTS_SET: ByteCheck = ByteCheck {
    name: "the constants the lighting sets ahead of its parts",
    rva: 0x015B_4DC6,
    expected: &[
        0xC5, 0xF9, 0x6E, 0x05, 0x0A, 0x21, 0xA1, 0x04, 0xE8, 0x6D, 0x75, 0xB1, 0x03, 0xE8, 0xB8, 0x3E, 0xD8, 0x03,
    ],
};
pub(super) const LIGHTING_SCALE_SET: ByteCheck = ByteCheck {
    name: "the scale set ahead of lighting part B",
    rva: 0x00CD_C5AF,
    expected: &[0xB1, 0x01, 0xE8, 0xEA, 0xC6, 0x65, 0x04],
};

pub(super) const LIGHTING_FIRST_PASS: ByteCheck = ByteCheck {
    name: "the lighting pass that sets the timed constants",
    rva: 0x015B_4C21,
    expected: &[0xE8, 0xCA, 0xDA, 0x06, 0x01],
};
pub(super) const TIMED_CONSTANTS_SET: ByteCheck = ByteCheck {
    name: "the timed constants the lighting sets",
    rva: 0x0262_2917,
    expected: &[0xE8, 0xE4, 0xE9, 0xB5, 0xFE],
};

pub(super) const LIGHT_STATE_CHECKS: [ByteCheck; 10] = [
    LIGHTING_DRAW_MODE_SET,
    LIGHTING_CONSTANTS_SET,
    LIGHTING_SCALE_SET,
    LIGHTING_FIRST_PASS,
    TIMED_CONSTANTS_SET,
    ByteCheck {
        name: "the timed constants' setter",
        rva: SET_TIMED_CONSTANTS,
        expected: &[0x56, 0x48, 0x81, 0xEC, 0x90, 0x00, 0x00, 0x00],
    },
    ByteCheck {
        name: "the sun constants' setter",
        rva: SET_SUN_CONSTANTS,
        expected: &[0xB2, 0x01, 0xE9, 0x49, 0x0C, 0x00, 0x00],
    },
    SCALE_SETTER,
    LIGHT_SETTER,
    DRAW_MODE_PLACE,
];

pub(super) const LIGHT_49_PREFIX: ByteCheck =
    ByteCheck { name: "lighting part B's start", rva: LIGHTING_B_START, expected: &[0x8B, 0x05, 0xEA, 0x2E, 0x85, 0x05] };

pub(super) const LIGHT_3WAY_CHECKS: [ByteCheck; 1] = [ByteCheck {
    name: "lighting part C's start",
    rva: LIGHTING_C_START,
    expected: &[0x49, 0x8B, 0x4D, 0x00, 0xBA, 0x01, 0x00, 0x00, 0x00],
}];

pub(super) const LIGHT_4WAY_CHECKS: [ByteCheck; 5] = [
    ByteCheck {
        name: "the lighting flag's load",
        rva: 0x015B_4DD8,
        expected: &[
            0x48, 0x8B, 0x05, 0x91, 0x77, 0xA2, 0x07, 0x48, 0x83, 0xB8, 0x48, 0x02, 0x00, 0x00, 0x00, 0x40, 0x0F,
            0x95, 0xC7, 0x83, 0x78, 0x08, 0x00, 0x40, 0x0F, 0x95, 0xC6,
        ],
    },
    ByteCheck { name: "the lighting flag's and", rva: 0x015B_4E09, expected: &[0x40, 0x20, 0xF7] },
    ByteCheck { name: "the lighting flag's first test", rva: 0x015B_57E8, expected: &[0x40, 0x84, 0xFF] },
    ByteCheck { name: "the lighting flag's second test", rva: 0x015B_5875, expected: &[0x40, 0x84, 0xFF] },
    ByteCheck { name: "the lighting flag's third test", rva: 0x015B_59EA, expected: &[0x40, 0x84, 0xFF] },
];

pub(super) const P11_LIST_CLEAR_REST: ByteCheck = ByteCheck {
    name: "the rest of phase 11's list clear",
    rva: 0x0327_70D6,
    expected: &[
        0x89, 0xC0, 0x48, 0x8D, 0x0D, 0x51, 0x9D, 0x1A, 0x05, 0x48, 0x69, 0xC0, 0xE0, 0x68, 0x03, 0x00, 0xC7, 0x84,
        0x08, 0x10, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ],
};

pub(super) const P11_CHECKS: [ByteCheck; 18] = [
    P11_LIST_CLEAR_REST,
    ByteCheck { name: "what follows phase 11's list clear", rva: P11_LIST_CLEARED, expected: &[0x48, 0x8B, 0x4E, 0x08] },
    ByteCheck {
        name: "the frame's index",
        rva: 0x0533_AD79,
        expected: &[
            0x8B, 0x15, 0xFD, 0x0D, 0x16, 0x03, 0x48, 0x8B, 0x08, 0xB8, 0x01, 0x00, 0x00, 0x00, 0x29, 0xD0, 0xF6, 0x81,
            0xD8, 0x12, 0x00, 0x00, 0x06, 0x0F, 0x44, 0xC2,
        ],
    },
    ByteCheck {
        name: "the arguments of phase 11's entry",
        rva: 0x002E_6E75,
        expected: &[0x83, 0xFA, 0x0B, 0x48, 0x89, 0xCE, 0x41, 0x0F, 0x94, 0xC0],
    },
    ByteCheck {
        name: "the phase entry's wait",
        rva: 0x0036_9AAF,
        expected: &[
            0x84, 0xDB, 0x74, 0x15, 0x8A, 0x8F, 0x61, 0x07, 0x00, 0x00, 0x48, 0x8B, 0x97, 0x70, 0x07, 0x00, 0x00, 0x41,
            0x89, 0xF0, 0xE8, 0x08, 0x53, 0xF2, 0x02,
        ],
    },
    SCALE_SETTER,
    LIGHT_SETTER,
    ByteCheck {
        name: "the draw mode phase 11 sets",
        rva: 0x0060_F28B,
        expected: &[0xB9, 0x03, 0x00, 0x00, 0x00, 0xE8, 0xAB, 0x8B, 0x8C, 0x04],
    },
    DRAW_MODE_PLACE,
    ByteCheck {
        name: "the sky value's getter",
        rva: SKY_VALUE,
        expected: &[
            0x48, 0x83, 0xEC, 0x28, 0xE8, 0x87, 0x3D, 0xEA, 0x04, 0x89, 0xC0, 0x48, 0x8D, 0x0D, 0x2E, 0x70, 0xFF, 0x07,
            0x48, 0x6B, 0xC0, 0x34, 0xC5, 0xFA, 0x10, 0x44, 0x08, 0x2C, 0x48, 0x83, 0xC4, 0x28, 0xC3,
        ],
    },
    ByteCheck {
        name: "the size constants' setter",
        rva: SET_SIZE_CONSTANTS,
        expected: &[0x48, 0x83, 0xEC, 0x48, 0x48, 0x8B, 0x05, 0x2D, 0xC6, 0x57, 0x02, 0x48, 0x8B, 0x48, 0x08],
    },
    ByteCheck { name: "the scene colour view's getter", rva: SCENE_UAV, expected: &[0x48, 0x8B, 0x05, 0x41, 0x04, 0x24, 0x02, 0xC3] },
    ByteCheck {
        name: "the resource tracker",
        rva: TRACK_REQUEST,
        expected: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53],
    },
    ByteCheck {
        name: "phase 11's scene colour request",
        rva: 0x0125_9248,
        expected: &[
            0x49, 0x8B, 0x3F, 0xE8, 0xC0, 0xC4, 0x1C, 0x04, 0x48, 0x85, 0xC0, 0x74, 0x40, 0x4C, 0x8B, 0x40, 0x08,
            0x41, 0x0F, 0xB7, 0x48, 0x12, 0xFF, 0xC9, 0x66, 0x3B, 0x0D, 0x51, 0xA8, 0x6E, 0x09, 0x73, 0x2C, 0x0F,
            0xB7, 0x48, 0x16, 0x4C, 0x8D, 0x4C, 0x24, 0x48, 0xB2, 0x01, 0x66, 0x41, 0x89, 0x49, 0x04, 0x48, 0x89,
            0xF9, 0x8B, 0x40, 0x12, 0x41, 0x89, 0x01, 0xC6, 0x87, 0xA4, 0x21, 0x01, 0x00, 0x01, 0x66, 0xC7, 0x44,
            0x24, 0x20, 0x05, 0x01, 0xE8, 0x6B, 0x3B, 0xB6, 0x03,
        ],
    },
    ByteCheck { name: "the phase 11 body", rva: P11_BODY, expected: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57] },
    ByteCheck { name: "phase 11 part B's start", rva: P11_B_START, expected: &[0x49, 0x8B, 0x0F, 0xBA, 0x6D, 0x00, 0x00, 0x00] },
    ByteCheck {
        name: "the phase 11 cleanup and epilog",
        rva: P11_CLEANUP,
        expected: &[0xE8, 0x9B, 0x62, 0xDB, 0x00, 0x48, 0x89, 0xF1, 0xBA, 0xCA, 0x33, 0x36, 0x2F],
    },
    ByteCheck {
        name: "the render targets' end",
        rva: 0x004A_DDF0,
        expected: &[0x80, 0xB9, 0x7C, 0x23, 0x01, 0x00, 0x01, 0x75, 0x07, 0xC6, 0x81, 0x7C, 0x23, 0x01, 0x00, 0x00, 0xC3],
    },
];

const TLS_LOAD_LEN: usize = 9;
const TLS_RCX_LOAD: [u8; TLS_LOAD_LEN] = [0x65, 0x48, 0x8B, 0x0C, 0x25, 0x58, 0x00, 0x00, 0x00];
const TLS_CALL_TAIL: [u8; 4] = [0x0F, 0x1F, 0x40, 0x00];
const TLS_RCX_LEA: [u8; 3] = [0x48, 0x8D, 0x89];
const TLS_RCX_THUNK_LEN: usize = 17;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) unsafe fn verify(base: usize, checks: &[ByteCheck]) -> Result<(), String> {
    for check in checks {
        let found = unsafe { std::slice::from_raw_parts((base + check.rva) as *const u8, check.expected.len()) };
        if found != check.expected {
            return Err(format!(
                "{} at title+{:#x} is {}, not {}",
                check.name,
                check.rva,
                hex(found),
                hex(check.expected)
            ));
        }
    }
    Ok(())
}

fn readable(at: usize, len: usize) -> bool {
    let Some(end) = at.checked_add(len) else {
        return false;
    };
    let mut info = std::mem::MaybeUninit::<MEMORY_BASIC_INFORMATION>::zeroed();
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
    if unsafe { VirtualQuery(at as *const _, info.as_mut_ptr(), size) } < size {
        return false;
    }
    let info = unsafe { info.assume_init() };
    let read = PAGE_READONLY
        | PAGE_READWRITE
        | PAGE_WRITECOPY
        | PAGE_EXECUTE
        | PAGE_EXECUTE_READ
        | PAGE_EXECUTE_READWRITE
        | PAGE_EXECUTE_WRITECOPY;
    let region_end = (info.BaseAddress as usize).saturating_add(info.RegionSize);
    info.State == MEM_COMMIT
        && info.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0
        && info.Protect & read != 0
        && at >= info.BaseAddress as usize
        && end <= region_end
}

fn rcx_thunk(bytes: &[u8]) -> bool {
    let Ok(bytes) = <&[u8; TLS_RCX_THUNK_LEN]>::try_from(bytes) else {
        return false;
    };
    let displacement = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    bytes[..TLS_LOAD_LEN] == TLS_RCX_LOAD
        && bytes[TLS_LOAD_LEN..TLS_LOAD_LEN + 3] == TLS_RCX_LEA
        && displacement != 0
        && displacement % 8 == 0
        && bytes[16] == 0xC3
}

fn rcx_tls_load(at: usize, bytes: &[u8]) -> bool {
    let Ok(bytes) = <&[u8; TLS_LOAD_LEN]>::try_from(bytes) else {
        return false;
    };
    if *bytes == TLS_RCX_LOAD {
        return true;
    }
    if bytes[0] != 0xE8 || bytes[5..] != TLS_CALL_TAIL {
        return false;
    }
    let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    if rel == 0 {
        return false;
    }
    let thunk = (at + 5).wrapping_add_signed(rel as isize);
    readable(thunk, TLS_RCX_THUNK_LEN)
        && rcx_thunk(unsafe { std::slice::from_raw_parts(thunk as *const u8, TLS_RCX_THUNK_LEN) })
}

pub(super) unsafe fn verify_tls_load(base: usize, check: &ByteCheck) -> Result<(), String> {
    let at = base + check.rva;
    let found = unsafe { std::slice::from_raw_parts(at as *const u8, check.expected.len() + TLS_LOAD_LEN) };
    let (prefix, load) = found.split_at(check.expected.len());
    if prefix != check.expected || !rcx_tls_load(at + check.expected.len(), load) {
        return Err(format!(
            "{} at title+{:#x} is {}, not {} and the thread block's load",
            check.name,
            check.rva,
            hex(found),
            hex(check.expected)
        ));
    }
    Ok(())
}
