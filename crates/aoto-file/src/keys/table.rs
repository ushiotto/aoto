//! 既定のキーと、人の変更を重ねた表。ファイルにも画面にも依存しない。
//!
//! どの変更を重ねても、同じ場所で同じキーを持つ操作は、2 つできない。

use serde_json::{Map, Value};

use super::key::Key;
use super::register::{Fixed, Row};
use super::KeyError;

/// 書いてある変更: 操作の名前と、キーの並び。知らない名前も、使えない中身も、そのまま持つ。
pub(crate) type Entries = Map<String, Value>;

/// 操作 1 つの、いまのキー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub row: Row,
    pub keys: Vec<Key>,
    /// 人が選んだキーか (既定のままではなく)。
    pub chosen: bool,
    /// 人がほかの操作に付けたので、なくした既定のキー。
    pub lost: Vec<Lost>,
}

/// なくした既定のキーと、いま持っている操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lost {
    pub key: Key,
    pub to: String,
}

/// 使わなかった変更。ファイルには残してある。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub operation: String,
    pub why: String,
}

/// キーを持っている操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub operation: String,
    /// 日本語の呼び名。
    pub label: String,
    /// どちらも効く場所。
    pub area: String,
    /// この操作のキーは、外せない。
    pub fixed: Option<Fixed>,
}

/// いまの表と、使わなかった変更。
pub(crate) fn lay(rows: &[Row], entries: &Entries) -> (Vec<Bound>, Vec<Skipped>) {
    let mut skipped = Vec::new();
    let mut skip = |operation: &str, why: String| {
        skipped.push(Skipped {
            operation: operation.to_owned(),
            why,
        });
    };
    for name in entries.keys() {
        if !rows.iter().any(|row| row.id == *name) {
            skip(name, KeyError::unknown(name).to_string());
        }
    }
    let mut chosen: Vec<(&Row, Vec<Key>)> = Vec::new();
    for row in rows {
        let Some(entry) = entries.get(&row.id) else {
            continue;
        };
        let keys = read(row, entry).and_then(|keys| {
            let holders = |key| {
                chosen
                    .iter()
                    .filter_map(move |(other, held)| held_by(row, key, other, held))
            };
            match keys
                .iter()
                .find_map(|key| Some((key, holders(key).next()?)))
            {
                Some((key, holder)) => Err(KeyError::taken(key, vec![holder])),
                None => Ok(keys),
            }
        });
        match keys {
            Ok(keys) => chosen.push((row, keys)),
            Err(error) => skip(&row.id, error.to_string()),
        }
    }
    let bound = rows.iter().map(|row| {
        if let Some((_, keys)) = chosen.iter().find(|(own, _)| own.id == row.id) {
            return Bound {
                row: row.clone(),
                keys: keys.clone(),
                chosen: true,
                lost: Vec::new(),
            };
        }
        let (mut keys, mut lost) = (Vec::new(), Vec::new());
        for key in &row.keys {
            match chosen
                .iter()
                .find_map(|(other, held)| held_by(row, key, other, held))
            {
                Some(holder) => lost.push(Lost {
                    key: key.clone(),
                    to: holder.operation,
                }),
                None => keys.push(key.clone()),
            }
        }
        Bound {
            row: row.clone(),
            keys,
            chosen: false,
            lost,
        }
    });
    (bound.collect(), skipped)
}

/// `other` が `held` を持っているとき、`row` が `key` を持てないなら、その持ち主。
fn held_by(row: &Row, key: &Key, other: &Row, held: &[Key]) -> Option<Holder> {
    let area = row.meets(other).filter(|_| held.contains(key))?;
    Some(Holder {
        operation: other.id.clone(),
        label: other.label.clone(),
        area: area.to_owned(),
        fixed: other.fixed,
    })
}

/// 書いてある変更 1 つを読む。
fn read(row: &Row, entry: &Value) -> Result<Vec<Key>, KeyError> {
    let texts = entry.as_array().and_then(|keys| {
        let texts = keys.iter().map(|key| key.as_str().map(ToOwned::to_owned));
        texts.collect::<Option<Vec<String>>>()
    });
    let texts = texts.ok_or_else(|| KeyError::NotAList {
        operation: row.id.clone(),
    })?;
    parsed(row, &texts)
}

/// `row` に付けるキーの並びを読む。
fn parsed(row: &Row, texts: &[String]) -> Result<Vec<Key>, KeyError> {
    if let Some(why) = row.fixed {
        return Err(KeyError::Fixed {
            operation: row.id.clone(),
            why,
        });
    }
    let mut keys: Vec<Key> = Vec::new();
    for text in texts {
        let key = Key::parse(text).map_err(|why| KeyError::BadKey {
            text: text.clone(),
            why,
        })?;
        if key.is_reserved() && !row.keys.contains(&key) {
            return Err(KeyError::Reserved { key });
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// `operation` のキーを、`texts` にする。`take` なら、ほかの操作が持っているキーは、そこから外して付ける。
///
/// 失敗したら、`entries` は変わらない。
pub(crate) fn set(
    rows: &[Row],
    entries: &mut Entries,
    operation: &str,
    texts: &[String],
    take: bool,
) -> Result<(), KeyError> {
    let row = find(rows, operation)?;
    let keys = parsed(row, texts)?;
    give(rows, entries, row, keys, take)
}

/// `operation` のキーを、既定に戻す。
pub(crate) fn reset(
    rows: &[Row],
    entries: &mut Entries,
    operation: &str,
    take: bool,
) -> Result<(), KeyError> {
    match find(rows, operation) {
        Ok(row) => give(rows, entries, row, row.keys.clone(), take),
        // 前の aoto にあった操作は、変更を消すだけ。
        Err(error) => entries.remove(operation).map(|_| ()).ok_or(error),
    }
}

fn find<'a>(rows: &'a [Row], operation: &str) -> Result<&'a Row, KeyError> {
    let row = rows.iter().find(|row| row.id == operation);
    row.ok_or_else(|| KeyError::unknown(operation))
}

fn give(
    rows: &[Row],
    entries: &mut Entries,
    row: &Row,
    keys: Vec<Key>,
    take: bool,
) -> Result<(), KeyError> {
    let (now, _) = lay(rows, entries);
    let own = now.iter().find(|bound| bound.row.id == row.id);
    let held = own.map_or(&[][..], |bound| &bound.keys);
    // もう持っているキーは、ほかの操作の既定には勝っている。人が書いた変更とは、いつでも比べる: 重なって使われていなかったものが、
    // この操作の変更を消すと、生きることがある。
    let claims = |bound: &Bound, key: &Key| {
        let holder = held_by(row, key, &bound.row, &bound.keys)?;
        let counts = bound.row.id != row.id && (bound.chosen || !held.contains(key));
        counts.then_some(holder)
    };
    let mut changed = without(entries, &row.id);
    let (others, _) = lay(rows, &changed);
    for key in &keys {
        let holders = others.iter().filter_map(|bound| claims(bound, key));
        let holders: Vec<Holder> = holders.collect();
        if !holders.is_empty() && (!take || holders.iter().any(|holder| holder.fixed.is_some())) {
            return Err(KeyError::taken(key, holders));
        }
    }
    // 1 つ外すと、それと重なって使われていなかった変更が生きて、また同じキーを持つことがある。
    while let Some(mut loser) = lay(rows, &changed).0.into_iter().find(|bound| {
        bound.row.fixed.is_none() && keys.iter().any(|key| claims(bound, key).is_some())
    }) {
        loser.keys.retain(|key| !keys.contains(key));
        write(&mut changed, &loser.row, &loser.keys);
    }
    write(&mut changed, row, &keys);
    *entries = changed;
    Ok(())
}

fn without(entries: &Entries, operation: &str) -> Entries {
    let mut left = entries.clone();
    left.remove(operation);
    left
}

/// 既定と違うときだけ、書いておく。
fn write(entries: &mut Entries, row: &Row, keys: &[Key]) {
    if keys == row.keys {
        entries.remove(&row.id);
    } else {
        let keys = keys.iter().map(|key| Value::from(key.to_string()));
        entries.insert(row.id.clone(), keys.collect());
    }
}
