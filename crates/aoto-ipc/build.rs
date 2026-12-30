//! アプリと CLI のあいだの版 (`PROTOCOL_VERSION`) を、渡る JSON の形そのものから作る。
//!
//! 版の番号は、どこにも書いていない: 形が変われば変わり、形の違う 2 つの変更を合わせれば、また別の数になる。
//! 形は、生成してコミットしてある TypeScript の型から読む (Rust と合っていることは、`scripts/check.sh types` が見る)。

#[path = "build/made.rs"]
mod made;
#[path = "build/shape.rs"]
mod shape;

use std::io::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let here = std::env::var("CARGO_MANIFEST_DIR")?;
    let folder = Path::new(&here).join("../../apps/desktop/src/bindings");
    let shape = shape::shape(|name| std::fs::read_to_string(folder.join(name)).ok());
    let mut cargo = std::io::stdout().lock();
    for file in ["build.rs", "build/made.rs", "build/shape.rs"] {
        writeln!(cargo, "cargo::rerun-if-changed={file}")?;
    }
    for name in &shape.files {
        let file = folder.join(name);
        writeln!(cargo, "cargo::rerun-if-changed={}", file.display())?;
    }
    if !shape.missing.is_empty() {
        // 型を作り直すには、まずビルドが要るので、止めない。
        let missing: Vec<_> = shape.missing.iter().map(String::as_str).collect();
        let missing = missing.join(", ");
        writeln!(
            cargo,
            "cargo::warning=no {missing} in apps/desktop/src/bindings: run scripts/gen-types.sh"
        )?;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let made = made::made(&folder, &shape.files, now);
    let version = grouped(u64::from(shape.version));
    let made = made.map_or("None".to_owned(), |own| format!("Some({})", grouped(own)));
    let text = format!("const VERSION: u32 = {version};\nconst MADE: Option<u64> = {made};\n");
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR")?).join("protocol.rs"),
        text,
    )?;
    Ok(())
}

/// `1234567` を `1_234_567` と書く (作るコードも、clippy が読む)。
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push('_');
        }
        text.push(digit);
    }
    text
}
