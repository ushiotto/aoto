//! ステム (`aoto_engine::Export::stems`): 頼んでもミックスは変わらず、頭がそろい、足せばマスターに入る音になる。

#![cfg(test)]

use std::convert::Infallible;

use aoto_core::{Command, DeviceKind, HostRef, ParamId, ParamValue, Session};
use aoto_engine::{render_extent, Export, Extent, Offline, Piece, Tail};
use aoto_harness::{projects, sounds};

const SR: u32 = 48_000;

fn export(stems: bool) -> Export<'static> {
    Export {
        samples: sounds::samples(),
        stems,
        ..Export::PLAIN
    }
}

/// ミックスと、トラックごとの音。
fn split(session: &Session, extent: Extent, export: Export<'_>) -> (Vec<f32>, Vec<Vec<f32>>) {
    let mut mix = Vec::new();
    let mut stems = vec![Vec::new(); session.project().tracks.len()];
    let emit = |piece: Piece<'_>| {
        match piece {
            Piece::Passed(_) => {}
            Piece::Heard(samples) => mix.extend_from_slice(samples),
            Piece::Stem { index, samples } => stems[index].extend_from_slice(samples),
        }
        Ok::<_, Infallible>(())
    };
    let (project, runtime) = (session.project(), session.runtime());
    let Ok(_) = render_extent(project, runtime, SR, extent, export, emit);
    (mix, stems)
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|x| x.to_bits()).collect()
}

/// 出力がマスターのトラックの音を、順に足したもの。
fn sum(session: &Session, stems: &[Vec<f32>], frames: usize) -> Vec<f32> {
    let mut all = vec![0.0; frames * 2];
    let tracks = session.project().tracks.iter().zip(stems);
    for (_, own) in tracks.filter(|(track, _)| track.output.is_none()) {
        all.iter_mut().zip(own).for_each(|(all, own)| *all += own);
    }
    all
}

/// マスターで何もしない、音の指紋のプロジェクト。
fn unmastered() -> Vec<(&'static str, Session)> {
    let mut all = projects::golden().expect("the golden projects");
    all.retain(|(_, session)| {
        let master = &session.project().master;
        master.devices.is_empty() && master.lines.is_empty()
    });
    for (name, session) in &mut all {
        let done = session.dispatch(&Command::MasterSetVolume { volume_db: 0.0 });
        done.unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    all
}

/// ステムを頼んでも、ミックスは 1 ビットも変わらない。範囲も、鳴り終わるまでの余韻も同じ。どのステムも、ミックスと同じ長さ。
#[test]
fn asking_for_stems_does_not_change_the_mix() {
    let extent = Extent {
        from: 7_001,
        tail: Tail::Silent { limit: 9_000 },
        ..Extent::whole(30_011)
    };
    for (name, session) in projects::golden().expect("the golden projects") {
        for click in [false, true] {
            let with = |stems| Export {
                click,
                ..export(stems)
            };
            let (plain, none) = split(&session, extent, with(false));
            let (mix, stems) = split(&session, extent, with(true));
            assert!(none.iter().all(Vec::is_empty), "{name}");
            assert_eq!(bits(&mix), bits(&plain), "{name}");
            assert!(stems.iter().all(|own| own.len() == mix.len()), "{name}");
        }
    }
}

/// マスターで何もしなければ、出力がマスターのステムの和は、ミックス。並び順が計画と同じで済む (リターンもグループもない) なら、
/// 1 ビットも違わない。
#[test]
fn the_stems_add_up_to_the_mix() {
    let (mut exact, mut routed) = (0, 0);
    for (name, session) in unmastered() {
        let (mix, stems) = split(&session, Extent::whole(48_000), export(true));
        let all = sum(&session, &stems, 48_000);
        let project = session.project();
        let is_plain = |track: &aoto_core::Track| track.output.is_none() && track.sends.is_empty();
        if project.tracks.iter().all(is_plain) {
            assert_eq!(bits(&all), bits(&mix), "{name}");
            exact += usize::from(mix.iter().any(|x| *x != 0.0));
        } else {
            let peak = mix.iter().fold(1.0_f32, |peak, x| peak.max(x.abs()));
            let far = all
                .iter()
                .zip(&mix)
                .position(|(a, b)| (a - b).abs() > peak * 1e-5);
            assert_eq!(far, None, "{name}");
            routed += 1;
        }
    }
    assert!(exact > 5 && routed > 0, "{exact} {routed}");
}

/// `track` の `position` に、遅らせるだけのデバイスを挿す (混ぜない 2 倍のオーバーサンプリング)。
fn delay(session: &mut Session, track: HostRef, position: usize) {
    let (kind, param) = (DeviceKind::Saturator, ParamId::SatMix);
    let insert = Command::DeviceInsert {
        track,
        position,
        kind,
        chain: None,
    };
    session.dispatch(&insert).expect("a saturator");
    let value = ParamValue::Number(0.0);
    let dry = Command::DeviceSetParam {
        track,
        device: position.into(),
        param,
        value,
    };
    session.dispatch(&dry).expect("dry");
}

/// 遅れるデバイスが 1 本だけに、続けて、マスターにあっても、どのステムも曲の同じフレームから始まる: 遅れのないプロジェクトの
/// ステムと、同じところに同じ音がある。
#[test]
fn stems_start_together_whatever_is_late() {
    let mut plain = Session::default();
    for name in ["A", "B"] {
        let name = name.to_owned();
        plain.dispatch(&Command::TrackAdd { name }).expect("track");
    }
    plain
        .dispatch(&Command::SceneAdd {
            name: "S".to_owned(),
        })
        .expect("scene");
    for track in 1..=2_usize {
        let track = track.into();
        for command in [
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: "C".to_owned(),
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 45,
                start: 0.0,
                length: 0.5,
                velocity: 20,
            },
            Command::ClipLaunch {
                track,
                scene: 1.into(),
            },
        ] {
            plain.dispatch(&command).expect("clip");
        }
    }
    let (_, expected) = split(&plain, Extent::whole(24_000), export(true));
    assert!(expected.iter().all(|own| own.iter().any(|x| *x != 0.0)));
    let mut late = plain;
    for (host, position) in [(1.into(), 2), (1.into(), 2), (HostRef::Master, 1)] {
        delay(&mut late, host, position);
        let (_, stems) = split(&late, Extent::whole(24_000), export(true));
        for (own, expected) in stems.iter().zip(&expected) {
            let far = own
                .iter()
                .zip(expected)
                .position(|(a, b)| (a - b).abs() > 1e-6);
            assert_eq!(far, None, "{host:?}");
        }
    }
}

/// どう切って鳴らしても、同じステム。止めるところをまたいでも。
#[test]
fn the_size_of_the_blocks_does_not_change_a_stem() {
    for (name, session) in projects::golden().expect("the golden projects") {
        let run = |sizes: &[usize]| {
            let (project, runtime) = (session.project(), session.runtime());
            let mut own = Offline::stopping(project, runtime, SR, export(true), Some(9_001));
            let mut stems = vec![Vec::new(); project.tracks.len()];
            let mut left = 14_000;
            for size in sizes.iter().cycle() {
                let n = left.min(*size);
                own.fill(&mut vec![0.0; n * 2]);
                stems
                    .iter_mut()
                    .zip(own.stems())
                    .for_each(|(all, own)| all.extend_from_slice(own));
                left -= n;
                if left == 0 {
                    break;
                }
            }
            stems.iter().map(|own| bits(own)).collect::<Vec<_>>()
        };
        assert!(run(&[2_048]) == run(&[1, 700, 63, 3_001]), "{name}");
    }
}

/// ミュートしたトラックと、ソロで聞こえなくなったトラックは、聞こえるとおり、無音のステム。
#[test]
fn a_stem_is_what_is_heard() {
    let (_, session) = projects::golden().expect("the golden projects").remove(0);
    let (_, before) = split(&session, Extent::whole(24_000), export(true));
    let is_heard = |own: &Vec<f32>| own.iter().any(|x| *x != 0.0);
    let heard = before
        .iter()
        .position(is_heard)
        .expect("a track that sounds");
    let mut muted = session;
    let track = (heard + 1).into();
    muted
        .dispatch(&Command::TrackSetMute { track, muted: true })
        .expect("mute");
    let (_, after) = split(&muted, Extent::whole(24_000), export(true));
    assert!(!is_heard(&after[heard]));
    assert_eq!(after.len(), before.len());
}

/// 同じ注文は、2 度めも同じ音: 書き出しの正規化は、1 度めに測ったピークを、2 度めの音に当てる。
#[test]
fn the_same_order_sounds_the_same_twice() {
    let extent = Extent {
        tail: Tail::Silent { limit: 9_000 },
        ..Extent::whole(30_011)
    };
    for (name, session) in projects::golden().expect("the golden projects") {
        let (first, _) = split(&session, extent, export(false));
        let (second, _) = split(&session, extent, export(false));
        assert!(bits(&first) == bits(&second), "{name}");
    }
}
