//! オーディオクリップの発音: トラックに 1 つ。
//!
//! 読み方は、サンプラーの発音 ([`Sampler`]) と同じもの (同じ補間、同じつなぎめ)。違うのは、次のところ:
//!
//! - **鳴り終わっても、周の終わりまで残る。** 音がクリップより短ければ、残りは何も足さない (計算もしない)。残しておくのは、
//!   「もう鳴り終わった」と「まだ音が届いていない」を見分けるため: 計画を取り替えても、テンポを変えても、鳴り終わった音の
//!   終わりが、もう 1 度鳴ることはない。
//! - **鳴らし方を変えると、すぐ効く。** ファイルの同じところから、新しい鳴らし方で続ける ([`Reel::recut`])。
//!
//! # 交代
//!
//! 鳴っている音が別の音に替わるとき (別のクリップ、次の周、頭出し、差し替え、編集) は、いま鳴っている音と新しい音を、**足して 1 に
//! なる重み**で混ぜる ([`Mix`])。同じ音どうしなら大きさは変わらず、違う音でも段差ができず、どちらか大きいほうを超えない。
//!
//! - 長さは [`super::STEAL_FADE_SECONDS`]。新しい音の重みは、はじめほど速く増える: 境界ちょうどの打音のアタックを、なるべく
//!   残す。
//! - 頭から始まる音で、前の音が先に鳴り終わるなら、混ぜるのはそこまで。**前の音がなければ、混ぜない**: 録音されたアタックが、
//!   そのまま出る。
//! - 混ぜているあいだに、また替わったら、**混ぜ終わるまで待つ** ([`Want`]。1 ms まで。何度替わっても、最後のものだけ)。待っていた音は、
//!   待たずに始まっていたら読んでいるはずのところから鳴る。だから、いくら短い周でも、いくら続けて編集しても、計算するのは
//!   2 つまでで、重みの和は 1 のまま。

use aoto_core::{AudioClip, Beats, SampleRate, Warp};
use aoto_pcm::Sample;

use super::gate::Gate;
use super::kernel::Kernels;
use super::map::{Lender, Map};
use super::regions::{Join, Regions};
use super::sampler::{Patch, Sampler, LONG_LOOP_SECONDS};
use super::section::Spot;
use super::shade::Shade;
use super::source::Tuning;
use super::stretch::Stretcher;
use super::tape::{Pieces, Sound};
use crate::chain::Frame;
use crate::larder::Larder;
use crate::song::fade::Fading;

/// 混ぜるときに、1 度に計算するフレーム数。
const MIXED_AT_ONCE: usize = 64;

/// いま鳴っている音から、新しい音へ移る途中。
#[derive(Debug, Clone, Copy)]
struct Mix {
    done: u32,
    over: u32,
}

impl Mix {
    const fn left(self) -> u32 {
        self.over - self.done
    }

    /// 前の音の重みを返してから 1 フレーム進む。新しい音の重みは、1 からこれを引いたもの。
    fn tick(&mut self) -> f64 {
        self.done += 1;
        let left = 1.0 - f64::from(self.done) / (f64::from(self.over) + 1.0);
        left * left
    }
}

/// 次に鳴らすもの。いま混ぜている途中なら、混ぜ終わってから。
#[derive(Debug, Clone)]
enum Want {
    /// `age` フレーム前に始まったはずの周を鳴らす。`spare` は、それに丸めた残り (拍)。
    Start { patch: Patch, age: u64, spare: f64 },
    /// いまの音を、この鳴らし方で続ける。伸び縮みさせる音なら、クリップの頭から `since` 拍のところから
    /// (頼まれたときの拍。混ぜ終わるのを `waited` フレーム待てば、そのぶん先)。
    Recut {
        patch: Patch,
        since: f64,
        waited: u64,
    },
}

impl Want {
    const fn patch(&self) -> &Patch {
        match self {
            Self::Start { patch, .. } | Self::Recut { patch, .. } => patch,
        }
    }
}

/// エンジンの、いまの値。
#[derive(Debug, Clone, Copy)]
struct Setting {
    kernels: &'static Kernels,
    rate: SampleRate,
    /// 1 フレームに進む拍。
    pace: f64,
    /// 伸び縮みさせる音を途中から鳴らすとき、手前のつなぎをたどるか。
    replays: bool,
}

impl Setting {
    const fn of(tuning: &Tuning) -> Self {
        Self {
            kernels: tuning.kernels(),
            rate: tuning.rate(),
            pace: tuning.pace(),
            replays: true,
        }
    }
}

/// 音の鳴らし方: もとの速さで読むか、切れ端で伸び縮みさせるか。
#[expect(
    clippy::large_enum_variant,
    reason = "置き場は先に確保してある。箱に入れると、音声スレッドで確保することになる"
)]
#[derive(Debug, Clone)]
enum Deck {
    /// と、いまのフレームに丸めた残り (拍。[`Deck::at`])。
    Plain(Sampler, f64),
    /// 塊を借りて読むもの。ワープはないので、残りは要らない。
    Streamed(Sampler, Gate),
    Warped(Stretcher),
}

impl Deck {
    /// `patch` を鳴らし始めてから `since` 拍のところの区間。ワープがないか、テンポが音とどこでもぴったり同じなら `None`: 区間を
    /// 見るまでもなく、ワープを切ったときと、同じ音になる。
    fn spot(patch: &Patch, pace: f64, since: f64) -> Option<Spot<'_>> {
        let map = patch.map.as_ref();
        let map = map.filter(|map| !map.runs_at(patch.pace(), pace))?;
        Some(Spot::of(patch, map, pace, since))
    }

    /// オーディオクリップを、テンポ `bpm` の曲の頭から鳴らすもの。写しは `lender` が貸す。
    fn of_clip(
        audio: &AudioClip,
        sample: &Sample,
        rate: SampleRate,
        (bpm, lender): (f64, &mut Lender),
    ) -> Option<(Self, Patch, Setting)> {
        let sound = Sound::Whole(sample.clone());
        let patch = Patch::of_clip(audio, &sound, rate, |warp| Some(lender.lend(warp)))?;
        let setting = Setting {
            kernels: Kernels::shared(),
            rate,
            pace: bpm / 60.0 / f64::from(rate.hz()),
            replays: true,
        };
        let deck = Self::at(&patch, &setting, (0, 0.0), false)?;
        Some((deck, patch, setting))
    }

    /// 頭から `age` フレームめのところから。
    /// `spare` は、`age` に丸めた残り (拍。1 フレームに満たない): 伸び縮みする音は、替わるたびにずれないよう、時計に入れる。
    fn at(patch: &Patch, setting: &Setting, (age, spare): (u64, f64), edge: bool) -> Option<Self> {
        let Setting {
            kernels,
            rate,
            pace,
            ..
        } = *setting;
        let since = frames(age) * pace + spare;
        if let Some(spot) = Self::spot(patch, pace, since) {
            if spot.stretches() {
                return Self::stretched(patch, setting, (age, spare, edge));
            }
            return Self::plainly(patch, setting, (spot.start(), since), edge);
        }
        let voice = Sampler::reel(patch, kernels, age, edge)?;
        Some(match patch.sound() {
            Sound::Whole(_) => Self::Plain(voice, spare),
            Sound::Pieces(_) => Self::Streamed(voice, Gate::new(rate)),
        })
    }

    /// もとの速さで、鳴り始めてから `age` フレームめのところから。曲では、クリップの頭から `since` 拍。
    fn plainly(
        patch: &Patch,
        setting: &Setting,
        (age, since): (u64, f64),
        edge: bool,
    ) -> Option<Self> {
        let voice = Sampler::reel(patch, setting.kernels, age, edge)?;
        Some(Self::Plain(voice, since - frames(age) * setting.pace))
    }

    fn stretched(patch: &Patch, setting: &Setting, from: (u64, f64, bool)) -> Option<Self> {
        let clock = (setting.rate, setting.pace);
        let map = patch.map.as_ref()?;
        let replays = setting.replays;
        Stretcher::at(patch, map, setting.kernels, clock, from, replays).map(Self::Warped)
    }

    /// いまの読み方のまま、テンポ `pace` で、`since` 拍のところから続けられるなら、時計だけを合わせる。続けられなければ `false`。
    ///
    /// `is_new` は、テンポが届いたところか。マーカーを越えただけなら、伸び縮みさせている音には触らない: 時計を合わせ直すだけでも、
    /// つなぎの選び方が変わって、音が変わる。
    fn goes_on(&mut self, patch: &Patch, (pace, is_new): (f64, bool), since: f64) -> bool {
        let Some(spot) = Self::spot(patch, pace, since) else {
            return false;
        };
        match self {
            Self::Warped(voice) if spot.stretches() => {
                if is_new {
                    voice.retempo(pace);
                }
                true
            }
            Self::Plain(voice, spare) if !spot.stretches() && spot.keeps(voice.place()) => {
                *spare = since - frames(voice.age()) * pace;
                true
            }
            Self::Warped(_) | Self::Plain(..) | Self::Streamed(..) => false,
        }
    }

    /// 同じ音を、`patch` の鳴らし方で続ける。もとの速さの音は、ファイルの同じところから。伸び縮みさせる音は、曲と合っている
    /// はずのところから: クリップの頭から `since` 拍。
    fn recut(&self, patch: &Patch, setting: &Setting, since: f64) -> Option<Self> {
        if patch.map.is_some() {
            let age = age(since, setting.pace);
            let spare = since - frames(age) * setting.pace;
            return Self::at(patch, setting, (age, spare), false);
        }
        match self {
            Self::Plain(voice, spare) => voice.recut(patch).map(|voice| Self::Plain(voice, *spare)),
            Self::Streamed(voice, gate) => voice
                .recut(patch)
                .map(|voice| Self::Streamed(voice, gate.again())),
            Self::Warped(voice) => {
                let age = patch.age_at(voice.position_in(patch));
                Sampler::reel(patch, setting.kernels, age, false)
                    .map(|voice| Self::Plain(voice, 0.0))
            }
        }
    }

    /// 前の音と同じ打音を、どちらか一方だけが鳴らすように、始めるところを 2 フレームまでずらしたもの。曲では、いま `since` 拍。
    ///
    /// `hits` は、前の音とこの音の、次の打音までのフレーム数。どちらの音もマーカーから 1 フレーム近くまで離れうるので、2 つが大きく違えば、
    /// 同じ打音の、手前と後ろにいる。前の音がもう鳴らしたなら、後ろから。まだなら、手前から。
    fn agreeing(
        self,
        (before, own): (i64, i64),
        patch: &Patch,
        setting: &Setting,
        since: f64,
    ) -> Self {
        let is_due = before <= 1;
        if before.abs_diff(own) <= 3 || (!is_due && own > 1) {
            return self;
        }
        let way = if is_due { -1.0 } else { 1.0 };
        let moved = |steps: u32| {
            let far = way * 0.5 * f64::from(steps);
            match &self {
                // 刻みの上だけ。
                Self::Plain(..) if steps % 2 == 1 => None,
                Self::Plain(voice, _) => {
                    let whole = i64::from(steps / 2);
                    let whole = if is_due { -whole } else { whole };
                    let age = voice.age().checked_add_signed(whole)?;
                    Self::plainly(patch, setting, (age, since), false)
                }
                _ => {
                    let from = (since + far * setting.pace).max(0.0);
                    let whole = age(from, setting.pace);
                    let spare = from - frames(whole) * setting.pace;
                    Self::stretched(patch, setting, (whole, spare, false))
                }
            }
        };
        let found = (1..=4_u32).find_map(|steps| {
            let mut deck = moved(steps)?;
            let hit = deck.until_hit();
            let fits = match (is_due, deck.is_warped()) {
                (true, true) => hit == 0,
                (true, false) => hit <= 1,
                (false, _) => hit > 1,
            };
            if !fits {
                return None;
            }
            if deck.is_warped() {
                deck.move_clock(-way * 0.5 * f64::from(steps) * setting.pace);
            }
            Some(deck)
        });
        found.unwrap_or(self)
    }

    /// いま読んでいるところはそのままで、時計だけを `beats` 拍進める。
    fn move_clock(&mut self, beats: f64) {
        match self {
            Self::Plain(_, spare) => *spare += beats,
            Self::Streamed(..) => {}
            Self::Warped(voice) => voice.move_clock(beats),
        }
    }

    /// 曲に合わせる音なら、クリップの頭からの拍。1 フレームに `pace` 拍進んできた。
    fn elapsed(&self, pace: f64) -> Option<f64> {
        match self {
            Self::Warped(voice) => Some(voice.elapsed()),
            Self::Plain(voice, spare) => voice
                .is_mapped()
                .then(|| frames(voice.age()) * pace + spare),
            Self::Streamed(..) => None,
        }
    }

    fn done(&self) -> bool {
        match self {
            Self::Plain(voice, _) | Self::Streamed(voice, _) => voice.done(),
            Self::Warped(voice) => voice.done(),
        }
    }

    fn frames_left(&self) -> u32 {
        match self {
            Self::Plain(voice, _) | Self::Streamed(voice, _) => voice.frames_left(),
            Self::Warped(voice) => voice.frames_left(),
        }
    }

    /// 次の音に替わる。消えていくあいだは、いまの読み方のまま。まだ鳴っていない打音は、鳴らさない。`same` は、同じ音の続きに替わるとき。
    fn leave(&mut self, same: bool, over: u32) {
        match self {
            Self::Warped(voice) => voice.coast(),
            // ワープを入れていなければ、いままでの混ぜ方のまま。
            Self::Plain(voice, _) | Self::Streamed(voice, _)
                if same && voice.until_hit() < i64::from(over) =>
            {
                voice.give_up();
            }
            Self::Plain(..) | Self::Streamed(..) => {}
        }
    }

    /// 次の打音が鳴るまでのフレーム数 (いま鳴るなら 0)。
    fn until_hit(&self) -> i64 {
        match self {
            Self::Plain(voice, _) | Self::Streamed(voice, _) => voice.until_hit(),
            Self::Warped(voice) => voice.until_hit(),
        }
    }

    const fn is_warped(&self) -> bool {
        matches!(self, Self::Warped(_))
    }

    fn stop(&mut self) {
        match self {
            Self::Plain(voice, _) | Self::Streamed(voice, _) => voice.stop(),
            Self::Warped(voice) => voice.stop(),
        }
    }

    fn render(&mut self, out: &mut [Frame], larder: Option<&Larder>) -> usize {
        match self {
            Self::Plain(voice, _) => voice.render(None, out),
            Self::Streamed(voice, gate) => render_pieces(voice, gate, larder, out),
            Self::Warped(voice) => voice.render(out),
        }
    }

    /// 自分のほかに読んでいる音の数。
    fn joining(&self) -> u64 {
        match self {
            Self::Plain(..) | Self::Streamed(..) => 0,
            Self::Warped(voice) => voice.joining(),
        }
    }
}

/// 塊を借りて読む発音の、次の `out.len()` フレームを足す。塊のないところは、消えている ([`Gate`])。
fn render_pieces(
    voice: &mut Sampler,
    gate: &mut Gate,
    larder: Option<&Larder>,
    out: &mut [Frame],
) -> usize {
    let Sound::Pieces(sound) = voice.sound().clone() else {
        return 0;
    };
    let tape = Pieces::new(larder, &sound);
    gate.ask(voice, &tape);
    let mut lived = 0;
    for (part, done) in out
        .chunks_mut(MIXED_AT_ONCE)
        .zip((0..).step_by(MIXED_AT_ONCE))
    {
        if voice.done() {
            break;
        }
        let mut gains = [1.0; MIXED_AT_ONCE];
        let gains = gains.get_mut(..part.len()).unwrap_or_default();
        lived = done
            + if gate.write(voice, &tape, gains) {
                voice.render_from(&tape, None, part)
            } else {
                let mut heard = [[0.0; 2]; MIXED_AT_ONCE];
                let heard = heard.get_mut(..part.len()).unwrap_or_default();
                let scout = voice.scout();
                let sounded = voice.render_from(&tape, None, heard);
                // 途中で鳴り終わったら、そこまで。
                tape.miss(scout.missing(voice, &tape, sounded));
                for (([l, r], [left, right]), gain) in part.iter_mut().zip(heard).zip(gains) {
                    *l += *left * *gain;
                    *r += *right * *gain;
                }
                sounded
            };
    }
    lived
}

const fn frames(count: u64) -> f64 {
    count as f64
}

/// 1 フレームに `pace` 拍進む曲の、`beats` 拍のフレーム数。
fn age(beats: f64, pace: f64) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`as` は、負の数を 0 に、大きすぎる数を上限に寄せる"
    )]
    let age = (beats / pace).round() as u64;
    age
}

#[derive(Debug, Clone, Default)]
pub(super) struct Reel {
    /// いま鳴らしている (混ぜている途中なら、移っていく先の) 音。
    now: Option<Deck>,
    /// その、計画どおりの鳴らし方 (`now` のものは、立ち上げを省いていることがある)。
    played: Option<Patch>,
    /// 混ぜている途中の、前の音。
    old: Option<Deck>,
    mix: Option<Mix>,
    want: Option<Want>,
    /// 離したか。次に書くフレームから消え始める: 同じフレームで次の音が始まるなら、消さずに、そこから混ぜる。
    released: bool,
    stopped: bool,
    fade_frames: u32,
    /// これから鳴らす音のための値と、いま鳴っている音の、1 フレームに進む拍。
    setting: Option<Setting>,
    pace: f64,
    /// 次に区間を見るまでのフレーム数 ([`super::section`])。混ぜている途中なら、0 のまま、混ぜ終わるのを待つ。
    section: Option<u64>,
    /// 曲の配置のフェード。
    shade: Shade,
}

impl Reel {
    /// これから鳴らす (なければ、いま鳴らしている) 鳴らし方。
    pub(super) fn patch(&self) -> Option<&Patch> {
        let want = self.want.as_ref().map(Want::patch);
        want.or(self.played.as_ref())
    }

    /// 鳴らし方が `patch` になっても、いまの音を鳴らし続けられるか。同じ音なら、できる: まるごと置くか少しずつ読むかが替わっても、鳴っている
    /// 音は、鳴り始めたときの読み方のまま ([`Reel::recut`])。ただし、伸び縮みさせるなら、まるごと要る。
    pub(super) fn follows(&self, patch: &Patch) -> bool {
        let own = self.patch().map(Patch::sound);
        own.is_some_and(|own| {
            own.is_same(patch.sound()) && (patch.map.is_none() || matches!(own, Sound::Whole(_)))
        })
    }

    /// 次に書くフレームから、`patch` の、周の頭から `age` フレームめのところに替わる。何も鳴っていなくて、途中からなら、立ち上げる。
    /// `spare` は、`age` に丸めた残り (拍): 捨てると、あとでテンポが遅くなったとき、その比だけ、ずれが大きくなる。
    pub(super) fn turn_to(&mut self, patch: &Patch, (age, spare): (u64, f64), tuning: &Tuning) {
        self.want = Some(Want::Start {
            patch: patch.clone(),
            age,
            spare,
        });
        self.setting = Some(Setting::of(tuning));
        self.fade_frames = tuning.fade_frames();
        self.released = false;
    }

    /// 鳴らし方を `patch` に、テンポを `tuning` のものに変える ([`Deck::recut`])。`since` は、クリップの頭からの拍。
    /// どちらも変わっていなければ (テンポは、伸び縮みさせる音だけ)、何もしない。音の読み方は、いまのまま。
    pub(super) fn recut(&mut self, patch: &Patch, since: f64, tuning: &Tuning) {
        let sound = self.patch().map(Patch::sound);
        let kept = sound.filter(|own| *own != patch.sound());
        let kept = kept.map(|own| patch.reading(own));
        let patch = kept.as_ref().unwrap_or(patch);
        let setting = Setting::of(tuning);
        let before = self.setting.map_or(setting.pace, |setting| setting.pace);
        let moved = patch.map.is_some() && before.to_bits() != setting.pace.to_bits();
        let same = self.patch() == Some(patch);
        if same && !moved {
            return;
        }
        self.setting = Some(setting);
        self.want = match self.want.take() {
            Some(Want::Start {
                age: waited, spare, ..
            }) => {
                let since = frames(waited) * before + spare;
                let turned = age(since, setting.pace);
                let (age, spare) = if moved {
                    (turned, since - frames(turned) * setting.pace)
                } else {
                    (waited, spare)
                };
                Some(Want::Start {
                    patch: patch.clone(),
                    age,
                    spare,
                })
            }
            None if same && self.goes_on(Some(setting.pace), since) => return,
            // 待っているあいだも、曲は、そのときのテンポで進んでいる。
            Some(Want::Recut { since, waited, .. }) => Some(Want::Recut {
                patch: patch.clone(),
                since: since + frames(waited) * before,
                waited: 0,
            }),
            None => Some(self.recut_now(patch, since)),
        };
    }

    /// 曲のテンポが、途中で `tuning` のものに変わった。曲に合わせる音は、クリップの頭から `since` 拍のところから、新しいテンポで続く。
    ///
    /// 変化を含むフレームも、前のテンポのまま進んでいる。その 1 フレームに満たないずれを、ここで直す (残すと、変化のたびに溜まる)。
    /// 変化がフレームの頭にあれば、ずれはないので、そこで人がテンポを変えたのと、1 ビットも違わない。
    pub(super) fn keep_time(&mut self, since: f64, tuning: &Tuning) {
        let Some(patch) = self.patch().filter(|patch| patch.map.is_some()).cloned() else {
            return;
        };
        if let Some(deck) = self.now.as_mut().filter(|_| self.want.is_none()) {
            let own = deck.elapsed(self.pace).unwrap_or(since);
            // 1 tick より小さいずれは、位置ではなく、数え方の丸め。
            if (since - own).abs() > Beats::from_ticks(1).to_f64() {
                deck.move_clock(since - own);
            }
        }
        self.recut(&patch, since, tuning);
    }

    /// いまの音を、読み方を替えずに続けられるなら、続ける ([`Deck::goes_on`])。`new` は、届いたテンポ (1 フレームに進む拍)。
    fn goes_on(&mut self, new: Option<f64>, since: f64) -> bool {
        let pace = new.unwrap_or(self.pace);
        let (Some(deck), Some(patch)) = (&mut self.now, &self.played) else {
            return false;
        };
        let since = deck.elapsed(self.pace).unwrap_or(since);
        let goes_on = deck.goes_on(patch, (pace, new.is_some()), since);
        if goes_on {
            self.pace = pace;
            self.watch();
        }
        goes_on
    }

    /// 次に区間を見るところを決める。
    fn watch(&mut self) {
        let now = self.now.as_ref().zip(self.played.as_ref());
        self.section = now.and_then(|(deck, patch)| {
            let since = deck.elapsed(self.pace)?;
            Deck::spot(patch, self.pace, since)?.until_next()
        });
    }

    /// マーカーを越えた。次の区間が、いまの読み方のままでよければ、続ける。そうでなければ、移る。
    fn pass_marker(&mut self) {
        let over = self.section == Some(0) && self.want.is_none() && !self.released;
        if over && !self.goes_on(None, 0.0) {
            self.section = None;
            let patch = self.played.clone().filter(|_| self.now.is_some());
            self.want = patch.map(|patch| self.recut_now(&patch, 0.0));
        }
    }

    /// いまの音の続きを、`patch` で。自分の時計があれば、クリップの頭からの拍は、それで。
    fn recut_now(&self, patch: &Patch, since: f64) -> Want {
        let own = self.now.as_ref().and_then(|deck| deck.elapsed(self.pace));
        Want::Recut {
            patch: patch.clone(),
            since: own.unwrap_or(since),
            waited: 0,
        }
    }

    /// 離す。まだ鳴り始めていない音は、鳴らさない。
    pub(super) fn release(&mut self) {
        if !self.released {
            self.want = None;
            self.released = true;
            self.stopped = false;
        }
    }

    /// 1 フレームでも鳴らしたか。
    pub(super) const fn has_begun(&self) -> bool {
        self.now.is_some()
    }

    /// 1 つめのほかに読んでいる音の数: 混ぜている途中の前の音と、それぞれの、つないでいる途中のほかの切れ端 (2 まで)。
    /// 合わせて 5 まで。ふだんは 1 まで。
    pub(super) fn fading(&self) -> u64 {
        let voices = [&self.now, &self.old].into_iter().flatten();
        u64::from(self.old.is_some()) + voices.map(Deck::joining).sum::<u64>()
    }

    /// 消音したあとで、もう何も鳴らない。
    pub(super) fn done(&self) -> bool {
        let silent = |voice: &Option<Deck>| voice.as_ref().is_none_or(Deck::done);
        self.released && self.want.is_none() && silent(&self.now) && silent(&self.old)
    }

    /// 待っているものへ移り始める。`fade` は、これから鳴らす配置のもの。
    fn turn(&mut self, fade: Option<&Fading<'_>>) {
        let Some(setting) = self.setting else {
            return;
        };
        match self.want.take() {
            None => return,
            Some(Want::Start { patch, age, spare }) => {
                let before = self.now.take().filter(|voice| !voice.done());
                let over = match &before {
                    _ if age > 0 => self.fade_frames,
                    Some(voice) => voice.frames_left().min(self.fade_frames),
                    None => 0,
                };
                // 前の音が最後まで受け止めるなら、区間の途中から始まる音も、自分では立ち上げない (2 重に下げない)。
                self.shade.leave();
                self.shade.enter(fade);
                let own_edge = before.is_none() || over < self.fade_frames;
                self.now = Deck::at(&patch, &setting, (age, spare), own_edge);
                self.played = Some(patch);
                self.begin_mix(before, over, false);
            }
            Some(Want::Recut {
                patch,
                since,
                waited,
            }) => {
                let Some(before) = self.now.take() else {
                    return;
                };
                let since = since + frames(waited) * setting.pace;
                // 待つあいだにテンポが変わっていれば、前の音は古いテンポで進んでいて、曲と合っていない: 打音の境を、それでは決めない。
                let in_step = waited == 0 || self.pace.to_bits() == setting.pace.to_bits();
                self.now = if in_step {
                    self.hand_over(&before, &patch, &setting, since)
                } else {
                    before.recut(&patch, &setting, since)
                };
                // 曲に合わせる音は、鳴り終わっていても、新しい鳴らし方ではまだ続いていることがある。
                let again = patch.map.is_some();
                self.played = Some(patch);
                let before = Some(before).filter(|voice| !voice.done());
                if again || before.is_some() {
                    self.shade.leave();
                    // 伸び縮みする音との交代なら、打音は、これからの音のもの。それが鳴るまでに、混ぜ終わる。
                    let is_warped =
                        |deck: &Option<Deck>| deck.as_ref().is_some_and(Deck::is_warped);
                    let warped = is_warped(&self.now) || is_warped(&before);
                    let hit = self.now.as_ref().filter(|_| warped);
                    let hit = hit.map_or(i64::MAX, Deck::until_hit);
                    let hit = u32::try_from(hit).unwrap_or(u32::MAX);
                    self.begin_mix(before, self.fade_frames.min(hit), warped);
                }
            }
        }
        self.pace = setting.pace;
        self.watch();
    }

    /// `before` の続きを、`patch` の鳴らし方で。打音は、どちらか一方だけが鳴らす。
    ///
    /// 頭のフレームへの丸めはテンポごとに違うので、ちょうど替わるところの打音は、前の音がもう鳴らしたのに、次の音でも「いま」に
    /// なったり、どちらの音でも「いま」でなくなったりする。前の音がもう鳴らしていれば、そのすぐ後ろから読む。どちらも鳴らさないなら、
    /// いま鳴らす ([`Self::catch`])。どちらも、時計はずらさない: ずらした半フレームは、あとでテンポが遅くなると、その比だけ大きくなる。
    fn hand_over(
        &self,
        before: &Deck,
        patch: &Patch,
        setting: &Setting,
        since: f64,
    ) -> Option<Deck> {
        // もとの速さの区間は、マーカーから 1 フレーム近くまで離れうる。
        let is_loose =
            |deck: &Deck, pace| !deck.is_warped() && Deck::spot(patch, pace, since).is_some();
        // もとの速さの区間には、つなぎがない: たどらずに、マーカーの言うところから始める。たどる手間は 1 つで数十 µs あり、区間の境は、
        // 全トラックが同じブロックで何度も越えうる。
        let setting = &Setting {
            replays: !is_loose(before, self.pace),
            ..*setting
        };
        let now = before.recut(patch, setting, since)?;
        let same = self.played.as_ref().is_some_and(|it| it.map == patch.map);
        if patch.map.is_none() || !same {
            return Some(now);
        }
        let near = age(self.pace, setting.pace).cast_signed() + 1;
        let hits = (before.until_hit(), now.until_hit());
        if is_loose(before, self.pace) || is_loose(&now, setting.pace) {
            return Some(now.agreeing(hits, patch, setting, since));
        }
        match hits {
            (2.., 0) => {
                let past = 0.51 * setting.pace;
                let mut voice = before.recut(patch, setting, since + past)?;
                voice.move_clock(-past);
                Some(voice)
            }
            (0, due) if due > near => self.catch(patch, setting, since).or(Some(now)),
            _ => Some(now),
        }
    }

    /// 替わる前のテンポでは「いま」に丸まり、新しいテンポでは過ぎてしまう打音から、鳴らし始める。前の 1 フレームの半分は、新しい
    /// テンポでは何フレームにもなるので、時計はずらさない: そのあとの打音は、曲の拍で鳴る。
    fn catch(&self, patch: &Patch, setting: &Setting, since: f64) -> Option<Deck> {
        let map = patch.map.as_ref()?;
        let from = |since: f64| {
            let age = age(since, setting.pace);
            let spare = since - frames(age) * setting.pace;
            let clock = (setting.rate, setting.pace);
            let from = (age, spare, false);
            Stretcher::at(patch, map, setting.kernels, clock, from, setting.replays)
        };
        let back = since - 0.5 * self.pace;
        let due = u64::try_from(from(back)?.until_hit()).ok()?;
        let hit = back + frames(due) * setting.pace;
        let mut voice =
            from(hit).filter(|voice| hit <= since + setting.pace && voice.until_hit() == 0)?;
        voice.move_clock(since - hit);
        Some(Deck::Warped(voice))
    }

    fn begin_mix(&mut self, mut before: Option<Deck>, over: u32, same: bool) {
        if over > 0 {
            if let Some(before) = &mut before {
                before.leave(same, over);
            }
            self.old = before;
            self.mix = Some(Mix { done: 0, over });
        }
    }

    /// 次の `out.len()` フレームを足す。返すのは、音を足したフレーム数。`fade` は、曲が動いていれば、その時計と、鳴らしている配置のフェード。
    /// `larder` は、借りている塊。
    pub(super) fn render(
        &mut self,
        mut out: &mut [Frame],
        fade: Option<Fading<'_>>,
        larder: Option<&Larder>,
    ) -> usize {
        let (mut at, mut lived) = (0, 0);
        while !out.is_empty() {
            let fade = fade.map(|fade| fade.later(at));
            if self.mix.is_none() {
                self.pass_marker();
                self.turn(fade.as_ref());
            }
            if self.released && !self.stopped {
                self.stopped = true;
                for voice in [&mut self.now, &mut self.old].into_iter().flatten() {
                    voice.stop();
                }
            }
            let run = self.mix.map_or(usize::MAX, |mix| mix.left() as usize);
            let marker = self.section.filter(|left| *left > 0);
            let marker = marker.and_then(|left| usize::try_from(left).ok());
            let run = run.min(marker.unwrap_or(usize::MAX)).min(out.len());
            let (part, rest) = std::mem::take(&mut out)
                .split_at_mut_checked(run)
                .unwrap_or_default();
            let sounded = self.render_part(part, fade, larder);
            if sounded > 0 {
                lived = at + sounded;
            }
            let waited = part.len() as u64;
            self.section = self.section.map(|left| left.saturating_sub(waited));
            match &mut self.want {
                Some(Want::Start { age, .. }) => *age = age.saturating_add(waited),
                Some(Want::Recut { waited: so_far, .. }) => *so_far += waited,
                None => {}
            }
            at += part.len();
            out = rest;
        }
        lived
    }

    /// 混ぜ終わるところを越えない `out` を足す。
    fn render_part(
        &mut self,
        out: &mut [Frame],
        fade: Option<Fading<'_>>,
        larder: Option<&Larder>,
    ) -> usize {
        // 次の音を待っているあいだは、もう別の配置を鳴らしていることがある。
        let follows = !self.released && !matches!(self.want, Some(Want::Start { .. }));
        if follows {
            self.shade.follow(fade.as_ref(), self.fade_frames);
        }
        let Some(mut mix) = self.mix else {
            if !self.shade.is_open(fade.as_ref(), follows, out.len()) {
                return self.render_shaded(out, (fade, follows), larder);
            }
            let now = self.now.as_mut();
            return now.map_or(0, |voice| voice.render(out, larder));
        };
        let was = self.shade.old();
        let (mut at, mut lived) = (0, 0);
        for part in out.chunks_mut(MIXED_AT_ONCE) {
            let mut heard = [[[0.0; 2]; MIXED_AT_ONCE]; 2];
            let [now, old] = &mut heard;
            for (voice, own) in [(&mut self.now, &mut *now), (&mut self.old, &mut *old)] {
                let own = own.get_mut(..part.len()).unwrap_or_default();
                let sounded = voice.as_mut().map_or(0, |voice| voice.render(own, larder));
                if sounded > 0 {
                    lived = lived.max(at + sounded);
                }
            }
            let mut gains = [1.0; MIXED_AT_ONCE];
            let gains = gains.get_mut(..part.len()).unwrap_or_default();
            let fade = fade.map(|fade| fade.later(at));
            self.shade.write(fade.as_ref(), follows, gains);
            for ((([l, r], now), old), gain) in part.iter_mut().zip(now).zip(old).zip(gains) {
                let fading = mix.tick();
                let (now_part, old_part) = (*gain * (1.0 - fading), was * fading);
                *l += now[0] * now_part + old[0] * old_part;
                *r += now[1] * now_part + old[1] * old_part;
            }
            at += part.len();
        }
        self.mix = (mix.left() > 0).then_some(mix);
        if self.mix.is_none() {
            self.old = None;
        }
        lived
    }

    /// 混ぜていないところの `out` を、フェードの大きさを掛けて足す。
    fn render_shaded(
        &mut self,
        out: &mut [Frame],
        (fade, follows): (Option<Fading<'_>>, bool),
        larder: Option<&Larder>,
    ) -> usize {
        let (mut at, mut lived) = (0, 0);
        for part in out.chunks_mut(MIXED_AT_ONCE) {
            let mut heard = [[0.0; 2]; MIXED_AT_ONCE];
            let mut gains = [1.0; MIXED_AT_ONCE];
            let heard = heard.get_mut(..part.len()).unwrap_or_default();
            let gains = gains.get_mut(..part.len()).unwrap_or_default();
            let sounded = self.now.as_mut();
            let sounded = sounded.map_or(0, |voice| voice.render(heard, larder));
            if sounded > 0 {
                lived = at + sounded;
            }
            let fade = fade.map(|fade| fade.later(at));
            self.shade.write(fade.as_ref(), follows, gains);
            for (([l, r], heard), gain) in part.iter_mut().zip(heard).zip(gains) {
                *l += heard[0] * *gain;
                *r += heard[1] * *gain;
            }
            at += part.len();
        }
        lived
    }
}

/// オーディオクリップ `audio` を、`rate` のエンジンで、テンポ `bpm` の曲の頭から鳴らすときの、立ち上がりと、終わりの消える部分の
/// 長さ (ファイルのフレーム)。鳴らないなら `None`。画面の波形のフェードを、発音そのものと突き合わせるためのもの。
#[must_use]
pub fn clip_slopes(
    audio: &AudioClip,
    sample: &Sample,
    rate: SampleRate,
    bpm: f64,
) -> Option<[f64; 2]> {
    let mut lender = Lender::default();
    let (deck, patch, setting) = Deck::of_clip(audio, sample, rate, (bpm, &mut lender))?;
    // 区間ごとに読み方が替わる音の長さは、どこも、鳴る時間で決まる。
    let deck = match Deck::spot(&patch, setting.pace, 0.0) {
        Some(_) => Deck::stretched(&patch, &setting, (0, 0.0, false))?,
        None => deck,
    };
    match deck {
        Deck::Plain(voice, _) | Deck::Streamed(voice, _) => Some(voice.slopes()),
        Deck::Warped(voice) => {
            // 出力のフレームで数えた長さを、そのあいだに読むファイルの長さに直す。
            let warp = audio.warped()?;
            let spans = audio.spans(sample.frames() as u64)?;
            let [start, end] = [spans.start, spans.region.end].map(frames);
            let [rise, fall] = voice.slopes().map(|slope| slope * setting.pace);
            Some([
                warp.frame_at(warp.beat_at(start) + rise) - start,
                end - warp.frame_at(warp.beat_at(end) - fall),
            ])
        }
    }
}

/// 伸び縮みさせてくり返すクリップの、折り返しのつなぎ方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lapped {
    /// つなぎ方。重ねる長さは、出力のフレーム (鳴る時間)。
    pub join: Join,
    /// 重ねるあいだに読む、ループの終わりの長さ (ファイルのフレーム)。
    pub heard: f64,
}

/// オーディオクリップ `audio` を [`clip_slopes`] と同じように鳴らすときの、ループのつなぎ方。伸び縮みさせないか、くり返さないなら
/// `None` (つなぎ方は [`Regions`] のとおり)。これも、画面の絵と突き合わせるためのもの。
#[must_use]
pub fn clip_lap(audio: &AudioClip, sample: &Sample, rate: SampleRate, bpm: f64) -> Option<Lapped> {
    let mut lender = Lender::default();
    let (_, patch, setting) = Deck::of_clip(audio, sample, rate, (bpm, &mut lender))?;
    // 折り返しを鳴らすのは、ループの終わりを含む区間の読み方。
    let map = patch.map.as_ref()?;
    let beat_at = |place: u64| map.beat_at(patch.frame_of(place.cast_signed()));
    let turn = beat_at(patch.cycle?.end) - beat_at(patch.skip) - setting.pace;
    if !Deck::spot(&patch, setting.pace, turn)?.stretches() {
        return None;
    }
    let Deck::Warped(voice) = Deck::stretched(&patch, &setting, (0, 0.0, false))? else {
        return None;
    };
    let join = voice.lap_join()?;
    let over = if let Join::Cross(over) = join {
        over
    } else {
        0
    };
    let (_, regions) = Regions::of_clip(audio, sample.frames() as u64, sample.rate())?;
    let (warp, end) = (audio.warped()?, frames(regions.repeated?.to));
    let from = warp.frame_at(warp.beat_at(end) - frames(over) * setting.pace);
    Some(Lapped {
        join,
        heard: end - from,
    })
}

impl Patch {
    /// オーディオクリップ `audio` を、`rate` のエンジンで鳴らす 1 組。区間がファイルの外なら `None` (何も鳴らない)。
    ///
    /// 写しは `lend` から借りる。ループが短く、波形の 1 周として鳴るもの ([`LONG_LOOP_SECONDS`] より短い) は、伸び縮みさせない:
    /// 折り返す間隔が音の高さなので、テンポに合わせると、高さが変わってしまう。
    pub(crate) fn of_clip(
        audio: &AudioClip,
        sound: &Sound,
        rate: SampleRate,
        lend: impl FnOnce(&Warp) -> Option<Map>,
    ) -> Option<Self> {
        let (start, regions) = Regions::of_clip(audio, sound.frames() as u64, sound.rate())?;
        let mut patch = Self::tape(sound, (regions.start, regions.end), rate)?;
        patch.begin(start);
        patch.fade(audio.fade_in_ms, audio.fade_out_ms, rate);
        let mut tone = false;
        if let Some(repeated) = regions.repeated {
            let around = frames(repeated.to - repeated.from);
            tone = around < LONG_LOOP_SECONDS * f64::from(sound.rate().hz());
            patch.repeat(repeated);
        }
        patch.map = audio.warped().filter(|_| !tone).and_then(lend);
        patch.pitch(f64::from(audio.transpose) + f64::from(audio.fine) / 100.0);
        patch.level(audio.gain_db);
        Some(patch)
    }
}

#[cfg(test)]
mod tests;
