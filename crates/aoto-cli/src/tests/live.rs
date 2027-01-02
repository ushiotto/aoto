//! 起動中のアプリに頼んだあと。

use super::*;

/// 受け付けられたのに開けなかった設定は、成功として返さない: 終了コードは 1 で、種類と、いまの音声の状態が付く。
#[test]
fn a_reverted_audio_setting_is_reported_as_a_failure_with_its_kind_and_the_status() {
    let report: aoto_ipc::AudioReport = serde_json::from_value(serde_json::json!({
        "outcome": "reverted",
        "status": {
            "serial": 2, "state": "running",
            "settings": { "device": "default", "sample_rate": "default", "buffer": "default" },
            "stream": null, "xruns": 0, "retry": null,
            "events": [{ "serial": 2, "kind": "reverted" }], "warnings": [],
            "monitoring": { "state": "off", "latency_ms": null, "underruns": 0, "overruns": 0, "turn": 0 },
            "preview": { "settings": { "level_db": -12, "on_choosing": false }, "sound": null }
        }
    }))
    .expect("a report");
    let (line, code) = failure_report(&CliError::AudioReverted(Box::new(report)));
    assert_eq!(code, EXIT_FAILED);
    let line: serde_json::Value = serde_json::from_str(&line).expect("json");
    assert_eq!(line["kind"], "audio_reverted");
    assert_eq!(line["audio"]["outcome"], "reverted");
    assert_eq!(line["audio"]["status"]["events"][0]["kind"], "reverted");
    assert!(line["error"]
        .as_str()
        .expect("text")
        .contains("NOT changed"));
}

/// `project` を開いたアプリの答え (何も鳴っていない)。
fn opened(project: &Path) -> Answer {
    Answer {
        playhead: aoto_ipc::Playhead::AT_START,
        reductions: Vec::new(),
        long_sounds: aoto_ipc::LongSounds::default(),
        aftermath: aoto_core::Aftermath::default(),
        view: aoto_app::execute_on_file(project, &Request::Show).expect("load"),
        path: Some(project.to_owned()),
        dirty: false,
        document: DocumentId::named(b"mock"),
        sequence: 0,
        recovery: Vec::new(),
        recovery_bytes: 0,
        protection: aoto_ipc::Protection::Protected,
        recovered: None,
        not_reopened: None,
        audio: None,
        job: None,
        started: None,
        files: Box::default(),
    }
}

/// 録音の答えを、録音の進みの順に返すアプリ。
fn follow(
    states: &[Option<RecordState>],
    until: Until,
    last: Option<&serde_json::Value>,
) -> Followed {
    let project = temp("follow-take").holding("song.aoto");
    let mut answers: std::collections::VecDeque<Answer> = states
        .iter()
        .map(|state| {
            let mut answer = opened(&project);
            answer.files.recording = state.map(|state| {
                serde_json::from_value(serde_json::json!({
                    "take": "00000000000000a1.0", "state": state, "document": "00000000000000a1.0",
                    "track": 1, "scene": 1, "sample_rate": 48_000, "channels": 1, "frames": 0,
                }))
                .expect("a recording")
            });
            if state.is_none() {
                let last = last.cloned().map(serde_json::from_value);
                answer.files.take = last.map(|last| Box::new(last.expect("a result")));
            }
            answer
        })
        .collect();
    let first = answers.pop_front().expect("an answer");
    let answers = std::cell::RefCell::new(answers);
    let ask = |request: &Request| {
        assert!(
            matches!(request, Request::TakeStatus { take } if take == "00000000000000a1.0"),
            "結果は、名前で尋ねる: {request:?}"
        );
        answers.borrow_mut().pop_front().ok_or_else(|| {
            let source = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
            CliError::AppUnreachable {
                path: PathBuf::from("/gone"),
                elsewhere: Vec::new(),
                source: source.into(),
            }
        })
    };
    let mut lines = Vec::new();
    let mut progress = |now: Progress| lines.push(now.text());
    let answer = follow_take(&ask, first, &mut progress, until);
    let left = answers.borrow().len();
    Followed {
        answer,
        lines,
        left,
    }
}

struct Followed {
    answer: Result<Answer, CliError>,
    lines: Vec<String>,
    /// 尋ねずに残った答えの数。
    left: usize,
}

/// `record-start` は、入力が届き始めるまで。`record-stop` は、行き先が決まるまで。
#[test]
fn a_recording_is_followed_until_it_can_start_or_has_ended() {
    use RecordState::{Finishing, Opening, Publishing, Waiting};
    let result = |frames: u64, refusal: bool| {
        let mut result = serde_json::json!({
            "take": "00000000000000a1.0", "fate": { "state": "nothing" }, "frames": frames,
            "sample_rate": 48_000, "summary": null, "gaps": [],
        });
        if refusal {
            result["refusal"] = serde_json::json!({ "reason": "input_lost", "message": "gone" });
        }
        result
    };
    let begins = [Some(Opening), Some(Opening), Some(Waiting), None];
    let started = follow(&begins, Until::Begun, None);
    let recording = started.answer.expect("started").files.recording;
    assert_eq!(recording.expect("recording").state, Waiting);
    assert_eq!((started.lines.len(), started.left), (3, 1));
    assert_eq!(started.lines[2], Progress::Over.text());

    // 終わりかけは、始まったことにならない: 結果まで待って、断りを伝える。
    let refused = [Some(Opening), Some(Finishing), None];
    let refused = follow(&refused, Until::Begun, Some(&result(0, true)));
    assert!(matches!(
        refused.answer,
        Err(CliError::App(Failure::Audio { .. }))
    ));
    assert_eq!(refused.left, 0);
    // 始まる前に、ほかの人が終えた。
    let stopped = follow(
        &[Some(Opening), None],
        Until::Begun,
        Some(&result(0, false)),
    );
    assert!(matches!(
        stopped.answer,
        Err(CliError::App(Failure::Cancelled { .. }))
    ));

    let states = [Some(Finishing), Some(Publishing), None];
    let settled = |last: &serde_json::Value| follow(&states, Until::Settled, Some(last)).answer;
    let answer = settled(&result(480, true)).expect("音があれば、断りがあっても結果");
    assert_eq!(answer.files.take.expect("a result").frames, 480);
    // 何も録れずに断られたら、失敗。
    assert!(matches!(
        settled(&result(0, true)),
        Err(CliError::App(Failure::Audio { .. }))
    ));
    assert!(settled(&result(0, false)).is_ok());
}

/// 演奏を曲に並べられなかった `song-record-stop` は、成功に見えない。
#[test]
fn a_performance_that_could_not_be_laid_is_a_failure() {
    let mut answer = opened(&temp("not-laid").holding("song.aoto"));
    let mut result = serde_json::json!({
        "turn": 1, "document": "00000000000000a1.0", "end": "asked", "from": 0.0, "to": 4.0,
        "placed": 0, "from_copies": 0, "left_out": 0, "knobs": 0, "changed": false, "revision": 0,
    });
    let mut with = |result: &serde_json::Value| {
        answer.files.song_recorded =
            Some(serde_json::from_value(result.clone()).expect("a result"));
        laid(answer.clone())
    };
    assert!(with(&result).is_ok());
    result["problem"] = "the song is full".into();
    let error = with(&result).expect_err("not laid");
    let (line, code) = failure_report(&error);
    assert_eq!(code, EXIT_FAILED);
    let line: serde_json::Value = serde_json::from_str(&line).expect("json");
    assert_eq!(line["kind"], "not_laid");
    assert!(line["error"].to_string().contains("the song is full"));
}

/// 結果を聞けなかったら、「分からない」(終了コード 3) と、どの録音かを言う。別の録音の結果で済ませない。
#[test]
fn a_recording_whose_end_was_not_heard_is_unknown_and_named() {
    let unknown = |answer: Result<Answer, CliError>| {
        let error = answer.expect_err("分からないはず");
        let (line, code) = failure_report(&error);
        assert_eq!(code, EXIT_OUTCOME_UNKNOWN, "{line}");
        assert!(line.contains("00000000000000a1.0"), "{line}");
        assert!(line.contains("take-list"), "{line}");
    };
    let states = [Some(RecordState::Finishing), Some(RecordState::Publishing)];
    unknown(follow(&states, Until::Settled, None).answer);

    // アプリは動いているが、もう忘れている。最初の答えにあるのは、別の録音の結果。
    let mut first = opened(&temp("forgotten-take").holding("song.aoto"));
    first.files.recording = Some(
        serde_json::from_value(serde_json::json!({
            "take": "00000000000000a1.0", "state": "finishing", "document": "00000000000000a1.0",
            "track": 1, "scene": 1, "sample_rate": 48_000, "channels": 1, "frames": 0,
        }))
        .expect("a recording"),
    );
    let other = serde_json::json!({
        "take": "00000000000000b2.0", "fate": { "state": "nothing" }, "frames": 0,
        "sample_rate": 48_000, "summary": null, "gaps": [],
    });
    first.files.take = Some(serde_json::from_value(other).expect("a result"));
    let ask = |_: &Request| {
        Err(CliError::App(Failure::NoSuchTake {
            message: String::new(),
        }))
    };
    unknown(follow_take(&ask, first, &mut |_| (), Until::Settled));
}

/// `record-stop` は、名前を書けばその 1 つ、書かなければ、入力の録音と弾いた音の両方が終わるまで待つ。
#[test]
fn stopping_waits_for_every_recording_it_was_asked_to_end() {
    let project = temp("follow-both").holding("song.aoto");
    let audio = "00000000000000a1.0";
    let going = |answer: &mut Answer, state: &str| {
        answer.files.recording = Some(
            serde_json::from_value(serde_json::json!({
                "take": audio, "state": state, "document": audio,
                "track": 1, "scene": 1, "sample_rate": 48_000, "channels": 1, "frames": 9,
            }))
            .expect("a recording"),
        );
    };
    let playing = |answer: &mut Answer| {
        answer.files.note_recording = Some(
            serde_json::from_value(serde_json::json!({
                "take": "notes-1", "document": audio, "track": 2, "scene": 1,
                "over": false, "begun": true, "notes": 3, "stopping": true,
            }))
            .expect("notes"),
        );
    };
    let stop = |wanted: Option<&str>, problem: Option<&str>| {
        let mut first = opened(&project);
        going(&mut first, "recording");
        playing(&mut first);
        let asked = std::cell::RefCell::new(Vec::new());
        let ask = |request: &Request| {
            let Request::TakeStatus { take } = request else {
                panic!("{request:?}");
            };
            asked.borrow_mut().push(take.clone());
            let mut answer = opened(&project);
            if take == "notes-1" {
                let mut own = serde_json::json!({
                    "take": "notes-1", "document": audio, "track": 2, "end": "asked", "scene": 1,
                    "notes": 3, "as_asked": true, "new_scene": false, "left_out": 0, "lost": 0,
                    "bent": false, "revision": 4,
                });
                if let Some(problem) = problem {
                    own["problem"] = problem.into();
                }
                answer.files.note_recorded = Some(serde_json::from_value(own).expect("a result"));
                going(&mut answer, "finishing");
            } else {
                let own = serde_json::json!({
                    "take": audio, "fate": { "state": "nothing" }, "frames": 9,
                    "sample_rate": 48_000, "summary": null, "gaps": [],
                });
                answer.files.take = Some(serde_json::from_value(own).expect("a result"));
            }
            Ok(answer)
        };
        let done = follow_stop(&ask, first, wanted, &mut |_| ()).map(|_| ());
        (asked.into_inner(), done.is_ok())
    };
    let both = vec!["notes-1".to_owned(), audio.to_owned()];
    assert_eq!(stop(None, None), (both.clone(), true));
    assert_eq!(
        stop(Some("notes-1"), None),
        (vec!["notes-1".to_owned()], true)
    );
    assert_eq!(stop(Some(audio), None), (vec![audio.to_owned()], true));
    assert_eq!(stop(None, Some("no room")), (both, false));
}

#[test]
fn an_app_that_cannot_be_found_may_be_another_version() {
    let folder = temp("no-app");
    let socket = folder.join("none.sock");
    let error = run_with(&live(&["track-add", "Bass"]), &socket)
        .expect_err("no app")
        .to_string();
    for part in [
        "A different version of the app may be running",
        &format!(
            "IPC protocol {}",
            aoto_ipc::protocol_name(aoto_ipc::PROTOCOL_VERSION)
        ),
        &*socket.to_string_lossy(),
    ] {
        assert!(error.contains(part), "{error:?} lacks {part:?}");
    }
}

/// 保存の競合が、始まったと答えたあとで見つかっても、CLI が出すものは、すぐに断られたときと同じ: 同じ 1 行 (見つけた版が付く) と、
/// 同じ終了コード。終わるまでは、終わったと言わない。
#[test]
fn a_conflict_at_the_late_end_of_a_save_is_reported_like_one_at_once() {
    let folder = temp("late-conflict");
    let project = folder.join("song.aoto");
    let job = aoto_ipc::JobId::fresh();
    let conflict = || Failure::Conflict {
        message: "the file changed".to_owned(),
        found: Some(aoto_ipc::FileIdentity {
            bytes: 12,
            sha256: "ab".repeat(32),
        }),
    };
    let save = Request::Save {
        path: Some(project.clone()),
        overwrite: None,
        expected: aoto_ipc::Expected::NOTHING,
    };
    let socket = folder.join("socket");
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let server = aoto_ipc::serve(&socket, move |request| {
        let mut answer = opened(&project);
        match request {
            Request::Save { .. } => answer.started = Some(job),
            Request::JobStatus { job: wanted } => {
                assert_eq!(wanted, job);
                // 1 度めは、まだ書いている。
                if asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                    return aoto_ipc::Response::Error(conflict());
                }
                answer.job = Some(Box::new(aoto_ipc::Job {
                    id: job,
                    kind: aoto_ipc::JobKind::Save,
                    state: aoto_ipc::JobState::Running,
                    done_bytes: 0,
                    total_bytes: None,
                    found: None,
                }));
                answer.files.saving = Some(aoto_ipc::Saving {
                    job,
                    path: "/drive/song.aoto".to_owned(),
                });
            }
            other => panic!("{other:?}"),
        }
        aoto_ipc::Response::Ok(Box::new(answer))
    })
    .expect("a server");
    let mut lines = Vec::new();
    let late = crate::live::run_live(&socket, &save, &mut |progress| {
        if let Progress::Going(line) = progress {
            lines.push(line.to_owned());
        }
    });
    drop(server);
    let late = failure_report(&late.expect_err("a conflict"));
    assert_eq!(lines, ["save: still writing to /drive/song.aoto"]);
    assert_eq!(late, failure_report(&CliError::App(conflict())));
    assert!(late.0.contains(&"ab".repeat(32)), "{}", late.0);
}

/// `driven` は、起動中のアプリでは、いま鳴っている値 (`heard`) も言う。マクロは、その位置。位置が分からなければ、しまってある値だけ。
#[test]
fn what_a_line_moves_is_said_with_the_value_that_is_heard() {
    let project = temp("heard").holding("song.aoto");
    let on_file = |args: &[&str]| {
        let cli = Cli {
            project: project.to_path_buf(),
            live: false,
            ..live(args)
        };
        serde_json::from_str::<serde_json::Value>(&run(&cli).expect("command")).expect("json")
    };
    on_file(&["track-add", "Lead"]);
    on_file(&["rack-group", "1", "2", "3"]);
    on_file(&["macro-add", "1", "1"]);
    let range = ["--from", "0", "--to", "40"];
    on_file(&[&["macro-map", "1", "1.1", "2", "drive_db"][..], &range].concat());
    let shown = on_file(&["envelope-set", "1", "song", "macro/1.1", "0:0", "8:1"]);
    let stored = |own: &serde_json::Value| own["stored"].as_f64().expect("a number");
    let driven = shown["driven"].as_array().expect("driven");
    assert_eq!(driven.len(), 2, "{shown}");
    assert!(driven.iter().all(|own| own.get("heard").is_none()));

    let mut answer = opened(&project);
    answer.playhead.beats = 2.0;
    let said = |answer: &Answer| {
        let shown = crate::run::Answered::of(aoto_ipc::Shown::from(answer.clone()));
        serde_json::to_value(shown).expect("json")["driven"].clone()
    };
    assert!(said(&answer)[0].get("heard").is_none());
    answer.playhead.at_ms = Some(1);
    let now = said(&answer);
    assert_eq!([&now[0]["heard"], &now[1]["heard"]], [10.0, 0.25]);
    assert_eq!(now[1]["target"]["type"], "macro");
    assert_eq!(stored(&now[0]), stored(&driven[0]));
    answer.playhead.pending = true;
    assert!(said(&answer)[0].get("heard").is_none());
}
