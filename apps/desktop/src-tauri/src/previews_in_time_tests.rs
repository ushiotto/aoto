//! 曲のテンポに合わせる試し聞き。音そのものの確かめは `aoto-app/src/in_time_tests.rs`。

use aoto_core::Bpm;
use aoto_ipc::{OwnSpeed, PreviewTempo, TempoSource};

use super::*;

fn follow(on: bool) -> Request {
    Request::SoundPlaySet {
        change: PreviewChange {
            follow_tempo: Some(on),
            ..PreviewChange::default()
        },
    }
}

fn song_at(bpm: f64) -> Request {
    Request::Dispatch {
        command: Command::TempoSet { bpm },
        expected: Expected::default(),
        gesture: None,
    }
}

fn from_name(from: f64, song: f64) -> PreviewTempo {
    let bpm = |value| Bpm::new(value).expect("a tempo");
    PreviewTempo::Followed {
        from: bpm(from),
        by: TempoSource::Name,
        song: bpm(song),
    }
}

/// 鳴った長さ (フレーム)。
fn length(rig: &Rig) -> usize {
    let out = rig.pump(RATE as usize * 2);
    let last = out.iter().rposition(|value| value.abs() > 1e-4);
    last.map_or(0, |last| last + 1)
}

/// 入れれば、曲のテンポで鳴り、そう言う。切れば、いままでどおりで、何も言わない。
#[test]
fn a_preview_follows_the_song_only_when_it_is_told_to() {
    let rig = Rig::new();
    let sound = rig.sound("Loop 150bpm.wav", RATE, &[(RATE as usize / 2, 0.5)]);
    rig.play_and_read(&sound);
    assert_eq!(rig.sound_now().tempo, None);
    let as_it_is = length(&rig);
    assert!(as_it_is.abs_diff(24_000) < 100, "{as_it_is}");
    rig.run(&follow(true));
    for (song, wanted) in [(120.0, 30_000), (150.0, 24_000), (200.0, 18_000)] {
        rig.run(&song_at(song));
        rig.play_and_read(&sound);
        assert_eq!(rig.sound_now().tempo, Some(from_name(150.0, song)));
        let heard = length(&rig);
        assert!(heard.abs_diff(wanted) < 100, "{song}: {heard}");
        rig.tick(50);
        assert_eq!(rig.sound_now().state, PreviewState::Ended);
    }
    rig.run(&follow(false));
    rig.play_and_read(&sound);
    assert_eq!(rig.sound_now().tempo, None);
    assert_eq!(length(&rig), as_it_is);
}

/// 鳴っている途中で、曲のテンポや設定を変えても、鳴っている音は変わらない: 次に鳴らす音から効く。
#[test]
fn a_change_counts_from_the_next_sound() {
    let rig = Rig::new();
    let sound = rig.sound("Loop 150bpm.wav", RATE, &[(RATE as usize / 2, 0.5)]);
    rig.run(&follow(true));
    rig.play_and_read(&sound);
    rig.pump(BLOCK);
    rig.run(&song_at(200.0));
    rig.run(&follow(false));
    assert_eq!(rig.sound_now().tempo, Some(from_name(150.0, 120.0)));
    let rest = length(&rig);
    assert!(rest.abs_diff(30_000 - BLOCK) < 100, "{rest}");
}

/// テンポの分からない音は、もとの速さで鳴り、わけを言う。
#[test]
fn a_sound_without_a_tempo_says_that_it_plays_at_its_own_speed() {
    let rig = Rig::new();
    let sound = rig.sound("Hit.wav", RATE, &[(4_800, 0.5)]);
    rig.run(&follow(true));
    rig.play_and_read(&sound);
    let told = rig.sound_now().tempo;
    assert!(
        matches!(
            told,
            Some(PreviewTempo::Own {
                why: OwnSpeed::NoTempo { .. }
            })
        ),
        "{told:?}"
    );
    assert!(length(&rig).abs_diff(4_800) < 100);
}

/// 伸ばした音も、0 dBFS を超えるところの手前で止まる。
#[test]
fn a_stretched_sound_is_judged_by_what_comes_out() {
    let rig = Rig::new();
    let parts = [(RATE as usize / 4, 0.1), (RATE as usize / 4, 8.0)];
    let sound = rig.sound("Loud 150bpm.wav", RATE, &parts);
    rig.run(&follow(true));
    rig.play_and_read(&sound);
    let out = rig.pump(RATE as usize);
    assert!(out.iter().all(|value| value.abs() <= 1.0));
    assert!(out.iter().any(|value| *value != 0.0));
    rig.tick(50);
    assert_eq!(rig.sound_now().state, PreviewState::TooLoud);
}

/// 長い音を鳴らしている途中で止めると、読むスレッドも返り、次の音が鳴る。
#[test]
fn a_stop_ends_the_rendering_too() {
    let mut rig = Rig::new();
    rig.with_thread();
    rig.run(&follow(true));
    let long = rig.sound("Long 150bpm.wav", RATE, &[(RATE as usize * 20, 0.5)]);
    let next = rig.sound("Next 150bpm.wav", RATE, &[(4_800, 0.5)]);
    rig.play(&long);
    rig.wait(|rig| rig.sound_now().tempo.is_some());
    rig.run(&Request::SoundStop);
    rig.wait(|rig| rig.state.audio().previews().0.reading.is_none());
    assert_eq!(rig.sound_now().state, PreviewState::Ended);
    rig.play(&next);
    rig.wait(|rig| {
        rig.pump(BLOCK);
        rig.tick(5);
        let now = rig.sound_now();
        now.path == next && now.state == PreviewState::Ended
    });
    assert_eq!(rig.sound_now().tempo, Some(from_name(150.0, 120.0)));
}

/// 設定は残る。入れていなければ、ファイルに書かない: 前の aoto が、設定を読めなくならない。
#[test]
fn the_setting_is_kept_and_an_older_app_can_read_the_file_without_it() {
    let rig = Rig::new();
    let file = rig.dir.join("preferences.json");
    let text = || std::fs::read_to_string(&file).expect("preferences");
    rig.run(&follow(true));
    assert!(text().contains("\"follow_tempo\":true"), "{}", text());
    assert!(
        Preferences::at(file.clone())
            .load()
            .settings
            .preview
            .follow_tempo
    );
    rig.run(&level_of(-20));
    rig.run(&follow(false));
    assert!(
        text().contains("-20") && !text().contains("follow_tempo"),
        "{}",
        text()
    );
}
