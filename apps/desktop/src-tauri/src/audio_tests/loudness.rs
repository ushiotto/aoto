use aoto_core::Command;
use aoto_engine::loudness::LoudnessMeter;
use aoto_ipc::{LiveLoudness, Request};

use super::*;

impl Rig {
    fn loudness(&self) -> Option<LiveLoudness> {
        let report = self.ask(&Request::Meters).expect("meters");
        report.meters.expect("meters").loudness
    }

    /// 0.1 秒ずつ `tenths` 回鳴らす。返すのは、鳴った音。
    fn sound(&self, tenths: usize) -> Vec<f32> {
        (0..tenths)
            .flat_map(|_| self.mock.pump(4_800).expect("a stream"))
            .collect()
    }
}

fn near(own: Option<f32>, told: Option<f64>) -> bool {
    matches!((own, told), (Some(own), Some(told)) if (f64::from(own) - told).abs() < 0.01)
}

/// 出てくる音を測ったものと、同じ値。読んでも消えず、止めたあとも残る。
#[test]
fn the_meters_tell_the_loudness_of_what_was_heard() {
    let rig = Rig::playing(vec![device("mock:a")]);
    assert_eq!(rig.loudness(), None, "まだ何も鳴っていない");
    let mut meter = LoudnessMeter::new(48_000);
    meter.add(&rig.sound(50));
    let told = meter.finish();
    let own = rig.loudness().expect("measured");
    assert!(near(own.integrated_lufs, told.lufs), "{own:?} {told:?}");
    assert!(
        near(own.true_peak_db, told.true_peak_db),
        "{own:?} {told:?}"
    );
    assert!(own.momentary_lufs.is_some() && own.short_term_lufs.is_some());
    assert_eq!(own.missing_ms, 0);
    assert_eq!(rig.loudness(), Some(own));
}

/// 測り直すのは、再生を始めたときと、頼まれたとき。頭出しとループでは、続ける。
#[test]
fn only_a_start_of_the_song_or_a_request_measures_anew() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.sound(20);
    let whole = |rig: &Rig| rig.loudness().expect("measured").integrated_lufs;
    assert!(whole(&rig).is_some());
    rig.edit(Command::TransportSeek {
        position: 2.0.into(),
    });
    rig.sound(1);
    assert!(whole(&rig).is_some(), "頭出し");
    rig.ask(&Request::MeterReset).expect("reset");
    let now = rig.loudness().expect("measured");
    assert_eq!((now.integrated_lufs, now.true_peak_db), (None, None));
    assert!(now.momentary_lufs.is_some(), "直近の大きさは続く");
    rig.sound(20);
    assert!(whole(&rig).is_some());
    rig.edit(Command::TransportStop);
    rig.sound(1);
    assert!(whole(&rig).is_some(), "止めても、値は残る");
    rig.edit(Command::TransportStart);
    rig.sound(1);
    assert_eq!(whole(&rig), None, "再生を始めた");
}

/// 流れを開き直しても続け、抜けたことを言う。制御側の刻みが来ないあいだに列があふれても、同じ。
#[test]
fn what_could_not_be_measured_is_told() {
    let rig = Rig::playing(vec![device("mock:a")]);
    rig.sound(20);
    let before = rig.loudness().expect("measured");
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.sound(20);
    let now = rig.loudness().expect("measured");
    assert!(now.missing_ms > 0 && now.integrated_lufs.is_some());
    assert!(now.true_peak_db >= before.true_peak_db);
    rig.ask(&Request::MeterReset).expect("reset");
    // 列は 1,024 個ぶん。刻みがあれば、あふれない。
    rig.sound(1_030);
    rig.loudness();
    rig.sound(1);
    assert_eq!(rig.loudness().expect("measured").missing_ms, 600);
    rig.ask(&Request::MeterReset).expect("reset");
    for _ in 0..3 {
        rig.sound(400);
        rig.after(1);
    }
    assert_eq!(rig.loudness().expect("measured").missing_ms, 0);
}

/// 流れが動いていなければ、値はない。頼むのは、いつでも通る。
#[test]
fn without_a_stream_there_is_no_loudness_and_asking_anew_still_works() {
    let rig = Rig::stopped(vec![device("mock:a")], Preferences::nowhere());
    assert_eq!(rig.loudness(), None);
    rig.ask(&Request::MeterReset).expect("reset");
}
