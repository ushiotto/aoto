//! 弾いた音を鳴らす: 鍵とペダル ([`crate::live`]) を、アームしたトラックの発音に当て、その時計を、曲が止まっているあいだも進める。
//!
//! 確保しない。

use aoto_core::{BeatPosition, Beats, PadId, SampleFrame, TrackId};

use crate::chain::Chain;
use crate::jot::{Down, Jotter};
use crate::live::{Group, LiveDeed, Player, Strike, Tap};
use crate::plan::RenderPlan;
use crate::slots::Slots;
use crate::stream::{signed, Flow};
use crate::strip::Quiet;
use crate::timeline::Timeline;
use crate::voices::{Onset, Tuning};
use crate::Engine;

/// 弾いた音を、アームしたトラックで鳴らす。
struct Band<'a> {
    plan: &'a RenderPlan,
    slots: &'a mut Slots,
    /// 計画の並び順。
    chains: &'a mut [Chain],
    flows: &'a mut [Flow],
    tuning: &'a Tuning,
    /// 次に書くフレームと、弾いた音の時計での、その頭の時刻。
    frame: SampleFrame,
    now: i64,
    jotter: &'a mut Jotter,
}

impl Player for Band<'_> {
    fn strike(&mut self, struck: Strike, bend: f64) {
        self.slots.fingers.press(struck, bend, self.now);
        let tracks = self.plan.tracks().iter().zip(self.chains.iter_mut());
        for ((track, chain), route) in tracks.zip(&self.slots.route) {
            let (Some(played), Some(hand), Some(strip)) = (
                self.slots.played.get_mut(*route),
                self.slots.hands.get_mut(*route),
                self.slots.strips.get_mut(*route),
            ) else {
                continue;
            };
            if track.armed {
                // ノートのデバイスがあれば、そのフレームを書く直前に入る ([`Flow::admit`])。
                let plain = track.notes.is_empty();
                hand.press(struck.index, !plain);
                if plain {
                    played.strike(struck, bend, (&track.source, self.tuning), Onset::NOW);
                    // デバイスのあるトラックでは、押したフレームのうちに離した鍵は鳴らない ([`Hand::release`])。
                    self.jotter.hear(track.id, Down::from(&struck));
                }
                chain.wake(0);
                strip.settle(&track.strip, self.plan.sample_rate());
            }
        }
    }

    fn release(&mut self, index: usize, tag: u64) {
        let tracks = self.plan.tracks().iter().zip(self.flows.iter_mut());
        for ((track, flow), route) in tracks.zip(&self.slots.route) {
            // まだ流れに入っていない鍵は、なかったことになる。
            let hand = self.slots.hands.get_mut(*route);
            if hand.is_some_and(|hand| hand.release(index)) {
                flow.key_off(&track.notes, (index, tag), self.frame);
            }
        }
        for pool in &mut self.slots.played {
            pool.note_off(index, tag, self.tuning);
        }
    }

    fn stop(&mut self, whose: Group) {
        for flow in self.flows.iter_mut() {
            flow.drop_keys(whose, self.frame);
        }
        for pool in &mut self.slots.played {
            pool.drop_step(whose, self.tuning);
            pool.stop(whose, self.tuning);
        }
    }

    fn bend(&mut self, channel: u8, bend: f64) {
        let whose = Group::channel(channel);
        for flow in self.flows.iter_mut() {
            flow.bend(whose, bend);
        }
        self.slots.fingers.bend(whose, bend);
        for pool in &mut self.slots.played {
            pool.bend(whose, bend, self.tuning);
        }
    }
}

/// 鳴らせないあいだ。
pub(crate) struct Mute;

impl Player for Mute {
    fn strike(&mut self, _: Strike, _: f64) {}
    fn release(&mut self, _: usize, _: u64) {}
    fn stop(&mut self, _: Group) {}
    fn bend(&mut self, _: u8, _: f64) {}
}

impl Engine {
    /// 弾いた音のイベント 1 つを、次に書くフレームで起こす。
    pub(crate) fn play(&mut self, plan: &RenderPlan, deed: LiveDeed) {
        self.work.events += 1;
        let now = self.clock_in(plan, true);
        // 鳴っているものがないときに片づけたマスターの音量は、鳴り始めるときの値から。
        let speed = self.speed(plan);
        self.master
            .settle((plan, speed), self.rate, Quiet::Sounding);
        if let LiveDeed::Pad {
            track,
            pad,
            velocity,
        } = deed
        {
            self.tap(plan, (track, pad), velocity);
            return;
        }
        if deed == LiveDeed::ReleaseAll {
            // 離してから: 離したあとも鳴り続けるワンショットは、鍵のものと一緒に止まる。
            while let Some(tap) = self.presses.due(SampleFrame::new(u64::MAX)) {
                self.untap(plan, tap);
            }
        }
        let mut band = Band {
            plan,
            slots: &mut self.slots,
            chains: &mut self.chains,
            flows: &mut self.flows,
            tuning: &self.tuning,
            frame: self.frame,
            now,
            jotter: &mut self.jotter,
        };
        self.keys.apply(deed, &mut band);
    }

    /// `track` のドラムのパッド `pad` を、次に書くフレームで 1 度鳴らす ([`crate::live`])。鳴らないパッドなら、何もしない。
    fn tap(&mut self, plan: &RenderPlan, (track, pad): (TrackId, PadId), velocity: u8) {
        let tracks = plan.tracks().iter().zip(self.chains.iter_mut());
        let mut tracks = tracks.zip(&self.slots.route);
        let Some(((track, chain), route)) = tracks.find(|((own, _), _)| own.id == track) else {
            return;
        };
        let (Some(patch), Some(note), Some(played), Some(strip)) = (
            track.source.pad(pad),
            track.source.pad_note(pad),
            self.slots.played.get_mut(*route),
            self.slots.strips.get_mut(*route),
        ) else {
            return;
        };
        let until = self.frame.saturating_add(self.tuning.tap_frames());
        let (tap, before) = self.presses.press(track.id, (note, velocity), until);
        played.tap((tap.index, tap.tag), patch, velocity, &self.tuning);
        self.jotter.hear(track.id, Down::from(&tap));
        chain.wake(0);
        strip.settle(&track.strip, plan.sample_rate());
        if let Some(before) = before {
            self.untap(plan, before);
        }
    }

    /// 聞くために鳴らしたパッドを離す。
    pub(crate) fn untap(&mut self, plan: &RenderPlan, tap: Tap) {
        let tracks = plan.tracks().iter().zip(&self.slots.route);
        for (_, route) in tracks.filter(|(track, _)| track.id == tap.track) {
            if let Some(played) = self.slots.played.get_mut(*route) {
                played.note_off(tap.index, tap.tag, &self.tuning);
            }
        }
    }

    /// 弾いた音の時計: 曲が動いていれば曲の、止まっていれば自分の。
    pub(crate) fn live_clock(&self) -> Option<&Timeline> {
        self.transport.timeline().or(self.free.as_ref())
    }

    /// 押さえている鍵と、ノートのデバイスが持っている音の時刻を、`by` だけずらす。
    pub(crate) fn shift_live(&mut self, by: i64) {
        self.slots.fingers.shift(by);
        self.flows.iter_mut().for_each(|flow| flow.shift(by));
    }

    /// 弾いた音の時計が、次に書くフレームの頭で指す時刻。時計が跳んでいたら (曲が動き出した・止まった、頭出し)、
    /// 押さえている鍵と、鳴っている音の離す時刻を、同じだけずらす。
    ///
    /// 曲が動いていれば、曲の時計。止まっていれば自分で進み、止めたときは、止めた位置から続く。ただし、どのトラックでも何も押さえて
    /// いない (デバイスも何も持っていない) ところで弾いたら (`played`)、そこが拍 0 になる: 弾いた鍵は、すぐ鳴る。
    pub(crate) fn clock_in(&mut self, plan: &RenderPlan, played: bool) -> i64 {
        // 曲が動いていれば、何を押さえているかは見ない。
        let rolling = self.transport.timeline();
        let holding = rolling.is_none()
            && (self.slots.hands.iter().any(|hand| !hand.is_empty())
                || self.flows.iter().any(Flow::is_holding));
        let restarts = played && !holding;
        // 止まっているあいだは、止まっているところのテンポで進む。
        let held = self.transport.position_at(self.frame).unwrap_or_default();
        let bpm = plan.time().tempo().at(held.beats());
        let now = if let Some(timeline) = rolling {
            self.free = None;
            timeline.beats_at(self.frame)
        } else if let Some(free) = self.free.as_mut().filter(|_| !restarts) {
            if free.bpm() != bpm {
                free.retempo(self.frame, bpm);
            }
            free.beats_at(self.frame)
        } else if restarts || holding || !self.flows.iter().all(Flow::is_idle) {
            let from = if restarts { 0 } else { self.beat };
            let from = Beats::from_ticks(u64::try_from(from).unwrap_or(0));
            let position = BeatPosition::new(from, 0);
            let free = Timeline::anchored(self.rate, bpm, self.frame, position);
            self.free = Some(free);
            from
        } else {
            return self.beat;
        };
        let now = signed(now.ticks());
        let by = now.saturating_sub(self.beat);
        if by != 0 {
            self.shift_live(by);
        }
        self.beat = now;
        now
    }
}
