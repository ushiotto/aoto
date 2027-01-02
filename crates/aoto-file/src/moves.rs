//! ファイルの名前を付け替える、ただ 1 つの場所。
//!
//! 付け替えるのは名前なので、確かめてから付け替えるまでのあいだに、その名前が別のファイルに替わりうる。だから、どの
//! 付け替えも、**前に確かめ、済んだあとでも確かめる**。違うものが動いていたら、戻すか、見える名前でよける: 消えない。
//!
//! ほかのコードが直に付け替えていないことは、`aoto-harness/tests/layering.rs` が見る。

use std::ffi::{OsStr, OsString};
use std::io::{Error, ErrorKind};

use crate::dir::{Dir, Look};
use crate::identity::Stamp;
use crate::temporary::{Own as _, Sealed};
use crate::{Files, Replace};

/// よける名前を、いくつまで試すか。
const ASIDE_ATTEMPTS: u32 = 1024;

fn replaced(name: &OsStr) -> Error {
    Error::other(format!(
        "{} was replaced by another program while aoto was working on it. It was left alone",
        name.display()
    ))
}

/// 書きかけ `mine` の名前にあるのが、書き終えたときのままの `mine` か。
fn check(dir: &Dir, mine: &Sealed) -> std::io::Result<()> {
    match dir.look(mine.name())? {
        Look::File(now) if mine.is(&now) => Ok(()),
        _ => Err(replaced(mine.name())),
    }
}

/// `name` にあるのが、この書き手の作ったファイルか。
pub(crate) fn holds(dir: &Dir, name: &OsStr, mine: &Sealed) -> bool {
    matches!(dir.look(name), Ok(Look::File(now)) if mine.is_file(&now))
}

/// `name` にあるのが、開いてあるフォルダ `dir` か。
pub(crate) fn holds_folder(parent: &Dir, name: &OsStr, dir: &Dir) -> bool {
    parent.enter_exactly(name).is_ok_and(|now| now.is_same(dir))
}

/// 何もない名前 `to` に、この書き手のフォルダ (いまの名前と、開いてあるもの) を置く。何かあれば失敗する (`AlreadyExists`)。
/// 確かめ方は [`promote`] と同じ。
pub(crate) fn promote_folder(
    files: &(impl Files + ?Sized),
    parent: &Dir,
    (name, dir): (&OsStr, &Dir),
    to: &OsStr,
    aside: impl Fn(u32) -> OsString,
) -> std::io::Result<()> {
    if !holds_folder(parent, name, dir) {
        return Err(replaced(name));
    }
    let renamed = files.rename(parent, name, to, Replace::Never);
    if holds_folder(parent, to, dir) {
        return Ok(());
    }
    renamed?;
    set_aside(files, parent, to, aside)?;
    Err(replaced(name))
}

/// 何もない名前 `to` に、書きかけ `mine` を置く。何かあれば失敗する (`AlreadyExists`)。
///
/// 「失敗した」と言われても、`to` にあるのが `mine` なら、済んでいる。`mine` ではないものを置いてしまっていたら、
/// `aside` の名前によけて、失敗する。
pub(crate) fn promote(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    mine: &Sealed,
    to: &OsStr,
    aside: impl Fn(u32) -> OsString,
) -> std::io::Result<()> {
    check(dir, mine)?;
    let renamed = files.rename(dir, mine.name(), to, Replace::Never);
    if holds(dir, to, mine) {
        return Ok(());
    }
    renamed?;
    set_aside(files, dir, to, aside)?;
    Err(replaced(mine.name()))
}

/// `to` にあるものと、書きかけ `mine` を入れ替える。あったものは、`mine` の名前に残る。
/// 入れ替わったもの (どちらの名前も) が思ったとおりかは、呼び手が確かめる ([`crate::save()`])。
pub(crate) fn swap(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    mine: &Sealed,
    to: &OsStr,
) -> std::io::Result<()> {
    check(dir, mine)?;
    match files.rename(dir, mine.name(), to, Replace::Swap) {
        Err(_) if holds(dir, to, mine) => Ok(()),
        done => done,
    }
}

/// [`swap`] を、もう 1 度行って戻す。どちらの名前のものも、消えない。
pub(crate) fn swap_back(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    mine: &Sealed,
    to: &OsStr,
) -> std::io::Result<()> {
    files.rename(dir, mine.name(), to, Replace::Swap)
}

/// `to` にあるものを、書きかけ `mine` で置き換える。あったものは、なくなる。
///
/// `seen` があれば、`to` にあるのがそのときの見た目のままかを、直前にもう 1 度確かめる。確かめたあとの書き換えは
/// 分からないので、[`swap`] のできるところでは使わない。
pub(crate) fn overwrite(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    mine: &Sealed,
    to: &OsStr,
    seen: Option<Stamp>,
) -> std::io::Result<()> {
    check(dir, mine)?;
    if let Some(seen) = seen {
        match dir.look(to)? {
            Look::File(now) if now == seen => {}
            Look::Missing => return Err(ErrorKind::NotFound.into()),
            _ => return Err(ErrorKind::AlreadyExists.into()),
        }
    }
    match files.rename(dir, mine.name(), to, Replace::Existing) {
        Err(_) if holds(dir, to, mine) => Ok(()),
        done => done,
    }
}

/// `name` にあるものを、`aside` が決める見える名前によける。誰かのものかもしれないので、消さない。返すのは、よけた名前。
pub(crate) fn set_aside(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    name: &OsStr,
    aside: impl Fn(u32) -> OsString,
) -> std::io::Result<OsString> {
    for attempt in 0..ASIDE_ATTEMPTS {
        let to = aside(attempt);
        match files.rename(dir, name, &to, Replace::Never) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            done => return done.map(|()| to),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// 中身を確かめてあるファイル `name` (`seen` は、そのときの見た目) を、別のフォルダ `to` に、名前を変えずに移す。
/// 確かめたときのままでなければ、移さない。違うものを移してしまっていたら、戻して、失敗する。
pub(crate) fn relocate(
    files: &(impl Files + ?Sized),
    from: &Dir,
    name: &OsStr,
    seen: &Stamp,
    to: &Dir,
) -> std::io::Result<()> {
    let changed = || Error::other("it changed after it was checked");
    if from.look(name)? != Look::File(*seen) {
        return Err(changed());
    }
    let moved = files.relocate(from, name, to, name);
    if matches!(to.look(name), Ok(Look::File(now)) if now.is_untouched_since(seen)) {
        return Ok(());
    }
    moved?;
    files.relocate(to, name, from, name)?;
    Err(changed())
}

/// 読んで確かめたファイル `from` (`seen` は、そのときの見た目) の名前を、同じフォルダの `to` に変える。
///
/// `to` に別のファイルがあれば失敗する (`AlreadyExists`)。大文字と小文字を区別しないボリュームで、書き方だけを変えるとき
/// (`Kick` → `kick`) は、`to` にあるのも `from` そのものなので、変える。
pub(crate) fn retitle(
    files: &(impl Files + ?Sized),
    dir: &Dir,
    from: &OsStr,
    seen: &Stamp,
    to: &OsStr,
) -> std::io::Result<()> {
    if dir.look(from)? != Look::File(*seen) {
        return Err(replaced(from));
    }
    let replace = match dir.look(to)? {
        Look::File(there) if there.file() == seen.file() => Replace::Existing,
        _ => Replace::Never,
    };
    let renamed = files.rename(dir, from, to, replace);
    let there = matches!(dir.look(to), Ok(Look::File(now)) if now.file() == seen.file());
    // 書き方だけを変えるときは、変わる前も `to` で見つかるので、見ただけでは済んだと言えない。
    if there && replace == Replace::Never {
        return Ok(());
    }
    renamed?;
    if there {
        return Ok(());
    }
    // 確かめたあとで、別のファイルに替わっていた。戻す。
    files.rename(dir, to, from, Replace::Never)?;
    Err(replaced(from))
}
