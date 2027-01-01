//! チェーンを出たあとの音量: トラックのチャンネルストリップ ([`Strip`]) と、マスター ([`Master`])。
//!
//! ```text
//! 音源 (モノラル) ─▶ 左右に写す ─▶ チェーン (ステレオ) ─▶ Strip: 音量 × パン × ミュート/ソロの門 ─┬▶ メーター
//!                                                                                              └▶ 32-bit float で和
//! 和 ─▶ Master: 音量 ─▶ マスターのチェーン ([`crate::chain::Chain::master`]) ─▶ メーター ─▶ (メトロノームを足す) ─▶ 出力
//! ```
//!
//! # パン
//!
//! 直線のバランス: 左は `min(1, 1 - pan)`、右は `min(1, 1 + pan)`。
//!
//! | パン | 左 | 右 |
//! | --- | --- | --- |
//! | -1 (L) | 1 | 0 |
//! | 0 (C) | 1 | 1 |
//! | 1 (R) | 0 | 1 |
//!
//! 中央がちょうど 0 dB: ストリップがなかった頃のプロジェクトは、1 ビットも変わらない。等パワーの法則 (中央で -3 dB) や、
//! それを 0 dB に持ち上げたもの (端で +3 dB) は使えない: 前者は中央の音が変わり、後者はパンを振ると大きくなる。
//! ステレオの音 (いまは作るデバイスがないが、チェーンは左右を別々に運ぶ) にも、同じ規則: 遠いほうの側を下げるだけで、
//! 左の音を右へ混ぜない。どの位置でも、どちらの側も 0 dB を超えて持ち上げない。
//!
//! # 動かしたとき
//!
//! 音量は dB、パンは位置、門 (聞こえるか) は 0 と 1 のあいだを、まっすぐ動く。かかる時間は、
//! 音量とパンが表 ([`aoto_core::MixDescriptor::smoothing`])、門が [`GATE`] (どれも 5 ms)。
//! 値は 1 フレームずつ進むので、ブロックの切り方によらない。
//!
//! 門が閉じているトラック (ミュート、ほかのトラックのソロ) も、発音とエフェクトは止めない: 開いたとき、
//! 閉じていなかったのと同じ場所の、同じ音が続く。
//!
//! 鳴っていなかったトラックの値は、向かう途中なしで効く (鳴り始めが、前の値から滑ってこない)。

use aoto_core::{Automated, MixParam, SampleRate, Smoothing};

use crate::chain::{db_to_gain, Frame, Smoothed};
use crate::envelope::{
    coast, glide, Cursor, Drive, Motion, Pace, Page, Reading, Trail, RUN, SHORTEST,
};
use crate::plan::RenderPlan;
use crate::route::SWITCH;

/// 門 (ミュートとソロ) が開く・閉じるのにかかる時間。
const GATE: Smoothing = Smoothing::Ramp { ms: 5 };

/// `param` が動くのにかかるフレーム数。
fn frames(param: MixParam, rate: SampleRate) -> u32 {
    param.descriptor().smoothing.frames(rate)
}

/// 計画の中のストリップ (エンジンが向かう目標値)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StripPlan {
    pub(crate) volume_db: f32,
    pub(crate) pan: f32,
    /// 聞こえるか (ミュートとソロから、制御側が決めておく: [`aoto_core::Project::heard`])。
    pub(crate) audible: bool,
}

/// パン `pan` (-1 から 1) の、左右の音量。
pub(crate) fn balance(pan: f64) -> Frame {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

/// 音量 `volume_db`、パン `pan`、門 `gate` の、左右の音量。
fn sides(volume_db: f64, pan: f64, gate: f64) -> Frame {
    let level = db_to_gain(volume_db) * gate;
    balance(pan).map(|side| level * side)
}

/// トラック 1 つの、ストリップの値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Strip {
    volume_db: Smoothed,
    pan: Smoothed,
    /// 門。1 で開いている (聞こえる)、0 で閉じている。
    gate: Smoothed,
    /// いまの値から作った、左右の音量。
    gains: Frame,
    /// 値が入っているか。鳴っていないトラックでは偽。
    live: bool,
    /// エンベロープを読むところ (音量、パン)。
    faders: [Cursor; 2],
    /// 通す音が何フレーム前から鳴っているかと、まだ何も通していないか ([`crate::chain`] のデバイスの置き場と同じ)。
    heard: u32,
    fresh: bool,
    /// 時計を読むところ。
    reading: Reading,
}

/// ストリップとセンドが、エンベロープを読むときに見るもの。
#[derive(Clone, Copy)]
pub(crate) struct Mix<'a> {
    pub(crate) drive: Option<Drive<'a>>,
    /// つまみの値。
    pub(crate) plan: &'a StripPlan,
    pub(crate) rate: SampleRate,
    pub(crate) paces: &'a Paces,
}

/// ストリップとセンドの値を追う速さ (サンプルレートで決まる)。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Paces {
    volume_db: Pace,
    pan: Pace,
}

impl Paces {
    pub(crate) fn new(rate: SampleRate) -> Self {
        let of = |param| Pace::of(Automated::TrackMix { param }, rate);
        Self {
            volume_db: of(MixParam::VolumeDb),
            pan: of(MixParam::Pan),
        }
    }

    /// センドの量を追う速さ。
    pub(crate) const fn level_db(&self) -> &Pace {
        &self.volume_db
    }
}

#[cfg(test)]
impl Strip {
    pub(crate) const fn value(&self, param: MixParam) -> f64 {
        match param {
            MixParam::VolumeDb => self.volume_db.current(),
            MixParam::Pan => self.pan.current(),
        }
    }
}

impl Mix<'_> {
    /// ストリップの音量かパンを動かすエンベロープか LFO があるか。
    fn moves_strip(&self) -> bool {
        self.drive.is_some_and(|drive| drive.moves_strip())
    }
}

/// 数の値 `value` 1 つを、エンベロープ `cursor` の 1 フレームぶん動かす。`stored` は、つまみの値。
pub(crate) fn step(
    value: &mut Smoothed,
    cursor: &mut Cursor,
    (drive, at, late): (Option<Drive<'_>>, usize, u32),
    (stored, moved, fresh): (f32, bool, bool),
    pace: &Pace,
) {
    match cursor.read(drive, at, late, || stored) {
        Motion::Still => value.advance(),
        Motion::Free => {
            value.release(stored, pace.ramp);
            value.advance();
        }
        Motion::At { value: now, jumps } => {
            let now = now.number().unwrap_or(stored);
            if fresh {
                value.snap(now);
                return;
            }
            if jumps || moved {
                value.hurry(pace.ramp);
            }
            value.chase(now, pace);
        }
    }
}

impl Strip {
    pub(crate) const FREE: Self = Self {
        volume_db: Smoothed::IDLE,
        pan: Smoothed::IDLE,
        gate: Smoothed::IDLE,
        gains: [0.0; 2],
        live: false,
        faders: [
            Cursor::new(Automated::TrackMix {
                param: MixParam::VolumeDb,
            }),
            Cursor::new(Automated::TrackMix {
                param: MixParam::Pan,
            }),
        ],
        heard: 0,
        fresh: true,
        reading: Reading::at(0),
    };

    /// 鳴り終わった。次に鳴るときは、そのときの値から始まる。
    pub(crate) const fn clear(&mut self) {
        self.live = false;
    }

    /// 鳴っているものがない: 音量は、向かう途中なしで、つまみの値か線の値になる。
    fn renew(&mut self, volume_db: f32) {
        if self.live {
            self.faders.iter_mut().for_each(Cursor::reset);
            self.fresh = true;
            self.volume_db.aim(volume_db, 0);
        }
    }

    /// 読む線がない: 前に読んだ計画のことは忘れる。
    fn unhook(&mut self) {
        self.faders.iter_mut().for_each(Cursor::forget);
    }

    /// マスターの音量の読み方が、いままでと同じか: 線と LFO から前のフレームで読んだ値も、読むところも。
    fn keeps(&self, plan: &RenderPlan, speed: f64) -> bool {
        let [volume, _] = &self.faders;
        volume.keeps(
            (plan.master_lanes(), speed),
            plan.master_mods(),
            plan.master_db(),
        ) && (self.fresh || self.reading.aims_at(plan.mixed_after()))
    }

    /// ブロックの先頭で、値を `plan` へ向かわせる。同じ目標を何度言っても、1 度と同じ。
    pub(crate) fn settle(&mut self, plan: &StripPlan, rate: SampleRate) {
        let gate = if plan.audible { 1.0 } else { 0.0 };
        if self.live {
            // エンベロープが動かしている値は、つまみでは動かない。
            let [volume, side] = &self.faders;
            if !volume.is_driven() {
                self.volume_db
                    .aim(plan.volume_db, frames(MixParam::VolumeDb, rate));
            }
            if !side.is_driven() {
                self.pan.aim(plan.pan, frames(MixParam::Pan, rate));
            }
            self.gate.aim(gate, GATE.frames(rate));
        } else {
            self.volume_db.snap(plan.volume_db);
            self.pan.snap(plan.pan);
            self.gate.snap(gate);
            self.live = true;
            self.faders.iter_mut().for_each(Cursor::reset);
            (self.heard, self.fresh) = (0, true);
        }
        self.tune();
    }

    /// 鳴り始めたところ。入ってくる音は、`heard` フレーム前から鳴っている。
    pub(crate) const fn begin(&mut self, heard: u32) {
        self.heard = heard;
    }

    /// 通している音が、何フレーム前から鳴っているか。時計は、それより前を読まない。
    pub(crate) const fn heard(&self) -> u32 {
        self.heard
    }

    /// 向かう途中の値があるか。なければ、無音を通しても、何も変わらない。
    pub(crate) const fn ramping(&self) -> bool {
        let [volume, pan] = &self.faders;
        self.volume_db.ramping()
            || self.pan.ramping()
            || self.gate.ramping()
            || volume.is_driven()
            || pan.is_driven()
    }

    /// 主な出力のほかの道が持つ、自分のフェーダー: 音の遅れが出力と違うので、同じ線を別の時刻に読む。センド (`send`) の門は、
    /// いつも開いている。
    pub(crate) fn own_fader(mut self, send: bool, reading: Reading) -> Self {
        self.reading = reading;
        if send {
            self.gate.snap(1.0);
        }
        self.tune();
        self
    }

    /// 音量を、線か LFO が動かしているか。
    const fn is_driven(&self) -> bool {
        let [volume, _] = &self.faders;
        volume.is_driven()
    }

    /// 時計を読むところを、`late` フレーム前へ向かわせる。
    const fn aim(&mut self, late: u32) {
        if self.fresh {
            self.reading = Reading::at(late);
        } else {
            self.reading.aim(late);
        }
    }

    /// エンベロープを読まずに `frames` フレーム通した。時計を読むところは、読んだのと同じだけ進む。
    pub(crate) fn skip(&mut self, frames: usize, late: u32, rate: SampleRate) {
        if frames == 0 {
            return;
        }
        self.aim(late);
        self.reading.skip(frames, SWITCH.frames(rate));
        self.heard = (self.heard).saturating_add(u32::try_from(frames).unwrap_or(u32::MAX));
        self.fresh = false;
    }

    /// 1 フレーム進める。エンベロープの値は、`late` フレーム前の時計で読む。
    pub(crate) fn drive(&mut self, mix: &Mix<'_>, at: usize, late: u32) {
        self.aim(late);
        let moved = self.reading.step(SWITCH.frames(mix.rate));
        let from = (mix.drive, at, self.reading.now().min(self.heard));
        let before = [self.volume_db, self.pan, self.gate].map(|own| own.current().to_bits());
        let [volume, pan] = &mut self.faders;
        let own = (mix.plan.volume_db, moved, self.fresh);
        step(&mut self.volume_db, volume, from, own, &mix.paces.volume_db);
        let own = (mix.plan.pan, moved, self.fresh);
        step(&mut self.pan, pan, from, own, &mix.paces.pan);
        self.gate.advance();
        self.heard = self.heard.saturating_add(1);
        self.fresh = false;
        let after = [self.volume_db, self.pan, self.gate].map(|own| own.current().to_bits());
        if before != after {
            self.tune();
        }
    }

    /// `at` フレームめから `gains` の長さだけ進めて、フレームごとの左右の音量を書く。[`Self::drive`] をその数だけ呼んだのと同じで、
    /// まとめて読めるところは、値 1 つずつまとめて読む ([`glide`])。返すのは、量の変わったフレーム。
    /// `gains` は [`RUN`] フレームまで。
    pub(crate) fn drive_all(
        &mut self,
        mix: &Mix<'_>,
        at: usize,
        late: u32,
        gains: &mut [Frame],
    ) -> u32 {
        self.aim(late);
        let len = gains.len();
        let now = self.reading.now();
        let steady = self.reading.is_settled() && now <= self.heard && !self.fresh;
        let drive = mix.drive.filter(|_| steady && len >= SHORTEST);
        let Some(drive) = drive else {
            let mut moved = 0;
            for (index, place) in gains.iter_mut().enumerate() {
                let before = self.gains;
                self.drive(mix, at + index, late);
                *place = self.gains;
                moved |= u32::from(*place != before) << index;
            }
            return moved;
        };
        let mut page = Page::blank();
        page.open(&drive, at, now, len);
        let mut rows: [Trail; 3] = [[0.0; RUN]; 3];
        let [volume, pan, gate] = rows.each_mut().map(|row| row.get_mut(..len));
        let [on_volume, on_pan] = &mut self.faders;
        let moved = glide(
            &mut self.volume_db,
            on_volume,
            (&drive, &mut page),
            mix.plan.volume_db,
            Some(&mix.paces.volume_db),
            volume.unwrap_or_default(),
        ) | glide(
            &mut self.pan,
            on_pan,
            (&drive, &mut page),
            mix.plan.pan,
            Some(&mix.paces.pan),
            pan.unwrap_or_default(),
        ) | coast(&mut self.gate, gate.unwrap_or_default());
        let [volume, pan, gate] = &rows;
        let values = volume.iter().zip(pan).zip(gate);
        for (index, (place, ((volume, pan), gate))) in gains.iter_mut().zip(values).enumerate() {
            if moved >> index & 1 == 1 {
                self.gains = sides(*volume, *pan, *gate);
            }
            *place = self.gains;
        }
        self.reading.skip(len, SWITCH.frames(mix.rate));
        self.heard = (self.heard).saturating_add(u32::try_from(len).unwrap_or(u32::MAX));
        moved
    }

    /// エンベロープを読むか (読んだ値が、まだ残っているか)。
    pub(crate) fn follows(&self, mix: &Mix<'_>) -> bool {
        mix.moves_strip() || self.faders.iter().any(Cursor::is_driven)
    }

    /// [`process`](Self::process) と同じだが、エンベロープがあれば、`late` フレーム前の時計で読んでかける。
    pub(crate) fn process_with(&mut self, mix: &Mix<'_>, late: u32, buf: &mut [Frame]) {
        if !self.follows(mix) {
            self.skip(buf.len(), late, mix.rate);
            self.process(buf);
            return;
        }
        let mut gains = [[0.0; 2]; RUN];
        for (index, piece) in buf.chunks_mut(RUN).enumerate() {
            let gains = gains.get_mut(..piece.len()).unwrap_or_default();
            self.drive_all(mix, index * RUN, late, gains);
            for (frame, gains) in piece.iter_mut().zip(gains) {
                scale(frame, *gains);
            }
        }
    }

    fn tune(&mut self) {
        self.gains = sides(
            self.volume_db.current(),
            self.pan.current(),
            self.gate.current(),
        );
    }

    /// 1 フレーム進める。
    pub(crate) fn advance(&mut self) {
        self.volume_db.advance();
        self.pan.advance();
        self.gate.advance();
        self.tune();
    }

    /// 音量とパンだけの、左右の音量 (門は入らない)。あとから送るセンドがかける: ミュートとソロで開くかは、
    /// 出力とセンドで違う ([`aoto_core::Project::heard`])。
    pub(crate) fn fader(&self) -> Frame {
        let level = db_to_gain(self.volume_db.current());
        balance(self.pan.current()).map(|side| level * side)
    }

    pub(crate) fn process(&mut self, buf: &mut [Frame]) {
        let mut rest = buf.iter_mut();
        while self.ramping() {
            let Some(frame) = rest.next() else {
                return;
            };
            self.advance();
            scale(frame, self.gains);
        }
        let gains = self.gains;
        for frame in rest {
            scale(frame, gains);
        }
    }
}

pub(crate) fn scale(frame: &mut Frame, gains: Frame) {
    for (sample, gain) in frame.iter_mut().zip(gains) {
        *sample *= gain;
    }
}

/// マスターの値を合わせるとき、鳴っているものがあるか。なければ、何が起きたところか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quiet {
    /// 鳴っている。
    Sounding,
    /// 無音で、計画が替わっただけ。
    Replaced,
    /// 無音で、曲の位置か、鳴らすクリップが替わった (止まっていた曲が動きだした)。
    Moved,
}

/// マスターの音量。鳴っているものがないときに動かした値は、向かう途中なしで効く (トラックのストリップと同じ:
/// 次の音の鳴り始めが、前の音量から滑ってこない)。
pub(crate) struct Master {
    /// 音量を持つストリップ。パンは真ん中、門は開いたまま。
    fader: Strip,
    gain: f64,
}

impl Master {
    pub(crate) const FREE: Self = Self {
        fader: Strip::FREE,
        gain: 1.0,
    };

    /// 音量が `volume_db` のときの、ストリップの値。
    pub(crate) const fn plan(volume_db: f32) -> StripPlan {
        StripPlan {
            volume_db,
            pan: 0.0,
            audible: true,
        }
    }

    /// 次の値は、向かう途中なしで効く (再生を頭に戻した、別の文書に替わった、すべてのトラックが鳴り終わった)。
    pub(crate) const fn clear(&mut self) {
        self.fader.clear();
    }

    /// 計画が替わったブロックの先頭で、値を `plan` のものへ向かわせる。鳴っているものがなければ ([`Quiet`])、
    /// 新しい値は、向かう途中なしで効く。同じ目標を何度言っても、1 度と同じ。線が動かしている値は、つまみでは動かない。
    /// `speed` は [`crate::envelope::Drive::speed`]。
    pub(crate) fn settle(
        &mut self,
        (plan, speed): (&RenderPlan, f64),
        rate: SampleRate,
        quiet: Quiet,
    ) {
        let volume_db = plan.master_db();
        let begins = !self.fader.live;
        match quiet {
            Quiet::Sounding => {}
            // 線の値がいままでと同じなら、線の飛んだところをつないでいる途中も、そのまま続ける: 中身が同じ計画がもう 1 度
            // 届いただけで、つなぎを飛ばさない。
            Quiet::Replaced if self.fader.keeps(plan, speed) => {
                if !self.fader.is_driven() {
                    self.fader.volume_db.aim(volume_db, 0);
                }
            }
            Quiet::Replaced | Quiet::Moved => self.fader.renew(volume_db),
        }
        self.steer(volume_db, rate);
        if quiet == Quiet::Moved {
            // 鳴っているものはなく、ここから鳴る音は、これより前の線を通らない。遅れて着くまでは、ここの値で待つ: 前の値から滑らない。
            self.fader.begin(0);
        } else if begins {
            // 音が着くまでの遅れは、時計の側が知っている ([`crate::envelope::Score`])。
            self.fader.begin(u32::MAX);
        }
    }

    fn steer(&mut self, volume_db: f32, rate: SampleRate) {
        self.fader.settle(&Self::plan(volume_db), rate);
        self.gain = db_to_gain(self.fader.volume_db.current());
    }

    /// 和 `out` に音量をかける。0 dB を超えても止めない。ちょうど 0 dB なら、和をそのまま出す。線があれば、`late` フレーム前の
    /// 時計で読んだ値をかける。
    pub(crate) fn process(&mut self, mix: &Mix<'_>, late: u32, out: &mut [f32]) {
        let out = out.as_chunks_mut::<2>().0;
        if self.fader.follows(mix) {
            let mut gains = [[0.0; 2]; RUN];
            for (index, piece) in out.chunks_mut(RUN).enumerate() {
                let gains = gains.get_mut(..piece.len()).unwrap_or_default();
                self.fader.drive_all(mix, index * RUN, late, gains);
                for (frame, [gain, _]) in piece.iter_mut().zip(gains) {
                    attenuate(frame, *gain);
                }
            }
            self.gain = db_to_gain(self.fader.volume_db.current());
            return;
        }
        self.fader.unhook();
        self.fader.skip(out.len(), late, mix.rate);
        let mut frames = out.iter_mut();
        while self.fader.volume_db.ramping() {
            let Some(frame) = frames.next() else {
                return;
            };
            self.fader.volume_db.advance();
            self.gain = db_to_gain(self.fader.volume_db.current());
            attenuate(frame, self.gain);
        }
        if self.gain.to_bits() != 1.0f64.to_bits() {
            for frame in frames {
                attenuate(frame, self.gain);
            }
        }
    }
}

fn attenuate(frame: &mut [f32; 2], gain: f64) {
    for sample in frame {
        *sample = crate::to_sample(f64::from(*sample) * gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 5 ms が 240 フレームになるレート。
    const RATE: SampleRate = SampleRate::clamped(48_000);

    fn plan(volume_db: f32, pan: f32, audible: bool) -> StripPlan {
        StripPlan {
            volume_db,
            pan,
            audible,
        }
    }

    /// 1.0 が並んだ音を通す。出てくるのは、左右の音量そのもの。
    fn gains(strip: &mut Strip, plan: &StripPlan, sizes: &[usize]) -> Vec<Frame> {
        let mut heard = Vec::new();
        for size in sizes {
            strip.settle(plan, RATE);
            let mut block = vec![[1.0; 2]; *size];
            strip.process(&mut block);
            heard.extend(block);
        }
        heard
    }

    #[test]
    fn the_pan_law_is_exact_at_left_centre_and_right_and_never_boosts() {
        for (pan, expected) in [
            (-1.0f32, [1.0, 0.0]),
            (-0.5, [1.0, 0.5]),
            (0.0, [1.0, 1.0]),
            (0.25, [0.75, 1.0]),
            (1.0, [0.0, 1.0]),
        ] {
            assert_eq!(balance(f64::from(pan)), expected, "{pan}");
            let heard = gains(&mut Strip::FREE.clone(), &plan(0.0, pan, true), &[3]);
            assert_eq!(heard, [expected; 3], "{pan}");
        }
        for step in -100..=100 {
            let sides = balance(f64::from(step) / 100.0);
            assert!(sides.iter().all(|side| (0.0..=1.0).contains(side)));
            assert!(sides.contains(&1.0), "近いほうの側は、いつも 0 dB");
        }
    }

    #[test]
    fn a_stereo_source_is_balanced_without_moving_one_side_into_the_other() {
        let mut strip = Strip::FREE;
        strip.settle(&plan(0.0, 1.0, true), RATE);
        let mut block = [[0.5, 0.25]];
        strip.process(&mut block);
        assert_eq!(block, [[0.0, 0.25]]);
    }

    #[test]
    fn every_change_ramps_for_its_frames_and_does_not_depend_on_the_blocks() {
        for (from, to) in [
            (plan(0.0, 0.0, true), plan(-12.0, 0.0, true)),
            (plan(0.0, -1.0, true), plan(0.0, 1.0, true)),
            (plan(-3.0, 0.5, true), plan(-3.0, 0.5, false)),
            (plan(0.0, 0.0, false), plan(6.0, -0.5, true)),
        ] {
            let run = |sizes: &[usize]| {
                let mut strip = Strip::FREE;
                let before = gains(&mut strip, &from, &[10]);
                (before, gains(&mut strip, &to, sizes))
            };
            let (before, heard) = run(&[300]);
            let settled = gains(&mut Strip::FREE.clone(), &to, &[1])[0];
            assert_eq!(heard[239..], [settled; 61], "{to:?}");
            assert_ne!(heard[238], settled, "{to:?}");
            // 途中に飛びがない: どちらの側も、1 フレームに動くのは全体のごく一部。
            let mut previous = before[9];
            for frame in &heard {
                for (now, was) in frame.iter().zip(previous) {
                    assert!((now - was).abs() < 0.02, "{to:?}: {was} → {now}");
                }
                previous = *frame;
            }
            assert_eq!(run(&[1, 99, 7, 133, 60]).1, heard, "{to:?}");
        }
    }

    #[test]
    fn a_strip_that_was_not_sounding_starts_at_its_value() {
        let mut strip = Strip::FREE;
        gains(&mut strip, &plan(0.0, 0.0, true), &[10]);
        strip.clear();
        let heard = gains(&mut strip, &plan(0.0, 1.0, true), &[2]);
        assert_eq!(heard, [[0.0, 1.0]; 2]);
    }

    /// 線のないマスターを通す。
    fn unlined(master: &mut Master, out: &mut [f32]) {
        let mix = Mix {
            drive: None,
            plan: &Master::plan(0.0),
            rate: RATE,
            paces: &Paces::new(RATE),
        };
        master.process(&mix, 0, out);
    }

    #[test]
    fn the_master_scales_without_a_ceiling_and_leaves_zero_db_alone() {
        let mut master = Master::FREE;
        master.steer(0.0, RATE);
        let mut sum = [3.5f32, -7.25, 1e-3, f32::MIN_POSITIVE];
        unlined(&mut master, &mut sum);
        assert_eq!(sum, [3.5, -7.25, 1e-3, f32::MIN_POSITIVE]);
        master.clear();
        master.steer(6.0, RATE);
        unlined(&mut master, &mut sum);
        assert!((f64::from(sum[0]) - 3.5 * db_to_gain(6.0)).abs() < 1e-6);
        assert!(sum[1] < -14.0);
    }

    #[test]
    fn the_master_ramps_the_same_way_however_the_blocks_are_cut() {
        let run = |sizes: &[usize]| {
            let mut master = Master::FREE;
            master.steer(0.0, RATE);
            let mut heard = Vec::new();
            for size in sizes {
                master.steer(-6.0, RATE);
                let mut block = vec![1.0f32; size * 2];
                unlined(&mut master, &mut block);
                heard.extend(block);
            }
            heard
        };
        let whole = run(&[300]);
        assert_eq!(run(&[1, 99, 7, 133, 60]), whole);
        assert!(whole[0] < 1.0 && whole[0] > 0.99);
        let arrived = crate::to_sample(db_to_gain(-6.0));
        assert_eq!(whole[239 * 2..], [arrived; 122]);
    }
}
