//! どこからも使われていない音声ファイルを、消さずによけておく場所。
//!
//! アセットのフォルダの中の `quarantine-<日付>` (同じ日の 2 つめからは `-2`、`-3` …) に、名前を変えずに移す。
//! 中の `manifest.json` に、何を・いつ・なぜ移したかを書く。1 つの命令で戻せる ([`put_back`])。
//! [`crate::removal::TERM`] たったものは、あとの片付けが、もう 1 度確かめてから消す ([`expire`])。
//!
//! 手順は、フォルダを作る → 書き付けを書いて、装置に届くまで書き出す → 1 つずつ移す → 両方のフォルダを書き出す。
//! 移すのも戻すのも、中身を読んで確かめたときのままのファイルだけ ([`Verified`]、[`moves::relocate`])。
//! どこで止まっても、ファイルはどちらかのフォルダにあり、書き付けのないファイルが隔離の中にあることはない。

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aoto_core::Identity;
use serde::{Deserialize, Serialize};

use crate::assets::{identify_by_name, length_of, LeftFile};
use crate::dir::{is_exhausted, Dir, Found, Look};
use crate::identity::Stamp;
use crate::progress::Progress;
use crate::removal::{self, Expired, TERM};
use crate::{moves, Files, UnusedFile};

const PREFIX: &str = "quarantine-";
pub(crate) const MANIFEST: &str = "manifest.json";
const FORMAT: &str = "aoto-quarantine";
const VERSION: u32 = 1;
/// 移す前にやめたので、もとのところに残したわけ。
const STOPPED: &str = "the purge was stopped before this was moved";

/// 書き付けの長さの上限。
const MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

/// 同じ日のフォルダの名前を、いくつまで試すか。
const FOLDER_ATTEMPTS: u32 = 10_000;

/// 隔離したファイル 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) content: Identity,
}

/// 中身まで読んで確かめたファイル。`stamp` は、そのときの見た目。
#[derive(Debug, Clone)]
pub(crate) struct Verified {
    pub(crate) entry: Entry,
    pub(crate) stamp: Stamp,
}

impl From<&Entry> for UnusedFile {
    fn from(entry: &Entry) -> Self {
        Self {
            name: entry.name.clone(),
            bytes: entry.content.bytes(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    /// 移した時刻 (UTC。読む人のため)。
    quarantined_at: String,
    /// 同じ時刻を、1970 年からのミリ秒で。期限は、これで数える。
    quarantined_ms: u64,
    why: String,
    files: Vec<Entry>,
}

/// 隔離のフォルダ 1 つ。
#[derive(Debug)]
pub(crate) struct Batch {
    pub(crate) dir: Dir,
    pub(crate) name: OsString,
    manifest: Result<Manifest, String>,
}

/// 隔離のフォルダ 1 つに、いまあるもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quarantined {
    /// アセットのフォルダの中での、フォルダの名前。
    pub folder: String,
    /// 移した時刻 (UTC) と、理由。書き付けが読めなければ、代わりに `problem` がある。
    pub at: String,
    pub why: String,
    pub files: Vec<UnusedFile>,
    /// 書き付けが読めない理由。読めないものは、期限が来ても消さない。
    pub problem: Option<String>,
}

impl Batch {
    fn open(folder: &Dir, name: &OsStr) -> std::io::Result<Self> {
        let dir = folder.enter_exactly(name)?;
        let manifest = read_manifest(&dir)?;
        Ok(Self {
            dir,
            name: name.to_owned(),
            manifest,
        })
    }

    pub(crate) fn is_past_its_term(&self, now: SystemTime) -> bool {
        let Ok(manifest) = &self.manifest else {
            return false;
        };
        let since = UNIX_EPOCH.checked_add(Duration::from_millis(manifest.quarantined_ms));
        since.is_some_and(|since| now.duration_since(since).is_ok_and(|age| age >= TERM))
    }

    /// 書き付けにあって、いまも中にあるもの。
    fn present(&self) -> Vec<&Entry> {
        let files = self.manifest.iter().flat_map(|manifest| &manifest.files);
        files
            .filter(|entry| {
                let there = self.dir.look(OsStr::new(&entry.name));
                matches!(there, Ok(Look::File(_)))
            })
            .collect()
    }

    fn shown(&self) -> Quarantined {
        let manifest = self.manifest.as_ref();
        Quarantined {
            folder: self.name.to_string_lossy().into_owned(),
            at: manifest.map_or_else(
                |_| String::new(),
                |manifest| manifest.quarantined_at.clone(),
            ),
            why: manifest.map_or_else(|_| String::new(), |manifest| manifest.why.clone()),
            files: self.present().into_iter().map(UnusedFile::from).collect(),
            problem: manifest.err().cloned(),
        }
    }
}

/// 書き付けを読む。読めなければ、内側の `Err` に理由。開けるファイルの数が尽きたのは、書き付けのせいではないので、失敗。
fn read_manifest(dir: &Dir) -> std::io::Result<Result<Manifest, String>> {
    match dir.find(OsStr::new(MANIFEST), None) {
        Err(error) if is_exhausted(&error) => Err(error),
        Err(error) => Ok(Err(error.to_string())),
        Ok(found) => Ok(parse_manifest(found)),
    }
}

fn parse_manifest(found: Found) -> Result<Manifest, String> {
    let file = match found {
        Found::File(file, _) => file,
        Found::Missing => return Err("there is no manifest.json".to_owned()),
        Found::Other(what) => return Err(format!("manifest.json is {what}")),
    };
    let mut text = Vec::new();
    let read = file.take(MANIFEST_BYTES + 1).read_to_end(&mut text);
    read.map_err(|error| error.to_string())?;
    if text.len() as u64 > MANIFEST_BYTES {
        return Err("manifest.json is too long".to_owned());
    }
    let manifest: Manifest = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
    if manifest.format != FORMAT || manifest.version != VERSION {
        return Err("manifest.json is not one that this aoto wrote".to_owned());
    }
    Ok(manifest)
}

/// `name` が、隔離のフォルダの名前の形か。
pub(crate) fn is_batch_name(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(PREFIX.as_bytes())
}

/// アセットのフォルダ `folder` にある隔離のフォルダの名前。古い順。
///
/// 返すのは名前だけ: 中を見る人は、1 つずつ開いて閉じる。だから、隔離がいくつあっても、開けるファイルの数を使い切らない。
pub(crate) fn batch_names(folder: &Dir) -> std::io::Result<Vec<OsString>> {
    let mut names: Vec<OsString> = folder.names()?;
    names.retain(|name| is_batch_name(name) && folder.is_folder(name));
    names.sort();
    Ok(names)
}

/// 隔離のフォルダの中身を、見せる形で。
pub(crate) fn listed(folder: &Dir) -> std::io::Result<Vec<Quarantined>> {
    let names = batch_names(folder)?;
    let shown = names
        .iter()
        .map(|name| Ok(Batch::open(folder, name)?.shown()));
    shown.collect()
}

/// UTC の日付と時刻 (`2026-12-25T01:02:03Z`)。
fn utc(ms: u64) -> String {
    let seconds = ms / 1000;
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // 0000-03-01 から数えた日数を、400 年の周期に分ける。
    let shifted = days + 719_468;
    let (era, day) = (shifted / 146_097, shifted % 146_097);
    let year_of_era = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    let year = year_of_era + era * 400 + next;
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 隔離した結果: フォルダの名前、移したもの、移せずに残したもの。
pub(crate) struct Admitted {
    pub(crate) folder: String,
    pub(crate) moved: Vec<UnusedFile>,
    pub(crate) left: Vec<LeftFile>,
}

/// `entries` を、`folder` の新しい隔離のフォルダに移す。
///
/// 失敗は、書き付けを置けなかったとき。その場合、何も移していない。途中で `progress` がやめられたら、残りは動かさない。
pub(crate) fn admit(
    (files, progress): (&(impl Files + ?Sized), &Progress),
    folder: &Dir,
    entries: &[Verified],
    why: &str,
) -> std::io::Result<Admitted> {
    let since = files.now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let quarantined_ms = u64::try_from(since.as_millis()).unwrap_or(u64::MAX);
    let quarantined_at = utc(quarantined_ms);
    let date = quarantined_at.split('T').next().unwrap_or_default();
    let name = make_folder(folder, date)?;
    let manifest = Manifest {
        format: FORMAT.to_owned(),
        version: VERSION,
        quarantined_at: quarantined_at.clone(),
        quarantined_ms,
        why: why.to_owned(),
        files: entries.iter().map(|it| it.entry.clone()).collect(),
    };
    let dir = folder.enter_exactly(&name)?;
    let prepared = (|| {
        let text = serde_json::to_vec_pretty(&manifest).map_err(std::io::Error::other)?;
        let mut file = files.create(&dir, OsStr::new(MANIFEST), 0o666)?;
        files.write(&mut file, &text)?;
        files.sync(&file)?;
        files.sync_dir(&dir)?;
        files.sync_dir(folder)
    })();
    let batch = Batch {
        dir,
        name,
        manifest: Ok(manifest),
    };
    if let Err(error) = prepared {
        let _ = removal::emptied_batch(folder, &batch);
        return Err(error);
    }
    let (mut moved, mut left) = (Vec::new(), Vec::new());
    for Verified { entry, stamp } in entries {
        let name = OsStr::new(&entry.name);
        if progress.is_cancelled() {
            left.push(LeftFile::new(name, STOPPED));
            continue;
        }
        match moves::relocate(files, folder, name, stamp, &batch.dir) {
            Ok(()) => moved.push(entry.into()),
            Err(error) => left.push(LeftFile::new(
                name,
                format!("it could not be moved: {error}"),
            )),
        }
    }
    // 書き出せなくても、ファイルはどちらかのフォルダにある (電源断のあとに、移す前に戻りうるだけ)。
    let _ = files.sync_dir(&batch.dir);
    let _ = files.sync_dir(folder);
    if moved.is_empty() {
        let _ = removal::emptied_batch(folder, &batch);
    }
    Ok(Admitted {
        folder: batch.name.to_string_lossy().into_owned(),
        moved,
        left,
    })
}

fn make_folder(folder: &Dir, date: &str) -> std::io::Result<OsString> {
    for attempt in 1..FOLDER_ATTEMPTS {
        let name = OsString::from(match attempt {
            1 => format!("{PREFIX}{date}"),
            _ => format!("{PREFIX}{date}-{attempt}"),
        });
        match folder.make(&name) {
            Ok(()) => return Ok(name),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// 期限の来た隔離のフォルダ 1 つずつを `each` に渡す。同時に開いているのは 1 つだけで、書き付けを読むのも 1 度ずつ。
fn each_overdue(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    mut each: impl FnMut(&Batch) -> std::io::Result<()>,
) -> std::io::Result<()> {
    for name in batch_names(folder)? {
        let batch = Batch::open(folder, &name)?;
        if batch.is_past_its_term(files.now()) {
            each(&batch)?;
        }
    }
    Ok(())
}

/// 期限の来た隔離にあって、`keep` に入っていないものの、長さの合計。
pub(crate) fn overdue_bytes(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    keep: &BTreeSet<Identity>,
    progress: &Progress,
) -> std::io::Result<u64> {
    let mut total = 0_u64;
    each_overdue(files, folder, |batch| {
        progress.part(0).check()?;
        let entries = batch.present().into_iter();
        let entries = entries.filter(|entry| !keep.contains(&entry.content));
        total = entries.fold(total, |total, entry| {
            total.saturating_add(entry.content.bytes())
        });
        Ok(())
    })?;
    Ok(total)
}

/// 期限の来た隔離にあって、`keep` に入っていないものを、1 つずつ、中身まで読んで確かめる。
/// 確かめられないものは、入れない (残って、次の片付けがまた見る)。
///
/// 覚えるのは、1 つにつき、どのファイルかと指紋だけ (100 バイトほど)。開くのは、いつも 1 つ。
///
/// # Errors
///
/// フォルダを読めないとき、開けるファイルの数が尽きたとき、やめると言われたとき (1 つごとに見る)。
pub(crate) fn check_overdue(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    keep: &BTreeSet<Identity>,
    progress: &Progress,
) -> std::io::Result<Expired> {
    let mut expired = Expired::default();
    each_overdue(files, folder, |batch| {
        for entry in batch.present() {
            if keep.contains(&entry.content) {
                continue;
            }
            let part = progress.part(entry.content.bytes());
            match expired.check(files, batch, entry, &part) {
                Err(error) if is_exhausted(&error) => return Err(error),
                _ => part.check()?,
            }
        }
        Ok(())
    })?;
    Ok(expired)
}

/// 期限の来たファイルのうち、中身を確かめてあるもの (`checked`) を消す ([`removal::expired`] が、1 つずつ確かめる)。
/// 空になった隔離のフォルダも片付ける。返すのは、消したもの。`keep` は、いま指されているもの。
pub(crate) fn expire(
    (files, progress): (&(impl Files + ?Sized), &Progress),
    folder: &Dir,
    keep: &BTreeSet<Identity>,
    checked: &Expired,
) -> std::io::Result<Vec<UnusedFile>> {
    let mut removed = Vec::new();
    each_overdue(files, folder, |batch| {
        for entry in batch.present() {
            // 確かめられない・消せないものは、残る (次の片付けが、また見る)。
            if progress.is_cancelled() {
                break;
            }
            if removal::expired(files, batch, entry, keep, checked).unwrap_or(false) {
                removed.push(entry.into());
            }
        }
        let _ = removal::emptied_batch(folder, batch);
        Ok(())
    })?;
    Ok(removed)
}

/// 隔離のフォルダ 1 つ (名前) と、その中の、中身を確かめたファイル。戻せないものには、その理由。
pub(crate) struct Returning {
    batch: OsString,
    files: Vec<(OsString, Result<Verified, String>)>,
}

/// 隔離のフォルダ (`only` があれば、その名前のものだけ) にあるものを、中身まで読んで確かめる。
/// `None` は、`only` の名前のフォルダがない。
pub(crate) fn to_return(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    only: Option<&str>,
    progress: &Progress,
) -> std::io::Result<Option<Vec<Returning>>> {
    let mut batches = batch_names(folder)?;
    if let Some(only) = only {
        batches.retain(|batch| batch == only);
        if batches.is_empty() {
            return Ok(None);
        }
    }
    let mut total = 0_u64;
    let mut listed = Vec::new();
    for batch in batches {
        let dir = folder.enter_exactly(&batch)?;
        let mut names = dir.names()?;
        names.retain(|name| name != MANIFEST);
        let lengths = names.iter().map(|name| length_of(&dir, name));
        total = lengths.fold(total, u64::saturating_add);
        listed.push((batch, names));
    }
    progress.expect(total);
    let mut returning = Vec::new();
    for (batch, names) in listed {
        let dir = folder.enter_exactly(&batch)?;
        let mut found = Vec::new();
        for name in names {
            let part = progress.part(length_of(&dir, &name));
            let verified = identify_by_name(files, &dir, &name, &part)?;
            found.push((name, verified));
        }
        returning.push(Returning {
            batch,
            files: found,
        });
    }
    Ok(Some(returning))
}

/// 確かめたアセットを、もとの場所に戻す。戻すのは、名前と中身が合い、確かめたときのままのものだけ。
/// もとの場所に何かあれば、上書きしない。
pub(crate) fn put_back(
    files: &(impl Files + ?Sized),
    folder: &Dir,
    returning: Vec<Returning>,
) -> std::io::Result<(Vec<UnusedFile>, Vec<LeftFile>)> {
    let (mut restored, mut left) = (Vec::new(), Vec::new());
    for Returning {
        batch,
        files: found,
    } in returning
    {
        // 確かめたあとでフォルダごとなくなっていたら、どれも戻せない。
        let opened = Batch::open(folder, &batch);
        let opened = opened.map_err(|error| error.to_string());
        for (name, verified) in found {
            let back = verified.and_then(|Verified { entry, stamp }| {
                let from = opened.as_ref().map_err(Clone::clone)?;
                let moved = moves::relocate(files, &from.dir, &name, &stamp, folder);
                moved.map(|()| entry).map_err(|error| error.to_string())
            });
            match back {
                Ok(entry) => restored.push((&entry).into()),
                Err(reason) => left.push(LeftFile {
                    name: format!("{}/{}", batch.display(), name.display()),
                    reason,
                }),
            }
        }
        if let Ok(opened) = &opened {
            let _ = files.sync_dir(&opened.dir);
            let _ = removal::emptied_batch(folder, opened);
        }
    }
    files.sync_dir(folder)?;
    Ok((restored, left))
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn the_date_of_a_quarantine_follows_the_calendar() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_827_696_789), "2000-02-29T12:34:56Z");
        assert_eq!(utc(1_798_156_800_000), "2026-12-25T00:00:00Z");
        assert_eq!(utc(4_107_542_399_000), "2100-02-28T23:59:59Z");
        assert_eq!(utc(4_107_542_400_000), "2100-03-01T00:00:00Z");
    }
}
