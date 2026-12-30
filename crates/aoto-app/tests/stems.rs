//! ステムの書き出し ([`aoto_app::Rendering`] の `stems`): ファイルの名前と中身、レポート、断り方。

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use aoto_app::{Disk, Leveling, RenderError, Rendered, Rendering, Span, WavFormat};
use aoto_core::{Command, LaunchQuantize, Session};
use aoto_file::{Before, ExportError, Progress};
use aoto_ipc::ExportTail;
use aoto_pcm::Samples;

/// テスト 1 つぶんの、空のフォルダ。
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let own = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoto-stems-{}-{own}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        Self(dir)
    }

    fn entries(&self, of: &str) -> Vec<String> {
        let entries = std::fs::read_dir(self.0.join(of)).expect("list").flatten();
        let mut names: Vec<_> = entries
            .map(|own| own.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `names` のトラックが、どれも鳴っているセッション。
fn band(names: &[&str]) -> Session {
    let mut session = Session::default();
    // 古いファイルには、いまは付けられない名前 (制御文字) もある。前に通った編集として当てる。
    let mut run = |command: Command| {
        let done = session.replay(&command, None);
        done.unwrap_or_else(|error| panic!("{command:?}: {error}"));
    };
    run(Command::LaunchSetQuantize {
        quantize: LaunchQuantize::None,
    });
    run(Command::SceneAdd {
        name: "S".to_owned(),
    });
    for (at, name) in names.iter().enumerate() {
        let track = (at + 1).into();
        run(Command::TrackAdd {
            name: (*name).to_owned(),
        });
        run(Command::ClipSet {
            track,
            scene: 1.into(),
            name: "C".to_owned(),
        });
        run(Command::NoteAdd {
            track,
            scene: 1.into(),
            pitch: 40,
            start: 0.0,
            length: 1.0,
            velocity: 100,
        });
        run(Command::ClipLaunch {
            track,
            scene: 1.into(),
        });
    }
    session
}

fn render(session: &Session, out: &Path, stems: bool) -> Result<Rendered, RenderError> {
    render_until(session, out, stems, &Arc::default())
}

fn render_until(
    session: &Session,
    out: &Path,
    stems: bool,
    progress: &Arc<Progress>,
) -> Result<Rendered, RenderError> {
    let order = Rendering {
        out,
        span: Span::Launched { bars: 1.0 },
        tail: ExportTail::Silent { limit: 1.0 },
        click: true,
        sample_rate: 8_000,
        format: WavFormat::F32,
        stems,
        aim: Leveling::default(),
        dither: false,
    };
    let from = (session.project(), None);
    let own = (progress, Before::at(out));
    order.write(Disk, from, session.runtime(), &Samples::NONE, own)
}

/// ミックスは、ステムなしの書き出しと 1 バイトも違わない。どのファイルも同じ長さ。同じ名前や、ファイル名に書けない名前でも、全部そろう。
#[test]
fn the_folder_holds_the_same_mix_and_one_file_for_each_track() {
    let folder = Folder::new();
    let long = "長".repeat(120);
    let session = band(&["Kick", "Kick", "a/b:c\\d\n", "  ", &long]);
    let (mix, out) = (folder.0.join("mix.wav"), folder.0.join("stems"));
    let plain = render(&session, &mix, false).expect("the mix");
    let done = render(&session, &out, true).expect("the stems");
    assert_eq!(done.mix, plain.mix);
    assert_eq!((plain.stems.len(), done.stems.len()), (0, 5));
    let names = folder.entries("stems");
    let expected = [
        "00 Master.wav",
        "01 Kick.wav",
        "02 Kick.wav",
        "03 a_b_c_d.wav",
        "04.wav",
    ];
    assert_eq!(names[..5], expected);
    assert_eq!(names[5], format!("05 {}.wav", "長".repeat(66)));
    let read = |name: &str| std::fs::read(out.join(name)).expect("read");
    assert_eq!(read("00 Master.wav"), std::fs::read(&mix).expect("read"));
    assert!(names
        .iter()
        .all(|name| read(name).len() == read("00 Master.wav").len()));
    assert_eq!(read("01 Kick.wav"), read("02 Kick.wav"));
}

/// 何分も鳴らす前に断る。断っても、やめても、何も残らない。
#[test]
fn what_cannot_be_written_leaves_nothing() {
    let folder = Folder::new();
    let session = band(&["Kick"]);
    let file = render(&session, &folder.0.join("stems.WAV"), true);
    assert!(matches!(file, Err(RenderError::StemsNeedFolder { .. })));
    let out = folder.0.join("stems");
    let progress = Arc::new(Progress::default());
    assert!(progress.cancel());
    assert!(render_until(&session, &out, true, &progress).is_err());
    assert_eq!(folder.entries("."), [""; 0]);

    std::fs::create_dir(&out).expect("a folder of the user");
    let there = render(&session, &out, true);
    let is_refused = matches!(there, Err(RenderError::File(ExportError::Exists { .. })));
    assert!(is_refused, "{there:?}");
    assert_eq!(folder.entries("."), ["stems"]);
    assert_eq!(folder.entries("stems"), [""; 0]);
}
