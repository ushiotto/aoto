//! 1 フレームより短いノートの洪水。

use aoto_core::{Session, MAX_NOTES_PER_CLIP};

use super::{every_track_playing, pitch_of, BuildError, Stress, Tone};

/// フレームの境をまたぐ短いノートの洪水: [`super::all_notes_unheard`] と同じ速いループに、1 フレームに満たない長さ
/// (48 kHz で約 0.87 フレーム) のノートが、上限の数だけ少しずつずれて並ぶ。多くがフレームの境をまたいで、
/// 1 フレームだけ鳴って、余韻に入る。毎フレーム、発音と消音が何百も起きて、発音の置き場の横取りが続く。
/// イベントを取り出す走査と、発音の置き場の重さを測る。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn short_notes_crossing() -> Result<Session, BuildError> {
    let stress = Stress {
        tempo: 999.0,
        tracks: 1,
        clip_beats: 1.0 / 480.0,
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: index as f64 / MAX_NOTES_PER_CLIP as f64 / 480.0,
                length: 0.000_3,
                velocity: 20,
            })
            .collect()
    })
}

/// 1 フレームに集まった短いノート: 上限の数のトラックすべてで、上限の数の、1 フレームより短いノートが、同じ 1 フレームで
/// 鳴り始め、すぐ次のフレームの境をまたいで止まる。クリップは 128 フレームのループなので、128 フレームのブロックごとに 1 度起きる。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn short_notes_on_one_frame() -> Result<Session, BuildError> {
    // 46.875 BPM の 1/480 拍は、48 kHz の 128 フレーム。
    let frame = 1.0 / 480.0 / 128.0;
    let stress = Stress {
        tempo: 46.875,
        clip_beats: 1.0 / 480.0,
        ..Stress::FULL
    };
    every_track_playing(stress, |track| {
        (0..MAX_NOTES_PER_CLIP)
            .map(|index| Tone {
                pitch: pitch_of(track + index),
                start: 20.5 * frame,
                length: 0.8 * frame,
                velocity: 20,
            })
            .collect()
    })
}
