//! 演奏を曲に録るのを、アプリ本体のつなぎ方のまま、端から端まで。道具は録音のテスト ([`Studio`]) と同じ。
//! コールバックの中身は `Mock::pump_out` が `assert_no_alloc` の中で呼ぶので、印を書く道が確保も解放もしないことも、ここで通る。

use aoto_core::{FollowDeed, FollowUnit};
use aoto_ipc::SongRecorded;

use super::*;

const START: Request = Request::SongRecordStart { expected: ANY };
const STOP: Request = Request::SongRecordStop {
    turn: None,
    expected: ANY,
};
/// 1 拍 (120 BPM) のブロック数。
const BEAT: usize = 50;

/// 曲の配置: 名前、始まり、終わり、オフセット。
type Song = Vec<(String, f64, f64, f64)>;

impl Studio {
    /// トラック 2 に、4 拍のクリップが 2 つ (A と B)。
    fn with_clips(name: &str) -> Self {
        let studio = Self::new(&format!("performing-{name}"));
        studio.edit(Command::TrackAdd {
            name: "Lead".to_owned(),
        });
        for (scene, name) in ["A", "B"].into_iter().enumerate() {
            studio.edit(Command::ClipSet {
                track: 2.into(),
                scene: (scene + 1).into(),
                name: name.to_owned(),
            });
        }
        studio
    }

    fn launch(&self, scene: usize) {
        self.edit(Command::ClipLaunch {
            track: 2.into(),
            scene: scene.into(),
        });
    }

    /// `blocks` ブロック進める。アプリの刻みは、50 ミリ秒ごと。返すのは、画面に知らせた依頼。
    fn perform(&mut self, blocks: usize) -> Vec<Request> {
        let mut told = Vec::new();
        for _ in 0..blocks {
            self.roll(1);
            if self.blocks.is_multiple_of(5) {
                let Some((_, request)) = self.state.tend_performance().view else {
                    continue;
                };
                told.push(request);
            }
        }
        told
    }

    fn song(&self) -> Song {
        let view = self.run(&Request::Show);
        let all = view.project.tracks[1].song.iter();
        all.map(|own| {
            let beats = [own.start, own.end, own.offset].map(aoto_core::Beats::to_f64);
            (own.clip.name.clone(), beats[0], beats[1], beats[2])
        })
        .collect()
    }

    fn performed(&self) -> SongRecorded {
        let view = self.run(&Request::Show);
        assert!(view.song_recording.is_none());
        *view.song_recorded.expect("a result")
    }
}

fn placed(all: &[(&str, f64, f64)]) -> Song {
    let each = all.iter();
    each.map(|(name, start, end)| ((*name).to_owned(), *start, *end, 0.0))
        .collect()
}

/// 止まっている曲で頼み、起動して、替えて、終える。境界の拍ちょうどに並び、Undo 1 回で消える。
#[test]
fn launches_become_placements_on_their_beats() {
    let mut studio = Studio::with_clips("performed");
    studio.run(&START);
    assert_eq!(studio.perform(20), []);
    studio.launch(1);
    assert_eq!(studio.perform(BEAT * 5), std::slice::from_ref(&START));
    assert!(studio.run(&Request::Show).dirty);
    // 次の小節の頭 (8 拍) を待つ。
    studio.launch(2);
    assert_eq!(studio.perform(BEAT * 5), []);
    let view = studio.run(&STOP);
    let result = *view.song_recorded.expect("a result");
    assert_eq!((result.end, result.placed), (TakeEnd::Asked, 2));
    let end = result.to.expect("an end");
    assert!((10.0..10.1).contains(&end), "{end}");
    assert_eq!(studio.song(), placed(&[("A", 0.0, 8.0), ("B", 8.0, end)]));
    studio.edit(Command::Undo);
    assert_eq!(studio.song(), []);
    // すぐ次も録れる。
    studio.perform(5);
    studio.run(&START);
}

/// 書き出しのスレッドの 1 周で、演奏の途中のものが復旧用の記録に入る。本物の再生位置の報告から作る。
#[test]
fn a_running_performance_reaches_the_journal() {
    let mut studio = Studio::with_clips("drafted");
    studio.run(&START);
    studio.launch(1);
    studio.perform(BEAT * 5);
    studio
        .state
        .draft_the_performance(std::time::Duration::from_secs(4));
    // 後始末なしで捨てて、同じフォルダで起動し直す。
    let recovery = studio.dir.join("recovery");
    let start = |recovery| {
        let audio = Controller::new(Mock::with(Vec::new()), Preferences::nowhere(), || 0);
        AppState::starting_from(Session::default(), audio, recovery)
    };
    studio.state = start(Err("gone"));
    studio.state = start(Ok(recovery.as_path()));
    let journal = studio.run(&Request::Show).recovery[0].journal;
    let view = studio.run(&Request::Recover {
        journal,
        force: false,
        expected: ANY,
    });
    let own = view.recovered.expect("work").performance;
    let own = own.expect("a performance");
    assert_eq!((own.placed, own.problem), (1, None));
    let song = studio.song();
    let [(name, start, end, _)] = song.as_slice() else {
        panic!("{song:?}");
    };
    assert_eq!((name.as_str(), *start), ("A", 0.0));
    // いまの位置まで (刻みは 50 ミリ秒ごと)。
    assert!((4.8..5.1).contains(end), "{end}");
}

/// フォローアクションが、刻みより速く替えていっても、1 つも落ちない。
#[test]
fn follow_actions_are_all_there_however_seldom_the_app_looks() {
    let mut studio = Studio::with_clips("followed");
    for (scene, to) in [(1, 2), (2, 1)] {
        studio.edit(Command::ClipSetFollow {
            track: 2.into(),
            scene: scene.into(),
            count: 1,
            unit: FollowUnit::Beats,
            a: FollowDeed::Clip { clip: to.into() },
            chance_a: 100,
            b: FollowDeed::Nothing,
            chance_b: 0,
        });
    }
    studio.run(&START);
    studio.launch(1);
    // 8 拍のあいだ、アプリは 1 度も読まない。
    studio.roll(BEAT * 8 + 10);
    studio.run(&STOP);
    let song = studio.song();
    let names: Vec<&str> = song.iter().map(|own| own.0.as_str()).collect();
    assert_eq!(names, ["A", "B", "A", "B", "A", "B", "A", "B", "A"]);
    let starts: Vec<f64> = song.iter().map(|own| own.1).collect();
    assert_eq!(starts, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
}

/// 曲を止める・位置を動かす・出力がいなくなる: 頼まなくても、そこまでが並び、画面に知らされ、次も録れる。
#[test]
fn whatever_ends_the_performance_keeps_what_was_played() {
    let restart = Request::AudioRestart { expected: ANY };
    let stop = Request::Dispatch {
        command: Command::TransportStop,
        expected: ANY,
        gesture: None,
    };
    let ends = [
        ("stop", stop, TakeEnd::TransportStopped),
        ("restart", restart, TakeEnd::OutputLost),
    ];
    for (name, request, end) in ends {
        let mut studio = Studio::with_clips(name);
        studio.run(&START);
        studio.launch(1);
        studio.perform(BEAT * 2);
        studio.run(&request);
        let told = Request::SongRecordStop {
            turn: Some(1),
            expected: ANY,
        };
        assert_eq!(studio.perform(10), [told], "{name}");
        let result = studio.performed();
        assert_eq!((result.end, result.placed), (end, 1), "{name}");
        assert_eq!(studio.song(), placed(&[("A", 0.0, 2.0)]), "{name}");
        studio.run(&START);
        studio.run(&Request::SongRecordCancel {
            turn: None,
            expected: ANY,
        });
        assert_eq!(studio.song().len(), 1, "{name}");
    }
}

/// 鳴っている途中から録り始めたら、クリップは、その途中から入る。
#[test]
fn a_clip_already_sounding_comes_in_from_its_middle() {
    let mut studio = Studio::with_clips("middle");
    studio.launch(1);
    studio.perform(BEAT * 5);
    studio.run(&START);
    studio.perform(BEAT * 2);
    let result = *studio.run(&STOP).song_recorded.expect("a result");
    let (from, to) = (result.from.expect("from"), result.to.expect("to"));
    assert!((5.0..5.1).contains(&from) && (to - from - 2.0).abs() < 0.05);
    let song = studio.song();
    assert_eq!(song.len(), 1);
    assert_eq!((song[0].1, song[0].2), (from, to));
    // 4 拍のクリップの 2 周めの、頭から。
    assert!((song[0].3 - from).abs() < 1e-9 || (song[0].3 - (from - 4.0)).abs() < 1e-9);
}

/// 出力が動いていなければ断る。何も始まっていない。
#[test]
fn a_performance_needs_a_running_output() {
    let studio = Studio::with_clips("no-output");
    studio.mock.unplug("mock:out");
    studio.state.tick_audio();
    assert_eq!(studio.refused(&START), AudioRefusalReason::NotPlaying);
    assert!(studio.run(&Request::Show).song_recording.is_none());
}
