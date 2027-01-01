//! 長びいている保存。

use aoto_ipc::Request;
use serde_json::{json, Value};

use super::{expecting, open, run, saved_elsewhere, step, tempo, whole, Place, JOBS, NOW};

/// 答えないディスクに保存している途中。画面から、やめさせる。
pub fn script() -> Value {
    let mut place = Place::new("saving");
    let song = place.song();
    saved_elsewhere(&song, 126.0);
    // 受け取るだけで、書かない。
    let (storer, _stores) = std::sync::mpsc::channel();
    let mut app = place.start(NOW).with_storer(storer);
    open(&mut app, &song);
    tempo(&mut app, 128.0);
    let save = Request::Save {
        path: None,
        overwrite: None,
        expected: expecting(&app.view()),
    };
    let job = run(&mut app, &save).started.expect("a running save");
    app.save_takes_long(job);
    let start = app.view();
    place.name_run(&job.to_string(), JOBS);
    let cancelled = step(&mut place, &mut app, &Request::JobCancel { job: Some(job) });
    json!({ "start": place.settle(&whole(&start)), "steps": [cancelled] })
}
