//! 表 ([`super::table`]) と、ほかのテストが書く依頼。

use super::*;

/// 表に書く「`name` にいまある版を、確かめたうえで置き換える」の印。実行するときに、それぞれの側が、
/// 自分のフォルダのそのファイルの本物の指紋に置き換える ([`Side::what_is_in`])。
pub(crate) const WHAT_IS_IN: &str = "what is in ";

pub(crate) fn what_is_in(name: &str) -> FileIdentity {
    FileIdentity {
        bytes: 0,
        sha256: format!("{WHAT_IS_IN}{name}"),
    }
}

/// 依頼の名前の、いま並んでいるプリセットのしるし (側ごとに違うので、送る直前に本物にする)。
pub(crate) fn listed_now() -> PresetSeen {
    PresetSeen("listed-now".to_owned())
}

/// どのファイルのものでもない指紋。
pub(crate) fn another_version() -> FileIdentity {
    FileIdentity {
        bytes: 1,
        sha256: "0".repeat(64),
    }
}

pub(crate) fn sound_folder(add: bool, path: &str) -> Request {
    let (path, expected) = (path.into(), Expected::NOTHING);
    if add {
        Request::SoundFolderAdd { path, expected }
    } else {
        Request::SoundFolderRemove { path, expected }
    }
}

pub(crate) fn sound_scan() -> Request {
    Request::SoundScan {
        expected: Expected::NOTHING,
    }
}

pub(crate) fn sound_search(words: &str, after: Option<&str>) -> Request {
    Request::SoundSearch {
        query: SoundQuery {
            words: words.to_owned(),
            ..SoundQuery::default()
        },
        limit: Some(1),
        after: after.map(|after| SoundCursor(after.to_owned())),
    }
}

pub(crate) const BOUNCED: BounceWhat = BounceWhat::Clip {
    scene: aoto_core::Ref::Position(1),
    turns: 2,
    settled: true,
};

pub(crate) fn bounce(what: BounceWhat) -> Request {
    Request::Bounce {
        order: BounceOrder {
            track: 1.into(),
            what,
            replace: false,
            sample_rate: Some(8_000),
        },
        expected: Expected::NOTHING,
    }
}

pub(crate) fn slice(by: SliceBy, dry_run: bool) -> Request {
    Request::ClipSlice {
        order: SliceOrder {
            track: 1.into(),
            scene: 1.into(),
            by,
            dry_run,
        },
        expected: Expected::NOTHING,
    }
}

pub(crate) fn launched(scene: usize) -> ExportWhat {
    ExportWhat::Launched {
        scene: Some(scene.into()),
        clips: Vec::new(),
        bars: 0.02,
    }
}

pub(crate) fn export(what: ExportWhat) -> Request {
    Request::Export {
        order: ExportOrder {
            out: aoto_ipc::strategies::EXPORT_OUT.into(),
            what,
            tail: ExportTail::NONE,
            click: false,
            seed: None,
            sample_rate: 8_000,
            format: ExportFormat::I24,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    }
}

pub(crate) fn sound_outline(seen: &str) -> Request {
    Request::SoundOutline {
        path: Path::new(SOUNDS).join(SOUND),
        seen: SoundSeen(seen.to_owned()),
    }
}

pub(crate) fn sound_tempo(seen: &str) -> Request {
    Request::SoundTempo {
        path: Path::new(SOUNDS).join(SOUND),
        seen: SoundSeen(seen.to_owned()),
    }
}

pub(crate) fn sound_import(seen: &str) -> Request {
    Request::AssetImport {
        path: Path::new(SOUNDS).join(SOUND),
        into: None,
        seen: Some(SoundSeen(seen.to_owned())),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn some_job() -> aoto_ipc::JobId {
    "0000000000000001.0".parse().expect("a job id")
}

pub(crate) fn quit(discard: bool) -> Request {
    Request::Quit {
        discard,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn slot(track: usize, scene: usize) -> SlotRef {
    SlotRef {
        track: track.into(),
        scene: scene.into(),
    }
}

pub(crate) fn preset_save(
    name: &str,
    track: HostRef,
    device: Option<usize>,
    overwrite: bool,
) -> Request {
    Request::PresetSave {
        name: name.to_owned(),
        track,
        device: device.map(Into::into),
        rack: None,
        overwrite: overwrite.then(listed_now),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn preset_load(name: &str, track: HostRef, position: Option<usize>) -> Request {
    Request::PresetLoad {
        name: name.to_owned(),
        track,
        position,
        replaces: None,
        expected: Expected::NOTHING,
        chain: None,
        replaces_rack: None,
    }
}

/// トラック 2 の `rack` 番めのラックを保存する。
pub(crate) fn rack_save(name: &str, rack: usize) -> Request {
    let mut request = preset_save(name, 2.into(), None, false);
    if let Request::PresetSave { rack: own, .. } = &mut request {
        *own = Some(rack.into());
    }
    request
}

/// 保存したラックを、トラック 2 の `position` に入れるか、`replaces` 番めのラックと入れ替える。
pub(crate) fn rack_load(position: Option<usize>, replaces: Option<usize>) -> Request {
    let mut request = preset_load("Rack", 2.into(), position);
    if let Request::PresetLoad { replaces_rack, .. } = &mut request {
        *replaces_rack = replaces.map(Into::into);
    }
    request
}

pub(crate) fn preset_delete(name: &str) -> Request {
    Request::PresetDelete {
        name: name.to_owned(),
        seen: listed_now(),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn library_set(folder: Option<&str>) -> Request {
    Request::LibrarySet {
        folder: folder.map(Into::into),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn keys_set(operation: &str, keys: &[&str], take: bool, expected: Expected) -> Request {
    Request::KeysSet {
        operation: operation.to_owned(),
        keys: keys.iter().map(ToString::to_string).collect(),
        take,
        expected,
    }
}

pub(crate) fn keys_reset(operation: Option<&str>, take: bool) -> Request {
    Request::KeysReset {
        operation: operation.map(Into::into),
        take,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn record_start(track: usize, scene: usize) -> Request {
    Request::RecordStart {
        slot: slot(track, scene),
        quantize: None,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn record_stop(take: Option<&str>) -> Request {
    Request::RecordStop {
        take: take.map(str::to_owned),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn take_status(take: &str) -> Request {
    Request::TakeStatus {
        take: take.to_owned(),
    }
}

pub(crate) fn take_recover(take: &str, track: usize, scene: usize) -> Request {
    Request::TakeRecover {
        take: take.to_owned(),
        slot: slot(track, scene),
        lap: Some(2),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn take_discard(take: &str) -> Request {
    Request::TakeDiscard {
        take: take.to_owned(),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn midi_export(what: MidiWhat) -> Request {
    Request::MidiExport {
        order: MidiExportOrder {
            out: PathBuf::from(TUNE_OUT),
            what,
        },
    }
}

/// [`TUNE`] を、足したトラック (4) のシーン 1 に置く。
pub(crate) fn midi_import(from: usize, channel: Option<u8>) -> Request {
    Request::MidiImport {
        order: MidiOrder {
            path: PathBuf::from(TUNE),
            from,
            channel,
            track: 4.into(),
            scene: 1.into(),
            tempos_at: None,
        },
        expected: Expected::NOTHING,
    }
}

/// 途中のテンポの変化も、曲の `at` から置く。
pub(crate) fn midi_import_paced(at: aoto_core::SongPosition) -> Request {
    let Request::MidiImport { order, expected } = midi_import(1, None) else {
        panic!("midi_import は、midi_import を作る");
    };
    let tempos_at = Some(at);
    Request::MidiImport {
        order: MidiOrder { tempos_at, ..order },
        expected,
    }
}

/// [`slice`] と同じクリップの音の、一部を聞く。
pub(crate) fn hear_part(start: u64, end: u64) -> Request {
    let Request::ClipSlice { order, .. } = slice(SliceBy::Hits, false) else {
        panic!("slice は、clip_slice を作る");
    };
    Request::ClipHear {
        track: order.track,
        scene: order.scene,
        start,
        end,
        over: false,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn pad_play(track: aoto_core::TrackRef, pad: usize, velocity: u8) -> Request {
    Request::PadPlay {
        track,
        pad: pad.into(),
        velocity,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn import(name: &str) -> Request {
    Request::AssetImport {
        path: name.into(),
        into: None,
        seen: None,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn import_into(name: &str, into: ImportTarget) -> Request {
    Request::AssetImport {
        path: name.into(),
        into: Some(into),
        seen: None,
        expected: Expected::NOTHING,
    }
}

pub(crate) fn together(names: &[&str], into: Option<Spread>) -> Request {
    Request::AssetsImport {
        order: SeveralOrder {
            files: names.iter().map(PathBuf::from).collect(),
            into,
        },
        expected: Expected::NOTHING,
    }
}

pub(crate) const fn down(track: TrackRef) -> Spread {
    Spread::Slots {
        track,
        scene: aoto_core::Ref::Position(1),
    }
}

pub(crate) const fn up(note: u8) -> Spread {
    Spread::Pads {
        track: aoto_core::Ref::Position(1),
        note,
    }
}

pub(crate) fn new_track(scene: usize) -> ImportTarget {
    ImportTarget::NewAudioTrack {
        scene: scene.into(),
    }
}

pub(crate) fn sliced(scene: usize, by: SliceBy) -> ImportTarget {
    ImportTarget::Sliced {
        scene: scene.into(),
        by,
    }
}

pub(crate) fn sampler(track: usize) -> ImportTarget {
    ImportTarget::Sampler {
        track: track.into(),
    }
}

pub(crate) fn wave_table(track: usize) -> ImportTarget {
    ImportTarget::Table {
        track: track.into(),
    }
}

pub(crate) fn locate(asset: usize, name: &str, replace: bool) -> Request {
    Request::AssetLocate {
        asset: asset.into(),
        path: name.into(),
        replace,
        expected: Expected::NOTHING,
    }
}

/// 見つかったアセットのフォルダ (中は空)。
pub(crate) const FOUND: &str = "found.assets";

pub(crate) fn collect(folder: &str) -> Request {
    Request::AssetCollect {
        folder: folder.into(),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn restore(folder: Option<&str>) -> Request {
    Request::AssetRestore {
        folder: folder.map(str::to_owned),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn purge() -> Request {
    Request::AssetPurge {
        expected: Expected::NOTHING,
    }
}

/// どのファイルの中身でもない、音声ファイルへの参照。
pub(crate) fn nowhere() -> aoto_core::AssetSource {
    aoto_core::AssetSource {
        name: "- gone.wav".to_owned(),
        content: aoto_core::Identity::from_digest(100, [9; 32]),
        channels: 2,
        sample_rate: 44_100,
        frames: 14,
    }
}

/// トラック 1 の最初のクリップの、エンベロープを置く。
pub(crate) fn envelope_set(target: &str, points: &str) -> Command {
    let points = points.split(' ').map(|own| own.parse().expect("point"));
    Command::EnvelopeSet {
        track: 1.into(),
        scene: 1.into(),
        target: target.parse().expect("target"),
        points: points.collect(),
    }
}

pub(crate) fn line_detail(target: &str) -> Request {
    Request::LineDetail {
        track: 1.into(),
        target: target.parse().expect("target"),
    }
}

/// 曲の時間の、音量の線を置く。
pub(crate) fn song_line(track: HostRef, points: &str) -> Command {
    let points = points.split_whitespace();
    Command::EnvelopeSet {
        track,
        scene: LineHome::Song,
        target: "track_mix/volume_db".parse().expect("target"),
        points: points.map(|own| own.parse().expect("point")).collect(),
    }
}

/// 割り当てを足す。
pub(crate) fn map(source: &str, target: &str) -> Request {
    dispatch(Command::MappingAdd {
        source: source.parse().expect("source"),
        target: target.parse().expect("target"),
    })
}

pub(crate) fn new() -> Request {
    Request::New {
        expected: Expected::NOTHING,
    }
}

/// 同じ依頼に、前提を付ける。
pub(crate) fn expecting(mut request: Request, expected: Expected) -> Request {
    *request.expected_mut().expect("前提の付く依頼") = expected;
    request
}

pub(crate) fn dispatch(command: Command) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: None,
    }
}

pub(crate) fn gesture(command: Command, key: &str) -> Request {
    Request::Dispatch {
        command,
        expected: Expected::NOTHING,
        gesture: Some(key.to_owned()),
    }
}

/// トラック 1 のパンを動かす。
pub(crate) fn pan(value: f32) -> Command {
    Command::TrackSetMix {
        track: 1.into(),
        param: MixParam::Pan,
        value,
    }
}

/// `moves` 個の動きのある、手の依頼。どれも、指すのは並びの番号そのまま。
pub(crate) fn touch(grip: HandGrip, commands: Vec<Command>, moves: usize) -> Request {
    Request::Touch {
        gesture: "sweep".to_owned(),
        grip,
        commands,
        moves: (1..=moves)
            .map(|command| HandMove {
                command,
                at: 1_800_000_000_000,
                value: 0.5.into(),
            })
            .collect(),
        expected: Expected::NOTHING,
    }
}

pub(crate) fn batch(commands: Vec<Command>) -> Request {
    Request::Batch {
        commands,
        expected: Expected::NOTHING,
        gesture: None,
    }
}
