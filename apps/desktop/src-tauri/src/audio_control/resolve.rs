//! 設定を、いまのデバイスに照らして、開く流れにする。デバイスには触らない。

use aoto_core::{MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};
use aoto_ipc::{
    AudioDevice, AudioFailure, AudioRefusal, AudioRefusalReason, AudioSettings, BufferChoice,
    ChannelPair, DeviceChoice, RateChoice,
};

use crate::audio_devices::OpenConfig;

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

pub(super) fn refusal(reason: AudioRefusalReason, message: String) -> AudioRefusal {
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
pub(super) const fn failure_of(reason: AudioRefusalReason) -> AudioFailure {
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
