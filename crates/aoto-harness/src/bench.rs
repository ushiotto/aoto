//! エンジンの性能の計測。決まったプロジェクトをオフラインで書き出し、音声スレッドの締め切り
//! (1 ブロックぶんの時間) に対してどれだけ余裕があるかを数値にする。入口は `scripts/bench.sh`。
//!
//! - **realtime factor** — 壁時計 1 秒で何秒ぶんの音を作れるか。1 を下回ると、鳴らしながらは間に合わない。
//! - **worst block** — 1 ブロックの `Engine::render` にかかった最長の時間。締め切りに対する比が load。
//! - **peak RSS** — プロジェクトを組み立てて書き出すまでの、プロセスの最大メモリ (bin が子プロセスごとに測る)。

use std::time::{Duration, Instant};

use aoto_core::{Bend, Command, Generation, ParamId, PointShape, SampleFrame, Session, MAX_TRACKS};
use aoto_engine::plan::{Planner, RenderPlan};
use aoto_engine::{Engine, Export, Offline, Play};
use serde::{Deserialize, Serialize};

use crate::projects::{self, BuildError, Synth};
use crate::{sounds, streamed};

pub const SAMPLE_RATE: u32 = 48_000;
/// 計測するブロックの大きさ (フレーム)。小さいほど締め切りが近い。
pub const BLOCK_SIZES: [usize; 2] = [128, 512];
/// 結果の形を変えたら上げる。基準値 (`docs/perf-baseline.md`) は `scripts/bench.sh --update` で作り直す。
pub const SCHEMA: u32 = 3;

/// 測り始めたときの load average (1 分) がこれを超えていたら、ほかの処理が動いている機械で測ったとみなす
/// (時間の数値は、遅いほうへ揺れる)。
pub const BUSY_LOAD: f64 = 4.0;

/// 基準と比べて「落ちた」とみなす境。同じ機種で繰り返し測ったときの揺れより外側に置いてある。
pub const MIN_REALTIME_RATIO: f64 = 0.8;
pub const MAX_WORST_BLOCK_RATIO: f64 = 1.5;
pub const MAX_RSS_RATIO: f64 = 1.2;
/// 計画を作る時間 (中央値) が、基準の何倍を超えたら落ちたとみなすか。
pub const MAX_BUILD_RATIO: f64 = 1.5;

const BUSY: &str = "all_tracks_busy";
const DEVICES: &str = "all_tracks_eq_saturator";
const RACKED: &str = "all_tracks_racked";
const MOVING: &str = "all_tracks_eq_moving";
const ENVELOPED: &str = "all_tracks_eq_enveloped";
const CURVED: &str = "all_tracks_eq_curved";
const JUMPING: &str = "all_tracks_eq_jumping";
const MOST_LINES: &str = "all_tracks_five_eqs_enveloped";
const SWAYING: &str = "all_tracks_filter_eq_lfo";
const SWAYING_CUTOFF: &str = "all_tracks_cutoff_lfo";
const SWAYING_CUTOFF_FEW: &str = "sixteen_tracks_cutoff_lfo";
const SWAYING_VOLUME: &str = "all_tracks_volume_lfo";
const ROUTED: &str = "all_strips_routed";
const ECHOING: &str = "all_strips_echoing";
const KEYED: &str = "all_strips_keyed";
const KEYED_TWICE: &str = "all_strips_keyed_twice";
const KEYED_MOVING: &str = "all_strips_keyed_moving";
const REVERB_MOVING: &str = "all_tracks_reverb_moving";
const ARPEGGIATED: &str = "all_tracks_arpeggiated";
const ARPEGGIATED_FULL: &str = "all_notes_arpeggiated";
const ARPEGGIATED_WIDE: &str = "all_pitches_arpeggiated";
const MASTERED: &str = "all_tracks_mastered";
const MASTER_MOVING: &str = "all_tracks_mastered_along_the_song";
const MASTER_SWAYING: &str = "all_tracks_mastered_swaying";
const SAMPLED: &str = "all_voices_sampled";
const SAMPLED_HIGH: &str = "all_voices_sampled_two_octaves_up";
const SAMPLED_FAST: &str = "all_voices_sampled_sixteen_times_fast";
const SAMPLED_TINY: &str = "all_voices_sampled_in_tiny_loops";
/// 全トラックのドラムが、1/8 拍ごとに、同じフレームで上限の数のパッドを打つ (どれも、自分の前の打音を消す)。
const STRIKING_PADS: &str = "all_tracks_striking_pads";
/// 同じものの、音源のすぐうしろに 4 本のチェーンのラックを置いたもの。どのパッドも名指ししないものと、すべてが名指しするもの。
const STRIKING_RACKED: &str = "all_tracks_striking_racked_pads";
const STRIKING_APART: &str = "all_tracks_striking_pads_apart";
const CLIPS: &str = "all_tracks_audio_clips";
const CLIPS_HIGH: &str = "all_tracks_audio_clips_two_octaves_up";
const CLIPS_RESTARTING: &str = "all_tracks_audio_clips_restarting";
const STREAMED: &str = "all_tracks_streamed_clips";
const WARPED: &str = "all_tracks_warped_clips";
const WARPED_HIGH: &str = "all_tracks_warped_clips_two_octaves_up";
const WARPED_RESUMED: &str = "all_tracks_warped_clips_resumed";
const RINGING: &str = "all_tracks_ringing";
const WORST: &str = "all_notes_sounding";
const WAITING: &str = "all_notes_waiting";
const UNHEARD: &str = "all_notes_unheard";
const RESUMED: &str = "all_notes_resumed";
const WRAPPING: &str = "all_notes_wrapping";
const CROSSING: &str = "short_notes_crossing";
const CROWDED: &str = "short_notes_on_one_frame";
const LOOPING: &str = "all_notes_looping";
const LOOPING_FAST: &str = "all_notes_looping_fast";
const LAUNCHING: &str = "all_tracks_launched";
const FOLLOWING: &str = "all_tracks_following";
const SONG: &str = "all_tracks_in_a_song";

/// [`RESUMED`] が書き出しを始める位置 (174 BPM・48 kHz で 1 拍と少し。4 拍のノートがすべて鳴っている)。
const RESUMED_START: u64 = 20_000;
/// [`WARPED_RESUMED`] が書き出しを始める位置: 頭の打音からのつなぎを、上限の数だけたどり直すところ (前後を測って、いちばん重かった位置)。
const WARPED_START: u64 = 12_500;
/// [`WRAPPING`] が書き出しを始める位置。ループの折り返し (174 BPM の 4 拍 = 66,206.9 フレーム) の少し手前で、
/// 書き出す 1,024 フレームのうちに、すべてのノートの消音と次の回の発音が、同じフレームに来る。
const WRAPPING_START: u64 = 65_536;
/// [`LOOPING`] が書き出しを始める位置。トランスポートのループの折り返し (174 BPM の 1/4 拍 = 4,137.9 フレーム) の少し手前で、
/// 書き出す 1,024 フレームのうちに 1 度、折り返す (すべての発音を離して、途中から鳴らし直す)。
const LOOPING_START: u64 = 3_584;
/// [`LAUNCHING`] が書き出しを始める位置。1 拍め (174 BPM で 16,551.7 フレーム) の少し手前で、書き出す 1,024 フレームのうちに、
/// 待っていた起動が、すべてのトラックで同じフレームに起きる。
const LAUNCHING_START: u64 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// 基準値と比べられる計測。
    Full,
    /// 動くことだけを確かめる短い計測 (CI)。時間の数値に意味はない。
    Smoke,
    /// 2 つのプログラムを周期の数で比べるための計測 ([`crate::versus`])。温めない: 決まった時間のあいだ書き出すと、
    /// その周期の数はどちらのプログラムでも同じになって、差を薄める。
    Ratio,
}

/// 何も言わなければ [`Mode::Ratio`] で比べるもの: 音源、エフェクト、道、曲を 1 つずつは含んで、全部で 1 分ほど。
pub const COMPARED: [&str; 12] = [
    BUSY,
    DEVICES,
    RACKED,
    ECHOING,
    KEYED,
    MASTERED,
    SAMPLED,
    SONG,
    CROSSING,
    Synth::Fm.name(),
    Synth::Wavetable.name(),
    Synth::Analog.name(),
];

/// 1 つのプロジェクトをどれだけ書き出すか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// 書き出しを始める位置 (フレーム)。0 でなければ、クリップの途中から始める (鳴っている途中のノートは、途中から鳴る)。
    pub start: u64,
    /// 1 回に書き出すフレーム数。どのブロックの大きさでも割り切れる数にする。
    pub frames: usize,
    /// 繰り返す回数。割り込みなどの外乱を、回をまたいだ中央値・最小値で落とす。
    pub runs: usize,
    /// 測る前に、これだけの時間、同じプロジェクトを書き出しておく (CPU が速い状態に上がるのを待つ)。
    pub warm_up: Duration,
    /// 何を測るか。
    pub expect: Expect,
    /// ブロックごとに、すべてのトラックの EQ の全バンドの値を動かすか ([`projects::equalizers_moved`])。
    /// 値がいつも向かう途中になり、毎フレーム、すべてのバンドの係数を作り直す。
    pub moving: bool,
    /// `Some` なら、測る前にこのフレーム数だけ鳴らしてから止め、余韻だけになったトラックを測る。
    /// 余韻が測り終わるまで続かなければ [`MeasureError::Silent`]。
    pub ringing: Option<usize>,
    /// 起動したクリップではなく、曲を頭から測る。
    pub song: bool,
}

/// 計測するプロジェクトが、書き出すあいだに音を出すか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// 鳴っているときの重さを測る。無音なら [`MeasureError::Silent`]。
    Sound,
    /// 1 音も鳴らないのに仕事がある状態 (鳴らないノートを数えるだけ) で、計測が動くことを確かめる。
    /// 音が出たら [`MeasureError::NotSilent`]。
    Silence,
    /// [`Silence`](Self::Silence) に加えて、ブロックの中央値が締め切りを超えたら [`MeasureError::Late`]。
    /// 何も鳴らさないブロックが間に合わないのは、どんな曲でも言い訳が立たないので、基準との比較 (warning) ではなく失敗にする。
    /// 時間を見るので、基準値と同じく手元の計測 ([`Mode::Full`]) でだけ使う。
    SilenceWithinDeadline,
    /// [`Sound`](Self::Sound) に加えて、ブロックの中央値が締め切りを超えたら [`MeasureError::Late`]。
    /// 1 トラックの仕事は、鳴っている発音の数 (上限つき) とイベントの数で決まる。ノートの並べ方で間に合わなくなるなら、
    /// エンジンの側の誤り。時間を見るので、手元の計測 ([`Mode::Full`]) でだけ使う。
    SoundWithinDeadline,
}

/// 計測するプロジェクトの名前。音の指紋と同じもの、続けて上限のトラック数のもの (鳴り続ける、それに EQ とサチュレーターを足したもの、その EQ を動かし続けるもの、上限いっぱいの音の道でつないだもの、すべてがフォローアクションで移り続けるもの、同じ音で曲の境が続くもの、上限いっぱいのチェーンの余韻だけが鳴るもの、すべてのノートが同時に
/// 始まる、ループの折り返しですべてが消音して発音する、すべてのトラックを 1 度に起動し直す、すべてが鳴っている途中から始める)、鳴らないノートだけのもの 2 つ、
/// 短いノートがフレームの境をまたぐもの。
///
/// # Errors
///
/// 指紋用のプロジェクトを組み立てられなかったとき。
pub fn case_names() -> Result<Vec<String>, BuildError> {
    let mut names: Vec<String> = projects::golden()?
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .collect();
    names.extend(
        [
            BUSY,
            DEVICES,
            RACKED,
            MOVING,
            ENVELOPED,
            CURVED,
            JUMPING,
            MOST_LINES,
            SWAYING,
            SWAYING_CUTOFF,
            SWAYING_CUTOFF_FEW,
            SWAYING_VOLUME,
            ROUTED,
            ECHOING,
            KEYED,
            KEYED_TWICE,
            KEYED_MOVING,
            REVERB_MOVING,
            ARPEGGIATED,
            ARPEGGIATED_FULL,
            ARPEGGIATED_WIDE,
            MASTERED,
            MASTER_MOVING,
            MASTER_SWAYING,
            SAMPLED,
            SAMPLED_HIGH,
            SAMPLED_FAST,
            SAMPLED_TINY,
            STRIKING_PADS,
            STRIKING_RACKED,
            STRIKING_APART,
            CLIPS,
            CLIPS_HIGH,
            CLIPS_RESTARTING,
            STREAMED,
            WARPED,
            WARPED_HIGH,
            WARPED_RESUMED,
            RINGING,
            WORST,
            WRAPPING,
            LOOPING,
            LOOPING_FAST,
            LAUNCHING,
            FOLLOWING,
            SONG,
            RESUMED,
            WAITING,
            UNHEARD,
            CROSSING,
            CROWDED,
        ]
        .map(str::to_owned),
    );
    names.extend(Synth::ALL.map(|own| own.name().to_owned()));
    Ok(names)
}

fn synth(name: &str) -> Option<Synth> {
    Synth::ALL.into_iter().find(|own| own.name() == name)
}

/// 名前からプロジェクト (を持つセッション) を組み立てる。知らない名前は `None`。
///
/// # Errors
///
/// プロジェクトを組み立てられなかったとき。
pub fn session(name: &str) -> Result<Option<Session>, BuildError> {
    if let Some(synth) = synth(name) {
        return projects::all_voices_synthesized(synth).map(Some);
    }
    Ok(match name {
        BUSY => Some(projects::all_tracks_busy()?),
        DEVICES | MOVING => Some(projects::all_tracks_equalized_and_saturated()?),
        RACKED => Some(projects::all_tracks_racked()?),
        ENVELOPED => Some(projects::all_tracks_enveloped(64, PointShape::LINEAR, 4.0)?),
        CURVED => {
            let bend = Bend::new(0.5).map_or(PointShape::LINEAR, PointShape::Line);
            Some(projects::all_tracks_enveloped(64, bend, 4.0)?)
        }
        // 16 フレームに 1 点: 上限の数の点を、4 拍のクリップに置いたのと同じ詰まり方。
        JUMPING => Some(projects::all_tracks_enveloped(256, PointShape::Hold, 0.25)?),
        MOST_LINES => Some(projects::all_tracks_with_the_most_eq_lines()?),
        SWAYING => Some(projects::all_tracks_swaying(0.1)?),
        SWAYING_CUTOFF => Some(projects::tracks_with_one_lfo(MAX_TRACKS, true)?),
        SWAYING_CUTOFF_FEW => Some(projects::tracks_with_one_lfo(16, true)?),
        SWAYING_VOLUME => Some(projects::tracks_with_one_lfo(MAX_TRACKS, false)?),
        ROUTED => Some(projects::all_strips_routed()?),
        ECHOING => Some(projects::all_strips_echoing()?),
        KEYED => Some(projects::all_strips_keyed(1)?),
        KEYED_TWICE | KEYED_MOVING => Some(projects::all_strips_keyed(2)?),
        REVERB_MOVING => Some(projects::all_tracks_reverberating()?),
        ARPEGGIATED => Some(projects::all_tracks_arpeggiated()?),
        ARPEGGIATED_FULL => Some(projects::all_notes_arpeggiated()?),
        ARPEGGIATED_WIDE => Some(projects::all_pitches_arpeggiated()?),
        MASTERED => Some(projects::all_tracks_mastered()?),
        MASTER_MOVING => Some(projects::all_tracks_mastered_along_the_song()?),
        MASTER_SWAYING => Some(projects::all_tracks_mastered_swaying()?),
        SAMPLED => Some(projects::all_voices_sampled(60, 1.0)?),
        SAMPLED_HIGH => Some(projects::all_voices_sampled(84, 1.0)?),
        SAMPLED_FAST => Some(projects::all_voices_sampled(108, 1.0)?),
        SAMPLED_TINY => Some(projects::all_voices_sampled(108, 0.002)?),
        STRIKING_PADS => Some(projects::all_tracks_striking_pads()?),
        STRIKING_RACKED => Some(projects::all_tracks_striking_racked_pads(false)?),
        STRIKING_APART => Some(projects::all_tracks_striking_racked_pads(true)?),
        CLIPS => Some(projects::all_tracks_looping_audio(0.0)?),
        CLIPS_HIGH => Some(projects::all_tracks_looping_audio(24.0)?),
        CLIPS_RESTARTING => Some(projects::all_tracks_restarting_audio()?),
        STREAMED => Some(streamed::all_tracks_streaming()?),
        WARPED | WARPED_RESUMED => Some(projects::all_tracks_warped_audio(0.0)?),
        WARPED_HIGH => Some(projects::all_tracks_warped_audio(24.0)?),
        RINGING => Some(projects::all_tracks_full_of_resonance()?),
        WORST | RESUMED | WRAPPING => Some(projects::all_notes_sounding()?),
        LOOPING => Some(projects::all_notes_looping()?),
        LOOPING_FAST => Some(projects::all_notes_looping_fast()?),
        LAUNCHING => Some(projects::all_tracks_launched()?),
        FOLLOWING => Some(projects::all_tracks_following()?),
        SONG => Some(projects::all_tracks_in_a_song()?),
        CROSSING => Some(projects::short_notes_crossing()?),
        CROWDED => Some(projects::short_notes_on_one_frame()?),
        WAITING => Some(projects::all_notes_waiting()?),
        UNHEARD => Some(projects::all_notes_unheard()?),
        _ => projects::golden()?
            .into_iter()
            .find(|(golden, _)| *golden == name)
            .map(|(_, session)| session),
    })
}

/// いちばん重いプロジェクトは 1 フレームに数ミリ秒かかるので、ほかより短く測る。
/// どれも 1 つのブロックの大きさにつき数秒以内で終わる長さにしてある。
#[must_use]
pub fn plan(name: &str, mode: Mode) -> Plan {
    let (frames, runs) = match (name, mode) {
        (DEVICES | RACKED, Mode::Ratio) => (32_768, 1),
        (BUSY | ECHOING | KEYED | MASTERED, Mode::Ratio) => (49_152, 1),
        (SAMPLED | SONG | CROSSING | CROWDED, Mode::Ratio) => (8_192, 1),
        (name, Mode::Ratio) if synth(name).is_some() => (8_192, 1),
        (name, Mode::Ratio) => {
            let full = plan(name, Mode::Full);
            (full.frames, full.runs)
        }
        (WORST | RESUMED | WRAPPING | LOOPING | LAUNCHING, Mode::Full) => (1_024, 2),
        // 折り返しのフレーム (66,206、ループは 4,137) と、起動のフレーム (16,552) を含むところまで。
        (WRAPPING | LOOPING | LAUNCHING, Mode::Smoke) => (1_024, 1),
        (WORST | RESUMED | RINGING, Mode::Smoke) => (512, 1),
        // 27 回折り返す長さ。回ごとの最大の最小値が「どこかの折り返しが必ず払う時間」、全体の最大との差が外乱。
        (LOOPING_FAST | WARPED | WARPED_HIGH, Mode::Full) => (65_536, 10),
        // RINGING は、全トラックで 15 個のエフェクトを通すので、128 フレームのブロック 1 つに数ミリ秒かかる。
        (
            CROSSING | CROWDED | RINGING | FOLLOWING | SONG | SAMPLED | SAMPLED_HIGH
            | STRIKING_PADS | STRIKING_RACKED | STRIKING_APART,
            Mode::Full,
        ) => (8_192, 5),
        (name, Mode::Full) if synth(name).is_some() => (8_192, 5),
        (ARPEGGIATED | ARPEGGIATED_FULL | ARPEGGIATED_WIDE, Mode::Full) => (16_384, 5),
        (SAMPLED_FAST | SAMPLED_TINY, Mode::Full) => (4_096, 3),
        (WARPED_RESUMED, _) => (1_024, 10),
        (
            BUSY | DEVICES | RACKED | MOVING | ENVELOPED | CURVED | JUMPING | MOST_LINES | SWAYING
            | SWAYING_CUTOFF | SWAYING_CUTOFF_FEW | SWAYING_VOLUME | ROUTED | KEYED | KEYED_TWICE
            | KEYED_MOVING | REVERB_MOVING | MASTERED | MASTER_MOVING | MASTER_SWAYING | ECHOING
            | CLIPS | CLIPS_HIGH | CLIPS_RESTARTING | STREAMED,
            Mode::Full,
        ) => (98_304, 5),
        // 鍵の数珠つなぎの遅れ (64 本 × 2 つ × 72 = 9,216 フレーム) のあいだは無音なので、そのあとまで。
        (KEYED | KEYED_TWICE | KEYED_MOVING, Mode::Smoke) => (12_288, 1),
        // ノートが始まる前 (174 BPM の 3 拍 = 49,655 フレーム) だけを測る。
        (WAITING | UNHEARD, Mode::Full) => (32_768, 5),
        // 軽いプロジェクトは 1 回が 1 ミリ秒ほどで終わる。回数を増やして、中央値を外乱から守る。
        (_, Mode::Full) => (98_304, 50),
        (_, Mode::Smoke) => (4_096, 1),
    };
    Plan {
        start: match name {
            RESUMED => RESUMED_START,
            WRAPPING => WRAPPING_START,
            LOOPING => LOOPING_START,
            LAUNCHING => LAUNCHING_START,
            WARPED_RESUMED => WARPED_START,
            _ => 0,
        },
        frames,
        runs,
        warm_up: match mode {
            Mode::Full => Duration::from_millis(200),
            Mode::Smoke | Mode::Ratio => Duration::ZERO,
        },
        expect: match (name, mode) {
            (WAITING | UNHEARD, Mode::Full) => Expect::SilenceWithinDeadline,
            (WAITING | UNHEARD, Mode::Smoke | Mode::Ratio) => Expect::Silence,
            // 1 フレームだけ鳴るノートが、毎フレーム発音して、余韻を残して消える (発音は上限の数まで、横取りが続く)。
            // 鳴っている発音の数は上限で決まるので、ノートがいくつあっても間に合うはず。
            (CROSSING, Mode::Full) => Expect::SoundWithinDeadline,
            _ => Expect::Sound,
        },
        moving: matches!(name, MOVING | KEYED_MOVING | REVERB_MOVING),
        ringing: (name == RINGING).then_some(4_096),
        song: name == SONG,
    }
}

/// 計画 (`RenderPlan`) を作る時間を測る例。アプリでは、編集が通るたびに、`App` の `Mutex` を持ったまま作る
/// (そのあいだ、画面と CLI からのほかの依頼は待つ)。どれも、上限の数のトラックで上限の数のノートが
/// ばらばらの順に散らばるプロジェクト ([`projects::all_notes_scattered`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// いちから作る (ファイルを開いた直後、シーンを起動した直後)。ノートの長さは 0.0008 拍。
    Fresh,
    /// 音量を動かす: クリップのノートは変わっていないので、索引は使い回す (ノートは読まない)。
    GainEdit,
    /// テンポを 120 と 180 BPM のあいだで行き来する。ノートの長さは 0.00005 拍で、120 BPM では 1 フレームより長く、
    /// 180 BPM では短い。索引の分かれ方が変わるが、分かれ方ごとの控えがあるので、行き来するだけなら作り直さない。
    TempoAlternating,
    /// 音量を動かす: 上限の数 (4,096) の配置が、1 本のトラックに並ぶ曲。
    SongOnOneTrack,
    /// 同じく、上限の数のトラックに分けて並ぶ曲。
    SongOnAllTracks,
}

impl Build {
    pub const ALL: [Self; 5] = [
        Self::Fresh,
        Self::GainEdit,
        Self::TempoAlternating,
        Self::SongOnOneTrack,
        Self::SongOnAllTracks,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fresh => "plan_scattered_fresh",
            Self::GainEdit => "plan_scattered_gain_edit",
            Self::TempoAlternating => "plan_tempo_alternating",
            Self::SongOnOneTrack => "plan_song_on_one_track",
            Self::SongOnAllTracks => "plan_song_on_all_tracks",
        }
    }

    fn session(self) -> Result<Session, BuildError> {
        match self {
            Self::Fresh | Self::GainEdit => projects::all_notes_scattered(0.000_8),
            Self::TempoAlternating => projects::all_notes_scattered(0.000_05),
            Self::SongOnOneTrack => projects::a_full_song(1),
            Self::SongOnAllTracks => projects::a_full_song(MAX_TRACKS),
        }
    }

    /// `round` 回めに計画を作る前の編集。`None` なら、編集せずに、いちから作る。
    fn edit(self, round: usize) -> Option<Command> {
        let odd = round % 2 == 1;
        match self {
            Self::Fresh => None,
            Self::GainEdit | Self::SongOnOneTrack | Self::SongOnAllTracks => Some(Command::tune(
                1,
                ParamId::GainDb,
                if odd { -48.0 } else { -47.0 },
            )),
            Self::TempoAlternating => Some(Command::TempoSet {
                bpm: if odd { 120.0 } else { 180.0 },
            }),
        }
    }
}

/// 計画を作る時間の計測 1 つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildReport {
    pub name: String,
    pub tracks: usize,
    /// 鳴っているクリップと、曲の配置の、ノート数の合計。
    pub notes: usize,
    /// 測った回数。
    pub runs: usize,
    /// `Planner::plan` 1 回の時間の中央値。編集そのもの (`Session::dispatch`) と、前の計画の解放は含まない。
    pub median_us: f64,
    pub worst_us: f64,
}

impl BuildReport {
    /// 測り直した結果 `again` と比べ、項目ごとに良いほうを残す ([`CaseReport::keep_best`] と同じ考え方)。
    pub fn keep_best(&mut self, again: &Self) {
        self.median_us = self.median_us.min(again.median_us);
        self.worst_us = self.worst_us.min(again.worst_us);
    }
}

/// 計画を作る時間を測る。
///
/// # Errors
///
/// プロジェクトを組み立てられなかったとき、編集が通らなかったとき。
pub fn measure_build(build: Build, mode: Mode) -> Result<BuildReport, BuildError> {
    let runs = match mode {
        Mode::Full => 21,
        Mode::Smoke | Mode::Ratio => 2,
    };
    let mut session = build.session()?;
    let mut planner = Planner::new(SAMPLE_RATE);
    // 編集のあとで作る例は、前の計画がある状態から測る。
    let plan = |planner: &mut Planner, session: &Session| {
        let plan = planner.plan(Generation::FIRST, session.project(), session.runtime());
        plan.map_err(BuildError::Crowded)
    };
    let mut previous = match build.edit(0) {
        Some(_) => Some(plan(&mut planner, &session)?),
        None => None,
    };
    let mut times = Vec::with_capacity(runs);
    for round in 0..runs {
        match build.edit(round) {
            Some(command) => session
                .dispatch(&command)
                .map_err(|source| BuildError::Command {
                    command: Box::new(command),
                    source,
                })?,
            None => planner = Planner::new(SAMPLE_RATE),
        }
        let start = Instant::now();
        let plan = plan(&mut planner, &session)?;
        times.push(micros(start.elapsed()));
        // 前の計画の解放は、測らない (アプリでは、音声スレッドが手放したあとで、制御側が別に解放する)。
        previous = Some(plan);
    }
    drop(previous);
    let project = session.project();
    let playing = project
        .tracks
        .iter()
        .filter_map(|track| session.runtime().playing_clip(track));
    let placed = project.tracks.iter().flat_map(|track| &track.song);
    let clips = playing.chain(placed.map(|own| &own.clip));
    let notes = clips.map(|clip| clip.notes().len()).sum();
    let run = summarize(&mut times);
    Ok(BuildReport {
        name: build.name().to_owned(),
        tracks: project.tracks.len(),
        notes,
        runs,
        median_us: rounded(run.median),
        worst_us: rounded(run.worst),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    pub mode: Mode,
    pub date: String,
    pub commit: String,
    pub cpu: String,
    pub os: String,
    /// 測り始めたときの、機械の load average (1 分)。測っていなければ `None`。
    /// [`BUSY_LOAD`] を超えていたら、基準値の表に「暫定」と書く。
    #[serde(default)]
    pub load_average: Option<f64>,
    pub sample_rate: u32,
    pub cases: Vec<CaseReport>,
    /// 計画を作る時間 ([`Build`])。
    pub builds: Vec<BuildReport>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseReport {
    pub name: String,
    pub tracks: usize,
    /// 鳴っているクリップのノート数の合計。
    pub notes: usize,
    /// 1 回に書き出した音の長さ (秒)。
    pub audio_seconds: f64,
    /// 書き出した音のピーク (dBFS)。無音を測っていないことの確認用。無音を測るプロジェクトでは null。
    pub peak_db: Option<f64>,
    /// プロセスの最大メモリ (バイト)。測れない OS では null。
    pub peak_rss_bytes: Option<u64>,
    pub blocks: Vec<BlockReport>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockReport {
    pub block_frames: usize,
    /// 1 ブロックぶんの時間。`render` はこれより早く終わらないと音が途切れる。
    pub deadline_us: f64,
    /// 音の秒数 / 壁時計の秒数 (回をまたいだ中央値)。
    pub realtime_factor: f64,
    pub mean_block_us: f64,
    /// ブロックの時間の中央値 (回ごとの中央値の、回をまたいだ中央値)。
    pub median_block_us: f64,
    pub p99_block_us: f64,
    /// いちばん遅かったブロック。回ごとの最大のうち最小のもの (外乱を除いた、処理そのものの最悪値)。
    pub worst_block_us: f64,
    /// 全部の回を通していちばん遅かったブロック (外乱を含む)。
    pub worst_block_us_any_run: f64,
    /// `worst_block_us / deadline_us`。1 を超えると締め切りに間に合わない。
    pub worst_block_load: f64,
}

impl CaseReport {
    /// 同じプロジェクトを測り直した結果 `again` と比べ、項目ごとに良いほうを残す。
    /// 外乱 (ほかのプロセス、省電力のコア) は遅くする方向にしか働かないので、良いほうが処理そのものの速さに近い。
    pub fn keep_best(&mut self, again: &Self) {
        for (block, again) in self.blocks.iter_mut().zip(&again.blocks) {
            block.realtime_factor = block.realtime_factor.max(again.realtime_factor);
            block.mean_block_us = block.mean_block_us.min(again.mean_block_us);
            block.median_block_us = block.median_block_us.min(again.median_block_us);
            block.p99_block_us = block.p99_block_us.min(again.p99_block_us);
            block.worst_block_us = block.worst_block_us.min(again.worst_block_us);
            block.worst_block_us_any_run = block
                .worst_block_us_any_run
                .max(again.worst_block_us_any_run);
            block.worst_block_load = block.worst_block_load.min(again.worst_block_load);
        }
        self.peak_rss_bytes = match (self.peak_rss_bytes, again.peak_rss_bytes) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MeasureError {
    /// 無音を書き出した。時間を測っても、鳴っているときの重さが分からない。
    Silent,
    /// 出力に NaN か無限大がある。
    NotFinite,
    /// 無音のはずのプロジェクト ([`Expect::Silence`]) が音を出した。
    NotSilent,
    /// 無音のブロックの中央値が締め切りを超えた。
    Late {
        block_frames: usize,
        median_us: f64,
        deadline_us: f64,
    },
    /// EQ を動かした計画を作れなかった。
    Build(BuildError),
    /// フレーム数がブロックの大きさで割り切れない、または 0 回・0 フレーム。
    BadPlan(Plan),
}

impl std::fmt::Display for MeasureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Silent => write!(
                f,
                "無音でした。計測するプロジェクトは、クリップを鳴らしている状態にしてください"
            ),
            Self::NotFinite => write!(
                f,
                "出力に NaN か無限大があります。エンジンの不具合です (aoto render で確かめてください)"
            ),
            Self::NotSilent => write!(
                f,
                "無音のはずの区間で音が出ました。鳴らないノートだけの重さを測るプロジェクトなので、\
                 aoto-harness/src/projects.rs のノートの位置と、bench.rs の plan の frames (ノートが始まる前まで) を合わせてください"
            ),
            Self::Late {
                block_frames,
                median_us,
                deadline_us,
            } => write!(
                f,
                "1 音も鳴らないのに、{block_frames} フレームのブロックの中央値が {median_us} µs で、締め切り {deadline_us} µs を超えました。\
                 Engine::render が、鳴らないノートに時間を使っています。aoto-engine/src/scheduler.rs の ClipPlan の走査が、\
                 鳴らないノートを読んでいないか確かめてください (読むノートの数の上限は、同じファイルの先頭の「仕事の量」。\
                 aoto-engine/tests/plan.rs が、走査ごとに数えて検査しています)"
            ),
            Self::Build(source) => source.fmt(f),
            Self::BadPlan(plan) => write!(
                f,
                "計測の設定が正しくありません ({plan:?})。frames は {BLOCK_SIZES:?} のどれでも割り切れる 1 以上の数、runs は 1 以上にしてください"
            ),
        }
    }
}

impl std::error::Error for MeasureError {}

impl From<BuildError> for MeasureError {
    fn from(source: BuildError) -> Self {
        Self::Build(source)
    }
}

/// 表に出す数値は有効数字 4 桁にする (それより下は測るたびに変わる)。
fn rounded(x: f64) -> f64 {
    format!("{x:.3e}").parse().unwrap_or(x)
}

fn micros(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e6
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
}

/// 1 回ぶん (ブロックごとの時間) の要約。
struct Run {
    total: f64,
    mean: f64,
    median: f64,
    p99: f64,
    worst: f64,
}

fn summarize(times: &mut [f64]) -> Run {
    times.sort_by(f64::total_cmp);
    let total: f64 = times.iter().sum();
    Run {
        total,
        mean: total / times.len() as f64,
        median: times.get(times.len() / 2).copied().unwrap_or(f64::NAN),
        p99: times
            .get(times.len().saturating_sub(1) * 99 / 100)
            .copied()
            .unwrap_or(f64::NAN),
        worst: times.last().copied().unwrap_or(f64::NAN),
    }
}

/// `peak` と `out` の、いちばん大きい値。NaN は max で消えるので、無限大に置き換えて残す。
fn highest(peak: f32, out: &[f32]) -> f32 {
    out.iter().fold(peak, |peak, sample| {
        peak.max(if sample.is_finite() {
            sample.abs()
        } else {
            f32::INFINITY
        })
    })
}

/// 1 つのブロックの大きさで `plan.runs` 回書き出す。返すのは要約と、出力のピーク (絶対値)。
/// `moved` があれば、ブロックごとに、`session` の計画と `moved` の計画を交互に渡す。`stopped` があれば、`plan.ringing` だけ
/// `session` を鳴らしてから `stopped` にして、そこから測る。
fn measure_block(
    session: &Session,
    moved: Option<&Session>,
    stopped: Option<&Session>,
    block_frames: usize,
    plan: Plan,
) -> (BlockReport, f32) {
    // 計画は、音声スレッドの外で 1 度だけ作る (アプリでは、変更が通るたびに制御側が作る)。測るのは render だけ。
    let planned = |session: &Session| {
        RenderPlan::with_samples(
            Generation::FIRST,
            session.project(),
            session.runtime(),
            sounds::samples_for(session.project()),
            SAMPLE_RATE,
        )
    };
    let prepared = planned(session);
    let moved = moved.map(planned);
    let stopped = stopped.map(planned);
    let blocks = plan.frames / block_frames;
    let mut out = vec![0.0f32; block_frames * 2];
    let mut times = vec![0.0f64; blocks];
    let mut lead = vec![0.0f32; plan.ringing.unwrap_or(0) * 2];
    let (mut peak, mut died) = (0.0f32, false);
    let mut engine = Engine::new(SAMPLE_RATE);
    streamed::stock(&mut engine, session.project());
    let warm_up = Instant::now();
    while warm_up.elapsed() < plan.warm_up {
        engine.render(&prepared, &mut out);
    }
    let mut runs = Vec::with_capacity(plan.runs);
    let (songs, launched) = if plan.song {
        (plan.runs, 0)
    } else {
        (0, plan.runs)
    };
    for _ in 0..songs {
        // 曲を鳴らせるのは書き出しだけで、巻き戻せない: 回ごとに作る (測らない)。
        let export = Export {
            samples: sounds::samples_for(session.project()),
            play: Play::Song,
            ..Export::PLAIN
        };
        let (project, runtime) = (session.project(), session.runtime());
        let mut song = Offline::new(project, runtime, SAMPLE_RATE, export);
        for time in &mut times {
            let start = Instant::now();
            song.fill(&mut out);
            *time = micros(start.elapsed());
            peak = highest(peak, &out);
        }
        runs.push(summarize(&mut times));
    }
    for _ in 0..launched {
        engine.reset();
        engine.locate(SampleFrame::new(plan.start));
        // 止めた計画は 1 度しか鳴らせないので、回ごとに写しを作る。
        let stopped = stopped.clone();
        if stopped.is_some() {
            engine.render(&prepared.clone(), &mut lead);
        }
        let prepared = stopped.as_ref().unwrap_or(&prepared);
        for (block, time) in times.iter_mut().enumerate() {
            // 計画は 1 度しか鳴らせない (置き場を渡す) ので、ブロックごとに写しを作る。作る時間と解放は測らない。
            let fresh = moved.as_ref().map(|moved| {
                let next = if block % 2 == 0 { moved } else { prepared };
                next.clone()
            });
            let start = Instant::now();
            engine.render(fresh.as_ref().unwrap_or(prepared), &mut out);
            *time = micros(start.elapsed());
            peak = highest(peak, &out);
        }
        runs.push(summarize(&mut times));
        died |= stopped.is_some() && out.iter().all(|x| *x == 0.0);
    }
    let audio_us = plan.frames as f64 / f64::from(SAMPLE_RATE) * 1e6;
    let deadline_us = block_frames as f64 / f64::from(SAMPLE_RATE) * 1e6;
    let pick = |field: fn(&Run) -> f64| runs.iter().map(field).collect::<Vec<f64>>();
    let worst = pick(|run| run.worst);
    let worst_block_us = worst.iter().copied().fold(f64::INFINITY, f64::min);
    let report = BlockReport {
        block_frames,
        deadline_us: (deadline_us * 10.0).round() / 10.0,
        realtime_factor: rounded(audio_us / median(&mut pick(|run| run.total))),
        mean_block_us: rounded(median(&mut pick(|run| run.mean))),
        median_block_us: rounded(median(&mut pick(|run| run.median))),
        p99_block_us: rounded(median(&mut pick(|run| run.p99))),
        worst_block_us: rounded(worst_block_us),
        worst_block_us_any_run: rounded(worst.iter().copied().fold(0.0, f64::max)),
        worst_block_load: rounded(worst_block_us / deadline_us),
    };
    (report, if died { 0.0 } else { peak })
}

/// `session` のプロジェクトを、そこで鳴っているもので、[`BLOCK_SIZES`] のそれぞれで書き出して測る。`peak_rss_bytes` は呼び出し側が埋める。
///
/// # Errors
///
/// 計測の設定が正しくないとき、出力が無音か、数でないとき。
pub fn measure(name: &str, session: &Session, plan: Plan) -> Result<CaseReport, MeasureError> {
    if plan.runs == 0
        || plan.frames == 0
        || BLOCK_SIZES
            .iter()
            .any(|block| !plan.frames.is_multiple_of(*block))
    {
        return Err(MeasureError::BadPlan(plan));
    }
    let moved = plan
        .moving
        .then(|| match name {
            KEYED_MOVING => projects::compressors_moved(session),
            REVERB_MOVING => projects::reverbs_moved(session),
            _ => projects::equalizers_moved(session),
        })
        .transpose()?;
    let stopped = plan.ringing.map(|_| projects::stopped(session));
    let stopped = stopped.transpose()?;
    let mut peak = 0.0f32;
    let mut blocks = Vec::with_capacity(BLOCK_SIZES.len());
    for block_frames in BLOCK_SIZES {
        let (report, block_peak) = measure_block(
            session,
            moved.as_ref(),
            stopped.as_ref(),
            block_frames,
            plan,
        );
        peak = peak.max(block_peak);
        blocks.push(report);
    }
    if !peak.is_finite() {
        return Err(MeasureError::NotFinite);
    }
    match plan.expect {
        Expect::Sound | Expect::SoundWithinDeadline if peak == 0.0 => {
            return Err(MeasureError::Silent)
        }
        Expect::Silence | Expect::SilenceWithinDeadline if peak != 0.0 => {
            return Err(MeasureError::NotSilent)
        }
        Expect::Sound | Expect::Silence => {}
        Expect::SilenceWithinDeadline | Expect::SoundWithinDeadline => {
            if let Some(late) = first_late(&blocks) {
                return Err(late);
            }
        }
    }
    let project = session.project();
    let playing = project
        .tracks
        .iter()
        .filter_map(|track| session.runtime().playing_clip(track));
    Ok(CaseReport {
        name: name.to_owned(),
        tracks: project.tracks.len(),
        notes: playing.map(|clip| clip.notes().len()).sum(),
        audio_seconds: rounded(plan.frames as f64 / f64::from(SAMPLE_RATE)),
        peak_db: (peak > 0.0).then(|| rounded(20.0 * f64::from(peak).log10())),
        peak_rss_bytes: None,
        blocks,
    })
}

/// 中央値が締め切りを超えたブロックの大きさがあれば、その最初のもの。
fn first_late(blocks: &[BlockReport]) -> Option<MeasureError> {
    blocks
        .iter()
        .find(|block| block.median_block_us > block.deadline_us)
        .map(|block| MeasureError::Late {
            block_frames: block.block_frames,
            median_us: block.median_block_us,
            deadline_us: block.deadline_us,
        })
}

fn percent(before: f64, after: f64) -> String {
    format!("{:+.0}%", (after / before - 1.0) * 100.0)
}

fn mebibytes(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// 基準 (`baseline`) と今回 (`current`) を比べた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// 項目ごとの「基準 → 今回」。
    pub rows: Vec<String>,
    /// しきい値を超えて落ちた項目。空なら後退なし。
    pub regressions: Vec<String>,
    /// 落ちた項目があるプロジェクトの名前。
    pub regressed_cases: Vec<String>,
    /// 計画を作る時間が落ちた例の名前。
    pub regressed_builds: Vec<String>,
    /// 基準にないプロジェクト。
    pub missing: Vec<String>,
}

#[must_use]
pub fn compare(baseline: &Report, current: &Report) -> Comparison {
    let mut result = Comparison {
        rows: Vec::new(),
        regressions: Vec::new(),
        regressed_cases: Vec::new(),
        regressed_builds: Vec::new(),
        missing: Vec::new(),
    };
    for case in &current.cases {
        let regressions_before = result.regressions.len();
        let Some(old) = baseline.cases.iter().find(|old| old.name == case.name) else {
            result.missing.push(case.name.clone());
            continue;
        };
        for block in &case.blocks {
            let Some(old) = old
                .blocks
                .iter()
                .find(|old| old.block_frames == block.block_frames)
            else {
                result
                    .missing
                    .push(format!("{} / {}", case.name, block.block_frames));
                continue;
            };
            let what = format!("{} / {}", case.name, block.block_frames);
            let realtime = format!(
                "realtime factor {} -> {} ({})",
                old.realtime_factor,
                block.realtime_factor,
                percent(old.realtime_factor, block.realtime_factor)
            );
            let worst = format!(
                "worst block {} -> {} us ({}, load {})",
                old.worst_block_us,
                block.worst_block_us,
                percent(old.worst_block_us, block.worst_block_us),
                block.worst_block_load
            );
            result.rows.push(format!("{what}: {realtime}; {worst}"));
            if block.realtime_factor < old.realtime_factor * MIN_REALTIME_RATIO {
                result.regressions.push(format!("{what}: {realtime}"));
            }
            if block.worst_block_us > old.worst_block_us * MAX_WORST_BLOCK_RATIO {
                result.regressions.push(format!("{what}: {worst}"));
            }
            if block.worst_block_load > 1.0 && old.worst_block_load <= 1.0 {
                result.regressions.push(format!(
                    "{what}: 締め切り ({} us) に間に合わなくなりました (worst block {} us)",
                    block.deadline_us, block.worst_block_us
                ));
            }
        }
        if let (Some(before), Some(after)) = (old.peak_rss_bytes, case.peak_rss_bytes) {
            let rss = format!(
                "{}: peak RSS {:.1} -> {:.1} MiB ({})",
                case.name,
                mebibytes(before),
                mebibytes(after),
                percent(before as f64, after as f64)
            );
            if after as f64 > before as f64 * MAX_RSS_RATIO {
                result.regressions.push(rss.clone());
            }
            result.rows.push(rss);
        }
        if result.regressions.len() > regressions_before {
            result.regressed_cases.push(case.name.clone());
        }
    }
    for build in &current.builds {
        let Some(old) = baseline.builds.iter().find(|old| old.name == build.name) else {
            result.missing.push(build.name.clone());
            continue;
        };
        let row = format!(
            "{}: 計画を作る時間 (median) {} -> {} us ({})",
            build.name,
            old.median_us,
            build.median_us,
            percent(old.median_us, build.median_us)
        );
        if build.median_us > old.median_us * MAX_BUILD_RATIO {
            result.regressions.push(row.clone());
            result.regressed_builds.push(build.name.clone());
        }
        result.rows.push(row);
    }
    result
}

/// 比較を、人と AI エージェントが読める文にする。`source` は基準値のファイル。
#[must_use]
pub fn comparison_text(baseline: &Report, current: &Report, source: &str) -> String {
    let comparison = compare(baseline, current);
    let mut lines = vec![format!(
        "基準との比較: {source} ({}、{}、{})",
        baseline.date, baseline.commit, baseline.cpu
    )];
    lines.extend(comparison.rows.iter().map(|row| format!("  {row}")));
    if baseline.cpu != current.cpu {
        lines.push(format!(
            "note: CPU が基準と違います (基準 {}、今回 {})。差は機種の違いを含むので、\
             同じ機種で変更の前後を測って比べてください",
            baseline.cpu, current.cpu
        ));
    }
    if !comparison.missing.is_empty() {
        lines.push(format!(
            "note: 基準にない項目があります ({})。scripts/bench.sh --update で基準を作り直してください",
            comparison.missing.join(", ")
        ));
    }
    let thresholds = format!(
        "realtime factor が基準の {MIN_REALTIME_RATIO} 倍未満、worst block が {MAX_WORST_BLOCK_RATIO} 倍超、\
         peak RSS が {MAX_RSS_RATIO} 倍超、計画を作る時間が {MAX_BUILD_RATIO} 倍超、または締め切りに間に合わなくなった"
    );
    if comparison.regressions.is_empty() {
        lines.push(format!(
            "ok: 基準からの後退はありません (後退とみなす境: {thresholds})"
        ));
    } else {
        lines.push(format!(
            "warning: 基準より落ちた項目が {} つあります (後退とみなす境: {thresholds})",
            comparison.regressions.len()
        ));
        lines.extend(
            comparison
                .regressions
                .iter()
                .map(|row| format!("  - {row}")),
        );
        lines.push(
            "  測り直しても同じでした。ほかの重い処理 (ビルド、テスト) が動いていないなら、いまの変更が原因です。\
             変更の前 (main) でも測って確かめ、Engine::render とそこから呼ぶ関数 (計画を作る時間なら \
             aoto-engine/src/plan/planner.rs の Planner::plan と、plan/clip.rs の ClipPlan::new) を直してください。\n  \
             意図した変化 (機能を足して重くなった) なら、scripts/bench.sh --update で docs/perf-baseline.md を\
             作り直し、PR の「検証」に前後の数値と理由を書いてください"
                .to_owned(),
        );
    }
    lines.join("\n")
}

const JSON_OPEN: &str = "```json\n";
const JSON_CLOSE: &str = "\n```";

/// 基準値のファイル (`docs/perf-baseline.md`) の中身を作る。
///
/// # Errors
///
/// 結果を JSON にできなかったとき。
#[expect(clippy::too_many_lines, reason = "文書 1 つの文面を、上から順に書く")]
pub fn baseline_markdown(report: &Report) -> Result<String, serde_json::Error> {
    let mut rows = Vec::new();
    let mut late = Vec::new();
    for case in &report.cases {
        let rss = case.peak_rss_bytes.map_or_else(
            || "-".to_owned(),
            |bytes| format!("{:.1}", mebibytes(bytes)),
        );
        for block in &case.blocks {
            rows.push(format!(
                "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                case.name,
                case.tracks,
                case.notes,
                block.block_frames,
                block.realtime_factor,
                block.mean_block_us,
                block.median_block_us,
                block.p99_block_us,
                block.worst_block_us,
                block.worst_block_load,
                rss,
            ));
            if block.worst_block_load > 1.0 {
                late.push(format!(
                    "- `{}` ({} フレーム): いちばん遅いブロックが {} µs で、締め切り {} µs の {} 倍。\n",
                    case.name,
                    block.block_frames,
                    block.worst_block_us,
                    block.deadline_us,
                    block.worst_block_load
                ));
            }
        }
    }
    let builds: Vec<String> = report
        .builds
        .iter()
        .map(|build| {
            format!(
                "| `{}` | {} | {} | {} | {} | {} |\n",
                build.name, build.tracks, build.notes, build.runs, build.median_us, build.worst_us
            )
        })
        .collect();
    let late = if late.is_empty() {
        "なし。\n".to_owned()
    } else {
        late.concat()
    };
    Ok(format!(
        "# 性能の基準値\n\
         \n\
         <!-- scripts/bench.sh --update が書いたファイル。手で書き換えない。 -->\n\
         \n\
         `scripts/bench.sh` が、決まったプロジェクトを {SAMPLE_RATE} Hz でオフラインに書き出して測った値。\n\
         同じスクリプトを引数なしで実行すると、いまのコードを測り、ここの値と比べる。\n\
         \n\
         | | |\n\
         | --- | --- |\n\
         | 日付 | {date} |\n\
         | commit | `{commit}` |\n\
         | CPU | {cpu} |\n\
         | OS | {os} |\n\
         | load average | {load} |\n\
         \n\
         ## 読み方\n\
         \n\
         - **realtime factor** — 壁時計 1 秒で作れる音の秒数。1 を下回ると、鳴らしながらは間に合わない。\n\
         - **mean / median / p99 / worst (µs)** — 1 ブロックの `Engine::render` にかかった時間。worst は、繰り返した回ごとの\n  \
         最大のうち最小のもの (割り込みなどの外乱を除いた、処理そのものの最悪値)。\n\
         - **load** — worst を、そのブロックの締め切り (128 フレームで 2666.7 µs、512 フレームで 10666.7 µs) で割ったもの。\n  \
         1 を超えると音が途切れる。\n\
         - **peak RSS (MiB)** — プロジェクトを組み立てて書き出し終えるまでの、プロセスの最大メモリ。\n  \
         `render` の中ではメモリを確保しない (`aoto-engine/tests/realtime.rs`) ので、ほぼ `Project` と計画とエンジンの大きさ。\n\
         - `all_` で始まらないものは、音の指紋 (`aoto-harness/tests/golden_audio.rs`) と同じプロジェクト。`all_tracks_busy` は上限の数の\n  \
         トラックがすべて 4 和音を鳴らし続けるもの、`all_tracks_eq_saturator` はその全トラックに EQ (6 バンド) と\n  \
         サチュレーターを足したもの、`all_tracks_racked` はそのエフェクトを、上限の数のラックとチェーンに分けたもの (差が並列の値段)、\n  \
         `all_tracks_eq_moving` は `all_tracks_eq_saturator` に加えて、ブロックごとに EQ の全バンドの周波数・Q・ゲインを\n  \
         動かし続けるもの (いつも値が向かう途中)、`all_tracks_eq_enveloped` は、同じ値を、計画を取り替えずに、クリップの\n  \
         エンベロープ (1 本に 64 点) で動かすもの、`all_tracks_eq_curved` は、その線を曲げたもの、\n  \
         `all_tracks_eq_jumping` は、16 フレームごとに飛ぶ段で動かすもの、\n  \
         `all_tracks_five_eqs_enveloped` は、`all_tracks_busy` の全トラックに EQ を 5 つずつ挿し、周波数と Q を、クリップの\n  \
         上限の数 (32 本) のエンベロープで動かすもの、`all_tracks_filter_eq_lfo` は、`all_tracks_eq_saturator` の全トラックで、\n  \
         フィルターのカットオフと EQ の 8 つの値を LFO 2 つで揺らすもの、`all_tracks_cutoff_lfo` と `sixteen_tracks_cutoff_lfo` は、`all_tracks_busy` の\n  \
         トラックすべて (と、16 本だけ) のカットオフを、`all_tracks_volume_lfo` はストリップの音量を、トラックごとに LFO 1 つで揺らすもの、\n  \
         `all_strips_routed` は同じ数のストリップを、音の道の上限までつないだもの\n  \
         (いちばん深い入れ子のグループ、上限の数のリターン、輪にならないすべてのセンド、道ごとに違う遅れ)、\n  \
         `all_strips_echoing` は、同じ数のストリップすべてにディレイを、上限の数のリターンすべてにリバーブも挿したもの、\n  \
         `all_tracks_arpeggiated` は、`all_tracks_busy` のすべてのトラックに、6 つの音を足すコードと、いちばん速い\n  \
         (32 分 3 連) アルペジエーターを挿したもの、`all_notes_arpeggiated` は、上限の数のノートを押さえ、テンポも上限のもの、\n  \
         `all_pitches_arpeggiated` は、それを、高さの違う 32 個のノートでしたもの (アルペジエーターが持てる数の上限)、\n  \
         `all_strips_keyed` は、上限の数のトラックすべてに、1 つ前のトラックを鍵にするコンプレッサー (二乗平均、鍵のフィルター 2 つ) を挿したもの、\n  \
         `all_strips_keyed_twice` は、それを 2 つずつ (鍵の上限いっぱい)、`all_strips_keyed_moving` は、さらに、\n  \
         ブロックごとに計画を取り替え、しきい値を動かし続けるもの、\n  \
         `all_tracks_reverb_moving` は、`all_tracks_busy` のすべてのトラックにリバーブを挿し、ブロックごとに計画を取り替えて\n  \
         残響時間を動かし続けるもの (いつも値が向かう途中)、\n  \
         `all_tracks_mastered` は、`all_tracks_busy` のマスターに、リバーブ、コンプレッサー、リミッターを挿したもの、\n  \
         `all_tracks_mastered_along_the_song` は、その音量とデバイスの 7 つの値を、曲の時間の線 8 本で動かし続けるもの、\n  \
         `all_tracks_mastered_swaying` は、その 8 つの値を、マスターの LFO 8 つ (上限) が、どれも揺らすもの、\n  \
         `all_voices_sampled` は、上限の数のトラックすべてで、上限の数の発音がステレオのサンプルを元の高さで読み続けるもの、\n  \
         `all_voices_sampled_two_octaves_up` は、それを 2 オクターブ上で読むもの、\n  \
         `all_voices_sampled_sixteen_times_fast` は、1 フレームに 16 フレーム読むもの (補間の窓がいちばん広い読み方。192 kHz の\n  \
         ファイルを 48 kHz で 2 オクターブ上げて読むのと同じ)、`all_voices_sampled_in_tiny_loops` は、さらに 48 フレームのループを\n  \
         回すもの (補間のタップが、毎フレーム何周もする)、\n  \
         `all_voices_fm…`・`all_voices_wavetable…`・`all_voices_analog…` は、同じ数の発音をシンセで鳴らし続けるもの (うしろのエフェクトは\n  \
         バイパス。`…_shaped` はワープと位置の包絡、`…_ladder` は波をすべて鳴らして歪ませたもの、`…_moving` はさらに値を LFO で動かすもの)、\n  \
         `all_tracks_audio_clips` は、上限の数のトラックすべてで、ステレオのオーディオクリップをループで鳴らし続けるもの、\n  \
         `all_tracks_audio_clips_two_octaves_up` は、それを 2 オクターブ上げたもの (1 フレームに 4 フレーム読む)、\n  \
         `all_tracks_audio_clips_restarting` は、4 オクターブ上げて、6 フレームごとに頭へ戻し続けるもの (いつも、前の音と混ぜている途中)、\n  \
         `all_tracks_streamed_clips` は、`all_tracks_audio_clips` と同じ数の長いクリップを、少しずつ読んだ塊から鳴らすもの、\n  \
         `all_tracks_warped_clips` は、`all_tracks_audio_clips` のクリップを、ワープで 2 倍に伸ばしたもの、\n  \
         `all_tracks_warped_clips_two_octaves_up` は、それを 2 オクターブ上げたもの、\n  \
         `all_tracks_warped_clips_resumed` は、伸ばしたクリップを途中から鳴らし始めるもの (はじめのブロックで、つなぎをたどり直す)、\n  \
         `all_tracks_ringing` は、上限の数のトラックに上限の数のエフェクト\n  \
         (EQ とサチュレーターを交互に 15 個) を挿して鳴らし、止めたあとの余韻だけを測るもの、`all_notes_sounding` はコマンドが許す上限いっぱい\n  \
         (全トラックで上限の数のノートが同時に鳴る) のもの (`aoto-harness/src/projects.rs`)。\n\
         - `all_notes_waiting` と `all_notes_unheard` は、1 音も鳴らないのに仕事がある状態。前者は上限の数のノートが\n  \
         全トラックで 3 拍めを待っている無音の区間、後者は 999 BPM・1/480 拍のループで上限の数のノートが\n  \
         同じフレームの中で始まって終わるもの (1 トラック)。この 2 つは基準と比べるだけでなく、ブロックの時間の\n  \
         **中央値 (median)** が締め切りを超えると `scripts/bench.sh` が失敗する (`--smoke` は時間を見ない)。\n\
         - `all_notes_wrapping` は `all_notes_sounding` を、ループの折り返しの少し手前から書き出すもの: 書き出すあいだに、\n  \
         すべてのノートの消音と次の回の発音 (64 トラック × 4096 個ずつ) が同じフレームに来る。`all_notes_resumed` は 1 拍と少し\n  \
         進んだところから書き出すもの (全部のノートが鳴っている途中から始める。途中から鳴らすノートを探す索引の重さを見る)。\n\
         - `all_notes_looping` は `all_notes_sounding` に、いちばん短いトランスポートのループ (曲の頭から 1/4 拍) を入れて、\n  \
         折り返しの少し手前から書き出すもの: 書き出すあいだに 1 度、曲だけが戻り、\n  \
         クリップは自分の時計で続く (発音は離さない。`aoto-engine/src/transport.rs`)。\n  \
         `all_notes_looping_fast` は、それを 300 BPM (2,400 フレームごとに折り返す) で 27 周ぶん続けるもの。\n\
         - `all_tracks_launched` は `all_notes_sounding` を鳴らしながら、同じシーンを次の拍で起動し直すもの: 書き出すあいだに\n  \
         1 度、同じフレームで、すべてのトラックの発音を離し、上限の数のノートを頭から鳴らす (`aoto-engine/src/launch.rs`)。\n\
         - `all_tracks_following` は `all_notes_sounding` の、すべてのトラックが、999 BPM で、フォローアクションの間隔の下限\n  \
         (1/4 拍) を少しずつ超えた長さごとに頭からやり直すもの: どのブロックでも、あちこちのフレームで 1 トラックずつ起きる。\n\
         - `short_notes_crossing` は 999 BPM・1/480 拍のループで、1 フレームに満たない長さのノートが上限の数だけ並び、\n  \
         その多くがフレームの境をまたいで 1 フレームだけ鳴るもの (1 トラック)。毎フレーム、発音と消音が何百も起きて、\n  \
         発音の置き場 (`aoto-engine/src/voices`) の横取りが続く。これも、ブロックの時間の中央値が締め切りを超えると失敗する。\n\
         - `short_notes_on_one_frame` は、すべてのトラックで、1 フレームに満たない長さのノートが上限の数だけ、同じ 1 フレームで鳴り始める\n  \
         もの (#164)。128 フレームごとに 1 度。\n\
         - 計るのは `Engine::render` だけ。計画 (`RenderPlan`) は、計る前に 1 度作る (アプリでは、変更が通るたびに音声スレッドの外で作る)。\n\
         \n\
         ## 後退とみなす境\n\
         \n\
         同じ機種で比べて、次のどれかに当たると `scripts/bench.sh` が warning を出す (終了コードは変えない)。\n\
         当たったプロジェクトは 2 回まで測り直し、項目ごとに良いほうの値で比べる (外乱で遅く出ただけのものを落とす)。\n\
         \n\
         - realtime factor が基準の {MIN_REALTIME_RATIO} 倍未満\n\
         - worst が基準の {MAX_WORST_BLOCK_RATIO} 倍超\n\
         - peak RSS が基準の {MAX_RSS_RATIO} 倍超\n\
         - 基準では締め切りに間に合っていたものが、間に合わなくなった\n\
         - 計画を作る時間 (median) が基準の {MAX_BUILD_RATIO} 倍超\n\
         \n\
         CI では比べない。CI のマシンは回ごとに速さが違い、時間で落とすと理由のない失敗になる。\n\
         CI (macOS のジョブ) は `scripts/check.sh bench` で、計測が動くことだけを確かめる。\n\
         性能に関わる変更をしたら、手元の同じ機種で `scripts/bench.sh` を実行し、結果を PR の「検証」に貼る。\n\
         \n\
         ## 結果\n\
         \n\
         | プロジェクト | トラック | ノート | ブロック | realtime factor | mean µs | median µs | p99 µs | worst µs | load | peak RSS MiB |\n\
         | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n\
         {rows}\
         \n\
         ## 締め切りに間に合わないもの\n\
         \n\
         {late}\
         \n\
         ## 計画を作る時間\n\
         \n\
         `Planner::plan` 1 回の時間 (µs)。アプリでは、編集が通るたびに、`App` の `Mutex` を持ったまま (画面と CLI からの\n\
         ほかの依頼を待たせて) 作る。音声スレッドの締め切りとは関係がない (音声スレッドは、できた計画を受け取るだけ)。\n\
         どれも、上限の数のトラックで、上限の数のノートが 4 拍のクリップにばらばらの順で散らばるプロジェクト (120 BPM)。\n\
         \n\
         - `plan_scattered_fresh` — いちから作る (長さ 0.0008 拍)。ファイルを開いた直後や、シーンを起動した直後。\n\
         - `plan_scattered_gain_edit` — 音量を動かしたあと。クリップのノートは変わっていないので、索引を使い回す\n  \
         (ノートの並びが同じ確保 (`Arc`) かどうかだけを見る。ノートは読まない)。\n\
         - `plan_tempo_alternating` — テンポを 120 と 180 BPM のあいだで行き来したあと (長さ 0.00005 拍。120 BPM では\n  \
         1 フレームより長く、180 BPM では短い)。索引の分かれ方が変わるが、クリップごとに分かれ方の違う索引を 2 つまで\n  \
         控えているので、行き来するだけなら作り直さない (worst は、2 つめの分かれ方を初めて作る 1 回)。\n\
         \n\
         | 例 | トラック | ノート | 回数 | median µs | worst µs |\n\
         | --- | ---: | ---: | ---: | ---: | ---: |\n\
         {builds}\
         \n\
         ## データ\n\
         \n\
         `scripts/bench.sh` が比較に使う。\n\
         \n\
         {JSON_OPEN}{json}{JSON_CLOSE}\n",
        date = report.date,
        commit = report.commit,
        cpu = report.cpu,
        os = report.os,
        load = match report.load_average {
            None => "-".to_owned(),
            Some(load) if load > BUSY_LOAD => format!(
                "{load} — **暫定**: ほかの処理が動いている機械で測った (load average が {BUSY_LOAD} を超えている)。\
                 時間の数値は遅いほうへ揺れている。静かな機械で `scripts/bench.sh --update` し直すこと"
            ),
            Some(load) => load.to_string(),
        },
        rows = rows.concat(),
        builds = builds.concat(),
        json = serde_json::to_string_pretty(report)?,
    ))
}

#[derive(Debug)]
pub enum BaselineError {
    /// JSON のブロックがない。
    NoData,
    Json(serde_json::Error),
    /// 結果の形がいまと違う。
    Schema(u32),
}

impl std::fmt::Display for BaselineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fix = "scripts/bench.sh --update で作り直してください (手で書き換えない)";
        match self {
            Self::NoData => write!(
                f,
                "基準値のファイルに ```json のブロックがありません。{fix}"
            ),
            Self::Json(e) => write!(f, "基準値のデータを読めません ({e})。{fix}"),
            Self::Schema(found) => write!(
                f,
                "基準値の形が古いか新しすぎます (schema {found}、いまは {SCHEMA})。{fix}"
            ),
        }
    }
}

impl std::error::Error for BaselineError {}

/// 結果の形の番号だけ。
#[derive(Deserialize)]
struct Versioned {
    schema: u32,
}

/// [`baseline_markdown`] が書いたファイルから、結果を取り出す。
///
/// # Errors
///
/// データのブロックがない、読めない、結果の形がいまと違うとき。
pub fn parse_baseline(markdown: &str) -> Result<Report, BaselineError> {
    let (_, rest) = markdown
        .split_once(JSON_OPEN)
        .ok_or(BaselineError::NoData)?;
    let (json, _) = rest.split_once(JSON_CLOSE).ok_or(BaselineError::NoData)?;
    // 形の番号を先に見る (古い形のデータは、いまの項目がそろっていないので、全体としては読めない)。
    let Versioned { schema } = serde_json::from_str(json).map_err(BaselineError::Json)?;
    if schema != SCHEMA {
        return Err(BaselineError::Schema(schema));
    }
    serde_json::from_str(json).map_err(BaselineError::Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: Plan = Plan {
        start: 0,
        frames: 1_024,
        runs: 2,
        warm_up: Duration::ZERO,
        expect: Expect::Sound,
        moving: false,
        ringing: None,
        song: false,
    };

    fn report(cases: Vec<CaseReport>) -> Report {
        Report {
            schema: SCHEMA,
            mode: Mode::Full,
            date: "2026-01-01".to_owned(),
            commit: "abc1234".to_owned(),
            cpu: "Test CPU".to_owned(),
            os: "TestOS 1".to_owned(),
            load_average: Some(1.5),
            sample_rate: SAMPLE_RATE,
            cases,
            builds: vec![BuildReport {
                name: "plan_scattered_fresh".to_owned(),
                tracks: 64,
                notes: 262_144,
                runs: 21,
                median_us: 30_000.0,
                worst_us: 40_000.0,
            }],
        }
    }

    fn measured() -> Report {
        let session = session("demo_drop").expect("build").expect("known");
        let mut case = measure("demo_drop", &session, TINY).expect("measure");
        case.peak_rss_bytes = Some(8 << 20);
        report(vec![case])
    }

    /// どのブロックも、締め切りの半分で終わった計測。締め切りとの比べ方を確かめるのに使う: 測ったままの時間だと、混んだ Mac では、
    /// はじめから締め切りを超えていることがある。
    fn on_time() -> Report {
        let mut report = measured();
        for block in &mut report.cases[0].blocks {
            block.median_block_us = block.deadline_us / 2.0;
            block.worst_block_us = block.deadline_us / 2.0;
            block.worst_block_load = 0.5;
        }
        report
    }

    #[test]
    fn every_case_builds_and_has_a_plan_that_divides_into_whole_blocks() {
        let names = case_names().expect("names");
        assert!(names.len() > 2);
        for name in &names {
            for mode in [Mode::Full, Mode::Smoke] {
                let plan = plan(name, mode);
                assert!(plan.runs > 0, "{name}");
                for block in BLOCK_SIZES {
                    assert!(
                        plan.frames > 0 && plan.frames.is_multiple_of(block),
                        "{name}"
                    );
                }
            }
        }
        assert!(session("no such case").expect("build").is_none());
    }

    /// 上限の数のトラックが鳴るものは、1 回が長い。軽いもののための回数 (50) で測ると、1 つで何分もかかる。
    #[test]
    fn a_full_project_is_never_measured_as_often_as_a_light_one() {
        for name in case_names().expect("names") {
            let runs = plan(&name, Mode::Full).runs;
            let tracks = session(&name)
                .expect("build")
                .expect("known")
                .project()
                .tracks
                .len();
            assert!(tracks < MAX_TRACKS || runs <= 10, "{name}: {runs} runs");
        }
    }

    #[test]
    fn measuring_reports_each_block_size_against_its_deadline() {
        let case = &measured().cases[0];
        assert_eq!((case.tracks, case.audio_seconds), (6, 0.02133));
        assert!(case.notes > 0 && case.peak_db.is_some_and(f64::is_finite));
        let frames: Vec<usize> = case.blocks.iter().map(|b| b.block_frames).collect();
        assert_eq!(frames, BLOCK_SIZES);
        for block in &case.blocks {
            assert!(block.realtime_factor > 0.0);
            assert!(block.p99_block_us <= block.worst_block_us_any_run);
            assert!(block.median_block_us <= block.worst_block_us_any_run);
            assert!(block.worst_block_us <= block.worst_block_us_any_run);
            assert!(
                (block.worst_block_load - block.worst_block_us / block.deadline_us).abs() < 1e-3
            );
        }
        assert_eq!(case.blocks[0].deadline_us, 2666.7);
        assert_eq!(case.blocks[1].deadline_us, 10666.7);
    }

    #[test]
    fn silence_and_plans_that_split_a_block_are_refused() {
        let demo = Session::demo();
        assert_eq!(measure("x", &demo, TINY), Err(MeasureError::Silent));
        let odd = Plan {
            frames: 1_000,
            ..TINY
        };
        let playing = session("solo_saw").expect("build").expect("known");
        assert_eq!(measure("x", &playing, odd), Err(MeasureError::BadPlan(odd)));
    }

    /// 鳴らないノートだけのプロジェクトは、無音であることと、中央値が締め切りに間に合うことを確かめる。
    #[test]
    fn rows_that_measure_silence_must_stay_silent_and_within_the_deadline() {
        for name in [WAITING, UNHEARD] {
            let plan = plan(name, Mode::Smoke);
            assert_eq!(plan.expect, Expect::Silence);
            assert_eq!(
                super::plan(name, Mode::Full).expect,
                Expect::SilenceWithinDeadline
            );
            let session = session(name).expect("build").expect("known");
            // 計測する長さ (基準値を作るときのもの) のあいだ、1 音も出ない。
            let full = super::plan(name, Mode::Full).frames;
            let audio = aoto_engine::render_offline(
                session.project(),
                session.runtime(),
                SAMPLE_RATE,
                full,
            );
            assert!(audio.iter().all(|sample| *sample == 0.0), "{name}");
            let case = measure(name, &session, plan).expect("measure");
            assert_eq!(case.peak_db, None);
            assert!(case.notes >= aoto_core::MAX_NOTES_PER_CLIP);
        }
        // 音が出るプロジェクトを無音として測ると断る。
        let playing = session("solo_saw").expect("build").expect("known");
        let silent = Plan {
            expect: Expect::Silence,
            ..TINY
        };
        assert_eq!(measure("x", &playing, silent), Err(MeasureError::NotSilent));

        // 中央値が締め切りを超えたブロックは失敗になる (worst だけが超えても失敗にはしない)。
        let mut blocks = on_time().cases[0].blocks.clone();
        blocks[0].worst_block_us = blocks[0].deadline_us * 2.0;
        assert_eq!(first_late(&blocks), None);
        blocks[1].median_block_us = blocks[1].deadline_us + 1.0;
        let late = first_late(&blocks).expect("late");
        assert_eq!(
            late,
            MeasureError::Late {
                block_frames: 512,
                median_us: 10667.7,
                deadline_us: 10666.7
            }
        );
        assert!(late.to_string().contains("plan.rs"), "{late}");
    }

    /// 計画を作る時間の例: どれも上限いっぱいのプロジェクトで、音量の編集は索引を使い回し、
    /// テンポの行き来は作り直す (測る時間の意味が、名前のとおりであること)。
    #[test]
    fn the_plan_build_cases_measure_what_their_names_say() {
        let names: Vec<&str> = Build::ALL.iter().map(|build| build.name()).collect();
        assert_eq!(
            names,
            [
                "plan_scattered_fresh",
                "plan_scattered_gain_edit",
                "plan_tempo_alternating",
                "plan_song_on_one_track",
                "plan_song_on_all_tracks"
            ]
        );
        for build in Build::ALL {
            let report = measure_build(build, Mode::Smoke).expect("measure");
            assert_eq!(
                (report.tracks, report.notes, report.runs),
                match build {
                    Build::Fresh | Build::GainEdit | Build::TempoAlternating => {
                        (MAX_TRACKS, MAX_TRACKS * aoto_core::MAX_NOTES_PER_CLIP, 2)
                    }
                    Build::SongOnOneTrack => (1, aoto_core::MAX_PLACEMENTS * 64, 2),
                    Build::SongOnAllTracks => (MAX_TRACKS, aoto_core::MAX_PLACEMENTS * 64, 2),
                },
                "{}",
                report.name
            );
            assert!(report.median_us > 0.0 && report.median_us <= report.worst_us);
        }

        // テンポの行き来は、索引の分かれ方を変える (120 BPM では長いノート、180 BPM では短いノート)。
        let mut session = Build::TempoAlternating.session().expect("build");
        let mut planner = Planner::new(SAMPLE_RATE);
        let mut plan = |session: &Session| {
            planner
                .plan(Generation::FIRST, session.project(), session.runtime())
                .expect("room")
        };
        let same_index = |a: &RenderPlan, b: &RenderPlan| {
            std::ptr::eq(
                a.clips().next().expect("clip"),
                b.clips().next().expect("clip"),
            )
        };
        let slow = plan(&session);
        session
            .dispatch(&Command::TempoSet { bpm: 180.0 })
            .expect("tempo");
        let fast = plan(&session);
        assert!(!same_index(&slow, &fast), "作り直すはず");
        // 音量の編集は、使い回す。
        session
            .dispatch(&Command::tune(1, ParamId::GainDb, -47.0))
            .expect("gain");
        assert!(same_index(&fast, &plan(&session)), "使い回すはず");
    }

    #[test]
    fn the_baseline_file_round_trips() {
        let report = measured();
        let markdown = baseline_markdown(&report).expect("markdown");
        assert_eq!(parse_baseline(&markdown).expect("parse"), report);
        assert!(markdown.contains("| `demo_drop` | 6 |"), "{markdown}");
        assert!(
            markdown.contains("| `plan_scattered_fresh` | 64 | 262144 | 21 | 30000 | 40000 |"),
            "{markdown}"
        );

        assert!(matches!(
            parse_baseline("# no data"),
            Err(BaselineError::NoData)
        ));
        let old = markdown.replace(&format!("\"schema\": {SCHEMA}"), "\"schema\": 0");
        assert!(matches!(
            parse_baseline(&old),
            Err(BaselineError::Schema(0))
        ));
        // 古い形 (いまの項目がない) も、「読めない」ではなく「形が古い」と知らせる。
        assert!(matches!(
            parse_baseline("```json\n{\"schema\": 2, \"cases\": []}\n```"),
            Err(BaselineError::Schema(2))
        ));
    }

    #[test]
    fn the_same_numbers_are_not_a_regression() {
        let report = measured();
        let comparison = compare(&report, &report);
        assert_eq!(comparison.regressions, Vec::<String>::new());
        assert_eq!(comparison.rows.len(), BLOCK_SIZES.len() + 2);
        let text = comparison_text(&report, &report, "docs/perf-baseline.md");
        assert!(text.contains("ok: 基準からの後退はありません"), "{text}");
        assert!(!text.contains("CPU が基準と違います"), "{text}");
    }

    #[test]
    fn slower_rendering_later_blocks_more_memory_and_missed_deadlines_are_flagged() {
        let baseline = on_time();
        let within = {
            let mut report = baseline.clone();
            for block in &mut report.cases[0].blocks {
                block.realtime_factor *= 0.85;
                block.worst_block_us *= 1.4;
            }
            report.cases[0].peak_rss_bytes = Some(9 << 20);
            report
        };
        assert_eq!(
            compare(&baseline, &within).regressions,
            Vec::<String>::new()
        );

        let mut slower = baseline.clone();
        slower.cases[0].blocks[0].realtime_factor *= 0.7;
        slower.cases[0].blocks[1].worst_block_us *= 1.6;
        slower.cases[0].peak_rss_bytes = Some(10 << 20);
        let regressions = compare(&baseline, &slower).regressions;
        assert_eq!(regressions.len(), 3, "{regressions:?}");
        assert!(regressions[0].starts_with("demo_drop / 128: realtime factor"));
        assert!(regressions[1].starts_with("demo_drop / 512: worst block"));
        assert!(regressions[2].starts_with("demo_drop: peak RSS 8.0 -> 10.0 MiB (+25%)"));

        let mut late = baseline.clone();
        late.cases[0].blocks[0].worst_block_load = 1.1;
        let regressions = compare(&baseline, &late).regressions;
        assert_eq!(regressions.len(), 1, "{regressions:?}");
        assert!(regressions[0].contains("締め切り"), "{regressions:?}");

        assert_eq!(compare(&baseline, &slower).regressed_cases, ["demo_drop"]);

        // 計画を作る時間: 1.5 倍までは揺れ、それを超えたら後退。基準にない例は、そう知らせる。
        let mut building = baseline.clone();
        building.builds[0].median_us *= 1.4;
        assert_eq!(
            compare(&baseline, &building).regressions,
            Vec::<String>::new()
        );
        building.builds[0].median_us = baseline.builds[0].median_us * 1.6;
        let comparison = compare(&baseline, &building);
        assert_eq!(comparison.regressed_builds, ["plan_scattered_fresh"]);
        assert_eq!(comparison.regressions.len(), 1, "{comparison:?}");
        assert!(
            comparison.regressions[0].starts_with(
                "plan_scattered_fresh: 計画を作る時間 (median) 30000 -> 48000 us (+60%)"
            ),
            "{comparison:?}"
        );
        building.builds[0].name = "plan_new".to_owned();
        assert_eq!(compare(&baseline, &building).missing, ["plan_new"]);

        // 測り直して良いほうを残すと、外乱で遅く出ただけの項目は消える。
        let mut retried = slower.clone();
        retried.cases[0].keep_best(&baseline.cases[0]);
        assert_eq!(retried, baseline);
        retried.cases[0].keep_best(&slower.cases[0]);
        assert_eq!(retried, baseline);

        let text = comparison_text(&baseline, &slower, "docs/perf-baseline.md");
        assert!(
            text.contains("warning: 基準より落ちた項目が 3 つ"),
            "{text}"
        );
        assert!(text.contains("scripts/bench.sh --update"), "{text}");
    }

    #[test]
    fn a_different_machine_and_cases_without_a_baseline_are_called_out() {
        let baseline = measured();
        let mut current = baseline.clone();
        current.cpu = "Another CPU".to_owned();
        current.cases[0].name = "new_case".to_owned();
        let text = comparison_text(&baseline, &current, "docs/perf-baseline.md");
        assert!(text.contains("CPU が基準と違います"), "{text}");
        assert!(
            text.contains("基準にない項目があります (new_case)"),
            "{text}"
        );
    }

    #[test]
    fn the_committed_baseline_is_readable_and_was_measured_in_full() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/perf-baseline.md");
        let markdown = std::fs::read_to_string(&path).expect("docs/perf-baseline.md");
        let baseline =
            parse_baseline(&markdown).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            baseline.mode,
            Mode::Full,
            "基準値は scripts/bench.sh --update (smoke ではない) で作ってください"
        );
    }
}
