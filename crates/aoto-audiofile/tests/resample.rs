#![cfg(test)]
use aoto_audiofile::resample;
use std::f64::consts::TAU;

#[test]
fn stepped_sine_sweep() {
    // 48 → 32 kHz。通過域 0.25〜14 kHz は ±0.01 dB、16〜23.75 kHz は 75 dB 以上減衰。
    for step in (1..=56).chain(64..=95) {
        let hz = f64::from(step) * 250.;
        let sine = (0..1536).map(|i| (TAU * hz * f64::from(i) / 48000. + 0.37).sin());
        let power = resample(sine, 48000, 32000)
            .unwrap()
            .skip(128)
            .take(768)
            .map(|x| x * x)
            .sum::<f64>()
            / 384.;
        let db = 10. * power.log10();
        if step <= 56 {
            assert!(db.abs() < 0.01, "{hz} Hz: {db} dB");
        } else {
            assert!(db < -75., "{hz} Hz: {db} dB");
        }
    }
}

#[test]
fn inverse_ratio_restores_band_limited_signal() {
    let signal: Vec<_> = (0..4410)
        .map(|i| {
            let t = f64::from(i) / 44100.;
            (TAU * (300. * t + 80000. * t * t)).sin()
        })
        .collect();
    let up = resample(signal.iter().copied(), 44100, 48000).unwrap();
    let down: Vec<_> = resample(up, 48000, 44100).unwrap().collect();
    assert_eq!(signal.len(), down.len());
    // 前後のゼロ埋めが及ばない区間で最大絶対誤差を測る。
    let error = signal
        .iter()
        .zip(down)
        .skip(160)
        .take(signal.len() - 320)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f64::max);
    assert!(error < 0.0001, "{error}");
}
