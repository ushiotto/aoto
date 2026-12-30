//! 本物のデバイス (音は出さない)。

use super::*;

/// 本物の既定の出力デバイスを、無音の文書で 3 秒未満だけ開く (開く・開き直す・バッファを変える)。音は出ない (何も鳴らしていない空のプロジェクト)。
/// ふだんは走らせない: `cargo test -p aoto-desktop -- --ignored real_default_device`。
/// 書き出すのは、レート・バッファ・チャンネル数だけ (デバイスの名前は、書かない)。
#[test]
#[ignore = "本物の音声デバイスを開く (無音)。手で走らせる"]
fn real_default_device_opens_silently_and_closes() {
    use crate::audio_devices::Cpal;

    let started = std::time::Instant::now();
    let audio = Controller::new(Cpal::default(), Preferences::nowhere(), move || {
        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
    });
    // 空のプロジェクト: トラックも、鳴っているクリップもない。
    let state = AppState::starting_from(Session::default(), audio, Err(NO_RECOVERY));
    let listed = handle(&state, &Request::AudioDevices).expect("devices");
    let devices = listed.audio.expect("audio").devices.expect("a list");
    // `App` の錠を持つ時間を測る: どの操作も、錠を持ったまま、流れを止めて (止まったと確かめて) 開く。
    // 設定ファイルへの書き込みは、錠の外 (ここでは、書く場所が無い)。
    let timed = |what: &str, run: &dyn Fn()| {
        let before = std::time::Instant::now();
        run();
        let held = before.elapsed();
        eprintln!("smoke: the App lock was held for {held:?} by {what}");
        held
    };
    let mut longest = timed("the first open", &|| state.launch_audio());
    let mut slowest_tick = std::time::Duration::ZERO;
    let mut ticks = |count: usize| {
        for _ in 0..count {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let before = std::time::Instant::now();
            state.tick_audio();
            slowest_tick = slowest_tick.max(before.elapsed());
        }
    };
    ticks(6);
    longest = longest.max(timed("audio_restart (stop, confirm, open)", &|| {
        handle(&state, &Request::audio_restart()).expect("restart");
    }));
    ticks(6);
    longest = longest.max(timed("audio_set (stop, confirm, open)", &|| {
        handle(
            &state,
            &Request::audio_set(AudioChange {
                buffer: Some(BufferChoice::Frames(256)),
                ..AudioChange::default()
            }),
        )
        .expect("set");
    }));
    ticks(6);
    eprintln!(
        "smoke: the longest hold was {longest:?}; the slowest of 18 idle ticks (one read of the device's rate) took {slowest_tick:?}"
    );
    let status = state.audio.lock().expect("lock").status();
    eprintln!(
        "smoke: {} output device(s) listed; state {:?}; xruns {}; events {:?}",
        devices.len(),
        status.state,
        status.xruns,
        status
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>()
    );
    if let Some(stream) = &status.stream {
        eprintln!(
            "smoke: opened at {} Hz, {} channel(s), buffer {:?} frames, follows the default: {}",
            stream.sample_rate, stream.channels, stream.buffer_frames, stream.follows_default
        );
    }
    drop(state);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
    assert_eq!(status.state, AudioState::Running);
}
