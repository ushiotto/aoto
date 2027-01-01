//! デバイスのチェーンとラックの、複数の組が使う変更。

use crate::change::{line_change, Change};
use crate::command::CommandError;
use crate::envelope::{Envelope, MAX_ENVELOPES_PER_CLIP};
use crate::ids::{DeviceId, DeviceRef, Host, HostRef, MacroId, RackRef, TrackId};
use crate::mapping::MapTarget;
use crate::opened::opened;
use crate::parameters::{ParamError, ParamId, ParamValue};
use crate::project::{Chain, Project, Track};
use crate::racks::RackError;
use crate::racks::{check_racks, Rack};
use crate::target::LineTarget;
use std::collections::HashSet;

impl Project {
    /// デバイスのパラメータ 1 つを `value` にする変更。
    pub(super) fn turn_param(
        &self,
        track: HostRef,
        device: DeviceRef,
        param: ParamId,
        value: ParamValue,
    ) -> Result<Vec<Change>, CommandError> {
        let (chain, _, found) = self.device_position(track, device)?;
        let missing = ParamError::NoSuchParam {
            device: found.kind(),
            param,
        };
        let before = found.settings.get(param).ok_or(missing)?;
        let descriptor = param.descriptor();
        descriptor.check(value)?;
        Ok(vec![Change::Param {
            track_id: chain.id,
            device_id: found.id,
            param,
            before,
            after: descriptor.canonical(value),
        }])
    }

    /// ラック 1 つを `edit` で書き換える変更。デバイスの並びは変えない。
    pub(super) fn rechain(
        &self,
        track: HostRef,
        rack: RackRef,
        edit: impl FnOnce(&mut Rack) -> Result<(), CommandError>,
    ) -> Result<Vec<Change>, CommandError> {
        let (chain, index) = self.rack_position(track, rack)?;
        let mut after = chain.racks.to_vec();
        after.get_mut(index).map_or(Ok(()), edit)?;
        check_racks(chain.devices, &after)?;
        let mut changes = self.unmapped_with(&chain, &[], &after);
        changes.push(Change::Racks {
            track_id: chain.id,
            before: chain.racks.to_vec(),
            after,
        });
        Ok(changes)
    }

    /// `chain` からデバイス `gone` が抜け、ラックの表が `after` になるときに、先がいなくなる MIDI の割り当てを消し、
    /// なくなるチェーンを名指ししていたパッドを、名指しなしに戻す変更。
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Command ではなく、割り当ての先の match。デバイスを指さない先は、どれも外れない"
    )]
    fn unmapped_with(&self, chain: &Chain<'_>, gone: &[DeviceId], after: &[Rack]) -> Vec<Change> {
        let knobs = |racks: &[Rack]| -> HashSet<MacroId> {
            let all = racks.iter().flat_map(|rack| &rack.macros);
            all.map(|own| own.id).collect()
        };
        let (before, left) = (knobs(chain.racks), knobs(after));
        let mut changes = self.unmapped(|mapped| match mapped {
            MapTarget::DeviceParam { device, .. } => gone.contains(device),
            MapTarget::Macro { r#macro, .. } => before.contains(r#macro) && !left.contains(r#macro),
            _ => false,
        });
        // マクロのなくなる線は、表を替えるより前に消す: Undo で、マクロが先に戻る。
        let lost = |target| matches!(target, LineTarget::Macro { r#macro } if before.contains(&r#macro) && !left.contains(&r#macro));
        changes.extend(self.unautomated(chain.id, lost));
        changes.extend(self.pads_unchained(chain.id, chain.racks, after));
        changes
    }

    /// `chain` のラックの表を `after` にする変更。いなくなるマクロを指していた MIDI の割り当ても、同じ段で外す。
    pub(super) fn rerack(&self, chain: &Chain<'_>, after: Vec<Rack>) -> Vec<Change> {
        let mut changes = self.unmapped_with(chain, &[], &after);
        changes.extend(chain.rerack(after));
        changes
    }

    /// `chain` から、デバイス `gone` (チェーンの順) を抜き、ラックの表を `after` にする変更。抜けるデバイスを指していた MIDI の割り当て・
    /// エンベロープ・LFO の先も、同じ段で外す。
    pub(super) fn emptied(
        &self,
        chain: &Chain<'_>,
        gone: &[DeviceId],
        after: Vec<Rack>,
    ) -> Vec<Change> {
        let mut changes = self.unmapped_with(chain, gone, &after);
        changes.extend(self.unautomated(chain.id, |target| {
            target.device().is_some_and(|own| gone.contains(&own))
        }));
        let found = (1..).zip(chain.devices);
        let found = found.filter(|(_, own)| gone.contains(&own.id));
        // 1 つ抜くたびに、うしろの番号は 1 つ減る。
        changes.extend(
            found
                .zip(0..)
                .map(|((device, own), out)| Change::DeviceRemoved {
                    track: chain.place,
                    device: device - out,
                    value: Box::new(*own),
                }),
        );
        changes.extend(chain.rerack(after));
        changes
    }

    /// `host` の、`gone` を動かすエンベロープを消し、LFO が `gone` を動かすのをやめる変更。先を消す変更より前に並べる。
    pub(super) fn unautomated(
        &self,
        host: Host<TrackId>,
        gone: impl Fn(LineTarget) -> bool,
    ) -> Vec<Change> {
        let mut tracks = self.tracks.iter();
        let track = tracks.find(|track| Host::Track(track.id) == host);
        let clips = track.into_iter().flat_map(Track::every_clip);
        let lfos = (1..).zip(self.lfos_of(host).unwrap_or_default());
        let lfos = lfos.filter_map(|(number, lfo)| {
            let mut after = lfo.clone();
            let own = lfo.targets.iter().filter(|own| gone(own.target.into()));
            own.for_each(|own| after.aim(own.target, None));
            (after != *lfo).then(|| Change::Lfo {
                track_id: host,
                lfo: number,
                before: Some(Box::new(lfo.clone())),
                after: Some(Box::new(after)),
            })
        });
        let song = self.lines_of(host).unwrap_or_default().iter();
        let song = song.filter(|own| gone(own.target));
        let song = song.map(|own| line_change(host, own.target, Some(own), None));
        clips
            .flat_map(|clip| {
                let own = clip.envelopes.iter().filter(|own| gone(own.target));
                own.map(|own| Change::Envelope {
                    clip_id: clip.id,
                    target: own.target,
                    before: Some(own.clone()),
                    after: None,
                })
            })
            .chain(song)
            .chain(lfos)
            .collect()
    }

    /// ほどくラック `rack` のマクロの線を、先ごとの線に書き出す変更。マクロの線を消すのは、ラックの表を替える変更
    /// ([`Self::rerack`])。先にそちらを当てるので、線の数の上限は、途中でも超えない。
    ///
    /// # Errors
    ///
    /// クリップか曲の 1 つが、線の数の上限を超えるとき。
    pub(super) fn written_out(
        &self,
        host: Host<TrackId>,
        rack: &Rack,
    ) -> Result<Vec<Change>, CommandError> {
        let racks = std::slice::from_ref(rack);
        let new = |lines: &[Envelope]| -> Result<Vec<Envelope>, CommandError> {
            let is_gone = |own: &&Envelope| {
                let id = own.target.straight().err();
                id.is_some_and(|id| rack.macros.iter().any(|own| own.id == id))
            };
            let gone = lines.iter().filter(is_gone).count();
            let all = opened(lines, racks).into_iter();
            let all = all.filter(|own| own.r#macro.is_some());
            let new: Vec<Envelope> = all
                .map(|own| Envelope {
                    target: own.target.into(),
                    points: own.points,
                })
                .collect();
            let found = lines.len() - gone + new.len();
            if found > MAX_ENVELOPES_PER_CLIP {
                return Err(RackError::TooManyLines {
                    rack: rack.id,
                    found,
                }
                .into());
            }
            Ok(new)
        };
        let mut changes = Vec::new();
        let mut tracks = self.tracks.iter();
        let track = tracks.find(|track| Host::Track(track.id) == host);
        for clip in track.into_iter().flat_map(Track::every_clip) {
            changes.extend(
                new(&clip.envelopes)?
                    .into_iter()
                    .map(|own| Change::Envelope {
                        clip_id: clip.id,
                        target: own.target,
                        before: None,
                        after: Some(own),
                    }),
            );
        }
        let song = new(self.lines_of(host).unwrap_or_default())?;
        changes.extend(
            song.iter()
                .map(|own| line_change(host, own.target, None, Some(own))),
        );
        Ok(changes)
    }
}
