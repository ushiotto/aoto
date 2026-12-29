//! トラックの音を、チェーンを出たところで取り出すための、プロジェクトの写し。
//!
//! エンジンに、新しい取り出し口は要らない: ストリップが何もしなければ、ストリップのあとの音 (ステム) が、チェーンを出た音。

use crate::command::CommandError;
use crate::envelope::{Automated, Envelope, EnvelopeTarget};
use crate::ids::{TrackId, TrackRef};
use crate::mixer::{Master, Strip};
use crate::project::{Clip, Project, Track};
use crate::routing::feeding;

impl Clip {
    /// トラックの音量・パン・センドを動かす線があるか。
    #[must_use]
    pub fn moves_the_strip(&self) -> bool {
        let of_chain = |own: &Envelope| matches!(own.target, EnvelopeTarget::DeviceParam { .. });
        !self.envelopes.iter().all(of_chain)
    }
}

impl Project {
    /// 音を取り出せるトラック: クリップを持つもの。
    ///
    /// # Errors
    ///
    /// ないとき、リターンかグループのとき。
    pub fn track_to_bounce(&self, track: TrackRef) -> Result<&Track, CommandError> {
        self.clip_track(track)
    }

    /// `track` のステムが、チェーンを出たところの音になる写し。
    ///
    /// - `track` は、音量・パンが初めの値で、ミュートもセンドもなく、マスターへ出る。それを動かす線と LFO もない。
    /// - 残すのは、`track` に音が着くもの (鍵と、そこへ入るもの) だけ。鍵のミュートは、そのまま: そこへ入る音に効く。
    /// - ソロは、どこにもない。ほかのトラックがソロでも、音は変わらない。
    #[must_use]
    pub fn up_to_chain(&self, track: TrackId) -> Self {
        let kept = feeding(self, track);
        let mut own = self.clone();
        own.master = Master::default();
        own.mappings.clear();
        own.tracks.retain(|it| kept.contains(&it.id));
        for it in &mut own.tracks {
            it.strip.soloed = false;
            // `track` の行き先は、ここで必ず外れる: 音が `track` へ戻る道はない。
            it.output = it.output.filter(|to| kept.contains(to));
            it.sends.retain(|send| kept.contains(&send.to));
            let is_source = it.id == track;
            if is_source {
                it.strip = Strip::default();
            }
            it.keep_moving(|target| match target {
                EnvelopeTarget::DeviceParam { .. } => true,
                EnvelopeTarget::TrackMix { .. } => !is_source,
                EnvelopeTarget::SendLevel { to } => kept.contains(to),
            });
        }
        own
    }
}

impl Track {
    /// `keeps` の選ぶ先のほかを動かす、線 (クリップのものも、曲のものも) と LFO の量を外す。
    fn keep_moving(&mut self, keeps: impl Fn(&Automated) -> bool) {
        let slots = self.clips.iter_mut().flatten();
        let song = self.song.iter_mut().map(|it| &mut it.clip);
        for clip in slots.chain(song) {
            clip.envelopes.retain(|own| keeps(&own.target));
        }
        self.lines.retain(|own| keeps(&own.target));
        for lfo in &mut self.lfos {
            lfo.targets.retain(|own| keeps(&own.target));
        }
    }
}
