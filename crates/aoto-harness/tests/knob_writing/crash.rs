//! 演奏を曲に録っている途中でアプリが落ちても、最後の下書きまでは曲に残る (#51)。
//!
//! 「落ちる」は、後始末なしで App を捨てること。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use aoto_core::{LaunchQuantize, SceneDeed, SceneFollowUnit, SongPosition};
use aoto_file::recovery;
use aoto_ipc::{Protection, RecoveredPerformance};

use super::rig::*;

const START: Request = Request::SongRecordStart {
    expected: Expected::NOTHING,
};
const STOP: Request = Request::SongRecordStop {
    turn: None,
    expected: Expected::NOTHING,
};
const CANCEL: Request = Request::SongRecordCancel {
    turn: None,
    expected: Expected::NOTHING,
};

/// 試すあいだだけの、復旧用のフォルダ。
struct Shelf(PathBuf);

impl Shelf {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "aoto-crash-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let own = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&own).expect("a folder");
        Self(own)
    }

    fn folder(&self) -> PathBuf {
        self.0.join("recovery")
    }

    fn journals(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(self.folder()).expect("a folder");
        let all = all.map(|own| own.expect("an entry").path());
        all.filter(|own| own.extension().is_some_and(|own| own == "journal"))
            .collect()
    }

    /// いま落ちたら、取り戻せるもの。
    fn read(&self) -> recovery::Recovered {
        let journals = self.journals();
        assert_eq!(journals.len(), 1);
        recovery::read(&journals[0]).expect("read")
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 下書きを書いてよい時刻。どの間隔よりも、間をあけて。
struct Clock(Duration);

impl Clock {
    fn draft(&mut self, rig: &mut Rig) -> bool {
        self.0 += Duration::from_secs(1_000);
        let Some(work) = rig.app.draft(self.0) else {
            return false;
        };
        rig.app.keep_draft(work.build(), self.0);
        true
    }
}

/// `punch` があれば、その範囲だけを録る。
fn session(punch: Option<(f64, f64)>) -> Session {
    let mut session = Rig::new(4.0).app.document().session().clone();
    let quarter = LaunchQuantize::Quarter;
    for command in [
        Command::LaunchSetQuantize { quantize: quarter },
        Command::LoopSet {
            start: SongPosition::Beats(1.0),
            end: SongPosition::Beats(4.0),
        },
        Command::LoopSetEnabled { enabled: true },
    ] {
        session.dispatch(&command).expect("setup");
    }
    if let Some((start, end)) = punch {
        let [start, end] = [start, end].map(SongPosition::Beats);
        for command in [
            Command::PunchSet { start, end },
            Command::PunchSetEnabled { enabled: true },
        ] {
            session.dispatch(&command).expect("setup");
        }
    }
    session
}

fn performing(recovery: Option<&Path>) -> Rig {
    performing_in(None, recovery)
}

fn performing_in(punch: Option<(f64, f64)>, recovery: Option<&Path>) -> Rig {
    let mut rig = Rig::kept_in(session(punch), recovery);
    rig.app.execute(&START).expect("recording");
    rig.run(Command::TransportStart);
    rig
}

fn pan(value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    }
}

fn launch(track: usize, scene: usize) -> Command {
    Command::ClipLaunch {
        track: track.into(),
        scene: scene.into(),
    }
}

/// 行を、`count` 拍ごとに次へ。
fn row_goes_on(scene: usize, count: u16) -> Command {
    Command::SceneSetFollow {
        scene: scene.into(),
        count,
        unit: SceneFollowUnit::Beats,
        a: SceneDeed::Next,
        chance_a: 100,
        b: SceneDeed::Nothing,
        chance_b: 0,
    }
}

fn form(session: &Session) -> String {
    aoto_file::format::encode(session).expect("encode")
}

pub fn any_step() -> impl Strategy<Value = Command> {
    let (track, scene) = (1_usize..=2, 1_usize..=2);
    prop_oneof![
        3 => (track.clone(), scene.clone()).prop_map(|(track, scene)| launch(track, scene)),
        4 => (0_u8..8).prop_map(|own| pan(f32::from(own) / 8.0)),
        1 => track.clone().prop_map(|own| Command::TrackStop { track: own.into() }),
        1 => track.clone().prop_map(|own| Command::ArrangeReturn { track: Some(own.into()), now: false }),
        // 鳴っているクリップを、ほかのトラックへも動かす。
        2 => (track.clone(), scene.clone(), track.clone(), scene.clone()).prop_map(|(track, scene, to_track, to_scene)| {
            Command::ClipMove { track: track.into(), scene: scene.into(), to_track: to_track.into(), to_scene: to_scene.into() }
        }),
        1 => (track, scene).prop_map(|(track, scene)| Command::ClipClear { track: track.into(), scene: scene.into() }),
        1 => (1_usize..=2).prop_map(|scene| Command::SceneLaunch { scene: scene.into() }),
        1 => (1_usize..=2, 1_u16..4).prop_map(|(scene, count)| row_goes_on(scene, count)),
        1 => Just(Command::Undo),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    // 下書きは、演奏を変えない: 書きながら録った曲も、書かずに録った曲も、履歴まで同じ。
    // どこで落ちても、取り戻した曲は、最後の下書きのところで終えた曲と、履歴まで同じ。
    #[test]
    fn a_crash_leaves_the_song_that_ending_at_the_last_draft_would_have_laid(
        steps in prop::collection::vec((1_u64..20, prop::option::of(any_step())), 1..14),
        punch in prop::option::of((0_u8..5, 1_u8..3)),
    ) {
        let shelf = Shelf::new();
        let folder = shelf.folder();
        let punch = punch.map(|(start, long)| (f64::from(start), f64::from(start + long)));
        let mut drafted = performing_in(punch, Some(&folder));
        let mut plain = performing_in(punch, None);
        let mut clock = Clock(Duration::ZERO);
        for (ticks, step) in &steps {
            for rig in [&mut drafted, &mut plain] {
                // 消えたスロットの起動は、断られる。
                let _ = step.clone().map(|own| rig.attempt(own));
            }
            for _ in 0..*ticks {
                plain.play(50);
                drafted.play(50);
                clock.draft(&mut drafted);
            }
        }
        // 消えたばかりのクリップを指していた下書きは、書かない。次のものは、書ける。
        let kept = (!shelf.journals().is_empty()).then(|| shelf.read());
        for rig in [&mut drafted, &mut plain] {
            // パンチの範囲が終わって、もう終えていることがある。
            if rig.app.view().song_recording.is_some() {
                rig.app.execute(&STOP).expect("stopped");
            }
        }
        let [with, without] = [&drafted, &plain].map(|own| form(own.app.document().session()));
        prop_assert_eq!(&with, &without);
        if let Some(kept) = kept {
            let found = form(&kept.session);
            prop_assert!(found == with, "{:?}\n{:#?}\n{:#?}", kept.performance, kept.session.project(), drafted.project());
        } else {
            prop_assert!(!drafted.app.document().dirty());
        }
        // 終えたあとに残るのは、並べた曲だけ。
        if !shelf.journals().is_empty() {
            let after = shelf.read();
            prop_assert_eq!(form(&after.session), with);
            prop_assert!(after.performance.is_none());
        }
    }
}

#[test]
fn the_next_run_offers_the_performance_and_says_what_it_laid() {
    let shelf = Shelf::new();
    let folder = shelf.folder();
    let mut rig = performing(Some(&folder));
    let before = rig.project();
    let mut clock = Clock(Duration::ZERO);
    rig.play(200);
    assert!(!clock.draft(&mut rig), "曲だけが鳴っている");
    assert_eq!(shelf.journals(), [] as [PathBuf; 0]);
    rig.run(launch(1, 1));
    rig.play(1_000);
    // 編集が 1 つもなくても、演奏は、保存していない作業。
    assert!(clock.draft(&mut rig));
    let first = std::fs::read(&shelf.journals()[0]).expect("read");
    assert!(clock.draft(&mut rig));
    let again = std::fs::read(&shelf.journals()[0]).expect("read");
    assert_eq!(first.len(), again.len(), "変わらなければ、書かない");
    rig.play(500);
    clock.draft(&mut rig);
    drop(rig);

    let mut next = App::with_recovery(Session::default(), &folder, |_| {});
    let journal = next.view().recovery[0].journal;
    let recover = Request::Recover {
        journal,
        force: false,
        expected: Expected::NOTHING,
    };
    let view = next.execute(&recover).expect("recovered");
    let own = view.recovered.expect("work");
    assert_eq!(own.entries, 0);
    let laid = RecoveredPerformance {
        placed: 1,
        knobs: 0,
        knobs_left_out: 0,
        problem: None,
    };
    assert_eq!(own.performance, Some(laid));
    assert!(view.dirty);
    assert_eq!(view.project.tracks[0].song.len(), 1);
    // 取り戻したあとにもう 1 度落ちても、2 度は並ばない。
    assert_eq!(
        shelf.read().session.project(),
        next.document().session().project()
    );
    next.execute(&dispatch(Command::Undo)).expect("undo");
    assert_eq!(next.document().session().project(), &before);
}

#[test]
fn tracks_that_were_moved_and_duplicated_are_there_before_the_draft_is_laid() {
    let shelf = Shelf::new();
    let mut rig = performing(Some(&shelf.folder()));
    let mut clock = Clock(Duration::ZERO);
    rig.run(launch(1, 1));
    rig.play(1_000);
    let [played, copied] = {
        rig.run(Command::TrackDuplicate { track: 1.into() });
        let project = rig.project();
        [0, 1].map(|index| project.tracks[index].id)
    };
    let to_the_end = |rig: &mut Rig, track: usize| {
        let position = rig.project().tracks.len();
        let track = track.into();
        rig.run(Command::TrackMove { track, position });
    };
    to_the_end(&mut rig, 1);
    rig.play(500);
    assert!(clock.draft(&mut rig));
    // 下書きのあとで、また動かす。写しは、いま 1 本め。
    to_the_end(&mut rig, 1);
    let order = |project: &aoto_core::Project| -> Vec<_> {
        project.tracks.iter().map(|own| own.id).collect()
    };
    let before = order(&rig.project());
    assert_eq!(before.last(), Some(&copied));
    drop(rig);

    let kept = shelf.read();
    let project = kept.session.project();
    project.validate().expect("valid");
    assert_eq!(order(project), before);
    let laid = kept.performance.expect("a performance");
    assert_eq!(laid.problem, None);
    let on = |id| {
        let own = project.tracks.iter().find(|own| own.id == id);
        own.expect("a track").song.len()
    };
    assert_eq!([on(played), on(copied)], [1, 0]);
}

/// 行が移りながらの演奏が落ちても、下書きまでに移ったぶんが、すべてのトラックに並ぶ。
#[test]
fn rows_that_moved_before_the_crash_are_laid_up_to_the_draft() {
    let shelf = Shelf::new();
    let mut session = Rig::new(4.0).app.document().session().clone();
    for command in [row_goes_on(1, 2), row_goes_on(2, 1)] {
        session.dispatch(&command).expect("setup");
    }
    let mut rig = Rig::kept_in(session, Some(&shelf.folder()));
    rig.app.execute(&START).expect("recording");
    rig.run(Command::SceneLaunch { scene: 1.into() });
    // 120 BPM: 行 1 が 2 拍、行 2 が 1 拍 (次がないので、組の頭の行 1 へ)、また行 1。
    rig.play(1_800);
    assert!(Clock(Duration::ZERO).draft(&mut rig));
    // 下書きのあとに移ったぶんは、戻らない。
    rig.play(2_000);
    drop(rig);

    let kept = shelf.read();
    let laid = kept.performance.expect("a performance").laying;
    let project = kept.session.project();
    for track in &project.tracks {
        let song: Vec<_> = track
            .song
            .iter()
            .map(|own| (own.start.to_f64(), own.offset.to_f64()))
            .collect();
        assert_eq!(song, [(0.0, 0.0), (2.0, 0.0), (3.0, 0.0)]);
        let last = track.song.iter().last().expect("a placement");
        assert!((3.0..=3.6).contains(&last.end.to_f64()), "{:?}", last.end);
    }
    assert_eq!(laid.placed, 6);
}

#[test]
fn a_performance_that_is_thrown_away_does_not_come_back() {
    for edits in [false, true] {
        let shelf = Shelf::new();
        let mut rig = performing(Some(&shelf.folder()));
        let mut clock = Clock(Duration::ZERO);
        rig.run(launch(1, 1));
        if edits {
            rig.run(Command::TempoSet { bpm: 121.0 });
        }
        rig.play(1_000);
        assert!(clock.draft(&mut rig));
        assert!(shelf.read().performance.is_some());
        rig.app.execute(&CANCEL).expect("cancelled");
        if edits {
            let read = shelf.read();
            assert!(read.performance.is_none());
            assert_eq!(read.session.project(), &rig.project());
        } else {
            assert_eq!(shelf.journals(), [] as [PathBuf; 0]);
        }
    }
}

#[test]
fn saving_in_the_middle_does_not_lose_the_performance() {
    let shelf = Shelf::new();
    let mut rig = performing(Some(&shelf.folder()));
    let mut clock = Clock(Duration::ZERO);
    rig.run(launch(1, 1));
    rig.run(pan(0.5));
    rig.play(1_000);
    assert!(clock.draft(&mut rig));
    let file = shelf.0.join("song.aoto");
    let save = Request::Save {
        path: Some(file.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    rig.app.execute(&save).expect("saved");
    assert_eq!(shelf.journals(), [] as [PathBuf; 0]);
    // 間隔を待たずに、また書く。
    let now = clock.0;
    let work = rig.app.draft(now).expect("at once");
    rig.app.keep_draft(work.build(), now);
    let read = shelf.read();
    assert_eq!(read.origin.path.as_deref(), Some(file.as_path()));
    assert_eq!(read.performance.expect("a performance").laying.placed, 1);
    assert!(rig.app.draft(now).is_none(), "そのあとは、間隔をあける");
}

/// 作っているあいだに、指しているクリップが消えたか、演奏が終わったら、書かない。
#[test]
fn a_draft_that_is_out_of_date_is_not_written() {
    let shelf = Shelf::new();
    let mut rig = performing(Some(&shelf.folder()));
    rig.run(launch(1, 1));
    rig.play(1_000);
    let now = Duration::from_secs(10);
    let work = rig.app.draft(now).expect("a draft").build();
    rig.run(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    rig.app.keep_draft(work, now);
    assert!(shelf.read().performance.is_none());
    let work = rig.app.draft(now).expect("the next one").build();
    rig.app.keep_draft(work, now);
    let own = shelf.read().performance.expect("a performance");
    assert_eq!((own.laying.placed, own.laying.from_copies), (1, 1));

    let late = Duration::from_secs(100);
    let work = rig.app.draft(late).expect("a draft").build();
    rig.app.execute(&STOP).expect("stopped");
    rig.app.keep_draft(work, late);
    let read = shelf.read();
    assert!(read.performance.is_none());
    assert_eq!(read.session.project(), &rig.project());
}

/// 書けなくても、演奏は続く。いつもの知らせが出て、次の編集が、下書きごと記録を作り直す。
#[cfg(unix)]
#[test]
fn when_the_draft_cannot_be_written_the_performance_goes_on() {
    use std::os::unix::fs::PermissionsExt;
    let shelf = Shelf::new();
    let folder = shelf.folder();
    let mut rig = performing(Some(&folder));
    rig.run(launch(1, 1));
    rig.play(1_000);
    let allow = |mode| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("mode");
    };
    allow(0o500);
    let mut clock = Clock(Duration::ZERO);
    assert!(clock.draft(&mut rig));
    assert!(matches!(rig.app.protection(), Protection::Degraded { .. }));
    allow(0o700);
    rig.play(1_000);
    rig.run(pan(0.25));
    assert_eq!(rig.app.protection(), Protection::Protected);
    assert!(shelf.read().performance.is_some());
    let result = rig.app.execute(&STOP).expect("stopped").song_recorded;
    assert_eq!(result.expect("a result").placed, 1);
}
