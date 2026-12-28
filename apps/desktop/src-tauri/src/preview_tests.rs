//! 取り込む前に聞く音を、出力のコールバックが曲に足すところ。デバイスは開かない。

use std::sync::Arc;

use aoto_core::{Generation, Runtime, Session};
use aoto_engine::exchange::{exchange, Capacity, Sender};
use aoto_engine::meters::Reading;
use aoto_engine::plan::RenderPlan;
use aoto_engine::preview::{Dial, Level, Phase};
use aoto_ipc::ChannelPair;
use assert_no_alloc::assert_no_alloc;

use super::audio::{Link, Renderer, Returned, MAX_BLOCK_FRAMES};

const RATE: u32 = 48_000;

/// 32-bit float のステレオの WAV。
pub(super) fn wav(rate: u32, parts: &[(usize, f32)]) -> Vec<u8> {
    let frames: usize = parts.iter().map(|(frames, _)| frames).sum();
    let bytes = u32::try_from(frames * 8).expect("short");
    let mut out = b"RIFF".to_vec();
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
    out.extend(rate.to_le_bytes());
    out.extend((rate * 8).to_le_bytes());
    out.extend(b"\x08\0\x20\0data");
    out.extend(bytes.to_le_bytes());
    for (frames, value) in parts {
        out.extend(value.to_le_bytes().repeat(frames * 2));
    }
    out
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
        let (mut sender, receiver) = exchange(Capacity::MIN);
        let plan = RenderPlan::new(Generation::FIRST, session.project(), &playing, RATE);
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
        let booth = self.returned.booth().expect("a booth");
        let level = Level::new(0.0).expect("a level");
        let (mut feeder, reel, dial) = booth.reel(level, false);
        feeder.pour(&vec![[0.5, -0.25]; frames]);
        feeder.finish();
        booth.play(Generation::FIRST, reel).expect("played");
        dial
    }

    fn meters(&self) -> Reading {
        self.link.meters.read().expect("published")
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
