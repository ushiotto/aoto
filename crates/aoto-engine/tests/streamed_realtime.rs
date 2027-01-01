//! 少しずつ読む音 (#143) でも、音声スレッドは、メモリの確保も解放もしない (`assert_no_alloc`。見方は `realtime.rs`)。
//!
//! 塊を借りる、先を頼む、返す、返す列を誰も空けない、借りているあいだに計画が替わる・クリップが消える、遅れて消える・立ち上がる、のどれでも。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう下ごしらえで、ここでは使わないものもある"
)]
mod sampler_support;

use aoto_core::{AssetSource, ClipParam, Command, Generation, SampleRate};
use aoto_engine::exchange::{exchange, Capacity};
use aoto_engine::larder::{larder, News, Place, Stay};
use aoto_engine::plan::Planner;
use aoto_engine::Engine;
use aoto_pcm::{Piece, Samples, Seal, Shelf, SoundKey, Surveyor, PIECE_FRAMES};
use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use sampler_support::*;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const PIECES: usize = 6;
const TRACKS: usize = 3;

/// `TRACKS` 本のトラックが、同じ長い音の別々のところを鳴らすもの。
fn studio() -> (Studio, Samples, AssetSource, Shelf) {
    let mut studio = Studio::new(4.0, &[]);
    let frames = PIECES * PIECE_FRAMES - 500;
    let (asset, content) = studio.declare(&sound(SR, &[vec![0.5; frames]]));
    for track in 2..2 + TRACKS {
        studio.run(&[
            Command::AudioTrackAdd {
                name: "Long".to_owned(),
            },
            Command::ClipSetAudio {
                track: track.into(),
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
            Command::ClipSetLength {
                track: track.into(),
                scene: 1.into(),
                beats: 64.0,
            },
            Command::ClipSetStart {
                track: track.into(),
                scene: 1.into(),
                frame: ((track - 2) * PIECE_FRAMES + 20_000) as u64,
            },
            Command::ClipLaunch {
                track: track.into(),
                scene: 1.into(),
            },
        ]);
    }
    let source = studio.session.project().assets[asset - 1].source.clone();
    let rate = SampleRate::new(SR).expect("rate");
    let mut surveyor = Surveyor::new(source.frames, 1, rate).expect("room");
    surveyor.push(&vec![0.5; frames], |_| Seal([0; 32]));
    let survey = surveyor.finish(|_| Seal([0; 32])).expect("whole");
    let mut shelf = Shelf::new(1 << 24);
    let key = SoundKey::streamed(&source);
    let room = shelf.reserve(key.bytes()).expect("room");
    shelf.insert_survey(room, content, survey).expect("room");
    let long = shelf.lend([key]);
    (studio, long, source, shelf)
}

fn piece(long: &Samples, source: &AssetSource, index: usize) -> Piece {
    let survey = long.streamed(source).expect("lent");
    let mut loader = survey.piece(index).expect("a piece");
    let frames = loader.frames();
    let count = usize::try_from(frames.end - frames.start).expect("small");
    loader.push(&vec![0.5; count]);
    loader.finish().expect("whole")
}

/// 鳴らしながら、`lends` 回に 1 度は塊を届けず、`reclaims` でなければ、戻った塊を 1 つも受け取らない。
fn play(lends: usize, reclaims: bool) -> (bool, u64) {
    // 置き場は、借りている側より長く生きる。
    let (mut studio, long, source, _shelf) = studio();
    let (mut keeper, kept) = larder(PIECES);
    let mut engine = Engine::new(SR);
    engine.stock(kept);
    let mut planner = Planner::new(SR);
    let (mut sender, mut receiver) = exchange(Capacity::of::<3>());
    let mut out = vec![0.0_f32; 1_024];
    let (mut heard, mut late) = (false, 0);
    for turn in 0..700 {
        let change = match turn {
            150 => vec![Command::ClipSetSound {
                track: 2.into(),
                scene: 1.into(),
                param: ClipParam::Transpose,
                value: 12.0,
            }],
            250 => vec![Command::ClipClear {
                track: 3.into(),
                scene: 1.into(),
            }],
            300 => vec![Command::ClipLaunch {
                track: 4.into(),
                scene: 1.into(),
            }],
            400 => vec![Command::TrackRemove { track: 4.into() }],
            _ => Vec::new(),
        };
        studio.run(&change);
        if turn == 0 || !change.is_empty() {
            let (project, runtime) = (studio.session.project(), studio.session.runtime());
            let plan = planner.plan_with(Generation::FIRST, project, runtime, &long);
            sender.send(plan.expect("room for the plan"));
        }
        while let Some(news) = keeper.news() {
            match news {
                News::Wanted { place, .. } => {
                    if !keeper.has_lent(&place) && turn % lends != 0 {
                        let own = piece(&long, &source, place.piece);
                        // 場所がなければ、貸さない。
                        let _ = keeper.lend(place, own, Stay::Passing);
                    }
                }
                News::Late { frames, .. } => late += frames,
            }
        }
        if turn % 50 == 0 {
            let sound = SoundKey::streamed(&source);
            for piece in 0..PIECES {
                keeper.recall(&Place { sound, piece });
            }
        }
        assert_no_alloc(|| {
            if let Some(plan) = receiver.latest() {
                engine.render(plan, &mut out);
            }
        });
        heard |= out.iter().any(|sample| *sample != 0.0);
        while reclaims && keeper.reclaim().is_some() {}
        sender.reclaim();
    }
    (heard, late)
}

#[test]
fn streaming_never_allocates_or_frees_on_the_audio_thread() {
    let (heard, _) = play(1_000, true);
    assert!(heard);
    // ときどき届かない。
    let (heard, late) = play(2, true);
    assert!(heard && late > 0);
    // 戻った塊を、誰も受け取らない: 返す列がいっぱいになり、新しい塊も届かなくなる。
    let (heard, late) = play(1_000, false);
    assert!(heard && late > 0);
}
