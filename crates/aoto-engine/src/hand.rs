//! アルペジエーターのための、トラックごとの「いま押さえている鍵」。
//!
//! クリップのノートと違って、弾く鍵は前もって分からないので、ここだけは状態を持つ: どの鍵を、いつから押さえているか。
//! ステップの頭がどこか、どの音を選ぶかは、クリップと同じ式 ([`crate::notes`]) で決まる。
//!
//! # 時計
//!
//! 曲が動いていれば、曲の位置で数える: ステップは、クリップや、ほかのトラックとそろう。ループを折り返しても、頭出しをしても、
//! ステップの頭は曲の位置で決まる。鳴っている音の残りの長さは変えない。
//!
//! 曲が止まっていても (カウントインのあいだも) 鳴る: そのときのテンポで、自分で進む。何も押さえていないところで弾いた最初の鍵が
//! ステップの頭になるので、弾いたらすぐ鳴る。曲を止めたときは、止めた位置からそのまま続く。
//!
//! # 離した鍵
//!
//! まだ 1 度もステップで読んでいない鍵は、離しても、次のステップで 1 度は鳴る。ホールドなら、離した鍵も、次に弾き始める
//! (どの鍵も押さえていないところで弾く) まで読み続ける。入力がなくなった、すべて止める、アームを外した、文書を替えたときは、
//! ホールドしていても捨てる。

use crate::live::{Group, Strike};
use crate::notes::Tones;
use crate::plan::steps::FINGERS;

/// 押さえている鍵 1 つ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Finger {
    pub(crate) strike: Strike,
    pub(crate) bend: f64,
    /// 弾いた時刻 (弾いた音の時計の tick)。
    on: i64,
    /// 押さえているか (ペダルで伸びているものを含む)。
    down: bool,
    /// ステップで、1 度は読んだか。
    read: bool,
    /// 何番めのひと続き (どの鍵も押さえていないところで弾き始めてから、すべて離すまで) か。
    phrase: u64,
}

/// トラック 1 つの、押さえている鍵 (弾いた順)。
#[derive(Debug)]
pub(crate) struct Hand {
    fingers: Vec<Finger>,
    /// ステップで読んだうち、いちばん新しい鍵を弾いた時刻 (その鍵は、もう離れているかもしれない)。
    last: i64,
    /// いまのひと続きの番号。
    phrase: u64,
}

impl Hand {
    /// 確保するのは、ここだけ。
    pub(crate) fn new() -> Self {
        Self {
            fingers: Vec::with_capacity(FINGERS),
            last: i64::MIN,
            phrase: 0,
        }
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.fingers.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.fingers.clear();
        self.last = i64::MIN;
    }

    /// 時刻 `now` に鍵を押した。いっぱいなら、離した鍵、その次に古い鍵を捨てる。
    pub(crate) fn press(&mut self, strike: Strike, bend: f64, now: i64) {
        if !self.fingers.iter().any(|own| own.down) {
            // 新しく弾き始めた: ホールドしていた鍵は、ここまで。
            self.fingers.retain(|own| !own.read);
            self.phrase += 1;
        }
        if self.fingers.len() >= FINGERS {
            let up = self.fingers.iter().position(|own| !own.down);
            self.fingers.remove(up.unwrap_or(0));
        }
        self.fingers.push(Finger {
            strike,
            bend,
            on: now,
            down: true,
            read: false,
            phrase: self.phrase,
        });
    }

    /// 鍵を離した。`stepped` でなければ、覚えておくものはない。
    pub(crate) fn release(&mut self, index: usize, tag: u64, stepped: bool) {
        let mut fingers = self.fingers.iter_mut();
        let own = fingers.find(|own| (own.strike.index, own.strike.tag) == (index, tag));
        if let Some(own) = own {
            own.down = false;
        }
        if !stepped {
            self.fingers.retain(|own| own.down);
        }
    }

    /// `whose` の鍵を、ホールドしていても捨てる。捨てたものがあれば真。
    pub(crate) fn drop(&mut self, whose: Group) -> bool {
        let before = self.fingers.len();
        self.fingers.retain(|own| !whose.has(own.strike.tag));
        self.fingers.len() < before
    }

    /// `whose` の鍵のベンドが変わった。
    pub(crate) fn bend(&mut self, whose: Group, bend: f64) {
        for own in &mut self.fingers {
            if whose.has(own.strike.tag) {
                own.bend = bend;
            }
        }
    }

    pub(crate) fn shift(&mut self, by: i64) {
        self.last = self.last.saturating_add(by);
        for own in &mut self.fingers {
            own.on = own.on.saturating_add(by);
        }
    }

    /// 鳴らし方が、ステップかどうかで変わった。押さえている鍵だけを残し、まだ読んでいないものとして扱う。
    pub(crate) fn restart(&mut self) -> &[Finger] {
        self.fingers.retain(|own| own.down);
        for own in &mut self.fingers {
            own.read = false;
        }
        &self.fingers
    }

    /// ステップで、時刻 `at` までに弾いた鍵を、弾いた順に `tones` に入れる。読むものがあれば、その中でいちばん新しい鍵と、
    /// いちばん新しく弾いた時刻を返す。
    /// 離した鍵は、`hold` でなければ、読んだら捨てる。
    pub(crate) fn read(&mut self, at: i64, hold: bool, tones: &mut Tones) -> Option<(Finger, i64)> {
        self.fingers.retain(|own| hold || own.down || !own.read);
        let mut newest = None;
        for own in self.fingers.iter_mut().filter(|own| own.on <= at) {
            tones.add(i32::from(own.strike.pitch), own.strike.velocity);
            own.read = true;
            self.last = self.last.max(own.on);
            newest = Some(*own);
        }
        // ホールドで残すのは、いちばん新しいひと続きだけ: 1 ステップのあいだに弾いて離した前のひと続きも、1 度鳴ったら終わり。
        let phrase = newest.map(|own| own.phrase);
        self.fingers.retain(|own| {
            let newest = hold && Some(own.phrase) == phrase;
            newest || own.down || !own.read
        });
        newest.map(|own| (own, self.last))
    }
}
