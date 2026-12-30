// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const KEEP: &str = "COROQ_PASS_ORDER_KEEP";

pub(super) const PROVED: [u64; 149] = [
    0x0072_b04d_2751_9162, 0x022e_b453_1da1_421b, 0x0560_ac64_6b35_8460, 0x058b_0f63_79a8_e312, 0x05e0_74ad_67e0_d6d6,
    0x07f4_51a1_4b13_fecb, 0x0805_5d95_e9ee_79c0, 0x0b5f_4364_e06a_b9c9, 0x0c02_8454_b585_43f0, 0x0e36_6d15_868e_17bd,
    0x0fc1_b11e_b36e_fdb2, 0x11bb_ed94_ee7a_3243, 0x11ee_b27c_2d15_980d, 0x13df_dd3b_1136_e407, 0x1426_4103_296a_a43a,
    0x14da_b98c_0164_d04f, 0x186d_e577_8eb5_55c8, 0x1a61_a99e_8379_f7d6, 0x1bdd_dac2_bd0b_6ad8, 0x1cb0_95c7_bc12_6063,
    0x1d44_9fb6_a212_a044, 0x1e29_75e5_1218_868a, 0x1e39_de85_388c_6540, 0x1f32_b230_2bce_7ce4, 0x1f69_e52b_2cb2_28b9,
    0x2431_7e78_5c86_88e3, 0x2918_22a2_79c0_7067, 0x2cc4_c197_ee29_e291, 0x2dc6_0219_2abf_6288, 0x2f03_a2df_1050_3cef,
    0x34d8_8edf_583f_3778, 0x3627_5355_4f3a_d60b, 0x38c7_35df_f962_d023, 0x3932_709b_61f0_74d0, 0x3cfb_50ad_a169_b379,
    0x3f2c_bdc7_d80c_a3da, 0x413a_52a2_e694_f25c, 0x4372_34b9_8c5d_2b7b, 0x488b_12f5_81b3_7bfc, 0x497f_59fd_986a_aebb,
    0x4996_d173_208d_83eb, 0x4c0a_c499_ad61_3809, 0x4cee_f06f_ab7b_49dc, 0x4d8f_a15c_f978_e8a9, 0x4e65_e428_0be4_7b4b,
    0x4fcf_2601_5f70_eecf, 0x51e1_9585_b475_3814, 0x5355_f05a_838b_b7e0, 0x5451_38fd_b1d9_4e1b, 0x565c_c0b3_8920_b229,
    0x570f_1473_f464_1b30, 0x5761_8bcd_8cc9_101e, 0x57b4_85c6_0897_35fa, 0x5d11_3aa6_8307_60b6, 0x5ed7_7e9e_8f08_4dea,
    0x6200_a2bc_2cf0_e9e8, 0x6336_cb37_69fc_53d7, 0x66d8_f8f6_a74f_eddb, 0x690e_2883_f9dd_25d8, 0x6a00_f3f2_f351_8924,
    0x754e_38ca_2378_a43e, 0x76fd_b58d_bf70_1cbe, 0x792a_f18f_4ca4_c474, 0x7c90_a988_1676_50a1, 0x7d16_5f43_9825_2728,
    0x7ddd_1b51_1732_d145, 0x811d_22a5_c9d7_94db, 0x8284_9f7a_6142_08eb, 0x8317_f868_2f5b_541c, 0x8463_df89_f38d_eca1,
    0x8622_32eb_24a1_ccfd, 0x8899_4c34_9604_5f51, 0x8910_6710_b9d6_23ca, 0x8dd8_d739_047f_e557, 0x8e9f_a5ed_e09d_77c5,
    0x9146_291b_38ea_9ce1, 0x91a2_a69f_10bd_3d4b, 0x91b1_0a73_e48b_2192, 0x9229_8455_bb30_ed0e, 0x92b4_790e_b4c2_9f6d,
    0x9381_f54e_c01b_7adb, 0x93cb_d0fb_e56c_13e3, 0x969c_1cef_8b78_3b39, 0x9809_b8d9_65b0_4935, 0x9ba8_6fa7_dcb9_f314,
    0x9ef9_a9d8_18b2_7236, 0xa133_bf0a_24af_f410, 0xa138_66a1_5dcd_0efb, 0xa14c_1da4_be7b_9837, 0xa217_71c1_1867_9418,
    0xa2f1_004f_8d6d_7aad, 0xa521_527a_eacc_fb0e, 0xa5b1_c338_a960_7317, 0xa929_1095_52ce_1e84, 0xaab1_b3c7_248e_e5de,
    0xac0a_990d_1e41_00f9, 0xad20_c49d_82b0_501b, 0xad33_85fe_f83f_df3c, 0xaf70_2fa3_ced4_e6be, 0xb233_a46e_b9e0_afed,
    0xb538_852f_58c9_9307, 0xb585_9071_1766_1f1b, 0xb6f9_6675_c747_d36a, 0xb7de_1a80_5fbb_ac3c, 0xba4e_20a2_fd34_8338,
    0xbdf4_38d5_731d_36cc, 0xbe54_fcb6_ed84_d9d6, 0xbf11_1839_da81_68bc, 0xbf23_e945_a2c6_6115, 0xc148_8f48_5ad6_06fb,
    0xc3ed_1564_a33b_2649, 0xcc6c_9f45_e334_afb7, 0xcdd3_d1fb_c039_32e7, 0xcedb_ff47_2d56_2f54, 0xd511_f57a_b09c_0a90,
    0xd59c_ed80_7b1b_fc3b, 0xd6c8_23b1_3694_7b10, 0xda72_acbf_805a_315d, 0xdc20_f390_c435_4fb4, 0xddff_4833_d895_caf0,
    0xde1e_5452_2d2b_85a0, 0xdede_4add_85d1_b300, 0xdf93_b9fe_80e2_b9c2, 0xe00e_837b_0c01_6d12, 0xe07a_678d_3f79_d4cd,
    0xe080_e6a7_cfb6_3a5b, 0xe10b_afd8_8a74_67ad, 0xe127_e346_9993_ae80, 0xe318_72b8_b22f_f6a9, 0xe6d8_226a_6870_f577,
    0xe74c_b994_939d_4c26, 0xe75a_b410_050a_e3e0, 0xe915_75ce_5823_8137, 0xe947_e7be_26d0_5c57, 0xeac3_d510_50d9_cc0c,
    0xec40_c284_fa47_807f, 0xee15_3b91_8d4e_f2c9, 0xef05_293f_6107_fc99, 0xef15_4ebc_9e03_d1b1, 0xf0c9_1b4d_2578_f5bf,
    0xf1be_bc47_3f49_23fc, 0xf4ec_8e2b_4d24_39f8, 0xf64b_ac83_df2e_a939, 0xf76d_0645_aef6_5f3a, 0xf9ed_5334_3e37_1f47,
    0xfd3c_748e_8403_37a9, 0xfea2_b7d3_f17b_504f, 0xff6f_df23_ce0b_9048, 0xffdb_4344_5541_c981,
];

#[cfg(test)]
thread_local! {
    pub(crate) static LISTED: std::cell::Cell<Option<&'static [u64]>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn number(program: &str) -> Option<u64> {
    (program.len() == 16).then(|| crate::host::middle::hashed(program)).flatten()
}

pub(crate) fn is_proved(program: &str) -> bool {
    number(program).is_some_and(|program| PROVED.binary_search(&program).is_ok())
}

fn kept_by(value: Option<&str>) -> (Vec<u64>, Vec<&str>) {
    let words = value.unwrap_or("").split([',', ' ']).filter(|word| !word.is_empty());
    let read = |word| u64::from_str_radix(word, 16).ok().filter(|_| word.len() == 16).ok_or(word);
    let (mut kept, mut unread) = (Vec::new(), Vec::new());
    words.map(read).for_each(|word: Result<u64, &str>| match word {
        Ok(program) => kept.push(program),
        Err(word) => unread.push(word),
    });
    kept.sort_unstable();
    kept.dedup();
    (kept, unread)
}

fn kept() -> &'static [u64] {
    static KEPT: OnceLock<Vec<u64>> = OnceLock::new();
    KEPT.get_or_init(|| {
        let value = std::env::var(KEEP).ok();
        let (kept, unread) = kept_by(value.as_deref());
        if value.is_some() {
            tracing::info!(target: "coroq_gpu::host", programs = kept.len(), ?unread, "pass order: programs kept in the title's order ({KEEP})");
        }
        kept
    })
}

fn is_taken(program: Option<u64>, every: bool, [proved, kept]: [&[u64]; 2]) -> bool {
    let within = |list: &[u64], program: &u64| list.binary_search(program).is_ok();
    program.is_some_and(|program| (every || within(proved, &program)) && !within(kept, &program))
}

pub(super) fn takes(program: &str, every: bool) -> bool {
    #[cfg(not(test))]
    let proved: &[u64] = &PROVED;
    #[cfg(test)]
    let proved: &[u64] = LISTED.get().unwrap_or(&PROVED);
    is_taken(number(program), every, [proved, kept()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_named_to_be_kept_or_never_proved_stays_in_the_title_s_order() {
        assert!(PROVED.is_sorted_by(|a, b| a < b), "looked for by halves");
        let (kept, unread) = kept_by(Some("00000000000000c3, a1,00000000000000A1 00000000000000a1,one of them"));
        assert_eq!((kept.as_slice(), unread.as_slice()), (&[0xa1, 0xc3][..], &["a1", "one", "of", "them"][..]));
        assert_eq!(kept_by(None), (Vec::new(), Vec::new()));
        let taken = |every| {
            ["00000000000000a1", "00000000000000b2", "00000000000000d4", "00000000000000b2.edited", "b2", ""]
                .map(|program| is_taken(number(program), every, [&[0xa1, 0xb2], &kept]))
        };
        assert_eq!(taken(false), [false, true, false, false, false, false]);
        assert_eq!(taken(true), [false, true, true, false, false, false]);
    }
}
