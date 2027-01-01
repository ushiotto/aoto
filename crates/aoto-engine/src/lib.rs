//! 音声エンジン。[`Engine::render`] は音声スレッドから呼ばれるので、
//! メモリの確保と解放・ロック・I/O をしてはいけない (tests/realtime.rs が検査する)。
//!
//! 鳴らすものは、制御側が前もって作った計画 ([`plan::RenderPlan`]) で受け取る。
//! 計画を音声スレッドに渡し、古いものを制御側に返す口は [`exchange`]。
//!
//! 音を作るのは、トラックごとの発音プール ([`voices`])。計画の索引から、ブロックの中の発音と消音を
//! 起きるフレームの順に取り出し ([`scheduler`])、そのフレームちょうどで発音に当てる。
//! 1 ブロックの仕事は、鳴っている発音の数と、そのブロックのイベントの数で決まる ([`Engine::work`])。
//!
//! 内部は 64-bit float、出力は 32-bit float で、0 dBFS を超えても止めない。リミッターは入れていない。
//!
//! 時計は整数のフレーム。ノートの発音と消音のフレームは [`timeline`] が決める。

// 外から届かないものを `pub` にしない: `pub(crate)` なら、使われなくなったときに、コンパイラが言う。
#![deny(unreachable_pub)]

mod broken;
pub mod chain;
mod course;
mod envelope;
pub mod exchange;
mod export;
mod inlet;
pub mod jot;
pub mod larder;
pub mod launch;
mod lfo;
pub mod live;
pub mod loudness;
pub mod marks;
pub mod meters;
mod metronome;
pub mod monitor;
mod names;
// 見張り役は、デバッグの検査つきのビルドにしかない。
#[cfg(all(test, debug_assertions))]
mod no_alloc;
mod notes;
pub mod plan;
pub mod preview;
#[cfg(test)]
mod racks_tests;
pub mod record;
pub mod route;
pub mod row;
pub mod scheduler;
mod slots;
mod song;
mod span;
mod stems;
mod stream;
pub mod strip;
pub mod synth;
#[cfg(test)]
mod tests;
pub mod timeline;
pub mod transport;
pub mod voices;

use aoto_core::{
    BeatPosition, BeatRange, Beats, ClipId, DeviceId, Generation, Host, NoteId, PadId, Project,
    RecordEdge, Runtime, SampleFrame, SampleRate, TakeEnd, TrackId, MAX_TRACKS,
};
use broken::Broken;
use chain::{Chain, Frame, Resident, Sides, Tables, TailBound};
use course::Course;
use envelope::Score;
pub use export::{
    render_blocks, render_extent, render_offline, Export, Extent, Offline, Piece, Tail,
};
use inlet::Inlet;
use jot::{Down, Jotter};
use larder::Larder;
use launch::{Hearing, Lane, Launches, Now, Passage, Past, TrackLane};
pub use lfo::swung;
use lfo::SongClock;
use live::{Group, Keys, LiveDeed, LiveEvent, Player, Presses, Strike, Tap};
use loudness::heard::{Hop, Tally};
use marks::{Marker, PlayedMark};
use meters::{Board, Window};
use metronome::Metronome;
use plan::{RenderPlan, Stamp};
use record::{AskedAt, At, RecordOrder, Recorder};
use route::Cue;
use row::RowClock;
use serde::Serialize;
use slots::{Clock, Slots, Whose};
pub use song::{frame_in, frame_of, frames_to, song_end, song_frames, Play};
use stems::Taps;
use stream::{signed, Flow};
use strip::{Master, Paces, Quiet};
use timeline::Timeline;
use transport::{Applied, Jump, Lead, Resume, Transport, Turn};
use voices::{Census, Onset, Pool, Trails, Tuning};

/// 1 度に処理するフレーム数の上限。これより長いブロックは、この長さに切って処理する
/// (どこで切っても出力は同じ)。
const CHUNK_FRAMES: usize = timeline::TABLE_FRAMES;

/// フィルターの積分器は、これより小さくなったら 0 にする (-1200 dB)。入力が止まったあとの余韻が、
/// 非正規化数 (denormal) のまま残り続けないようにする。出力は、その前に 0 になっている ([`to_sample`])。
pub(crate) const QUIET: f64 = 1e-60;

/// トラックとマスターの出力の、大きさの上限 (約 +720 dB)。上限の数のトラックを足しても、32-bit float に入る。
const LOUDEST: f64 = 1e36;

/// [`Engine::render`] 1 回の仕事を数えたもの。鳴っている発音の数と、ブロックの中のイベントの数で決まり、
/// プロジェクトのノートの数には比例しない (`tests/voices.rs` が上限をかけている)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    /// 索引から読んだノートの数 (上限は [`scheduler`] の「仕事の量」)。
    pub index_reads: u64,
    /// 発音に当てた、発音と消音の数。
    pub events: u64,
    /// 発音を見た回数: イベントで区切った区間ごとに、鳴っている発音と、横取りされて消えていく発音 1 つにつき 1 回。
    /// 計画が替わったブロックでは、押さえている発音 1 つにつき、もう 1 回。
    pub voice_visits: u64,
    /// ブロックの途中で起きた、トランスポートの切り替わり (ループの折り返し、カウントインの終わり) の数。
    /// 1 つにつき、置き場を計画に合わせ直す (トラックの数と、途中から鳴らす発音の数の仕事)。
    pub jumps: u64,
    /// 起きたフォローアクションの数 (何もしなかったものも数える)。1 つのフレームに、トラックごとに 1 つまで。
    pub follows: u64,
    /// 越えた、曲の配置の境の数 ([`song`])。1 つにつき、二分探索 1 回。1 つのフレームに、トラックごとに 1 つまで。
    pub placements: u64,
    /// チェーンとストリップを通し、測って、足したフレームの数 (トラックごとに数える)。無音と決まっている区間は通さない。
    pub mixed_frames: u64,
    /// センドと、つなぎ替えている途中の出力に、流したフレームの数 (道ごとに数える)。
    pub sent_frames: u64,
}

/// 発音の、もとの入力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Input {
    /// クリップのノート。
    Note(NoteId),
    /// 弾いた鍵。何番めに弾いたものか (1 始まり)。
    Key(u64),
}

pub struct Engine {
    /// 再生を始めてからの位置 (フレーム)。拍は `timeline` がここから求める。
    frame: SampleFrame,
    rate: SampleRate,
    /// 曲の上の位置 (動いていれば時計、止まっていれば拍) と、最後に当てた計画の世代 ([`transport`])。
    transport: Transport,
    /// メトロノームの、鳴っている音。
    metronome: Metronome,
    /// `slots` と `transport` が、どの文書の状態か。まだ計画を 1 つも当てていなければ `None`。
    generation: Option<Generation>,
    /// 当てた起動の依頼の世代の、いちばん大きいもの ([`launch`])。
    launched: u64,
    /// 曲が、途切れずに進み始めたところ。
    passage: Passage,
    /// 前のテンポの時計。
    past: Past,
    /// 頼まれた録音の、境 ([`record`])。
    recorder: Recorder,
    /// 頼まれているあいだの、演奏の印 ([`marks`])。
    marker: Marker,
    /// 頼まれているあいだの、弾いた鍵の印 ([`jot`])。
    jotter: Box<Jotter>,
    /// 次に書くフレームがスピーカーから出る時刻 ([`Engine::hear_at`])。
    output: Option<u64>,
    /// `slots` を最後に合わせた計画の印。同じ印の計画が続くあいだ、合わせ直さない。
    adopted: Option<Stamp>,
    /// トラックごとの状態。並び順ではなくトラックの ID に結びつくので、トラックを消したり並べ替えたりしても、
    /// 残ったトラックは自分の状態を使い続ける。
    /// render 中に確保しないよう、上限ぶん (トラックの数 × 発音の数) を最初に用意する。
    /// 上限を超えたトラック (コマンドでは作れない) は鳴らさない。
    slots: Slots,
    /// 最後に受け取った計画の、トラックごとのエフェクトの状態 (計画の並び順。最後に、マスターのものが 1 つ)。その中のデバイスの状態は、デバイスの ID に
    /// 結びつく。置き場は計画が持ってくる: render 中に確保も解放もしない ([`chain`])。
    chains: Vec<Chain>,
    /// 同じ計画が持ってきた、コンプレッサーの鍵の置き場 ([`route`])。ブロックをまたいで持ち越すものは入らない。
    cues: Vec<Cue>,
    /// 同じ計画が持ってきた、トラックごとのノートのデバイスの状態 (計画の並び順。[`stream`])。`chains` と同じに受け渡す。
    flows: Vec<Flow>,
    /// 同じ計画が持ってきた、トラックごとの、エンベロープの時計 (計画の並び順。[`envelope`])。`chains` と同じに受け渡す。
    scores: Vec<Score>,
    /// 同じ計画が持ってきた、曲の時計の履歴。LFO が読む ([`lfo`])。
    clock: SongClock,
    /// `chains` がどの計画のものか。
    housed: Option<Stamp>,
    /// サチュレーターのフィルターのタップ。
    tables: Tables,
    /// ストリップとセンドの、エンベロープの値を追う速さ。
    paces: Paces,
    /// 止めたトラックの余韻を、どこまで待つか。
    tail: TailBound,
    /// 発音を作るのに使う、サンプルレートとテンポで決まる値。
    tuning: Tuning,
    /// 前に合わせた計画の、テンポの並びの印。
    tempo_mark: Option<u64>,
    /// 弾いて、押さえている鍵。
    keys: Keys,
    /// 聞くために鳴らして、離すのを待っているパッド。
    presses: Presses,
    /// 曲が止まっているあいだの、弾いた音の時計 ([`Self::clock_in`])。曲が動いていれば `None`。
    free: Option<Timeline>,
    /// 弾いた音の時計が、次に書くフレームの頭で指すはずの時刻。違うところを指していたら、時計が跳んだ。
    beat: i64,
    /// マスターの音量。
    master: Master,
    /// 計画のトラック (並び順) ごとの、ほかのトラックから入ってくる音 ([`route`])。
    inlets: Vec<Inlet>,
    /// 道 1 本ぶんの音を作るところ (`CHUNK_FRAMES` ぶん)。
    branch: Vec<Frame>,
    /// 書き出すステムの取り出し口 ([`stems`])。ふだんは空。
    taps: Taps,
    /// 処理中のトラックの、音源の音 (モノラル。`CHUNK_FRAMES` ぶん)。
    dry: Vec<f64>,
    /// 処理中のトラックの、ステレオの音源 (サンプラー) の音 (`CHUNK_FRAMES` ぶん)。
    broad: Vec<Frame>,
    /// 処理中のトラックの、音源の動いている値 (`CHUNK_FRAMES` ぶん)。
    trails: Trails,
    /// 名指ししたチェーンに向かう、パッドの音。
    sides: Sides,
    /// 処理中のトラックの、チェーンとストリップを通る音 (ステレオ。`CHUNK_FRAMES` ぶん)。
    wet: Vec<Frame>,
    /// マスターのメーター。
    window: Window,
    /// メーターの時計。再生位置と違って、戻らない。
    meter_clock: meters::Clock,
    /// 鳴らしながら測るマスターの大きさ。頼まれていなければ `None` (書き出しは、出来たファイルの音を測る)。
    tally: Option<Box<Tally>>,
    /// 同じフレームのイベントを、いくつからまとめて受け取るか ([`scheduler`] の「まとまり」)。
    /// いつも [`voices::VOICES_PER_TRACK`]。テストだけが、まとめない経路 (`usize::MAX`) と比べるために変える。
    burst: usize,
    /// 無音と決まっている区間の、加工と計測と足し算を省くか。いつも真。テストだけが、省かない経路と比べるために変える。
    rests: bool,
    work: Work,
    broken: Broken,
    resident: Resident,
    /// 少しずつ読む音の、借りている塊 ([`Engine::stock`])。
    larder: Option<Larder>,
}

impl Engine {
    /// `sample_rate` が対応する範囲 (`aoto_core::MIN_SAMPLE_RATE_HZ` 以上 `MAX_SAMPLE_RATE_HZ` 以下) の外なら、
    /// 近いほうの端として扱う。
    #[must_use]
    pub fn new(sample_rate: u32) -> Self {
        Self::playing(sample_rate, Play::Launched)
    }

    /// [`new`](Self::new) と同じだが、まだ何も頼まれていないトラックが何を鳴らすかを選べる。
    #[must_use]
    pub fn playing(sample_rate: u32, play: Play) -> Self {
        let rate = SampleRate::clamped(sample_rate);
        let home = match play {
            Play::Launched => launch::Source::Stopped,
            Play::Song => launch::Source::SONG,
        };
        Self {
            frame: SampleFrame::ZERO,
            rate,
            transport: Transport::new(),
            metronome: Metronome::new(rate),
            generation: None,
            launched: 0,
            passage: Passage::START,
            past: Past::new(),
            recorder: Recorder::new(),
            marker: Marker::new(rate),
            jotter: Box::new(Jotter::new(rate)),
            output: None,
            adopted: None,
            slots: Slots::new(home),
            chains: Vec::new(),
            cues: Vec::new(),
            flows: Vec::new(),
            scores: Vec::new(),
            clock: SongClock::none(),
            housed: None,
            tables: Tables::new(),
            paces: Paces::new(rate),
            tail: TailBound::at(rate),
            tuning: Tuning::new(rate),
            tempo_mark: None,
            keys: Keys::NEW,
            presses: Presses::NEW,
            free: None,
            beat: 0,
            master: Master::FREE,
            inlets: (0..MAX_TRACKS).map(|_| Inlet::new()).collect(),
            branch: vec![[0.0; 2]; CHUNK_FRAMES],
            taps: Taps::default(),
            dry: vec![0.0; CHUNK_FRAMES],
            broad: vec![[0.0; 2]; CHUNK_FRAMES],
            trails: Trails::new(CHUNK_FRAMES),
            sides: Sides::new(CHUNK_FRAMES),
            wet: vec![[0.0; 2]; CHUNK_FRAMES],
            window: Window::CLEAR,
            meter_clock: meters::Clock::new(rate.hz()),
            tally: None,
            burst: voices::VOICES_PER_TRACK,
            rests: true,
            work: Work::default(),
            broken: Broken::default(),
            resident: Resident::next(),
            larder: None,
        }
    }

    /// 少しずつ読む音を鳴らせるように、塊を借りる口を持たせる。なければ、そういう音は無音。鳴らし始める前に呼ぶ: 前の口があれば、
    /// ここで捨てる。
    pub fn stock(&mut self, larder: Larder) {
        self.larder = Some(larder);
    }

    /// 余韻を待つ長さを `tail` にしたエンジン。長さを変えても同じ決まりが成り立つことを、短い時間で確かめるためのもの:
    /// アプリも書き出しも [`Engine::new`] を使う。
    #[must_use]
    pub fn with_tail(mut self, tail: TailBound) -> Self {
        self.tail = tail;
        self
    }

    /// 再生を頭に戻し、トラックごとの状態を捨てる (鳴っている発音も、余韻も)。
    pub fn reset(&mut self) {
        self.frame = SampleFrame::ZERO;
        self.transport = Transport::new();
        self.generation = None;
        self.launched = 0;
        self.metronome.cut();
        self.clear_tracks();
        self.clock.forget();
        self.keys = Keys::NEW;
        self.presses = Presses::NEW;
        self.master.clear();
        self.adopted = None;
        (self.free, self.beat) = (None, 0);
    }

    /// すべてのトラックの音を、その場で捨てる (発音も、エフェクトの余韻も)。何が起動していて、何を待っているかは残す。
    fn silence(&mut self) {
        self.slots.silence(|_| true);
        self.chains.iter_mut().for_each(Chain::clear);
        self.flows.iter_mut().for_each(Flow::clear);
        self.scores.iter_mut().for_each(Score::clear);
    }

    /// トラックごとの状態をすべて捨てる (何が起動しているかも)。
    fn clear_tracks(&mut self) {
        self.slots.free(|_| true);
        self.slots.row = RowClock::default();
        self.chains.iter_mut().for_each(Chain::clear);
        self.flows.iter_mut().for_each(Flow::clear);
        self.scores.iter_mut().for_each(Score::clear);
    }

    /// 鳴っているものがないか (発音も、消えていく発音も、エフェクトの余韻も)。フレームごとの状態だけで決まり、
    /// ブロックの切り方によらない。
    fn is_silent(&self) -> bool {
        self.slots.is_idle() && {
            let resting = |chain: &Chain| chain.is_at_rest() && chain.route.is_quiet();
            self.chains.iter().all(resting)
        }
    }

    /// 鳴っているものがなければ `why`。
    fn quiet(&self, why: Quiet) -> Quiet {
        if self.is_silent() {
            why
        } else {
            Quiet::Sounding
        }
    }

    /// [`is_silent`](Self::is_silent) で、メトロノームも鳴り終わっているか。止めたあとなら、この先はちょうど 0 しか出ない。
    fn is_finished(&self) -> bool {
        self.is_silent() && !self.metronome.is_sounding()
    }

    /// `plan` が持ってきたエフェクトの置き場を、自分のものにする。続けて鳴るデバイスの状態は引き継ぎ、それまでの置き場は
    /// 計画に預ける (制御側が、計画と一緒に解放する)。確保も解放もしない。
    ///
    /// 置き場は 1 度しか受け取れない。ほかのエンジンが受け取ったあとの計画なら偽 ([`RenderPlan`] の写しを渡す)。
    fn house(&mut self, plan: &RenderPlan) -> bool {
        if self.housed == Some(plan.stamp()) {
            return true;
        }
        let Some((mut chains, cues, mut flows, mut scores, mut clock)) =
            plan.racks().take(self.resident)
        else {
            return false;
        };
        let index = plan.index();
        for (own, chain) in chains.iter_mut().enumerate() {
            let mut old = self.chains.iter_mut().enumerate();
            let Some((before, old)) = old.find(|(_, old)| old.host() == chain.host()) else {
                continue;
            };
            // ノートの流れがあるのは、トラックだけ (マスターのチェーンにはない)。
            if let (Some(flow), Some(before)) = (flows.get_mut(own), self.flows.get_mut(before)) {
                flow.follow(before);
            }
            if let (Some(score), Some(before)) = (scores.get_mut(own), self.scores.get_mut(before))
            {
                // 鳴っていないトラックの履歴は、もう捨ててある。マスターの時計は、鳴っていなくても進んでいて、このあと着く音の拍を
                // 遅れのぶん前で読むので、いつも引き継ぐ。
                if old.is_active() || chain.host() == Host::Master {
                    score.follow(before);
                }
            }
            let place = |id: TrackId| index.place(id).filter(|place| *place > own);
            chain.follow(old, place, |id: DeviceId| index.cue(id));
        }
        clock.follow(&mut self.clock);
        self.metronome.aim(plan.latency_frames());
        plan.racks().give_back((
            std::mem::replace(&mut self.chains, chains),
            std::mem::replace(&mut self.cues, cues),
            std::mem::replace(&mut self.flows, flows),
            std::mem::replace(&mut self.scores, scores),
            std::mem::replace(&mut self.clock, clock),
        ));
        self.housed = Some(plan.stamp());
        true
    }

    /// 次の `render` が書くブロックの先頭の位置 (再生を始めてからのフレーム数)。
    #[must_use]
    pub const fn position(&self) -> SampleFrame {
        self.frame
    }

    /// 次の `render` が書くブロックの先頭の位置 (拍。tick に満たない端数まで)。これより前の拍のイベントは、もう起きている。
    ///
    /// 時計がまだないとき (1 度も鳴らしていない、[`locate`](Self::locate) の直後) は `None`: 拍は、次の `render` の
    /// テンポで、頭から [`position`](Self::position) まで数えた位置になる。[`resume`](Self::resume) の
    /// あとなら、1 度も鳴らしていなくても、そこで決めた位置。確保しない。
    #[must_use]
    pub fn beat_position(&self) -> Option<BeatPosition> {
        self.transport.position_at(self.frame)
    }

    /// 曲が動いているか (止まっているあいだと、カウントインを数えているあいだは、動いていない)。
    #[must_use]
    pub const fn is_rolling(&self) -> bool {
        self.transport.is_rolling()
    }

    /// カウントインを数えているか。
    #[must_use]
    pub const fn is_counting_in(&self) -> bool {
        self.transport.is_counting_in()
    }

    /// 数えているカウントインが、次に書くフレームまでに数えた拍。数えていなければ `None`。
    #[must_use]
    pub fn counted(&self) -> Option<Beats> {
        self.transport
            .counted_at(self.frame)
            .map(BeatPosition::beats)
    }

    /// 数えているカウントインの、次に書くフレームからの残り。数えていなければ `None`。
    #[must_use]
    pub fn count_in_left(&self, plan: &RenderPlan) -> Option<Beats> {
        let counted = self.counted()?;
        let (transport, meter) = (plan.transport(), plan.time().meter());
        let whole = self.transport.count_in_beats(transport, meter, self.frame);
        Some(whole.checked_sub(counted).unwrap_or(Beats::ZERO))
    }

    /// 別のエンジンが、次のブロックから続けるのに要るもの ([`resume`](Self::resume) に渡す)。計画をまだ 1 つも当てて
    /// いなければ `None`: 続けるものがないので、新しいエンジンが、計画をはじめから当てる。確保しない。
    #[must_use]
    pub fn resume_point(&self) -> Option<Resume> {
        Some(Resume {
            frame: self.frame,
            position: self.beat_position()?,
            counted: self.transport.counted_at(self.frame),
            document: self.generation?,
            applied: self.transport.applied(),
            launches: self.launches(),
        })
    }

    /// 起動の依頼をどこまで当てて、いま何が鳴り、何を待っているか。確保しない。
    #[must_use]
    pub fn launches(&self) -> Launches {
        let mut launches = Launches {
            applied: self.launched,
            row: self.slots.row,
            ..Launches::default()
        };
        let seated = self.slots.owners.iter().zip(&self.slots.lanes);
        for (place, (owner, lane)) in launches.lanes.iter_mut().zip(seated) {
            *place = owner
                .filter(|_| lane.source != self.slots.home || lane.queued.is_some())
                .map(|track| TrackLane {
                    track,
                    // 次のフォローアクションと、曲のどこにいるかは、計画と位置から決め直せる。
                    lane: Lane {
                        next: None,
                        song: song::Spot::NOWHERE,
                        since: Beats::ZERO,
                        asked: false,
                        ..*lane
                    },
                });
        }
        launches
    }

    /// 最後に合わせた計画の印。まだ 1 つも合わせていなければ `None`。
    #[must_use]
    pub const fn adopted(&self) -> Option<Stamp> {
        self.adopted
    }

    /// 再生を始めてから鳴らした秒 (次に書くフレームで)。秒の速さの LFO は、これで回る。頭出しでも折り返しでも続き、始めるたびに 0 から。
    /// 止まっているあいだは、止めたところのまま。
    #[must_use]
    pub fn played_seconds(&self) -> f64 {
        self.clock.played() as f64 / f64::from(self.rate.hz())
    }

    /// 再生位置を `frame` に移す。拍は、次の `render` のテンポで頭から数えた位置になる (テンポを変えた履歴は捨てる)。
    /// 押さえている発音は離す (余韻は鳴る)。移った先で鳴っている途中のノートは、次の `render` の先頭から、途中から鳴る。
    /// トラックごとのエフェクトの状態 (フィルターなど) は捨てない。
    pub fn locate(&mut self, frame: SampleFrame) {
        self.frame = frame;
        self.transport.locate();
        self.adopted = None;
        for pool in &mut self.slots.pools {
            pool.release_all(&self.tuning);
        }
        self.flows.iter_mut().for_each(Flow::renumber);
        // 移った先では、そこから先の最初のフォローアクションから。
        let lanes = self.slots.lanes.iter_mut();
        for active in lanes.filter_map(|lane| lane.source.active_mut()) {
            active.done = Beats::ZERO;
        }
        if let Some(row) = &mut self.slots.row.active {
            row.done = Beats::ZERO;
        }
    }

    /// `resume` のところから続ける: 次の `render` は、書くブロックの先頭を `resume.position` とし、受け取った計画を、
    /// `resume` を作ったエンジンが最後に当てた計画と比べて当てる。だから、そのあいだに通った頭出し・停止・開始も、
    /// 文書が替わったことも、続けて鳴らしていたときと同じに効き、カウントインは残りを数える。
    /// そのあいだにテンポが変わっても、位置は動かない。
    ///
    /// `position` より前の拍のイベントは、もう起きたものとして扱う: 発音し直さない (鳴っている途中のノートは、
    /// 途中から鳴る)。押さえている発音は離す ([`locate`](Self::locate) と同じ)。トラックごとの状態 (フィルターなど) は捨てない。
    pub fn resume(&mut self, resume: &Resume) {
        self.locate(resume.frame);
        self.transport.resume(resume);
        self.generation = Some(resume.document);
        self.launched = resume.launches.applied;
        self.slots.lanes.fill(Lane::at(self.slots.home));
        self.slots.row = resume.launches.row;
        for TrackLane { track, lane } in resume.launches.lanes.iter().flatten() {
            let Some(index) = self.slots.place_of(*track) else {
                continue;
            };
            if let (Some(owner), Some(place)) = (
                self.slots.owners.get_mut(index),
                self.slots.lanes.get_mut(index),
            ) {
                *owner = Some(*track);
                *place = *lane;
            }
        }
    }

    /// 有限でない値を 0 にしたフレームの数 ([`Engine::new`] から)。0 でなければ、aoto の間違い。
    #[must_use]
    pub fn broken(&self) -> u64 {
        self.broken.count()
    }

    /// 発音の出入りを数えたもの (すべてのトラックの合計。[`Engine::new`] から)。
    #[must_use]
    pub fn census(&self) -> Census {
        let pools = self.slots.pools.iter().chain(&self.slots.played);
        let pools = pools.map(Pool::census);
        pools.fold(Census::default(), Census::plus)
    }

    /// いま押さえている発音の、トラック・クリップ・ノート。分けた配置のものは、もとの名前 ([`names`])。
    pub fn held(&self) -> impl Iterator<Item = (TrackId, ClipId, NoteId)> + '_ {
        let pools = self.slots.owners.iter().zip(&self.slots.pools);
        pools.flat_map(|(owner, pool)| {
            let held = owner.map(|track| pool.held().map(move |(clip, note)| (track, clip, note)));
            held.into_iter().flatten()
        })
    }

    /// 押さえている発音の、トラックと高さと強さ (発音した順)。弾いた音も、ノートを加工するデバイスが作った音も入る。
    pub fn sounding(&self) -> impl Iterator<Item = (TrackId, u8, u8)> + '_ {
        self.sounding_from().map(|(own, _)| own)
    }

    /// [`sounding`](Self::sounding) と、それぞれの音のもとの入力。
    pub fn sounding_from(&self) -> impl Iterator<Item = ((TrackId, u8, u8), Input)> + '_ {
        let pools = self.slots.pools.iter().zip(&self.slots.played);
        let tracks = self.slots.owners.iter().zip(pools);
        tracks.flat_map(|(owner, (pool, played))| {
            let clip = pool.sounding().map(|(pitch, velocity, note, _)| {
                (pitch, velocity, Input::Note(note.unwrap_or(NoteId::PLAYED)))
            });
            let keys = played.sounding();
            let keys = keys
                .map(|(pitch, velocity, _, tag)| (pitch, velocity, Input::Key(Group::order(tag))));
            clip.chain(keys)
                .filter_map(|(pitch, velocity, from)| Some((((*owner)?, pitch, velocity), from)))
        })
    }

    /// 弾いて、押さえている鍵の数 (ペダルで伸びているものを含む)。
    #[must_use]
    pub fn keys(&self) -> usize {
        self.keys.count()
    }

    /// 最後の [`render`](Self::render) の仕事。
    #[must_use]
    pub const fn work(&self) -> Work {
        self.work
    }

    /// `out` (ステレオ interleaved) を次のブロックで上書きする。
    /// 同じ入力ならブロックの切り方によらず同じ出力になる。
    ///
    /// 何をどう鳴らすかは `plan` がすべて決める (読むだけ)。確保も解放もしない。
    /// `plan` は、前のブロックと別のものでよい。持ち越す状態 (鳴っている発音、トラックごとのフィルターなど、
    /// 再生位置、時計の起点) はエンジンが持っていて、計画を取り替えても途切れない: 中身が同じ計画に取り替えても、
    /// 出力は 1 ビットも変わらない。
    ///
    /// - 計画が前のブロックと違えば、このブロックの先頭で、鳴っている発音を新しい計画に合わせる ([`voices`])。
    ///   新しい計画のノートは、このブロックの先頭のフレームから効く。
    /// - 世代 ([`RenderPlan::generation`]) が前のブロックと違えば、別のプロジェクトに切り替わったので、
    ///   トラックごとの状態をすべて捨てる (別のプロジェクトの同じ数の `TrackId` は、別のトラック)。再生位置も引き継がない:
    ///   曲の頭で止まっているところから、受け取った計画を当てる。
    /// - テンポが前のブロックと違えば、このブロックの先頭で時計を付け替える (位置は途切れない)。
    /// - 止めたトラックは、発音の余韻のあと、チェーンの余韻が聞こえなくなるまで鳴り ([`chain::INAUDIBLE`]。長くても
    ///   [`chain::TAIL_LIMIT_SECONDS`])、そこでエフェクトの状態を捨てる。そのあとの仕事は 0。
    /// - 計画のサンプルレートがエンジンのものと違えば、このブロックは無音にする (位置は進める)。
    ///   違うレートのために作った係数と索引で鳴らすと、高さも長さも違う音になるため。
    ///   鳴っていた発音とエフェクトの状態と、メトロノームの音は、そこで捨てる (余韻もない)。合う計画に戻ると、そのフレームで鳴っている途中の
    ///   ノートは、途中から鳴る ([`voices`] の「途中から鳴らす」)。
    /// - 計画が持ってきたエフェクトの置き場を、ほかのエンジンが先に受け取っていたら ([`chain`])、このブロックは同じように無音にする。
    ///   1 つの計画を 2 つのエンジンで鳴らすときや、前に鳴らした計画に戻すときは、計画の写し ([`Clone`]) を渡す。
    /// - 1 つの [`Planner`] の計画は、長い履歴を分け合う。はじめに鳴らしたエンジンだけのもので、別のエンジンでは無音になる
    ///   (写しは、履歴も別なので鳴る)。
    ///
    /// 時計は整数のフレームで、ノートの発音と消音は [`timeline`] が決めたフレームちょうどで起きる。
    pub fn render(&mut self, plan: &RenderPlan, out: &mut [f32]) {
        self.render_live(plan, &[], out);
    }

    /// [`render`](Self::render) と同じだが、弾いた音 `events` を、それぞれのフレームちょうどで鳴らす ([`live`])。
    /// `events` は、起きるフレームの順。同じフレームのものは、並びの順に効く。
    /// 鳴らせないブロック (計画のレートが違う) でも、鍵とペダルの状態は進む: 離した鍵が、押さえたままにならない。
    pub fn render_live(&mut self, plan: &RenderPlan, events: &[LiveEvent], out: &mut [f32]) {
        self.render_heard(plan, events, &[], out);
    }

    /// [`render_live`](Self::render_live) と同じだが、入力の音 `heard` ([`monitor::Ear`] が読んだもの。`out` と同じ長さ) を、
    /// 聞くことにしてあるトラックのチェーンの頭に足す。入力を開いていなければ、空の列を渡す: どのトラックにも、何も足さない。
    ///
    /// 足すところは、クリップの音と同じ。だから、デバイス・音量・パン・ミュート・ソロ・行き先・遅れの補正が、録ったものを鳴らすときと同じに効く。
    pub fn render_heard(
        &mut self,
        plan: &RenderPlan,
        events: &[LiveEvent],
        heard: &[[f64; 2]],
        out: &mut [f32],
    ) {
        out.fill(0.0);
        if let Some(larder) = &mut self.larder {
            larder.settle();
        }
        self.work = Work::default();
        self.recorder.forget_edges();
        self.marker.forget_marks();
        self.jotter.forget_jots();
        let frames = u64::try_from(out.len() / 2).unwrap_or(u64::MAX);
        let output = self.output;
        self.output = output.map(|output| output.saturating_add(self.nanos(frames)));
        let changed = self.adopted != Some(plan.stamp());
        let opened = self
            .generation
            .is_some_and(|before| before != plan.generation());
        if changed && self.recorder.is_active() {
            self.record_adopting(plan);
        }
        if self.marker.is_active() {
            self.mark_adopting(plan, changed);
        }
        if self.jotter.is_active() {
            self.jot_adopting(plan, changed);
        }
        if changed && opened && plan.sample_rate() == self.rate {
            self.open_document(plan);
        }
        // 置き場を受け取る前に見る: 受け取ったあとでは、抜いたデバイスの余韻が見えない。
        let quiet = if changed {
            self.quiet(Quiet::Replaced)
        } else {
            Quiet::Sounding
        };
        if plan.sample_rate() != self.rate || (changed && !self.house(plan)) {
            self.pass_unheard(events, frames);
            return;
        }
        if changed {
            self.adopt(plan, output, quiet);
        }

        let whole = out.len() / 2;
        let mut events = events.iter().peekable();
        let mut rest = out;
        while rest.len() >= 2 {
            let written = whole - rest.len() / 2;
            while let Some(tap) = self.presses.due(self.frame) {
                self.untap(plan, tap);
            }
            while let Some(event) = events.next_if(|event| event.offset <= written) {
                self.play(plan, event.deed);
            }
            // このフレームで起きること (カウントインの終わり、ループの折り返し、起動) を済ませてから、次に起きるフレームの
            // 手前までを書く。1 つのフレームで起きるのは、多くても 1 つずつ (カウントインが終わったフレームが、ループの終わりでも、
            // 境界でもある)。
            let (wrapped, lead) = self.take_jumps(plan);
            if self.launch_due(plan, wrapped.map(|(start, _)| start)) {
                self.work.jumps += 1;
                let quiet = self.quiet(Quiet::Moved);
                self.enter(plan, Whose::Changed, lead, quiet);
            }
            self.clock_in(plan, false);
            if self.recorder.is_active() {
                self.record_due(plan, wrapped);
            }
            if self.marker.is_active() {
                self.mark(plan, wrapped);
            }
            if self.jotter.is_active() {
                self.jot(plan, wrapped);
            }
            let left = u64::try_from(rest.len() / 2).unwrap_or(u64::MAX);
            let run = self
                .transport
                .run(plan.transport(), plan.time(), self.frame, left);
            let run = run.min(self.frames_to_launch(plan).unwrap_or(u64::MAX));
            let run = usize::try_from(run).map_or(rest.len() / 2, |run| run.max(1));
            // 次に弾いた音と、聞くために鳴らしたパッドを離すところの、手前まで。
            let run = events
                .peek()
                .map_or(run, |event| run.min(event.offset - written));
            let end = self.presses.next();
            let end = end.and_then(|end| end.frames_since(self.frame));
            let end = end.and_then(|end| usize::try_from(end).ok());
            let run = end.map_or(run, |end| run.min(end.max(1)));
            let (span, later) = rest.split_at_mut((run * 2).min(rest.len()));
            let heard = heard.get(written..written + span.len() / 2);
            self.render_span(plan, lead, heard.unwrap_or_default(), span);
            if let Some(clock) = self.live_clock() {
                self.beat = signed(clock.beats_at(self.frame).ticks());
            }
            rest = later;
        }
        for event in events {
            self.play(plan, event.deed);
        }
    }

    /// 別の文書: 前の文書の音 (発音も、メトロノームの鳴りかけも)、位置、当てたもの、カウントインを持ち越さない
    /// (再生中でも)。新しい文書は、曲の頭で止まっているところから、この計画を当てる。別の文書の同じ ID は別のものなので、
    /// エフェクトの置き場を受け取る前に、まっさらにしておく。
    fn open_document(&mut self, plan: &RenderPlan) {
        self.generation = Some(plan.generation());
        self.clear_tracks();
        self.clock.forget();
        self.keys.forget();
        self.presses.forget();
        self.metronome.cut();
        self.transport.open();
        self.launched = 0;
        self.master.clear();
        self.window = Window::CLEAR;
    }

    /// 鳴らせない `frames` フレームが過ぎた。鳴らさないあいだに過ぎたイベントは、当てられない。押さえたままの発音を残さないよう、ここで捨てて、
    /// 合う計画が来たら (同じ印でも) 合わせ直す。
    fn pass_unheard(&mut self, events: &[LiveEvent], frames: u64) {
        if self.adopted.take().is_some() {
            self.silence();
            self.metronome.cut();
            self.master.clear();
        }
        for event in events {
            self.keys.apply(event.deed, &mut Mute);
        }
        self.meter_clock.advance(frames);
        self.frame = self.frame.saturating_add(frames);
    }

    /// 新しい計画を当てる: 位置、頼まれた起動、曲の時計。`output` は、このブロックの先頭が出る時刻、`quiet` は、当てる前に鳴っていたか。
    fn adopt(&mut self, plan: &RenderPlan, output: Option<u64>, quiet: Quiet) {
        self.adopted = Some(plan.stamp());
        let transport = plan.transport();
        self.generation = Some(plan.generation());
        let unset = self.transport.position_at(self.frame).is_none();
        let sought = transport.seeks != self.transport.applied().seeks;
        let halted = !self.is_rolling();
        let before = self.transport.timeline().cloned();
        let turn = self
            .transport
            .adopt(transport, self.rate, plan.time(), self.frame);
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(transport.origin, BeatPosition::beats);
        let bpm = plan.time().tempo().at(position);
        self.set_tempo(plan, bpm);
        self.slots.seat(plan);
        if halted || sought || turn == Turn::Retriggered {
            self.pass_from(position, false);
        } else if let Some((before, now)) = before.as_ref().zip(self.transport.timeline()) {
            if before.plain() != now.plain() {
                self.past.push(before.plain().clone());
                if !plan.time().tempo().is_constant() {
                    self.keep_time(plan, None);
                }
            }
        }
        let hearing = output.zip(self.transport.timeline());
        let now = Now {
            hearing: hearing.map(|(output, timeline)| Hearing {
                frame: self.frame,
                output,
                timeline,
                passage: self.passage,
                past: &self.past,
            }),
            position,
            launch_beat: match unset {
                true if self.frame == SampleFrame::ZERO => transport.origin,
                true => Beats::ZERO,
                false => position,
            },
            meter: plan.time().meter(),
            seeks: transport.seeks,
            sought,
            home: self.slots.home,
        };
        self.slots.disarm(
            plan,
            (self.launched, self.frame),
            &mut self.flows,
            &self.tuning,
        );
        let states = (&mut *self.chains, &mut *self.flows, &mut *self.scores);
        self.slots.launch(plan, self.launched, &now, states);
        let mut lanes = self.slots.lanes.iter();
        let going = lanes.any(|lane| lane.source.active().is_some() && !lane.asked);
        self.slots
            .row
            .adopt(plan.rows(), self.launched, &now, going);
        self.slots.asked_at = self.frame;
        self.slots.end_row();
        self.launched = plan.launches();
        let whose = match turn {
            Turn::Retriggered => Whose::Retriggered,
            Turn::Kept => Whose::All,
        };
        // 止まっていたところから動くのも、移ったうち: 位置は同じでも、秒の速さの LFO は周の頭に戻る。
        let began = halted && self.is_rolling();
        let moved = sought || began || turn == Turn::Retriggered;
        let moved = moved && quiet != Quiet::Sounding;
        let quiet = if moved { Quiet::Moved } else { quiet };
        self.enter(plan, whose, Lead::default(), quiet);
    }

    /// このフレームで起きることを済ませる (多くても 2 つ)。返すのは、ループを折り返したなら、その始まりと戻した長さと、
    /// クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    fn take_jumps(&mut self, plan: &RenderPlan) -> (Option<(Beats, Beats)>, Lead) {
        if let Some(ended) = self.transport.cross(plan.time(), self.frame) {
            self.past.push(ended);
            self.follow_tempo(plan);
            self.keep_time(plan, None);
        }
        let (mut wrapped, mut lead) = (None, Lead::default());
        for _ in 0..2 {
            let Some(jump) = self
                .transport
                .due(plan.transport(), plan.time(), self.frame)
            else {
                break;
            };
            self.work.jumps += 1;
            self.follow_tempo(plan);
            match jump {
                Jump::Rolled => self.pass_here(),
                Jump::Aligned { from, to } => {
                    self.pass_here();
                    let meter = plan.time().meter();
                    for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
                        if let Some(lane) = self.slots.lanes.get_mut(*route) {
                            lane.align(track, from, to, meter);
                        }
                    }
                    let row = &mut self.slots.row;
                    row.align(plan.rows(), from, to, meter);
                }
                Jump::Wrapped {
                    start,
                    by,
                    lead: before,
                } => {
                    // クリップは自分の時計で続く: 頭だけを動かし、鳴っている発音には触らない。
                    for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
                        if let Some(lane) = self.slots.lanes.get_mut(*route) {
                            lane.wrap(track, by, start);
                        }
                    }
                    self.slots.row.wrap(plan.rows(), by, start);
                    if !plan.time().tempo().is_constant() {
                        self.keep_time(plan, Some(before));
                    }
                    // ノートの流れも同じ: ちょうど 1 周ぶん戻す (フレームに満たない端数で、ステップの頭からずれない)。
                    self.shift_live(-signed(by.ticks()));
                    self.beat = signed(start.ticks());
                    self.pass_from(start, true);
                    (wrapped, lead) = (Some((start, by)), before);
                    continue;
                }
            }
            let quiet = self.quiet(Quiet::Moved);
            self.enter(plan, Whose::Retriggered, lead, quiet);
        }
        (wrapped, lead)
    }

    /// 次に書くフレームが、スピーカーから出る時刻 (ホストの時計、ナノ秒)。コールバックの頭で 1 度呼ぶ。分からなければ `None`。
    ///
    /// パッドで押した起動が、どの境界に数えるものだったかを決めるのにだけ使う ([`launch`])。書いた長さのぶんは、自分で進める。
    pub const fn hear_at(&mut self, output: Option<u64>) {
        self.output = output;
    }

    /// 弾いた音のイベント 1 つを、次に書くフレームで起こす。
    fn play(&mut self, plan: &RenderPlan, deed: LiveDeed) {
        self.work.events += 1;
        let now = self.clock_in(plan, true);
        // 鳴っているものがないときに片づけたマスターの音量は、鳴り始めるときの値から。
        let speed = self.speed(plan);
        self.master
            .settle((plan, speed), self.rate, Quiet::Sounding);
        if let LiveDeed::Pad {
            track,
            pad,
            velocity,
        } = deed
        {
            self.tap(plan, (track, pad), velocity);
            return;
        }
        if deed == LiveDeed::ReleaseAll {
            // 離してから: 離したあとも鳴り続けるワンショットは、鍵のものと一緒に止まる。
            while let Some(tap) = self.presses.due(SampleFrame::new(u64::MAX)) {
                self.untap(plan, tap);
            }
        }
        let mut band = Band {
            plan,
            slots: &mut self.slots,
            chains: &mut self.chains,
            flows: &mut self.flows,
            tuning: &self.tuning,
            frame: self.frame,
            now,
            jotter: &mut self.jotter,
        };
        self.keys.apply(deed, &mut band);
    }

    /// `track` のドラムのパッド `pad` を、次に書くフレームで 1 度鳴らす ([`live`])。鳴らないパッドなら、何もしない。
    fn tap(&mut self, plan: &RenderPlan, (track, pad): (TrackId, PadId), velocity: u8) {
        let tracks = plan.tracks().iter().zip(self.chains.iter_mut());
        let mut tracks = tracks.zip(&self.slots.route);
        let Some(((track, chain), route)) = tracks.find(|((own, _), _)| own.id == track) else {
            return;
        };
        let (Some(patch), Some(note), Some(played), Some(strip)) = (
            track.source.pad(pad),
            track.source.pad_note(pad),
            self.slots.played.get_mut(*route),
            self.slots.strips.get_mut(*route),
        ) else {
            return;
        };
        let until = self.frame.saturating_add(self.tuning.tap_frames());
        let (tap, before) = self.presses.press(track.id, (note, velocity), until);
        played.tap((tap.index, tap.tag), patch, velocity, &self.tuning);
        self.jotter.hear(track.id, Down::from(&tap));
        chain.wake(0);
        strip.settle(&track.strip, plan.sample_rate());
        if let Some(before) = before {
            self.untap(plan, before);
        }
    }

    /// 聞くために鳴らしたパッドを離す。
    fn untap(&mut self, plan: &RenderPlan, tap: Tap) {
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        for (_, route) in tracks.filter(|(track, _)| track.id == tap.track) {
            if let Some(played) = self.slots.played.get_mut(*route) {
                played.note_off(tap.index, tap.tag, &self.tuning);
            }
        }
    }

    /// 弾いた音の時計: 曲が動いていれば曲の、止まっていれば自分の。
    fn live_clock(&self) -> Option<&Timeline> {
        self.transport.timeline().or(self.free.as_ref())
    }

    /// 押さえている鍵と、ノートのデバイスが持っている音の時刻を、`by` だけずらす。
    fn shift_live(&mut self, by: i64) {
        self.slots.fingers.shift(by);
        self.flows.iter_mut().for_each(|flow| flow.shift(by));
    }

    /// 弾いた音の時計が、次に書くフレームの頭で指す時刻。時計が跳んでいたら (曲が動き出した・止まった、頭出し)、
    /// 押さえている鍵と、鳴っている音の離す時刻を、同じだけずらす。
    ///
    /// 曲が動いていれば、曲の時計。止まっていれば自分で進み、止めたときは、止めた位置から続く。ただし、どのトラックでも何も押さえて
    /// いない (デバイスも何も持っていない) ところで弾いたら (`played`)、そこが拍 0 になる: 弾いた鍵は、すぐ鳴る。
    fn clock_in(&mut self, plan: &RenderPlan, played: bool) -> i64 {
        // 曲が動いていれば、何を押さえているかは見ない。
        let rolling = self.transport.timeline();
        let holding = rolling.is_none()
            && (self.slots.hands.iter().any(|hand| !hand.is_empty())
                || self.flows.iter().any(Flow::is_holding));
        let restarts = played && !holding;
        // 止まっているあいだは、止まっているところのテンポで進む。
        let held = self.transport.position_at(self.frame).unwrap_or_default();
        let bpm = plan.time().tempo().at(held.beats());
        let now = if let Some(timeline) = rolling {
            self.free = None;
            timeline.beats_at(self.frame)
        } else if let Some(free) = self.free.as_mut().filter(|_| !restarts) {
            if free.bpm() != bpm {
                free.retempo(self.frame, bpm);
            }
            free.beats_at(self.frame)
        } else if restarts || holding || !self.flows.iter().all(Flow::is_idle) {
            let from = if restarts { 0 } else { self.beat };
            let from = Beats::from_ticks(u64::try_from(from).unwrap_or(0));
            let position = BeatPosition::new(from, 0);
            let free = Timeline::anchored(self.rate, bpm, self.frame, position);
            self.free = Some(free);
            from
        } else {
            return self.beat;
        };
        let now = signed(now.ticks());
        let by = now.saturating_sub(self.beat);
        if by != 0 {
            self.shift_live(by);
        }
        self.beat = now;
        now
    }

    /// 曲が、次に書くフレームの、拍 `from` から進み始めた。
    const fn pass_from(&mut self, from: Beats, wrapped: bool) {
        self.passage = Passage {
            at: self.frame,
            from,
            wrapped,
        };
    }

    /// 曲が、いまの位置から進み始めた。
    fn pass_here(&mut self) {
        let position = self.transport.position_at(self.frame);
        self.pass_from(position.map_or(Beats::ZERO, BeatPosition::beats), false);
    }

    /// `frames` フレームの長さ (ナノ秒)。
    fn nanos(&self, frames: u64) -> u64 {
        let nanos = u128::from(frames) * 1_000_000_000 / u128::from(self.rate.hz());
        u64::try_from(nanos).unwrap_or(u64::MAX)
    }

    /// 曲が動いていれば、次に書くフレームで起きる起動・停止・フォローアクションを起こす。鳴らすものが 1 つでも変わったら真。
    fn launch_due(&mut self, plan: &RenderPlan, wrapped: Option<Beats>) -> bool {
        if wrapped.is_none() && !self.slots.waiting() {
            return false;
        }
        let Some(timeline) = self.transport.timeline() else {
            return false;
        };
        let next = self.frame.saturating_add(1);
        let now = (timeline.beats_at(self.frame), timeline.beats_at(next));
        self.slots
            .due(plan, (self.frame, now), wrapped, &mut self.work)
    }

    /// 録音を頼む ([`record`])。次の `render` から効く。前の録音が終わっていなければ、それは印なしで忘れられる
    /// (呼ぶ側が、1 度に 1 本にする)。
    pub const fn record(&mut self, order: RecordOrder) {
        self.recorder.begin(order);
    }

    /// 頼んだ録音を終える: 次の境界で。まだ始まっていなければ、すぐ。
    pub const fn stop_recording(&mut self) {
        self.recorder.stop();
    }

    /// 頼まれた録音を、印を出さずにやめる: 書く側が、もう終わっている。
    pub const fn cancel_recording(&mut self) {
        self.recorder.cancel();
    }

    /// 頼まれた録音が、まだ終わっていないか。
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recorder.is_active()
    }

    /// 最後の `render` のあいだに起きた、録音の境 (起きた順)。
    pub fn record_edges(&self) -> impl Iterator<Item = RecordEdge> + '_ {
        self.recorder.edges()
    }

    /// 演奏の印を頼む ([`marks`])。次の `render` から、終わりの印まで。前の頼みが終わっていなければ、それは印なしで忘れられる。
    pub fn mark_played(&mut self, asked: AskedAt) {
        self.marker.begin(asked);
    }

    /// 頼んだ印を終える: 次の `render` の頭で。
    pub const fn stop_marking(&mut self) {
        self.marker.stop();
    }

    /// 頼まれた印を、終わりの印を出さずにやめる: 受け取る側が、もういない。
    pub const fn cancel_marking(&mut self) {
        self.marker.cancel();
    }

    /// 最後の `render` のあいだの、演奏の印 (起きた順)。
    #[must_use]
    pub fn played_marks(&self) -> &[PlayedMark] {
        self.marker.marks()
    }

    /// `render` の頭で、計画を当てる前に: 終えるよう頼まれたか、計画が、曲を止める・動かす・別の文書にするものなら、ここで終わる。
    fn mark_adopting(&mut self, plan: &RenderPlan, changed: bool) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        self.marker.give_up(self.frame, position);
        if plan.sample_rate() != self.rate {
            self.marker.end(TakeEnd::OutputLost, self.frame, position);
        } else if changed {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.marker.adopt(next, self.frame, position);
        }
    }

    /// 次に書くフレームで起きることが、すべて済んだ。曲が動いていれば、鳴らすものの替わったトラックに印を付ける。
    fn mark(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = marks::Sight {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped,
        };
        let lanes = &self.slots.lanes;
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        let tracks = tracks.filter_map(|(track, slot)| Some((track, lanes.get(*slot)?, *slot)));
        let now = (plan.generation(), self.transport.applied());
        self.marker.look(&at, now, tracks);
    }

    /// 計画を当てる前に: それが、録っている曲を止める・動かす・別の文書にするものなら、録音はここで終わる。
    fn record_adopting(&mut self, plan: &RenderPlan) {
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(Beats::ZERO, BeatPosition::beats);
        let latency = plan.latency_frames();
        if plan.sample_rate() == self.rate {
            let next = (plan.generation(), Applied::of(plan.transport()));
            self.recorder.adopt(next, self.frame, position, latency);
        } else {
            self.recorder
                .end(TakeEnd::OutputLost, self.frame, position, latency);
        }
    }

    /// 次に書くフレームにある、録音の境を起こす。
    fn record_due(&mut self, plan: &RenderPlan, wrapped: Option<(Beats, Beats)>) {
        let latency = plan.latency_frames();
        if self.recorder.is_given_up() {
            let position = self.transport.position_at(self.frame);
            let position = position.map_or(Beats::ZERO, BeatPosition::beats);
            self.recorder
                .end(TakeEnd::Asked, self.frame, position, latency);
        }
        let Some(timeline) = self.transport.timeline() else {
            return;
        };
        let at = self.record_at(plan, timeline, wrapped);
        self.recorder
            .due(&at, plan.generation(), self.transport.applied());
    }

    /// 次に書くフレームの、録音の境を決めるもの。
    fn record_at<'a>(
        &self,
        plan: &'a RenderPlan,
        timeline: &Timeline,
        wrapped: Option<(Beats, Beats)>,
    ) -> At<'a> {
        At {
            frame: self.frame,
            position: timeline.beats_at(self.frame),
            next: timeline.beats_at(self.frame.saturating_add(1)),
            wrapped: wrapped.and_then(|(start, by)| {
                BeatRange::new(start, Beats::from_ticks(start.ticks() + by.ticks())).ok()
            }),
            looped: plan.transport().loop_range,
            meter: plan.time().meter(),
            latency: plan.latency_frames(),
        }
    }

    /// 次に起動・停止・フォローアクション・録音の境が起きるまでのフレーム数。曲が止まっているか、待っているものがなければ `None`。
    fn frames_to_launch(&self, plan: &RenderPlan) -> Option<u64> {
        let timeline = self.transport.timeline()?;
        let waiting = self.slots.lanes.iter();
        let waiting = waiting.filter_map(|lane| lane.next_frame(timeline));
        let waiting = waiting.chain(self.slots.row.next_frame(timeline));
        let edge = self
            .recorder
            .next_frame(timeline, self.frame, plan.time().meter());
        let jotting = self
            .jotter
            .boundaries()
            .and_then(|own| own.next_frame(timeline, self.frame, plan.time().meter()));
        let next = waiting.chain(edge).chain(jotting).min()?;
        Some(next.frames_since(self.frame).unwrap_or(0).max(1))
    }

    /// 置き場を、計画といまの位置に合わせる。[`Whose::Retriggered`] なら、その前に、押さえている発音をすべて離す
    /// (鳴らし直し・頭出し・カウントインの終わり: 移った先で鳴っているはずのノートは、途中から鳴る)。
    ///
    /// 値の目標が同じなら、向かう途中のもの (ストリップ、マスター) は、そのまま続く: 頭出しをしても、傾斜は
    /// やり直しにも飛ばしにもならない。`quiet` は、合わせる前に、鳴っているものがなかったか ([`Self::quiet`])。
    fn enter(&mut self, plan: &RenderPlan, whose: Whose, lead: Lead, quiet: Quiet) {
        if whose == Whose::Retriggered {
            for pool in &mut self.slots.pools {
                pool.release_all(&self.tuning);
            }
        }
        self.clock_in(plan, false);
        let tempo = plan.time().tempo();
        let clock = self.transport.timeline().map(|timeline| Clock {
            timeline,
            frame: self.frame,
            lead,
        });
        let course = clock.map(|own| Course::of(own.timeline, tempo));
        let live = course.or(self.free.as_ref().map(Course::free));
        let mark = Some(tempo.mark());
        let retimed = std::mem::replace(&mut self.tempo_mark, mark) != mark;
        self.slots.adopt(
            plan,
            whose,
            (clock, live, self.frame),
            (&self.tuning, retimed),
            (&mut self.chains, &mut self.flows),
            &mut self.work.index_reads,
        );
        let speed = self.speed(plan);
        self.master.settle((plan, speed), self.rate, quiet);
    }

    /// これから書くマスターの大きさを、鳴らしながら測る ([`loudness::heard`])。確保するので、鳴らし始める前に呼ぶ。
    #[must_use]
    pub fn with_loudness(mut self) -> Self {
        self.tally = Some(Box::new(Tally::new(self.rate.hz())));
        self
    }

    /// 最後の `render` のあいだにそろった、100 ms ごとの大きさ (古い順)。頼んでいなければ、いつも空。
    #[must_use]
    pub fn loudness_hops(&self) -> &[Hop] {
        self.tally.as_deref().map_or(&[], Tally::hops)
    }

    /// いまのメーターの値を `board` に書く。待たず、確保しない。書くのは 1 つのエンジンだけ ([`meters`])。
    pub fn publish_meters(&self, board: &Board) {
        // まだ計画を 1 つも当てていなければ、測ったものもない (読み手には「まだ書かれていない」のまま)。
        let Some(generation) = self.generation else {
            return;
        };
        let tracks = self.slots.owners.iter().zip(&self.slots.windows);
        let tracks = tracks.filter_map(|(owner, window)| owner.map(|track| (track, window)));
        let reductions = self.chains.iter().flat_map(Chain::reductions);
        board.write(
            generation,
            &self.meter_clock,
            tracks,
            &self.window,
            reductions,
        );
    }

    /// `project` を `runtime` が鳴らしているもので鳴らす計画を作って、[`render`](Self::render) する。
    ///
    /// 計画を作るので確保する。テストやオフラインの書き出しのように、1 ブロックだけ書きたいときのためのもの。
    /// 音声スレッドでは、前もって作った計画を `render` に渡す。
    pub fn render_project(
        &mut self,
        generation: Generation,
        project: &Project,
        runtime: &Runtime,
        out: &mut [f32],
    ) {
        let plan = RenderPlan::new(generation, project, runtime, self.rate.hz());
        self.render(&plan, out);
    }
}

/// 弾いた音を、アームしたトラックで鳴らす。
struct Band<'a> {
    plan: &'a RenderPlan,
    slots: &'a mut Slots,
    /// 計画の並び順。
    chains: &'a mut [Chain],
    flows: &'a mut [Flow],
    tuning: &'a Tuning,
    /// 次に書くフレームと、弾いた音の時計での、その頭の時刻。
    frame: SampleFrame,
    now: i64,
    jotter: &'a mut Jotter,
}

impl Player for Band<'_> {
    fn strike(&mut self, struck: Strike, bend: f64) {
        self.slots.fingers.press(struck, bend, self.now);
        let tracks = self.plan.tracks().iter().zip(self.chains.iter_mut());
        for ((track, chain), route) in tracks.zip(&self.slots.route) {
            let (Some(played), Some(hand), Some(strip)) = (
                self.slots.played.get_mut(*route),
                self.slots.hands.get_mut(*route),
                self.slots.strips.get_mut(*route),
            ) else {
                continue;
            };
            if track.armed {
                // ノートのデバイスがあれば、そのフレームを書く直前に入る ([`Flow::admit`])。
                let plain = track.notes.is_empty();
                hand.press(struck.index, !plain);
                if plain {
                    played.strike(struck, bend, (&track.source, self.tuning), Onset::NOW);
                    // デバイスのあるトラックでは、押したフレームのうちに離した鍵は鳴らない ([`Hand::release`])。
                    self.jotter.hear(track.id, Down::from(&struck));
                }
                chain.wake(0);
                strip.settle(&track.strip, self.plan.sample_rate());
            }
        }
    }

    fn release(&mut self, index: usize, tag: u64) {
        let tracks = self.plan.tracks().iter().zip(self.flows.iter_mut());
        for ((track, flow), route) in tracks.zip(&self.slots.route) {
            // まだ流れに入っていない鍵は、なかったことになる。
            let hand = self.slots.hands.get_mut(*route);
            if hand.is_some_and(|hand| hand.release(index)) {
                flow.key_off(&track.notes, (index, tag), self.frame);
            }
        }
        for pool in &mut self.slots.played {
            pool.note_off(index, tag, self.tuning);
        }
    }

    fn stop(&mut self, whose: Group) {
        for flow in self.flows.iter_mut() {
            flow.drop_keys(whose, self.frame);
        }
        for pool in &mut self.slots.played {
            pool.drop_step(whose, self.tuning);
            pool.stop(whose, self.tuning);
        }
    }

    fn bend(&mut self, channel: u8, bend: f64) {
        let whose = Group::channel(channel);
        for flow in self.flows.iter_mut() {
            flow.bend(whose, bend);
        }
        self.slots.fingers.bend(whose, bend);
        for pool in &mut self.slots.played {
            pool.bend(whose, bend, self.tuning);
        }
    }
}

/// 鳴らせないあいだ。
struct Mute;

impl Player for Mute {
    fn strike(&mut self, _: Strike, _: f64) {}
    fn release(&mut self, _: usize, _: u64) {}
    fn stop(&mut self, _: Group) {}
    fn bend(&mut self, _: u8, _: f64) {}
}

/// トラックの音 `wet` を、`chunk` に足す。
fn mix(wet: &[Frame], chunk: &mut [f32]) {
    for (frame, [left, right]) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(wet) {
        frame[0] += to_sample(*left);
        frame[1] += to_sample(*right);
    }
}

/// 出力形式の 32-bit float にする。大きさは止めない (0 dBFS を超えてもそのまま)。
/// 32-bit float の非正規化数 (約 1.2e-38 より小さい、-758 dB) になる値は、0 にする: 余韻が消えたあとの出力は、ちょうど 0。
/// [`LOUDEST`] を超える値は、そこに寄せる: 上限いっぱいの EQ を何段も重ねると 32-bit float に入らない大きさになり、
/// 無限大どうしの和は数でなくなる。-0.0 と、数でないもの (NaN) は、そのまま。
#[expect(
    clippy::cast_possible_truncation,
    reason = "出力は f32 と決まっている。ここで桁を落とすのがこの関数の役目"
)]
fn to_sample(x: f64) -> f32 {
    let sample = x.clamp(-LOUDEST, LOUDEST) as f32;
    if sample.is_subnormal() {
        return 0.0;
    }
    sample
}

/// 書き出した音の要約。AI が音を「数値で」確認するために使う。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    pub frames: usize,
    pub seconds: f64,
    /// ピーク (dBFS)。0 を超えていれば割れている。無音は null。
    pub peak_db: Option<f64>,
    /// RMS (dBFS)。無音は null。
    pub rms_db: Option<f64>,
    /// 0 dBFS を超えたサンプル数。
    pub samples_over_0db: usize,
}

#[must_use]
pub fn analyze(samples: &[f32], sample_rate: u32) -> Stats {
    let mut levels = Levels::default();
    levels.add(samples);
    levels.stats(sample_rate)
}

/// 少しずつ渡された音の音量 ([`analyze`] と同じもの)。
#[derive(Debug, Clone, Default)]
pub struct Levels {
    peak: f64,
    sum_sq: f64,
    over: usize,
    count: usize,
}

impl Levels {
    /// ステレオ interleaved の続き。
    pub fn add(&mut self, samples: &[f32]) {
        self.count += samples.len();
        for s in samples {
            let a = f64::from(s.abs());
            self.peak = self.peak.max(a);
            self.sum_sq += a * a;
            self.over += usize::from(a > 1.);
        }
    }
    #[must_use]
    pub fn stats(self, sample_rate: u32) -> Stats {
        let Self {
            peak,
            sum_sq,
            over,
            count,
        } = self;
        let to_db = |v: f64| (v > 0.0).then(|| 20.0 * v.log10());
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        };
        let frames = count / 2;
        Stats {
            frames,
            seconds: frames as f64 / f64::from(sample_rate),
            peak_db: to_db(peak),
            rms_db: to_db(rms),
            samples_over_0db: over,
        }
    }
}
