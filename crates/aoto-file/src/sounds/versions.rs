//! 控えの版の上げ忘れを見つける。
//!
//! 絵の作り方やテンポの推定のしかたを変えても、控えの頭の版が同じなら、利用者の控えから前の答えが出つづける。決まった音への答えと、控えに
//! 書くバイトを、版の隣に書いておき、答えだけが変わったら落とす。
//!
//! 音も推定も、四則と平方根だけで作る: どの OS でも、最後の桁まで同じ。

use aoto_core::{Identity, SampleRate};
use aoto_pcm::{Beat, BeatFinder, NoBeat, Outliner};

use super::{outlines, tempos};
use crate::identity::Identify as _;

const RATE: u32 = 16_000;
const KICK: f64 = 110.0;
/// [`mixed`] の番号。3,000 個から、推定の境目の値や重みを 8 % 動かすと答えの変わるものを選んだ: はっきりした音だけでは、値を少し変えても、
/// 答えが変わらない。それでも、気づかない値は残る (`LEAD`、`STRONG`、`BUSY`、`RISE`、`SOFT`、`WANDER` など)。
const CROWD: [u32; 14] = [
    5, 15, 141, 239, 352, 356, 400, 519, 562, 766, 879, 1_034, 1_524, 2_891,
];

/// 控えの頭と、その版の答え。答えの種類ごとに 1 つと、控えに書くバイトの指紋。
const TEMPOS: (&[u8], [(&str, &str); 10]) = (
    b"aoto-sound-tempos 1\n",
    [
        (
            "steady",
            "Ok(Beat { bpm: 173.70004356185441, first: Some(4322), steady: true })",
        ),
        (
            "swaying",
            "Ok(Beat { bpm: 119.98312055234263, first: Some(1), steady: false })",
        ),
        (
            "no place",
            "Ok(Beat { bpm: 59.999999999999986, first: None, steady: true })",
        ),
        ("too short", "Err(TooShort)"),
        ("no pulse", "Err(NoPulse)"),
        ("soft", "Err(Soft)"),
        (
            "torn",
            "Err(Torn { one: 114.29748137534882, other: 192.4956222683322 })",
        ),
        ("wandering", "Err(Wandering)"),
        (
            "bytes",
            "8bc98378f2d921417eff0ed37060fe149dae1674b73edd516ae0f845e1cfb25b",
        ),
        (
            "crowd",
            "411f9aca31bf53e266bc1688dc6f7cee0e8c24c1eac17f528e9f0d2c14af7fe7",
        ),
    ],
);

/// 控えの頭と、その版の絵のバイトの指紋。
const OUTLINES: (&[u8], [(&str, &str); 3]) = (
    b"aoto-sound-outlines 1\n",
    [
        (
            "short",
            "a79479645d44fde1b454c3b1785c1c069cbaf96fac712c2f31de93b80a1c398e",
        ),
        (
            "uneven",
            "8e3e8b75eca3d7af74863e92e80aacf97f4de98bb59e7f2b1de63bf38493f97a",
        ),
        (
            "loud",
            "45b36d57efa0afa3d6c2898baded79cc730b552c2c5333b4028eec144346cf83",
        ),
    ],
);

/// `saw` が表と同じで、表が、いまの版のものか。
fn check(shelf: &str, head: &[u8], table: (&[u8], &[(&str, &str)]), saw: &[(&str, String)]) {
    let same = table
        .1
        .iter()
        .map(|(name, said)| (*name, (*said).to_owned()));
    if !same.eq(saw.iter().cloned()) {
        assert!(head != table.0,
            "{shelf} の答えが変わりました。控えの頭の版を上げてください (sounds/{shelf}.rs の `head`)。上げないと、利用者の控えから \
             前の答えが出つづけます。上げたら、この表を書き直してください:\n{saw:#?}"
        );
    }
    assert!(
        head == table.0 && table.1.len() == saw.len(),
        "{shelf} の控えの版が変わりました。versions.rs の表を、いまの版 ({}) のものに書き直してください:\n{saw:#?}",
        head.escape_ascii()
    );
}

/// 1 秒に `turns` 回の、正弦波に似た波 (放物線 2 つ) の、`at` 秒のところ。
fn wave(turns: f64, at: f64) -> f64 {
    let part = (turns * at).fract();
    let arc = |x: f64| 16.0 * x * (0.5 - x);
    if part < 0.5 {
        arc(part)
    } else {
        -arc(part - 0.5)
    }
}

/// `seconds` 秒の音。
fn sound(seconds: u32, mut each: impl FnMut(f64) -> f64) -> Vec<f64> {
    let frames = 0..RATE * seconds;
    let times = frames.map(|frame| f64::from(frame) / f64::from(RATE));
    times.map(&mut each).collect()
}

/// すぐ減る打音。4 つに 1 つが強い。次までの秒は、`gap` が、いまの秒から決める。
fn beats(seconds: u32, gap: impl Fn(f64) -> f64) -> Vec<f64> {
    let (mut from, mut number) = (0.0, 0);
    sound(seconds, |at| {
        let next = gap(from);
        if at >= from + next {
            from += next;
            number += 1;
        }
        let size = if number % 4 == 0 { 0.9 } else { 0.5 };
        let left = (1.0 - (at - from) * 20.0).max(0.0);
        size * left * left * wave(KICK, at - from)
    })
}

/// `seed` から決まる、打音・うなり・ざわめきの混ざった音。
fn mixed(seed: u32) -> Vec<f64> {
    // 隣の番号どうしが、似た音にならないように散らす。
    let mut state = seed.wrapping_mul(2_654_435_769);
    let mut any = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 16) / 65_536.0
    };
    let gap = 0.28 + 0.6 * any();
    let (depth, turns) = (0.08 * any() * any(), 4.0 + 16.0 * any());
    let (every, swell) = (gap * (1.0 + (any() * 3.0).floor()), any());
    let hit = any() * any();
    let noise = 0.1 * any() * any();
    let hits = beats(16, |at| gap * (1.0 + depth * wave(1.0 / turns, at)));
    let tone = sound(16, |at| {
        let size = 1.0 + swell * wave(1.0 / every, at);
        0.2 * size * wave(220.0, at) + noise * (any() - 0.5)
    });
    hits.iter()
        .zip(tone)
        .map(|(own, tone)| hit * own + tone)
        .collect()
}

fn tempo(samples: &[f64]) -> Result<Beat, NoBeat> {
    let rate = SampleRate::new(RATE).expect("rate");
    let mut finder = BeatFinder::new(1, rate).expect("finder");
    finder.push(samples);
    finder.finish()
}

#[test]
fn a_changed_estimate_raises_the_version_of_the_kept_tempos() {
    // はじめの 20 秒のあとで、30 秒かけて速くなる。
    let hurried = |at: f64| 0.5 / (1.0 + 0.2 * (at - 20.0).max(0.0) / 30.0);
    let swaying = |turns: f64, depth: f64| move |at: f64| 0.5 + 0.5 * depth * wave(1.0 / turns, at);
    let chords = |at: f64| {
        let (number, part) = (at.floor(), at.fract());
        let up = (part / 0.2).min(1.0);
        let hz = 220.0 + 30.0 * (number % 4.0);
        let size = 0.02 + up * up * (1.0 - part).min(0.3) / 0.3;
        0.4 * size * (wave(hz, at) + wave(hz * 1.5, at))
    };
    let sounds = [
        (
            "steady",
            [vec![0.0; 4_321], beats(12, |_| 60.0 / 173.7)].concat(),
        ),
        ("swaying", beats(20, swaying(20.0, 0.02))),
        ("no place", sound(20, chords)),
        ("too short", vec![0.2; 4_000]),
        ("no pulse", sound(12, |at| wave(KICK, at))),
        (
            "soft",
            sound(20, |at| 0.4 * (1.0 + 0.6 * wave(2.0, at)) * wave(220.0, at)),
        ),
        ("torn", beats(20, swaying(5.0, 0.07))),
        ("wandering", beats(50, hurried)),
    ];
    let answers = sounds.map(|(name, samples)| (name, tempo(&samples)));
    let bytes: Vec<u8> = answers
        .iter()
        .flat_map(|own| tempos::encode(&own.1))
        .collect();
    let mut saw: Vec<_> = answers
        .iter()
        .map(|own| (own.0, format!("{:?}", own.1)))
        .collect();
    saw.push(("bytes", Identity::of(&bytes).sha256().clone()));
    let many = CROWD
        .into_iter()
        .flat_map(|seed| tempos::encode(&tempo(&mixed(seed))));
    let many: Vec<u8> = many.collect();
    saw.push(("crowd", Identity::of(&many).sha256().clone()));
    check("tempos", tempos::TEMPOS.head, (TEMPOS.0, &TEMPOS.1), &saw);
}

#[test]
fn a_changed_outline_raises_the_version_of_the_kept_outlines() {
    // 点より短い音、点で割り切れない長さ、0 dB を超えて i16 に収まらない 2 チャンネル。
    let sounds = [
        ("short", 1, 100, 0.7),
        ("uneven", 1, 9_999, 0.7),
        ("loud", 2, 5_000, 40.0),
    ];
    let saw = sounds.map(|(name, channels, frames, size)| {
        let samples = sound(2, |at| size * wave(KICK, at));
        let mut outliner = Outliner::new(frames, channels).expect("outliner");
        outliner.push(&samples);
        let points = outliner.finish().expect("outline");
        let bytes = outlines::encode(&points);
        (name, Identity::of(&bytes).sha256().clone())
    });
    check(
        "outlines",
        outlines::OUTLINES.head,
        (OUTLINES.0, &OUTLINES.1),
        &saw,
    );
}
