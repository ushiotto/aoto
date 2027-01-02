//! プロジェクトが使う音声ファイル: 取り込み・確かめ・片付け。

use crate::document::Document;
use crate::imports::Landing;
use crate::jobs::{AssetsOf, Commit, Plan};
use crate::keeping::Keeping;
use crate::later::Look;
use crate::recovery::Recovery;
use crate::saves::Saves;
use crate::several::Landings;
use crate::{App, AssetWork, Begun, Error};
use aoto_core::AssetRef;
use aoto_file::sounds::Token;
use aoto_file::{
    assets::Kept, AssetCheck, AssetError, AssetFolder, FileError, Files, Identity, LeftFile,
    Quarantined, References, Unused, UnusedFile,
};
use aoto_ipc::{
    AssetDepth, AssetFile, AssetReport, AssetState, AssetStatus, ImportTarget, LeftAsset,
    LeftBehind, Protection, QuarantinedAssets, Request, SeveralOrder, SoundSeen,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

impl App {
    /// 使っている音声ファイルを、錠を放してから見るための支度。状態は、いつも、いま見たもの: あるかと長さだけ (中身まで確かめた
    /// 結果は、[`AssetReport::verified`])。錠の中では、フォルダも開かない。
    pub(crate) fn assets_to_look_at(&self) -> Option<Arc<Look>> {
        let session = self.document.session();
        // いま使っていなくても、やり直せば使うものがあれば、フォルダは押さえておく。
        if session.project().assets.is_empty() && session.asset_contents().is_empty() {
            return None;
        }
        let place = self.keeping.as_ref().map(Keeping::shared);
        Some(Arc::new(Look::new(
            self.document.id(),
            Arc::clone(&self.files),
            place,
            self.document.path().map(Path::to_owned),
            Arc::clone(&self.looks),
        )))
    }

    /// 中身まで確かめた結果 `checked` を、いまの文書の音声ファイルの順で。確かめているあいだに足されたものは、入らない。
    pub(crate) fn verified(&self, checked: &BTreeMap<Identity, AssetCheck>) -> AssetWork {
        let assets = &self.document.session().project().assets;
        let states = assets.iter().filter_map(|asset| {
            let check = checked.get(&asset.source.content)?;
            Some(asset_state(asset, *check, AssetDepth::Content))
        });
        AssetWork {
            report: Some(Box::new(AssetReport {
                verified: Some(states.collect()),
                ..AssetReport::default()
            })),
            ..AssetWork::default()
        }
    }

    /// いまの文書の音声ファイルのフォルダ: 保存してあれば、その隣。まだなら、復旧用の記録の隣。
    pub(crate) fn asset_folder(&self) -> Result<AssetFolder, Error> {
        asset_folder(&*self.files, &self.document, &self.recovery)
    }

    /// 文書の行き先が替わっていたら、新しいフォルダを開いて押さえる。替わっていなければ、ディスクに触らない: 開き直して比べるのは、
    /// 錠の外 ([`Look`])。替わるのは、開く・保存するなど、もうディスクに触った依頼でだけ。
    pub(crate) fn hold_assets(&mut self) {
        let of = self.assets_of();
        let kept = self.keeping.as_ref().map(Keeping::of);
        if kept == Some(&of) || (kept.is_none() && of == AssetsOf::Nowhere) {
            return;
        }
        let next = (of != AssetsOf::Nowhere).then(|| Keeping::new(of));
        self.leaving
            .extend(std::mem::replace(&mut self.keeping, next).map(Keeping::part));
        self.reopen_assets();
    }

    /// いまの文書の音声ファイルのフォルダを、ここで開き直して押さえる。錠の中なので、ディスクに触る仕事の確定でだけ。
    pub(crate) fn hold_assets_anew(&mut self) {
        self.hold_assets();
        self.reopen_assets();
    }

    fn reopen_assets(&self) {
        if let Some(keeping) = &self.keeping {
            keeping.shared().look_now(&*self.files);
        }
    }

    /// いまの文書の押さえ。片付けは、これを通す。
    pub(crate) fn kept(&self) -> Result<&Kept, Error> {
        self.keeping().map(Keeping::kept)
    }

    fn keeping(&self) -> Result<&Keeping, Error> {
        let none = || Error::from(FileError::from(AssetError::NoFolder));
        self.keeping.as_ref().ok_or_else(none)
    }

    /// 音声ファイルの取り込みを始める。参照を足せないと分かっているときは、写さない。
    pub(crate) fn import(
        &mut self,
        request: &Request,
        path: &Path,
        into: Option<&ImportTarget>,
        seen: Option<&SoundSeen>,
    ) -> Result<Begun, Error> {
        let project = self.document.session().project();
        project.check_room_for_asset()?;
        let landing = Landing::of(project, into, path)?;
        let folder = self.asset_place()?;
        let plan = Plan::Import {
            folder,
            path: path.to_owned(),
            seen: seen.map(|seen| Token::from(seen.0.as_str())),
            hits: landing.wants_hits(),
        };
        self.begin(request, Commit::Import { landing }, plan)
    }

    /// いくつもの音声ファイルを、まとめて取り込む仕事を始める。
    pub(crate) fn import_several(
        &mut self,
        request: &Request,
        order: &SeveralOrder,
    ) -> Result<Begun, Error> {
        let landings = Landings::of(self.document.session().project(), order)?;
        let plan = Plan::Several {
            folder: self.asset_place()?,
            files: order.files.clone(),
        };
        self.begin(request, Commit::Several(landings), plan)
    }

    /// なくなった・書き換えられた音声ファイルを戻す仕事を始める (`replace` なら、違う中身に替える)。
    pub(crate) fn locate(
        &mut self,
        request: &Request,
        asset: AssetRef,
        path: &Path,
        replace: bool,
    ) -> Result<Begun, Error> {
        let asset = self.document.session().project().asset(asset)?;
        let (asset, wanted) = (asset.id, asset.source.content);
        let folder = self.asset_place()?;
        let plan = Plan::Locate {
            folder,
            path: path.to_owned(),
            wanted,
            replace,
        };
        self.begin(request, Commit::Locate { asset, wanted }, plan)
    }

    /// 足りない音声ファイルを、見つかったフォルダ `from` から写す仕事を始める。
    pub(crate) fn collect(&mut self, request: &Request, from: &Path) -> Result<Begun, Error> {
        let plan = Plan::Collect {
            from: from.to_owned(),
            to: self.asset_place()?,
            contents: self.document.session().asset_contents(),
        };
        self.begin(request, Commit::Collect, plan)
    }

    /// いまの文書の音声ファイルのフォルダがどこか ([`App::asset_folder`] と同じところ)。ディスクは見ない。
    pub(crate) fn assets_of(&self) -> AssetsOf {
        assets_of(&self.document, &self.recovery)
    }

    /// 鳴らしながら読む音のファイルの、いまある場所。保存し直せば替わるので、覚えておかずに、そのつど聞く。ディスクは見ない。
    #[must_use]
    pub fn sound_files(&self) -> crate::SoundFiles {
        crate::SoundFiles {
            files: std::sync::Arc::clone(&self.files),
            place: self.assets_of(),
        }
    }

    /// [`App::assets_of`]。ただし、復旧用のフォルダも使えないなら、ディスクを見なくても分かるので、ここで断る。
    pub(crate) fn asset_place(&self) -> Result<AssetsOf, Error> {
        match self.assets_of() {
            AssetsOf::Nowhere => Err(FileError::from(AssetError::NoFolder).into()),
            place => Ok(place),
        }
    }

    /// 使っている音声ファイルの中身を、すべて確かめる仕事を始める。
    pub(crate) fn verify(&mut self, request: &Request) -> Result<Begun, Error> {
        let contents = aoto_file::used_now(self.document.session());
        if contents.is_empty() {
            // 読むものがない。
            return Ok(Begun::Done(Box::new(self.verified(&BTreeMap::new()))));
        }
        let folder = self.assets_of();
        self.begin(request, Commit::Verify, Plan::Verify { folder, contents })
    }

    /// いま使われている音声ファイルすべてと、プロジェクトが使っているもの (保存してあるファイルが指すものも)。
    pub(crate) fn references(&self) -> Result<References, Error> {
        let references = references(&self.document, &self.recovery, &self.saves)?;
        Ok(match self.document.path() {
            Some(path) => aoto_file::references_of(&*self.files, path, references)?,
            None => references,
        })
    }

    /// 使われていない音声ファイルを確かめる仕事を始める。`purge` なら、確定で隔離する。
    ///
    /// ここで読むのは、復旧用のフォルダの記録だけ。プロジェクトの隣は、答えないドライブかもしれないので、見るのは準備の中。
    pub(crate) fn unused(&mut self, request: &Request, purge: bool) -> Result<Begun, Error> {
        let references = references(&self.document, &self.recovery, &self.saves)?;
        let (commit, purging) = if purge {
            self.hold_assets();
            (Commit::Purge, Some(self.keeping()?.shared()))
        } else {
            (Commit::Unused, None)
        };
        let plan = Plan::Survey {
            folder: self.assets_of(),
            project: self.document.path().map(Path::to_owned),
            references,
            purging,
        };
        self.begin(request, commit, plan)
    }

    /// 隔離した音声ファイルを、もとの場所に戻す仕事を始める。
    pub(crate) fn restore(
        &mut self,
        request: &Request,
        batch: Option<&str>,
    ) -> Result<Begun, Error> {
        let folder = self.asset_place()?;
        let plan = Plan::Restore {
            folder,
            batch: batch.map(str::to_owned),
        };
        self.begin(request, Commit::Restore, plan)
    }
}

pub(crate) fn asset_state(
    asset: &aoto_core::Asset,
    check: AssetCheck,
    checked: AssetDepth,
) -> AssetState {
    AssetState {
        asset: asset.id,
        file: asset.file_name(),
        checked,
        state: match check {
            AssetCheck::Ok => AssetStatus::Ok,
            AssetCheck::Missing => AssetStatus::Missing,
            AssetCheck::Changed => AssetStatus::Changed,
            AssetCheck::Unreadable => AssetStatus::Unreadable,
        },
    }
}

/// フォルダを開けないときの、どの音声ファイルの状態でもあるもの。
pub(crate) fn without_folder(error: &FileError) -> AssetCheck {
    match error {
        FileError::Asset(AssetError::NoFolder) => AssetCheck::Missing,
        _ => AssetCheck::Unreadable,
    }
}

/// [`App::asset_folder`]。
pub(crate) fn asset_folder(
    files: &(impl Files + ?Sized),
    document: &Document,
    recovery: &Result<Recovery, String>,
) -> Result<AssetFolder, Error> {
    Ok(assets_of(document, recovery).find(files)?)
}

/// [`App::assets_of`]。
pub(crate) fn assets_of(document: &Document, recovery: &Result<Recovery, String>) -> AssetsOf {
    match (document.path(), recovery) {
        (Some(path), _) => AssetsOf::Project(path.to_owned()),
        (None, Ok(recovery)) => AssetsOf::Unsaved(recovery.path().to_owned(), document.id()),
        (None, Err(_)) => AssetsOf::Nowhere,
    }
}

/// いま使われている音声ファイルすべてと、プロジェクトが使っているもの。プロジェクトファイルの中身は、`aoto-file` が足す。
///
/// 記録は、ディスクにあるもの (いまの起動のものも) を、そのつど読み直す: メモリにあるものより、多くを指していることがある
/// (書けなかった編集のあとの、古い記録)。書いている途中の保存が指すものも: 取り消して、やり直せなくしたものでも、これからファイルに入る。どれか 1 つでも読めなければ、何が使われているか分からないので断る。
pub(crate) fn references(
    document: &Document,
    recovery: &Result<Recovery, String>,
    saves: &Saves,
) -> Result<References, Error> {
    let refuse = |reason: String| Error::from(FileError::from(AssetError::not_purged(reason)));
    let recovery = recovery.as_ref().map_err(|problem| {
        refuse(format!(
            "the folder for unsaved work cannot be used ({problem}), so what unsaved work uses is unknown"
        ))
    })?;
    if let Protection::Degraded { reason } | Protection::Off { reason } = recovery.protection() {
        return Err(refuse(format!(
            "unsaved work is not being journalled ({reason}), so what it uses is not certain. \
             Make an edit or save, then try again"
        )));
    }
    let mut keep = recovery.assets_on_disk().map_err(refuse)?;
    keep.extend(document.session().asset_contents());
    keep.extend(saves.sounds());
    Ok(References {
        keep,
        needed: aoto_file::used_now(document.session()),
    })
}

pub(crate) fn asset_file(UnusedFile { name, bytes }: UnusedFile) -> AssetFile {
    AssetFile { file: name, bytes }
}

pub(crate) fn left_asset(LeftFile { name, reason }: LeftFile) -> LeftAsset {
    LeftAsset { file: name, reason }
}

pub(crate) fn left_behind(from: &Path, left: Vec<LeftFile>) -> Option<LeftBehind> {
    (!left.is_empty()).then(|| LeftBehind {
        from: from.to_string_lossy().into_owned(),
        files: left.into_iter().map(left_asset).collect(),
    })
}

pub(crate) fn report(unused: Unused) -> AssetReport {
    let files = |files: Vec<UnusedFile>| files.into_iter().map(asset_file).collect();
    let batch = |batch: Quarantined| QuarantinedAssets {
        folder: batch.folder,
        at: batch.at,
        why: batch.why,
        files: files(batch.files),
        problem: batch.problem,
    };
    AssetReport {
        unused: files(unused.files),
        moved_to: unused.moved_to,
        restored: Vec::new(),
        verified: None,
        removed: files(unused.removed),
        left: unused.left.into_iter().map(left_asset).collect(),
        quarantine: unused.quarantine.into_iter().map(batch).collect(),
    }
}
