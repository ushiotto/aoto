//! 取り込む前に聞く音を、出力のコールバックが曲に足すところ。デバイスは開かない。

use std::sync::Arc;

use aoto_core::{Generation, Grid, Runtime, Session};
use aoto_engine::exchange::{exchange, Capacity, Sender};
use aoto_engine::meters::{Follower, Reading};
use aoto_engine::plan::RenderPlan;
use aoto_engine::preview::{Dial, Level, Phase};
use aoto_ipc::ChannelPair;
use assert_no_alloc::assert_no_alloc;

use super::audio::{Link, Renderer, Returned, MAX_BLOCK_FRAMES};

const RATE: u32 = 48_000;

/// 32-bit float のステレオの WAV。
pub(super) fn wav(rate: u32, parts: &[(usize, f32)]) -> Vec<u8> {
    let mut data = Vec::new();
    for (frames, value) in parts {
        data.extend(value.to_le_bytes().repeat(frames * 2));
    }
    let shape = aoto_cases::Shape {
        channels: 2,
        rate,
        is_float: true,
    };
    aoto_cases::wav(shape, &data)
}

/// デモの曲を鳴らしている、出力のコールバックと、制御側の口。
struct Deck {
    renderer: Renderer,
    returned: Returned,
    link: Arc<Link>,
    channels: usize,
    _sender: Sender<RenderPlan>,
}

impl Deck {
    fn new(channels: usize, pair: ChannelPair) -> Self {
        let session = Session::demo();
        let launch = [aoto_core::Launch::Scene(3.into())];
        let playing = Runtime::launching(session.project(), &launch).expect("launch");
        Self::of(&session, &playing, channels, pair)
    }

    /// 何も鳴っていない、新しい曲。
    fn silent(channels: usize) -> Self {
        let session = Session::default();
        Self::of(&session, &Runtime::default(), channels, ChannelPair::FIRST)
    }

    fn of(session: &Session, playing: &Runtime, channels: usize, pair: ChannelPair) -> Self {
        let (mut sender, receiver) = exchange(Capacity::MIN);
        let plan = RenderPlan::new(Generation::FIRST, session.project(), playing, RATE);
        sender.send(plan);
        let link = Arc::new(Link::from(None, pair));
        let (renderer, returned) = Renderer::new(
            receiver,
            super::live::Hub::default().attach(),
            RATE,
            channels,
            Arc::clone(&link),
            super::consent::Watch::default(),
        );
        Self {
            renderer,
            returned,
            link,
            channels,
            _sender: sender,
        }
    }

    fn call(&mut self, frames: usize) -> Vec<f32> {
        let mut data = vec![1.0; frames * self.channels];
        assert_no_alloc(|| self.renderer.fill(&mut data, None, None));
        data
    }

    /// 左が 0.5、右が -0.25 の音を、0 dB で鳴らす。
    fn play(&mut self, frames: usize) -> Dial {
        self.play_of([0.5, -0.25], frames)
    }

    /// 左右が `frame` のままの音を、0 dB で鳴らす。
    fn play_of(&mut self, frame: [f32; 2], frames: usize) -> Dial {
        let booth = self.returned.booth().expect("a booth");
        let level = Level::new(0.0).expect("a level");
        let (mut feeder, reel, dial) = booth.reel(level, false);
        feeder.pour(&vec![frame; frames]);
        feeder.finish();
        booth.play(Generation::FIRST, reel).expect("played");
        dial
    }

    fn meters(&self) -> Reading {
        let mut follower = Follower::default();
        let read = follower.read(&self.link.meters, Generation::FIRST);
        read.expect("no writer").expect("published").clone()
    }
}

fn bits(data: &[f32]) -> Vec<u32> {
    data.iter().map(|value| value.to_bits()).collect()
}

/// 試し聞きは、選んである左右の組に、足されるだけ。曲の音もメーターも変えず、終われば、何も残さない。
#[test]
fn a_preview_is_added_to_the_song_and_leaves_no_trace() {
    let pair = ChannelPair::all(4).nth(1).expect("a pair");
    let [mut plain, mut mixed] = [(); 2].map(|()| Deck::new(4, pair));
    assert_eq!(bits(&mixed.call(1_000)), bits(&plain.call(1_000)));
    let dial = mixed.play(MAX_BLOCK_FRAMES + 1_000);
    // 1 度の呼び出しの中で、分けて書く長さをまたぐ。
    let frames = MAX_BLOCK_FRAMES + 2_000;
    let (dry, wet) = (plain.call(frames), mixed.call(frames));
    let pairs = dry.as_chunks::<4>().0.iter().zip(wet.as_chunks::<4>().0);
    for (at, (dry, wet)) in pairs.enumerate() {
        assert_eq!(wet[..2], [0.0; 2], "{at}");
        // 上げきる 1 ms のあとは、そのままの値。
        let own = match at {
            0..48 => continue,
            _ if at < MAX_BLOCK_FRAMES + 1_000 => [0.5, -0.25],
            _ => [0.0; 2],
        };
        assert_eq!(wet[2..], [dry[2] + own[0], dry[3] + own[1]], "{at}");
    }
    assert_eq!(dial.look().phase, Phase::Over);
    assert_eq!(mixed.meters(), plain.meters(), "曲のメーターに入らない");
    assert_eq!(bits(&mixed.call(1_000)), bits(&plain.call(1_000)));
}

/// 曲の拍を待つ試し聞きは、コールバックをどう切っても、境界のフレームから足される。それまでは、曲と 1 ビットも違わない。
#[test]
fn a_preview_that_waits_starts_on_the_beat_of_the_song() {
    let pair = ChannelPair::all(2).next().expect("a pair");
    let mut starts = Vec::new();
    for size in [64, 512, MAX_BLOCK_FRAMES + 700] {
        let [mut plain, mut mixed] = [(); 2].map(|()| Deck::new(2, pair));
        assert_eq!(bits(&mixed.call(1_000)), bits(&plain.call(1_000)));
        let booth = mixed.returned.booth().expect("a booth");
        let (mut feeder, reel, _dial) = booth.reel(Level::new(0.0).expect("a level"), false);
        feeder.pour(&vec![[0.5; 2]; 4_000]);
        booth
            .play_on(Generation::FIRST, Some(Grid::Quarter.into()), reel)
            .expect("played");
        let (mut dry, mut wet) = (Vec::new(), Vec::new());
        while wet.len() < 60_000 * 2 {
            dry.extend(plain.call(size));
            wet.extend(mixed.call(size));
        }
        let first = (dry.iter().zip(&wet)).position(|(dry, wet)| dry.to_bits() != wet.to_bits());
        starts.push(1_000 + first.expect("heard") / 2);
        assert_eq!(mixed.meters(), plain.meters(), "曲のメーターに入らない");
    }
    let beat = starts[0];
    assert_eq!(starts, [beat; 3]);
    // 曲のテンポ 1 つでの、拍の頭。
    let bpm = Session::demo().project().tempo_at_start();
    let long = f64::from(RATE) * 60.0 / bpm;
    let off = beat as f64 - (beat as f64 / long).round() * long;
    assert!(off.abs() <= 1.0, "{beat}: {off}");
}

/// 1 チャンネルのデバイスでは、試し聞きも、曲と同じく左右の平均になる。左右のそれぞれが 0 dBFS に収まる音は、平均しても超えない。
#[test]
fn a_mono_output_hears_the_average_of_a_preview() {
    // 上げきる 1 ms のあと。
    const RISEN: usize = 48;
    for (frame, average) in [
        ([0.5, -0.25], 0.125),
        ([1.0, 1.0], 1.0),
        ([-1.0, -1.0], -1.0),
        ([1.0, -1.0], 0.0),
        ([1.0, 0.0], 0.5),
    ] {
        let mut deck = Deck::silent(1);
        deck.play_of(frame, 2_000);
        let heard = deck.call(3_000);
        assert_eq!(heard.len(), 3_000);
        let loud = heard.iter().position(|value| value.abs() > 1.0);
        assert_eq!(loud, None, "{frame:?}");
        for (at, value) in heard.iter().enumerate().skip(RISEN) {
            let wanted = if at < 2_000 { average } else { 0.0 };
            assert_eq!(*value, wanted, "{frame:?}: {at}");
        }
    }
    // 曲が鳴っていれば、曲の平均に足される。
    let [mut plain, mut mixed] = [(); 2].map(|()| Deck::new(1, ChannelPair::FIRST));
    mixed.play(4_000);
    let (dry, wet) = (plain.call(4_000), mixed.call(4_000));
    assert!(dry.iter().any(|value| value.abs() > 0.01), "曲が鳴っている");
    for (at, (dry, wet)) in dry.iter().zip(&wet).enumerate().skip(RISEN) {
        assert!((wet - dry - 0.125).abs() < 1e-6, "{at}: {dry} {wet}");
    }
}

/// 流れが止まれば、鳴っている途中の音も、待っている音も、制御側へ戻る。
#[test]
fn a_stopped_stream_gives_the_sounds_back() {
    let mut deck = Deck::new(2, ChannelPair::FIRST);
    let [playing, waiting] = [(); 2].map(|()| {
        let dial = deck.play(10_000);
        deck.call(100);
        dial
    });
    assert_eq!(
        (playing.look().phase, waiting.look().phase),
        (Phase::Playing, Phase::Waiting)
    );
    deck.link.ask_to_stop();
    assert_eq!(bits(&deck.call(100)), vec![0; 200]);
    assert!(deck.returned.reclaim().is_none());
    assert!(deck.returned.booth().is_none());
    assert_eq!(bits(&deck.call(100)), vec![0; 200]);
}
