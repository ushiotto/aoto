//! 再生位置の知らせ。アプリが、依頼に答えるたびに添える ([`crate::View::playhead`]、CLI への応答の `playhead`)。
//!
//! 位置のための通信は、これだけ: フレームごと・拍ごとの知らせはない (待っていた起動が起きたときは、1 度だけ知らせる)。画面は、受け取った位置と時刻から、
//! テンポとループの範囲で先を求めて描く (`apps/desktop/src/logic/playhead.ts`)。

use aoto_core::{
    BarBeatTick, Beats, ClipId, LaunchReport, Override, Project, Runtime, SlotPhase, SlotState,
    SourceKind, TrackId, TrackSource,
};
use serde::{Deserialize, Serialize};

use crate::{DocumentId, Writing};

/// ある時点の再生位置。曲の位置と、止まっていないクリップそれぞれの位置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Playhead {
    /// 曲の頭からの拍 (0 が頭)。
    pub beats: f64,
    /// 同じ位置を、いまの拍子の 小節:拍:tick で (小節と拍は 1 始まり)。
    pub position: BarBeatTick,
    /// 曲が動いているか。再生を頼んであっても、カウントインを数えているあいだと、音声の流れがないあいだは、動いていない。
    pub rolling: bool,
    /// カウントインを数えているなら、その残り (拍)。数え終わったフレームから、曲が動く。数えていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub count_in_left: Option<f64>,
    /// この位置を読んだ時刻 (アプリの起動からのミリ秒)。音声スレッドが書いた位置を読んだときだけ付く。
    /// 付いていなければ、位置は「命じた位置」(`runtime.transport.position`) で、時刻から先を求めない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub at_ms: Option<u64>,
    /// 位置に関わる変更 (再生・停止・頭出し・テンポなど) が、まだ音声スレッドに届いていないか。真なら、位置・動いているか・
    /// 残りは、その変更の前のもの。届いたあとの位置は、画面には [`PlayheadChange`] で届き、CLI は `show` で読める。
    /// 偽なら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub pending: bool,
    /// 止まっていないスロット (待っている・鳴っている・止まるのを待っている) と、クリップの中の再生位置。
    /// 音声スレッドがまだ受け取っていない依頼は、始まる拍 (`target`) と頭の拍 (`origin`) が `null`。
    /// 何も鳴らず、何も待っていなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SlotState>>", optional))]
    pub slots: Vec<SlotState>,
    /// 曲から離れているか、離れようとしているトラックの、音の出所。ここにないトラックは、曲の配置を鳴らしている (いまの拍に配置がなければ、
    /// 鳴らない)。どのトラックも曲のままなら、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<TrackSource>>", optional))]
    pub sources: Vec<TrackSource>,
    /// 手で上書きした値。鳴っているクリップにエンベロープがあっても、いまは、つまみの値が鳴っている。`envelope-resume` か、
    /// そのトラックの次の起動か、`arrange-return` で終わる。なければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Override>>", optional))]
    pub overrides: Vec<Override>,
    /// つまみの動きを、エンベロープに書くところ。書くことになっておらず、書かなかったものもなければ、項目ごと出ない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub writing: Option<Box<Writing>>,
}

/// 再生位置の訂正。変更が音声スレッドに当たったあとで、画面に 1 度だけ届く (イベント `playhead_moved`)。
/// 待っていた起動・停止が起きたとき、流れが止まったとき・開き直したときも、1 度届く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlayheadChange {
    /// どの文書の、どの状態 ([`crate::View::sequence`]) の位置か。
    pub document: DocumentId,
    /// JSON では 10 進の文字列 ([`crate::View::sequence`] と同じ)。
    #[serde(with = "crate::decimal")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub sequence: u64,
    pub playhead: Playhead,
}

/// 音声スレッドが書いた位置を、制御側が読んだもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// 次に書くブロックの先頭の位置 (tick 未満は切り捨て)。
    pub position: Beats,
    pub rolling: bool,
    /// カウントインを数えているなら、その残り。
    pub count_in_left: Option<Beats>,
    /// 読んだ時刻 (アプリの起動からのミリ秒)。
    pub at_ms: u64,
    /// 同じ時刻を、UNIX 時刻のミリ秒で。頼む側の言う時刻 ([`crate::HandMove::at`]) と比べるのに使う。
    pub unix_ms: u64,
    /// 位置の粒: 音声の 1 ブロックの長さ (ミリ秒、切り上げ)。`position` は、これより新しくはならない。
    pub grain_ms: u64,
    /// 位置に関わる変更が、まだ当たっていないか ([`Playhead::pending`])。
    pub pending: bool,
    /// 起動の依頼をどこまで当て、何が鳴り、何が待っているか (位置と同じときに書かれたもの)。
    pub launches: LaunchReport,
}

impl Playhead {
    /// 曲の頭で、止まっている (時刻なし)。
    pub const AT_START: Self = Self {
        beats: 0.0,
        position: BarBeatTick {
            bar: 1,
            beat: 1,
            tick: 0,
        },
        rolling: false,
        count_in_left: None,
        at_ms: None,
        pending: false,
        slots: Vec::new(),
        sources: Vec::new(),
        overrides: Vec::new(),
        writing: None,
    };

    /// いま音を出しているクリップと、そのトラック。起動を待っているだけのものは入らず、止まるのを待っているものは入る。曲が
    /// 動いていなければ (カウントインのあいだも)、何もない。
    pub fn sounding(&self) -> impl Iterator<Item = (TrackId, ClipId)> + '_ {
        let slots = self.slots.iter().filter(|_| self.rolling);
        let slots = slots.filter(|slot| slot.phase != SlotPhase::Queued);
        slots.map(|slot| (slot.track, slot.clip))
    }

    /// `track` が曲を鳴らしているか。曲が止まっていても、曲の線 ([`aoto_core::Track::lines`]) は値を動かしている。
    #[must_use]
    pub fn is_on_the_song(&self, track: TrackId) -> bool {
        let mut sources = self.sources.iter();
        sources
            .find(|own| own.track == track)
            .is_none_or(|own| own.source == SourceKind::Song)
    }

    /// `project` の拍子で書いた再生位置。`heard` (音声スレッドが書いた位置) がなければ、`runtime` の命じた位置。
    #[must_use]
    pub fn of(project: &Project, runtime: &Runtime, heard: Option<Heard>) -> Self {
        let transport = runtime.transport();
        let position = heard
            .as_ref()
            .map_or(transport.position(), |heard| heard.position);
        let rolling = heard
            .as_ref()
            .map_or(transport.playing(), |heard| heard.rolling);
        // 音声スレッドが書くのは、次のブロックの先頭の位置。それがループの終わりちょうどなら、次のブロックの最初のフレームで
        // 始まりへ折り返す (終わりは範囲の外): 始まりとして見せる。
        let position = match project.transport.loop_range.active() {
            Some(range) if rolling && position == range.end() => range.start(),
            _ => position,
        };
        let untouched = LaunchReport::default();
        let launches = heard.as_ref().map_or(&untouched, |heard| &heard.launches);
        Self {
            slots: runtime.slots(project, launches, position),
            sources: runtime.sources(project, launches),
            overrides: runtime.overrides_as_of(launches),
            writing: None,
            beats: position.to_f64(),
            position: BarBeatTick::of(position, project.transport.time_signature),
            rolling,
            count_in_left: heard
                .as_ref()
                .and_then(|heard| heard.count_in_left)
                .map(Beats::to_f64),
            at_ms: heard.as_ref().map(|heard| heard.at_ms),
            pending: heard.is_some_and(|heard| heard.pending),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 線のあるクリップが鳴っているあいだに、次のクリップを予約しても、鳴っているのは前のほう。カウントインのあいだは、何も鳴らない。
    #[test]
    fn a_queued_clip_does_not_sound_and_a_stopping_one_does() {
        let project = aoto_core::Session::demo().project().clone();
        let track = &project.tracks[0];
        let clips: Vec<ClipId> = track.clips.iter().flatten().map(|clip| clip.id).collect();
        let slot = |clip, phase| SlotState {
            track: track.id,
            clip,
            phase,
            origin: None,
            target: None,
            position: None,
        };
        for phase in [SlotPhase::Playing, SlotPhase::Stopping] {
            let mut playhead = Playhead {
                rolling: true,
                slots: vec![slot(clips[0], phase), slot(clips[1], SlotPhase::Queued)],
                ..Playhead::AT_START
            };
            let sounding: Vec<_> = playhead.sounding().collect();
            assert_eq!(sounding, [(track.id, clips[0])]);
            playhead.rolling = false;
            assert_eq!(playhead.sounding().count(), 0);
        }
    }
}
