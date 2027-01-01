//! 音の書き出し: 何を・どれだけ・どの形で ([`Rendering`]) を確かめ、鳴らし、WAV に書く ([`Rendering::write`])。
//!
//! 鳴らすのは [`Gathered::render`]、書き込みは [`aoto_file::Export`]。ここは、長さと大きさを決めて、両方をつなぐ。
//! 使うメモリは、長さによらない: 音は 2,048 フレームずつ作って、そのつど書く。
//!
//! 長さの上限は、1 つの WAV に入る大きさ (4 GiB) だけ。書いてみて分かるのではなく、始める前に断る。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aoto_audiofile::Format;
use aoto_core::{Beats, CommandError, Launch, Project, Runtime, SongPosition};
use aoto_engine::{frame_of, song_end, song_frames, Export, Extent, Piece, Play, Tail};
use aoto_file::{Before, ExportError, Files, Progress, Unloaded};
use aoto_ipc::{
    ExportFormat, ExportOrder, ExportReport, ExportTail, ExportWhat, Job, JobId, JobKind, Request,
    SampleState, SampleStatus, View,
};
use aoto_pcm::Samples;

use crate::ahead::Found;
use crate::jobs::{AssetsOf, Disk, Line, Stopped};
use crate::lane::Asked;
use crate::level::{self, Leveling, Measured, Take, TARGETS};
use crate::samples::{gather_until, Gathered};
use crate::song_pace::SongPace;
use crate::stems;
use crate::{App, AssetWork, Begun, Error};

/// 書き出せるサンプルレート。
pub const EXPORT_RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// ステレオ。
pub(crate) const CHANNELS: u16 = 2;

/// 終わりのこの長さ (秒) に [`QUIET`] を超える音があれば、音の途中で切れたとみなす。
const ENDING_SECONDS: f64 = 0.01;
/// -60 dBFS。
const QUIET: f32 = 0.001;

/// 書き出しを始めなかったか、途中でやめた理由。書き出し先は、変わっていない ([`ExportError::NotDurable`] のほかは)。
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("render length must be above 0 seconds")]
    Length,
    #[error("the tail and its limit must be 0 seconds or more")]
    Tail,
    #[error(transparent)]
    Position(#[from] CommandError),
    #[error(
        "the range is empty: it starts at {from} and ends at {to} (beats from the start of the song). \
         Without --to, it ends where the last placement ends"
    )]
    EmptyRange { from: f64, to: f64 },
    #[error(
        "the song is empty: no track has a placement. \
         Put a clip into the song with `aoto arrange-add <TRACK> <SCENE> <START>`"
    )]
    EmptySong,
    #[error(
        "nothing is launched, so this would be silent. Launch something first, \
         say what to render with --scene <SCENE> and/or --clip <TRACK> <SCENE>, or render the song with --song"
    )]
    NothingLaunched,
    #[error(
        "this would be {seconds:.1} seconds long, and one WAV file (4 GiB) holds at most {most:.1} seconds \
         at this sample rate and format. Render less, or choose --format i24 or i16, or a lower --sample-rate"
    )]
    TooLong { seconds: f64, most: f64 },
    #[error(
        "stems are written to a new folder, and {} is the name of a WAV file. Leave out the .wav",
        path.display()
    )]
    StemsNeedFolder { path: PathBuf },
    #[error(
        "the peak to normalize to must be between {} and {} dBFS",
        TARGETS.start(),
        TARGETS.end()
    )]
    Peak,
    #[error("the loudness to reach must be between {} and {} LUFS", TARGETS.start(), TARGETS.end())]
    Lufs,
    #[error("the true peak to reach must be between {} and {} dBTP", TARGETS.start(), TARGETS.end())]
    TruePeak,
    #[error("dither is for the rounding to 24 or 16 bit, and 32-bit float is not rounded. Choose --format i24 or i16, or leave out --dither")]
    FloatDither,
    #[error("sample rate must be between {} and {}", EXPORT_RATES.start(), EXPORT_RATES.end())]
    SampleRate,
    #[error(
        "{name} does not fit in memory, so it is read while it plays, and that failed: {why}. \
         Nothing was written"
    )]
    SoundNotRead { name: String, why: Unloaded },
    #[error(
        "{name} was not read in time, and {frames} frames of it would be silent. \
         Nothing was written. This is a fault in aoto"
    )]
    SoundLate { name: String, frames: u64 },
    #[error(transparent)]
    File(#[from] ExportError),
    #[error(transparent)]
    Wav(#[from] aoto_audiofile::Error),
}

/// 何を、どれだけ書き出すか。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Span {
    /// 起動したクリップを、この長さ (プロジェクトの拍子の小節)。
    Launched { bars: f64 },
    /// 曲の、`from` (省くと頭) から `to` (省くと最後の配置の終わり) の手前まで。
    Song {
        from: Option<SongPosition>,
        to: Option<SongPosition>,
    },
}

/// 書き出しの注文。
#[derive(Debug, Clone, Copy)]
pub struct Rendering<'a> {
    pub out: &'a Path,
    pub span: Span,
    /// 終わりのあとに足すもの。
    pub tail: ExportTail,
    /// メトロノームを入れるか。
    pub click: bool,
    pub sample_rate: u32,
    pub format: Format,
    /// トラックごとのファイルも書くか。`out` は、新しく作るフォルダになる。
    pub stems: bool,
    /// ミックスの大きさをそろえる先。ステムにも、同じゲインを掛ける。
    pub aim: Leveling,
    /// 24・16 ビットへの丸めに、ディザー (TPDF) を掛けるか。
    pub dither: bool,
}

/// 書き出した音の要約。
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// ミックスに入れた音のもの (正規化のあと)。
    pub mix: Measured,
    /// 大きさをそろえるために掛けたゲイン (dB)。頼んでいなければ `None`。
    pub gain_db: Option<f64>,
    /// 頼まれた LUFS に、ピークのために何 LU 届かないか。
    pub short_lu: Option<f64>,
    /// トラックの並び順の、ステムの要約。頼んでいなければ、空。
    pub stems: Vec<Measured>,
}

/// `seconds` (0 以上) のフレーム数。数え切れない長さは、いちばん大きい数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上で、大きすぎる値は usize の端に寄る。その長さは、このあと必ず断られる"
)]
fn frame_count(seconds: f64, sample_rate: u32) -> usize {
    (seconds * f64::from(sample_rate)).round() as usize
}

/// 注文の、大きさをそろえる先。
const fn aim(order: &ExportOrder) -> Leveling {
    Leveling {
        peak: order.normalize,
        lufs: order.lufs,
        true_peak: order.true_peak,
    }
}

/// 余韻の長さ (フレーム)。
fn tail_frames(tail: ExportTail, sample_rate: u32) -> Result<Tail, RenderError> {
    let (ExportTail::Seconds { seconds } | ExportTail::Silent { limit: seconds }) = tail;
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(RenderError::Tail);
    }
    let frames = frame_count(seconds, sample_rate);
    Ok(match tail {
        ExportTail::Seconds { .. } => Tail::Frames(frames),
        ExportTail::Silent { .. } => Tail::Silent { limit: frames },
    })
}

impl Span {
    /// 書き出すところ。
    ///
    /// 位置は、それを含むフレーム: そこで始まるものは、そのフレームから鳴る。だから、つながる 2 つの範囲は、書き出しても、すき間も重なりもない。
    /// 最後の配置の終わりだけは、半端なら、それを含むフレームまで入れる。
    fn extent(
        self,
        project: &Project,
        sample_rate: u32,
        tail: ExportTail,
    ) -> Result<Extent, RenderError> {
        let tail = tail_frames(tail, sample_rate)?;
        let frame =
            |beat| usize::try_from(frame_of(project, beat, sample_rate)).unwrap_or(usize::MAX);
        let meter = project.meter();
        match self {
            Self::Launched { bars } => {
                // 起動したクリップの書き出しは、曲の頭から数える。
                let beats = meter.beats_of(bars);
                let until = SongPace::of(project).length(beats, sample_rate);
                let until = until.ok_or(RenderError::Length)?;
                // 折り返したクリップの頭は、終わりの拍を含むフレームで鳴る。数えきれない長さは、このあと断られる。
                let end = Beats::from_f64(beats).map_or(until, frame);
                Ok(Extent {
                    from: 0,
                    until,
                    stop: end.min(until),
                    tail,
                })
            }
            Self::Song { from, to } => {
                let song = song_frames(project, sample_rate).ok_or(RenderError::EmptySong)?;
                let song = usize::try_from(song).unwrap_or(usize::MAX);
                let end = song_end(project).unwrap_or_default();
                let read = |at: Option<SongPosition>| at.map(|at| at.resolve(&meter)).transpose();
                let (first, last) = (read(from)?.unwrap_or_default(), read(to)?);
                let stop = frame(last.unwrap_or(end));
                let until = last.map_or(song, |_| stop);
                let from = frame(first);
                if from >= until {
                    return Err(RenderError::EmptyRange {
                        from: first.to_f64(),
                        to: last.unwrap_or(end).to_f64(),
                    });
                }
                Ok(Extent {
                    from,
                    until,
                    stop,
                    tail,
                })
            }
        }
    }

    const fn play(self) -> Play {
        match self {
            Self::Launched { .. } => Play::Launched,
            Self::Song { .. } => Play::Song,
        }
    }
}

/// 書き出しの終わり ([`ENDING_SECONDS`]) のピーク。いちばん長く書いたときの終わりを見るので、その前に鳴り終われば、切れていない。
pub(crate) struct Ending {
    /// 終わりが始まるまでの、残りのサンプル数。
    before: usize,
    peak: f32,
}

impl Ending {
    pub(crate) fn of(frames: usize, sample_rate: u32) -> Self {
        let own = frame_count(ENDING_SECONDS, sample_rate);
        Self {
            before: frames.saturating_sub(own).saturating_mul(2),
            peak: 0.0,
        }
    }

    pub(crate) fn add(&mut self, samples: &[f32]) {
        let own = samples.iter().skip(self.before);
        self.peak = own.fold(self.peak, |peak, sample| peak.max(sample.abs()));
        self.before = self.before.saturating_sub(samples.len());
    }

    /// 音の途中で切れたときの、終わりのピーク (dBFS)。
    pub(crate) fn cut_off_db(&self) -> Option<f64> {
        (self.peak > QUIET).then(|| 20.0 * f64::from(self.peak).log10())
    }
}

impl Rendering<'_> {
    /// 書き出すところと、ファイルの大きさ (バイト)。鳴り終わるまで書くなら、いちばん長くて。
    pub(crate) fn size(&self, project: &Project) -> Result<(Extent, u64), RenderError> {
        if self.stems && !stems::is_folder_name(self.out) {
            return Err(RenderError::StemsNeedFolder {
                path: self.out.to_owned(),
            });
        }
        if !EXPORT_RATES.contains(&self.sample_rate) {
            return Err(RenderError::SampleRate);
        }
        let is_out = |target: Option<f64>| target.is_some_and(|own| !TARGETS.contains(&own));
        if is_out(self.aim.peak) {
            return Err(RenderError::Peak);
        }
        if is_out(self.aim.lufs) {
            return Err(RenderError::Lufs);
        }
        if is_out(self.aim.true_peak) {
            return Err(RenderError::TruePeak);
        }
        if self.dither && matches!(self.format, Format::F32) {
            return Err(RenderError::FloatDither);
        }
        let extent = self.span.extent(project, self.sample_rate, self.tail)?;
        let frames = extent.most();
        #[expect(clippy::cast_precision_loss, reason = "エラーの文に書く秒数")]
        let seconds = |frames: u64| frames as f64 / f64::from(self.sample_rate);
        let bytes = self.format.file_bytes(CHANNELS, frames as u64);
        let bytes = bytes.map_err(|_| RenderError::TooLong {
            seconds: seconds(frames as u64),
            most: seconds(self.format.most_frames(CHANNELS)),
        })?;
        Ok((extent, bytes))
    }

    /// エンジンへの頼み方。
    pub(crate) const fn export<'a>(&self, samples: &'a Samples) -> Export<'a> {
        Export {
            click: self.click,
            samples,
            play: self.span.play(),
            stems: self.stems,
        }
    }

    /// `project` を鳴らして、書き出す。`source` は、`project` を読んだファイル (あれば)。そこには書き出さない。
    /// `before` は、頼まれたときに、書き出す先にあったもの。
    ///
    /// # Errors
    ///
    /// 長さ・レートが範囲の外のとき、書けないとき。書きかけは残らない。
    pub fn write(
        &self,
        files: impl Files,
        (project, source): (&Project, Option<&Path>),
        runtime: &Runtime,
        sounds: &Gathered,
        (progress, before): (&Arc<Progress>, Before),
    ) -> Result<Rendered, RenderError> {
        if self.stems {
            // 何もないところにだけ書くので、`source` も `before` も見なくてよい。
            return stems::write(self, files, (project, runtime, sounds), progress);
        }
        let (extent, bytes) = self.size(project)?;
        let file = aoto_file::Export::begin(files, self.out, source, bytes)?;
        // 手前を鳴らして捨てるのにも、書くのと同じだけかかる。
        let each = self.format.frame_bytes(CHANNELS);
        let ahead = |frames: usize| each.saturating_mul(frames as u64);
        let file = file.over(before)?;
        let first = ahead(level::measured_frames(self, &extent));
        let before = first.saturating_add(ahead(extent.from));
        let file = file.watched_by(Arc::clone(progress), bytes, before);
        let sound = (project, runtime, sounds);
        let gain = level::measure(self, sound, extent, progress, ahead)?;
        let mut take = Take::new(file, self, &extent, gain, self.dither.then_some(0))?;
        let export = self.export(sounds.samples());
        let write = |piece: Piece<'_>| match piece {
            Piece::Passed(_) if progress.is_cancelled() => {
                Err(RenderError::File(ExportError::Cancelled))
            }
            Piece::Passed(frames) => {
                progress.advance(ahead(frames));
                Ok(())
            }
            Piece::Stem { .. } => Ok(()),
            Piece::Heard(samples) => take.write(samples),
        };
        let what = (self.sample_rate, extent);
        sounds.render((project, runtime), what, export, write)?;
        let (file, mix) = take.finish()?;
        file.finish()?;
        Ok(Rendered {
            mix,
            gain_db: gain.map(level::Gain::db),
            short_lu: gain.and_then(level::Gain::short_lu),
            stems: Vec::new(),
        })
    }
}

/// 書き出しを進める先。アプリ本体が、専用のスレッドを 1 つ持ってつなぐ ([`App::with_exporter`])。
///
/// 受け取った仕事を [`Exporting::run`] し、返ったものを、同じ `App` の [`App::execute`] に渡す。
/// [`Exporter::start`] は `execute` の中から呼ばれるので、待たず、`App` に戻らない。
pub trait Exporter: Send {
    /// 仕事を渡す。
    ///
    /// # Errors
    ///
    /// 渡せないとき (スレッドがもうない) は、その理由。仕事は始まらなかったことになる。
    fn start(&mut self, export: Exporting) -> Result<(), String>;
}

/// 進める側 (もう片方の口) に渡すだけ ([`crate::Worker`] と同じ)。
impl Exporter for Sender<Exporting> {
    fn start(&mut self, export: Exporting) -> Result<(), String> {
        self.send(export).map_err(|error| error.to_string())
    }
}

/// 鳴らす音の出どころ。
pub(crate) enum Sounds {
    /// アプリがもう読んであるもの。
    Lent(Samples, Vec<SampleState>),
    /// 読んでいないものがある (か、読まないアプリ)。このフォルダを探して、この上限 (バイト) で読み直す。
    Folder(AssetsOf, u64),
}

/// 始まった書き出しの、長い部分。頼まれたときの写しだけを持つので、あとの編集では変わらない。
#[must_use = "run して、返ったものを App::execute に渡すまで、次の書き出しは始まらない"]
pub struct Exporting {
    id: JobId,
    files: Disk,
    progress: Arc<Progress>,
    order: ExportOrder,
    project: Project,
    source: Option<PathBuf>,
    runtime: Runtime,
    sounds: Sounds,
    before: Before,
}

/// 終わった書き出し。
#[must_use = "App::execute に渡すまで、次の書き出しは始まらない"]
pub struct Exported {
    id: JobId,
    outcome: Result<Box<ExportReport>, Error>,
}

impl Exported {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }
}

const fn wav(format: ExportFormat) -> Format {
    match format {
        ExportFormat::F32 => Format::F32,
        ExportFormat::I24 => Format::I24,
        ExportFormat::I16 => Format::I16,
    }
}

const fn span(what: &ExportWhat) -> Span {
    match *what {
        ExportWhat::Playing { bars } | ExportWhat::Launched { bars, .. } => Span::Launched { bars },
        ExportWhat::Song { from, to } => Span::Song { from, to },
    }
}

impl Sounds {
    /// `project` の音をそろえる。返るものは、鳴らし終わるまで持つ。`job` がやめられたら、そろえるのもやめる。
    pub(crate) fn ready(
        self,
        files: &(impl Files + ?Sized),
        project: &Project,
        job: &Arc<Progress>,
    ) -> Gathered {
        match self {
            Self::Lent(samples, states) => Gathered::lent(samples, states),
            Self::Folder(place, budget) => {
                let folder = place.find(files).ok().map(|folder| folder.path());
                gather_until(project, folder.as_deref(), budget, job)
            }
        }
    }
}

impl Exporting {
    /// どの仕事か。
    #[must_use]
    pub fn job(&self) -> JobId {
        self.id
    }

    /// 鳴らして書く。長くかかる。`App` には触らない。中で panic しても、失敗した仕事として返る。
    pub fn run(self) -> Exported {
        let id = self.id;
        let outcome = catch_unwind(AssertUnwindSafe(|| self.write()));
        let outcome = outcome.unwrap_or(Err(Error::JobBroke));
        Exported {
            id,
            outcome: outcome.map(Box::new),
        }
    }

    fn write(self) -> Result<ExportReport, Error> {
        let sounds = self
            .sounds
            .ready(&self.files, &self.project, &self.progress);
        let rendering = Rendering {
            out: &self.order.out,
            span: span(&self.order.what),
            tail: self.order.tail,
            click: self.order.click,
            sample_rate: self.order.sample_rate,
            format: wav(self.order.format),
            stems: self.order.stems,
            aim: aim(&self.order),
            dither: self.order.dither,
        };
        let from = (&self.project, self.source.as_deref());
        let done = rendering.write(
            self.files,
            from,
            &self.runtime,
            &sounds,
            (&self.progress, self.before),
        );
        let done = done.map_err(|error| match error {
            // 書いている途中でやめれば、書けなかったことになる。
            _ if self.progress.is_cancelled() => Error::Cancelled {
                why: Stopped::Asked,
            },
            error => error.into(),
        })?;
        // 起動したクリップを、余韻なしで小節の長さに切るのは、並べて回すためなので、知らせない。
        let whole =
            matches!(self.order.what, ExportWhat::Song { .. }) || !self.order.tail.is_none();
        let Measured {
            stats,
            loudness,
            cut_off_db,
        } = done.mix;
        Ok(ExportReport {
            frames: stats.frames as u64,
            seconds: stats.seconds,
            peak_db: stats.peak_db,
            rms_db: stats.rms_db,
            samples_over_0db: stats.samples_over_0db as u64,
            lufs: loudness.lufs,
            loudness_range: loudness.range_lu,
            true_peak_db: loudness.true_peak_db,
            gain_db: done.gain_db,
            short_lu: done.short_lu,
            cut_off_db: cut_off_db.filter(|_| whole),
            samples: sounds.states().to_vec(),
            stems: (self.order.stems).then(|| stems::report(&self.project, done.stems, whole)),
        })
    }
}

impl App {
    /// 書き出しを `exporter` に任せる ([`Exporter`])。任せる先のないアプリは、依頼の中で続けて書き出す。
    #[must_use]
    pub fn with_exporter(mut self, mut exporter: impl Exporter + 'static) -> Self {
        self.exports
            .start_with(move |export| exporter.start(export));
        self
    }

    /// 進んでいる書き出し。
    #[must_use]
    pub fn export(&self) -> Option<Job> {
        self.exports.newest()
    }

    /// 書き出しのスレッドが動いているか。やめたあと、書きかけを消し終えるまでも。
    #[must_use]
    pub const fn is_exporting(&self) -> bool {
        self.exports.is_busy()
    }

    /// 何を鳴らすか。
    fn heard_by(&self, order: &ExportOrder) -> Result<Runtime, Error> {
        let session = self.document.session();
        let runtime = match &order.what {
            ExportWhat::Playing { .. } => {
                let heard = self.sound.playhead(&self.document);
                let runtime = heard.map(|heard| session.runtime_as_of(&heard.launches));
                let runtime = runtime.as_ref().unwrap_or(session.runtime()).outcomes();
                if runtime.requests().is_empty() {
                    return Err(RenderError::NothingLaunched.into());
                }
                runtime
            }
            ExportWhat::Launched { scene, clips, .. } => {
                let clips = clips.iter().map(|clip| Launch::Clip {
                    track: clip.track,
                    scene: clip.scene,
                });
                let launches: Vec<Launch> =
                    scene.map(Launch::Scene).into_iter().chain(clips).collect();
                Runtime::launching(session.project(), &launches)?
            }
            // 曲は、起動したものを見ない。
            ExportWhat::Song { .. } => Runtime::default(),
        };
        Ok(match order.seed {
            Some(seed) => runtime.with_follow_seed(seed),
            None => runtime,
        })
    }

    /// `project` (いまの文書のものか、その写し) を鳴らす音の出どころ。
    pub(crate) fn sounds_of(&self, project: &Project) -> Sounds {
        let states = self.library.states(project, self.document.samples());
        let is_ready = |own: &SampleState| own.state == SampleStatus::Ready;
        if !states.is_empty() && states.iter().all(is_ready) {
            return Sounds::Lent(self.document.samples().clone(), states);
        }
        Sounds::Folder(self.assets_of(), self.library.budget())
    }

    /// 書き出しを始める。長さと形は、始める前に確かめる。
    pub(crate) fn start_export(
        &mut self,
        request: &Request,
        order: &ExportOrder,
        found: Option<Found>,
    ) -> Result<Begun, Error> {
        if let Some(running) = self.export() {
            return Err(Error::ExportRunning { job: running.id });
        }
        let project = self.document.session().project();
        let rendering = Rendering {
            out: &order.out,
            span: span(&order.what),
            tail: order.tail,
            click: order.click,
            sample_rate: order.sample_rate,
            format: wav(order.format),
            stems: order.stems,
            aim: aim(order),
            dither: order.dither,
        };
        rendering.size(project)?;
        let aim = self.aimed(&order.out, found)?;
        aim.checked?;
        let sounds = self.sounds_of(project);
        let id = self.jobs.name();
        let progress = Arc::new(Progress::default());
        let export = Exporting {
            id,
            files: Arc::clone(&self.files),
            progress: Arc::clone(&progress),
            order: order.clone(),
            project: project.clone(),
            source: self.document.path().map(Path::to_owned),
            runtime: self.heard_by(order)?,
            sounds,
            before: aim.before,
        };
        if !self.exports.has_thread() {
            self.jobs.named(id);
            return Ok(Begun::Done(Box::new(exported(export.run().outcome?))));
        }
        self.exports.push(Asked {
            id,
            kind: JobKind::Export,
            request: request.clone(),
            progress,
            held: Some(export),
        })?;
        self.jobs.named(id);
        Ok(Begun::Started(id))
    }

    /// 書き出しが終わった。
    pub(crate) fn exported(&mut self, done: Exported) -> Result<View, Error> {
        let Exported { id, outcome } = done;
        let asked = self.exports.returned(&mut self.jobs, id)?;
        let name = (id, asked.kind, asked.progress);
        self.beside_done(Line::Exports, &asked.request, name, outcome.map(exported))
    }
}

fn exported(report: Box<ExportReport>) -> AssetWork {
    AssetWork {
        exported: Some(report),
        ..AssetWork::default()
    }
}
