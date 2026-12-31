//! シンセでいちばん重い状態: 上限の数のトラックすべてで、上限の数の発音が鳴り続ける。

use aoto_core::{
    AnalogFilter, AnalogWave, Command, EnvelopeTarget, Instrument, LfoRate, LfoShape, ParamId,
    ParamValue, Session, WaveTable, MAX_TRACKS,
};
use aoto_engine::voices::VOICES_PER_TRACK;

use super::{every_track_playing, session, BuildError, Stress, Tone, STRESS_CLIP_BEATS};

/// 計測するシンセと、その使い方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synth {
    Fm,
    /// 深さと高さの比を、LFO が動かす。
    FmMoving,
    Wavetable,
    /// ワープと、位置の包絡。
    WavetableShaped,
    /// 同じものの、位置とワープを LFO が動かす。
    WavetableMoving,
    /// 音声ファイルから作った表 ([`crate::sounds::cycles`])。
    WavetableOwn,
    Analog,
    /// 波をすべて鳴らして、`ladder` で歪ませる。
    AnalogLadder,
    /// 同じものの、波を 2 つともパルスにして、カットオフ・レゾナンス・幅を LFO が動かす。
    AnalogMoving,
}

impl Synth {
    pub const ALL: [Self; 9] = [
        Self::Fm,
        Self::FmMoving,
        Self::Wavetable,
        Self::WavetableShaped,
        Self::WavetableMoving,
        Self::WavetableOwn,
        Self::Analog,
        Self::AnalogLadder,
        Self::AnalogMoving,
    ];

    /// 計測の名前。
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fm => "all_voices_fm",
            Self::FmMoving => "all_voices_fm_moving",
            Self::Wavetable => "all_voices_wavetable",
            Self::WavetableShaped => "all_voices_wavetable_shaped",
            Self::WavetableMoving => "all_voices_wavetable_moving",
            Self::WavetableOwn => "all_voices_wavetable_own",
            Self::Analog => "all_voices_analog",
            Self::AnalogLadder => "all_voices_analog_ladder",
            Self::AnalogMoving => "all_voices_analog_moving",
        }
    }

    const fn instrument(self) -> Instrument {
        match self {
            Self::Fm | Self::FmMoving => Instrument::Fm,
            Self::Wavetable
            | Self::WavetableShaped
            | Self::WavetableMoving
            | Self::WavetableOwn => Instrument::Wavetable,
            Self::Analog | Self::AnalogLadder | Self::AnalogMoving => Instrument::Analog,
        }
    }

    /// 既定から変える値。包絡は、測るあいだ (0.2 秒ほど) 動き続ける長さ。
    fn values(self) -> Vec<(ParamId, ParamValue)> {
        let wavetable = [
            (ParamId::WtTable, WaveTable::Vowel.into()),
            (ParamId::WtPosition, 0.3.into()),
        ];
        let shaped = [
            (ParamId::WtWarp, 0.4.into()),
            (ParamId::WtAmount, 0.6.into()),
            (ParamId::WtDecayMs, 5_000.0.into()),
        ];
        let full = [
            (ParamId::AnSub, 0.5.into()),
            (ParamId::AnNoise, 0.2.into()),
            (ParamId::AnFilter, AnalogFilter::Ladder.into()),
            (ParamId::AnDriveDb, 12.0.into()),
            (ParamId::AnResonance, 0.6.into()),
            (ParamId::AnTrack, 0.5.into()),
            (ParamId::AnAmount, 40.0.into()),
            (ParamId::AnDecayMs, 5_000.0.into()),
        ];
        let pulses =
            [ParamId::AnWave1, ParamId::AnWave2].map(|own| (own, AnalogWave::Pulse.into()));
        match self {
            Self::Fm | Self::FmMoving => vec![(ParamId::FmIndex, 12.0.into())],
            Self::Wavetable => wavetable.to_vec(),
            Self::WavetableOwn => vec![(ParamId::WtPosition, 0.3.into())],
            Self::WavetableShaped | Self::WavetableMoving => {
                wavetable.into_iter().chain(shaped).collect()
            }
            Self::Analog => Vec::new(),
            Self::AnalogLadder => full.to_vec(),
            Self::AnalogMoving => full.into_iter().chain(pulses).collect(),
        }
    }

    /// LFO が動かす値。
    const fn moving(self) -> &'static [ParamId] {
        match self {
            Self::FmMoving => &[ParamId::FmIndex, ParamId::FmRatio],
            Self::WavetableMoving => &[ParamId::WtPosition, ParamId::WtWarp],
            Self::AnalogMoving => &[ParamId::AnCutoffHz, ParamId::AnResonance, ParamId::AnWidth],
            _ => &[],
        }
    }
}

/// `synth` を、上限の数のトラックで、上限の数の発音ずつ鳴らし続ける。シンセだけの重さを見るので、うしろのエフェクトはバイパスする。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_voices_synthesized(synth: Synth) -> Result<Session, BuildError> {
    let stress = every_track_playing(Stress::FULL, |_| {
        (36_u8..)
            .take(VOICES_PER_TRACK)
            .map(|pitch| Tone {
                pitch,
                start: 0.0,
                length: STRESS_CLIP_BEATS,
                velocity: 30,
            })
            .collect()
    })?;
    let mut commands = Vec::new();
    if synth == Synth::WavetableOwn {
        commands.push(Command::AssetAdd {
            source: Box::new(crate::sounds::cycles()),
        });
    }
    for number in 1..=MAX_TRACKS {
        let track = number.into();
        commands.push(Command::tune(
            number,
            ParamId::Instrument,
            synth.instrument(),
        ));
        // 歪み・クラッシャー・フィルター。
        commands.extend((2..=4_usize).map(|device| Command::DeviceSetBypass {
            track: number.into(),
            device: device.into(),
            bypassed: true,
        }));
        if synth == Synth::WavetableOwn {
            commands.push(Command::TrackSetTable {
                track: number.into(),
                asset: 1.into(),
            });
        }
        let values = synth.values().into_iter();
        commands.extend(values.map(|(param, value)| Command::tune(number, param, value)));
        if !synth.moving().is_empty() {
            commands.push(Command::LfoAdd {
                track,
                shape: LfoShape::Sine,
                rate: LfoRate::Beats(1.0),
            });
        }
        commands.extend(synth.moving().iter().map(|param| Command::LfoSetDepth {
            track,
            lfo: 1.into(),
            target: EnvelopeTarget::DeviceParam {
                device: 1.into(),
                param: *param,
            },
            depth: 0.2,
        }));
    }
    session(stress, &commands)
}

#[cfg(test)]
mod tests {
    use aoto_core::{Device, DeviceKind};

    use super::*;

    #[test]
    fn every_synth_holds_all_its_voices_alone_on_every_track() {
        for synth in Synth::ALL {
            let session = all_voices_synthesized(synth).expect("build");
            aoto_file::validation::validate(&session).expect("a valid file");
            let tracks = &session.project().tracks;
            assert_eq!(tracks.len(), MAX_TRACKS);
            for track in tracks {
                let clip = track.clips[0].as_ref().expect("a clip");
                assert_eq!(clip.notes().len(), VOICES_PER_TRACK);
                assert!(clip
                    .notes()
                    .iter()
                    .all(|own| own.length == STRESS_CLIP_BEATS));
                let heard = track.devices.iter().filter(|own| !own.bypassed);
                let heard: Vec<DeviceKind> = heard.map(Device::kind).collect();
                assert_eq!(heard, [DeviceKind::Instrument, DeviceKind::Gain]);
                assert_eq!(track.lfos.len(), usize::from(!synth.moving().is_empty()));
            }
        }
    }
}
