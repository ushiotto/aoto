//! 音声ファイルを、ウェーブテーブルの表として読み込む。

use aoto_ipc::SampleForm;
use aoto_pcm::SoundKey;

use super::*;

fn choose_table(track: usize, asset: usize) -> Command {
    Command::TrackSetTable {
        track: track.into(),
        asset: asset.into(),
    }
}

/// 使っているものの、アセット (1 始まり)・形・状態。
fn found(view: &View) -> Vec<(usize, SampleForm, SampleStatus)> {
    let assets = &view.project.assets;
    let number = |id| assets.iter().position(|own| own.id == id).expect("known") + 1;
    let states = view.samples.iter();
    states
        .map(|own| (number(own.asset), own.form, own.state))
        .collect()
}

/// アプリなしの書き出しの答えも、アプリと同じ。
fn agrees_offline(view: &View, budget: u64) {
    let folder = view.asset_folder.as_deref().map(std::path::Path::new);
    let offline = aoto_app::gather(&view.project, folder, budget);
    assert_eq!(offline.states(), view.samples.as_slice());
    for own in &view.samples {
        let asset = view.project.assets.iter().find(|it| it.id == own.asset);
        let source = &asset.expect("known").source;
        let held = match own.form {
            SampleForm::Sound => offline.samples().get(source).is_some(),
            SampleForm::Table => offline.samples().table(source).is_some(),
        };
        assert_eq!(held, own.state == SampleStatus::Ready, "{own:?}");
    }
}

/// 選んだ表は、ほかの音と同じに読み込まれる。替えて取り消せば、読み直さずに戻る。
#[test]
fn choosing_a_table_loads_it_as_a_sampler_does() {
    let mut desk = Desk::with_song("table", 1);
    let (table, ready) = (SampleForm::Table, SampleStatus::Ready);
    let asked = desk.edit(choose_table(1, 1));
    assert_eq!(found(&asked), [(1, table, SampleStatus::Loading)]);
    let view = desk.settle();
    assert_eq!(found(&view), [(1, table, ready)]);
    agrees_offline(&view, SAMPLE_BUDGET_BYTES);
    let source = &view.project.assets[0].source;
    let held = desk.app.document().samples();
    let own = held.table(source).expect("the table");
    assert_eq!(own.frames(), 1);
    assert!(held.get(source).is_none(), "音のままでは使っていない");
    let clear = Command::TrackClearTable { track: 1.into() };
    assert_eq!(found(&desk.edit(clear)), []);
    assert_eq!(found(&desk.edit(Command::Undo)), [(1, table, ready)]);
    assert!(desk.is_idle(), "もう読んである");
}

/// 同じファイルを音にも表にも使い、片方だけが上限に入らないとき、それぞれが自分の状態を言う。先のトラックのものが入る。
#[test]
fn a_file_used_both_ways_says_two_states() {
    let (sound, table) = (SampleForm::Sound, SampleForm::Table);
    let (ready, over) = (SampleStatus::Ready, SampleStatus::OverBudget);
    let small = aoto_pcm::resident_bytes(50, 1);
    for (sampler, synth, more, states) in [
        (1, 2, 0, [ready, over]),
        (2, 1, 0, [over, ready]),
        (1, 2, small, [ready, ready]),
        (2, 1, small, [ready, ready]),
    ] {
        // 表 1 つと、`more`。
        let mut desk = Desk::with_song_within("both", 2, 101_596 + more);
        desk.choose(sampler, 1);
        desk.edit(choose_table(synth, 1));
        let view = desk.settle();
        let [of_sound, of_table] = states;
        assert_eq!(found(&view), [(1, sound, of_sound), (1, table, of_table)]);
        let bytes: Vec<_> = view.samples.iter().map(|own| own.bytes).collect();
        assert_eq!(bytes, [small, 101_596]);
        agrees_offline(&view, 101_596 + more);
    }
}

/// いちばん大きい表 20 個とサンプルがあふれるとき、残されるものは、トラックの順だけで決まる: 開き直しても、書き出しでも同じ。
#[test]
fn twenty_full_tables_leave_out_the_same_sound_every_time() {
    let mut desk = Desk::with_song("twenty", 22);
    let full = 256 * 2_048;
    for n in 1..=20 {
        desk.edit(declared(n, full));
        desk.edit(choose_table(usize::from(n), 3 + usize::from(n)));
    }
    let of_table = |view: &View| {
        let source = &view.project.assets[3].source;
        SoundKey::table(source).expect("a table").bytes()
    };
    // 表の残りより少し大きいサンプルと、残りに入る小さいサンプル。
    let left = SAMPLE_BUDGET_BYTES - 20 * of_table(&desk.app.view());
    desk.edit(declared(21, left / 8 + 1_000));
    desk.choose(21, 24);
    desk.choose(22, 1);
    let settled = desk.settle();
    let states = found(&settled);
    let over: Vec<_> = states
        .iter()
        .filter(|(_, _, state)| *state == SampleStatus::OverBudget)
        .collect();
    let sound = SampleForm::Sound;
    assert_eq!(over, [&(24, sound, SampleStatus::OverBudget)]);
    assert_eq!(states[0], (1, sound, SampleStatus::Ready));
    assert_eq!(states.len(), 22);
    agrees_offline(&settled, SAMPLE_BUDGET_BYTES);

    // 保存して、別のアプリで開く。
    desk.run(&save(None));
    let path = desk.workspace.at("songs/one.aoto");
    let mut other = Desk::on(Workspace::new("twenty-again"));
    other.run(&open(path));
    assert_eq!(found(&other.settle()), states);
    // 表を 1 つ外せば入り、取り消せば、また同じものが残される。
    let clear = Command::TrackClearTable { track: 1.into() };
    desk.edit(clear);
    let fits = found(&desk.settle());
    assert!(fits
        .iter()
        .all(|(_, _, state)| *state != SampleStatus::OverBudget));
    desk.edit(Command::Undo);
    assert_eq!(found(&desk.settle()), states);
}

/// どの場所の音声ファイルも、片付けられず、なくせば「ない」と言い、別のフォルダからも隔離からも集め直せて、別の場所に保存しても、
/// 中身を替えても、鳴る。書き出しの答えも、いつも同じ。
#[test]
fn every_slot_keeps_its_file_through_the_life_of_a_project() {
    for slot in aoto_core::AssetSlot::ALL {
        let (choose, form) = match slot {
            aoto_core::AssetSlot::Sample => (
                Command::TrackSetSample {
                    track: 1.into(),
                    asset: 1.into(),
                },
                SampleForm::Sound,
            ),
            aoto_core::AssetSlot::Table => (choose_table(1, 1), SampleForm::Table),
        };
        let is = |view: &View, state| {
            assert_eq!(found(view), [(1, form, state)], "{slot:?}");
            agrees_offline(view, SAMPLE_BUDGET_BYTES);
        };
        let (ready, missing) = (SampleStatus::Ready, SampleStatus::Missing);
        let mut desk = Desk::with_song("life", 1);
        desk.edit(choose);
        is(&desk.settle(), ready);
        desk.run(&save(None));
        let file = desk.stored("kick.wav");
        desk.run(&PURGE);
        assert!(file.exists(), "使っているものは、片付けない");

        // なくしてから、別のアプリで開く。
        let found_at = desk.workspace.at("found/quarantine-2026-01-01");
        std::fs::create_dir_all(&found_at).expect("dir");
        let kept = found_at.join(file.file_name().expect("a name"));
        std::fs::rename(&file, kept).expect("lose it");
        let mut other = Desk::on(Workspace::new("life-again"));
        other.run(&open(desk.workspace.at("songs/one.aoto")));
        is(&other.settle(), missing);
        other.run(&Request::AssetCollect {
            folder: desk.workspace.at("found"),
            expected: ANY,
        });
        is(&other.settle(), ready);

        // 別の場所に保存すると、ファイルも付いてくる。
        let there = other.workspace.at("there/two.aoto");
        std::fs::create_dir_all(there.parent().expect("a folder")).expect("dir");
        other.run(&save(Some(there.clone())));
        std::fs::remove_file(&file).expect("the first one is not needed any more");
        let mut third = Desk::on(Workspace::new("life-third"));
        third.run(&open(there));
        is(&third.settle(), ready);
        // 中身を替えると、新しいほうが鳴る。
        third.run(&locate(desk.workspace.at("snare.wav"), true));
        is(&third.settle(), ready);
        let name = &third.app.view().project.assets[0].source.name;
        assert_eq!(name, "snare.wav");
    }
}

/// 表を作るあいだは、もとの音も持つので、その場所も空くまで読み始めない。前の表が返ってきたら読む。
#[test]
fn a_table_waits_for_the_room_of_the_sound_it_is_made_from() {
    // 要る表は 1 つまで。置き場には、読み込んでいるものも入れて 2 つまで。
    let mut desk = Desk::with_song_within("table-room", 1, 101_596);
    desk.edit(choose_table(1, 1));
    desk.settle();
    let held = desk.heard();
    let view = desk.edit(choose_table(1, 2));
    let state = |state| [(2, SampleForm::Table, state)];
    assert_eq!(found(&view), state(SampleStatus::Waiting));
    assert!(desk.is_idle(), "表だけなら入るが、もとの音のぶんがない");
    drop(held);
    desk.heard();
    desk.app.flush();
    assert_eq!(found(&desk.finish()), state(SampleStatus::Ready));
}

/// 使っているものだけで上限がちょうど埋まり、どれも手放せなくても、最後の表は待ちつづけずに鳴る。書き出しも同じ。
///
/// 置き場の上限は、使える大きさ `B` の 2 倍。大きさ `t` の表を読むとき、ほかに使っているものは `B - t` までなので、`B + t` は空く。
/// 要るのは、`t` ともとの音: もとの音は、いつも表より小さく、表は `B` に入っている。だから、足りなくなることはない。
#[test]
fn the_last_table_of_a_full_budget_never_waits_for_ever() {
    // どの長さでも、いちばん大きいもとの音 (ステレオ) は、それから作る表より小さい。
    let table_of = |frames| {
        let source = AssetSource {
            name: "t.wav".to_owned(),
            content: Identity::from_digest(1, [0; 32]),
            channels: 2,
            sample_rate: 48_000,
            frames,
        };
        SoundKey::table(&source).expect("a length of a table")
    };
    for frames in [16, 2_047].into_iter().chain((1..=256).map(|n| n * 2_048)) {
        let key = table_of(frames);
        assert!(key.reading_bytes() < 2 * key.bytes(), "{frames} frames");
    }

    // 本物のファイル: 16 周期の表 2 つと、サンプル 1 つ。余りは 0 バイト。
    let frames = 16 * 2_048_u64;
    let sound = aoto_pcm::resident_bytes(frames, 2);
    let budget = sound + 2 * table_of(frames).bytes();
    for tracks in [[1, 2, 3], [3, 1, 2], [2, 3, 1]] {
        let mut desk = Desk::with_song_within("edge", 3, budget);
        for level in [0.25_f32, 0.5, 0.75] {
            let path = desk.workspace.at("wide.wav");
            let file = std::fs::File::create(&path).expect("create");
            let format = aoto_audiofile::Format::F32;
            let writer = aoto_audiofile::WavWriter::new(file, 2, 48_000, format);
            let mut writer = writer.expect("format");
            let wave: Vec<_> = (0..frames)
                .flat_map(|at| [if at % 2_048 < 1_024 { level } else { -level }; 2])
                .collect();
            writer.write(&wave).expect("write");
            writer.finish().expect("finish");
            desk.run(&import(path));
        }
        let [sampler, first, second] = tracks;
        // 鳴らす側が、これまでの計画をすべて持ったまま。
        let mut held = Vec::new();
        for (step, command) in [
            Command::TrackSetSample {
                track: sampler.into(),
                asset: 4.into(),
            },
            choose_table(first, 5),
            choose_table(second, 6),
        ]
        .into_iter()
        .enumerate()
        {
            desk.edit(command);
            let view = desk.settle();
            held.extend(desk.heard());
            let states = found(&view);
            assert_eq!(states.len(), step + 1);
            let ready = |own: &(usize, SampleForm, SampleStatus)| own.2 == SampleStatus::Ready;
            assert!(states.iter().all(ready), "{tracks:?}: {states:?}");
        }
        let view = desk.app.view();
        assert_eq!(
            view.samples.iter().map(|own| own.bytes).sum::<u64>(),
            budget
        );
        assert!(desk.is_idle());
        agrees_offline(&view, budget);
    }
}

/// 読み込んだ表の、並んだ波形の絵。頼んだ答えにだけ付き、表にしていないファイルの絵は返さない。
#[test]
fn the_picture_of_a_table_is_given_when_it_is_loaded() {
    let mut desk = Desk::with_song("picture", 1);
    let outline = |asset: usize| Request::TableOutline {
        asset: asset.into(),
    };
    let refused = |desk: &mut Desk, asset| {
        let error = desk.app.execute(&outline(asset)).expect_err("no table");
        assert!(matches!(error, aoto_app::Error::NoTable(_)), "{error}");
    };
    refused(&mut desk, 1);
    desk.edit(choose_table(1, 1));
    refused(&mut desk, 1);
    let view = desk.settle();
    assert!(view.table_outline.is_none(), "頼んだ答えにだけ付く");
    let answered = desk.run(&outline(1)).table_outline.expect("a picture");
    let source = &view.project.assets[0];
    assert_eq!(
        (answered.asset, answered.content),
        (source.id, source.source.content)
    );
    let samples = desk.app.document().samples();
    let table = samples.table(&source.source).expect("the table");
    assert_eq!(answered.waves, table.texts());
    assert_eq!(answered.waves.len(), 1);
    // 音としてだけ使うファイルには、表がない。
    desk.choose(1, 2);
    desk.settle();
    refused(&mut desk, 2);
}

/// 同じ中身の別のファイルが表になっていても、どのトラックの表でもないファイルの絵は返さない。
#[test]
fn an_unused_file_has_no_picture_even_if_its_table_is_loaded() {
    let mut desk = Desk::with_song("table-twins", 1);
    desk.run(&import(desk.workspace.at("kick.wav")));
    desk.edit(choose_table(1, 1));
    desk.settle();
    let mut outline = |asset: usize| {
        let asset = asset.into();
        desk.app.execute(&Request::TableOutline { asset })
    };
    assert!(outline(1).expect("used").table_outline.is_some());
    let error = outline(4).map(|view| view.sequence).expect_err("unused");
    assert!(matches!(error, aoto_app::Error::NoTable(_)), "{error}");
}
