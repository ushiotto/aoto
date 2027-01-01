//! 依頼 1 つを 3 通りに実行して比べる、続きの手順 ([`Rig::step`])。

use super::*;

/// 依頼の前の、2 つのアプリとディスク。
struct Before {
    live: Document,
    direct: Document,
    files: Files,
    view: aoto_ipc::View,
}

/// 2 つのアプリで実行し終えた依頼と、そのあと。
struct Turn<'r> {
    request: &'r Request,
    on_live: Request,
    arguments: Vec<String>,
    live_document: DocumentId,
    before: Before,
    /// `--live` の答えから、側ごとに違うものを除いたもの。
    from_cli: Result<String, String>,
    now: Document,
    files: Files,
    view: aoto_ipc::View,
    is_audio: bool,
    is_export: bool,
    is_keys: bool,
}

fn neutral(side: &Side, text: &str, document: DocumentId) -> String {
    without_origin(&side.neutral(text), document)
}

impl Rig {
    /// 依頼を 1 つ、3 通りに実行して比べる。返すのは、起動中のアプリで通ったかどうか。
    /// 依頼が「いまの文書」を前提にしていたら、それぞれの側の、いまの文書の名前にして実行する。
    pub(crate) fn step(&mut self, request: &Request) -> Result<bool, TestCaseError> {
        let _alone =
            matches!(request, Request::AssetPurge { .. }).then(crate::tests::without_children);
        let turn = self.run_on_both_apps(request)?;
        self.check_what_changed(&turn)?;
        // 終える依頼が通ったアプリは、もう変更を受けない。続きの依頼を試すために、終えられなかったことにして戻す。
        self.live.app().resume();
        self.direct.resume();

        self.run_on_the_file(&turn)?;
        let passed = turn.from_cli.is_ok();
        self.keep_the_file_beside_the_app(&turn, passed)?;
        // どの依頼のあとも (編集の直後も、失敗した依頼のあとも)、ファイルモードのファイルは、
        // 起動中のアプリがいま保存したら書く中身と 1 バイトも違わない。
        prop_assert_eq!(
            String::from_utf8_lossy(&self.file_bytes()).into_owned(),
            String::from_utf8_lossy(&saved_form(turn.now.session())).into_owned(),
            "aoto {:?}: ファイルモードが書いた中身 (履歴を含む) が、起動中のアプリの中身と違います\n{}",
            turn.arguments,
            FIX
        );
        Ok(passed)
    }

    /// `--live` と、`App::execute` での直の実行。状態も、答えも、ディスクも、同じになる。
    fn run_on_both_apps<'r>(&mut self, request: &'r Request) -> Result<Turn<'r>, TestCaseError> {
        let live_document = self.live.app().document().id();
        let on_live = aim(&self.live_side.resolve(request), live_document);
        let arguments = arguments(&on_live);
        let on_app = cli(&["--live"], &arguments);

        // CLI が読むと、元の依頼に戻る。
        let read = crate::args::request(&on_app, std::io::empty()).and_then(absolute_paths);
        prop_assert_eq!(
            &read.expect("request"),
            &on_live,
            "{:?}\n{}",
            arguments,
            FIX
        );

        // --live は、App::execute で直に実行したのと同じ。保存先は別々で、書いた中身は同じ。
        // (アプリの鍵は、1 つの文の中で 2 度取らない。)
        let view_before = self.live.app().view();
        let before = Before {
            live: self.live.app().document().clone(),
            direct: self.direct.document().clone(),
            files: self.live_side.files(),
            view: view_before,
        };
        let from_cli = run_with(&on_app, &self.live.socket)
            .map(|output| neutral(&self.live_side, &output, live_document))
            .map_err(|error| neutral(&self.live_side, &error.to_string(), live_document));
        let direct_document = self.direct.document().id();
        let on_direct = aim(&self.direct_side.resolve(request), direct_document);
        let expected = match aoto_app::response(&self.direct.execute(&on_direct)) {
            // 音声の依頼には、音声の答えだけを書き出す。
            Response::Ok(answer) if answer.audio.is_some() => {
                let output = serde_json::to_string_pretty(&answer.audio).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            // キーの依頼には、キーの答えだけを書き出す。
            Response::Ok(answer) if answer.files.keys.is_some() => {
                let output = serde_json::to_string_pretty(&answer.files.keys).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            // 書き出しには、その結果だけを書き出す。
            Response::Ok(answer) if answer.files.exported.is_some() => {
                let output = serde_json::to_string_pretty(&answer.files.exported).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            Response::Ok(answer) => {
                let shown = Answered::of(Shown::from(*answer));
                let output = serde_json::to_string_pretty(&shown).expect("json");
                Ok(neutral(&self.direct_side, &output, direct_document))
            }
            Response::Error(failure) => Err(neutral(
                &self.direct_side,
                &failure.to_string(),
                direct_document,
            )),
        };
        prop_assert_eq!(&from_cli, &expected, "aoto --live {:?}\n{}", arguments, FIX);
        let on_live_now = self.live.app().document().clone();
        prop_assert_eq!(
            snapshot(&self.live_side, &on_live_now),
            snapshot(&self.direct_side, self.direct.document()),
            "aoto --live {:?}\n{}",
            arguments,
            FIX
        );
        let live_files = self.live_side.files();
        prop_assert_eq!(
            &live_files,
            &self.direct_side.files(),
            "aoto --live {:?}: ディスクに書いた中身が違います\n{}",
            arguments,
            FIX
        );
        let view = self.live.app().view();
        let is_export = matches!(request, Request::Export { .. });
        let is_keys = matches!(
            request,
            Request::Keys | Request::KeysSet { .. } | Request::KeysReset { .. }
        );
        let is_audio = matches!(
            request,
            Request::AudioStatus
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
                | Request::SoundPlay { .. }
                | Request::SoundStop
                | Request::MeterReset
                | Request::SoundPlaySet { .. }
        );
        Ok(Turn {
            request,
            on_live,
            arguments,
            live_document,
            before,
            from_cli,
            now: on_live_now,
            files: live_files,
            view,
            is_audio,
            is_export,
            is_keys,
        })
    }

    /// 変わってよいものだけが、変わったか。
    fn check_what_changed(&self, turn: &Turn<'_>) -> Result<(), TestCaseError> {
        let request = turn.request;
        if turn.is_audio {
            // 音声の依頼は、通っても通らなくても、文書もディスクも変えない (設定は、プロジェクトにも履歴にも入らない)。
            prop_assert_eq!(
                &turn.now,
                &turn.before.live,
                "aoto --live {:?}",
                turn.arguments
            );
            prop_assert_eq!(
                &turn.files,
                &turn.before.files,
                "aoto --live {:?}",
                turn.arguments
            );
            let counted = turn.from_cli.is_ok() && request.class() != RequestClass::Read;
            prop_assert_eq!(
                turn.view.sequence,
                turn.before.view.sequence + u64::from(counted)
            );
            if let Ok(output) = &turn.from_cli {
                let json: serde_json::Value = serde_json::from_str(output).expect("json");
                prop_assert!(json.get("status").is_some(), "{}", output);
                prop_assert!(json.get("project").is_none(), "{}", output);
            }
        } else if turn.is_export && turn.from_cli.is_ok() {
            // 書き出しは、文書も通し番号も変えない。
            prop_assert_eq!(
                &turn.now,
                &turn.before.live,
                "aoto --live {:?}",
                turn.arguments
            );
            prop_assert_eq!(
                &turn.view,
                &turn.before.view,
                "aoto --live {:?}",
                turn.arguments
            );
        } else if turn.is_keys && turn.from_cli.is_ok() {
            // キーの割り当ては、文書も、プロジェクトのあるフォルダも変えない。
            prop_assert_eq!(
                &turn.now,
                &turn.before.live,
                "aoto --live {:?}",
                turn.arguments
            );
            prop_assert_eq!(
                &turn.files,
                &turn.before.files,
                "aoto --live {:?}",
                turn.arguments
            );
        } else if let Ok(output) = &turn.from_cli {
            // CLI が書き出す文書の名前と通し番号は、アプリのいまのもの。
            let json: serde_json::Value = serde_json::from_str(output).expect("json");
            let document = without_origin(&turn.view.document.to_string(), turn.live_document);
            prop_assert_eq!(&json["document"], &serde_json::json!(document));
            prop_assert_eq!(&json["sequence"], &serde_json::json!(turn.view.sequence));
        } else {
            // 失敗した依頼は、文書もディスクも、通し番号も変えない。書き始めてから断られた保存だけは、続いているジェスチャーを
            // 終わらせる (#523)。どちらの側も、同じに。
            let saves = matches!(turn.on_live, Request::Save { .. });
            for (now, before) in [
                (&turn.now, &turn.before.live),
                (self.direct.document(), &turn.before.direct),
            ] {
                // 終わるのは、ジェスチャーだけ。場所も、保存してある状態も、前のまま。
                let beside = |own: &Document| (own.id(), own.dirty(), own.file());
                let ended = saves
                    && now.session() == &settled(before.session())
                    && beside(now) == beside(before);
                prop_assert!(ended || now == before, "aoto --live {:?}", turn.arguments);
            }
            prop_assert_eq!(turn.now.session(), self.direct.document().session());
            // 増えてよいのは、保存しようとした場所の、排他のためのファイルだけ (競合で断られた保存も、排他は取る)。
            let unchanged = match (&turn.on_live, turn.before.live.path()) {
                (Request::AssetPurge { .. }, Some(open)) => self
                    .live_side
                    .files_but_a_new_lock(&turn.before.files, open),
                (Request::Save { path, .. }, open) => match path.as_deref().or(open) {
                    Some(target) => self
                        .live_side
                        .files_but_a_new_lock(&turn.before.files, target),
                    None => turn.files.clone(),
                },
                _ => turn.files.clone(),
            };
            prop_assert_eq!(
                &unchanged,
                &turn.before.files,
                "aoto --live {:?}",
                turn.arguments
            );
            prop_assert_eq!(
                &turn.view,
                &turn.before.view,
                "aoto --live {:?}",
                turn.arguments
            );
        }
        Ok(())
    }

    /// ファイルモード。読むだけ・編集なら同じ答えになり、ほかは断る。
    fn run_on_the_file(&self, turn: &Turn<'_>) -> Result<(), TestCaseError> {
        let request = turn.request;
        // 文書の名前は、ファイルの場所から決まるもの。前提は、起動中のアプリと同じように効く。
        let file_arg = self.file.to_string_lossy().into_owned();
        let file_document = aoto_app::file_document(&self.file);
        // 取り込むもとのファイルは、起動中のアプリと同じもの (ファイルモードの側には、保存したファイルがそろっていない)。
        let sources = match request {
            Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. } => &self.live_side,
            // 保存したファイルを、フォルダとして足そうとしたとき。
            Request::SoundFolderAdd { path, .. } if self.live_side.dir.join(path).is_file() => {
                &self.live_side
            }
            _ => &self.file_side,
        };
        let on_file = cli(
            &["--project", &file_arg],
            &self::arguments(&aim(&sources.resolve(request), file_document)),
        );
        let disk = self.file_side.files();
        let homes = self.file_side.homes();
        let from_file = run_in(&on_file, &self.live.socket, homes).map_err(|error| {
            let error = neutral(&self.file_side, &error.to_string(), file_document);
            let error = neutral(sources, &error, file_document);
            without_document(&error, file_document)
        });
        if turn.is_audio {
            // 音声デバイスを持つのは、起動中のアプリだけ。
            let error = from_file
                .as_ref()
                .expect_err("ファイルに対して実行できてしまいました");
            prop_assert!(error.contains("--live"), "{:?}: {}", turn.arguments, error);
        }
        if turn.is_export {
            // どちらも、同じバイト列を書く。
            let written = |files: &Files| -> Files {
                let folder = Path::new(aoto_ipc::strategies::EXPORT_FOLDER);
                let out = Path::new(aoto_ipc::strategies::EXPORT_OUT);
                let own = files.iter();
                own.filter(|(name, _)| *name == out || name.starts_with(folder))
                    .map(|(name, bytes)| (name.clone(), bytes.clone()))
                    .collect()
            };
            if from_file.is_ok() {
                let from_file = written(&self.file_side.files());
                prop_assert!(!from_file.is_empty(), "{:?}", turn.arguments);
                prop_assert!(from_file == written(&turn.files), "{:?}", turn.arguments);
            }
        } else if let (Ok(output), false) = (&from_file, turn.is_keys) {
            let json: serde_json::Value = serde_json::from_str(output).expect("json");
            prop_assert_eq!(
                &json["document"],
                &serde_json::json!(file_document.to_string())
            );
            prop_assert!(json.get("sequence").is_none(), "ファイルに通し番号はない");
        }
        let from_cli = turn
            .from_cli
            .clone()
            .map_err(|error| without_document(&error, turn.live_document));
        match request.class() {
            // 音声の依頼は、上で確かめた。
            RequestClass::Read | RequestClass::Settings if turn.is_audio => {}
            // どれが使われていないかは、起動中のアプリの、保存していない作業を見ないと決まらない。
            RequestClass::Read | RequestClass::Check
                if matches!(
                    request,
                    Request::AssetUnused
                        | Request::SampleOutline { .. }
                        | Request::TableOutline { .. }
                        | Request::JobStatus { .. }
                        | Request::TakeStatus { .. }
                        | Request::TakeList
                        // ファイルでは、何も鳴っていない。
                        | Request::Export {
                            order: ExportOrder {
                                what: ExportWhat::Playing { .. },
                                ..
                            }
                        }
                ) =>
            {
                let error = from_file
                    .as_ref()
                    .expect_err("ファイルに対して実行できてしまいました");
                prop_assert!(error.contains("--live"), "{:?}: {}", turn.arguments, error);
            }
            RequestClass::Read
            | RequestClass::Check
            | RequestClass::Library
            | RequestClass::Command(CommandClass::Edit) => {
                // 編集の答えは、ほかに起こしたことまで同じでなければならない。
                let part = match request.class() {
                    RequestClass::Command(_) => saved_part,
                    _ => saved_part_of_a_reading,
                };
                prop_assert_eq!(
                    from_file
                        .as_deref()
                        .map(|output| self.file_side.neutral(&self.live_side.neutral(output)))
                        .map(|output| part(&output)),
                    from_cli.as_deref().map(part),
                    "aoto {:?}: ファイルに対する結果が、起動中のアプリに対する結果と違います\n{}",
                    turn.arguments,
                    FIX
                );
            }
            RequestClass::Command(CommandClass::Runtime)
            | RequestClass::Document
            | RequestClass::Settings => {
                let error = from_file
                    .as_ref()
                    .expect_err("ファイルに対して実行できてしまいました");
                prop_assert!(error.contains("--live"), "{:?}: {}", turn.arguments, error);
            }
        }
        if from_file.is_err() {
            // 失敗した依頼の前後で、ディスクは 1 バイトも変わらない (増えてよいのは、そのファイルの排他のためのファイルだけ)。
            prop_assert_eq!(
                self.file_side.files_but_a_new_lock(&disk, &self.file),
                disk,
                "aoto {:?}: 失敗したのに、ディスクのファイルが変わりました\n{}",
                turn.arguments,
                FIX
            );
        }
        Ok(())
    }

    /// 保存は、続いていたジェスチャーを終える (保存した状態の上に、あとの編集をまとめない)。ファイルモードには保存が無いので、
    /// 比べる相手のファイルでも、同じに終えておく。
    fn end_the_gesture_of_the_file(&self) {
        if let Ok(session) = aoto_file::load(&self.file) {
            aoto_file::save(&self.file, &settled(&session), aoto_file::Belief::Unchecked)
                .expect("save");
        }
    }

    /// 文書の操作のあと、ファイルモードも同じところから続ける。
    fn keep_the_file_beside_the_app(
        &mut self,
        turn: &Turn<'_>,
        passed: bool,
    ) -> Result<(), TestCaseError> {
        let request = turn.request;
        match request {
            Request::New { .. } if passed => self.follow(None),
            Request::Open { .. } if passed => self.follow(Some(request)),
            Request::Recover { .. } if passed => {
                // 取り戻した文書は、どのファイルにもまだない。ファイルモードは、その状態を保存したファイルから続ける。
                self.follow(None);
                std::fs::write(&self.file, saved_form(turn.now.session())).expect("write");
            }
            // 書き始めてから断られた。
            Request::Save { .. } if !passed && turn.now.session() != turn.before.live.session() => {
                self.end_the_gesture_of_the_file();
            }
            Request::Save { .. } if passed => {
                self.end_the_gesture_of_the_file();
                // 起動中のアプリが実際に書いたファイルも、ファイルモードのファイルと同じ中身。
                let saved = turn.now.path().expect("saved somewhere");
                prop_assert_eq!(
                    std::fs::read(saved).expect("read"),
                    self.file_bytes(),
                    "aoto --live {:?}: 保存した中身が、ファイルモードで書いた中身と違います\n{}",
                    turn.arguments,
                    FIX
                );
            }
            Request::Show
            | Request::AssetImport { .. }
            | Request::AssetsImport { .. }
            | Request::MidiRead { .. }
            | Request::MidiExport { .. }
            | Request::MidiImport { .. }
            | Request::Bounce { .. }
            | Request::ClipSlice { .. }
            | Request::TableCut { .. }
            | Request::AssetLocate { .. }
            | Request::AssetCollect { .. }
            | Request::JobStatus { .. }
            | Request::JobCancel { .. }
            | Request::AssetVerify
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
            | Request::Open { .. }
            | Request::Save { .. }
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
            | Request::SoundPlay { .. }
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
            | Request::PresetSave { .. }
            | Request::PresetList
            | Request::SoundFolders
            | Request::SoundSearch { .. }
            | Request::SoundOutline { .. }
            | Request::SoundTempo { .. }
            | Request::Export { .. }
            | Request::PresetLoad { .. }
            | Request::PresetRename { .. }
            | Request::PresetDelete { .. }
            | Request::LibrarySet { .. }
            | Request::Keys
            | Request::KeysSet { .. }
            | Request::KeysReset { .. }
            | Request::SoundFolderAdd { .. }
            | Request::SoundFolderRemove { .. }
            | Request::SoundScan { .. } => {}
        }
        Ok(())
    }
}

/// 続いているジェスチャーを終えたもの。
fn settled(session: &Session) -> Session {
    let mut own = session.clone();
    let ended: Result<(), ()> = own.end_gesture_with(|_| Ok(()));
    ended.expect("ended");
    own
}
