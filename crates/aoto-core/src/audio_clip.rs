//! オーディオクリップの中身 ([`AudioClip`]): アセットの、どこを、どう鳴らすか。
//!
//! # 長さは拍、音は自分の速さ
//!
//! クリップの長さ ([`crate::Clip::length_beats`]) は、ノートのクリップと同じで、拍で数える。クリップは、その長さごとに頭へ戻り、
//! 戻るたびに、音は [`AudioClip::start`] から鳴り直す。音そのものは、いつも自分の速さ (高さを変えていなければ、録音したとおり) で進む:
//!
//! - **テンポを変えると**、クリップの頭が来る間隔だけが変わり、音の高さも速さも変わらない。鳴っている音は、途切れずに続く。
//! - **音がクリップより短ければ**、鳴り終わったあと、次に頭へ戻るまで無音。**長ければ**、クリップの終わりで切れて、頭から鳴り直す。
//! - **ループ** ([`AudioClip::looping`]) を入れると、音はループの終わりから頭へ折り返して、クリップの終わりまで鳴り続ける。
//!   折り返す間隔は音の長さで決まり、拍とは合わない (合わせるのはワープ)。
//!
//! ワープ ([`AudioClip::warp`]) を入れると、音もテンポに合わせて進む ([`crate::warp`])。高さは [`AudioClip::transpose`] だけが決め、長さは変えない。
//!
//! # 区間は、書いたまま持つ
//!
//! 区間・ループ・始まりは、どれもファイルのフレーム番号で、互いに独立して持つ。片方を動かしても、もう片方は書き換えない
//! (区間を縮めてから戻せば、ループも元どおり)。食い違うときに何が鳴るかは [`AudioClip::spans`] だけが決める。

use serde::{Deserialize, Serialize};

use crate::assets::MAX_ASSET_BYTES;
use crate::command::CommandError;
use crate::ids::{AssetId, ClipId};
use crate::parameters::{Scaling, Unit};
use crate::project::{ClipContent, Project, SameBits, Track, MAX_CLIP_BEATS};
use crate::warp::Warp;
use crate::AssetSource;

/// 区間の端に書けるフレーム番号の上限 (いちばん大きいアセットに入る、いちばん多いフレーム)。
pub const MAX_ASSET_FRAMES: u64 = MAX_ASSET_BYTES / 2;

/// 整数の拍とみなす、ずれの幅 (拍)。
const NEARLY_WHOLE_BEATS: f64 = 0.02;

/// ファイルの中の範囲 (`start` 以上 `end` 未満のフレーム)。空ではない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct FrameSpan {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub end: u64,
}

impl FrameSpan {
    /// 重なるところ。なければ `None`。
    #[must_use]
    pub fn within(self, other: Self) -> Option<Self> {
        let (start, end) = (self.start.max(other.start), self.end.min(other.end));
        (start < end).then_some(Self { start, end })
    }

    /// `frames` フレームのアセットの中の範囲として書けるか。
    pub(crate) fn check(self, frames: u64) -> Result<(), CommandError> {
        if self.start < self.end && self.end <= frames {
            return Ok(());
        }
        Err(CommandError::InvalidValue(format!(
            "a range of frames must start before it ends and end at {frames} or earlier, but it is {} to {}",
            self.start, self.end
        )))
    }
}

/// オーディオクリップの中身。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct AudioClip {
    pub asset: AssetId,
    /// 鳴らす区間。外の音は、つなぎにも使わない。
    pub region: FrameSpan,
    /// クリップの頭で鳴り始めるフレーム。
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub start: u64,
    /// くり返すか。
    pub looping: bool,
    /// くり返す範囲 (`looping` が偽でも、覚えておく)。
    pub loop_span: FrameSpan,
    /// 音量 (dB)。
    pub gain_db: f32,
    /// 高さ (半音)。ワープを切っていれば、読む速さを変えるので、長さも変わる。
    pub transpose: f32,
    /// 高さの微調整 (セント)。
    pub fine: f32,
    /// 鳴り始めで、音量を 0 から上げる時間。
    pub fade_in_ms: f32,
    /// 区間の終わりで、音量を 0 まで下げる時間。
    pub fade_out_ms: f32,
    /// ループの折り返しで重ねる時間。
    pub loop_fade_ms: f32,
    /// テンポに合わせた伸び縮み。もとのテンポを決めるまで、`None` (JSON にも現れない)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub warp: Option<Warp>,
}

impl PartialEq for AudioClip {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        self.differing(other) == 0 && self.asset == other.asset
    }
}

/// 実際に鳴る範囲 ([`AudioClip::spans`])。`region.start <= start < region.end`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSpans {
    pub region: FrameSpan,
    pub start: u64,
    /// くり返す範囲。`region` の中で、終わりは `start` より後ろ。
    pub repeated: Option<FrameSpan>,
}

impl AudioClip {
    /// `source` の全体を、そのままの速さで 1 度鳴らす。
    #[must_use]
    pub fn whole(asset: AssetId, source: &AssetSource) -> Self {
        let whole = FrameSpan {
            start: 0,
            end: source.frames,
        };
        let default = |param: ClipParam| param.descriptor().default;
        Self {
            asset,
            region: whole,
            start: 0,
            looping: false,
            loop_span: whole,
            gain_db: default(ClipParam::GainDb),
            transpose: default(ClipParam::Transpose),
            fine: default(ClipParam::Fine),
            fade_in_ms: default(ClipParam::FadeInMs),
            fade_out_ms: default(ClipParam::FadeOutMs),
            loop_fade_ms: default(ClipParam::LoopFadeMs),
            warp: None,
        }
    }

    /// `frames` フレームのファイルで、実際に鳴る範囲。区間がファイルの外なら `None` (何も鳴らない)。
    ///
    /// - 区間は、ファイルの中だけ (アセットを短いファイルに差し替えると、はみ出すことがある)。
    /// - 始まりが区間の外なら、区間の頭から。
    /// - ループは、区間の中だけ。始まりがループの終わり以降なら、折り返さずに区間の終わりまで鳴る。
    #[must_use]
    pub fn spans(&self, frames: u64) -> Option<AudioSpans> {
        let region = self.region.within(FrameSpan {
            start: 0,
            end: frames,
        })?;
        let inside = (region.start..region.end).contains(&self.start);
        let start = if inside { self.start } else { region.start };
        let repeated = self.loop_span.within(region);
        Some(AudioSpans {
            region,
            start,
            repeated: repeated.filter(|span| self.looping && start < span.end),
        })
    }

    /// 入れてあるワープ。
    #[must_use]
    pub fn warped(&self) -> Option<&Warp> {
        self.warp.as_ref().filter(|warp| warp.enabled)
    }

    /// 頭から 1 度鳴らしきるのにかかる長さ (拍)。くり返すか、何も鳴らなければ `None`。
    #[must_use]
    pub fn beats(&self, source: &AssetSource, bpm: f64) -> Option<f64> {
        let spans = self.spans(source.frames)?;
        if spans.repeated.is_some() {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "アセットのフレーム数は 2^53 よりずっと小さい"
        )]
        let [start, end] = [spans.start, spans.region.end].map(|frame| frame as f64);
        if let Some(warp) = self.warped() {
            return Some(warp.beat_at(end) - warp.beat_at(start));
        }
        let frames = end - start;
        let semitones = f64::from(self.transpose) + f64::from(self.fine) / 100.0;
        let seconds = frames / f64::from(source.sample_rate) / (semitones / 12.0).exp2();
        Some(seconds * bpm / 60.0)
    }

    #[must_use]
    pub const fn get(&self, param: ClipParam) -> f32 {
        match param {
            ClipParam::GainDb => self.gain_db,
            ClipParam::Transpose => self.transpose,
            ClipParam::Fine => self.fine,
            ClipParam::FadeInMs => self.fade_in_ms,
            ClipParam::FadeOutMs => self.fade_out_ms,
            ClipParam::LoopFadeMs => self.loop_fade_ms,
        }
    }

    pub(crate) fn value_mut(&mut self, param: ClipParam) -> &mut f32 {
        match param {
            ClipParam::GainDb => &mut self.gain_db,
            ClipParam::Transpose => &mut self.transpose,
            ClipParam::Fine => &mut self.fine,
            ClipParam::FadeInMs => &mut self.fade_in_ms,
            ClipParam::FadeOutMs => &mut self.fade_out_ms,
            ClipParam::LoopFadeMs => &mut self.loop_fade_ms,
        }
    }

    /// ヒープに持つ大きさ (バイト)。
    pub(crate) fn heap_bytes(&self) -> usize {
        self.warp.as_ref().map_or(0, Warp::heap_bytes)
    }

    /// 値が、コマンドで作れるものか。アセットの長さとは比べない: 短いファイルに差し替えたあとの区間は、はみ出していてよい
    /// ([`Self::spans`])。
    pub(crate) fn check(&self) -> Result<(), CommandError> {
        self.region.check(MAX_ASSET_FRAMES)?;
        self.loop_span.check(MAX_ASSET_FRAMES)?;
        check_start_frame(self.start, MAX_ASSET_FRAMES)?;
        for param in ClipParam::ALL {
            param.check(self.get(param))?;
        }
        Ok(())
    }

    /// アセットのほかで、違う項目の集まり (1 ビットが 1 つの編集。[`crate::history`] の「ジェスチャー」)。
    pub(crate) fn differing(&self, other: &Self) -> u16 {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            asset: _,
            region,
            start,
            looping,
            loop_span,
            gain_db: _,
            transpose: _,
            fine: _,
            fade_in_ms: _,
            fade_out_ms: _,
            loop_fade_ms: _,
            warp,
        } = self;
        let on = |warp: &Option<Warp>| warp.as_ref().is_some_and(|warp| warp.enabled);
        let map = |warp: &Option<Warp>| {
            let warp = warp.as_ref();
            warp.map(|warp| (warp.mode, warp.markers.clone()))
        };
        let edits = [
            *region != other.region,
            *start != other.start,
            *looping != other.looping,
            *loop_span != other.loop_span,
            on(warp) != on(&other.warp),
            map(warp) != map(&other.warp),
        ];
        let params = ClipParam::ALL.map(|param| !self.get(param).same_bits(&other.get(param)));
        let differs = edits.into_iter().chain(params);
        differs
            .enumerate()
            .fold(0, |bits, (bit, differs)| bits | (u16::from(differs) << bit))
    }
}

pub(crate) fn check_start_frame(start: u64, frames: u64) -> Result<(), CommandError> {
    if start < frames {
        return Ok(());
    }
    Err(CommandError::InvalidValue(format!(
        "the start must be a frame before {frames}, not {start}"
    )))
}

/// `source` を `bpm` で 1 度鳴らしきる長さ (拍)。整数の拍に切り上げる: 拍に合わせて作られたループなら、ちょうどその拍数になる。
/// 音の終わりが切れるのは、次の 2 つ ([`cut_clips`] が言う): 超えた分が [`NEARLY_WHOLE_BEATS`] より短い (1 拍ぶん長くしない) か、
/// クリップの長さの上限 [`MAX_CLIP_BEATS`] より長いか。
pub(crate) fn natural_beats(source: &AssetSource, bpm: f64) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "アセットのフレーム数は 2^53 よりずっと小さい"
    )]
    let seconds = source.frames as f64 / f64::from(source.sample_rate);
    whole_beats(seconds * bpm / 60.0)
}

/// `beats` 拍の音を鳴らしきるクリップの長さ: 整数の拍に切り上げる。はみ出しが [`NEARLY_WHOLE_BEATS`] より短ければ、切り捨てる。
#[must_use]
pub fn whole_beats(beats: f64) -> f64 {
    let whole = if beats - beats.floor() < NEARLY_WHOLE_BEATS {
        beats.floor()
    } else {
        beats.ceil()
    };
    whole.clamp(1.0, MAX_CLIP_BEATS)
}

/// 音が鳴りきる前に、頭へ戻るクリップ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct CutClip {
    pub clip: ClipId,
    /// クリップの長さ (拍)。
    pub length_beats: f64,
    /// 音を鳴らしきるのに要る長さ (拍)。
    pub sound_beats: f64,
}

/// `project` のオーディオクリップのうち、いまのテンポと設定では、音が鳴りきる前に頭へ戻るもの (トラックの順、その中はシーンの順、続いて曲の順)。
#[must_use]
pub fn cut_clips(project: &Project) -> Vec<CutClip> {
    let clips = project.tracks.iter().flat_map(Track::every_clip);
    let cut = clips.filter_map(|clip| {
        let ClipContent::Audio(audio) = &clip.content else {
            return None;
        };
        let asset = project.assets.iter().find(|it| it.id == audio.asset)?;
        let sound_beats = audio.beats(&asset.source, project.tempo)?;
        // 計算の丸めより長く残っているときだけ。
        (sound_beats > clip.length_beats + 1e-6).then_some(CutClip {
            clip: clip.id,
            length_beats: clip.length_beats,
            sound_beats,
        })
    });
    cut.collect()
}

/// オーディオクリップの、数の値の名前。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(
    feature = "cli",
    derive(clap::ValueEnum),
    value(rename_all = "snake_case")
)]
#[serde(rename_all = "snake_case")]
pub enum ClipParam {
    /// 音量 (dB)
    GainDb,
    /// 高さ (半音)。ワープを切っていれば、読む速さを変えるので、長さも変わる
    Transpose,
    /// 高さの微調整 (セント)
    Fine,
    /// 鳴り始めで、音量を 0 から上げる時間 (ms)
    FadeInMs,
    /// 区間の終わりで、音量を 0 まで下げる時間 (ms)
    FadeOutMs,
    /// ループの折り返しで重ねる時間 (ms)
    LoopFadeMs,
}

/// [`ClipParam`] 1 つの決まり。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ClipParamDescriptor {
    pub id: ClipParam,
    /// 画面やヘルプに出す名前。
    pub label: &'static str,
    pub unit: Unit,
    pub min: f32,
    pub max: f32,
    /// 新しいクリップでの値。
    pub default: f32,
    pub scaling: Scaling,
}

/// オーディオクリップの値が通らなかった理由。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[error("{param} must be {allowed}, found {found}")]
pub struct ClipParamError {
    pub param: ClipParam,
    /// 取れる値の説明 ([`ClipParamDescriptor::allowed`])。
    pub allowed: String,
    #[serde(with = "crate::found::single")]
    #[cfg_attr(feature = "ts", ts(as = "crate::found::FoundNumber"))]
    pub found: f32,
}

impl ClipParam {
    pub const ALL: [Self; 6] = [
        Self::GainDb,
        Self::Transpose,
        Self::Fine,
        Self::FadeInMs,
        Self::FadeOutMs,
        Self::LoopFadeMs,
    ];

    /// JSON と CLI での名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::GainDb => "gain_db",
            Self::Transpose => "transpose",
            Self::Fine => "fine",
            Self::FadeInMs => "fade_in_ms",
            Self::FadeOutMs => "fade_out_ms",
            Self::LoopFadeMs => "loop_fade_ms",
        }
    }

    /// 決まり。範囲・単位・既定値の、ただ 1 つの定義。
    #[must_use]
    pub const fn descriptor(self) -> ClipParamDescriptor {
        let (label, unit, min, max, default) = match self {
            Self::GainDb => ("Gain", Unit::Db, -70.0, 24.0, 0.0),
            Self::Transpose => ("Transp", Unit::None, -48.0, 48.0, 0.0),
            Self::Fine => ("Fine", Unit::Cents, -100.0, 100.0, 0.0),
            Self::FadeInMs => ("Fade In", Unit::Ms, 0.0, 1_000.0, 0.0),
            Self::FadeOutMs => ("Fade Out", Unit::Ms, 0.0, 1_000.0, 0.0),
            Self::LoopFadeMs => ("Loop Fade", Unit::Ms, 0.0, 1_000.0, 10.0),
        };
        ClipParamDescriptor {
            id: self,
            label,
            unit,
            min,
            max,
            default,
            scaling: Scaling::Linear,
        }
    }

    /// `value` が、表の範囲に入っているか。
    ///
    /// # Errors
    ///
    /// 範囲の外か、数でない (NaN) とき。
    pub fn check(self, value: f32) -> Result<(), ClipParamError> {
        let descriptor = self.descriptor();
        if (descriptor.min..=descriptor.max).contains(&value) {
            return Ok(());
        }
        Err(ClipParamError {
            param: self,
            allowed: descriptor.allowed(),
            found: value,
        })
    }

    /// コマンドが保存する値: 範囲を確かめ、-0.0 は 0.0 にする ([`crate::ParamDescriptor::canonical`] と同じ理由)。
    pub(crate) fn accept(self, value: f32) -> Result<f32, ClipParamError> {
        self.check(value)?;
        Ok(if value == 0.0 { 0.0 } else { value })
    }
}

impl std::fmt::Display for ClipParam {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl ClipParamDescriptor {
    /// 取れる値の説明 (`between -70 and 24 dB`)。エラーの文と CLI のヘルプが、同じこの文を使う。
    #[must_use]
    pub fn allowed(&self) -> String {
        let Self { min, max, unit, .. } = self;
        format!("between {min} and {max}{}", unit.suffix())
    }
}

/// [`ClipParam`] の表の一覧。`show` とコマンドの結果に `clip_parameters` として入る。
/// 値を持たないのは [`crate::Catalog`] と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClipCatalog;

impl Serialize for ClipCatalog {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(ClipParam::ALL.map(ClipParam::descriptor))
    }
}

impl<'de> Deserialize<'de> for ClipCatalog {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Raw;
    use crate::Identity;

    fn source(frames: u64) -> AssetSource {
        AssetSource {
            name: "loop.wav".to_owned(),
            content: Identity::from_digest(1 << 20, [1; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames,
        }
    }

    fn span(start: u64, end: u64) -> FrameSpan {
        FrameSpan { start, end }
    }

    #[test]
    fn the_natural_length_is_a_whole_number_of_beats_that_holds_the_sound() {
        let beats = |frames| natural_beats(&source(frames), 120.0);
        assert_eq!(beats(1), 1.0, "短くても 1 拍");
        assert_eq!(beats(96_000), 4.0, "ちょうど 4 拍");
        assert_eq!(beats(96_100), 4.0, "わずかに長い書き出し");
        assert_eq!(beats(95_900), 4.0, "わずかに短い書き出し");
        assert_eq!(beats(100_000), 5.0);
        assert_eq!(natural_beats(&source(500_000_000), 999.0), MAX_CLIP_BEATS);
    }

    #[test]
    fn the_length_a_sound_needs_follows_its_pitch_its_region_and_its_loop() {
        let file = source(96_000);
        let mut clip = AudioClip::whole(AssetId::from_raw(1), &file);
        assert_eq!(clip.beats(&file, 120.0), Some(4.0));
        assert_eq!(clip.beats(&file, 60.0), Some(2.0));
        clip.transpose = -12.0;
        assert_eq!(clip.beats(&file, 120.0), Some(8.0));
        clip.start = 48_000;
        assert_eq!(clip.beats(&file, 120.0), Some(4.0));
        clip.looping = true;
        assert_eq!(clip.beats(&file, 120.0), None, "くり返す音は、切れない");
        clip.region = span(96_000, 96_001);
        assert_eq!(clip.beats(&file, 120.0), None, "鳴らない");
    }

    #[test]
    fn what_sounds_stays_inside_the_file_the_region_and_the_loop() {
        let mut clip = AudioClip::whole(AssetId::from_raw(1), &source(1_000));
        let spans = |clip: &AudioClip| clip.spans(1_000).expect("sounds");
        assert_eq!(spans(&clip).region, span(0, 1_000));
        assert_eq!(spans(&clip).repeated, None, "ループは切");
        clip.looping = true;
        assert_eq!(spans(&clip).repeated, Some(span(0, 1_000)));
        clip.region = span(200, 800);
        assert_eq!(spans(&clip).start, 200, "区間の外の始まり");
        assert_eq!(spans(&clip).repeated, Some(span(200, 800)));
        clip.start = 500;
        clip.loop_span = span(100, 500);
        assert_eq!(spans(&clip).start, 500);
        assert_eq!(spans(&clip).repeated, None, "始まりがループより後ろ");
        clip.loop_span = span(100, 501);
        assert_eq!(spans(&clip).repeated, Some(span(200, 501)));
        clip.loop_span = span(900, 950);
        assert_eq!(spans(&clip).repeated, None, "区間の外のループ");
        assert_eq!(clip.spans(300).map(|s| s.region), Some(span(200, 300)));
        assert_eq!(clip.spans(200), None, "区間がファイルの外");
    }

    #[test]
    fn every_edit_has_its_own_bit() {
        let clip = AudioClip::whole(AssetId::from_raw(1), &source(1_000));
        let mut seen = 0;
        let mut edited = vec![
            AudioClip {
                region: span(1, 2),
                ..clip.clone()
            },
            AudioClip {
                start: 3,
                ..clip.clone()
            },
            AudioClip {
                looping: true,
                ..clip.clone()
            },
            AudioClip {
                loop_span: span(1, 2),
                ..clip.clone()
            },
        ];
        let marker = |frame, beat| crate::WarpMarker { frame, beat };
        let warp = Warp {
            enabled: false,
            mode: crate::WarpMode::Beats,
            markers: crate::WarpMarkers::new(vec![marker(0, 0.0), marker(1_000, 1.0)])
                .expect("markers"),
        };
        edited.push(AudioClip {
            warp: Some(warp.clone()),
            ..clip.clone()
        });
        let off = AudioClip {
            warp: Some(warp),
            ..clip.clone()
        };
        let mut on = off.clone();
        on.warp.as_mut().expect("warp").enabled = true;
        seen |= off.differing(&on);
        assert_eq!(seen.count_ones(), 1, "入れる・切るも、1 つの編集");
        edited.extend(ClipParam::ALL.map(|param| {
            let mut edited = clip.clone();
            *edited.value_mut(param) = 1.5;
            edited
        }));
        for edited in edited {
            let bit = clip.differing(&edited);
            assert_eq!((bit.count_ones(), seen & bit), (1, 0));
            assert_ne!(clip, edited);
            seen |= bit;
        }
        assert_eq!(clip.differing(&clip), 0);
    }
}
