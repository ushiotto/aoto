//! ドラムのパッドの編集。

use crate::command::family::Pads;
use crate::command::CommandError;
use crate::history::Change;
use crate::ids::IdAllocator;
use crate::pads::NewPad;
use crate::project::Project;

impl Project {
    pub(super) fn plan_pads(
        &self,
        command: Pads<'_>,
        ids: &mut IdAllocator,
    ) -> Result<Vec<Change>, CommandError> {
        match command {
            Pads::PadAdd {
                track,
                note,
                asset,
                low,
                high,
                name,
            } => {
                let new = NewPad {
                    note: *note,
                    asset: *asset,
                    low: *low,
                    high: *high,
                    name: name.as_deref(),
                };
                self.pad_added(*track, new, ids)
            }
            Pads::PadRemove { track, pad } => self.pad_removed(*track, *pad),
            Pads::PadsClear { track } => self.pads_cleared(*track),
            Pads::PadRename { track, pad, name } => {
                self.pad_edited(*track, *pad, |own| own.name.clone_from(name))
            }
            Pads::PadSetKeys {
                track,
                pad,
                note,
                low,
                high,
            } => self.pad_edited(*track, *pad, |own| {
                own.note = *note;
                own.low = low.unwrap_or(own.low);
                own.high = high.unwrap_or(own.high);
            }),
            Pads::PadSetSample { track, pad, asset } => {
                let asset = asset.map(|asset| self.asset(asset)).transpose()?;
                let sample = asset.map(|asset| asset.id);
                self.pad_edited(*track, *pad, |own| own.sample = sample)
            }
            Pads::PadSetChain { track, pad, chain } => self.pad_chained(*track, *pad, *chain),
        }
    }
}
