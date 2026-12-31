//! トラック・グループ・リターンのあいだの音の道と、その遅れをそろえる仕組み。
//!
//! # 処理の順番は、制御側が決める
//!
//! 制御側 ([`compile`]) が、出力とセンドの道 ([`EdgePlan`]) から「音の来るものが先」の並びを作り、計画のトラックをその順に置く。
//! 道の先は、いつも並びの後ろにある。音声スレッドは、並びを頭から 1 度なぞるだけ: 再帰も、探すこともしない。
//! リターンもグループもなければ、並びは ID の順 (並べ替えたことがなければ、プロジェクトの順) のまま。
//!
//! # 遅れをそろえる
//!
//! 音が合流するところ (グループ、リターン、マスター) では、いちばん遅く着く道に、ほかの道を合わせて遅らせる。
//! 長さは制御側が、デバイスの種類から決まる遅れ ([`crate::chain::latency`]) から決める。チェーンの中で足すのは
//! [`LayoutPlan::arrivals`] だけ: 並列のところは、いちばん遅い道のぶんだけ遅れる (ミュートした道も数える)。だから、同じ音がどの道を通っても、
//! 合流するところに同じフレームで着く。鳴っているかどうかにも、バイパスにも、ミュートにもよらない。
//!
//! 遅らせる線 ([`Line`]) は、トラック 1 つに 1 本。チェーンを出たところの音を書き、道ごとに違う長さだけ前を読んで、
//! そのあとでストリップやセンドの量をかける。線は計画が持ってくる (制御側が確保する)。長さは、その計画に要るだけで、
//! いちばん長くても [`max_compensation_frames`]。遅れのあるデバイスが 1 つもなければ、線はない。
//!
//! # 鍵
//!
//! コンプレッサーがほかのトラックの音で動くとき ([`aoto_core::Command::DeviceSetKey`])、鍵も道の 1 本 ([`Port::Key`]) になる。
//! 出どころは、チェーンを出たところ (ストリップの前): 鍵のトラックの音量・パン・ミュート・ソロは効かない。先は、トラックの入口では
//! なく、コンプレッサーの鍵の置き場 ([`Cue`])。順番は、出力やセンドと同じ「音の来るものが先」。
//!
//! 鍵と、下げる音は、同じ拍の音どうしが同じフレームで会う。鍵のほうが早く着くなら、鍵の道を遅らせる。鍵のほうが遅いなら、
//! コンプレッサーが、自分の音をそのぶん余分に遅らせて待つ ([`Compiled::delays`])。そのトラックの遅れが増えたことは、ほかの
//! 遅れと同じに、合流するところでそろえる。
//!
//! # 鳴らしながらつなぎ替える
//!
//! - **遅らせる長さが変わる** ([`Tap`]): 新しい長さのぶんの音が線に溜まるのを待ってから、古い位置で読んだ音と新しい位置で読んだ音を、
//!   [`SWITCH`] かけてつなぐ。遅れのあるデバイスを挿したチェーンも、同じだけ待って、同じ時間でつなぐ ([`crate::chain`]) ので、
//!   ほかのトラックと一緒に動く。
//! - **開くのを待っている道** ([`Edge::wait_for`]) の遅れが変わったら、新しい長さで、はじめから待つ: まだ何も出していないので、
//!   つなぐ音がない。待っているあいだに消えた道は、その場で消える。
//! - **道が増える・消える・先が変わる** ([`Edge`]): 新しい道は 0 から開き、なくなった道は、先がまだあれば 0 へ閉じてから消える。
//!   先のグループごと消えたら、代わりの道がすぐに開く。
//!
//! 鳴っていなかったトラックでは、どれも途中なしで効く。先が、処理の順で前になった (行き先を逆向きにつなぎ替えた) ときも、前の道はすぐに消える。どの値も 1 フレームずつ進むので、ブロックの切り方によらない。

use aoto_core::{
    Automated, Device, DeviceId, DeviceKind, DeviceSettings, Heard, Host, MixParam, Project,
    SampleRate, Smoothing, TrackId, MAX_RETURNS, MAX_TRACKS,
};

use crate::chain::{
    db_to_gain, effects_of, latency, Frame, LayoutPlan, Layouts, Smoothed, MAX_EFFECTS,
};
use crate::envelope::{glide, Cursor, Page, Reading, RUN, SHORTEST};
use crate::strip::{scale, step, Mix, Strip, StripPlan};

/// 道をつなぎ替える時間。
pub const SWITCH: Smoothing = Smoothing::Ramp { ms: 5 };

fn switch_frames(rate: SampleRate) -> u32 {
    SWITCH.frames(rate).max(1)
}

/// 遅れをそろえるために遅らせる長さの上限: いちばん遅いデバイスで埋めたチェーンが、いちばん長い道に並んだとき。
/// 鍵はどのトラックからどのトラックへも引けるので、道は、すべてのトラックと、マスターのチェーンを通りうる。
#[must_use]
pub fn max_compensation_frames(rate: SampleRate) -> u32 {
    let longest = u32::try_from(MAX_EFFECTS * (MAX_TRACKS + 1)).unwrap_or(u32::MAX);
    slowest_device(rate).saturating_mul(longest)
}

/// いちばん遅いデバイスの遅れ。
pub(crate) fn slowest_device(rate: SampleRate) -> u32 {
    let kinds = DeviceKind::ALL.iter();
    let late = kinds
        .map(|kind| latency(&DeviceSettings::default_of(*kind), rate).get())
        .max();
    late.unwrap_or(0)
}

/// 道の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Port {
    /// ストリップを通った出力。
    Out,
    /// リターンへのセンド。
    Send,
    /// コンプレッサーの鍵。
    Key(DeviceId),
}

/// 計画の中の、音の道 1 本 (エンジンが向かう目標値)。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EdgePlan {
    pub(crate) port: Port,
    /// 先 (`None` ならマスター)。
    pub(crate) target: Option<TrackId>,
    /// 先の、計画のトラックの並びでの位置。いつも、出どころより後ろ。
    pub(crate) place: Option<usize>,
    /// 鍵の道なら、先の置き場 ([`Cue`]) の番号。
    pub(crate) cue: Option<usize>,
    /// 先でほかの道とそろえるために遅らせる長さ。
    pub(crate) delay: u32,
    /// 音源からこの道を出るまでの遅れ (チェーンと `delay`)。エンベロープの時計は、これだけ遅れて読む。
    pub(crate) late: u32,
    /// 開いているか (ミュートとソロと、オフ)。出力のミュートとソロは、ストリップの門が見る。
    pub(crate) open: bool,
    /// 出どころのトラックがオフか。どの道も一緒に閉じ、閉じきったらトラックごと休む ([`Route::is_shut`])。
    pub(crate) off: bool,
    /// センドの量 (dB)。
    pub(crate) level_db: f32,
    /// ストリップの前から送るか。
    pub(crate) pre: bool,
}

impl EdgePlan {
    /// 同じ道か (値は違ってよい)。
    fn is_of(&self, other: &Self) -> bool {
        (self.port, self.target) == (other.port, other.target)
    }

    /// 音を入れる先の入口: トラックなら、その位置。鍵の道と、先が計画の中にない道 (コマンドでは作れない) は、どこにも入れない。
    pub(crate) const fn feeds(&self) -> Option<Host<usize>> {
        match (self.port, self.place, self.target) {
            (Port::Key(_), ..) | (_, None, Some(_)) => None,
            (_, Some(place), _) => Some(Host::Track(place)),
            (_, None, None) => Some(Host::Master),
        }
    }
}

/// コンプレッサー 1 つの鍵の音の置き場 (1 度に処理するフレームぶん)。計画が、鍵のあるデバイスの数だけ持ってくる。
#[derive(Debug)]
pub(crate) struct Cue {
    frames: Box<[Frame]>,
    heard: bool,
}

impl Cue {
    /// 確保する (制御側で呼ぶ)。
    pub(crate) fn new() -> Self {
        Self {
            frames: vec![[0.0; 2]; crate::CHUNK_FRAMES].into_boxed_slice(),
            heard: false,
        }
    }

    /// 無音に戻す。
    pub(crate) fn clear(&mut self) {
        if self.heard {
            self.frames.fill([0.0; 2]);
            self.heard = false;
        }
    }

    pub(crate) fn add(&mut self, frames: &[Frame]) {
        self.heard = true;
        for (sum, frame) in self.frames.iter_mut().zip(frames) {
            sum[0] += frame[0];
            sum[1] += frame[1];
        }
    }

    pub(crate) const fn is_heard(&self) -> bool {
        self.heard
    }

    /// `at` フレームめから。
    pub(crate) fn from(&self, at: usize) -> &[Frame] {
        self.frames.get(at..).unwrap_or_default()
    }
}

/// 組み立てた道の全体。
pub(crate) struct Compiled {
    /// 処理の順 (プロジェクトの中の位置)。
    pub(crate) order: Vec<usize>,
    /// トラックごと (処理の順) の道。出力が最後。
    pub(crate) edges: Vec<Vec<EdgePlan>>,
    /// トラックごと (処理の順)、音の加工ごと ([`effects_of`]) の、鍵を待つぶんを含めた遅れ。ノートの加工と音源は、遅れない。
    pub(crate) delays: Vec<Vec<u32>>,
    /// トラックごと (処理の順) の、チェーンに入るまでの遅れ。
    pub(crate) arrivals: Vec<u32>,
    /// マスターのデバイスごとの遅れ (鍵を待つことはない: どの音も、マスターに着くまでに、鍵の出どころを出ている)。
    pub(crate) master: Vec<u32>,
    /// 鍵のあるデバイス。並びが、鍵の置き場 ([`Cue`]) の番号。
    pub(crate) keyed: Vec<DeviceId>,
    /// マスターの音量に着くまでの遅れ。どの道も同じ。
    pub(crate) mixed: u32,
    /// マスターのチェーンを出るまでの遅れ。どの道も同じ。
    pub(crate) latency: u32,
}

/// 鍵の道 1 本。
struct KeyWay {
    from: usize,
    to: Host<usize>,
    device: DeviceId,
    /// 遅らせる長さ。
    lag: u32,
}

/// `at` のチェーン `devices` に `arrived` だけ遅れて入った音の、音の加工ごとの遅れと、チェーンを出るまでの遅れ。鍵の道の `lag` も
/// 決める。`leaves` は、鍵の出どころを出るまでの遅れ: 出どころは、もう並びに入っているので、これから変わらない。
///
/// 鍵を待てば、そのうしろの時刻が変わる。だから、鍵のあるデバイスを前から順に決め、1 つ決めるたびに時刻を聞き直す。それで足りる:
/// あとから決める鍵は、前のデバイスに着く時刻を変えない (鍵のあるデバイスは、並列の道の中にいない)。鍵の出どころが、別の鍵を
/// 待っていても、その待ちは `leaves` に入っている。
fn delays_of(
    at: Host<usize>,
    (devices, layout): (&[Device], &LayoutPlan),
    arrived: u32,
    keys: &mut [KeyWay],
    leaves: &[u32],
    rate: SampleRate,
) -> (Vec<u32>, u32) {
    let delays = effects_of(devices).map(|device| latency(&device.settings, rate).get());
    let mut delays: Vec<u32> = delays.collect();
    for (index, device) in effects_of(devices).enumerate() {
        let mut keys = keys.iter_mut();
        let Some(key) = keys.find(|key| (key.to, key.device) == (at, device.id)) else {
            continue;
        };
        let own = layout.arrivals(&delays).get(index).copied().unwrap_or(0);
        let own = arrived + own;
        let ready = leaves.get(key.from).copied().unwrap_or(0);
        if let Some(delay) = delays.get_mut(index) {
            *delay += ready.saturating_sub(own);
        }
        key.lag = own.saturating_sub(ready);
    }
    let left = arrived + layout.leaves(&delays);
    (delays, left)
}

/// プロジェクトの道を組み立てる。`heard` は [`Project::heard`]、`layouts` は、チェーンの並列のところ。確保する (制御側で呼ぶ)。
///
/// 輪になっている道 (コマンドでは作れない) に入るものは、並びに入らず、鳴らない。
pub(crate) fn compile(
    project: &Project,
    heard: &[Heard],
    layouts: &Layouts,
    rate: SampleRate,
) -> Compiled {
    let tracks = &project.tracks;
    let position = |id: TrackId| tracks.iter().position(|track| track.id == id);
    // トラックごとの、道の先 (プロジェクトの中の位置。マスターは `None`)。センドの順、最後が出力。
    let targets: Vec<Vec<Option<usize>>> = tracks
        .iter()
        .map(|track| {
            let sends = track.sends.iter().map(|send| position(send.to));
            sends.chain([track.output.and_then(position)]).collect()
        })
        .collect();
    // 鍵の道。並びが、置き場の番号。
    let chains = tracks.iter().map(|track| track.devices.as_slice());
    let chains = (0..).map(Host::Track).zip(chains);
    let chains = chains.chain([(Host::Master, project.master.devices.as_slice())]);
    let keys = chains.flat_map(|(to, chain)| {
        chain.iter().filter_map(move |device| {
            Some(KeyWay {
                from: device.settings.key().and_then(position)?,
                to,
                device: device.id,
                lag: 0,
            })
        })
    });
    let mut keys: Vec<KeyWay> = keys.collect();
    let mut waiting = vec![0usize; tracks.len()];
    let keyed = keys.iter().filter_map(|key| key.to.track());
    let fed = targets.iter().flatten().flatten().copied();
    for to in fed.chain(keyed) {
        if let Some(count) = waiting.get_mut(to) {
            *count += 1;
        }
    }
    let mut order = Vec::with_capacity(tracks.len());
    let mut arrival = vec![0u32; tracks.len()];
    let mut total = 0;
    // チェーンを出るまでの遅れ (並びに入ったもの) と、デバイスごとの遅れ。
    let mut leaves = vec![0u32; tracks.len()];
    let mut delays = vec![Vec::new(); tracks.len()];
    let mut done = vec![false; tracks.len()];
    // 待つもののないトラックのうち、ID のいちばん小さいもの。場所で選ばない: ここの順に足し合わせるので、トラックを並べ替える
    // だけで、小数の足し算の順が変わり、音の最後のビットが変わってしまう。ID は作った順に大きくなり、トラックは末尾に足されるので、
    // 並べ替えたことのないプロジェクトでは、場所の順と同じ (`aoto-core/tests/track_order.rs`)。
    let mut by_id: Vec<usize> = (0..tracks.len()).collect();
    by_id.sort_by_key(|index| tracks.get(*index).map(|track| track.id));
    while let Some(next) = by_id
        .iter()
        .copied()
        .find(|index| waiting.get(*index) == Some(&0) && done.get(*index) == Some(&false))
    {
        if let Some(done) = done.get_mut(next) {
            *done = true;
        }
        order.push(next);
        let arrived = arrival.get(next).copied().unwrap_or(0);
        let own = tracks.get(next).map(|track| track.devices.as_slice());
        let own = (own.unwrap_or_default(), layouts.track(next));
        let (late, left) = delays_of(Host::Track(next), own, arrived, &mut keys, &leaves, rate);
        if let Some(delays) = delays.get_mut(next) {
            *delays = late;
        }
        if let Some(leaves) = leaves.get_mut(next) {
            *leaves = left;
        }
        let keyed = keys.iter().filter(|key| key.from == next);
        for to in keyed.filter_map(|key| key.to.track()) {
            if let Some(count) = waiting.get_mut(to) {
                *count -= 1;
            }
        }
        for to in targets.get(next).into_iter().flatten() {
            let slot = to.and_then(|to| arrival.get_mut(to));
            let slot = slot.unwrap_or(&mut total);
            *slot = (*slot).max(left);
            if let Some(count) = to.and_then(|to| waiting.get_mut(to)) {
                *count -= 1;
            }
        }
    }
    let last = (project.master.devices.as_slice(), &layouts.master);
    let (master, latency) = delays_of(Host::Master, last, total, &mut keys, &leaves, rate);
    let place = |to: usize| order.iter().position(|index| *index == to);
    let edges = order.iter().map(|index| {
        let (Some(track), Some(targets)) = (tracks.get(*index), targets.get(*index)) else {
            return Vec::new();
        };
        let left = leaves.get(*index).copied().unwrap_or(0);
        let delay = |to: Option<usize>| {
            let meets = to.map_or(Some(total), |to| arrival.get(to).copied());
            meets.unwrap_or(left).saturating_sub(left)
        };
        let own = heard.get(*index);
        let off = own.is_some_and(|own| own.off);
        let open = own.map(|own| own.sends.as_slice());
        let sends = track.sends.iter().zip(open.unwrap_or_default());
        let mut edges: Vec<EdgePlan> = sends
            .zip(targets)
            .map(|((send, open), to)| EdgePlan {
                late: left + delay(*to),
                port: Port::Send,
                target: Some(send.to),
                place: to.and_then(place),
                cue: None,
                delay: delay(*to),
                open: *open && !off,
                off,
                level_db: send.level_db,
                pre: send.pre,
            })
            .collect();
        let own = keys.iter().enumerate();
        for (cue, key) in own.filter(|(_, key)| key.from == *index) {
            let to = key.to.track();
            edges.push(EdgePlan {
                late: left + key.lag,
                port: Port::Key(key.device),
                target: to.and_then(|to| tracks.get(to)).map(|track| track.id),
                place: to.and_then(place),
                cue: Some(cue),
                delay: key.lag,
                open: !off,
                off,
                level_db: 0.0,
                pre: true,
            });
        }
        let to = targets.last().copied().flatten();
        edges.push(EdgePlan {
            late: left + delay(to),
            port: Port::Out,
            target: track.output,
            place: to.and_then(place),
            cue: None,
            delay: delay(to),
            open: !off,
            off,
            level_db: 0.0,
            pre: false,
        });
        edges
    });
    Compiled {
        edges: edges.collect(),
        delays: order
            .iter()
            .filter_map(|index| delays.get(*index).cloned())
            .collect(),
        arrivals: order
            .iter()
            .filter_map(|index| arrival.get(*index).copied())
            .collect(),
        keyed: keys.iter().map(|key| key.device).collect(),
        mixed: total,
        latency,
        master,
        order,
    }
}

/// 鍵のあるデバイスごとの、鍵の音を待って余計に遅らせるフレーム数 (デバイスの種類の遅れ [`latency`] に足される)。鍵のほうが
/// 早く着くなら 0。確保する (制御側で呼ぶ)。
#[must_use]
pub fn key_waits(project: &Project, rate: SampleRate) -> Vec<(DeviceId, u32)> {
    let mut devices = project.chains().flat_map(|(_, chain)| chain);
    if devices.all(|device| device.settings.key().is_none()) {
        return Vec::new();
    }
    let compiled = compile(project, &project.heard(), &Layouts::of(project), rate);
    let tracks = compiled.order.iter().zip(&compiled.delays);
    let devices = tracks.flat_map(|(at, delays)| {
        let devices = project
            .tracks
            .get(*at)
            .map(|track| track.devices.as_slice());
        effects_of(devices.unwrap_or_default()).zip(delays)
    });
    let devices = devices.chain(effects_of(&project.master.devices).zip(&compiled.master));
    let keyed = devices.filter(|(device, _)| device.settings.key().is_some());
    keyed
        .map(|(device, late)| {
            let own = latency(&device.settings, rate).get();
            (device.id, late.saturating_sub(own))
        })
        .collect()
}

/// チェーンを出た音の、直近の履歴。
///
/// どこまで読めるかは、**道がたどってきたもの**だけで決まり、線の大きさ (まだ取り替えていない、長い線の残り) にはよらない:
/// 計画を引き継ぐたびに、そのとき読んでいる長さより前は「知らない」ことにする ([`Line::follow`])。同じ中身の計画がもう 1 度
/// 届いても、線が取り替わっても、答えは変わらない。
#[derive(Debug)]
pub(crate) struct Line {
    ring: Box<[Frame]>,
    /// 次に書くところ。
    head: usize,
    /// まっさらに戻してから書いたフレーム数 (`ring` の長さで止まる)。それより前は、無音として読む。
    written: usize,
    /// 何フレーム前までが、本当に出た音か。まっさらに戻してからずっと書いていれば、どこまでも (その前は、本当に無音)。
    known: usize,
    /// 最後に書いた、0 の続きのフレーム数。まっさらなら、どこまでも。
    quiet: usize,
}

impl Line {
    /// `frames` フレーム前まで読める線。0 なら、何も確保しない。
    pub(crate) fn new(frames: u32) -> Self {
        let frames = usize::try_from(frames).unwrap_or(0);
        let frames = if frames == 0 {
            0
        } else {
            frames.next_power_of_two()
        };
        Self {
            ring: vec![[0.0; 2]; frames].into_boxed_slice(),
            head: 0,
            written: 0,
            known: usize::MAX,
            quiet: usize::MAX,
        }
    }

    const fn len(&self) -> usize {
        self.ring.len()
    }

    /// 履歴を消す。確保も解放もしない。
    pub(crate) const fn clear(&mut self) {
        self.written = 0;
        self.known = usize::MAX;
        self.quiet = usize::MAX;
    }

    /// いちばん新しい `frames` フレームが、どれも 0 か。
    pub(crate) fn is_quiet_for(&self, frames: u32) -> bool {
        usize::try_from(frames).is_ok_and(|frames| self.quiet >= frames)
    }

    /// `delay` フレーム前まで、書いたものが残っているか。
    pub(crate) fn holds(&self, delay: u32) -> bool {
        usize::try_from(delay).is_ok_and(|delay| delay <= self.written)
    }

    /// `delay` フレーム前が、本当に出た音になるまでの、あと何フレームか。
    pub(crate) fn missing(&self, delay: u32) -> u32 {
        delay.saturating_sub(u32::try_from(self.known).unwrap_or(u32::MAX))
    }

    /// 前の計画の線 `old` の続きになる。`needed` は、いま読んでいる長さ。それより前は、残っていても忘れる: もっと長く
    /// 遅らせる道は、そのぶんが溜まるのを待つ ([`Tap`]、[`Edge`] の `hold`)。`old` で足りれば入れ替え、足りなければ写す。
    pub(crate) fn follow(&mut self, old: &mut Self, needed: u32) {
        let needed = usize::try_from(needed).unwrap_or(usize::MAX);
        let (known, quiet) = (old.known.min(needed), old.quiet.min(needed));
        if old.len() >= self.len() {
            std::mem::swap(self, old);
        } else {
            self.push_last(old, needed);
        }
        (self.known, self.quiet) = (known, quiet);
    }

    /// [`Self::follow`] と同じだが、`old` もそのまま使い続けられるように、いつも写す。
    pub(crate) fn branch_off(&mut self, old: &Self, needed: u32) {
        let needed = usize::try_from(needed).unwrap_or(usize::MAX);
        self.push_last(old, needed);
        (self.known, self.quiet) = (old.known.min(needed), old.quiet.min(needed));
    }

    /// 鳴っている音の途中から使い始める: これより前のことは、何も知らない。
    pub(crate) const fn start_unknown(&mut self) {
        self.clear();
        self.known = 0;
    }

    /// まっさらにして、`old` のいちばん新しい `frames` フレームを書く。
    fn push_last(&mut self, old: &Self, frames: usize) {
        let kept = old.written.min(frames);
        let start = (old.head + old.len()).saturating_sub(kept);
        let (from, wrapped) = if start >= old.len() {
            (start - old.len(), 0)
        } else {
            (start, (start + kept).saturating_sub(old.len()))
        };
        let early = old.ring.get(from..from + kept - wrapped);
        let late = old.ring.get(..wrapped);
        self.clear();
        for part in [early, late].into_iter().flatten() {
            self.push(part);
        }
    }

    /// `back` フレーム前に書いたもの (1 が、いちばん新しい)。
    fn back(&self, back: usize) -> Frame {
        if back > self.written {
            return [0.0; 2];
        }
        let at = (self.head + self.len() - back) & self.len().wrapping_sub(1);
        self.ring.get(at).copied().unwrap_or_default()
    }

    pub(crate) const fn is_longer_than(&self, other: &Self) -> bool {
        self.len() > other.len()
    }

    /// `old` の写しにする (`old` もそのまま使う)。入りきらない古いところは、忘れる。確保も解放もしない。
    pub(crate) fn copy_from(&mut self, old: &Self) {
        self.clear();
        for back in (1..=old.written.min(self.len())).rev() {
            self.push_one(old.back(back));
        }
        (self.known, self.quiet) = (old.known, old.quiet);
    }

    /// これから書く `now` を、`delay` フレーム遅らせたもの。
    #[inline]
    pub(crate) fn delayed(&self, now: Frame, delay: u32) -> Frame {
        match usize::try_from(delay) {
            Ok(0) | Err(_) => now,
            Ok(delay) => self.back(delay),
        }
    }

    /// 1 フレームだけの [`push`](Self::push)。
    #[inline]
    pub(crate) fn push_one(&mut self, now: Frame) {
        let len = self.len();
        if let Some(place) = self.ring.get_mut(self.head) {
            *place = now;
            self.head = (self.head + 1) & (len - 1);
            self.written = (self.written + 1).min(len);
            self.known = self.known.saturating_add(1);
            self.quiet = if now == [0.0; 2] {
                self.quiet.saturating_add(1)
            } else {
                0
            };
        }
    }

    /// 0 を `frames` フレーム書いたのと同じ。
    pub(crate) fn rest(&mut self, frames: usize) {
        if self.quiet < self.written {
            for _ in 0..frames.min(self.len()) {
                self.push_one([0.0; 2]);
            }
            let left = frames.saturating_sub(self.len());
            (self.known, self.quiet) = (
                self.known.saturating_add(left),
                self.quiet.saturating_add(left),
            );
            return;
        }
        // 線にあるものは、もうどれも 0 で、書いていないところは無音として読む: 何も書かずに、進めたことにできる。`written` は
        // 進めない (書いていないところには、消す前の音が残っている)。
        self.known = self.known.saturating_add(frames);
        self.quiet = self.quiet.saturating_add(frames);
    }

    /// `now` を書く前の線から、`now` の `index` フレームめを `delay` フレーム遅らせたもの。
    fn at(&self, now: &[Frame], index: usize, delay: usize) -> Frame {
        match index.checked_sub(delay) {
            Some(index) => now.get(index).copied().unwrap_or_default(),
            None => self.back(delay - index),
        }
    }

    /// これから書く `now` を、`delay` フレーム遅らせたものを `out` (同じ長さ) へ。
    pub(crate) fn read(&self, now: &[Frame], delay: u32, out: &mut [Frame]) {
        let delay = usize::try_from(delay).unwrap_or(usize::MAX);
        if delay > self.written {
            for (index, out) in out.iter_mut().enumerate() {
                *out = self.at(now, index, delay);
            }
            return;
        }
        // 線に書いてあるところ (輪の終わりで、2 つに分かれる) と、`now` の頭。
        let (kept, fresh) = out.split_at_mut(delay.min(out.len()));
        let start = (self.head + self.len() - delay) & self.len().wrapping_sub(1);
        let (first, wrapped) = kept.split_at_mut(kept.len().min(self.len() - start));
        let parts = [
            (first, self.ring.get(start..)),
            (wrapped, Some(&*self.ring)),
            (fresh, Some(now)),
        ];
        for (out, from) in parts {
            if let Some(from) = from.and_then(|from| from.get(..out.len())) {
                out.copy_from_slice(from);
            }
        }
    }

    /// いちばん新しい `frames` フレームの、いちばん大きな値。
    pub(crate) fn peak(&self, frames: u32) -> f64 {
        if self.is_quiet_for(frames) {
            return 0.0;
        }
        let frames = usize::try_from(frames).unwrap_or(usize::MAX);
        let written = (1..=frames.min(self.written)).map(|back| self.back(back));
        written.flatten().fold(0.0, |most, x| x.abs().max(most))
    }

    pub(crate) fn push(&mut self, now: &[Frame]) {
        let len = self.len();
        if len == 0 {
            return;
        }
        let kept = now.get(now.len().saturating_sub(len)..).unwrap_or_default();
        let (early, late) = kept.split_at(kept.len().min(len - self.head));
        let places = self.ring.get_mut(self.head..self.head + early.len());
        if let Some(places) = places {
            places.copy_from_slice(early);
        }
        if let Some(places) = self.ring.get_mut(..late.len()) {
            places.copy_from_slice(late);
        }
        self.head = (self.head + kept.len()) & (len - 1);
        self.written = (self.written + kept.len()).min(len);
        self.known = self.known.saturating_add(now.len());
        let silent = |frame: &&Frame| frame.iter().all(|x| *x == 0.0);
        let zeros = now.iter().rev().take_while(silent).count();
        self.quiet = if zeros == now.len() {
            self.quiet.saturating_add(zeros)
        } else {
            zeros
        };
    }
}

/// 線を読む位置。変わるときは、古い位置と新しい位置の音をつなぐ。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tap {
    /// いま読んでいる、何フレーム前か。
    now: u32,
    /// つないでいる先。つないでいなければ `now` と同じ。
    next: u32,
    /// 目標。つないでいる途中に変わったら、つなぎ終えてから向かう。
    target: u32,
    /// 新しい位置の音が溜まるまで待ったフレーム数。
    waited: u32,
    /// `next` の割合。
    share: Smoothed,
}

impl Tap {
    pub(crate) const fn at(delay: u32) -> Self {
        Self {
            now: delay,
            next: delay,
            target: delay,
            waited: 0,
            share: Smoothed::IDLE,
        }
    }

    pub(crate) const fn aim(&mut self, delay: u32) {
        self.target = delay;
        if delay == self.now {
            // 始める前に取りやめた。線は、このあと溜まり続けるとはかぎらないので、次は待ち直す。
            self.waited = 0;
        }
    }

    /// いま読んでいるか、これから読む、いちばん前。
    pub(crate) fn longest(&self) -> u32 {
        self.reads().max(self.target)
    }

    /// いま読んでいる、いちばん前。
    pub(crate) fn reads(&self) -> u32 {
        self.now.max(self.next)
    }

    /// つなぎ替えの途中か、これから始めるか。
    pub(crate) const fn moving(&self) -> bool {
        self.share.ramping() || self.now != self.target
    }

    /// これから `ahead` フレーム進んだときの [`longest`](Self::longest) と、それが次に変わるフレーム (`ahead` より後。
    /// もう変わらなければ `None`)。
    fn longest_after(&self, ahead: u32, frames: u32) -> (u32, Option<u32>) {
        let mut now = self.now;
        let mut end = 0;
        let mut waited = self.waited;
        if self.share.ramping() {
            end = self.share.left();
            if ahead < end {
                return (self.longest(), Some(end));
            }
            (now, waited) = (self.next, 0);
        }
        if now != self.target {
            // 溜まるのを待って、つなぐ。
            end += self.target.saturating_sub(now).saturating_sub(waited) + frames;
            if ahead < end {
                return (now.max(self.target), Some(end));
            }
        }
        (self.target, None)
    }

    /// 目標の位置を読み始めるまでの、フレーム数。
    fn ahead(&self) -> u32 {
        if self.share.ramping() {
            let more = self.target.saturating_sub(self.next);
            self.share.left().saturating_add(more)
        } else {
            let more = self.target.saturating_sub(self.now);
            more.saturating_sub(self.waited)
        }
    }

    /// これから読むところが、どれも、最後の `heard` フレームの中か (線が溜まり続けるとして)。
    #[cfg(debug_assertions)]
    pub(crate) fn reads_within(&self, heard: u32) -> bool {
        self.reads() <= heard && self.target <= heard.saturating_add(self.ahead())
    }

    /// つなぎ替えを終えたことにする。
    pub(crate) const fn settle(&mut self) {
        *self = Self::at(self.target);
    }

    /// 目標が、もう `delay` か。
    pub(crate) const fn aims_at(&self, delay: u32) -> bool {
        self.target == delay
    }

    /// 遅らせずに、線を読まないで済むか。
    pub(crate) const fn is_direct(&self) -> bool {
        self.now == 0 && !self.moving()
    }

    /// 1 フレーム進めて、`now` の `index` フレームめに出す音を読む。
    fn step(&mut self, line: &Line, now: &[Frame], index: usize, frames: u32) -> Frame {
        if !self.share.ramping() && self.now != self.target {
            if self.waited < self.target.saturating_sub(self.now) {
                self.waited += 1;
            } else {
                self.waited = 0;
                self.next = self.target;
                self.share.snap(0.0);
                self.share.aim(1.0, frames);
            }
        }
        let read = |delay: u32| line.at(now, index, usize::try_from(delay).unwrap_or(0));
        let old = read(self.now);
        if !self.share.ramping() {
            return old;
        }
        self.share.advance();
        let new = read(self.next);
        let share = self.share.current();
        if !self.share.ramping() {
            self.now = self.next;
            return new;
        }
        [
            old[0] + share * (new[0] - old[0]),
            old[1] + share * (new[1] - old[1]),
        ]
    }

    /// 1 フレームだけの [`read`](Self::read)。
    #[inline]
    pub(crate) fn next(&mut self, line: &Line, now: Frame, rate: SampleRate) -> Frame {
        if self.moving() {
            self.step(line, &[now], 0, switch_frames(rate))
        } else {
            line.delayed(now, self.now)
        }
    }

    /// `now` を遅らせた音を `out` (同じ長さ) に書く。`line` には、まだ `now` を書いていない。
    pub(crate) fn read(&mut self, line: &Line, now: &[Frame], out: &mut [Frame], rate: SampleRate) {
        let frames = switch_frames(rate);
        let mut done = 0;
        while self.moving() {
            let Some(place) = out.get_mut(done) else {
                return;
            };
            *place = self.step(line, now, done, frames);
            done += 1;
        }
        let delay = usize::try_from(self.now).unwrap_or(0);
        // 線から読むところと、`now` から読むところ。
        let split = delay.clamp(done, out.len().max(done));
        for (index, place) in out.iter_mut().enumerate().take(split).skip(done) {
            *place = line.at(now, index, delay);
        }
        let from = now.get(split.saturating_sub(delay)..).unwrap_or_default();
        for (place, frame) in out.iter_mut().skip(split).zip(from) {
            *place = *frame;
        }
    }
}

/// 音の道 1 本の、いまの値。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Edge {
    pub(crate) plan: EdgePlan,
    tap: Tap,
    /// 開いている割合。
    gate: Smoothed,
    /// 0 から開き始める前に、線に音が溜まるのを待つフレーム数。
    hold: u32,
    level_db: Smoothed,
    /// ストリップの前から送っている割合。
    pre: Smoothed,
    /// 計画にはもうない道。閉じきるまで鳴る。
    leaving: bool,
    /// センドの量のエンベロープを読むところ。
    fader: Cursor,
    /// 時計を読むところ。
    reading: Reading,
    /// 音量とパンをエンベロープが動かすトラックでは、この道の遅れで読む、自分のフェーダー。
    own: Option<Strip>,
    /// まだ何も通していないか。
    fresh: bool,
}

const fn switch(on: bool) -> f32 {
    if on {
        1.0
    } else {
        0.0
    }
}

impl Edge {
    fn new(plan: EdgePlan) -> Self {
        Self {
            plan,
            tap: Tap::at(plan.delay),
            gate: Smoothed::at(switch(plan.open)),
            hold: 0,
            level_db: Smoothed::at(plan.level_db),
            pre: Smoothed::at(switch(plan.pre)),
            leaving: false,
            fader: Cursor::new(match plan.target {
                Some(to) => Automated::SendLevel { to },
                // マスターへの出力。どのセンドでもないので、読まない ([`Self::weigh_with`])。
                None => Automated::TrackMix {
                    param: MixParam::VolumeDb,
                },
            }),
            reading: Reading::at(plan.late),
            own: None,
            fresh: true,
        }
    }

    /// 前の計画の、同じ道 `old` の続きになる。`line` は、もう引き継いである線。
    ///
    /// まだ開き始めていない道は、線を読んだことがない: つなぐ音がないので、新しい長さで、はじめから待つ。
    fn follow(&mut self, old: &Self, line: &Line, rate: SampleRate) {
        *self = Self {
            plan: self.plan,
            leaving: false,
            ..*old
        };
        if self.hold > 0 {
            self.wait_for(line);
        } else {
            self.tap.aim(self.plan.delay);
        }
        self.gate.aim(switch(self.plan.open), SWITCH.frames(rate));
        let level = MixParam::VolumeDb.descriptor().smoothing;
        if !self.fader.is_driven() {
            self.level_db.aim(self.plan.level_db, level.frames(rate));
        }
        self.pre.aim(switch(self.plan.pre), SWITCH.frames(rate));
    }

    /// 線に、この道の遅れのぶんの音が溜まるのを待ってから、開き始める。
    fn wait_for(&mut self, line: &Line) {
        self.tap = Tap::at(self.plan.delay);
        self.hold = line.missing(self.plan.delay);
        self.reading = Reading::at(self.plan.late);
    }

    /// 開いてから読むところが、どれも、本当に出た音か: 線にまだないぶんを、開くまでとつなぎ始めるまでに、必ず待つか。
    fn waits_enough(&self, line: &Line) -> bool {
        self.is_gone()
            || (line.missing(self.tap.now) <= self.hold
                && line.missing(self.tap.next) <= self.hold
                && line.missing(self.tap.target) <= self.hold.saturating_add(self.tap.ahead()))
    }

    pub(crate) const fn is_main(&self) -> bool {
        matches!(self.plan.port, Port::Out) && !self.leaving
    }

    fn ramping(&self) -> bool {
        self.hold > 0
            || self.gate.ramping()
            || self.level_db.ramping()
            || self.pre.ramping()
            || self.fader.is_driven()
    }

    /// 閉じきっているか (値が変わるまで、何も足さない)。
    pub(crate) fn is_shut(&self) -> bool {
        self.gate.current() <= 0.0 && !self.gate.ramping() && self.hold == 0
    }

    /// なくなって、閉じきった道か。次の計画が来るまで置き場に残るが、もうないものとして扱う
    /// (残っているかどうかは、計画がいつ届いたかで決まるので、音に出てはいけない)。
    fn is_gone(&self) -> bool {
        self.leaving && self.is_shut()
    }

    /// これから `ahead` フレーム進んだときに、この道が読む (か、これから読む) いちばん前と、それが次に変わるフレーム。
    /// なくなる道は、閉じきったら何も読まない。
    fn longest_after(&self, ahead: u32, frames: u32) -> (u32, Option<u32>) {
        let (longest, next) = self.tap.longest_after(ahead, frames);
        if !self.leaving {
            return (longest, next);
        }
        let shut = self.gate.left();
        if ahead >= shut {
            return (0, None);
        }
        (longest, Some(next.map_or(shut, |next| next.min(shut))))
    }

    /// `len` フレームのブロックで、出どころが `flow` フレームめまで鳴り、`steady` ならそのあとも続くとき、この道の先に
    /// 音が来るのはどこまでで、そのあとも続くか。なくなる道と、オフのトラックの道は、閉じきるフレームまで。
    pub(crate) fn reach(&self, flow: usize, len: usize, steady: bool) -> (usize, bool) {
        if !self.leaving && !self.plan.off {
            return (flow, steady);
        }
        let left = usize::try_from(self.gate.left()).unwrap_or(usize::MAX);
        (flow.min(left), steady && left > len)
    }

    fn advance(&mut self) {
        if self.hold > 0 {
            self.hold -= 1;
            return;
        }
        self.gate.advance();
        self.level_db.advance();
        self.pre.advance();
    }

    /// 左右の、いまかける量。`fader` は、ストリップの音量とパン。
    fn gains(&self, fader: Frame) -> Frame {
        self.gains_at(self.level_db.current(), fader)
    }

    /// センドの量が `level_db` のときの [`gains`](Self::gains)。
    fn gains_at(&self, level_db: f64, fader: Frame) -> Frame {
        let gate = if self.hold > 0 {
            0.0
        } else {
            self.gate.current()
        };
        let level = db_to_gain(level_db) * gate;
        let pre = self.pre.current();
        fader.map(|side| level * (pre + (1.0 - pre) * side))
    }

    /// 遅らせた音 `buf` に、この道の量をかける。`strip` は、このブロックの先頭でのストリップ (写し)。
    fn weigh(&mut self, mut strip: Strip, buf: &mut [Frame]) {
        let out = matches!(self.plan.port, Port::Out);
        if out {
            // 出力は、ストリップをそのまま通る。
            strip.process(buf);
        }
        let mut rest = buf.iter_mut();
        while self.ramping() || (!out && strip.ramping()) {
            let Some(frame) = rest.next() else {
                return;
            };
            self.advance();
            let fader = if out {
                [1.0; 2]
            } else {
                strip.advance();
                strip.fader()
            };
            scale(frame, self.gains(fader));
        }
        let gains = self.gains(if out { [1.0; 2] } else { strip.fader() });
        for frame in rest {
            scale(frame, gains);
        }
    }

    /// [`weigh`](Self::weigh) と同じだが、エンベロープがあれば、この道の遅れで読む。`strip` の門は、見ない。
    fn weigh_with(&mut self, strip: &Strip, mix: &Mix<'_>, buf: &mut [Frame]) {
        let send = matches!(self.plan.port, Port::Send);
        let to = self.plan.target.filter(|_| send);
        let moves = to.zip(mix.drive);
        let moves = moves.is_some_and(|(to, drive)| drive.moves_send(to));
        // 自分のフェーダーは、ストリップと同じ値に落ち着くまで使う。
        let own = self.own;
        let faded = strip.follows(mix) || own.is_some_and(|own| own.ramping() || strip.ramping());
        let keyed = matches!(self.plan.port, Port::Key(_));
        if keyed || !(moves || self.fader.is_driven() || faded) {
            self.own = None;
            self.pass(buf.len(), mix.rate);
            self.weigh(*strip, buf);
            return;
        }
        // 出力の先を替えて閉じている道は、門も自分で通る。
        let mut own = own.unwrap_or_else(|| strip.own_fader(send, self.reading));
        own.settle(
            &StripPlan {
                audible: send || mix.plan.audible,
                ..*mix.plan
            },
            mix.rate,
        );
        let mut gains = [0.0; 2];
        // 最後に量を作った、センドの量とフェーダー。
        let mut last = None;
        let mut heard = strip.heard();
        let mut sides = [[0.0; 2]; RUN];
        for (index, piece) in buf.chunks_mut(RUN).enumerate() {
            let at = index * RUN;
            let sides = sides.get_mut(..piece.len()).unwrap_or_default();
            let mut levels = [0.0; RUN];
            let levels = levels.get_mut(..piece.len()).unwrap_or_default();
            self.levels(mix, (at, heard), send, levels);
            own.drive_all(mix, at, self.plan.late, sides);
            let frames = piece.iter_mut().zip(sides).zip(levels);
            for ((frame, side), level_db) in frames {
                let turning = self.hold > 0 || self.gate.ramping() || self.pre.ramping();
                if self.hold > 0 {
                    self.hold -= 1;
                } else {
                    self.gate.advance();
                    self.pre.advance();
                }
                if turning || last != Some((*level_db, *side)) {
                    gains = self.gains_at(*level_db, *side);
                    last = Some((*level_db, *side));
                }
                scale(frame, gains);
            }
            heard = heard.saturating_add(u32::try_from(piece.len()).unwrap_or(u32::MAX));
        }
        self.own = Some(own);
    }

    /// `at` フレームめから `levels` の長さだけ、センドの量を進めて、フレームごとの値を書く (まとめて読めるところは、まとめて:
    /// [`glide`])。`heard` は、そこでの [`Strip::heard`]。センドでない道の量は動かない。
    fn levels(&mut self, mix: &Mix<'_>, (at, heard): (usize, u32), send: bool, levels: &mut [f64]) {
        self.aim();
        let (len, now) = (levels.len(), self.reading.now());
        let steady = self.reading.is_settled() && now <= heard && !self.fresh;
        let drive = mix.drive.filter(|_| steady && len >= SHORTEST);
        if let Some(drive) = drive {
            if send {
                let mut page = Page::blank();
                page.open(&drive, at, now, len);
                let page = (&drive, &mut page);
                let (stored, speed) = (self.plan.level_db, Some(mix.paces.level_db()));
                let fader = &mut self.fader;
                glide(&mut self.level_db, fader, page, stored, speed, levels);
            } else {
                levels.fill(self.level_db.current());
            }
            self.reading.skip(len, SWITCH.frames(mix.rate));
            return;
        }
        for (index, level) in levels.iter_mut().enumerate() {
            let shifts = self.reading.step(SWITCH.frames(mix.rate));
            if send {
                let heard = heard.saturating_add(u32::try_from(index).unwrap_or(u32::MAX));
                step(
                    &mut self.level_db,
                    &mut self.fader,
                    (mix.drive, at + index, self.reading.now().min(heard)),
                    (self.plan.level_db, shifts, self.fresh),
                    mix.paces.level_db(),
                );
            }
            self.fresh = false;
            *level = self.level_db.current();
        }
    }

    /// 時計を読むところを、いまの計画の遅れへ向かわせる。
    const fn aim(&mut self) {
        if self.fresh {
            self.reading = Reading::at(self.plan.late);
        } else {
            self.reading.aim(self.plan.late);
        }
    }

    /// エンベロープを読まずに `frames` フレーム通した。時計を読むところは、読んだのと同じだけ進む。
    fn pass(&mut self, frames: usize, rate: SampleRate) {
        if frames == 0 {
            return;
        }
        self.aim();
        self.reading.skip(frames, SWITCH.frames(rate));
        self.fresh = false;
    }

    /// 音のないまま休んでいるあいだに、`frames` フレーム進める。
    pub(crate) fn rest(&mut self, frames: usize, rate: SampleRate) {
        self.pass(frames, rate);
        self.own = None;
    }

    /// 主な出力の道の割合を `buf` (ストリップを通ったあと) にかける。開ききっていれば、触らない。
    pub(crate) fn enter(&mut self, buf: &mut [Frame]) {
        for (index, frame) in buf.iter_mut().enumerate() {
            if !self.ramping() {
                if self.is_shut() {
                    let rest = buf.get_mut(index..).unwrap_or_default();
                    rest.fill([0.0; 2]);
                }
                return;
            }
            self.advance();
            scale(frame, self.gains([1.0; 2]));
        }
    }
}

/// トラック 1 つから出る道と、その遅れの線。
#[derive(Debug)]
pub(crate) struct Route {
    rate: SampleRate,
    line: Line,
    /// 計画の道と、そのあとに、計画からなくなって、閉じている途中の (か、閉じきった) 道。
    edges: Vec<Edge>,
    /// チェーンを出た音が通ったか。偽なら、線には何もない。
    used: bool,
    /// チェーンが鳴り終わってから、線に残った音を出したフレーム数。
    drained: u32,
}

#[cfg(test)]
impl Route {
    /// `to` へのセンドの、いまの量。
    pub(crate) fn send_level(&self, to: TrackId) -> Option<f64> {
        let mut edges = self.edges.iter();
        let edge = edges.find(|edge| {
            matches!(edge.plan.port, Port::Send) && edge.plan.target == Some(to) && !edge.leaving
        });
        edge.map(|edge| edge.level_db.current())
    }
}

impl Route {
    /// `plans` の道の、まっさらな状態。確保する (制御側で呼ぶ)。閉じている途中の道のぶんも、先に確保しておく。
    pub(crate) fn new(plans: &[EdgePlan], rate: SampleRate) -> Self {
        let mut edges = Vec::with_capacity(plans.len() + MAX_RETURNS + 1);
        edges.extend(plans.iter().map(|plan| Edge::new(*plan)));
        let longest = plans.iter().map(|plan| plan.delay).max();
        Self {
            rate,
            line: Line::new(longest.unwrap_or(0)),
            edges,
            used: false,
            drained: 0,
        }
    }

    /// まっさらに戻す。確保も解放もしない。
    pub(crate) fn clear(&mut self) {
        self.line.clear();
        self.used = false;
        self.drained = 0;
        for edge in &mut self.edges {
            let leaving = edge.leaving;
            *edge = Edge::new(edge.plan);
            if leaving {
                edge.leaving = true;
                edge.gate = Smoothed::at(0.0);
            }
        }
    }

    /// 前の計画の、鳴っている同じトラックの道 `old` の続きになる。`place` は、いまの計画での、トラックの位置
    /// (このトラックより後ろにあるものだけ)。`cue` は、いまの計画での、デバイスの鍵の置き場の番号。
    pub(crate) fn follow(
        &mut self,
        old: &mut Self,
        place: impl Fn(TrackId) -> Option<usize>,
        cue: impl Fn(DeviceId) -> Option<usize>,
    ) {
        // どの道も遅らせず、これからも遅らせないなら、線は要らない。
        let needed = old.longest_read();
        if self.line.len() > 0 || needed > 0 {
            self.line.follow(&mut old.line, needed);
        }
        let stays = |plan: &EdgePlan| plan.target.map_or(Some(None), |id| place(id).map(Some));
        let replaced = old.edges.iter().find(|edge| edge.is_main()).copied();
        for edge in &mut self.edges {
            let mut same = old.edges.iter().filter(|old| !old.is_gone());
            if let Some(same) = same.find(|old| old.plan.is_of(&edge.plan)) {
                edge.follow(same, &self.line, self.rate);
            } else if let (Port::Out, Some(replaced)) = (edge.plan.port, replaced) {
                // 出力の先が替わった。前の先がまだあれば、入れ替わりに開く。なければ、すぐに開く。
                edge.tap = replaced.tap;
                edge.tap.aim(edge.plan.delay);
                if stays(&replaced.plan).is_some() {
                    edge.gate = Smoothed::at(0.0);
                    edge.gate.aim(1.0, SWITCH.frames(self.rate));
                }
            } else {
                edge.wait_for(&self.line);
                edge.gate = Smoothed::at(0.0);
                edge.gate
                    .aim(switch(edge.plan.open), SWITCH.frames(self.rate));
            }
        }
        // まだ開き始めていなかった道には、閉じる音がない: その場で消える。
        for left in old.edges.iter().filter(|edge| edge.hold == 0) {
            let mut left = *left;
            if let Port::Key(device) = left.plan.port {
                // コンプレッサーが自分の入力に戻ったか、なくなったなら、鍵の行き先もない。
                left.plan.cue = cue(device);
                if left.plan.cue.is_none() {
                    continue;
                }
            }
            let kept = self.edges.iter().any(|edge| edge.plan.is_of(&left.plan));
            // 確保しない: 置き場がなければ、その道は、すぐに消える。
            if kept || left.is_shut() || self.edges.len() == self.edges.capacity() {
                continue;
            }
            if let Some(place) = stays(&left.plan) {
                left.plan.place = place;
                left.leaving = true;
                left.gate.aim(0.0, SWITCH.frames(self.rate));
                self.edges.push(left);
            }
        }
        self.used = old.used;
        self.drained = old.drained;
    }

    /// いま読んでいるか、これから読む、いちばん前。
    fn longest_read(&self) -> u32 {
        let edges = self.edges.iter().filter(|edge| !edge.is_gone());
        edges.map(|edge| edge.tap.longest()).max().unwrap_or(0)
    }

    /// チェーンが鳴り終わったあと、線に残った音を、まだ出しきっていないか。
    pub(crate) fn is_draining(&self) -> bool {
        self.used && self.drained < self.longest_read()
    }

    /// 無音を通しても、何も変わらず、何も出ないか。
    pub(crate) fn is_at_rest(&self) -> bool {
        self.is_quiet()
            && !self
                .edges
                .iter()
                .any(|edge| edge.ramping() || edge.tap.moving())
    }

    /// これから読むところに、音が残っていないか。
    pub(crate) fn is_quiet(&self) -> bool {
        self.line.is_quiet_for(self.longest_read())
    }

    /// これから `ahead` フレーム進んだときの [`longest_read`](Self::longest_read) と、それが次に変わるフレーム。
    fn longest_read_after(&self, ahead: u32) -> (u32, Option<u32>) {
        let frames = switch_frames(self.rate);
        let edges = self.edges.iter();
        let all = edges.map(|edge| edge.longest_after(ahead, frames));
        all.fold((0, None), |(longest, first), (own, next)| {
            let first = match (first, next) {
                (Some(a), Some(b)) => Some(b.min(a)),
                (one, other) => one.or(other),
            };
            (longest.max(own), first)
        })
    }

    /// このブロック (`len` フレーム) で、道に音が流れる長さと、そのあとも線に残った音が続くか。`lived` はチェーンから音が
    /// 出た長さで、`len` より短ければ、そこで鳴り終わっている。そのあとは、線に残った音を出しきるまで。
    ///
    /// 出しきるフレームは、ブロックの切り方によらない: 読む長さがブロックの途中で変わる (短くつなぎ終えた、道が閉じきった) なら、
    /// そのフレームで数え直す。
    pub(crate) fn extent(&mut self, lived: usize, len: usize) -> (usize, bool) {
        if lived > 0 {
            self.used = true;
            self.drained = 0;
        }
        let count = |frames: usize| u32::try_from(frames).unwrap_or(u32::MAX);
        let (mut at, end) = (count(lived), count(len));
        while self.used {
            let (longest, change) = self.longest_read_after(at);
            if self.drained >= longest {
                return (usize::try_from(at).unwrap_or(len), false);
            }
            if at >= end {
                break;
            }
            let run = (longest - self.drained).min(end - at);
            let run = change.map_or(run, |change| run.min(change - at));
            self.drained += run;
            at += run;
        }
        (usize::try_from(at).unwrap_or(len), self.used)
    }

    pub(crate) fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// 音のないまま休んでいるあいだに、`frames` フレーム進める ([`Chain::rest`](crate::chain::Chain::rest))。
    pub(crate) fn rest(&mut self, frames: usize) {
        for edge in &mut self.edges {
            edge.rest(frames, self.rate);
        }
    }

    /// 主な出力の道のほかの道に、チェーンを出た音 `now` を流す。道ごとに `scratch` に作って `carry` に渡す。
    pub(crate) fn branch(
        &mut self,
        now: &[Frame],
        (strip, mix): (&Strip, &Mix<'_>),
        scratch: &mut [Frame],
        mut carry: impl FnMut(&EdgePlan, &[Frame]),
    ) {
        let line = &self.line;
        debug_assert!(
            self.edges.iter().all(|edge| edge.waits_enough(line)),
            "線に溜まっていない音を読む道があります。遅れの変わる道は Tap::aim で、まだ開いていない道は Edge::wait_for で待たせてください"
        );
        for edge in self.edges.iter_mut().filter(|edge| !edge.is_main()) {
            let Some(buf) = scratch.get_mut(..now.len()) else {
                return;
            };
            // 閉じている道でも、向かう途中の値は進める。
            if edge.is_shut() && !edge.ramping() && !edge.tap.moving() {
                edge.pass(now.len(), self.rate);
                edge.own = None;
                continue;
            }
            edge.tap.read(line, now, buf, self.rate);
            edge.weigh_with(strip, mix, buf);
            carry(&edge.plan, buf);
        }
    }

    /// 主な出力の道に、`now` を遅らせたものを書き、線を進める。ストリップは、呼ぶ側がこのあとでかける。
    /// 遅らせるものがなければ、`now` には触らない。
    pub(crate) fn delay(&mut self, now: &mut [Frame], scratch: &mut [Frame]) {
        let main = self.edges.iter_mut().find(|edge| edge.is_main());
        let main = main.filter(|edge| !edge.tap.is_direct());
        if let (Some(edge), Some(buf)) = (main, scratch.get_mut(..now.len())) {
            edge.tap.read(&self.line, now, buf, self.rate);
            self.line.push(now);
            now.copy_from_slice(buf);
        } else {
            self.line.push(now);
        }
    }

    /// オフのトラックの、どの道も閉じきったか。もう何も出ないので、トラックごと休ませてよい。
    pub(crate) fn is_shut(&self) -> bool {
        let mut edges = self.edges.iter();
        edges.all(|edge| edge.gate.current() <= 0.0 && !edge.gate.ramping())
    }

    /// 主な出力の道。
    pub(crate) fn main(&mut self) -> Option<&mut Edge> {
        self.edges.iter_mut().find(|edge| edge.is_main())
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::strategies::routing;
    use aoto_core::{Command, Session};
    use proptest::prelude::*;

    use super::*;
    use crate::racks_tests::scattered;

    proptest! {
        #![proptest_config(aoto_cases::usual(256))]

        /// 線は、何をどの順に書いて、消して、休ませても、「まっさらに戻してから書いたもの、その前は無音」として読める。
        /// 消した音は、休ませたあとでも、2 度と読めない。
        #[test]
        fn a_line_never_reads_what_was_cleared(
            size in 1u32..70,
            deeds in prop::collection::vec((0u8..5, 0usize..100), 1..30),
        ) {
            let mut line = Line::new(size);
            let mut model: Vec<Frame> = Vec::new();
            let mut next = 0.0;
            for (deed, frames) in deeds {
                let mut sound = |frames: usize| -> Vec<Frame> {
                    (0..frames).map(|_| { next += 1.0; [next, -next] }).collect()
                };
                match deed {
                    0 => { line.clear(); model.clear(); }
                    1 => { line.rest(frames); model.extend(vec![[0.0; 2]; frames]); }
                    2 => { let now = sound(frames); line.push(&now); model.extend(now); }
                    3 => for now in sound(frames) { line.push_one(now); model.push(now); },
                    _ => {
                        let mut longer = Line::new(size * 2);
                        longer.copy_from(&line);
                        let mut same = Line::new(size);
                        same.copy_from(&longer);
                        line = same;
                    }
                }
                for back in 1..=line.len() {
                    let wanted = model.len().checked_sub(back).map_or([0.0; 2], |at| model[at]);
                    prop_assert_eq!(line.back(back), wanted, "{} {}", deed, back);
                }
                let zeros = model.iter().rev().take_while(|x| **x == [0.0; 2]).count();
                let quiet = if zeros == model.len() { u32::MAX } else { u32::try_from(zeros).expect("short") };
                prop_assert!(line.is_quiet_for(quiet.min(size)) );
                prop_assert!(quiet >= size || !line.is_quiet_for(quiet + 1));
            }
        }

        /// どうつないでも、全員が 1 度ずつ並び、道の先はいつも後ろにあり、遅れは合流するところでそろう。
        #[test]
        fn every_target_comes_after_its_source_and_every_arrival_agrees(
            edits in prop::collection::vec(routing(), 0..60),
            // 遅れのあるデバイス。`true` なら、鍵をつないだあとに挿す。
            slow in prop::collection::vec((0usize..12, 1usize..8, any::<bool>()), 0..16),
            racked in prop::option::weighted(0.8, any::<u64>()),
        ) {
            let mut session = Session::demo();
            let insert = |(track, position, _): &(usize, usize, bool)| Command::DeviceInsert {
                track: if *track == 0 { Host::Master } else { (*track).into() },
                position: *position,
                kind: DeviceKind::Limiter, chain: None };
            let (after, before): (Vec<_>, Vec<_>) = slow.iter().partition(|own| own.2);
            let edits = before.into_iter().map(insert).chain(edits);
            for command in edits.chain(after.into_iter().map(insert)) {
                let _ = session.dispatch(&command);
            }
            let project = session.project();
            let rate = SampleRate::new(48_000).expect("a rate");
            // どのチェーンにも、でたらめなラック。
            let racks = |devices: &[Device]| racked.map_or_else(Vec::new, |seed| scattered(devices, seed));
            let layouts = Layouts {
                tracks: project.tracks.iter().map(|own| LayoutPlan::of(&own.devices, &racks(&own.devices))).collect(),
                master: LayoutPlan::of(&project.master.devices, &racks(&project.master.devices)),
            };
            let compiled = compile(project, &project.heard(), &layouts, rate);
            let mut order = compiled.order.clone();
            order.sort_unstable();
            prop_assert_eq!(order, (0..project.tracks.len()).collect::<Vec<_>>());
            let mut arrival = vec![None; project.tracks.len()];
            let mut leaves: Vec<u32> = Vec::new();
            // マスターに着くまでの遅れ。どの道も同じ。
            let mut mixed = None;
            let tracks = compiled.order.iter().zip(&compiled.edges).zip(&compiled.delays);
            let tracks = tracks.map(|((index, edges), delays)| (&project.tracks[*index].devices, edges.as_slice(), delays));
            // マスターは、すべてのトラックのあと。
            let master = (&project.master.devices, &[][..], &compiled.master);
            for (at, (devices, edges, delays)) in tracks.chain([master]).enumerate() {
                let arrived = arrival.get(at).copied().unwrap_or(mixed);
                prop_assert_eq!(effects_of(devices).count(), delays.len());
                let table = racks(devices);
                // ラックのある道の、入口からの遅れを、本体とは別に数える: (ラック、道、道の中の遅れ)。
                let mut left = arrived.unwrap_or(0);
                let mut inside: Option<(usize, usize, u32)> = None;
                let mut slowest = 0;
                for (device, late) in effects_of(devices).zip(delays) {
                    let own = latency(&device.settings, rate).get();
                    let lane = table.iter().enumerate().find_map(|(rack, own)| {
                        let mut lanes = own.lanes.iter();
                        Some((rack, lanes.position(|lane| lane.devices.contains(&device.id))?))
                    });
                    if inside.map(|(rack, ..)| rack) != lane.map(|(rack, _)| rack) {
                        left += std::mem::take(&mut slowest);
                    }
                    if let Some((rack, lane)) = lane {
                        let before = inside.filter(|(own, at, _)| (*own, *at) == (rack, lane));
                        let sum = before.map_or(0, |(.., sum)| sum) + late;
                        slowest = slowest.max(sum);
                        inside = Some((rack, lane, sum));
                        prop_assert_eq!(*late, own);
                        continue;
                    }
                    inside = None;
                    if let Some(key) = device.settings.key() {
                        // 鍵の音は、鍵を待つぶんを遅らせた自分の音と、同じフレームで着く。
                        let from = compiled.order.iter().position(|from| project.tracks[*from].id == key);
                        let from = from.expect("the key");
                        prop_assert!(from < at);
                        let mut edges = compiled.edges[from].iter();
                        let edge = edges.find(|edge| edge.port == Port::Key(device.id)).expect("a key edge");
                        prop_assert_eq!(compiled.keyed[edge.cue.expect("a cue")], device.id);
                        prop_assert_eq!(leaves[from] + edge.delay, left + late - own);
                        prop_assert!(edge.delay == 0 || *late == own, "どちらかだけが待つ");
                    } else {
                        prop_assert_eq!(*late, own);
                    }
                    left += late;
                }
                left += slowest;
                leaves.push(left);
                for edge in edges {
                    let meets = left + edge.delay;
                    prop_assert!(edge.delay <= max_compensation_frames(rate));
                    if matches!(edge.port, Port::Key(_)) {
                        let on_master = project.master.devices.iter().any(|own| edge.port == Port::Key(own.id));
                        prop_assert!(edge.place.map_or(on_master, |place| place > at) && edge.pre && edge.open);
                        prop_assert!(!on_master || edge.feeds().is_none());
                    } else if let Some(place) = edge.place {
                        prop_assert!(place > at);
                        prop_assert_eq!(*arrival[place].get_or_insert(meets), meets);
                    } else {
                        prop_assert_eq!(*mixed.get_or_insert(meets), meets);
                    }
                }
            }
            prop_assert_eq!(leaves.last(), Some(&compiled.latency));
        }
    }

    /// 道を足さないプロジェクトは、プロジェクトの順のまま (足し合わせる順が変わると、音のビットが変わる)。
    #[test]
    fn a_project_without_buses_keeps_its_order_and_owns_no_line() {
        let session = Session::demo();
        let compiled = compile(
            session.project(),
            &session.project().heard(),
            &Layouts::of(session.project()),
            SampleRate::new(48_000).expect("a rate"),
        );
        assert!(compiled.order.is_sorted());
        for edges in &compiled.edges {
            assert_eq!(
                Route::new(edges, SampleRate::new(48_000).expect("a rate"))
                    .line
                    .len(),
                0
            );
        }
    }

    fn ramp(from: u16, frames: u16) -> Vec<Frame> {
        (from..from + frames).map(|x| [f64::from(x); 2]).collect()
    }

    /// 線は、長くしても短くしても、書いたものをその位置で返す。知らないところは「足りない」と言う。
    #[test]
    fn a_line_keeps_its_history_when_it_grows() {
        let mut old = Line::new(10);
        old.push(&ramp(1, 40));
        let mut grown = Line::new(100);
        grown.follow(&mut old, 10);
        assert_eq!(grown.missing(10), 0);
        assert_eq!(grown.missing(30), 20);
        assert_eq!(grown.at(&[], 0, 1), [40.0; 2]);
        assert_eq!(grown.at(&[], 0, 10), [31.0; 2]);
        grown.push(&ramp(41, 20));
        assert_eq!(grown.missing(30), 0);
        assert_eq!(grown.at(&[], 0, 30), [31.0; 2]);
        assert!(!grown.is_quiet_for(1));
        grown.push(&[[0.0; 2]; 7]);
        assert!(grown.is_quiet_for(7) && !grown.is_quiet_for(8));
        // 短い計画に替わっても、前の線を引き継ぐ。
        let mut short = Line::new(10);
        short.follow(&mut grown, 10);
        assert_eq!(short.at(&[], 0, 37), [31.0; 2]);
        short.clear();
        assert_eq!(short.at(&[], 0, 1), [0.0; 2]);
        assert!(short.is_quiet_for(u32::MAX));
    }

    /// 長くするときは、増えるぶんだけ待ってから、5 ms でつなぐ。そのあとは、ちょうど新しい長さ。
    #[test]
    fn a_tap_waits_for_the_line_and_then_crosses_over() {
        let rate = SampleRate::new(48_000).expect("a rate");
        let (mut line, mut tap) = (Line::new(38), Tap::at(0));
        tap.aim(38);
        let now = ramp(1000, 400);
        let mut out = vec![[0.0; 2]; 400];
        tap.read(&line, &now, &mut out, rate);
        assert_eq!(out[..38], now[..38]);
        assert_eq!(out[38 + 240..], now[240..400 - 38]);
        for pair in out.windows(2) {
            assert!(pair[1][0] >= pair[0][0] && pair[1][0] - pair[0][0] <= 1.0);
        }
        line.push(&now);
        assert!(!tap.moving() && !tap.is_direct());

        // 待っている途中で取りやめたら、次は、はじめから待ち直す。
        let mut tap = Tap::at(0);
        tap.aim(38);
        tap.read(&line, &now[..20], &mut out[..20], rate);
        tap.aim(0);
        tap.aim(38);
        tap.read(&line, &now[..38], &mut out[..38], rate);
        assert!(!tap.share.ramping());
        tap.read(&line, &now[..1], &mut out[..1], rate);
        assert!(tap.share.ramping());
    }
}
