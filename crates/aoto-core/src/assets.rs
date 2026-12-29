//! プロジェクトが使う音声ファイル (アセット) の表。持つのは参照だけで、音のデータは持たない。
//!
//! アセット 1 つは、中身の指紋 ([`Identity`]) で、どのファイルかを言う。ファイルの名前は**中身から決まり**
//! ([`Asset::file_name`]: `<SHA-256>.wav`)、プロジェクトには書かれない。だから、プロジェクトファイルに何が書いてあっても、
//! アセットのフォルダの外は指せない (`../`、絶対パス、大文字と小文字だけが違う名前を、書く場所がない)。
//! 同じ中身は同じ名前、違う中身は違う名前なので、別の場所へ保存しても、名前がぶつからない。
//!
//! ファイルを読んで指紋と形式を調べ、フォルダに写すのは `aoto-file`。ここへは、済んだ結果だけがコマンドで届く。

use serde::{Deserialize, Serialize};

use crate::command::CommandError;
use crate::ids::AssetId;
use crate::time::{MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ};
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
        let invalid = |problem: String| Err(CommandError::InvalidValue(problem));
        if name.is_empty() || name.len() > MAX_ASSET_NAME_BYTES {
            return invalid(format!(
                "an asset name must be 1 to {MAX_ASSET_NAME_BYTES} bytes long"
            ));
        }
        if !(1..=MAX_ASSET_BYTES).contains(&bytes) {
            return invalid(format!(
                "an asset must be 1 to {MAX_ASSET_BYTES} bytes, not {bytes}"
            ));
        }
        if !(1..=MAX_ASSET_CHANNELS).contains(channels) {
            return invalid(format!(
                "an asset must have 1 to {MAX_ASSET_CHANNELS} channels, not {channels}"
            ));
        }
        if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(sample_rate) {
            return invalid(format!(
                "the sample rate of an asset must be {MIN_SAMPLE_RATE_HZ} to {MAX_SAMPLE_RATE_HZ} Hz, not {sample_rate}"
            ));
        }
        // いちばん小さい形式 (16 bit) でも 1 サンプル 2 バイト。ファイルに入りきらない長さは、嘘。
        let least = frames.saturating_mul(u64::from(*channels) * 2);
        if *frames == 0 || least > bytes {
            return invalid(format!(
                "an asset of {bytes} bytes cannot hold {frames} frames of {channels} channels"
            ));
        }
        Ok(())
    }
}

pub(crate) fn check_asset_count(count: usize) -> Result<(), CommandError> {
    if count > MAX_ASSETS {
        return Err(CommandError::InvalidValue(format!(
            "a project holds at most {MAX_ASSETS} assets"
        )));
    }
    Ok(())
}

/// プロジェクトの中で、アセットを使っている場所すべて。
///
/// **アセットを参照する項目を足したら、ここに足す。** 消してよいか ([`check_unused`]) も、
/// ないアセットを指していないか ([`Project::validate`]) も、これだけを見る。いまは、サンプラーのサンプル
/// とドラムのパッド (ほかの音源を選んでいて、覚えているだけのものも、使っていると数える: 音源を戻したら、また鳴る) と、スロットと曲のオーディオクリップ。
pub(crate) fn asset_uses(project: &Project) -> Vec<(AssetId, Location)> {
    let devices = project.chains().flat_map(|(track, chain)| {
        let devices = (1..).zip(chain);
        devices.map(move |(device, found)| (found, Location::Device { track, device }))
    });
    let samples = devices.filter_map(|(device, here)| Some((device.settings.sample()?, here)));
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
    samples.chain(pads).chain(clips).collect()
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
