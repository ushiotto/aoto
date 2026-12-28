//! 曲へ戻すこと (`arrange-return`) と、曲を鳴らしているトラックで、手で上書きした値の音。

use super::edits::{only_the_song, rolling, Stage};
use super::*;
use aoto_core::ResumeScope;

fn back(track: Option<usize>, now: bool) -> Command {
    let track = track.map(Into::into);
    Command::ArrangeReturn { track, now }
}

fn quantize(quantize: LaunchQuantize) -> Command {
    Command::LaunchSetQuantize { quantize }
}

/// 計画を作り直す前に、エンジンの報告を受け取る (アプリと同じ順)。
fn ask(stage: &mut Stage, song: &mut Session, commands: &[Command]) {
    song.settle_launches(&stage.engine.launches().report(), false);
    run(song, commands);
    stage.edit(song, true);
}

/// 曲を鳴らしているトラックを曲へ戻しても、1 ビットも変わらない: すぐでも、境界でも、配置が始まるフレームでも。
#[test]
fn returning_to_the_song_from_the_song_changes_nothing() {
    for (name, plain) in materials() {
        let mut song = plain.clone();
        place(&mut song, 0.0, 4.0);
        place(&mut song, 4.0, 12.0);
        song = only_the_song(&song);
        run(
            &mut song,
            &[quantize(LaunchQuantize::Bar), Command::TransportStart],
        );
        // すぐ。4 拍めの配置と同じフレームで。8 拍めで、配置の途中から。
        for (beats, now) in [(2.5, true), (3.5, false), (6.0, false)] {
            let mut song = song.clone();
            let mut stage = Stage::new(&song, Play::Song);
            let mut steady = Stage::new(&song, Play::Song);
            let (before, after) = (
                frames_of(&song, SR, beats),
                frames_of(&song, SR, 10.0 - beats),
            );
            let (mut heard, mut expected) = (stage.render(before), steady.render(before));
            ask(&mut stage, &mut song, &[back(None, now)]);
            heard.extend(stage.render(after));
            expected.extend(steady.render(after));
            assert_same(name, &heard, &expected);
            assert_eq!(stage.engine.census(), steady.engine.census(), "{name}");
            let report = stage.engine.launches().report();
            assert_eq!(report.applied, song.runtime().launches());
            assert!(report.lanes.iter().all(|lane| lane.song == Some(1)));
        }
    }
}

/// 止めたトラックを配置の途中で戻すと、そこで鳴っているはずのノートが、途中から鳴る。
#[test]
fn a_stopped_track_returns_into_the_middle_of_its_placement() {
    let mut sounded = 0;
    for (name, mut song) in rolling() {
        let steady = song.clone();
        let mut steady = Stage::new(&steady, Play::Song);
        let mut stage = Stage::new(&song, Play::Song);
        let stops: Vec<Command> = (1..=song.project().tracks.len())
            .filter(|track| song.project().tracks[track - 1].role.has_clips())
            .map(|track| Command::TrackStopNow {
                track: track.into(),
            })
            .collect();
        ask(&mut stage, &mut song, &stops);
        for beats in [0.3, 1.0, 1.1] {
            let frames = frames_of(&song, SR, beats);
            stage.render(frames);
            steady.render(frames);
        }
        assert_eq!(stage.held(), [], "{name}");
        ask(&mut stage, &mut song, &[back(None, true)]);
        stage.render(1);
        steady.render(1);
        // アルペジオは、入ったところから数え直す。
        let arpeggiated = name.contains("arpeggiator") || name.contains("note_devices");
        if !arpeggiated {
            assert_eq!(stage.held(), steady.held(), "{name}");
            sounded += stage.held().len();
        }
    }
    assert!(sounded > 0);
}

/// 起動したものだけを書き出すエンジンは、曲へ戻す依頼を受け取っても、曲を鳴らさない。
#[test]
fn an_engine_for_launches_never_plays_the_song() {
    for (name, mut song) in rolling() {
        run(&mut song, &[back(None, true)]);
        let mut stage = Stage::new(&song, Play::Launched);
        let heard = stage.render(frames_of(&song, SR, 2.0));
        assert!(heard.iter().all(|sample| *sample == 0.0), "{name}");
        assert_eq!(stage.held(), [], "{name}");
    }
}

/// 左右の大きさ (ピーク)。
fn sides(heard: &[f32]) -> [f32; 2] {
    [0, 1].map(|side| {
        let own = heard.iter().skip(side).step_by(2);
        own.fold(0.0, |most: f32, sample| most.max(sample.abs()))
    })
}

/// パンのエンベロープ (右いっぱい) がある配置が、拍 0、6、12、18、24 から 2 拍ずつ。
fn panned() -> Session {
    let mut song = staggered(1, 0);
    let mut commands = vec![Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: "track_mix/pan".parse().expect("a target"),
        points: vec!["0:1".parse().expect("a point")],
    }];
    commands.extend(
        [0.0, 6.0, 12.0, 18.0, 24.0].map(|start| Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: SongPosition::Beats(start),
            length: Some(2.0),
        }),
    );
    commands.push(Command::TransportStart);
    run(&mut song, &commands);
    song
}

/// 次の配置 (6 拍ごと) の後ろ半分まで進み、左右のどちらで鳴っているか。
fn next(stage: &mut Stage, song: &Session, beats: f64) -> &'static str {
    stage.render(frames_of(song, SR, beats));
    let [left, right] = sides(&stage.render(frames_of(song, SR, 0.5)));
    match (left > 1e-3, right > 1e-3) {
        (true, false) => "left",
        (false, true) => "right",
        (false, false) => "silent",
        (true, true) => "both",
    }
}

/// 手で、パンを左いっぱいにする。
fn left() -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value: -1.0,
    }
}

/// 手で上書きした値は、すき間を越えて、次の配置でも続く。曲へ戻すか、エンベロープに戻せば終わり、何度でも上書きできる。スロットの
/// クリップがもうなくても、同じ。
#[test]
fn a_hand_on_a_track_of_the_song_lasts_into_the_next_placement() {
    let all = ResumeScope::All;
    for end in [back(Some(1), true), Command::EnvelopeResume { scope: all }] {
        let mut song = panned();
        let clear = Command::ClipClear {
            track: 1.into(),
            scene: 1.into(),
        };
        run(&mut song, &[clear]);
        let mut stage = Stage::new(&song, Play::Song);
        assert_eq!(next(&mut stage, &song, 1.0), "right");
        for _ in 0..2 {
            // 関わりのない編集では、終わらない。
            let louder = Command::MasterSetVolume { volume_db: 1.0 };
            ask(&mut stage, &mut song, &[left(), louder]);
            assert_eq!(next(&mut stage, &song, 5.5), "left");
            ask(&mut stage, &mut song, &[]);
            assert_eq!(song.runtime().overrides().len(), 1);
            ask(&mut stage, &mut song, std::slice::from_ref(&end));
            assert_eq!(next(&mut stage, &song, 5.5), "right");
            ask(&mut stage, &mut song, &[]);
            assert_eq!(song.runtime().overrides(), []);
        }
    }
}

/// すき間で触った値も、次の配置のエンベロープに取り返されない。起動すれば終わり、曲へ戻っても、戻らない。
#[test]
fn a_hand_in_a_gap_holds_and_ends_with_the_next_launch() {
    let mut song = panned();
    run(&mut song, &[quantize(LaunchQuantize::None)]);
    let mut stage = Stage::new(&song, Play::Song);
    assert_eq!(next(&mut stage, &song, 3.0), "silent");
    ask(&mut stage, &mut song, &[left()]);
    assert_eq!(next(&mut stage, &song, 3.5), "left");
    let launch = Command::ClipLaunch {
        track: 1.into(),
        scene: 1.into(),
    };
    ask(&mut stage, &mut song, &[launch]);
    assert_eq!(next(&mut stage, &song, 0.5), "right");
    ask(&mut stage, &mut song, &[back(None, false)]);
    assert_eq!(next(&mut stage, &song, 4.5), "right");
}
