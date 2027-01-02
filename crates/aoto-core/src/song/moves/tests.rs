use std::sync::LazyLock;

use proptest::prelude::*;

use super::*;
use crate::difference::tests::stage;
use crate::ids::{IdAllocator, Raw};
use crate::song::{clear, under};
use crate::{Command, Session};

/// 前の動かし方: いつも全部のトラックを見て、曲を組み直す。[`move_in_song`] は、結果も断る理由も、これと同じ。
fn one_by_one(
    project: &mut Project,
    moves: &[(ClipId, SongPlace, SongPlace)],
) -> Result<(), CommandError> {
    let bound: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, _, to)| (*id, *to)).collect();
    let from: HashMap<ClipId, SongPlace> = moves.iter().map(|(id, at, _)| (*id, *at)).collect();
    if bound.len() != moves.len() {
        return Err(broken("one placement moves twice at once".to_owned()));
    }
    let mut spans: BTreeMap<TrackId, Vec<Span>> = BTreeMap::new();
    let mut found = 0;
    for track in &project.tracks {
        for own in &track.song {
            let Some(to) = bound.get(&own.clip.id) else {
                continue;
            };
            if from.get(&own.clip.id) != Some(&own.place(track.id)) {
                return Err(broken(format!(
                    "placement {} is not where it was recorded",
                    own.clip.id
                )));
            }
            found += 1;
            let there = project.track_of(to.track_id);
            let there =
                there.ok_or_else(|| broken(format!("there is no track {}", to.track_id)))?;
            to.check_times()?;
            let checked = own
                .check_on(there)
                .and_then(|()| own.check_fades(to.fades()));
            checked.map_err(|problem| broken(format!("track {}: {problem}", to.track_id)))?;
            let on = spans.entry(to.track_id).or_default();
            on.push((to.start, to.end));
        }
    }
    if found != moves.len() {
        return Err(broken("a placement that moves is not there".to_owned()));
    }
    for (track_id, mut spans) in spans {
        let stay = project.track_of(track_id).into_iter();
        let stay = stay.flat_map(|track| &track.song);
        let stay = stay.filter(|own| !bound.contains_key(&own.clip.id));
        spans.extend(stay.map(|own| (own.start, own.end)));
        spans.sort_unstable();
        check_spans(spans.into_iter())
            .map_err(|(number, problem)| broken(format!("placement {number}: {problem}")))?;
    }
    let mut out: BTreeMap<TrackId, Vec<Placement>> = BTreeMap::new();
    for track in &mut project.tracks {
        if !track
            .song
            .iter()
            .any(|own| bound.contains_key(&own.clip.id))
        {
            continue;
        }
        for own in std::mem::take(&mut track.song) {
            match bound.get(&own.clip.id) {
                None => track.song.push(own),
                Some(to) => out.entry(to.track_id).or_default().push(Placement {
                    start: to.start,
                    end: to.end,
                    offset: to.offset,
                    fade_in: to.fade_in,
                    fade_out: to.fade_out,
                    ..own
                }),
            }
        }
    }
    for track in &mut project.tracks {
        if let Some(new) = out.remove(&track.id) {
            track.song.extend(new);
            track.song.sort_by_key(|own| own.start);
        }
    }
    Ok(())
}

/// 曲 3 本 (楽器・楽器・オーディオ) の、配置ごとの前のすき間と長さ (拍)。
type Songs = Vec<Vec<(u32, u32)>>;

/// 動かし方の種: どれを・どう・どれだけ。
type Seed = (prop::sample::Index, u8, (i64, i64));

/// 曲の並びだけを `songs` にした文書。クリップの中身は、舞台のもの。
fn document(songs: &Songs) -> Project {
    static STAGE: LazyLock<Project> = LazyLock::new(|| stage().project().clone());
    let mut project = STAGE.clone();
    let mut ids = 1_000_000..;
    for (track, spans) in project.tracks.iter_mut().zip(songs) {
        let model = track.song.first().expect("a placement to copy").clone();
        let mut at = Beats::ZERO;
        track.song.clear();
        for (gap, length) in spans {
            let mut own = model.clone();
            own.clip.id = ClipId::from_raw(ids.next().expect("an id"));
            own.start = at.saturating_add(Beats::whole(*gap));
            own.end = own.start.saturating_add(Beats::whole(*length));
            at = own.end;
            track.song.push(own);
        }
    }
    project
}

fn by(at: Beats, beats: i64) -> Beats {
    let ticks = Beats::whole(1).ticks().cast_signed() * beats;
    Beats::from_ticks(at.ticks().saturating_add_signed(ticks))
}

/// `project` の中の動き。`all` があれば、その前に、全部をその拍だけずらす。
fn moves(project: &Project, all: Option<i64>, seeds: &[Seed]) -> Vec<Move> {
    let tracks = || project.tracks.iter().take(3);
    let placed: Vec<Move> = tracks()
        .flat_map(|track| {
            let places = track
                .song
                .iter()
                .map(|own| (own.clip.id, own.place(track.id)));
            places.map(|(id, at)| (id, at, at))
        })
        .collect();
    let mut moves = Vec::new();
    if let Some(beats) = all {
        moves.extend(placed.iter().map(|(id, from, _)| {
            let (start, end) = (by(from.start, beats), by(from.end, beats));
            (
                *id,
                *from,
                SongPlace {
                    start,
                    end,
                    ..*from
                },
            )
        }));
    }
    if placed.is_empty() {
        return moves;
    }
    for (pick, kind, (a, b)) in seeds {
        let (mut id, mut from, _) = *pick.get(&placed);
        let mut to = from;
        match kind {
            0..=5 => (to.start, to.end) = (by(from.start, *a), by(from.end, *a)),
            6..=11 => (to.start, to.end) = (by(from.start, *a), by(from.end, *b)),
            12 | 13 => to.offset = by(from.offset, *a),
            14 | 15 => to.fade_in = by(from.fade_in, *a),
            16 | 17 => {
                let other = tracks().cycle().skip(3).zip(-3..).find(|(_, at)| at == a);
                to.track_id = other.expect("a track").0.id;
                (to.start, to.end) = (by(from.start, *b), by(from.end, *b));
            }
            18 => from.start = by(from.start, *a),
            19 => from.track_id = TrackId::from_raw(9_999),
            20 => to.track_id = TrackId::from_raw(9_999),
            _ => id = ClipId::from_raw(9_999),
        }
        moves.push((id, from, to));
    }
    moves
}

fn looked_by(project: &mut Project, moves: &[Move]) -> usize {
    LOOKED.with(|looked| looked.set(0));
    move_in_song(project, moves).expect("a move that fits");
    LOOKED.with(std::cell::Cell::get)
}

proptest! {
    #![proptest_config(aoto_cases::usual(2_000))]

    /// 近道も、関わるトラックだけを見る道も、全部を組み直すのと同じ曲になり、同じ理由で断る。断れば、何も変わらない。
    #[test]
    fn a_move_is_the_whole_rebuilding(
        songs in prop::collection::vec(prop::collection::vec((0_u32..3, 1_u32..4), 1..6), 3),
        all in prop::option::weighted(0.2, -1_i64..3),
        seeds in prop::collection::vec((any::<prop::sample::Index>(), 0_u8..22, (-3_i64..4, -3_i64..4)), 0..4),
    ) {
        let before = document(&songs);
        let moves = moves(&before, all, &seeds);
        let (mut own, mut reference) = (before.clone(), before.clone());
        let done = move_in_song(&mut own, &moves);
        let expected = one_by_one(&mut reference, &moves);
        prop_assert_eq!(&done, &expected);
        prop_assert_eq!(&own, &reference);
        if done.is_err() {
            prop_assert_eq!(&own, &before);
        }
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(2_000))]

    /// 空けるところに掛かりうるものだけを見ても、曲を全部見るのと同じものが切れ、同じ ID が振られる。
    #[test]
    fn what_is_under_the_holes_is_all_that_is_cut(
        songs in prop::collection::vec(prop::collection::vec((0_u32..3, 1_u32..4), 0..8), 3),
        holes in prop::collection::vec((0_u32..6, 1_u32..8), 1..3),
    ) {
        let project = document(&songs);
        let mut at = 0;
        let holes: Vec<Span> = holes.iter().map(|(gap, length)| {
            let start = at + gap;
            at = start + length;
            // 拍の途中からも始める。
            (by(Beats::from_ticks(1), i64::from(start)), Beats::whole(at))
        }).collect();
        for track in project.tracks.iter().take(3) {
            let (mut ids, mut all_ids) = (IdAllocator::after(Some(2_000_000)), IdAllocator::after(Some(2_000_000)));
            let own = clear(under(&track.song, &holes), &holes, &mut ids).expect("cut");
            let all = clear(&track.song, &holes, &mut all_ids).expect("cut");
            prop_assert_eq!((own.removed, own.added), (all.removed, all.added));
            prop_assert_eq!(ids.next(), all_ids.next());
        }
    }
}

/// 依頼 1 つの、考えるところから当てるところまで。取り消しも。
#[test]
fn a_command_that_trims_looks_at_few_placements_of_a_long_song() {
    let mut session = Session::default();
    let text = |own: &str| own.to_owned();
    let mut all = vec![
        Command::SceneAdd { name: text("S") },
        Command::TrackAdd { name: text("A") },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: text("c"),
        },
    ];
    all.extend((0..1_024_u32).map(|number| Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: (f64::from(number) * 4.0).into(),
        length: Some(4.0),
    }));
    session.transact(&all, None, None).expect("a long song");
    // 左へ延ばす: 前の隣が切られる。
    let longer = Command::ArrangeTrim {
        track: 1.into(),
        placement: 501.into(),
        start: 1_998.0.into(),
        end: 2_003.0.into(),
    };
    let shorter = Command::ArrangeTrim {
        track: 1.into(),
        placement: 101.into(),
        start: 400.0.into(),
        end: 403.0.into(),
    };
    for command in [shorter, Command::Undo, Command::Redo, longer] {
        LOOKED.with(|looked| looked.set(0));
        session.dispatch(&command).expect("a trim");
        let looked = LOOKED.with(std::cell::Cell::get);
        assert!(
            (1..=45).contains(&looked),
            "{command:?}: {looked} placements looked at"
        );
    }
}

/// 端を切る・少しずらすとき、見る配置の数は、曲の長さによらない (探すのに、長さの対数だけ)。
#[test]
fn a_trim_looks_at_its_neighbours_only() {
    let mut project = document(&vec![vec![(1, 2); 1_024]; 3]);
    let track = project.tracks[0].id;
    for at in [0, 500, 1_023] {
        let own = &project.tracks[0].song[at];
        let (id, from) = (own.clip.id, own.place(track));
        let shorter = SongPlace {
            end: by(from.end, -1),
            ..from
        };
        let later = SongPlace {
            start: by(from.start, 1),
            ..from
        };
        for to in [shorter, later] {
            let looked = looked_by(&mut project, &[(id, from, to)]);
            assert!(looked <= 15, "{looked} placements looked at for one trim");
            looked_by(&mut project, &[(id, to, from)]);
        }
    }
}

/// 隣を越えるときは曲を組み直すが、関わらないトラックは見ない。
#[test]
fn a_move_past_a_neighbour_looks_at_its_own_track_only() {
    let mut project = document(&vec![
        vec![(3, 1); 8],
        vec![(1, 2); 1_024],
        vec![(1, 2); 1_024],
    ]);
    let own = &project.tracks[0].song[0];
    let (id, from) = (own.clip.id, own.place(project.tracks[0].id));
    let (start, end) = (by(from.start, 5), by(from.end, 5));
    let looked = looked_by(
        &mut project,
        &[(id, from, SongPlace { start, end, ..from })],
    );
    assert!(looked <= 20, "{looked} placements looked at");
    assert_eq!(project.tracks[0].song[1].clip.id, id);
}
