//! 線が動かしている値を、MIDI のつまみで取る (#585)。位置もクリップの頭も、本物のエンジンの報告から: 取るところで跳ばず、書きながらなら、
//! 書いた線も、鳴っていた値から続く。

use crate::rig::*;

/// 4 拍で、パンを -0.8 から 0.8 へ。
fn lined(writes: bool) -> Rig {
    let mut rig = Rig::armed(4.0);
    rig.run(Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: "track_mix/pan".parse().expect("target"),
        points: vec![
            "0:-0.8".parse().expect("point"),
            "4:0.8".parse().expect("point"),
        ],
    });
    let source = "1/cc-twos/21".parse().expect("source");
    let target = "track_mix/1/pan".parse().expect("target");
    rig.run(Command::MappingAdd { source, target });
    rig.map_pan();
    if !writes {
        rig.run(Command::EnvelopeArm { armed: false });
    }
    rig
}

fn pan(rig: &Rig) -> f64 {
    f64::from(rig.project().tracks[0].strip.pan)
}

/// 線が、いま鳴らしている値。クリップは、くり返す。
fn played(rig: &Rig) -> f64 {
    let at = rig.sounded().expect("a clip sounds").elapsed;
    -0.8 + 1.6 * (at % 4.0) / 4.0
}

#[test]
fn a_knob_takes_the_value_where_the_engine_plays_it() {
    for writes in [false, true] {
        // 最後のものは、2 周め。
        for wait in [130, 700, 1_390, 2_600] {
            // エンコーダー: 1 目盛りずつ、回したぶんだけ。
            let mut rig = lined(writes);
            rig.play(wait);
            let mut midi = Midi::default();
            let heard = played(&rig);
            for step in 1..=5_u8 {
                midi.turn(&mut rig, 21, 1);
                midi.apply(&mut rig);
                let wanted = heard + f64::from(step) / 64.0;
                let found = pan(&rig);
                assert!(
                    (found - wanted).abs() < 0.01,
                    "{writes} {wait} {step}: {found} {wanted}"
                );
                assert_eq!(rig.by_hand().len(), 1, "{writes} {wait} {step}");
                rig.play(40);
            }
            // ふつうのつまみ: 鳴っている値を通るまで、待つ。
            let mut rig = lined(writes);
            rig.play(wait);
            let mut midi = Midi::default();
            let heard = played(&rig);
            let place = f64::midpoint(heard, 1.0) * 127.0;
            let mut taken = None;
            for value in 0..=127_u8 {
                midi.send(&mut rig, value, true);
                if !rig.by_hand().is_empty() {
                    taken = Some(f64::from(value));
                    break;
                }
            }
            let taken = taken.expect("caught");
            assert!(
                (taken - place).abs() < 2.1,
                "{writes} {wait}: {taken} {place}"
            );
            assert!(
                (pan(&rig) - heard).abs() < 0.035,
                "{writes} {wait}: {}",
                pan(&rig)
            );
        }
    }
}

/// 書きながら回したら、書いた線は、回し始めたところで、もとの線につながる。
#[test]
fn the_line_that_is_written_goes_on_from_the_one_that_played() {
    let mut rig = lined(true);
    rig.play(700);
    let mut midi = Midi::default();
    let (from, heard) = (rig.sounded().expect("a clip sounds").elapsed, played(&rig));
    for _ in 0..10 {
        midi.turn(&mut rig, 21, 2);
        midi.apply(&mut rig);
        rig.play(30);
    }
    rig.play(1_500);
    assert_eq!(rig.refusals(), []);
    let line = |beat: f64| rig.at(PAN, beat).expect("a line");
    assert!(
        (line(from - 0.05) - heard).abs() < 0.04,
        "{} {heard}",
        line(from - 0.05)
    );
    assert!(
        (line(from + 0.02) - heard).abs() < 0.06,
        "{} {heard}",
        line(from + 0.02)
    );
    let end = heard + 20.0 / 64.0;
    assert!((pan(&rig) - end).abs() < 0.01, "{} {end}", pan(&rig));
    let highest = (0..=80)
        .map(|own| line(from + f64::from(own) / 50.0))
        .fold(f64::MIN, f64::max);
    assert!(highest > end - 0.05, "{highest} {end}");
}
