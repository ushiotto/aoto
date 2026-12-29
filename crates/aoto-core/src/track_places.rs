//! トラックを動かす (`track-move`) と、複製する (`track-duplicate`)。
//!
//! グループは、消すときと同じく、中身 (入れ子も) ごと動き、中身ごと写る。離れて並んでいた中身は、そこで 1 つながりになる。
//! 中身かどうかは出力で決まり、場所では決まらない: 動かしても、グループに入ることも出ることもない。
//!
//! # 複製が指すもの
//!
//! 写したものどうしは、写しのほうを指す (中身の出力、グループの中の鍵、線や LFO やマクロの先)。写していないものは、もとのまま指す。
//! ID はプロジェクトの中で 1 度しか使われないので、もとの ID から新しい ID への表 ([`Twins`]) 1 つで、どの種類の参照も付け替わる。
//!
//! 写さないのは、外から来るもの (ほかのトラックからのセンドと鍵、MIDI の割り当て) と、アームとモニター (同じ入力が 2 度録れ、2 度聞こえる)。

use std::collections::{HashMap, HashSet};

use crate::command::CommandError;
use crate::devices::{ChainError, DeviceSettings, MAX_HISTORY_DEVICES};
use crate::difference::relies_on;
use crate::dynamics::MAX_KEYED_DEVICES;
use crate::envelope::{order, Automated, Envelope};
use crate::history::{broken, Change};
use crate::ids::{IdAllocator, Raw, TrackId, TrackRef};
use crate::macros::MacroTarget;
use crate::mixer::{Monitor, Strip};
use crate::project::{check_track_count, Clip, Project, Track};
use crate::routing::{RoutingError, TrackRole, MAX_RETURNS};
use crate::song::check_placement_count;

/// もとの ID から、写しの ID への表。
#[derive(Default)]
struct Twins(HashMap<u64, u64>);

impl Twins {
    /// `of` の写しの、新しい ID。
    fn born<T: Raw>(&mut self, of: T, ids: &mut IdAllocator) -> Result<(), CommandError> {
        let twin: T = ids.allocate()?;
        self.0.insert(of.raw(), twin.raw());
        Ok(())
    }

    /// `of` の写し。写していなければ、`of` のまま。
    fn of<T: Raw>(&self, of: T) -> T {
        self.0.get(&of.raw()).map_or(of, |raw| T::from_raw(*raw))
    }

    fn target(&self, target: Automated) -> Automated {
        match target {
            Automated::DeviceParam { device, param } => Automated::DeviceParam {
                device: self.of(device),
                param,
            },
            Automated::TrackMix { param } => Automated::TrackMix { param },
            Automated::SendLevel { to } => Automated::SendLevel { to: self.of(to) },
        }
    }

    fn lines(&self, lines: &mut [Envelope]) {
        for own in lines.iter_mut() {
            own.target = self.target(own.target);
        }
        // 並びは先の ID の順。もとの ID と写しの ID の大小は、同じとは限らない。
        lines.sort_by_key(|own| order(own.target));
    }

    fn clip(&self, clip: &mut Clip) {
        clip.id = self.of(clip.id);
        clip.launch.follow = clip
            .launch
            .follow
            .map(|follow| follow.renamed(|named| Some(self.of(named))));
        self.lines(&mut clip.envelopes);
        if let Some(notes) = clip.notes_mut() {
            for note in notes {
                note.id = self.of(note.id);
            }
        }
    }

    /// `track` の中の ID すべてに、写しの ID を作る。
    fn bear(&mut self, track: &Track, ids: &mut IdAllocator) -> Result<(), CommandError> {
        // `..` を書かない: 項目を足すと、ここで ID があるかを決めることになる。
        let Track {
            id,
            name: _,
            role: _,
            output: _,
            sends: _,
            devices,
            racks,
            pads,
            strip: _,
            clips: _,
            lfos,
            song: _,
            lines: _,
        } = track;
        self.born(*id, ids)?;
        for own in devices {
            self.born(own.id, ids)?;
        }
        for rack in racks {
            self.born(rack.id, ids)?;
            for own in &rack.chains {
                self.born(own.id, ids)?;
            }
            for own in &rack.macros {
                self.born(own.id, ids)?;
            }
        }
        for own in pads {
            self.born(own.id, ids)?;
        }
        for own in lfos {
            self.born(own.id, ids)?;
        }
        for clip in track.every_clip() {
            self.born(clip.id, ids)?;
            for note in clip.notes() {
                self.born(note.id, ids)?;
            }
        }
        Ok(())
    }

    /// `track` の写し。
    fn copy(&self, track: &Track) -> Track {
        let Track {
            id,
            name,
            role,
            output,
            sends,
            devices,
            racks,
            pads,
            strip,
            clips,
            lfos,
            song,
            lines,
        } = track.clone();
        let mut copy = Track {
            id: self.of(id),
            name,
            role,
            output: output.map(|to| self.of(to)),
            sends,
            devices,
            racks,
            pads,
            strip: Strip {
                armed: false,
                monitor: Monitor::Off,
                ..strip
            },
            clips,
            lfos,
            song,
            lines,
        };
        for own in &mut copy.sends {
            own.to = self.of(own.to);
        }
        copy.sends.sort_by_key(|own| own.to);
        for own in &mut copy.devices {
            own.id = self.of(own.id);
            if let DeviceSettings::Compressor { key, .. } = &mut own.settings {
                *key = key.map(|from| self.of(from));
            }
        }
        for rack in &mut copy.racks {
            rack.id = self.of(rack.id);
            for own in &mut rack.chains {
                own.id = self.of(own.id);
                for device in &mut own.devices {
                    *device = self.of(*device);
                }
            }
            for own in &mut rack.macros {
                own.id = self.of(own.id);
                for target in &mut own.targets {
                    target.device = self.of(target.device);
                }
                own.targets.sort_by_key(MacroTarget::order);
            }
        }
        for own in &mut copy.pads {
            own.id = self.of(own.id);
        }
        for own in &mut copy.lfos {
            own.id = self.of(own.id);
            for aimed in &mut own.targets {
                aimed.target = self.target(aimed.target);
            }
            own.targets.sort_by_key(|aimed| order(aimed.target));
        }
        for clip in copy.clips.iter_mut().flatten() {
            self.clip(clip);
        }
        for own in &mut copy.song {
            // 株 (`stem`) は、分ける前のものの名前。写しのあいだでも同じ値なので、つながり方は、もとと同じになる。
            own.stem = own.stem.map(|stem| self.of(stem));
            self.clip(&mut own.clip);
        }
        self.lines(&mut copy.lines);
        copy
    }
}

impl Project {
    /// `track` と、グループならその中身 (入れ子も) の位置 (0 始まり、並びの順)。
    fn block(&self, track: TrackRef) -> Result<Vec<usize>, CommandError> {
        let own: HashSet<TrackId> = self
            .with_members(self.track(track)?.id)
            .into_iter()
            .collect();
        let places = self.tracks.iter().enumerate();
        Ok(places
            .filter(|(_, track)| own.contains(&track.id))
            .map(|(at, _)| at)
            .collect())
    }

    /// トラックを、グループなら中身ごと、動かしたあとの位置 `position` (先頭のものの) へ動かす変更。1 本ずつの移動を、多くても動かす本数だけ。
    pub(crate) fn move_track(
        &self,
        track: TrackRef,
        position: usize,
    ) -> Result<Vec<Change>, CommandError> {
        let block = self.block(track)?;
        let last = self.tracks.len() - block.len() + 1;
        if !(1..=last).contains(&position) {
            return Err(CommandError::NoSuchTrackPlace { position, last });
        }
        let mut now: Vec<usize> = (0..self.tracks.len()).collect();
        let others = now.iter().copied().filter(|at| !block.contains(at));
        let others: Vec<usize> = others.collect();
        let mut before = position
            .checked_sub(2)
            .and_then(|at| others.get(at).copied());
        let mut changes = Vec::new();
        // 1 本ずつ、すぐ前に来るもののうしろへ。動かさないものどうしの順は変わらないので、最後の 1 本で、並びができあがる。
        for own in block {
            let Some(from) = now.iter().position(|at| *at == own) else {
                return Err(broken("a track that moves is not there"));
            };
            now.remove(from);
            let ahead = before.and_then(|before| now.iter().position(|at| *at == before));
            let to = ahead.map_or(0, |ahead| ahead + 1);
            now.insert(to, own);
            if from != to {
                changes.push(Change::TrackMoved {
                    from: from + 1,
                    to: to + 1,
                });
            }
            before = Some(own);
        }
        Ok(changes)
    }

    /// トラックを、グループなら中身ごと、いちばんうしろのもののすぐうしろへ複製する変更。
    pub(crate) fn duplicate_track(
        &self,
        track: TrackRef,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        let block = self.block(track)?;
        let below = block.last().map_or(0, |last| last + 1);
        let own = || block.iter().filter_map(|at| self.tracks.get(*at));
        self.check_room_for(own)?;
        let mut twins = Twins::default();
        for track in own() {
            twins.bear(track, ids)?;
        }
        let copies: Vec<Track> = own().map(|track| twins.copy(track)).collect();
        // 指す先のあるものから入れる: グループは中身より先に、鍵の出どころは、鍵を持つものより先に。
        let mut here: HashSet<TrackId> = self.tracks.iter().map(|own| own.id).collect();
        let mut changes = Vec::with_capacity(copies.len());
        while changes.len() < copies.len() {
            let ready = copies
                .iter()
                .find(|own| !here.contains(&own.id) && relies_on(own).all(|to| here.contains(&to)));
            let ready = ready.ok_or_else(|| broken("the tracks lead in a circle"))?;
            let ahead = copies.iter().take_while(|own| own.id != ready.id);
            let ahead = ahead.filter(|own| here.contains(&own.id)).count();
            changes.push(Change::TrackAdded {
                track: below + ahead + 1,
                value: Box::new(ready.clone()),
            });
            here.insert(ready.id);
        }
        Ok(changes)
    }

    /// `copied` と同じものが、もう 1 組入るか。中身の数 (`MAX_PARTS`) は、`Session` が見る。
    fn check_room_for<'a, I: Iterator<Item = &'a Track>>(
        &self,
        copied: impl Fn() -> I,
    ) -> Result<(), CommandError> {
        let returns = |own: &&Track| own.role == TrackRole::Return;
        let more = copied().filter(returns).count();
        if more > 0 && self.tracks.iter().filter(returns).count() + more > MAX_RETURNS {
            return Err(RoutingError::TooManyReturns.into());
        }
        check_track_count(self.tracks.len() + copied().count())?;
        let placements: usize = copied().map(|own| own.song.len()).sum();
        check_placement_count(self.placements() + placements)?;
        let devices = || copied().flat_map(|own| &own.devices);
        let all = || self.chains().flat_map(|(_, chain)| chain);
        let kept = devices().filter(|own| own.kind().keeps_history()).count();
        let held = all().filter(|own| own.kind().keeps_history()).count();
        if kept > 0 && held + kept > MAX_HISTORY_DEVICES {
            return Err(ChainError::TooManyHistories.into());
        }
        let keyed = devices().filter(|own| own.settings.key().is_some()).count();
        let held = all().filter(|own| own.settings.key().is_some()).count();
        if keyed > 0 && held + keyed > MAX_KEYED_DEVICES {
            return Err(RoutingError::TooManyKeys.into());
        }
        Ok(())
    }
}
