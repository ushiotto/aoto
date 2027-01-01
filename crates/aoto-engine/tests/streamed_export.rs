//! 少しずつ読む音の書き出し (`aoto_engine::render_fed`): まるごと置いた音の書き出しと、1 ビットも違わない。読めなければ、やめる。

#![cfg(test)]

#[expect(
    dead_code,
    reason = "ほかのテストと分けあう下ごしらえで、ここでは使わないものもある"
)]
mod sampler_support;

use std::collections::BTreeMap;

use aoto_core::{AssetSource, ClipParam, Command, DeviceKind, HostRef, SampleRate, SongPosition};
use aoto_engine::larder::{Late, Place};
use aoto_engine::{render_extent, render_fed, Export, Extent, Piece as Part, Play, Tail};
use aoto_pcm::{Piece, Samples, Seal, Shelf, SoundKey, Surveyor, PIECE_FRAMES};
use proptest::prelude::*;
use sampler_support::*;

const PIECES: usize = 24;

/// 2 本めのトラックのスロットと曲に、長い雑音のクリップを置いたもの。
struct Long {
    studio: Studio,
    samples: Samples,
    source: AssetSource,
    values: Vec<f64>,
}

#[derive(Debug, PartialEq)]
enum Broke {
    Late(Late),
    Unread(usize),
}

impl From<Late> for Broke {
    fn from(late: Late) -> Self {
        Self::Late(late)
    }
}

impl Long {
    fn new(seed: u32) -> Self {
        let mut noise = seed | 1;
        let values: Vec<f64> = (0..PIECES * PIECE_FRAMES - 777)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f64::from(noise >> 8) / f64::from(1 << 24) - 0.5
            })
            .collect();
        let mut studio = Studio::new(4.0, &[]);
        let asset = studio.add(sound(SR, std::slice::from_ref(&values)));
        studio.run(&[
            Command::AudioTrackAdd {
                name: "Long".to_owned(),
            },
            Command::ClipSetAudio {
                track: 2.into(),
                scene: 1.into(),
                asset: asset.into(),
                name: None,
            },
            Command::ClipSetLength {
                track: 2.into(),
                scene: 1.into(),
                beats: 7.0,
            },
        ]);
        let source = studio.session.project().assets[asset - 1].source.clone();
        let rate = SampleRate::new(SR).expect("rate");
        let mut surveyor = Surveyor::new(source.frames, 1, rate).expect("room");
        surveyor.push(&values, |_| Seal([0; 32]));
        let survey = surveyor.finish(|_| Seal([0; 32])).expect("whole");
        let mut shelf = Shelf::new(1 << 30);
        let key = SoundKey::streamed(&source);
        let room = shelf.reserve(key.bytes()).expect("room");
        shelf
            .insert_survey(room, source.content, survey)
            .expect("room");
        Self {
            studio,
            samples: shelf.lend([key]),
            source,
            values,
        }
    }

    fn read(&self, place: Place) -> Piece {
        assert_eq!(place.sound, SoundKey::streamed(&self.source));
        let survey = self.samples.streamed(&self.source).expect("lent");
        let mut loader = survey.piece(place.piece).expect("a piece");
        let frames = loader.frames();
        let at = |frame: u64| usize::try_from(frame).expect("small");
        loader.push(&self.values[at(frames.start)..at(frames.end)]);
        loader.finish().expect("whole")
    }

    /// 塊から書き出す。`unread` 番めの塊は読めない。返すのは、音と、塊を読んだ回数。
    fn fed(
        &self,
        extent: Extent,
        play: Play,
        unread: Option<usize>,
    ) -> Result<(Vec<f32>, BTreeMap<usize, usize>), Broke> {
        let session = &self.studio.session;
        let (mut out, mut reads) = (Vec::new(), BTreeMap::new());
        let export = Export {
            samples: &self.samples,
            play,
            ..Export::PLAIN
        };
        let rate = SampleRate::new(SR).expect("rate");
        render_fed(
            session.project(),
            session.runtime(),
            (rate, extent),
            export,
            |place| {
                *reads.entry(place.piece).or_insert(0) += 1;
                if unread == Some(place.piece) {
                    return Err(Broke::Unread(place.piece));
                }
                Ok(self.read(place))
            },
            |part| {
                if let Part::Heard(samples) = part {
                    out.extend_from_slice(samples);
                }
                Ok(())
            },
        )?;
        Ok((out, reads))
    }

    fn whole(&self, extent: Extent, play: Play) -> Vec<f32> {
        let session = &self.studio.session;
        let samples = self.studio.samples();
        let export = Export {
            samples: &samples,
            play,
            ..Export::PLAIN
        };
        let mut out = Vec::new();
        let emit = |part: Part<'_>| {
            if let Part::Heard(samples) = part {
                out.extend_from_slice(samples);
            }
            Ok::<_, Broke>(())
        };
        render_extent(
            session.project(),
            session.runtime(),
            SR,
            extent,
            export,
            emit,
        )
        .expect("rendered");
        out
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(32))]

    /// 高さ (16 倍まで)・ループ・遅れのあるデバイス・範囲・余韻・曲か起動したクリップかによらず、まるごとの音と 1 ビットも違わない。
    /// 1 つの塊を何度も読み直さない。
    #[test]
    fn an_export_from_pieces_is_the_export_of_the_whole_sound(
        seed: u32,
        by in prop_oneof![2 => -12_i8..=24, 1 => Just(48_i8)],
        begin in 0_u64..300_000,
        looped in prop::option::of((0_u64..200_000, 500_u64..150_000, 0_f32..40.0)),
        limited: bool,
        song in prop::option::of((0_u8..6, 1_u8..20, 0_u8..12)),
        from in 0_usize..60_000,
        frames in 1_usize..150_000,
        tail in prop_oneof![Just(Tail::Frames(0)), Just(Tail::Silent { limit: 20_000 })],
    ) {
        let mut long = Long::new(seed);
        let (track, scene) = (2.into(), 1.into());
        let set = |param, value| Command::ClipSetSound { track, scene, param, value };
        long.studio.run(&[
            set(ClipParam::Transpose, f32::from(by)),
            Command::ClipSetStart { track, scene, frame: begin },
        ]);
        if let Some((start, length, fade)) = looped {
            long.studio.run(&[
                set(ClipParam::LoopFadeMs, fade),
                Command::ClipSetLoop { track, scene, start, end: start + length },
                Command::ClipSetLoopEnabled { track, scene, enabled: true },
            ]);
        }
        if limited {
            long.studio.run(&[Command::DeviceInsert {
                track: track.into(),
                position: 1,
                kind: DeviceKind::Limiter,
                chain: None,
            }]);
        }
        let play = if let Some((start, length, offset)) = song {
            long.studio.run(&[
                Command::ArrangeAdd {
                    track,
                    scene,
                    start: SongPosition::Beats(f64::from(start) / 2.0),
                    length: Some(f64::from(length) / 2.0),
                },
                Command::ArrangeOffset {
                    track,
                    placement: 1.into(),
                    beats: f64::from(offset) / 2.0,
                },
            ]);
            Play::Song
        } else {
            long.studio.run(&[Command::ClipLaunch { track, scene }]);
            Play::Launched
        };
        let until = from + frames;
        let extent = Extent { from, until, stop: until, tail };
        let whole = long.whole(extent, play);
        let (fed, reads) = long.fed(extent, play, None).expect("in time");
        prop_assert_eq!(fed.len(), whole.len());
        for (at, (fed, whole)) in fed.iter().zip(&whole).enumerate() {
            prop_assert_eq!(fed.to_bits(), whole.to_bits(), "{}", at);
        }
        // くり返すたびに読み直しはしても、鳴らした長さより多くは読まない。
        let most = (until + 30_000) * if by > 24 { 16 } else { 4 } / 500;
        prop_assert!(reads.values().sum::<usize>() <= 20 + most, "{:?}", reads);
    }
}

/// 読めない塊があれば、先に貸すものでも、途中で要るものでも、そこでやめる。要らない塊は読まない。
#[test]
fn a_piece_that_cannot_be_read_stops_the_export() {
    let mut long = Long::new(5);
    let (track, scene) = (2.into(), 1.into());
    long.studio.run(&[Command::ClipLaunch { track, scene }]);
    let extent = Extent::whole(100_000);
    for piece in [0, 1, 2, 3] {
        let broke = long.fed(extent, Play::Launched, Some(piece));
        assert_eq!(broke.expect_err("読めない"), Broke::Unread(piece));
    }
    let (_, reads) = long.fed(extent, Play::Launched, Some(5)).expect("要らない");
    assert!(reads.values().all(|count| *count == 1), "{reads:?}");
}

/// 遅れをそろえるために、頭より前に鳴らすぶんが長くても、そのあいだも塊を読む。
#[test]
fn what_is_played_before_the_head_is_fed_too() {
    let mut long = Long::new(9);
    let (track, scene) = (2.into(), 1.into());
    long.studio.run(&[
        Command::ClipSetSound {
            track,
            scene,
            param: ClipParam::Transpose,
            value: 48.0,
        },
        Command::ClipSetStart {
            track,
            scene,
            frame: PIECE_FRAMES as u64 - 700,
        },
    ]);
    // 72 フレームずつ遅れる。合わせて、先に貸した塊の長さ (16 倍で 2,096 フレーム) より長い。
    for host in [track.into(), HostRef::Master] {
        for _ in 0..15 {
            long.studio.run(&[Command::DeviceInsert {
                track: host,
                position: 1,
                kind: DeviceKind::Limiter,
                chain: None,
            }]);
        }
    }
    long.studio.run(&[Command::ClipLaunch { track, scene }]);
    let extent = Extent::whole(5_000);
    let whole = long.whole(extent, Play::Launched);
    let (fed, _) = long.fed(extent, Play::Launched, None).expect("in time");
    assert!(whole == fed && whole.iter().any(|sample| *sample != 0.0));
}
