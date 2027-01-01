//! 推定を作るときに見る、もう 1 つの組。判定の組の 1 回めで、[`Side::Tune`] の決まった音色に合わせすぎたと分かったので足した。
//!
//! パターンも音色も、決まった並びから選ばず、広い範囲からでたらめに作る。判定には使わない。

use crate::material::{Case, Group, Truth};
use crate::sounds::{whole, Canvas, Clock, Rng};

const TAU: f64 = std::f64::consts::TAU;

/// 太鼓 1 組の音色。
struct Drums {
    low: f64,
    sweep: f64,
    decay: f64,
    click: f64,
    snare: (f64, f64),
    hat: f64,
}

impl Drums {
    fn new(rng: &mut Rng) -> Self {
        Self {
            low: rng.ratio(38.0, 75.0),
            sweep: rng.between(0.5, 6.0),
            decay: rng.ratio(0.05, 0.35),
            click: rng.between(0.0, 0.5),
            snare: (rng.ratio(140.0, 320.0), rng.ratio(0.03, 0.2)),
            hat: rng.ratio(0.008, 0.08),
        }
    }

    fn kick(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        on.add(at, self.decay * 5.0, |t| {
            let turns = self.low * (t + self.sweep * 0.02 * (1.0 - (-t / 0.02).exp()));
            let body = (TAU * turns).sin() * (-t / self.decay).exp();
            level * (body + self.click * rng.noise() * (-t / 0.003).exp())
        });
    }

    fn snare(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let (hz, decay) = self.snare;
        on.add(at, decay * 5.0, |t| {
            let body = 0.5 * (TAU * hz * t).sin() * (-t / 0.05).exp();
            level * (body + 0.6 * rng.noise() * (-t / decay).exp())
        });
    }

    fn hat(&self, on: &mut Canvas, rng: &mut Rng, at: f64, level: f64) {
        let mut last = 0.0;
        on.add(at, self.hat * 5.0, |t| {
            let now = rng.noise();
            let high = now - last;
            last = now;
            level * 0.5 * high * (-t / self.hat).exp()
        });
    }
}

/// 16 分 16 個の、でたらめな太鼓。スネアは 2・4 拍め (半分の速さなら 3 拍め)。
fn pattern(rng: &mut Rng, group: Group) -> ([bool; 16], [bool; 16], [bool; 16]) {
    let (mut kick, mut snare, mut hat) = ([false; 16], [false; 16], [false; 16]);
    let busy = match group {
        Group::Breakbeat => 0.3,
        _ => 0.08,
    };
    let four = group != Group::Breakbeat && group != Group::HalfTime && rng.chance(0.6);
    for (step, kick) in kick.iter_mut().enumerate() {
        *kick = step == 0 || four && step % 4 == 0 || !four && step == 8 && rng.chance(0.6);
        *kick |= !four && step % 2 == 0 && step % 8 != 4 && rng.chance(busy);
        *kick |= !four && step % 2 == 1 && rng.chance(busy * 0.5);
    }
    let bare = four && rng.chance(0.3);
    if group == Group::HalfTime {
        snare[8] = true;
        kick[8] = false;
    } else if !bare {
        snare[4] = true;
        snare[12] = true;
        if group == Group::Breakbeat {
            for step in [7, 9, 15] {
                snare[step] = rng.chance(0.3);
            }
        }
    }
    let hats = rng.pick(&[1_usize, 2, 2, 4]);
    for (step, hat) in hat.iter_mut().enumerate() {
        *hat = if hats == 4 {
            step % 4 == 2
        } else {
            step % hats == 0
        };
    }
    (kick, snare, hat)
}

fn truth(clock: &Clock, steady: bool) -> Truth {
    Truth {
        bpm: clock.bpm(),
        beats: clock.beats().to_vec(),
        steady,
    }
}

fn drums(rng: &mut Rng, group: Group) -> (Canvas, Truth) {
    let bpm = rng.ratio(70.0, 190.0);
    let beat = 60.0 / bpm;
    let front = if group == Group::Front {
        rng.between(0.2, 3.0)
    } else {
        0.0
    };
    let looped = matches!(group, Group::Loops | Group::TailedLoops);
    let bars = if looped {
        rng.pick(&[1, 2, 4, 8])
    } else {
        1 + whole(18.0 / beat / 4.0)
    };
    let tail = if group == Group::TailedLoops {
        rng.between(0.3, 2.4)
    } else {
        0.0
    };
    let length = front + bars as f64 * 4.0 * beat + tail;
    let clock = if group == Group::Drift {
        let turns = rng.between(0.5, 2.0);
        Clock::drifting(front, bpm, bars * 4, 0.02, turns, rng.unit())
    } else {
        Clock::steady(front, bpm, bars * 4)
    };
    let swing = if group == Group::Swung {
        rng.between(0.54, 0.67)
    } else {
        0.5
    };
    let kit = Drums::new(rng);
    let (kick, snare, hat) = pattern(rng, group);
    let mut on = Canvas::new(rng.pick(&[44_100, 48_000]), length);
    let hats = rng.between(0.1, 0.5);
    for step in 0..bars * 16 {
        let place = step % 16;
        let late = if step % 2 == 1 {
            swing * 2.0 - 1.0
        } else {
            0.0
        };
        let at = clock.at((step as f64 + late) / 4.0) + rng.between(-0.001, 0.001).max(-front);
        let level = rng.between(0.85, 1.0);
        if kick[place] {
            kit.kick(&mut on, rng, at, level);
        }
        if snare[place] {
            let soft = if place % 4 == 0 { 0.7 } else { 0.3 };
            kit.snare(&mut on, rng, at, level * soft);
        }
        if hat[place] {
            kit.hat(&mut on, rng, at, level * hats);
        }
    }
    if group == Group::Loops || group == Group::TailedLoops {
        on.clip(rng.between(0.6, 1.5));
    }
    if group == Group::TailedLoops && rng.chance(0.5) {
        let apart = beat * 0.75;
        for n in whole(apart * on.rate)..on.out.len() {
            on.out[n] += 0.45 * on.out[n - whole(apart * on.rate)];
        }
    }
    (on, truth(&clock, group != Group::Drift))
}

/// 歪んだ 4 つ打ち: 余韻が次の拍まで続き、うるさいループが重なることもある。
fn hard(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.between(150.0, 220.0);
    let beat = 60.0 / bpm;
    let beats = 4 * (1 + whole(18.0 / beat / 4.0));
    let clock = Clock::steady(0.0, bpm, beats);
    let mut on = Canvas::new(48_000, beats as f64 * beat);
    let (low, decay) = (rng.ratio(38.0, 70.0), beat * rng.between(0.4, 2.0));
    let (sweep, punch) = (rng.between(1.0, 9.0), rng.between(0.0, 1.0));
    for at in clock.beats() {
        on.add(*at, beat, |t| {
            let turns = low * (t + sweep * 0.025 * (1.0 - (-t / 0.025).exp()));
            (TAU * turns).sin() * ((-t / decay).exp() + punch * (-t / 0.02).exp())
        });
    }
    on.clip(rng.ratio(1.5, 30.0));
    if rng.chance(0.6) {
        // 16 分の、1 小節でくり返すうるさい音。
        let level = rng.ratio(0.15, 2.0);
        let steps: Vec<(f64, f64)> = (0..16)
            .map(|_| {
                (
                    if rng.chance(0.55) {
                        rng.between(0.3, 1.0)
                    } else {
                        0.0
                    },
                    rng.ratio(90.0, 2_000.0),
                )
            })
            .collect();
        for step in 0..beats * 4 {
            let (size, hz) = steps[step % 16];
            let wild = rng.between(0.0, 1.0);
            on.add(step as f64 * beat / 4.0, beat / 4.0, |t| {
                let tone = (TAU * hz * t).sin().signum();
                level * size * (wild * rng.noise() + (1.0 - wild) * tone)
            });
        }
        on.clip(rng.between(1.0, 3.0));
    }
    (on, truth(&clock, true))
}

fn bass(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.ratio(70.0, 180.0);
    let beat = 60.0 / bpm;
    let bars = 1 + whole(18.0 / beat / 4.0);
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let mut on = Canvas::new(48_000, bars as f64 * 4.0 * beat);
    let every = rng.pick(&[1_usize, 2, 2, 3]);
    let notes: Vec<Option<f64>> = (0..16)
        .map(|step| {
            (step % every == 0 && (step == 0 || rng.chance(0.85))).then(|| rng.ratio(40.0, 110.0))
        })
        .collect();
    let (attack, hold) = (rng.ratio(0.002, 0.03), rng.between(0.4, 1.0));
    for step in 0..bars * 16 {
        let Some(hz) = notes[step % 16] else { continue };
        let length = every as f64 * beat / 4.0 * hold;
        on.add(step as f64 * beat / 4.0, length, |t| {
            let size = (t / attack).min((length - t) / 0.01).clamp(0.0, 1.0);
            size * [1.0, 2.0, 3.0]
                .map(|n| (TAU * hz * n * t).sin() / n)
                .iter()
                .sum::<f64>()
        });
    }
    (on, truth(&clock, true))
}

/// 伸びる和音。立ち上がりは 5〜400 ms で、まっすぐにも、あとから急にも。余韻は、次の和音に重なることもある。
fn pads(rng: &mut Rng) -> (Canvas, Truth) {
    let bpm = rng.ratio(65.0, 160.0);
    let beat = 60.0 / bpm;
    let bars = whole(18.0 / beat / 4.0).max(3) + 1;
    let clock = Clock::steady(0.0, bpm, bars * 4);
    let mut on = Canvas::new(44_100, bars as f64 * 4.0 * beat);
    let (swell, fall) = (rng.ratio(0.005, 0.4), rng.ratio(0.02, 1.2));
    let curved = rng.chance(0.5);
    let every = rng.pick(&[1_usize, 2, 2, 4]);
    for start in (0..bars * 4).step_by(every) {
        let root = rng.ratio(90.0, 330.0);
        let tones =
            [1.0, 1.25, 1.5, 2.0].map(|n| (root * n * rng.between(0.998, 1.002), rng.unit()));
        let held = every as f64 * beat;
        on.add(start as f64 * beat, held + fall, |t| {
            let up = (t / swell).min(1.0);
            let up = if curved {
                up * up * (3.0 - 2.0 * up)
            } else {
                up
            };
            let size = up * ((held + fall - t) / fall).clamp(0.0, 1.0);
            let tone = tones.map(|(hz, from)| {
                let parts = [1.0, 2.0, 3.0].map(|n| (TAU * (hz * n * t + from)).sin() / n);
                parts.iter().sum::<f64>()
            });
            size * tone.iter().sum::<f64>()
        });
    }
    (on, truth(&clock, true))
}

/// 拍のない、伸び続ける音。近い高さどうしがうなる (少ないほど、うなりは規則正しい) か、音量がゆっくり揺れる。
fn drone(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(48_000, 15.0);
    let root = rng.ratio(40.0, 200.0);
    let apart = rng.ratio(0.002, 0.03);
    for _ in 0..rng.pick(&[2, 2, 3, 3, 4, 6, 8]) {
        let wide = rng.between(1.0 - apart, 1.0 + apart);
        let hz = root * f64::from(rng.pick(&[1_i32, 1, 1, 2, 2, 3])) * wide;
        let (size, from) = (rng.between(0.4, 1.0), rng.unit());
        on.add(0.0, 15.0, |t| size * (TAU * (hz * t + from)).sin());
    }
    if rng.chance(0.4) {
        let (rate, deep) = (rng.ratio(0.3, 5.0), rng.between(0.1, 0.6));
        for (n, x) in on.out.iter_mut().enumerate() {
            *x *= 1.0 - deep * (0.5 + 0.5 * (TAU * rate * n as f64 / 48_000.0).sin());
        }
    }
    on
}

/// 間隔のでたらめな打音。
fn scatter(rng: &mut Rng) -> Canvas {
    let mut on = Canvas::new(48_000, 15.0);
    let kit = Drums::new(rng);
    let (least, most) = (rng.between(0.06, 0.2), rng.between(0.5, 1.5));
    let mut at = rng.unit();
    while at < 14.5 {
        let level = rng.between(0.3, 1.0);
        match rng.pick(&[0, 1, 2]) {
            0 => kit.kick(&mut on, rng, at, level),
            1 => kit.snare(&mut on, rng, at, level),
            _ => kit.hat(&mut on, rng, at, level),
        }
        at += rng.between(least, most);
    }
    on
}

pub fn case(group: Group, number: u64) -> Case {
    let mut rng = Rng::new(0x5EED_0000_0000 + group as u64 * 1_000_003 + number);
    let rng = &mut rng;
    let beaten = |(on, truth)| (on, Some(truth));
    let (mut on, truth) = match group {
        Group::Hard => beaten(hard(rng)),
        Group::Bass => beaten(bass(rng)),
        Group::Pads => beaten(pads(rng)),
        Group::Drone => (drone(rng), None),
        Group::Scatter => (scatter(rng), None),
        _ => beaten(drums(rng, group)),
    };
    on.scale_to(0.9);
    on.floor(rng, 1e-4);
    Case {
        name: format!("wide {group:?} {number}"),
        rate: on.hz,
        samples: on.out,
        truth,
    }
}
