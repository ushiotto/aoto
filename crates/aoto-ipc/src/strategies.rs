//! テスト用: ランダムな [`Request`] を作る proptest の strategy。
//!
//! `proptest` feature を有効にしたときだけ存在する。`aoto-app` の性質テスト (失敗した依頼は何も変えない) と、
//! `aoto-cli` の性質テスト (どの依頼も CLI から実行できる) が同じ生成器を使うためのもの。

use std::path::PathBuf;

use aoto_core::strategies::{any_command, batch as commands, gesture, map_target};
use aoto_core::PadRef;
use aoto_core::{
    AssetSource, Command, EnvelopeTargetRef, Identity, MixParam, ParamId, ParamValue, Revision,
    SongPosition,
};
use proptest::prelude::*;

use crate::{
    AudioChange, BounceOrder, BounceWhat, BufferChoice, ChannelPair, DeviceChoice, DocumentId,
    Expected, ExportClip, ExportFormat, ExportOrder, ExportTail, ExportWhat, HandGrip, HandMove,
    ImportTarget, InputChange, JobId, MidiExportOrder, MidiInputs, MidiOrder, MidiWhat,
    OutlinePart, PreviewChange, RateChoice, Request, SeveralOrder, SliceBy, SliceOrder, SlotRef,
    SoundQuery, Spread, TableCutOrder, TableCycle, TableSource,
};

/// 生成器が「いまの文書」の代わりに書く、仮の名前。どのアプリの、どのファイルの文書でもない (出どころが 0)。
/// 実行する前に [`aim`] で、実行する側のいまの文書の名前に置き換える
/// (アプリの文書の名前は起動するたびに違うので、生成器は知らない)。
pub const CURRENT_DOCUMENT: DocumentId = DocumentId {
    origin: 0,
    generation: 0,
};

/// 生成器が「別の文書」として書く名前。[`aim`] は置き換えないので、これを前提にした依頼は必ず断られる。
pub const ANOTHER_DOCUMENT: DocumentId = DocumentId {
    origin: 0,
    generation: 1,
};

/// 依頼の前提のうち、[`CURRENT_DOCUMENT`] を `current` (実行する側の、いまの文書) に置き換える。
#[must_use]
pub fn aim(request: &Request, current: DocumentId) -> Request {
    let mut request = request.clone();
    if let Some(expected) = request.expected_mut() {
        if expected.document == Some(CURRENT_DOCUMENT) {
            expected.document = Some(current);
        }
    }
    request
}

/// 生成器が「前の起動が残した記録」として書く名前。テストは、この名前の記録を用意しておく
/// (記録の名前は、書いたアプリの文書の名前なので、生成器は本物を知らない)。
/// 用意していない実行する側では、これを指す依頼は必ず断られる。
pub const JOURNALS: [DocumentId; 3] = [
    DocumentId {
        origin: 0,
        generation: 11,
    },
    DocumentId {
        origin: 0,
        generation: 12,
    },
    DocumentId {
        origin: 0,
        generation: 13,
    },
];

/// 前提。たいていは付けない。revision は、当たることも外れることもある小さな数。
/// 文書は、いまの文書 ([`CURRENT_DOCUMENT`]) か、別の文書 ([`ANOTHER_DOCUMENT`])。
pub fn expected() -> impl Strategy<Value = Expected> {
    let revision = prop_oneof![
        4 => Just(None),
        1 => (0u64..40).prop_map(|revision| Some(Revision::from(revision))),
    ];
    let document = prop_oneof![
        6 => Just(None),
        2 => Just(Some(CURRENT_DOCUMENT)),
        1 => Just(Some(ANOTHER_DOCUMENT)),
    ];
    (document, revision).prop_map(|(document, revision)| Expected { document, revision })
}

/// [`aoto_core::Command`] を実行する依頼。通るものも通らないものも、古い revision や別の文書を前提にしたものも、
/// ジェスチャーの合言葉つきのものも含む。
pub fn dispatch() -> impl Strategy<Value = Request> {
    (any_command().boxed(), expected(), gesture()).prop_map(|(command, expected, gesture)| {
        Request::Dispatch {
            command,
            expected,
            gesture,
        }
    })
}

/// 編集をまとめて実行する依頼。通るものも、途中のコマンドが通らないものも、空のものも含む。
pub fn batch() -> impl Strategy<Value = Request> {
    (commands(), expected(), gesture()).prop_map(|(commands, expected, gesture)| Request::Batch {
        commands,
        expected,
        gesture,
    })
}

/// 手の動きつきの編集。放しただけのものも、並びの外を指す動きも、通らない値の動きも含む。
pub fn touch() -> impl Strategy<Value = Request> {
    let grip = prop_oneof![
        Just(HandGrip::Held),
        Just(HandGrip::Loose),
        (0u64..5_000).prop_map(|at| HandGrip::Released { at }),
    ];
    let value = prop_oneof![
        3 => (-1.0f32..1.0).prop_map(ParamValue::Number),
        1 => Just(ParamValue::Number(1e9)),
    ];
    let moves = prop::collection::vec((0usize..4, 0u64..5_000, value), 0..4);
    let gesture = gesture().prop_map(|own| own.unwrap_or_else(|| "hand:1".to_owned()));
    (gesture, grip, commands(), moves, expected()).prop_map(
        |(gesture, grip, commands, moves, expected)| Request::Touch {
            gesture,
            grip,
            commands,
            moves: moves
                .into_iter()
                .map(|(command, at, value)| HandMove { command, at, value })
                .collect(),
            expected,
        },
    )
}

/// 保存の「この版を置き換える」。たいていは付けない。付けるなら、どのファイルの中身でもない指紋
/// (本物の指紋は、実行する側しか知らない。テストは、要るときに自分で付け替える)。
pub fn overwrite() -> impl Strategy<Value = Option<crate::FileIdentity>> {
    prop_oneof![
        3 => Just(None),
        1 => (0_u64..4096, 0_u8..16).prop_map(|(bytes, digit)| Some(crate::FileIdentity {
            bytes,
            sha256: format!("{digit:x}").repeat(64),
        })),
    ]
}

/// 文書の操作 (新規・開く・保存、前の起動の作業を取り戻す・捨てる) と、アプリを終える依頼 (捨てると書いたものも、
/// 書いていないものも)。場所は `paths` から選ぶ。記録は [`JOURNALS`] から選ぶ。
/// 読めないファイル・書けない場所を `paths` に混ぜておけば、失敗する依頼も出る。前提つきのものも含む。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn document(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let path = prop::sample::select(paths);
    // 文書の操作の前提は、たいてい付けないか、いまの文書。revision は、外れることが多いので少なめに。
    // 別の文書を前提にしたもの (必ず断られる) は、`expected()` 任せにすると 2000 個に 1 つも出ないことがあるので、じかに混ぜる
    // (`tests/strategies.rs` は、どの種類の操作にも、当たる前提と外れる前提の両方があることを確かめる)。
    let expected = prop_oneof![
        6 => Just(Expected::NOTHING),
        2 => Just(Expected { document: Some(CURRENT_DOCUMENT), revision: None }),
        1 => Just(Expected { document: Some(ANOTHER_DOCUMENT), revision: None }),
        1 => expected(),
    ]
    .boxed();
    prop_oneof![
        2 => expected.clone().prop_map(|expected| Request::New { expected }),
        3 => (path.clone(), expected.clone())
            .prop_map(|(path, expected)| Request::Open { path, expected }),
        2 => (overwrite(), expected.clone())
            .prop_map(|(overwrite, expected)| Request::Save { path: None, overwrite, expected }),
        3 => (path, overwrite(), expected.clone())
            .prop_map(|(path, overwrite, expected)| Request::Save { path: Some(path), overwrite, expected }),
        2 => (prop::sample::select(JOURNALS.to_vec()), any::<bool>(), expected.clone())
            .prop_map(|(journal, force, expected)| Request::Recover { journal, force, expected }),
        2 => (prop::sample::select(JOURNALS.to_vec()), expected.clone())
            .prop_map(|(journal, expected)| Request::RecoveryDiscard { journal, expected }),
        2 => (any::<bool>(), expected)
            .prop_map(|(discard, expected)| Request::Quit { discard, expected }),
    ]
}

/// 生成器が書くデバイスの `id`。実行する側が知っているもの ([`AUDIO_DEVICES`] の前の 2 つ) と、知らないもの。
pub const AUDIO_DEVICES: [&str; 3] = ["mock:a", "mock:b", "mock:gone"];

/// 入力デバイスの `id`。知っているものと、知らないもの。
pub const INPUT_DEVICES: [&str; 2] = ["mock:mic", "mock:gone"];

/// 曲の時間の線の先。
fn line_target() -> impl Strategy<Value = EnvelopeTargetRef> {
    let mix = |param| EnvelopeTargetRef::TrackMix { param };
    prop_oneof![
        Just(mix(MixParam::Pan)),
        Just(mix(MixParam::VolumeDb)),
        Just(EnvelopeTargetRef::DeviceParam {
            device: 1.into(),
            param: ParamId::CutoffHz,
        }),
    ]
}

/// 絵の範囲。空のもの・音の外のものも混ざる。
fn outline_part() -> impl Strategy<Value = OutlinePart> {
    (0_u64..100, 0_u64..100, 0_u16..5_000).prop_map(|(start, end, points)| OutlinePart {
        start,
        end,
        points,
    })
}

/// 音声の設定の変更。通るものも、知らないデバイス・受け付けないレートやバッファのものも、空のものも含む。
pub fn audio_change() -> impl Strategy<Value = AudioChange> {
    let device = prop_oneof![
        3 => Just(None),
        1 => Just(Some(DeviceChoice::Default)),
        2 => prop::sample::select(AUDIO_DEVICES.to_vec())
            .prop_map(|id| Some(DeviceChoice::Id(id.to_owned()))),
    ];
    let sample_rate = prop_oneof![
        3 => Just(None),
        1 => Just(Some(RateChoice::Default)),
        2 => prop::sample::select(vec![44_100u32, 48_000, 96_000, 7])
            .prop_map(|hz| Some(RateChoice::Hz(hz))),
    ];
    let buffer = prop_oneof![
        3 => Just(None),
        1 => Just(Some(BufferChoice::Default)),
        2 => prop::sample::select(vec![64u32, 256, 512, 1 << 20])
            .prop_map(|frames| Some(BufferChoice::Frames(frames))),
    ];
    let pair = prop_oneof![
        3 => Just(None),
        // 4 チャンネルのデバイスにある組と、無い組。
        3 => prop::sample::select(ChannelPair::all(6).collect::<Vec<_>>()).prop_map(Some),
    ];
    (device, sample_rate, buffer, pair, input_change()).prop_map(
        |(device, sample_rate, buffer, pair, input)| AudioChange {
            device,
            sample_rate,
            buffer,
            pair,
            input,
        },
    )
}

/// 入力の設定の変更。
fn input_change() -> impl Strategy<Value = InputChange> {
    let device = prop_oneof![
        3 => Just(None),
        1 => prop::sample::select(INPUT_DEVICES.to_vec())
            .prop_map(|id| Some(DeviceChoice::Id(id.to_owned()))),
    ];
    let channels = prop::sample::select(vec!["1", "2", "1/2", "9"]);
    let channels = prop::option::weighted(
        0.2,
        channels.prop_map(|text| text.parse().unwrap_or_default()),
    );
    let offset = prop::sample::select(vec![-480, 0, 32, 1 << 20]);
    (device, channels, prop::option::weighted(0.2, offset)).prop_map(
        |(device, channels, offset_frames)| InputChange {
            device,
            channels,
            offset_frames,
        },
    )
}

/// 音声の依頼 (状態・一覧・設定・開き直し) と、MIDI の依頼。
pub fn audio() -> impl Strategy<Value = Request> {
    prop_oneof![
        1 => Just(Request::AudioStatus),
        1 => Just(Request::AudioDevices),
        1 => Just(Request::Meters),
        3 => audio_change().prop_map(Request::audio_set),
        1 => Just(Request::audio_restart()),
        1 => Just(Request::MidiStatus),
        1 => midi_inputs().prop_map(Request::midi_set),
        2 => midi_bytes().prop_map(Request::midi_send),
        1 => prop::option::of(map_target()).prop_map(Request::midi_learn),
        1 => (any::<bool>(), prop::option::of(0u32..3), expected())
            .prop_map(|(listening, turn, expected)| Request::MonitorListen { listening, turn, expected }),
        2 => play(),
        2 => pad_play(),
        2 => clip_hear(),
        1 => Just(Request::SoundStop),
        1 => Just(Request::MeterReset),
        2 => preview_change().prop_map(|change| Request::SoundPlaySet { change }),
    ]
}

fn pad_play() -> impl Strategy<Value = Request> {
    let velocity = prop::sample::select(vec![0, 1, 100, 127, 128]);
    (0_usize..4, 0_usize..4, velocity, expected()).prop_map(|(track, pad, velocity, expected)| {
        Request::PadPlay {
            track: track.into(),
            pad: pad.into(),
            velocity,
            expected,
        }
    })
}

fn clip_hear() -> impl Strategy<Value = Request> {
    let stretch = prop::sample::select(vec![(0, 1), (100, 90), (0, u64::MAX), (4_800, 9_600)]);
    (0_usize..4, 0_usize..4, stretch, any::<bool>(), expected()).prop_map(
        |(track, scene, (start, end), over, expected)| Request::ClipHear {
            track: track.into(),
            scene: scene.into(),
            start,
            end,
            over,
            expected,
        },
    )
}

fn play() -> impl Strategy<Value = Request> {
    let path = prop::sample::select(vec!["a.wav", "/x/é.wav"]);
    (path, prop::option::of("[0-9a-f]{0,4}"), any::<bool>()).prop_map(|(path, seen, over)| {
        Request::SoundPlay {
            path: path.into(),
            seen: seen.map(Into::into),
            over,
        }
    })
}

fn preview_change() -> impl Strategy<Value = PreviewChange> {
    let level = prop::option::of(-72_i32..=2);
    (level, prop::option::of(any::<bool>())).prop_map(|(level_db, on_choosing)| PreviewChange {
        level_db,
        on_choosing,
    })
}

/// MIDI の入力の `id`。実行する側の代わりは、前の 2 つだけがつながっていることにする。
pub const MIDI_PORTS: [&str; 3] = ["101", "102", "103"];

fn midi_inputs() -> impl Strategy<Value = MidiInputs> {
    let ids = prop::sample::subsequence(MIDI_PORTS.to_vec(), 0..=3);
    prop_oneof![
        1 => Just(MidiInputs::All),
        3 => ids.prop_map(|ids| MidiInputs::Only(ids.into_iter().map(str::to_owned).collect())),
    ]
}

/// 読める列と、でたらめな列。
fn midi_bytes() -> impl Strategy<Value = Vec<u8>> {
    let kind = prop::sample::select(vec![0x80u8, 0x90, 0xB0, 0xE0]);
    let message = (kind, 0u8..16, 0u8..128, 0u8..128);
    let message = message.prop_map(|(kind, channel, a, b)| [kind | channel, a, b]);
    prop_oneof![
        3 => prop::collection::vec(message, 1..4).prop_map(|messages| messages.concat()),
        1 => prop::collection::vec(any::<u8>(), 0..6),
    ]
}

fn into() -> impl Strategy<Value = Option<ImportTarget>> {
    let at = (0_u8..9, 0_usize..4, 0_usize..4);
    prop::option::of(at.prop_map(|(kind, track, place)| {
        let (track, scene) = (track.into(), place.into());
        match kind {
            0 => ImportTarget::Slot { track, scene },
            1 => ImportTarget::Sampler { track },
            8 => ImportTarget::Table { track },
            2 => ImportTarget::NewAudioTrack { scene },
            3 => ImportTarget::Pad {
                track,
                pad: PadRef::Position(place),
            },
            4 => ImportTarget::NewPad { track, note: 36 },
            5 => ImportTarget::Sliced {
                scene,
                by: SliceBy::Hits,
            },
            6 => ImportTarget::Sliced {
                scene,
                by: SliceBy::Grid { beats: 0.5 },
            },
            _ => ImportTarget::Sliced {
                scene,
                by: SliceBy::At {
                    frames: vec![place as u64, 4_800],
                },
            },
        }
    }))
}

/// 音声ファイルの依頼。`paths` は、文書の操作と同じ場所 (音声ではないファイル。取り込みは断られる)。
/// 通る取り込みは、本物の音声ファイルを用意するテスト (`aoto-app/tests/assets/` など) が見る。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn assets(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let path = prop::sample::select(paths);
    prop_oneof![
        2 => (path.clone(), into(), prop::option::of(Just("0")), expected()).prop_map(
            |(path, into, seen, expected)| Request::AssetImport {
                path,
                into,
                seen: seen.map(|seen| seen.to_owned().into()),
                expected,
            },
        ),
        1 => bounce(),
        1 => slice(),
        1 => table_cut(),
        // 依頼 3 種類ぶん。軽くすると、種類を増やしただけで、数千回では 1 度も作られないものが出る。
        3 => midi_file(),
        1 => several(),
        2 => (0_usize..3, path.clone(), any::<bool>(), expected()).prop_map(|(asset, path, replace, expected)| {
            Request::AssetLocate { asset: asset.into(), path, replace, expected }
        }),
        1 => (path, expected()).prop_map(|(folder, expected)| Request::AssetCollect { folder, expected }),
        1 => (prop::option::of(Just("quarantine-2000-01-01".to_owned())), expected())
            .prop_map(|(folder, expected)| Request::AssetRestore { folder, expected }),
        1 => Just(Request::AssetVerify),
        1 => Just(Request::AssetUnused),
        1 => (0_usize..3, proptest::option::of(outline_part()))
            .prop_map(|(asset, part)| Request::SampleOutline { asset: asset.into(), part }),
        1 => (0_usize..3).prop_map(|asset| Request::TableOutline { asset: asset.into() }),
        1 => (0_usize..4, 0_usize..4, any::<bool>())
            .prop_map(|(track, scene, tempo)| {
                let (track, scene) = (track.into(), scene.into());
                if tempo { Request::ClipTempo { track, scene } } else { Request::ClipDetail { track, scene } }
            }),
        1 => (0_usize..4, line_target()).prop_map(|(track, target)| Request::LineDetail { track: track.into(), target }),
        1 => expected().prop_map(|expected| Request::AssetPurge { expected }),
    ]
}

/// 仕事の依頼。指す仕事は、どの実行する側も始めていないもの (進んでいる仕事のことは `aoto-app/tests/assets/jobs.rs`)。
pub fn jobs() -> impl Strategy<Value = Request> {
    prop_oneof![
        Just(Request::JobStatus {
            job: JobId::unknown()
        }),
        prop::option::of(Just(JobId::unknown())).prop_map(|job| Request::JobCancel { job }),
    ]
}

/// 録音の依頼。音を鳴らす側を持たない実行先では、どれも断られるか、何も見つからない
/// (通る録音は `aoto-app/tests/recording.rs`)。
pub fn recording() -> impl Strategy<Value = Request> {
    let take = Just("0123456789abcdef.1".to_owned());
    let some_slot = (0_usize..4, 0_usize..4).prop_map(|(track, scene)| SlotRef {
        track: track.into(),
        scene: scene.into(),
    });
    prop_oneof![
        1 => Just(Request::TakeList),
        1 => take.clone().prop_map(|take| Request::TakeStatus { take }),
        1 => (some_slot.clone(), any::<bool>(), expected())
            .prop_map(|(slot, grid, expected)| Request::RecordStart {
                slot,
                quantize: grid.then_some(aoto_core::QuantizeGrid::Sixteenth),
                expected,
            }),
        1 => (proptest::option::of(take.clone()), expected())
            .prop_map(|(take, expected)| Request::RecordStop { take, expected }),
        1 => expected().prop_map(|expected| Request::SongRecordStart { expected }),
        1 => (proptest::option::of(any::<u32>()), expected())
            .prop_map(|(turn, expected)| Request::SongRecordStop { turn, expected }),
        1 => (proptest::option::of(any::<u32>()), expected())
            .prop_map(|(turn, expected)| Request::SongRecordCancel { turn, expected }),
        1 => (take.clone(), some_slot, proptest::option::of(any::<u32>()), expected())
            .prop_map(|(take, slot, lap, expected)| Request::TakeRecover { take, slot, lap, expected }),
        1 => (take, expected()).prop_map(|(take, expected)| Request::TakeDiscard { take, expected }),
    ]
}

/// 生成器が書くプリセットの名前: aoto に入っているもの、利用者が付けられるもの、名前にできないもの。
pub const PRESETS: [&str; 4] = ["factory:Wide Room", "factory:Deep Kick", "Mine", "../out"];

/// プリセットの依頼。ライブラリを持たない実行先では、どれも断られる (通るものは `aoto-app/tests/presets.rs`)。
/// `paths` は、文書の操作と同じ場所。
pub fn presets(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let name = || prop::sample::select(PRESETS.to_vec()).prop_map(str::to_owned);
    let track = || (0_usize..9).prop_map(aoto_core::HostRef::from);
    let device = || prop::option::of((0_usize..6).prop_map(aoto_core::DeviceRef::from));
    let rack = || prop::option::of((0_usize..5).prop_map(aoto_core::RackRef::from));
    let folder = prop::option::of(prop::sample::select(paths));
    // 前提も、どの腕もヒープに置く ([`any_request`] と同じわけ)。
    let expected = expected().boxed();
    let seen = || "[0-9a-f]{32}".prop_map(crate::PresetSeen);
    let overwrite = prop::option::of(seen());
    let save = (
        name(),
        track(),
        device(),
        rack(),
        overwrite,
        expected.clone(),
    )
        .prop_map(
            |(name, track, device, rack, overwrite, expected)| Request::PresetSave {
                name,
                track,
                device,
                rack,
                overwrite,
                expected,
            },
        );
    let position = prop::option::of(0_usize..6);
    let chain = prop::option::of(aoto_core::strategies::chain_place());
    let load = (
        name(),
        track(),
        position,
        device(),
        rack(),
        chain,
        expected.clone(),
    )
        .prop_map(
            |(name, track, position, replaces, replaces_rack, chain, expected)| {
                Request::PresetLoad {
                    name,
                    track,
                    position,
                    replaces,
                    replaces_rack,
                    expected,
                    chain,
                }
            },
        );
    let rename =
        (name(), seen(), name(), expected.clone()).prop_map(|(from, seen, to, expected)| {
            Request::PresetRename {
                from,
                seen,
                to,
                expected,
            }
        });
    let delete = (name(), seen(), expected.clone()).prop_map(|(name, seen, expected)| {
        Request::PresetDelete {
            name,
            seen,
            expected,
        }
    });
    let choose =
        (folder, expected).prop_map(|(folder, expected)| Request::LibrarySet { folder, expected });
    prop_oneof![
        1 => Just(Request::PresetList),
        2 => save.boxed(),
        2 => load.boxed(),
        1 => rename.boxed(),
        1 => delete.boxed(),
        1 => choose.boxed(),
    ]
}

/// 音のフォルダの依頼。音のフォルダのない実行先では、どれも断られる。
fn sounds(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    let path = || prop::sample::select(paths.clone());
    let add = (path(), expected())
        .prop_map(|(path, expected)| Request::SoundFolderAdd { path, expected });
    let remove = (path(), expected())
        .prop_map(|(path, expected)| Request::SoundFolderRemove { path, expected });
    let seconds = || prop::option::of(prop::sample::select(vec![-1.0, 0.0, 0.25, 1.5, 600.0]));
    let query = (
        prop::sample::select(vec!["", "kick", "Deep  KICK", "-x", "ガラス"]),
        seconds(),
        seconds(),
        prop::option::of(prop::sample::select(vec![0_u32, 44_100, 48_000])),
        prop::option::of(0..3_u16),
    );
    let query =
        query.prop_map(
            |(words, min_seconds, max_seconds, sample_rate, channels)| SoundQuery {
                words: words.to_owned(),
                min_seconds,
                max_seconds,
                sample_rate,
                channels,
            },
        );
    let after = prop::option::of(prop::sample::select(vec!["0", "7-00", "-"]));
    let limit = prop::option::of(prop::sample::select(vec![0_u32, 1, 500, 501]));
    let search = (query, limit, after).prop_map(|(query, limit, after)| Request::SoundSearch {
        query,
        limit,
        after: after.map(|after| after.to_owned().into()),
    });
    let outline = (
        prop::sample::select(vec!["a.wav", "/x/é.wav"]),
        "[0-9a-f]{0,4}",
    )
        .prop_map(|(path, seen)| Request::SoundOutline {
            path: path.into(),
            seen: seen.into(),
        });
    let tempo = (
        prop::sample::select(vec!["a.wav", "/x/é.wav"]),
        "[0-9a-f]{0,4}",
    )
        .prop_map(|(path, seen)| Request::SoundTempo {
            path: path.into(),
            seen: seen.into(),
        });
    prop_oneof![
        1 => Just(Request::SoundFolders),
        1 => add.boxed(),
        1 => remove.boxed(),
        1 => expected().prop_map(|expected| Request::SoundScan { expected }).boxed(),
        1 => outline.boxed(),
        1 => tempo.boxed(),
        2 => search.boxed(),
    ]
}

/// キーの割り当ての依頼。割り当てのファイルのない実行先では、どれも断られる。
pub fn keys() -> impl Strategy<Value = Request> {
    let operation = || prop::sample::select(vec!["save", "undo", "slot_select", "gone"]);
    let operation = move || operation().prop_map(ToOwned::to_owned);
    let key = prop::sample::select(vec!["cmd+s", "cmd+b", "cmd+d", "ctrl+x", "-"]);
    let keys = prop::collection::vec(key.prop_map(ToOwned::to_owned), 0..3);
    let set = (operation(), keys, any::<bool>(), expected()).prop_map(
        |(operation, keys, take, expected)| Request::KeysSet {
            operation,
            // CLI は、キーなしにするときは `take` を書けない。
            take: take && !keys.is_empty(),
            keys,
            expected,
        },
    );
    let reset = (prop::option::of(operation()), any::<bool>(), expected()).prop_map(
        |(operation, take, expected)| Request::KeysReset {
            take: take && operation.is_some(),
            operation,
            expected,
        },
    );
    prop_oneof![1 => Just(Request::Keys), 3 => set, 1 => reset]
}

/// 書き出し先の名前。プロジェクトの場所 (`paths`) とは別にする: 書き出しは、保存とは違って、そこにあるものを確かめずに置き換える。
pub const EXPORT_OUT: &str = "mix.wav";

/// ステムを書き出すフォルダ。
pub const EXPORT_FOLDER: &str = "stems";

/// 書き出しの注文。通るものは短い (テストのたびに鳴らすので)。
pub fn export() -> impl Strategy<Value = Request> {
    let bars = || prop::sample::select(vec![0.02, 0.1, 0.0, -1.0, 1.0e9]);
    let position = || {
        let some = prop::sample::select(vec![0.0, 0.5, 3.0, -1.0]).prop_map(SongPosition::Beats);
        prop::option::of(prop_oneof![
            2 => some,
            1 => Just(SongPosition::Bar { bar: 1, beat: 2, tick: 0 }),
        ])
    };
    let clips = prop::collection::vec(
        (1usize..4, 1usize..4).prop_map(|(track, scene)| ExportClip {
            track: track.into(),
            scene: scene.into(),
        }),
        0..3,
    );
    let launched = (prop::option::of(1usize..4), clips, bars());
    let what = prop_oneof![
        1 => bars().prop_map(|bars| ExportWhat::Playing { bars }),
        // 何も指さない注文は、書けない (CLI は、何を鳴らすかを必ず聞く)。
        3 => launched
            .prop_filter("something to play", |(scene, clips, _)| scene.is_some() || !clips.is_empty())
            .prop_map(|(scene, clips, bars)| ExportWhat::Launched {
                scene: scene.map(Into::into),
                clips,
                bars,
            }),
        // 曲の長さは、置いてある配置で決まる。いちばん低いレートで、短く済ませる。
        2 => (position(), position()).prop_map(|(from, to)| ExportWhat::Song { from, to }),
    ];
    let seconds = || prop::sample::select(vec![0.0, 0.25, -1.0]);
    let tail = prop_oneof![
        2 => Just(ExportTail::NONE),
        1 => seconds().prop_map(|seconds| ExportTail::Seconds { seconds }),
        1 => seconds().prop_map(|limit| ExportTail::Silent { limit }),
    ];
    let format = prop::sample::select(vec![
        ExportFormat::F32,
        ExportFormat::I24,
        ExportFormat::I16,
    ]);
    let rate = prop::sample::select(vec![8_000, 11_025, 1]);
    (
        (what, tail),
        any::<bool>(),
        prop::option::of(any::<u32>()),
        rate,
        format,
        prop::bool::weighted(0.25),
        (
            [0.0, -14.0, -1.0].map(|usual| {
                prop::option::weighted(0.25, prop::sample::select(vec![usual, -60.0, 0.5]))
            }),
            prop::bool::weighted(0.25),
        ),
    )
        .prop_map(
            |((what, tail), click, seed, sample_rate, format, stems, (aims, dither))| {
                let [normalize, lufs, true_peak] = aims;
                Request::Export {
                    order: ExportOrder {
                        out: if stems { EXPORT_FOLDER } else { EXPORT_OUT }.into(),
                        // 曲は、フォローアクションで選ばない。
                        seed: seed.filter(|_| !matches!(what, ExportWhat::Song { .. })),
                        what,
                        tail,
                        click,
                        sample_rate,
                        format,
                        stems,
                        normalize,
                        lufs,
                        true_peak,
                        dither,
                    },
                }
            },
        )
}

/// トラックの音を新しいトラックにする依頼。曲か、スロットのクリップ。いちばん低いレートで、短く済ませる。
fn bounce() -> impl Strategy<Value = Request> {
    let what = prop_oneof![
        Just(BounceWhat::Song),
        (0_usize..3, 0_u16..3, any::<bool>()).prop_map(|(scene, turns, settled)| {
            BounceWhat::Clip {
                scene: scene.into(),
                turns,
                settled,
            }
        }),
    ];
    let rate = prop::sample::select(vec![Some(8_000), Some(1), None]);
    (0_usize..4, what, any::<bool>(), rate, expected()).prop_map(
        |(track, what, replace, sample_rate, expected)| Request::Bounce {
            order: BounceOrder {
                track: track.into(),
                what,
                replace,
                sample_rate,
            },
            expected,
        },
    )
}

/// まとめて取り込む依頼。ファイルがないので、どれも、何も変えずに断られる (通るものは `aoto-app/tests/assets/several.rs`)。
fn several() -> impl Strategy<Value = Request> {
    let files = proptest::collection::vec(Just(PathBuf::from("/nowhere/at-all.wav")), 1..4);
    let into = prop_oneof![
        (0_usize..4, 0_usize..3).prop_map(|(track, scene)| Spread::Slots {
            track: track.into(),
            scene: scene.into(),
        }),
        (0_usize..4, 30_u8..=130).prop_map(|(track, note)| Spread::Pads {
            track: track.into(),
            note,
        }),
    ];
    let order = (files, proptest::option::of(into));
    let order = order.prop_map(|(files, into)| SeveralOrder { files, into });
    (order, expected()).prop_map(|(order, expected)| Request::AssetsImport { order, expected })
}

/// MIDI ファイルの依頼。そのファイルもフォルダもないので、どれも、何も変えずに断られる (通るものは `aoto-app/tests/midi_files.rs`)。
fn midi_file() -> impl Strategy<Value = Request> {
    let path = Just(PathBuf::from("/nowhere/at-all.mid"));
    let channel = proptest::option::of(0_u8..18);
    let order = (path.clone(), 0_usize..4, channel, 0_usize..4, 0_usize..3);
    let order = order.prop_map(|(path, from, channel, track, scene)| MidiOrder {
        path,
        from,
        channel,
        track: track.into(),
        scene: scene.into(),
    });
    let what = prop_oneof![
        Just(MidiWhat::Song),
        (0_usize..4, 0_usize..3).prop_map(|(track, scene)| MidiWhat::Clip {
            track: track.into(),
            scene: scene.into(),
        }),
    ];
    let export = (path.clone(), what).prop_map(|(out, what)| MidiExportOrder { out, what });
    prop_oneof![
        path.prop_map(|path| Request::MidiRead { path }),
        export.prop_map(|order| Request::MidiExport { order }),
        (order, expected()).prop_map(|(order, expected)| Request::MidiImport { order, expected }),
    ]
}

/// 音から表を切る依頼。音がないので、どれも、何も変えずに断られる (通るものは `aoto-app/tests/assets/cuts.rs`)。
fn table_cut() -> impl Strategy<Value = Request> {
    let source = prop_oneof![
        (0_usize..3).prop_map(|asset| TableSource::Asset {
            asset: asset.into()
        }),
        Just(TableSource::File {
            path: PathBuf::from("/nowhere/at-all.wav"),
            seen: None,
        }),
    ];
    let cycle = prop_oneof![
        Just(TableCycle::Pitch),
        Just(TableCycle::Frames { frames: 600 }),
        (0_u8..128).prop_map(|note| TableCycle::Note { note }),
    ];
    let place = || prop::option::of(0_u64..100_000);
    let fade = prop::sample::select(vec![0.0, 0.125, 2.0]);
    let how = (place(), place(), cycle, 0_u16..300, fade, any::<bool>());
    (source, 0_usize..4, how, expected()).prop_map(
        |(source, track, (start, end, cycle, waves, fade, dry_run), expected)| Request::TableCut {
            order: TableCutOrder {
                source,
                track: track.into(),
                start,
                end,
                cycle,
                waves,
                fade,
                dry_run,
                // CLI では、尋ねるときだけ書ける。
                outline: dry_run && waves % 2 == 0,
            },
            expected,
        },
    )
}

/// オーディオクリップを切る依頼。
fn slice() -> impl Strategy<Value = Request> {
    let by = prop_oneof![
        Just(SliceBy::Hits),
        prop::sample::select(vec![0.0, 0.25, 1.0]).prop_map(|beats| SliceBy::Grid { beats }),
        prop::collection::vec(0_u64..100_000, 1..4).prop_map(|frames| SliceBy::At { frames }),
    ];
    (0_usize..4, 0_usize..3, by, any::<bool>(), expected()).prop_map(
        |(track, scene, by, dry_run, expected)| Request::ClipSlice {
            order: SliceOrder {
                track: track.into(),
                scene: scene.into(),
                by,
                dry_run,
            },
            expected,
        },
    )
}

/// 新しい文書にオーディオクリップを置き、切る。そのあとに、Undo・Redo・保存が続く。ほとんどが通る: でたらめな依頼の並びでは、
/// 切れるクリップは、まずできない。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn sliced_and_saved(paths: Vec<PathBuf>) -> impl Strategy<Value = Vec<Request>> {
    let start = Request::New {
        expected: Expected::NOTHING,
    };
    let source = AssetSource {
        name: "break.wav".to_owned(),
        content: Identity::from_digest(400_000, [5; 32]),
        channels: 2,
        sample_rate: 48_000,
        frames: 96_000,
    };
    let place = Request::Batch {
        commands: vec![
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::AssetAdd {
                source: Box::new(source),
            },
            Command::AudioTrackAdd {
                name: "Loop".to_owned(),
            },
            Command::ClipSetAudio {
                track: 1.into(),
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
        ],
        expected: Expected::NOTHING,
        gesture: None,
    };
    let by = prop_oneof![
        prop::sample::select(vec![0.01, 0.25, 1.0]).prop_map(|beats| SliceBy::Grid { beats }),
        prop::collection::vec(0_u64..96_000, 1..4).prop_map(|frames| SliceBy::At { frames }),
    ];
    let slice = (by, any::<bool>()).prop_map(|(by, dry_run)| Request::ClipSlice {
        order: SliceOrder {
            track: 1.into(),
            scene: 1.into(),
            by,
            dry_run,
        },
        expected: Expected::NOTHING,
    });
    let save = prop::sample::select(paths).prop_map(|path| Request::Save {
        path: Some(path),
        overwrite: None,
        expected: Expected::NOTHING,
    });
    let after = prop_oneof![
        Just(Request::dispatch(Command::Undo)),
        Just(Request::dispatch(Command::Redo)),
        save,
        slice.clone(),
    ];
    let after = prop::collection::vec(after, 1..5);
    (slice, after).prop_map(move |(slice, after)| {
        let first = [start.clone(), place.clone(), slice];
        first.into_iter().chain(after).collect()
    })
}

/// 通るバウンスのあとに、`paths` のどこかか、いまのファイルへの保存が続く。バウンスした音が、ディスクに届く道。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn bounced_and_saved(paths: Vec<PathBuf>) -> impl Strategy<Value = Vec<Request>> {
    let order = (0_usize..2, 0_usize..2, any::<bool>()).prop_map(|(track, scene, replace)| {
        let order = BounceOrder {
            track: track.into(),
            what: BounceWhat::Clip {
                scene: scene.into(),
                turns: 1,
                settled: false,
            },
            replace,
            sample_rate: Some(8_000),
        };
        let expected = Expected::NOTHING;
        Request::Bounce { order, expected }
    });
    let save = prop::option::of(prop::sample::select(paths)).prop_map(|path| Request::Save {
        path,
        overwrite: None,
        expected: Expected::NOTHING,
    });
    (order, save.clone(), prop::option::of(save)).prop_map(|(bounce, first, again)| {
        let saves = std::iter::once(first).chain(again);
        std::iter::once(bounce).chain(saves).collect()
    })
}

/// [`bounced_and_saved`] のあとで、その音から表を切る。ばらばらに作った依頼では、ほんとうにある音を切ることが、めったにない。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn bounced_and_cut(paths: Vec<PathBuf>) -> impl Strategy<Value = Vec<Request>> {
    let cut = (1_usize..4, 1_usize..4, any::<bool>()).prop_map(|(asset, track, dry_run)| {
        let order = TableCutOrder {
            source: TableSource::Asset {
                asset: asset.into(),
            },
            track: track.into(),
            start: None,
            end: None,
            cycle: TableCycle::Pitch,
            waves: 1,
            fade: 0.0,
            dry_run,
            outline: false,
        };
        let expected = Expected::NOTHING;
        Request::TableCut { order, expected }
    });
    // 同じ音を 2 度切ることもある。
    let cuts = prop::collection::vec(cut, 1..4);
    (bounced_and_saved(paths), cuts)
        .prop_map(|(before, cuts)| before.into_iter().chain(cuts).collect())
}

/// すべての依頼。[`Request`] に variant を足したら、ここにも足す
/// (足し忘れは `aoto-ipc/tests/strategies.rs` が失敗して教えてくれる)。
///
/// 組ごとに `boxed` でヒープに置く: 入れ子の strategy が作る木は、置かなければ値のまま関数の枠に積まれ、種類が増えると、
/// 最適化しないビルドでテストのスレッドのスタックを使いきる (`requests_are_generated_in_a_small_stack`)。
///
/// # Panics
///
/// `paths` が空のとき。
pub fn any_request(paths: Vec<PathBuf>) -> impl Strategy<Value = Request> {
    // 箱に入れるのは、作りかけの値がどの種類のぶんも場所を取り、テストのスレッドのスタックがあふれるため。
    prop_oneof![
        1 => Just(Request::Show),
        6 => dispatch().boxed(),
        2 => batch().boxed(),
        1 => touch().boxed(),
        3 => document(paths.clone()).boxed(),
        1 => assets(paths.clone()).boxed(),
        2 => audio().boxed(),
        1 => jobs().boxed(),
        1 => export().boxed(),
        1 => recording().boxed(),
        1 => presets(paths.clone()).boxed(),
        1 => sounds(paths).boxed(),
        1 => keys().boxed(),
    ]
}
