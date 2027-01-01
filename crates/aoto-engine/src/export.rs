//! 書き出し: 曲の頭 (拍 0) から続けて鳴らし、要るところだけを渡す。
//!
//! # 範囲
//!
//! 途中から ([`Extent::from`]) の書き出しも、頭から鳴らして、手前を捨てる。だから、全部を書き出して切り出したものと、1 ビットも違わない
//! (途中から鳴らし始めると、余韻もエフェクトの状態も LFO の位置も、同じにならない)。
//!
//! # 終わりと、そのあと
//!
//! 余韻 ([`Tail`]) を付けるなら、終わりの拍を含むフレーム ([`Extent::stop`]) で、すべてのトラックを止める (`track-stop-now` と同じ)。
//! 範囲のうしろにあるノートも、折り返したクリップの次の回も鳴らない。曲の時計は進み続けるので、ディレイも揺れも、鳴らしているときと同じに動く。
//! メトロノームも、そこから先の拍は打たない (打ちかけの音は 5 ms で消える)。余韻を付けなければ、何も止めずに、そこで切る。
//!
//! 止めるのは、エンジンのフレームで。音は [`RenderPlan::latency_frames`] だけ遅れて出るので、書いているところより先に止まる。先を読む
//! デバイス (リミッター) は、終わりの直前の音を、止めたことを見て決める: そこだけは、余韻を付けない書き出しと違いうる。

use std::iter::once;

use aoto_core::{Generation, Project, Runtime, SampleRate};
use aoto_pcm::{Piece as SoundPiece, Samples};

use crate::larder::feed::{Feeder, FED_BLOCK};
use crate::larder::starts::stretches;
use crate::larder::{Late, Place};
use crate::plan::RenderPlan;
use crate::stems::Stems;
use crate::{Engine, Levels, Play, Stats};

/// 1 度に鳴らすフレーム数。
const BLOCK: usize = 2_048;

/// 鳴り終わったかを見る間隔 (終わりから数えたフレーム)。ファイルの長さは、これの倍数だけ伸びる。
const REST_CHECK_FRAMES: usize = 512;

/// 書き出しに入れるもの。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Export<'a> {
    /// メトロノームを入れるか (プロジェクトの設定によらない)。
    pub click: bool,
    /// サンプラーが鳴らす音。ここにない音は、無音で書き出す。
    pub samples: &'a Samples,
    /// 何を鳴らすか。
    pub play: Play,
    /// トラックごとの音も渡すか ([`Piece::Stem`])。
    pub stems: bool,
}

impl Export<'static> {
    /// メトロノームも、読み込んだ音もなし。
    pub const PLAIN: Self = {
        static NONE: Samples = Samples::NONE;
        Self {
            click: false,
            samples: &NONE,
            play: Play::Launched,
            stems: false,
        }
    };
}

/// どこからどこまでを書き出すか (曲の頭から数えたフレーム)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    /// 書き始めるところ。ここまでは、鳴らして捨てる。
    pub from: usize,
    /// 余韻を除いた終わり (そのフレームは入らない)。
    pub until: usize,
    /// 余韻を付けるときに、すべてのトラックを止めるところ: 終わりの拍を含むフレーム。`until` か、その 1 つ前。
    pub stop: usize,
    pub tail: Tail,
}

/// 終わりのあとに、どれだけ足すか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tail {
    /// ちょうどこのフレーム数。0 なら、何も止めずに、終わりで切る。
    Frames(usize),
    /// 鳴り終わるまで。鳴りやまなければ、このフレーム数で切る。
    Silent { limit: usize },
}

impl Tail {
    /// いちばん長くて、何フレーム足すか。
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Frames(frames) | Self::Silent { limit: frames } => frames,
        }
    }
}

impl Extent {
    /// 頭から `frames` フレームちょうど。余韻なし。
    #[must_use]
    pub const fn whole(frames: usize) -> Self {
        Self {
            from: 0,
            until: frames,
            stop: frames,
            tail: Tail::Frames(0),
        }
    }

    /// すべてのトラックを止めるフレーム。余韻を付けなければ、止めない。
    fn stopping(self) -> Option<u64> {
        (self.tail.most() > 0).then(|| u64::try_from(self.stop).unwrap_or(u64::MAX))
    }

    /// 書き出すフレーム数。いちばん長くて。
    #[must_use]
    pub const fn most(self) -> usize {
        self.until
            .saturating_sub(self.from)
            .saturating_add(self.tail.most())
    }
}

/// [`render_extent`] が渡すもの。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece<'a> {
    /// 書き始めるところまでの、このフレーム数を鳴らして捨てた。
    Passed(usize),
    /// 書き出す音 (ステレオ interleaved)。
    Heard(&'a [f32]),
    /// すぐ前の [`Piece::Heard`] と同じところの、`index` 番め (0 始まり。プロジェクトの並び順) のトラックの音。長さも同じ。
    /// 頼んだとき ([`Export::stems`]) だけ、トラックの数だけ続く。
    Stem { index: usize, samples: &'a [f32] },
}

/// 書き出しのエンジンと、その計画。曲を鳴らせるのは、ここだけ。
///
/// 音の遅れをそろえたぶん ([`RenderPlan::latency_frames`]) は、作るときに鳴らして捨ててある: 最初に書くのは、曲の頭の音。
pub struct Offline {
    engine: Engine,
    // エンジンより後に捨てる: エンジンが借りたもの (ワープの写し) も残らない。
    plan: RenderPlan,
    /// すべてのトラックを止めるフレームと、そこからの計画。
    stopped: Option<(u64, RenderPlan)>,
    stems: Stems,
}

impl Offline {
    /// `runtime` は、鳴らすものが [`Play::Launched`] のときに、どのクリップか。
    #[must_use]
    pub fn new(project: &Project, runtime: &Runtime, sample_rate: u32, export: Export<'_>) -> Self {
        Self::stopping(project, runtime, sample_rate, export, None)
    }

    /// [`new`](Self::new) と同じだが、`stop` があれば、曲のそのフレームで、すべてのトラックを止める (曲の時計は進み続ける)。
    #[must_use]
    pub fn stopping(
        project: &Project,
        runtime: &Runtime,
        sample_rate: u32,
        export: Export<'_>,
        stop: Option<u64>,
    ) -> Self {
        let mut own = Self::before_the_head(project, runtime, sample_rate, export, stop);
        let mut early = own.early();
        let mut block = [0.; BLOCK * 2];
        while early > 0 {
            let n = early.min(BLOCK);
            own.fill(block.split_at_mut(n * 2).0);
            early -= n;
        }
        own
    }

    /// 音の遅れをそろえたぶんを、まだ鳴らしていないもの。
    fn before_the_head(
        project: &Project,
        runtime: &Runtime,
        sample_rate: u32,
        export: Export<'_>,
        stop: Option<u64>,
    ) -> Self {
        let nothing = Runtime::default();
        let runtime = match export.play {
            Play::Launched => runtime,
            Play::Song => &nothing,
        };
        let (first, samples) = (Generation::FIRST, export.samples);
        let plan = RenderPlan::with_samples(first, project, runtime, samples, sample_rate);
        let plan = match export.play {
            Play::Launched => plan,
            Play::Song => plan.without_loop(),
        }
        .for_export(export.click);
        let mut engine = Engine::playing(sample_rate, export.play);
        let mut stems = Stems::default();
        if export.stems {
            (stems, engine.taps) = Stems::of(project, &plan);
        }
        Self {
            engine,
            stems,
            stopped: stop.map(|stop| (stop, plan.stopping())),
            plan,
        }
    }

    /// 頭から落とすフレーム数。
    fn early(&self) -> usize {
        usize::try_from(self.plan.latency_frames()).unwrap_or(0)
    }

    /// 続きを `out` (ステレオ interleaved) に書く。どう切って呼んでも、同じ音。ステムを頼んでいなければ、確保しない。
    pub fn fill(&mut self, out: &mut [f32]) {
        if self.stems.is_empty() {
            self.play(out);
            return;
        }
        Stems::begin(&mut self.engine.taps, out.len() / 2);
        self.play(out);
        self.stems.align(&mut self.engine.taps);
    }

    /// 最後の [`fill`](Self::fill) と同じところの、トラックごとの音 (プロジェクトの並び順)。頼んでいなければ、空。
    pub fn stems(&self) -> impl Iterator<Item = &[f32]> {
        self.stems.heard(&self.engine.taps)
    }

    fn play(&mut self, out: &mut [f32]) {
        let Some((stop, stopped)) = &self.stopped else {
            self.engine.render(&self.plan, out);
            return;
        };
        let left = stop.saturating_sub(self.engine.position().get());
        let left = usize::try_from(left).unwrap_or(usize::MAX);
        let (before, after) = out.split_at_mut(left.saturating_mul(2).min(out.len()));
        for (plan, part) in once((&self.plan, before)).chain(once((stopped, after))) {
            if !part.is_empty() {
                self.engine.render(plan, part);
            }
        }
    }

    /// 止めたトラックの余韻も、メトロノームも鳴り終わったか。止めたあとなら、この先はちょうど 0 しか出ない。
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.engine.is_finished()
    }

    #[must_use]
    pub const fn engine(&self) -> &Engine {
        &self.engine
    }
}

/// `runtime` が鳴らしているクリップを、曲の頭 (拍 0) から鳴らし、`extent` のところを一定長ずつ渡し、量子化前の音量を返す。
/// トランスポートが止めてあっても、再生する。どこへ頭出ししてあっても、曲の頭から始める。プロジェクトのループが入っていれば、折り返す。カウントインは数えない。
///
/// 音の遅れをそろえたぶん ([`RenderPlan::latency_frames`]) は、余分に鳴らして頭から落とす: 頭に無音が入らず、終わりも欠けない。
/// 音量は、[`Piece::Heard`] で渡したものだけを数える。
/// # Errors
/// 受け取り側のエラーで即座に中断する。
pub fn render_extent<E>(
    project: &Project,
    runtime: &Runtime,
    sample_rate: u32,
    extent: Extent,
    export: Export<'_>,
    emit: impl FnMut(Piece<'_>) -> Result<(), E>,
) -> Result<Stats, E> {
    let mut own = Offline::stopping(project, runtime, sample_rate, export, extent.stopping());
    render_from(&mut own, BLOCK, (sample_rate, extent), |_| Ok(()), emit)
}

/// [`render_extent`] と同じだが、まるごと置いていない音 ([`Samples::streamed`]) も鳴らす。`read` が、塊を 1 つずつ読む: ブロックの合間に
/// 呼ぶので、長くかかってもよい。まるごと置いた音と、1 ビットも違わない。
/// # Errors
/// 受け取り側と `read` のエラーで即座に中断する。塊が足りずに欠けた音があれば、[`Late`]。
pub fn render_fed<E: From<Late>>(
    project: &Project,
    runtime: &Runtime,
    (sample_rate, extent): (SampleRate, Extent),
    export: Export<'_>,
    read: impl FnMut(Place) -> Result<SoundPiece, E>,
    emit: impl FnMut(Piece<'_>) -> Result<(), E>,
) -> Result<Stats, E> {
    let hz = sample_rate.hz();
    let how = (sample_rate, export.play);
    let places = stretches(project, runtime, export.samples, how);
    let (mut feeder, kept) = Feeder::new(places, read);
    let mut own = Offline::before_the_head(project, runtime, hz, export, extent.stopping());
    own.engine.stock(kept);
    let mut early = own.early();
    let mut block = [0.; FED_BLOCK * 2];
    while early > 0 {
        let n = early.min(FED_BLOCK);
        feeder.feed(own.engine.position().get())?;
        own.fill(block.split_at_mut(n * 2).0);
        early -= n;
    }
    let done = render_from(
        &mut own,
        FED_BLOCK,
        (hz, extent),
        |frame| feeder.feed(frame),
        emit,
    )?;
    // 最後のブロックで欠けたぶんは、エンジンがなくなるときに分かる。
    drop(own);
    feeder.feed(u64::MAX)?;
    Ok(done)
}

/// 曲の頭まで来ている `own` から、`extent` のところを `most` フレームずつ渡す。`feed` は、ブロックごとに、鳴らす前に呼ぶ。
fn render_from<E>(
    own: &mut Offline,
    most: usize,
    (sample_rate, extent): (u32, Extent),
    mut feed: impl FnMut(u64) -> Result<(), E>,
    mut emit: impl FnMut(Piece<'_>) -> Result<(), E>,
) -> Result<Stats, E> {
    let mut levels = Levels::default();
    let mut block = [0.; BLOCK * 2];
    let mut run = |own: &mut Offline, mut left: usize, heard: bool| {
        while left > 0 {
            let n = left.min(most);
            let (samples, _) = block.split_at_mut(n * 2);
            feed(own.engine.position().get())?;
            own.fill(samples);
            if heard {
                levels.add(samples);
                emit(Piece::Heard(samples))?;
                for (index, samples) in own.stems().enumerate() {
                    emit(Piece::Stem { index, samples })?;
                }
            } else {
                emit(Piece::Passed(n))?;
            }
            left -= n;
        }
        Ok(())
    };
    run(own, extent.from, false)?;
    run(own, extent.until.saturating_sub(extent.from), true)?;
    match extent.tail {
        Tail::Frames(frames) => run(own, frames, true)?,
        Tail::Silent { mut limit } => {
            while limit > 0 && !own.is_finished() {
                let n = limit.min(REST_CHECK_FRAMES);
                run(own, n, true)?;
                limit -= n;
            }
        }
    }
    Ok(levels.stats(sample_rate))
}

/// [`render_extent`] で、曲の頭から `frames` フレームちょうどを渡す。
/// # Errors
/// 受け取り側のエラーで即座に中断する。
pub fn render_blocks<E>(
    project: &Project,
    runtime: &Runtime,
    sample_rate: u32,
    frames: usize,
    export: Export<'_>,
    mut emit: impl FnMut(&[f32]) -> Result<(), E>,
) -> Result<Stats, E> {
    let extent = Extent::whole(frames);
    let emit = |piece: Piece<'_>| match piece {
        Piece::Passed(_) | Piece::Stem { .. } => Ok(()),
        Piece::Heard(samples) => emit(samples),
    };
    render_extent(project, runtime, sample_rate, extent, export, emit)
}

/// `runtime` が鳴らしているクリップを、曲の頭 (拍 0) から `frames` フレームぶん書き出す (オフライン。メトロノームなし。
/// [`render_blocks`] と同じもの)。
#[must_use]
pub fn render_offline(
    project: &Project,
    runtime: &Runtime,
    sample_rate: u32,
    frames: usize,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    let write = |block: &[f32]| {
        out.extend_from_slice(block);
        Ok::<_, std::convert::Infallible>(())
    };
    let Ok(_) = render_blocks(project, runtime, sample_rate, frames, Export::PLAIN, write);
    out
}
