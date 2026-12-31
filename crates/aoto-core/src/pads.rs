//! ドラムのパッドの表 ([`Track::pads`](crate::Track::pads))。
//!
//! パッド 1 枚は、1 つのノートの、ある強さの範囲で鳴る音 1 つ。表は、チェーンの横に置く (ラックと同じ): 音源は 1 トラックに 1 つなので、
//! どの音源のものかは、いつも決まる。別の音源を選んでいるあいだも、サンプラーの音と同じく、覚えている。
//!
//! # 決まり
//!
//! 1. 1 トラックに [`MAX_PADS_PER_TRACK`] 枚まで。音源のあるトラックだけが持つ。
//! 2. 同じノートで、強さの範囲は重ならない: 1 つの音で鳴るのは、多くて 1 枚。
//! 3. ノートの順、同じノートなら弱いほうから並ぶ。同じ状態の表の書き方が、1 つだけになる。だから、番号はノートを替えると変わりうる。ID は変わらない。
//!
//! 決まりを言うのは [`check_pads`] だけで、変更を当てるときも、ファイルを開くときも、これを通る。

use serde::{Deserialize, Serialize};

use crate::change::Change;
use crate::choices::{Instrument, SampleMode};
use crate::command::{Command, CommandError};
use crate::devices::{PadSettings, SamplerSettings};
use crate::ids::{
    AssetId, AssetRef, Host, HostRef, IdAllocator, PadId, PadRef, RackChainId, RackChainRef, Ref,
    TrackId, TrackRef,
};
use crate::names::tidy_name;
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::project::{Project, SameBits, Track};
use crate::racks::{rack_behind_the_source, Rack};

/// 1 トラックに置けるパッドの数の上限。
pub const MAX_PADS_PER_TRACK: usize = 64;

/// パッドの名前の長さの上限 (バイト)。
pub const MAX_PAD_NAME_BYTES: usize = 255;

/// ドラムのパッド 1 枚。JSON では、`id` と同じ階層に、鳴らし方の値 (`smp_*`、`pad_*`) が並ぶ。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Pad {
    pub id: PadId,
    pub name: String,
    /// 鳴らすノート番号。
    pub note: u8,
    /// 鳴る強さの範囲 (両端を含む)。
    pub low: u8,
    pub high: u8,
    /// 鳴らすアセット。なければ鳴らない。
    pub sample: Option<AssetId>,
    /// 名指しした、ラックのチェーン。あれば、音はそこだけに入る。なければ、名指しされていないチェーンすべてに入る。
    /// 効くのは、音源のすぐうしろのラック ([`crate::rack_behind_the_source`]) にあるあいだだけ。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub chain: Option<RackChainId>,
    #[serde(flatten)]
    pub sampler: SamplerSettings,
    #[serde(flatten)]
    pub settings: PadSettings,
}

impl Pad {
    /// パッドが持つパラメータ。
    pub fn params() -> impl Iterator<Item = ParamId> {
        ParamId::all().filter(|param| param.descriptor().pads.has())
    }

    /// 足したばかりのパッド。音はまだない。
    pub(crate) fn fresh(id: PadId, name: String, note: u8, (low, high): (u8, u8)) -> Self {
        let mut sampler = SamplerSettings::initial();
        // 打楽器は、鍵を離しても終わりまで鳴るもの。
        sampler.write(
            ParamId::SmpMode,
            ParamValue::SampleMode(SampleMode::OneShot),
        );
        Self {
            id,
            name,
            note,
            low,
            high,
            sample: None,
            chain: None,
            sampler,
            settings: PadSettings::initial(),
        }
    }

    /// `param` の値。パッドにないパラメータなら `None`。
    #[must_use]
    pub fn get(&self, param: ParamId) -> Option<ParamValue> {
        self.sampler.get(param).or_else(|| self.settings.get(param))
    }

    /// `param` を `value` にする。
    ///
    /// # Errors
    ///
    /// パッドにないパラメータのとき、値が表の範囲に入らないとき。その場合、何も変わらない。
    pub fn set(&mut self, param: ParamId, value: ParamValue) -> Result<(), ParamError> {
        if self.get(param).is_none() {
            return Err(ParamError::NotOfAPad { param });
        }
        param.check(value)?;
        let written = self.sampler.write(param, value) || self.settings.write(param, value);
        written.then_some(()).ok_or(ParamError::NotOfAPad { param })
    }

    /// 並びの順。
    const fn order(&self) -> (u8, u8) {
        (self.note, self.low)
    }

    /// `other` と、同じノートの同じ強さで鳴るか。
    const fn meets(&self, other: &Self) -> bool {
        self.note == other.note && self.low <= other.high && other.low <= self.high
    }

    /// ほかのパッドを見なくても分かること。
    fn check(&self) -> Result<(), PadError> {
        let pad = self.id;
        if self.note > 127 {
            return Err(PadError::Note { pad });
        }
        if self.low < 1 || self.high > 127 || self.low > self.high {
            return Err(PadError::Strength { pad });
        }
        if self.name.len() > MAX_PAD_NAME_BYTES {
            return Err(PadError::LongName { pad });
        }
        let mut values = Self::params().filter_map(|param| Some((param, self.get(param)?)));
        values.try_for_each(|(param, value)| {
            param
                .check(value)
                .map_err(|_| PadError::Value { pad, param })
        })
    }

    /// 名前・ノート・音・名指しのうち、`after` で違うもの (1 ビットが 1 つ)。鳴らし方の値も違えば `None`: それは、別の変更 ([`Change::PadParam`]) が持つ。
    pub(crate) fn rewritten(&self, after: &Self) -> Option<u16> {
        let named = self.name != after.name;
        let keys = !self.same_keys(after);
        let sample = self.sample != after.sample;
        let chain = self.chain != after.chain;
        let bits = u16::from(named)
            | u16::from(keys) << 1
            | u16::from(sample) << 2
            | u16::from(chain) << 3;
        (self.id == after.id && self.same_values(after)).then_some(bits)
    }

    pub(crate) fn same_keys(&self, other: &Self) -> bool {
        (self.note, self.low, self.high) == (other.note, other.low, other.high)
    }

    fn same_values(&self, other: &Self) -> bool {
        self.turned(other).next().is_none()
    }

    /// `after` で値の違うパラメータと、前とあとの値。
    pub(crate) fn turned<'a>(
        &'a self,
        after: &'a Self,
    ) -> impl Iterator<Item = (ParamId, ParamValue, ParamValue)> + 'a {
        Self::params().filter_map(|param| {
            let (from, to) = (self.get(param)?, after.get(param)?);
            (!from.same_bits(&to)).then_some((param, from, to))
        })
    }
}

impl PartialEq for Pad {
    /// 小数をビットまで見る (`SameBits`)。
    fn eq(&self, other: &Self) -> bool {
        // `..` を書かない: 項目を足すと、ここで比べ方を決めることになる。
        let Self {
            id,
            name,
            note,
            low,
            high,
            sample,
            chain,
            sampler: _,
            settings: _,
        } = self;
        (*id, *note, *low, *high, *sample, *chain)
            == (
                other.id,
                other.note,
                other.low,
                other.high,
                other.sample,
                other.chain,
            )
            && *name == other.name
            && self.same_values(other)
    }
}

/// パッドが名指しするチェーンが、なぜないか ([`PadError::OtherRack`])。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum NoRackChain {
    #[error("there is none: put a rack there first (rack-group, rack-move)")]
    NoRack,
    #[error("it has no such chain (show lists them; rack-chain-add adds one)")]
    NoSuchChain,
}

/// パッドの表が、決まりに合わない理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "name", content = "of", rename_all = "snake_case")]
pub enum PadError {
    #[error("a drum kit holds at most {MAX_PADS_PER_TRACK} pads: remove one (pad-remove) before adding another")]
    TooMany,
    #[error("the note of pad {pad} must be 0-127")]
    Note { pad: PadId },
    #[error("the strengths of pad {pad} must be 1-127, the lowest first")]
    Strength { pad: PadId },
    #[error("the name of pad {pad} is too long: it can be at most {MAX_PAD_NAME_BYTES} bytes")]
    LongName { pad: PadId },
    #[error("the {param} of pad {pad} is out of range: it must be {}", param.descriptor().allowed())]
    Value { pad: PadId, param: ParamId },
    #[error("pad {pad} plays strengths {low}-{high} of note {note} already, and one note plays one pad: choose another note or other strengths (--low, --high)")]
    Taken {
        pad: PadId,
        note: u8,
        low: u8,
        high: u8,
    },
    #[error("pad {pad} is listed after a pad with a higher note or strength: pads are listed by note, then from the softest")]
    Disordered { pad: PadId },
    #[error("pad {pad} names a chain that is not in a rack of its track")]
    NoChain { pad: PadId },
    #[error(
        "a pad can name a chain only of the rack directly behind the instrument, and {problem}"
    )]
    OtherRack { problem: NoRackChain },
    #[error("only a track with an instrument has pads")]
    NoInstrument,
}

/// 表 `pads` が、決まり (モジュールの先頭) どおりか。`plays` は、音源のあるトラックか。**決まりを書くのは、ここだけ。**
///
/// ファイルから来た表は、いくらでも大きいことがあるので、数を先に見る。
///
/// # Errors
///
/// 決まりに反するとき。最初に見つけた 1 つ。
pub fn check_pads(plays: bool, pads: &[Pad]) -> Result<(), PadError> {
    if !plays && !pads.is_empty() {
        return Err(PadError::NoInstrument);
    }
    if pads.len() > MAX_PADS_PER_TRACK {
        return Err(PadError::TooMany);
    }
    pads.iter().try_for_each(Pad::check)?;
    for (own, next) in pads.iter().zip(pads.iter().skip(1)) {
        // 順に並んでいれば、重なるのは、いつも隣どうし。
        if own.meets(next) {
            return Err(PadError::Taken {
                pad: own.id,
                note: own.note,
                low: own.low,
                high: own.high,
            });
        }
        if own.order() > next.order() {
            return Err(PadError::Disordered { pad: next.id });
        }
    }
    Ok(())
}

/// `pads` の名指しするチェーンが、どれも同じトラックのラック `racks` にあるか。並びと表を別々に変える段は途中で食い違うので、
/// 履歴では、段の終わりに見る。
///
/// # Errors
///
/// ないチェーンを名指ししているとき。最初に見つけた 1 つ。
pub fn check_pad_chains(racks: &[Rack], pads: &[Pad]) -> Result<(), PadError> {
    let has = |chain| {
        let mut chains = racks.iter().flat_map(|rack| &rack.chains);
        chains.any(|own| own.id == chain)
    };
    let mut lost = pads
        .iter()
        .filter(|pad| pad.chain.is_some_and(|id| !has(id)));
    lost.next()
        .map_or(Ok(()), |pad| Err(PadError::NoChain { pad: pad.id }))
}

/// 表から `from` を外し、`to` を順のところに入れたもの。`from` が表になければ `None`。
pub(crate) fn replaced(pads: &[Pad], from: Option<&Pad>, to: Option<&Pad>) -> Option<Vec<Pad>> {
    let mut after = pads.to_vec();
    if let Some(from) = from {
        let at = after.iter().position(|own| own == from)?;
        after.remove(at);
    }
    if let Some(to) = to {
        let at = after.partition_point(|own| own.order() <= to.order());
        after.insert(at, to.clone());
    }
    Some(after)
}

/// トラック 1 本の、パッドの数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PadCount {
    pub track: TrackId,
    pub pads: usize,
}

/// 足すパッドの、頼まれたこと。
#[derive(Debug, Clone, Copy)]
pub(crate) struct NewPad<'a> {
    pub(crate) note: u8,
    pub(crate) asset: Option<AssetRef>,
    pub(crate) low: Option<u8>,
    pub(crate) high: Option<u8>,
    pub(crate) name: Option<&'a str>,
}

/// `pads` の 1 枚を `before` から `after` にする変更。決まりに合わない表になるなら断る。
fn rewrite(
    track: &Track,
    before: Option<&Pad>,
    after: Option<Pad>,
) -> Result<Vec<Change>, CommandError> {
    let pads = replaced(&track.pads, before, after.as_ref()).unwrap_or_default();
    check_pads(track.role.has_instrument(), &pads)?;
    Ok(vec![Change::Pad {
        track_id: track.id,
        before: before.cloned().map(Box::new),
        after: after.map(Box::new),
    }])
}

impl Project {
    /// `track` のパッド `pad`。
    pub(crate) fn pad(&self, track: TrackRef, pad: PadRef) -> Result<(&Track, &Pad), CommandError> {
        let own = self.instrument_track(track)?;
        let found = match pad {
            Ref::Position(number) => number.checked_sub(1).and_then(|at| own.pads.get(at)),
            Ref::Id { id } => own.pads.iter().find(|own| own.id == id),
        };
        let found = found.ok_or(CommandError::NoSuchPad { track, pad })?;
        Ok((own, found))
    }

    /// `track` の、名指したパッド。
    ///
    /// # Errors
    ///
    /// トラックかパッドがないとき、音源を持たないとき。
    pub fn find_pad(&self, track: TrackRef, pad: PadRef) -> Result<(TrackId, &Pad), CommandError> {
        self.pad(track, pad).map(|(track, pad)| (track.id, pad))
    }

    /// `note` のパッドを 1 枚足せる ([`Command::PadAdd`]) トラック。ファイルを写す前に確かめるためのもの。
    ///
    /// # Errors
    ///
    /// トラックがないとき、音源を持たないとき、もう足せないとき、そのノートで鳴るパッドがあるとき。
    pub fn track_for_new_pad(&self, track: TrackRef, note: u8) -> Result<TrackId, CommandError> {
        // 仮の 1 枚で、本物を足すときと同じ検査を通す。ID は、断りの言葉にも、結果にも出ない。
        let mut ids = IdAllocator::after(None);
        let new = NewPad {
            note,
            asset: None,
            low: None,
            high: None,
            name: None,
        };
        self.pad_added(track, new, &mut ids)?;
        Ok(self.track(track)?.id)
    }

    /// パッドを足して、音源をドラムにする変更。
    pub(crate) fn pad_added(
        &self,
        track: TrackRef,
        new: NewPad<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let (track_id, device) = self.instrument_of(track)?;
        let own = self.track(track)?;
        let asset = new.asset.map(|asset| self.asset(asset)).transpose()?;
        let named = || asset.map_or_else(String::new, |own| tidy_name(&own.source.name, ""));
        let name = new.name.map_or_else(named, str::to_owned);
        let strengths = (new.low.unwrap_or(1), new.high.unwrap_or(127));
        let pad = Pad {
            sample: asset.map(|asset| asset.id),
            ..Pad::fresh(ids.allocate()?, name, new.note, strengths)
        };
        let mut changes = vec![Change::Param {
            track_id: Host::Track(track_id),
            device_id: device.id,
            param: ParamId::Instrument,
            before: own.instrument().into(),
            after: Instrument::Drums.into(),
        }];
        changes.extend(rewrite(own, None, Some(pad))?);
        Ok(changes)
    }

    /// パッド 1 枚を `edit` で書き換える変更。
    pub(crate) fn pad_edited(
        &self,
        track: TrackRef,
        pad: PadRef,
        edit: impl FnOnce(&mut Pad),
    ) -> Result<Vec<Change>, CommandError> {
        let (own, before) = self.pad(track, pad)?;
        let mut after = before.clone();
        edit(&mut after);
        rewrite(own, Some(before), Some(after))
    }

    /// パッドに `chain` を名指しさせる (`None` なら、やめる) 変更。
    pub(crate) fn pad_chained(
        &self,
        track: TrackRef,
        pad: PadRef,
        chain: Option<RackChainRef>,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, _) = self.pad(track, pad)?;
        let named = |chain| {
            let rack = rack_behind_the_source(&own.devices, &own.racks);
            let rack = rack.ok_or(PadError::OtherRack {
                problem: NoRackChain::NoRack,
            })?;
            let found = match chain {
                Ref::Position(number) => number.checked_sub(1).and_then(|at| rack.chains.get(at)),
                Ref::Id { id } => rack.chains.iter().find(|own| own.id == id),
            };
            found.map(|own| own.id).ok_or(PadError::OtherRack {
                problem: NoRackChain::NoSuchChain,
            })
        };
        let chain = chain.map(named).transpose()?;
        self.pad_edited(track, pad, |own| own.chain = chain)
    }

    /// `host` のラックの表が `before` から `after` になるときに、名指ししていたチェーンのなくなるパッドを、名指しなしに戻す変更。
    pub(crate) fn pads_unchained(
        &self,
        host: Host<TrackId>,
        before: &[Rack],
        after: &[Rack],
    ) -> Vec<Change> {
        let own = host.track();
        let own = own.and_then(|id| self.tracks.iter().find(|own| own.id == id));
        let has = |racks: &[Rack], chain| {
            let mut chains = racks.iter().flat_map(|rack| &rack.chains);
            chains.any(|own| own.id == chain)
        };
        let lost = own.into_iter().flat_map(|own| {
            let pads = own.pads.iter().filter(|pad| {
                pad.chain
                    .is_some_and(|chain| has(before, chain) && !has(after, chain))
            });
            pads.map(|pad| Change::Pad {
                track_id: own.id,
                before: Some(Box::new(pad.clone())),
                after: Some(Box::new(Pad {
                    chain: None,
                    ..pad.clone()
                })),
            })
        });
        lost.collect()
    }

    pub(crate) fn pad_removed(
        &self,
        track: TrackRef,
        pad: PadRef,
    ) -> Result<Vec<Change>, CommandError> {
        let (own, before) = self.pad(track, pad)?;
        rewrite(own, Some(before), None)
    }

    pub(crate) fn pads_cleared(&self, track: TrackRef) -> Result<Vec<Change>, CommandError> {
        let own = self.instrument_track(track)?;
        let gone = own.pads.iter().map(|pad| Change::Pad {
            track_id: own.id,
            before: Some(Box::new(pad.clone())),
            after: None,
        });
        Ok(gone.collect())
    }

    /// パッドのパラメータ 1 つを `value` にする変更。
    pub(crate) fn turn_pad(
        &self,
        track: HostRef,
        pad: PadRef,
        param: ParamId,
        value: ParamValue,
    ) -> Result<Vec<Change>, CommandError> {
        let Host::Track(track) = track else {
            return Err(PadError::NoInstrument.into());
        };
        let (own, found) = self.pad(track, pad)?;
        let before = found.get(param).ok_or(ParamError::NotOfAPad { param })?;
        let descriptor = param.descriptor();
        descriptor.check(value)?;
        Ok(vec![Change::PadParam {
            track_id: own.id,
            pad_id: found.id,
            param,
            before,
            after: descriptor.canonical(value),
        }])
    }

    /// これから `command` で消える、隠れていたパッド (音源がドラムでないあいだのもの) の数。見えないものなので、消えたことを言う。
    pub(crate) fn hidden_pads_lost(&self, command: &Command) -> Option<PadCount> {
        let Command::PadsClear { track } = command else {
            return None;
        };
        let own = self.track(*track).ok()?;
        (own.instrument() != Instrument::Drums).then(|| own.pad_count())?
    }

    /// これから `command` で、前に作ったパッドが戻るなら、新しい 1 枚も入れた数。
    pub(crate) fn pads_returning(&self, command: &Command) -> Option<PadCount> {
        let Command::PadAdd { track, .. } = command else {
            return None;
        };
        let own = self.track(*track).ok()?;
        let hidden = (own.instrument() != Instrument::Drums).then(|| own.pad_count())??;
        Some(PadCount {
            pads: hidden.pads + 1,
            ..hidden
        })
    }
}

impl Track {
    /// パッドの数。1 枚もなければ `None`。
    fn pad_count(&self) -> Option<PadCount> {
        let pads = self.pads.len();
        (pads > 0).then_some(PadCount {
            track: self.id,
            pads,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Raw;

    fn pad(id: u64, note: u8, low: u8, high: u8) -> Pad {
        Pad {
            id: PadId::from_raw(id),
            name: String::new(),
            note,
            low,
            high,
            sample: None,
            chain: None,
            sampler: SamplerSettings::initial(),
            settings: PadSettings::initial(),
        }
    }

    /// 重なりの判定は、強さを 1 つずつ数えた答えと同じ。
    #[test]
    fn one_strike_never_finds_two_pads() {
        let ends = [1, 2, 63, 64, 65, 126, 127];
        let mut refused = 0;
        for (low, high) in ends.iter().flat_map(|low| ends.map(|high| (*low, high))) {
            for (from, to) in ends.iter().flat_map(|low| ends.map(|high| (*low, high))) {
                if low > high || from > to {
                    continue;
                }
                let first = pad(1, 36, low, high);
                let second = pad(2, 36, from, to);
                let pads = replaced(&[first], None, Some(&second)).expect("added");
                let hit = |strength: u8| {
                    let hit = pads
                        .iter()
                        .filter(|own| (own.low..=own.high).contains(&strength));
                    hit.count()
                };
                let twice = (1..=127).any(|strength| hit(strength) > 1);
                let checked = check_pads(true, &pads);
                assert_eq!(checked.is_err(), twice, "{low}-{high} and {from}-{to}");
                refused += usize::from(twice);
            }
        }
        assert!(refused > 100, "{refused}");
    }

    #[test]
    fn a_table_is_in_order_and_within_the_limits() {
        let pads = [pad(3, 36, 1, 64), pad(1, 36, 65, 127), pad(2, 38, 1, 127)];
        assert_eq!(check_pads(true, &pads), Ok(()));
        assert_eq!(check_pads(false, &pads), Err(PadError::NoInstrument));
        assert_eq!(check_pads(false, &[]), Ok(()));
        let swapped = [pads[1].clone(), pads[0].clone()];
        assert!(matches!(
            check_pads(true, &swapped),
            Err(PadError::Disordered { .. })
        ));
        let full: Vec<Pad> = (0..64)
            .map(|at| pad(u64::from(at) + 1, at, 1, 127))
            .collect();
        assert_eq!(check_pads(true, &full), Ok(()));
        let more = replaced(&full, None, Some(&pad(99, 100, 1, 127))).expect("added");
        assert_eq!(check_pads(true, &more), Err(PadError::TooMany));
        for wrong in [
            pad(1, 128, 1, 127),
            pad(1, 0, 0, 1),
            pad(1, 0, 1, 128),
            pad(1, 0, 9, 8),
        ] {
            assert!(check_pads(true, &[wrong]).is_err());
        }
        let mut long = pad(1, 0, 1, 127);
        long.name = "x".repeat(MAX_PAD_NAME_BYTES);
        assert_eq!(check_pads(true, &[long.clone()]), Ok(()));
        long.name.push('x');
        assert!(check_pads(true, &[long]).is_err());
    }

    /// どのパラメータも、既定値で始まり、書いたものだけが変わり、範囲の外は断る。
    #[test]
    fn every_parameter_of_a_pad_is_read_written_and_checked() {
        let first = pad(1, 36, 1, 127);
        assert_eq!(Pad::params().count(), 18);
        for param in Pad::params() {
            let descriptor = param.descriptor();
            assert_eq!(first.get(param), Some(descriptor.default), "{param}");
            let mut own = first.clone();
            let wrong = ParamValue::Number(1.0e9);
            assert!(own.set(param, wrong).is_err(), "{param}");
            assert_eq!(own, first);
        }
        let mut own = first.clone();
        own.set(ParamId::PadPan, (-1.0).into()).expect("pan");
        let turned: Vec<ParamId> = first.turned(&own).map(|(param, ..)| param).collect();
        assert_eq!(turned, [ParamId::PadPan]);
        assert_eq!(first.rewritten(&own), None);
        let refused = own.set(ParamId::GainDb, 0.0.into());
        assert!(matches!(refused, Err(ParamError::NotOfAPad { .. })));
    }
}
