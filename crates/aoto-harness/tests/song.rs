//! 曲 (アレンジメント) の音。配置は、起動したクリップと同じ道を通る: 期待する音は、いつも、いまある鳴らし方で作る。
//!
//! 比べる 2 つには、同じ ID のクリップを鳴らさせる: ハットの雑音も、くじのアルペジオも、ノートの ID を種にする。
//! 素材は、音の指紋のプロジェクトすべてと、LFO と 2 段のアルペジエーターを足したもの ([`materials`])。

#![cfg(test)]

use aoto_core::{
    ArpStyle, BandSwitch, Beats, Clip, Command, DeviceKind, Generation, LaunchAction,
    LaunchQuantize, LfoRate, LfoShape, MixParam, ParamId, ParamValue, Placement, Session,
    SongPosition,
};
use aoto_engine::plan::Planner;
use aoto_engine::{Engine, Export, Offline, Play};
use aoto_harness::{projects, sounds};

const SR: u32 = 48_000;

fn run(session: &mut Session, commands: &[Command]) {
    for command in commands {
        let done = session.dispatch(command);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    }
}

/// 名前のついた素材。どれも、鳴らすクリップを起動してある。
fn materials() -> Vec<(&'static str, Session)> {
    let mut all = projects::golden().expect("the golden projects");
    let find = |name| all.iter().find(|(own, _)| *own == name).expect(name);
    let mut swayed = find("demo_note_devices").1.clone();
    let set = |track: usize, device: usize, param, value: ParamValue| Command::DeviceSetParam {
        track: track.into(),
        device: device.into(),
        param,
        value,
    };
    run(
        &mut swayed,
        &[
            // 2 段のアルペジエーター: 1 段めはくじ、2 段めは鳴らし直しとホールド。
            Command::DeviceInsert {
                track: 2.into(),
                position: 2,
                kind: DeviceKind::Arpeggiator,
            },
            set(2, 2, ParamId::ArpStyle, ArpStyle::UpDown.into()),
            set(2, 2, ParamId::ArpRetrigger, BandSwitch::Enabled.into()),
            set(2, 2, ParamId::ArpHold, BandSwitch::Enabled.into()),
        ],
    );
    for (track, rate) in [(1, LfoRate::Beats(0.75)), (3, LfoRate::Hz(3.0))] {
        let lfo = Command::LfoAdd {
            track: track.into(),
            shape: LfoShape::Triangle,
            rate,
        };
        let depth = Command::LfoSetDepth {
            track: track.into(),
            lfo: 1.into(),
            target: aoto_core::EnvelopeTarget::TrackMix {
                param: MixParam::VolumeDb,
            },
            depth: 0.2,
        };
        run(&mut swayed, &[lfo, depth]);
    }
    all.push(("swayed_two_arpeggiators", swayed));
    all
}

/// 起動してあるクリップの、トラックとシーンの番号 (1 始まり)。
fn launched(session: &Session) -> Vec<(usize, usize)> {
    let tracks = (1..).zip(&session.project().tracks);
    let scene_of = |(number, track): (usize, &aoto_core::Track)| {
        let requests = session.runtime().requests_of(track.id);
        let clip = requests.iter().rev().find_map(|own| match own.action {
            LaunchAction::Start { clip } => Some(clip),
            _ => None,
        })?;
        let mut slots = track.clips.iter();
        let scene = slots.position(|own| own.as_ref().is_some_and(|own| own.id == clip))?;
        Some((number, scene + 1))
    };
    tracks.filter_map(scene_of).collect()
}

/// `session` の起動してあるクリップを、拍 `at` から `beats` 拍、曲に置く。
fn place(session: &mut Session, at: f64, beats: f64) {
    for (track, scene) in launched(session) {
        let add = Command::ArrangeAdd {
            track: track.into(),
            scene: scene.into(),
            start: SongPosition::Beats(at),
            length: Some(beats),
        };
        run(session, &[add]);
    }
}

/// `song` のプロジェクトの、曲をなくし、スロットには `slots` (シーンごと、トラックごと) だけを入れたもの。何も鳴っていない。
fn with_slots(song: &Session, slots: &[Vec<Option<Clip>>]) -> Session {
    let mut song = song.clone();
    while song.project().scenes.len() < slots.len() {
        let name = "more".to_owned();
        run(&mut song, &[Command::SceneAdd { name }]);
    }
    let mut project = song.project().clone();
    for (index, track) in project.tracks.iter_mut().enumerate() {
        track.song.clear();
        for (scene, slot) in track.clips.iter_mut().enumerate() {
            *slot = slots.get(scene).and_then(|row| row[index].clone());
        }
    }
    let mut json = serde_json::to_value(&song).expect("a session");
    json["project"] = serde_json::to_value(&project).expect("a project");
    serde_json::from_value(json).expect("a session again")
}

/// トラックごとの、曲の `nth` 番めのクリップ。
fn placed(song: &Session, nth: usize) -> Vec<Option<Clip>> {
    let tracks = song.project().tracks.iter();
    let clip = |own: &Placement| own.clip.clone();
    tracks.map(|own| own.song.get(nth).map(clip)).collect()
}

/// 決まった列の、ばらばらな数 (xorshift)。
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }
}

/// `session` を書き出す。`cuts` があれば、ブロックをでたらめに切る。
fn play(session: &Session, play: Play, rate: u32, frames: usize, cuts: Option<u64>) -> Vec<f32> {
    let export = Export {
        samples: sounds::samples(),
        play,
        ..Export::PLAIN
    };
    let mut own = Offline::new(session.project(), session.runtime(), rate, export);
    let mut out = vec![0.0f32; frames * 2];
    let mut dice = cuts.map(Dice);
    let mut rest = &mut out[..];
    while !rest.is_empty() {
        let n = dice.as_mut().map_or(2_048, |dice| match dice.below(4) {
            0 => 1 + dice.below(4),
            1 => 1 + dice.below(2_000),
            _ => 1 + dice.below(300),
        });
        let n = usize::try_from(n).expect("a block").min(rest.len() / 2);
        let (block, later) = rest.split_at_mut(n * 2);
        own.fill(block);
        rest = later;
    }
    out
}

/// 2 つの音が 1 ビットも違わず、無音でもない。
fn assert_same(name: &str, song: &[f32], expected: &[f32]) {
    let bits = |out: &[f32]| out.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
    assert!(expected.iter().any(|x| *x != 0.0), "{name}: 無音");
    let (a, b) = (bits(song), bits(expected));
    let first = a.iter().zip(&b).position(|(a, b)| a != b);
    let differ = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    assert!(
        a == b,
        "{name}: フレーム {:?} から違う ({differ} サンプル)",
        first.map(|at| at / 2)
    );
}

/// 1 拍のフレーム数。
fn beat_of(session: &Session, rate: u32) -> f64 {
    60.0 * f64::from(rate) / session.project().tempo
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "短い長さだけ"
)]
fn frames_of(session: &Session, rate: u32, beats: f64) -> usize {
    (beats * beat_of(session, rate)) as usize
}

/// 1. 曲いっぱいの配置 1 つは、拍 0 で起動したクリップ。道は 1 つしかない。
#[test]
fn one_placement_over_the_whole_song_is_a_clip_launched_at_its_head() {
    for (name, mut song) in materials() {
        place(&mut song, 0.0, 64.0);
        let mut twin = with_slots(&song, &[placed(&song, 0)]);
        run(&mut twin, &[Command::SceneLaunch { scene: 1.into() }]);
        let frames = 4 * SR as usize;
        let expected = play(&twin, Play::Launched, SR, frames, None);
        assert_same(name, &play(&song, Play::Song, SR, frames, None), &expected);
        assert_same(
            name,
            &play(&song, Play::Song, SR, frames, Some(7)),
            &expected,
        );
    }
}

/// `song` のどのトラックの曲も、始まりが曲の頭のまま、クリップの途中 (`into` 拍) から始まるようにする。
fn start_inside(song: &mut Session, into: f64) {
    for index in 0..song.project().tracks.len() {
        let Some(own) = song.project().tracks[index].song.first() else {
            continue;
        };
        let (track, placement) = ((index + 1).into(), 1.into());
        let trim = Command::ArrangeTrim {
            track,
            placement,
            start: SongPosition::Beats(into),
            end: SongPosition::Beats(own.end.to_f64()),
        };
        let back = Command::ArrangeMove {
            track,
            placement,
            start: SongPosition::Beats(0.0),
            to_track: None,
        };
        run(song, &[trim, back]);
    }
}

/// `song` のどのトラックも、拍 `end` より前のでたらめなところで `cuts` 回分けたもの。近すぎて断られたら、振り直す。
fn split(song: &Session, end: f64, cuts: usize, dice: &mut Dice) -> Session {
    let mut song = song.clone();
    for index in 0..song.project().tracks.len() {
        if song.project().tracks[index].song.is_empty() {
            continue;
        }
        while song.project().tracks[index].song.len() <= cuts {
            // 半分は 16 分音符の格子の上、半分は端数。
            let share = f64::from(u32::try_from(dice.below(1 << 30)).expect("30 bits"));
            let at = share / f64::from(1 << 30) * end;
            let at = if dice.below(2) == 0 {
                (at * 4.0).round() / 4.0
            } else {
                at
            };
            let pieces = &song.project().tracks[index].song;
            let under = pieces
                .iter()
                .position(|own| own.start.to_f64() < at && at < own.end.to_f64());
            let Some(under) = under else { continue };
            let cut = Command::ArrangeSplit {
                track: (index + 1).into(),
                placement: (under + 1).into(),
                at: SongPosition::Beats(at),
            };
            let _ = song.dispatch(&cut);
        }
    }
    song
}

/// 分けた配置は、分ける前と同じ音。1 フレームの拍が短いテンポでも長いテンポでも、クリップの頭が曲の頭より前でも。
fn splits_change_nothing(tempo: Option<f64>, rate: u32, (into, beats): (f64, f64), seed: u64) {
    let mut dice = Dice(seed);
    for (name, mut song) in materials() {
        if let Some(bpm) = tempo {
            run(&mut song, &[Command::TempoSet { bpm }]);
        }
        place(&mut song, 0.0, beats + 8.0);
        start_inside(&mut song, into);
        let frames = frames_of(&song, rate, beats);
        let expected = play(&song, Play::Song, rate, frames, None);
        let parts = split(&song, beats, 8, &mut dice);
        assert!(parts.project().placements() > 8, "{name}");
        let heard = play(&parts, Play::Song, rate, frames, Some(seed));
        assert_same(name, &heard, &expected);
    }
}

#[test]
fn a_split_placement_sounds_as_before_the_split() {
    splits_change_nothing(None, SR, (1.37, 7.0), 11);
}

#[test]
fn a_split_placement_sounds_as_before_the_split_with_many_ticks_in_a_frame() {
    splits_change_nothing(Some(999.0), 8_000, (1.37, 40.0), 12);
}

#[test]
fn a_split_placement_sounds_as_before_the_split_with_few_ticks_in_a_frame() {
    splits_change_nothing(Some(20.0), 192_000, (0.03, 1.0), 13);
}

/// 起動したクリップを、`edits` のフレームちょうどでコマンドを実行しながら鳴らす。
fn live(session: &mut Session, frames: usize, edits: &[(usize, Vec<Command>)]) -> Vec<f32> {
    let mut planner = Planner::new(SR);
    let mut plan = |session: &Session| {
        let (project, runtime) = (session.project(), session.runtime());
        let made = planner.plan_with(Generation::FIRST, project, runtime, sounds::samples());
        made.expect("a plan")
    };
    let mut engine = Engine::new(SR);
    let mut now = plan(session);
    let late = usize::try_from(now.latency_frames()).expect("a latency");
    let mut out = vec![0.0f32; (late + frames) * 2];
    let mut from = 0;
    for (at, commands) in edits {
        engine.render(&now, &mut out[from * 2..at * 2]);
        run(session, commands);
        now = plan(session);
        from = *at;
    }
    engine.render(&now, &mut out[from * 2..]);
    out.split_off(late * 2)
}

/// 3. 小節の頭に置いた配置と空白は、小節ごとの起動と停止。隣り合う別のクリップ (音の交代)、ワンショットの停止、余韻も。
#[test]
fn placements_and_gaps_are_launches_and_stops_at_the_bars() {
    for (name, mut song) in materials() {
        for (at, beats) in [(0.0, 4.0), (8.0, 4.0), (12.0, 4.0)] {
            place(&mut song, at, beats);
        }
        let slots = [placed(&song, 0), placed(&song, 1), placed(&song, 2)];
        let mut twin = with_slots(&song, &slots);
        let quantize = LaunchQuantize::Bar;
        let scene = |scene: usize| {
            vec![Command::SceneLaunch {
                scene: scene.into(),
            }]
        };
        run(&mut twin, &[Command::LaunchSetQuantize { quantize }]);
        run(&mut twin, &scene(1));
        // 前の小節のうちに頼む。境のフレームは、エンジンが決める。
        let bar = |bars: f64| frames_of(&twin, SR, bars * 4.0);
        let stops = || {
            let tracks = launched(&song).into_iter();
            let stop = |(track, _): (usize, usize)| Command::TrackStop {
                track: track.into(),
            };
            tracks.map(stop).collect::<Vec<_>>()
        };
        let edits = [
            (bar(0.5), stops()),
            (bar(1.5), scene(2)),
            (bar(2.5), scene(3)),
            (bar(3.5), stops()),
        ];
        let frames = bar(5.0);
        let expected = live(&mut twin, frames, &edits);
        assert_same(
            name,
            &play(&song, Play::Song, SR, frames, Some(3)),
            &expected,
        );
    }
}

/// 4. `offset` のある入場。始まりの 97 tick 手前にフレームの頭があっても、数えるのは `offset` から後ろだけ。
#[test]
fn an_entry_plays_what_lies_behind_the_offset_and_holds_what_began_before_it() {
    let mut song = Session::default();
    let named = |name: &str| name.to_owned();
    // 240 BPM・48 kHz: 1 フレームは 806.4 tick。
    let tick = |ticks: u32| Beats::from_ticks(ticks.into()).to_f64();
    let (track, scene) = (1.into(), 1.into());
    let note = |pitch, start: f64, length: f64| Command::NoteAdd {
        track,
        scene,
        pitch,
        start,
        length,
        velocity: 100,
    };
    run(
        &mut song,
        &[
            Command::TempoSet { bpm: 240.0 },
            Command::TrackAdd { name: named("T") },
            Command::SceneAdd { name: named("A") },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: named("C"),
            },
            Command::ClipSetLength {
                track,
                scene,
                beats: 8.0,
            },
            // `offset` は 2 拍。終わっているもの、入場のフレームの中で終わるもの、その中で始まるもの、前から伸びているもの、ちょうど始まるもの。
            note(40, 0.0, 1.0),
            note(41, 1.0, 1.0 - tick(30)),
            note(42, 2.0 - tick(60), 1.0),
            note(43, 0.5, 4.0),
            note(44, 2.0, 1.0),
            Command::ArrangeAdd {
                track,
                scene,
                start: SongPosition::Beats(0.0),
                length: Some(8.0),
            },
        ],
    );
    let frame = 5_000;
    let head = Beats::from_ticks(frame * 8_064 / 10);
    let start = Beats::from_ticks(head.ticks() + 97);
    let placement = 1.into();
    run(
        &mut song,
        &[
            Command::ArrangeTrim {
                track,
                placement,
                start: SongPosition::Beats(2.0),
                end: SongPosition::Beats(4.5),
            },
            Command::ArrangeMove {
                track,
                placement,
                start: SongPosition::Beats(start.to_f64()),
                to_track: None,
            },
        ],
    );
    let own = &song.project().tracks[0].song[0];
    assert_eq!((own.start, own.offset), (start, Beats::whole(2)));
    let end = own.end;
    let mut offline = Offline::new(
        song.project(),
        song.runtime(),
        SR,
        Export {
            play: Play::Song,
            ..Export::PLAIN
        },
    );
    let pitches = |offline: &Offline| {
        let mut all: Vec<u8> = offline.engine().sounding().map(|own| own.1).collect();
        all.sort_unstable();
        all
    };
    let mut before = vec![0.0f32; usize::try_from(frame).expect("frames") * 2];
    offline.fill(&mut before);
    assert_eq!(pitches(&offline), [0u8; 0]);
    let mut one = [0.0f32; 2];
    offline.fill(&mut one);
    // 前から伸びている 2 つは途中から、ちょうど始まるものだけが出来事になる。
    assert_eq!(pitches(&offline), [42, 43, 44]);
    assert_eq!(offline.engine().work().events, 1);
    assert_eq!(offline.engine().work().placements, 1);
    // 終わりの拍を含むフレームの手前まで、43 は鳴っている (自分の終わりは、その 2 拍先)。
    let last = end.ticks() * 10 / 8_064;
    let mut rest = vec![0.0f32; usize::try_from(last - frame - 1).expect("frames") * 2];
    offline.fill(&mut rest);
    assert_eq!(pitches(&offline), [43]);
    offline.fill(&mut one);
    assert_eq!(pitches(&offline), [0u8; 0]);
}

/// 5. 起動したクリップの書き出しには、曲があっても何も起きない。曲の書き出しには、スロットのクリップも、起動も、ループも入らない。
#[test]
fn the_song_and_the_slots_never_sound_together() {
    for (name, plain) in materials() {
        let mut song = plain.clone();
        for (at, beats) in [(1.3, 2.2), (4.0, 1.0)] {
            place(&mut song, at, beats);
        }
        let start = SongPosition::Beats(0.0);
        let end = SongPosition::Beats(2.0);
        let frames = 2 * SR as usize;
        assert_same(
            name,
            &play(&song, Play::Launched, SR, frames, Some(5)),
            &play(&plain, Play::Launched, SR, frames, None),
        );
        let alone = with_slots(&song, &[]);
        let mut json = serde_json::to_value(&alone).expect("a session");
        for (own, from) in (0..).zip(&song.project().tracks) {
            json["project"]["tracks"][own]["song"] =
                serde_json::to_value(&from.song).expect("a song");
        }
        let alone: Session = serde_json::from_value(json).expect("a session with a song alone");
        assert!(alone
            .project()
            .tracks
            .iter()
            .all(|own| own.clips.iter().all(Option::is_none)));
        run(
            &mut song,
            &[
                Command::LoopSet { start, end },
                Command::LoopSetEnabled { enabled: true },
            ],
        );
        assert_same(
            name,
            &play(&song, Play::Song, SR, frames, Some(5)),
            &play(&alone, Play::Song, SR, frames, None),
        );
    }
}

/// 右だけ線を変えた分割は、起動したクリップの線を、境のフレームで変えたのと同じ: 声は続き、線だけが替わる。ノートを変えた右は、声が
/// 続かず、入り直す。
#[test]
fn a_part_with_another_line_keeps_its_voices_and_one_with_other_notes_does_not() {
    // 遅れるデバイスのない素材: 遅れて読む線は、曲では境の拍の音から替わり、計画の取り替えでは届いたときに替わる。
    let mut materials = materials().into_iter();
    let (_, mut song) = materials
        .find(|(name, _)| *name == "demo_drop")
        .expect("demo_drop");
    let line = |track: usize, scene: aoto_core::ClipRef, points: &str| Command::EnvelopeSet {
        track: track.into(),
        scene,
        target: "track_mix/pan".parse().expect("a target"),
        points: points
            .split(' ')
            .map(|own| own.parse().expect("a point"))
            .collect(),
    };
    let tracks = launched(&song);
    let mut drawn = Vec::new();
    for (track, scene) in &tracks {
        drawn.push(line(*track, (*scene).into(), "0:-1 4:1"));
    }
    run(&mut song, &drawn);
    place(&mut song, 0.0, 8.0);
    let mut twin = with_slots(&song, &[placed(&song, 0)]);
    run(&mut twin, &[Command::SceneLaunch { scene: 1.into() }]);
    let mut edits = Vec::new();
    for (track, _) in &tracks {
        let cut = Command::ArrangeSplit {
            track: (*track).into(),
            placement: 1.into(),
            at: SongPosition::Beats(2.6),
        };
        run(&mut song, &[cut]);
        let right = song.project().tracks[track - 1].song[1].clip.id;
        run(&mut song, &[line(*track, right.into(), "0:1 4:-1")]);
        edits.push(line(*track, 1.into(), "0:1 4:-1"));
    }
    let clock = aoto_engine::timeline::Timeline::new(
        aoto_core::SampleRate::new(SR).expect("a rate"),
        aoto_core::Bpm::new(song.project().tempo).expect("a tempo"),
    );
    let at = clock.frame_at(Beats::from_f64(2.6).expect("beats")).get();
    let at = usize::try_from(at).expect("a frame");
    let frames = frames_of(&song, SR, 7.0);
    let expected = live(&mut twin, frames, &[(at, edits)]);
    assert_same(
        "another line",
        &play(&song, Play::Song, SR, frames, Some(9)),
        &expected,
    );

    let (track, _) = tracks[0];
    let right = song.project().tracks[track - 1].song[1].clip.id;
    let scene = right.into();
    let add = Command::NoteAdd {
        track: track.into(),
        scene,
        pitch: 100,
        start: 0.0,
        length: 0.1,
        velocity: 1,
    };
    let held = |song: &Session| {
        let mut own = offline(song);
        own.fill(&mut vec![0.0f32; at * 2]);
        let mut one = [0.0f32; 2];
        own.fill(&mut one);
        let track = song.project().tracks[track - 1].id;
        let clips = own.engine().held().filter(|own| own.0 == track);
        clips.map(|own| own.1).collect::<Vec<_>>()
    };
    let left = song.project().tracks[track - 1].song[0].clip.id;
    assert!(!held(&song).is_empty() && held(&song).iter().all(|own| *own == left));
    run(&mut song, &[add]);
    assert!(!held(&song).is_empty() && held(&song).iter().all(|own| *own == right));
}

fn offline(song: &Session) -> Offline {
    let export = Export {
        samples: sounds::samples(),
        play: Play::Song,
        ..Export::PLAIN
    };
    Offline::new(song.project(), song.runtime(), SR, export)
}

/// 境がトラックごとに 1 フレームずつずれる曲。トラック `tracks` 本に、`each` 個ずつ、すき間なく並ぶ別々のクリップ。
fn staggered(tracks: usize, each: usize) -> Session {
    let mut song = Session::default();
    let named = |name: &str| name.to_owned();
    run(
        &mut song,
        &[
            Command::TempoSet { bpm: 240.0 },
            Command::SceneAdd { name: named("A") },
        ],
    );
    // 240 BPM・48 kHz で 1 フレームちょうどより少し長い。
    let frame = 1.0 / 12_000.0;
    for track in 1..=tracks {
        let own = track.into();
        let clip = [
            Command::TrackAdd { name: named("T") },
            Command::ClipSet {
                track: own,
                scene: 1.into(),
                name: named("C"),
            },
            Command::ClipSetLength {
                track: own,
                scene: 1.into(),
                beats: 1.0,
            },
        ];
        run(&mut song, &clip);
        for note in 0..16u8 {
            let add = Command::NoteAdd {
                track: own,
                scene: 1.into(),
                pitch: 40 + note,
                start: f64::from(note) / 32.0,
                length: 0.5,
                velocity: 90,
            };
            run(&mut song, &[add]);
        }
        let late = f64::from(u32::try_from(track).expect("a track")) * frame;
        for nth in 0..each {
            let at = f64::from(u32::try_from(nth).expect("a number")) * 0.0625;
            let add = Command::ArrangeAdd {
                track: own,
                scene: 1.into(),
                start: SongPosition::Beats(late + at),
                length: Some(0.0625),
            };
            run(&mut song, &[add]);
        }
    }
    song
}

/// ブロックの仕事は、その中の境の数で決まる。曲の長さ (配置の数) にはよらない。
#[test]
fn the_work_of_a_block_does_not_grow_with_the_song() {
    let work = |each: usize| {
        let mut own = offline(&staggered(16, each));
        let mut out = [0.0f32; 256];
        let blocks = 0..40;
        blocks
            .map(|_| {
                own.fill(&mut out);
                own.engine().work()
            })
            .collect::<Vec<_>>()
    };
    let (short, long) = (work(8), work(120));
    // 8 個 × 750 フレームのうち、どちらの曲も続いているところ。
    assert_eq!(short, long);
    // 750 フレームごとに、16 本が 1 フレームずつずれて替わる: 1 本につき、境 1 つで 1 回。
    let crossed: u64 = short.iter().map(|own| own.placements).sum();
    assert_eq!(crossed, 16 * 7);
    assert!(short.iter().any(|own| own.placements == 16));
    // 入り直しで読むノートは、クリップの長さにはよらない上限の中 (`ClipPlan::under_way`)。
    let bound = |own: &aoto_engine::Work| {
        (own.placements + 16) * 34 * 2 * 5 + own.events + (own.placements + 32) * 60
    };
    assert!(short.iter().all(|own| own.index_reads <= bound(own)));
}

/// 声が続くのは、分けただけの配置どうしだけ: 別に置いたもの、離れたもの、位相の違うもの、長さや音の設定の違うものは、入り直す。
#[test]
fn only_the_untouched_parts_of_a_split_go_on() {
    let (track, first, second) = (1.into(), 1.into(), 2.into());
    let beats = SongPosition::Beats;
    let named = |name: &str| name.to_owned();
    let mut plain = Session::default();
    let add = |start: f64, length: f64| Command::ArrangeAdd {
        track,
        scene: 1.into(),
        start: beats(start),
        length: Some(length),
    };
    let trim = |placement, start: f64, end: f64| Command::ArrangeTrim {
        track,
        placement,
        start: beats(start),
        end: beats(end),
    };
    let cut = |placement, at: f64| Command::ArrangeSplit {
        track,
        placement,
        at: beats(at),
    };
    run(
        &mut plain,
        &[
            Command::TrackAdd { name: named("T") },
            Command::SceneAdd { name: named("A") },
            Command::ClipSet {
                track,
                scene: 1.into(),
                name: named("C"),
            },
            Command::ClipSetLength {
                track,
                scene: 1.into(),
                beats: 8.0,
            },
            Command::NoteAdd {
                track,
                scene: 1.into(),
                pitch: 50,
                start: 0.0,
                length: 8.0,
                velocity: 100,
            },
        ],
    );
    // 拍 `at` のすぐあとに伸びている声が、曲の何番めの配置のものか。
    let held = |song: &Session, at: f64| {
        let mut own = offline(song);
        own.fill(&mut vec![0.0f32; (frames_of(song, SR, at) + 10) * 2]);
        let all: Vec<_> = own.engine().held().map(|own| own.1).collect();
        assert!(all.len() <= 1, "{all:?}");
        let row = &song.project().tracks[0].song;
        all.first().map(|id| {
            row.iter()
                .position(|own| own.clip.id == *id)
                .expect("placed")
        })
    };
    let with = |commands: &[Command]| {
        let mut song = plain.clone();
        run(&mut song, commands);
        song
    };
    let split = with(&[add(0.0, 8.0), cut(first, 4.0)]);
    assert_eq!(held(&split, 4.0), Some(0));

    // 頭がそろっていても、別に置いたもの (株がないものどうしと、株の違うものどうし)。
    let apart = with(&[add(0.0, 8.0), trim(first, 4.0, 8.0), add(0.0, 4.0)]);
    assert_eq!(held(&apart, 4.0), Some(1));
    let mut stems = apart.clone();
    run(&mut stems, &[cut(second, 6.0), cut(first, 2.0)]);
    assert_eq!(held(&stems, 3.0), Some(0));
    assert_eq!(held(&stems, 4.0), Some(2));
    // すき間があるもの。
    let mut gap = split.clone();
    run(&mut gap, &[trim(second, 5.0, 8.0)]);
    assert_eq!((held(&gap, 4.0), held(&gap, 5.0)), (None, Some(1)));
    // 接しているが、位相がずれたもの。
    let mut moved = split.clone();
    let closer = Command::ArrangeMove {
        track,
        placement: second,
        start: beats(3.0),
        to_track: None,
    };
    run(&mut moved, &[trim(first, 0.0, 3.0), closer]);
    assert_eq!(held(&moved, 3.0), Some(1));
    // 長さの違うもの。
    let right = |song: &Session| song.project().tracks[0].song[1].clip.id;
    let mut longer = split.clone();
    let scene = right(&split).into();
    run(
        &mut longer,
        &[Command::ClipSetLength {
            track,
            scene,
            beats: 9.0,
        }],
    );
    assert_eq!(held(&longer, 4.0), Some(1));

    // 音のクリップは、値が 1 つ違えば別のもの。
    let mut tried = 0;
    for (name, mut song) in materials() {
        let audio = |own: &Clip| matches!(own.content, aoto_core::ClipContent::Audio(_));
        place(&mut song, 0.0, 4.0);
        let tracks = song.project().tracks.iter();
        let found = tracks
            .clone()
            .position(|own| own.song.iter().any(|own| audio(&own.clip)));
        let Some(found) = found else { continue };
        let track = (found + 1).into();
        let cut = Command::ArrangeSplit {
            track,
            placement: first,
            at: beats(1.0),
        };
        run(&mut song, &[cut]);
        let frames = frames_of(&song, SR, 3.0);
        let before = play(&song, Play::Song, SR, frames, None);
        let quiet = Command::ClipSetSound {
            track,
            scene: song.project().tracks[found].song[1].clip.id.into(),
            param: aoto_core::ClipParam::GainDb,
            value: -40.0,
        };
        run(&mut song, &[quiet]);
        let after = play(&song, Play::Song, SR, frames, None);
        assert!(before != after, "{name}: 右の音量が効いていません");
        tried += 1;
    }
    assert!(tried > 0);
}

/// 終わりの拍がフレームの頭ちょうどなら、その 1 つ前のフレームまで鳴る。曲の長さは、終わりが半端なら、それを含むフレームまで。
#[test]
fn a_placement_lasts_to_the_frame_of_its_end() {
    let mut song = staggered(1, 1);
    // 240 BPM・48 kHz: 1 拍は 12,000 フレーム。
    let trim = |end: f64| Command::ArrangeTrim {
        track: 1.into(),
        placement: 1.into(),
        start: SongPosition::Beats(0.25),
        end: SongPosition::Beats(end),
    };
    run(&mut song, &[trim(0.5)]);
    let mut own = offline(&song);
    let mut held = |frames: usize| {
        own.fill(&mut vec![0.0f32; frames * 2]);
        own.engine().held().count()
    };
    assert_eq!([held(3_000), held(1)], [0, 8]);
    assert!(
        held(2_999) > 0,
        "終わりの 1 つ前のフレームで、もう離れています"
    );
    assert_eq!(held(1), 0);
    let frames = |song: &Session| aoto_engine::song_frames(song.project(), SR);
    assert_eq!(frames(&song), Some(6_000));
    run(&mut song, &[trim(0.500_01)]);
    assert_eq!(frames(&song), Some(6_001));
    assert_eq!(frames(&Session::demo()), None);
}

/// 起動の世代と、曲に入った回数が、たまたま同じ数でも、起動したクリップは曲の声を引き継がずに、頭から鳴る。
#[test]
fn a_launch_is_never_taken_for_the_placement_it_replaces() {
    let mut song = staggered(1, 1);
    let quantize = LaunchQuantize::Bar;
    let whole = Command::ArrangeTrim {
        track: 1.into(),
        placement: 1.into(),
        start: SongPosition::Beats(0.0),
        end: SongPosition::Beats(16.0),
    };
    let start = [
        whole,
        Command::LaunchSetQuantize { quantize },
        Command::TransportStart,
    ];
    run(&mut song, &start);
    let mut planner = Planner::new(SR);
    let mut plan = |song: &Session| {
        let (project, runtime) = (song.project(), song.runtime());
        planner
            .plan(Generation::FIRST, project, runtime)
            .expect("a plan")
    };
    let mut engine = Engine::playing(SR, Play::Song);
    // 240 BPM: 1 拍は 12,000 フレーム。
    engine.render(&plan(&song), &mut vec![0.0; 2 * 12_010]);
    let slot = song.project().tracks[0].clips[0]
        .as_ref()
        .expect("a clip")
        .id;
    let placed = song.project().tracks[0].song[0].clip.id;
    let clips = |engine: &Engine| {
        let mut all: Vec<_> = engine.held().map(|own| own.1).collect();
        all.dedup();
        all
    };
    assert_eq!(clips(&engine), [placed]);
    run(&mut song, &[Command::SceneLaunch { scene: 1.into() }]);
    assert_eq!(
        song.runtime().launch_of(song.project().tracks[0].id),
        Some(1)
    );
    let launched = plan(&song);
    engine.render(&launched, &mut vec![0.0; 2 * (48_000 - 12_010)]);
    assert_eq!(clips(&engine), []);
    engine.render(&launched, &mut [0.0; 2]);
    assert_eq!(clips(&engine), [slot]);
}
