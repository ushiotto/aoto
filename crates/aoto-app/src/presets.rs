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
//! 音源は抜き挿しできない (トラックにいつも 1 つある) ので、設定だけを変える。だから、音源への割り当ては残る。

use std::path::PathBuf;

use aoto_core::{
    AssetId, AssetSource, ChainError, ChainPart, Command, CommandError, Device, DeviceId,
    DeviceRef, DeviceSettings, Host, HostRef, Instrument, ParamId, ParamValue, Project, TrackId,
    TrackRef, TrackRole,
};
use aoto_file::assets::{Placed, Task};
use aoto_file::library::{
    Entry, Library, LibraryError, LibraryHome, PresetName, Seen, Sighting, SoundUse as Use,
};
use aoto_file::presets::{Preset, PresetDevice, PresetError};
use aoto_file::Verdict;
use aoto_ipc::{
    LeftSound, PresetDone, PresetEntry, PresetHost, PresetMisfit, PresetReport, PresetSeen,
    PresetState, SoundDepth, SoundUse,
};

use crate::jobs::{AssetsOf, Disk, Stopped};
use crate::Error;

/// プリセットを当てられない理由。何も変えていない。
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Misfit {
    #[error("it has an instrument, and only an instrument track has a place for one")]
    NoInstrumentHere,
    #[error("it is a chain without an instrument, and this track needs one: load it on an audio track, a return, a group or the master")]
    NeedsInstrument,
    #[error(
        "a chain preset replaces the whole chain, so it takes no position and no device to replace"
    )]
    WholeChain,
    #[error("give either a position or the device to replace, not both")]
    TwoPlaces,
    #[error("an instrument preset sets the instrument that the track has: it takes no position, and replaces no other device")]
    InstrumentIsFixed,
    #[error("it goes to another part of the chain (note devices come before the instrument, effects after it), so it cannot take the place of that device")]
    OtherPart,
    #[error(transparent)]
    Refused(CommandError),
}

/// ライブラリへの仕事。
pub(crate) enum Act {
    List,
    Save {
        name: PresetName,
        preset: Box<Preset>,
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
                overwrite,
                from,
            } => {
                let from = from.map(AssetsOf::find).transpose()?;
                library.save(task, &name, &preset, overwrite.as_ref(), from.as_ref())?;
                PresetDone::Saved {
                    name: name.as_str().to_owned(),
                    key_left_out: key_left_out(&preset),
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
                    left_sound: deleted.left_sound.map(|left| LeftSound {
                        file: left.file,
                        bytes: left.bytes,
                        state: match left.state {
                            Use::Unused => SoundUse::Unused,
                            Use::Unknown => SoundUse::Unknown,
                        },
                    }),
                }
            }
        };
        Ok(done(&library, what))
    }
}

/// ライブラリから読んだ、当てるばかりのプリセット。
pub(crate) struct PresetReady {
    pub(crate) preset: Preset,
    /// 要る音。プロジェクトのフォルダに、もう置いてある。参照を足さずに手放せば、取り下げられる。
    pub(crate) sound: Option<(AssetSource, Placed<Disk>)>,
    /// ライブラリのフォルダ。
    pub(crate) folder: String,
}

/// プリセット `name` を読み、要る音を `folder` (プロジェクトのアセットのフォルダ) に置く。
pub(crate) fn fetch(
    home: &LibraryHome,
    name: &str,
    folder: AssetsOf,
    task: Task<'_, Disk>,
) -> Result<PresetReady, Error> {
    let library = home.library()?;
    let preset = library.read(name)?;
    let sound = match preset.sound() {
        Some(sound) => {
            let folder = folder.find()?;
            let (source, ready) = library.lend(task, sound, &folder)?;
            Some((source, ready.place(&folder)?))
        }
        None => None,
    };
    Ok(PresetReady {
        preset,
        sound,
        folder: shown(&library),
    })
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

fn entry(entry: Entry) -> PresetEntry {
    let (state, problem) = match &entry.preset {
        Ok(_) => match entry.sound {
            None
            | Some(Sighting::Length { right: true } | Sighting::Read(Verdict::RightContent)) => {
                (PresetState::Ready, None)
            }
            Some(Sighting::Missing) => (
                PresetState::SoundMissing,
                Some("its sound is not in the library".to_owned()),
            ),
            Some(Sighting::Unreadable) => (
                PresetState::SoundUnreadable,
                Some(
                    "what the library has in the place of its sound cannot be opened as a file"
                        .to_owned(),
                ),
            ),
            Some(Sighting::Length { right: false }) => (
                PresetState::SoundDamaged,
                Some(
                    "the file of its sound in the library does not have the right length"
                        .to_owned(),
                ),
            ),
            Some(Sighting::Read(Verdict::BadHeader)) => (
                PresetState::SoundDamaged,
                Some(
                    "the header of its sound in the library could not be used when it was last loaded (the rest was not read)"
                        .to_owned(),
                ),
            ),
            Some(Sighting::Read(Verdict::WrongContent)) => (
                PresetState::SoundDamaged,
                Some(
                    "the content of its sound in the library was wrong when it was last loaded"
                        .to_owned(),
                ),
            ),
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
        chain: matches!(preset, Some(Preset::Chain(_))),
        devices: devices.iter().map(|own| own.settings.kind()).collect(),
        sound: (preset.as_ref().and_then(Preset::sound)).map(|sound| sound.name.clone()),
        sound_checked: match entry.sound {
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

/// `preset` を、音源のある (`plays`) チェーンに当てられない理由。`replaces` は、置き換えるデバイスの部分。
/// 中身だけで決まるもの: 読み込み ([`edits`]) も、並べる答え ([`misfits`]) も、これに尋ねる。
fn misfit(preset: &Preset, plays: bool, replaces: Option<ChainPart>) -> Option<Misfit> {
    let own = match preset {
        Preset::Chain(_) => {
            return match (plays, preset.plays()) {
                (false, true) => Some(Misfit::NoInstrumentHere),
                (true, false) => Some(Misfit::NeedsInstrument),
                _ => replaces.map(|_| Misfit::WholeChain),
            }
        }
        Preset::Device(device) => device.settings.kind().part(),
    };
    let other = replaces.is_some_and(|part| part != own);
    match own {
        ChainPart::Instrument if !plays => Some(Misfit::NoInstrumentHere),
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
    for part in [ChainPart::Notes, ChainPart::Instrument, ChainPart::Audio] {
        if let Some(why) = fitting.and_then(|plays| misfit(preset, plays, Some(part))) {
            add(why, None, Some(part));
        }
    }
    found
}

/// クリップのエンベロープの数。
pub(crate) fn envelopes(project: &Project) -> usize {
    let clips = project.tracks.iter().flat_map(|track| &track.clips);
    clips.flatten().map(|clip| clip.envelopes.len()).sum()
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

/// チェーン `host` (か、その中の `device` 1 つ) の、いまの設定。
pub(crate) fn snapshot(
    project: &Project,
    host: HostRef,
    device: Option<DeviceRef>,
) -> Result<Preset, CommandError> {
    let (_, devices) = chain(project, host)?;
    let own = |device: &Device| {
        let sample = device.settings.sample();
        let asset = sample.and_then(|id| project.assets.iter().find(|asset| asset.id == id));
        PresetDevice::of(device, asset.map(|asset| asset.source.clone()))
    };
    Ok(match device {
        Some(device) => Preset::Device(Box::new(own(device_in(host, devices, device)?))),
        None => Preset::Chain(devices.iter().map(own).collect()),
    })
}

/// どこに当てるか。頼まれたときに決まる: 番号は、そのときのチェーンのもの。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    pub(crate) host: Host<TrackId>,
    /// 頼まれたときのチェーン。並びが変わったら ([`Spot::overtaken`])、置き換えるものの設定が変わったら
    /// ([`Spot::overwrites_an_edit`])、当てない。
    chain: Vec<Device>,
    position: Option<usize>,
    replaces: Option<DeviceId>,
}

impl Spot {
    pub(crate) fn find(
        project: &Project,
        host: HostRef,
        position: Option<usize>,
        replaces: Option<DeviceRef>,
    ) -> Result<Self, CommandError> {
        let (track, devices) = chain(project, host)?;
        let replaces = replaces.map(|device| device_in(host, devices, device));
        Ok(Self {
            host: track,
            chain: devices.to_vec(),
            position,
            replaces: replaces.transpose()?.map(|own| own.id),
        })
    }

    /// 頼まれたときと同じデバイスが、同じ順に並んでいるか。
    pub(crate) fn overtaken(&self, project: &Project) -> Option<Stopped> {
        let now = chain(project, self.host.into());
        let ids = |devices: &[Device]| devices.iter().map(|own| own.id).collect::<Vec<_>>();
        let same = now.is_ok_and(|(_, now)| ids(now) == ids(&self.chain));
        (!same).then_some(Stopped::ChainChanged)
    }

    /// `preset` を当てると、頼まれたあとの編集を消すことになるか。置き換えないデバイスの変更は、数えない。
    pub(crate) fn overwrites_an_edit(&self, project: &Project, preset: &Preset) -> bool {
        let replaced = |own: &Device| match preset {
            Preset::Chain(_) => true,
            Preset::Device(_) if preset.plays() => own.kind().part() == ChainPart::Instrument,
            Preset::Device(_) => Some(own.id) == self.replaces,
        };
        let Ok((_, now)) = chain(project, self.host.into()) else {
            return true;
        };
        let mut before = self.chain.iter().filter(|own| replaced(own));
        before.any(|own| !now.contains(own))
    }
}

/// `preset` を `spot` に当てる編集。`sound` は、プリセットの音の、プロジェクトに書く中身。変わるものがなければ空。
pub(crate) fn edits(
    project: &Project,
    spot: &Spot,
    preset: &Preset,
    sound: Option<&AssetSource>,
) -> Result<Vec<Command>, Misfit> {
    let host = HostRef::from(spot.host);
    let (_, devices) = chain(project, host).map_err(Misfit::Refused)?;
    let instrument = devices
        .iter()
        .position(|own| own.kind().part() == ChainPart::Instrument);
    let replaced = devices.iter().find(|own| Some(own.id) == spot.replaces);
    let part = replaced.map(|own| own.kind().part());
    if let Some(why) = misfit(preset, instrument.is_some(), part) {
        return Err(why);
    }
    let mut edits = Vec::new();
    match preset {
        Preset::Chain(wanted) => {
            if spot.position.is_some() {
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
                    edits.extend(own.map_or_default(|own| tune(project, host, own, device, sound)));
                } else {
                    insert(&mut edits, host, position, device);
                }
            }
        }
        Preset::Device(device) if device.settings.kind().part() == ChainPart::Instrument => {
            let own = instrument.and_then(|index| devices.get(index));
            let own = own.ok_or(Misfit::NoInstrumentHere)?;
            if spot.position.is_some() {
                return Err(Misfit::InstrumentIsFixed);
            }
            edits = tune(project, host, own, device, sound);
        }
        Preset::Device(device) => {
            let position = match (spot.position, spot.replaces) {
                (Some(_), Some(_)) => return Err(Misfit::TwoPlaces),
                (Some(position), None) => position,
                (None, Some(id)) => {
                    edits.push(remove(host, id));
                    let at = devices.iter().position(|own| own.id == id);
                    at.map_or(0, |index| index + 1)
                }
                (None, None) => match (device.settings.kind().part(), instrument) {
                    (ChainPart::Notes, Some(index)) => index + 1,
                    _ => devices.len() + 1,
                },
            };
            insert(&mut edits, host, position, device);
        }
    }
    Ok(edits)
}

fn remove(track: HostRef, id: DeviceId) -> Command {
    Command::DeviceRemove {
        track,
        device: DeviceRef::Id { id },
    }
}

/// `position` に挿して、設定する。
fn insert(edits: &mut Vec<Command>, track: HostRef, position: usize, wanted: &PresetDevice) {
    let kind = wanted.settings.kind();
    edits.push(Command::DeviceInsert {
        track,
        position,
        kind,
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
            device,
            param: *param,
            value,
        })
    })
}

/// トラックの音源 `own` を、`wanted` の設定にする。
fn tune(
    project: &Project,
    host: HostRef,
    own: &Device,
    wanted: &PresetDevice,
    sound: Option<&AssetSource>,
) -> Vec<Command> {
    let Host::Track(track) = host else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    let mut now = own.settings;
    if let Some(source) = sound {
        // 同じ音がもうあれば、それを使う (同じ音の項目を増やさない)。
        let mut assets = project.assets.iter();
        let there: Option<AssetId> = assets
            .find(|asset| asset.source.content == source.content)
            .map(|asset| asset.id);
        if there.is_none() {
            edits.push(Command::AssetAdd {
                source: Box::new(source.clone()),
            });
        }
        if there.is_none() || there != now.sample() {
            let asset = there.map_or_else(|| (project.assets.len() + 1).into(), Into::into);
            edits.push(Command::TrackSetSample { track, asset });
            // サンプルを選ぶと、サンプラーになる。
            let _ = now.set(
                ParamId::Instrument,
                ParamValue::Instrument(Instrument::Sampler),
            );
        }
    } else if now.sample().is_some() {
        edits.push(Command::TrackClearSample { track });
    }
    edits.extend(set(host, own.id.into(), &now, &wanted.settings));
    edits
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
