//! 書き出しでは起きない (頭から順に進むので、境を越えたときにしか聞かない) ところまでの、[`Row::at`](super::Row) の決まり。

use aoto_core::{Beats, Command, Session, SongPosition};
use aoto_pcm::Samples;

use super::Play;
use crate::{Generation, RenderPlan};

#[test]
fn a_frame_belongs_to_the_placement_that_starts_before_its_end_and_ends_at_or_after_it() {
    let mut song = Session::demo();
    for start in [1.0, 2.0, 4.0] {
        let add = Command::ArrangeAdd {
            track: 1.into(),
            scene: 1.into(),
            start: SongPosition::Beats(start),
            length: Some(1.0),
        };
        song.dispatch(&add).expect("a placement");
    }
    let playing = (song.project(), song.runtime(), Play::Song);
    let plan = RenderPlan::playing(Generation::FIRST, playing, &Samples::NONE, 48_000);
    let row = &plan.tracks()[0].song;
    let tick = Beats::from_ticks(1).ticks();
    let near = |beat: u32, late: bool| {
        let ticks = Beats::whole(beat).ticks();
        row.at(Beats::from_ticks(if late { ticks + tick } else { ticks }))
    };
    let whole = |beat: u32| Some(Beats::whole(beat));
    // (次のフレームの頭の拍が、ちょうどその拍のとき, 1 tick 過ぎたとき)
    assert_eq!(
        (near(1, false), near(1, true)),
        ((None, whole(1)), (Some(0), whole(2)))
    );
    assert_eq!(
        (near(2, false), near(2, true)),
        ((Some(0), whole(2)), (Some(1), whole(3)))
    );
    assert_eq!(
        (near(3, false), near(3, true)),
        ((Some(1), whole(3)), (None, whole(4)))
    );
    assert_eq!(
        (near(5, false), near(5, true)),
        ((Some(2), whole(5)), (None, None))
    );
}
