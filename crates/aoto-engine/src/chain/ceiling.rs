//! 並べ替えのつなぎのあいだの、末尾のリミッターの天井。
//!
//! 並べ替えると、前の並び ([`Layer`]) といまの並びの両方に音を通して、つなぐ。末尾のリミッターが収めるのは、自分の並びの音だけなので、
//! そのままでは、前の並びの音が、天井を超えたまま混ざる。混ざる音がどれも天井を守っていれば、つないだ音も守る (重みの和は 1)。
//! だから、混ぜる前に、前の並びの音にも、いまの末尾のリミッターの、**そのフレームの**天井と効き具合を守らせる:
//!
//! - 前の並びでも同じリミッターが末尾だった: そのリミッターを、いまの計画の値へ、同じ動きで向かわせる ([`renew`])。
//! - そうでない (いっしょに挿した、並べ替えで末尾に来た、うしろのデバイスを抜いた): 出てきた音に、天井をその場で効かせる
//!   ([`hold`]、[`Unit::restrain`])。挿したものは挿し具合で、前からいたものは [`SWITCH`] かけて効き始めるので、段にならない。
//!   うしろのデバイスが消えきらないうちにまた並べ替えたら、効き始めはやり直す (消えきれば、もうやり直さない)。
//!
//! 末尾は、うしろのデバイスが、どれも音に触らないところ。うしろにほかのデバイスがあれば、出口の天井は約束しない。並列の道の中の
//! リミッターも、末尾ではない: 収めるのは自分の道の出口までで、道を足した音は天井を超えうる。

use aoto_core::SampleRate;

use super::{Chain, DeviceSlot, Frame, Layer, Smoothed, Unit, SWITCH};

/// リミッターが、前の並びから来る音をどう収めるか。並べ替えのつなぎのあいだだけ使う。
#[derive(Debug, Clone, Copy)]
pub(super) struct Grip {
    /// 前の並びの音は、このリミッターを末尾で通ってきた: もう収まっている。
    kept: bool,
    /// 前の並びの音に、天井を効かせる割合。
    share: Smoothed,
}

impl Grip {
    /// はじめて現れたリミッター。挿し具合 ([`DeviceSlot::within`]) が、そのまま効き始めになる。
    pub(super) const fn fresh(last: bool) -> Self {
        Self {
            kept: false,
            share: Smoothed::at(if last { 1.0 } else { 0.0 }),
        }
    }

    /// 前の並びの音が、もう収まっているか。
    pub(super) const fn is_kept(&self) -> bool {
        self.kept
    }

    /// 前の計画の `old` の続き。`last` は、いま末尾か。
    fn go_on(old: Self, last: bool, rate: SampleRate) -> Self {
        if old.kept && last {
            return old;
        }
        let mut share = if old.kept {
            Smoothed::at(0.0)
        } else {
            old.share
        };
        share.aim(f32::from(u8::from(last)), SWITCH.frames(rate));
        Self { kept: false, share }
    }
}

/// 計画で、音に触らないことになっているか。
fn is_absent(slot: &DeviceSlot) -> bool {
    slot.leaving || (slot.plan.delay == 0 && slot.plan.gate() <= 0.0)
}

/// デバイスの並びと、最後に道が合わさるところ ([`super::layout::Layout::tail`]): 末尾のリミッターは、そこから後ろにだけいる。
type Row<'a> = (&'a [DeviceSlot], usize);

/// 計画の末尾がリミッターなら、その位置。
fn last_limiter((slots, tail): Row<'_>) -> Option<usize> {
    let last = slots.iter().rposition(|slot| !is_absent(slot))?;
    if last < tail {
        return None;
    }
    let slot = slots.get(last)?;
    matches!(slot.unit, Unit::Limiter(_)).then_some(last)
}

/// `at` より後ろのデバイスが、いま、どれも音に触っていないか。通したことのないまま抜いているものも、触らない。
fn is_clear_after(slots: &[DeviceSlot], at: usize) -> bool {
    let mut after = slots.iter().skip(at + 1);
    after.all(|slot| slot.is_gone() || (slot.plan.delay == 0 && slot.is_shut()))
}

/// 計画の取り替え: `slots` (いまの並び) のリミッターごとの [`Grip`] を決める。`pushed` なら、`old` の並びは、前の並びとして鳴り続ける。
/// `old` の中身を入れ替える前に呼ぶ。
pub(super) fn follow(
    (slots, tail): (&mut [DeviceSlot], usize),
    old: &Chain,
    pushed: bool,
    rate: SampleRate,
) {
    let below = is_governed(&old.layers, usize::MAX);
    let row = (&*old.slots, old.layout.tail());
    let governed = governor(row, below).is_some();
    let old = old.slots.as_slice();
    let last = last_limiter((slots, tail));
    let was_last = last_limiter(row);
    let was_clear = was_last.is_some_and(|at| is_clear_after(old, at));
    for (at, slot) in slots.iter_mut().enumerate() {
        let is_last = Some(at) == last;
        let going = old.iter().enumerate().find(|(_, old)| slot.is_of(old));
        slot.grip = match going.filter(|(_, old)| !old.is_gone() && !old.resting) {
            None => Grip::fresh(is_last),
            Some((before, _)) if pushed => {
                let stays = is_last && was_last == Some(before);
                // うしろのデバイスが消えきっていなくても、つないだ音を収めきっていたなら ([`finish`])、そのまま収め続けて段にならない。
                let share = Smoothed::at(if stays && governed { 1.0 } else { 0.0 });
                let kept = stays && was_clear;
                Grip::go_on(Grip { kept, share }, is_last, rate)
            }
            Some((_, old)) => Grip::go_on(old.grip, is_last, rate),
        };
    }
}

/// 鳴っている並びの、古いほうから `count` 個までをつないだ音が、収まりきっているか。
pub(super) fn is_governed(layers: &[Layer], count: usize) -> bool {
    let sounding = layers.iter().filter(|layer| layer.sounds());
    // いちばん古い並びには、その前がない ([`Chain::cross`] と同じ)。
    let above = sounding.take(count).skip(1);
    let rows = above.map(|layer| (&*layer.slots, layer.layout.tail()));
    rows.fold(true, |below, row| governor(row, below).is_some())
}

/// すぐ前の並びの音に、手放した並びのずれが足される ([`Layer::residue`]): 前の並びのリミッターのあとで足すので、`slots` のリミッターが
/// 自分で収める。`governed` なら、その音は、いままで収まりきっていた。
pub(super) fn take_hold(slots: &mut [DeviceSlot], governed: bool, rate: SampleRate) {
    for slot in slots.iter_mut().filter(|slot| slot.grip.kept) {
        let share = Smoothed::at(if governed { 1.0 } else { 0.0 });
        slot.grip = Grip::go_on(Grip { kept: false, share }, true, rate);
    }
}

/// 前の並びの末尾にいる、いまの末尾と同じリミッターを、いまの計画の値へ向かわせる: どの並びでも、同じフレームで同じ天井になる。
pub(super) fn renew(row: Row<'_>, layers: &mut [Layer], rate: SampleRate) {
    let Some(last) = last_limiter(row).and_then(|at| row.0.get(at)) else {
        return;
    };
    let mut kept = last.grip.kept;
    for layer in layers.iter_mut().rev() {
        if !kept {
            return;
        }
        kept = false;
        if let Some(twin) = layer.slots.iter_mut().find(|twin| last.is_of(twin)) {
            twin.plan = last.plan;
            twin.stored = last.stored;
            twin.late = last.late;
            twin.keep_driving(last);
            if last.is_driven() {
                twin.values.copy_from_slice(&last.values);
            }
            twin.head_for_plan(rate);
            kept = twin.grip.kept;
        }
    }
}

/// `slots` のリミッター。
fn limiters(slots: &[DeviceSlot]) -> impl Iterator<Item = &DeviceSlot> {
    let slots = slots.iter();
    slots.filter(|slot| matches!(slot.unit, Unit::Limiter(_)))
}

/// `slots` のリミッターの天井か、効き具合が動いている途中か。
fn is_moving(slots: &[DeviceSlot]) -> bool {
    limiters(slots).any(|slot| slot.moving() || slot.grip.share.ramping())
}

/// まだ聞こえていない並びでも、いま鳴っている音を収めているか。そういう並びを飛ばすと、抜いたリミッターが急に離れて、段になる。
pub(super) fn is_holding(slots: &[DeviceSlot]) -> bool {
    limiters(slots).any(|slot| !slot.grip.kept && slot.grip.share.current() * slot.held() > 0.0)
}

/// `slots` を通したあとの値で、前の並びの音 `heard` を収める。
pub(super) fn hold(slots: &mut [DeviceSlot], heard: &mut [Frame]) {
    for slot in slots {
        if slot.grip.share.ramping() {
            slot.grip.share.advance();
        }
        if !slot.grip.kept {
            let share = slot.grip.share.current() * slot.held();
            slot.unit.restrain(share, heard);
        }
    }
}

/// `slots` までをつないだ音を収めきっている、末尾のリミッター。`below` は、その前までをつないだ音が、収まりきっているか (前がなければ
/// `true`): 前の並びの末尾で通っていても ([`Grip::kept`])、もっと前の並びをまだ収め始めている途中なら、収まりきってはいない。
fn governor(row: Row<'_>, below: bool) -> Option<&DeviceSlot> {
    let slot = row.0.get(last_limiter(row)?)?;
    let held = (slot.grip.kept && below) || slot.grip.share.current() >= 1.0;
    (held && slot.held() >= 1.0).then_some(slot)
}

/// つなぐ計算の丸めで、天井を超えない: `row` の末尾のリミッターが収めきっていれば ([`governor`])、つないだ音 `mixed` を天井ちょうどまでに
/// 収める。収めきっていたかを返す。
pub(super) fn finish(row: Row<'_>, below: bool, mixed: &mut [Frame]) -> bool {
    let governor = governor(row, below);
    if let Some(slot) = governor {
        slot.unit.restrain(1.0, mixed);
    }
    governor.is_some()
}

impl Chain {
    /// どれかの並びの天井が動いている途中か。そのあいだは、1 フレームずつ通す: 天井は、フレームごとに違う。
    pub(super) fn ceiling_moves(&self) -> bool {
        let mut sounding = self.layers.iter().filter(|layer| layer.sounds());
        is_moving(&self.slots) || sounding.any(|layer| is_moving(&layer.slots))
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{DeviceKind, DeviceSettings, ParamId, ParamValue, SampleRate};
    use proptest::prelude::*;

    use super::super::tests::{id, Rig};
    use super::super::{ramp_frames, DevicePlan, Frame, LayoutPlan, Smoothed, BYPASS, SWITCH};

    const RATE: u32 = 48_000;

    fn device(number: u64, kind: DeviceKind, param: ParamId, db: f32) -> DevicePlan {
        let mut settings = DeviceSettings::default_of(kind);
        settings
            .set(param, ParamValue::Number(db))
            .expect("in range");
        DevicePlan {
            id: id(number),
            arrived: 0,
            settings,
            bypassed: false,
            delay: 0,
            cue: None,
            beat: 0.0,
        }
    }

    fn limiter(number: u64, ceiling: f32) -> DevicePlan {
        device(number, DeviceKind::Limiter, ParamId::LimCeilingDb, ceiling)
    }

    fn gain(number: u64, db: f32) -> DevicePlan {
        device(number, DeviceKind::Gain, ParamId::GainDb, db)
    }

    const fn kind(plan: &DevicePlan) -> DeviceKind {
        plan.settings.kind()
    }

    /// 1 つの計画の中の、出来事 1 つ。
    #[derive(Debug, Clone, Copy)]
    enum Deed {
        Move(usize, usize),
        Insert(usize, DeviceKind, f32),
        /// 末尾に挿す。
        Append(DeviceKind, f32),
        Remove(usize),
        RemoveLast,
        Bypass(usize),
        BypassLast,
        /// リミッターの天井か、ゲイン。
        Level(usize, f32),
        LevelLast(f32),
    }

    fn deed(kinds: &'static [DeviceKind]) -> impl Strategy<Value = Deed> {
        let kind = move || prop::sample::select(kinds);
        prop_oneof![
            6 => (0usize..8, 0usize..8).prop_map(|(from, to)| Deed::Move(from, to)),
            1 => (0usize..8, kind(), -30.0f32..0.0).prop_map(|(at, kind, db)| Deed::Insert(at, kind, db)),
            2 => (kind(), -30.0f32..0.0).prop_map(|(kind, db)| Deed::Append(kind, db)),
            1 => (0usize..8).prop_map(Deed::Remove),
            1 => Just(Deed::RemoveLast),
            1 => (0usize..8).prop_map(Deed::Bypass),
            2 => Just(Deed::BypassLast),
            1 => (0usize..8, -30.0f32..0.0).prop_map(|(at, db)| Deed::Level(at, db)),
            2 => (-30.0f32..0.0).prop_map(Deed::LevelLast),
        ]
    }

    fn plan_of(number: u64, kind: DeviceKind, db: f32) -> DevicePlan {
        match kind {
            DeviceKind::Limiter => limiter(number, db),
            // -30〜0 を、-6〜6 dB に。
            DeviceKind::Gain => gain(number, db * 0.4 + 6.0),
            kind => DevicePlan {
                settings: DeviceSettings::default_of(kind),
                ..gain(number, 0.0)
            },
        }
    }

    fn apply(plans: &mut Vec<DevicePlan>, deed: Deed, next: &mut u64) {
        let count = plans.len();
        let last = count.wrapping_sub(1);
        match deed {
            Deed::Move(from, to) if count > 0 => {
                let own = plans.remove(from % count);
                plans.insert(to % count, own);
            }
            Deed::Insert(at, kind, db) if count < 8 => {
                plans.insert(at.min(count), plan_of(*next, kind, db));
                *next += 1;
            }
            Deed::Append(..) if count >= 8 => {}
            Deed::Append(kind, db) => {
                plans.push(plan_of(*next, kind, db));
                *next += 1;
            }
            Deed::Remove(at) if at < count => drop(plans.remove(at)),
            Deed::RemoveLast => drop(plans.pop()),
            Deed::Bypass(at) if at < count => plans[at].bypassed ^= true,
            Deed::BypassLast if count > 0 => plans[last].bypassed ^= true,
            Deed::Level(at, db) if at < count => level(&mut plans[at], db),
            Deed::LevelLast(db) if count > 0 => level(&mut plans[last], db),
            _ => {}
        }
    }

    fn level(plan: &mut DevicePlan, db: f32) {
        let changed = plan_of(plan.id.get(), kind(plan), db);
        plan.settings = changed.settings;
    }

    /// 末尾のリミッターが、いまのフレームで約束する天井。[`Rig`] の中は見ず、計画だけから決める。
    struct Promise {
        plan: DevicePlan,
        ceiling: Smoothed,
        gate: Smoothed,
        within: Smoothed,
        /// 末尾にいる割合。
        last: Smoothed,
        /// リミッターを通ったばかりの音の限り。1 フレームに 1 つずつ。
        lines: Vec<f64>,
    }

    /// 聞く人への約束: 新しく末尾に来たリミッターは、5 ms たてば、どのサンプルも天井に収める。それまでは、天井が、鳴っていた大きさ
    /// (`LOUDEST`) から、効き具合でまっすぐ下りる。ただし、その線に収まるのは、**リミッターを通るときの**音。うしろに、遅れのある
    /// デバイスが抜けきらずに残っていれば、そこから出てくるのは、遅れたぶんだけ前に、まだ緩かった線を通った音で、抜けた割合だけ、
    /// いま通った音に替わっている。
    ///
    /// `fades` は、いま抜けている途中の遅れのあるデバイスが、それぞれ何フレーム前から抜けているか。返すのは、`back` フレーム前に
    /// 出てきた音の限り。
    fn line_after(lines: &[f64], fades: &[usize], back: usize) -> f64 {
        let Some((age, before)) = fades.split_last() else {
            let at = lines.len().checked_sub(back + 1);
            return at.map_or(LOUDEST, |at| lines[at]);
        };
        let now = line_after(lines, before, back);
        let gone = age.saturating_sub(back) as f64 / LEAVES as f64;
        if gone >= 1.0 {
            return now;
        }
        let late = line_after(lines, before, back + LATE);
        now.max((1.0 - gone) * late + gone * now)
    }

    /// 入れる音の、いちばん大きいところ (と、足し算の丸め)。
    const LOUDEST: f64 = 1.0 + 1e-9;
    /// 抜いたデバイスが消えるまで (5 ms) と、リミッターとコンプレッサーの遅れ (1.5 ms)。
    const LEAVES: usize = 240;
    const LATE: usize = 72;

    fn is_shut(gate: &Smoothed) -> bool {
        gate.current() <= 0.0 && !gate.ramping()
    }

    impl Promise {
        fn ceiling_of(plan: &DevicePlan) -> f32 {
            match plan.settings.get(ParamId::LimCeilingDb) {
                Some(ParamValue::Number(db)) => db,
                other => panic!("{other:?}"),
            }
        }

        fn new(plan: DevicePlan, first: bool, last: bool) -> Self {
            let ends = SWITCH.frames(SampleRate::clamped(RATE));
            let mut within = Smoothed::at(if first { 1.0 } else { 0.0 });
            within.aim(1.0, ends);
            Self {
                plan,
                ceiling: Smoothed::at(Self::ceiling_of(&plan)),
                gate: Smoothed::at(plan.gate()),
                within,
                last: Smoothed::at(if last { 1.0 } else { 0.0 }),
                lines: Vec::new(),
            }
        }

        /// 天井に収めきらないうちに、うしろに消えかけのデバイスがいる並びから並べ替えると (`astir`)、効き始めは 1 からやり直し:
        /// 前の並びの音は、まだ天井の外にある。収めきっていれば、何があっても、収めたまま。
        fn follow(&mut self, plan: DevicePlan, last: bool, astir: bool) {
            let rate = SampleRate::clamped(RATE);
            let top = Self::ceiling_of(&plan);
            if is_shut(&self.gate) {
                self.ceiling.snap(top);
            } else {
                let smoothing = ParamId::LimCeilingDb.descriptor().smoothing;
                self.ceiling.aim(top, ramp_frames(smoothing, rate));
            }
            self.gate.aim(plan.gate(), BYPASS.frames(rate));
            if !last || (astir && self.share() < 1.0) {
                self.last = Smoothed::at(0.0);
            }
            if last {
                self.last.aim(1.0, SWITCH.frames(rate));
            }
            self.plan = plan;
        }

        fn share(&self) -> f64 {
            self.gate.current() * self.within.current() * self.last.current()
        }

        /// 1 フレーム進めて、出てくる音の限り。`fades` は [`line_after`]。
        fn next(&mut self, fades: &[usize]) -> f64 {
            self.gate.advance();
            if is_shut(&self.gate) {
                self.ceiling.arrive();
            } else {
                self.ceiling.advance();
            }
            self.within.advance();
            self.last.advance();
            let share = self.share();
            let limit = 10f64.powf(self.ceiling.current() / 20.0);
            if share >= 1.0 {
                // 効ききったら、うしろに何が残っていても、天井ちょうど。
                self.lines.push(limit);
                return limit;
            }
            self.lines.push((1.0 - share) * LOUDEST + share * limit);
            line_after(&self.lines, fades, 0)
        }
    }

    /// 計画の末尾のリミッター。バイパスした、遅れのないデバイスは、うしろにいても数えない。
    fn last_of(plans: &[DevicePlan]) -> Option<u64> {
        let quiet = |plan: &&DevicePlan| plan.bypassed && kind(plan) == DeviceKind::Gain;
        let last = plans.iter().rev().find(|plan| !quiet(plan))?;
        (kind(last) == DeviceKind::Limiter).then(|| last.id.get())
    }

    fn peak(frame: Frame) -> f64 {
        frame[0].abs().max(frame[1].abs())
    }

    /// 並べ替えと、末尾のリミッターの天井を下げること・挿すこと・バイパスから戻すことが、同じ計画に入っていても、つなぎのあいだの
    /// どのフレームも、そのフレームの天井を守る。
    #[test]
    fn the_old_order_does_not_come_back_over_the_ceiling() {
        let loud = |plans: &[DevicePlan]| {
            let mut rig = Rig::new(RATE);
            rig.settle(plans);
            rig.process(&mut vec![[1.0, -1.0]; 2_000]);
            rig
        };
        let (a, b) = (gain(1, 6.0), gain(2, 6.0));
        let shut = DevicePlan {
            bypassed: true,
            ..limiter(3, -30.0)
        };
        for before in [
            &[a, b, limiter(3, 0.0)][..],
            &[a, b],
            &[a, b, shut],
            &[a, limiter(3, -30.0), b],
            &[a, b, limiter(3, -30.0), gain(4, 12.0)],
        ] {
            let mut rig = loud(before);
            rig.settle(&[b, a, limiter(3, -30.0)]);
            let mut heard = vec![[1.0, -1.0]; 2_000];
            rig.process(&mut heard);
            let top = 10f64.powf(-30.0 / 20.0);
            // どの効き始めも 5 ms (240 フレーム)。天井の値は、それより長くかけて動くことがある。
            let smoothing = ParamId::LimCeilingDb.descriptor().smoothing;
            let ends = ramp_frames(smoothing, SampleRate::clamped(RATE)).max(240) as usize;
            let most = heard[ends..].iter().fold(0.0, |most, x| peak(*x).max(most));
            assert!(most <= top, "{most} > {top}: {before:?}");
        }
    }

    /// 並べ替えのあとで全部を抜いても、音は飛ばずに、元の音へ着く。マスターの、何も通さない近道 (`Chain::is_bare`) も通る。
    #[test]
    fn removing_everything_right_after_a_move_ends_without_a_step() {
        for gap in [1, 40, 73, 200, 300, 500] {
            let (a, b) = (gain(1, -12.0), limiter(2, -20.0));
            let late = plan_of(3, DeviceKind::Saturator, 0.0);
            let mut rig = Rig::new(RATE);
            let mut heard = Vec::new();
            for (plans, frames) in [
                (&[a, late, b][..], 2_000),
                (&[b, a, late], gap),
                (&[], 3_000),
            ] {
                rig.settle(plans);
                let mut sound = vec![[1.0f32; 2]; frames];
                rig.master(&mut sound);
                heard.extend(sound);
            }
            let steepest = heard[1_000..].windows(2).map(|w| (w[1][0] - w[0][0]).abs());
            let steepest = steepest.fold(0.0, f32::max);
            assert!(steepest < 0.02, "{gap}: {steepest}");
            assert_eq!(heard[heard.len() - 1], [1.0; 2]);
        }
    }

    /// 続けて届く計画: 前の計画からの出来事と、鳴らすフレーム数。
    type Script = Vec<(Vec<Deed>, usize)>;

    /// ゲイン 2 つとリミッターから始めて `plans` を通し、どのフレームも、末尾のリミッターの天井 ([`Promise`]) と比べる。
    /// `racked` なら、音の変わらないラックが先頭にある: 挿すのも抜くのも、並べ替えと同じに、前の並びごとつなぐ。
    fn keeps_the_ceiling(plans: Script, seed: f64, racked: bool) -> Result<(), TestCaseError> {
        // 音を大きくするものを置かないので、天井のほかの限りは、入れた音の大きさ (1 まで)。だから、効き始めの途中も見える。
        let calm = |plan: &mut DevicePlan| {
            if let Some(ParamValue::Number(db)) = plan.settings.get(ParamId::GainDb) {
                plan.settings
                    .set(ParamId::GainDb, ParamValue::Number(db.min(0.0)))
                    .expect("in range");
            }
        };
        let mut now = vec![gain(1, 0.0), gain(2, -1.0), limiter(3, -3.0)];
        let mut next = 4;
        let mut rig = Rig::new(RATE);
        if racked {
            rig.layout = LayoutPlan::rack(0, &[(0, 0.5), (0, 0.5)]);
        }
        let mut promises: Vec<Promise> = Vec::new();
        let mut count = 0u32;
        // 抜いた、遅れのあるデバイスが、何フレーム前から抜けているか。
        let mut fades: Vec<usize> = Vec::new();
        // 抜いたデバイス (遅れのないものも) が、何フレーム前から抜けているかと、バイパスの途中。
        let mut left: Vec<usize> = Vec::new();
        let mut gates: Vec<(DevicePlan, Smoothed)> = Vec::new();
        let first = (Vec::new(), 1_000);
        for (step, (deeds, frames)) in std::iter::once(first).chain(plans).enumerate() {
            let before = now.clone();
            for deed in &deeds {
                apply(&mut now, *deed, &mut next);
            }
            now.iter_mut().for_each(calm);
            let shared = |one: &[DevicePlan], other: &[DevicePlan]| -> Vec<_> {
                let is_shared = |id: &_| other.iter().any(|plan| plan.id == *id);
                one.iter().map(|plan| plan.id).filter(is_shared).collect()
            };
            let ids =
                |plans: &[DevicePlan]| -> Vec<_> { plans.iter().map(|plan| plan.id).collect() };
            let moved = if racked {
                ids(&before) != ids(&now)
            } else {
                shared(&before, &now) != shared(&now, &before)
            };
            let last = last_of(&now);
            // うしろに、消えかけのデバイスがいたか。抜いたものは、どこにいたかによらず、うしろにいたことにする。
            let astir = |own: &DevicePlan| {
                let behind = gates.iter().skip_while(|(plan, _)| plan.id != own.id);
                let mut behind = behind.skip(1);
                moved && (!left.is_empty() || behind.any(|(_, gate)| !is_shut(gate)))
            };
            promises.retain(|own| now.iter().any(|plan| plan.id == own.plan.id));
            for plan in now.iter().filter(|plan| kind(plan) == DeviceKind::Limiter) {
                let is_last = last == Some(plan.id.get());
                match promises.iter_mut().find(|own| own.plan.id == plan.id) {
                    Some(own) => own.follow(*plan, is_last, astir(plan)),
                    None => promises.push(Promise::new(*plan, step == 0, is_last)),
                }
            }
            let old_gates = std::mem::take(&mut gates);
            gates.extend(now.iter().map(|plan| {
                let old = old_gates.iter().find(|(old, _)| old.id == plan.id);
                let mut gate = old.map_or_else(|| Smoothed::at(plan.gate()), |(_, gate)| *gate);
                gate.aim(plan.gate(), BYPASS.frames(SampleRate::clamped(RATE)));
                (*plan, gate)
            }));
            if moved {
                // 前の並びごと、いまの天井に収めてつなぐ: 抜けきらないデバイスは、もう、うしろにいない。
                fades.clear();
                left.clear();
            } else {
                for old in &before {
                    if now.iter().all(|plan| plan.id != old.id) {
                        left.push(0);
                        fades.extend((kind(old) != DeviceKind::Gain).then_some(0));
                    }
                }
            }
            rig.settle(&now);
            let sound = (0..frames).map(|_| {
                count += 1;
                let size = (f64::from(count / 50) * 1.7 + seed).sin().abs();
                [size, size * (f64::from(count) * 0.913 + seed).sin()]
            });
            let mut heard: Vec<Frame> = sound.collect();
            rig.process(&mut heard);
            for (at, frame) in heard.iter().enumerate() {
                for ages in [&mut fades, &mut left] {
                    for age in ages.iter_mut() {
                        *age += 1;
                    }
                    ages.retain(|age| *age < LEAVES);
                }
                for (_, gate) in &mut gates {
                    gate.advance();
                }
                for own in &mut promises {
                    let bound = own.next(&fades);
                    if last == Some(own.plan.id.get()) {
                        prop_assert!(
                            peak(*frame) <= bound,
                            "{step} {at}: {frame:?} > {bound} {fades:?} {deeds:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// 一定の音を通しながら `plans` を通し、隣どうしのフレームの差を見る。
    fn goes_without_a_step(plans: Script) -> Result<(), TestCaseError> {
        let quiet = |plan: &mut DevicePlan| {
            if let Some(ParamValue::Number(db)) = plan.settings.get(ParamId::GainDb) {
                plan.settings
                    .set(ParamId::GainDb, ParamValue::Number(db.clamp(-6.0, 6.0)))
                    .expect("in range");
            }
        };
        let mut now = vec![gain(1, 0.0), gain(2, -3.0), limiter(3, -3.0)];
        let mut next = 4;
        let mut rig = Rig::new(RATE);
        rig.settle(&now);
        let mut heard = vec![[1.0; 2]; 1_000];
        rig.process(&mut heard);
        let mut before = heard[999][0];
        for (deeds, frames) in plans {
            for deed in &deeds {
                apply(&mut now, *deed, &mut next);
            }
            now.iter_mut().for_each(quiet);
            rig.settle(&now);
            let mut heard = vec![[1.0; 2]; frames];
            rig.process(&mut heard);
            for (at, frame) in heard.iter().enumerate() {
                prop_assert!(
                    (frame[0] - before).abs() < 0.1,
                    "{at}: {before} → {} {deeds:?}",
                    frame[0]
                );
                before = frame[0];
            }
        }
        Ok(())
    }

    /// ランダムな列では、めったに揃わない間合い。
    #[test]
    fn rare_timings_keep_the_ceiling_without_a_step() {
        let scripts = [
            // バイパスしたデバイスが、末尾のリミッターのうしろへ行って、消えきらないうちに戻る。
            vec![
                (vec![Deed::Bypass(0), Deed::Move(0, 2), Deed::Remove(0)], 72),
                (vec![Deed::Move(1, 0), Deed::LevelLast(-16.5)], 400),
            ],
            // うしろのデバイスを抜いて、消えきってから、並べ替える。
            vec![
                (vec![Deed::Append(DeviceKind::Gain, -30.0)], 400),
                (vec![Deed::RemoveLast], 400),
                (vec![Deed::Move(0, 1), Deed::LevelLast(-20.0)], 400),
            ],
            // うしろの大きくするデバイスをバイパスして、消えきらないうちに、並べ替える。
            vec![
                (vec![Deed::Append(DeviceKind::Gain, 0.0)], 400),
                (vec![Deed::BypassLast], 60),
                (vec![Deed::Move(0, 1)], 400),
            ],
            // 続けて並べ替えて、あとから始めたつなぎが、先に終わる。
            vec![
                (
                    vec![Deed::Move(0, 7), Deed::Append(DeviceKind::Limiter, -14.0)],
                    1,
                ),
                (vec![Deed::Move(3, 0), Deed::RemoveLast], 700),
            ],
            // 新しい末尾のリミッターの、うしろに残るデバイスのさらにうしろで、リミッターが 2 つ抜けていく。
            vec![
                (vec![Deed::Append(DeviceKind::Limiter, 0.0)], 1_000),
                (
                    vec![
                        Deed::RemoveLast,
                        Deed::RemoveLast,
                        Deed::Insert(0, DeviceKind::Limiter, -30.0),
                        Deed::Bypass(1),
                        Deed::Bypass(2),
                    ],
                    700,
                ),
            ],
        ];
        for script in scripts {
            for racked in [false, true] {
                keeps_the_ceiling(script.clone(), 0.0, racked).expect("under the ceiling");
            }
            goes_without_a_step(script).expect("no step");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// 1 つの計画で、並べ替え・挿す・抜く・バイパス・天井をいくつ同時に変えても、続けて変えても、出口のどのサンプルも、
        /// **そのフレームの**末尾のリミッターの天井を超えない。効き始めの 5 ms は、天井は、元の大きさから、効き具合で動く。
        #[test]
        fn the_last_limiter_holds_its_ceiling_through_any_change_of_the_chain(
            plans in prop::collection::vec((prop::collection::vec(deed(&[
                DeviceKind::Gain, DeviceKind::Limiter, DeviceKind::Compressor,
            ]), 1..5), 1usize..700), 1..10),
            seed in 0.0f64..1.0,
            racked in any::<bool>(),
        ) {
            keeps_the_ceiling(plans, seed, racked)?;
        }

        /// 天井を守るために、音を飛ばさない: 一定の音に、ゲインとリミッターだけを、どう並べ替え・挿し・抜いても、1 フレームの
        /// 変わり方は、つなぎの傾きまで。
        #[test]
        fn no_change_of_the_chain_steps(
            plans in prop::collection::vec((prop::collection::vec(deed(&[DeviceKind::Gain, DeviceKind::Limiter]), 1..4), 1usize..900), 1..5),
        ) {
            goes_without_a_step(plans)?;
        }
    }
}
