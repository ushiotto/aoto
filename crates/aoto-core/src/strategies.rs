//! テスト用: ランダムな [`Command`] を作る proptest の strategy。
//!
//! `proptest` feature を有効にしたときだけ存在する。`aoto-core` 自身の性質テストと、
//! ほかのクレートをまたぐ性質テスト (`crates/aoto-harness/tests/`) が同じ生成器を使うためのもの。

use clap::ValueEnum;
use proptest::prelude::*;

use crate::{Command, Distortion, Filter, Instrument};

/// enum の値すべてから選ぶ。値を足しても、ここは書き換えなくてよい。
pub fn any_value<T: ValueEnum + std::fmt::Debug + 'static>() -> impl Strategy<Value = T> {
    prop::sample::select(T::value_variants())
}

/// すべての編集コマンドを、通るものも通らないものも含めて作る。
/// Command に variant を足したら、ここにも足す (足し忘れは
/// `edit_generates_every_command` が失敗して教えてくれる)。
pub fn edit() -> impl Strategy<Value = Command> {
    let name = "[a-z]{1,6}";
    prop_oneof![
        name.prop_map(|name| Command::TrackAdd { name }),
        (0usize..9).prop_map(|track| Command::TrackRemove { track }),
        (0usize..9, name).prop_map(|(track, name)| Command::TrackRename { track, name }),
        (0usize..9, -80.0f32..30.0).prop_map(|(track, db)| Command::TrackSetGain { track, db }),
        (0usize..9, -6.0f32..60.0).prop_map(|(track, db)| Command::TrackSetDrive { track, db }),
        (0usize..9, any_value::<Instrument>())
            .prop_map(|(track, instrument)| Command::TrackSetInstrument { track, instrument }),
        (0usize..9, any_value::<Distortion>())
            .prop_map(|(track, distortion)| Command::TrackSetDistortion { track, distortion }),
        (0usize..9, 0u8..20).prop_map(|(track, bits)| Command::TrackSetCrushBits { track, bits }),
        (
            0usize..9,
            prop_oneof![Just(0.0f32), Just(-0.0f32), -100.0f32..60000.0]
        )
            .prop_map(|(track, hz)| Command::TrackSetCrushRate { track, hz }),
        (0usize..9, any_value::<Filter>())
            .prop_map(|(track, filter)| Command::TrackSetFilter { track, filter }),
        (0usize..9, 0.0f32..25000.0).prop_map(|(track, hz)| Command::TrackSetCutoff { track, hz }),
        (0usize..9, -0.5f32..1.5)
            .prop_map(|(track, amount)| Command::TrackSetResonance { track, amount }),
        (0usize..9, 0usize..9, -1.0f64..12.0).prop_map(|(track, scene, beats)| {
            Command::ClipSetLength {
                track,
                scene,
                beats,
            }
        }),
        (
            0usize..9,
            0usize..9,
            0u8..140,
            -1.0f64..8.0,
            -1.0f64..4.0,
            0u8..140
        )
            .prop_map(
                |(track, scene, pitch, start, length, velocity)| Command::NoteAdd {
                    track,
                    scene,
                    pitch,
                    start,
                    length,
                    velocity
                }
            ),
        (0usize..9, 0usize..9, 0usize..20).prop_map(|(track, scene, note)| Command::NoteRemove {
            track,
            scene,
            note
        }),
        (0usize..9, 0usize..9, 0usize..20, 0u8..140, -1.0f64..8.0).prop_map(
            |(track, scene, note, pitch, start)| Command::NoteMove {
                track,
                scene,
                note,
                pitch,
                start
            }
        ),
        (0usize..9, 0usize..9, 0usize..20, -1.0f64..4.0).prop_map(
            |(track, scene, note, length)| Command::NoteSetLength {
                track,
                scene,
                note,
                length
            }
        ),
        (0usize..9, 0usize..9, 0usize..20, 0u8..140).prop_map(|(track, scene, note, velocity)| {
            Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            }
        }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::NotesClear { track, scene }),
        (0usize..9).prop_map(|track| Command::TrackStop { track }),
        name.prop_map(|name| Command::SceneAdd { name }),
        (0usize..9).prop_map(|scene| Command::SceneLaunch { scene }),
        (0usize..9, 0usize..9, name).prop_map(|(track, scene, name)| Command::ClipSet {
            track,
            scene,
            name
        }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        (0usize..9, 0usize..9).prop_map(|(track, scene)| Command::ClipLaunch { track, scene }),
        (0.0f64..1200.0).prop_map(|bpm| Command::TempoSet { bpm }),
    ]
}

/// 編集コマンドに Undo / Redo を混ぜたもの。
pub fn any_command() -> impl Strategy<Value = Command> {
    prop_oneof![8 => edit(), 1 => Just(Command::Undo), 1 => Just(Command::Redo)]
}
