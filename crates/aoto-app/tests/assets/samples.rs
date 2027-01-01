//! サンプラーの音の読み込みを、アプリの入口から。読み込みは、テストが手で進める ([`Desk::finish`])。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};

use aoto_app::{App, Document, Load, SAMPLE_BUDGET_BYTES};
use aoto_core::{AssetId, AssetSource, Command, Identity, Session};
use aoto_file::Identify;
use aoto_ipc::{
    ExportFormat, ExportOrder, ExportTail, ExportWhat, OutlinePart, Request, SampleStatus, View,
    MAX_OUTLINE_POINTS,
};
use proptest::prelude::*;

use crate::studio::*;

mod streamed;
mod tables;
mod tempos;

/// 音を読むアプリと、頼まれた読み込み。
struct Desk {
    app: App,
    loads: Receiver<Load>,
    published: Receiver<Document>,
    files: Dying,
    workspace: Workspace,
}

const NAMES: [&str; 3] = ["kick.wav", "hat.wav", "snare.wav"];

impl Desk {
    fn on(workspace: Workspace) -> Self {
        Self::within(workspace, SAMPLE_BUDGET_BYTES)
    }

    /// 要る音の上限が `budget` バイトのアプリ。
    fn within(workspace: Workspace, budget: u64) -> Self {
        let (loads, received) = channel();
        let (publish, published) = channel();
        let publish = move |document: &Document| {
            let _ = publish.send(document.clone());
        };
        let files = Dying::healthy();
        let recovery = workspace.at("recovery");
        let app = App::with_recovery_on(Session::default(), &recovery, files.clone(), publish)
            .with_loader(loads, budget);
        Self {
            app,
            loads: received,
            published,
            files,
            workspace,
        }
    }

    /// トラックを `tracks` 本と、3 つの音声ファイルを持つ、保存したプロジェクト。
    fn with_song(name: &str, tracks: usize) -> Self {
        Self::with_song_within(name, tracks, SAMPLE_BUDGET_BYTES)
    }

    fn with_song_within(name: &str, tracks: usize, budget: u64) -> Self {
        let mut desk = Self::within(Workspace::new(name), budget);
        desk.run(&save(Some(desk.workspace.at("songs/one.aoto"))));
        for name in NAMES {
            desk.run(&import(desk.workspace.at(name)));
        }
        for _ in 0..tracks {
            desk.edit(Command::TrackAdd {
                name: "T".to_owned(),
            });
        }
        desk.run(&save(None));
        desk
    }

    fn run(&mut self, request: &Request) -> View {
        run(&mut self.app, request)
    }

    fn edit(&mut self, command: Command) -> View {
        self.run(&dispatch(command))
    }

    fn choose(&mut self, track: usize, asset: usize) -> View {
        self.edit(Command::TrackSetSample {
            track: track.into(),
            asset: asset.into(),
        })
    }

    /// 頼まれている読み込み。読めなかった音のファイルを見るだけのものは、済ませて、その先を見る。
    fn next(&mut self) -> Option<Load> {
        for _ in 0..100 {
            let load = self.loads.try_recv().ok()?;
            if !load.only_looks() {
                return Some(load);
            }
            self.app.loaded(load.run());
        }
        panic!("the looks never end: each one starts the next");
    }

    /// 頼まれている読み込みを 1 つ終わらせる。
    fn finish(&mut self) -> View {
        let load = self.next().expect("a load was asked for");
        self.app.loaded(load.run());
        self.app.view()
    }

    /// 頼まれている読み込みがなくなるまで進める。
    fn settle(&mut self) -> View {
        each_load(&self.loads, |load| {
            self.app.loaded(load.run());
        });
        self.app.view()
    }

    fn is_idle(&mut self) -> bool {
        self.next().is_none()
    }

    /// 前に尋ねてから、鳴らす側に渡った文書。
    fn heard(&self) -> Vec<Document> {
        self.published.try_iter().collect()
    }

    fn stored(&self, name: &str) -> PathBuf {
        let bytes = std::fs::read(self.workspace.at(name)).expect("read");
        let file = aoto_core::asset_file_name(&Identity::of(&bytes));
        self.workspace.at("songs/one.aoto.assets").join(file)
    }

    fn content(&self, name: &str) -> Identity {
        Identity::of(&std::fs::read(self.workspace.at(name)).expect("read"))
    }

    /// 文書が持っている音の、最初の値 (その音声ファイルのものか)。
    fn first(&self, name: &str) -> Option<f32> {
        first_of(self.app.document(), self.content(name))
    }
}

/// `document` が持っている、中身が `content` の音の、最初の値。
fn first_of(document: &Document, content: Identity) -> Option<f32> {
    let assets = &document.session().project().assets;
    let mut same = assets.iter().filter(|it| it.source.content == content);
    let sound = same.find_map(|asset| document.samples().get(&asset.source))?;
    Some(sound.frame(0)[0])
}

fn status(view: &View) -> Vec<SampleStatus> {
    view.samples.iter().map(|sample| sample.state).collect()
}

/// `wav(seed)` の、どのサンプルの値でもあるもの。
fn value(seed: u8) -> f32 {
    f32::from(i16::from_le_bytes([seed, seed])) / 32_768.0
}

#[test]
fn choosing_a_sample_loads_it_outside_the_app_and_then_plays_it() {
    let mut desk = Desk::with_song("choose", 1);
    assert!(desk.is_idle(), "使っていない音は読まない");
    assert_eq!(desk.app.view().samples, [] as [aoto_ipc::SampleState; 0]);
    desk.heard();
    let chosen = desk.choose(1, 1);
    assert_eq!(status(&chosen), [SampleStatus::Loading]);
    let heard = desk.heard();
    assert_eq!(heard.len(), 1, "読み終わるのを待たずに渡す");
    assert!(first_of(&heard[0], desk.content("kick.wav")).is_none());
    let before = desk.app.document().clone();
    let loaded = desk.finish();
    assert_eq!(status(&loaded), [SampleStatus::Ready]);
    assert_eq!(loaded.samples[0].asset, loaded.project.assets[0].id);
    assert_eq!(loaded.samples[0].bytes, aoto_pcm::resident_bytes(50, 1));
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
    // 画面には新しい表示だが、文書は何も変わっていない。
    assert!(loaded.sequence > chosen.sequence);
    let after = desk.app.document();
    assert_eq!(after.session(), before.session());
    assert_eq!(after.dirty(), before.dirty());
    let heard = desk.heard();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].samples(), after.samples());
    // 同じ音を、別のトラックでも。もう読まない。
    desk.edit(Command::TrackAdd {
        name: "U".to_owned(),
    });
    assert_eq!(status(&desk.choose(2, 1)), [SampleStatus::Ready]);
    assert!(desk.is_idle());
}

/// オーディオトラック 1 つと、シーン 2 つ。
fn loops() -> [Command; 3] {
    let name = || "L".to_owned();
    [
        Command::AudioTrackAdd { name: name() },
        Command::SceneAdd { name: name() },
        Command::SceneAdd { name: name() },
    ]
}

fn place(track: usize, scene: usize, asset: usize) -> Command {
    Command::ClipSetAudio {
        track: track.into(),
        scene: scene.into(),
        asset: asset.into(),
        name: None,
    }
}

/// 曲に置いたクリップの音も読む。ただし、上限は、スロットの音が先に使う: 前のトラックの曲が使う音でも、後ろのトラックのスロットの音を
/// 押し出さず、少しずつ読まれる。同じ音なら、1 度だけ。
#[test]
fn the_song_never_pushes_the_sound_of_a_slot_out_of_the_budget() {
    let budget = 2 * aoto_pcm::resident_bytes(50, 1);
    let mut desk = Desk::with_song_within("song", 0, budget);
    for command in loops() {
        desk.edit(command);
    }
    desk.edit(place(1, 1, 1));
    desk.edit(Command::ArrangeAdd {
        track: 1.into(),
        scene: 1.into(),
        start: 0.0.into(),
        length: None,
    });
    desk.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    let (ready, long) = (SampleStatus::Ready, SampleStatus::Streamed);
    assert_eq!(status(&desk.settle()), [ready], "曲だけが使う音も読む");
    desk.edit(place(1, 2, 2));
    desk.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    desk.choose(2, 3);
    let view = desk.settle();
    let states = view.samples.iter().map(|own| (own.asset, own.state));
    let of = |index: usize| view.project.assets[index].id;
    let mut found: Vec<_> = states.collect();
    found.sort_by_key(|(id, _)| *id);
    assert_eq!(found, [(of(0), long), (of(1), ready), (of(2), ready)]);
    let folder = view.asset_folder.as_deref().map(std::path::Path::new);
    let offline = aoto_app::gather(&view.project, folder, budget);
    // 書き出しも、同じ分け方。
    let states: Vec<_> = offline.states().iter().map(|own| own.state).collect();
    assert_eq!(states, [long, ready, ready]);
}

/// オーディオクリップの音も、置いたときに読む (起動するまで待たない)。1 つの音は、いくつのクリップが使っても 1 度だけ読み、
/// 最後のクリップが消えたら、使っている音ではなくなる。上限は、トラックの順、その中はシーンの順に使う。
#[test]
fn a_clip_loads_its_sound_as_a_sampler_does() {
    let budget = 2 * aoto_pcm::resident_bytes(50, 1);
    let mut desk = Desk::with_song_within("clips", 0, budget);
    for command in loops() {
        desk.edit(command);
    }
    assert_eq!(status(&desk.edit(place(1, 2, 1))), [SampleStatus::Loading]);
    assert_eq!(status(&desk.finish()), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
    desk.edit(place(1, 1, 1));
    assert!(desk.is_idle(), "もう読んである");
    let cleared = desk.edit(Command::ClipClear {
        track: 1.into(),
        scene: 2.into(),
    });
    assert_eq!(status(&cleared), [SampleStatus::Ready], "もう 1 つが使う");

    // 上限は 2 つ。まるごと要るサンプラーの音が先で、入らないクリップの音は、少しずつ読む。
    desk.edit(place(1, 2, 2));
    desk.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    desk.choose(2, 3);
    let states = status(&desk.settle());
    let (ready, long) = (SampleStatus::Ready, SampleStatus::Streamed);
    assert_eq!(states, [ready, long, ready]);
    // 書き出しも、同じ分け方。
    let view = desk.app.view();
    let folder = view.asset_folder.as_deref().map(std::path::Path::new);
    let offline = aoto_app::gather(&view.project, folder, budget);
    let states: Vec<_> = offline.states().iter().map(|own| own.state).collect();
    assert_eq!(states, [ready, long, ready]);

    desk.edit(Command::ClipClear {
        track: 1.into(),
        scene: 1.into(),
    });
    desk.heard();
    let settled = desk.settle();
    assert_eq!(settled.samples.len(), 2);
    assert_eq!(status(&settled), [ready, ready], "空いたので入る");
}

/// ドラムのパッドの音も、使う音: 読み込み、絵を返す。ミュートしたパッドのものも読む (外せば、すぐ鳴る)。別の音源を選んで隠れているあいだは、使わない。
#[test]
fn a_pad_loads_its_sound_as_a_sampler_does() {
    let mut desk = Desk::with_song("pads", 1);
    let pad = |note, asset: usize| Command::PadAdd {
        track: 1.into(),
        note,
        asset: Some(asset.into()),
        low: None,
        high: None,
        name: None,
    };
    assert_eq!(status(&desk.edit(pad(36, 1))), [SampleStatus::Loading]);
    desk.edit(Command::DeviceSetParam {
        track: 1.into(),
        device: aoto_core::ParamHome::Pad { pad: 1.into() },
        param: aoto_core::ParamId::PadMute,
        value: aoto_core::BandSwitch::Enabled.into(),
    });
    desk.edit(pad(38, 2));
    let ready = SampleStatus::Ready;
    assert_eq!(status(&desk.settle()), [ready, ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
    let outline = Request::SampleOutline {
        asset: 1.into(),
        part: None,
    };
    assert!(desk.run(&outline).sample_outline.is_some());
    let saw = Command::tune(
        1,
        aoto_core::ParamId::Instrument,
        aoto_core::Instrument::Saw,
    );
    assert_eq!(status(&desk.edit(saw)), []);
    assert_eq!(status(&desk.edit(Command::Undo)), [ready, ready]);
}

/// 波形の絵は、読み込んだ音のものだけ。中身が替われば、前の絵を返さない。何も変えず、音も渡し直さない。
#[test]
fn an_outline_is_of_the_sound_that_is_loaded_now() {
    let mut desk = Desk::with_song("outline", 1);
    let outline = |asset: AssetId| Request::SampleOutline {
        asset: asset.into(),
        part: None,
    };
    let asset = desk.app.view().project.assets[0].id;
    let refused = |desk: &mut Desk, why: &str| {
        let error = desk.app.execute(&outline(asset)).expect_err(why);
        assert!(error.to_string().contains("not loaded"), "{why}: {error}");
    };
    refused(&mut desk, "どのサンプラーも使っていない");
    desk.choose(1, 1);
    refused(&mut desk, "まだ読んでいる");
    let loaded = desk.finish();
    assert!(loaded.sample_outline.is_none(), "頼んだ答えにだけ付く");
    desk.heard();
    let before = desk.app.document().clone();
    let view = desk.run(&outline(asset));
    let of = |seed: u8| {
        let unit = value(seed) * 1_000.0;
        #[expect(clippy::cast_possible_truncation, reason = "小さい値")]
        let point = [unit.floor() as i16, unit.ceil() as i16];
        vec![point; 50]
    };
    let answered = view.sample_outline.expect("outline");
    assert_eq!(answered.asset, asset);
    assert_eq!(answered.content, desk.content("kick.wav"));
    assert_eq!(answered.points, of(1));
    // 無音から急に鳴り出す頭が 1 つ。エンジンが見つけたものと同じ。
    assert_eq!((answered.onsets, answered.onsets_left_out), (vec![0], 0));
    assert_eq!(view.sequence, loaded.sequence);
    assert_eq!(*desk.app.document(), before);
    assert_eq!(desk.heard(), [] as [aoto_app::Document; 0]);

    desk.run(&locate(desk.workspace.at("snare.wav"), true));
    refused(&mut desk, "替えた中身は、まだ読んでいない");
    desk.settle();
    let answered = desk.run(&outline(asset)).sample_outline.expect("outline");
    assert_eq!(answered.content, desk.content("snare.wav"));
    assert_eq!(answered.points, of(3));
}

/// 範囲を決めた絵は、その範囲だけを名乗る。音の終わりを超えたぶんは捨て、描くものがなければ断る。
#[test]
fn a_part_of_a_sound_is_pictured_by_itself() {
    let mut desk = Desk::with_song("part", 1);
    desk.choose(1, 1);
    desk.settle();
    let mut part = |start: u64, end: u64, points: u16| {
        let part = Some(OutlinePart { start, end, points });
        let asset = 1.into();
        let answer = desk.app.execute(&Request::SampleOutline { asset, part });
        answer.map(|view| view.sample_outline.expect("outline"))
    };
    let whole = part(0, 50, 1_024).expect("whole");
    assert_eq!((whole.span.start, whole.span.end), (0, 50));
    assert_eq!((whole.points.len(), whole.onsets.len()), (50, 1));
    let half = part(25, 9_000, 5).expect("cut at the end");
    assert_eq!((half.span.start, half.span.end), (25, 50));
    assert_eq!((half.points.len(), half.onsets.len()), (5, 0));
    assert_eq!(half.points[0], whole.points[25]);
    for (start, end) in [(50, 60), (10, 10), (20, 10), (u64::MAX, u64::MAX)] {
        let error = part(start, end, 10).expect_err("nothing there").to_string();
        assert!(error.contains("50 frames"), "{error}");
    }
    for points in [0, MAX_OUTLINE_POINTS + 1] {
        let error = part(0, 50, points)
            .expect_err("too many or none")
            .to_string();
        assert!(error.contains("1 to 4096"), "{error}");
    }
    assert_eq!(
        part(0, 50, MAX_OUTLINE_POINTS)
            .expect("the most")
            .points
            .len(),
        50
    );
}

/// 断った絵の依頼は、文書も、版も、取り消せるものとやり直せるものも、変えない。
#[test]
fn a_refused_part_changes_nothing() {
    let mut desk = Desk::with_song("refused-part", 1);
    desk.choose(1, 1);
    desk.settle();
    desk.edit(Command::TrackAdd {
        name: "Undone".to_owned(),
    });
    desk.edit(Command::Undo);
    let before = (desk.app.view(), desk.app.document().clone());
    for (start, end, points) in [
        (10, 10, 10),
        (20, 10, 10),
        (50, 60, 10),
        (0, 50, 0),
        (0, 50, MAX_OUTLINE_POINTS + 1),
    ] {
        let part = Some(OutlinePart { start, end, points });
        let asset = 1.into();
        let asked = desk.app.execute(&Request::SampleOutline { asset, part });
        assert!(asked.is_err(), "{start}..{end} {points}");
        let after = (desk.app.view(), desk.app.document().clone());
        assert_eq!(after, before, "{start}..{end} {points}");
    }
    // やり直せるものは残っていて、取り消せるものは増えていない: 足したトラックと、その前の音の選び直しだけ。
    assert_eq!(desk.edit(Command::Redo).project.tracks.len(), 2);
    assert_eq!(desk.edit(Command::Undo).project, before.0.project);
    assert_eq!(status(&before.0), [SampleStatus::Ready]);
    assert_eq!(status(&desk.edit(Command::Undo)), []);
}

/// 同じ中身のファイルが鳴っていても、どこも使っていないファイルの絵は、本文とヘルプのとおり、返さない。
#[test]
fn an_unused_asset_has_no_outline_even_if_its_content_is_loaded() {
    let mut desk = Desk::with_song("twins", 1);
    desk.run(&import(desk.workspace.at("kick.wav")));
    desk.choose(1, 1);
    desk.settle();
    let mut outline = |asset: usize| {
        let asset = asset.into();
        desk.app
            .execute(&Request::SampleOutline { asset, part: None })
    };
    assert!(outline(1).expect("used").sample_outline.is_some());
    let error = outline(4).map(|view| view.sequence).expect_err("unused");
    assert!(error.to_string().contains("not loaded"), "{error}");
}

#[test]
fn an_undo_brings_the_earlier_sound_back_without_reading_and_never_the_wrong_one() {
    let mut desk = Desk::with_song("undo", 1);
    desk.choose(1, 1);
    desk.finish();
    desk.choose(1, 2);
    // 読めるまでは無音。前の音は、鳴らす側に渡らない。
    assert_eq!(desk.first("kick.wav"), None);
    assert_eq!(desk.first("hat.wav"), None);
    desk.finish();
    assert_eq!(desk.first("hat.wav"), Some(value(2)));
    let undone = desk.edit(Command::Undo);
    assert_eq!(status(&undone), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
    assert_eq!(desk.first("hat.wav"), None);
    assert!(desk.is_idle());
    // 音を外せば、状態も消える。
    let cleared = desk.edit(Command::TrackClearSample { track: 1.into() });
    assert_eq!(cleared.samples, [] as [aoto_ipc::SampleState; 0]);
    assert_eq!(desk.first("kick.wav"), None);
}

#[test]
fn a_load_that_is_no_longer_wanted_is_dropped_and_the_wanted_one_follows() {
    let mut desk = Desk::with_song("unwanted", 1);
    desk.choose(1, 1);
    desk.choose(1, 2);
    // 1 度に 1 つ。やめさせた読み込みが返るまで、次は始まらない。
    let first = desk.loads.try_recv().expect("the first");
    assert!(desk.is_idle());
    desk.heard();
    let sequence = desk.app.view().sequence;
    desk.app.loaded(first.run());
    let view = desk.app.view();
    assert_eq!(view.sequence, sequence, "見えるものは変わっていない");
    assert_eq!(status(&view), [SampleStatus::Loading]);
    assert_eq!(desk.heard(), [] as [aoto_app::Document; 0]);
    assert_eq!(status(&desk.finish()), [SampleStatus::Ready]);
    assert_eq!(desk.first("hat.wav"), Some(value(2)));
    // やめさせても、また要るようになれば、はじめから読む。
    desk.choose(1, 3);
    desk.choose(1, 1);
    desk.choose(1, 3);
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready]);
    assert_eq!(desk.first("snare.wav"), Some(value(3)));
}

#[test]
fn a_missing_or_damaged_file_is_silence_with_a_reason_until_it_is_mended() {
    let mut desk = Desk::with_song("mend", 2);
    let good = std::fs::read(desk.stored("kick.wav")).expect("read");
    std::fs::remove_file(desk.stored("kick.wav")).expect("remove");
    std::fs::write(desk.stored("hat.wav"), wav(9)).expect("damage");
    desk.choose(1, 1);
    desk.choose(2, 2);
    let view = desk.settle();
    let broken = [SampleStatus::Missing, SampleStatus::Damaged];
    assert_eq!(status(&view), broken);
    // 何も変わらなければ、同じファイルを読み直しつづけない。
    desk.edit(Command::TempoSet { bpm: 100.0 });
    desk.run(&Request::Show);
    assert!(desk.is_idle());
    // 戻ってきたら、次に見たときに読む。
    std::fs::write(desk.stored("kick.wav"), &good).expect("restore");
    desk.run(&Request::Show);
    let view = desk.finish();
    assert_eq!(status(&view), [SampleStatus::Ready, SampleStatus::Damaged]);
    // 長さの変わらない直し方は、見ただけでは分からない。確かめる依頼で、読み直す。
    std::fs::copy(desk.workspace.at("hat.wav"), desk.stored("hat.wav")).expect("mend");
    desk.run(&Request::Show);
    assert!(desk.is_idle());
    desk.run(&Request::AssetVerify);
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready; 2]);
    // 読んだあとでなくなっても、鳴りつづける。
    std::fs::remove_file(desk.stored("kick.wav")).expect("remove");
    let view = desk.run(&Request::Show);
    assert_eq!(states(&view)[0], aoto_ipc::AssetStatus::Missing);
    assert_eq!(status(&view), [SampleStatus::Ready; 2]);
    // 中身を替えたら、新しいほうが鳴る。
    let view = desk.run(&locate(desk.workspace.at("snare.wav"), true));
    assert_eq!(view.samples[0].state, SampleStatus::Loading);
    assert_eq!(desk.first("kick.wav"), None);
    desk.settle();
    assert_eq!(desk.first("snare.wav"), Some(value(3)));
}

#[test]
fn opening_replacing_and_recovering_a_project_load_what_it_uses() {
    let mut desk = Desk::with_song("open", 1);
    desk.choose(1, 1);
    desk.settle();
    desk.run(&save(None));
    let blank = desk.run(&Request::New { expected: ANY });
    assert_eq!(blank.samples, [] as [aoto_ipc::SampleState; 0]);
    assert_eq!(desk.first("kick.wav"), None, "前の文書の音は、渡らない");
    let opened = desk.run(&open(desk.workspace.at("songs/one.aoto")));
    // 置き場に残っていれば、すぐに鳴る。
    assert_eq!(status(&opened), [SampleStatus::Ready]);
    desk.choose(1, 2);
    desk.app.flush();
    // 起動し直しても、取り戻した作業の音を読む。
    let Desk { app, workspace, .. } = desk;
    drop(app);
    let mut desk = Desk::on(workspace);
    let request = recover_first(&desk.app);
    assert_eq!(status(&desk.run(&request)), [SampleStatus::Loading]);
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready]);
    assert_eq!(desk.first("hat.wav"), Some(value(2)));
}

#[test]
fn a_save_elsewhere_and_a_quit_keep_the_loading_straight() {
    let mut desk = Desk::with_song("move", 2);
    desk.choose(1, 1);
    let first = desk.loads.try_recv().expect("the first");
    desk.choose(2, 2);
    desk.run(&save(Some(desk.workspace.at("songs/two.aoto"))));
    // 前のフォルダが消えても、読めなかったのは前の場所のこと: いまの場所で読み直す。
    std::fs::remove_dir_all(desk.workspace.at("songs/one.aoto.assets")).expect("remove");
    desk.app.loaded(first.run());
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready; 2]);
    // 終えると決めたら、読みはじめない。取りやめたら、また読む。
    desk.choose(1, 3);
    let unwanted = desk.loads.try_recv().expect("a load");
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    desk.run(&quit);
    desk.app.loaded(unwanted.run());
    assert!(desk.is_idle());
    desk.app.resume();
    desk.run(&Request::Show);
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready; 2]);
}

/// 中身のない参照 (大きさだけを言う)。
fn declared(n: u8, frames: u64) -> Command {
    Command::AssetAdd {
        source: Box::new(AssetSource {
            name: "big.wav".to_owned(),
            content: Identity::from_digest(1 << 30, [n; 32]),
            channels: 2,
            sample_rate: 48_000,
            frames,
        }),
    }
}

#[test]
fn sounds_past_the_budget_are_refused_before_they_are_read_in_track_order() {
    let mut desk = Desk::with_song("budget", 4);
    // 2 つで上限を超える大きさ。
    let frames = SAMPLE_BUDGET_BYTES / 8 * 3 / 5;
    desk.edit(declared(1, frames));
    desk.edit(declared(2, frames));
    for (track, asset) in [(1, 4), (2, 5), (3, 1), (4, 4)] {
        desk.choose(track, asset);
    }
    let view = desk.settle();
    let of = |view: &View, asset: usize| {
        let id = view.project.assets[asset - 1].id;
        let found = view.samples.iter().find(|sample| sample.asset == id);
        found.expect("used").state
    };
    assert_eq!(view.samples.len(), 3, "同じ音は 1 度だけ");
    assert_eq!(
        of(&view, 4),
        SampleStatus::Missing,
        "入るので、読もうとした"
    );
    assert_eq!(of(&view, 5), SampleStatus::OverBudget);
    assert_eq!(
        of(&view, 1),
        SampleStatus::Ready,
        "うしろの小さい音は、入る"
    );
    // 前のものを外せば、入る。
    desk.edit(Command::TrackClearSample { track: 1.into() });
    desk.edit(Command::TrackClearSample { track: 4.into() });
    assert_eq!(of(&desk.settle(), 5), SampleStatus::Missing);
}

#[test]
fn an_app_without_a_loader_says_nothing_about_loading() {
    let workspace = Workspace::new("silent");
    let mut app = workspace.app();
    run(&mut app, &import(workspace.at("kick.wav")));
    let track = Command::TrackAdd {
        name: "T".to_owned(),
    };
    run(&mut app, &dispatch(track));
    let view = run(
        &mut app,
        &dispatch(Command::TrackSetSample {
            track: 1.into(),
            asset: 1.into(),
        }),
    );
    assert_eq!(view.samples, [] as [aoto_ipc::SampleState; 0]);
    // 書き出しは、フォルダを教われば、自分で読む。
    let folder = view.asset_folder.expect("a folder");
    let gathered = aoto_app::gather(&view.project, Some(folder.as_ref()), SAMPLE_BUDGET_BYTES);
    assert_eq!(gathered.states()[0].state, SampleStatus::Ready);
    let source = &view.project.assets[0].source;
    assert!(gathered.samples().get(source).is_some());
    for nowhere in [None, Some(workspace.at("nowhere.assets"))] {
        let gathered = aoto_app::gather(&view.project, nowhere.as_deref(), SAMPLE_BUDGET_BYTES);
        assert_eq!(gathered.states()[0].state, SampleStatus::Missing);
        assert!(gathered.samples().get(source).is_none());
    }
}

#[derive(Debug, Clone)]
enum Step {
    Choose(usize, usize),
    Clear(usize),
    /// オーディオクリップを、シーンに置く・消す。
    Place(usize, usize),
    Lift(usize),
    Undo,
    Redo,
    Remove(usize),
    New,
    Open,
    /// 音声ファイルを隠す・戻す。
    Hide(usize),
    Show(usize),
    Finish,
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let step = prop_oneof![
        5 => (1..4_usize, 1..4_usize).prop_map(|(track, asset)| Step::Choose(track, asset)),
        1 => (1..4_usize).prop_map(Step::Clear),
        3 => (1..3_usize, 1..4_usize).prop_map(|(scene, asset)| Step::Place(scene, asset)),
        1 => (1..3_usize).prop_map(Step::Lift),
        2 => Just(Step::Undo),
        1 => Just(Step::Redo),
        1 => (1..4_usize).prop_map(Step::Remove),
        1 => Just(Step::New),
        1 => Just(Step::Open),
        1 => (0..3_usize).prop_map(Step::Hide),
        2 => (0..3_usize).prop_map(Step::Show),
        4 => Just(Step::Finish),
    ];
    proptest::collection::vec(step, 1..25)
}

proptest! {
    #![proptest_config(aoto_cases::usual(96))]

    /// どんな順に編集しても、開いても、ファイルが消えても、読み終わっても: 文書が持つのは、いま使っている音の、その中身だけ。
    /// 読み込みが片づけば、使っている音は、どれも鳴るか、鳴らない理由がある。
    #[test]
    fn what_plays_is_always_the_sound_the_project_names(steps in steps(), room in 1..5_u64) {
        // 要る音の上限は、音 1 つから 4 つ (いつも足りる) まで。
        let budget = room * aoto_pcm::resident_bytes(50, 1);
        let mut desk = Desk::with_song_within("any", 3, budget);
        for command in loops() {
            desk.edit(command);
        }
        desk.run(&save(None));
        let song = desk.workspace.at("songs/one.aoto");
        let mut shown = BTreeMap::new();
        for step in steps {
            let now = desk.app.view();
            shown.insert(now.sequence, now);
            let command = match step {
                Step::Choose(track, asset) => Command::TrackSetSample {
                    track: track.into(),
                    asset: asset.into(),
                },
                Step::Clear(track) => Command::TrackClearSample { track: track.into() },
                Step::Place(scene, asset) => place(4, scene, asset),
                Step::Lift(scene) => Command::ClipClear {
                    track: 4.into(),
                    scene: scene.into(),
                },
                Step::Undo => Command::Undo,
                Step::Redo => Command::Redo,
                Step::Remove(track) => Command::TrackRemove { track: track.into() },
                Step::New => {
                    desk.run(&Request::New { expected: ANY });
                    continue;
                }
                Step::Open => {
                    desk.run(&open(song.clone()));
                    continue;
                }
                Step::Hide(n) => {
                    let stored = desk.stored(NAMES[n]);
                    let _ = std::fs::remove_file(stored);
                    continue;
                }
                Step::Show(n) => {
                    let stored = desk.stored(NAMES[n]);
                    std::fs::copy(desk.workspace.at(NAMES[n]), stored).expect("copy");
                    continue;
                }
                Step::Finish => {
                    if let Ok(load) = desk.loads.try_recv() {
                        let change = desk.app.loaded(load.run());
                        // 知らせが使えるという番号の表示は、どれも、いまと同じプロジェクトのもの。
                        let now = desk.app.view();
                        if let Some(change) = change {
                            prop_assert_eq!(&change.samples, &now.samples);
                            prop_assert!(change.since < change.sequence);
                            let fits = shown.range(change.since..change.sequence);
                            for (_, view) in fits {
                                prop_assert_eq!(&view.document, &change.document);
                                prop_assert_eq!(&view.project, &now.project);
                                prop_assert_eq!(view.revision, now.revision);
                            }
                        }
                        shown.insert(now.sequence, now);
                    }
                    continue;
                }
            };
            let _ = desk.app.execute(&dispatch(command));
            let project = desk.app.document().session().project();
            let used: Vec<Identity> = project
                .tracks
                .iter()
                .flat_map(aoto_core::Track::sounds)
                .filter_map(|need| project.assets.iter().find(|asset| asset.id == need.asset()))
                .map(|asset| asset.source.content)
                .collect();
            for (seed, name) in (1..).zip(NAMES) {
                let held = desk.first(name);
                prop_assert!(held.is_none() || used.contains(&desk.content(name)));
                prop_assert!(held.is_none_or(|x| x == value(seed)));
            }
        }
        for (n, name) in NAMES.iter().enumerate() {
            if n != 0 {
                std::fs::copy(desk.workspace.at(name), desk.stored(name)).expect("copy");
            }
        }
        let there = desk.stored(NAMES[0]).exists();
        // 鳴らす側が、前の計画を手放した。
        desk.heard();
        desk.run(&Request::Show);
        let view = desk.settle();
        for sample in &view.samples {
            let asset = view.project.assets.iter().find(|asset| asset.id == sample.asset);
            let first = asset.expect("asset").source.content == desk.content(NAMES[0]);
            let lost = first && !there && sample.state == SampleStatus::Missing;
            let settled = matches!(
                sample.state,
                SampleStatus::Ready | SampleStatus::Streamed | SampleStatus::OverBudget
            );
            prop_assert!(settled || lost, "{:?}", sample.state);
        }
        let ready = view.samples.iter().filter(|it| it.state == SampleStatus::Ready);
        prop_assert!(ready.map(|it| it.bytes).sum::<u64>() <= budget);
        // いま鳴る音は、書き出しでも鳴る (なくなったファイルの音を、アプリがまだ持っている場合のほかは)。
        if there {
            let folder = view.asset_folder.as_deref().map(std::path::Path::new);
            let offline = aoto_app::gather(&view.project, folder, budget);
            prop_assert_eq!(offline.states().len(), view.samples.len());
            for (found, live) in offline.states().iter().zip(&view.samples) {
                prop_assert_eq!((found.asset, found.bytes), (live.asset, live.bytes));
                let plays = matches!(found.state, SampleStatus::Ready | SampleStatus::Streamed);
                prop_assert!(plays || live.state != SampleStatus::Ready, "{:?}", found);
            }
        }
    }
}

/// 別のアプリの読み込みを渡しても、自分の読み込みは終わったことにならない (同じ音を、もう 1 つ読み始めない)。
#[test]
fn a_load_of_another_app_does_not_end_the_running_one() {
    let mut desk = Desk::with_song("own-load", 1);
    let mut other = Desk::with_song("other-load", 1);
    desk.choose(1, 1);
    other.choose(1, 2);
    let own = desk.loads.try_recv().expect("a load");
    let foreign = other.loads.try_recv().expect("a load");
    desk.app.loaded(foreign.run());
    let view = desk.app.view();
    assert_eq!(status(&view), [SampleStatus::Loading]);
    assert!(desk.is_idle());
    desk.app.loaded(own.run());
    let view = desk.app.view();
    assert_eq!(status(&view), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
}

/// 同じ指紋で、長さ・チャンネル・レートを偽った参照は、本物が読み込んであっても鳴らない。どちらを先に選んでも、
/// 片方だけを残しても、書き出しでも、答えは同じ。
#[test]
fn a_reference_that_misstates_the_sound_never_borrows_the_real_one() {
    let mut desk = Desk::with_song("misstated", 2);
    let real = desk.app.view().project.assets[0].source.clone();
    let lies = [
        (1, real.channels, real.sample_rate),
        (real.frames / 2, 2, real.sample_rate),
        (real.frames, real.channels, 44_100),
    ];
    for (frames, channels, sample_rate) in lies {
        desk.edit(Command::AssetAdd {
            source: Box::new(AssetSource {
                name: "lie.wav".to_owned(),
                frames,
                channels,
                sample_rate,
                ..real.clone()
            }),
        });
    }
    for lie in 4..=6 {
        for (first, second) in [(1, lie), (lie, 1)] {
            desk.choose(1, first);
            desk.choose(2, second);
            let view = desk.settle();
            let folder = view.asset_folder.clone().expect("a folder");
            let offline =
                aoto_app::gather(&view.project, Some(folder.as_ref()), SAMPLE_BUDGET_BYTES);
            assert_eq!(offline.states(), view.samples, "{lie}");
            assert_eq!(status(&view), [SampleStatus::Ready, SampleStatus::Damaged]);
            // 偽りの方だけを残しても。
            let track = if first == lie { 2 } else { 1 };
            let left = desk.edit(Command::TrackClearSample {
                track: track.into(),
            });
            assert_eq!(status(&left), [SampleStatus::Damaged], "{lie}");
        }
    }
}

/// 前の音を鳴らす側がまだ持っているあいだは、読まずに待つ。返ってきたら、依頼がなくても読む。待ったことは、ファイルのせいにならない。
#[test]
fn a_sound_waits_for_the_room_of_the_old_ones_and_then_loads() {
    for by_request in [false, true] {
        let one = aoto_pcm::resident_bytes(50, 1);
        // 要る音は 1 つまで。置き場には、読み込んでいる音も入れて 2 つまで。
        let mut desk = Desk::with_song_within("room", 1, one);
        desk.choose(1, 1);
        desk.settle();
        desk.choose(1, 2);
        desk.settle();
        // 鳴らす側が、前の 2 つの計画を、まだ持っている。
        let held = desk.heard();
        assert!(held
            .iter()
            .any(|it| first_of(it, desk.content("kick.wav")).is_some()));
        let view = desk.choose(1, 3);
        assert_eq!(status(&view), [SampleStatus::Waiting]);
        assert!(desk.is_idle(), "場所を取れないうちは、読み始めない");
        desk.app.flush();
        assert!(desk.is_idle());
        assert_eq!(status(&desk.run(&Request::Show)), [SampleStatus::Waiting]);
        drop(held);
        desk.heard();
        if by_request {
            desk.run(&Request::Show);
        } else {
            desk.app.flush();
        }
        assert_eq!(status(&desk.app.view()), [SampleStatus::Loading]);
        assert_eq!(status(&desk.finish()), [SampleStatus::Ready]);
        assert_eq!(desk.first("snare.wav"), Some(value(3)));
    }
}

/// 読み込んでいる最中の音も、置き場の大きさに数える: 前の音を持たれたまま、読みかけに重ねて別の音を選んでも、上限を超えて読まない。
#[test]
fn a_sound_that_is_being_read_counts_before_it_arrives() {
    let one = aoto_pcm::resident_bytes(50, 1);
    let mut desk = Desk::with_song_within("reading", 1, one);
    desk.choose(1, 1);
    desk.settle();
    let held = desk.heard();
    desk.choose(1, 2);
    let reading = desk.loads.try_recv().expect("a load");
    let view = desk.choose(1, 3);
    assert_eq!(status(&view), [SampleStatus::Waiting]);
    desk.app.loaded(reading.run());
    // やめた読み込みの場所は、返っている。
    assert_eq!(status(&desk.finish()), [SampleStatus::Ready]);
    drop(held);
}

/// 読みかけの音を外して、アセットごと消して、片付けて、隔離の期限が過ぎても: 取り消せば、また読んで、その音が鳴る。
#[test]
fn an_undo_after_a_clear_and_a_purge_loads_the_sound_again() {
    let mut desk = Desk::with_song("purged", 1);
    desk.choose(1, 1);
    let reading = desk.loads.try_recv().expect("a load");
    desk.edit(Command::TrackClearSample { track: 1.into() });
    desk.edit(Command::AssetRemove { asset: 1.into() });
    let kick = desk.stored("kick.wav");
    for days in [0, 31, 62] {
        desk.files.days.store(days, Ordering::SeqCst);
        let view = desk.run(&PURGE);
        assert_eq!(report(&view).unused, [], "取り消せば使う");
    }
    assert!(kick.exists());
    desk.app.loaded(reading.run());
    let view = desk.app.view();
    assert_eq!(view.samples, []);
    desk.edit(Command::Undo);
    let view = desk.edit(Command::Undo);
    assert_eq!(status(&view), [SampleStatus::Loading]);
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
}

/// 上限を超えて少しずつ読む、起動していないクリップの音も: ファイルをなくし、直し、消して、隔離の期限が過ぎても、取り消せば読める。
#[test]
fn an_idle_clip_over_the_budget_recovers_and_survives_a_removal() {
    let budget = aoto_pcm::resident_bytes(50, 1);
    let mut desk = Desk::with_song_within("idle", 0, budget);
    for command in loops() {
        desk.edit(command);
    }
    let (ready, long) = (SampleStatus::Ready, SampleStatus::Streamed);
    desk.edit(place(1, 1, 1));
    desk.edit(place(1, 2, 2));
    assert_eq!(status(&desk.settle()), [ready, long]);

    // 少しずつ読む音のファイルがなくなっても、記録があるあいだは、そう言う。場所が空いて、まるごと読もうとしたら、ないと言う。
    let hat = desk.stored("hat.wav");
    let bytes = std::fs::read(&hat).expect("read");
    std::fs::remove_file(&hat).expect("remove");
    assert_eq!(status(&desk.settle()), [ready, long]);
    let clear = |scene: usize| Command::ClipClear {
        track: 1.into(),
        scene: scene.into(),
    };
    desk.edit(clear(1));
    desk.heard();
    assert_eq!(status(&desk.settle()), [SampleStatus::Missing]);
    std::fs::write(&hat, bytes).expect("write");
    desk.run(&Request::AssetVerify);
    assert_eq!(status(&desk.settle()), [ready]);
    assert_eq!(desk.first("hat.wav"), Some(value(2)));

    desk.edit(clear(2));
    desk.edit(Command::AssetRemove { asset: 2.into() });
    for days in [0, 31, 62] {
        desk.files.days.store(days, Ordering::SeqCst);
        assert_eq!(report(&desk.run(&PURGE)).unused, [], "取り消せば使う");
    }
    desk.edit(Command::Undo);
    desk.edit(Command::Undo);
    desk.heard();
    assert_eq!(status(&desk.settle()), [ready]);
    assert_eq!(desk.first("hat.wav"), Some(value(2)));
}

/// 読みはじめてから、読む前にファイルが消えて、また戻ったら: ないと言ったあと、次の依頼で読み直す (確かめ直しを頼まなくても)。
/// サンプラーの音でも、クリップと上限を分け合っていても。
#[test]
fn a_file_that_vanishes_while_it_is_read_and_returns_is_read_again() {
    let mut desk = Desk::with_song_within("vanishing", 3, 2 * aoto_pcm::resident_bytes(50, 1));
    for command in loops() {
        desk.edit(command);
    }
    desk.choose(3, 3);
    desk.choose(3, 1);
    desk.edit(Command::Undo);
    desk.edit(place(4, 1, 1));
    desk.finish();
    desk.choose(1, 1);
    // 音を使うトラックの順は、1 (kick)、3 (snare)、4 (kick)。
    let snare = desk.stored("snare.wav");
    std::fs::remove_file(&snare).expect("remove");
    let failed = desk.finish();
    let (ready, loading) = (SampleStatus::Ready, SampleStatus::Loading);
    assert_eq!(status(&failed), [loading, SampleStatus::Missing]);

    // 次の音 (kick) を読んでいるあいだに戻る。ないところは、アプリは見ていない。
    std::fs::copy(desk.workspace.at("snare.wav"), &snare).expect("copy");
    desk.run(&Request::Show);
    assert_eq!(status(&desk.settle()), [ready, ready]);
    assert_eq!(desk.first("snare.wav"), Some(value(3)));
}

/// 読みかけのまま別の文書を開いても、前の文書の音は、新しい文書に渡らない。前の文書を開き直せば、また読む。
#[test]
fn a_document_swapped_in_the_middle_of_a_load_never_gets_the_other_ones_sound() {
    let mut desk = Desk::with_song("swapped", 1);
    desk.choose(1, 1);
    desk.run(&save(None));
    let song = desk.workspace.at("songs/one.aoto");
    let reading = desk.loads.try_recv().expect("a load");
    desk.run(&Request::New { expected: ANY });
    desk.run(&save(Some(desk.workspace.at("songs/two.aoto"))));
    desk.run(&import(desk.workspace.at("hat.wav")));
    desk.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    let view = desk.choose(1, 1);
    assert_eq!(status(&view), [SampleStatus::Loading]);
    desk.heard();
    desk.app.loaded(reading.run());
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready]);
    let heard = desk.heard();
    let kick = desk.content("kick.wav");
    assert!(heard.iter().all(|it| first_of(it, kick).is_none()));
    assert_eq!(desk.first("hat.wav"), Some(value(2)));
    desk.run(&save(None));
    desk.run(&open(song));
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
}

/// 書き出しは、アプリがもう読んである音を使う (読み直さない)。読み終わっていなければ、自分で読む。どちらでも同じ音になる。
#[test]
fn an_export_borrows_the_sounds_the_app_has_read() {
    let mut desk = Desk::with_song("export", 1);
    for command in [
        Command::SceneAdd {
            name: "S".to_owned(),
        },
        Command::ClipSet {
            track: 1.into(),
            scene: 1.into(),
            name: "C".to_owned(),
        },
        Command::NoteAdd {
            track: 1.into(),
            scene: 1.into(),
            pitch: 60,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        },
    ] {
        desk.edit(command);
    }
    assert_eq!(status(&desk.choose(1, 1)), [SampleStatus::Loading]);
    let out = desk.workspace.at("mix.wav");
    let export = Request::Export {
        order: ExportOrder {
            out: out.clone(),
            what: ExportWhat::Launched {
                scene: Some(1.into()),
                clips: Vec::new(),
                bars: 0.25,
            },
            tail: ExportTail::NONE,
            click: false,
            seed: None,
            sample_rate: 48_000,
            format: ExportFormat::F32,
            stems: false,
            normalize: None,
            lufs: None,
            true_peak: None,
            dither: false,
        },
    };
    let written = |view: &View| {
        let report = view.exported.as_ref().expect("a report");
        assert_eq!(report.samples[0].state, SampleStatus::Ready);
        assert!(
            report.peak_db.is_some_and(|peak| peak > -60.0),
            "{report:?}"
        );
        std::fs::read(&out).expect("the file")
    };
    let gathered = written(&desk.run(&export));
    assert_eq!(status(&desk.finish()), [SampleStatus::Ready]);
    std::fs::remove_file(desk.stored("kick.wav")).expect("gone from the disk");
    assert!(written(&desk.run(&export)) == gathered);
}

/// 知らせは、読み込みだけが進んだあいだの表示に使える。1 つ届かなくても、次の知らせだけで追いつく。編集のあとは、その編集から。
#[test]
fn news_of_loads_say_from_which_view_on_they_fit() {
    let mut desk = Desk::with_song("news-of-loads", 3);
    desk.choose(1, 1);
    desk.choose(2, 2);
    let start = desk.choose(3, 3).sequence;
    std::fs::remove_file(desk.stored("hat.wav")).expect("remove");
    let mut told = Vec::new();
    while let Some(load) = desk.next() {
        told.extend(desk.app.loaded(load.run()));
    }
    let numbers: Vec<_> = told.iter().map(|it| (it.since, it.sequence)).collect();
    assert_eq!(
        numbers,
        [(start, start + 1), (start, start + 2), (start, start + 3)]
    );
    let files: Vec<_> = told
        .iter()
        .flat_map(|it| &it.files)
        .map(|it| it.state)
        .collect();
    let (ok, missing) = (aoto_ipc::AssetStatus::Ok, aoto_ipc::AssetStatus::Missing);
    assert_eq!(
        files,
        [ok, missing, ok],
        "the file that was read, and no other"
    );
    let last = told.last().expect("the last");
    assert_eq!(last.samples, desk.app.view().samples);
    // 編集のあとの読み込みは、その編集の表示から。
    desk.choose(2, 1);
    std::fs::copy(desk.workspace.at("hat.wav"), desk.stored("hat.wav")).expect("copy");
    let edited = desk.choose(2, 2).sequence;
    let load = desk.next().expect("read again");
    let change = desk.app.loaded(load.run()).expect("told");
    assert_eq!((change.since, change.sequence), (edited, edited + 1));
}

/// まるごと置くか、少しずつ読むかが、編集で替わっても、新しいほうを読み終わるまでは、いまあるほうを鳴らす側に渡しておく。どの時点でも、
/// 両方なくなることはない。
#[test]
fn a_sound_that_changes_its_way_is_never_away_while_it_loads() {
    let budget = aoto_pcm::resident_bytes(50, 1);
    let mut desk = Desk::with_song_within("turns", 0, budget);
    for command in loops() {
        desk.edit(command);
    }
    desk.edit(Command::TrackAdd {
        name: "T".to_owned(),
    });
    let (ready, long) = (SampleStatus::Ready, SampleStatus::Streamed);
    desk.edit(place(1, 1, 1));
    assert_eq!(status(&desk.settle()), [ready]);
    desk.heard();
    // サンプラーが、場所を取る。クリップは、記録を読み終わるまで、まるごとのまま。
    assert_eq!(status(&desk.choose(2, 2))[0], ready);
    let mut loads = 0;
    while let Some(load) = desk.next() {
        desk.app.loaded(load.run());
        loads += 1;
        let now = status(&desk.app.view())[0];
        assert!([ready, long].contains(&now), "{loads}: {now:?}");
        desk.heard();
    }
    assert!(loads >= 2, "サンプラーの音と、クリップの記録");
    assert_eq!(status(&desk.settle()), [long, ready]);
    // 場所が空けば、まるごとに戻る。読み終わるまでは、少しずつのまま。
    desk.heard();
    // 鳴らす側が手放したまるごとの音は、次の依頼で、置き場からも消える。
    desk.run(&Request::Show);
    let cleared = desk.edit(Command::TrackClearSample { track: 2.into() });
    assert_eq!(status(&cleared), [long]);
    assert_eq!(status(&desk.settle()), [ready]);
}
