//! 音声の流れの持ち主。何を開くか・開けなかったらどうするか・いつ開き直すか・何を知らせるかを、ここで決める。
//!
//! デバイスには [`Backend`] を通してしか触らないので、ここにあるものはすべて、デバイスなしで検査できる
//! (`audio_tests.rs` が、テスト用の層 `audio_devices::mock` と、にせの時計で動かす)。
//!
//! # 状態
//!
//! ```text
//!             launch / audio_restart / audio_set            流れが届けた知らせ (刻みで読む)
//!  stopped ─────────────────────────────▶ running ──────────────────────────────▶ failed(理由)
//!     │ audio_set (設定を覚えるだけ)        ▲   ▲   デバイスがいない → device_lost         │
//!     └────────────────────────────────────┘   │   レートが外から変わった・既定が替わった │
//!                                              │   チャンネル数が外から変わった           │
//!                                              │     → invalidated                      │
//!                                              └── 開き直し (1 度めはすぐ。だめなら 250 ms から倍々に待って、
//!                                                  合わせて MAX_ATTEMPTS 回。使い切ったら audio_restart を待つ)
//! ```
//!
//! - **流れは、いつも 1 つまで。** 新しい流れを開く前に、前の流れを止める。`running` なのは、流れを持っているときだけ。
//! - **止まったと確かめてから、次を開く。** 取っ手を捨てただけでは、止まったことにしない (デバイスの層は、コールバックを
//!   すぐ壊すとは限らない。`audio.rs` の「流れを止めるとき」): 止めるよう頼み、取っ手を捨て、コールバックが「止まった」と
//!   答えるのを [`CLOSE_WAIT`] まで待つ。答えたら、コールバックが持っていたエンジン・計画の受け口・残っていた計画を
//!   ここで引き取って解放し、再生位置を読む。答えなければ、次の流れは開かない (`failed(not_stopped)`。刻みのたびに
//!   確かめ直し、答えたら、ふつうの開き直しの手順で開く)。前の流れと次の流れが、同時に音を出すことはない。
//! - **流れ 1 つに、受け渡しの対を 1 つ。** 計画は、どれもここ (制御側) で解放される。開き直すたびに、新しい対・新しい
//!   エンジンを作り、いまの文書の計画を、開いたレートで作って渡す。
//! - **続きは、位置と「どこまで当てたか」で引き継ぐ。** 止まった流れのエンジンが最後に当てた文書と世代、位置、カウントインを
//!   どこまで数えたか ([`Resume`]) を、新しい流れのエンジンに渡す ([`carry_over`]、`Engine::resume`)。だから、流れが
//!   ないあいだの頭出し・停止・別の文書は、次の流れの最初のコールバックで効き、数えている途中のカウントインは残りを数える。
//!   位置は、拍そのもの (tick に満たない端数まで。それより前の拍のイベントは、もう起きている)。フレームの数に
//!   直してから渡さないので、新しい流れが鳴り出す前にテンポを変えても、拍は動かず、つなぎ目のノートを 2 度発音することも
//!   ない。鳴っていた音は、流れを止めたところで切れる (フェードはしない)。新しいエンジンは、その拍で鳴っているはずの
//!   ノートを途中から鳴らし、フィルターなどのデバイスの状態は、まっさらから始まる。
//! - **止まっているあいだも、編集はできる。** 流れがなければ、計画は作らない。開けたときに、そのときの文書を鳴らす。
//! - **位置の訂正は、変更 1 つにつき 1 度。** 依頼への答えは、音声スレッドがその変更を当てる前に作る。だから、位置に関わる
//!   変更 (と、流れの開け閉め) のあとは、当たったと確かめた刻みで、画面に位置を 1 度だけ知らせる
//!   ([`Controller::take_correction`])。フレームごと・拍ごとの知らせはない。
//! - **立て直し。** デバイスがいなくなったら `failed(device_lost)`。設定が「既定についていく」なら、いまの既定の出力を開く。
//!   デバイスを固定してあれば、ほかへは移らず、同じデバイスが戻るのを待つ。既定についていく流れは、既定が替わったら
//!   そちらへ移る。レートが外から変えられたら、デバイスのいまのレートで開き直す (選んであるレートへ、勝手に戻さない。
//!   覚えているのは、そのデバイスについてだけ: ほかのデバイスへ移ったら、選んであるレートで開く)。
//!   選んであるレート・バッファ・出力チャンネルの組を、移った先のデバイスが受け付けなければ、デバイスの既定 (組は `1/2`) で
//!   開く (設定は変えない)。チャンネル数が外から変えられたときも、同じ手順で開き直す。どちらも、受け付けるデバイスに
//!   戻ったときには、選んであるもので開く。
//! - **出力チャンネルの組だけを替えるときは、流れを止めない** ([`Link::route`])。次のコールバックが、頭から新しい組に書く:
//!   音は途切れず、位置も、鳴っているノートも、デバイスの状態もそのまま。ほかの項目も替わるなら、ほかの設定と同じく
//!   開き直す。
//! - **デバイスの層が知らせてこないことは、自分で見る** (`audio_devices.rs` の先頭)。刻みのたびに、動いている流れの
//!   デバイスのいまのレートとチャンネル数を読んで、開いたときのものと比べる。開いたあとで、既定の出力を 1 度確かめる。開き直しを
//!   使い切ったあと、設定が「既定についていく」なら、刻みのたびに既定の出力を読み、替わったら、もう 1 度だけ試す
//!   (つなぎ直したヘッドホンは、開き直しを頼まなくても戻る。固定したデバイスは、`audio_restart` を待つ)。
//!   どれも、デバイス 1 つを尋ねるだけで、一覧は調べない。
//! - **開き直しの回数は、設定ごと。** 設定を変えて開けたら、数え直す。
//! - **断った依頼は、何も変えない** (状態も、状態の番号も、開き直しの予定も)。`audio_set` は、デバイスの一覧に照らして
//!   検査してから、流れに触る。流れが動いていないときは、開けなければ断る (止めた流れが無いので、何も変わっていない)。
//! - **受け付けたのに開けなかったときは、断りではなく、答えで知らせる** ([`AudioOutcome::Reverted`])。動いていた流れを
//!   1 度止めているので、「何も変わっていない」とは言えない: 設定は変えず、前の設定で開き直す (それも開けなければ
//!   `failed` になり、開き直しを予定する)。
//! - **入力は、録音しているか、聞いているあいだだけ開く** ([`Inputs`])。出力の流れとは別に 1 つまでで、録音とモニターで分け合い、入力の設定だけを変えても、
//!   出している音は止まらない (次の録音から効く)。出力の流れを止める・開き直すと、録音はそこで終わる: 曲の位置を決める時計が、
//!   そこで途切れる。入力がいなくなっても、出力には触らない。
//! - **入力の音をスピーカーに出すのは、頼まれた文書のあいだだけ** ([`Controller::listen`])。頼まれたことを覚えているのは、ここ
//!   ([`Controller`] の `consents`) だけで、ファイルにも設定にも書かない: 起動したあと・文書を開いたあとは、いつも「頼まれていない」。
//!   トラックに保存してある `auto`・`in` は、頼まれたあとに、どこで聞くかを決めるだけ。入力を使えなくなったときも、頼まれていない
//!   ところへ戻る (つなぎ直したマイクが、誰も見ていないところで鳴り出さない)。
//! - **設定ファイルに書くのは、`App` の錠の外** ([`Controller::take_unsaved`] / [`Controller::saved`]。`main.rs` の
//!   `AppState::save_preferences`)。ディスクまで届くのを待つあいだ、編集を止めない。
//!
//! どの移り変わりも、出来事 ([`AudioEvent`]) として状態に残り、画面には `notify` で、CLI には `audio-status` で届く。
//! 解決するまで消えない注意 (設定ファイルが読めなかった・書けなかった) は、出来事とは別に、状態の `warnings` に出し続ける。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aoto_app::surface::Sight;
use aoto_app::{Acknowledged, AudioAsk, Document, InputEnd, Play, Sound};
use aoto_core::{
    Bpm, DeviceId, Generation, LaunchReport, SampleFrame, SampleRate, TakeEnd, MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ,
};
use aoto_engine::exchange::{exchange, Capacity, Sender};
use aoto_engine::launch::Launches;
use aoto_engine::live::LiveDeed;
use aoto_engine::loudness::heard::{self, Loud};
use aoto_engine::marks::PlayedMark;
use aoto_engine::meters::{Follower, Level, Missing, Reading};
use aoto_engine::monitor::Dial;
use aoto_engine::plan::{Crowded, Planner, RenderPlan, Stamp};
use aoto_engine::preview::Booth;
use aoto_engine::record::AskedAt;
use aoto_engine::route::key_waits;
use aoto_engine::transport::{Resume, TransportPlan};
use aoto_engine::voices::VOICES_PER_TRACK;
use aoto_ipc::{
    AudioDevice, AudioEvent, AudioEventKind, AudioFailure, AudioOutcome, AudioRefusal,
    AudioRefusalReason, AudioReport, AudioRetry, AudioSettings, AudioState, AudioStatus,
    AudioStream, AudioWarning, BufferChoice, ChannelPair, DeviceChoice, Heard, InputChange,
    LiveLoudness, Meter, Meters, MidiInputs, MonitorState, Monitoring, RateChoice, Reduction,
};

use aoto_recording::{Husk, Reel};

use crate::audio::{Desk, Fault, Link, Renderer, Returned};
use crate::audio_devices::{Backend, OpenConfig, OpenError, Stream};
use crate::audio_input::{self, Inputs, Wish};
use crate::consent::Consents;
use crate::deck::Deck;
use crate::live::Hub;
use crate::midi;
use crate::preferences::{Preferences, Settings};
use crate::previews::Previews;
use crate::scroll::{room, Reader, Scroll};

/// 音声スレッドの手もとに同時に置ける計画の数。コールバック 1 回のあいだに通る依頼がこれより多いと、
/// あふれたぶんは制御側で待ち、いちばん新しいものだけが次に送られる。
const PLAN_CAPACITY: Capacity = Capacity::of::<16>();

/// まだ 1 度もデバイスを開いていないときに、計画を作る係が仮定するサンプルレート。
const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// 自分でやる開き直しの回数の上限 (1 度めは、すぐ)。使い切ったら、`audio_restart` を待つ。
pub const MAX_ATTEMPTS: u32 = 6;

/// 流れがこれだけ動き続けたら、開き直しの回数を数え直す (ミリ秒)。
/// これより短いあいだに知らせが続く (開いてはすぐ無効になる) ときは、回数を使い切って止まる。
pub const STABLE_MS: u64 = 5_000;

/// 流れの取っ手を捨ててから、コールバックが「止まった」と答えるのを待つ時間の上限。
/// ふつうは、取っ手を捨てた時点で答えている (待たない)。デバイスの層がコールバックを壊すのを遅らせているときは、
/// 次のコールバック (バッファ 1 つぶんの時間) で答える。
pub const CLOSE_WAIT: Duration = Duration::from_millis(500);

/// `attempt` 度めの開き直しの前に待つ時間 (ミリ秒)。1 度めはすぐ、2 度めから 250 ms、倍々に、4 秒まで。
/// [`MAX_ATTEMPTS`] を超えたら、もうやらない (`None`)。
#[must_use]
pub fn delay_before(attempt: u32) -> Option<u64> {
    match attempt {
        0 => None,
        1 => Some(0),
        attempt if attempt <= MAX_ATTEMPTS => {
            Some(250u64.saturating_mul(1 << (attempt - 2).min(4)).min(4_000))
        }
        _ => None,
    }
}

/// 設定を、デバイスにどこまで合わせてもらうか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// 利用者が選んだもの (`audio_set`): デバイスが受け付けないレート・バッファ・組は断る。
    Exact,
    /// 起動と立て直し: デバイスが受け付けないレート・バッファ・組は、デバイスの既定にする (デバイスは替えない)。
    BestEffort,
}

/// 開くと決めたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub config: OpenConfig,
    /// デバイスの、人が読む名前。
    pub name: String,
    /// 左右を出す組。モノラルのデバイスでは `None` (左右の平均を、その 1 チャンネルに出す)。
    pub pair: Option<ChannelPair>,
    /// 選んであるレート・バッファ・組のどれかを、デバイスの既定に替えたか ([`Fit::BestEffort`] のときだけ)。
    pub fell_back: bool,
}

/// エンジンが鳴らせなかったノートが `count` 個あったことを知らせる文。なければ `None`。
#[must_use]
pub fn refused_notes(count: u64) -> Option<String> {
    (count > 0).then(|| {
        format!(
            "audio: {count} notes were not played (more than {VOICES_PER_TRACK} sounding voices \
             of one track were replaced within 1 ms)"
        )
    })
}

/// 鳴らせなかったノートがあれば、標準エラーに 1 行書く (制御側で呼ぶ)。
fn report_refused(count: u64) {
    if let Some(line) = refused_notes(count) {
        crate::report(format_args!("{line}"));
    }
}

/// エンジンが消した、有限でない値の知らせ。音は続くが、aoto の間違い。
#[must_use]
pub fn broken_frames(count: u64) -> Option<String> {
    (count > 0).then(|| {
        format!(
            "audio: aoto made broken numbers (NaN or infinity) in {count} frames and silenced them; \
             this is a bug in aoto, please report it"
        )
    })
}

/// 有限でない値があれば、標準エラーに 1 行書く (制御側で呼ぶ)。
fn report_broken(count: u64) {
    if let Some(line) = broken_frames(count) {
        crate::report(format_args!("{line}"));
    }
}

fn refusal(reason: AudioRefusalReason, message: String) -> AudioRefusal {
    AudioRefusal { reason, message }
}

/// `settings` を、いまのデバイスの一覧 `devices` に照らして、開く流れにする。デバイスには触らない。
///
/// # Errors
///
/// 既定の出力がない、固定したデバイスがいない、([`Fit::Exact`] のとき) レートかバッファをデバイスが受け付けないか、
/// 出力チャンネルの組がデバイスに無い。
pub fn resolve(
    settings: &AudioSettings,
    devices: &[AudioDevice],
    fit: Fit,
) -> Result<Resolved, AudioRefusal> {
    let device = match &settings.device {
        DeviceChoice::Default => {
            devices
                .iter()
                .find(|device| device.is_default)
                .ok_or_else(|| {
                    refusal(
                        AudioRefusalReason::NoDevice,
                        "there is no default output device".to_owned(),
                    )
                })?
        }
        DeviceChoice::Id(id) => {
            devices
                .iter()
                .find(|device| device.id == *id)
                .ok_or_else(|| {
                    refusal(
                        AudioRefusalReason::UnknownDevice,
                        format!(
                            "there is no output device \"{id}\" (it may have been unplugged): \
                     list the devices again with audio-devices"
                        ),
                    )
                })?
        }
    };
    let mut fell_back = false;
    // デバイスのいまのレートが、エンジンの扱える範囲の外なら、「デバイスに任せる」では開かない: 開くと、エンジンは
    // 範囲の端のレートで鳴らし、デバイスは別のレートで出す。
    let own_rate = || {
        if (MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&device.sample_rate) {
            Ok(device.sample_rate)
        } else {
            Err(refusal(
                AudioRefusalReason::UnsupportedSampleRate,
                format!(
                    "\"{}\" is running at {} Hz, outside what aoto renders ({MIN_SAMPLE_RATE_HZ} to \
                     {MAX_SAMPLE_RATE_HZ} Hz): choose one of {:?} with --sample-rate",
                    device.name, device.sample_rate, device.sample_rates
                ),
            ))
        }
    };
    let sample_rate = match settings.sample_rate {
        RateChoice::Default => own_rate()?,
        RateChoice::Hz(hz) if device.sample_rates.contains(&hz) => hz,
        RateChoice::Hz(hz) => match fit {
            Fit::Exact => {
                return Err(refusal(
                    AudioRefusalReason::UnsupportedSampleRate,
                    format!(
                        "\"{}\" does not take {hz} Hz: it takes {:?}",
                        device.name, device.sample_rates
                    ),
                ));
            }
            Fit::BestEffort => {
                fell_back = true;
                own_rate()?
            }
        },
    };
    let fits = |frames: u32| {
        device
            .buffer_frames
            .is_some_and(|range| (range.min..=range.max).contains(&frames))
    };
    let buffer = match settings.buffer {
        BufferChoice::Default => None,
        BufferChoice::Frames(frames) if fits(frames) => Some(frames),
        BufferChoice::Frames(frames) => match fit {
            Fit::Exact => {
                let takes = device.buffer_frames.map_or_else(
                    || "it only takes its default size".to_owned(),
                    |range| format!("it takes {} to {} frames", range.min, range.max),
                );
                return Err(refusal(
                    AudioRefusalReason::UnsupportedBuffer,
                    format!(
                        "\"{}\" does not take a buffer of {frames} frames: {takes}",
                        device.name
                    ),
                ));
            }
            Fit::BestEffort => {
                fell_back = true;
                None
            }
        },
    };
    let pair = if settings.pair.is_on(device.channels) {
        Some(settings.pair)
    } else {
        // モノラルのデバイスには、組が無い。既定の `1/2` は、どのデバイスでも選べる (モノラルでは、左右の平均)。
        if settings.pair != ChannelPair::FIRST {
            match fit {
                Fit::Exact => {
                    return Err(refusal(
                        AudioRefusalReason::UnsupportedPair,
                        no_such_pair(device, settings.pair),
                    ));
                }
                Fit::BestEffort => fell_back = true,
            }
        }
        ChannelPair::all(device.channels).next()
    };
    Ok(Resolved {
        config: OpenConfig {
            device: device.id.clone(),
            as_default: settings.device == DeviceChoice::Default,
            sample_rate,
            channels: device.channels,
            buffer,
        },
        name: device.name.clone(),
        pair,
        fell_back,
    })
}

/// `pair` が `device` に無いことを言う文。選べる組を添える。
fn no_such_pair(device: &AudioDevice, pair: ChannelPair) -> String {
    let first = ChannelPair::FIRST;
    let takes = match ChannelPair::all(device.channels).last() {
        None => format!("it is mono, so only {first} can be chosen (mixed to its one channel)"),
        Some(last) if last == first => format!("it only has {first}"),
        Some(last) => format!("it has {first} to {last}"),
    };
    format!(
        "\"{}\" has no output channels {pair} (it has {} channels): {takes}",
        device.name, device.channels
    )
}

/// 立て直しのときに、開く流れを決められなかった理由を、状態の理由にする。
const fn failure_of(reason: AudioRefusalReason) -> AudioFailure {
    match reason {
        AudioRefusalReason::UnknownDevice => AudioFailure::DeviceLost,
        AudioRefusalReason::NoDevice => AudioFailure::NoDevice,
        AudioRefusalReason::UnsupportedSampleRate
        | AudioRefusalReason::UnsupportedBuffer
        | AudioRefusalReason::UnsupportedPair => AudioFailure::Unsupported,
        AudioRefusalReason::NeedsApp
        | AudioRefusalReason::EmptyChange
        | AudioRefusalReason::DevicesUnavailable
        | AudioRefusalReason::MetersBusy
        | AudioRefusalReason::UnknownMidiInput
        | AudioRefusalReason::MidiUnavailable
        | AudioRefusalReason::BadMidi
        | AudioRefusalReason::NotPlaying
        | AudioRefusalReason::InputBusy
        | AudioRefusalReason::UnsupportedInput
        | AudioRefusalReason::BadOffset
        | AudioRefusalReason::PermissionDenied
        | AudioRefusalReason::InputLost
        | AudioRefusalReason::Precondition
        | AudioRefusalReason::StaleListen
        | AudioRefusalReason::Recording
        | AudioRefusalReason::SoundNotAnswering
        | AudioRefusalReason::BadLevel
        | AudioRefusalReason::PadSilent
        | AudioRefusalReason::OpenFailed => AudioFailure::OpenFailed,
    }
}

/// 止まった流れ (`from_rate` Hz) が残した `resume` を、`to_rate` Hz の流れが続けるところにする。
///
/// 位置・数えた拍・当てたものは、そのまま渡す (tick に満たない端数まで。新しい流れのエンジンは、最初のブロックの頭を、その拍にする)。
/// フレーム (再生を始めてからの時間) は、レートの比で直す。拍を、フレームから数え直すことはしない: テンポを変えた
/// あとの拍は、フレームからは求まらない。
#[must_use]
pub fn carry_over(resume: &Resume, from_rate: u32, to_rate: u32) -> Resume {
    let scaled =
        u128::from(resume.frame.get()) * u128::from(to_rate) / u128::from(from_rate.max(1));
    Resume {
        frame: SampleFrame::new(u64::try_from(scaled).unwrap_or(u64::MAX)),
        ..*resume
    }
}

/// 画面に、位置を 1 度知らせる予定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Correction {
    /// 予定はない。
    Settled,
    /// 音声スレッドが、この計画か、それより新しいものを当てたら。
    After(Stamp),
    /// 流れが止まった: 次の刻みで。
    Now,
}

/// 計画のうち、再生位置の進み方を決めるもの。これが前に送った計画と違えば、当たったあとで位置を知らせる。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Course {
    document: Generation,
    bpm: Bpm,
    transport: TransportPlan,
}

impl Course {
    fn of(plan: &RenderPlan) -> Self {
        Self {
            document: plan.generation(),
            bpm: plan.bpm(),
            // メトロノームの音は、位置を変えない。
            transport: TransportPlan {
                click: false,
                click_gain: 0.0,
                ..*plan.transport()
            },
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "見せる値。大きさは、f32 で足りる細かさ"
)]
fn loudness_of(heard: heard::Heard) -> LiveLoudness {
    let short = |own: Option<f64>| own.map(|own| own as f32);
    LiveLoudness {
        momentary_lufs: short(heard.momentary),
        short_term_lufs: short(heard.short_term),
        integrated_lufs: short(heard.integrated),
        true_peak_db: short(heard.true_peak),
        missing_ms: u32::try_from(heard.missed.saturating_mul(100)).unwrap_or(u32::MAX),
    }
}

/// 流れ 1 つの、制御側が持つもの。流れ 1 つにつき 1 組で、使い回さない。
struct Wire {
    /// 計画を送る口。コールバックが持っていた受け口を引き取って解放したあとで、捨てる。
    sender: Sender<RenderPlan>,
    link: Arc<Link>,
    /// コールバックが止まるときに返してくるもの (エンジンと、計画の受け口) の口。
    returned: Returned,
    sample_rate: u32,
}

/// 動いている流れ。
struct Live {
    /// 捨てると、デバイスの層に、止めるよう頼んだことになる。
    stream: Box<dyn Stream>,
    wire: Wire,
    resolved: Resolved,
    /// この流れのメーターを読む。読めなかったときのために、前に読めた値を持つ。
    meters: Follower,
}

/// 止まった流れの残り。デバイスの層がコールバックを壊すまで、ここで持っておく: 先に捨てると、最後の参照が
/// デバイスの層に残り、コールバックを壊すスレッドが解放することになる。
struct Retired {
    link: Arc<Link>,
    returned: Returned,
}

impl Retired {
    /// デバイスの層が、もう何も持っていないか (ここで捨てれば、ここで解放される)。
    fn released(&self) -> bool {
        Arc::strong_count(&self.link) == 1 && self.returned.is_released()
    }
}

/// 自分でやる開き直しの勘定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Recovery {
    /// 数え直してから、やった回数。
    made: u32,
    /// 次にやる時刻 (ミリ秒)。予定がなければ `None`。
    due: Option<u64>,
    /// 流れがこの時刻まで動き続けたら、回数を数え直す。
    stable_at: Option<u64>,
}

/// 開き直しを使い切ったあと、既定の出力が替わるのを見ているか。
enum Watch {
    /// 見ていない。
    Off,
    /// 見ている。中身は、使い切ったときの既定の出力 (無ければ `None`)。
    Since(Option<String>),
}

/// 音声の流れの持ち主。`App` の `Mutex` の中から呼ぶ (文書を受け取るため)。
pub struct Controller {
    /// 弾いた音の、送る側。流れを開くたびに、新しい列をつなぐ。
    hub: Arc<Hub>,
    /// 使う MIDI の入力。ここでは、設定ファイルに書くために覚えているだけ (開くのは [`crate::midi`])。
    midi: MidiInputs,
    backend: Box<dyn Backend>,
    preferences: Preferences,
    /// いまの時刻 (ミリ秒。進むだけ)。
    clock: Box<dyn Fn() -> u64 + Send>,
    /// 状態が変わるたびに、変わったあとの状態を受け取る。
    notify: Box<dyn FnMut(&AudioStatus) + Send>,
    settings: AudioSettings,
    state: AudioState,
    /// 起動したか。する前は、設定を変えても流れを開かない。
    launched: bool,
    live: Option<Live>,
    /// 止めるよう頼んだのに、止まったと答えていない流れ。あるあいだは、次の流れを開かない。
    stopping: Option<Wire>,
    /// 止まった流れのうち、デバイスの層が、まだコールバックを壊していないもの。
    retired: Vec<Retired>,
    /// 入力 (録音とモニター)。
    inputs: Inputs,
    /// 曲に録っている演奏の、印を読む口。
    marks: Option<Reader>,
    /// 入力の音をスピーカーに出してよいか ([`crate::consent`])。
    consents: Consents,
    /// 試し聞き。
    previews: Previews,
    /// マスターの聞こえる大きさ。流れを開き直しても続ける。
    loud: Loud,
    /// 最後に知らせた、聞いているかの状態。
    told_monitoring: Monitoring,
    /// 最後に送った計画の遅れ (フレーム)。
    ahead: u32,
    /// 止まったという答えを待つ時間の上限 ([`CLOSE_WAIT`])。
    close_wait: Duration,
    planner: Planner,
    /// いまの文書をまだ送っていないなら、その理由 (計画を作れなかった)。
    unsent: Option<Crowded>,
    /// 最後に止まった流れが残したものと、そのレート。どの流れも計画を当てていなければ `None`。
    resume: Option<(Resume, u32)>,
    /// 最後に送った計画の、位置の進み方。
    course: Option<Course>,
    correction: Correction,
    /// 最後に画面へ知らせたときの、鳴っている・待っているもの。変わったら、また知らせる。
    told: Launches,
    recovery: Recovery,
    /// レートが外から変えられたデバイス: そのデバイスの立て直しでは、選んであるレートではなく、デバイスのいまのレートで
    /// 開く。利用者が設定し直すか、開き直すまで。
    follow_device_rate: Option<String>,
    /// 開き直しを使い切ったときの、既定の出力 (設定が「既定についていく」のときだけ)。これが替わったら、もう 1 度だけ試す。
    watched_default: Watch,
    xruns: u32,
    serial: u32,
    events: VecDeque<AudioEvent>,
    /// 設定ファイルが読めなかったので、既定の設定で始めた。設定ファイルに書けるまで、出し続ける。
    preferences_reset: bool,
    /// 設定ファイルに書けなかった。書けるまで、出し続ける。
    preferences_not_saved: bool,
    /// まだ設定ファイルに書いていない設定。
    unsaved: Option<Settings>,
}

/// いまの UNIX 時刻 (ミリ秒)。画面の言う時刻 (`Date.now()`) と同じ時計。
fn unix_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.map_or(0, |since| since.as_millis());
    u64::try_from(since).unwrap_or(u64::MAX)
}

impl Controller {
    /// 設定ファイルを読んで、止まった状態から始める。読めなければ、既定の設定で始めて、出来事と注意に残す。
    pub fn new(
        backend: impl Backend + 'static,
        preferences: Preferences,
        clock: impl Fn() -> u64 + Send + 'static,
    ) -> Self {
        let loaded = preferences.load();
        let mut controller = Self {
            hub: Arc::new(Hub::default()),
            midi: loaded.settings.midi,
            backend: Box::new(backend),
            preferences,
            clock: Box::new(clock),
            notify: Box::new(|_| {}),
            settings: loaded.settings.audio,
            state: AudioState::Stopped,
            launched: false,
            live: None,
            stopping: None,
            retired: Vec::new(),
            inputs: Inputs::default(),
            marks: None,
            consents: Consents::default(),
            previews: Previews::new(loaded.settings.preview),
            loud: Loud::default(),
            told_monitoring: Monitoring::default(),
            ahead: 0,
            close_wait: CLOSE_WAIT,
            planner: Planner::new(DEFAULT_SAMPLE_RATE),
            unsent: None,
            resume: None,
            told: Launches::default(),
            course: None,
            correction: Correction::Settled,
            recovery: Recovery::default(),
            follow_device_rate: None,
            watched_default: Watch::Off,
            xruns: 0,
            serial: 0,
            events: VecDeque::new(),
            preferences_reset: false,
            preferences_not_saved: false,
            unsaved: None,
        };
        if let Some(warning) = loaded.warning {
            crate::report(format_args!("preferences reset to the defaults: {warning}"));
            controller.preferences_reset = true;
            controller.note(AudioEventKind::PreferencesReset);
        }
        controller
    }

    /// 状態が変わるたびに呼ぶもの (画面に知らせる)。`App` にもここにも戻らないこと。
    pub fn on_change(&mut self, notify: impl FnMut(&AudioStatus) + Send + 'static) {
        self.notify = Box::new(notify);
    }

    /// 止まったという答えを待つ時間の上限を変える (テストが、待たせない・長く待たせるために使う)。
    #[cfg(test)]
    pub const fn wait_for_stop(&mut self, wait: Duration) {
        self.close_wait = wait;
    }

    /// いまの状態。
    #[must_use]
    pub fn status(&self) -> AudioStatus {
        let warnings = [
            (self.preferences_reset, AudioWarning::PreferencesReset),
            (
                self.preferences_not_saved,
                AudioWarning::PreferencesNotSaved,
            ),
        ];
        AudioStatus {
            serial: self.serial,
            state: self.state,
            settings: self.settings.clone(),
            stream: self.live.as_ref().map(|live| AudioStream {
                device: live.resolved.config.device.clone(),
                name: live.resolved.name.clone(),
                follows_default: live.resolved.config.as_default,
                sample_rate: live.resolved.config.sample_rate,
                channels: live.resolved.config.channels,
                pair: live.resolved.pair,
                buffer_frames: live.stream.buffer_frames(),
            }),
            xruns: self.xruns,
            retry: self.recovery.due.map(|_| AudioRetry {
                attempt: self.recovery.made.saturating_add(1),
                attempts: MAX_ATTEMPTS,
            }),
            events: self.events.iter().copied().collect(),
            warnings: warnings
                .into_iter()
                .filter_map(|(raised, warning)| raised.then_some(warning))
                .collect(),
            monitoring: self.monitoring(),
            preview: self.previews.status(),
        }
    }

    /// 試し聞きと、いま動いている流れの、声の口。
    pub fn previews(&mut self) -> (&mut Previews, Option<&mut Booth>) {
        let live = self.live.as_mut();
        let booth = live.and_then(|live| live.wire.returned.booth());
        (&mut self.previews, booth)
    }

    /// 取り込んでいない音を、`document` のあいだ鳴らし始める ([`Sound::play`])。
    ///
    /// # Errors
    ///
    /// [`Previews::play`] と同じ。
    pub fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let (previews, booth) = self.previews();
        previews.play(booth, play, over, document.generation())?;
        self.touch();
        let report = self.request(AudioAsk::Status, document)?;
        Ok(AudioReport {
            audible: Some(true),
            ..report
        })
    }

    /// 試し聞きが鳴っていれば、止める。
    pub fn hush(&mut self) {
        let (previews, booth) = self.previews();
        if previews.stop(booth) {
            self.touch();
        }
    }

    /// 入力の音を聞いているか。
    fn monitoring(&self) -> Monitoring {
        let consent = self.consents.now();
        let state = match (self.consents.lost(), consent) {
            (Some(refusal), _) => MonitorState::Failed {
                refusal: refusal.clone(),
            },
            (None, None) => MonitorState::Off,
            (None, Some(_)) if !self.inputs.is_wanted() => MonitorState::Idle,
            (None, Some(consent)) if self.inputs.is_heard(consent) => MonitorState::On,
            (None, Some(_)) => MonitorState::Opening,
        };
        let dial = self.inputs.dial().filter(|_| consent.is_some());
        let latency = dial.filter(|_| state == MonitorState::On);
        let latency = latency.and_then(|dial| {
            let ahead = u64::from(self.ahead) * 1_000_000 / u64::from(self.rate().hz());
            let whole = dial.latency()? + Duration::from_micros(ahead);
            // 切り上げる: 短く言わない。
            u32::try_from(whole.as_micros().div_ceil(1_000)).ok()
        });
        Monitoring {
            state,
            latency_ms: latency,
            underruns: dial.map_or(0, Dial::underruns),
            overruns: dial.map_or(0, Dial::overruns),
            turn: self.consents.turn(),
        }
    }

    /// 聞いているかが、前に知らせたものから変わっていたら知らせる。遅れは、時計のずれで少しずつ動くので、2 ms を超えて
    /// 変わったときだけ。
    fn tell_monitoring(&mut self) {
        let now = self.monitoring();
        let told = &self.told_monitoring;
        let near = match (now.latency_ms, told.latency_ms) {
            (Some(now), Some(told)) => now.abs_diff(told) <= 2,
            (now, told) => now == told,
        };
        let same = Monitoring {
            latency_ms: told.latency_ms,
            ..now.clone()
        } == *told;
        if !(near && same) {
            self.told_monitoring = now;
            self.touch();
        }
    }

    /// 入力の音を、`document` のあいだ聞く。`turn` は、頼んだ人が見ていた番号。もう聞いていれば、何も変えない。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていないか、入力を決められない。何も変えていない (マイクも開いていない)。
    fn listen(&mut self, turn: u32, document: &Document) -> Result<(), AudioRefusal> {
        // 届いていて、まだ読んでいない「入力を失った」を、先に読む: 失う前の番号の依頼を通さない。
        self.tend_input(document);
        if turn != self.consents.turn() {
            return Err(AudioRefusal::stale_listen(Some(self.consents.turn())));
        }
        if self.live.is_none() {
            return Err(refusal(
                AudioRefusalReason::NotPlaying,
                "the audio output is not running, so there is nothing to hear the input \
                 through: see audio-status, then audio-restart"
                    .to_owned(),
            ));
        }
        let devices = audio_input::list(&mut *self.backend)?;
        audio_input::resolve(&self.settings.input, &devices)?;
        self.consents.give(document.generation());
        self.tend_input(document);
        Ok(())
    }

    /// 動いている流れが、次に鳴らす拍 (テストが、流れを止めずに見る)。まだ計画を当てていなければ、続けるところの拍。
    #[cfg(test)]
    pub fn heard_beats(&self) -> Option<aoto_core::Beats> {
        let live = self.live.as_ref()?;
        let carried = || self.resume.map(|(resume, _)| resume);
        let resume = live.wire.link.progress().map(|progress| progress.resume);
        resume
            .or_else(carried)
            .map(|resume| resume.position.beats())
    }

    /// 止まった流れのうち、デバイスの層がまだ手放していないものの数 (テストが、片づいたことを見る)。
    #[cfg(test)]
    pub fn retired(&self) -> usize {
        self.retired.len() + usize::from(self.stopping.is_some())
    }

    /// 起動する: いまの設定で流れを開き、`document` を鳴らす。開けなければ `failed` になり、開き直しを予定する。
    pub fn launch(&mut self, document: &Document) {
        self.launched = true;
        self.restart(document, AudioEventKind::Started);
    }

    /// まだ解放していない計画が持つ、長い履歴の大きさ (バイト)。
    #[cfg(test)]
    pub fn history_bytes(&self) -> usize {
        self.planner.history_bytes()
    }

    /// `document` のいまの状態を鳴らす計画を作って、音声スレッドへ送る。待たない。流れがなければ、何もしない
    /// (開けたときに、そのときの文書の計画を作る)。古い計画は、音声スレッドが手放したあと、ここで解放する。
    pub fn publish(&mut self, document: &Document) {
        self.tend_input(document);
        let (previews, booth) = self.previews();
        if previews.keep_to(booth, document.generation()) {
            self.touch();
        }
        if let Some(live) = &mut self.live {
            let session = document.session();
            let plan = self.planner.plan_with(
                document.generation(),
                session.project(),
                session.runtime(),
                document.samples(),
            );
            // 前の計画が長い履歴をまだ持っていて、もう作れない。間の状態は飛ばし、解放できたあとの刻みで、そのときの文書の計画を作る。
            let plan = match plan {
                Ok(plan) => plan,
                Err(crowded) => {
                    self.unsent = Some(crowded);
                    return;
                }
            };
            self.unsent = None;
            self.ahead = plan.latency_frames();
            let course = Course::of(&plan);
            if self.course.replace(course) != Some(course) {
                self.correction = Correction::After(plan.stamp());
            }
            live.wire.sender.send(plan);
        }
    }

    /// 画面に位置を知らせるときが来ていれば真 (1 度だけ)。刻みのあとで呼ぶ。知らせる位置は [`playhead`](Self::playhead)。
    pub fn take_correction(&mut self) -> bool {
        let due = match self.correction {
            Correction::Settled => false,
            Correction::After(_) => !self.is_pending(),
            Correction::Now => true,
        };
        if due {
            self.correction = Correction::Settled;
        }
        // 待っていた起動・停止が起きたか、受け取られて始まる拍が決まった。
        let launches = self
            .reached()
            .map_or_else(Launches::default, |resume| resume.launches);
        let changed = launches.lanes != self.told.lanes;
        self.told = launches;
        due || changed
    }

    /// 音声スレッドが最後に書いたところ。いまの流れがまだ何も当てていなければ、前の流れが残したもの。
    fn reached(&self) -> Option<Resume> {
        let live = self.live.as_ref();
        let progress = live.and_then(|live| live.wire.link.progress());
        progress
            .map(|progress| progress.resume)
            .or_else(|| self.resume.map(|(resume, _)| resume))
    }

    /// `resume` のうち、`document` の起動の依頼についての報告。別の文書のものなら、何も当てていない。
    fn report_of(resume: &Resume, document: &Document) -> LaunchReport {
        if resume.document == document.generation() {
            resume.launches.report()
        } else {
            LaunchReport::default()
        }
    }

    /// `document` の起動の依頼を、音声スレッドがどこまで当てたか ([`Sound::launches`])。
    pub fn launches(&self, document: &Document) -> Acknowledged {
        Acknowledged {
            report: self.reached().map_or_else(LaunchReport::default, |resume| {
                Self::report_of(&resume, document)
            }),
            // 止めている途中の流れは、まだ依頼を当てるかもしれない。
            idle: self.live.is_none() && self.stopping.is_none(),
        }
    }

    /// 位置に関わる変更のうち、音声スレッドがまだ当てていないものがあるか。
    fn is_pending(&self) -> bool {
        let Correction::After(stamp) = self.correction else {
            return false;
        };
        let progress = self
            .live
            .as_ref()
            .and_then(|live| live.wire.link.progress());
        progress.is_none_or(|progress| progress.adopted < stamp)
    }

    /// `document` のトラックとマスターの、いま出ている音の大きさ。流れが動いていないか、流れがまだ `document` を
    /// 鳴らしていなければ、すべて無音。読むだけ (音声スレッドは待たせない)。音声スレッドの書き込みと重なって読めなければ、
    /// 同じ流れが同じ文書を鳴らしているときの、前に読めた値。
    ///
    /// # Errors
    ///
    /// 重なって読めず、前に読めた値もないとき ([`AudioRefusalReason::MetersBusy`])。無音とは答えない。
    pub fn meters(&mut self, document: &Document) -> Result<Meters, AudioRefusal> {
        let meter = |level: Level| {
            Meter::from_amplitude(level.peak, level.rms, level.over, level.non_finite)
        };
        let busy = |Missing| {
            refusal(
                AudioRefusalReason::MetersBusy,
                "the meters could not be read while the audio thread was writing them: \
                 try again"
                    .to_owned(),
            )
        };
        let rate = self.rate();
        let input = self.inputs.level().map_err(busy)?;
        let reading = match &mut self.live {
            Some(live) => live
                .meters
                .read(&live.wire.link.meters, document.generation())
                .map_err(busy)?,
            None => None,
        };
        let meters = Meters::of(
            document.session().project(),
            |track| {
                let level = reading.map(|reading| reading.track(track));
                meter(level.unwrap_or_default())
            },
            meter(reading.map_or_else(Level::default, Reading::master)),
            Self::reduction_of(document, rate, reading),
            input.map(meter),
        );
        self.take_loudness();
        let heard = self
            .live
            .as_ref()
            .and_then(|_| self.loud.of(document.generation()));
        Ok(Meters {
            preview: self.previews.meter(),
            loudness: heard.map(loudness_of),
            ..meters
        })
    }

    /// 流れから届いている大きさを受け取る。読む人がいなくても、列があふれないよう、刻みのたびに呼ぶ。
    fn take_loudness(&mut self) {
        if let Some(live) = &mut self.live {
            for hop in live.wire.returned.measured() {
                self.loud.add(&hop);
            }
        }
    }

    /// 音声の依頼を実行する。
    ///
    /// # Errors
    ///
    /// 断るとき ([`AudioRefusal`])。何も変えない: 設定も、設定ファイルも、状態も、状態の番号も、開き直しの予定も。
    pub fn request(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let mut devices = None;
        let mut inputs = None;
        let mut meters = None;
        let mut outcome = None;
        match ask {
            // MIDI の依頼を実行するのは [`Port`]。ここでは、答えに添える音声の状態だけ。
            AudioAsk::Status | AudioAsk::Midi(_) => {}
            AudioAsk::Devices => {
                devices = Some(self.list()?);
                inputs = Some(audio_input::list(&mut *self.backend)?);
            }
            AudioAsk::Meters => meters = Some(self.meters(document)?),
            AudioAsk::Set(change) => {
                if change.is_empty() {
                    return Err(refusal(
                        AudioRefusalReason::EmptyChange,
                        "audio-set needs something to change: --device, --sample-rate, \
                         --buffer, --channels, --input, --input-channels or --record-offset"
                            .to_owned(),
                    ));
                }
                let wanted = change.applied_to(&self.settings);
                self.check_input(&change.input, &wanted)?;
                let only_the_input = wanted
                    == AudioSettings {
                        input: wanted.input.clone(),
                        ..self.settings.clone()
                    };
                outcome = Some(if wanted == self.settings {
                    AudioOutcome::Applied
                } else if only_the_input {
                    // 出力の流れには触らない。録音している最中でも、効くのは次の録音から。
                    self.adopt(wanted);
                    self.note(AudioEventKind::Reconfigured);
                    AudioOutcome::Applied
                } else {
                    self.reconfigure(wanted, document)?
                });
            }
            AudioAsk::Listen { turn } => self.listen(turn, document)?,
            AudioAsk::Quiet => {
                self.consents.withdraw();
                self.tend_input(document);
            }
            AudioAsk::Hush => self.hush(),
            AudioAsk::MeterReset => {
                // 頼まれる前に鳴った音は、数えない。
                self.take_loudness();
                self.loud.restart();
            }
            AudioAsk::Pad {
                track,
                pad,
                velocity,
            } => {
                if self.live.is_none() {
                    return Err(refusal(
                        AudioRefusalReason::NotPlaying,
                        "the audio output is not running, so the pad cannot be heard: see \
                         audio-status, then audio-restart"
                            .to_owned(),
                    ));
                }
                let hit = LiveDeed::Pad {
                    track,
                    pad,
                    velocity,
                };
                self.hub.send(None, hit);
            }
            AudioAsk::Preview(change) => {
                let before = self.previews.settings();
                let (previews, booth) = self.previews();
                let changed = previews.set(booth, change)?;
                if self.previews.settings() != before {
                    self.unsave();
                }
                if changed {
                    self.touch();
                }
            }
            AudioAsk::Restart => {
                self.launched = true;
                self.restart(document, AudioEventKind::Restarted);
            }
        }
        Ok(AudioReport {
            outcome,
            audible: None,
            status: self.status(),
            devices,
            inputs,
            meters,
            midi: None,
        })
    }

    /// 変える入力の設定を、いまのデバイスに照らす。
    fn check_input(
        &mut self,
        change: &InputChange,
        wanted: &AudioSettings,
    ) -> Result<(), AudioRefusal> {
        if change.device.is_some() || change.channels.is_some() {
            let devices = audio_input::list(&mut *self.backend)?;
            audio_input::resolve(&wanted.input, &devices)?;
        }
        audio_input::check_offset(&wanted.input)
    }

    /// 録音のための入力を開き始める。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていない、入力を決められない、前の入力が閉じきっていない。何も開いていない。
    pub fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        self.tend_input(document);
        let Some(live) = &self.live else {
            return Err(refusal(
                AudioRefusalReason::NotPlaying,
                "the audio output is not running, and a recording follows its clock: see \
                 audio-status, then audio-restart"
                    .to_owned(),
            ));
        };
        let rate = live.resolved.config.sample_rate;
        let wish = Wish {
            settings: &self.settings.input,
            output_rate: rate,
            document: document.generation(),
        };
        let reel = (self.inputs).start(&mut *self.backend, &mut self.consents, wish)?;
        Ok(reel)
    }

    /// 録音を、次の境で終えるよう頼む。
    pub fn stop_recording(&mut self) {
        let desk = self
            .live
            .as_mut()
            .and_then(|live| live.wire.returned.desk());
        self.inputs.stop(desk);
    }

    /// 録音は終わった ([`Sound::end_recording`])。
    pub fn end_recording(&mut self, husk: Husk) -> InputEnd {
        let desk = self
            .live
            .as_mut()
            .and_then(|live| live.wire.returned.desk());
        self.inputs.end(&mut self.consents, desk, husk)
    }

    /// 演奏の印を頼む ([`Sound::start_performance`])。
    ///
    /// # Errors
    ///
    /// 出力の流れが動いていないか、前の演奏の列が返ってきていない。何も頼んでいない。
    pub fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        let not_playing =
            |message: &str| refusal(AudioRefusalReason::NotPlaying, message.to_owned());
        let live = self.live.as_mut().ok_or_else(|| {
            not_playing(
                "the audio output is not running, and a performance follows its clock: see \
                 audio-status, then audio-restart",
            )
        })?;
        let transport = document.session().runtime().transport();
        let asked = AskedAt {
            document: document.generation(),
            starts: transport.starts(),
            seeks: transport.seeks(),
            stops: transport.stops(),
        };
        let (scroll, marks) = Scroll::new(room(SampleRate::clamped(live.wire.sample_rate)));
        let desk = live.wire.returned.desk();
        if !desk.is_some_and(|desk| desk.mark(asked, scroll)) {
            return Err(not_playing(
                "the audio output has not finished with the last performance yet: try again",
            ));
        }
        self.marks = Some(Reader::new(marks, Arc::clone(&live.wire.link)));
        Ok(())
    }

    /// 演奏の印を、いま終える ([`Sound::end_performance`])。
    pub fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let left = self.marks.take().map(|reader| reader.finish(why));
        if let Some(desk) = self.marking_desk() {
            desk.cancel_marking();
        }
        left.unwrap_or_default()
    }

    fn marking_desk(&mut self) -> Option<&mut Desk> {
        self.live.as_mut()?.wire.returned.desk()
    }

    /// 届いている演奏の印 ([`Sound::performed`])。
    pub fn performed(&mut self) -> Vec<PlayedMark> {
        if let Some(desk) = self.marking_desk() {
            desk.reclaim_scroll();
        }
        self.marks.as_mut().map_or_else(Vec::new, Reader::read)
    }

    /// 録音の入力の世話 ([`Inputs::tend`])。
    fn tend_input(&mut self, document: &Document) {
        let live = self.live.as_mut();
        let rolling = live.as_ref().is_some_and(|live| {
            let progress = live.wire.link.progress();
            progress.is_some_and(|progress| progress.rolling)
        });
        // 別の文書になったら、頼まれていないところへ戻る。
        self.consents.keep_to(document.generation());
        let rate = live.as_ref().map(|live| live.resolved.config.sample_rate);
        let desk = live.and_then(|live| live.wire.returned.desk());
        let mut strips = document
            .session()
            .project()
            .tracks
            .iter()
            .map(|it| it.strip);
        let wanted = strips.any(|strip| strip.monitor.listens(strip.armed));
        let source = rate.filter(|_| wanted).map(|output_rate| Wish {
            settings: &self.settings.input,
            output_rate,
            document: document.generation(),
        });
        let heard = self.consents.now().zip(source);
        let consents = &mut self.consents;
        (self.inputs).tend(
            &mut *self.backend,
            consents,
            desk,
            (document, rolling),
            heard,
        );
        self.tell_monitoring();
    }

    /// 録音の入力を持っていないか (テストが、片づいたことを見る)。
    #[cfg(test)]
    pub const fn input_is_idle(&self) -> bool {
        self.inputs.is_idle()
    }

    /// 片づけの刻み。待ちの計画を送り、戻ってきた計画を解放し、流れが届けた知らせと、デバイスのいまの形を読んで、
    /// 要れば立て直す。予定した開き直しの時刻が来ていれば、やる。デバイスの一覧は、立て直すときにしか調べない。
    pub fn tick(&mut self, document: &Document) {
        let now = (self.clock)();
        self.settle();
        self.take_loudness();
        self.tend_input(document);
        let (previews, booth) = self.previews();
        if previews.tick(booth, Duration::from_millis(now)) {
            self.touch();
        }
        let Some(live) = &mut self.live else {
            if self.recovery.due.is_some_and(|due| now >= due) {
                self.recovery.due = None;
                self.recover(document);
            } else {
                self.watch_the_default(document);
            }
            return;
        };
        live.wire.sender.reclaim();
        if let Some(booth) = live.wire.returned.booth() {
            booth.reclaim();
        }
        if self.unsent.is_some() {
            self.publish(document);
        }
        let Some(live) = &mut self.live else {
            return;
        };
        let signals = live.wire.link.faults.take();
        let config = &live.resolved.config;
        let follows_default = config.as_default;
        // 既定の出力として開いた流れには、レートが外から変えられたことが届かない。チャンネル数が変えられたことは、
        // どの流れにも届かない。自分で比べる。
        let shape = live.stream.device_shape();
        let rate_moved = shape.is_some_and(|shape| shape.sample_rate != config.sample_rate);
        let channels_moved = shape.is_some_and(|shape| shape.channels != config.channels);
        let device = config.device.clone();
        if signals.other > 0 {
            crate::report(format_args!("audio stream error ({} times)", signals.other));
        }
        report_refused(signals.refused);
        report_broken(signals.broken);
        if signals.xruns > 0 {
            self.xruns = self.xruns.saturating_add(signals.xruns);
            self.touch();
        }
        let cause = if signals.lost > 0 {
            Some((AudioEventKind::DeviceLost, AudioFailure::DeviceLost))
        } else if signals.permission_denied > 0 {
            Some((
                AudioEventKind::PermissionDenied,
                AudioFailure::PermissionDenied,
            ))
        } else if signals.config_changed > 0 || rate_moved {
            Some((AudioEventKind::RateChanged, AudioFailure::Invalidated))
        } else if channels_moved {
            Some((AudioEventKind::ChannelsChanged, AudioFailure::Invalidated))
        } else if signals.default_changed > 0 && follows_default {
            Some((AudioEventKind::DefaultChanged, AudioFailure::Invalidated))
        } else {
            None
        };
        // ここまで動き続けていたなら、回数を数え直す (この刻みで読んだ知らせにも、すぐ応じる)。
        if self.recovery.stable_at.is_some_and(|at| now >= at) {
            self.recovery = Recovery::default();
        }
        let Some((kind, reason)) = cause else {
            return;
        };
        self.close();
        self.state = AudioState::Failed { reason };
        if kind == AudioEventKind::RateChanged {
            self.follow_device_rate = Some(device);
        }
        self.recovery.stable_at = None;
        self.note(kind);
        if self.recovery.made == 0 {
            self.recover(document);
        } else {
            self.schedule();
        }
    }

    /// 開き直しを使い切ったあと、設定が「既定についていく」なら、既定の出力が替わったかを見る。替わっていたら、
    /// もう 1 度だけ試す (だめなら、また、替わるのを待つ)。
    fn watch_the_default(&mut self, document: &Document) {
        let Watch::Since(seen) = &self.watched_default else {
            return;
        };
        let default = self.backend.default_output();
        if default == *seen {
            return;
        }
        self.watched_default = Watch::Off;
        self.recovery = Recovery {
            made: MAX_ATTEMPTS.saturating_sub(1),
            ..Recovery::default()
        };
        self.note(AudioEventKind::DefaultChanged);
        self.recover(document);
    }

    /// いまの出力デバイスの一覧。
    fn list(&mut self) -> Result<Vec<AudioDevice>, AudioRefusal> {
        self.backend.devices().map_err(|detail| {
            refusal(
                AudioRefusalReason::DevicesUnavailable,
                format!("cannot list the output devices: {detail}"),
            )
        })
    }

    /// 設定を `wanted` に替える。
    ///
    /// # Errors
    ///
    /// 検査を通らないとき、流れが動いていなくて、開けなかったとき。どちらも、何にも触っていない。
    fn reconfigure(
        &mut self,
        wanted: AudioSettings,
        document: &Document,
    ) -> Result<AudioOutcome, AudioRefusal> {
        let devices = self.list()?;
        let resolved = resolve(&wanted, &devices, Fit::Exact)?;
        if !self.launched {
            // まだ始めていない: 設定を覚えるだけ。始めたときに、この設定で開く。
            self.adopt(wanted);
            self.note(AudioEventKind::Reconfigured);
            return Ok(AudioOutcome::Applied);
        }
        let only_the_pair = wanted
            == AudioSettings {
                pair: wanted.pair,
                input: wanted.input.clone(),
                ..self.settings.clone()
            };
        if let Some(live) = &mut self.live {
            // 替わるのが、左右を出す組だけなら、開き直さない: 流れは動いたままで、開き直しの勘定も変わらない。
            // デバイスやそのレートが、開いたときと違っていれば (まだ刻みが読んでいない)、ふつうに開き直す。
            if only_the_pair && live.resolved.config == resolved.config {
                live.wire.link.route(resolved.pair.unwrap_or_default());
                live.resolved = resolved;
                self.adopt(wanted);
                self.note(AudioEventKind::Reconfigured);
                return Ok(AudioOutcome::Applied);
            }
        }
        let Some(previous) = self.live.as_ref().map(|live| live.resolved.clone()) else {
            // 流れは動いていない (立て直しの最中か、やめたあと)。開けなければ、何も変えずに断る: 止めた流れが無いので、
            // 状態も、開き直しの予定も、そのまま。
            return match self.open(&resolved, document) {
                Ok(()) => Ok(self.applied(wanted)),
                Err(error) => Err(refusal(
                    AudioRefusalReason::OpenFailed,
                    format!(
                        "the device did not open with these settings ({}): nothing was changed",
                        error.detail
                    ),
                )),
            };
        };
        self.close();
        match self.open(&resolved, document) {
            Ok(()) => Ok(self.applied(wanted)),
            Err(error) => {
                // 検査は通ったのに、開けなかった。流れは、もう止めてある: 前の設定で開き直す (設定は変えない)。
                crate::report(format_args!(
                    "the device did not open with the new settings ({}): keeping the previous ones",
                    error.detail
                ));
                if self.open(&previous, document).is_ok() {
                    self.settled();
                    self.note(AudioEventKind::Reverted);
                } else {
                    self.note(AudioEventKind::Reverted);
                    self.failed(error.failure);
                }
                Ok(AudioOutcome::Reverted)
            }
        }
    }

    /// `wanted` の流れが開いた: 設定を替え、開き直しの回数を数え直す (回数は、設定ごと)。
    fn applied(&mut self, wanted: AudioSettings) -> AudioOutcome {
        self.state = AudioState::Running;
        self.follow_device_rate = None;
        self.recovery = Recovery::default();
        self.settled();
        self.adopt(wanted);
        self.note(AudioEventKind::Reconfigured);
        AudioOutcome::Applied
    }

    /// 設定を替える。設定ファイルに書くのは、あとで、`App` の錠の外 ([`take_unsaved`](Self::take_unsaved))。
    fn adopt(&mut self, wanted: AudioSettings) {
        self.settings = wanted;
        self.unsave();
    }

    /// いまの設定を、設定ファイルに書くものにする。
    fn unsave(&mut self) {
        self.unsaved = Some(Settings {
            audio: self.settings.clone(),
            midi: self.midi.clone(),
            preview: self.previews.settings(),
        });
    }

    /// 弾いた音の、送る側。
    pub fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.hub)
    }

    /// 使う MIDI の入力の設定。
    pub const fn midi(&self) -> &MidiInputs {
        &self.midi
    }

    /// 使う MIDI の入力が替わった。音声の設定と同じように、あとで設定ファイルに書く。
    fn remember_midi(&mut self, inputs: &MidiInputs) {
        if self.midi != *inputs {
            self.midi = inputs.clone();
            self.unsave();
        }
    }

    /// まだ設定ファイルに書いていない設定と、書く先。無ければ `None`。受け取った側が書いて、結果を
    /// [`saved`](Self::saved) に渡す (書くあいだ、この錠も `App` の錠も持たない)。
    pub fn take_unsaved(&mut self) -> Option<(Preferences, Settings)> {
        let settings = self.unsaved.take()?;
        Some((self.preferences.clone(), settings))
    }

    /// 設定ファイルに書いた結果。書けたら、設定ファイルについての注意を消す。書けなくても、設定は (アプリを終えるまで)
    /// 効く: 注意に残して、知らせる。
    pub fn saved(&mut self, result: &std::io::Result<()>) {
        match result {
            Ok(()) => {
                if self.preferences_reset || self.preferences_not_saved {
                    self.preferences_reset = false;
                    self.preferences_not_saved = false;
                    self.touch();
                }
            }
            Err(error) => {
                crate::report(format_args!("could not save the preferences: {error}"));
                self.preferences_not_saved = true;
                self.note(AudioEventKind::PreferencesNotSaved);
            }
        }
    }

    /// 流れを止めて、いまの設定で開き直す (起動と `audio_restart`)。成功したら `succeeded` を出来事に残す。
    fn restart(&mut self, document: &Document, succeeded: AudioEventKind) {
        self.follow_device_rate = None;
        self.recovery = Recovery::default();
        self.watched_default = Watch::Off;
        self.close();
        match self.attempt(document) {
            Ok(fell_back) => self.running(succeeded, fell_back),
            Err(failure) => self.failed(failure),
        }
    }

    /// 自分でやる開き直しを 1 度。
    fn recover(&mut self, document: &Document) {
        self.recovery.made = self.recovery.made.saturating_add(1);
        match self.attempt(document) {
            Ok(fell_back) => self.running(AudioEventKind::Recovered, fell_back),
            Err(failure) => {
                let known = self.state == AudioState::Failed { reason: failure };
                self.state = AudioState::Failed { reason: failure };
                if !known {
                    self.note(AudioEventKind::OpenFailed);
                }
                self.schedule();
            }
        }
    }

    /// 流れが開いた。
    fn running(&mut self, kind: AudioEventKind, fell_back: bool) {
        self.state = AudioState::Running;
        self.settled();
        self.note(kind);
        if fell_back {
            self.note(AudioEventKind::SettingUnavailable);
        }
    }

    /// 流れが開いたので、開き直しの予定を消し、動き続けたら回数を数え直す時刻を決める。
    fn settled(&mut self) {
        self.recovery.due = None;
        self.recovery.stable_at = Some((self.clock)().saturating_add(STABLE_MS));
        self.watched_default = Watch::Off;
    }

    /// 頼まれて開こうとして、開けなかった。それを 1 度めに数えて、開き直しを予定する。
    fn failed(&mut self, reason: AudioFailure) {
        self.state = AudioState::Failed { reason };
        self.recovery = Recovery {
            made: 1,
            ..Recovery::default()
        };
        self.note(AudioEventKind::OpenFailed);
        self.schedule();
    }

    /// 次の開き直しを予定する。回数を使い切っていたら、やめて、出来事に残す。設定が「既定についていく」なら、
    /// いまの既定の出力を覚えておく (替わったら、もう 1 度だけ試す)。
    fn schedule(&mut self) {
        let now = (self.clock)();
        if let Some(delay) = delay_before(self.recovery.made.saturating_add(1)) {
            self.recovery.due = Some(now.saturating_add(delay));
            self.touch();
        } else {
            self.recovery.due = None;
            if self.settings.device == DeviceChoice::Default {
                self.watched_default = Watch::Since(self.backend.default_output());
            }
            self.note(AudioEventKind::GaveUp);
        }
    }

    /// いまの設定 (レートが外から変えられたデバイスなら、デバイスのいまのレート) で、流れを開く。
    /// 返すのは、選んであるレート・バッファ・組のどれかを、デバイスの既定に替えたか。
    fn attempt(&mut self, document: &Document) -> Result<bool, AudioFailure> {
        let devices = self
            .backend
            .devices()
            .map_err(|_| AudioFailure::OpenFailed)?;
        let decide = |settings: &AudioSettings| {
            resolve(settings, &devices, Fit::BestEffort)
                .map_err(|refusal| failure_of(refusal.reason))
        };
        let mut resolved = decide(&self.settings)?;
        if self.follow_device_rate.as_deref() == Some(resolved.config.device.as_str()) {
            resolved = decide(&AudioSettings {
                sample_rate: RateChoice::Default,
                ..self.settings.clone()
            })?;
        }
        self.open(&resolved, document)
            .map_err(|error| error.failure)?;
        Ok(resolved.fell_back)
    }

    /// `resolved` の流れを開く。新しい受け渡しの対とエンジンを作り、`document` の計画を、開くレートで作って渡しておく。
    /// 呼ぶ前に、前の流れを止めておくこと ([`close`](Self::close))。前の流れが止まったと確かめられていなければ、開かない。
    fn open(&mut self, resolved: &Resolved, document: &Document) -> Result<(), OpenError> {
        if !self.settle() {
            return Err(OpenError::new(
                AudioFailure::NotStopped,
                "the previous stream has not confirmed that it stopped",
            ));
        }
        let config = &resolved.config;
        let session = document.session();
        // 流れごとに作り直す: 前の流れの計画は、前の流れのエンジンのもの。
        let (planner, plan) = Planner::starting(
            config.sample_rate,
            document.generation(),
            session.project(),
            session.runtime(),
            document.samples(),
        );
        self.planner = planner;
        self.unsent = None;
        let start = self
            .resume
            .map(|(resume, rate)| carry_over(&resume, rate, config.sample_rate));
        let link = Arc::new(Link::from(
            start.as_ref(),
            resolved.pair.unwrap_or_default(),
        ));
        let (mut sender, receiver) = exchange(PLAN_CAPACITY);
        let (renderer, mut returned) = Renderer::new(
            receiver,
            self.hub.attach(),
            config.sample_rate,
            usize::from(config.channels),
            Arc::clone(&link),
            self.consents.watch(),
        );
        let (course, stamp) = (Course::of(&plan), plan.stamp());
        // 最初のコールバックから鳴るよう、開く前に渡しておく。
        sender.send(plan);
        let stream = match self.backend.open(config, renderer, Arc::clone(&link)) {
            Ok(stream) => stream,
            Err(error) => {
                // 開けなかった。コールバックの中身は、デバイスの層が、ここ (呼んだスレッド) で捨てている:
                // 返ってきたエンジンと受け口、渡してあった計画を、ここで解放する。
                self.hub.detach();
                // まだ誰も聞いていないので、入力の側から預かったものはない。
                drop(returned.reclaim());
                sender.reclaim();
                return Err(error);
            }
        };
        // 開いている最中 (見張りを始める前) に既定の出力が替わっていても、デバイスの層は知らせてこない。
        // ここで 1 度確かめて、替わっていたら、次の刻みで移る。
        if config.as_default && self.backend.default_output().as_deref() != Some(&config.device) {
            link.faults.record(Fault::DefaultChanged);
        }
        self.course = Some(course);
        self.correction = Correction::After(stamp);
        self.live = Some(Live {
            stream,
            wire: Wire {
                sender,
                link,
                returned,
                sample_rate: config.sample_rate,
            },
            resolved: resolved.clone(),
            meters: Follower::default(),
        });
        Ok(())
    }

    /// 流れを止める: 止めるよう頼み、取っ手を捨て、コールバックが「止まった」と答えるのを、決めた時間まで待つ。
    /// 答えたら、コールバックが持っていたものを引き取る ([`settle`](Self::settle))。答えなければ、`stopping` に残る
    /// (次の流れは、開けない)。
    fn close(&mut self) {
        self.take_loudness();
        self.loud.cut();
        let Some(Live { stream, wire, .. }) = self.live.take() else {
            return;
        };
        // 声は、流れと一緒に止まる (下げきる時間はない)。次の流れでは、鳴らし直さない。
        self.previews.stop(None);
        self.hub.detach();
        self.inputs.output_closed();
        wire.link.ask_to_stop();
        drop(stream);
        let asked = Instant::now();
        while !wire.link.stopped() && asked.elapsed() < self.close_wait {
            std::thread::sleep(Duration::from_micros(200));
        }
        self.stopping = Some(wire);
        self.settle();
    }

    /// 止めるよう頼んだ流れが「止まった」と答えていたら、コールバックが持っていたもの (エンジン、計画の受け口、残っていた
    /// 計画) を引き取って、ここで解放し、止まった位置を覚える。デバイスの層が手放した残りも、ここで捨てる。
    /// 返すのは、止まったと確かめられていない流れが、もう無いか。
    fn settle(&mut self) -> bool {
        self.retired.retain(|retired| !retired.released());
        let Some(wire) = self.stopping.take_if(|wire| wire.link.stopped()) else {
            return self.stopping.is_none();
        };
        let Wire {
            mut sender,
            link,
            mut returned,
            sample_rate,
        } = wire;
        // エンジンと受け口を、ここで解放する。受け口は、持っていた計画を帰りの列へ入れる。それを、送る口が解放する。
        if let Some(ear) = returned.reclaim() {
            self.inputs.regain(ear);
        }
        sender.reclaim();
        drop(sender);
        // 計画を 1 つも当てないまま止まった流れは、何も進めていない: その前の流れが残したものから続ける。
        if let Some(progress) = link.progress() {
            self.resume = Some((progress.resume, sample_rate));
        }
        self.correction = Correction::Now;
        let last = link.faults.take();
        self.xruns = self.xruns.saturating_add(last.xruns);
        report_refused(last.refused);
        report_broken(last.broken);
        let retired = Retired { link, returned };
        if !retired.released() {
            self.retired.push(retired);
        }
        true
    }

    /// 出来事を残して、知らせる。状態の項目を変えたあとで呼ぶ。
    fn note(&mut self, kind: AudioEventKind) {
        self.serial = self.serial.saturating_add(1);
        if self.events.len() >= AudioStatus::EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(AudioEvent {
            serial: self.serial,
            kind,
        });
        let status = self.status();
        (self.notify)(&status);
    }

    /// 音声スレッドが最後に書いた再生位置と、いまの時刻。流れがまだ計画を当てていなければ、次に続けるところ
    /// (曲は動いていない)。どの流れも計画を当てたことがなければ `None`。数を読むだけ (待たない)。
    pub fn playhead(&self, document: &Document) -> Option<Heard> {
        let at_ms = (self.clock)();
        let progress = self
            .live
            .as_ref()
            .and_then(|live| live.wire.link.progress());
        if let Some(progress) = progress {
            return Some(Heard {
                position: progress.resume.position.beats(),
                rolling: progress.rolling,
                count_in_left: progress.count_in_left,
                at_ms,
                unix_ms: unix_ms(),
                grain_ms: self.grain_ms(),
                pending: self.is_pending(),
                launches: Self::report_of(&progress.resume, document),
            });
        }
        let (resume, _) = self.resume.as_ref()?;
        let state = document.session().runtime().transport();
        Some(Heard {
            position: resume.position_under(document.generation(), state).beats(),
            rolling: false,
            count_in_left: None,
            at_ms,
            unix_ms: unix_ms(),
            grain_ms: self.grain_ms(),
            pending: self.is_pending(),
            launches: Self::report_of(resume, document),
        })
    }

    /// `document` のコンプレッサーとリミッターが、いま下げている量。流れが動いていないか、まだ `document` を鳴らしていないか、
    /// 書き込みと重なって読めなければ 0。数を読むだけ (待たない)。
    pub fn reductions(&self, document: &Document) -> Vec<Reduction> {
        let reading = self
            .live
            .as_ref()
            .and_then(|live| live.wire.link.meters.read().ok());
        let reading = reading.filter(|reading| reading.is_of(document.generation()));
        let project = document.session().project();
        Reduction::all(
            project,
            Self::reduction_of(document, self.rate(), reading.as_ref()),
        )
    }

    /// 音声スレッドが最後に書いたブロックの長さ (ミリ秒、切り上げ)。数を読むだけ。
    fn grain_ms(&self) -> u64 {
        let frames = self
            .live
            .as_ref()
            .map_or(0, |live| live.wire.link.block_frames());
        (u64::from(frames) * 1_000).div_ceil(u64::from(self.rate().hz()))
    }

    /// 流れのサンプルレート。流れがなければ、画面が遅れを計算するのと同じ 48 kHz。
    pub fn rate(&self) -> SampleRate {
        let live = self.live.as_ref();
        SampleRate::clamped(
            live.map_or(DEFAULT_SAMPLE_RATE, |live| live.resolved.config.sample_rate),
        )
    }

    /// デバイスの、いま下げている量と、鍵を待っているフレーム数。
    fn reduction_of<'a>(
        document: &Document,
        rate: SampleRate,
        reading: Option<&'a Reading>,
    ) -> impl Fn(DeviceId) -> (f32, u32) + 'a {
        let waits = key_waits(document.session().project(), rate);
        move |device| {
            let wait = waits.iter().find(|(id, _)| *id == device);
            (
                reading.map_or(0.0, |reading| reading.reduction_db(device)),
                wait.map_or(0, |(_, wait)| *wait),
            )
        }
    }

    /// 出来事にはしない変化 (間に合わなかった回数、開き直しの予定、注意) を知らせる。
    fn touch(&mut self) {
        self.serial = self.serial.saturating_add(1);
        let status = self.status();
        (self.notify)(&status);
    }
}

/// [`Controller`] を、`App` につなぐ口 ([`Sound`])。`App` の `Mutex` を持ったまま、`Controller` の `Mutex` を取る
/// (順番は、いつもこの向き)。
///
/// MIDI の依頼は、MIDI の `Controller` に渡す。2 つの錠は、同時には持たない。文書が変わるたびに、割り当ての写し ([`Deck`]) も
/// 新しくする: `App` を持ったままなので、当てるスレッドが見る文書とずれない。
pub struct Port {
    pub audio: Arc<Mutex<Controller>>,
    pub midi: Arc<Mutex<midi::Controller>>,
    pub deck: Arc<Deck>,
}

impl Sound for Port {
    fn publish(&mut self, document: &Document) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .publish(document);
        let sight = Sight::of(document);
        self.deck.with(|surface| surface.follow(&sight));
    }

    fn audio(
        &mut self,
        ask: AudioAsk<'_>,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        let AudioAsk::Midi(midi) = ask else {
            return self
                .audio
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .request(ask, document);
        };
        let status = self
            .midi
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .request(midi)?;
        let mut audio = self.audio.lock().unwrap_or_else(PoisonError::into_inner);
        audio.remember_midi(&status.inputs);
        let report = audio.request(ask, document)?;
        Ok(AudioReport {
            midi: Some(status),
            ..report
        })
    }

    fn play(
        &mut self,
        play: Play,
        over: bool,
        document: &Document,
    ) -> Result<AudioReport, AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .play(play, over, document)
    }

    fn hush(&mut self) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hush();
    }

    fn start_recording(&mut self, document: &Document) -> Result<Reel, AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_recording(document)
    }

    fn stop_recording(&mut self) {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop_recording();
    }

    fn end_recording(&mut self, husk: Husk) -> InputEnd {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .end_recording(husk)
    }

    fn start_performance(&mut self, document: &Document) -> Result<(), AudioRefusal> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .start_performance(document)
    }

    fn end_performance(&mut self, why: TakeEnd) -> Vec<PlayedMark> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .end_performance(why)
    }

    fn performed(&mut self) -> Vec<PlayedMark> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .performed()
    }

    fn playhead(&self, document: &Document) -> Option<Heard> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .playhead(document)
    }

    fn reductions(&self, document: &Document) -> Vec<Reduction> {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .reductions(document)
    }

    fn launches(&self, document: &Document) -> Acknowledged {
        self.audio
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .launches(document)
    }
}
