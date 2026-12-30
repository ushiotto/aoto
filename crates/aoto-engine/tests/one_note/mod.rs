//! シンセのテストの土台: ノート 1 つ (A2、1 拍) を鳴らして、モノラルで聞く。

use aoto_core::{Command, Generation, Instrument, ParamId, ParamValue, Session};
use aoto_engine::plan::RenderPlan;
use aoto_engine::Engine;

pub const SR: u32 = 48_000;

pub fn session(instrument: Instrument, settings: &[(ParamId, ParamValue)]) -> Session {
    let track = 1.into();
    let mut commands = vec![
        Command::TrackAdd {
            name: "Track".into(),
        },
        Command::SceneAdd { name: "A".into() },
        Command::ClipSet {
            track,
            scene: 1.into(),
            name: "Clip".into(),
        },
        Command::ClipSetLength {
            track,
            scene: 1.into(),
            beats: 8.0,
        },
        Command::tune(1, ParamId::Instrument, instrument),
        Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 45,
            start: 0.0,
            length: 1.0,
            velocity: 127,
        },
    ];
    commands.extend(
        settings
            .iter()
            .map(|(param, value)| Command::tune(1, *param, *value)),
    );
    commands.push(Command::ClipLaunch {
        track,
        scene: 1.into(),
    });
    let mut session = Session::default();
    for command in &commands {
        session.dispatch(command).expect("setup");
    }
    session
}

pub fn plan(session: &Session) -> RenderPlan {
    RenderPlan::new(Generation::FIRST, session.project(), session.runtime(), SR)
}

pub fn render(engine: &mut Engine, session: &Session, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    engine.render(&plan(session), &mut out);
    out.iter().step_by(2).copied().collect()
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, own| most.max(own.abs()))
}

/// 隣どうしの差の 2 乗を、音の 2 乗で割ったもの。明るい音ほど大きい。
pub fn brightness(samples: &[f32]) -> f64 {
    let square = |own: f32| f64::from(own) * f64::from(own);
    let moves: f64 = samples.windows(2).map(|own| square(own[1] - own[0])).sum();
    moves / samples.iter().map(|own| square(*own)).sum::<f64>()
}

pub fn far(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    let apart = left.iter().zip(right).map(|(l, r)| (l - r).abs());
    apart.fold(0.0, f32::max)
}
