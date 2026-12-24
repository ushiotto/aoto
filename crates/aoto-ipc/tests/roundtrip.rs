#![cfg(test)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Mutex;

use aoto_core::{Command, Session};
use aoto_ipc::{send, serve, Request, Response};

fn temp_socket(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aoto-test-{tag}-{}.sock", std::process::id()))
}

fn start(tag: &str) -> PathBuf {
    let path = temp_socket(tag);
    let session = Mutex::new(Session::demo());
    serve(&path, move |request| {
        let mut s = session.lock().expect("lock");
        match request {
            Request::Show => Response::Ok(s.view()),
            Request::Dispatch {
                command,
                expected_revision,
            } => match s.dispatch_expecting(&command, expected_revision) {
                Ok(()) => Response::Ok(s.view()),
                Err(e) => Response::Error(e.to_string()),
            },
            Request::New | Request::Open { .. } | Request::Save { .. } => {
                Response::Error("no files in this test".to_owned())
            }
        }
    })
    .expect("serve");
    path
}

#[test]
fn commands_reach_the_running_session() {
    let path = start("cmd");
    let command = Command::ClipLaunch {
        track: 2.into(),
        scene: 3.into(),
    };
    let request = Request::Dispatch {
        command,
        expected_revision: None,
    };
    let Response::Ok(after) = send(&path, &request).expect("send") else {
        panic!("expected ok");
    };
    // 起動は再生の状態だけを変える。プロジェクトの revision は進まない。
    let bass = &after.project.tracks[1];
    assert_eq!(
        after.runtime.playing_clip(bass),
        bass.clips[2].as_ref(),
        "{:?}",
        after.runtime
    );
    assert_eq!(after.revision.get(), 0);
    assert_eq!(after.runtime.revision().get(), 1);
    assert_eq!(
        send(&path, &Request::Show).expect("show"),
        Response::Ok(after)
    );
}

#[test]
fn errors_come_back_and_the_server_keeps_running() {
    let path = start("err");
    let bad = Request::Dispatch {
        command: Command::TrackRemove { track: 99.into() },
        expected_revision: None,
    };
    assert_eq!(
        send(&path, &bad).expect("send"),
        Response::Error("track 99 does not exist".to_owned())
    );

    let mut stream = UnixStream::connect(&path).expect("connect");
    stream.write_all(b"not json\n").expect("write");
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).expect("read");
    assert!(line.contains("bad request"), "{line}");

    assert!(matches!(send(&path, &Request::Show), Ok(Response::Ok(_))));
}

#[test]
fn a_second_server_on_the_same_socket_is_refused() {
    let path = start("dup");
    assert!(serve(&path, |_| Response::Error("unused".to_owned())).is_err());
}

#[test]
fn a_request_can_expect_a_revision_and_old_clients_need_not_send_one() {
    let path = start("rev");
    let dispatch = |expected: Option<u64>| Request::Dispatch {
        command: Command::TempoSet { bpm: 140.0 },
        expected_revision: expected.map(Into::into),
    };
    // revision のない依頼は、これまでと同じ 1 行。
    let plain = r#"{"op":"dispatch","command":{"type":"tempo_set","bpm":140.0}}"#;
    assert_eq!(serde_json::to_string(&dispatch(None)).expect("json"), plain);
    assert_eq!(
        serde_json::from_str::<Request>(plain).expect("parse"),
        dispatch(None)
    );

    assert!(matches!(
        send(&path, &dispatch(Some(0))),
        Ok(Response::Ok(view)) if view.revision.get() == 1
    ));
    let Ok(Response::Error(message)) = send(&path, &dispatch(Some(0))) else {
        panic!("a stale request was accepted");
    };
    assert!(
        message.contains("revision 1") && message.contains("expected revision 0"),
        "{message}"
    );
    assert!(matches!(
        send(&path, &Request::Show),
        Ok(Response::Ok(view)) if view.revision.get() == 1 && view.project.tempo == 140.0
    ));
}
