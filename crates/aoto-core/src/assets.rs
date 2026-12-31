//! プロジェクトが使う音声ファイル (アセット) の表。持つのは参照だけで、音のデータは持たない。
//!
//! アセット 1 つは、中身の指紋 ([`Identity`]) で、どのファイルかを言う。ファイルの名前は**中身から決まり**
//! ([`Asset::file_name`]: `<SHA-256>.wav`)、プロジェクトには書かれない。だから、プロジェクトファイルに何が書いてあっても、
//! アセットのフォルダの外は指せない (`../`、絶対パス、大文字と小文字だけが違う名前を、書く場所がない)。
//! 同じ中身は同じ名前、違う中身は違う名前なので、別の場所へ保存しても、名前がぶつからない。
//!
//! ファイルを読んで指紋と形式を調べ、フォルダに写すのは `aoto-file`。ここへは、済んだ結果だけがコマンドで届く。

use serde::{Deserialize, Serialize};

use crate::change::Change;
use crate::command::CommandError;
use crate::ids::{AssetId, DeviceId, Host, TrackId};
use crate::time::{MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};
use crate::value_error::ValueError;
use crate::{Identity, Location, Project};

/// アセット 1 つの大きさの上限 (バイト)。1 GiB。
pub const MAX_ASSET_BYTES: u64 = 1024 * 1024 * 1024;
/// アセットのチャンネル数の上限。
pub const MAX_ASSET_CHANNELS: u16 = 2;
/// プロジェクト 1 つのアセットの数の上限。
pub const MAX_ASSETS: usize = 1024;
/// アセットの名前の長さの上限 (バイト)。
pub const MAX_ASSET_NAME_BYTES: usize = 255;

/// アセットの中身: どのファイルか (指紋) と、取り込んだときに 1 度だけ調べたこと。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[serde(deny_unknown_fields)]
pub struct AssetSource {
    /// もとのファイルの名前 (表示のためだけのもの)
    pub name: String,
    /// 中身の指紋 (sha256:<16 進 64 桁>:<バイト数>)
    pub content: Identity,
    /// チャンネル数
    pub channels: u16,
    /// サンプルレート (Hz)
    pub sample_rate: u32,
    /// 長さ (フレーム)
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
}

/// 場所の一覧から、型と [`AssetSlot::ALL`] を作る。
macro_rules! asset_slots {
    ($($(#[$doc:meta])* $slot:ident,)*) => {
        /// デバイスの設定の中の、アセットを指す場所。足したら、使われているものを数えるところ ([`asset_uses`])・履歴・比べるところは、
        /// [`Self::ALL`] を見ているので、そのままでよい。変更の作り方だけは、[`Self::change`] を書くまで、コンパイルが通らない。
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum AssetSlot {
            $($(#[$doc])* $slot,)*
        }

        impl AssetSlot {
            pub const ALL: [Self; [$(stringify!($slot)),*].len()] = [$(Self::$slot),*];
        }
    };
}

asset_slots! {
    /// サンプラーの音。
    Sample,
    /// ウェーブテーブルの表にする音。長さが合うものだけ ([`AssetSource::cycles`])。
    Table,
}

impl AssetSlot {
    /// 文の中での呼び方。
    pub(crate) const fn called(self) -> &'static str {
        match self {
            Self::Sample => "sample",
            Self::Table => "wavetable",
        }
    }

    /// `source` を、この場所に置けるか。
    pub(crate) fn takes(self, source: &AssetSource) -> Result<(), ValueError> {
        match self {
            Self::Sample => Ok(()),
            Self::Table => source.cycles().map(drop),
        }
    }

    /// デバイス `device_id` のこの場所を、`before` から `after` に書き換える変更。
    pub(crate) const fn change(
        self,
        (track_id, device_id): (Host<TrackId>, DeviceId),
        before: Option<AssetId>,
        after: Option<AssetId>,
    ) -> Change {
        match self {
            Self::Sample => Change::Sample {
                track_id,
                device_id,
                before,
                after,
            },
            Self::Table => Change::Table {
                track_id,
                device_id,
                before,
                after,
            },
        }
    }
}

/// 鳴らすのに要るアセットと、その使い方。同じアセットでも、音としてと表としてでは、読み込むものが違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// 音のまま (サンプラー、パッド、オーディオクリップ)。
    Sound(AssetId),
    /// ウェーブテーブルの表として。
    Table(AssetId),
}

impl Need {
    #[must_use]
    pub const fn asset(self) -> AssetId {
        match self {
            Self::Sound(asset) | Self::Table(asset) => asset,
        }
    }
}

/// プロジェクトのアセット 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Asset {
    pub id: AssetId,
    pub source: AssetSource,
}

/// 中身が `content` のアセットの、アセットのフォルダの中での名前。
#[must_use]
pub fn asset_file_name(content: &Identity) -> String {
    format!("{}.wav", content.sha256())
}

impl Asset {
    /// アセットのフォルダの中での、ファイルの名前。中身だけから決まる。
    #[must_use]
    pub fn file_name(&self) -> String {
        asset_file_name(&self.source.content)
    }
}

impl AssetSource {
    /// 値が範囲の中にあるか。コマンドも、ファイルの検査も、これを通る。
    ///
    /// # Errors
    ///
    /// 名前が空か長すぎるとき、大きさ・チャンネル数・レート・長さが範囲の外のとき。
    pub fn check(&self) -> Result<(), CommandError> {
        let Self {
            name,
            content,
            channels,
            sample_rate,
            frames,
        } = self;
        let bytes = content.bytes();
        let invalid = |why: ValueError| Err(why.into());
        if name.is_empty() || name.len() > MAX_ASSET_NAME_BYTES {
            return invalid(ValueError::AssetName);
        }
        if !(1..=MAX_ASSET_BYTES).contains(&bytes) {
            return invalid(ValueError::AssetBytes { found: bytes });
        }
        if !(1..=MAX_ASSET_CHANNELS).contains(channels) {
            return invalid(ValueError::AssetChannels { found: *channels });
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(sample_rate) {
            return invalid(ValueError::AssetRate {
                found: *sample_rate,
            });
        }
        // いちばん小さい形式 (16 bit) でも 1 サンプル 2 バイト。ファイルに入りきらない長さは、嘘。
        let least = frames.saturating_mul(u64::from(*channels) * 2);
        if *frames == 0 || least > bytes {
            return invalid(ValueError::AssetFrames {
                bytes,
                frames: *frames,
                channels: *channels,
            });
        }
        Ok(())
    }
}

/// ウェーブテーブルの 1 周期の長さ (フレーム)。ほかのシンセの書くファイルも、これ。
pub const TABLE_CYCLE_FRAMES: u64 = 2_048;
/// 1 つの表に入る周期の数の上限。
pub const MAX_TABLE_CYCLES: u64 = 256;
/// ファイル全体で 1 周期とみなす、短いファイルの長さの下限 (フレーム)。
pub const SHORTEST_TABLE_FRAMES: u64 = 16;

impl AssetSource {
    /// ウェーブテーブルにしたときの、周期の数。長さだけで決まるので、読まずに分かる: [`TABLE_CYCLE_FRAMES`] の倍数なら、その数。それより
    /// 短ければ、全体で 1 つ。
    ///
    /// # Errors
    ///
    /// どちらでもないとき。
    pub fn cycles(&self) -> Result<u64, ValueError> {
        let found = self.frames;
        let whole = found / TABLE_CYCLE_FRAMES;
        if (SHORTEST_TABLE_FRAMES..TABLE_CYCLE_FRAMES).contains(&found) {
            return Ok(1);
        }
        if found.is_multiple_of(TABLE_CYCLE_FRAMES) && (1..=MAX_TABLE_CYCLES).contains(&whole) {
            return Ok(whole);
        }
        let near = |cycles: u64| cycles * TABLE_CYCLE_FRAMES;
        let (below, above) = if whole == 0 {
            (None, Some(SHORTEST_TABLE_FRAMES))
        } else if whole >= MAX_TABLE_CYCLES {
            (Some(near(MAX_TABLE_CYCLES)), None)
        } else {
            (Some(near(whole)), Some(near(whole + 1)))
        };
        Err(ValueError::TableFrames {
            found,
            below,
            above,
        })
    }
}

/// アセット `id` を表にしているデバイスがあれば、`source` が表になるか。アセットの中身を替える前に確かめる。
pub(crate) fn check_still_a_table(
    project: &Project,
    id: AssetId,
    source: &AssetSource,
) -> Result<(), ValueError> {
    let mut devices = project.chains().flat_map(|(_, chain)| chain);
    if devices.any(|own| own.settings.asset(AssetSlot::Table) == Some(id)) {
        source.cycles()?;
    }
    Ok(())
}

pub(crate) fn check_asset_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_ASSETS {
        return Err(ValueError::TooManyAssets.into());
    }
    Ok(())
}

/// プロジェクトの中で、アセットを使っている場所すべて。
///
/// **アセットを参照する項目を足したら、ここに足す** (デバイスの設定の中なら [`AssetSlot`] に足すだけ)。消してよいか ([`check_unused`]) も、
/// ないアセットを指していないか ([`Project::validate`]) も、これだけを見る。いまは、サンプラーのサンプル
/// とドラムのパッド (ほかの音源を選んでいて、覚えているだけのものも、使っていると数える: 音源を戻したら、また鳴る) と、スロットと曲のオーディオクリップ。
pub(crate) fn asset_uses(project: &Project) -> Vec<(AssetId, Location)> {
    let devices = project.chains().flat_map(|(track, chain)| {
        let devices = (1..).zip(chain);
        devices.map(move |(device, found)| (found, Location::Device { track, device }))
    });
    let devices =
        devices.flat_map(|(device, here)| device.settings.assets().map(move |(_, id)| (id, here)));
    let pads = (1..).zip(&project.tracks).flat_map(|(track, found)| {
        let pads = (1..).zip(&found.pads);
        pads.filter_map(move |(pad, own)| Some((own.sample?, Location::Pad { track, pad })))
    });
    let tracks = (1..).zip(&project.tracks);
    let clips = tracks.flat_map(|(track, found)| {
        let slots = (1..).zip(&found.clips);
        let slots = slots.filter_map(move |(scene, slot)| {
            Some((slot.as_ref()?, Location::Slot { track, scene }))
        });
        let song = (1..).zip(&found.song);
        slots.chain(
            song.map(move |(placement, own)| (&own.clip, Location::Placement { track, placement })),
        )
    });
    let clips = clips.filter_map(|(clip, here)| Some((clip.audio()?.asset, here)));
    devices.chain(pads).chain(clips).collect()
}

/// `asset` がどこからも使われていないか。
pub(crate) fn check_unused(
    asset: AssetId,
    uses: &[(AssetId, Location)],
) -> Result<(), CommandError> {
    match uses.iter().find(|(used, _)| *used == asset) {
        Some((_, by)) => Err(CommandError::AssetInUse { asset, by: *by }),
        None => Ok(()),
    }
}

/// `uses` が指すアセットは、どれも `assets` にあるか。なければ、その場所と ID。
pub(crate) fn dangling(
    assets: &[Asset],
    uses: &[(AssetId, Location)],
) -> Option<(AssetId, Location)> {
    let known = |id: AssetId| assets.iter().any(|asset| asset.id == id);
    uses.iter().copied().find(|(id, _)| !known(*id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{Direction, Places};
    use crate::devices::{DeviceKind, DeviceSettings};
    use crate::ids::Raw;

    fn source() -> AssetSource {
        AssetSource {
            name: "kick.wav".to_owned(),
            content: Identity::from_digest(48, [7; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames: 2,
        }
    }

    #[test]
    fn an_asset_in_use_cannot_be_removed_and_a_use_needs_its_asset() {
        let (busy, free) = (AssetId::from_raw(3), AssetId::from_raw(4));
        let uses = [(busy, Location::Track(2))];
        assert_eq!(
            check_unused(busy, &uses),
            Err(CommandError::AssetInUse {
                asset: busy,
                by: Location::Track(2)
            })
        );
        assert_eq!(check_unused(free, &uses), Ok(()));
        let asset = |id| Asset {
            id,
            source: source(),
        };
        assert_eq!(dangling(&[asset(busy)], &uses), None);
        assert_eq!(dangling(&[asset(free)], &uses), Some(uses[0]));
    }

    /// どの場所も、ちょうど 1 種類のデバイスが持ち、入れたアセットは、使われていると数えられ、比べても違う。
    #[test]
    fn an_asset_in_any_slot_of_a_device_is_in_use() {
        let id = AssetId::from_raw(900);
        for slot in AssetSlot::ALL {
            let holds =
                |kind: &DeviceKind| DeviceSettings::default_of(*kind).asset_mut(slot).is_some();
            assert_eq!(
                DeviceKind::ALL.iter().filter(|kind| holds(kind)).count(),
                1,
                "{slot:?}"
            );
            let mut project = Project::demo();
            let mut devices = project
                .tracks
                .iter_mut()
                .flat_map(|track| &mut track.devices);
            let device = devices
                .find(|own| holds(&own.settings.kind()))
                .expect("a device");
            let before = device.settings;
            *device.settings.asset_mut(slot).expect("the slot") = Some(id);
            assert_ne!(device.settings, before, "{slot:?}");
            assert_eq!(device.settings.asset(slot), Some(id));
            assert_eq!(device.settings.assets().collect::<Vec<_>>(), [(slot, id)]);
            assert!(
                asset_uses(&project).iter().any(|(used, _)| *used == id),
                "{slot:?}"
            );
        }
    }

    /// 戻すトラックが、もうないアセットを指していれば、断って、何も変えない (壊れた履歴のファイルだけで起きる)。
    #[test]
    fn a_track_does_not_come_back_with_an_asset_that_is_gone() {
        for slot in AssetSlot::ALL {
            let mut project = Project::demo();
            let mut value = project.tracks.remove(0);
            let before = project.clone();
            let mut slots = value.devices.iter_mut();
            let place = slots.find_map(|own| own.settings.asset_mut(slot));
            *place.expect("the slot") = Some(AssetId::from_raw(900));
            let back = Change::TrackAdded {
                track: 1,
                value: Box::new(value),
            };
            let done = back.apply(&mut project, &mut Places::default(), Direction::Forward);
            assert!(done.is_err(), "{slot:?}");
            assert_eq!(project, before, "{slot:?}");
        }
    }

    #[test]
    fn the_file_name_comes_from_the_content_alone() {
        let named = |name: &str| Asset {
            id: AssetId::from_raw(1),
            source: AssetSource {
                name: name.to_owned(),
                ..source()
            },
        };
        let plain = named("kick.wav").file_name();
        assert_eq!(plain, format!("{}.wav", "07".repeat(32)));
        for hostile in ["../../kick.wav", "/etc/passwd", "KICK.WAV"] {
            assert_eq!(named(hostile).file_name(), plain);
        }
    }

    #[test]
    fn every_fact_has_a_range() {
        source().check().expect("ok");
        let wrong = |change: fn(&mut AssetSource)| {
            let mut source = source();
            change(&mut source);
            assert!(source.check().is_err(), "{source:?}");
        };
        wrong(|s| s.name = String::new());
        wrong(|s| s.name = "x".repeat(MAX_ASSET_NAME_BYTES + 1));
        wrong(|s| s.content = Identity::from_digest(0, [7; 32]));
        wrong(|s| s.content = Identity::from_digest(MAX_ASSET_BYTES + 1, [7; 32]));
        wrong(|s| s.channels = 0);
        wrong(|s| s.channels = MAX_ASSET_CHANNELS + 1);
        wrong(|s| s.sample_rate = MIN_SAMPLE_RATE_HZ - 1);
        wrong(|s| s.sample_rate = MAX_SAMPLE_RATE_HZ + 1);
        wrong(|s| s.frames = 0);
        wrong(|s| s.frames = 25);
        wrong(|s| s.frames = u64::MAX);
    }
}
