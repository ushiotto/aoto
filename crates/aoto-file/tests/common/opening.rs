//! ファイルを開いて、検査まで通す、テストの道具。

use aoto_core::Session;
use aoto_file::format::decode;
use aoto_file::validation::validate;
use serde_json::Value;

/// 開くときの検査をすべて通るか。だめなら、その文。
pub fn opens(file: &Value) -> Result<Session, String> {
    let session = decode(&file.to_string()).map_err(|error| error.to_string())?;
    validate(&session).map_err(|error| error.to_string())?;
    Ok(session)
}
