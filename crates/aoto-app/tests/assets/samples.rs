//! サンプラーの音の読み込みを、アプリの入口から。読み込みは、テストが手で進める ([`Desk::finish`])。

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use aoto_app::{App, Document, Load, SampleLoader, SAMPLE_BUDGET_BYTES};
use aoto_core::{AssetSource, Command, Identity, Session};
use aoto_file::{Disk, Identify};
use aoto_ipc::{Request, SampleStatus, View};
use proptest::prelude::*;

use crate::studio::*;

struct Loads(Sender<Load>);

impl SampleLoader for Loads {
    fn load(&mut self, load: Load) -> Result<(), String> {
        self.0.send(load).map_err(|error| error.to_string())
    }
}

/// 音を読むアプリと、頼まれた読み込み。
struct Desk {
    app: App,
    loads: Receiver<Load>,
    published: Receiver<Document>,
    workspace: Workspace,
}

const NAMES: [&str; 3] = ["kick.wav", "hat.wav", "snare.wav"];

impl Desk {
    fn new(name: &str) -> Self {
        Self::on(Workspace::new(name))
    }

    fn on(workspace: Workspace) -> Self {
        let (loads, received) = channel();
        let (publish, published) = channel();
        let publish = move |document: &Document| {
            let _ = publish.send(document.clone());
        };
        let app =
            App::with_recovery_on(Session::default(), &workspace.at("recovery"), Disk, publish)
                .with_loader(Loads(loads));
        Self {
            app,
            loads: received,
            published,
            workspace,
        }
    }

    /// トラックを `tracks` 本と、3 つの音声ファイルを持つ、保存したプロジェクト。
    fn with_song(name: &str, tracks: usize) -> Self {
        let mut desk = Self::new(name);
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

    /// 頼まれている読み込みを 1 つ終わらせる。
    fn finish(&mut self) -> View {
        let load = self.loads.try_recv().expect("a load was asked for");
        self.app.execute(load.run()).expect("loaded")
    }

    /// 頼まれている読み込みがなくなるまで進める。
    fn settle(&mut self) -> View {
        while let Ok(load) = self.loads.try_recv() {
            self.app.execute(load.run()).expect("loaded");
        }
        self.app.view()
    }

    fn is_idle(&self) -> bool {
        self.loads.try_recv().is_err()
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
        let samples = self.app.document().samples();
        let sound = samples.get(&self.content(name))?;
        Some(sound.frame(0)[0])
    }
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
    assert!(heard[0].samples().get(&desk.content("kick.wav")).is_none());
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
    let view = desk.app.execute(first.run()).expect("dropped");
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
    desk.app.execute(first.run()).expect("loaded");
    assert_eq!(status(&desk.settle()), [SampleStatus::Ready; 2]);
    // 終えると決めたら、読みはじめない。取りやめたら、また読む。
    desk.choose(1, 3);
    let unwanted = desk.loads.try_recv().expect("a load");
    let quit = Request::Quit {
        discard: true,
        expected: ANY,
    };
    desk.run(&quit);
    desk.app.execute(unwanted.run()).expect("dropped");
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
    let gathered = aoto_app::gather(&view.project, Some(folder.as_ref()));
    assert_eq!(gathered.states[0].state, SampleStatus::Ready);
    let content = view.project.assets[0].source.content;
    assert!(gathered.samples.get(&content).is_some());
    for nowhere in [None, Some(workspace.at("nowhere.assets"))] {
        let gathered = aoto_app::gather(&view.project, nowhere.as_deref());
        assert_eq!(gathered.states[0].state, SampleStatus::Missing);
        assert!(gathered.samples.get(&content).is_none());
    }
}

#[derive(Debug, Clone)]
enum Step {
    Choose(usize, usize),
    Clear(usize),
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
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// どんな順に編集しても、開いても、ファイルが消えても、読み終わっても: 文書が持つのは、いま使っている音の、その中身だけ。
    /// 読み込みが片づけば、使っている音は、どれも鳴るか、鳴らない理由がある。
    #[test]
    fn what_plays_is_always_the_sound_the_project_names(steps in steps()) {
        let mut desk = Desk::with_song("any", 3);
        let song = desk.workspace.at("songs/one.aoto");
        for step in steps {
            let command = match step {
                Step::Choose(track, asset) => Command::TrackSetSample {
                    track: track.into(),
                    asset: asset.into(),
                },
                Step::Clear(track) => Command::TrackClearSample { track: track.into() },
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
                        desk.app.execute(load.run()).expect("loaded");
                    }
                    continue;
                }
            };
            let _ = desk.app.execute(&dispatch(command));
            let project = desk.app.document().session().project();
            let used: Vec<Identity> = project
                .tracks
                .iter()
                .filter_map(aoto_core::Track::sample)
                .filter_map(|id| project.assets.iter().find(|asset| asset.id == id))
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
        desk.run(&Request::Show);
        let view = desk.settle();
        for sample in &view.samples {
            let asset = view.project.assets.iter().find(|asset| asset.id == sample.asset);
            let first = asset.expect("asset").source.content == desk.content(NAMES[0]);
            let lost = first && !there && sample.state == SampleStatus::Missing;
            prop_assert!(sample.state == SampleStatus::Ready || lost, "{:?}", sample.state);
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
    let view = desk.app.execute(foreign.run()).expect("ignored");
    assert_eq!(status(&view), [SampleStatus::Loading]);
    assert!(desk.is_idle());
    let view = desk.app.execute(own.run()).expect("loaded");
    assert_eq!(status(&view), [SampleStatus::Ready]);
    assert_eq!(desk.first("kick.wav"), Some(value(1)));
}
