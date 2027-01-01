//! 依頼を実行する側 1 つぶんのフォルダと、答えから、側ごとに違うものを除くこと。

use super::*;

/// 文書の操作に出てくる場所の名前: 保存できる 2 つ、開けない中身のもの、フォルダがないもの。
/// 実行する側 ([`Side`]) ごとに、別のフォルダの中の場所になる。
pub(crate) const NAMES: [&str; 4] = ["a.aoto", "b.aoto", "garbage.aoto", "no-such-folder/c.aoto"];

/// 取り込める音声ファイル。中身は違う。
pub(crate) const KICK: &str = "kick.wav";

pub(crate) const HAT: &str = "hat.wav";
/// 表に切れる音。
pub(crate) const TONE: &str = "- tone.wav";

pub(crate) const TUNE: &str = "tune.mid";

/// 書き出した MIDI ファイル。
pub(crate) const TUNE_OUT: &str = "written.mid";

/// トラックが 1 つで、チャンネル 1 に、四分音符 1 つ (96 tick) の MIDI ファイル。
pub(crate) const TUNE_BYTES: &[u8] =
    b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x64\x60\x80\x3c\x00\x00\xff\x2f\x00";

/// 48 kHz モノラルの、無音の WAV の中身。
pub(crate) fn wav(frames: usize) -> Vec<u8> {
    wav_of(&vec![0.0; frames])
}

/// 480 フレームで 1 周する波の、WAV の中身。表に切れる。
fn tone() -> Vec<u8> {
    let saw = |at: u16| f32::from(at % 480) / 480.0 - 0.5;
    wav_of(&(0..4_800).map(saw).collect::<Vec<_>>())
}

fn wav_of(samples: &[f32]) -> Vec<u8> {
    let bytes = std::io::Cursor::new(Vec::new());
    let mut writer =
        aoto_audiofile::WavWriter::new(bytes, 1, 48_000, aoto_audiofile::Format::I16).expect("wav");
    writer.write(samples).expect("write");
    writer.finish().expect("finish").into_inner()
}

/// 音のフォルダと、その中の音。
pub(crate) const SOUNDS: &str = "sounds here";

pub(crate) const SOUND: &str = "Deep Hat.wav";

/// ライブラリに選ぶフォルダを置くところ。
pub(crate) const SHELVES: &str = "shelves";

/// どの側も最初に開く、デモのプロジェクト。
pub(crate) const SEED: &str = "seed.aoto";

/// ディスクにあるファイル (側のフォルダから見た名前) と、その中身。
pub(crate) type Files = BTreeMap<PathBuf, Vec<u8>>;

/// 依頼を実行する側 1 つぶんのフォルダ。開く・保存する場所は、側ごとに別のファイルになる
/// (同じファイルを順に使うと、片方が書き損ねても、もう片方が書いた中身で隠れる)。
pub(crate) struct Side {
    pub(crate) dir: PathBuf,
}

impl Side {
    pub(crate) fn new(dir: PathBuf) -> Self {
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("garbage.aoto"), "not json").expect("garbage");
        std::fs::create_dir(dir.join(FOUND)).expect("found");
        std::fs::create_dir(dir.join(SHELVES)).expect("shelves");
        let sounds = dir.join(SOUNDS);
        std::fs::create_dir(&sounds).expect("sounds");
        for (name, frames) in [(SOUND, 30), ("Hat.wav", 40)] {
            std::fs::write(sounds.join(name), wav(frames)).expect("wav");
        }
        let settings = dir.with_extension("settings");
        std::fs::create_dir_all(&settings).expect("settings");
        for (name, frames) in [(KICK, 10), (HAT, 20)] {
            std::fs::write(dir.join(name), wav(frames)).expect("wav");
        }
        std::fs::write(dir.join(TONE), tone()).expect("tone");
        std::fs::write(dir.join(TUNE), TUNE_BYTES).expect("midi");
        aoto_file::save(
            &dir.join(SEED),
            &Session::demo(),
            aoto_file::Belief::Unchecked,
        )
        .expect("seed");
        Self { dir }
    }

    /// この側のライブラリ。設定ファイルは、側の場所が書いてあって中身が同じにならないので、外に置く。
    pub(crate) fn library(&self) -> LibraryHome {
        let setting = self.dir.with_extension("settings").join("library.json");
        LibraryHome::chosen_in(&setting, self.dir.join("library"))
    }

    /// この側の、音のフォルダの設定と索引。外に置くのは、ライブラリの設定と同じ理由。
    pub(crate) fn sounds(&self) -> SoundHome {
        SoundHome::at(&self.dir.with_extension("settings").join("sounds"))
    }

    /// この側の、キーの割り当て。
    pub(crate) fn keys(&self) -> KeyHome {
        KeyHome::at(&self.dir.with_extension("settings").join("keys.json"))
    }

    pub(crate) fn homes(&self) -> Homes {
        Homes {
            library: Ok(self.library()),
            sounds: Ok(self.sounds()),
            keys: Ok(self.keys()),
        }
    }

    /// 表の「いま並んでいるもの」([`listed_now`]) を、この側の索引にある音 `path` の、本物のしるしにする。
    pub(crate) fn sound_seen(&self, path: &Path, seen: &SoundSeen) -> SoundSeen {
        if seen.0 != listed_now().0 {
            return seen.clone();
        }
        let page = self
            .sounds()
            .search(&Query::default(), &Progress::default());
        let path = std::fs::canonicalize(self.dir.join(path)).expect("a sound");
        let sounds = page.expect("search").0.sounds;
        let found = sounds.into_iter().find(|sound| sound.path == path);
        SoundSeen(found.map_or_else(String::new, |it| it.seen.as_str().to_owned()))
    }

    /// 表の「1 つめのページの続き」([`listed_now`]) を、この側の本物の印にする。
    pub(crate) fn sound_next(&self, after: &SoundCursor) -> SoundCursor {
        if after.0 != listed_now().0 {
            return after.clone();
        }
        let first = Query {
            limit: Some(1),
            ..Query::default()
        };
        let page = self.sounds().search(&first, &Progress::default());
        SoundCursor(page.expect("search").0.next.unwrap_or_default())
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 切る音の場所を、作業フォルダの中に。
    fn cut_here(&self, order: &TableCutOrder) -> TableCutOrder {
        let mut order = order.clone();
        if let TableSource::File { path, .. } = &mut order.source {
            *path = self.dir.join(&*path);
        }
        order
    }

    /// 見つけた音を読む依頼の、場所としるし。
    fn listed_here(&self, request: &Request) -> Request {
        let mut own = request.clone();
        if let Request::SoundOutline { path, seen } | Request::SoundTempo { path, seen } = &mut own
        {
            *seen = self.sound_seen(path, seen);
            *path = self.dir.join(&*path);
        }
        own
    }

    /// 依頼の中の場所 (名前) を、この側のフォルダの中の場所にする。
    pub(crate) fn resolve(&self, request: &Request) -> Request {
        match request {
            Request::Open { .. }
            | Request::SoundFolderAdd { .. }
            | Request::SoundPlay { .. }
            | Request::AssetLocate { .. }
            | Request::MidiRead { .. } => {
                let mut own = request.clone();
                if let Request::Open { path, .. }
                | Request::SoundFolderAdd { path, .. }
                | Request::SoundPlay { path, .. }
                | Request::AssetLocate { path, .. }
                | Request::MidiRead { path } = &mut own
                {
                    *path = self.dir.join(&*path);
                }
                own
            }
            Request::Save {
                path,
                overwrite,
                expected,
            } => Request::Save {
                path: path.as_deref().map(|path| self.dir.join(path)),
                overwrite: overwrite.as_ref().map(|identity| self.what_is_in(identity)),
                expected: *expected,
            },
            Request::AssetImport {
                path,
                into,
                seen,
                expected,
            } => Request::AssetImport {
                path: self.dir.join(path),
                into: into.clone(),
                seen: seen.as_ref().map(|seen| self.sound_seen(path, seen)),
                expected: *expected,
            },
            // 外すのは、並んでいる場所 (リンクをたどり終えたもの)。
            Request::SoundFolderRemove { path, expected } => Request::SoundFolderRemove {
                path: std::fs::canonicalize(&self.dir).expect("dir").join(path),
                expected: *expected,
            },
            Request::SoundSearch {
                query,
                limit,
                after,
            } => Request::SoundSearch {
                query: query.clone(),
                limit: *limit,
                after: after.as_ref().map(|after| self.sound_next(after)),
            },
            Request::SoundOutline { .. } | Request::SoundTempo { .. } => self.listed_here(request),
            Request::Export { order } => Request::Export {
                order: ExportOrder {
                    out: self.dir.join(&order.out),
                    ..order.clone()
                },
            },
            // どの側にも、まだ何もない場所。
            Request::LibrarySet { folder, expected } => Request::LibrarySet {
                folder: folder
                    .as_ref()
                    .map(|folder| self.dir.join(SHELVES).join(folder)),
                expected: *expected,
            },
            Request::AssetCollect { folder, expected } => Request::AssetCollect {
                folder: self.dir.join(folder),
                expected: *expected,
            },
            Request::MidiExport { order } => Request::MidiExport {
                order: MidiExportOrder {
                    out: self.dir.join(&order.out),
                    ..order.clone()
                },
            },
            Request::AssetsImport { order, expected } => Request::AssetsImport {
                order: SeveralOrder {
                    files: order.files.iter().map(|path| self.dir.join(path)).collect(),
                    ..order.clone()
                },
                expected: *expected,
            },
            Request::TableCut { order, expected } => Request::TableCut {
                order: self.cut_here(order),
                expected: *expected,
            },
            Request::MidiImport { order, expected } => Request::MidiImport {
                order: MidiOrder {
                    path: self.dir.join(&order.path),
                    ..order.clone()
                },
                expected: *expected,
            },
            Request::Show
            | Request::JobStatus { .. }
            | Request::JobCancel { .. }
            | Request::AssetVerify
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::AssetUnused
            | Request::SampleOutline { .. }
            | Request::TableOutline { .. }
            | Request::ClipDetail { .. }
            | Request::ClipTempo { .. }
            | Request::LineDetail { .. }
            | Request::AssetPurge { .. }
            | Request::AssetRestore { .. }
            | Request::Dispatch { .. }
            | Request::Batch { .. }
            | Request::Touch { .. }
            | Request::New { .. }
            | Request::Recover { .. }
            | Request::RecoveryDiscard { .. }
            | Request::Quit { .. }
            | Request::AudioStatus
            | Request::AudioDevices
            | Request::Meters
            | Request::AudioSet { .. }
            | Request::AudioRestart { .. }
            | Request::MidiStatus
            | Request::MidiSet { .. }
            | Request::MidiSend { .. }
            | Request::MidiLearn { .. }
            | Request::PadPlay { .. }
            | Request::ClipHear { .. }
            | Request::MonitorListen { .. }
            | Request::SoundStop
            | Request::MeterReset
            | Request::SoundPlaySet { .. }
            | Request::RecordStart { .. }
            | Request::RecordStop { .. }
            | Request::SongRecordStart { .. }
            | Request::SongRecordStop { .. }
            | Request::SongRecordCancel { .. }
            | Request::TakeStatus { .. }
            | Request::TakeList
            | Request::TakeRecover { .. }
            | Request::TakeDiscard { .. }
            | Request::PresetList
            | Request::Keys
            | Request::KeysSet { .. }
            | Request::KeysReset { .. }
            | Request::SoundFolders
            | Request::SoundScan { .. }
            | Request::PresetLoad { .. } => request.clone(),
            Request::PresetSave { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. } => self.looking_at(request.clone()),
        }
    }

    /// 表の「いま並んでいるもの」([`listed_now`]) を、この側のライブラリに並ぶ、本物のしるしにする。
    pub(crate) fn looking_at(&self, mut request: Request) -> Request {
        let slot = match &mut request {
            Request::PresetSave {
                name, overwrite, ..
            } => overwrite.as_mut().map(|seen| (&*name, seen)),
            Request::PresetRename { from, seen, .. } => Some((&*from, seen)),
            Request::PresetDelete { name, seen, .. } => Some((&*name, seen)),
            _ => None,
        };
        let Some((name, seen)) = slot.filter(|(_, seen)| **seen == listed_now()) else {
            return request;
        };
        let library = self.library().library().expect("a library");
        let listing = library.list(&aoto_file::Progress::default()).expect("list");
        // 並ばない名前には、どれのものでもないしるし。
        let found = listing.entries.into_iter().find(|it| it.name == *name);
        let token = found.and_then(|it| it.seen);
        seen.0 = token.map_or_else(|| "0".to_owned(), |it| it.as_str().to_owned());
        request
    }

    /// 表の「このファイルにいまある版」([`what_is_in`]) を、この側のそのファイルの、本物の指紋にする。
    pub(crate) fn what_is_in(&self, identity: &FileIdentity) -> FileIdentity {
        let Some(name) = identity.sha256.strip_prefix(WHAT_IS_IN) else {
            return identity.clone();
        };
        // ファイルに対する側には、そのファイルがない (保存は、起動中のアプリにしかできない)。
        match aoto_file::identity_at(&self.dir.join(name)).expect("read") {
            Some(found) => FileIdentity {
                bytes: found.bytes(),
                sha256: found.sha256(),
            },
            None => FileIdentity {
                bytes: 0,
                sha256: "0".repeat(64),
            },
        }
    }

    /// エラーの文や文書の場所と、プリセットのしるし (ファイルの実体から決まる) を、どの側でも同じ書き方にする。
    pub(crate) fn neutral(&self, text: &str) -> String {
        let text = text.replace(&*self.dir.to_string_lossy(), "<side>");
        ["\"seen\": \"", "\"next\": \""]
            .iter()
            .fold(text, |text, mark| {
                let mut parts = text.split(mark);
                let head = parts.next().unwrap_or_default().to_owned();
                parts.fold(head, |text, part| {
                    let (_, rest) = part.split_once('"').expect("a closed string");
                    text + mark + "<seen>\"" + rest
                })
            })
    }

    /// この側のフォルダの下にあるファイルすべて (lock ファイルも) と、その中身。
    pub(crate) fn files(&self) -> Files {
        fn walk(root: &Path, dir: &Path, found: &mut Files) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let name = path.strip_prefix(root).expect("inside").to_owned();
                    found.insert(name, std::fs::read(&path).expect("read"));
                }
            }
        }
        let mut found = Files::new();
        walk(&self.dir, &self.dir, &mut found);
        found
    }

    /// いまのファイルすべて。ただし、依頼の前 (`before`) にはなかった、`locked` の排他のためのファイルは数えない
    /// (失敗した依頼がディスクに残してよいのは、それだけ)。
    pub(crate) fn files_but_a_new_lock(&self, before: &Files, locked: &Path) -> Files {
        let name = locked.file_name().expect("file name").to_string_lossy();
        let lock = locked.with_file_name(format!(".{name}.lock"));
        let lock = lock.strip_prefix(&self.dir).expect("inside");
        let mut now = self.files();
        if !before.contains_key(lock) && now.get(lock).is_some_and(Vec::is_empty) {
            now.remove(lock);
        }
        now
    }
}

/// 文書の、どの側でも同じになるはずの中身 (場所は、側のフォルダから見たもの)。
pub(crate) type Snapshot = (Session, Generation, bool, Option<String>);

pub(crate) fn snapshot(side: &Side, document: &Document) -> Snapshot {
    (
        document.session().clone(),
        document.generation(),
        document.dirty(),
        document
            .path()
            .map(|path| side.neutral(&path.to_string_lossy())),
    )
}

/// 保存したら書かれる中身。
pub(crate) fn saved_form(session: &Session) -> Vec<u8> {
    aoto_file::format::encode(session)
        .expect("encode")
        .into_bytes()
}

pub(crate) fn cli(target: &[&str], arguments: &[String]) -> Cli {
    let words = std::iter::once("aoto")
        .chain(target.iter().copied())
        .chain(arguments.iter().map(String::as_str));
    Cli::try_parse_from(words).unwrap_or_else(|error| {
        panic!(
            "CLI が読めない書き方です: {arguments:?}\n{error}\n\
             crates/aoto-cli/src/parity/words.rs と words/ を、CLI の書き方に合わせてください。"
        )
    })
}

/// CLI の出力から、プロジェクトと revision だけを取り出す (再生の状態と通し番号は、起動中のアプリにしかない。
/// 文書の名前は、アプリとファイルで別のもの)。
pub(crate) fn saved_part(output: &str) -> serde_json::Value {
    let mut json: serde_json::Value = serde_json::from_str(output).expect("json");
    for key in [
        // 探したフォルダは、側ごとに別の場所。
        "asset_help",
        "asset_folder",
        "runtime",
        // クリップのエンベロープが動かしている値は、鳴っているあいだだけある (曲の線は、ファイルでも動かしている)。
        "driven",
        // 再生位置は、再生の状態 (ファイルでは、いつも曲の頭)。
        "playhead",
        "document",
        "sequence",
        "recovery",
        "recovery_bytes",
        "protection",
        "recovered",
        "path",
        "dirty",
        "job",
    ] {
        json[key].take();
    }
    json
}

/// 読むだけの依頼の [`saved_part`]。いちばん新しい編集がほかに起こしたこと ([`Aftermath`]) も除く: 次の編集まで残るのは
/// 起動中のアプリだけで、ファイルは読み直すたびに忘れる。項目の名前は型から取るので、項目を足しても、ここは変わらない。
pub(crate) fn saved_part_of_a_reading(output: &str) -> serde_json::Value {
    let mut json = saved_part(output);
    let after: Aftermath = serde_json::from_str(output).expect("what the edit did besides");
    let after = serde_json::to_value(after).expect("json");
    for item in after.as_object().expect("items").keys() {
        json.as_object_mut().expect("an answer").remove(item);
    }
    json
}

/// 文書の名前の、出どころの部分 (アプリの起動ごと・ファイルごとに違う)。
pub(crate) fn origin(document: DocumentId) -> String {
    let name = document.to_string();
    name.split('.').next().expect("an origin").to_owned()
}

/// 出どころを、どの側でも同じ書き方にする (世代は残す)。
pub(crate) fn without_origin(text: &str, document: DocumentId) -> String {
    text.replace(&origin(document), "<origin>")
}

/// [`without_origin`] を通した文の中の、文書 `document` の名前を、どの側でも同じ書き方にする (世代も消す)。
pub(crate) fn without_document(text: &str, document: DocumentId) -> String {
    text.replace(
        &without_origin(&document.to_string(), document),
        "<document>",
    )
}
