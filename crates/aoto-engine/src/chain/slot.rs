//! デバイス 1 つぶんの置き場 ([`DeviceSlot`]): 状態、いまの値、エンベロープが動かす線、チェーンに入っている割合。

use aoto_core::{
    Automated, Automation, DeviceSettings, ParamId, ParamValue, Range, SampleRate, Smoothing,
};

use super::ceiling::Grip;
use super::smoothed::ramp_frames;
use super::unit::Unit;
use super::{latency, Around, DevicePlan, Frame, Smoothed, Tanks, BYPASS};
use crate::envelope::{
    coast, driven_ramp, Course, Cursor, Drive, Motion, Pace, Page, Reading, RUN, SHORTEST,
};
use crate::route::SWITCH;

#[cfg(doc)]
use crate::chain::layers::Layer;
#[cfg(doc)]
use crate::chain::Chain;
#[cfg(doc)]
use aoto_core::DeviceKind;

/// デバイスのどこで、値が効くか: そこまでの、デバイスの中での遅れ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acts {
    /// 入口か、下げる量を決めるところ。鍵を待つデバイスでは、待ったあと。
    Inside,
    /// サチュレーターの歪ませるところ: 前後の補間フィルターの真ん中。
    Between,
    /// 出口。
    Outside,
}

impl Acts {
    const ALL: [Self; 3] = [Self::Inside, Self::Between, Self::Outside];

    /// 遅れが `delay` のデバイスでの遅れ。`own` は、鍵を待つぶんを除いた、そのデバイスの遅れ ([`latency`])。
    const fn late(self, own: u32, delay: u32) -> u32 {
        let waits = delay.saturating_sub(own);
        match self {
            Self::Inside => waits,
            Self::Between => waits + own / 2,
            Self::Outside => waits + own,
        }
    }
}

/// エンベロープが動かすパラメータ 1 つ。
#[derive(Debug, Clone, Copy)]
pub(super) struct Wire {
    pub(super) param: ParamId,
    /// [`DeviceKind::params`] の中の番号。
    index: usize,
    acts: Acts,
    /// 追う速さ。
    pub(super) pace: Pace,
    /// デバイスが、いまの値を設定 ([`DevicePlan::settings`]) から読むか: あいだの値がないもの。
    pub(super) settled: bool,
    /// 途中の値を持つ選択肢 (EQ のバンドの入切、ディレイの行き来) なら、切り替わる途中をつなぐフレーム数。つまみと同じに動く。
    switch: Option<u32>,
    cursor: Cursor,
}

impl Wire {
    pub(super) fn new(plan: &DevicePlan, index: usize, param: ParamId, rate: SampleRate) -> Self {
        let target = Automated::DeviceParam {
            device: plan.id,
            param,
        };
        let pace = Pace::of(target, rate);
        let own = param.descriptor();
        let choice = matches!(own.range, Range::Choice { .. });
        Self {
            param,
            index,
            acts: Unit::acts(plan.settings.kind(), param).unwrap_or(Acts::Inside),
            pace,
            settled: own.automation != Automation::Linear,
            switch: choice.then(|| ramp_frames(own.smoothing, rate)),
            cursor: Cursor::new(target),
        }
    }
}

/// デバイス 1 つが持つ値の数の上限 (`every_effect_fits_in_the_trails` が確かめる)。
pub(crate) const MAX_VALUES: usize = 24;

/// [`DeviceSlot::run_together`] のしたこと。
enum Together {
    /// どこまで音を通したかと、どこまで値を動かしたか (あいだは、いまの計算のまま)。
    Done(usize, usize),
    /// 何もしていない。このフレーム数は、1 フレームずつ。
    Apart(usize),
}

/// 値の効くところ ([`Acts::ALL`] の順) ごとの、時計。使うものだけを作り、同じ遅れなら同じものを使う。
struct Pages {
    late: [u32; 3],
    /// `opened` のもののほかは、まだ何も読んでいない。
    own: [Page; 3],
    opened: [bool; 3],
}

impl Pages {
    #[inline]
    pub(super) const fn new(late: [u32; 3]) -> Self {
        Self {
            late,
            own: [Page::blank(), Page::blank(), Page::blank()],
            opened: [false; 3],
        }
    }

    fn of(&mut self, acts: Acts, drive: &Drive<'_>, at: usize, len: usize) -> &mut Page {
        let [inside, between, outside] = self.late;
        let [first, second, third] = &mut self.own;
        let [one, two, three] = &mut self.opened;
        let (late, page, opened) = match acts {
            Acts::Between if between != inside => (between, second, two),
            Acts::Outside if outside != inside => (outside, third, three),
            _ => (inside, first, one),
        };
        if !std::mem::replace(opened, true) {
            page.open(drive, at, late, len);
        }
        page
    }
}

/// 鳴っている途中の計画の取り替えを、どうつなぐか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Joint {
    /// デバイスごと: 挿したものは少しずつ入り、抜いたものは少しずつ消える。
    Devices,
    /// 1 列の並べ替え: 前の並び ([`Layer`]) からいまの並びへつなぐ。一緒に挿したものは、その中でも少しずつ入る。
    Reorder,
    /// 並列のところの形が変わった: 並びごとだけでつなぐ。いまの並びのデバイスは、どれも、つなぎが始まる前に入りきっている
    /// (デバイスごとにもつなぐと、前にもあとにもない大きさの音が出る)。
    Reshape,
}

/// エンベロープと LFO の値を、前のフレームからつなぐか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Footing {
    /// まだ何も通していない。最初の値は、つながずに効く。
    Fresh,
    /// 時計を読むところを、置き直したばかり ([`DeviceSlot::place`])。次に読む値は、つながずに効く。
    Placed,
    /// 続けて通している。
    Running,
}

/// デバイス 1 つぶんの置き場。
#[derive(Debug)]
pub(super) struct DeviceSlot {
    /// この置き場のデバイスと、いまの設定: エンベロープが動かしている値のほかは、つまみの値 ([`Self::stored`])。
    pub(super) plan: DevicePlan,
    /// つまみの値。
    pub(super) stored: DeviceSettings,
    /// 曲の時計から、このデバイスに入る音までの遅れ: チェーンに入るまで (リターンとグループでは、前のトラックを通ったぶん) と、
    /// ここまでのデバイスの和。
    pub(super) late: u32,
    /// エンベロープが動かすパラメータ。
    pub(super) wires: Box<[Wire]>,
    /// 値の効くところ ([`Acts::ALL`] の順) ごとの、時計を読むところ。音の遅れと一緒に動くので、エンベロープがなくても進める。
    pub(super) readings: [Reading; 3],
    /// 入ってくる音が、何フレーム前から鳴っているか ([`Chain::heard`])。
    pub(super) heard: u32,
    pub(super) footing: Footing,
    /// パラメータの値 ([`DeviceKind::params`] の順)。途中の値がないパラメータ (選択肢) のところは使わない。
    pub(super) values: Box<[Smoothed]>,
    /// 効いている割合。1 で効ききっている、0 でバイパスしきっている。
    pub(super) gate: Smoothed,
    /// 状態と計算。
    pub(super) unit: Unit,
    /// チェーンに入っている割合。鳴っている途中に挿した・抜いたデバイスが、途中の値を持つ。
    pub(super) presence: Smoothed,
    /// チェーンにいることにした割合。挿したフレームから、待たずに上がる: 天井のあるデバイスが、遅れた音が出てくる前の、通さない音にも
    /// 天井を効かせ始めるため ([`Unit::restrain`])。
    within: Smoothed,
    /// リミッターが、並べ替えのつなぎのあいだに、前の並びの音を収める割合。
    pub(super) grip: Grip,
    /// 挿したデバイスから、遅れた音が出てくるまでの、残りのフレーム数。そのあいだは、入力をそのまま通す。
    wait: u32,
    /// 鳴っているチェーンに挿してから通した音のフレーム数。はじめからいたデバイスでは、どこまでも ([`Self::waits_enough`])。
    #[cfg(debug_assertions)]
    passed: u32,
    /// 計画にはもうない (抜いた) デバイス。`presence` が 0 になったら、何もしない。
    pub(super) leaving: bool,
    /// 休んでいるか: チェーンの余韻のあいだに、入る音も、出しうる音もなくなって、まっさらに戻した ([`Chain::settle`])。
    /// 余韻だけのチェーン ([`Chain::rung`] が `Some`) でだけ真になる。
    pub(super) resting: bool,
}

/// [`Unit`] と同じ見張り: 並べ替えると、置き場ごと動く。
const _: () = assert!(
    size_of::<DeviceSlot>() <= 744,
    "デバイスの置き場が大きくなりました"
);

impl DeviceSlot {
    /// `plan` のデバイスの、まっさらな置き場。値は、どれも目標値。`late` は、ここまでのデバイスの遅れの和、`driven` は、
    /// エンベロープが動かす先。確保する (制御側で呼ぶ)。
    pub(super) fn new(
        plan: DevicePlan,
        late: u32,
        driven: &[Automated],
        tanks: &mut Tanks,
        rate: SampleRate,
    ) -> Self {
        let kind = plan.settings.kind();
        let unit = Unit::new(tanks, &plan, rate);
        // 並べ替えの前と後の、天井を持つ同じデバイスは、値も線もそろえる ([`ceiling::renew`])。前の並びはいまの計画の線を知らないので、
        // いつも全部を持つ。
        let all = unit.holds_ceiling();
        let params = kind.params().iter().enumerate();
        let wires = params.filter(|(_, param)| {
            let own = Automated::DeviceParam {
                device: plan.id,
                param: **param,
            };
            all || driven.contains(&own)
        });
        let wires = wires.map(|(index, param)| Wire::new(&plan, index, *param, rate));
        let mut slot = Self {
            plan,
            stored: plan.settings,
            late,
            wires: wires.collect(),
            readings: [Reading::at(0); 3],
            heard: 0,
            footing: Footing::Fresh,
            values: vec![Smoothed::IDLE; kind.params().len()].into_boxed_slice(),
            gate: Smoothed::IDLE,
            unit,
            presence: Smoothed::at(1.0),
            within: Smoothed::at(1.0),
            grip: Grip::fresh(false),
            wait: 0,
            #[cfg(debug_assertions)]
            passed: u32::MAX,
            leaving: false,
            resting: false,
        };
        slot.restart(rate);
        slot
    }

    /// まっさらに戻す: 状態を消し、どの値も目標値にする。確保も解放もしない。
    pub(super) fn restart(&mut self, rate: SampleRate) {
        self.unit.clear();
        self.unit.follow_silence();
        self.presence.snap(if self.leaving { 0.0 } else { 1.0 });
        self.within = self.presence;
        self.wait = 0;
        #[cfg(debug_assertions)]
        {
            self.passed = u32::MAX;
        }
        self.gate.snap(self.plan.gate());
        for wire in &mut self.wires {
            wire.cursor.reset();
        }
        self.plan.settings = self.stored;
        (self.heard, self.footing) = (0, Footing::Fresh);
        self.arrive();
        self.tune(rate);
    }

    /// エンベロープが、いま動かしている値があるか。
    pub(super) fn is_driven(&self) -> bool {
        self.wires.iter().any(|wire| wire.cursor.is_driven())
    }

    /// 動かしている値が、これからも動くか ([`Cursor::is_moving`])。
    fn is_swept(&self) -> bool {
        self.wires.iter().any(|wire| wire.cursor.is_moving())
    }

    /// 途中の値を持つパラメータの、目標値と動く時間 (と、その値の置き場)。エンベロープが動かしている値は、除く。
    fn targets(&mut self) -> impl Iterator<Item = (&mut Smoothed, f32, Smoothing)> {
        let settings = self.stored;
        let params = settings.kind().params().iter();
        let wires = &self.wires;
        let driven = move |param: ParamId| {
            let mut wires = wires.iter();
            wires.any(|wire| wire.param == param && wire.cursor.is_driven())
        };
        params
            .zip(&mut self.values)
            .filter(move |(param, _)| !driven(**param))
            .filter_map(move |(param, value)| {
                let target = settings.get(*param).and_then(ParamValue::level)?;
                Some((value, target, param.descriptor().smoothing))
            })
    }

    /// どの値も、いますぐ目標値にする。
    fn arrive(&mut self) {
        for (value, target, _) in self.targets() {
            value.snap(target);
        }
    }

    fn tune(&mut self, rate: SampleRate) {
        self.unit.tune(&self.plan, &self.values, rate);
    }

    /// [`super::Chain::keep_time`]。
    pub(super) fn keep_time(&mut self, beat: f64, rate: SampleRate) {
        let counts = matches!(self.plan.settings, DeviceSettings::Delay(_));
        if counts && self.plan.beat.to_bits() != beat.to_bits() {
            self.plan.beat = beat;
            self.tune(rate);
        }
    }

    /// 同じデバイス (同じ ID で、あいだに消えておらず、同じ種類) の置き場か。
    pub(super) fn is_of(&self, other: &Self) -> bool {
        (self.plan.id, self.plan.arrived) == (other.plan.id, other.plan.arrived)
            && self.plan.settings.kind() == other.plan.settings.kind()
    }

    /// バイパスしきっているか (目標が変わるまで、音に触らない)。
    pub(super) const fn is_shut(&self) -> bool {
        self.gate.current() <= 0.0 && !self.gate.ramping()
    }

    /// 値か門が、向かう途中か。
    pub(super) fn ramping(&self) -> bool {
        self.gate.ramping() || self.values.iter().any(Smoothed::ramping)
    }

    /// 天井のあるデバイスが、チェーンで効いている割合 ([`Self::within`] とバイパス)。
    pub(super) fn held(&self) -> f64 {
        self.within.current() * self.gate.current()
    }

    /// 挿している途中か、抜いている途中か。
    const fn joining(&self) -> bool {
        self.wait > 0 || self.presence.ramping() || self.within.ramping()
    }

    /// 抜ききったデバイスか。
    pub(super) const fn is_gone(&self) -> bool {
        self.leaving && !self.joining()
    }

    /// 鳴っているチェーンに挿した。通さない音から通した音へ、[`SWITCH`] かけてつなぐ。遅れのあるデバイスは、入れたとたんに音が
    /// 途切れて、遅れて出てくるので、履歴が溜まるまで待ってからつなぐ。ほかのトラックの遅れ ([`crate::route`]) も、同じだけ待って、
    /// 同じ時間でつなぐ。形が変わったのなら、履歴が溜まったところで、いちどに入る: 並びのつなぎが始まるのは、そのあと。
    pub(super) fn enter(&mut self, joint: Joint, heard: u32, rate: SampleRate) {
        self.wait = self.plan.delay;
        #[cfg(debug_assertions)]
        {
            self.passed = 0;
        }
        self.presence.snap(0.0);
        self.presence.aim(1.0, SWITCH.frames(rate));
        self.within = self.presence;
        if joint == Joint::Reshape {
            self.presence.snap(1.0);
        }
        // 前のデバイスを通ってきた音が、もう鳴っている。
        self.heard = heard;
        self.unit.miss();
    }

    /// 鳴っているチェーンから抜いた。
    pub(super) fn leave(&mut self, rate: SampleRate) {
        self.leaving = true;
        if self.wait > 0 {
            // まだ、通した音は出ていない。
            self.presence.snap(0.0);
        }
        self.wait = 0;
        self.presence.aim(0.0, SWITCH.frames(rate));
        self.within.aim(0.0, SWITCH.frames(rate));
    }

    /// 前の計画の、同じデバイスの置き場 `old` の続きになる: 中身を入れ替え、いまの値から、この計画の目標値へ向かう。
    pub(super) fn follow(&mut self, old: &mut Self, rate: SampleRate) {
        std::mem::swap(&mut self.values, &mut old.values);
        std::mem::swap(&mut self.gate, &mut old.gate);
        std::mem::swap(&mut self.unit, &mut old.unit);
        self.unit.grow(&mut old.unit);
        self.go_on_from(old, rate);
    }

    /// [`follow`](Self::follow) と同じだが、`old` もそのまま鳴り続けられるように、中身を入れ替えずに写す。
    pub(super) fn branch_off(&mut self, old: &Self, joint: Joint, rate: SampleRate) {
        self.values.copy_from_slice(&old.values);
        self.gate = old.gate;
        self.unit.copy_from(&old.unit);
        self.go_on_from(old, rate);
        if joint == Joint::Reshape {
            self.presence.snap(1.0);
            // 前の並びと天井をそろえているリミッターは、値も、聞こえている前の並びのまま動く ([`ceiling::renew`])。
            if !self.grip.is_kept() {
                self.place(rate);
            }
        }
    }

    /// 前の並びとは遅れの違うところで通り始める: 時計を読むところを、はじめから新しい遅れに置く。古い遅れから移っていくのでは、
    /// 音はもう新しい遅れで来ているのに、値だけがずれる。
    fn place(&mut self, rate: SampleRate) {
        let own = latency(&self.plan.settings, rate).get();
        for (reading, acts) in self.readings.iter_mut().zip(Acts::ALL) {
            let late = self.late + acts.late(own, self.plan.delay);
            let placed = Reading::at(late);
            if std::mem::replace(reading, placed) != placed && self.footing == Footing::Running {
                self.footing = Footing::Placed;
            }
        }
    }

    /// `old` の中身を受け取った。いまの値から、この計画の目標値へ向かう。
    fn go_on_from(&mut self, old: &Self, rate: SampleRate) {
        (self.presence, self.within, self.wait) = (old.presence, old.within, old.wait);
        self.keep_driving(old);
        self.let_go(old, rate);
        #[cfg(debug_assertions)]
        {
            self.passed = old.passed;
        }
        self.presence.aim(1.0, SWITCH.frames(rate));
        self.within.aim(1.0, SWITCH.frames(rate));
        self.head_for_plan(rate);
        if old.wait > 0 {
            // まだつなぎ始めていないので、通した音は聞こえていない。遅れが変わったら、新しい遅れのぶんを待つ
            // (前の遅れで待って開くと、挿す前の、通っていない音を読む)。
            let waited = old.plan.delay.saturating_sub(old.wait);
            self.wait = self.plan.delay.saturating_sub(waited);
            if self.wait > old.wait {
                // 並びのつなぎが、先に始まるかもしれない。
                self.presence.snap(0.0);
                self.presence.aim(1.0, SWITCH.frames(rate));
            }
            self.unit.settle_delay();
        }
    }

    /// `old` ではエンベロープか LFO が動かしていて、この計画では何も動かさない値を、つまみの値へ放す。すぐに切り替わるつまみも、
    /// ここではつなぐ。
    fn let_go(&mut self, old: &Self, rate: SampleRate) {
        for before in old.wires.iter().filter(|wire| wire.cursor.is_driven()) {
            if self.wires.iter().any(|wire| wire.param == before.param) {
                continue;
            }
            let stored = self.stored.get(before.param).and_then(ParamValue::level);
            let ramp = driven_ramp(before.param, rate);
            let value = self.values.get_mut(before.index);
            if let (Some(value), Some(stored), Some(ramp)) = (value, stored, ramp) {
                value.release(stored, ramp);
            }
        }
    }

    /// `old` のエンベロープの続きを読む。動かしている値は、そのまま。
    pub(super) fn keep_driving(&mut self, old: &Self) {
        (self.heard, self.footing, self.readings) = (old.heard, old.footing, old.readings);
        for wire in &mut self.wires {
            let mut same = old.wires.iter();
            let Some(before) = same.find(|before| before.param == wire.param) else {
                continue;
            };
            wire.cursor = before.cursor;
            if let Some(value) = old.plan.settings.get(wire.param) {
                if wire.settled && wire.cursor.is_driven() {
                    // 範囲の中の値しか、入っていない。
                    drop(self.plan.settings.set(wire.param, value));
                }
            }
        }
    }

    /// 時計を読むところを、いまの計画の遅れへ向かわせる。
    fn aim_readings(&mut self, rate: SampleRate) {
        let own = latency(&self.plan.settings, rate).get();
        for (reading, acts) in self.readings.iter_mut().zip(Acts::ALL) {
            let late = self.late + acts.late(own, self.plan.delay);
            if self.footing == Footing::Fresh {
                *reading = Reading::at(late);
            } else {
                reading.aim(late);
            }
        }
    }

    /// エンベロープを読まずに `frames` フレーム通した。時計を読むところは、読んだのと同じだけ進む。
    pub(super) fn skip(&mut self, frames: usize, rate: SampleRate) {
        if self.leaving || frames == 0 {
            return;
        }
        self.aim_readings(rate);
        for reading in &mut self.readings {
            reading.skip(frames, SWITCH.frames(rate));
        }
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.heard = self.heard.saturating_add(frames);
        self.footing = Footing::Running;
    }

    /// 1 フレームぶん、エンベロープの値を読み、向かう途中の値を進める。`at` は、いま書いている音の何フレームめか。
    /// 計算を作り直すことになれば真。`shut` なら (バイパスしきっている)、つながない。
    fn drive(&mut self, around: &Around<'_>, at: usize, rate: SampleRate, shut: bool) -> bool {
        let mut changed = false;
        let mut driven = 0u64;
        self.aim_readings(rate);
        let frames = SWITCH.frames(rate);
        let places = self.readings.each_mut().map(|reading| {
            let moved = reading.step(frames);
            (reading.now(), moved)
        });
        let settings = &mut self.plan.settings;
        for wire in &mut self.wires {
            let [inside, between, outside] = places;
            let (late, moved) = match wire.acts {
                Acts::Inside => inside,
                Acts::Between => between,
                Acts::Outside => outside,
            };
            // 数でないものは、LFO が動かさない。
            let stored = || {
                let stored = self.stored.get(wire.param).and_then(ParamValue::number);
                stored.unwrap_or(0.0)
            };
            let motion = (wire.cursor).read(around.drive, at, late.min(self.heard), stored);
            let value = self.values.get_mut(wire.index);
            let (now, jumps) = match motion {
                Motion::Still => continue,
                Motion::Free => (self.stored.get(wire.param), false),
                Motion::At { value, jumps } => (Some(value), jumps || moved),
            };
            let Some(now) = now else { continue };
            if wire.settled && settings.get(wire.param) != Some(now) {
                drop(settings.set(wire.param, now));
                changed = true;
            }
            let Some((value, level)) = value.zip(now.level()) else {
                continue;
            };
            if let Some(frames) = wire.switch {
                // 段は、手で変えたのと同じ。進めるのは、下の、動かされていない値と一緒に。
                let before = value.current();
                if shut || self.footing != Footing::Running {
                    value.snap(level);
                } else {
                    value.aim(level, frames);
                }
                changed |= value.current().to_bits() != before.to_bits();
                continue;
            }
            if motion == Motion::Free {
                value.release(level, if shut { 0 } else { wire.pace.ramp });
                changed = true;
                continue;
            }
            driven |= 1 << wire.index;
            let before = value.current();
            if shut || self.footing != Footing::Running {
                value.snap(level);
            } else {
                if jumps {
                    value.hurry(wire.pace.ramp);
                }
                value.chase(level, &wire.pace);
            }
            changed |= value.current().to_bits() != before.to_bits();
        }
        for (index, value) in self.values.iter_mut().enumerate() {
            if driven >> index & 1 == 0 && value.ramping() {
                value.advance();
                changed = true;
            }
        }
        self.heard = self.heard.saturating_add(1);
        if std::mem::replace(&mut self.footing, Footing::Running) == Footing::Fresh && changed {
            self.unit.clear();
        }
        changed
    }

    /// いまの値から、計画の目標値へ向かう。
    pub(super) fn head_for_plan(&mut self, rate: SampleRate) {
        if self.is_shut() {
            // バイパス中に動かした値は、戻したときに、向かう途中なしで効く。
            self.arrive();
        } else {
            for (value, target, smoothing) in self.targets() {
                value.aim(target, ramp_frames(smoothing, rate));
            }
        }
        self.gate.aim(self.plan.gate(), BYPASS.frames(rate));
        self.tune(rate);
    }

    pub(super) fn is_at_rest(&self) -> bool {
        self.is_gone() || self.unit.is_at_rest(self.is_shut())
    }

    /// 音の変わる途中か。抜いているデバイスでは、つなぎ終わるまで。
    pub(super) fn moving(&self) -> bool {
        self.joining()
            || (!self.leaving && (self.ramping() || self.unit.gliding() || self.is_swept()))
    }

    /// [`Unit::reach`]。抜ききったデバイスは、素通し。
    pub(super) fn reach(&self, input: f64) -> f64 {
        if self.is_gone() {
            input
        } else {
            self.unit.reach(self.is_shut(), input)
        }
    }

    /// [`Unit::gain`]。抜ききったデバイスは、素通し。
    pub(super) fn gain(&self) -> f64 {
        if self.is_gone() {
            1.0
        } else {
            self.unit.gain(self.is_shut())
        }
    }

    /// 1 フレーム進める。
    fn advance(&mut self, rate: SampleRate) {
        self.gate.advance();
        if self.is_shut() {
            // バイパスし終わった。向かう途中の値を残さない。
            self.arrive();
            self.unit.shut();
        } else if self.values.iter().any(Smoothed::ramping) {
            self.values.iter_mut().for_each(Smoothed::advance);
        } else {
            return;
        }
        self.tune(rate);
    }

    /// つなぎ始めてから読むところが、どれも、挿したあとに通した音か。抜いたデバイスの、聞こえない音は見ない。
    #[cfg(debug_assertions)]
    fn waits_enough(&self) -> bool {
        let heard = self.passed.saturating_add(self.wait);
        let silent = self.leaving && self.presence.current() <= 0.0;
        silent || self.unit.reads_within(self.plan.delay, heard)
    }

    /// 線に入った音を数える ([`Self::passed`])。
    #[cfg(debug_assertions)]
    pub(super) fn count(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.passed = self.passed.saturating_add(frames);
    }

    pub(super) fn process(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        let mut done = 0;
        while self.joining() {
            let Some(frame) = buf.get_mut(done..=done) else {
                return;
            };
            #[cfg(debug_assertions)]
            {
                assert!(
                    self.waits_enough(),
                    "挿す前の、通っていない音を読むデバイスがあります。つなぎ始める前に遅れが変わったら、DeviceSlot::go_on_from で wait を新しい遅れまで延ばし、Unit::settle_delay で読む位置をそろえてください"
                );
                self.count(1);
            }
            let mut wet = [[0.0; 2]; 1];
            wet.copy_from_slice(frame);
            self.run(around.later(done), rate, &mut wet);
            done += 1;
            self.within.advance();
            let held = self.held();
            self.unit.restrain(held, frame);
            if self.wait > 0 {
                self.wait -= 1;
                continue;
            }
            self.presence.advance();
            let share = self.presence.current();
            for (x, wet) in frame.as_flattened_mut().iter_mut().zip(wet.as_flattened()) {
                // つなぎ終えたフレームは、ちょうど通した音。
                *x = if share < 1.0 {
                    *x + share * (*wet - *x)
                } else {
                    *wet
                };
            }
            if held >= 1.0 {
                // つなぐ計算の丸めで、天井を超えない。
                self.unit.restrain(held, frame);
            }
        }
        if let Some(rest) = buf.get_mut(done..).filter(|_| !self.leaving) {
            #[cfg(debug_assertions)]
            self.count(rest.len());
            self.run(around.later(done), rate, rest);
        }
        if around.broken.cleanse(buf) {
            // 持っている状態も壊れている: まっさらから続ける。
            self.unit.clear();
        }
    }

    fn run(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        // 抜いているデバイスの値は、抜いたときのまま。
        if !self.leaving {
            if !self.wires.is_empty() && (around.drive.is_some() || self.is_driven()) {
                self.run_driven(around, rate, buf);
                return;
            }
            self.skip(buf.len(), rate);
        }
        // 値が向かっている途中は、1 フレームずつ。着いたら、残りをまとめて。
        let mut done = 0;
        while self.ramping() {
            let Some(frame) = buf.get_mut(done..=done) else {
                return;
            };
            self.advance(rate);
            let gate = self.gate.current();
            self.unit.run(around.later(done), &self.plan, gate, frame);
            done += 1;
        }
        if let Some(rest) = buf.get_mut(done..) {
            let gate = self.gate.current();
            self.unit.run(around.later(done), &self.plan, gate, rest);
        }
    }
}

impl DeviceSlot {
    /// [`run`](Self::run) の、エンベロープが動かすデバイスのとき。値の変わらないフレームは、まとめて通す。
    fn run_driven(&mut self, around: Around<'_>, rate: SampleRate, buf: &mut [Frame]) {
        let mut done = 0;
        let mut at = 0;
        // ここまでは、1 フレームずつ。
        let mut apart = 0;
        // 続けてまとめられなければ、しばらく試さない: 途中のない値が数フレームごとに替わる線では、試すほうが重い。
        let mut pause = 0;
        while at < buf.len() {
            if at >= apart {
                match self.run_together(around, rate, buf, (done, at)) {
                    Together::Done(shaped, next) => {
                        (done, at, pause) = (shaped, next, 0);
                        continue;
                    }
                    Together::Apart(frames) => {
                        (apart, pause) = (at + frames.max(pause), 2 * RUN);
                    }
                }
            }
            let turning = self.gate.ramping();
            if turning {
                self.shape(around, buf, done..at);
                done = at;
                self.gate.advance();
            }
            let shut = self.is_shut();
            if turning && shut {
                self.arrive();
                self.unit.shut();
            }
            // 計算は、ここではまだ前の値のもの。
            if self.drive(&around, around.at + at, rate, shut) || turning {
                self.shape(around, buf, done..at);
                done = at;
                self.tune(rate);
            }
            at += 1;
        }
        let end = buf.len();
        self.shape(around, buf, done..end);
    }

    /// `at` フレームめからの何フレームかの値を、値 1 つずつまとめて読んで動かし ([`Course`])、`done` からそこまでの音を通す。
    /// 音も、そのあとの状態も、1 フレームずつ ([`Self::drive`]) と同じ。まとめられないのは、
    /// バイパスの途中、挿したばかり、時計を読むところが移る途中、設定から読む値が替わるところ。
    fn run_together(
        &mut self,
        around: Around<'_>,
        rate: SampleRate,
        buf: &mut [Frame],
        (done, at): (usize, usize),
    ) -> Together {
        let len = (buf.len() - at).min(RUN);
        let Some(drive) = around.drive.filter(|_| len >= SHORTEST) else {
            return Together::Apart(1);
        };
        if self.footing != Footing::Running || self.gate.ramping() {
            return Together::Apart(1);
        }
        self.aim_readings(rate);
        let late = self.readings.map(|own| own.now());
        let settled = |own: &Reading| own.is_settled() && own.now() <= self.heard;
        if !self.readings.iter().all(settled) {
            return Together::Apart(1);
        }
        let mut pages = Pages::new(late);
        let mut len = len;
        for wire in self.wires.iter().filter(|wire| wire.settled) {
            let page = pages.of(wire.acts, &drive, around.at + at, len);
            let now = self.plan.settings.get(wire.param);
            len = len.min(wire.cursor.holds(&drive, page, now, len));
        }
        if len < SHORTEST {
            // 替わるフレームまで。
            return Together::Apart(len + 1);
        }
        let place = (&drive, around.at + at, len);
        let moves = self.values.iter().any(Smoothed::ramping)
            || !self.wires.iter().all(|wire| {
                let page = pages.of(wire.acts, place.0, place.1, len);
                wire.cursor.idles(place.0, page, len)
            });
        let done = if moves {
            self.glide_all(around, rate, (&mut pages, place), (buf, done, at))
        } else {
            done
        };
        let frames = SWITCH.frames(rate);
        for reading in &mut self.readings {
            reading.skip(len, frames);
        }
        let len_frames = u32::try_from(len).unwrap_or(u32::MAX);
        self.heard = self.heard.saturating_add(len_frames);
        Together::Done(done, at + len)
    }

    /// [`Self::run_together`] の、値の動くとき。返すのは、どこまで音を通したか。
    fn glide_all(
        &mut self,
        around: Around<'_>,
        rate: SampleRate,
        (pages, (drive, start, len)): (&mut Pages, (&Drive<'_>, usize, usize)),
        (buf, mut done, at): (&mut [Frame], usize, usize),
    ) -> usize {
        let shut = self.is_shut();
        let mut trails = [[0.0; RUN]; MAX_VALUES];
        let mut moved = 0;
        // 追いついていない値の行き先: あとで、フレームごとに、並べて追う。
        let mut courses = [const { None }; MAX_VALUES];
        let mut waiting = false;
        let mut wires = self.wires.iter_mut().peekable();
        for (index, (value, trail)) in self.values.iter_mut().zip(&mut trails).enumerate() {
            let trail = trail.get_mut(..len).unwrap_or_default();
            let Some(wire) = wires.next_if(|wire| wire.index == index) else {
                moved |= coast(value, trail);
                continue;
            };
            let page = pages.of(wire.acts, drive, start, len);
            let stored = self.stored.get(wire.param).and_then(ParamValue::level);
            let Some(stored) = stored else {
                // 途中のない選択肢: 読んだことにするだけ (`len` フレームのあいだ変わらないのは、もう確かめた)。
                wire.cursor.run(drive, page, 0, 0.0, trail);
                continue;
            };
            if wire.switch.is_some() {
                wire.cursor.run(drive, page, 0, 0.0, trail);
                moved |= coast(value, trail);
                continue;
            }
            let speed = (!shut).then_some(&wire.pace);
            let course = Course::plot(&mut wire.cursor, (drive, page), stored, speed, trail);
            if course.is_calm(value) {
                moved |= course.travel(value, trail);
            } else if let Some(place) = courses.get_mut(index) {
                (*place, waiting) = (Some(course), true);
            }
        }
        for frame in 0..if waiting { len } else { 0 } {
            for ((value, trail), course) in self.values.iter_mut().zip(&mut trails).zip(&courses) {
                if let Some((course, place)) = course.as_ref().zip(trail.get_mut(frame)) {
                    moved |= course.step(frame, value, place) << frame;
                }
            }
        }
        // フレームごとに、値を並べ直して計算を作り直さなくて済む。バイパスの途中では、ここへ来ない (`run_together`)。
        if moved != 0 && self.unit.sweeps() && self.gate.current() >= 1.0 {
            self.shape(around, buf, done..at);
            let now = |index: usize, frame: usize| {
                let trail = trails.get(index);
                trail.and_then(|own| own.get(frame)).map_or(0.0, |own| *own)
            };
            if let Some(part) = buf.get_mut(at..at + len) {
                self.unit.sweep(part, moved, now, rate);
            }
            return at + len;
        }
        for frame in 0..len {
            if moved >> frame & 1 == 0 {
                continue;
            }
            self.shape(around, buf, done..at + frame);
            done = at + frame;
            for (value, trail) in self.values.iter_mut().zip(&trails) {
                if let Some(current) = trail.get(frame) {
                    value.show(*current);
                }
            }
            self.tune(rate);
        }
        done
    }

    /// `buf` の `range` を、いまの計算で通す。
    fn shape(&mut self, around: Around<'_>, buf: &mut [Frame], range: std::ops::Range<usize>) {
        let gate = self.gate.current();
        let around = around.later(range.start);
        if let Some(buf) = buf.get_mut(range).filter(|buf| !buf.is_empty()) {
            self.unit.run(around, &self.plan, gate, buf);
        }
    }
}
