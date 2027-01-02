//! 画面のスクリーンショット用の台本 (`apps/desktop/visual/scripts/audio.ts`)。

use super::*;

/// 画面のスクリーンショット (apps/desktop/visual) が使う、音声の台本 1 つ: 最初の状態と一覧、依頼とその答えの並び。
/// 答えは、ここで `Controller` がテスト用のデバイスの層に対して出したもの。ブラウザの中の偽の API は、それを返すだけ。
fn audio_script(rig: &Rig, steps: &[Request]) -> serde_json::Value {
    // 鍵盤 2 台: 1 台は弾いてあり、もう 1 台は使わない。画面は、欄を開いたときに `midi_status` で読む。
    let midi = midi::mock::Mock::with(&["keys", "pads"]);
    rig.state
        .midi()
        .connect(Ok(Box::new(midi.clone()) as Box<dyn midi::Backend>));
    let only = aoto_ipc::MidiInputs::Only(vec!["keys".to_owned()]);
    rig.ask(&Request::midi_set(only)).expect("inputs");
    midi.play("keys", 1, &[0x90, 60, 100, 60, 0, 0xB0, 1, 64]);
    let midi = Some(rig.state.midi().status());
    let devices = rig.ask(&Request::AudioDevices).expect("devices");
    let report = AudioReport { midi, ..devices };
    let steps: Vec<serde_json::Value> = steps
        .iter()
        .map(|request| match handle(&rig.state, request) {
            Ok(view) => {
                // 画面は、状態と一緒に一覧も受け取っておく (偽の API は、次に一覧を読まれたときにも、これを返す)。
                let answered = view.audio.expect("音声の依頼への答え");
                let listed = rig.ask(&Request::AudioDevices).expect("devices");
                let report = AudioReport {
                    devices: listed.devices,
                    inputs: listed.inputs,
                    midi: report.midi.clone(),
                    ..answered
                };
                serde_json::json!({ "request": request, "report": report })
            }
            Err(error) => serde_json::json!({ "request": request, "error": error.to_string() }),
        })
        .collect();
    serde_json::json!({ "report": report, "steps": steps })
}

/// 台本に出すデバイス (名前は、画面に出る)。
fn named(id: &str, name: &str, sample_rate: u32) -> AudioDevice {
    AudioDevice {
        name: name.to_owned(),
        sample_rate,
        ..device(id)
    }
}

/// 入力の音が聞こえているところ。
fn heard_input(devices: Vec<AudioDevice>) -> Rig {
    let rig = Rig::stopped(devices, Preferences::nowhere());
    rig.mock.plug_input("built-in microphone", 1, 48_000);
    rig.state.launch_audio();
    rig.edit(Command::AudioTrackAdd {
        name: "Voice".to_owned(),
    });
    let track = handle(&rig.state, &Request::Show).expect("show").project;
    rig.edit(Command::TrackSetMonitor {
        track: track.tracks.len().into(),
        monitor: aoto_core::Monitor::In,
    });
    let document = handle(&rig.state, &Request::Show).expect("show").document;
    rig.ask(&Request::MonitorListen {
        listening: true,
        turn: Some(0),
        expected: Expected {
            document: Some(document),
            ..Expected::NOTHING
        },
    })
    .expect("listen");
    for block in 100..150u64 {
        let now = block * 10_000_000;
        let speaker = aoto_recording::Speaker::leaves_at(now + 8_000_000);
        rig.mock.pump_out(480, speaker);
        let reached = aoto_recording::Microphone::reached_at(now - 4_000_000);
        rig.mock.hear(&[0.25; 480], reached);
        if block % 5 == 0 {
            rig.after(50);
        }
    }
    assert_eq!(rig.status().monitoring.state, aoto_ipc::MonitorState::On);
    rig
}

/// 見つけた音 (文書の台本 `sounds_imported` の Amen) を鳴らしたところ。台本には、その場所の音として書く。
fn heard_sound(devices: Vec<AudioDevice>, name: &str, parts: &[(usize, f32)]) -> serde_json::Value {
    let rig = Rig::stopped(devices, Preferences::nowhere());
    let _rung = rig.state.audio().previews().0.connect();
    rig.state.launch_audio();
    let folder = aoto_cases::Folder::new("heard");
    let path = folder.join(name);
    let sound = crate::preview_tests::wav(48_000, parts);
    std::fs::write(&path, sound).expect("wav");
    rig.ask(&Request::SoundPlay {
        path: path.clone(),
        seen: None,
        over: false,
    })
    .expect("play");
    let errand = rig.state.audio().previews().0.next().expect("an errand");
    crate::previews::preview_through(&rig.state.audio, errand);
    rig.mock.pump(4_800);
    rig.after(50);
    let mut script = audio_script(&rig, &[]);
    script["report"]["status"]["preview"]["sound"]["path"] =
        "/Users/demo/Music/shared/Breaks/174 bpm/Amen.wav".into();
    std::fs::remove_file(path).expect("remove");
    script
}

/// 台本 `script` のどの状態でも、長い音 2 つがうまくいっていないことにしたもの。
fn with_long_troubles(mut script: serde_json::Value) -> serde_json::Value {
    let trouble = |name: &str, digest, late_ms, unread| aoto_ipc::LongTrouble {
        name: name.to_owned(),
        content: aoto_core::Identity::from_digest(1 << 30, [digest; 32]),
        late_ms,
        unread,
    };
    let told = aoto_ipc::LongSounds {
        drive: aoto_ipc::LongDrive::NotAnswering,
        troubles: vec![
            trouble("DJ set.wav", 1, 420, None),
            trouble("live.wav", 2, 0, Some(aoto_ipc::SampleStatus::Missing)),
        ],
    };
    let told = serde_json::to_value(told).expect("json");
    script["report"]["status"]["long_sounds"] = told.clone();
    for step in script["steps"].as_array_mut().expect("steps") {
        step["report"]["status"]["long_sounds"] = told.clone();
    }
    script
}

/// 聞くのをやめて、渡したものが制御側へ返るまで進める: 残したまま片づけると、解放するのがコールバックになる。
fn leave_input(rig: &Rig) {
    let request = Request::MonitorListen {
        listening: false,
        turn: None,
        expected: Expected::NOTHING,
    };
    rig.ask(&request).expect("leave");
    for block in 200..230u64 {
        let speaker = aoto_recording::Speaker::leaves_at(block * 10_000_000);
        rig.mock.pump_out(480, speaker);
        rig.after(50);
    }
}

fn audio_scripts_text() -> String {
    let devices = || {
        vec![
            named("mock:built-in", "Built-in Output", 48_000),
            AudioDevice {
                channels: 8,
                ..named("mock:interface", "USB Audio Interface", 44_100)
            },
        ]
    };
    // 画面が送る依頼は、いつも 4 項目とも書いてある (apps/desktop/src/logic/audio.ts)。
    let all = |device: DeviceChoice, sample_rate: RateChoice, buffer: BufferChoice, pair: &str| {
        Request::audio_set(AudioChange {
            device: Some(device),
            sample_rate: Some(sample_rate),
            buffer: Some(buffer),
            pair: Some(pair.parse().expect("pair")),
            input: aoto_ipc::InputChange::default(),
        })
    };
    // 既定の出力で動いている。サンプルレートを選び、デバイスを固定する。
    let running = Rig::stopped(devices(), Preferences::nowhere());
    running.state.launch_audio();
    let running = audio_script(
        &running,
        &[
            all(
                DeviceChoice::Default,
                RateChoice::Hz(96_000),
                BufferChoice::Default,
                "1/2",
            ),
            all(
                DeviceChoice::Id("mock:interface".to_owned()),
                RateChoice::Hz(96_000),
                BufferChoice::Default,
                "1/2",
            ),
        ],
    );
    // 固定したデバイスが抜かれて、止まっている。開き直しても、まだいない。既定についていくことにすれば、鳴る。
    let lost = Rig::stopped(devices(), Preferences::nowhere());
    lost.state.launch_audio();
    lost.set(AudioChange {
        device: Some(DeviceChoice::Id("mock:interface".to_owned())),
        sample_rate: Some(RateChoice::Hz(96_000)),
        buffer: Some(BufferChoice::Frames(256)),
        pair: None,
        input: aoto_ipc::InputChange::default(),
    })
    .expect("fix");
    for _ in 0..3 {
        lost.mock.xrun();
    }
    lost.mock.unplug("mock:interface");
    lost.after(50);
    let lost = audio_script(
        &lost,
        &[
            Request::audio_restart(),
            all(
                DeviceChoice::Default,
                RateChoice::Hz(96_000),
                BufferChoice::Frames(256),
                "1/2",
            ),
        ],
    );
    // 8 チャンネルのデバイスに固定して、3/4 に出している。5/6 に替える。
    let pairs = Rig::stopped(devices(), Preferences::nowhere());
    pairs.state.launch_audio();
    pairs.set(device_id("mock:interface")).expect("fix");
    pairs.set(pair("3/4")).expect("3/4");
    let pairs = audio_script(
        &pairs,
        &[all(
            DeviceChoice::Id("mock:interface".to_owned()),
            RateChoice::Default,
            BufferChoice::Default,
            "5/6",
        )],
    );
    // 3/4 を選んであるのに、2 チャンネルのデバイスへ移って、1/2 に出ている。
    let missing = Rig::stopped(devices(), Preferences::nowhere());
    missing.mock.set_default("mock:interface");
    missing.state.launch_audio();
    missing.set(pair("3/4")).expect("3/4");
    missing.mock.unplug("mock:interface");
    missing.after(50);
    let missing = audio_script(&missing, &[]);
    // 入力が 2 台。4 チャンネルのほうの 3/4 を録り、ずらしてある。既定のマイク (1 チャンネル) に替える: 無いチャンネルは、同じ依頼で 1 に戻す。
    let input = Rig::stopped(devices(), Preferences::nowhere());
    input.mock.plug_input("built-in microphone", 1, 48_000);
    input.mock.plug_input("usb audio interface", 4, 44_100);
    input.state.launch_audio();
    let recording = |input| AudioChange {
        input,
        ..AudioChange::default()
    };
    input
        .set(recording(aoto_ipc::InputChange {
            device: Some(DeviceChoice::Id("usb audio interface".to_owned())),
            channels: Some("3/4".parse().expect("channels")),
            offset_frames: Some(-128),
        }))
        .expect("an input");
    let input = audio_script(
        &input,
        &[Request::audio_set(recording(aoto_ipc::InputChange {
            device: Some(DeviceChoice::Default),
            channels: Some("1".parse().expect("channels")),
            offset_frames: None,
        }))],
    );
    let rig = heard_input(devices());
    let monitoring = audio_script(&rig, &[]);
    leave_input(&rig);
    // 聞いている途中で、入力が抜けた。
    let rig = heard_input(devices());
    rig.mock.input_fault(Fault::DeviceLost);
    rig.after(50);
    let deaf = audio_script(&rig, &[]);
    leave_input(&rig);
    // CLI が `midi-learn` で、マスターの音量に割り当てるつまみを待っている。
    let rig = Rig::stopped(devices(), Preferences::nowhere());
    rig.state.launch_audio();
    let target = "master_volume".parse().expect("target");
    rig.ask(&Request::midi_learn(Some(target))).expect("learn");
    let learning = audio_script(&rig, &[]);
    // 長い音の続きが、間に合わなかったか、読めない。
    let rig = Rig::stopped(devices(), Preferences::nowhere());
    rig.state.launch_audio();
    let rate = all(
        DeviceChoice::Default,
        RateChoice::Hz(96_000),
        BufferChoice::Default,
        "1/2",
    );
    let long = with_long_troubles(audio_script(&rig, &[rate]));
    // 見つけた音が鳴っている。もう 1 つは、大きすぎて手前で止まった。
    let heard = heard_sound(devices(), "heard.wav", &[(48_000, 0.5)]);
    let too_loud = heard_sound(devices(), "loud.wav", &[(2_400, 0.5), (2_400, 100.0)]);
    format!(
        "// This file was generated by apps/desktop/src-tauri/src/audio_tests.rs (scripts/update-visual.sh). Do not edit this file manually.\n\
         import type {{ AudioScript }} from \"../stage\";\n\n\
         export const AUDIO_SCRIPTS = {{\n  running: {running},\n  lost: {lost},\n  pairs: {pairs},\n  missing: {missing},\n  input: {input},\n  monitoring: {monitoring},\n  deaf: {deaf},\n  learning: {learning},\n  heard: {heard},\n  too_loud: {too_loud},\n  long: {long},\n}} satisfies Record<string, AudioScript>;\n"
    )
}

/// 音声の台本 (apps/desktop/visual/scripts/audio.ts) は、いまの `Controller` が出す答えと同じ。
/// ほかの台本 (`aoto-harness/tests/gui_scripts.rs`) と同じく、手で書き換えない: `scripts/update-visual.sh` で作り直す。
#[test]
fn the_audio_script_for_the_screenshots_matches_the_controller() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../visual/scripts/audio.ts");
    let actual = audio_scripts_text();
    if std::env::var_os("AOTO_UPDATE_GUI_SCRIPTS").is_some() {
        std::fs::write(&path, &actual).expect("write the audio script");
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == actual,
        "\n画面のスクリーンショット用の音声の台本 (apps/desktop/visual/scripts/audio.ts) が、いまの音声の持ち主の答えと違います。\n\
         音声の状態・依頼・台本 (apps/desktop/src-tauri/src/audio_tests.rs) を変えたなら、macOS で scripts/update-visual.sh を実行し、\n\
         台本と画像の差分をコミットしてください。\n"
    );
}
