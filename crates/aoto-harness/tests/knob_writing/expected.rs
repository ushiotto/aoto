//! 決まりの文だけから作った、単純な数え方。アプリの読み方・定数・線のどれも使わず、書いた線がこの幅に入るか、履歴がこのとおりかを見る。
//!
//! - **どこ**: ブロックごとに、エンジンの報告をそのまま書き留めた記録 ([`Rig::log`]) を引く。
//! - **いつまで**: 手 1 つと先 1 つごとに、放した・黙った・起動が終わった、のうち、いちばん早いもの。
//! - **いつ書くか**: 放したと届いたか、次のところで動いたか、別の依頼が来たとき。どれもなければ、終わったあと、最後に何か届いてから 500 ms。
//! - **履歴**: 段ごとに、変えたものと、変えたあとの値だけを持つ。戻るとは、頭からの段を 1 つ少なく重ねること。
//!
//! 数は、どれも文書 (`docs/architecture.md`) に書いてあるもの。

use std::collections::BTreeMap;

use super::rig::*;

/// クリップの長さ (拍) と、比べる場所の数。
pub const BEATS: f64 = 2.0;
const GRID: i64 = 128;
/// 放すときの分からない手と、掴んでいる手が、黙って放したことになるまで (ms)。
const LOOSE: u64 = 800;
const HELD: u64 = 60_000;
/// 終わったものを、書かずに待つ (ms)。
const LATE: u64 = 500;
/// 時刻から決まる場所の幅 (ms): 線でつなぐ 20、ブロック 1 つの 10、丸めの 1。音が途切れたら、時計との違いの 15 も。
const NEAR: u64 = 31;
const NEAR_AFTER_STALL: u64 = 46;
/// 起動の境目から、これより近い動きは、どちらの側のものとも言える (ms)。
const EDGE: u64 = 16;
/// 1 ms に進む、いちばん長い拍 (140 BPM)。
const FASTEST: f64 = 140.0 / 60_000.0;

/// 動かすつまみと、画面の 1 刻み、捨ててよい違い (つまみの端から端までの 1/400)。
pub const KNOBS: [(MixParam, Automated, f64, f64); 2] = [
    (MixParam::Pan, PAN, 0.1, 2.0 / 400.0),
    (MixParam::VolumeDb, VOLUME, 0.5, 80.0 / 400.0),
];

/// 変わりうるもの 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Value(usize),
    /// シーンと、つまみ。
    Line(usize, usize),
    Name,
    Tempo,
    Loop,
}

/// 線の、場所ごとの、あってよい値。線がなければ `None`。
type Bounds = Option<Vec<(f64, f64)>>;

/// 変えたあとのもの。`exact` は、まだ見ていなければ `None` で、次に見たものになる。
#[derive(Debug, Clone, Default)]
pub struct After {
    exact: Option<String>,
    bounds: Bounds,
}

/// 履歴の 1 段。
#[derive(Debug, Clone)]
struct Step {
    id: u64,
    parts: BTreeMap<Part, After>,
    /// この段が捨てた、やり直せる段。できたあと 1 度めに見るまで: 何も変わっていなければ、段はできず、捨ててもいない。
    replaced: Option<Vec<Step>>,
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
    /// 触る前の、履歴の段。
    since: u64,
    /// 時刻と、クリップの頭から進んだ拍と、値。
    moves: Vec<(u64, f64, f64)>,
    news: u64,
    /// 終わった起動なら、終わりの拍。
    over: Option<f64>,
    /// もう何も届かない。
    done: bool,
}

impl Pass {
    fn last(&self) -> u64 {
        self.moves.last().expect("a move").0
    }

    fn silent_at(&self) -> u64 {
        self.last() + if self.held { HELD } else { LOOSE }
    }

    fn is_going(&self, now: u64) -> bool {
        self.over.is_none() && now < self.silent_at()
    }
}

#[derive(Clone)]
pub struct Model {
    base: BTreeMap<Part, After>,
    steps: Vec<Step>,
    undone: Vec<Step>,
    passes: Vec<Pass>,
    gesture: Option<usize>,
    /// 段の番号。大きいほど、あと。
    count: u64,
    clips: [ClipId; 2],
    /// シーンごとの、つまみの線を持てる数。
    room: [usize; 2],
    /// これより前の動きには、場所がない: 書くことにしたときか、最後の頭出し。
    armed: u64,
    /// 最後に報告を読んだ時刻。
    looked: u64,
    /// 報告と報告のあいだに、音が途切れたところ。
    gaps: Vec<(u64, u64)>,
    /// 最後に読んでから、途切れた長さ。
    stalled: u64,
    near: u64,
    /// 数え始めたときの、アプリの履歴の段の数。
    depth: usize,
}

fn place(at: usize) -> f64 {
    f64::from(u32::try_from(at).expect("small")) * BEATS / 128.0
}

fn exact(project: &Project, part: Part) -> String {
    let track = &project.tracks[0];
    match part {
        Part::Value(knob) => track.strip.get(KNOBS[knob].0).to_bits().to_string(),
        Part::Line(scene, knob) => {
            let clip = track.clips[scene].as_ref().expect("clip");
            format!("{:?}", clip.envelope(KNOBS[knob].1.into()))
        }
        Part::Name => track.name.clone(),
        Part::Tempo => project.tempo_at_start().to_bits().to_string(),
        Part::Loop => project.transport.loop_range.enabled.to_string(),
    }
}

fn sampled(project: &Project, scene: usize, knob: usize) -> Option<Vec<f64>> {
    let clip = project.tracks[0].clips[scene].as_ref().expect("clip");
    let grid = 0..usize::try_from(GRID).expect("small");
    grid.map(|at| value_at(clip, KNOBS[knob].1, place(at)))
        .collect()
}

/// 状態 `project` が、`before` に段 `step` を重ねたものか。`all` は、変わりうるもの: 段にないものは、変わっていない。
fn is_after(step: &Step, before: &Project, project: &Project, all: &[Part]) -> bool {
    let mut others = all.iter().filter(|part| !step.parts.contains_key(part));
    let same = others.all(|part| exact(before, *part) == exact(project, *part));
    let mut own = step
        .parts
        .iter()
        .map(|(part, own)| match (&own.exact, *part) {
            (Some(wanted), part) => exact(project, part) == *wanted,
            (None, Part::Line(scene, knob)) => {
                let found = sampled(project, scene, knob);
                let mut both = found.iter().flatten().zip(own.bounds.iter().flatten());
                found.is_some() == own.bounds.is_some()
                    && both
                        .all(|(value, (low, high))| low - 1e-6 <= *value && *value <= high + 1e-6)
            }
            (None, _) => true,
        });
    same && own.all(|own| own)
}

/// 段 `steps` を、順に、状態 `states` (はじめと、アプリの段 1 つごと) に当てる。どの段も、次の状態にするか、何も変えずに段にならなかった。
/// `found` は、段ごとの、そのあとの状態の番号。
fn fits(steps: &[Step], states: &[Project], all: &[Part], found: &mut Vec<usize>) -> bool {
    let at = found.last().copied().unwrap_or(0);
    let Some(step) = steps.get(found.len()) else {
        return at + 1 == states.len();
    };
    for next in [at + 1, at] {
        let own = states.get(next);
        if own.is_some_and(|own| is_after(step, &states[at], own, all)) {
            found.push(next);
            if fits(steps, states, all, found) {
                return true;
            }
            found.pop();
        }
    }
    false
}

pub fn turned(value: f32) -> After {
    After {
        exact: Some(value.to_bits().to_string()),
        bounds: None,
    }
}

pub fn constant(value: f64) -> After {
    After {
        exact: None,
        bounds: Some(vec![(value, value); 128]),
    }
}

impl Model {
    pub fn of(rig: &Rig, room: [usize; 2]) -> Self {
        let own = [Part::Name, Part::Tempo, Part::Loop];
        let own = own.into_iter().chain((0..2).map(Part::Value));
        let lines = (0..2).flat_map(|scene| (0..2).map(move |knob| Part::Line(scene, knob)));
        let base = own.chain(lines).map(|part| {
            let exact = Some(exact(&rig.project(), part));
            (
                part,
                After {
                    exact,
                    bounds: None,
                },
            )
        });
        Self {
            base: base.collect(),
            steps: Vec::new(),
            undone: Vec::new(),
            passes: Vec::new(),
            gesture: None,
            count: 0,
            clips: [rig.clip(0).id, rig.clip(1).id],
            room,
            armed: rig.now(),
            looked: rig.now(),
            gaps: Vec::new(),
            stalled: 0,
            near: NEAR,
            depth: rig.app.document().session().undo_depth(),
        }
    }

    // ---- どこ

    /// 書いたブロックと次のブロックの、始まり・書き始めた時刻・鳴らすところ。音が途切れても、始まりは、前のブロックの終わり:
    /// 起動の境目も位置の飛びも、途切れる前にある。
    fn blocks(rig: &Rig) -> impl DoubleEndedIterator<Item = (u64, Block)> {
        let blocks: Vec<Block> = rig.log.iter().copied().chain([rig.head()]).collect();
        let ends = blocks.iter().map(|own| own.0 + BLOCK_MS);
        let ends: Vec<u64> = [u64::MAX].into_iter().chain(ends).collect();
        let begun = blocks.into_iter().zip(ends);
        begun
            .map(|(own, ended)| (own.0.min(ended), own))
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// 時刻 `at` に鳴っていたところ。前のブロックが終わって、次をまだ書いていないあいだは、次のブロックの頭。
    fn sounded(rig: &Rig, at: u64) -> Option<Sounded> {
        let (_, (from, own)) = Self::blocks(rig).rfind(|own| own.0 <= at)?;
        let mut own = own?;
        let gone = u32::try_from(at.saturating_sub(from).min(BLOCK_MS)).expect("small");
        own.elapsed += f64::from(gone) * own.pace;
        Some(own)
    }

    fn gap(&self, at: u64) -> Option<(u64, u64)> {
        let mut gaps = self.gaps.iter().copied();
        gaps.find(|(from, to)| *from < at && at < *to)
    }

    /// `from` から `to` までのブロックに、起動の境目か、位置の飛びがあるか。
    fn turns(rig: &Rig, from: u64, to: u64) -> bool {
        let near = |own: &(u64, Block)| {
            own.1 .0 + BLOCK_MS > from.saturating_sub(EDGE) && own.0 <= to + EDGE
        };
        let blocks: Vec<Block> = Self::blocks(rig).filter(near).map(|own| own.1).collect();
        blocks.windows(2).any(|own| match (own[0].1, own[1].1) {
            (None, None) => false,
            (Some(from), Some(to)) => {
                let wanted = from.elapsed + f64::from(10_u8) * from.pace;
                (from.launch, from.clip) != (to.launch, to.clip)
                    || (wanted - to.elapsed).abs() > 1e-3
            }
            _ => true,
        })
    }

    /// 時刻 `at` の動きが、どこのものか、決まりの文からは言えないか。
    pub fn is_unclear(&self, rig: &Rig, at: u64) -> bool {
        let edge = |own: u64| own.abs_diff(at) <= 1;
        let (from, to) = self.gap(at).unwrap_or((at, at));
        self.gaps.iter().any(|gap| edge(gap.0) || edge(gap.1)) || Self::turns(rig, from, to)
    }

    fn scene_of(&self, clip: ClipId) -> usize {
        usize::from(clip == self.clips[1])
    }

    /// `pass` が、時刻 `at` までに進んだ拍。言い切れないときは、その幅。
    fn reached(&self, rig: &Rig, pass: &Pass, at: u64) -> (f64, f64) {
        let of = |at: u64| {
            let blocks = rig.log.iter().copied().chain([rig.head()]);
            let mine = blocks.take_while(|own| own.0 <= at).filter_map(|own| {
                let sounded = own.1?;
                let same =
                    sounded.launch == pass.launch && self.scene_of(sounded.clip) == pass.scene;
                same.then_some((own.0, sounded))
            });
            let Some((from, own)) = mine.last() else {
                return pass.moves[0].1;
            };
            let gone = u32::try_from((at - from).min(BLOCK_MS)).expect("small");
            own.elapsed + f64::from(gone) * own.pace
        };
        let own = match self.gap(at) {
            // 途切れたあいだは、その前の、最後に確かめたところまで。起動が終わったのなら、そこまで鳴ったかもしれない。
            Some((from, _)) => (
                of(from),
                if pass.over.is_some() {
                    of(at)
                } else {
                    of(from)
                },
            ),
            None => (of(at), of(at)),
        };
        let least = pass.moves.last().expect("a move").1 + 1e-6;
        let most = pass.over.unwrap_or(f64::MAX);
        (own.0.min(most).max(least), own.1.min(most).max(least))
    }

    // ---- いつ

    /// 音が `ms` だけ途切れた。
    pub fn stall(&mut self, ms: u64) {
        self.stalled += ms;
        self.near = NEAR_AFTER_STALL;
    }

    /// 途切れた長さが、時計のずれとも、途切れとも言える大きさになるか。
    pub fn may_stall(&self, ms: u64) -> bool {
        let own = self.stalled + ms;
        own <= 4 || own >= 60
    }

    /// いま、報告を読む。終わっていて、もう待たないものを書く。
    pub fn look(&mut self, rig: &Rig) {
        let now = rig.now();
        if self.stalled >= 60 {
            self.gaps.push((self.looked, now));
        }
        self.stalled = 0;
        self.looked = now;
        let sounded = rig.sounded();
        let here = sounded.map(|own| (own.launch, self.scene_of(own.clip)));
        for at in 0..self.passes.len() {
            let pass = &self.passes[at];
            if pass.over.is_none() && here != Some((pass.launch, pass.scene)) {
                let mut mine = rig.log.iter().rev().filter_map(|own| own.1);
                let last = mine
                    .find(|own| (own.launch, self.scene_of(own.clip)) == (pass.launch, pass.scene));
                let last = last.expect("it sounded");
                self.passes[at].over = Some(last.elapsed + 10.0 * last.pace);
                self.passes[at].news = now;
            }
        }
        let going: Vec<Option<usize>> = self
            .passes
            .iter()
            .filter(|own| own.is_going(now))
            .map(|own| own.hand)
            .collect();
        self.write(rig, now, |own| {
            let ended = own.over.is_some() || !own.is_going(now) && !going.contains(&own.hand);
            ended && now >= own.news + LATE
        });
    }

    /// すべてを、いままでで書く。
    pub fn end_all(&mut self, rig: &Rig) {
        self.write(rig, self.looked, |_| true);
    }

    /// `ends` のものを、時刻 `at` に終わったものとして書く。手 1 つのものは、1 段。
    fn write(&mut self, rig: &Rig, at: u64, ends: impl Fn(&Pass) -> bool) {
        let passes = std::mem::take(&mut self.passes);
        let (ended, open): (Vec<Pass>, _) = passes.into_iter().partition(ends);
        self.passes = open;
        // 同じ線は、1 つずつ重ねる。
        let mut groups: Vec<Vec<Pass>> = Vec::new();
        for pass in ended {
            let line = (pass.scene, pass.knob);
            let again = groups
                .iter()
                .flatten()
                .any(|own| (own.scene, own.knob) == line);
            match groups.iter_mut().rfind(|own| own[0].hand == pass.hand) {
                Some(group) if !again => group.push(pass),
                _ => groups.push(vec![pass]),
            }
        }
        for group in groups {
            self.draw(rig, at, &group);
        }
    }

    fn draw(&mut self, rig: &Rig, at: u64, group: &[Pass]) {
        let mut parts: BTreeMap<Part, After> = BTreeMap::new();
        let mut turned: Vec<(usize, u64)> = Vec::new();
        for pass in group {
            let part = Part::Line(pass.scene, pass.knob);
            let lines = (0..2).filter(|knob| {
                let part = Part::Line(pass.scene, *knob);
                parts.contains_key(&part) || self.now(part).bounds.is_some()
            });
            let old = self.now(part).bounds;
            if old.is_none() && lines.count() >= self.room[pass.scene] {
                continue;
            }
            // 動くより前に放したという知らせは、動いてすぐ放したこと。
            let at = at.min(pass.silent_at()).max(pass.last() + 1);
            let end = self.reached(rig, pass, at);
            let bounds = Some(self.over(old, pass, end));
            parts.insert(
                part,
                After {
                    exact: None,
                    bounds,
                },
            );
            turned.push((pass.knob, pass.since));
        }
        if parts.is_empty() {
            return;
        }
        // 触り始めてからの値は、この段のもの。
        for (knob, since) in &turned {
            for step in self.steps.iter_mut().rev() {
                let mut dials = step.parts.keys();
                if step.id <= *since || !dials.all(|own| *own < Part::Name) {
                    break;
                }
                if let Some(own) = step.parts.remove(&Part::Value(*knob)) {
                    parts.entry(Part::Value(*knob)).or_insert(own);
                }
            }
        }
        self.steps.retain(|own| !own.parts.is_empty());
        // 触っていたあいだに動いて、はじめの値に戻ったつまみは、段のものにならない。
        parts.retain(|part, own| own.exact.is_none() || own.exact != self.now(*part).exact);
        self.push(parts);
        for pass in &mut self.passes {
            if turned.iter().any(|own| own.0 == pass.knob) {
                pass.since = self.count;
            }
        }
    }

    /// 線 `old` に、`pass` を重ねたもの。
    fn over(&self, old: Bounds, pass: &Pass, end: (f64, f64)) -> Vec<(f64, f64)> {
        let mut line = old.unwrap_or_else(|| vec![(pass.before, pass.before); 128]);
        let near = f64::from(u32::try_from(self.near).expect("small")) * FASTEST;
        let slack = KNOBS[pass.knob].3 + 1e-3;
        let start = pass.moves[0].1;
        let cells = |beat: f64| beat * 64.0;
        #[expect(clippy::cast_possible_truncation, reason = "数百まで")]
        let (low, high) = (
            cells(start - near).ceil() as i64,
            cells(end.1 + near).floor() as i64,
        );
        for cell in low..=high {
            let elapsed = f64::from(i32::try_from(cell).expect("small")) / 64.0;
            // 幅の頭で鳴っていた動きから、終わりまでに鳴った動きまで。
            let first = (elapsed - near).max(start);
            let from = pass.moves.partition_point(|own| own.1 < first).max(1) - 1;
            let last = (elapsed + near).min(end.1);
            let to = pass
                .moves
                .partition_point(|own| own.1 <= last)
                .max(from + 1)
                - 1;
            let near_by = pass.moves[from..=to].iter().map(|own| own.2);
            let (low, high) = near_by.fold((f64::MAX, f64::MIN), |own, value| {
                (own.0.min(value - slack), own.1.max(value + slack))
            });
            let own = &mut line[usize::try_from(cell.rem_euclid(GRID)).expect("small")];
            let inside = start + near <= elapsed && elapsed + near < end.0;
            *own = if inside {
                (low, high)
            } else {
                (own.0.min(low), own.1.max(high))
            };
        }
        line
    }

    // ---- 履歴

    fn push(&mut self, parts: BTreeMap<Part, After>) {
        self.count += 1;
        self.steps.push(Step {
            id: self.count,
            parts,
            replaced: Some(std::mem::take(&mut self.undone)),
        });
        self.gesture = None;
    }

    /// `part` の、いまのもの。
    fn now(&self, part: Part) -> After {
        let mut steps = self.steps.iter().rev();
        let own = steps.find_map(|own| own.parts.get(&part));
        own.unwrap_or(&self.base[&part]).clone()
    }

    /// 編集 1 つ。同じ手が続けて同じつまみを動かしたなら、前の段にまとまる。
    pub fn edit(&mut self, parts: impl IntoIterator<Item = (Part, After)>, hand: Option<usize>) {
        let mut parts: BTreeMap<Part, After> = parts.into_iter().collect();
        let same =
            |own: &(&Part, &After)| own.1.exact.is_some() && own.1.exact == self.now(*own.0).exact;
        if parts.iter().all(|own| same(&own)) {
            self.gesture = self.gesture.filter(|own| Some(*own) == hand);
            return;
        }
        let mut merged = false;
        if hand.is_some() && hand == self.gesture {
            let mut last = self
                .steps
                .last()
                .into_iter()
                .flat_map(|own| own.parts.keys());
            if last.all(|own| parts.contains_key(own)) {
                let last = self.steps.pop().expect("the gesture has a step");
                // 前の段になくて、動かなかったつまみは、足さない。
                parts.retain(|part, own| {
                    last.parts.contains_key(part)
                        || own.exact.is_none()
                        || own.exact != self.now(*part).exact
                });
                for (part, own) in last.parts {
                    parts.entry(part).or_insert(own);
                }
                merged = true;
            }
        }
        self.push(parts);
        // はじめの値に戻っても、まとまった段は残る。
        if let Some(last) = self.steps.last_mut().filter(|_| merged) {
            last.replaced = None;
        }
        self.gesture = hand;
    }

    /// 書き始めた保存。触っているものを書いて、線がなくても、続いているジェスチャーを終わらせる。
    pub fn begin_save(&mut self, rig: &Rig) {
        self.end_all(rig);
        self.gesture = None;
    }

    /// Undo が通るはずか。
    pub fn undo(&mut self) -> bool {
        self.gesture = None;
        let last = self.steps.pop();
        let any = last.is_some();
        self.undone.extend(last);
        any
    }

    pub fn redo(&mut self) -> bool {
        self.gesture = None;
        let last = self.undone.pop();
        let any = last.is_some();
        self.steps.extend(last);
        any
    }

    pub fn can_undo(&self) -> bool {
        !self.steps.is_empty()
    }

    /// シーン `scene` のクリップに、つまみ `knob` の線を書けるか。
    pub fn has_room(&self, scene: usize, knob: usize) -> bool {
        let has = |knob| self.now(Part::Line(scene, knob)).bounds.is_some();
        has(knob) || (0..2).filter(|knob| has(*knob)).count() < self.room[scene]
    }

    // ---- 手

    /// 手 `hand` の依頼の前: 起動の終わったものから離れて動いたなら、それを書く。ほかの手が同じつまみを触っていたら、そこまで。
    pub fn before_touch(&mut self, rig: &Rig, hand: Option<usize>, knobs: &[usize], times: &[u64]) {
        let armed = self.armed;
        let place = |own: &Pass| {
            times
                .iter()
                .filter(|at| **at >= armed && self.gap(**at).is_none())
                .any(|at| {
                    let sounded = Self::sounded(rig, *at);
                    sounded.is_some_and(|there| {
                        (there.launch, self.clips[own.scene]) == (own.launch, there.clip)
                    })
                })
        };
        let left: Vec<(usize, u64)> = self
            .passes
            .iter()
            .filter(|own| own.over.is_some() && own.hand == hand && knobs.contains(&own.knob))
            .filter(|own| !place(own))
            .map(|own| (own.knob, own.launch))
            .collect();
        let now = self.looked;
        self.write(rig, now, |own| {
            own.hand == hand && own.over.is_some() && left.contains(&(own.knob, own.launch))
        });
        self.write(rig, now, |own| {
            own.hand != hand && knobs.contains(&own.knob)
        });
    }

    /// 手 `hand` が、つまみ `knob` を動かした。`since` は、依頼の前の段。返すのは、書かない動きがあったか。
    pub fn touch(
        &mut self,
        rig: &Rig,
        (hand, knob): (Option<usize>, usize),
        held: bool,
        (before, since): (f64, u64),
        moves: &[(u64, f64)],
    ) -> bool {
        let mut dropped = false;
        let mut value = before;
        for (at, next) in moves {
            let before = std::mem::replace(&mut value, *next);
            let own = Self::sounded(rig, *at).filter(|_| *at >= self.armed);
            let lost = self.gap(*at).is_some() || rig.sounded().is_none() && !Self::rolls(rig);
            let Some(own) = own.filter(|_| !lost) else {
                dropped = true;
                continue;
            };
            let scene = self.scene_of(own.clip);
            let mine = |pass: &Pass| !pass.done && (pass.hand, pass.knob) == (hand, knob);
            let known = self.passes.iter_mut().find(|pass| {
                mine(pass)
                    && (pass.launch, pass.scene) == (own.launch, scene)
                    && *at < pass.silent_at()
            });
            if let Some(pass) = known {
                // 動きは分からなくても、掴んでいるかは分かる。
                pass.held = held;
                pass.news = self.looked;
                if *at < pass.last() {
                    dropped = true;
                } else {
                    pass.moves.push((*at, own.elapsed, *next));
                }
                continue;
            }
            let now = rig.sounded();
            if now.map(|own| (own.launch, own.clip)) != Some((own.launch, own.clip)) {
                dropped = true;
                continue;
            }
            // 前に触っていたものには、もう何も届かない。
            for pass in &mut self.passes {
                pass.done |= mine(pass);
            }
            let lines = (0..2).filter(|other| {
                let mut open = self.passes.iter().filter(|own| own.scene == scene);
                self.now(Part::Line(scene, *other)).bounds.is_some()
                    || open.any(|own| own.knob == *other)
            });
            let lines: Vec<usize> = lines.collect();
            if !lines.contains(&knob) && lines.len() >= self.room[scene] {
                dropped = true;
                continue;
            }
            self.passes.push(Pass {
                hand,
                knob,
                scene,
                launch: own.launch,
                held,
                before,
                since,
                moves: vec![(*at, own.elapsed, *next)],
                news: self.looked,
                over: None,
                done: false,
            });
        }
        dropped
    }

    fn rolls(rig: &Rig) -> bool {
        let heard = rig.deck.playhead(rig.app.document());
        heard.is_some_and(|own| own.rolling)
    }

    /// 依頼のあと: もう何も届かないものを書く。
    pub fn after_touch(&mut self, rig: &Rig) {
        self.write(rig, self.looked, |own| own.done);
    }

    /// 手 `hand` が、時刻 `at` に放した。
    pub fn release(&mut self, rig: &Rig, hand: usize, at: u64) {
        self.write(rig, at, |own| own.hand == Some(hand));
    }

    pub fn latest(&self) -> u64 {
        self.count
    }

    /// 再生位置が動いたか、書くことにした。
    pub fn begin(&mut self, rig: &Rig, forget: bool) {
        self.armed = rig.now();
        if forget {
            self.gaps.clear();
            self.looked = rig.now();
            self.stalled = 0;
        }
    }

    // ---- 比べる

    /// いまの状態が、段を重ねたものと同じか。まだ見ていなかったものは、幅に入ることを確かめて、覚える。
    pub fn check(&mut self, rig: &Rig) -> Result<(), TestCaseError> {
        let project = rig.project();
        let parts: Vec<Part> = self.base.keys().copied().collect();
        for part in parts {
            let found = exact(&project, part);
            let own = self.now(part);
            if let Some(wanted) = &own.exact {
                prop_assert_eq!(&found, wanted, "{:?}\n{:#?}", part, self.passes);
                continue;
            }
            if let Part::Line(scene, knob) = part {
                self.check_line(rig, (scene, knob), &own.bounds)?;
            }
            let steps = self.steps.iter_mut().rev();
            let mut own = steps.filter_map(|own| own.parts.get_mut(&part));
            own.next().expect("a step changed it").exact = Some(found);
        }
        self.see_between(rig)?;
        self.settle();
        let session = rig.app.document().session();
        prop_assert_eq!(self.steps.len(), session.undo_depth() - self.depth);
        let writing = rig.app.playhead().playhead.writing;
        let hands = writing.map_or_default(|own| own.hands);
        let going = self.passes.iter().filter(|own| own.is_going(self.looked));
        prop_assert_eq!(hands.len(), going.count(), "{:?} {:?}", hands, self.passes);
        Ok(())
    }

    /// できたばかりの段の、あいだの状態も見る。1 つの依頼が、線を書いてから、ほかのこともすると、あいだの線は、あとからは見えない。それが
    /// 前や次の線と同じなら、アプリは段を作らないので、見ないと、段の数が分からない (#466、#499)。履歴の写しを 1 段ずつ戻して見る。
    fn see_between(&mut self, rig: &Rig) -> Result<(), TestCaseError> {
        let fresh = self.steps.iter().rposition(|own| own.replaced.is_none());
        let fresh = fresh.map_or(0, |last| last + 1);
        let mut session = rig.app.document().session().clone();
        let made = (session.undo_depth() - self.depth).checked_sub(fresh);
        let mut states = vec![session.project().clone()];
        for _ in 0..made.unwrap_or(0) {
            session.dispatch(&Command::Undo).expect("undo");
            states.push(session.project().clone());
        }
        states.reverse();
        let all: Vec<Part> = self.base.keys().copied().collect();
        let mut found = Vec::new();
        let fits = made.is_some() && fits(&self.steps[fresh..], &states, &all, &mut found);
        prop_assert!(fits, "段の数か中身が違う: {:#?}", &self.steps[fresh..]);
        for (step, at) in self.steps[fresh..].iter_mut().zip(found) {
            for (part, own) in &mut step.parts {
                own.exact = Some(exact(&states[at], *part));
            }
        }
        Ok(())
    }

    /// できたばかりの段から、変わらなかったものを外す。何も残らなければ、段はできていない。
    fn settle(&mut self) {
        let fresh = self.steps.iter().rposition(|own| own.replaced.is_none());
        let mut fresh = self.steps.split_off(fresh.map_or(0, |last| last + 1));
        let mut replaced = None;
        let mut made = Vec::new();
        for mut step in fresh.drain(..) {
            let was = step.replaced.take();
            step.parts
                .retain(|part, own| own.exact.is_none() || own.exact != self.now(*part).exact);
            if step.parts.is_empty() && made.is_empty() {
                replaced = replaced.or(was);
            }
            if !step.parts.is_empty() {
                made.push(step.id);
                self.steps.push(step);
            }
        }
        // 何もできていなければ、やり直せる段も、捨てていない。
        if let Some(replaced) = replaced.filter(|_| made.is_empty()) {
            self.undone = replaced;
        }
    }

    fn check_line(
        &self,
        rig: &Rig,
        (scene, knob): (usize, usize),
        wanted: &Bounds,
    ) -> Result<(), TestCaseError> {
        let found = sampled(&rig.project(), scene, knob);
        prop_assert_eq!(
            found.is_some(),
            wanted.is_some(),
            "シーン {} つまみ {}: {:?}",
            scene,
            knob,
            self.passes
        );
        let both = found.into_iter().flatten().zip(wanted.iter().flatten());
        for (at, (value, (low, high))) in both.enumerate() {
            prop_assert!(
                low - 1e-6 <= value && value <= high + 1e-6,
                "シーン {scene} つまみ {knob} の {} 拍: {value} は {low} から {high} のはず",
                place(at)
            );
        }
        Ok(())
    }

    /// 履歴を、端から端まで 1 段ずつ戻って、1 段ずつやり直す。どの段でも、そのときの状態。
    pub fn check_history(&mut self, rig: &mut Rig) -> Result<(), TestCaseError> {
        let count = self.steps.len();
        for turn in 0..count * 2 {
            let (command, moved) = if turn < count {
                (Command::Undo, self.undo())
            } else {
                (Command::Redo, self.redo())
            };
            prop_assert!(moved);
            rig.run(command);
            self.check(rig)?;
        }
        Ok(())
    }
}
