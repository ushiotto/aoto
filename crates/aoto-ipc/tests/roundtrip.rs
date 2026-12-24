#![cfg(test)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Mutex;

use aoto_core::{Command, Project, Session};
use aoto_ipc::{send, serve, Request, Response};

fn temp_socket(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aoto-test-{tag}-{}.sock", std::process::id()))
}

fn start(tag: &str) -> PathBuf {
    let path = temp_socket(tag);
    let session = Mutex::new(Session::new(Project::demo()));
    serve(&path, move |request| {
        let mut s = session.lock().expect("lock");
        match request {
            Request::Show => Response::Ok(s.project().clone()),
            Request::Dispatch { command } => match s.dispatch(&command) {
                Ok(()) => Response::Ok(s.project().clone()),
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
    let Response::Ok(after) = send(&path, &Request::Dispatch { command }).expect("send") else {
        panic!("expected ok");
    };
    assert_eq!(after.tracks[1].playing, Some(3));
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
