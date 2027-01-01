//! 続けて動かすつまみ。どの変更が、どのつまみの書き換えかと、同じつまみの変更を 1 つにまとめること。

use std::collections::{HashMap, HashSet};

use crate::change::Change;
use crate::history::Position;
use crate::ids::{ClipId, DeviceId, Host, MacroId, PadId, TrackId};
use crate::mixer::MixParam;
use crate::parameters::ParamId;
use crate::target::{Automated, LineTarget};

/// 続けて動かすつまみ 1 つ。違うつまみの書き換えは、どちらを先にしても同じ結果になる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Dial {
    Param(DeviceId, ParamId),
    Pad(PadId, ParamId),
    Strip(TrackId, MixParam),
    Send(TrackId, TrackId),
    Envelope(ClipId, LineTarget),
    Line(Host<TrackId>, LineTarget),
    Macro(MacroId),
    Master,
}

impl Dial {
    /// `target` の、つまみの値。
    pub(crate) const fn value_of(host: Host<TrackId>, target: Automated) -> Self {
        match (host, target) {
            (_, Automated::DeviceParam { device, param }) => Self::Param(device, param),
            (Host::Track(track), Automated::TrackMix { param }) => Self::Strip(track, param),
            (Host::Track(track), Automated::SendLevel { to }) => Self::Send(track, to),
            // マスターのつまみは、音量だけ。
            (Host::Master, _) => Self::Master,
        }
    }
}

/// `change` が、つまみ 1 つの書き換えなら、そのつまみ。
pub(super) fn dial_of(change: &Change) -> Option<Dial> {
    match change {
        Change::Param {
            device_id, param, ..
        } => Some(Dial::Param(*device_id, *param)),
        Change::PadParam { pad_id, param, .. } => Some(Dial::Pad(*pad_id, *param)),
        Change::StripValue {
            track_id, param, ..
        } => Some(Dial::Strip(*track_id, *param)),
        // 足す・消すのは、量の書き換えではない。
        Change::Send {
            track_id,
            to,
            before: Some(before),
            after: Some(after),
        } if before.pre == after.pre => Some(Dial::Send(*track_id, *to)),
        Change::Envelope {
            clip_id,
            target,
            before: Some(_),
            after: Some(_),
        } => Some(Dial::Envelope(*clip_id, *target)),
        Change::SongLine {
            track_id,
            target,
            edit,
        } if edit.keeps_the_line() => Some(Dial::Line(*track_id, *target)),
        Change::MacroValue { macro_id, .. } => Some(Dial::Macro(*macro_id)),
        Change::MasterVolume { .. } => Some(Dial::Master),
        _ => None,
    }
}

/// `changes` が、互いに違うつまみの書き換えだけなら、つまみと、その変更。
pub(super) fn dials(changes: &[Change]) -> Option<Vec<(Dial, &Change)>> {
    let mut found = HashSet::with_capacity(changes.len());
    let own = changes.iter().map(|change| {
        let dial = dial_of(change)?;
        found.insert(dial).then_some((dial, change))
    });
    own.collect()
}

/// `changes` が、ノートの書き換えだけで、番号が増えていくか (だから、どれも違うノート)。いくつものノートをまとめて直すコマンドは、
/// 名指しの順によらず、この順に並べる ([`crate::NotesRef`])。違う順のもの (`batch`) は、まとめない。
pub(super) fn in_note_order(changes: &[Change]) -> bool {
    changes.iter().all(|own| own.note_number().is_some())
        && changes.is_sorted_by(|a, b| a.note_number() < b.note_number())
}

/// 続けて行ったつまみの書き換え `changes` を、同じつまみなら 1 つにまとめたもの。
///
/// つなげるのは同じつまみだけなので、前のものは、つまみで引く: 演奏 1 回で、つまみ 2,000 個を 14 万回動かすことがある。
pub(super) fn condensed(changes: impl IntoIterator<Item = (Dial, Change)>) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    let mut places: HashMap<Dial, Vec<usize>> = HashMap::new();
    for (dial, change) in changes {
        let own = places.entry(dial).or_default();
        let joined = own.iter().rev().find_map(|index| {
            let joined = kept.get(*index)?.followed_by(&change)?;
            Some((*index, joined))
        });
        if let Some((index, joined)) = joined {
            if let Some(own) = kept.get_mut(index) {
                *own = joined;
            }
        } else {
            own.push(kept.len());
            kept.push(change);
        }
    }
    kept
}

/// つまみ `turned` のうち、いちばん早く触り始めた位置。
pub(super) fn earliest(turned: &[(Dial, Position)]) -> Option<u64> {
    turned.iter().map(|own| own.1 .0).min()
}
