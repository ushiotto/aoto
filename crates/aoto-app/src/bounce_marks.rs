//! 途中でテンポの変わる曲のバウンスに入れる、ワープのマーカー ([`crate::bounces`])。
//!
//! 変化 1 つにマーカー 1 つ: 書いた音のそのフレームは、曲のその拍、と言う。テンポが書いたときのままなら、どの区間ももとの速さなので、
//! エンジンは書いた音をそのまま読む (`aoto-engine` の `voices/section.rs`)。あとでテンポを変えれば、変えたところだけが伸び縮みする。
//!
//! マーカーはフレームの上にしか置けず、変化はたいていフレームの途中にある。その端数のぶん、区間の長さは曲とずれる。手前と後ろのフレームの
//! うち、ずれの小さいほうに置き、1 つの区間で 1 フレームに届くなら (となりとの比がおよそ 3 倍を超えるテンポが続くとき)、入れない。

use aoto_core::{
    AssetSource, Beats, ClipRef, Command, Project, TrackId, TrackRef, WarpMarker, MAX_BPM,
    MAX_TEMPO_CHANGES, MAX_WARP_BEATS, MAX_WARP_MARKERS, MIN_BPM,
};
use aoto_pcm::SoundKey;

use crate::samples::whole_only;
use crate::song_pace::SongPace;

/// 曲の変化がいくつあっても、両端と合わせて、マーカーの数に収まる。
const _: () = assert!(MAX_TEMPO_CHANGES + 2 <= MAX_WARP_MARKERS);
/// 1 つの区間が、曲とずれてよいフレーム数。エンジンがもとの速さで読むのは、1 フレームに届かないものだけ。
const MISS: f64 = 0.99;

/// 書いた音と曲の拍の、合わせ方。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pacing {
    /// 鳴らしたところは、どこもこのテンポ。
    Steady(f64),
    /// 途中で変わる。
    Changing(Marks),
    /// ワープを入れない: 書いた音がそのまま鳴り、あとでテンポを変えても、ついていかない。
    Fixed,
}

/// 変化に沿うマーカー。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Marks {
    /// 全体を 1 つのテンポと見たときのもの。いちばん遅い (速い) 曲でも、割り算の丸めで範囲を出ない。
    average: f64,
    /// 変化ごとのマーカー。
    changes: Vec<WarpMarker>,
    /// 音の終わり。
    last: WarpMarker,
}

impl Marks {
    /// 曲 `pace` の頭から書いた音 `made` のもの。入れられなければ `None`。
    #[expect(
        clippy::cast_precision_loss,
        reason = "書いた音のフレーム数は 2^53 よりずっと小さい"
    )]
    pub(crate) fn along(pace: &SongPace, made: &AssetSource) -> Option<Self> {
        let (rate, end) = (made.sample_rate, made.frames);
        if end == 0 || pace.beats(end, rate) > MAX_WARP_BEATS {
            return None;
        }
        let a_minute = 60.0 * f64::from(rate);
        // 拍は tick に丸めてある。いちばん速い (遅い) テンポの短い区間が、そのぶん範囲を出ないように。
        let mark = |before: WarpMarker, frame: u64| {
            let long = (frame - before.frame) as f64 / a_minute;
            let (low, high) = (before.beat + long * MIN_BPM, before.beat + long * MAX_BPM);
            let beat = pace.beats(frame, rate).clamp(low, high);
            WarpMarker { frame, beat }
        };
        let mut passed = WarpMarker {
            frame: 0,
            beat: 0.0,
        };
        // テンポ `bpm` の区間の長さが、曲とどれだけずれるか (フレーム)。
        let missed = |(from, to): (WarpMarker, WarpMarker), bpm: f64| {
            (to.beat - from.beat) * a_minute / bpm - (to.frame - from.frame) as f64
        };
        let (mut before, changes) = pace.tempos();
        let mut all = Vec::new();
        for change in changes {
            let (earlier, later) = around(pace, change.at, rate);
            if later >= end {
                break;
            }
            let after = change.bpm.get();
            // 変化が、手前のフレームから何フレーム先か。
            let part = (change.at.to_f64() - pace.beats(earlier, rate)) * a_minute / before;
            // 手前に置けば、次の区間の頭に前のテンポが、後ろに置けば、前の区間の終わりに次のテンポが、少しだけ入る。
            let into_next = part * (before / after - 1.0).abs();
            let into_this = (1.0 - part) * (after / before - 1.0).abs();
            let frame = if into_next < into_this && earlier > passed.frame {
                earlier
            } else {
                later
            };
            if frame <= passed.frame {
                return None;
            }
            let next = mark(passed, frame);
            if missed((passed, next), before).abs() >= MISS {
                return None;
            }
            all.push(next);
            (before, passed) = (after, next);
        }
        let last = mark(passed, end);
        (missed((passed, last), before).abs() < MISS).then(|| Self {
            average: (last.beat * a_minute / end as f64).clamp(MIN_BPM, MAX_BPM),
            changes: all,
            last,
        })
    }
}

/// 拍 `at` の手前 (ちょうどなら、そこ) のフレームと、その次。[`SongPace::frame`] は近いほうへ丸めるので、どちらのこともある。
fn around(pace: &SongPace, at: Beats, rate: u32) -> (u64, u64) {
    let near = pace.frame(at, rate);
    if pace.beats(near, rate) <= at.to_f64() {
        (near, near + 1)
    } else {
        (near.saturating_sub(1), near)
    }
}

/// 音 `more` を足しても、まるごと置かなければ鳴らせない音が、みな上限 `budget` に入るか。`gone` は、いっしょに消すトラック。
pub(crate) fn fits_whole(
    project: &Project,
    gone: Option<TrackId>,
    (more, budget): (&AssetSource, u64),
) -> bool {
    let tracks = project.tracks.iter().filter(|own| Some(own.id) != gone);
    let mut keys = whole_only(project, tracks);
    keys.insert(SoundKey::from(more));
    let all = keys.iter().map(SoundKey::bytes);
    all.fold(0, u64::saturating_add) <= budget
}

impl Pacing {
    /// 音の全体を鳴らすクリップに、ワープを入れる編集。
    pub(crate) fn commands(&self, track: TrackRef, scene: ClipRef) -> Vec<Command> {
        let warp = |bpm| Command::ClipSetWarpTempo { track, scene, bpm };
        match self {
            Self::Fixed => Vec::new(),
            Self::Steady(bpm) => vec![warp(*bpm)],
            Self::Changing(marks) => {
                // テンポは丸められ、長い音では、終わりの拍が 1 フレームよりずれる: 終わりは、拍で言い直す。
                let last = Command::WarpMarkerMove {
                    track,
                    scene,
                    marker: 2,
                    frame: marks.last.frame,
                    beat: marks.last.beat,
                };
                let changes = marks.changes.iter().map(|own| Command::WarpMarkerAdd {
                    track,
                    scene,
                    frame: own.frame,
                    beat: Some(own.beat),
                });
                [warp(marks.average), last]
                    .into_iter()
                    .chain(changes)
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_core::{
        Bpm, Clip, Identity, Session, Tempo, TempoChange, TempoMap, MIN_TEMPO_STRETCH,
        TICKS_PER_BEAT,
    };
    use proptest::prelude::*;

    use super::*;

    /// 曲の頭のテンポと、前からの拍とテンポの並び。
    type Song = (f64, Vec<(f64, f64)>);

    fn pace((first, changes): &Song) -> SongPace {
        let bpm = |own| Bpm::new(own).expect("a tempo");
        let mut at = 0.0;
        let changes = changes.iter().map(|(gap, own)| {
            at += gap;
            TempoChange {
                at: Beats::from_f64(at).expect("beats"),
                bpm: bpm(*own),
            }
        });
        let map = TempoMap::new(bpm(*first), changes.collect()).expect("in order");
        SongPace::new(Tempo::changing(map), bpm(*first).get())
    }

    fn made(frames: u64, sample_rate: u32) -> AssetSource {
        AssetSource {
            name: "made.wav".to_owned(),
            content: Identity::from_digest(frames * 8, [0; 32]),
            channels: 2,
            sample_rate,
            frames,
        }
    }

    /// 編集を 1 つずつ通した、クリップのマーカー。
    fn put(marks: Marks, made: &AssetSource) -> Vec<WarpMarker> {
        let mut session = Session::default();
        let (track, scene) = (TrackRef::from(1), aoto_core::SceneRef::from(1));
        let mut all = vec![
            Command::SceneAdd {
                name: "S".to_owned(),
            },
            Command::AssetAdd {
                source: Box::new(made.clone()),
            },
            Command::AudioTrackAdd {
                name: "T".to_owned(),
            },
            Command::ClipSetAudio {
                track,
                scene,
                asset: 1.into(),
                name: None,
            },
        ];
        all.extend(Pacing::Changing(marks).commands(track, scene.into()));
        for command in &all {
            let done = session.dispatch(command);
            done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
        }
        let clip = session.project().tracks[0].clips[0].as_ref();
        let warp = clip.and_then(Clip::audio).and_then(|own| own.warp.as_ref());
        warp.expect("a warp").markers.to_vec()
    }

    fn song() -> impl Strategy<Value = Song> {
        let nearest = MIN_TEMPO_STRETCH.to_f64();
        let gap = prop_oneof![Just(nearest), nearest..3.0];
        let edge = prop_oneof![Just(MIN_BPM), Just(MAX_BPM)];
        // 前のテンポとの比。大きな変化も、端のテンポも。
        let step = prop_oneof![6 => 0.5..2.0_f64, 1 => 0.1..10.0_f64];
        let steps = prop::collection::vec((gap, step), 0..60);
        (prop_oneof![4 => MIN_BPM..MAX_BPM, 1 => edge], steps).prop_map(|(first, steps)| {
            let mut bpm = first;
            let changes = steps.into_iter().map(|(gap, step)| {
                bpm = (bpm * step).clamp(MIN_BPM, MAX_BPM);
                (gap, bpm)
            });
            (first, changes.collect())
        })
    }

    proptest! {
        #![proptest_config(aoto_cases::usual(64))]

        /// どんなテンポの曲でも、どの編集も通り、マーカーは変化 1 つに 1 つ、変化のすぐ隣のフレームで、その拍を言う。テンポが書いたときの
        /// ままなら、どの区間も、曲と 1 フレームもずれない。
        #[test]
        fn every_marker_is_accepted_and_within_a_frame_of_the_song(
            own in song(),
            rate in prop_oneof![Just(8_000_u32), Just(44_100), Just(48_000), Just(192_000)],
            length in 1_u64..40_000_000,
        ) {
            let pace = pace(&own);
            let whole: f64 = own.1.iter().map(|(gap, _)| gap).sum();
            let whole = pace.frame(Beats::from_f64(whole).expect("beats"), rate);
            // 終わりは、変化の途中のことも、ずっと後ろのことも。
            let made = made(length % (whole * 2 + 10) + 1, rate);
            let Some(marks) = Marks::along(&pace, &made) else {
                return Ok(());
            };
            let markers = put(marks, &made);
            let inside = pace.tempos().1.iter();
            let inside = inside.filter(|own| around(&pace, own.at, rate).1 < made.frames);
            prop_assert_eq!(markers.len(), inside.clone().count() + 2);
            for (marker, change) in markers.iter().skip(1).zip(inside) {
                // 手前なら前のテンポで、後ろなら次のテンポで、1 フレームまで。拍は tick に丸めてある。
                let gap = (marker.beat - change.at.to_f64()).abs() - 2.0 / TICKS_PER_BEAT as f64;
                let gap = gap * 60.0 * f64::from(rate);
                let fastest = pace.tempos().1.iter().map(|own| own.bpm.get());
                let fastest = fastest.fold(pace.tempos().0, f64::max);
                prop_assert!(gap / fastest <= 1.0, "{:?} {:?}", marker, change);
            }
            for marker in &markers {
                let beat = pace.beats(marker.frame, rate);
                prop_assert!((marker.beat - beat).abs() < 1e-6, "{:?} {}", marker, beat);
            }
            let bpms = std::iter::once(pace.tempos().0);
            let bpms = bpms.chain(pace.tempos().1.iter().map(|own| own.bpm.get()));
            for (pair, bpm) in markers.windows(2).zip(bpms) {
                let long = (pair[1].frame - pair[0].frame) as f64;
                let played = (pair[1].beat - pair[0].beat) * 60.0 * f64::from(rate) / bpm;
                prop_assert!((played - long).abs() < 1.0, "{} {} {}", played, long, bpm);
            }
        }
    }

    /// となりとの比がずっと大きければ、どこに置いても 1 フレームに収まらない区間ができる: 入れない。ゆるやかなら、変化がいくつあっても入る。
    #[test]
    fn steep_songs_have_no_marks_and_gentle_ones_take_every_change() {
        let along = |steps: usize, (slow, fast): (f64, f64)| {
            let changes = (0..steps).map(|n| (0.317_1, if n % 2 == 0 { fast } else { slow }));
            let own = pace(&(slow, changes.collect()));
            Marks::along(&own, &made(30_000_000, 48_000))
        };
        assert_eq!(along(200, (40.0, 800.0)), None);
        let most = along(MAX_TEMPO_CHANGES, (100.0, 190.0)).expect("gentle");
        assert_eq!(most.changes.len(), MAX_TEMPO_CHANGES);
        assert_eq!(
            put(most, &made(30_000_000, 48_000)).len(),
            MAX_TEMPO_CHANGES + 2
        );
        let own = pace(&(120.0, vec![(1.0, 60.0)]));
        assert_eq!(Marks::along(&own, &made(0, 48_000)), None);
    }

    /// まるごと要る音に 1 つ足すときの、ちょうどの上限。いっしょに消すトラックの音は数えず、もうある音は 2 度数えない。
    #[test]
    fn what_goes_with_the_new_sound_makes_room_for_it() {
        let source = |n: u8, frames: u64| AssetSource {
            name: format!("{n}.wav"),
            content: Identity::from_digest(frames * 4, [n; 32]),
            channels: 1,
            sample_rate: 48_000,
            frames,
        };
        let mut session = Session::default();
        for n in [1, 2] {
            for command in [
                Command::AssetAdd {
                    source: Box::new(source(n, 1_000)),
                },
                Command::TrackAdd {
                    name: "T".to_owned(),
                },
                Command::TrackSetSample {
                    track: usize::from(n).into(),
                    asset: usize::from(n).into(),
                },
            ] {
                session.dispatch(&command).expect("command");
            }
        }
        let project = session.project();
        let bytes = |own: &AssetSource| SoundKey::from(own).bytes();
        let (old, more) = (source(1, 1_000), source(3, 5_000));
        let fits = |gone, own, budget| fits_whole(project, gone, (own, budget));
        let all = bytes(&old) * 2 + bytes(&more);
        assert_eq!(
            [fits(None, &more, all), fits(None, &more, all - 1)],
            [true, false]
        );
        let gone = Some(project.tracks[0].id);
        let rest = all - bytes(&old);
        assert_eq!(
            [fits(gone, &more, rest), fits(gone, &more, rest - 1)],
            [true, false]
        );
        assert!(fits(None, &old, bytes(&old) * 2));
    }
}
