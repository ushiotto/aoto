//! 保存と、復旧用の記録。

use crate::ahead::{silent, Beside, Found, Journal};
use crate::app::assets::left_behind;
use crate::jobs::{AssetsOf, Commit, Plan};
use crate::recovery::Recovery;
use crate::saves::Writes;
use crate::{jobs, App, AssetWork, Begun, Error, Withheld, Written};
use aoto_core::asset_file_name;
use aoto_file::assets::{LeftFile, Ready};
use aoto_file::recovery::{Entry, Recovered};
use aoto_file::{FileError, Identity, Target};
use aoto_ipc::{DiskRefusal, DocumentId, LeftBehind, NotReopened, Request, View};
use std::path::{Path, PathBuf};

use aoto_ipc::FileIdentity;

/// いまのフォルダを開けなかったので、写していない音。
fn unreached(content: &Identity) -> LeftFile {
    LeftFile {
        name: asset_file_name(content),
        reason: "its folder could not be opened, or the disk with it does not answer".to_owned(),
    }
}

impl App {
    /// 復旧用の記録に足した編集を、ディスクに届くまで書き出す。文書は何も変わらない (依頼ではない)。
    ///
    /// アプリ本体が、時間を決めて呼ぶ (編集が続かないあいだに電源が切れても、失われるのがその時間ぶんで済むように)。
    /// 書き出すものがなければ、何もしない。
    ///
    /// サンプラーの音が、前の音の空けるはずの場所を待っていれば ([`aoto_ipc::SampleStatus::Waiting`])、それも進める: 前の音を
    /// 鳴らし終えるのは、依頼のないときにも起こる。
    pub fn flush(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            recovery.flush();
        }
        if self.library.is_waiting() {
            self.load_samples(false);
        }
    }

    /// 錠の外で書き終えた、記録の頭を渡す ([`crate::Journalist`])。文書は何も変わらない (依頼ではない)。待っていた編集の答えは、ここで放される。
    pub fn journalled(&mut self, written: Written) {
        if let Ok(recovery) = &mut self.recovery {
            recovery.written(written);
        }
    }

    /// 記録の頭を書いている途中なら、待たずに、ここで書き終える (終えるとき)。
    pub(crate) fn settle_journal(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.settle(document.id(), &document.origin(), document.session());
        }
    }

    /// 終える依頼は通ったが、プロセスを終えられなかった。また、依頼を受ける状態に戻す。
    ///
    /// 通ったときに記録は消してあるので、保存していない変更があれば、いまの状態から記録を始め直す。
    /// 取り込んだ音声ファイルは、終える依頼では消えないので、そのままある
    /// (書けなければ、守りが弱まったと [`View::protection`] に出る)。
    pub fn resume(&mut self) {
        if std::mem::take(&mut self.quitting) {
            self.saves.take_journal_back(self.document.id());
            if self.document.dirty() {
                self.restart_journal();
            }
        }
    }

    /// 前回のプロジェクトを、起動のときに開き直せなかったことを、いまの文書に添える ([`View::not_reopened`])。プロジェクトも
    /// 履歴も変えない。返すのは、添えたあとの表示。起動のときの文書 `document` が、もう替わっていたら、何もしない。
    #[must_use]
    pub fn could_not_reopen(
        &mut self,
        document: DocumentId,
        note: NotReopened,
    ) -> Option<Withheld<View>> {
        if self.document.id() != document {
            return None;
        }
        self.document.could_not_reopen(note);
        self.sequence = self.sequence.saturating_add(1);
        let view = self.bare_view();
        Some(self.news(view))
    }

    /// 保存する。別の場所への保存で、持っていく音声ファイルがあるか、保存先にもう何かあれば、仕事にする:
    /// 写すのも、保存先を読んで比べるのも、長くかかりうる。
    pub(crate) fn save(
        &mut self,
        request: &Request,
        path: Option<&Path>,
        acknowledged: Option<Identity>,
        found: Option<Found>,
    ) -> Result<Begun, Error> {
        let elsewhere = path.filter(|path| self.is_elsewhere(path));
        let mut left = Vec::new();
        if let Some(target) = elsewhere {
            if self.stores_alone() {
                self.may_save_to(target, found)?;
                self.saves.may_begin(self.document.id(), target)?;
                return self.store(request, target, Writes::over(acknowledged, left));
            }
            let aim = self.save_aimed(target, found)?;
            aim.checked?;
            let contents = self.document.session().asset_contents();
            // 比べるだけなら、ほかの仕事が進んでいるときは、ここで比べる (読むのは、プロジェクトファイルの上限まで)。
            let long = !contents.is_empty() || (self.jobs.busy().is_none() && aim.taken);
            // いまのフォルダを開けなくても、保存は止めない。持っていけなかったものと、どこに残っているかは、答えに出る: あとで、そこから集められる。
            if aim.from.is_none() {
                left.extend(contents.iter().map(unreached));
            }
            if let (true, Some(from)) = (long, aim.from) {
                self.may_begin(aoto_ipc::Expected::NOTHING)?;
                let to = aim.to?;
                let plan = Plan::SaveAs {
                    path: target.to_owned(),
                    belief: self.document.belief(target, acknowledged),
                    writing: self.document.writing(target)?,
                    from,
                    to,
                    contents,
                };
                let path = target.to_owned();
                return self.begin(request, Commit::Save { path }, plan);
            }
        }
        if self.saves.has_thread() {
            let own = path.or(self.document.path()).ok_or(FileError::NoFileYet)?;
            let own = own.to_owned();
            self.saves.may_begin(self.document.id(), &own)?;
            return self.store(request, &own, Writes::over(acknowledged, left));
        }
        let left_behind = self.write(path, acknowledged, None, left)?;
        Ok(Begun::Done(Box::new(AssetWork {
            left_behind,
            ..AssetWork::default()
        })))
    }

    /// ファイルに書く。書き始める前に、触っているつまみの線と、これから書くもの ([`Entry::Saving`]) を、記録に書き留める:
    /// 置き換えたあと、記録を消す前に落ちても、ファイルにあるのがこの文書のものだと分かる。だから、ここを過ぎた保存は、断られても、
    /// 触っているつまみと、続いているジェスチャーを終わらせる (Undo の段が、1 つ増えることがある)。
    ///
    /// `ready` は、保存先を比べた結果 (`acknowledged` は、もう使ってある) と、保存先に写し終えた音声ファイル。まだどこにも保存していなかった文書なら、
    /// 写せなかった音声ファイルを、もとの場所に残す。
    pub(crate) fn write(
        &mut self,
        path: Option<&Path>,
        acknowledged: Option<Identity>,
        ready: Option<(Target, Ready<jobs::Disk>)>,
        mut left: Vec<LeftFile>,
    ) -> Result<Option<LeftBehind>, Error> {
        // 書くスレッドがあれば、いつもそちらが書く ([`crate::saves`])。なければ、ほかの仕事と同じく、ここで済ませる。
        let files = if self.saves.has_thread() {
            self.files.here().cloned().ok_or(Error::Overtaken)?
        } else {
            self.files.lent()
        };
        let shown = self.asset_folder(&files).ok();
        let shown = shown.map_or_else(PathBuf::new, |folder| folder.path());
        let unsaved = self.document.path().is_none();
        let path = path.or(self.document.path()).ok_or(FileError::NoFileYet)?;
        let path = path.to_owned();
        // 触っているつまみも、ここまでを書いて、保存する。
        let held = self.hold_all();
        let (contents, saving) = match self.document.begin_save(&path) {
            Ok(begun) => begun,
            Err(error) => {
                self.give_back(held);
                return Err(error.into());
            }
        };
        let lines = self.keep(held);
        self.give_up_saves();
        let journalled = self.journal_saving(&lines, &saving);
        let own = (path.as_path(), &contents);
        let saved = (self.document).save(&*files, own, acknowledged, ready, &mut left);
        let saved = saved.map_err(Error::from);
        if saved.as_ref().is_err_and(|error| !error.is_not_durable()) {
            if !journalled {
                self.journal(&lines);
            }
            return saved.map(|()| None);
        }
        let noted = !unsaved || self.note_left(&left);
        if saved.is_err() || !noted {
            // 記録の出どころを、ディスクにいまあるファイルに合わせる。
            self.restart_journal();
        } else {
            // 保存した変更は、もうファイルにある。
            self.forget_journal(self.document.id());
        }
        saved.map(|()| left_behind(&shown, left))
    }

    /// まだ保存していなかった文書のフォルダに、写せなかった `left` を残すと書き付ける。書き付けられなければ `false` で、記録を残す:
    /// 記録のあるフォルダは、次の起動も片付けない。
    pub(crate) fn note_left(&mut self, left: &[LeftFile]) -> bool {
        let Some(recovery) = self.recovery.as_mut().ok().filter(|_| !left.is_empty()) else {
            return true;
        };
        let noted = recovery.keep_behind(self.document.id(), left);
        noted
            .map_err(|problem| recovery.keep_fault(problem))
            .is_ok()
    }

    /// 通った編集を、復旧用の記録に書き留める。
    pub(crate) fn journal(&mut self, entries: &[Entry]) {
        if let Some(recovery) = self.recovery.as_mut().ok().filter(|_| !entries.is_empty()) {
            let document = &self.document;
            // 保存したままの文書に、何も変えない編集が通った。取り戻すものがないので、記録を始めない。
            if recovery.is_idle() && !document.dirty() {
                return;
            }
            recovery.note(
                document.id(),
                &document.origin(),
                document.session(),
                entries,
            );
        }
    }

    /// これから保存することを、触っていたつまみの線 `lines` のうしろに書き留めて、ディスクに届かせる。書けなくても、保存は続ける
    /// (書けなかったことは [`View::protection`] に出る)。
    ///
    /// 記録がまだなければ、何もしない: 保存が通れば要らず、断られたら、そのときに始めれば足りる。返すのは、書き留めたか。
    pub(crate) fn journal_saving(&mut self, lines: &[Entry], saving: &Entry) -> bool {
        if self.recovery.as_ref().map_or(true, Recovery::is_idle) {
            return false;
        }
        self.journal(lines);
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.saving(
                saving,
                document.id(),
                &document.origin(),
                document.session(),
            );
        }
        true
    }

    /// 保存が済んだことを、記録に書き留める。あいだに通った編集は、もうそこにある。
    pub(crate) fn journal_saved(&mut self, saved: &Entry) {
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.settled(saved, document.id(), &document.origin(), document.session());
        }
    }

    /// いまの文書の記録を消す (保存した。新規・開く・終えるで、保存していない変更を捨てた)。`document` は、その文書の名前。
    ///
    /// 書けたか分からない保存があれば、消さずに手放す: 書けたら消し ([`App::stored`])、書けなければ、次の起動が、前の起動の作業として並べる。
    pub(crate) fn forget_journal(&mut self, document: DocumentId) {
        if let Ok(recovery) = &mut self.recovery {
            if self.saves.leave_journal(document) {
                recovery.leave();
            } else {
                recovery.forget(document);
            }
        }
    }

    /// いまの文書の記録を、いまの状態と、いまのファイルから始め直す (置き換えは済んだが、書き出しを確かめられなかった保存のあと:
    /// 記録の出どころを、ディスクにいまある中身に合わせる)。書けなければ、守りが弱まったと知らせる。
    pub(crate) fn restart_journal(&mut self) {
        if let Ok(recovery) = &mut self.recovery {
            let document = &self.document;
            recovery.restart(document.id(), &document.origin(), document.session());
        }
    }

    /// 前の起動が残した作業 `journal` を取り戻して、いまの文書にする。
    ///
    /// 順に進む: 記録を読む → いまのファイルと比べる → 取り戻した文書の記録を置く (ここまでの失敗は、何も変えない:
    /// 置いたあとでフォルダを書き出せなかったら、置いたものを消す) → 文書を替える → 前の文書の記録と、取り戻した記録を消す。
    /// 最後の後始末が失敗しても、取り戻したことは変わらない (消せなかった記録は、ディスクにも一覧にも残る。
    /// 守りが弱まったことは [`View::protection`] に出る)。
    ///
    /// 写す音声ファイルがあれば、文書を替える前に、写す仕事を始める。
    pub(crate) fn recover(
        &mut self,
        request: &Request,
        journal: DocumentId,
        force: bool,
        found: Option<Found>,
    ) -> Result<Begun, Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_ref().map_err(|_| missing())?;
        recovery.pending(journal).ok_or_else(missing)?;
        // 読むのは、錠を取る前 ([`App::ahead`])。
        let Some(Found::Journal(read)) = found else {
            return Err(Error::Overtaken);
        };
        let Journal {
            mut recovered,
            target,
        } = *read?;
        // 記録が始まったときのファイルの中身か、そのあとの保存が書いたものが、いまもそこにあるか。まだ保存していなかった文書の記録は、
        // 比べる相手がない。
        // どうなっていても取り戻すと頼まれたら、見ていない: 合わないものとして扱い、保存するまで「変更あり」。
        let path = recovered.origin.path.clone().unwrap_or_default();
        let unread = |path, why| Error::ProjectNotRead { journal, path, why };
        let matches = match target {
            Beside::Seen(Ok(now)) => recovered.origin.settle_on(now),
            Beside::Seen(Err(FileError::Io { source, .. })) => {
                return Err(unread(path, DiskRefusal::from(&source)));
            }
            Beside::Seen(Err(error)) => return Err(error.into()),
            Beside::Silent => return Err(unread(path, DiskRefusal::NotAnswering)),
            Beside::Unasked => false,
        };
        if !matches && !force {
            return Err(Error::JournalMismatch { journal, path });
        }
        // まだ保存していなかった文書の音声ファイルは、記録の隣にある。新しい名前のほうへ写す
        // (ないものは写らず、取り戻したあとの `View::assets` に出る)。
        let contents = recovered.session.asset_contents();
        if recovered.origin.path.is_none() && !contents.is_empty() {
            let from = recovery.assets_of(journal)?;
            let to = AssetsOf::Unsaved(recovery.path().to_owned(), self.document.next_id());
            self.may_begin(aoto_ipc::Expected::NOTHING)?;
            let commit = Commit::Recover {
                journal,
                recovered: Box::new(recovered),
                replacing: self.document.session().revision(),
            };
            let plan = Plan::Bring { from, to, contents };
            return self.begin(request, commit, plan);
        }
        let left_behind = self.replace_with(journal, recovered, matches, Vec::new())?;
        Ok(Begun::Done(Box::new(AssetWork {
            left_behind,
            ..AssetWork::default()
        })))
    }

    /// 取り戻した作業を、いまの文書にする。音声ファイルは、もう新しい文書のフォルダに置いてある。
    /// `left` は、写せなかったもの。もとのフォルダに残る。
    pub(crate) fn replace_with(
        &mut self,
        journal: DocumentId,
        recovered: Recovered,
        matches: bool,
        left: Vec<LeftFile>,
    ) -> Result<Option<LeftBehind>, Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().map_err(|_| missing())?;
        recovery.pending(journal).ok_or_else(missing)?;
        // 取り戻した文書の記録を先に置く。置けなければ、何も変えない (前の起動の記録は、そのまま残る)。
        // 音声ファイルは、記録より先に。
        let (replaced, next) = (self.document.id(), self.document.next_id());
        let mut origin = recovered.origin.clone();
        origin.saved = origin.saved.filter(|_| matches);
        // 記録を置けなければ、写したものは誰も指さない。呼び手が取り下げる。
        if let Err(problem) = recovery.start(next, &origin, &recovered.session) {
            return Err(Error::NotJournalled { journal, problem });
        }
        // ここから先は失敗しない。
        self.document.recover(journal, recovered, matches);
        self.writer.drop_passes();
        if self.saves.leave_journal(replaced) {
            // 書けたか分からない保存がある: ファイルは、書けたと分かるまで残す ([`App::forget_journal`])。
        } else {
            recovery.erase(replaced);
        }
        let kept = if left.is_empty() {
            Ok(())
        } else {
            recovery.keep_behind(journal, &left)
        };
        // 残すと書き付けられなければ、前の記録も残す (記録のあるフォルダは、次の起動も片付けない)。
        let done = kept.and_then(|()| recovery.discard(journal).map_err(|error| error.to_string()));
        if let Err(problem) = done {
            recovery.keep_fault(problem);
        }
        let from = recovery.assets_of(journal).map(|folder| folder.path());
        Ok(left_behind(&from.unwrap_or_default(), left))
    }

    /// 前の起動が残した作業 `journal` を捨てる。
    ///
    /// 失敗は 2 種類。消せなかった: 記録は、ディスクにも一覧にも残る。消したが書き出しを確かめられなかった
    /// ([`Error::is_not_durable`]): 記録は、ディスクにも一覧にもない。
    pub(crate) fn discard(&mut self, journal: DocumentId) -> Result<(), Error> {
        let missing = || Error::NoSuchJournal { journal };
        let recovery = self.recovery.as_mut().map_err(|_| missing())?;
        recovery.pending(journal).ok_or_else(missing)?;
        Ok(recovery.discard(journal).map_err(FileError::from)?)
    }

    /// 実行されたが、ディスクへの書き出しを確かめられなかった依頼の結果。状態は変わっているので、通し番号を進める。
    pub(crate) fn applied_but_not_durable(&mut self, error: Error) -> Error {
        if error.is_not_durable() {
            self.sequence = self.sequence.saturating_add(1);
        }
        error
    }

    /// [`Request::New`]
    pub(crate) fn start_afresh(&mut self) {
        let replaced = self.document.id();
        self.document.reset();
        self.writer.drop_passes();
        self.forget_journal(replaced);
    }

    /// [`Request::Open`]
    pub(crate) fn open(&mut self, path: &Path, found: Option<Found>) -> Result<(), Error> {
        let replaced = self.document.id();
        // 読むのは、錠を取る前 ([`App::ahead`])。
        let (read, place) = match found {
            Some(Found::Project(read, place)) => (read, place),
            Some(Found::Silent) => return Err(silent(path)),
            _ => return Err(Error::Overtaken),
        };
        let (session, identity) = *read?;
        self.saves.may_open(path, place.as_deref())?;
        self.document.open(path, session, identity);
        self.writer.drop_passes();
        self.forget_journal(replaced);
        Ok(())
    }

    /// [`Request::Save`]
    pub(crate) fn save_as(
        &mut self,
        request: &Request,
        path: Option<&Path>,
        overwrite: Option<&FileIdentity>,
        found: Option<Found>,
    ) -> Result<Begun, Error> {
        let acknowledged = overwrite
            .map(|identity| Identity::from_parts(identity.bytes, &identity.sha256))
            .transpose()?;
        self.save(request, path, acknowledged, found)
            .map_err(|error| self.applied_but_not_durable(error))
    }

    /// [`Request::Quit`]。終えてよいかを決めるだけ。プロセスを終えるのは、通ったのを見たアプリ本体 (窓を持つ側)。
    pub(crate) fn quit(&mut self, discard: bool) -> Result<(), Error> {
        if self.dirty() && !discard {
            return Err(Error::UnsavedChanges);
        }
        self.writer.drop_passes();
        // 通った依頼は、作業の終わり: 保存してあるか、捨てると決めた。記録を残すと、次の起動が、
        // 捨てたはずの作業を「前の起動が残した作業」として並べる。
        self.forget_journal(self.document.id());
        self.quitting = true;
        // 答えを書き終えて本当に終わるまでのあいだにも、何も鳴り始めない。
        self.sound.hush();
        Ok(())
    }
}
