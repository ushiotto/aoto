//! 書いた線を、単純な数え方と比べる。
//!
//! 数え方は、決まりの文のとおり: 手 1 つと先 1 つごとに、いつ、どの値にしたかを並べ、終わったら、触っていた時間を 1 ms ずつたどって、
//! 「そのとき鳴っていたクリップの、そこ」に、そのときの値を置く。鳴っていたところは、ブロックごとの記録 ([`Rig::log`]) を引く。線にも、
//! 点にも、エンジンの報告の読み方にも、依らない。
//!
//! 時刻の粒 (ブロック 2 つと、線でつなぐ長さ) のぶんは、その近くにあった値なら、どれでもよいことにする。

use super::rig::*;

/// クリップの長さ (拍) と、比べる場所の数。
const BEATS: f64 = 2.0;
const GRID: usize = 128;
/// 時刻のずれとして許す長さ (ms)。
const NEAR: u64 = JOINED_MS + 2 * BLOCK_MS + 5;

const KNOBS: [(MixParam, Automated, f64); 2] =
    [(MixParam::Pan, PAN, 0.1), (MixParam::VolumeDb, VOLUME, 0.5)];
const HANDS: [&str; 3] = ["mouse", "midi", "key"];

#[derive(Debug, Clone)]
enum Step {
    Play(u64),
    /// 手、つまみ (2 なら両方)、掴んでいるか、動き (どれだけ前に、どの値か)。
    Touch(usize, usize, bool, Vec<(u64, i8)>),
    /// 合言葉のない、値だけの依頼。
    Set(usize, i8),
    /// 手と、どれだけ前に放したか。
    Release(usize, u64),
    Launch(usize),
    StopTrack,
    Stop,
    Start,
    Seek(u8),
    Tempo(u8),
    SongLoop(bool),
    /// だれかが線を書き直した。
    Line(usize, usize, i8),
    /// 断られる依頼。
    Refused(u8),
    Rename,
    Undo,
    Disarm,
    New,
}

fn step() -> impl Strategy<Value = Step> {
    let ago = prop_oneof![5 => 0_u64..15, 1 => 15_u64..400];
    let moves = prop::collection::vec((ago, -10_i8..=10), 1..5).prop_map(|mut own| {
        own.sort_by_key(|own| std::cmp::Reverse(own.0));
        own
    });
    prop_oneof![
        8 => (1_u64..40).prop_map(|own| Step::Play(own * 10)),
        1 => (60_u64..120).prop_map(|own| Step::Play(own * 10)),
        14 => (0_usize..3, 0_usize..3, any::<bool>(), moves)
            .prop_map(|(hand, knob, held, moves)| Step::Touch(hand, knob, held, moves)),
        2 => (0_usize..2, -10_i8..=10).prop_map(|(knob, value)| Step::Set(knob, value)),
        4 => (0_usize..3, 0_u64..60).prop_map(|(hand, ago)| Step::Release(hand, ago)),
        2 => (1_usize..=2).prop_map(Step::Launch),
        1 => Just(Step::StopTrack),
        1 => Just(Step::Stop),
        1 => Just(Step::Start),
        1 => (0_u8..8).prop_map(Step::Seek),
        1 => (0_u8..3).prop_map(Step::Tempo),
        1 => any::<bool>().prop_map(Step::SongLoop),
        1 => (0_usize..2, 0_usize..2, -10_i8..=10)
            .prop_map(|(scene, knob, value)| Step::Line(scene, knob, value)),
        3 => (0_u8..6).prop_map(Step::Refused),
        1 => Just(Step::Rename),
        1 => Just(Step::Undo),
        1 => Just(Step::Disarm),
        1 => Just(Step::New),
    ]
}

/// 手 1 つの、先 1 つの、1 度。
#[derive(Debug, Clone)]
struct Pass {
    hand: Option<usize>,
    knob: usize,
    scene: usize,
    launch: u64,
    held: bool,
    before: f64,
    moves: Vec<(u64, f64)>,
    end: Option<u64>,
}

/// 線の、場所ごとの、あってよい値。線がなければ `None`。
type Line = Option<Vec<(f64, f64)>>;

struct Model {
    passes: Vec<Pass>,
    /// シーンごと、つまみごとの線。
    lines: [[Line; 2]; 2],
    clips: [ClipId; 2],
    /// これより前の動きには、場所がない: 書くことにしたときか、最後の頭出し。
    armed: u64,
}

fn place(at: usize) -> f64 {
    f64::from(u32::try_from(at).expect("small")) * BEATS / 128.0
}

fn seen(rig: &Rig, scene: usize, knob: usize) -> Option<Vec<f64>> {
    let clip = rig.clip(scene);
    (0..GRID)
        .map(|at| value_at(&clip, KNOBS[knob].1, place(at)))
        .collect()
}

impl Model {
    fn of(rig: &Rig) -> Self {
        let mut own = Self {
            passes: Vec::new(),
            lines: [[None, None], [None, None]],
            clips: [rig.clip(0).id, rig.clip(1).id],
            armed: rig.now(),
        };
        own.look(rig);
        own
    }

    /// 線を、いまのとおりに覚え直す。
    fn look(&mut self, rig: &Rig) {
        for (scene, lines) in self.lines.iter_mut().enumerate() {
            for (knob, line) in lines.iter_mut().enumerate() {
                let own = seen(rig, scene, knob);
                *line = own.map(|own| own.into_iter().map(|value| (value, value)).collect());
            }
        }
    }

    /// 時刻 `at` に鳴っていたところ。いまのものは、記録の先にある。
    fn sounded(rig: &Rig, at: u64) -> Option<Sounded> {
        let now = rig.sounded().filter(|own| own.at <= at);
        now.or_else(|| {
            let after = rig.log.partition_point(|own| own.at <= at);
            let own = rig.log[..after].last().copied()?;
            (at < own.at + BLOCK_MS).then_some(own)
        })
    }

    /// 時刻 `at` の前後に、起動の境目か、位置の飛びがあるか: そこの動きは、どちらの側のものとも言える。
    fn is_unclear(rig: &Rig, at: u64) -> bool {
        let around = (at.saturating_sub(NEAR)..=at + NEAR).step_by(5);
        // いまのブロックの頭も: 始まったばかりのものは、そこにしか見えない。
        let now = rig.now().min(at + NEAR);
        let own: Vec<Option<Sounded>> = around
            .filter(|at| *at < now)
            .chain([now])
            .map(|at| Self::sounded(rig, at))
            .collect();
        own.windows(2).any(|own| match (own[0], own[1]) {
            (None, None) => false,
            (Some(from), Some(to)) => {
                let gone = (to.at - from.at) as f64 * from.pace;
                let jumped = (from.elapsed + gone - to.elapsed).abs() > 1e-3;
                from.launch != to.launch || from.clip != to.clip || jumped
            }
            _ => true,
        })
    }

    /// 起動 `pass.launch` が鳴り終えた時刻。まだ鳴っていれば `None`。
    fn over(rig: &Rig, pass: &Pass) -> Option<u64> {
        let start = pass.moves[0].0;
        let from = rig.log.partition_point(|own| own.at + BLOCK_MS <= start);
        let mut last = start;
        for own in rig.log[from..].iter().copied().chain(rig.sounded()) {
            if own.launch != pass.launch || own.at > last + BLOCK_MS + 20 {
                return Some(last + BLOCK_MS);
            }
            last = own.at;
        }
        (rig.now() > last + BLOCK_MS + 20 || rig.sounded().is_none()).then_some(last + BLOCK_MS)
    }

    /// 時刻が進んだ。
    fn settle(&mut self, rig: &Rig) {
        let now = rig.now();
        let mut ended = false;
        for pass in &mut self.passes {
            let last = pass.moves.last().expect("a move").0;
            let patience = if pass.held { LET_GO_HELD_MS } else { LET_GO_MS };
            if pass.end.is_none() && now >= last + patience {
                pass.end = Some(last + patience);
            }
            if let Some(over) = Self::over(rig, pass) {
                ended |= true;
                pass.end = Some(pass.end.map_or(over, |end| end.min(over)));
            }
        }
        if ended || self.passes.iter().all(|pass| pass.end.is_some()) {
            self.write(rig);
        }
    }

    /// `ends` のものを、時刻 `at` で終わらせて、書く。
    fn end(&mut self, rig: &Rig, at: u64, ends: impl Fn(&Pass) -> bool) {
        let mut any = false;
        for pass in self.passes.iter_mut().filter(|pass| ends(pass)) {
            any = true;
            let last = pass.moves.last().expect("a move").0;
            pass.end.get_or_insert(at.max(last + 1));
        }
        if any {
            self.write(rig);
        }
    }

    /// 終わったものを、線に重ねる。
    fn write(&mut self, rig: &Rig) {
        let passes = std::mem::take(&mut self.passes);
        let (ended, open): (Vec<Pass>, _) = passes.into_iter().partition(|own| own.end.is_some());
        self.passes = open;
        for pass in ended {
            let end = pass.end.expect("ended");
            let start = pass.moves[0].0;
            let line = &mut self.lines[pass.scene][pass.knob];
            let line = line.get_or_insert_with(|| vec![(pass.before, pass.before); GRID]);
            let value = |at: u64| {
                let after = pass.moves.partition_point(|own| own.0 <= at);
                pass.moves[after.max(1) - 1].1
            };
            let own: Vec<Sounded> = rig.log.iter().copied().chain(rig.sounded()).collect();
            let own: Vec<Sounded> = own
                .into_iter()
                .filter(|own| own.launch == pass.launch)
                .collect();
            let slack = STEP * if pass.knob == 0 { 2.0 } else { 80.0 } + 1e-3;
            for at in start - NEAR..end + NEAR {
                let after = own.partition_point(|own| own.at <= at).max(1);
                let from = own[after - 1];
                let gone = at as f64 - from.at as f64;
                let beat = (from.elapsed + gone * from.pace).rem_euclid(BEATS);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "0 以上 GRID 以下"
                )]
                let cell = (beat / BEATS * 128.0).round() as usize % GRID;
                let around = (at.saturating_sub(NEAR).max(start)..=(at + NEAR).min(end)).map(value);
                let (low, high) = around.fold((f64::MAX, f64::MIN), |own, value| {
                    (own.0.min(value - slack), own.1.max(value + slack))
                });
                let inside = start + NEAR <= at && at + NEAR < end;
                let old = line[cell];
                line[cell] = if inside {
                    (low, high)
                } else {
                    (old.0.min(low), old.1.max(high))
                };
            }
        }
    }

    /// 手 `hand` が、つまみ `knob` を動かした。返すのは、書かない動きがあったか。
    fn touch(
        &mut self,
        rig: &Rig,
        (hand, knob): (Option<usize>, usize),
        held: bool,
        before: f64,
        moves: &[(u64, f64)],
    ) -> bool {
        let mut dropped = false;
        let mut value = before;
        for (at, next) in moves {
            let before = std::mem::replace(&mut value, *next);
            let own = Self::sounded(rig, *at).filter(|_| *at >= self.armed);
            let own = own.filter(|own| Some(own.launch) == rig.sounded().map(|own| own.launch));
            let Some(own) = own else {
                dropped = true;
                continue;
            };
            let same = |pass: &&mut Pass| {
                (pass.hand, pass.knob, pass.launch) == (hand, knob, own.launch)
                    && pass.end.is_none()
            };
            if let Some(pass) = self.passes.iter_mut().rfind(same) {
                let last = pass.moves.last().expect("a move").0;
                let patience = if pass.held { LET_GO_HELD_MS } else { LET_GO_MS };
                if *at < last {
                    // 動きは分からなくても、掴んでいるかは分かる。
                    pass.held = held;
                    dropped = true;
                    continue;
                }
                if *at < last + patience {
                    pass.held = held;
                    pass.moves.push((*at, *next));
                    continue;
                }
                pass.end = Some(last + patience);
            }
            self.passes.push(Pass {
                hand,
                knob,
                scene: usize::from(own.clip == self.clips[1]),
                launch: own.launch,
                held,
                before,
                moves: vec![(*at, *next)],
                end: None,
            });
        }
        dropped
    }

    fn check(&self, rig: &Rig) -> Result<(), TestCaseError> {
        for (scene, lines) in self.lines.iter().enumerate() {
            for (knob, line) in lines.iter().enumerate() {
                let own = seen(rig, scene, knob);
                let (Some(line), Some(own)) = (line, &own) else {
                    prop_assert_eq!(
                        line.is_some(),
                        own.is_some(),
                        "シーン {} つまみ {}: {:?}",
                        scene,
                        knob,
                        self.passes
                    );
                    continue;
                };
                for (at, (value, (low, high))) in own.iter().zip(line).enumerate() {
                    prop_assert!(
                        low - 1e-6 <= *value && *value <= high + 1e-6,
                        "シーン {scene} つまみ {knob} の {} 拍: {value} は {low} から {high} のはず", place(at)
                    );
                }
            }
        }
        let writing = rig
            .app
            .playhead()
            .playhead
            .writing
            .map_or_default(|own| own.hands);
        let open = self.passes.iter().filter(|pass| pass.end.is_none()).count();
        prop_assert_eq!(writing.len(), open, "{:?} {:?}", writing, self.passes);
        Ok(())
    }
}

fn value_of(knob: usize, value: i8) -> f32 {
    #[expect(clippy::cast_possible_truncation, reason = "小さい数")]
    let value = (f64::from(value) * KNOBS[knob].2) as f32;
    value
}

/// 断られる依頼。
fn refused(kind: u8, taken: &std::path::Path) -> Request {
    let elsewhere = Expected {
        document: Some(aoto_ipc::DocumentId::named(b"another")),
        revision: None,
    };
    let ask = |command, expected| Request::Dispatch {
        command,
        expected,
        gesture: None,
    };
    match kind {
        0 => ask(Command::TempoSet { bpm: -1.0 }, Expected::NOTHING),
        1 => ask(Command::Undo, elsewhere),
        2 => Request::Batch {
            commands: vec![Command::TempoSet { bpm: 90.0 }, Command::Undo],
            expected: Expected::NOTHING,
            gesture: Some("mouse".into()),
        },
        3 => Request::Touch {
            gesture: "another".into(),
            grip: HandGrip::Held,
            commands: vec![turn(MixParam::Pan, 0.3), turn(MixParam::Pan, 9.0)],
            moves: Vec::new(),
            expected: Expected::NOTHING,
        },
        4 => Request::Save {
            path: None,
            overwrite: None,
            expected: Expected::NOTHING,
        },
        _ => Request::Save {
            path: Some(taken.to_owned()),
            overwrite: None,
            expected: Expected::NOTHING,
        },
    }
}

fn run(steps: Vec<Step>, waits: bool, taken: &std::path::Path) -> Result<(), TestCaseError> {
    let mut rig = Rig::armed(BEATS);
    if !waits {
        // 起動も停止も、頼んだすぐあとのブロックから。
        rig.run(Command::LaunchSetQuantize {
            quantize: aoto_core::LaunchQuantize::None,
        });
    }
    let mut model = Model::of(&rig);
    // 触り始める前のもの。ほかの編集が何もなければ、Undo 1 回でここに戻る。
    let mut before: Option<Project> = None;
    for step in steps {
        // 前の Step からの時間は、`Play` が進めてある。
        model.settle(&rig);
        let now = rig.now();
        let strip =
            |rig: &Rig, knob: usize| f64::from(rig.project().tracks[0].strip.get(KNOBS[knob].0));
        let command = match step.clone() {
            Step::Play(ms) => {
                for _ in 0..ms / BLOCK_MS {
                    rig.block();
                    model.settle(&rig);
                    rig.app.tend_writing();
                    model.check(&rig)?;
                }
                continue;
            }
            Step::Touch(hand, knob, held, moves) => {
                let knobs = if knob == 2 { 0..2 } else { knob..knob + 1 };
                let mut last = u64::MAX;
                let mut times: Vec<(u64, i8)> = Vec::new();
                for (ago, value) in moves {
                    // 起動の境目の近くの動きは、使わない。
                    let at = now - ago;
                    if ago < last && !Model::is_unclear(&rig, at) {
                        times.push((at, value));
                        last = ago;
                    }
                }
                let Some((_, end)) = times.last().copied() else {
                    continue;
                };
                before.get_or_insert_with(|| rig.project());
                let olds: Vec<f64> = knobs.clone().map(|knob| strip(&rig, knob)).collect();
                let commands: Vec<Command> = knobs
                    .clone()
                    .map(|knob| turn(KNOBS[knob].0, value_of(knob, end)))
                    .collect();
                let moves = knobs.clone().enumerate().flat_map(|(index, knob)| {
                    times.iter().map(move |(at, value)| HandMove {
                        command: index + 1,
                        at: *at,
                        value: value_of(knob, *value).into(),
                    })
                });
                let request = Request::Touch {
                    gesture: HANDS[hand].into(),
                    grip: if held {
                        HandGrip::Held
                    } else {
                        HandGrip::Loose
                    },
                    commands,
                    moves: moves.collect(),
                    expected: Expected::NOTHING,
                };
                // ほかの手が触っていたら、そこまで。
                model.end(&rig, now, |pass| {
                    pass.hand != Some(hand) && knobs.contains(&pass.knob)
                });
                rig.app.execute(&request).expect("touch");
                for (knob, old) in knobs.zip(olds) {
                    let moves: Vec<(u64, f64)> = times
                        .iter()
                        .map(|(at, value)| (*at, f64::from(value_of(knob, *value))))
                        .collect();
                    let dropped = model.touch(&rig, (Some(hand), knob), held, old, &moves);
                    let told = rig
                        .refusals()
                        .iter()
                        .any(|own| own.1 == Some(KNOBS[knob].1));
                    prop_assert_eq!(dropped, told, "{:?} {:?}", moves, rig.refusals());
                }
                model.check(&rig)?;
                continue;
            }
            Step::Set(knob, value) => {
                if Model::is_unclear(&rig, now) {
                    continue;
                }
                before.get_or_insert_with(|| rig.project());
                let old = strip(&rig, knob);
                model.end(&rig, now, |pass| pass.hand.is_some() && pass.knob == knob);
                rig.run(turn(KNOBS[knob].0, value_of(knob, value)));
                model.touch(
                    &rig,
                    (None, knob),
                    false,
                    old,
                    &[(now, f64::from(value_of(knob, value)))],
                );
                model.check(&rig)?;
                continue;
            }
            Step::Release(hand, ago) => {
                let grip = HandGrip::Released { at: now - ago };
                rig.hand(HANDS[hand], grip, MixParam::Pan, &[]);
                model.end(&rig, now - ago, |pass| pass.hand == Some(hand));
                // 放したあと、だれも触っていなければ、黙っていたものも書く。
                if model.passes.iter().any(|pass| pass.end.is_some()) {
                    model.write(&rig);
                }
                model.check(&rig)?;
                continue;
            }
            Step::Refused(kind) => {
                let session = rig.app.document().session().clone();
                prop_assert!(rig.app.execute(&refused(kind, taken)).is_err(), "{kind}");
                // もう終わっていたものは、断られた依頼とは別に、書かれている。
                if model.passes.iter().all(|pass| pass.end.is_none()) {
                    prop_assert_eq!(rig.app.document().session(), &session);
                }
                model.check(&rig)?;
                continue;
            }
            Step::New => {
                let new = Request::New {
                    expected: Expected::NOTHING,
                };
                rig.app.execute(&new).expect("new");
                rig.play(100);
                prop_assert_eq!(rig.app.playhead().playhead.writing, None);
                prop_assert!(!rig.app.dirty());
                return Ok(());
            }
            Step::Line(scene, knob, value) => {
                before = None;
                let command = Command::EnvelopeSet {
                    track: 1.into(),
                    scene: (scene + 1).into(),
                    target: EnvelopeTarget::TrackMix {
                        param: KNOBS[knob].0,
                    },
                    points: vec![format!("0:{}:hold", value_of(knob, value))
                        .parse()
                        .expect("point")],
                };
                rig.run(command);
                let value = f64::from(value_of(knob, value));
                model.lines[scene][knob] = Some(vec![(value, value); GRID]);
                model.check(&rig)?;
                continue;
            }
            Step::Launch(scene) => Command::ClipLaunch {
                track: 1.into(),
                scene: scene.into(),
            },
            Step::StopTrack => Command::TrackStop { track: 1.into() },
            Step::Stop => Command::TransportStop,
            Step::Start => Command::TransportStart,
            Step::Seek(beat) => Command::TransportSeek {
                position: aoto_core::SongPosition::Beats(beat.into()),
            },
            Step::Tempo(own) => Command::TempoSet {
                bpm: 100.0 + 20.0 * f64::from(own),
            },
            Step::SongLoop(enabled) => Command::LoopSetEnabled { enabled },
            Step::Rename => Command::TrackRename {
                track: 1.into(),
                name: format!("{now}"),
            },
            Step::Undo => Command::Undo,
            Step::Disarm => Command::EnvelopeArm { armed: false },
        };
        let goes_on = matches!(
            command,
            Command::ClipLaunch { .. } | Command::TrackStop { .. }
        );
        if !goes_on {
            model.end(&rig, now, |_| true);
        }
        let undone = matches!(command, Command::Undo);
        let edit = command.class() == aoto_core::CommandClass::Edit;
        rig.app.execute(&dispatch(command.clone())).ok();
        if undone {
            if let Some(before) = before.take().filter(|_| model.passes.is_empty()) {
                // 触ったことが 1 度なら、Undo 1 回で、その前。
                let depth = rig.app.document().session().project() == &before;
                prop_assert!(depth || rig.app.execute(&dispatch(Command::Undo)).is_ok());
            }
            model.look(&rig);
        } else {
            model.check(&rig)?;
        }
        if matches!(
            command,
            Command::TransportSeek { .. } | Command::TransportStart
        ) {
            model.armed = now;
        }
        if edit {
            before = None;
        }
        if matches!(command, Command::EnvelopeArm { .. }) {
            rig.play(30);
            rig.run(Command::EnvelopeArm { armed: true });
            model.armed = rig.now();
        }
        // 頼んだことが当たるまで。
        rig.block();
        model.settle(&rig);
        rig.app.tend_writing();
        model.check(&rig)?;
    }
    // 履歴を、端から端まで戻って、やり直す。
    rig.run(Command::EnvelopeArm { armed: false });
    let end = rig.project();
    let mut undone = 0;
    while rig.app.execute(&dispatch(Command::Undo)).is_ok() {
        undone += 1;
    }
    for _ in 0..undone {
        rig.run(Command::Redo);
    }
    prop_assert_eq!(rig.project(), end);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// 何をどの順でしても、線は、触っていたところが鳴っていたとおりで、ほかは前のまま。
    #[test]
    fn whatever_happens_the_line_is_what_was_heard(
        steps in prop::collection::vec(step(), 1..40),
        waits in any::<bool>(),
    ) {
        let taken = scratch("model");
        std::fs::write(&taken, "somebody's").expect("write");
        run(steps, waits, &taken)?;
    }
}
