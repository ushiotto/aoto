//! プリセット: チェーンやデバイスの設定を、利用者のライブラリに置く・そこからプロジェクトに当てる。
//!
//! ファイルのことは [`aoto_file::library`]。ここにあるのは、頼まれたことをライブラリの仕事 ([`Act`]) にするところと、
//! 読んだプリセットを、ふつうの編集の並び ([`edits`]) にするところ。
//!
//! # 当てるのは、いつもの編集
//!
//! プリセットのための [`Command`] はない。当てる編集は、抜く・挿す・設定するの並びで、1 つのまとまりとして実行する:
//! 位置・数の上限・役割の決まりはどれもそのまま効き、1 つでも通らなければ何も変わらず、Undo 1 回で ID まで戻る。
//! 抜けたデバイスを指していた MIDI の割り当ては `device_remove` が一緒に外し、Undo が一緒に戻す。
//! 抜けたデバイスを指していた LFO の先も同じ。チェーンごと当てるときは、それで先のなくなった LFO も消し、プリセットの LFO を足す。
//! チェーンのプリセットには、ラックも入る。当てると、音源のほかは、ラックも含めて入れ替わる ([`crate::preset_racks`])。
//! デバイスのプリセットは、ラックの中のデバイスと、同じチェーンの同じ場所で置き換えられる。
//! 音源は抜き挿しできない (トラックにいつも 1 つある) ので、設定だけを変える。だから、音源への割り当ては残る。

use std::path::PathBuf;

use aoto_core::{
    rack_behind_the_source, rack_with, AssetId, AssetRef, AssetSlot, AssetSource, Automated,
    ChainError, ChainPart, ChainPlace, Command, CommandError, Device, DeviceId, DeviceRef,
    DeviceSettings, EnvelopeTargetRef, Host, HostRef, Identity, Instrument, Lfo, LfoRef, Pad,
    PadPlan, ParamHome, ParamId, ParamValue, Project, Rack, RackChainId, RackId, RackPlan, RackRef,
    Track, TrackId, TrackRef, TrackRole, WaveTable,
};
use aoto_file::assets::Task;
use aoto_file::library::{
    Entry, Library, LibraryError, LibraryHome, PresetName, Seen, Sighting, SoundUse as Use,
};
use aoto_file::presets::{Preset, PresetDevice, PresetError, PresetLfo, PresetPad, PresetPull};
use aoto_file::Verdict;
use aoto_ipc::{
    LeftSound, PresetDone, PresetEntry, PresetHost, PresetKind, PresetMisfit, PresetReport,
    PresetSeen, PresetState, SoundDepth, SoundUse,
};

use crate::jobs::{AssetsOf, Disk, Prepared, Stopped};
use crate::placing::Made;
use crate::preset_racks::{seat, turn, Base, Seat};
use crate::Error;

/// プリセットを当てられない理由。何も変えていない。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Misfit {
    #[error("it has an instrument, and only an instrument track has a place for one")]
    NoInstrumentHere,
    #[error("it is a chain without an instrument, and this track needs one: load it on an audio track, a return, a group or the master")]
    NeedsInstrument,
    #[error(
        "a chain preset replaces the whole chain, so it takes no position, no device to replace and no chain of a rack"
    )]
    WholeChain,
    #[error(
        "give either what to replace (a device, a rack) or where to put it (a position, a chain), not both"
    )]
    TwoPlaces,
    #[error("an instrument preset sets the instrument that the track has: it takes no position, and replaces no other device")]
    InstrumentIsFixed,
    #[error("it goes to another part of the chain (note devices come before the instrument, effects after it), so it cannot take the place of that device")]
    OtherPart,
    #[error("it is a rack, and it goes in as a rack of its own: into no chain of a rack, and in the place of no single device (--replaces-rack takes the place of a rack)")]
    WholeRack,
    #[error("only the preset of a rack takes the place of a rack: to have this one instead, remove the rack (rack-remove) and load it without --replaces-rack")]
    NotARack,
    #[error(transparent)]
    Refused(CommandError),
}

/// ライブラリへの仕事。
pub(crate) enum Act {
    List,
    Save {
        name: PresetName,
        preset: Box<Preset>,
        left_out: LeftOut,
        overwrite: Option<Seen>,
        /// 音のもと。音のないプリセットなら `None` (プロジェクトのフォルダには触らない)。
        from: Option<AssetsOf>,
    },
    Rename {
        from: PresetName,
        seen: Seen,
        to: PresetName,
    },
    Delete {
        name: PresetName,
        seen: Seen,
    },
    Choose(Option<PathBuf>),
}

impl Act {
    /// 行う。ライブラリのほかは、何も変えない。
    pub(crate) fn run(
        self,
        home: &LibraryHome,
        task: Task<'_, Disk>,
    ) -> Result<PresetReport, Error> {
        if let Self::Choose(folder) = self {
            let library = home.choose(&task, folder.as_deref())?;
            return Ok(done(&library, PresetDone::FolderSet));
        }
        let library = home.library()?;
        let what = match self {
            Self::List | Self::Choose(_) => {
                let listing = library.list(task.progress)?;
                return Ok(PresetReport {
                    folder: shown(&library),
                    presets: Some(listing.entries.into_iter().map(entry).collect()),
                    omitted: u32::try_from(listing.omitted).unwrap_or(u32::MAX),
                    done: None,
                });
            }
            Self::Save {
                name,
                preset,
                left_out,
                overwrite,
                from,
            } => {
                let from = from.map(|of| of.find(&task.files)).transpose()?;
                library.save(task, &name, &preset, overwrite.as_ref(), from.as_ref())?;
                PresetDone::Saved {
                    name: name.as_str().to_owned(),
                    key_left_out: key_left_out(&preset),
                    lfo_targets_left_out: u32::try_from(left_out.lfo_targets).unwrap_or(u32::MAX),
                    pad_chains_left_out: u32::try_from(left_out.pad_chains).unwrap_or(u32::MAX),
                }
            }
            Self::Rename { from, seen, to } => {
                library.retitle(task, &from, &seen, &to)?;
                PresetDone::Renamed {
                    from: from.as_str().to_owned(),
                    to: to.as_str().to_owned(),
                }
            }
            Self::Delete { name, seen } => {
                let deleted = library.delete(task, &name, &seen)?;
                PresetDone::Deleted {
                    name: name.as_str().to_owned(),
                    left_sounds: (deleted.left_sounds.into_iter())
                        .map(|left| LeftSound {
                            file: left.file,
                            bytes: left.bytes,
                            state: match left.state {
                                Use::Unused => SoundUse::Unused,
                                Use::Unknown => SoundUse::Unknown,
                            },
                        })
                        .collect(),
                }
            }
        };
        Ok(done(&library, what))
    }
}

/// ライブラリから読んだ、当てるばかりのプリセット。
pub(crate) struct PresetReady {
    pub(crate) preset: Preset,
    /// 要る音。
    pub(crate) sounds: Vec<AssetSource>,
    /// ライブラリのフォルダ。
    pub(crate) folder: String,
}

/// プリセット `name` を読み、要る音を `folder` (プロジェクトのアセットのフォルダ) に写す。
pub(crate) fn fetch(
    home: &LibraryHome,
    name: &str,
    folder: AssetsOf,
    task: Task<'_, Disk>,
) -> Result<Made, Error> {
    let library = home.library()?;
    let preset = library.read(name)?;
    let wanted = preset.sounds();
    let (sources, sounds) = if wanted.is_empty() {
        (Vec::new(), None)
    } else {
        let found = folder.find(&task.files)?;
        let (sources, ready) = library.lend(task, &wanted, &found)?;
        (sources, Some((folder, ready)))
    };
    let what = Prepared::Preset(Box::new(PresetReady {
        preset,
        sounds: sources,
        folder: shown(&library),
    }));
    Ok(Made { what, sounds })
}

fn shown(library: &Library) -> String {
    library.path().to_string_lossy().into_owned()
}

fn done(library: &Library, done: PresetDone) -> PresetReport {
    PresetReport {
        folder: shown(library),
        done: Some(done),
        ..PresetReport::default()
    }
}

pub(crate) fn key_left_out(preset: &Preset) -> bool {
    preset.devices().iter().any(|own| own.key_left_out)
}

/// 音の `found` が使えない理由。使えないと分かっているところがなければ `None`。
fn trouble(found: Sighting) -> Option<(PresetState, &'static str)> {
    Some(match found {
        Sighting::Length { right: true } | Sighting::Read(Verdict::RightContent) => return None,
        Sighting::Missing => (
            PresetState::SoundMissing,
            "its sound is not in the library",
        ),
        Sighting::Unreadable => (
            PresetState::SoundUnreadable,
            "what the library has in the place of its sound cannot be opened as a file",
        ),
        Sighting::Length { right: false } => (
            PresetState::SoundDamaged,
            "the file of its sound in the library does not have the right length",
        ),
        Sighting::Read(Verdict::BadHeader) => (
            PresetState::SoundDamaged,
            "the header of its sound in the library could not be used when it was last loaded (the rest was not read)",
        ),
        Sighting::Read(Verdict::WrongContent) => (
            PresetState::SoundDamaged,
            "the content of its sound in the library was wrong when it was last loaded",
        ),
    })
}

/// 一覧に出す 1 つを選ぶ順。大きいほど先: 使えないもの、使えると分かっていないもの、浅く見たもの。
const fn concern(found: Sighting) -> u8 {
    match found {
        Sighting::Missing => 5,
        Sighting::Length { right: false } | Sighting::Read(Verdict::WrongContent) => 4,
        Sighting::Read(Verdict::BadHeader) => 3,
        Sighting::Unreadable => 2,
        Sighting::Length { right: true } => 1,
        Sighting::Read(Verdict::RightContent) => 0,
    }
}

fn entry(entry: Entry) -> PresetEntry {
    let sound = (entry.sounds.iter().copied()).max_by_key(|found| concern(*found));
    let (state, problem) = match &entry.preset {
        Ok(_) => match sound.and_then(trouble) {
            None => (PresetState::Ready, None),
            Some((state, problem)) => {
                let all = entry.sounds.len();
                let bad = entry.sounds.iter().filter(|own| trouble(**own).is_some());
                let problem = match (bad.count(), all) {
                    (_, 1) => problem.to_owned(),
                    (bad, all) => format!("{problem} ({bad} of its {all} sounds cannot be used)"),
                };
                (state, Some(problem))
            }
        },
        Err(error @ PresetError::Newer(_)) => (PresetState::Newer, Some(error.to_string())),
        Err(error) => (PresetState::Unreadable, Some(error.to_string())),
    };
    let preset = entry.preset.ok();
    let devices = preset.as_ref().map_or(&[][..], Preset::devices);
    PresetEntry {
        name: entry.name,
        seen: entry.seen.map(|seen| PresetSeen(seen.as_str().to_owned())),
        state,
        kind: preset.as_ref().map(|own| match own {
            Preset::Device(_) => PresetKind::Device,
            Preset::Chain { .. } => PresetKind::Chain,
            Preset::Rack { .. } => PresetKind::Rack,
        }),
        devices: devices.iter().map(|own| own.settings.kind()).collect(),
        racks: (preset.as_ref()).map_or(0, |own| {
            u32::try_from(own.racks().len()).unwrap_or(u32::MAX)
        }),
        pads: (preset.as_ref())
            .map_or(0, |own| u32::try_from(own.pads().len()).unwrap_or(u32::MAX)),
        sound: (preset.as_ref().and_then(|own| own.sound().or(own.table())))
            .map(|sound| sound.name.clone()),
        sound_checked: match sound {
            None | Some(Sighting::Missing | Sighting::Unreadable) => None,
            Some(Sighting::Length { .. }) => Some(SoundDepth::Length),
            Some(Sighting::Read(Verdict::BadHeader)) => Some(SoundDepth::Header),
            Some(Sighting::Read(Verdict::RightContent | Verdict::WrongContent)) => {
                Some(SoundDepth::Content)
            }
        },
        problem,
        misfits: preset.as_ref().map_or_default(misfits),
    }
}

/// 置き換えるもの。
#[derive(Clone, Copy)]
enum Gone {
    /// この部分のデバイス。
    Device(ChainPart),
    Rack,
}

/// `preset` を、(`plays` なら、音源のある) チェーンに当てられない理由。`replaces` は、置き換えるもの。
/// 中身だけで決まるもの: 読み込み ([`edits`]) も、並べる答え ([`misfits`]) も、これに尋ねる。
fn misfit(preset: &Preset, plays: bool, replaces: Option<Gone>) -> Option<Misfit> {
    let own = match preset {
        Preset::Chain { .. } => {
            return match (plays, preset.plays()) {
                (false, true) => Some(Misfit::NoInstrumentHere),
                (true, false) => Some(Misfit::NeedsInstrument),
                _ => replaces.map(|gone| match gone {
                    Gone::Device(_) => Misfit::WholeChain,
                    Gone::Rack => Misfit::NotARack,
                }),
            }
        }
        Preset::Rack { .. } => {
            return match replaces {
                Some(Gone::Device(_)) => Some(Misfit::WholeRack),
                Some(Gone::Rack) | None => None,
            }
        }
        Preset::Device(device) => device.settings.kind().part(),
    };
    let other = matches!(replaces, Some(Gone::Device(part)) if part != own);
    match own {
        ChainPart::Instrument if !plays => Some(Misfit::NoInstrumentHere),
        _ if matches!(replaces, Some(Gone::Rack)) => Some(Misfit::NotARack),
        ChainPart::Instrument => other.then_some(Misfit::InstrumentIsFixed),
        ChainPart::Notes if !plays => Some(Misfit::Refused(ChainError::NoPlaceForNotes.into())),
        ChainPart::Notes | ChainPart::Audio => other.then_some(Misfit::OtherPart),
    }
}

/// `preset` が当たらないところ。同じ理由のものは、1 つにまとめる。
fn misfits(preset: &Preset) -> Vec<PresetMisfit> {
    let mut found: Vec<PresetMisfit> = Vec::new();
    let mut add = |why: Misfit, host: Option<PresetHost>, part: Option<ChainPart>| {
        let reason = why.to_string();
        let (hosts, parts) = (Vec::from_iter(host), Vec::from_iter(part));
        match found.iter_mut().find(|it| it.reason == reason) {
            Some(same) => {
                same.hosts.extend(hosts);
                same.parts.extend(parts);
            }
            None => found.push(PresetMisfit {
                hosts,
                parts,
                rack: false,
                reason,
            }),
        }
    };
    let mut fitting = None;
    for (host, plays) in [
        (PresetHost::Track, TrackRole::Track.has_instrument()),
        (PresetHost::Audio, TrackRole::Audio.has_instrument()),
        (PresetHost::Return, TrackRole::Return.has_instrument()),
        (PresetHost::Group, TrackRole::Group.has_instrument()),
        (PresetHost::Master, false),
    ] {
        match misfit(preset, plays, None) {
            Some(why) => add(why, Some(host), None),
            None => fitting = fitting.or(Some(plays)),
        }
    }
    let instead = |gone| fitting.and_then(|plays| misfit(preset, plays, Some(gone)));
    for part in [ChainPart::Notes, ChainPart::Instrument, ChainPart::Audio] {
        if let Some(why) = instead(Gone::Device(part)) {
            add(why, None, Some(part));
        }
    }
    found.extend(instead(Gone::Rack).map(|why| PresetMisfit {
        hosts: Vec::new(),
        parts: Vec::new(),
        rack: true,
        reason: why.to_string(),
    }));
    found
}

/// エンベロープの数: クリップのものと、曲の時間のもの。
pub(crate) fn envelopes(project: &Project) -> usize {
    let clips = project.tracks.iter().flat_map(Track::every_clip);
    let song = project.tracks.iter().map(|track| track.lines.len());
    clips.map(|clip| clip.envelopes.len()).sum::<usize>() + song.sum::<usize>()
}

/// LFO が動かす先の数。
pub(crate) fn pulls(project: &Project) -> usize {
    let tracks = project.tracks.iter().flat_map(|track| &track.lfos);
    let lfos = tracks.chain(&project.master.lfos);
    lfos.map(|lfo| lfo.targets.len()).sum()
}

/// チェーンの持ち主の LFO。
fn lfos(project: &Project, host: Host<TrackId>) -> &[Lfo] {
    project.lfos_of(host).unwrap_or_default()
}

/// LFO の先のデバイス。デバイスの値でなければ `None`。
const fn device_of(target: Automated) -> Option<DeviceId> {
    match target {
        Automated::DeviceParam { device, .. } => Some(device),
        Automated::TrackMix { .. } | Automated::SendLevel { .. } => None,
    }
}

/// `lfo` のうち、`devices` を動かすところ。1 つもなければ `None`。
fn carried(lfo: &Lfo, devices: &[Device]) -> Option<PresetLfo> {
    let targets = lfo.targets.iter().filter_map(|own| {
        let Automated::DeviceParam { device, param } = own.target else {
            return None;
        };
        let place = devices.iter().position(|own| own.id == device)?;
        Some(PresetPull {
            device: place + 1,
            param,
            depth: own.depth,
        })
    });
    let targets: Vec<PresetPull> = targets.collect();
    (!targets.is_empty()).then_some(PresetLfo {
        shape: lfo.shape,
        rate: lfo.rate,
        start: lfo.start,
        phase: lfo.phase,
        seed: lfo.seed,
        targets,
    })
}

/// チェーンの持ち主と、いまのデバイス。
pub(crate) fn chain(
    project: &Project,
    host: HostRef,
) -> Result<(Host<TrackId>, &[Device]), CommandError> {
    let Host::Track(track) = host else {
        return Ok((Host::Master, &project.master.devices));
    };
    let found = match track {
        TrackRef::Position(position) => position
            .checked_sub(1)
            .and_then(|index| project.tracks.get(index)),
        TrackRef::Id { id } => project.tracks.iter().find(|own| own.id == id),
    };
    let found = found.ok_or(CommandError::NoSuchTrack(track))?;
    Ok((Host::Track(found.id), &found.devices))
}

/// 持ち主 `host` の、ドラムのパッド。選んでいるのが別の音源のあいだも。
fn pads(project: &Project, host: HostRef) -> &[Pad] {
    let Ok((Host::Track(id), _)) = chain(project, host) else {
        return &[];
    };
    let found = project.tracks.iter().find(|own| own.id == id);
    found.map_or(&[], |own| &own.pads)
}

/// 持ち主 `host` のラック。
fn racks(project: &Project, host: Host<TrackId>) -> &[Rack] {
    let Host::Track(id) = host else {
        return &project.master.racks;
    };
    let found = project.tracks.iter().find(|own| own.id == id);
    found.map_or(&[], |own| &own.racks)
}

fn device_in(
    host: HostRef,
    devices: &[Device],
    device: DeviceRef,
) -> Result<&Device, CommandError> {
    let found = match device {
        DeviceRef::Position(position) => {
            position.checked_sub(1).and_then(|index| devices.get(index))
        }
        DeviceRef::Id { id } => devices.iter().find(|own| own.id == id),
    };
    found.ok_or(CommandError::NoSuchDevice {
        track: host,
        device,
    })
}

fn rack_in(host: HostRef, racks: &[Rack], rack: RackRef) -> Result<&Rack, CommandError> {
    let found = match rack {
        RackRef::Position(position) => position.checked_sub(1).and_then(|index| racks.get(index)),
        RackRef::Id { id } => racks.iter().find(|own| own.id == id),
    };
    found.ok_or(CommandError::NoSuchRack { track: host, rack })
}

/// `rack` の中のデバイス。チェーンの中で、隣り合っている。
fn within<'a>(devices: &'a [Device], rack: &Rack) -> &'a [Device] {
    let place = |own: &Device| rack.devices().any(|id| id == own.id);
    let first = devices.iter().position(place).unwrap_or(devices.len());
    let last = devices.iter().rposition(place).map_or(first, |at| at + 1);
    devices.get(first..last).unwrap_or_default()
}

/// 保存するもの。
#[derive(Clone, Copy)]
pub(crate) enum Part {
    Chain,
    Device(DeviceRef),
    Rack(RackRef),
}

/// プリセットに入れなかったものの数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LeftOut {
    /// LFO の先。
    lfo_targets: usize,
    /// パッドの、チェーンの名指し: 音源だけのプリセットと、名指ししたラックが音源のすぐうしろにないチェーン。
    pad_chains: usize,
}

/// チェーン `host` の `part` の、いまの設定と、入れなかったもの。
pub(crate) fn snapshot(
    project: &Project,
    host: HostRef,
    part: Part,
) -> Result<(Preset, LeftOut), Error> {
    let (owner, devices) = chain(project, host)?;
    let lfos = lfos(project, owner);
    let sound = |sample: Option<AssetId>| {
        let asset = sample.and_then(|id| project.assets.iter().find(|asset| asset.id == id));
        asset.map(|asset| asset.source.clone())
    };
    let whole = matches!(part, Part::Chain);
    let numbered = |chain: RackChainId| {
        let rack = rack_behind_the_source(devices, racks(project, owner))?;
        let at = rack.chains.iter().position(|own| own.id == chain)?;
        Some(at + 1)
    };
    let own = |device: &Device| {
        let mut own = PresetDevice::of(device, sound);
        // ほかの音源を選んでいるあいだの、隠れているパッドは入らない: 見えないし、鳴らない。
        if own.is_drums() {
            let pads = pads(project, host).iter().map(|pad| PresetPad {
                plan: PadPlan::of(pad),
                sound: sound(pad.sample),
                chain: pad.chain.filter(|_| whole).and_then(numbered),
            });
            own.pads = pads.collect();
        }
        own
    };
    let named = |own: &[PresetDevice]| {
        let drums = own.iter().any(PresetDevice::is_drums);
        let all = pads(project, host).iter().filter(|_| drums);
        let kept = own.iter().flat_map(|own| &own.pads);
        let kept = kept.filter(|pad| pad.chain.is_some()).count();
        all.filter(|pad| pad.chain.is_some()).count() - kept
    };
    if let Part::Device(device) = part {
        let device = device_in(host, devices, device)?;
        let targets = lfos.iter().flat_map(|lfo| &lfo.targets);
        let left_out = targets.filter(|own| device_of(own.target) == Some(device.id));
        let own = own(device);
        let left_out = LeftOut {
            lfo_targets: left_out.count(),
            pad_chains: named(std::slice::from_ref(&own)),
        };
        return Ok((Preset::Device(Box::new(own)), left_out));
    }
    let racks = racks(project, owner);
    if let Part::Rack(rack) = part {
        let rack = rack_in(host, racks, rack)?;
        let devices = within(devices, rack);
        let mut left_out = 0;
        let carried = lfos.iter().filter_map(|lfo| {
            let own = carried(lfo, devices)?;
            left_out += lfo.targets.len() - own.targets.len();
            Some(own)
        });
        let carried = carried.collect();
        let plans = RackPlan::of(devices, std::slice::from_ref(rack));
        let plan = plans.into_iter().next();
        let preset = Preset::Rack {
            devices: devices.iter().map(own).collect(),
            lfos: carried,
            rack: plan.ok_or(CommandError::NoSuchRack {
                track: host,
                rack: rack.id.into(),
            })?,
        };
        let left_out = LeftOut {
            lfo_targets: left_out,
            pad_chains: 0,
        };
        return Ok((preset, left_out));
    }
    let racks = RackPlan::of(devices, racks);
    let carried = lfos.iter().filter_map(|lfo| carried(lfo, devices));
    let carried: Vec<_> = carried.collect();
    let kept: usize = carried.iter().map(|lfo| lfo.targets.len()).sum();
    let all: usize = lfos.iter().map(|lfo| lfo.targets.len()).sum();
    let devices: Vec<_> = devices.iter().map(own).collect();
    let left_out = LeftOut {
        lfo_targets: all - kept,
        pad_chains: named(&devices),
    };
    let preset = Preset::Chain {
        devices,
        lfos: carried,
        racks,
    };
    Ok((preset, left_out))
}

/// どこに当てるか。頼まれたときに決まる: 番号は、そのときのチェーンのもの。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    pub(crate) host: Host<TrackId>,
    /// 頼まれたときのチェーン。並びが変わったら ([`Spot::overtaken`])、置き換えるものの設定が変わったら
    /// ([`Spot::overwrites_an_edit`])、当てない。
    chain: Vec<Device>,
    lfos: Vec<Lfo>,
    /// 頼まれたときの、ドラムのパッド。音源のプリセットは、これを消す。
    pads: Vec<Pad>,
    /// 頼まれたときのラック。形 ([`shape`]) が変わったら、何も当てない。名前・音量・ミュートは、消すとき (チェーンのプリセット) だけ見る。
    racks: Vec<Rack>,
    position: Option<usize>,
    replaces: Option<DeviceId>,
    replaces_rack: Option<RackId>,
    /// 挿す先のチェーン。ID で持つ。
    into: Option<ChainPlace>,
}

/// ラックのチェーン 1 本と、その中のデバイス。
type Lane = (RackId, RackChainId, Vec<DeviceId>);

/// `racks` の、どのチェーンに何がいるか。名前・音量・ミュートは、挿す場所には関わらない。
fn shape(racks: &[Rack]) -> Vec<Lane> {
    let lanes = racks
        .iter()
        .flat_map(|rack| rack.chains.iter().map(move |own| (rack.id, own)));
    lanes
        .map(|(rack, own)| (rack, own.id, own.devices.clone()))
        .collect()
}

impl Spot {
    pub(crate) fn find(
        project: &Project,
        host: HostRef,
        position: Option<usize>,
        replaces: (Option<DeviceRef>, Option<RackRef>),
        into: Option<ChainPlace>,
    ) -> Result<Self, CommandError> {
        let (replaces, replaces_rack) = replaces;
        let (track, devices) = chain(project, host)?;
        // 位置を省いたら、そのチェーンの末尾。
        let mut position = position;
        let into = match into {
            Some(ChainPlace::Within { rack, chain }) => {
                let room = project.room_in_rack(host, rack, chain)?;
                position = position.or_else(|| {
                    let adds = replaces.is_none() && replaces_rack.is_none();
                    adds.then_some(room.last)
                });
                Some(ChainPlace::Within {
                    rack: room.rack.into(),
                    chain: room.chain.into(),
                })
            }
            other => other,
        };
        let replaces = replaces.map(|device| device_in(host, devices, device));
        let rack = replaces_rack.map(|rack| rack_in(host, racks(project, track), rack));
        Ok(Self {
            host: track,
            chain: devices.to_vec(),
            lfos: lfos(project, track).to_vec(),
            pads: pads(project, host).to_vec(),
            racks: racks(project, track).to_vec(),
            into,
            position,
            replaces: replaces.transpose()?.map(|own| own.id),
            replaces_rack: rack.transpose()?.map(|own| own.id),
        })
    }

    /// 頼まれたときと同じデバイスが、同じ順に、同じラックのチェーンに並んでいるか。
    pub(crate) fn overtaken(&self, project: &Project) -> Option<Stopped> {
        let now = chain(project, self.host.into());
        let ids = |devices: &[Device]| devices.iter().map(|own| own.id).collect::<Vec<_>>();
        let same = now.is_ok_and(|(_, now)| ids(now) == ids(&self.chain))
            && shape(racks(project, self.host)) == shape(&self.racks);
        (!same).then_some(Stopped::ChainChanged)
    }

    /// `preset` を当てると、頼まれたあとの編集を消すことになるか。置き換えないデバイスの変更は、数えない。
    pub(crate) fn overwrites_an_edit(&self, project: &Project, preset: &Preset) -> bool {
        let rack = |racks: &[Rack]| {
            let mut racks = racks.iter();
            racks
                .find(|own| Some(own.id) == self.replaces_rack)
                .cloned()
        };
        let gone = rack(&self.racks);
        let replaced = |own: &Device| match preset {
            Preset::Chain { .. } => true,
            Preset::Rack { .. } => gone
                .as_ref()
                .is_some_and(|rack| rack.devices().any(|id| id == own.id)),
            Preset::Device(_) if preset.plays() => own.kind().part() == ChainPart::Instrument,
            Preset::Device(_) => Some(own.id) == self.replaces,
        };
        let Ok((_, now)) = chain(project, self.host.into()) else {
            return true;
        };
        let mixed = gone != rack(racks(project, self.host));
        // 抜くデバイスを動かす LFO も、一緒に変わる。
        let gone: Vec<DeviceId> = self
            .chain
            .iter()
            .filter(|own| replaced(own))
            .map(|own| own.id)
            .collect();
        let moving = |lfos: &[Lfo]| -> Vec<Lfo> {
            let mut lfos = lfos.to_vec();
            lfos.retain(|lfo| {
                let mut devices = lfo.targets.iter().filter_map(|own| device_of(own.target));
                devices.any(|device| gone.contains(&device))
            });
            lfos
        };
        let whole = matches!(preset, Preset::Chain { .. });
        let mut before = self.chain.iter().filter(|own| replaced(own));
        (whole && self.racks != racks(project, self.host))
            || mixed
            || (preset.plays() && self.pads != pads(project, self.host.into()))
            || before.any(|own| !now.contains(own))
            || moving(&self.lfos) != moving(lfos(project, self.host))
    }
}

/// `preset` を `spot` に当てる編集。`sounds` は、プリセットの音の、プロジェクトに書く中身。変わるものがなければ空。
#[expect(
    clippy::too_many_lines,
    reason = "プリセットの種類ごとに分けるまで (#392)"
)]
pub(crate) fn edits(
    project: &Project,
    spot: &Spot,
    preset: &Preset,
    sounds: &[AssetSource],
) -> Result<Vec<Command>, Misfit> {
    let host = HostRef::from(spot.host);
    let (_, devices) = chain(project, host).map_err(Misfit::Refused)?;
    let instrument = devices
        .iter()
        .position(|own| own.kind().part() == ChainPart::Instrument);
    let replaced = devices.iter().find(|own| Some(own.id) == spot.replaces);
    let gone = replaced.map(|own| Gone::Device(own.kind().part()));
    let gone = gone.or(spot.replaces_rack.map(|_| Gone::Rack));
    if spot.replaces.is_some() && spot.replaces_rack.is_some() {
        return Err(Misfit::TwoPlaces);
    }
    if let Some(why) = misfit(preset, instrument.is_some(), gone) {
        return Err(why);
    }
    let mut edits = Vec::new();
    match preset {
        Preset::Chain {
            devices: wanted,
            lfos: swaying,
            racks: wanted_racks,
        } => {
            if spot.position.is_some() || spot.into.is_some() {
                return Err(Misfit::WholeChain);
            }
            for (index, own) in devices.iter().enumerate() {
                if Some(index) != instrument {
                    edits.push(remove(host, own.id));
                }
            }
            for (position, device) in (1..).zip(wanted) {
                if device.settings.kind().part() == ChainPart::Instrument {
                    let own = instrument.and_then(|index| devices.get(index));
                    edits
                        .extend(own.map_or_default(|own| tune(project, host, own, device, sounds)));
                } else {
                    let seat = seat(wanted_racks, Base::default(), position);
                    let into = seat.and_then(Seat::into);
                    insert(&mut edits, host, (position, into), device);
                    if let Some(own) = seat {
                        own.raise(&mut edits, host, position);
                    }
                }
            }
            // 先が、どれも入ってから。
            turn(
                &mut edits,
                host,
                wanted_racks,
                Base::default(),
                |device, param| {
                    let own = wanted.get(device.checked_sub(1)?)?;
                    own.settings.get(param)
                },
            );
            if let Host::Track(track) = host {
                let pads = wanted.iter().flat_map(|own| &own.pads);
                let named = (1usize..).zip(pads).filter_map(|(number, pad)| {
                    Some(Command::PadSetChain {
                        track,
                        pad: number.into(),
                        chain: Some(pad.chain?.into()),
                    })
                });
                edits.extend(named);
            }
            let swayed = (lfos(project, spot.host), devices);
            sway(&mut edits, host, swayed, swaying, Base::default());
        }
        Preset::Rack {
            devices: wanted,
            lfos: swaying,
            rack,
        } => {
            let own = racks(project, spot.host);
            let (at, gone) = rack_place(spot, devices, own)?;
            edits.extend(spot.replaces_rack.map(|id| Command::RackRemove {
                track: host,
                rack: id.into(),
            }));
            // 前にあるラックは、その最初のデバイスが前にあるもの。
            let mut firsts = own.iter().filter_map(|own| own.devices().next());
            let place = |id: DeviceId| devices.iter().position(|own| own.id == id);
            let ahead = firsts
                .by_ref()
                .filter(|id| place(*id).is_some_and(|own| own + 1 < at));
            let base = Base {
                devices: at.saturating_sub(1),
                racks: ahead.count(),
            };
            let plan = std::slice::from_ref(rack);
            for (inside, device) in (1..).zip(wanted) {
                // 位置 0 は、0 のまま挿して、いつもの決まりに断らせる。
                let position = at.saturating_add(inside - 1);
                let seat = seat(plan, base, inside);
                insert(
                    &mut edits,
                    host,
                    (position, seat.and_then(Seat::into)),
                    device,
                );
                if let Some(own) = seat {
                    own.raise(&mut edits, host, position);
                }
            }
            // 先が、どれも入ってから。
            turn(&mut edits, host, plan, base, |device, param| {
                let own = wanted.get(device.checked_sub(1)?)?;
                own.settings.get(param)
            });
            let lfos = lfos(project, spot.host);
            sway(&mut edits, host, (lfos, gone), swaying, base);
        }
        Preset::Device(device) if device.settings.kind().part() == ChainPart::Instrument => {
            let own = instrument.and_then(|index| devices.get(index));
            let own = own.ok_or(Misfit::NoInstrumentHere)?;
            if spot.position.is_some() || spot.into.is_some() {
                return Err(Misfit::InstrumentIsFixed);
            }
            edits = tune(project, host, own, device, sounds);
        }
        Preset::Device(device) => {
            if spot.replaces.is_some() && spot.into.is_some() {
                return Err(Misfit::TwoPlaces);
            }
            let mut into = spot.into;
            let mut leaves = None;
            let position = match (spot.position, spot.replaces) {
                (Some(_), Some(_)) => return Err(Misfit::TwoPlaces),
                (Some(position), None) => position,
                (None, Some(id)) => {
                    let at = devices.iter().position(|own| own.id == id);
                    let at = at.map_or(0, |index| index + 1);
                    let home = rack_with(racks(project, spot.host), id);
                    into = home.map(|(rack, own)| ChainPlace::Within {
                        rack: rack.id.into(),
                        chain: own.id.into(),
                    });
                    if home.is_some_and(|(rack, _)| rack.devices().count() == 1) {
                        // 先に抜くと、ラックごと消える: うしろに挿してから抜く。
                        leaves = Some(remove(host, id));
                        at + 1
                    } else {
                        edits.push(remove(host, id));
                        at
                    }
                }
                (None, None) => match (device.settings.kind().part(), instrument) {
                    (ChainPart::Notes, Some(index)) => index + 1,
                    _ => devices.len() + 1,
                },
            };
            insert(&mut edits, host, (position, into), device);
            edits.extend(leaves);
        }
    }
    Ok(edits)
}

/// ラックのプリセットの入る位置 (1 始まり) と、抜くデバイス。
fn rack_place<'a>(
    spot: &Spot,
    devices: &'a [Device],
    racks: &[Rack],
) -> Result<(usize, &'a [Device]), Misfit> {
    let inside = matches!(spot.into, Some(ChainPlace::Within { .. }));
    let Some(id) = spot.replaces_rack else {
        if inside {
            return Err(Misfit::WholeRack);
        }
        return Ok((spot.position.unwrap_or(devices.len() + 1), &[]));
    };
    if spot.position.is_some() || spot.into.is_some() {
        return Err(Misfit::TwoPlaces);
    }
    let rack = racks.iter().find(|own| own.id == id);
    let gone = rack.map_or(&[][..], |own| within(devices, own));
    let first = gone.first().map(|own| own.id);
    let at = devices.iter().position(|own| Some(own.id) == first);
    Ok((at.unwrap_or(devices.len()) + 1, gone))
}

/// `devices` を抜いて先のなくなる LFO を消し、`wanted` を、うしろに足す。はじめから先のなかった LFO には、触らない。
fn sway(
    edits: &mut Vec<Command>,
    track: HostRef,
    (lfos, devices): (&[Lfo], &[Device]),
    wanted: &[PresetLfo],
    base: Base,
) {
    let emptied = lfos.iter().filter(|lfo| {
        let mut targets = lfo.targets.iter();
        let goes = |device| devices.iter().any(|own| own.id == device);
        !lfo.targets.is_empty() && targets.all(|own| device_of(own.target).is_some_and(goes))
    });
    let emptied: Vec<_> = emptied.map(|lfo| lfo.id).collect();
    let left = lfos.len() - emptied.len();
    let gone = emptied.into_iter().map(|id| Command::LfoRemove {
        track,
        lfo: id.into(),
    });
    edits.extend(gone);
    for (position, own) in (left + 1..).zip(wanted) {
        let lfo = LfoRef::Position(position);
        edits.extend([
            Command::LfoAdd {
                track,
                shape: own.shape,
                rate: own.rate,
            },
            Command::LfoSetStart {
                track,
                lfo,
                start: own.start,
            },
            Command::LfoSetPhase {
                track,
                lfo,
                phase: own.phase,
            },
            Command::LfoSetSeed {
                track,
                lfo,
                seed: own.seed,
            },
        ]);
        edits.extend(own.targets.iter().map(|pull| Command::LfoSetDepth {
            track,
            lfo,
            target: EnvelopeTargetRef::DeviceParam {
                device: base.devices.saturating_add(pull.device).into(),
                param: pull.param,
            },
            depth: pull.depth,
        }));
    }
}

fn remove(track: HostRef, id: DeviceId) -> Command {
    Command::DeviceRemove {
        track,
        device: DeviceRef::Id { id },
    }
}

/// `position` に挿して、設定する。
fn insert(
    edits: &mut Vec<Command>,
    track: HostRef,
    (position, into): (usize, Option<ChainPlace>),
    wanted: &PresetDevice,
) {
    let kind = wanted.settings.kind();
    edits.push(Command::DeviceInsert {
        track,
        position,
        kind,
        chain: into,
    });
    let fresh = DeviceSettings::default_of(kind);
    edits.extend(set(track, position.into(), &fresh, &wanted.settings));
    if wanted.bypassed {
        edits.push(Command::DeviceSetBypass {
            track,
            device: position.into(),
            bypassed: true,
        });
    }
}

/// `now` を `wanted` にする。違うものだけ。
fn set<'a>(
    track: HostRef,
    device: DeviceRef,
    now: &'a DeviceSettings,
    wanted: &'a DeviceSettings,
) -> impl Iterator<Item = Command> + 'a {
    let params = wanted.kind().params().iter();
    params.filter_map(move |param| {
        let value = wanted
            .get(*param)
            .filter(|_| now.get(*param) != wanted.get(*param))?;
        Some(Command::DeviceSetParam {
            track,
            device: device.into(),
            param: *param,
            value,
        })
    })
}

/// プリセットの音を、プロジェクトのアセットにするところ。
struct Shelf<'a> {
    project: &'a Project,
    sounds: &'a [AssetSource],
    /// 足したものと、その番号。
    added: Vec<(Identity, AssetRef)>,
}

impl Shelf<'_> {
    /// `wanted` のアセット。同じ中身がもうあれば、それを使う (同じ音の項目を増やさない)。
    fn asset(&mut self, edits: &mut Vec<Command>, wanted: &AssetSource) -> AssetRef {
        let mut assets = self.project.assets.iter();
        if let Some(there) = assets.find(|own| own.source.content == wanted.content) {
            return there.id.into();
        }
        if let Some((_, there)) = self.added.iter().find(|(own, _)| *own == wanted.content) {
            return *there;
        }
        let source = self.sounds.iter();
        let mut source = source.filter(|own| own.content == wanted.content);
        edits.push(Command::AssetAdd {
            source: Box::new(source.next().unwrap_or(wanted).clone()),
        });
        let asset = (self.project.assets.len() + self.added.len() + 1).into();
        self.added.push((wanted.content, asset));
        asset
    }
}

/// トラックの音源 `own` を、`wanted` の設定にする。
fn tune(
    project: &Project,
    host: HostRef,
    own: &Device,
    wanted: &PresetDevice,
    sounds: &[AssetSource],
) -> Vec<Command> {
    let Host::Track(track) = host else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    let mut shelf = Shelf {
        project,
        sounds,
        added: Vec::new(),
    };
    let mut now = own.settings;
    // パッドは、音源の一部。音源を替えるより先に消す: 見えていたものか、隠れていたものかは、このときの音源で決まる。
    let there = pads(project, host);
    let same = same_pads(project, there, &wanted.pads);
    if !same && !there.is_empty() {
        edits.push(Command::PadsClear { track });
    }
    if let Some(sound) = &wanted.sound {
        let asset = shelf.asset(&mut edits, sound);
        if now.asset(AssetSlot::Sample).map(AssetRef::from) != Some(asset) {
            edits.push(Command::TrackSetSample { track, asset });
            // サンプルを選ぶと、サンプラーになる。
            let _ = now.set(
                ParamId::Instrument,
                ParamValue::Instrument(Instrument::Sampler),
            );
        }
    } else if now.asset(AssetSlot::Sample).is_some() {
        edits.push(Command::TrackClearSample { track });
    }
    // 音声ファイルの表を選んでいないプリセットは、トラックが覚えているファイルに触らない (鳴らない)。
    let there = now.asset(AssetSlot::Table).map(AssetRef::from);
    if let Some(table) = &wanted.table {
        let asset = shelf.asset(&mut edits, table);
        if there != Some(asset) {
            edits.push(Command::TrackSetTable { track, asset });
            // 選ぶと、その表を読むウェーブテーブルになる。
            let _ = now.set(ParamId::Instrument, Instrument::Wavetable.into());
            let _ = now.set(ParamId::WtTable, WaveTable::Own.into());
        }
    } else if wanted.plays_own_table() && there.is_some() {
        edits.push(Command::TrackClearTable { track });
    }
    edits.extend(set(host, own.id.into(), &now, &wanted.settings));
    if !same {
        // 表は並んでいるので、足したパッドは、いつも末尾に入る。
        for (number, pad) in (1..).zip(&wanted.pads) {
            let sound = pad.sound.as_ref();
            let asset = sound.map(|sound| shelf.asset(&mut edits, sound));
            fill(&mut edits, track, number, &pad.plan, asset);
        }
    }
    edits
}

/// プロジェクトのパッド `there` は、もう `wanted` と同じか。
fn same_pads(project: &Project, there: &[Pad], wanted: &[PresetPad]) -> bool {
    let content = |pad: &Pad| {
        let mut assets = project.assets.iter();
        let own = assets.find(|own| Some(own.id) == pad.sample);
        own.map(|own| own.source.content)
    };
    let same = |(own, wanted): (&Pad, &PresetPad)| {
        PadPlan::of(own) == wanted.plan
            && content(own) == wanted.sound.as_ref().map(|sound| sound.content)
    };
    there.len() == wanted.len() && there.iter().zip(wanted).all(same)
}

/// `number` 番めになるパッドを足して、設定する。
fn fill(
    edits: &mut Vec<Command>,
    track: TrackRef,
    number: usize,
    wanted: &PadPlan,
    asset: Option<AssetRef>,
) {
    let (low, high) = wanted.strengths();
    edits.push(Command::PadAdd {
        track,
        note: wanted.note(),
        asset,
        low: Some(low),
        high: Some(high),
        name: Some(wanted.name().to_owned()),
    });
    let fresh = PadPlan::new(String::new(), wanted.note(), (low, high));
    edits.extend(Pad::params().filter_map(|param| {
        let value = wanted
            .get(param)
            .filter(|_| fresh.get(param) != wanted.get(param))?;
        Some(Command::DeviceSetParam {
            track: track.into(),
            device: ParamHome::Pad { pad: number.into() },
            param,
            value,
        })
    }));
}

/// 編集の並びの中の、どこで断られたかを除いた理由。
pub(crate) fn plainly(error: CommandError) -> CommandError {
    match error {
        CommandError::InBatch { source, .. } => *source,
        other => other,
    }
}

impl From<LibraryError> for Error {
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::File(error) => Self::File(error),
            LibraryError::Cancelled => Self::Cancelled {
                why: Stopped::Asked,
            },
            other => Self::Library(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::strategies::RackSeed;
    use aoto_core::Session;

    use super::*;

    /// ラックを組み立てる途中のどこで断られても、何も変わらない。
    #[test]
    fn a_load_refused_at_any_step_changes_nothing() {
        let mut session = Session::demo();
        let seed = RackSeed::of(0, 0, &[0, 2, 1]).turned(&[2, 0]);
        seed.place(&mut session).expect("rack");
        let rack = RackRef::Position(1);
        for (part, rack) in [(Part::Chain, None), (Part::Rack(rack), Some(rack))] {
            let (preset, _) = snapshot(session.project(), 1.into(), part).expect("a preset");
            let spot =
                Spot::find(session.project(), 1.into(), None, (None, rack), None).expect("a spot");
            let edits = edits(session.project(), &spot, &preset, &[]).expect("edits");
            let grouped = |own: &Command| matches!(own, Command::RackGroup { .. });
            assert!(edits.iter().any(grouped));
            let turned = edits
                .iter()
                .filter(|own| matches!(own, Command::MacroSet { .. }));
            assert_eq!(turned.count(), 2);
            for step in 0..=edits.len() {
                let mut broken = edits.clone();
                broken.insert(step, remove(1.into(), spot.chain[0].id));
                let mut tried = session.clone();
                let error = tried
                    .transact(&broken, None, None)
                    .expect_err("the instrument stays");
                assert!(matches!(error, CommandError::InBatch { .. }), "{error}");
                assert_eq!(tried.project(), session.project(), "step {step}");
                assert_eq!(tried.undo_depth(), session.undo_depth());
            }
            session
                .clone()
                .transact(&edits, None, None)
                .expect("the whole load");
        }
    }
}
