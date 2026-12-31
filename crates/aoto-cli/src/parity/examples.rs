//! 決まった依頼の並び ([`table`])。1 つの続きの話なので、順番どおりの章に分けてある。前の章が作ったものを、あとの章が使う。

use super::*;

mod assets;
mod devices;
mod documents;
mod files;
mod launching;
mod library;
mod notes;
mod pads;
mod places;
mod racks;
mod requests;
mod slicing;
mod song;
mod sound;

pub(crate) use requests::*;

/// 決まった依頼の並びと、それぞれが通るかどうか。どの variant も 1 度は通り、失敗する依頼も挟まる。
/// 空のプロジェクトから始めて、トラック 1・シーン 1・そのクリップとノートを作りながら進む。
pub(crate) fn table() -> Vec<(Request, bool)> {
    [
        slicing::slicing(),
        slicing::table_cuts(),
        sound::sound(),
        assets::assets(),
        pads::pads(),
        devices::devices(),
        devices::mixing(),
        devices::master_devices(),
        notes::notes(),
        files::files(),
        files::audio_clips(),
        files::audio_fades(),
        launching::launching(),
        launching::envelopes(),
        racks::racks(),
        racks::moved_racks(),
        places::places(),
        song::song(),
        song::times(),
        song::playing(),
        documents::premises(),
        library::library(),
        documents::endings(),
    ]
    .concat()
}

/// 表の、通るコマンド。
fn ok(command: Command) -> (Request, bool) {
    (dispatch(command), true)
}

/// 表の、断られるコマンド。
fn no(command: Command) -> (Request, bool) {
    (dispatch(command), false)
}

fn last<T: Copy>(values: &[T]) -> T {
    values.last().copied().expect("a value")
}

fn save_with(name: Option<&str>, overwrite: Option<FileIdentity>) -> Request {
    Request::Save {
        path: name.map(PathBuf::from),
        overwrite,
        expected: Expected::NOTHING,
    }
}

fn save(name: Option<&str>) -> Request {
    save_with(name, None)
}

fn recover(journal: DocumentId, force: bool) -> Request {
    Request::Recover {
        journal,
        force,
        expected: Expected::NOTHING,
    }
}

fn discard(journal: DocumentId) -> Request {
    Request::RecoveryDiscard {
        journal,
        expected: Expected::NOTHING,
    }
}

fn open(name: &str) -> Request {
    Request::Open {
        path: name.into(),
        expected: Expected::NOTHING,
    }
}

fn bass() -> Command {
    Command::TrackAdd {
        name: "Bass".to_owned(),
    }
}

fn note_add() -> Command {
    Command::NoteAdd {
        track: 1.into(),
        scene: 1.into(),
        pitch: 60,
        start: 0.0,
        length: 1.0,
        velocity: 100,
    }
}

fn scene_add() -> Command {
    Command::SceneAdd {
        name: "S".to_owned(),
    }
}

fn clip_set() -> Command {
    Command::ClipSet {
        track: 1.into(),
        scene: 1.into(),
        name: "C".to_owned(),
    }
}

fn audio_set(change: AudioChange) -> Request {
    Request::audio_set(change)
}
