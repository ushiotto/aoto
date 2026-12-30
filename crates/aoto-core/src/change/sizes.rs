//! 履歴に入る中身の、大きさの見積もり。

use crate::audio_clip::AudioClip;
use crate::envelope::Envelope;
use crate::lfo::Lfo;
use crate::macros::{Macro, MacroTarget};
use crate::pads::Pad;
use crate::project::Clip;
use crate::racks::{Rack, RackChain};
use crate::song::Placement;

pub(super) fn clip_heap_bytes(clip: &Clip) -> usize {
    let envelopes = clip.envelopes.iter().map(Envelope::heap_bytes);
    clip.name.len()
        + clip.audio().map_or(0, AudioClip::heap_bytes)
        + size_of_val(clip.notes())
        + size_of_val(clip.envelopes.as_slice())
        + envelopes.sum::<usize>()
}

pub(super) fn placement_bytes(placement: &Placement) -> usize {
    size_of::<Placement>() + clip_heap_bytes(&placement.clip)
}

pub(super) fn lfo_bytes(lfo: &Lfo) -> usize {
    size_of::<Lfo>() + size_of_val(lfo.targets.as_slice())
}

pub(super) fn racks_bytes(racks: &[Rack]) -> usize {
    let chains = racks.iter().flat_map(|rack| &rack.chains);
    let chains = chains
        .map(|own| size_of::<RackChain>() + own.name.len() + size_of_val(own.devices.as_slice()));
    let macros = racks.iter().flat_map(|rack| &rack.macros);
    let macros = macros.map(|own| {
        size_of::<Macro>() + own.name.len() + own.targets.len() * size_of::<MacroTarget>()
    });
    size_of_val(racks) + chains.sum::<usize>() + macros.sum::<usize>()
}

pub(super) fn pad_bytes(pad: &Pad) -> usize {
    size_of::<Pad>() + pad.name.len()
}
