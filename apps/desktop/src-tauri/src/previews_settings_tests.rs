//! 試し聞きの設定。

use super::*;

/// 設定は、アプリの設定ファイルに残る。範囲の外と、変えるもののない依頼は、何も変えない。
#[test]
fn the_settings_are_kept_and_bad_ones_are_refused() {
    let rig = Rig::new();
    let wanted = PreviewSettings {
        level_db: -20,
        on_choosing: true,
        follow_tempo: false,
    };
    let change = PreviewChange {
        level_db: Some(-20),
        on_choosing: Some(true),
        follow_tempo: None,
    };
    let report = rig.run(&Request::SoundPlaySet { change }).audio;
    assert_eq!(report.expect("audio").status.preview.settings, wanted);
    let kept = || Preferences::at(rig.dir.join("preferences.json")).load();
    assert_eq!(kept().settings.preview, wanted);
    for level in [1, -71] {
        assert_eq!(rig.refused(&level_of(level)), AudioRefusalReason::BadLevel);
    }
    let nothing = Request::SoundPlaySet {
        change: PreviewChange::default(),
    };
    assert_eq!(rig.refused(&nothing), AudioRefusalReason::EmptyChange);
    assert_eq!(rig.preview().settings, wanted);
    assert_eq!(kept().settings.preview, wanted);
    // 次の音は、その大きさで鳴る。
    rig.play_and_read(&rig.sound("a.wav", RATE, &[(4_800, 0.5)]));
    assert!(near(rig.pump(BLOCK)[400], at_level(0.5, -20.0)));
}

/// 曲に合わせるかも残り、ほかの設定を変えても変わらない。ファイルに書いた形は `preferences.rs` のテスト。
#[test]
fn following_the_song_is_kept_beside_the_other_settings() {
    let rig = Rig::new();
    let kept = || {
        let loaded = Preferences::at(rig.dir.join("preferences.json")).load();
        assert_eq!(loaded.warning, None);
        loaded.settings.preview
    };
    let follow = |on| Request::SoundPlaySet {
        change: PreviewChange {
            follow_tempo: Some(on),
            ..PreviewChange::default()
        },
    };
    rig.run(&follow(true));
    assert!(kept().follow_tempo);
    rig.run(&level_of(-20));
    assert!(kept().follow_tempo && kept().level_db == -20);
    rig.run(&follow(false));
    assert!(!kept().follow_tempo && kept().level_db == -20);
}
