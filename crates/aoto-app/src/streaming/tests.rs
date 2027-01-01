use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use aoto_cases::Folder;
use aoto_core::{asset_file_name, Command, Generation, Identity, Session, SongPosition};
use aoto_engine::plan::RenderPlan;
use aoto_engine::{Engine, Play};
use aoto_file::{Disk as RealDisk, Identify};
use aoto_pcm::PIECE_FRAMES;
use proptest::prelude::*;

use super::*;
use crate::{gather, Gathered};

const SR: u32 = 48_000;
/// 塊 6 つぶん。
const FRAMES: usize = 6 * PIECE_FRAMES;

/// 長い音 1 つを、曲の頭から鳴らすプロジェクトと、そのフォルダ。
struct Desk {
    folder: Folder,
    session: Session,
    file: PathBuf,
    /// まるごとと、記録だけ。
    sounds: [Gathered; 2],
}

fn desk(name: &str) -> Desk {
    let folder = Folder::new(name);
    let assets = folder.join("song.aoto.assets");
    std::fs::create_dir(&assets).expect("folder");
    let mut state = 9_u32;
    let samples: Vec<u8> = (0..FRAMES * 2)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_le_bytes()[3]
        })
        .collect();
    let bytes = aoto_cases::wav(aoto_cases::Shape::MONO, &samples);
    let content = Identity::of(&bytes);
    let file = assets.join(asset_file_name(&content));
    std::fs::write(&file, bytes).expect("write");
    let mut session = Session::default();
    let name = || "L".to_owned();
    for command in [
        Command::AudioTrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::AssetAdd {
            source: Box::new(AssetSource {
                name: "long.wav".to_owned(),
                content,
                channels: 1,
                sample_rate: SR,
                frames: FRAMES as u64,
            }),
        },
        Command::ClipSetAudio {
            track: 1.into(),
            scene: 1.into(),
            asset: 1.into(),
            name: None,
        },
        Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: SongPosition::Beats(0.0),
            length: None,
        },
        Command::TransportStart,
    ] {
        session.dispatch(&command).expect("command");
    }
    let sounds = [u64::MAX, 0].map(|budget| gather(session.project(), Some(&assets), budget));
    Desk {
        folder,
        session,
        file,
        sounds,
    }
}

fn files(project: &Path) -> SoundFiles {
    SoundFiles {
        files: Arc::new(RealDisk),
        place: AssetsOf::Project(project.to_owned()),
    }
}

impl Desk {
    fn here(&self) -> SoundFiles {
        files(&self.folder.join("song.aoto"))
    }

    fn follow(&self, reading: &mut Reading, from: SoundFiles) {
        let rate = SampleRate::new(SR).expect("rate");
        let heard = (self.session.project(), self.sounds[1].samples());
        reading.follow(from, heard, (rate, Beats::ZERO));
    }

    fn engine(&self, long: bool) -> (Engine, RenderPlan) {
        let samples = self.sounds[usize::from(long)].samples();
        let (project, runtime) = (self.session.project(), self.session.runtime());
        let plan = RenderPlan::with_samples(Generation::FIRST, project, runtime, samples, SR);
        (Engine::playing(SR, Play::Song), plan)
    }
}

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// 読むものがなくなるまで読む。返すのは、読もうとした数。
fn work(reading: &mut Reading, now: Duration) -> usize {
    let mut count = 0;
    while let Some(errand) = reading.next(now) {
        assert!(reading.take(errand.run(), now));
        count += 1;
        assert!(count < 1_000, "読み終わらない");
    }
    count
}

fn render((engine, plan): &mut (Engine, RenderPlan), frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    engine.render(plan, &mut out);
    out
}

fn shown(reading: &Reading) -> LongSounds {
    reading.shown(SampleRate::new(SR).expect("rate"))
}

fn is_silent(out: &[f32]) -> bool {
    out.iter().all(|sample| *sample == 0.0)
}

/// 鳴らしながら読めば、まるごとの音と 1 ビットも違わない。途中でフォルダごと名前が替わっても、途切れない。持っている塊は、いつも少し。
#[test]
fn a_long_sound_plays_whole_even_when_its_folder_moves() {
    let desk = desk("streaming-plays");
    let mut reading = Reading::default();
    let (mut whole, mut long) = (desk.engine(false), desk.engine(true));
    long.0.stock(reading.stream());
    desk.follow(&mut reading, desk.here());
    for step in 0..FRAMES / 512 {
        let now = at(step as u64 * 10);
        work(&mut reading, now);
        assert_eq!(render(&mut long, 512), render(&mut whole, 512), "{step}");
        assert!(reading.keeper.as_ref().expect("keeper").lent() <= 8);
        if step == 100 {
            let old = desk.file.parent().expect("folder");
            std::fs::rename(old, desk.folder.join("moved.aoto.assets")).expect("rename");
            desk.follow(&mut reading, files(&desk.folder.join("moved.aoto")));
        }
    }
    assert_eq!(reading.troubles().count(), 0);
}

/// 鳴らしているあいだに中身が変われば、そこから無音になり、音の名前と、わけを言う。読み直すのは 1 秒に 1 度。戻れば、また鳴る。
#[test]
fn a_file_that_changes_while_it_plays_falls_silent_and_says_why() {
    let desk = desk("streaming-damaged");
    let bytes = std::fs::read(&desk.file).expect("read");
    let mut reading = Reading::default();
    let mut long = desk.engine(true);
    long.0.stock(reading.stream());
    desk.follow(&mut reading, desk.here());
    work(&mut reading, at(0));
    std::fs::write(&desk.file, vec![7; bytes.len()]).expect("write");
    assert!(!is_silent(&render(&mut long, 512)));
    assert!(work(&mut reading, at(0)) > 0);
    let why = |reading: &Reading| {
        let found: Vec<_> = reading.troubles().collect();
        let [(source, trouble)] = found[..] else {
            panic!("{}", found.len())
        };
        assert_eq!(source.name, "long.wav");
        trouble
    };
    assert!(why(&reading).why.is_some());
    render(&mut long, 512);
    assert_eq!(work(&mut reading, at(999)), 0, "まだ読み直さない");
    // 貸してあった塊を鳴らし終える。
    for _ in 0..3 * PIECE_FRAMES / 512 {
        render(&mut long, 512);
    }
    assert!(is_silent(&render(&mut long, 512)));
    std::fs::write(&desk.file, bytes).expect("write");
    assert!(work(&mut reading, at(5_000)) > 0);
    let trouble = why(&reading);
    assert_eq!(trouble.why, None);
    assert!(trouble.late > 0, "鳴らせなかったぶんは、残る");
    render(&mut long, 512);
    assert!(!is_silent(&render(&mut long, 512)));
}

/// 5 秒見ていて答えなければ、その読み手を諦める。
fn hang(reading: &mut Reading, from: u64) -> bool {
    for ms in (from..from + 5_000).step_by(500) {
        assert!(!reading.tend(at(ms)), "{ms}");
    }
    reading.tend(at(from + 5_000))
}

/// 答えないドライブ: 同じフォルダには、2 度と頼まない。ほかのフォルダは読める。4 人が戻らなければ、5 人めは起こさず、そう言う。
/// 戻ってきたら、その読み手が続ける。
#[test]
fn four_readers_may_hang_and_then_it_says_so() {
    let desk = desk("streaming-hangs");
    let mut reading = Reading::default();
    let mut long = desk.engine(true);
    long.0.stock(reading.stream());
    let mut hung = Vec::new();
    for n in 0..MOST_STUCK {
        let gone = desk.folder.join(format!("gone{n}.aoto"));
        desk.follow(&mut reading, files(&gone));
        assert!(!reading.is_not_answering());
        let begun = n as u64 * 10_000;
        hung.push(reading.next(at(begun)).expect("an errand"));
        assert!(reading.next(at(begun)).is_none(), "1 度に 1 つ");
        assert_eq!(hang(&mut reading, begun), n + 1 < MOST_STUCK);
        assert!(reading.is_not_answering());
        let drive = if n + 1 < MOST_STUCK {
            LongDrive::NotAnswering
        } else {
            LongDrive::GaveUp
        };
        assert_eq!(shown(&reading).drive, drive, "{n}");
        assert!(reading.next(at(begun + 6_000)).is_none(), "同じフォルダ");
    }
    // 別のフォルダでも、もう増やさない。
    desk.follow(&mut reading, desk.here());
    assert!(reading.is_not_answering());
    assert!(reading.next(at(60_000)).is_none());
    // 1 人めが戻る。その人が続け、あとから戻った人は、終わる。
    let mut back = hung.into_iter().map(Errand::run);
    assert!(reading.take(back.next().expect("first"), at(60_000)));
    assert!(!reading.is_not_answering());
    assert!(shown(&reading).is_calm());
    assert!(work(&mut reading, at(60_000)) > 0);
    assert!(!reading.take(back.next().expect("second"), at(60_000)));
    render(&mut long, 512);
    assert!(!is_silent(&render(&mut long, 512)));
}

/// 文書から消えた音も、鳴っている発音が持っているあいだは、読み続ける。離したら、忘れる。
#[test]
fn a_sound_that_left_the_document_is_read_while_it_still_sounds() {
    let desk = desk("streaming-left");
    let mut reading = Reading::default();
    let mut long = desk.engine(true);
    long.0.stock(reading.stream());
    desk.follow(&mut reading, desk.here());
    work(&mut reading, at(0));
    let empty = Session::default();
    let rate = SampleRate::new(SR).expect("rate");
    let leave = |reading: &mut Reading| {
        reading.follow(
            desk.here(),
            (empty.project(), &Samples::NONE),
            (rate, Beats::ZERO),
        );
    };
    leave(&mut reading);
    for step in 0..4 * PIECE_FRAMES / 512 {
        work(&mut reading, at(0));
        assert!(!is_silent(&render(&mut long, 512)), "{step}");
    }
    assert_eq!(reading.sounds.len(), 1);
}

/// 鳴っている音のために貸して、もう返るところの塊も、鳴り始めうるところになったら、置いておく。
#[test]
fn a_piece_on_its_way_back_stays_when_a_clip_may_start_there() {
    let desk = desk("streaming-stays");
    let mut reading = Reading::default();
    let mut shelf = reading.stream();
    desk.follow(&mut reading, desk.here());
    let first = *reading.kept.first().expect("a start");
    reading.kept.clear();
    reading.wanted.clear();
    reading.wanted.insert(first, 0);
    assert_eq!(work(&mut reading, at(0)), 1);
    shelf.settle();
    desk.follow(&mut reading, desk.here());
    for _ in 0..4 {
        shelf.settle();
    }
    assert!(shelf.get(&first).is_some());
}

/// 跳んだ先の塊は、先に貸しておくほかの塊 (スロットの頭など) より先に読む。
#[test]
fn the_piece_under_the_playhead_is_read_before_any_other() {
    let desk = desk("streaming-underfoot");
    let mut reading = Reading::default();
    let _shelf = reading.stream();
    let rate = SampleRate::new(SR).expect("rate");
    let heard = (desk.session.project(), desk.sounds[1].samples());
    // 5 拍は 2.5 秒 = 120,000 フレーム: 塊 3 の中。
    let playhead = Beats::whole(5);
    reading.follow(desk.here(), heard, (rate, playhead));
    assert!(reading.kept.iter().any(|own| own.piece < 3));
    assert_eq!(reading.next(at(0)).expect("an errand").place.piece, 3);
}

/// 少しずつ読む音と、そのプロジェクト。書いて確かめるのは、1 度だけ。
static OPENINGS: LazyLock<(Project, Gathered)> = LazyLock::new(|| {
    let Desk {
        session, sounds, ..
    } = desk("streaming-openings");
    let [_, long] = sounds;
    (session.project().clone(), long)
});

proptest! {
    #![proptest_config(aoto_cases::usual(256))]

    /// スロットのクリップ 1 つが、先に貸しておいてもらう塊は、数えてある数まで。どこから、どの高さで、どう回っても。
    #[test]
    fn a_slot_never_keeps_more_pieces_than_it_is_counted_for(
        (start, from, length) in (0..FRAMES as u64 - 1, 0..FRAMES as u64 - 2_000, 1_000..100_000_u64),
        (transpose, rate) in (-24.0_f32..24.0, prop::sample::select(vec![44_100, 48_000, 96_000, 192_000])),
        looping in any::<bool>(),
    ) {
        let (project, sound) = &*OPENINGS;
        let mut project = project.clone();
        let clip = project.tracks[0].clips[0].as_mut().expect("a clip");
        let aoto_core::ClipContent::Audio(audio) = &mut clip.content else {
            panic!("audio")
        };
        audio.start = start;
        audio.transpose = transpose;
        audio.looping = looping;
        audio.loop_span.start = from;
        audio.loop_span.end = (from + length).min(FRAMES as u64);
        let rate = SampleRate::new(rate).expect("rate");
        let places = openings(&project, sound.samples(), rate);
        prop_assert!((1..=KEPT_A_CLIP).contains(&places.len()), "{places:?}");
    }
}

/// 流れが閉じたら、読まない。次の流れには、はじめから貸す。
#[test]
fn nothing_is_read_for_a_stream_that_closed() {
    let desk = desk("streaming-closed");
    let mut reading = Reading::default();
    let shelf = reading.stream();
    desk.follow(&mut reading, desk.here());
    let all = reading.kept.len();
    assert_eq!(work(&mut reading, at(0)), all);
    drop(shelf);
    assert_eq!(work(&mut reading, at(0)), 0);
    let _shelf = reading.stream();
    assert_eq!(work(&mut reading, at(0)), all);
}

/// いっぱいなら、読まずに待つ: 貸せない塊を、読んでは捨て続けない。
#[test]
fn nothing_is_read_while_nothing_can_be_lent() {
    let desk = desk("streaming-full");
    let mut reading = Reading::default();
    let (keeper, mut shelf) = larder(1);
    reading.keeper = Some(keeper);
    desk.follow(&mut reading, desk.here());
    assert!(reading.kept.len() > 1);
    assert_eq!(work(&mut reading, at(0)), 1);
    let first = *reading.kept.first().expect("a start");
    reading.kept.remove(&first);
    reading.keeper.as_mut().expect("keeper").recall(&first);
    for _ in 0..3 {
        shelf.settle();
    }
    assert_eq!(work(&mut reading, at(0)), 1, "戻ったので、次を貸す");
}
