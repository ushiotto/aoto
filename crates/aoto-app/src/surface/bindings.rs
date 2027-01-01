//! 割り当ての写しと、届いたものの宛先 ([`Aim`])。
//!
//! 宛先を作れるのは [`Bindings::aims`] だけ。届いたその場で、そのときの割り当てを引き、引いたもの (割り当ての中身と、先の状態の番号)
//! を持って待つ。だから、宛先の決まっていないものを当てることも、当てるときに引き直すこともできない (型が通らない)。

use std::sync::Arc;

use aoto_core::{
    ClipId, MapControl, MapSource, MapTarget, MappedTo, Mapping, MappingId, ParamValue, Project,
    Strip, TrackId,
};
use aoto_ipc::DocumentId;

use crate::Document;

/// どの入力の、どのつながりから届いたか。つなぎ直した入力は、別のつながり。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Input {
    connection: u32,
    id: Option<Arc<str>>,
}

impl Input {
    /// `midi-send` で流したもの。
    pub const INJECTED: Self = Self {
        connection: 0,
        id: None,
    };

    /// 名前が `id` の機器の、`connection` 番目のつながり (1 から。つなぎ直すたびに、別の番号)。
    #[must_use]
    pub const fn device(connection: u32, id: Arc<str>) -> Self {
        Self {
            connection,
            id: Some(id),
        }
    }

    #[must_use]
    pub const fn connection(&self) -> u32 {
        self.connection
    }
}

/// つまみかパッド 1 つ (どの入力の、どのつながりの、どのチャンネルの、何番か)。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub(super) input: Input,
    pub(super) channel: u8,
    pub(super) control: MapControl,
}

impl Key {
    pub(super) fn drives(&self, source: &MapSource) -> bool {
        source.matches(self.input.id.as_deref(), self.channel, self.control)
    }

    /// `source` の割り当てを動かす、つまみとしての名前。2 つの番号で届くつまみも 1 つのつまみなので、上の番号にそろえる。
    pub(super) fn knob(&self, source: &MapSource) -> Self {
        let control = match source.control {
            MapControl::Cc14(upper) => MapControl::Cc(upper),
            _ => self.control,
        };
        Self {
            control,
            ..self.clone()
        }
    }

    /// これだけを指す出どころ。`midi-send` から覚えたものは、どの入力でもよい。
    pub(super) fn source(&self) -> MapSource {
        MapSource {
            input: self.input.id.as_deref().map(str::to_owned),
            channel: self.channel,
            control: self.control,
        }
    }
}

/// 割り当ての先の、いまの状態。押す・回すことの意味は、これで決まる: 届いてから当てるまでに、ほかの誰かが変えたら、当てない。
#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Value(ParamValue),
    /// 切り替えの、入っているか。
    On(bool),
    /// スロットのクリップ (空なら、押すと止まる)。
    Clip(Option<ClipId>),
    /// いつ押しても同じ。
    Fixed,
}

impl State {
    fn of(mapping: &Mapping, document: &Document) -> Self {
        let session = document.session();
        let project = session.project();
        let track = |id: TrackId| project.tracks.iter().find(|track| track.id == id);
        let switch = |id: TrackId, on: fn(&Strip) -> bool| {
            Self::On(track(id).is_some_and(|track| on(&track.strip)))
        };
        match mapping.target {
            MapTarget::DeviceParam { .. }
            | MapTarget::TrackMix { .. }
            | MapTarget::SendLevel { .. }
            | MapTarget::MasterVolume
            | MapTarget::Macro { .. } => mapping.current(project).map_or(Self::Fixed, Self::Value),
            MapTarget::TrackArm { track } => switch(track, |strip| strip.armed),
            MapTarget::TrackMute { track } => switch(track, |strip| strip.muted),
            MapTarget::TrackOff { track } => switch(track, |strip| strip.off),
            MapTarget::TrackSolo { track } => switch(track, |strip| strip.soloed),
            MapTarget::PlayStop => Self::On(session.runtime().transport().playing()),
            MapTarget::ClipLaunch { track: on, scene } => {
                let row = project.scenes.iter().position(|own| own.id == scene);
                let slot = row.and_then(|row| track(on)?.clips.get(row)?.as_ref());
                Self::Clip(slot.map(|clip| clip.id))
            }
            MapTarget::SceneLaunch { .. }
            | MapTarget::TrackStop { .. }
            | MapTarget::TransportStart
            | MapTarget::TransportStop => Self::Fixed,
        }
    }
}

/// いまの文書の、割り当てに関わるところ。錠の外で作っておき、[`super::Surface::follow`] に渡す。
#[derive(Debug)]
pub struct Sight<'a> {
    document: DocumentId,
    project: &'a Project,
    states: Vec<State>,
}

impl<'a> Sight<'a> {
    #[must_use]
    pub fn of(document: &'a Document) -> Self {
        let project = document.session().project();
        let state = |mapping| State::of(mapping, document);
        Self {
            document: document.id(),
            project,
            states: project.mappings.iter().map(state).collect(),
        }
    }

    pub(super) const fn document(&self) -> DocumentId {
        self.document
    }

    pub(super) fn still_has(&self, target: MappedTo) -> bool {
        self.project.map_target(target.by_id()).is_ok()
    }
}

#[derive(Debug)]
struct Binding {
    mapping: Arc<Mapping>,
    /// この中身の割り当てができたとき ([`Bindings::changes`])。
    made: u64,
    /// 割り当てか、先の状態を、つまみとパッドのほかの誰かが最後に変えたとき。
    touched: u64,
    state: State,
}

/// 届いたものの宛先: 届いたときの、割り当てと先の状態。
#[derive(Debug, Clone)]
pub(super) struct Aim {
    mapping: Arc<Mapping>,
    made: u64,
    touched: u64,
}

impl Aim {
    pub(super) fn mapping(&self) -> &Mapping {
        &self.mapping
    }

    /// この中身の割り当てが続くあいだ、変わらない番号。
    pub(super) const fn made(&self) -> u64 {
        self.made
    }

    /// 割り当ても先も、ほかの誰にも変えられないあいだ、変わらない番号。文書が替わっても、同じ番号は 2 度使わない。
    pub(super) const fn touched(&self) -> u64 {
        self.touched
    }
}

/// いまの文書の割り当て。
#[derive(Debug, Default)]
pub(super) struct Bindings {
    document: Option<DocumentId>,
    all: Vec<Binding>,
    /// 変わった回数。
    changes: u64,
}

impl Bindings {
    pub(super) const fn document(&self) -> Option<DocumentId> {
        self.document
    }

    /// いまの文書に合わせる。先の状態を変えたのが割り当て自身 (`own`) なら、宛先は古くならない。宛先が 1 つでも古くなったら真。
    pub(super) fn follow(&mut self, sight: &Sight<'_>, own: bool) -> bool {
        let mut stale = false;
        if self.document != Some(sight.document) {
            self.document = Some(sight.document);
            stale = !self.all.is_empty();
            self.all.clear();
        }
        let before = std::mem::take(&mut self.all);
        stale |= before.len() > sight.project.mappings.len();
        let mappings = sight.project.mappings.iter().zip(&sight.states);
        for (index, (mapping, state)) in mappings.enumerate() {
            let same = |binding: &&Binding| *binding.mapping == *mapping;
            // たいてい、並びは変わっていない。
            let known = before.get(index).filter(same);
            let known = known.or_else(|| before.iter().find(same));
            let kept = known.filter(|binding| own || binding.state == *state);
            if kept.is_none() {
                self.changes += 1;
                stale = true;
            }
            self.all.push(Binding {
                mapping: known.map_or_else(
                    || Arc::new(mapping.clone()),
                    |binding| Arc::clone(&binding.mapping),
                ),
                made: known.map_or(self.changes, |binding| binding.made),
                touched: kept.map_or(self.changes, |binding| binding.touched),
                state: *state,
            });
        }
        stale
    }

    /// `key` が動かす割り当て。同じ先に、決まった入力の割り当てと、どの入力でもよい割り当てがあれば、決まったほうだけ:
    /// 1 度動かして、同じ先が 2 度動くことはない。
    pub(super) fn aims(&self, key: &Key) -> Vec<Aim> {
        let driven = |own: &&Binding| key.drives(&own.mapping.source);
        let driven: Vec<&Binding> = self.all.iter().filter(driven).collect();
        let outdone = |own: &Binding| {
            own.mapping.source.input.is_none()
                && driven.iter().any(|other| {
                    other.mapping.source.input.is_some()
                        && other.mapping.target == own.mapping.target
                })
        };
        let aims = driven.iter().filter(|own| !outdone(own));
        aims.map(|own| Aim {
            mapping: Arc::clone(&own.mapping),
            made: own.made,
            touched: own.touched,
        })
        .collect()
    }

    /// 宛先が、まだそのままか。
    pub(super) fn has(&self, aim: &Aim) -> bool {
        self.all.iter().any(|own| own.touched == aim.touched)
    }

    /// 割り当て `mapping` の、番号 `made` の中身が、まだあるか。
    pub(super) fn has_made(&self, mapping: MappingId, made: u64) -> bool {
        let mut all = self.all.iter();
        all.any(|own| own.mapping.id == mapping && own.made == made)
    }

    pub(super) fn has_id(&self, id: MappingId) -> bool {
        self.all.iter().any(|own| own.mapping.id == id)
    }
}
