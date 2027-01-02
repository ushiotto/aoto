//! ファイルを消す、ただ 1 つの場所。
//!
//! aoto は、要らないと確かめられない音声を消さない。だから、ディスクから名前を外す操作 ([`crate::Files::unlink`]) は、
//! 許し ([`Permit`]) がないと呼べず、許しを作れるのはこのモジュールだけ。ここにある関数は、消してよいものを
//! 自分で確かめてから消す。確かめられなければ、消さずに断る。
//!
//! 音声のファイルを消すのは、4 つの場合だけ:
//!
//! - この書き手が作って、まだ中身の名前を付けていない書きかけ ([`own_temporary`])。名前ではなく、作った実体で見分ける。
//! - この書き手が、いま中身の名前を付けたばかりで、参照を足せなかったもの ([`taken_back`])。もとからあったものは入らない。
//! - 隔離してから [`TERM`] たち、中身が隔離したときのままで、どこからも指されていないもの ([`expired`])。
//! - 録音したテイクのうち、捨てると頼まれたもの ([`take`])。頼まれずに消すことはない。
//!
//! 書き出した音では、終わらなかった書き出しの、この書き手か、止まった書き手が作ったものだけ ([`emptied_bundle`]、[`stale_bundle`])。
//!
//! 利用者のライブラリでは、名前を挙げて消すと頼まれた、読めるプリセットだけを消す ([`preset`])。その音は消さない。
//!
//! どれも、消す直前に、その名前にあるのが確かめたファイルのままかを見る。見てから消すまでのわずかなあいだに、同じ名前を
//! 別のファイルに替えられたことだけは、分からない (「開いてあるこのファイルの名前を外す」操作が、OS にない)。
//!
//! ほかのコードが `std::fs::remove_file` などで直に消していないことは、`aoto-harness/tests/layering.rs` が見る。

use std::collections::{BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::io::{Error, ErrorKind};
use std::path::Path;
use std::time::Duration;

use aoto_core::Identity;

use crate::assets::{IMPORT, KEPT, LOCK_FILE};
use crate::dir::{is_exhausted, ours_alone, Dir, Found, Look};
use crate::identity::{exactly, Stamp};
use crate::progress::{Metered, Part};
use crate::quarantine::{Batch, Entry, MANIFEST};
use crate::save::temporary_parts;
use crate::temporary::{Own, Sealed};
use crate::{moves, takes, Files};

/// 隔離したファイルを、消してよくなるまでの時間 (30 日)。
pub const TERM: Duration = Duration::from_hours(30 * 24);

/// ファイルを消してよいという許し。作れるのは、このモジュールだけ。
#[derive(Debug, Clone, Copy)]
pub struct Permit(());

const PERMIT: Permit = Permit(());

fn refused(what: &str) -> Error {
    Error::new(ErrorKind::PermissionDenied, what.to_owned())
}

/// 自分の書きかけを消そうとした結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cleared {
    /// 書きかけは、もうない (消した、なかった、名前が別のファイルに替わっていて、触らなかった)。
    Gone,
    /// 自分の作ったファイルだが、書き終えたあとで、誰かが中に書いている。消していない。
    Altered,
}

/// この書き手が作った書きかけを消す。消すのは、名前にあるのが、自分の作ったそのもので、書いたときのままのときだけ。
pub(crate) fn own_temporary(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    mine: &impl Own,
) -> std::io::Result<Cleared> {
    match dir.look(mine.name())? {
        Look::File(now) if mine.is(&now) => {
            files.unlink(dir, mine.name(), PERMIT)?;
            Ok(Cleared::Gone)
        }
        Look::File(now) if mine.is_file(&now) => Ok(Cleared::Altered),
        _ => Ok(Cleared::Gone),
    }
}

/// `name` を消す。そこにあるのが、`seen` のときのままのファイルのときだけ。
fn unchanged(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    seen: &Stamp,
) -> std::io::Result<()> {
    if dir.look(name)? != Look::File(*seen) {
        return Err(refused("it changed after it was checked"));
    }
    files.unlink(dir, name, PERMIT)
}

/// 中身の名前 `name` を付けたばかりのファイルを、参照を足せなかったので取り下げる。この書き手が置いた `mine` で、
/// 置いてから書き換えられていないときだけ。呼び手が、置く前からフォルダの排他を持っている。
pub(crate) fn taken_back(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    mine: &Sealed,
) -> std::io::Result<()> {
    match dir.look(name)? {
        Look::File(now) if mine.is_unaltered(&now) => files.unlink(dir, name, PERMIT),
        _ => Err(refused("not the file that this writer placed")),
    }
}

/// 止まった書き手が残した、プロジェクトファイルか記録の書きかけを消す。誰のものかは、呼び手が確かめてある (`seen` のとき)。
/// 音声の書きかけは消さない (隔離する。[`crate::quarantine`])。
pub(crate) fn stale_temporary(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    seen: &Stamp,
) -> std::io::Result<()> {
    match temporary_parts(name) {
        Some((target, _)) if target != IMPORT => unchanged(files, dir, name, seen),
        _ => Err(refused("not a temporary file of a document")),
    }
}

/// 保存と入れ替わって書きかけの名前に出てきた、もとの版を消す。置き換えると決めた版そのものだと、呼び手が中身まで
/// 確かめてある (`seen` のとき)。
pub(crate) fn displaced(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    seen: &Stamp,
) -> std::io::Result<()> {
    stale_temporary(files, dir, name, seen)
}

/// 作り直せる写し (音の索引) を消す。aoto のものだと、呼び手が頭を読んで確かめてある (`seen` のとき)。
pub(crate) fn cache(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    seen: &Stamp,
) -> std::io::Result<()> {
    if Path::new(name).extension() == Some(OsStr::new("index")) {
        unchanged(files, dir, name, seen)
    } else {
        Err(refused("not an index of sounds"))
    }
}

/// 書きかけの書き留め (`.<ファイル名>.aoto-note`) を消す。`seen` のファイル (読んだもの、自分で作ったもの) のときだけ。
pub(crate) fn note(dir: &Dir, name: &OsStr, seen: &Stamp) -> std::io::Result<()> {
    let ours = matches!(dir.look(name)?, Look::File(now) if now.file() == seen.file());
    if ours && name.as_encoded_bytes().ends_with(b".aoto-note") {
        dir.unlink(name, PERMIT)
    } else {
        Err(refused("not the note of this writer"))
    }
}

/// 写せなかった音を残すという書き付けを取り下げる。読んで確かめたもの (`seen`) のときだけ。音は消さない。
pub(crate) fn kept_note(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    seen: &Stamp,
) -> std::io::Result<()> {
    unchanged(files, dir, OsStr::new(KEPT), seen)
}

/// 復旧用の記録を消す。
pub(crate) fn journal(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
) -> std::io::Result<()> {
    if Path::new(name).extension() == Some(OsStr::new("journal")) {
        files.unlink(dir, name, PERMIT)
    } else {
        Err(refused("not a recovery journal"))
    }
}

/// 消すと頼まれたプリセットを消す。プリセットとして読めたファイルだと、呼び手が確かめてある (`seen` のとき)。
/// 使っていた音は消さない (ライブラリの `sounds/` に残る)。
pub(crate) fn preset(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    seen: &Stamp,
) -> std::io::Result<()> {
    if Path::new(name).extension() == Some(OsStr::new(crate::library::EXTENSION)) {
        unchanged(files, dir, name, seen)
    } else {
        Err(refused("not a preset"))
    }
}

/// 期限の来た隔離のファイルのうち、中身まで読んで、隔離したときのままだと確かめたもの。どのファイルかで引ける。
#[derive(Default)]
pub(crate) struct Expired(HashMap<(u64, u64), (Identity, Stamp)>);

impl Expired {
    /// `batch` の `entry` を、中身まで読んで確かめる。隔離したときのままなら、覚える。
    pub(crate) fn check(
        &mut self,
        files: &(impl Files + ?Sized),
        batch: &Batch,
        entry: &Entry,
        part: &Part<'_>,
    ) -> std::io::Result<()> {
        let Found::File(file, found) = batch.dir.find(OsStr::new(&entry.name), None)? else {
            return Ok(());
        };
        let input = Metered::new(files, file, part);
        let same = found.len() == entry.content.bytes()
            && ours_alone(&found).is_ok()
            && exactly(input, entry.content.bytes())? == Some(entry.content);
        if same {
            let stamp = Stamp::of(&found);
            self.0.insert(stamp.file(), (entry.content, stamp));
        }
        Ok(())
    }

    /// 確かめたものの中身。
    pub(crate) fn contents(&self) -> impl Iterator<Item = Identity> + '_ {
        self.0.values().map(|(content, _)| *content)
    }

    /// `now` が、`content` だと確かめたときのままか。
    fn holds(&self, content: &Identity, now: &Stamp) -> bool {
        self.0.get(&now.file()) == Some(&(*content, *now))
    }
}

/// 隔離したファイルを、消してよければ消す。消したら `true`。
/// 期限が来ていない・指しているものがある・中身を確かめていない (`checked` にない)・確かめたときから変わったものは、残す。
pub(crate) fn expired(
    files: &(impl Files + ?Sized),
    batch: &Batch,
    entry: &Entry,
    keep: &BTreeSet<Identity>,
    checked: &Expired,
) -> std::io::Result<bool> {
    if !batch.is_past_its_term(files.now()) || keep.contains(&entry.content) {
        return Ok(false);
    }
    let name = OsStr::new(&entry.name);
    match batch.dir.look(name)? {
        // 名前が 2 つになれば (ハードリンク)、状態の変更時刻が変わる。
        Look::File(now) if checked.holds(&entry.content, &now) => {
            unchanged(files, &batch.dir, name, &now).map(|()| true)
        }
        _ => Ok(false),
    }
}

/// テイクのフォルダ `take` を、まるごと消してよいか: 録音が作る 2 つの名前の、この利用者だけのふつうのファイルしかないか。
/// よくなければ、それになった名前と、見られなかったのならその理由。
pub(crate) fn may_take(take: &Dir) -> Result<(), (Option<OsString>, Option<std::io::Error>)> {
    for name in take.names().map_err(|error| (None, Some(error)))? {
        let ours = [takes::AUDIO, takes::LOG].iter().any(|part| name == *part);
        let found = ours.then(|| take.find(&name, None)).transpose();
        match found {
            Err(error) => return Err((Some(name), Some(error))),
            Ok(Some(Found::File(_, found))) if ours_alone(&found).is_ok() => {}
            Ok(_) => return Err((Some(name), None)),
        }
    }
    Ok(())
}

/// 捨てると頼まれたテイクを消す: 音、記録、フォルダの順。`name` のフォルダ (`take`) にある、この利用者だけのふつうの
/// ファイルで、録音が作る 2 つの名前のものだけ。ほかのものがあれば、触らず、フォルダも残す。
///
/// 捨てると頼まれたことは、呼び手が、消す前に記録に書いて届かせてある: 途中で止まっても、捨てる途中のテイクだと分かる。
pub(crate) fn take(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    name: &OsStr,
    take: &Dir,
) -> std::io::Result<()> {
    for part in [takes::AUDIO, takes::LOG].map(OsStr::new) {
        match take.find(part, None)? {
            Found::Missing => {}
            Found::File(_, found) => {
                ours_alone(&found).map_err(refused)?;
                files.unlink(take, part, PERMIT)?;
            }
            Found::Other(what) => return Err(refused(what)),
        }
    }
    folder.unlink_folder(name, PERMIT)
}

/// 隔離のフォルダを、書き付けのほかに何も残っていなければ片付ける。
pub(crate) fn emptied_batch(folder: &Dir, batch: &Batch) -> std::io::Result<()> {
    if batch.dir.names()?.iter().all(|name| name == MANIFEST) {
        match batch.dir.unlink(OsStr::new(MANIFEST), PERMIT) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        folder.unlink_folder(&batch.name, PERMIT)?;
    }
    Ok(())
}

/// `parent` の中のアセットのフォルダ `name` (`dir`) を、排他のための空のファイルのほかに何も残っていなければ片付ける。
pub(crate) fn emptied_folder(parent: &Dir, name: &OsStr, dir: &Dir) -> std::io::Result<()> {
    if dir.names()?.iter().all(|name| name == LOCK_FILE) {
        if dir.length_of(OsStr::new(LOCK_FILE))? == Some((true, 0)) {
            dir.unlink(OsStr::new(LOCK_FILE), PERMIT)?;
        }
        parent.unlink_folder(name, PERMIT)?;
    }
    Ok(())
}

/// 書いていたフォルダ `name` (`dir`) を、空なら消す ([`crate::bundle`])。中身は、呼び手がもう片付けてある: まだ何か入っていれば、ほかの誰かのもの
/// なので、消さずに、`aside` の見える名前でよける。`name` にあるのが `dir` でなければ、触らない。
pub(crate) fn emptied_bundle(
    files: &(impl Files + ?Sized),
    parent: &Dir,
    (name, dir): (&OsStr, &Dir),
    aside: impl Fn(u32) -> OsString,
) -> std::io::Result<()> {
    if !moves::holds_folder(parent, name, dir) {
        return Ok(());
    }
    match files.unlink_folder(parent, name, PERMIT) {
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
            moves::set_aside(files, parent, name, aside).map(drop)
        }
        done => done,
    }
}

/// 止まった書き手が残したフォルダ `name` の中の、`parts` を消し、空になれば、フォルダも消す。フォルダが、書き留めにあるもの (`id`) の
/// ときだけ。消すのは、この利用者だけが持っているふつうのファイル。
pub(crate) fn stale_bundle(
    files: &(impl Files + ?Sized),
    parent: &Dir,
    (name, id): (&OsStr, (u64, u64)),
    parts: &[String],
    aside: impl Fn(u32) -> OsString,
) -> std::io::Result<()> {
    let dir = match parent.enter_exactly(name) {
        Ok(dir) if dir.id()? == id => dir,
        // 開けるファイルの数が足りないだけなら、残りがあることを忘れない。
        Err(error) if is_exhausted(&error) => return Err(error),
        _ => return Ok(()),
    };
    for part in parts {
        if let Found::File(_, found) = dir.find(OsStr::new(part), None)? {
            if ours_alone(&found).is_ok() {
                files.unlink(&dir, OsStr::new(part), PERMIT)?;
            }
        }
    }
    emptied_bundle(files, parent, (name, &dir), aside)
}
