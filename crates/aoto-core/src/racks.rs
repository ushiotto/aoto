//! ラック: デバイスチェーンの中の、並列に鳴るところ。
//!
//! # 平らなチェーンの、横に置く表
//!
//! デバイスの並び ([`crate::Track::devices`]) は、ラックがあっても 1 列のまま。[`Rack`] は、その中のどのデバイスが、何本めのチェーン
//! ([`RackChain`]) にいるかだけを、ID で言う。だから、デバイスの番号・線・LFO・MIDI の割り当ては、ラックを知らない。
//!
//! # 決まり
//!
//! 並びと表が合っているかを決めるのは [`check_racks`] だけ:
//!
//! 1. 中のデバイスは、鍵 ([`crate::DeviceSettings::key`]) を持たない。
//! 2. 中のデバイスは、音を加工するもの ([`ChainPart::Audio`]) だけ。
//! 3. 中のデバイスは、どれも同じ持ち主のチェーンに実在し、入っているのは 1 か所だけで、ラックの全員がチェーンの順のまま隣り合う。
//! 4. ラックには、デバイスが 1 つはある (空のチェーンはよい。空のラックは、場所が決まらない)。
//! 5. チェーンの音量は、ミキサーの音量と同じ範囲。
//! 6. 持ち主に [`MAX_RACKS_PER_HOST`] 個、ラックに [`MAX_CHAINS_PER_RACK`] 本、チェーンの名前は [`MAX_CHAIN_NAME_BYTES`] バイトまで。
//!
//! 1 から 4 に合わない表が来ると、エンジンはそのラックを 1 列で鳴らす。5 と 6 は、エンジンは見ない。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::devices::{ChainPart, Device};
use crate::ids::{DeviceId, RackChainId, RackId};
use crate::mixer::MixParam;
use crate::project::SameBits;

/// チェーンの持ち主 1 つに置けるラックの数の上限。
///
/// 値段を測ってあるのは、持ち主 1 つあたり 16 本まで ([`MAX_CHAINS_PER_RACK`] と掛けた数。`docs/architecture.md` の「並列」)。
pub const MAX_RACKS_PER_HOST: usize = 4;

/// ラック 1 つに並べられるチェーンの数の上限。
pub const MAX_CHAINS_PER_RACK: usize = 4;

/// ラックのチェーンの名前の長さの上限 (バイト)。履歴は、ラックを 1 つ変えるたびに、表の名前をすべて 2 度持つ。
pub const MAX_CHAIN_NAME_BYTES: usize = 255;

/// ラック 1 つ。入った音を、どのチェーンにも同じだけ渡し、出てきた音を足す。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Rack {
    pub id: RackId,
    /// 並列のチェーン。デバイスは、この順に、持ち主のチェーンの中で隣り合う。
    pub chains: Vec<RackChain>,
}

/// ラックの、並列のチェーン 1 本。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RackChain {
    pub id: RackChainId,
    pub name: String,
    /// チェーンを出た音の音量 (dB)。
    pub gain_db: f32,
    pub muted: bool,
    /// 入っているデバイス (通る順)。空なら、入った音がそのまま出る。
    pub devices: Vec<DeviceId>,
}

impl PartialEq for RackChain {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        let Self {
            id,
            name,
            gain_db,
            muted,
            devices,
        } = self;
        (*id, *muted) == (other.id, other.muted)
            && *name == other.name
            && gain_db.same_bits(&other.gain_db)
            && *devices == other.devices
    }
}

impl Rack {
    /// 中のデバイスすべて (持ち主のチェーンの中での順)。
    pub fn devices(&self) -> impl Iterator<Item = DeviceId> + '_ {
        self.chains
            .iter()
            .flat_map(|own| own.devices.iter().copied())
    }
}

/// ラックの表が、決まりに合わない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RackError {
    #[error("device {device} is in rack {rack}, where a compressor listens only to its own input: a device in a rack has no key")]
    Keyed { rack: RackId, device: DeviceId },
    #[error("device {device} is in rack {rack}, but only an effect can be in a rack, not an instrument or a note device")]
    NotAnEffect { rack: RackId, device: DeviceId },
    #[error(
        "rack {rack} holds device {device}, but the device chain around it has no such device"
    )]
    NoSuchDevice { rack: RackId, device: DeviceId },
    #[error("device {device} is in rack {rack} and in another place of a rack, but a device is in one place only")]
    Twice { rack: RackId, device: DeviceId },
    #[error("device {device} is not where rack {rack} has it: the devices of a rack follow each other in the device chain, in the order of its chains")]
    Apart { rack: RackId, device: DeviceId },
    #[error("rack {rack} has no device: a rack holds at least one")]
    Empty { rack: RackId },
    #[error("the gain of rack chain {chain} is out of range: it must be {}", MixParam::VolumeDb.descriptor().allowed())]
    Gain { chain: RackChainId },
    #[error("a device chain holds at most {MAX_RACKS_PER_HOST} racks")]
    TooManyRacks,
    #[error("rack {rack} has too many chains: a rack holds at most {MAX_CHAINS_PER_RACK}")]
    TooManyChains { rack: RackId },
    #[error("the name of rack chain {chain} is too long: it can be at most {MAX_CHAIN_NAME_BYTES} bytes")]
    LongName { chain: RackChainId },
}

/// チェーン `devices` の横の表 `racks` が、決まり (モジュールの先頭) どおりか。**決まりを書くのは、ここだけ。**
///
/// ファイルから来た表は、いくらでも大きいことがある。数を先に見て、同じデバイスは 2 度見ないので、仕事はチェーンの長さで決まる。
///
/// # Errors
///
/// 決まりに反するとき。最初に見つけた 1 つ。
pub fn check_racks(devices: &[Device], racks: &[Rack]) -> Result<(), RackError> {
    if racks.len() > MAX_RACKS_PER_HOST {
        return Err(RackError::TooManyRacks);
    }
    let mut taken = BTreeSet::new();
    for rack in racks {
        check_chains(rack)?;
        let mut next = None;
        for id in rack.devices() {
            let (rack, device) = (rack.id, id);
            if !taken.insert(id) {
                return Err(RackError::Twice { rack, device });
            }
            let at = devices.iter().position(|own| own.id == id);
            let (at, own) = at
                .and_then(|at| Some((at, devices.get(at)?)))
                .ok_or(RackError::NoSuchDevice { rack, device })?;
            if own.kind().part() != ChainPart::Audio {
                return Err(RackError::NotAnEffect { rack, device });
            }
            if own.settings.key().is_some() {
                return Err(RackError::Keyed { rack, device });
            }
            if next.is_some_and(|next| next != at) {
                return Err(RackError::Apart { rack, device });
            }
            next = Some(at + 1);
        }
        if next.is_none() {
            return Err(RackError::Empty { rack: rack.id });
        }
    }
    Ok(())
}

/// ラック 1 つの、デバイスを見なくても分かること: チェーンの数、音量、名前。
fn check_chains(rack: &Rack) -> Result<(), RackError> {
    if rack.chains.len() > MAX_CHAINS_PER_RACK {
        return Err(RackError::TooManyChains { rack: rack.id });
    }
    for own in &rack.chains {
        let chain = own.id;
        if MixParam::VolumeDb.check(own.gain_db).is_err() {
            return Err(RackError::Gain { chain });
        }
        if own.name.len() > MAX_CHAIN_NAME_BYTES {
            return Err(RackError::LongName { chain });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Raw, TrackId};
    use crate::{DeviceKind, DeviceSettings};

    /// ID が 1 から並ぶチェーン: アルペジエーター、音源、エフェクト 5 つ (3 から 7。5 はコンプレッサー)。
    fn chain() -> Vec<Device> {
        let kinds = [
            DeviceKind::Arpeggiator,
            DeviceKind::Instrument,
            DeviceKind::Eq,
            DeviceKind::Saturator,
            DeviceKind::Compressor,
            DeviceKind::Reverb,
            DeviceKind::Gain,
        ];
        let own = (1..).zip(kinds);
        own.map(|(id, kind)| Device::new(DeviceId::from_raw(id), kind))
            .collect()
    }

    /// ID が `id` のラック。チェーンの ID は、その 10 倍から。
    fn rack(id: u64, chains: &[&[u64]]) -> Rack {
        let own = (id * 10..).zip(chains);
        Rack {
            id: RackId::from_raw(id),
            chains: own
                .map(|(id, devices)| RackChain {
                    id: RackChainId::from_raw(id),
                    name: String::new(),
                    gain_db: 0.0,
                    muted: false,
                    devices: devices.iter().map(|id| DeviceId::from_raw(*id)).collect(),
                })
                .collect(),
        }
    }

    fn at(rack: u64, device: u64) -> (RackId, DeviceId) {
        (RackId::from_raw(rack), DeviceId::from_raw(device))
    }

    fn check(racks: &[Rack]) -> Result<(), RackError> {
        check_racks(&chain(), racks)
    }

    #[test]
    fn a_table_that_follows_the_chain_is_accepted() {
        assert_eq!(check(&[]), Ok(()));
        assert_eq!(check(&[rack(20, &[&[3, 4, 5, 6, 7]])]), Ok(()));
        assert_eq!(check(&[rack(20, &[&[], &[4], &[], &[5, 6]])]), Ok(()));
        // 隣り合う 2 つのラック。表の順は、並びの順でなくてよい。
        let two = [rack(20, &[&[5], &[6]]), rack(21, &[&[3, 4]])];
        assert_eq!(check(&two), Ok(()));
    }

    #[test]
    fn a_device_with_a_key_is_refused() {
        let mut devices = chain();
        let DeviceSettings::Compressor { key, .. } = &mut devices[4].settings else {
            panic!("a compressor");
        };
        *key = Some(TrackId::from_raw(1));
        let (rack_id, device) = at(20, 5);
        assert_eq!(
            check_racks(&devices, &[rack(20, &[&[4, 5]])]),
            Err(RackError::Keyed {
                rack: rack_id,
                device
            })
        );
        assert_eq!(check_racks(&devices, &[rack(20, &[&[3, 4]])]), Ok(()));
    }

    #[test]
    fn only_effects_are_in_a_rack() {
        for (racks, found) in [(rack(20, &[&[1]]), 1), (rack(20, &[&[2, 3]]), 2)] {
            let (rack, device) = at(20, found);
            assert_eq!(
                check(&[racks]),
                Err(RackError::NotAnEffect { rack, device })
            );
        }
    }

    #[test]
    fn the_devices_follow_each_other_and_are_in_one_place_only() {
        let apart = |device| {
            let (rack, device) = at(20, device);
            Err(RackError::Apart { rack, device })
        };
        assert_eq!(check(&[rack(20, &[&[3], &[5]])]), apart(5), "隙間");
        assert_eq!(check(&[rack(20, &[&[4, 3]])]), apart(3), "違う順");
        assert_eq!(check(&[rack(20, &[&[5], &[4]])]), apart(4), "チェーンの順");
        let (rack_id, device) = at(20, 99);
        assert_eq!(
            check(&[rack(20, &[&[3, 99]])]),
            Err(RackError::NoSuchDevice {
                rack: rack_id,
                device
            })
        );
        let twice = |rack, device| {
            let (rack, device) = at(rack, device);
            Err(RackError::Twice { rack, device })
        };
        assert_eq!(check(&[rack(20, &[&[3], &[3]])]), twice(20, 3));
        // 入れ子も、ID で書けば同じこと: 1 つのデバイスが 2 つのラックにいる。
        let nested = [rack(20, &[&[3, 4, 5]]), rack(21, &[&[4]])];
        assert_eq!(check(&nested), twice(21, 4));
    }

    #[test]
    fn a_rack_without_a_device_is_refused() {
        let empty = Err(RackError::Empty {
            rack: RackId::from_raw(20),
        });
        assert_eq!(check(&[rack(20, &[])]), empty);
        assert_eq!(check(&[rack(20, &[&[], &[]])]), empty);
    }

    #[test]
    fn the_gain_of_a_chain_is_finite_and_within_the_range_of_the_mixer() {
        let chain = RackChainId::from_raw(201);
        for (gain_db, fine) in [
            (-70.0, true),
            (6.0, true),
            (-0.0, true),
            (-70.1, false),
            (6.1, false),
            (f32::INFINITY, false),
            (f32::NEG_INFINITY, false),
            (f32::NAN, false),
        ] {
            let mut own = rack(20, &[&[3], &[4]]);
            own.chains[1].gain_db = gain_db;
            let expected = if fine {
                Ok(())
            } else {
                Err(RackError::Gain { chain })
            };
            assert_eq!(check(&[own]), expected, "{gain_db}");
        }
    }

    #[test]
    fn the_numbers_and_the_names_have_limits() {
        // 実在するデバイスより先に、数を見る。
        let racks = |count: u64| -> Vec<Rack> {
            let own = (0..count).map(|own| rack(20 + own, &[&[3 + own]]));
            own.collect()
        };
        assert_eq!(check(&racks(4)), Ok(()));
        assert_eq!(check(&racks(5)), Err(RackError::TooManyRacks));
        assert_eq!(check(&[rack(20, &[&[3], &[4], &[5], &[6]])]), Ok(()));
        assert_eq!(
            check(&[rack(20, &[&[3], &[4], &[5], &[6], &[]])]),
            Err(RackError::TooManyChains {
                rack: RackId::from_raw(20)
            })
        );
        let mut named = rack(20, &[&[3]]);
        named.chains[0].name = "x".repeat(MAX_CHAIN_NAME_BYTES);
        assert_eq!(check(std::slice::from_ref(&named)), Ok(()));
        named.chains[0].name.push('x');
        assert_eq!(
            check(&[named]),
            Err(RackError::LongName {
                chain: RackChainId::from_raw(200)
            })
        );
    }

    #[test]
    fn two_tables_are_equal_only_to_the_bit() {
        let own = rack(20, &[&[3]]);
        let mut other = own.clone();
        assert_eq!(own, other);
        other.chains[0].gain_db = -0.0;
        assert_ne!(own, other);
    }

    /// ID も数も合わせた、いちばん大きい表でも、仕事はチェーンの長さで決まる: 同じ ID を並べた表は、2 つめで断る。
    #[test]
    fn a_huge_list_of_one_device_is_refused_at_the_second() {
        let own = rack(20, &[&vec![3; 1_000_000]]);
        let (rack, device) = at(20, 3);
        assert_eq!(check(&[own]), Err(RackError::Twice { rack, device }));
    }
}
