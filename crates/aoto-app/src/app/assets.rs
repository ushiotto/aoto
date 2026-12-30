//! プロジェクトが使う音声ファイル: 取り込み・確かめ・片付け。

use crate::document::Document;
use crate::imports::Landing;
use crate::jobs::{AssetsOf, Commit, Plan};
use crate::recovery::Recovery;
use crate::several::Landings;
use crate::{App, AssetWork, Begun, Error};
use aoto_core::AssetRef;
use aoto_file::assets;
use aoto_file::sounds::Token;
use aoto_file::{
    AssetCheck, AssetError, AssetFolder, Depth, FileError, Identity, LeftFile, Quarantined,
    References, Unused, UnusedFile,
};
use aoto_ipc::{
    AssetDepth, AssetFile, AssetReport, AssetState, AssetStatus, ImportTarget, LeftAsset,
    LeftBehind, Protection, QuarantinedAssets, Request, SeveralOrder, SoundSeen,
};
use std::collections::BTreeMap;
use std::path::Path;

impl App {
    /// 使っている音声ファイルの状態。いつも、いま見たもの: あるかと長さだけ (中身まで確かめた結果は、[`AssetReport::verified`])。
    pub(crate) fn asset_states(&self) -> Vec<AssetState> {
        let project = &self.document.session().project().assets;
        if project.is_empty() {
            return Vec::new();
        }
        let contents = project.iter().map(|asset| &asset.source.content);
        let quick = match self.asset_folder() {
            Ok(folder) => folder.check(contents, Depth::Quick),
            Err(error) => vec![without_folder(&error); project.len()],
        };
        let states = project.iter().zip(quick);
        states
            .map(|(asset, check)| asset_state(asset, check, AssetDepth::Length))
            .collect()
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
        asset_folder(&self.document, &self.recovery)
    }

    /// いまの文書の音声ファイルのフォルダを押さえる。もう押さえてあれば、何もしない。
    pub(crate) fn hold_assets(&mut self) {
        match self.asset_folder() {
            Ok(folder) => self.held.follow(&folder),
            Err(_) => self.held.release(),
        }
    }

    /// 音声ファイルを使っているときの、そのフォルダ。
    pub(crate) fn shown_asset_folder(&self, states: &[AssetState]) -> Option<String> {
        let folder = self.asset_folder().ok().filter(|_| !states.is_empty())?;
        Some(folder.path().to_string_lossy().into_owned())
    }

    /// 足りない音声ファイルがあるときの、探したフォルダと、戻し方。
    pub(crate) fn asset_help(&self, states: &[AssetState]) -> Option<String> {
        let missing = |state: &&AssetState| state.state == AssetStatus::Missing;
        let count = states.iter().filter(missing).count();
        let folder = self.asset_folder().ok().filter(|_| count > 0)?;
        let mut help = vec![format!(
            "{count} audio file(s) are not in {}.",
            folder.path().display()
        )];
        if let Some(project) = self.document.path().and_then(Path::file_name) {
            help.push(format!("That folder goes with the project file by its name: if {} was renamed or copied without its folder, \
                 rename (or copy) the old `<old name>.assets` folder to that name, or copy what is missing \
                 from it with `asset-collect <FOLDER>`.",
                project.display()
            ));
        }
        help.push("To bring back one file, use `asset-locate <ASSET> <FILE>`.".to_owned());
        let assets = &self.document.session().project().assets;
        let quarantined = assets
            .iter()
            .zip(states)
            .filter(|(_, state)| missing(state));
        let quarantined = quarantined
            .filter(|(asset, _)| folder.is_quarantined(&asset.source.content))
            .count();
        if quarantined > 0 {
            help.push(format!("{quarantined} of them are in the quarantine there: `aoto --live asset-restore` puts them back."
            ));
        }
        Some(help.join(" "))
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
        let folder = self.asset_folder()?;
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
            folder: self.asset_folder()?,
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
        let folder = self.asset_folder()?;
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
        let from = AssetFolder::at(from)?;
        if !from.exists()? {
            let missing = std::io::ErrorKind::NotFound.into();
            return Err(FileError::io_at(&from.path())(missing).into());
        }
        let to = self.asset_folder()?;
        let commit = Commit::Collect { from: from.path() };
        let contents = self.document.session().asset_contents();
        let plan = Plan::Bring { from, to, contents };
        self.begin(request, commit, plan)
    }

    /// いまの文書の音声ファイルのフォルダがどこか ([`App::asset_folder`] と同じところ)。ディスクは見ない。
    pub(crate) fn assets_of(&self) -> AssetsOf {
        assets_of(&self.document, &self.recovery)
    }

    /// 使っている音声ファイルの中身を、すべて確かめる仕事を始める。
    pub(crate) fn verify(&mut self, request: &Request) -> Result<Begun, Error> {
        let contents = aoto_file::used_now(self.document.session());
        match self.asset_folder() {
            Ok(folder) if !contents.is_empty() => {
                let plan = Plan::Verify { folder, contents };
                self.begin(request, Commit::Verify, plan)
            }
            // 読むものがない。
            Ok(_) => Ok(Begun::Done(Box::new(self.verified(&BTreeMap::new())))),
            Err(error) => {
                let state = without_folder(&error);
                let checked = contents.into_iter().map(|content| (content, state));
                Ok(Begun::Done(Box::new(self.verified(&checked.collect()))))
            }
        }
    }

    /// いま使われている音声ファイルすべてと、プロジェクトが使っているもの (保存してあるファイルが指すものも)。
    pub(crate) fn references(&self) -> Result<References, Error> {
        let references = references(&self.document, &self.recovery)?;
        Ok(match self.document.path() {
            Some(path) => aoto_file::references_of(path, references)?,
            None => references,
        })
    }

    /// 使われていない音声ファイルを確かめる仕事を始める。`purge` なら、確定で隔離する。
    pub(crate) fn unused(&mut self, request: &Request, purge: bool) -> Result<Begun, Error> {
        let folder = self.asset_folder()?;
        let references = self.references()?;
        let commit = if purge {
            assets::may_purge(&folder, &mut self.held, &references)?;
            Commit::Purge
        } else {
            Commit::Unused
        };
        let plan = Plan::Survey {
            folder,
            keep: references.keep,
            purging: purge,
        };
        self.begin(request, commit, plan)
    }

    /// 隔離した音声ファイルを、もとの場所に戻す仕事を始める。
    pub(crate) fn restore(
        &mut self,
        request: &Request,
        batch: Option<&str>,
    ) -> Result<Begun, Error> {
        let folder = self.asset_folder()?;
        let plan = Plan::Restore {
            folder,
            batch: batch.map(str::to_owned),
        };
        self.begin(request, Commit::Restore, plan)
    }
}

fn asset_state(asset: &aoto_core::Asset, check: AssetCheck, checked: AssetDepth) -> AssetState {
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
fn without_folder(error: &Error) -> AssetCheck {
    match error {
        Error::File(FileError::Asset(AssetError::NoFolder)) => AssetCheck::Missing,
        _ => AssetCheck::Unreadable,
    }
}

/// [`App::asset_folder`]。
pub(crate) fn asset_folder(
    document: &Document,
    recovery: &Result<Recovery, String>,
) -> Result<AssetFolder, Error> {
    assets_of(document, recovery).find()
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
/// (書けなかった編集のあとの、古い記録)。どれか 1 つでも読めなければ、何が使われているか分からないので断る。
pub(crate) fn references(
    document: &Document,
    recovery: &Result<Recovery, String>,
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
