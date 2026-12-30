//! 演奏の印 ([`aoto_engine::marks`]) を、音声スレッドから制御側へ渡す列。録る 1 度につき 1 本。
//!
//! 制御側が、前もって確保した [`Scroll`] を頼みと一緒に渡し、コールバックは写すだけ。終わりの印を入れたか、やめるよう頼まれたら、
//! そのまま返す: コールバックは、確保も解放もしない。
//!
//! **大きさは、いちばん悪い場合から決める** ([`room`])。読むのは 50 ミリ秒ごとだが、デバイスを開き直すあいだは止まる。[`BEHIND_SECONDS`]
//! のあいだ 1 度も読まれず、すべてのトラックが、いちばん速いテンポで、いちばん短い間隔で替わり続け、ループも同じ間隔で折り返し、行もいちばん短い間隔で移っても、足りる。
//! それでも足りなければ、最後の 1 つを終わりの印 ([`TakeEnd::Crowded`]) にして、そこで終える。黙って落とすことはない。

use std::sync::Arc;

use aoto_core::{
    Beats, Bpm, SampleFrame, SampleRate, TakeEnd, TempoClock, MAX_BPM, MAX_TRACKS, MIN_FOLLOW,
    MIN_SCENE_FOLLOW,
};
use aoto_engine::marks::{most_marks, Marked, PlayedMark};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::audio::{Link, Progress};

/// 読む側が、これだけ止まっていてもよい秒数。
pub const BEHIND_SECONDS: u64 = 10;

/// 終えるときに、位置と印を読み直す回数の上限。
const TRIES: usize = 8;

/// 列の大きさ (印の数)。
#[must_use]
pub fn room(rate: SampleRate) -> usize {
    let clock = TempoClock::constant(Bpm::clamped(MAX_BPM), rate);
    let behind = u64::from(rate.hz()) * BEHIND_SECONDS;
    let turns = |every| {
        let shortest = clock.frame_at(every).get().max(1);
        usize::try_from(behind.div_ceil(shortest)).unwrap_or(usize::MAX)
    };
    // 行が移るたびに、すべてのトラックが替わる。
    let rows = MAX_TRACKS.saturating_mul(turns(MIN_SCENE_FOLLOW));
    let clips = (MAX_TRACKS + 1).saturating_mul(turns(MIN_FOLLOW));
    clips.saturating_add(rows).saturating_add(most_marks(rate))
}

/// 書く側。コールバックが持つ。
#[derive(Debug)]
pub struct Scroll {
    ring: Producer<PlayedMark>,
}

impl Scroll {
    /// 列を作る。確保は、ここで済ませる。
    #[must_use]
    pub fn new(room: usize) -> (Self, Consumer<PlayedMark>) {
        let (ring, reader) = RingBuffer::new(room.max(1));
        (Self { ring }, reader)
    }

    /// 印を 1 つ書く。返すのは、終わったか。
    #[must_use]
    pub fn write(&mut self, mark: &PlayedMark) -> bool {
        let ends = matches!(mark.what, Marked::Ended(_));
        // 最後の 1 つは、終わりのために空けてある。
        let full = !ends && self.ring.slots() <= 1;
        let what = if full {
            Marked::Ended(TakeEnd::Crowded)
        } else {
            mark.what
        };
        // 入らないことはない: 終わりの印のあとは、書かない。
        let _ = self.ring.push(PlayedMark { what, ..*mark });
        ends || full
    }
}

/// 読む側。制御側が持つ。
pub struct Reader {
    marks: Consumer<PlayedMark>,
    /// 印を書いている流れ。
    link: Arc<Link>,
    over: bool,
}

impl Reader {
    #[must_use]
    pub const fn new(marks: Consumer<PlayedMark>, link: Arc<Link>) -> Self {
        Self {
            marks,
            link,
            over: false,
        }
    }

    /// 届いている印。終わりの印は、必ず 1 度だけ、最後に出る: 書く側が、終わりを書かないまま壊れたら (デバイスがいなくなった、流れを
    /// 開き直した)、流れが最後に書いた位置で終わったことにする。
    pub fn read(&mut self) -> Vec<PlayedMark> {
        // 壊れたかを先に見る: そのあとで読めば、書かれたものは残らず読める。
        let left = self.marks.is_abandoned();
        let mut found: Vec<PlayedMark> = std::iter::from_fn(|| self.marks.pop().ok()).collect();
        self.over |= found
            .last()
            .is_some_and(|mark| matches!(mark.what, Marked::Ended(_)));
        if left && !self.over {
            found.push(self.end(TakeEnd::OutputLost, self.link.progress().as_ref()));
        }
        found
    }

    /// いま終える。流れが最後に書いた位置までを、演奏にする。もう終わっていたら、その終わりのまま。
    pub fn finish(mut self, why: TakeEnd) -> Vec<PlayedMark> {
        let mut found = Vec::new();
        // 位置を読んでから印を読むまでに折り返していると、位置は折り返す前のもの。新しい印がなくなるまで、読み直す
        // (印のあるコールバックが続くことは、まずない)。
        for _ in 0..TRIES {
            let progress = self.link.progress();
            let more = self.read();
            let settled = more.is_empty();
            found.extend(more);
            if self.over {
                break;
            }
            if settled {
                found.push(self.end(why, progress.as_ref()));
                break;
            }
        }
        if !self.over {
            // 位置が決まらない: 最後の印までを、演奏にする。
            let last = found.last().copied();
            found.extend(last.map(|mark| PlayedMark {
                what: Marked::Ended(why),
                ..mark
            }));
        }
        found
    }

    const fn end(&mut self, why: TakeEnd, progress: Option<&Progress>) -> PlayedMark {
        self.over = true;
        let (frame, beat) = match progress {
            Some(Progress { resume, .. }) => (resume.frame, resume.position.beats()),
            None => (SampleFrame::ZERO, Beats::ZERO),
        };
        PlayedMark {
            frame,
            beat,
            what: Marked::Ended(why),
        }
    }
}
