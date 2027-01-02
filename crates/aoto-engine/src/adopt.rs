//! 新しい計画と、曲の時計の切り替わりを、エンジンに当てる: 置き場を受け取り、位置と起動を決め、鳴っているものを合わせ直す。
//!
//! 呼ぶのは [`Engine::render_heard`] だけで、どれも音を書く前に済む。確保しない。

use aoto_core::{BeatPosition, Beats, DeviceId, Host, SampleFrame, TrackId};

use crate::band::Mute;
use crate::course::Course;
use crate::launch::{Hearing, Now, Passage};
use crate::live::LiveEvent;
use crate::meters::Window;
use crate::plan::RenderPlan;
use crate::slots::{Clock, Whose};
use crate::stream::signed;
use crate::strip::Quiet;
use crate::transport::{Jump, Lead, Turn};
use crate::Engine;

#[cfg(doc)]
use crate::plan::ClipPlan;

impl Engine {
    /// `plan` が持ってきたエフェクトの置き場を、自分のものにする。続けて鳴るデバイスの状態は引き継ぎ、それまでの置き場は
    /// 計画に預ける (制御側が、計画と一緒に解放する)。確保も解放もしない。
    ///
    /// 置き場は 1 度しか受け取れない。ほかのエンジンが受け取ったあとの計画なら偽 ([`RenderPlan`] の写しを渡す)。
    pub(crate) fn house(&mut self, plan: &RenderPlan) -> bool {
        if self.housed == Some(plan.stamp()) {
            return true;
        }
        let Some((mut chains, cues, mut flows, mut scores, mut clock)) =
            plan.racks().take(self.resident)
        else {
            return false;
        };
        let index = plan.index();
        for (own, chain) in chains.iter_mut().enumerate() {
            let mut old = self.chains.iter_mut().enumerate();
            let Some((before, old)) = old.find(|(_, old)| old.host() == chain.host()) else {
                continue;
            };
            // ノートの流れがあるのは、トラックだけ (マスターのチェーンにはない)。
            if let (Some(flow), Some(before)) = (flows.get_mut(own), self.flows.get_mut(before)) {
                flow.follow(before);
            }
            if let (Some(score), Some(before)) = (scores.get_mut(own), self.scores.get_mut(before))
            {
                // 鳴っていないトラックの履歴は、もう捨ててある。マスターの時計は、鳴っていなくても進んでいて、このあと着く音の拍を
                // 遅れのぶん前で読むので、いつも引き継ぐ。
                if old.is_active() || chain.host() == Host::Master {
                    score.follow(before);
                }
            }
            let place = |id: TrackId| index.place(id).filter(|place| *place > own);
            chain.follow(old, place, |id: DeviceId| index.cue(id));
        }
        clock.follow(&mut self.clock);
        self.metronome.aim(plan.latency_frames());
        plan.racks().give_back((
            std::mem::replace(&mut self.chains, chains),
            std::mem::replace(&mut self.cues, cues),
            std::mem::replace(&mut self.flows, flows),
            std::mem::replace(&mut self.scores, scores),
            std::mem::replace(&mut self.clock, clock),
        ));
        self.housed = Some(plan.stamp());
        true
    }

    /// 別の文書: 前の文書の音 (発音も、メトロノームの鳴りかけも)、位置、当てたもの、カウントインを持ち越さない
    /// (再生中でも)。新しい文書は、曲の頭で止まっているところから、この計画を当てる。別の文書の同じ ID は別のものなので、
    /// エフェクトの置き場を受け取る前に、まっさらにしておく。
    pub(crate) fn open_document(&mut self, plan: &RenderPlan) {
        self.generation = Some(plan.generation());
        self.clear_tracks();
        self.clock.forget();
        self.keys.forget();
        self.presses.forget();
        self.metronome.cut();
        self.transport.open();
        self.launched = 0;
        self.master.clear();
        self.window = Window::CLEAR;
    }

    /// 鳴らせない `frames` フレームが過ぎた。鳴らさないあいだに過ぎたイベントは、当てられない。押さえたままの発音を残さないよう、ここで捨てて、
    /// 合う計画が来たら (同じ印でも) 合わせ直す。
    pub(crate) fn pass_unheard(&mut self, events: &[LiveEvent], frames: u64) {
        if self.adopted.take().is_some() {
            self.silence();
            self.metronome.cut();
            self.master.clear();
        }
        for event in events {
            self.keys.apply(event.deed, &mut Mute);
        }
        self.meter_clock.advance(frames);
        self.frame = self.frame.saturating_add(frames);
    }

    /// 新しい計画を当てる: 位置、頼まれた起動、曲の時計。`output` は、このブロックの先頭が出る時刻、`quiet` は、当てる前に鳴っていたか。
    pub(crate) fn adopt(&mut self, plan: &RenderPlan, output: Option<u64>, quiet: Quiet) {
        self.adopted = Some(plan.stamp());
        let transport = plan.transport();
        self.generation = Some(plan.generation());
        let unset = self.transport.position_at(self.frame).is_none();
        let sought = transport.seeks != self.transport.applied().seeks;
        let halted = !self.is_rolling();
        let before = self.transport.timeline().cloned();
        let turn = self
            .transport
            .adopt(transport, self.rate, plan.time(), self.frame);
        let position = self.transport.position_at(self.frame);
        let position = position.map_or(transport.origin, BeatPosition::beats);
        let bpm = plan.time().tempo().at(position);
        self.set_tempo(plan, bpm);
        self.slots.seat(plan);
        if halted || sought || turn == Turn::Retriggered {
            self.pass_from(position, false);
        } else if let Some((before, now)) = before.as_ref().zip(self.transport.timeline()) {
            if before.plain() != now.plain() {
                self.past.push(before.plain().clone());
                if !plan.time().tempo().is_constant() {
                    self.keep_time(plan, None);
                }
            }
        }
        let hearing = output.zip(self.transport.timeline());
        let now = Now {
            hearing: hearing.map(|(output, timeline)| Hearing {
                frame: self.frame,
                output,
                timeline,
                passage: self.passage,
                past: &self.past,
            }),
            position,
            launch_beat: match unset {
                true if self.frame == SampleFrame::ZERO => transport.origin,
                true => Beats::ZERO,
                false => position,
            },
            meter: plan.time().meter(),
            seeks: transport.seeks,
            sought,
            home: self.slots.home,
        };
        self.slots.disarm(
            plan,
            (self.launched, self.frame),
            &mut self.flows,
            &self.tuning,
        );
        let states = (&mut *self.chains, &mut *self.flows, &mut *self.scores);
        self.slots.launch(plan, self.launched, &now, states);
        let mut lanes = self.slots.lanes.iter();
        let going = lanes.any(|lane| lane.source.active().is_some() && !lane.asked);
        self.slots
            .row
            .adopt(plan.rows(), self.launched, &now, going);
        self.slots.asked_at = self.frame;
        self.slots.end_row();
        self.launched = plan.launches();
        let whose = match turn {
            Turn::Retriggered => Whose::Retriggered,
            Turn::Kept => Whose::All,
        };
        // 止まっていたところから動くのも、移ったうち: 位置は同じでも、秒の速さの LFO は周の頭に戻る。
        let began = halted && self.is_rolling();
        let moved = sought || began || turn == Turn::Retriggered;
        let moved = moved && quiet != Quiet::Sounding;
        let quiet = if moved { Quiet::Moved } else { quiet };
        self.enter(plan, whose, Lead::default(), quiet);
    }

    /// このフレームで起きることを済ませる (多くても 2 つ)。返すのは、ループを折り返したなら、その始まりと戻した長さと、
    /// クリップの時計で足りない長さ ([`ClipPlan::schedule_from`])。
    pub(crate) fn take_jumps(&mut self, plan: &RenderPlan) -> (Option<(Beats, Beats)>, Lead) {
        if let Some(ended) = self.transport.cross(plan.time(), self.frame) {
            self.past.push(ended);
            self.follow_tempo(plan);
            self.keep_time(plan, None);
        }
        let (mut wrapped, mut lead) = (None, Lead::default());
        for _ in 0..2 {
            let Some(jump) = self
                .transport
                .due(plan.transport(), plan.time(), self.frame)
            else {
                break;
            };
            self.work.jumps += 1;
            self.follow_tempo(plan);
            match jump {
                Jump::Rolled => self.pass_here(),
                Jump::Aligned { from, to } => {
                    self.pass_here();
                    let meter = plan.time().meter();
                    for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
                        if let Some(lane) = self.slots.lanes.get_mut(*route) {
                            lane.align(track, from, to, meter);
                        }
                    }
                    let row = &mut self.slots.row;
                    row.align(plan.rows(), from, to, meter);
                }
                Jump::Wrapped {
                    start,
                    by,
                    lead: before,
                } => {
                    // クリップは自分の時計で続く: 頭だけを動かし、鳴っている発音には触らない。
                    for (track, route) in plan.tracks().iter().zip(&self.slots.route) {
                        if let Some(lane) = self.slots.lanes.get_mut(*route) {
                            lane.wrap(track, by, start);
                        }
                    }
                    self.slots.row.wrap(plan.rows(), by, start);
                    if !plan.time().tempo().is_constant() {
                        self.keep_time(plan, Some(before));
                    }
                    // ノートの流れも同じ: ちょうど 1 周ぶん戻す (フレームに満たない端数で、ステップの頭からずれない)。
                    self.shift_live(-signed(by.ticks()));
                    self.beat = signed(start.ticks());
                    self.pass_from(start, true);
                    (wrapped, lead) = (Some((start, by)), before);
                    continue;
                }
            }
            let quiet = self.quiet(Quiet::Moved);
            self.enter(plan, Whose::Retriggered, lead, quiet);
        }
        (wrapped, lead)
    }

    /// 曲が動いていれば、次に書くフレームで起きる起動・停止・フォローアクションを起こす。鳴らすものが 1 つでも変わったら真。
    pub(crate) fn launch_due(&mut self, plan: &RenderPlan, wrapped: Option<Beats>) -> bool {
        if wrapped.is_none() && !self.slots.waiting() {
            return false;
        }
        let Some(timeline) = self.transport.timeline() else {
            return false;
        };
        let next = self.frame.saturating_add(1);
        let now = (timeline.beats_at(self.frame), timeline.beats_at(next));
        self.slots
            .due(plan, (self.frame, now), wrapped, &mut self.work)
    }

    /// 置き場を、計画といまの位置に合わせる。[`Whose::Retriggered`] なら、その前に、押さえている発音をすべて離す
    /// (鳴らし直し・頭出し・カウントインの終わり: 移った先で鳴っているはずのノートは、途中から鳴る)。
    ///
    /// 値の目標が同じなら、向かう途中のもの (ストリップ、マスター) は、そのまま続く: 頭出しをしても、傾斜は
    /// やり直しにも飛ばしにもならない。`quiet` は、合わせる前に、鳴っているものがなかったか ([`Self::quiet`])。
    pub(crate) fn enter(&mut self, plan: &RenderPlan, whose: Whose, lead: Lead, quiet: Quiet) {
        if whose == Whose::Retriggered {
            for pool in &mut self.slots.pools {
                pool.release_all(&self.tuning);
            }
        }
        self.clock_in(plan, false);
        let tempo = plan.time().tempo();
        let clock = self.transport.timeline().map(|timeline| Clock {
            timeline,
            frame: self.frame,
            lead,
        });
        let course = clock.map(|own| Course::of(own.timeline, tempo));
        let live = course.or(self.free.as_ref().map(Course::free));
        let mark = Some(tempo.mark());
        let retimed = std::mem::replace(&mut self.tempo_mark, mark) != mark;
        self.slots.adopt(
            plan,
            whose,
            (clock, live, self.frame),
            (&self.tuning, retimed),
            (&mut self.chains, &mut self.flows),
            &mut self.work.index_reads,
        );
        let speed = self.speed(plan);
        self.master.settle((plan, speed), self.rate, quiet);
    }

    /// 曲が、次に書くフレームの、拍 `from` から進み始めた。
    const fn pass_from(&mut self, from: Beats, wrapped: bool) {
        self.passage = Passage {
            at: self.frame,
            from,
            wrapped,
        };
    }

    /// 曲が、いまの位置から進み始めた。
    fn pass_here(&mut self) {
        let position = self.transport.position_at(self.frame);
        self.pass_from(position.map_or(Beats::ZERO, BeatPosition::beats), false);
    }
}
