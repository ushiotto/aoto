//! 拍子・ループ・パンチ・メトロノームの編集。

use crate::change::Change;
use crate::command::family::Timeline;
use crate::command::CommandError;
use crate::project::Project;
use crate::time::TimeSignature;
use crate::transport::{check_count_in, check_metronome_level, TransportSettings};
use crate::value_error::ValueError;

impl Project {
    pub(super) fn plan_timeline(&self, command: Timeline<'_>) -> Result<Vec<Change>, CommandError> {
        match command {
            Timeline::TimeSignatureSet {
                numerator,
                denominator,
            } => {
                let time_signature =
                    TimeSignature::new(*numerator, *denominator).map_err(ValueError::from)?;
                Ok(self.retransport(|transport| transport.time_signature = time_signature))
            }
            Timeline::SignatureChangeSet {
                at,
                numerator,
                denominator,
            } => {
                let signature =
                    TimeSignature::new(*numerator, *denominator).map_err(ValueError::from)?;
                self.signature_set(*at, signature)
            }
            Timeline::SignatureChangeRemove { at } => self.signature_remove(*at),
            Timeline::SignatureChangeMove { from, to } => self.signature_move(*from, *to),
            Timeline::TempoChangeSet { at, bpm } => self.tempo_change_set(*at, *bpm),
            Timeline::TempoChangeRemove { at } => self.tempo_change_remove(*at),
            Timeline::TempoChangeMove { from, to } => self.tempo_change_move(*from, *to),
            Timeline::LoopSet { start, end } => {
                let (start, end) = self.span(*start, *end)?;
                Ok(self.retransport(|transport| {
                    transport.loop_range.start = start;
                    transport.loop_range.end = end;
                }))
            }
            Timeline::LoopSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.loop_range.enabled = *enabled))
            }
            Timeline::PunchSet { start, end } => {
                let (start, end) = self.span(*start, *end)?;
                Ok(self.retransport(|transport| {
                    transport.punch.start = start;
                    transport.punch.end = end;
                }))
            }
            Timeline::PunchSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.punch.enabled = *enabled))
            }
            Timeline::MetronomeSetEnabled { enabled } => {
                Ok(self.retransport(|transport| transport.metronome.enabled = *enabled))
            }
            Timeline::MetronomeSetLevel { db } => {
                check_metronome_level(*db)?;
                Ok(self.retransport(|transport| transport.metronome.level_db = *db))
            }
            Timeline::CountInSet { bars } => {
                check_count_in(*bars)?;
                Ok(self.retransport(|transport| transport.metronome.count_in_bars = *bars))
            }
        }
    }

    /// トランスポートの設定を `edit` で書き換える変更。
    fn retransport(&self, edit: impl FnOnce(&mut TransportSettings)) -> Vec<Change> {
        let mut after = self.transport;
        edit(&mut after);
        vec![Change::Transport {
            before: self.transport,
            after,
        }]
    }
}
