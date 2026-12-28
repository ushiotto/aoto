//! トラックの音の出所の行き来を、小さな表と比べる: 本物の [`Session`] と [`Engine`] を、でたらめに頼みながら動かす。
//!
//! 表は、頼まれたことを、その場で 1 つずつ当てるだけのもの。本物は、制御側が依頼を並べ、計画が (飛ばされたり、古い報告のまま作られたり
//! しながら) 届き、エンジンが境界で起こす。どちらも同じ出所にいて、同じものを待っているはず。

use super::*;
use aoto_core::{ClipId, LaunchMode, LaunchReport};
use aoto_engine::launch::{Launches, Source};
use aoto_engine::plan::RenderPlan;

/// 出所だけを見るので、レートは低くてよい。
const RATE: u32 = 8_000;
/// 240 BPM の 1 拍。
const BEAT: usize = 2_000;
const BAR: u64 = 4;
const LOOP: u64 = 16;

/// 出所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Out {
    Song,
    Clip(ClipId),
    Stopped,
}

/// 待っているもの: 何へ移るか、起きる拍、頼んだときに待つ境界があったか。
type Waiting = Option<(Out, u64)>;

/// 頼まれたことを、その場で当てる表。
#[derive(Debug)]
struct Table {
    out: Out,
    waiting: Waiting,
    /// 次の拍 (ループの中)。
    beat: u64,
}

impl Table {
    fn ask(&mut self, to: Out, waits: bool) {
        if waits {
            self.waiting = Some((to, self.beat.next_multiple_of(BAR)));
        } else {
            (self.out, self.waiting) = (to, None);
        }
    }

    /// toggle のクリップを押した。
    fn press(&mut self, clip: ClipId, waits: bool) {
        match (self.waiting, self.out) {
            (Some((to, _)), _) if to == Out::Clip(clip) => self.waiting = None,
            (None, out) if out == Out::Clip(clip) => self.ask(Out::Stopped, waits),
            _ => self.ask(Out::Clip(clip), waits),
        }
    }

    fn lose(&mut self, clip: ClipId) {
        if self.waiting.is_some_and(|(to, _)| to == Out::Clip(clip)) {
            self.waiting = None;
        }
        if self.out == Out::Clip(clip) {
            self.out = Out::Stopped;
        }
    }

    fn seek(&mut self, beat: u64) {
        self.beat = beat;
        if let Some((_, at)) = &mut self.waiting {
            *at = beat.next_multiple_of(BAR);
        }
    }

    /// 1 拍ぶん進む。
    fn step(&mut self) {
        let wrapped = self.beat == LOOP;
        if wrapped {
            self.beat = 0;
        }
        if let Some((to, _)) = self.waiting.filter(|(_, at)| wrapped || *at <= self.beat) {
            self.ask(to, false);
        }
        self.beat += 1;
    }

    /// 止まっているトラックが止まるのを待つのは、何も待っていないのと同じ。
    fn waits_for(&self) -> Option<Out> {
        let to = self.waiting.map(|(to, _)| to);
        to.filter(|to| *to != self.out || matches!(to, Out::Clip(_)))
    }
}

/// 本物。
struct Real {
    song: Session,
    planner: Planner,
    engine: Engine,
    plan: RenderPlan,
    /// 古くなっているかもしれない報告。
    report: LaunchReport,
}

impl Real {
    fn new(song: Session) -> Self {
        let mut planner = Planner::new(RATE);
        let made = planner.plan(Generation::FIRST, song.project(), song.runtime());
        Self {
            plan: made.expect("a plan"),
            planner,
            engine: Engine::playing(RATE, Play::Song),
            song,
            report: LaunchReport::default(),
        }
    }

    fn run(&mut self, commands: &[Command]) {
        self.song.settle_launches(&self.report, false);
        run(&mut self.song, commands);
        let (project, runtime) = (self.song.project(), self.song.runtime());
        let made = self.planner.plan(Generation::FIRST, project, runtime);
        self.plan = made.expect("a plan");
    }

    fn render(&mut self, frames: usize) {
        self.engine.render(&self.plan, &mut vec![0.0; frames * 2]);
    }

    fn reopen(&mut self) {
        if let Some(mut point) = self.engine.resume_point() {
            point.launches = Launches::from_words(&point.launches.to_words());
            self.engine = Engine::playing(RATE, Play::Song);
            self.engine.resume(&point);
            // 計画の置き場は、前のエンジンのもの。
            self.run(&[]);
        }
    }

    fn now(&self) -> (Out, Option<Out>) {
        let id = self.song.project().tracks[0].id;
        let clip_of = |launch: u64| {
            let requests = self.song.runtime().requests_of(id);
            requests.iter().find(|own| own.launch == launch)
        };
        let to = |launch: u64| match clip_of(launch).expect("the request").action {
            LaunchAction::Start { clip } => Out::Clip(clip),
            LaunchAction::Return => Out::Song,
            _ => Out::Stopped,
        };
        let launches = self.engine.launches();
        let lane = launches.lanes.iter().flatten().find(|own| own.track == id);
        let out = match lane.map(|own| own.lane.source) {
            None | Some(Source::Song { .. }) => Out::Song,
            Some(Source::Session(active)) => to(active.launch),
            Some(Source::Stopped) => Out::Stopped,
        };
        let waiting = lane
            .and_then(|own| own.lane.queued)
            .map(|own| to(own.launch));
        (
            out,
            waiting.filter(|to| *to != out || matches!(to, Out::Clip(_))),
        )
    }
}

/// トラック 1 本、押したときの動きが `mode` のクリップ 2 つ、曲には配置が 2 つ (拍 1〜3 と 4〜10)。
fn stage(mode: LaunchMode) -> Session {
    let mut song = Session::default();
    let named = |name: &str| name.to_owned();
    let track = 1.into();
    let mut commands = vec![
        Command::TempoSet { bpm: 240.0 },
        Command::TrackAdd { name: named("T") },
    ];
    for scene in 1..=2usize {
        commands.extend([
            Command::SceneAdd { name: named("S") },
            Command::ClipSet {
                track,
                scene: scene.into(),
                name: named("C"),
            },
            Command::ClipSetLaunchMode {
                track,
                scene: scene.into(),
                mode,
            },
        ]);
    }
    for (start, length) in [(1.0, 2.0), (4.0, 6.0)] {
        commands.push(Command::ArrangeAdd {
            track,
            scene: 1.into(),
            start: SongPosition::Beats(start),
            length: Some(length),
        });
    }
    commands.extend(edits::loop_over(0.0, 16.0));
    commands.push(Command::TransportStart);
    run(&mut song, &commands);
    song
}

/// `seed` の台本を最後まで動かす。1 つのブロックのあいだに頼むのは `most` 回まで。食い違ったら、頼んだことを返す。
/// 報告は、toggle なら、いつも新しいもの。
fn played(seed: u64, most: u64, mode: LaunchMode) -> Result<(), String> {
    let mut dice = Dice(seed);
    let song = stage(mode);
    let slots = &song.project().tracks[0].clips;
    let clips = [0, 1].map(|at| slots[at].as_ref().expect("a clip").id);
    let mut real = Real::new(song);
    let mut table = Table {
        out: Out::Song,
        waiting: None,
        beat: 0,
    };
    let (mut here, mut gone) = ([true; 2], Vec::new());
    let mut log = Vec::new();
    let track = 1.into();
    for block in 0..24 {
        if mode == LaunchMode::Toggle || dice.below(3) > 0 {
            real.report = real.engine.launches().report();
        }
        for _ in 0..=dice.below(most + 1) {
            let waits = dice.below(2) == 0;
            let quantize = if waits {
                LaunchQuantize::Bar
            } else {
                LaunchQuantize::None
            };
            let which = usize::try_from(dice.below(2)).expect("a slot");
            let scene = (which + 1).into();
            let set = Command::LaunchSetQuantize { quantize };
            let op = dice.below(8);
            let (commands, name) = match op {
                0 | 1 if here[which] => {
                    match mode {
                        LaunchMode::Toggle => table.press(clips[which], waits),
                        LaunchMode::Trigger => table.ask(Out::Clip(clips[which]), waits),
                    }
                    (vec![set, Command::ClipLaunch { track, scene }], "press")
                }
                2 => {
                    table.ask(Out::Stopped, waits);
                    (vec![set, Command::TrackStop { track }], "stop")
                }
                3 => {
                    table.ask(Out::Song, waits);
                    let (track, now) = (Some(track), !waits);
                    let set = Command::LaunchSetQuantize {
                        quantize: LaunchQuantize::Bar,
                    };
                    (vec![set, Command::ArrangeReturn { track, now }], "return")
                }
                4 if here[which] => {
                    table.lose(clips[which]);
                    here[which] = false;
                    gone.push(which);
                    (vec![Command::ClipClear { track, scene }], "clear")
                }
                5 if !gone.is_empty() => {
                    let back = gone.pop().expect("a slot");
                    here[back] = true;
                    // 境界の設定も編集なので、消したところまで取り消してから、やり直しは捨てる。
                    let mut undone = real.song.clone();
                    let mut undos = 0;
                    while undone.project().tracks[0].clips[back].is_none() {
                        run(&mut undone, &[Command::Undo]);
                        undos += 1;
                    }
                    (vec![Command::Undo; undos], "undo")
                }
                6 => {
                    let beat = dice.below(LOOP);
                    table.seek(beat);
                    let beats = f64::from(u32::try_from(beat).expect("small"));
                    (vec![edits::seek(beats)], "seek")
                }
                7 => {
                    table.out = Out::Song;
                    table.waiting = None;
                    (vec![Command::TrackRemove { track }, Command::Undo], "cut")
                }
                _ => continue,
            };
            log.push(format!("{block} @{} {name} {which} {waits}", table.beat));
            real.run(&commands);
            if most > 1 && dice.below(2) == 0 {
                continue;
            }
        }
        if dice.below(6) == 0 {
            log.push("reopen".to_owned());
            real.render(0);
            real.reopen();
        }
        for _ in 0..=dice.below(3) {
            table.step();
            real.render(BEAT);
        }
        let expected = (table.out, table.waits_for());
        let heard = real.now();
        if heard != expected {
            return Err(format!("{seed}: {heard:?} ではなく {expected:?}\n{log:#?}"));
        }
    }
    Ok(())
}

/// ブロックごとに 1 つずつでも、続けていくつ頼んでも、表のとおり。
///
/// toggle は、押したときに何が鳴っているかで意味が変わるので、報告が新しいときだけを比べる: 待っていた起動が報告のあとで始まっていれば、
/// 制御側は、押したものが止めるためなのか、始めるためなのかを知りようがない。ほかの依頼は、報告がどれだけ古くても同じ。
#[test]
fn the_sources_of_a_track_follow_the_table() {
    for mode in [LaunchMode::Toggle, LaunchMode::Trigger] {
        for most in [1, 3] {
            let played = (1..=250).filter_map(|seed| played(seed * 7_919, most, mode).err());
            let failed: Vec<String> = played.collect();
            let shortest = failed.iter().min_by_key(|error| error.len());
            assert_eq!(
                shortest,
                None,
                "{mode:?}、{most} 個まで: {} 件",
                failed.len()
            );
        }
    }
}

/// 境界の前に、toggle の A、B、B、A と押せば、A が待つ (#273)。
#[test]
fn a_replaced_launch_does_not_come_back_when_its_successor_is_withdrawn() {
    let song = stage(LaunchMode::Toggle);
    let slots = &song.project().tracks[0].clips;
    let first = slots[0].as_ref().expect("a clip").id;
    let mut real = Real::new(song);
    real.render(BEAT);
    for scene in [1, 2, 2, 1] {
        let (track, scene) = (1.into(), scene.into());
        real.run(&[Command::ClipLaunch { track, scene }]);
    }
    real.render(1);
    assert_eq!(real.now(), (Out::Song, Some(Out::Clip(first))));
}
