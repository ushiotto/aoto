//! スライス: オーディオクリップの音を切れ目で分け、ドラムのパッドと、もとと同じに鳴らすノートにする ([`aoto_ipc::Request::ClipSlice`])。
//!
//! 音声ファイルは作らない: どのパッドも同じアセットの、違う区間 (`smp_start` と `smp_end`) を鳴らす。確定は、いまあるコマンドを並べた
//! 1 つの編集で、長い準備はないので、仕事にもしない。打音の頭は、読み込んだときに見つけてあるもの ([`aoto_pcm::Pcm::onsets`])。
//!
//! ノートは、切れ目のフレームを含む tick に置く (切り捨て)。イベントは、その拍を含むフレームで鳴るので、スライスは、切れ目のフレームより
//! 遅れない。だから、隣のスライスへの引き継ぎ (`aoto_engine` の「隣どうしのスライス」) がつながり、もとのテンポでは、もとの音に戻る。

use std::collections::BTreeSet;

use aoto_core::{
    AssetId, AssetSource, AudioClip, AudioSpans, Beats, Bpm, Clip, ClipContent, ClipParam, ClipRef,
    Command, CommandError, NewNote, ParamHome, ParamId, ParamValue, Project, SampleFrame,
    SampleRate, SamplerSettings, SceneId, SceneRef, Session, TempoClock, Track, TrackId, TrackRef,
    MAX_NOTES_PER_CLIP, MAX_PADS_PER_TRACK, TICKS_PER_BEAT,
};
use aoto_engine::voices::{Regions, EDGE_SECONDS};
use aoto_ipc::{SliceBy, SliceCut, SliceOrder, SliceReport};

use crate::Error;

/// 最初のスライスのノート番号 (C1)。次から 1 つずつ上がる。
const FIRST_NOTE: u8 = 36;
/// 鳴り始め・折り返し・終わりから、これより近い打音の頭では切らない (秒の逆数。10 ms)。
const CRUMBS_PER_SECOND: u32 = 100;
/// 切る格子の間隔の下限 (拍)。
const FINEST_GRID: f64 = 1.0 / 64.0;
/// 小数で求めた tick が、整数からこれより近ければ、計算の丸めとみなす。
const ROUNDING: f64 = 1e-5;

/// スライスを断る理由。どれも、何も変えていない。
#[derive(Debug, thiserror::Error)]
pub enum SliceError {
    #[error("the clip plays notes: only an audio clip can be sliced")]
    NoSound,
    #[error(
        "the sound of the clip is not loaded, so its hits are not known. Without --live no sound is ever loaded: \
         slice it in the running app (`aoto --live clip-slice`), or say where to cut (--grid or --at)"
    )]
    NotLoaded,
    #[error("the region of the clip lies outside its sound, so there is nothing to slice")]
    Silent,
    #[error("no hits were found in the part the clip plays. Say where to cut (--grid or --at)")]
    NoHits,
    #[error(
        "that makes {found} slices, and a track holds at most {MAX_PADS_PER_TRACK} pads. \
         Use a wider --grid, fewer --at, or a shorter region of the clip (clip-set-region)"
    )]
    TooMany { found: usize },
    #[error("there is no frame to cut at: write at least one (--at)")]
    NoFrames,
    #[error("the grid must be {FINEST_GRID} beats or more, found {found}")]
    Grid { found: f64 },
    #[error("the clip plays frames {start} to {end}, so it cannot be cut at frame {found}")]
    Outside { found: u64, start: u64, end: u64 },
    #[error(
        "the clip has a {param} of {found} ms, and slices have no place for it. \
         Set it to 0 (clip-set-sound) and slice again"
    )]
    Fades { param: ClipParam, found: f32 },
    #[error("the loop is so short that the clip would need more than {MAX_NOTES_PER_CLIP} notes")]
    TooManyNotes,
    #[error(
        "the sound is so long that a pad cannot start or end exactly at frame {frame}. \
         Cut a shorter file, or move the cut"
    )]
    Inexact { frame: u64 },
}

/// 切れ目の決まったクリップ。
pub(crate) struct Slicing {
    track: TrackId,
    scene: SceneId,
    muted: bool,
    /// 切れるところ。
    room: std::ops::Range<u64>,
    cuts: Vec<SliceCut>,
    commands: Vec<Command>,
}

/// 1 枚のスライス。
#[derive(Debug, Clone, Copy)]
struct Slice {
    start: u64,
    end: u64,
    note: u8,
}

/// 音の中の進み方。
enum Pace<'a> {
    Warped(&'a aoto_core::Warp),
    /// もとの速さの `speed` 倍で読む。時計は、ファイルのレートで数える。
    Steady {
        clock: TempoClock,
        speed: f64,
        beats_per_frame: f64,
    },
}

#[expect(
    clippy::cast_precision_loss,
    reason = "アセットのフレーム数は 2^53 よりずっと小さい"
)]
const fn real(frames: u64) -> f64 {
    frames as f64
}

/// 正の小数を、整数に切り捨てる。ほとんど整数なら、その整数。
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "0 以上に寄せてあり、大きすぎる値は端に止まる"
)]
fn floor(value: f64) -> u64 {
    let near = value.round();
    let whole = if (value - near).abs() < ROUNDING {
        near
    } else {
        value.floor()
    };
    whole.max(0.0) as u64
}

/// 切り上げ。ほとんど整数なら、その整数。
fn ceil(value: f64) -> u64 {
    let whole = floor(value);
    whole + u64::from(value - real(whole) >= ROUNDING)
}

/// 高さで決まる、読む速さ。
fn speed_of(audio: &AudioClip) -> f64 {
    let semitones = f64::from(audio.transpose) + f64::from(audio.fine) / 100.0;
    (semitones / 12.0).exp2()
}

fn ticks(beats: f64) -> u64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "TICKS_PER_BEAT は 2^53 より小さい"
    )]
    let per_beat = TICKS_PER_BEAT as f64;
    floor(beats * per_beat)
}

impl<'a> Pace<'a> {
    fn of(audio: &'a AudioClip, source: &AssetSource, tempo: f64) -> Self {
        if let Some(warp) = audio.warped() {
            return Self::Warped(warp);
        }
        let speed = speed_of(audio);
        let bpm = Bpm::clamped(tempo);
        let rate = SampleRate::clamped(source.sample_rate);
        Self::Steady {
            clock: TempoClock::constant(bpm, rate),
            speed,
            beats_per_frame: bpm.get() / 60.0 / f64::from(source.sample_rate) / speed,
        }
    }

    /// `from` から `to` まで進む拍数 (`to` が手前なら負)。
    fn beats(&self, from: u64, to: u64) -> f64 {
        match self {
            Self::Warped(warp) => warp.beat_at(real(to)) - warp.beat_at(real(from)),
            Self::Steady {
                beats_per_frame, ..
            } => (real(to) - real(from)) * beats_per_frame,
        }
    }

    /// `from` から `beats` 拍進んだところを過ぎない、最初のフレーム。
    fn frame(&self, from: u64, beats: f64) -> u64 {
        ceil(match self {
            Self::Warped(warp) => warp.frame_at(warp.beat_at(real(from)) + beats),
            Self::Steady {
                beats_per_frame, ..
            } => real(from) + beats / beats_per_frame,
        })
    }

    /// クリップの頭から、`spans` を `turns` 周したあとの `frame` までの tick (切り捨て)。`turns` が 0 なら、鳴り始めからの 1 度め。
    fn ticks(&self, spans: &AudioSpans, turns: u64, frame: u64) -> u64 {
        let looped = spans.repeated.filter(|_| turns > 0);
        let Some(looped) = looped else {
            return self.ticks_of(frame - spans.start, || self.beats(spans.start, frame));
        };
        let (first, period) = (looped.end - spans.start, looped.end - looped.start);
        let played = first + (turns - 1) * period + (frame - looped.start);
        self.ticks_of(played, || {
            self.beats(spans.start, looped.end)
                + real(turns - 1) * self.beats(looped.start, looped.end)
                + self.beats(looped.start, frame)
        })
    }

    /// もとの速さなら、エンジンと同じ整数の計算で。
    fn ticks_of(&self, played: u64, beats: impl FnOnce() -> f64) -> u64 {
        match self {
            Self::Steady { clock, speed, .. } if speed.to_bits() == 1.0_f64.to_bits() => {
                clock.position_at(SampleFrame::new(played)).beats().ticks()
            }
            _ => ticks(beats()),
        }
    }
}

/// `spans` の中の切れ目 (増える順。鳴り始めと、折り返す先を含む)。
fn cuts(
    by: &SliceBy,
    spans: &AudioSpans,
    pace: &Pace<'_>,
    rate: u32,
    hits: Option<&[u32]>,
) -> Result<BTreeSet<u64>, SliceError> {
    let back = spans.repeated.map(|own| own.start);
    let start = back.map_or(spans.start, |back| back.min(spans.start));
    let end = spans.repeated.map_or(spans.region.end, |own| own.end);
    let mut all: BTreeSet<u64> = [spans.start].into_iter().chain(back).collect();
    match by {
        SliceBy::Hits => {
            let crumb = u64::from(rate / CRUMBS_PER_SECOND);
            let edges: Vec<u64> = all.iter().copied().chain([end]).collect();
            let found = hits.ok_or(SliceError::NotLoaded)?.iter();
            let found = found.map(|hit| u64::from(*hit));
            let found = found.filter(|hit| {
                (start..end).contains(hit) && edges.iter().all(|edge| edge.abs_diff(*hit) >= crumb)
            });
            let before = all.len();
            all.extend(found);
            if all.len() == before {
                return Err(SliceError::NoHits);
            }
        }
        SliceBy::Grid { beats } => {
            if !beats.is_finite() || *beats < FINEST_GRID {
                return Err(SliceError::Grid { found: *beats });
            }
            let first = (pace.beats(spans.start, start) / beats).ceil();
            let lines = (0..=MAX_LINES).map(|line| first + f64::from(line));
            let lines = lines.map(|line| pace.frame(spans.start, line * beats));
            all.extend(
                lines
                    .take_while(|frame| *frame < end)
                    .filter(|it| *it >= start),
            );
        }
        SliceBy::At { frames } => {
            if frames.is_empty() {
                return Err(SliceError::NoFrames);
            }
            let out = frames.iter().find(|frame| !(start..end).contains(frame));
            if let Some(&found) = out {
                return Err(SliceError::Outside { found, start, end });
            }
            all.extend(frames);
        }
    }
    Ok(all)
}

/// 格子の線を、これより先は数えない。
const MAX_LINES: u32 = 100_000;

/// 鳴る順に、切れ目のフレームと、その始まり・終わりの tick。クリップの終わりから先は、入れない。
fn played(
    cuts: &BTreeSet<u64>,
    spans: &AudioSpans,
    pace: &Pace<'_>,
    length: u64,
) -> Result<Vec<(u64, u64, u64)>, SliceError> {
    let end = spans.repeated.map_or(spans.region.end, |own| own.end);
    let mut all = Vec::new();
    let (mut turns, mut frame) = (0, spans.start);
    loop {
        let next = cuts.range(frame + 1..).next().copied().unwrap_or(end);
        let from = pace.ticks(spans, turns, frame);
        if from >= length {
            return Ok(all);
        }
        let to = pace.ticks(spans, turns, next).min(length);
        // 1 tick に満たないノートは置けない (いちばん高いレートでも、1 フレームは 1 tick より長い)。
        all.push((frame, from, to.max(from + 1)));
        // 1 周めは、数えきる: 多すぎるのが、くり返しではなく切れ目なら、その数を言う。
        if turns > 0 && all.len() > MAX_NOTES_PER_CLIP {
            let heard: BTreeSet<u64> = all.iter().map(|(frame, ..)| *frame).collect();
            let found = heard.len();
            return Err(if found > MOST_SHOWN {
                SliceError::TooMany { found }
            } else {
                SliceError::TooManyNotes
            });
        }
        frame = next;
        if next == end {
            let Some(looped) = spans.repeated else {
                return Ok(all);
            };
            (turns, frame) = (turns + 1, looped.start);
        }
    }
}

/// 音の長さ `frames` の中の `frame` を指す、パッドの値。
fn fraction(frame: u64, frames: u64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "0 から 1 まで。同じフレームに戻ることは、呼ぶ側が確かめる"
    )]
    let place = (real(frame) / real(frames)) as f32;
    place
}

/// 半音 `transpose` と `fine` セントを、パッドの基準の音と微調整に。
fn tuned(audio: &AudioClip) -> (f32, f32) {
    let whole = audio.transpose.round();
    let fine = audio.fine + (audio.transpose - whole) * 100.0;
    let over = if fine.abs() > 100.0 {
        fine.signum()
    } else {
        0.0
    };
    (whole + over, fine - over * 100.0)
}

impl Slicing {
    /// 頼まれたことを、いまのプロジェクトで決める。`hits` は、読み込んである音の打音の頭。
    pub(crate) fn of<'s>(
        session: &Session,
        order: &SliceOrder,
        hits: impl FnOnce(&AssetSource) -> Option<&'s [u32]>,
    ) -> Result<Self, Error> {
        let project = session.project();
        let (track, clip) = project.clip(order.track, ClipRef::from(order.scene))?;
        let scene = project.scene_id(order.scene)?;
        let ClipContent::Audio(audio) = &clip.content else {
            return Err(SliceError::NoSound.into());
        };
        for param in [ClipParam::FadeInMs, ClipParam::FadeOutMs] {
            let found = audio.get(param);
            if found > 0.0 {
                return Err(SliceError::Fades { param, found }.into());
            }
        }
        let source = &project.asset(audio.asset.into())?.source;
        let spans = audio.spans(source.frames).ok_or(SliceError::Silent)?;
        let pace = Pace::of(audio, source, project.tempo);
        let by = &order.by;
        let hits = matches!(by, SliceBy::Hits).then(|| hits(source)).flatten();
        let cuts = cuts(by, &spans, &pace, source.sample_rate, hits)?;
        let length = Beats::from_f64(clip.length_beats).unwrap_or_default();
        let played = played(&cuts, &spans, &pace, length.ticks())?;
        let heard: BTreeSet<u64> = played.iter().map(|(frame, ..)| *frame).collect();
        let is_answer = order.dry_run && heard.len() > MAX_PADS_PER_TRACK;
        if heard.len()
            > if order.dry_run {
                MOST_SHOWN
            } else {
                MAX_PADS_PER_TRACK
            }
        {
            return Err(SliceError::TooMany { found: heard.len() }.into());
        }
        let own = Self {
            track: track.id,
            scene,
            muted: track.strip.muted,
            room: room(&spans, &pace, length.ticks(), clip.length_beats),
            cuts: marked(&heard, &spans),
            commands: Vec::new(),
        };
        if is_answer {
            // このままでは切れない。どこを消せばよいかを、見て決めるための答え。
            return Ok(own);
        }
        let slices = slices(&cuts, &spans, heard, (audio, source))?;
        let commands = commands(
            project,
            (track, scene),
            (clip, audio),
            &slices,
            &played,
            source,
        );
        let own = Self { commands, ..own };
        own.rehearse(session)?;
        Ok(own)
    }

    /// 文書の写しに当ててみる。通らないなら、その理由。
    fn rehearse(&self, session: &Session) -> Result<(), Error> {
        let done = session
            .without_history()
            .transact(&self.commands, None, None);
        done.map_err(|error| match error {
            // 並びは、頼んだ人の書いたものではない。
            CommandError::InBatch { source, .. } => *source,
            other => other,
        })?;
        Ok(())
    }

    pub(crate) fn commands(&self) -> Vec<Command> {
        self.commands.clone()
    }

    /// 結果。`project` は、確定した曲。切れ目を尋ねられただけなら `None`。
    pub(crate) fn report(&self, project: Option<&Project>) -> SliceReport {
        let last = project.and_then(|project| project.tracks.last());
        SliceReport {
            track: last.map(|own| own.id).filter(|id| *id != self.track),
            scene: self.scene,
            start: self.room.start,
            end: self.room.end,
            cuts: self.cuts.clone(),
            doubled: !self.muted,
        }
    }
}

/// 尋ねただけのときに、答える切れ目の数の上限。
const MOST_SHOWN: usize = 1_024;

/// 切れるところ。クリップが音より先に終わるなら、そこまで。
fn room(spans: &AudioSpans, pace: &Pace<'_>, length: u64, beats: f64) -> std::ops::Range<u64> {
    let back = spans.repeated.map_or(spans.start, |own| own.start);
    let end = spans.repeated.map_or(spans.region.end, |own| own.end);
    let stop = if pace.ticks(spans, 0, end) > length {
        end.min(pace.frame(spans.start, beats))
    } else {
        end
    };
    back.min(spans.start)..stop
}

/// 鳴る切れ目 `heard` と、そのパッド。
fn marked(heard: &BTreeSet<u64>, spans: &AudioSpans) -> Vec<SliceCut> {
    let back = spans.repeated.map(|own| own.start);
    let notes = (FIRST_NOTE..).take(MAX_PADS_PER_TRACK).map(Some);
    let notes = notes.chain(std::iter::repeat(None));
    let marks = heard.iter().zip(notes).map(|(&frame, note)| SliceCut {
        frame,
        note,
        fixed: frame == spans.start || Some(frame) == back,
    });
    marks.collect()
}

/// 鳴る切れ目ごとの、スライス。
fn slices(
    cuts: &BTreeSet<u64>,
    spans: &AudioSpans,
    heard: BTreeSet<u64>,
    (audio, source): (&AudioClip, &AssetSource),
) -> Result<Vec<Slice>, SliceError> {
    let last = spans.repeated.map_or(spans.region.end, |own| own.end);
    let edge = ceil(EDGE_SECONDS * f64::from(source.sample_rate) * speed_of(audio));
    let is_heard = heard.clone();
    let slices = heard.into_iter().zip(FIRST_NOTE..).map(|(start, note)| {
        let end = match cuts.range(start + 1..).next() {
            // 次のスライスは、クリップの終わりより先。終わりのフェードが、クリップの中に入らないようにする。
            Some(next) if !is_heard.contains(next) => last.min(next + edge),
            Some(next) => *next,
            None => last,
        };
        let settings = SamplerSettings {
            smp_start: fraction(start, source.frames),
            smp_end: fraction(end, source.frames),
            ..SamplerSettings::initial()
        };
        let rate = SampleRate::clamped(source.sample_rate);
        let region = Regions::of(&settings, source.frames, rate);
        match region {
            Some(region) if region.start == start && region.end == end => {
                Ok(Slice { start, end, note })
            }
            Some(region) if region.start == start => Err(SliceError::Inexact { frame: end }),
            _ => Err(SliceError::Inexact { frame: start }),
        }
    });
    slices.collect()
}

fn commands(
    project: &Project,
    (from, scene): (&Track, SceneId),
    (clip, audio): (&Clip, &AudioClip),
    slices: &[Slice],
    played: &[(u64, u64, u64)],
    source: &AssetSource,
) -> Vec<Command> {
    let track = TrackRef::from(project.tracks.len() + 1);
    let scene = SceneRef::from(scene);
    let asset: AssetId = audio.asset;
    let mut all = vec![
        Command::TrackAdd {
            name: format!("{} (sliced)", from.name),
        },
        Command::ClipSet {
            track,
            scene,
            name: clip.name.clone(),
        },
        Command::ClipSetLength {
            track,
            scene: scene.into(),
            beats: clip.length_beats,
        },
        Command::ClipSetLaunchMode {
            track,
            scene: scene.into(),
            mode: clip.launch.mode,
        },
        Command::ClipSetLaunchQuantize {
            track,
            scene: scene.into(),
            quantize: clip.launch.quantize,
        },
    ];
    let (up, fine) = tuned(audio);
    for (index, slice) in slices.iter().enumerate() {
        all.push(Command::PadAdd {
            track,
            note: slice.note,
            asset: Some(asset.into()),
            name: None,
            low: None,
            high: None,
        });
        let values = [
            (ParamId::SmpEnd, fraction(slice.end, source.frames)),
            (ParamId::SmpStart, fraction(slice.start, source.frames)),
            (ParamId::PadChoke, 1.0),
            (ParamId::SmpRoot, 60.0 - up),
            (ParamId::SmpFine, fine),
            (ParamId::SmpGainDb, audio.gain_db),
        ];
        all.extend(values.map(|(param, value)| Command::DeviceSetParam {
            track: track.into(),
            device: ParamHome::Pad {
                pad: (index + 1).into(),
            },
            param,
            value: ParamValue::Number(value),
        }));
    }
    let notes = played.iter().filter_map(|&(frame, from, to)| {
        let slice = slices.iter().find(|own| own.start == frame)?;
        Some(NewNote {
            pitch: slice.note,
            start: Beats::from_ticks(from).to_f64(),
            length: Beats::from_ticks(to - from).to_f64(),
            velocity: 127,
        })
    });
    all.push(Command::NotesAdd {
        track,
        scene: scene.into(),
        notes: notes.collect(),
    });
    all
}
