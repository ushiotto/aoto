//! 線が動かしている先の、いま鳴っている値 ([`Lines`])。つまみは、しまってある値ではなく、ここから始まる (#585)。

use aoto_core::{BeatRange, Beats, LineTarget, Mapping, Moment, Movers, ParamValue};
use aoto_ipc::Heard;

use crate::App;

/// 音声スレッドが最後に書いた位置と、それに合わせた再生の状態。位置は音声の 1 ブロックまで古く、動きは当てるまで待つので、急な線では、
/// そのあいだに線が動いたぶんだけ、聞こえている値とずれる。
pub(super) struct Lines {
    heard: Heard,
    movers: Movers,
    song: Beats,
}

impl Lines {
    /// いまの位置。音声の流れがないか、位置に関わる変更がまだ当たっていなければ `None`: どこにいるか分からない。
    pub(super) fn now(app: &App) -> Option<Self> {
        let heard = app.heard().filter(|heard| !heard.pending)?;
        let session = app.document().session();
        // 次に書くのがループの終わりちょうどなら、始まりへ折り返す ([`aoto_ipc::Playhead::of`] と同じ)。
        let range = session.project().transport.loop_range.active();
        let turns = range.filter(|own| heard.rolling && heard.position == own.end());
        Some(Self {
            movers: Movers::of(
                session.project(),
                &session.runtime_as_of(&heard.launches),
                &heard.launches,
            ),
            song: turns.map_or(heard.position, BeatRange::start),
            heard,
        })
    }

    /// `mapping` の先を線が動かしているなら、いまの値。
    pub(super) fn moving(&self, app: &App, mapping: &Mapping) -> Option<ParamValue> {
        let (track, target): (_, LineTarget) = mapping.line_target()?;
        let moment = Moment {
            project: app.document().session().project(),
            movers: &self.movers,
            song: self.song,
            rolling: self.heard.rolling,
        };
        moment.moving(track, target)
    }

    /// 読んだ時刻 (UNIX 時刻のミリ秒)。
    pub(super) const fn unix_ms(&self) -> u64 {
        self.heard.unix_ms
    }
}
