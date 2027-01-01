//! テスト用: ランダムな [`Command`] を作る proptest の strategy。
//!
//! `proptest` feature を有効にしたときだけ存在する。`aoto-core` 自身の性質テストと、
//! ほかのクレートをまたぐ性質テスト (`crates/aoto-harness/tests/`) が同じ生成器を使うためのもの。

use clap::ValueEnum;
use proptest::prelude::*;

use crate::curve::Bend;
use crate::ids::{IdAllocator, Raw};
use crate::mapping::Dial;
use crate::{
    AssetId, AssetRef, AssetSource, Automation, Beats, ChainPart, ChainPlace, ClipId, ClipParam,
    ClipRef, Command, CommandError, Device, DeviceId, DeviceKind, DeviceRef, EmptySlots,
    EnvelopePoint, EnvelopeTarget, EnvelopeTargetRef, FollowDeed, FollowUnit, Host, HostRef,
    Identity, Instrument, LaunchMode, LaunchQuantize, LfoId, LfoRate, LfoShape, LineHome,
    LineHomeRef, Macro, MacroId, MacroRef, MacroTarget, MapControl, MapSource, MapTarget,
    MapTargetRef, MappingId, MappingRef, MixParam, Monitor, NewNote, NoteId, NoteRef,
    NoteTransform, NotesRef, Pad, PadId, ParamHome, ParamId, ParamValue, PlacementRef,
    PlacementsRef, PointShape, QuantizeGrid, Rack, RackChain, RackChainId, RackChainRef, RackId,
    RackRef, Range, Ref, ResumeScope, SceneDeed, SceneFollowUnit, SceneId, SceneRef, Session,
    SongPosition, TrackId, TrackRef, WarpScale, LEGACY_CHAIN, MAX_MACROS_PER_RACK,
    MAX_MACRO_NAME_BYTES, MAX_MACRO_TARGETS,
};

/// enum の値すべてから選ぶ。値を足しても、ここは書き換えなくてよい。
pub fn any_value<T: ValueEnum + std::fmt::Debug + 'static>() -> impl Strategy<Value = T> {
    prop::sample::select(T::value_variants())
}

/// ID で指すときの数の範囲。デモの ID (1 から 200 ほど。終わりの 30 個がデバイス) と、そのあと配られる ID に当たるようにする。
const IDS: std::ops::Range<u64> = 0..240;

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

/// デバイスのチェーンの持ち主。マスターが、トラック 1 本よりよく出る。
fn host() -> impl Strategy<Value = HostRef> {
    prop_oneof![3 => track().prop_map(Host::Track), 1 => Just(Host::Master)]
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

fn device() -> impl Strategy<Value = DeviceRef> {
    selector::<DeviceId>(8)
}

/// `param` に書く値。表の範囲の少し外まで、0 と -0.0、ほかのパラメータの選択肢を含む。
pub fn param_value(param: ParamId) -> BoxedStrategy<ParamValue> {
    let any_choice = prop::sample::select(
        ParamId::all()
            .filter_map(|param| match param.descriptor().range {
                Range::Choice { choices } => Some(choices),
                Range::Number { .. } => None,
            })
            .flatten()
            .copied()
            .collect::<Vec<_>>(),
    );
    match param.descriptor().range {
        Range::Number { min, max, .. } => {
            let margin = (max - min) * 0.25;
            prop_oneof![
                8 => (min - margin..max + margin).prop_map(ParamValue::Number),
                4 => (0u8..20).prop_map(ParamValue::from),
                1 => Just(ParamValue::Number(-0.0)),
                1 => Just(ParamValue::Number(min)),
                1 => Just(ParamValue::Number(max)),
                1 => any_choice,
            ]
            .boxed()
        }
        Range::Choice { choices } => prop_oneof![
            6 => prop::sample::select(choices),
            1 => any_choice,
            1 => (-2.0f32..2.0).prop_map(ParamValue::Number),
        ]
        .boxed(),
    }
}

/// 新しいトラックにない種類のデバイスを、よく挿す位置: ノートのデバイスは音源の前、エフェクトは音源の後ろ。
const fn added_at(kind: DeviceKind) -> usize {
    match kind.part() {
        ChainPart::Notes => 1,
        ChainPart::Instrument | ChainPart::Audio => 2,
    }
}

/// 新しいトラックにない種類のデバイスを [`added_at`] に挿す。
fn insert_added() -> impl Strategy<Value = Command> {
    let added: Vec<DeviceKind> = DeviceKind::ALL
        .into_iter()
        .filter(|kind| !LEGACY_CHAIN.contains(kind))
        .collect();
    (host(), prop::sample::select(added)).prop_map(|(track, kind)| Command::DeviceInsert {
        track,
        position: added_at(kind),
        kind,
        chain: None,
    })
}

/// パラメータと、それを持つデバイスの指し方、書く値。新しいトラックのチェーンでの位置に当たりやすくしてある
/// (別の種類のデバイスや、ないデバイスにも当たる)。新しいトラックにない種類 (EQ、サチュレーター) は、
/// [`edit`] がよく挿す位置を指す。
fn set_param() -> impl Strategy<Value = (DeviceRef, ParamId, ParamValue)> {
    any_value::<ParamId>().prop_flat_map(|param| {
        let home = LEGACY_CHAIN
            .iter()
            .position(|kind| *kind == param.device())
            .map_or_else(|| added_at(param.device()), |index| index + 1);
        let device = prop_oneof![3 => Just(Ref::Position(home)), 1 => device()];
        (device, Just(param), param_value(param))
    })
}

/// `param` に書く値。表の範囲の少し外まで、端と、0 と -0.0 を含む。
fn mix_value(param: MixParam) -> impl Strategy<Value = f32> {
    let descriptor = param.descriptor();
    let (min, max) = (descriptor.min, descriptor.max);
    let margin = (max - min) * 0.25;
    prop_oneof![
        8 => min - margin..max + margin,
        2 => prop::sample::select(vec![min, max, 0.0, -0.0]),
    ]
}

fn note() -> impl Strategy<Value = NoteRef> {
    selector::<NoteId>(20)
}

/// リターンとグループを足し、行き先と、コンプレッサーの鍵をつなぎ替え、消す編集。宛先は、足したもの (デモのうしろ) に当たりやすくしてある。
pub fn routing() -> impl Strategy<Value = Command> {
    let name = "[a-z]{1,6}";
    // 選択肢が 3 段に重なり、どの腕にも入る。ヒープに置かなければ、腕の数だけスタックに積まれる。
    let target = || {
        prop_oneof![3 => (7usize..12).prop_map(Ref::Position), 1 => selector::<TrackId>(12)].boxed()
    };
    let source = || prop_oneof![1 => target(), 1 => track()].boxed();
    let host = || prop_oneof![4 => source().prop_map(Host::Track), 1 => Just(Host::Master)].boxed();
    prop_oneof![
        2 => name.prop_map(|name| Command::ReturnAdd { name }),
        2 => name.prop_map(|name| Command::GroupAdd { name }),
        4 => (source(), prop::option::weighted(0.8, target()))
            .prop_map(|(track, group)| Command::TrackSetOutput { track, group }),
        6 => (source(), target(), mix_value(MixParam::VolumeDb))
            .prop_map(|(track, to, level_db)| Command::SendSet { track, to, level_db }),
        2 => (source(), target(), any::<bool>())
            .prop_map(|(track, to, pre)| Command::SendSetPre { track, to, pre }),
        1 => (source(), target()).prop_map(|(track, to)| Command::SendRemove { track, to }),
        1 => target().prop_map(|track| Command::TrackRemove { track }),
        2 => (host(), 1usize..3).prop_map(|(track, position)| Command::DeviceInsert {
            track,
            position,
            kind: DeviceKind::Compressor, chain: None }),
        4 => (host(), 1usize..3, prop::option::weighted(0.9, source())).prop_map(
            |(track, device, from)| Command::DeviceSetKey {
                track,
                device: Ref::Position(device),
                source: from,
            }
        ),
    ]
}

fn asset() -> impl Strategy<Value = AssetRef> {
    selector::<AssetId>(4)
}

/// アセットの中身。少ない種類から選ぶので、同じ中身が何度も出る。範囲の外の値も混ざる。
fn asset_source() -> impl Strategy<Value = Box<AssetSource>> {
    (
        "[a-z]{0,6}",
        0u8..3,
        prop_oneof![8 => 40u64..400, 1 => Just(0)],
        0u16..4,
        prop::sample::select(vec![7_999, 44_100, 48_000, 768_001]),
        0u64..20,
    )
        .prop_map(|(name, content, bytes, channels, sample_rate, frames)| {
            Box::new(AssetSource {
                name,
                content: Identity::from_digest(bytes, [content; 32]),
                channels,
                sample_rate,
                frames,
            })
        })
}

/// アセットのフレーム。[`asset_source`] の長さの、少し外まで。
fn frame() -> impl Strategy<Value = u64> {
    prop_oneof![20 => 0u64..22, 1 => Just(u64::MAX)]
}

/// オーディオクリップの値に書く数。表の範囲の少し外まで、端と、0 と -0.0 を含む。
fn clip_value(param: ClipParam) -> impl Strategy<Value = f32> {
    let descriptor = param.descriptor();
    let (min, max) = (descriptor.min, descriptor.max);
    let margin = (max - min) * 0.25;
    prop_oneof![
        8 => min - margin..max + margin,
        2 => prop::sample::select(vec![min, max, 0.0, -0.0]),
    ]
}

/// オーディオトラックを足し、クリップを置き、鳴らし方を変える編集。宛先は、足したもの (デモのうしろ) に当たりやすくしてある。
pub fn audio_clips() -> impl Strategy<Value = Command> {
    let on = || prop_oneof![6 => (7usize..9).prop_map(Ref::Position), 1 => track()];
    let at = || prop_oneof![6 => (1usize..3).prop_map(|scene| ClipRef::Scene(Ref::Position(scene))), 1 => clip()];
    let row = || prop_oneof![6 => (1usize..3).prop_map(Ref::Position), 1 => scene()];
    let sound = any_value::<ClipParam>().prop_flat_map(|param| (Just(param), clip_value(param)));
    prop_oneof![
        3 => "[a-z]{1,6}".prop_map(|name| Command::AudioTrackAdd { name }),
        3 => asset_source().prop_map(|source| Command::AssetAdd { source }),
        6 => (on(), row(), 1usize..3, prop::option::of("[a-z]{1,6}")).prop_map(
            |(track, scene, asset, name)| Command::ClipSetAudio {
                track,
                scene,
                asset: Ref::Position(asset),
                name,
            }
        ),
        3 => (on(), at(), frame(), frame()).prop_map(|(track, scene, start, end)| {
            Command::ClipSetRegion { track, scene, start, end }
        }),
        2 => (on(), at(), frame())
            .prop_map(|(track, scene, frame)| Command::ClipSetStart { track, scene, frame }),
        3 => (on(), at(), frame(), frame()).prop_map(|(track, scene, start, end)| {
            Command::ClipSetLoop { track, scene, start, end }
        }),
        2 => (on(), at(), any::<bool>()).prop_map(|(track, scene, enabled)| {
            Command::ClipSetLoopEnabled { track, scene, enabled }
        }),
        5 => (on(), at(), sound).prop_map(|(track, scene, (param, value))| {
            Command::ClipSetSound { track, scene, param, value }
        }),
        1 => (on(), at()).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        1 => (on(), at(), 0.1f64..9.0)
            .prop_map(|(track, scene, beats)| Command::ClipSetLength { track, scene, beats }),
        1 => (on(), at(), note(), 0u8..140).prop_map(|(track, scene, note, velocity)| {
            Command::NoteSetVelocity { track, scene, note, velocity }
        }),
    ]
}

/// すべての編集コマンド (Undo / Redo を除く) を、通るものも通らないものも含めて作る。
/// Command に編集の variant を足したら、ここにも足す。再生の variant なら [`runtime`] に足す
/// (足し忘れは `the_strategies_generate_every_command_in_its_own_class` が失敗して教えてくれる)。
///
/// 組ごとに `boxed` でヒープに置く (置かなければ、作った木が値のまま、テストのスレッドのスタックに積まれる)。
pub fn edit() -> impl Strategy<Value = Command> {
    prop_oneof![
        10 => sound_and_notes().boxed(),
        2 => routing().boxed(),
        1 => mapping().boxed(),
        2 => audio_clips().boxed(),
        2 => relocation().boxed(),
        2 => envelopes().boxed(),
        2 => warping().boxed(),
        2 => lfos().boxed(),
        2 => arrangement().boxed(),
        2 => racking().boxed(),
        2 => macro_command().boxed(),
        1 => crossing().boxed(),
        2 => several_notes().boxed(),
        1 => pads().boxed(),
    ]
}

/// ドラムのパッドの編集。トラック 1 と 2 に集めるので、同じノートで重なるものも、もうないパッドも、別の音源のうしろに隠れたものも出る。
pub fn pads() -> impl Strategy<Value = Command> {
    let on = || prop_oneof![8 => (1usize..3).prop_map(Ref::Position), 1 => track()].boxed();
    let pad = || selector::<PadId>(6);
    let key = || prop_oneof![12 => 36u8..40, 1 => Just(127), 1 => Just(128)];
    let strength = || {
        prop::option::of(
            prop_oneof![8 => prop::sample::select(vec![1u8, 40, 41, 80, 81, 127]), 1 => any::<u8>()],
        )
    };
    let sound = || prop::option::weighted(0.6, asset());
    let param = || {
        let own = Pad::params().collect::<Vec<_>>();
        prop_oneof![9 => prop::sample::select(own), 1 => any_value::<ParamId>()]
    };
    let exit = prop::option::weighted(
        0.8,
        prop_oneof![
            9 => (0usize..5).prop_map(RackChainRef::from),
            1 => selector::<RackChainId>(4),
        ],
    );
    let name = || prop_oneof![9 => "[a-z]{0,4}", 1 => Just("x".repeat(256))];
    prop_oneof![
        6 => (on(), key(), sound(), strength(), strength(), prop::option::of(name())).prop_map(
            |(track, note, asset, low, high, name)| Command::PadAdd { track, note, asset, low, high, name }
        ),
        2 => (on(), pad()).prop_map(|(track, pad)| Command::PadRemove { track, pad }),
        2 => on().prop_map(|track| Command::PadsClear { track }),
        2 => (on(), pad(), name()).prop_map(|(track, pad, name)| Command::PadRename { track, pad, name }),
        4 => (on(), pad(), key(), strength(), strength())
            .prop_map(|(track, pad, note, low, high)| Command::PadSetKeys { track, pad, note, low, high }),
        3 => (on(), pad(), sound()).prop_map(|(track, pad, asset)| Command::PadSetSample { track, pad, asset }),
        3 => (on(), pad(), exit).prop_map(|(track, pad, chain)| Command::PadSetChain { track, pad, chain }),
        6 => (on(), pad(), param().prop_flat_map(|param| (Just(param), param_value(param)))).prop_map(
            |(track, pad, (param, value))| Command::DeviceSetParam {
                track: Host::Track(track),
                device: pad.into(),
                param,
                value,
            }
        ),
        1 => on().prop_map(|track| Command::tune(track, ParamId::Instrument, Instrument::Saw)),
    ]
}

/// ノートの差に書く拍: 格子の上のもの、端数のあるもの、0 と -0.0。
fn note_shift() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => (-16i8..17).prop_map(|step| f64::from(step) / 8.0),
        2 => -2.0f64..2.0,
        1 => prop::sample::select(vec![0.0, -0.0, 1.0 / 3.0]),
    ]
}

/// いくつものノートの指し方: すべてか、番号と ID の混ざった並び。空の並び、2 度書いたもの、ないものも出る。
pub fn notes() -> impl Strategy<Value = NotesRef> {
    prop_oneof![
        2 => Just(NotesRef::All),
        4 => prop::collection::vec((1usize..5).prop_map(Ref::Position), 0..3).prop_map(NotesRef::These),
        1 => prop::collection::vec(note(), 0..4).prop_map(NotesRef::These),
    ]
}

/// 1 つのクリップの、いくつものノートをまとめて直す編集。宛先は、デモの、ノートのあるクリップに当たりやすくしてある。
pub fn several_notes() -> impl Strategy<Value = Command> {
    let on = || prop_oneof![4 => (1usize..7).prop_map(Ref::Position), 1 => track()].boxed();
    let at = || {
        let row = (1usize..4).prop_map(|scene| ClipRef::Scene(Ref::Position(scene)));
        prop_oneof![4 => row, 1 => clip()].boxed()
    };
    let which = || (on(), at(), notes());
    let new = (0u8..130, 0u8..34, 0u8..9, 0u8..130).prop_map(|(pitch, start, length, velocity)| {
        NewNote {
            pitch,
            start: f64::from(start) / 8.0,
            length: f64::from(length) / 4.0,
            velocity,
        }
    });
    let amount = prop_oneof![2 => Just(1.0), 1 => Just(0.0), 3 => -0.1f64..1.1];
    prop_oneof![
        3 => (which(), note_shift(), -14i16..15).prop_map(|((track, scene, notes), beats, pitch)| {
            Command::NotesMove { track, scene, notes, beats, pitch }
        }),
        2 => (which(), note_shift())
            .prop_map(|((track, scene, notes), beats)| Command::NotesStretch { track, scene, notes, beats }),
        2 => (which(), -40i16..40)
            .prop_map(|((track, scene, notes), by)| Command::NotesVelocity { track, scene, notes, by }),
        1 => which().prop_map(|(track, scene, notes)| Command::NotesRemove { track, scene, notes }),
        2 => (which(), note_shift(), -14i16..15).prop_map(|((track, scene, notes), beats, pitch)| {
            Command::NotesCopy { track, scene, notes, beats, pitch }
        }),
        2 => (on(), at(), prop::collection::vec(new, 0..4))
            .prop_map(|(track, scene, notes)| Command::NotesAdd { track, scene, notes }),
        3 => (which(), any_value::<QuantizeGrid>(), amount, any::<bool>()).prop_map(
            |((track, scene, notes), grid, amount, ends)| Command::NotesQuantize {
                track,
                scene,
                notes,
                grid,
                amount,
                ends,
            }
        ),
        3 => (which(), any_value::<NoteTransform>())
            .prop_map(|((track, scene, notes), how)| Command::NotesTransform { track, scene, notes, how }),
    ]
}

/// 曲の配置を置く・消す・動かす・縮める・分ける編集。よく重なるように、狭い範囲から選ぶ。1/16 拍の格子に乗らない位置と、1 tick だけ
/// 違う位置、下限より短い長さ、役割の合わないトラック、ないものも出る。
pub fn arrangement() -> impl Strategy<Value = Command> {
    // [`routing`] と同じわけで、ヒープに置く。
    let on = || prop_oneof![6 => (1usize..4).prop_map(Ref::Position), 1 => track()].boxed();
    let at = || {
        prop_oneof![
            6 => (1usize..4).prop_map(|scene| ClipRef::Scene(Ref::Position(scene))),
            1 => clip(),
        ]
        .boxed()
    };
    let which = || {
        prop_oneof![
            6 => (0usize..6).prop_map(PlacementRef::Position),
            1 => IDS.prop_map(|raw| PlacementRef::Clip { clip: ClipId::from_raw(raw) }),
        ]
        .boxed()
    };
    let beat = || {
        prop_oneof![
            6 => (0u8..48).prop_map(|step| SongPosition::Beats(f64::from(step) / 4.0)),
            3 => (0u32..24, 0u64..3).prop_map(|(step, ticks)| {
                let near = Beats::from_ticks(Beats::whole(step).ticks() / 2 + ticks);
                SongPosition::Beats(near.to_f64())
            }),
            2 => (0.0f64..12.0).prop_map(SongPosition::Beats),
            1 => position(),
        ]
        .boxed()
    };
    let length = || {
        prop_oneof![
            3 => Just(None),
            5 => (0u8..32).prop_map(|step| Some(f64::from(step) / 4.0)),
            2 => (-0.1f64..3.0).prop_map(Some),
        ]
        .boxed()
    };
    let row = prop_oneof![6 => (1usize..4).prop_map(Ref::Position), 1 => scene()];
    let whole = (row, beat(), length(), any::<bool>()).prop_map(|(scene, start, length, rests)| {
        Command::ArrangeScene {
            scene,
            start,
            length,
            rests,
        }
    });
    let again = prop::option::weighted(0.6, beat());
    let add = (on(), at(), beat(), length()).prop_map(|(track, scene, start, length)| {
        Command::ArrangeAdd {
            track,
            scene,
            start,
            length,
        }
    });
    let to = prop::option::weighted(0.4, on());
    let fade = || {
        let beats = prop_oneof![6 => 0.0f64..2.0, 1 => prop::sample::select(vec![0.0, -1.0, 1e8])];
        prop::option::weighted(0.7, beats)
    };
    prop_oneof![
        6 => add.boxed(),
        2 => (on(), which())
            .prop_map(|(track, placement)| Command::ArrangeRemove { track, placement }),
        4 => (on(), which(), beat(), to).prop_map(|(track, placement, start, to_track)| {
            Command::ArrangeMove { track, placement, start, to_track }
        }),
        4 => (on(), which(), beat(), beat()).prop_map(|(track, placement, start, end)| {
            Command::ArrangeTrim { track, placement, start, end }
        }),
        4 => (on(), which(), beat())
            .prop_map(|(track, placement, at)| Command::ArrangeSplit { track, placement, at }),
        2 => (on(), which(), again)
            .prop_map(|(track, placement, at)| Command::ArrangeDuplicate { track, placement, at }),
        1 => (on(), which(), prop_oneof![6 => 0.0f64..20.0, 1 => prop::sample::select(vec![-1.0, 1e8, 2e8])])
            .prop_map(|(track, placement, beats)| Command::ArrangeOffset { track, placement, beats }),
        3 => (on(), which(), fade(), fade()).prop_map(|(track, placement, fade_in, fade_out)| {
            Command::ArrangeFade { track, placement, fade_in, fade_out }
        }),
        3 => whole.boxed(),
        3 => time_edits().boxed(),
        4 => several_placements().boxed(),
    ]
}

/// 曲の時間を入れる・抜く編集。長さ 0、逆向きの範囲、曲の終わりを越えるものも出る。
pub fn time_edits() -> impl Strategy<Value = Command> {
    let beat = || {
        prop_oneof![
            8 => (0u8..96).prop_map(|step| f64::from(step) / 4.0),
            2 => 0.0f64..24.0,
            1 => prop::sample::select(vec![-1.0, 1.0 / 3.0, 1e6]),
        ]
    };
    let length = prop_oneof![
        8 => (0u8..32).prop_map(|step| f64::from(step) / 4.0),
        2 => 0.0f64..8.0,
        1 => prop::sample::select(vec![-1.0, 1e-9, 999_990.0, 1e6, 1e8]),
    ];
    prop_oneof![
        (beat(), length).prop_map(|(at, length)| Command::ArrangeInsertTime {
            at: SongPosition::Beats(at),
            length,
        }),
        (beat(), beat()).prop_map(|(start, end)| Command::ArrangeDeleteTime {
            start: SongPosition::Beats(start),
            end: SongPosition::Beats(end),
        }),
    ]
}

/// 曲のいくつもの配置をまとめて直す編集。空の並び、2 度書いたもの、曲にない ID、曲や行の外へ出るずらし方も出る。
pub fn several_placements() -> impl Strategy<Value = Command> {
    let named = || {
        let clips = prop::collection::vec(IDS.prop_map(ClipId::from_raw), 0..4);
        prop_oneof![
            3 => Just(PlacementsRef::All),
            2 => clips.prop_map(PlacementsRef::These),
        ]
        .boxed()
    };
    let beats = || {
        prop_oneof![
            6 => (-24i8..24).prop_map(|step| f64::from(step) / 4.0),
            1 => prop::sample::select(vec![0.0, -0.0, 1.0 / 3.0, 1e8, -1e8]),
        ]
        .boxed()
    };
    let tracks = || {
        prop_oneof![4 => Just(0), 2 => -2i32..3, 1 => prop::sample::select(vec![i32::MIN, i32::MAX])].boxed()
    };
    prop_oneof![
        3 => (named(), beats(), tracks())
            .prop_map(|(placements, beats, tracks)| Command::PlacementsMove { placements, beats, tracks }),
        3 => (named(), beats(), tracks())
            .prop_map(|(placements, beats, tracks)| Command::PlacementsCopy { placements, beats, tracks }),
        1 => named().prop_map(|placements| Command::PlacementsRemove { placements }),
    ]
}

/// ワープを決め、マーカーを足す・動かす・消す編集。[`asset_source`] の音は数十フレームしかないので、拍も小節も小さい。
pub fn warping() -> impl Strategy<Value = Command> {
    let on = || prop_oneof![6 => (7usize..9).prop_map(Ref::Position), 1 => track()];
    let at = || prop_oneof![6 => (1usize..3).prop_map(|scene| ClipRef::Scene(Ref::Position(scene))), 1 => clip()];
    let beat = || prop_oneof![8 => -0.0005f64..0.002, 1 => prop::sample::select(vec![-0.0, 2e6])];
    let bpm = 15.0f64..1_100.0;
    let bars = prop_oneof![8 => 0.00001f64..0.001, 1 => prop::sample::select(vec![0.0, -1.0, 4.0])];
    prop_oneof![
        2 => (on(), at(), any::<bool>())
            .prop_map(|(track, scene, enabled)| Command::ClipSetWarp { track, scene, enabled }),
        4 => (on(), at(), bpm)
            .prop_map(|(track, scene, bpm)| Command::ClipSetWarpTempo { track, scene, bpm }),
        2 => (on(), at(), bars)
            .prop_map(|(track, scene, bars)| Command::ClipSetWarpBars { track, scene, bars }),
        2 => (on(), at(), any_value::<WarpScale>())
            .prop_map(|(track, scene, by)| Command::ClipScaleWarp { track, scene, by }),
        3 => (on(), at(), frame(), prop::option::of(beat())).prop_map(
            |(track, scene, frame, beat)| Command::WarpMarkerAdd { track, scene, frame, beat }
        ),
        3 => (on(), at(), 0usize..5, frame(), beat()).prop_map(
            |(track, scene, marker, frame, beat)| Command::WarpMarkerMove {
                track,
                scene,
                marker,
                frame,
                beat,
            }
        ),
        2 => (on(), at(), 0usize..5)
            .prop_map(|(track, scene, marker)| Command::WarpMarkerRemove { track, scene, marker }),
    ]
}

/// エンベロープの先と、そこに書く値。デバイスは、新しいトラックのチェーンでの位置に当たりやすくしてある。
fn envelope_target() -> impl Strategy<Value = (EnvelopeTargetRef, BoxedStrategy<ParamValue>)> {
    let moving: Vec<ParamId> = ParamId::all()
        .filter(|param| param.descriptor().automation != Automation::Never)
        .collect();
    let param = prop_oneof![
        8 => prop::sample::select(moving),
        1 => any_value::<ParamId>(),
    ];
    let of_device = param.prop_flat_map(|param| {
        let home = LEGACY_CHAIN.iter().position(|kind| *kind == param.device());
        let home = home.map_or_else(|| added_at(param.device()), |index| index + 1);
        let device = prop_oneof![6 => Just(Ref::Position(home)), 1 => device()];
        (device, Just(param))
    });
    prop_oneof![
        6 => of_device.prop_map(|(device, param)| {
            (EnvelopeTarget::DeviceParam { device, param }, param_value(param))
        }),
        3 => any_value::<MixParam>().prop_map(|param| {
            let value = mix_value(param).prop_map(ParamValue::Number).boxed();
            (EnvelopeTarget::TrackMix { param }, value)
        }),
        2 => (6usize..12).prop_map(|to| {
            let value = mix_value(MixParam::VolumeDb).prop_map(ParamValue::Number).boxed();
            (EnvelopeTarget::SendLevel { to: Ref::Position(to) }, value)
        }),
    ]
}

/// 点 1 つ。拍は、同じものが続けて出るように、少ない種類から選ぶ (クリップの終わりより後ろと、通らないものを含む)。
fn envelope_point(value: BoxedStrategy<ParamValue>) -> impl Strategy<Value = EnvelopePoint> {
    let beat = prop_oneof![
        8 => (0u8..24).prop_map(|step| f64::from(step) / 4.0),
        4 => 0.0f64..5.0,
        1 => prop::sample::select(vec![-0.0, -1.0, 1024.0, 1024.5, 1_000_001.0]),
    ];
    let shape = prop_oneof![
        8 => Just(PointShape::Hold),
        8 => Just(PointShape::LINEAR),
        8 => (-1.0..=1.0f64).prop_map(|own| PointShape::Line(Bend::written(own))),
        1 => prop::sample::select(vec![1.0, -1.0, 1e-300, 1.000_1, -2.0])
            .prop_map(|own| PointShape::Line(Bend::written(own))),
    ];
    (beat, value, shape).prop_map(|(beat, value, shape)| EnvelopePoint { beat, value, shape })
}

/// クリップと曲の時間のエンベロープを置く・消す・点を変える編集。
pub fn envelopes() -> impl Strategy<Value = Command> {
    let on = || {
        prop_oneof![
            12 => (1usize..5).prop_map(HostRef::from),
            2 => track().prop_map(Host::Track),
            1 => Just(Host::Master),
        ]
    };
    let row = || (1usize..4).prop_map(LineHomeRef::from);
    let at = move || {
        prop_oneof![
            6 => row(),
            1 => clip().prop_map(LineHome::Clip),
            4 => Just(LineHome::Song),
        ]
    };
    let set = envelope_target().prop_flat_map(move |(target, value)| {
        // 値の取り合わせが、線の引けない先でも通るように、半分は、すべての点を hold にして順に並べる。
        let points = prop::collection::vec(envelope_point(value), 0..6);
        (on(), at(), Just(target), points, any::<[bool; 2]>()).prop_map(
            |(track, scene, target, mut points, [sort, hold])| {
                if sort {
                    points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
                    points.dedup_by(|a, b| a.beat == b.beat);
                }
                if hold {
                    for point in &mut points {
                        point.shape = PointShape::Hold;
                    }
                }
                Command::EnvelopeSet {
                    track,
                    scene,
                    target,
                    points,
                }
            },
        )
    });
    let set_point = envelope_target().prop_flat_map(move |(target, value)| {
        (on(), at(), Just(target), envelope_point(value)).prop_map(
            |(track, scene, target, point)| Command::EnvelopeSetPoint {
                track,
                scene,
                target,
                point,
            },
        )
    });
    let move_point = envelope_target().prop_flat_map(move |(target, value)| {
        (on(), at(), Just(target), 0usize..5, envelope_point(value)).prop_map(
            |(track, scene, target, point, to)| Command::EnvelopeMovePoint {
                track,
                scene,
                target,
                point,
                beat: to.beat,
                value: to.value,
            },
        )
    });
    // 上のものは、マスターでは、ほとんど通らない (先がクリップのトラックのもの)。
    let volume = mix_value(MixParam::VolumeDb).prop_map(ParamValue::Number);
    let mastered = envelope_point(volume.boxed()).prop_map(|point| Command::EnvelopeSetPoint {
        track: Host::Master,
        scene: LineHome::Song,
        target: EnvelopeTarget::TrackMix {
            param: MixParam::VolumeDb,
        },
        point,
    });
    prop_oneof![
        1 => mastered.boxed(),
        6 => set.boxed(),
        4 => set_point.boxed(),
        3 => move_point.boxed(),
        2 => (on(), at(), envelope_target(), 0usize..5).prop_map(|(track, scene, (target, _), point)| {
            Command::EnvelopeRemovePoint { track, scene, target, point }
        }).boxed(),
        1 => (on(), at(), envelope_target()).prop_map(|(track, scene, (target, _))| {
            Command::EnvelopeClear { track, scene, target }
        }).boxed(),
    ]
}

/// LFO を足す・変える・消す編集。範囲の少し外の値と、動かせない先も出る。
pub fn lfos() -> impl Strategy<Value = Command> {
    let on = || {
        prop_oneof![
            6 => (1usize..4).prop_map(HostRef::from),
            1 => track().prop_map(Host::Track),
            2 => Just(Host::Master),
        ]
    };
    let lfo = || prop_oneof![8 => (0usize..4).prop_map(Ref::Position), 1 => selector::<LfoId>(9)];
    let rate = || {
        prop_oneof![
            4 => prop::sample::select(vec![0.0625f64, 0.25, 0.5, 1.0, 3.0, 4.0, 256.0, 300.0])
                .prop_map(LfoRate::Beats),
            2 => (0.0f64..9.0).prop_map(LfoRate::Beats),
            3 => (0.0f64..21.0).prop_map(LfoRate::Hz),
            1 => prop::sample::select(vec![-1.0f64, 0.0, 0.01, 20.0]).prop_map(LfoRate::Hz),
        ]
    };
    let share = |low: f32| {
        prop_oneof![
            8 => low..1.0f32,
            2 => prop::sample::select(vec![low, -0.0, 1.0, 1.5]),
        ]
    };
    let target = || envelope_target().prop_map(|(target, _)| target);
    prop_oneof![
        5 => (on(), any_value::<LfoShape>(), rate())
            .prop_map(|(track, shape, rate)| Command::LfoAdd { track, shape, rate }).boxed(),
        1 => (on(), lfo()).prop_map(|(track, lfo)| Command::LfoRemove { track, lfo }).boxed(),
        2 => (on(), lfo(), any_value::<LfoShape>())
            .prop_map(|(track, lfo, shape)| Command::LfoSetShape { track, lfo, shape }).boxed(),
        2 => (on(), lfo(), rate())
            .prop_map(|(track, lfo, rate)| Command::LfoSetRate { track, lfo, rate }).boxed(),
        2 => (on(), lfo(), share(0.0))
            .prop_map(|(track, lfo, phase)| Command::LfoSetPhase { track, lfo, phase }).boxed(),
        1 => (on(), lfo(), any::<u32>())
            .prop_map(|(track, lfo, seed)| Command::LfoSetSeed { track, lfo, seed }).boxed(),
        9 => (on(), lfo(), target(), share(-1.0)).prop_map(|(track, lfo, target, depth)| {
            Command::LfoSetDepth { track, lfo, target, depth }
        }).boxed(),
        2 => (on(), lfo(), target()).prop_map(|(track, lfo, target)| {
            Command::LfoClearTarget { track, lfo, target }
        }).boxed(),
    ]
}

/// 割り当ての出どころ。少ない種類から選ぶので、同じつまみが何度も出る。範囲の外の番号も混ざる。
pub fn map_source() -> impl Strategy<Value = MapSource> {
    let control = prop_oneof![
        6 => prop::sample::select(vec![0u8, 1, 64, 74, 119, 120]).prop_map(MapControl::Cc),
        3 => prop::sample::select(vec![0u8, 36, 37, 127, 128]).prop_map(MapControl::Note),
        2 => prop::sample::select(vec![0u8, 1, 31, 32]).prop_map(MapControl::Cc14),
        3 => (
            prop::sample::select(vec![1u8, 32, 74, 119, 120]),
            prop::sample::select(vec![MapControl::CcTwos, MapControl::CcSign, MapControl::CcOffset]),
        )
            .prop_map(|(number, way)| way(number)),
    ];
    let input = prop_oneof![
        3 => Just(None),
        2 => prop::sample::select(vec!["101", "102", "a/b", ""])
            .prop_map(|id| Some(id.to_owned())),
    ];
    let channel = prop::sample::select(vec![1u8, 1, 1, 2, 16, 0, 17]);
    (input, channel, control).prop_map(|(input, channel, control)| MapSource {
        input,
        channel,
        control,
    })
}

/// 割り当ての先。すべての種類が出る。
pub fn map_target() -> impl Strategy<Value = MapTargetRef> {
    prop_oneof![
        4 => (host(), set_param()).prop_map(|(track, (device, param, _))| {
            MapTarget::DeviceParam { track, device, param }
        }),
        2 => (track(), any_value::<MixParam>())
            .prop_map(|(track, param)| MapTarget::TrackMix { track, param }),
        2 => (track(), (6usize..12).prop_map(Ref::Position))
            .prop_map(|(track, to)| MapTarget::SendLevel { track, to }),
        1 => Just(MapTarget::MasterVolume),
        4 => (host(), macro_ref()).prop_map(|(track, r#macro)| MapTarget::Macro { track, r#macro }),
        2 => (track(), scene()).prop_map(|(track, scene)| MapTarget::ClipLaunch { track, scene }),
        1 => scene().prop_map(|scene| MapTarget::SceneLaunch { scene }),
        1 => track().prop_map(|track| MapTarget::TrackStop { track }),
        1 => Just(MapTarget::PlayStop),
        1 => Just(MapTarget::TransportStart),
        1 => Just(MapTarget::TransportStop),
        1 => track().prop_map(|track| MapTarget::TrackArm { track }),
        1 => track().prop_map(|track| MapTarget::TrackMute { track }),
        1 => track().prop_map(|track| MapTarget::TrackOff { track }),
        1 => track().prop_map(|track| MapTarget::TrackSolo { track }),
    ]
}

/// MIDI の割り当てを足す・変える・消す編集。
pub fn mapping() -> impl Strategy<Value = Command> {
    let mapping = || selector::<MappingId>(5).prop_map(|mapping: MappingRef| mapping);
    let end = || {
        prop_oneof![
            4 => prop::sample::select(vec![-1.0f32, -0.0, 0.0, 1.0, 2.0, 6.0]),
            1 => -80.0f32..20_000.0,
        ]
    };
    prop_oneof![
        5 => (map_source(), map_target())
            .prop_map(|(source, target)| Command::MappingAdd { source, target }),
        1 => (mapping(), map_source())
            .prop_map(|(mapping, source)| Command::MappingSetSource { mapping, source }),
        2 => (mapping(), end(), end())
            .prop_map(|(mapping, from, to)| Command::MappingSetRange { mapping, from, to }),
        1 => mapping().prop_map(|mapping| Command::MappingRemove { mapping }),
    ]
}

/// [`routing`]・[`mapping`]・[`audio_clips`]・[`relocation`] のほかの編集すべて。
#[expect(clippy::too_many_lines, reason = "組ごとのファイルに分けるまで (#392)")]
fn sound_and_notes() -> impl Strategy<Value = Command> {
    let name = "[a-z]{1,6}";
    prop_oneof![
        name.prop_map(|name| Command::TrackAdd { name }),
        (track()).prop_map(|track| Command::TrackRemove { track }),
        (track(), name).prop_map(|(track, name)| Command::TrackRename { track, name }),
        (track(), 0_usize..12).prop_map(|(track, position)| Command::TrackMove { track, position }),
        track().prop_map(|track| Command::TrackDuplicate { track }),
        (host(), 0usize..9, any_value::<DeviceKind>()).prop_map(|(track, position, kind)| {
            Command::DeviceInsert {
                track,
                position,
                kind,
                chain: None,
            }
        }),
        insert_added(),
        (host(), device()).prop_map(|(track, device)| Command::DeviceRemove { track, device }),
        (host(), device(), 0usize..9).prop_map(|(track, device, position)| {
            Command::DeviceMove {
                track,
                device,
                position,
                chain: None,
            }
        }),
        (host(), device(), any::<bool>()).prop_map(|(track, device, bypassed)| {
            Command::DeviceSetBypass {
                track,
                device,
                bypassed,
            }
        }),
        (host(), set_param()).prop_map(|(track, (device, param, value))| {
            Command::DeviceSetParam {
                track,
                device: device.into(),
                param,
                value,
            }
        }),
        (host(), device(), prop::option::weighted(0.8, track())).prop_map(
            |(track, device, source)| Command::DeviceSetKey {
                track,
                device,
                source,
            }
        ),
        any_value::<MixParam>()
            .prop_flat_map(|param| (track(), Just(param), mix_value(param)))
            .prop_map(|(track, param, value)| Command::TrackSetMix {
                track,
                param,
                value
            }),
        (track(), any::<bool>()).prop_map(|(track, muted)| Command::TrackSetMute { track, muted }),
        (track(), any::<bool>()).prop_map(|(track, off)| Command::TrackSetOff { track, off }),
        (track(), any::<bool>())
            .prop_map(|(track, soloed)| Command::TrackSetSolo { track, soloed }),
        (track(), any::<bool>()).prop_map(|(track, armed)| Command::TrackSetArm { track, armed }),
        (
            track(),
            prop_oneof![Just(Monitor::Off), Just(Monitor::Auto), Just(Monitor::In)]
        )
            .prop_map(|(track, monitor)| Command::TrackSetMonitor { track, monitor }),
        mix_value(MixParam::VolumeDb).prop_map(|volume_db| Command::MasterSetVolume { volume_db }),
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
        (0_usize..9, name).prop_map(|(position, name)| Command::SceneInsert { position, name }),
        (scene(), name).prop_map(|(scene, name)| Command::SceneRename { scene, name }),
        scene().prop_map(|scene| Command::SceneRemove { scene }),
        (scene(), 0_usize..9).prop_map(|(scene, position)| Command::SceneMove { scene, position }),
        scene().prop_map(|scene| Command::SceneDuplicate { scene }),
        scene_follow(scene),
        scene().prop_map(|scene| Command::SceneClearFollow { scene }),
        (track(), scene(), name).prop_map(|(track, scene, name)| Command::ClipSet {
            track,
            scene,
            name
        }),
        (track(), clip()).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        (0.0f64..1200.0).prop_map(|bpm| Command::TempoSet { bpm }),
        asset_source().prop_map(|source| Command::AssetAdd { source }),
        asset().prop_map(|asset| Command::AssetRemove { asset }),
        (track(), asset()).prop_map(|(track, asset)| Command::TrackSetSample { track, asset }),
        track().prop_map(|track| Command::TrackClearSample { track }),
        (track(), asset()).prop_map(|(track, asset)| Command::TrackSetTable { track, asset }),
        track().prop_map(|track| Command::TrackClearTable { track }),
        (asset(), asset_source())
            .prop_map(|(asset, source)| Command::AssetReplace { asset, source }),
        (
            0u8..70,
            prop::sample::select(&[0u8, 1, 2, 3, 4, 8, 16, 64, 128][..])
        )
            .prop_map(|(numerator, denominator)| Command::TimeSignatureSet {
                numerator,
                denominator
            }),
        (
            position(),
            1_u8..9,
            prop::sample::select(&[0u8, 2, 4, 8, 16][..])
        )
            .prop_map(|(at, numerator, denominator)| Command::SignatureChangeSet {
                at,
                numerator,
                denominator
            }),
        (position(), 10.0..1_100.0_f64).prop_map(|(at, bpm)| Command::TempoChangeSet { at, bpm }),
        position().prop_map(|at| Command::TempoChangeRemove { at }),
        (position(), position()).prop_map(|(from, to)| Command::TempoChangeMove { from, to }),
        position().prop_map(|at| Command::SignatureChangeRemove { at }),
        (position(), position()).prop_map(|(from, to)| Command::SignatureChangeMove { from, to }),
        (position(), position()).prop_map(|(start, end)| Command::LoopSet { start, end }),
        any::<bool>().prop_map(|enabled| Command::LoopSetEnabled { enabled }),
        (position(), position()).prop_map(|(start, end)| Command::PunchSet { start, end }),
        any::<bool>().prop_map(|enabled| Command::PunchSetEnabled { enabled }),
        any::<bool>().prop_map(|enabled| Command::MetronomeSetEnabled { enabled }),
        prop_oneof![
            4 => -70.0f64..12.0,
            1 => prop::sample::select(&[-60.0, 6.0, 0.0, -0.0, 6.5][..]),
        ]
        .prop_map(|db| Command::MetronomeSetLevel { db }),
        (0u8..7).prop_map(|bars| Command::CountInSet { bars }),
        any_value::<LaunchQuantize>().prop_map(|quantize| Command::LaunchSetQuantize { quantize }),
        any_value::<EmptySlots>()
            .prop_map(|empty_slots| Command::LaunchSetEmptySlots { empty_slots }),
        (track(), clip(), any_value::<LaunchMode>())
            .prop_map(|(track, scene, mode)| Command::ClipSetLaunchMode { track, scene, mode }),
        (
            track(),
            clip(),
            prop::option::of(any_value::<LaunchQuantize>())
        )
            .prop_map(|(track, scene, quantize)| Command::ClipSetLaunchQuantize {
                track,
                scene,
                quantize
            }),
        (
            (track(), clip()),
            prop::sample::select(&[0u16, 1, 1, 2, 3, 8, 1_024, 1_025][..]),
            any_value::<FollowUnit>(),
            (choice(), choice()),
        )
            .prop_map(|((track, scene), count, unit, (a, b))| {
                Command::ClipSetFollow {
                    track,
                    scene,
                    count,
                    unit,
                    a: a.0,
                    chance_a: a.1,
                    b: b.0,
                    chance_b: b.1,
                }
            }),
        (track(), clip()).prop_map(|(track, scene)| Command::ClipClearFollow { track, scene }),
    ]
}

/// トラックを動かす・複製する・消す・グループに入れる・つなぐ編集。近くの番号に当たる。並びの外の位置も、少し混ざる。
pub fn track_places() -> impl Strategy<Value = Command> {
    let near = || prop_oneof![5 => (1usize..9).prop_map(Ref::Position), 1 => track()].boxed();
    prop_oneof![
        6 => (near(), 0_usize..12)
            .prop_map(|(track, position)| Command::TrackMove { track, position }),
        3 => near().prop_map(|track| Command::TrackDuplicate { track }),
        1 => near().prop_map(|track| Command::TrackRemove { track }),
        1 => Just(Command::GroupAdd { name: "group".to_owned() }),
        1 => Just(Command::ReturnAdd { name: "return".to_owned() }),
        3 => (near(), prop::option::weighted(0.8, near()))
            .prop_map(|(track, group)| Command::TrackSetOutput { track, group }),
        3 => routing(),
    ]
}

/// シーンを挿す・動かす・複製する・消す・名前を変える編集。近くの行に当たる。ないシーンと、並びの外の位置も、少し混ざる。
pub fn scenery() -> impl Strategy<Value = Command> {
    let row = || prop_oneof![5 => (1usize..5).prop_map(Ref::Position), 1 => scene()].boxed();
    let name = || prop::sample::select(&["x", "y", ""][..]).prop_map(str::to_owned);
    prop_oneof![
        2 => (0_usize..7, name())
            .prop_map(|(position, name)| Command::SceneInsert { position, name }),
        4 => (row(), 0_usize..7)
            .prop_map(|(scene, position)| Command::SceneMove { scene, position }),
        2 => row().prop_map(|scene| Command::SceneDuplicate { scene }),
        3 => row().prop_map(|scene| Command::SceneRemove { scene }),
        2 => (row(), name()).prop_map(|(scene, name)| Command::SceneRename { scene, name }),
        4 => scene_follow(row),
        1 => row().prop_map(|scene| Command::SceneClearFollow { scene }),
    ]
}

/// `row` のシーンのフォローアクション。範囲の外の値と、ないシーンの名指しを含む。
pub fn scene_follow<S>(row: impl Fn() -> S) -> impl Strategy<Value = Command>
where
    S: Strategy<Value = SceneRef> + 'static,
{
    let deed = |scene: S| {
        let named = [
            "nothing", "again", "stop", "next", "previous", "first", "last", "any", "other",
        ];
        let named = prop::sample::select(named.to_vec());
        prop_oneof![
            2 => named.prop_map(|name| name.parse().unwrap_or(SceneDeed::Nothing)),
            1 => scene.prop_map(|scene| SceneDeed::Scene { scene }),
        ]
    };
    let chance = || prop_oneof![4 => 0u8..=100, 1 => 101u8..=120];
    let unit = any_value::<SceneFollowUnit>();
    let count = prop_oneof![6 => 1u16..5, 1 => prop::sample::select(&[0u16, 1_024, 1_025][..])];
    let (a, b) = (deed(row()), deed(row()));
    (row(), count, unit, (a, chance()), (b, chance())).prop_map(
        |(scene, count, unit, (a, chance_a), (b, chance_b))| Command::SceneSetFollow {
            scene,
            count,
            unit,
            a,
            chance_a,
            b,
            chance_b,
        },
    )
}

/// クリップを移す・写す・複製する編集。空のスロット、埋まったスロット、役割の合わないトラック、ないものに当たる。
/// 埋まったプロジェクトでも通るものが出るように、消す・シーンを足す・置くも、少し混ぜる。
pub fn relocation() -> impl Strategy<Value = Command> {
    // [`routing`] と同じわけで、ヒープに置く。
    let near = || prop_oneof![4 => (1usize..5).prop_map(Ref::Position), 1 => track()].boxed();
    let row = || prop_oneof![4 => (1usize..5).prop_map(Ref::Position), 1 => scene()].boxed();
    let at = || prop_oneof![4 => row().prop_map(ClipRef::Scene), 1 => clip()].boxed();
    prop_oneof![
        4 => (near(), at(), near(), row()).prop_map(|(track, scene, to_track, to_scene)| {
            Command::ClipMove { track, scene, to_track, to_scene }
        }),
        4 => (near(), at(), near(), row()).prop_map(|(track, scene, to_track, to_scene)| {
            Command::ClipCopy { track, scene, to_track, to_scene }
        }),
        3 => (near(), at()).prop_map(|(track, scene)| Command::ClipDuplicate { track, scene }),
        3 => (near(), at()).prop_map(|(track, scene)| Command::ClipClear { track, scene }),
        2 => (near(), row()).prop_map(|(track, scene)| Command::ClipSet {
            track,
            scene,
            name: "put".to_owned(),
        }),
        3 => (near(), at(), prop::sample::select(&[1u16, 2][..]), choice(), choice()).prop_map(
            |(track, scene, count, a, b)| Command::ClipSetFollow {
                track,
                scene,
                count,
                unit: FollowUnit::Loops,
                a: a.0,
                chance_a: a.1,
                b: b.0,
                chance_b: b.1,
            }
        ),
    ]
}

/// フォローアクションの、すること 1 つと、その重み。範囲の外の重みと、ないクリップを含む。
fn choice() -> impl Strategy<Value = (FollowDeed<ClipRef>, u8)> {
    let deed = prop_oneof![
        3 => prop::sample::select(vec![
            FollowDeed::Nothing,
            FollowDeed::Again,
            FollowDeed::Stop,
            FollowDeed::Next,
            FollowDeed::Previous,
            FollowDeed::First,
            FollowDeed::Last,
            FollowDeed::Any,
            FollowDeed::Other,
        ]),
        2 => clip().prop_map(|clip| FollowDeed::Clip { clip }),
    ];
    (deed, prop::sample::select(&[0u8, 1, 50, 100, 100, 101][..]))
}

/// 曲の上の位置。2 つの書き方の両方、通らないもの (負、0 の小節、小節に入らない拍、遠すぎる位置) を含む。
pub fn position() -> impl Strategy<Value = SongPosition> {
    prop_oneof![
        4 => (0u32..40).prop_map(|quarters| SongPosition::Beats(f64::from(quarters) / 4.0)),
        2 => (-2.0f64..40.0).prop_map(SongPosition::Beats),
        1 => prop::sample::select(&[-0.0, 1_000_000.0, 1_000_000.5, 2_000_000.0][..])
            .prop_map(SongPosition::Beats),
        4 => (0u32..9, 0u32..9, prop::sample::select(&[0u32, 0, 120, 240, 479, 480, 2000][..]))
            .prop_map(|(bar, beat, tick)| SongPosition::Bar { bar, beat, tick }),
    ]
}

/// すべての再生のコマンド (起動・停止) を、通るものも通らないものも含めて作る。
pub fn runtime() -> impl Strategy<Value = Command> {
    prop_oneof![
        (track()).prop_map(|track| Command::TrackStop { track }),
        (track()).prop_map(|track| Command::TrackStopNow { track }),
        (proptest::option::of(track()), any::<bool>())
            .prop_map(|(track, now)| Command::ArrangeReturn { track, now }),
        scene().prop_map(|scene| Command::SceneLaunch { scene }),
        (track(), clip()).prop_map(|(track, scene)| Command::ClipLaunch { track, scene }),
        prop_oneof![
            Just(ResumeScope::All),
            host().prop_map(|track| ResumeScope::Track { track }),
            (host(), envelope_target())
                .prop_map(|(track, (target, _))| ResumeScope::Value { track, target }),
        ]
        .prop_map(|scope| Command::EnvelopeResume { scope }),
        Just(Command::TransportStart),
        Just(Command::TransportStop),
        Just(Command::TransportToggle),
        position().prop_map(|position| Command::TransportSeek { position }),
        any::<u32>().prop_map(|seed| Command::FollowSetSeed { seed }),
        any::<bool>().prop_map(|armed| Command::EnvelopeArm { armed }),
    ]
}

/// Undo / Redo 以外のすべて (編集と再生)。対象を selector で指すコマンドは、すべてここから出る。
pub fn direct() -> impl Strategy<Value = Command> {
    prop_oneof![8 => edit().boxed(), 3 => runtime().boxed()]
}

/// 編集に、再生のコマンドと Undo / Redo を混ぜたもの。
pub fn any_command() -> impl Strategy<Value = Command> {
    prop_oneof![
        8 => edit().boxed(),
        3 => runtime().boxed(),
        1 => Just(Command::Undo),
        1 => Just(Command::Redo)
    ]
}

/// まとめて実行する編集の並び (バッチ)。空の並び、通らない編集、編集ではないコマンドが混ざることもある。
pub fn batch() -> impl Strategy<Value = Vec<Command>> {
    let member = prop_oneof![
        20 => edit().boxed(),
        1 => runtime().boxed(),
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

/// オーディオクリップ (ファイルの版 17 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_audio_clips(command: &Command) -> bool {
    matches!(
        command,
        Command::AudioTrackAdd { .. }
            | Command::ClipSetAudio { .. }
            | Command::ClipSetRegion { .. }
            | Command::ClipSetStart { .. }
            | Command::ClipSetLoop { .. }
            | Command::ClipSetLoopEnabled { .. }
            | Command::ClipSetSound { .. }
    )
}

/// エンベロープ (ファイルの版 21 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_envelopes(command: &Command) -> bool {
    matches!(
        command,
        Command::EnvelopeSet { .. }
            | Command::EnvelopeClear { .. }
            | Command::EnvelopeSetPoint { .. }
            | Command::EnvelopeMovePoint { .. }
            | Command::EnvelopeRemovePoint { .. }
    )
}

/// ワープ (ファイルの版 24 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_warp(command: &Command) -> bool {
    matches!(
        command,
        Command::ClipSetWarp { .. }
            | Command::ClipSetWarpTempo { .. }
            | Command::ClipSetWarpBars { .. }
            | Command::ClipScaleWarp { .. }
            | Command::WarpMarkerAdd { .. }
            | Command::WarpMarkerMove { .. }
            | Command::WarpMarkerRemove { .. }
    )
}

/// LFO (ファイルの版 25 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_lfos(command: &Command) -> bool {
    matches!(
        command,
        Command::LfoAdd { .. }
            | Command::LfoRemove { .. }
            | Command::LfoSetShape { .. }
            | Command::LfoSetRate { .. }
            | Command::LfoSetPhase { .. }
            | Command::LfoSetSeed { .. }
            | Command::LfoSetDepth { .. }
            | Command::LfoClearTarget { .. }
    )
}

/// ラック (ファイルの版 28 から) と、その中のマクロ (版 29 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_racks(command: &Command) -> bool {
    matches!(
        command,
        Command::RackGroup { .. }
            | Command::RackUngroup { .. }
            | Command::RackRemove { .. }
            | Command::RackMove { .. }
            | Command::RackSetBypass { .. }
            | Command::RackChainAdd { .. }
            | Command::RackChainDuplicate { .. }
            | Command::RackChainRemove { .. }
            | Command::RackChainRename { .. }
            | Command::RackChainSetGain { .. }
            | Command::RackChainSetMute { .. }
            | Command::MacroAdd { .. }
            | Command::MacroRemove { .. }
            | Command::MacroRename { .. }
            | Command::MacroMap { .. }
            | Command::MacroUnmap { .. }
            | Command::MacroSet { .. }
            | Command::DeviceInsert { chain: Some(_), .. }
            | Command::DeviceMove { chain: Some(_), .. }
    )
}

/// 曲 (ファイルの版 27 から) のコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub const fn needs_the_song(command: &Command) -> bool {
    matches!(
        command,
        Command::ArrangeAdd { .. }
            | Command::ArrangeRemove { .. }
            | Command::ArrangeMove { .. }
            | Command::ArrangeTrim { .. }
            | Command::ArrangeSplit { .. }
            | Command::ArrangeDuplicate { .. }
            | Command::ArrangeOffset { .. }
            | Command::ArrangeFade { .. }
            | Command::ArrangeInsertTime { .. }
            | Command::ArrangeDeleteTime { .. }
            | Command::ArrangeScene { .. }
            | Command::PlacementsMove { .. }
            | Command::PlacementsCopy { .. }
            | Command::PlacementsRemove { .. }
    )
}

/// ラックを 1 つ置く手順。コマンドでは作れない形も置ける。
#[derive(Debug, Clone)]
pub struct RackSeed {
    /// 何番めの持ち主か (数で割った余り。最後がマスター)。
    host: usize,
    /// 持ち主のエフェクトの、何番めから (0 始まり) 入れるか。
    first: usize,
    /// チェーンごとの、デバイスの数、音量、ミュート、名前。
    chains: Vec<(usize, f32, bool, String)>,
    macros: Vec<MacroSeed>,
    /// マクロの決まりを、1 つだけ破る。
    flaw: Option<MacroFlaw>,
}

/// ラックに置くマクロ 1 つ。
#[derive(Debug, Clone)]
pub struct MacroSeed {
    value: f32,
    name: String,
    /// ラックの中の、線の引けるパラメータの、まだ選んでいないものの何番めか (数で割った余り) と、範囲の両端 (目盛りの上の、0 から 1)。
    targets: Vec<(usize, f64, f64)>,
}

/// マクロの決まりの破り方。どれも、ほかの決まりには合ったまま、1 つだけを破る。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacroFlaw {
    TooManyMacros,
    TooManyTargets,
    LongName,
    Value(OddNumber),
    Outside,
    OtherParam,
    NotLinear,
    Range(OddNumber),
    Unsorted,
    Twice,
    Contested,
}

/// 範囲の外の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OddNumber {
    Below,
    Above,
    Nan,
    Infinite,
}

impl OddNumber {
    const ALL: [Self; 4] = [Self::Below, Self::Above, Self::Nan, Self::Infinite];

    /// `min` から `max` の外の数。
    fn beside(self, min: f32, max: f32) -> f32 {
        match self {
            Self::Below => min - 0.01 * (max - min),
            Self::Above => max + 0.01 * (max - min),
            Self::Nan => f32::NAN,
            Self::Infinite => f32::INFINITY,
        }
    }
}

impl MacroFlaw {
    /// すべての破り方。
    pub fn all() -> impl Iterator<Item = Self> {
        let odd = OddNumber::ALL.into_iter();
        let odd = odd.flat_map(|own| [Self::Value(own), Self::Range(own)]);
        odd.chain([
            Self::TooManyMacros,
            Self::TooManyTargets,
            Self::LongName,
            Self::Outside,
            Self::OtherParam,
            Self::NotLinear,
            Self::Unsorted,
            Self::Twice,
            Self::Contested,
        ])
    }

    /// `rack` のマクロを、この決まりだけ破ったものにする。はじめのマクロに先が 2 つあること。`outside` は、ラックの外のデバイス。
    fn mar(
        self,
        rack: &mut Rack,
        devices: &[Device],
        outside: DeviceId,
        ids: &mut IdAllocator,
    ) -> Result<(), CommandError> {
        let Some(first) = rack.macros.first_mut() else {
            return Ok(());
        };
        let Some(target) = first.targets.first().copied() else {
            return Ok(());
        };
        let mut retarget = |target: MacroTarget| {
            first.targets = vec![target];
        };
        let own = devices.iter().find(|own| own.id == target.device);
        let kind = own.map(Device::kind);
        match self {
            Self::TooManyMacros => {
                while rack.macros.len() <= MAX_MACROS_PER_RACK {
                    rack.macros.push(Macro {
                        id: ids.allocate()?,
                        name: String::new(),
                        value: 0.0,
                        targets: Vec::new(),
                    });
                }
            }
            Self::TooManyTargets => first.targets = vec![target; MAX_MACRO_TARGETS + 1],
            Self::LongName => first.name = "n".repeat(MAX_MACRO_NAME_BYTES + 1),
            Self::Value(odd) => first.value = odd.beside(0.0, 1.0),
            Self::Outside => retarget(MacroTarget {
                device: outside,
                ..target
            }),
            Self::OtherParam => {
                let mut all = ParamId::all().map(ParamId::descriptor);
                let other = all
                    .find(|own| Some(own.device) != kind && own.automation == Automation::Linear);
                let param = other.map_or(target.param, |own| own.id);
                retarget(MacroTarget { param, ..target });
            }
            Self::NotLinear => {
                let mut own = kind.map_or(&[][..], DeviceKind::params).iter();
                let hold = own.find(|own| own.descriptor().automation != Automation::Linear);
                // どのデバイスにもあるわけではない (Gain にはない)。ないなら、ほかの破り方にする。
                let Some(param) = hold.copied() else {
                    return Self::Unsorted.mar(rack, devices, outside, ids);
                };
                retarget(MacroTarget { param, ..target });
            }
            Self::Range(odd) => {
                let full = Dial::Param(target.param).full();
                let to = odd.beside(full.from, full.to);
                retarget(MacroTarget { to, ..target });
            }
            Self::Unsorted => first.targets.reverse(),
            Self::Twice => first.targets.insert(0, target),
            Self::Contested => {
                let id = ids.allocate()?;
                let (name, value) = (String::new(), 0.0);
                let targets = vec![target];
                rack.macros.truncate(MAX_MACROS_PER_RACK - 1);
                rack.macros.push(Macro {
                    id,
                    name,
                    value,
                    targets,
                });
            }
        }
        Ok(())
    }
}

/// `device` の、線の引けるパラメータ。
fn linear(device: &Device) -> impl Iterator<Item = ParamId> {
    let own = device.kind().params().iter().copied();
    own.filter(|own| own.descriptor().automation == Automation::Linear)
}

/// マクロ 0 から 3 個と、ときどき、その決まりの破れ。
fn macros() -> impl Strategy<Value = (Vec<MacroSeed>, Option<MacroFlaw>)> {
    let share = || prop_oneof![1 => Just(0.0), 1 => Just(1.0), 3 => 0.0f64..1.0];
    let value = prop_oneof![1 => Just(0.0f32), 1 => Just(-0.0), 1 => Just(1.0), 4 => 0.0f32..1.0];
    // 両端が同じ範囲も出す。
    let range = prop_oneof![
        9 => (share(), share()),
        1 => share().prop_map(|own| (own, own)),
    ];
    let target = (any::<usize>(), range).prop_map(|(pick, (from, to))| (pick, from, to));
    let targets = prop::collection::vec(target, 0..=4);
    let own = (value, "[a-z]{0,4}", targets).prop_map(|(value, name, targets)| MacroSeed {
        value,
        name,
        targets,
    });
    let flaws: Vec<MacroFlaw> = MacroFlaw::all().collect();
    let flaw = prop::option::weighted(0.15, prop::sample::select(flaws));
    (prop::collection::vec(own, 0..=3), flaw)
}

/// 決まりどおりにも、そうでなくもなるラック。
pub fn rack() -> impl Strategy<Value = RackSeed> {
    let gain = prop::sample::select(vec![0.0f32, -0.0, 6.0, -6.5, -70.0]);
    // 小さいチェーンを多めに: 大きいとほとんど置けず、最後のデバイスごと消えるところも通らない。
    let devices = prop_oneof![3 => 0usize..=1, 1 => 2usize..4];
    let chain = (devices, gain, any::<bool>(), "[a-z]{0,4}");
    let chains = prop::collection::vec(chain, 1..=4);
    (0usize..4, 0usize..5, chains, macros()).prop_map(|(host, first, chains, (macros, flaw))| {
        RackSeed {
            host,
            first,
            chains,
            macros,
            flaw,
        }
    })
}

impl RackSeed {
    /// チェーンの数と、それぞれのデバイスの数を決めたもの。0 dB で、ミュートなし。
    #[must_use]
    pub fn of(host: usize, first: usize, devices: &[usize]) -> Self {
        let chains = devices.iter();
        Self {
            host,
            first,
            chains: chains.map(|n| (*n, 0.0, false, String::new())).collect(),
            macros: Vec::new(),
            flaw: None,
        }
    }

    /// 持ち主を `host` 番め (0 始まり。トラックの数なら、マスター) にしたもの。
    #[must_use]
    pub const fn on(mut self, host: usize) -> Self {
        self.host = host;
        self
    }

    /// `targets` の数だけのマクロがあり、それぞれに、その数の先があるもの。範囲は、いっぱいの、行きと帰りが交互。
    #[must_use]
    pub fn turned(mut self, targets: &[usize]) -> Self {
        let own = |count: &usize| {
            let ends = [(0.0, 1.0), (1.0, 0.0)].into_iter().cycle();
            // 7 おきに選ぶ: 隣り合うデバイスにまたがるように。
            let targets = ends
                .zip(0..*count)
                .map(|((from, to), at)| (at * 7, from, to));
            MacroSeed {
                value: 0.25,
                name: "turn".to_owned(),
                targets: targets.collect(),
            }
        };
        self.macros = targets.iter().map(own).collect();
        self
    }

    /// マクロのないもの。
    #[must_use]
    pub fn plain(mut self) -> Self {
        self.macros.clear();
        self.flaw = None;
        self
    }

    /// マクロの決まりを、1 つだけ破ったもの。
    #[must_use]
    pub fn marred(mut self, flaw: MacroFlaw) -> Self {
        self.flaw = Some(flaw);
        self
    }

    /// チェーンごとの音量とミュートを、前から順に決めたもの。
    #[must_use]
    pub fn mixed(mut self, levels: &[(f32, bool)]) -> Self {
        for (own, (gain_db, muted)) in self.chains.iter_mut().zip(levels) {
            (own.1, own.2) = (*gain_db, *muted);
        }
        self
    }

    /// どのチェーンとマクロにも、この名前を付けたもの。
    #[must_use]
    pub fn named(mut self, name: &str) -> Self {
        for own in &mut self.chains {
            name.clone_into(&mut own.3);
        }
        for own in &mut self.macros {
            name.clone_into(&mut own.name);
        }
        self
    }

    /// `session` に、Undo できる 1 段として置く。
    ///
    /// # Errors
    ///
    /// 並びと合わない (ラックか鍵のあるデバイスに当たる、デバイスが 1 つもない、数が多すぎる) とき。その場合、何も変わらない。
    pub fn place(&self, session: &mut Session) -> Result<(), CommandError> {
        let project = session.project();
        let host = self.host % (project.tracks.len() + 1);
        let master = &project.master;
        let on_master = (Host::Master, &master.devices, &master.racks);
        let track = project.tracks.get(host);
        let (id, devices, racks) = track.map_or(on_master, |own| {
            (Host::Track(own.id), &own.devices, &own.racks)
        });
        let effects = devices
            .iter()
            .filter(|own| own.kind().part() == ChainPart::Audio);
        let effects: Vec<DeviceId> = effects.skip(self.first).map(|own| own.id).collect();
        let order: Vec<DeviceId> = devices.iter().map(|own| own.id).collect();
        let devices = devices.clone();
        let before = racks.clone();
        let mut after = before.clone();
        session.put_racks(id, before, |ids| {
            let id = ids.allocate()?;
            let mut left = effects.into_iter();
            let mut chains = Vec::new();
            for (count, gain_db, muted, name) in &self.chains {
                chains.push(RackChain {
                    id: ids.allocate()?,
                    name: name.clone(),
                    gain_db: *gain_db,
                    muted: *muted,
                    devices: left.by_ref().take(*count).collect(),
                });
            }
            // 表は、チェーンの順。デバイスのないものは、どこに置いても通らない。
            let own = chains.iter().find_map(|own| own.devices.first());
            let ahead = |rack: &&Rack| {
                let theirs = rack.devices().next();
                order.iter().position(|id| Some(id) == theirs.as_ref())
                    < order.iter().position(|id| Some(id) == own)
            };
            let place = after.iter().filter(ahead).count();
            let mut rack = Rack {
                id,
                chains,
                bypassed: false,
                macros: Vec::new(),
            };
            self.wire(&mut rack, &devices, ids)?;
            after.insert(place, rack);
            Ok(after)
        })
    }

    /// 置くラック `rack` に、マクロを付ける。先は、中のデバイスの、線の引けるパラメータから 1 度ずつ選ぶ。
    fn wire(
        &self,
        rack: &mut Rack,
        devices: &[Device],
        ids: &mut IdAllocator,
    ) -> Result<(), CommandError> {
        let inside: Vec<DeviceId> = rack.devices().collect();
        let held = devices.iter().filter(|own| inside.contains(&own.id));
        let mut free: Vec<(DeviceId, ParamId)> = held
            .flat_map(|own| linear(own).map(move |param| (own.id, param)))
            .collect();
        let mut target = |(pick, from, to): (usize, f64, f64)| {
            let at = pick.checked_rem(free.len())?;
            let (device, param) = free.remove(at);
            let dial = Dial::Param(param);
            let (from, to) = (dial.at(dial.full(), from), dial.at(dial.full(), to));
            Some(MacroTarget {
                device,
                param,
                from,
                to,
            })
        };
        // 破るには、はじめのマクロに、違う先が 2 つ要る。
        let pair = MacroSeed {
            value: 0.5,
            name: String::new(),
            targets: vec![(0, 0.0, 1.0), (0, 1.0, 0.0)],
        };
        let pair = self.flaw.map(|_| pair);
        for own in pair.iter().chain(&self.macros) {
            let mut targets: Vec<MacroTarget> = own
                .targets
                .iter()
                .copied()
                .filter_map(&mut target)
                .collect();
            targets.sort_by_key(MacroTarget::order);
            rack.macros.push(Macro {
                id: ids.allocate()?,
                name: own.name.clone(),
                value: own.value,
                targets,
            });
        }
        let outside = devices.iter().find(|own| !inside.contains(&own.id));
        let outside = outside.map_or(DeviceId::from_raw(0), |own| own.id);
        let flaw = self.flaw.map(|own| own.mar(rack, devices, outside, ids));
        flaw.transpose().map(drop)
    }
}

/// ラックのあるプロジェクトへの 1 手。
#[derive(Debug, Clone)]
pub enum RackTurn {
    Edit(Command),
    Batch(Vec<Command>),
    Rack(RackSeed),
    Undo,
    Redo,
}

impl RackTurn {
    /// `session` に対して行う。
    ///
    /// # Errors
    ///
    /// 断られたとき。その場合、何も変わらない。
    pub fn take(&self, session: &mut Session) -> Result<(), CommandError> {
        match self {
            Self::Edit(command) => session.dispatch(command),
            Self::Batch(commands) => session.transact(commands, None, None),
            Self::Rack(seed) => seed.place(session),
            Self::Undo => session.dispatch(&Command::Undo),
            Self::Redo => session.dispatch(&Command::Redo),
        }
    }
}

/// ラックを作る・ほどく・消す編集と、そのチェーンの編集。ないものと、範囲の外の値も出る。
pub fn racking() -> impl Strategy<Value = Command> {
    // [`routing`] と同じわけで、ヒープに置く。
    let host =
        || prop_oneof![6 => (1usize..=3).prop_map(HostRef::from), 2 => Just(Host::Master)].boxed();
    let rack = || {
        prop_oneof![9 => (0usize..4).prop_map(RackRef::from), 1 => selector::<RackId>(4)].boxed()
    };
    let chain = || {
        let number = (0usize..5).prop_map(RackChainRef::from);
        prop_oneof![9 => number, 1 => selector::<RackChainId>(4)].boxed()
    };
    let name = || prop_oneof![9 => "[a-z]{0,4}", 1 => Just("n".repeat(256))].boxed();
    let gain = prop_oneof![
        3 => prop::sample::select(vec![0.0f32, -0.0, 6.0, -70.0]),
        3 => -12.0f32..6.0,
        1 => prop::sample::select(vec![6.5f32, -71.0]),
    ];
    // 幅は 1 つから 3 つ。ときどき、うしろから前へ。
    let span = (1usize..9, 0usize..3, prop::bool::weighted(0.1));
    prop_oneof![
        6 => (host(), span).prop_map(|(track, (first, more, turned))| {
            let (first, last) = if turned { (first + more, first) } else { (first, first + more) };
            Command::RackGroup { track, first: first.into(), last: last.into() }
        }).boxed(),
        // チェーンが 2 つ以上あると断られるので、多めに。
        4 => (host(), rack()).prop_map(|(track, rack)| Command::RackUngroup { track, rack }).boxed(),
        1 => (host(), rack()).prop_map(|(track, rack)| Command::RackRemove { track, rack }).boxed(),
        3 => (host(), rack(), 1usize..10)
            .prop_map(|(track, rack, position)| Command::RackMove { track, rack, position }).boxed(),
        2 => (host(), rack(), any::<bool>())
            .prop_map(|(track, rack, bypassed)| Command::RackSetBypass { track, rack, bypassed }).boxed(),
        4 => (host(), rack(), prop::option::of(name()))
            .prop_map(|(track, rack, name)| Command::RackChainAdd { track, rack, name }).boxed(),
        2 => (host(), rack(), chain())
            .prop_map(|(track, rack, chain)| Command::RackChainRemove { track, rack, chain }).boxed(),
        2 => (host(), rack(), chain())
            .prop_map(|(track, rack, chain)| Command::RackChainDuplicate { track, rack, chain }).boxed(),
        2 => (host(), rack(), chain(), name()).prop_map(|(track, rack, chain, name)| {
            Command::RackChainRename { track, rack, chain, name }
        }).boxed(),
        3 => (host(), rack(), chain(), gain).prop_map(|(track, rack, chain, gain_db)| {
            Command::RackChainSetGain { track, rack, chain, gain_db }
        }).boxed(),
        2 => (host(), rack(), chain(), any::<bool>()).prop_map(|(track, rack, chain, muted)| {
            Command::RackChainSetMute { track, rack, chain, muted }
        }).boxed(),
    ]
}

/// マクロの位置。端と、範囲の外も出る。
fn share() -> impl Strategy<Value = f32> {
    let odd = prop::sample::select(vec![0.0f32, -0.0, 1.0, 1.5, -0.25]);
    prop_oneof![3 => 0.0f32..=1.0, 1 => odd]
}

/// マクロの指し方。ないものも出る。
fn macro_ref() -> impl Strategy<Value = MacroRef> {
    let rack = prop_oneof![9 => (0usize..4).prop_map(RackRef::from), 1 => selector::<RackId>(4)];
    let number = prop_oneof![9 => (0usize..4).prop_map(Ref::from), 1 => selector::<MacroId>(4)];
    let within = (rack, number).prop_map(|(rack, r#macro)| MacroRef::Within { rack, r#macro });
    let id = (0u64..60).prop_map(|id| MacroRef::Id {
        id: MacroId::from_raw(id),
    });
    prop_oneof![9 => within, 1 => id]
}

/// マクロを足す・消す・名前を変える・先を足す・外す・回す編集。ないものと、先になれないパラメータと、範囲の外の値も出る。
pub fn macro_command() -> impl Strategy<Value = Command> {
    let host =
        || prop_oneof![6 => (1usize..=3).prop_map(HostRef::from), 2 => Just(Host::Master)].boxed();
    let rack = || {
        prop_oneof![9 => (0usize..4).prop_map(RackRef::from), 1 => selector::<RackId>(4)].boxed()
    };
    let own = || macro_ref().boxed();
    let name = || prop_oneof![9 => "[a-z]{0,4}", 1 => Just("n".repeat(256))].boxed();
    let device = || (1usize..10).prop_map(DeviceRef::from).boxed();
    let param = || {
        // トラックに、はじめからあるエフェクトのもの。当たりやすくする。
        let usual: Vec<ParamId> = ParamId::all()
            .filter(|own| own.descriptor().automation == Automation::Linear)
            .filter(|own| LEGACY_CHAIN.contains(&own.descriptor().device))
            .collect();
        let any: Vec<ParamId> = ParamId::all().collect();
        prop_oneof![3 => prop::sample::select(usual), 1 => prop::sample::select(any)].boxed()
    };
    let end = || {
        // JSON では、NaN と無限大は「書いていない」になる (`tests/macro_commands.rs` で確かめる)。
        let odd = prop::sample::select(vec![0.0f32, -0.0, 1.0, 1.0e6]);
        prop::option::of(prop_oneof![2 => 0.0f32..1.0, 1 => odd]).boxed()
    };
    prop_oneof![
        3 => (host(), rack(), prop::option::of(name()))
            .prop_map(|(track, rack, name)| Command::MacroAdd { track, rack, name }),
        2 => (host(), own()).prop_map(|(track, r#macro)| Command::MacroRemove { track, r#macro }),
        2 => (host(), own(), name())
            .prop_map(|(track, r#macro, name)| Command::MacroRename { track, r#macro, name }),
        6 => (host(), own(), device(), param(), end(), end()).prop_map(
            |(track, r#macro, device, param, from, to)| Command::MacroMap {
                track, r#macro, device, param, from, to,
            }
        ),
        2 => (host(), own(), device(), param()).prop_map(|(track, r#macro, device, param)| {
            Command::MacroUnmap { track, r#macro, device, param }
        }),
        4 => (host(), own(), share())
            .prop_map(|(track, r#macro, value)| Command::MacroSet { track, r#macro, value }),
    ]
}

/// ラックに当たりやすい編集: はじめの 2 本のトラックとマスターの、チェーンの並びと鍵。
pub fn chain_edit() -> impl Strategy<Value = Command> {
    let host = || prop_oneof![4 => (1usize..=2).prop_map(HostRef::from), 2 => Just(Host::Master)];
    let device = || (1usize..10).prop_map(DeviceRef::from);
    let kind = prop::sample::select(vec![
        DeviceKind::Gain,
        DeviceKind::Eq,
        DeviceKind::Saturator,
        DeviceKind::Compressor,
        DeviceKind::Compressor,
        DeviceKind::Chord,
    ]);
    let source = prop::option::of((1usize..=2).prop_map(TrackRef::from));
    prop_oneof![
        4 => (host(), 1usize..10, kind).prop_map(|(track, position, kind)| {
            Command::DeviceInsert { track, position, kind, chain: None }
        }),
        2 => (host(), device()).prop_map(|(track, device)| Command::DeviceRemove { track, device }),
        4 => (host(), device(), 1usize..10).prop_map(|(track, device, position)| {
            Command::DeviceMove { track, device, position, chain: None }
        }),
        4 => (host(), device(), source).prop_map(|(track, device, source)| {
            Command::DeviceSetKey { track, device, source }
        }),
    ]
}

/// デバイスを置く先のチェーン。ないものと、ラックの外も出る。
pub fn chain_place() -> impl Strategy<Value = ChainPlace> {
    let within = (0usize..4, 0usize..4).prop_map(|(rack, chain)| ChainPlace::Within {
        rack: rack.into(),
        chain: chain.into(),
    });
    prop_oneof![4 => within, 1 => Just(ChainPlace::OUTSIDE)]
}

/// デバイスを、チェーンへ挿す・入れる・出す・またぐ編集。
pub fn crossing() -> impl Strategy<Value = Command> {
    let host =
        || prop_oneof![5 => (1usize..=2).prop_map(HostRef::from), 1 => Just(Host::Master)].boxed();
    let kinds = vec![
        DeviceKind::Gain,
        DeviceKind::Eq,
        DeviceKind::Compressor,
        DeviceKind::Chord,
    ];
    let kind = prop::sample::select(kinds);
    let device = (1usize..10).prop_map(DeviceRef::from);
    prop_oneof![
        1 => (host(), 1usize..10, kind, chain_place()).prop_map(|(track, position, kind, chain)| {
            Command::DeviceInsert { track, position, kind, chain: Some(chain) }
        }),
        2 => (host(), device, 1usize..10, chain_place()).prop_map(|(track, device, position, chain)| {
            Command::DeviceMove { track, device, position, chain: Some(chain) }
        }),
    ]
}

/// マクロの先と、その成り行きを増やす編集: [`chain_edit`] が挿さない種類を挿すことと、ラックをほどくこと。
fn macro_edit() -> impl Strategy<Value = Command> {
    let host = || prop_oneof![2 => (1usize..=2).prop_map(HostRef::from), 1 => Just(Host::Master)];
    let kind = prop::sample::select(vec![
        DeviceKind::Chorus,
        DeviceKind::Delay,
        DeviceKind::Reverb,
        DeviceKind::Limiter,
    ]);
    prop_oneof![
        3 => (host(), 1usize..10, kind).prop_map(|(track, position, kind)| {
            Command::DeviceInsert { track, position, kind, chain: None }
        }),
        1 => (host(), 1usize..4).prop_map(|(track, rack)| {
            Command::RackUngroup { track, rack: rack.into() }
        }),
    ]
}

/// ラックのあるプロジェクトへの手: ラックを置く、ラックに当たりやすい編集、ほかの編集、まとめて実行、取り消しとやり直し。
pub fn rack_turn() -> impl Strategy<Value = RackTurn> {
    let any = || prop_oneof![5 => chain_edit(), 3 => crossing(), 2 => racking(), 2 => macro_edit(), 1 => edit()];
    prop_oneof![
        8 => any().prop_map(RackTurn::Edit),
        2 => prop::collection::vec(any(), 2..6).prop_map(RackTurn::Batch),
        4 => rack().prop_map(RackTurn::Rack),
        1 => Just(RackTurn::Undo),
        1 => Just(RackTurn::Redo),
    ]
}

/// ドラムの音源とパッド (ファイルの版 34 から) を書くコマンドか。古い版の形にするテストが、除くために使う。
#[must_use]
pub fn needs_pads(command: &Command) -> bool {
    match command {
        Command::PadAdd { .. }
        | Command::PadRemove { .. }
        | Command::PadsClear { .. }
        | Command::PadRename { .. }
        | Command::PadSetKeys { .. }
        | Command::PadSetSample { .. }
        | Command::PadSetChain { .. } => true,
        Command::DeviceSetParam { device, value, .. } => {
            matches!(device, ParamHome::Pad { .. })
                || *value == ParamValue::Instrument(Instrument::Drums)
        }
        _ => false,
    }
}

/// 音源のデバイスに、ファイルの版 13 より新しいもの (サンプラーと、そのあとに足した音源の、設定と種類) を書くコマンドか。古い版の形に
/// するテストが、除くために使う。
///
/// 版 12 までの音源のデバイスのパラメータは、種類だけ。だから、足したパラメータは、ここに書かなくても除かれる。
#[must_use]
pub fn needs_a_newer_instrument(command: &Command) -> bool {
    match command {
        Command::TrackSetSample { .. }
        | Command::TrackClearSample { .. }
        | Command::TrackSetTable { .. }
        | Command::TrackClearTable { .. } => true,
        Command::DeviceSetParam { param, value, .. } => match value {
            ParamValue::Instrument(Instrument::Saw | Instrument::Kick | Instrument::Hat) => false,
            ParamValue::Instrument(
                Instrument::Sampler
                | Instrument::Drums
                | Instrument::Fm
                | Instrument::Wavetable
                | Instrument::Analog,
            ) => true,
            _ => *param != ParamId::Instrument && DeviceKind::Instrument.params().contains(param),
        },
        _ => false,
    }
}
