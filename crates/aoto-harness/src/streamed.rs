//! 少しずつ読む音 (`docs/architecture.md` の「長い音の塊」) の計測: 上限の数のトラックが、同じ長い音の別々のところを鳴らし続ける。
//!
//! 塊は、はじめにすべて貸しておく。測るのは、音声スレッドが塊から読む手間だけで、ファイルを読む手間ではない。

use std::sync::LazyLock;

use aoto_core::{
    AssetSource, ClipRef, Command, Identity, Project, SampleRate, Session, MAX_TRACKS,
};
use aoto_engine::larder::{larder, Place, Stay};
use aoto_engine::Engine;
use aoto_pcm::{Samples, Seal, Shelf, SoundKey, Surveyor, PIECE_FRAMES};

use crate::projects::{self, BuildError};

/// 長い音の塊の数 (ステレオで 16 MiB)。
const PIECES: usize = 64;
const CHANNELS: u16 = 2;
/// 1 度に渡すフレーム数。
const CHUNK: usize = 4_096;

/// 長い音の参照。
#[must_use]
pub fn source() -> AssetSource {
    AssetSource {
        name: "long.wav".to_owned(),
        content: Identity::from_digest(1 << 24, [4; 32]),
        channels: CHANNELS,
        sample_rate: 48_000,
        frames: (PIECES * PIECE_FRAMES) as u64,
    }
}

/// 長い音の、`frame` から `count` フレーム。左右で高さの違う三角波。
fn frames(frame: u64, count: usize) -> Vec<f64> {
    let wave = |frame: u64, cycle: u16| {
        let at = u16::try_from(frame % u64::from(cycle)).unwrap_or(0);
        (f64::from(at) / f64::from(cycle) - 0.5).abs() * 2.0 - 0.5
    };
    (frame..)
        .take(count)
        .flat_map(|frame| [wave(frame, 183), wave(frame, 218)])
        .collect()
}

/// 聞き終えた記録だけを置いたもの。作れなければ空で、無音になる (計測が無音を断る)。
static SURVEYED: LazyLock<(Shelf, Samples)> = LazyLock::new(|| {
    let mut shelf = Shelf::new(1 << 24);
    let (source, key) = (source(), SoundKey::streamed(&source()));
    let rate = SampleRate::new(source.sample_rate).ok();
    let survey = rate.and_then(|rate| {
        let mut surveyor = Surveyor::new(source.frames, source.channels, rate)?;
        for at in (0..source.frames).step_by(CHUNK) {
            surveyor.push(&frames(at, CHUNK), |_| Seal([0; 32]));
        }
        surveyor.finish(|_| Seal([0; 32]))
    });
    if let (Some(survey), Ok(room)) = (survey, shelf.reserve(key.bytes())) {
        let _ = shelf.insert_survey(room, source.content, survey);
    }
    let samples = shelf.lend([key]);
    (shelf, samples)
});

/// 長い音を使うプロジェクトなら、その記録。
pub(crate) fn samples_for(project: &Project) -> Option<&'static Samples> {
    let own = source();
    let uses = project.assets.iter().any(|asset| asset.source == own);
    uses.then(|| &SURVEYED.1)
}

/// 長い音を使うプロジェクトなら、その塊をすべて、`engine` に貸しておく。
pub(crate) fn stock(engine: &mut Engine, project: &Project) {
    let source = source();
    let Some(survey) = samples_for(project).and_then(|samples| samples.streamed(&source)) else {
        return;
    };
    let (mut keeper, kept) = larder(PIECES);
    for piece in 0..PIECES {
        let Some(mut loader) = survey.piece(piece) else {
            continue;
        };
        let range = loader.frames();
        let count = usize::try_from(range.end - range.start).unwrap_or(0);
        loader.push(&frames(range.start, count));
        if let Some(own) = loader.finish() {
            let place = Place {
                sound: SoundKey::streamed(&source),
                piece,
            };
            let _ = keeper.lend(place, own, Stay::Kept);
        }
    }
    engine.stock(kept);
}

/// 上限の数のトラックすべてで、ステレオの長いクリップが、少しずつ違うところから鳴り続ける。
///
/// # Errors
///
/// 値の範囲が変わって、この状態がコマンドでは作れなくなったとき。
pub fn all_tracks_streaming() -> Result<Session, BuildError> {
    let mut commands = vec![
        Command::AssetAdd {
            source: Box::new(source()),
        },
        Command::SceneAdd {
            name: "A".to_owned(),
        },
    ];
    for track in 1..=MAX_TRACKS {
        let (track, scene, at) = (track.into(), ClipRef::from(1), track as u64);
        commands.extend([
            Command::AudioTrackAdd {
                name: "Long".to_owned(),
            },
            Command::ClipSetAudio {
                track,
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: 64.0,
            },
            // どのトラックも、別の塊の、別のところから。
            Command::ClipSetStart {
                track,
                scene,
                frame: at * 29_000,
            },
        ]);
    }
    commands.push(Command::SceneLaunch { scene: 1.into() });
    projects::session(Session::default(), &commands)
}
