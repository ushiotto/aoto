//! 音声ファイルから作った表 (`own`) を鳴らすこと: 届くまでは無音で、鳴っているノートは、取り替えても始まったときの表のまま。
//!
//! 折り返しは `src/voices/wavetable.rs` のテストが、確保をしないことは `tests/realtime.rs` が確かめる。

#![cfg(test)]

mod sampler_support;
mod table_support;

use aoto_core::{Command, ParamId, WaveTable};
use aoto_engine::Engine;
use aoto_pcm::Pcm;
use sampler_support::{sound, Studio, LAUNCH, SR};
use table_support::{add_table, put_table};

/// 1 周期ずつ、`width` 番めの点に段差のある波。
fn pulses(widths: &[usize]) -> Pcm {
    let cycle = |width: usize| (0..2_048).map(move |at| if at < width { 0.75 } else { -0.75 });
    sound(
        SR,
        &[widths.iter().flat_map(|width| cycle(*width)).collect()],
    )
}

fn choose(asset: usize) -> Command {
    Command::TrackSetTable {
        track: 1.into(),
        asset: asset.into(),
    }
}

/// 2 拍 (1 秒) のノート 1 つ。
fn studio() -> Studio {
    let mut studio = Studio::new(4.0, &[(45, 0.0, 2.0, 100)]);
    studio.run(&[LAUNCH]);
    studio
}

/// `blocks` に区切って書き出す。
fn render(engine: &mut Engine, studio: &Studio, blocks: &[usize]) -> Vec<f32> {
    let plan = studio.plan();
    let mut heard = Vec::new();
    for frames in blocks {
        let mut out = vec![0.0; frames * 2];
        engine.render(&plan, &mut out);
        heard.extend(out);
    }
    heard
}

fn peak(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |peak, own| peak.max(own.abs()))
}

fn steepest(sound: &[f32]) -> f32 {
    let steps = sound.iter().zip(&sound[2..]).map(|(a, b)| (a - b).abs());
    steps.fold(0.0, f32::max)
}

/// 表が届くまでは無音 (ほかの表で代わりにはしない)。始まったノートは、届いても鳴らず、次のノートから鳴る。音として置いてあるだけでも鳴らない。
#[test]
fn it_is_silent_until_its_table_is_there() {
    // サンプラーで鳴っていた音を、そのまま表に選ぶ。
    let pcm = pulses(&[300]);
    let mut own = Studio::playing(pulses(&[300]), 4.0, &[(45, 0.0, 2.0, 100)]);
    assert!(peak(&render(&mut Engine::new(SR), &own, &[1_000])) > 0.05);
    let content = own.session.project().assets[0].source.content;
    own.run(&[choose(1)]);
    let mut engine = Engine::new(SR);
    assert_eq!(peak(&render(&mut engine, &own, &[4_800])), 0.0);
    put_table(&mut own, content, &pcm);
    assert_eq!(peak(&render(&mut engine, &own, &[4_800])), 0.0);
    assert!(peak(&render(&mut Engine::new(SR), &own, &[4_800])) > 0.05);
    // 外せば、また無音。
    own.run(&[Command::TrackClearTable { track: 1.into() }]);
    assert_eq!(peak(&render(&mut Engine::new(SR), &own, &[4_800])), 0.0);
}

/// 並んだ波形のあいだを、位置のつまみが動く。端は、最初と最後の波形。
#[test]
fn the_position_goes_through_the_cycles_of_the_file() {
    let at = |widths: &[usize], position: f32| {
        let mut own = studio();
        let asset = add_table(&mut own, &pulses(widths));
        own.run(&[choose(asset)]);
        own.set(ParamId::WtPosition, position);
        render(&mut Engine::new(SR), &own, &[9_600])
    };
    let (narrow, wide) = (at(&[200], 0.0), at(&[1_024], 0.0));
    let far = |a: &[f32], b: &[f32]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    };
    assert!(far(&narrow, &wide) > 0.05);
    assert_eq!(at(&[200, 1_024], 0.0), narrow);
    assert!(far(&at(&[200, 1_024], 1.0), &wide) < 1e-6);
    let half: Vec<f32> = narrow
        .iter()
        .zip(&wide)
        .map(|(a, b)| (a + b) / 2.0)
        .collect();
    assert!(far(&at(&[200, 1_024], 0.5), &half) < 1e-5);
}

/// 鳴っているあいだにする編集。
type Edit = fn(&mut Studio);

/// 鳴っているあいだに、別のファイルにしても、aoto の表にしても、外しても、アセットごと消しても、置き場が片づけても、鳴っているノートは
/// 始まったときの表のまま、つなぎめなく続く。どこで区切って書き出しても同じ。
#[test]
fn a_replaced_table_stays_under_the_notes_that_hold_it() {
    let mut first = studio();
    let asset = add_table(&mut first, &pulses(&[300, 900]));
    first.run(&[choose(asset)]);
    first.set(ParamId::WtPosition, 0.3);
    let still = render(&mut Engine::new(SR), &first, &[24_000]);
    assert!(peak(&still) > 0.05);
    let edits: [(&str, Edit); 4] = [
        ("another file", |own| {
            let other = add_table(own, &pulses(&[1_500]));
            own.run(&[choose(other)]);
        }),
        ("a table of aoto", |own| {
            own.set(ParamId::WtTable, WaveTable::Comb);
        }),
        ("cleared", |own| {
            own.run(&[Command::TrackClearTable { track: 1.into() }]);
        }),
        ("removed", |own| {
            own.run(&[
                Command::TrackClearTable { track: 1.into() },
                Command::AssetRemove { asset: 1.into() },
            ]);
        }),
    ];
    for (name, edit) in edits {
        for cuts in [
            vec![14_400],
            vec![1; 14_400],
            [vec![37; 389], vec![7]].concat(),
        ] {
            let mut own = studio();
            let asset = add_table(&mut own, &pulses(&[300, 900]));
            own.run(&[choose(asset)]);
            own.set(ParamId::WtPosition, 0.3);
            let mut engine = Engine::new(SR);
            let mut heard = render(&mut engine, &own, &[9_600]);
            edit(&mut own);
            // 前の計画はもうない。持っているのは、発音だけ。
            own.shelf.trim(0);
            heard.extend(render(&mut engine, &own, &cuts));
            assert_eq!(heard, still, "{name}, {} blocks", cuts.len());
            assert_eq!(engine.census().started, 1, "{name}");
        }
    }
}

/// 弾き直すと、新しい表で鳴る。鳴っている音に、段差は加わらない: いちばん急なところは、取り替えないときの、どちらかの表のもの。
#[test]
fn the_next_note_plays_the_new_table_without_a_click() {
    let build = |widths: &[usize]| {
        // 重なるノート: 前の音の余韻のあいだに、次が始まる。
        let mut own = Studio::new(4.0, &[(45, 0.0, 0.5, 100), (45, 0.5, 0.5, 100)]);
        own.run(&[LAUNCH]);
        let asset = add_table(&mut own, &pulses(widths));
        own.run(&[choose(asset)]);
        own
    };
    let whole = |widths: &[usize]| render(&mut Engine::new(SR), &build(widths), &[24_000]);
    let (old, new) = (whole(&[300]), whole(&[1_000]));
    let mut own = build(&[300]);
    let mut engine = Engine::new(SR);
    let mut heard = render(&mut engine, &own, &[6_000]);
    let other = add_table(&mut own, &pulses(&[1_000]));
    own.run(&[choose(other)]);
    heard.extend(render(&mut engine, &own, &[18_000]));
    // ノートは 0.25 秒ずつ。離した音は 10 ms で消える。
    assert_eq!(heard[..24_000], old[..24_000]);
    assert_eq!(heard[2 * 12_600..], new[2 * 12_600..]);
    assert!(steepest(&heard) <= steepest(&old).max(steepest(&new)) * 1.01);
}
