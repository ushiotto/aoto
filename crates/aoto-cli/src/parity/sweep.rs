//! 決まった表 ([`table`]) と、ランダムな並びを、CLI から実行する。

use super::*;

/// 依頼の variant (CLI のサブコマンドの名前)。保存は、場所を言うかどうかで分ける。
/// サブコマンドの名前は、分けるものと、名前の違うもの (`render`) のほかは、variant の名前そのもの。
pub(crate) fn variant(request: &Request) -> String {
    let own = match request {
        Request::Dispatch { command, .. } => return command_arguments(command).remove(0),
        Request::Save { path: Some(_), .. } => "save <path>",
        Request::AssetImport {
            into: Some(ImportTarget::Sliced { .. }),
            ..
        } => "sound-slice",
        Request::AssetLocate { replace: true, .. } => "asset-locate --replace",
        Request::Quit { discard: true, .. } => "quit --discard",
        Request::Export { .. } => "render",
        Request::KeysSet { keys, .. } if keys.is_empty() => "keys-clear",
        named => return kebab(named.name()),
    };
    own.to_owned()
}

/// `AssetImport` を `asset-import` にする。
pub(crate) fn kebab(name: &str) -> String {
    let split = |(at, letter): (usize, char)| {
        let dash = (at > 0 && letter.is_uppercase()).then_some('-');
        dash.into_iter().chain(letter.to_lowercase())
    };
    name.char_indices().flat_map(split).collect()
}

#[test]
fn every_variant_runs_at_least_once_from_the_cli_with_the_same_bytes_on_disk() {
    let mut rig = Rig::start();
    let mut passed = BTreeSet::new();
    for (request, passes) in table() {
        let result = rig.step(&request);
        let outcome = result.unwrap_or_else(|error| panic!("{request:?}: {error}"));
        assert_eq!(
            outcome, passes,
            "{request:?}: 表 (parity/examples/) の、通る・通らないと違います"
        );
        if outcome {
            passed.insert(variant(&request));
        }
    }
    let every: BTreeSet<String> = Cli::command()
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        // 通るのは仕事が進んでいるあいだだけ: `a_job_can_be_seen_and_cancelled_from_another_command`。
        .filter(|name| !name.starts_with("job-"))
        // 音を読み込んだアプリにだけある: `the_outline_of_a_loaded_sound_is_printed` と `the_tempo_of_a_clip_is_printed`。
        .filter(|name| !["sample-outline", "table-outline", "clip-tempo"].contains(&&**name))
        // 録れるアプリにだけある: `a_take_is_recorded_put_back_and_discarded_from_the_command_line`。
        .filter(|name| {
            ![
                "record-start",
                "record-stop",
                "take-status",
                "take-recover",
                "take-discard",
            ]
            .contains(&&**name)
        })
        // 音を鳴らしているアプリにだけある: `a_performance_is_laid_in_the_song_from_the_command_line`。
        .filter(|name| !name.starts_with("song-record-"))
        .chain(["save <path>", "quit --discard", "asset-locate --replace"].map(str::to_owned))
        .collect();
    let missing: Vec<&String> = every.difference(&passed).collect();
    assert!(
        missing.is_empty(),
        "決まった表に、通る行がない variant があります: {missing:?}\n\
         crates/aoto-cli/src/parity/examples/ の合う章に、その依頼が通る行を足してください \
         (通るための準備の行も。表は上から順に実行されます)。"
    );
    assert_eq!(passed, every, "サブコマンドにない名前の行があります");
}

/// 起動中のアプリの答えには、いちばん新しい編集がほかに起こしたことが、次の編集まで残る。ファイルを読み直した答えには、ない (#532)。
#[test]
fn what_the_newest_edit_did_besides_stays_in_the_running_app_only() {
    let mut rig = Rig::start();
    let add = Command::ArrangeAdd {
        track: TrackRef::Position(1),
        scene: aoto_core::SceneRef::Position(1).into(),
        start: aoto_core::SongPosition::Beats(4.0),
        length: None,
    };
    let delete = Command::ArrangeDeleteTime {
        start: aoto_core::SongPosition::Beats(0.0),
        end: aoto_core::SongPosition::Beats(8.0),
    };
    let delete = Request::Batch {
        commands: vec![delete],
        expected: Expected::NOTHING,
        gesture: None,
    };
    for request in [Request::dispatch(add), delete, Request::Show] {
        let passed = rig.step(&request);
        assert!(passed.unwrap_or_else(|error| panic!("{request:?}: {error}")));
    }
}

proptest! {
    #![proptest_config(aoto_cases::usual(64))]

    #[test]
    fn every_request_runs_from_the_cli_like_the_executor_and_file_mode_agrees_with_the_running_app(
        requests in prop::collection::vec(
            any_request(NAMES.iter().map(PathBuf::from).collect()), 0..24
        ),
    ) {
        let mut rig = Rig::start();
        for request in &requests {
            rig.step(request)?;
        }
    }
}
