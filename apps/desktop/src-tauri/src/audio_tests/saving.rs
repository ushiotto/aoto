//! 設定ファイル。

use super::*;

/// 通った設定は、設定ファイルに残り、次に起動したアプリが、その設定で開く。
#[test]
fn a_setting_survives_a_restart_of_the_app() {
    let dir = temp("survives");
    let path = dir.join("nested/preferences.json");
    let chosen = AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    };
    let settings = {
        let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
        rig.state.launch_audio();
        assert!(!path.exists(), "設定を変えるまで、ファイルは作らない");
        rig.set(chosen).expect("set").status.settings
    };
    // 起動し直したアプリ。
    let rig = Rig::stopped(two_devices(), Preferences::at(path));
    assert_eq!(rig.status().settings, settings);
    assert_eq!(rig.status().events, []);
    rig.state.launch_audio();
    assert_eq!(
        rig.mock.running().expect("a stream"),
        OpenConfig {
            device: "mock:b".to_owned(),
            as_default: false,
            sample_rate: 96_000,
            channels: 2,
            buffer: Some(256),
        }
    );
    rig.assert_consistent();
    let _ = std::fs::remove_dir_all(&dir);
}

/// 読めない設定ファイル (壊れている、知らない版) でも、起動は止まらない: 既定の設定で始めて、そう知らせる。
/// 設定ファイルに書けなくても、設定は通り、そう知らせる。
#[test]
fn a_corrupt_or_unwritable_preferences_file_is_reported_and_does_not_stop_the_app() {
    let dir = temp("corrupt");
    let path = dir.join("preferences.json");
    for text in [
        "{\"format\":\"aoto-pre",
        "{\"format\":\"aoto-preferences\",\"version\":99,\"audio\":{}}",
    ] {
        std::fs::write(&path, text).expect("write");
        let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
        assert_eq!(rig.status().settings, AudioSettings::default());
        assert_eq!(kinds(&rig.status()), [AudioEventKind::PreferencesReset]);
        assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
        rig.state.launch_audio();
        assert_eq!(rig.status().state, AudioState::Running);
        assert_eq!(
            kinds(&rig.status()),
            [AudioEventKind::PreferencesReset, AudioEventKind::Started]
        );
        // あとから起きたことで、注意は消えない。
        assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
        rig.assert_consistent();
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
    // 書けない場所 (ファイルの下)。
    std::fs::write(&path, "x").expect("write");
    let rig = Rig::stopped(
        two_devices(),
        Preferences::at(path.join("under-a-file.json")),
    );
    rig.state.launch_audio();
    let report = rig.set(rate(96_000)).expect("the setting still applies");
    assert_eq!(report.status.settings.sample_rate, RateChoice::Hz(96_000));
    assert_eq!(rig.mock.running().expect("a stream").sample_rate, 96_000);
    // 書けなかったことは、依頼への答えにも入っている (書くのは、`App` の錠の外。答えは、書いたあとの状態)。
    assert_eq!(report.status, rig.status());
    assert_eq!(report.outcome, Some(AudioOutcome::Applied));
    let kinds = kinds(&report.status);
    assert_eq!(
        kinds[kinds.len() - 2..],
        [
            AudioEventKind::Reconfigured,
            AudioEventKind::PreferencesNotSaved
        ]
    );
    // (この場所は、読むこともできなかった。)
    assert_eq!(
        report.status.warnings,
        [
            AudioWarning::PreferencesReset,
            AudioWarning::PreferencesNotSaved
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 設定ファイルについての注意 (読めなかった・書けなかった) は、あとから何が起きても、設定ファイルに書けるまで出し続ける。
/// 出来事 (最近起きたことの並び) は押し出されるが、注意は押し出されない。
#[test]
fn a_preferences_warning_stays_until_a_save_succeeds() {
    let dir = temp("warnings");
    let path = dir.join("preferences.json");
    std::fs::write(&path, "garbage").expect("write");
    let rig = Rig::stopped(two_devices(), Preferences::at(path.clone()));
    rig.state.launch_audio();
    // 出来事が、覚えておく数を超えるまで起こす。
    for round in 0..AudioStatus::EVENTS {
        rig.ask(&Request::audio_restart()).expect("restart");
        rig.mock
            .set_rate("mock:a", if round % 2 == 0 { 44_100 } else { 96_000 });
        rig.after(STABLE_MS);
    }
    let status = rig.status();
    assert!(!kinds(&status).contains(&AudioEventKind::PreferencesReset));
    assert_eq!(status.warnings, [AudioWarning::PreferencesReset]);
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "garbage");
    // 断られた設定は、書かない: 注意は、そのまま。
    assert_eq!(
        rig.set(rate(12_345)),
        Err(AudioRefusalReason::UnsupportedSampleRate)
    );
    assert_eq!(rig.status().warnings, [AudioWarning::PreferencesReset]);
    // 設定が通って、書けた: 読めなかったファイルは置き換わり、注意は消える。画面にも、消えた状態が届く。
    rig.told();
    let report = rig.set(rate(96_000)).expect("96 kHz");
    assert_eq!(report.status.warnings, []);
    assert_eq!(rig.told().last().expect("told").warnings, []);
    assert_eq!(
        Preferences::at(path.clone())
            .load()
            .settings
            .audio
            .sample_rate,
        RateChoice::Hz(96_000)
    );

    // 書けなくなった (設定ファイルの場所が、フォルダになっている): 注意が出て、開き直しても、消えない。
    std::fs::remove_file(&path).expect("remove");
    std::fs::create_dir(&path).expect("dir");
    let report = rig.set(rate(48_000)).expect("48 kHz");
    assert_eq!(report.status.warnings, [AudioWarning::PreferencesNotSaved]);
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.after(STABLE_MS);
    assert_eq!(rig.status().warnings, [AudioWarning::PreferencesNotSaved]);
    // また書けるようになって、次の設定が書けたら、消える。
    std::fs::remove_dir(&path).expect("remove");
    let report = rig.set(rate(44_100)).expect("44.1 kHz");
    assert_eq!(report.status.warnings, []);
    assert_eq!(
        Preferences::at(path).load().settings.audio.sample_rate,
        RateChoice::Hz(44_100)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 音声の設定は、プロジェクトにも Undo の履歴にも入らない: revision も、未保存の印も、履歴の段も、保存したファイルも変わらない。
#[test]
fn no_audio_setting_ever_enters_the_project_file_or_the_undo_history() {
    let dir = temp("project");
    let file = dir.join("song.aoto");
    let rig = Rig::playing(vec![device("mock:a"), wide("mock:b", 4)]);
    let save = Request::Save {
        path: Some(file.clone()),
        overwrite: None,
        expected: Expected::NOTHING,
    };
    rig.edit(Command::TempoSet { bpm: 133.0 });
    handle(&rig.state, &save).expect("save");
    let saved = std::fs::read(&file).expect("read");
    let before = handle(&rig.state, &Request::Show).expect("show");
    let depths = |rig: &Rig| {
        let app = rig.state.app();
        let session = app.document().session();
        (
            session.undo_depth(),
            session.redo_depth(),
            session.position(),
        )
    };
    let history = depths(&rig);

    rig.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:b".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    })
    .expect("set");
    rig.set(pair("3/4")).expect("the pair");
    rig.ask(&Request::audio_restart()).expect("restart");
    rig.ask(&Request::AudioDevices).expect("devices");
    rig.mock.unplug("mock:b");
    rig.after(50);

    let after = handle(&rig.state, &Request::Show).expect("show");
    assert_eq!(
        (
            &after.project,
            after.revision,
            &after.runtime,
            after.dirty,
            &after.path
        ),
        (
            &before.project,
            before.revision,
            &before.runtime,
            false,
            &before.path
        )
    );
    assert_eq!(depths(&rig), history);
    // 2 つの設定と開き直しは、通し番号を 1 つずつ使う (読むだけの依頼と、ひとりでに起きたことは使わない)。
    assert_eq!(after.sequence, before.sequence + 3);
    handle(&rig.state, &save).expect("save");
    let resaved = std::fs::read(&file).expect("read");
    assert_eq!(resaved, saved);
    for word in ["audio", "sample_rate", "mock:", "buffer", "pair", "3/4"] {
        assert!(!String::from_utf8_lossy(&resaved).contains(word), "{word}");
    }
    // Undo が取り消すのは、編集 (テンポ)。音声の設定は、そのまま。
    let settings = rig.status().settings;
    rig.edit(Command::Undo);
    assert_ne!(
        handle(&rig.state, &Request::Show)
            .expect("show")
            .project
            .tempo,
        133.0
    );
    assert_eq!(rig.status().settings, settings);
    let _ = std::fs::remove_dir_all(&dir);
}
