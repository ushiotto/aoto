//! テスト用: ランダムな [`Command`] を作る proptest の strategy。
//!
//! `proptest` feature を有効にしたときだけ存在する。`aoto-core` 自身の性質テストと、
//! ほかのクレートをまたぐ性質テスト (`crates/aoto-harness/tests/`) が同じ生成器を使うためのもの。

use clap::ValueEnum;
use proptest::prelude::*;

use crate::ids::Raw;
use crate::{
    ClipId, ClipRef, Command, Distortion, Filter, Instrument, NoteId, NoteRef, Ref, SceneId,
    SceneRef, TrackId, TrackRef,
};

/// enum の値すべてから選ぶ。値を足しても、ここは書き換えなくてよい。
pub fn any_value<T: ValueEnum + std::fmt::Debug + 'static>() -> impl Strategy<Value = T> {
    prop::sample::select(T::value_variants())
}

/// ID で指すときの数の範囲。デモの ID (1 から 150 ほど) と、そのあと配られる ID に当たるようにする。
const IDS: std::ops::Range<u64> = 0..200;

/// 番号 (0 と、ありそうにない大きさを含む) か ID。ID は、別の種類のものや、もうないものにも当たる。
fn selector<I: Raw + std::fmt::Debug>(positions: usize) -> impl Strategy<Value = Ref<I>> {
    prop_oneof![
        3 => (0..positions).prop_map(Ref::Position),
        1 => IDS.prop_map(|raw| Ref::Id { id: I::from_raw(raw) }),
    ]
}

fn track() -> impl Strategy<Value = TrackRef> {
    selector::<TrackId>(9)
}

fn scene() -> impl Strategy<Value = SceneRef> {
    selector::<SceneId>(9)
}

fn clip() -> impl Strategy<Value = ClipRef> {
    prop_oneof![
        4 => scene().prop_map(ClipRef::Scene),
        1 => IDS.prop_map(|raw| ClipRef::Clip { clip: ClipId::from_raw(raw) }),
    ]
}

fn note() -> impl Strategy<Value = NoteRef> {
    selector::<NoteId>(20)
}

/// すべての編集コマンド (Undo / Redo を除く) を、通るものも通らないものも含めて作る。
/// Command に編集の variant を足したら、ここにも足す。再生の variant なら [`runtime`] に足す
/// (足し忘れは `the_strategies_generate_every_command_in_its_own_class` が失敗して教えてくれる)。
pub fn edit() -> impl Strategy<Value = Command> {
    let name = "[a-z]{1,6}";
    prop_oneof![
        name.prop_map(|name| Command::TrackAdd { name }),
        (track()).prop_map(|track| Command::TrackRemove { track }),
        (track(), name).prop_map(|(track, name)| Command::TrackRename { track, name }),
        (track(), -80.0f32..30.0).prop_map(|(track, db)| Command::TrackSetGain { track, db }),
        (track(), -6.0f32..60.0).prop_map(|(track, db)| Command::TrackSetDrive { track, db }),
        (track(), any_value::<Instrument>())
            .prop_map(|(track, instrument)| Command::TrackSetInstrument { track, instrument }),
        (track(), any_value::<Distortion>())
            .prop_map(|(track, distortion)| Command::TrackSetDistortion { track, distortion }),
        (track(), 0u8..20).prop_map(|(track, bits)| Command::TrackSetCrushBits { track, bits }),
        (
            track(),
            prop_oneof![Just(0.0f32), Just(-0.0f32), -100.0f32..60000.0]
        )
            .prop_map(|(track, hz)| Command::TrackSetCrushRate { track, hz }),
        (track(), any_value::<Filter>())
            .prop_map(|(track, filter)| Command::TrackSetFilter { track, filter }),
        (track(), 0.0f32..25000.0).prop_map(|(track, hz)| Command::TrackSetCutoff { track, hz }),
        (track(), -0.5f32..1.5)
            .prop_map(|(track, amount)| Command::TrackSetResonance { track, amount }),
        (track(), clip(), -1.0f64..12.0).prop_map(|(track, scene, beats)| {
            Command::ClipSetLength {
                track,
                scene,
                beats,
            }
        }),
        (
            track(),
            clip(),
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
        (track(), clip(), note()).prop_map(|(track, scene, note)| Command::NoteRemove {
            track,
            scene,
            note
        }),
        (track(), clip(), note(), 0u8..140, -1.0f64..8.0).prop_map(
            |(track, scene, note, pitch, start)| Command::NoteMove {
                track,
                scene,
                note,
                pitch,
                start
            }
        ),
        (track(), clip(), note(), -1.0f64..4.0).prop_map(|(track, scene, note, length)| {
            Command::NoteSetLength {
                track,
                scene,
                note,
                length,
            }
        }),
        (track(), clip(), note(), 0u8..140).prop_map(|(track, scene, note, velocity)| {
            Command::NoteSetVelocity {
                track,
                scene,
                note,
                velocity,
            }
        }),
        (track(), clip()).prop_map(|(track, scene)| Command::NotesClear { track, scene }),
        name.prop_map(|name| Command::SceneAdd { name }),
        (track(), scene(), name).prop_map(|(track, scene, name)| Command::ClipSet {
            track,
            scene,
            name
        }),
        (track(), clip()).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        (0.0f64..1200.0).prop_map(|bpm| Command::TempoSet { bpm }),
    ]
}

/// すべての再生のコマンド (起動・停止) を、通るものも通らないものも含めて作る。
pub fn runtime() -> impl Strategy<Value = Command> {
    prop_oneof![
        (track()).prop_map(|track| Command::TrackStop { track }),
        scene().prop_map(|scene| Command::SceneLaunch { scene }),
        (track(), clip()).prop_map(|(track, scene)| Command::ClipLaunch { track, scene }),
    ]
}

/// Undo / Redo 以外のすべて (編集と再生)。対象を selector で指すコマンドは、すべてここから出る。
pub fn direct() -> impl Strategy<Value = Command> {
    prop_oneof![8 => edit(), 3 => runtime()]
}

/// 編集に、再生のコマンドと Undo / Redo を混ぜたもの。
pub fn any_command() -> impl Strategy<Value = Command> {
    prop_oneof![
        8 => edit(),
        3 => runtime(),
        1 => Just(Command::Undo),
        1 => Just(Command::Redo)
    ]
}

/// まとめて実行する編集の並び (バッチ)。空の並び、通らない編集、編集ではないコマンドが混ざることもある。
pub fn batch() -> impl Strategy<Value = Vec<Command>> {
    let member = prop_oneof![
        20 => edit(),
        1 => runtime(),
        1 => Just(Command::Undo),
    ];
    prop::collection::vec(member, 0..6)
}

/// ジェスチャーの合言葉。少ない種類から選ぶので、続けて同じものが出る。空や長すぎるものも出る。
pub fn gesture() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        6 => Just(None),
        6 => prop::sample::select(vec!["a", "b"]).prop_map(|key| Some(key.to_owned())),
        1 => Just(Some(String::new())),
        1 => Just(Some("x".repeat(crate::MAX_GESTURE_BYTES + 1))),
    ]
}
