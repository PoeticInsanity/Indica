// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Decoder;
use opus_pure::OpusDecoder;

const MAX_FRAMES: usize = 5760;

#[test]
fn an_empty_celt_frame_is_silence_in_both_decoders() {
    let silence = [0xfc];
    for channels in [1, 2] {
        let mut lib = Decoder::new(48_000, channels).unwrap();
        let mut pure = OpusDecoder::new(48_000, channels).unwrap();
        let mut a = vec![1.0f32; channels * MAX_FRAMES];
        let mut b = vec![1.0f32; channels * MAX_FRAMES];
        assert_eq!(lib.decode(&silence, MAX_FRAMES, &mut a), Ok(960));
        assert_eq!(pure.decode(&silence, MAX_FRAMES, &mut b).ok(), Some(960));
        assert!(a[..channels * 960].iter().all(|&s| s == 0.0));
        assert!(b[..channels * 960].iter().all(|s| s.is_finite()));
        assert!(a[channels * 960..].iter().all(|&s| s == 1.0));
    }
}

#[test]
fn encoded_packets_decode_alike_in_both_decoders() {
    for channels in [1, 2] {
        let mut lib = Decoder::new(48_000, channels).unwrap();
        let mut pure = OpusDecoder::new(48_000, channels).unwrap();
        let mut a = vec![0.0f32; channels * MAX_FRAMES];
        let mut b = vec![0.0f32; channels * MAX_FRAMES];
        let (mut signal, mut error) = (0.0f64, 0.0f64);
        for packet in super::tests::packets(channels) {
            let n = lib.decode(&packet, MAX_FRAMES, &mut a).unwrap();
            assert_eq!(n, 960);
            assert_eq!(pure.decode(&packet, MAX_FRAMES, &mut b).ok(), Some(n));
            for (&x, &y) in a[..channels * n].iter().zip(&b[..channels * n]) {
                assert!(x.is_finite() && y.is_finite());
                signal += f64::from(x).powi(2);
                error += f64::from(x - y).powi(2);
            }
        }
        assert!(signal > 0.0);
        let snr = 10.0 * (signal / error.max(f64::MIN_POSITIVE)).log10();
        eprintln!("{channels} channel(s): libopus against opus-pure, {snr:.1} dB");
        assert!(snr > 20.0, "{channels} channel(s): {snr:.1} dB");
    }
}
