//! 拍子・ループ・メトロノームのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Timeline;

pub(crate) fn timeline(command: Timeline<'_>) -> Line {
    match command {
        Timeline::TimeSignatureSet {
            numerator,
            denominator,
        } => ("time-signature-set", vec![s(numerator), s(denominator)]),
        Timeline::SignatureChangeSet {
            at,
            numerator,
            denominator,
        } => (
            "signature-change-set",
            vec![s(at), s(numerator), s(denominator)],
        ),
        Timeline::SignatureChangeRemove { at } => ("signature-change-remove", vec![s(at)]),
        Timeline::SignatureChangeMove { from, to } => {
            ("signature-change-move", vec![s(from), s(to)])
        }
        Timeline::TempoChangeSet { at, bpm } => ("tempo-change-set", vec![s(at), s(bpm)]),
        Timeline::TempoChangeRemove { at } => ("tempo-change-remove", vec![s(at)]),
        Timeline::TempoChangeMove { from, to } => ("tempo-change-move", vec![s(from), s(to)]),
        Timeline::LoopSet { start, end } => ("loop-set", vec![s(start), s(end)]),
        Timeline::LoopSetEnabled { enabled } => ("loop-set-enabled", vec![s(enabled)]),
        Timeline::PunchSet { start, end } => ("punch-set", vec![s(start), s(end)]),
        Timeline::PunchSetEnabled { enabled } => ("punch-set-enabled", vec![s(enabled)]),
        Timeline::MetronomeSetEnabled { enabled } => ("metronome-set-enabled", vec![s(enabled)]),
        Timeline::MetronomeSetLevel { db } => ("metronome-set-level", vec![s(db)]),
        Timeline::CountInSet { bars } => ("count-in-set", vec![s(bars)]),
    }
}
