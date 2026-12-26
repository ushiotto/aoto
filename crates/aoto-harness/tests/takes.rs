//! 録音のコールバックから、ディスクの置き場、プロジェクトの音声ファイルまで、通しで: 入力が渡したビットのまま届き、途中で落ちても、
//! 届いたところまでが残り、アプリの起動と片付けは、それに触らない。

#![cfg(test)]

use std::path::{Path, PathBuf};

use aoto_app::App;
use aoto_core::{Beats, RecordEdge, SampleFrame, Session, TakeEnd, TakeGap, TakeSummary, TakeTurn};
use aoto_file::assets::{prepare_take, AssetFolder, Held, Task};
use aoto_file::recovery::Folder;
use aoto_file::takes::{About, TakeError, TakeState, Takes, Writing, TAKE_VERSION};
use aoto_file::{Disk, Progress, LOCK_WAIT};
use aoto_ipc::{Expected, Request};
use aoto_recording::{
    capture, cues, Capturer, Cue, CueSender, Cues, Instant, Pick, Recorder, Shape, Sink, State,
};

const RATE: u32 = 48_000;
const BLOCK: u64 = 480;
const NAME: &str = "0123456789abcdef.1";
/// テイクの頭と終わり (出力のフレーム。遅れは 0 なので、入力のフレームも同じ)。
const START: u64 = 24_000;
const END: u64 = 120_000;

/// ディスクの置き場に書く。置き場を作るのは、録り始めてから。
struct Spool {
    takes: Takes,
    writing: Option<Writing<Disk>>,
}

impl Spool {
    fn writing(&mut self) -> Result<&mut Writing<Disk>, TakeError> {
        let writing = match self.writing.take() {
            Some(writing) => writing,
            None => self.takes.begin(Disk, NAME, &about())?,
        };
        Ok(self.writing.insert(writing))
    }
}

impl Sink for Spool {
    type Error = TakeError;

    fn samples(&mut self, samples: &[f32]) -> Result<(), TakeError> {
        self.writing()?.samples(samples)
    }

    fn gap(&mut self, gap: &TakeGap) -> Result<(), TakeError> {
        self.writing()?.gap(gap)
    }

    fn checkpoint(&mut self) -> Result<(), TakeError> {
        self.writing()?.checkpoint()
    }

    fn durable(&self) -> u64 {
        self.writing.as_ref().map_or(0, Writing::durable)
    }

    fn finish(
        &mut self,
        summary: &TakeSummary,
        turns: &[TakeTurn],
        missing: &[TakeGap],
    ) -> Result<(), TakeError> {
        self.writing
            .take()
            .map_or(Ok(()), |writing| writing.finish(summary, turns, missing))
    }
}

fn about() -> About {
    About {
        version: TAKE_VERSION,
        document: "0123456789abcdef.0".to_owned(),
        path: None,
        track: 1,
        track_name: "Voice".to_owned(),
        scene: 2,
        scene_name: "A".to_owned(),
        sample_rate: RATE,
        channels: 2,
        started_ms: 0,
    }
}

/// 入力のフレーム `frame`: どのビットも使う値 (NaN と無限大は除く)。
fn sample(frame: u64, channel: u64) -> f32 {
    let bits = (frame * 2 + channel)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .rotate_left(17);
    let value = f32::from_bits((bits >> 32) as u32);
    if value.is_finite() {
        value
    } else {
        -0.0
    }
}

fn expected(frames: std::ops::Range<u64>) -> Vec<u32> {
    frames
        .flat_map(|frame| [sample(frame, 0), sample(frame, 1)])
        .map(f32::to_bits)
        .collect()
}

struct Desk {
    input: Capturer,
    output: CueSender,
    cues: Cues,
    recorder: Recorder<Spool>,
}

impl Desk {
    fn new(takes: &Takes) -> Self {
        let pick = Pick { first: 0, count: 2 };
        let (input, captured) = capture(2, pick, 1, RATE as usize * 2);
        let (output, cues) = cues();
        let shape = Shape {
            input_rate: RATE,
            output_rate: RATE,
            channels: 2,
            offset: 0,
            max_frames: u64::MAX,
        };
        let spool = Spool {
            takes: takes.clone(),
            writing: None,
        };
        let mut recorder = Recorder::new(captured, shape, spool);
        recorder.set_latencies(0, 0);
        Self {
            input,
            output,
            cues,
            recorder,
        }
    }

    /// `frames` フレームめまで、入力と出力を並んで動かす。
    fn run(&mut self, frames: std::ops::Range<u64>) -> State {
        let mut state = State::Waiting;
        for from in (frames.start / BLOCK..frames.end / BLOCK).map(|block| block * BLOCK) {
            let at = Instant {
                nanos: 1_000_000_000 + from * 1_000_000_000 / u64::from(RATE),
                timed: true,
            };
            self.output.send(Cue::Clock {
                frame: from,
                at,
                position: Beats::from_ticks(from),
            });
            for (edge, opened) in [(START, true), (END, false)] {
                if (from..from + BLOCK).contains(&edge) {
                    self.output.send(Cue::Edge(RecordEdge {
                        frame: SampleFrame::new(edge),
                        latency: 0,
                        closed: (!opened).then(|| Beats::from_ticks(END)),
                        complete: !opened,
                        opened: opened.then(|| Beats::from_ticks(START)),
                        end: (!opened).then_some(TakeEnd::PunchedOut),
                    }));
                }
            }
            let data: Vec<f32> = (from..from + BLOCK)
                .flat_map(|frame| [sample(frame, 0), sample(frame, 1)])
                .collect();
            self.input.fill(&data, at);
            state = self.recorder.step(&mut self.cues);
        }
        state
    }
}

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("aoto-takes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    fn recovery(&self) -> PathBuf {
        self.0.join("recovery")
    }

    /// フォルダの中のファイル全部 (フォルダは、たどる)。
    fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).expect("list") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                found.extend(Self::files(&path));
            } else {
                found.push((path.clone(), std::fs::read(&path).expect("read")));
            }
        }
        found.sort();
        found
    }

    /// テイクを取り込んで、ビットのまま読む。
    fn imported(&self, takes: &Takes) -> Vec<u32> {
        let take = takes.read(NAME).expect("take");
        let folder = AssetFolder::of_project(&self.0.join("song.aoto")).expect("folder");
        let progress = Progress::default();
        let task = Task {
            files: Disk,
            wait: LOCK_WAIT,
            progress: &progress,
        };
        let sound = takes.sound(&take).expect("sound");
        let (source, ready) =
            prepare_take(task, &folder, Held::default(), sound, "Voice.wav").expect("import");
        ready.commit(&folder).expect("commit");
        assert_eq!(source.frames, take.frames);
        let file = folder
            .path()
            .join(aoto_core::asset_file_name(&source.content));
        let bytes = std::fs::read(file).expect("asset");
        bytes[44..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|four| u32::from_le_bytes(*four))
            .collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_take_reaches_the_project_folder_bit_for_bit() {
    let place = Place::new("whole");
    let folder = Folder::open(&Disk, &place.recovery()).expect("recovery");
    let takes = folder.takes(&Disk).expect("takes");
    let mut desk = Desk::new(&takes);
    assert_eq!(desk.run(0..START - BLOCK), State::Waiting);
    // 録り始めるまでは、何も作らない。
    assert_eq!(takes.list().expect("list").bytes(), 0);
    assert_eq!(
        desk.run(START - BLOCK..END + 2 * u64::from(RATE)),
        State::Over
    );
    let take = takes.read(NAME).expect("take");
    assert_eq!(
        (take.state, take.frames),
        (TakeState::Finished, END - START)
    );
    assert_eq!(take.gaps, []);
    let summary = take.finished.expect("finished").summary;
    assert_eq!(
        (summary.end, summary.slip_frames),
        (TakeEnd::PunchedOut, Some(0))
    );
    assert!(summary.clip.expect("a turn").complete);
    assert!(
        place.imported(&takes) == expected(START..END),
        "the bits differ"
    );
}

#[test]
fn a_killed_app_leaves_the_take_and_the_next_starts_never_touch_it() {
    let place = Place::new("killed");
    {
        let folder = Folder::open(&Disk, &place.recovery()).expect("recovery");
        let mut desk = Desk::new(&folder.takes(&Disk).expect("takes"));
        assert_eq!(desk.run(0..END - BLOCK), State::Rolling);
        // ここで落ちる: 終わりは、書かれない。
    }
    let spool = place.recovery().join("takes");
    let before = Place::files(&spool);
    assert_eq!(before.len(), 2);
    for _ in 0..2 {
        let mut app = App::with_recovery(Session::demo(), &place.recovery(), |_| {});
        let purge = Request::AssetPurge {
            expected: Expected::NOTHING,
        };
        app.execute(&purge).expect("purge");
        assert!(Place::files(&spool) == before, "a take was touched");
    }
    let folder = Folder::open(&Disk, &place.recovery()).expect("recovery");
    let takes = folder.takes(&Disk).expect("takes");
    let take = takes.read(NAME).expect("take");
    assert_eq!(take.state, TakeState::Writing);
    // 1 秒ごとに届かせているので、失うのは、多くても 1 秒と、終わりを待って持っているぶん。
    assert!(
        take.frames + 2 * u64::from(RATE) > END - START,
        "{}",
        take.frames
    );
    let whole = expected(START..START + take.frames);
    assert!(place.imported(&takes) == whole, "the bits differ");
}
