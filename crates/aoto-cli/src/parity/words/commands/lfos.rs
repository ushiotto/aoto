//! LFOのコマンドの、CLI での書き方。

use super::*;

use aoto_core::family::Lfos;

pub(crate) fn lfos(command: Lfos<'_>) -> Line {
    match command {
        Lfos::LfoAdd { track, shape, rate } => ("lfo-add", vec![s(track), s(shape), s(rate)]),
        Lfos::LfoRemove { track, lfo } => ("lfo-remove", vec![s(track), s(lfo)]),
        Lfos::LfoSetShape { track, lfo, shape } => {
            ("lfo-set-shape", vec![s(track), s(lfo), s(shape)])
        }
        Lfos::LfoSetRate { track, lfo, rate } => ("lfo-set-rate", vec![s(track), s(lfo), s(rate)]),
        Lfos::LfoSetStart { track, lfo, start } => {
            ("lfo-set-start", vec![s(track), s(lfo), s(start)])
        }
        Lfos::LfoSetPhase { track, lfo, phase } => {
            ("lfo-set-phase", vec![s(track), s(lfo), s(phase)])
        }
        Lfos::LfoSetSeed { track, lfo, seed } => ("lfo-set-seed", vec![s(track), s(lfo), s(seed)]),
        Lfos::LfoSetDepth {
            track,
            lfo,
            target,
            depth,
        } => ("lfo-set-depth", vec![s(track), s(lfo), s(target), s(depth)]),
        Lfos::LfoClearTarget { track, lfo, target } => {
            ("lfo-clear-target", vec![s(track), s(lfo), s(target)])
        }
    }
}
